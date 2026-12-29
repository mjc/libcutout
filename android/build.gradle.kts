import com.android.build.api.dsl.ApplicationExtension
import groovy.json.JsonOutput
import groovy.json.JsonSlurper
import java.nio.file.Files
import java.util.TreeMap
import javax.inject.Inject
import org.gradle.api.DefaultTask
import org.gradle.api.file.*
import org.gradle.api.provider.*
import org.gradle.api.tasks.*
import org.gradle.process.ExecOperations
import org.jetbrains.kotlin.gradle.dsl.JvmTarget

abstract class GenerateSharedLabelsTask : DefaultTask() {
    @get:InputFiles abstract val catalogs: ConfigurableFileCollection
    @get:Input abstract val prefixes: ListProperty<String>
    @get:OutputDirectory abstract val outputDir: DirectoryProperty

    @TaskAction
    fun generate() {
        val allowed = prefixes.get()
        val labels = TreeMap<String, TreeMap<String, String>>()
        val slurper = JsonSlurper()
        for (catalog in catalogs.files) {
            val strings = (slurper.parse(catalog, "UTF-8") as Map<*, *>)["strings"] as Map<*, *>
            for ((key, entry) in strings) {
                if (key !is String || allowed.none { key.startsWith(it) }) continue
                val locs = (entry as? Map<*, *>)?.get("localizations") as? Map<*, *> ?: continue
                for ((lang, loc) in locs) {
                    val text = ((loc as? Map<*, *>)?.get("stringUnit") as? Map<*, *>)?.get("value") as? String ?: continue
                    if (lang is String) labels.getOrPut(lang) { TreeMap() }[key] = text
                }
            }
        }
        val rendered = JsonOutput.toJson(labels)
        val outFile = outputDir.get().asFile.resolve("raw/shared_labels.json").apply { parentFile.mkdirs() }
        if (!outFile.isFile || outFile.readText(Charsets.UTF_8) != rendered) outFile.writeText(rendered, Charsets.UTF_8)
    }
}

abstract class PrepareRustFfiTask : DefaultTask() {
    @get:Inject abstract val execOperations: ExecOperations
    @get:Internal abstract val repoDir: DirectoryProperty
    @get:Internal abstract val outDir: DirectoryProperty
    @get:Input abstract val cargoJobs: Property<String>
    @get:Input abstract val androidCi: Property<Boolean>
    @get:Input abstract val forAndroid: Property<Boolean>
    @get:Input abstract val releaseBuild: Property<Boolean>

    private fun cargo(vararg args: String) = execOperations.exec {
        workingDir = repoDir.get().asFile
        commandLine("cargo", *args)
        environment("CARGO_BUILD_JOBS", cargoJobs.get())
        if (androidCi.get()) environment("CARGO_INCREMENTAL", "0")
    }

    @TaskAction
    fun run() {
        val repo = repoDir.get().asFile
        val isAndroid = forAndroid.get()
        val isRelease = releaseBuild.get()
        val buildArgs = buildList {
            addAll(listOf("build", "--locked", "-p", "cutout-mobile-ffi", "--lib"))
            if (isAndroid) addAll(listOf("--target", "aarch64-linux-android"))
            if (isRelease) add("--release")
        }
        cargo(*buildArgs.toTypedArray())
        if (isAndroid) {
            val lib = repo.resolve("target/aarch64-linux-android/${if (isRelease) "release" else "debug"}/libcutout_mobile_ffi.so")
            check(lib.isFile) { "Expected Android Rust library at ${lib.path}" }
            val linkPath = outDir.get().asFile.resolve("arm64-v8a/libcutout_mobile_ffi.so").apply { parentFile.mkdirs() }.toPath()
            val libPath = lib.toPath().toRealPath()
            if (!Files.isSymbolicLink(linkPath) || runCatching { linkPath.toRealPath() != libPath }.getOrDefault(true)) {
                Files.deleteIfExists(linkPath)
                Files.createSymbolicLink(linkPath, libPath)
            }
            return
        }
        val ext = if (System.getProperty("os.name").lowercase().contains("mac")) "dylib" else "so"
        val lib = repo.resolve("target/debug/libcutout_mobile_ffi.$ext")
        check(lib.isFile) { "Expected host Rust library at ${lib.path}" }
        val bindings = outDir.get().asFile
        val stampFile = bindings.parentFile.resolve(".host-library-stamp")
        val stamp = "${lib.length()}:${lib.lastModified()}"
        if (bindings.resolve("uniffi/cutout_mobile_ffi/cutout_mobile_ffi.kt").isFile && stampFile.isFile && stampFile.readText(Charsets.UTF_8) == stamp) return
        cargo("run", "--locked", "-p", "cutout-uniffi-bindgen", "--", "generate", "--library", lib.absolutePath, "--language", "kotlin", "--no-format", "--out-dir", bindings.absolutePath)
        stampFile.parentFile.mkdirs()
        stampFile.writeText(stamp, Charsets.UTF_8)
    }
}

buildscript {
    repositories { mavenCentral() }
    // AGP owns Kotlin application; this selects its compiler implementation.
    dependencies { classpath("org.jetbrains.kotlin:kotlin-gradle-plugin:2.5.0") }
}
plugins { id("com.android.application") version "9.5.3" }

fun env(name: String) = providers.environmentVariable(name).orNull?.trim()?.takeIf(String::isNotEmpty)
val repository = rootDir.parentFile
val hostLibraryDir = repository.resolve("target/debug")
val kotlinBindingsDir = repository.resolve("target/uniffi-smoke/kotlin")
val sharedLabelsDir = repository.resolve("target/android-tests/resources")
val androidJniLibsDir = repository.resolve("target/android-tests/jniLibs")
val replayResourcesDir = repository.resolve("target/android-tests/replay-resources")
val isAndroidCi = env("CUTOUT_ANDROID_CI") == "1"
val defaultCargoJobs = if (isAndroidCi) "3" else "1"
val useAndroidRelease = providers.gradleProperty("cutout.android.release").map { it.equals("true", ignoreCase = true) }.orElse(false)
val androidApi = providers.environmentVariable("CUTOUT_ANDROID_API").get().toInt()
val androidMinorApi = providers.environmentVariable("CUTOUT_ANDROID_API_MINOR").get().toInt()
val debugKeystore = (providers.gradleProperty("cutout.android.debugKeystore").orNull?.trim()?.takeIf(String::isNotEmpty)
    ?: env("CUTOUT_ANDROID_DEBUG_KEYSTORE"))?.let {
    rootProject.file(it).also { f -> require(f.isFile) { "CUTOUT_ANDROID_DEBUG_KEYSTORE does not exist: ${f.path} (refusing to generate a throwaway debug keystore)" } }
} ?: file("${System.getProperty("user.home")}/.config/secrets/android-debug.keystore").takeIf { it.isFile }
val releaseKeystorePath = env("CUTOUT_ANDROID_RELEASE_KEYSTORE")
val releaseKeyAlias = env("CUTOUT_ANDROID_RELEASE_KEY_ALIAS")
val releasePassword = providers.environmentVariable("CUTOUT_ANDROID_RELEASE_KEYSTORE_PASSWORD").orNull?.takeIf(String::isNotEmpty)
    ?: env("CUTOUT_ANDROID_RELEASE_PASSWORD_FILE")?.let { file(it).takeIf { f -> f.isFile }?.readText()?.trimEnd('\r', '\n') }
// Must match rustls-platform-verifier-android in Cargo.lock.
val rustlsPlatformVerifierVersion = "0.2.0"

layout.buildDirectory.set(repository.resolve("target/android-tests/build"))

allprojects {
    plugins.withId("com.android.application") {
        extensions.configure(ApplicationExtension::class.java) {
            signingConfigs.getByName("debug").takeIf { debugKeystore != null }?.apply {
                storeFile = debugKeystore
                storePassword = providers.environmentVariable("CUTOUT_ANDROID_DEBUG_STORE_PASSWORD").orElse("android").get()
                keyAlias = providers.environmentVariable("CUTOUT_ANDROID_DEBUG_KEY_ALIAS").orElse("androiddebugkey").get()
                keyPassword = providers.environmentVariable("CUTOUT_ANDROID_DEBUG_KEY_PASSWORD").orElse("android").get()
            }
        }
    }
}

android {
    namespace = "lol.cutout"
    compileSdk { version = release(androidApi) { minorApiLevel = androidMinorApi } }
    buildToolsVersion = providers.environmentVariable("CUTOUT_ANDROID_BUILD_TOOLS").get()
    ndkPath = providers.environmentVariable("ANDROID_NDK_ROOT").get()
    val hasReleaseSigning = releaseKeystorePath != null && releaseKeyAlias != null && releasePassword != null
    if (hasReleaseSigning) {
        signingConfigs.create("release") {
            storeFile = rootProject.file(releaseKeystorePath!!).also { require(it.isFile) { "CUTOUT_ANDROID_RELEASE_KEYSTORE does not exist: ${it.path}" } }
            storePassword = releasePassword
            keyAlias = releaseKeyAlias
            keyPassword = releasePassword
        }
    }
    defaultConfig {
        applicationId = "lol.cutout"
        manifestPlaceholders["appName"] = "CutOut"
        minSdk = providers.environmentVariable("CUTOUT_ANDROID_MIN_API").get().toInt()
        targetSdk = androidApi
        versionCode = 1
        versionName = "1.0"
        ndk { abiFilters += "arm64-v8a" }
        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
    }
    buildTypes {
        release {
            manifestPlaceholders["appName"] = "CutOut PEV"
            if (hasReleaseSigning) signingConfig = signingConfigs.getByName("release")
        }
    }
    sourceSets["main"].apply {
        kotlin.directories += kotlinBindingsDir.path
        jniLibs.directories += androidJniLibsDir.path
        res.directories += sharedLabelsDir.path
    }
    sourceSets["androidTest"].resources.directories += replayResourcesDir.path
    sourceSets["test"].apply {
        // Compile the same behavioral tests for instrumentation and Robolectric.
        kotlin.directories += repository.resolve("android/src/androidTest/java").path
        resources.directories += replayResourcesDir.path
    }
    compileOptions { sourceCompatibility = JavaVersion.VERSION_17; targetCompatibility = JavaVersion.VERSION_17 }
    packaging { jniLibs.useLegacyPackaging = true }
    testOptions { unitTests.isIncludeAndroidResources = true }
}
kotlin { compilerOptions.jvmTarget.set(JvmTarget.JVM_17) }

val generateSharedLabels = tasks.register<GenerateSharedLabelsTask>("generateSharedLabels") {
    catalogs.from(repository.resolve("swift/CutoutMobile/Sources/CutoutMobile/Localizable.xcstrings"), repository.resolve("swift/CutoutMobile/Apps/CutoutApp/Localizable.xcstrings"))
    prefixes.set(listOf("device.", "settings.", "actions.", "controls.", "euc.", "vesc.", "ride.", "status.", "footpad.", "music.", "bms.", "lighting.", "charging.", "setup.", "navigation.", "ride_map.", "camera.", "captures.", "capture."))
    outputDir.set(sharedLabelsDir)
}
val prepareReplayFixture = tasks.register<Sync>("prepareReplayFixture") {
    from(repository.resolve("crates/cutout-cli/fixtures/pevcap/aero-veteran-live.jsonl")); into(replayResourcesDir)
}
fun registerRustFfi(name: String, out: java.io.File, android: Boolean, release: Provider<Boolean>? = null) = tasks.register<PrepareRustFfiTask>(name) {
    outputs.upToDateWhen { false }
    repoDir.set(repository); outDir.set(out)
    cargoJobs.set(defaultCargoJobs); androidCi.set(isAndroidCi); forAndroid.set(android)
    if (release != null) releaseBuild.set(release) else releaseBuild.set(false)
}
val prepareHostRustFfi = registerRustFfi("prepareHostRustFfi", kotlinBindingsDir, false)
val prepareAndroidRustFfi = registerRustFfi("prepareAndroidRustFfi", androidJniLibsDir, true, useAndroidRelease)

val resPrefixes = listOf("generate", "merge", "package")
tasks.matching {
    it.name == "preBuild" ||
        (it.name.startsWith("map") && it.name.endsWith("SourceSetPaths")) ||
        (it.name.startsWith("parse") && it.name.endsWith("LocalResources")) ||
        (it.name.endsWith("Resources") && resPrefixes.any { p -> it.name.startsWith(p) })
}.configureEach { dependsOn(generateSharedLabels) }
tasks.matching { it.name == "preBuild" || it.name.endsWith("JavaRes") || it.name.endsWith("JavaResource") }.configureEach { dependsOn(prepareReplayFixture) }
tasks.matching { it.name in setOf("compileDebugKotlin", "compileReleaseKotlin", "compileDebugUnitTestKotlin", "compileDebugAndroidTestKotlin") }.configureEach { dependsOn(prepareHostRustFfi) }
tasks.matching { it.name in setOf("mergeDebugJniLibFolders", "mergeReleaseJniLibFolders") }.configureEach { dependsOn(prepareAndroidRustFfi) }

tasks.withType<Test>().configureEach {
    maxParallelForks = 1
    maxHeapSize = "768m"
    jvmArgs("-XX:MaxMetaspaceSize=256m")
    filter { includeTestsMatching("lol.cutout.local.*") }
    systemProperty("cutout.ui.artifacts", providers.gradleProperty("cutout.ui.artifacts").orElse(layout.buildDirectory.dir("ui-artifacts").map { it.asFile.absolutePath }).get())
    val nativeLibraryDir = providers.gradleProperty("cutout.native.library.dir").orElse(hostLibraryDir.absolutePath).get()
    systemProperty("jna.library.path", nativeLibraryDir)
    systemProperty("java.library.path", nativeLibraryDir)
}

configurations.configureEach {
    resolutionStrategy.eachDependency {
        if (requested.group == "org.rustls" && requested.name == "rustls-platform-verifier") {
            useVersion(rustlsPlatformVerifierVersion)
            because("Android verifier support must match the Rust Cargo.lock component")
        }
    }
    if (name.endsWith("UnitTestRuntimeClasspath")) exclude(group = "net.java.dev.jna", module = "jna")
}

dependencies {
    implementation("androidx.core:core:1.19.1")
    implementation("com.google.android.gms:play-services-wearable:20.0.1")
    implementation("org.rustls:rustls-platform-verifier")
    implementation("org.maplibre.gl:android-sdk-opengl:13.8.0")
    implementation("net.java.dev.jna:jna:${providers.environmentVariable("CUTOUT_JNA_VERSION").get()}@aar")
    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-core:1.11.0")
    androidTestImplementation("androidx.test:runner:1.7.0")
    androidTestImplementation("junit:junit:4.13.2")
    testImplementation("junit:junit:4.13.2")
    testImplementation("androidx.test:core:1.7.0")
    testImplementation("org.robolectric:robolectric:4.18.1")
    testImplementation(files(providers.environmentVariable("JNA_JAR").get()))
}
