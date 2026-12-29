import com.android.build.api.dsl.ApplicationExtension
import groovy.json.JsonSlurper
import java.nio.file.Files
import java.util.TreeMap
import javax.inject.Inject
import org.gradle.api.DefaultTask
import org.gradle.api.file.ConfigurableFileCollection
import org.gradle.api.file.DirectoryProperty
import org.gradle.api.file.RegularFileProperty
import org.gradle.api.provider.ListProperty
import org.gradle.api.provider.Property
import org.gradle.api.tasks.Input
import org.gradle.api.tasks.InputFiles
import org.gradle.api.tasks.Internal
import org.gradle.api.tasks.OutputDirectory
import org.gradle.api.tasks.Sync
import org.gradle.api.tasks.TaskAction
import org.gradle.process.ExecOperations
import org.jetbrains.kotlin.gradle.dsl.JvmTarget

abstract class GenerateSharedLabelsTask : DefaultTask() {
    @get:InputFiles
    abstract val catalogs: ConfigurableFileCollection

    @get:Input
    abstract val prefixes: ListProperty<String>

    @get:OutputDirectory
    abstract val outputDir: DirectoryProperty

    @TaskAction
    fun generate() {
        val allowedPrefixes = prefixes.get()
        val labels = TreeMap<String, TreeMap<String, String>>()
        val slurper = JsonSlurper()
        for (catalog in catalogs.files) {
            @Suppress("UNCHECKED_CAST")
            val root = slurper.parse(catalog, "UTF-8") as Map<String, Any?>
            @Suppress("UNCHECKED_CAST")
            val strings = root["strings"] as Map<String, Any?>
            for ((key, entryValue) in strings) {
                if (allowedPrefixes.none { key.startsWith(it) }) continue
                @Suppress("UNCHECKED_CAST")
                val entry = entryValue as? Map<String, Any?> ?: continue
                @Suppress("UNCHECKED_CAST")
                val localizations = entry["localizations"] as? Map<String, Any?> ?: continue
                for ((lang, locValue) in localizations) {
                    @Suppress("UNCHECKED_CAST")
                    val loc = locValue as? Map<String, Any?> ?: continue
                    @Suppress("UNCHECKED_CAST")
                    val stringUnit = loc["stringUnit"] as? Map<String, Any?> ?: continue
                    val text = stringUnit["value"] as? String ?: continue
                    labels.getOrPut(lang) { TreeMap() }[key] = text
                }
            }
        }
        val rendered = buildString {
            append('{')
            labels.entries.forEachIndexed { langIndex, (lang, entries) ->
                if (langIndex > 0) append(", ")
                append(quoteJson(lang)).append(": {")
                entries.entries.forEachIndexed { keyIndex, (key, value) ->
                    if (keyIndex > 0) append(", ")
                    append(quoteJson(key)).append(": ").append(quoteJson(value))
                }
                append('}')
            }
            append('}')
        }
        val outFile = outputDir.get().asFile.resolve("raw/shared_labels.json")
        outFile.parentFile.mkdirs()
        if (!outFile.isFile || outFile.readText(Charsets.UTF_8) != rendered) {
            outFile.writeText(rendered, Charsets.UTF_8)
        }
    }

    private fun quoteJson(value: String): String = buildString(value.length + 2) {
        append('"')
        for (ch in value) {
            when (ch) {
                '\\' -> append("\\\\")
                '"' -> append("\\\"")
                '\b' -> append("\\b")
                '\u000c' -> append("\\f")
                '\n' -> append("\\n")
                '\r' -> append("\\r")
                '\t' -> append("\\t")
                else -> if (ch.code < 0x20) {
                    append("\\u%04x".format(ch.code))
                } else {
                    append(ch)
                }
            }
        }
        append('"')
    }
}

abstract class PrepareHostRustFfiTask : DefaultTask() {
    @get:Inject
    abstract val execOperations: ExecOperations

    @get:Internal
    abstract val repositoryDir: DirectoryProperty

    @get:Internal
    abstract val hostLibrary: RegularFileProperty

    @get:Internal
    abstract val bindingsDir: DirectoryProperty

    @get:Internal
    abstract val stampFile: RegularFileProperty

    @get:Input
    abstract val cargoJobs: Property<String>

    @get:Input
    abstract val androidCi: Property<Boolean>

    @TaskAction
    fun run() {
        val repo = repositoryDir.get().asFile
        val lib = hostLibrary.get().asFile
        val outDir = bindingsDir.get().asFile
        val stamp = stampFile.get().asFile
        val generatedKt = outDir.resolve("uniffi/cutout_mobile_ffi/cutout_mobile_ffi.kt")

        execOperations.exec {
            workingDir = repo
            commandLine("cargo", "build", "--locked", "-p", "cutout-mobile-ffi", "--lib")
            environment("CARGO_BUILD_JOBS", cargoJobs.get())
            if (androidCi.get()) {
                environment("CARGO_INCREMENTAL", "0")
            }
        }

        check(lib.isFile) { "Expected host Rust library at ${lib.path}" }
        val currentStamp = "${lib.length()}:${lib.lastModified()}"
        if (generatedKt.isFile && stamp.isFile && stamp.readText(Charsets.UTF_8) == currentStamp) {
            return
        }

        execOperations.exec {
            workingDir = repo
            commandLine(
                "cargo", "run", "--locked", "-p", "cutout-uniffi-bindgen", "--",
                "generate", "--library", lib.absolutePath, "--language", "kotlin",
                "--no-format", "--out-dir", outDir.absolutePath,
            )
            environment("CARGO_BUILD_JOBS", cargoJobs.get())
            if (androidCi.get()) {
                environment("CARGO_INCREMENTAL", "0")
            }
        }
        stamp.parentFile.mkdirs()
        stamp.writeText(currentStamp, Charsets.UTF_8)
    }
}

abstract class PrepareAndroidRustFfiTask : DefaultTask() {
    @get:Inject
    abstract val execOperations: ExecOperations

    @get:Internal
    abstract val repositoryDir: DirectoryProperty

    @get:Internal
    abstract val jniLibsDir: DirectoryProperty

    @get:Input
    abstract val abi: Property<String>

    @get:Input
    abstract val rustTarget: Property<String>

    @get:Input
    abstract val releaseBuild: Property<Boolean>

    @get:Input
    abstract val cargoJobs: Property<String>

    @get:Input
    abstract val androidCi: Property<Boolean>

    @TaskAction
    fun run() {
        val repo = repositoryDir.get().asFile
        val target = rustTarget.get()
        val isRelease = releaseBuild.get()
        val profile = if (isRelease) "release" else "debug"
        val args = buildList {
            addAll(listOf("cargo", "build", "--locked", "-p", "cutout-mobile-ffi", "--lib", "--target", target))
            if (isRelease) add("--release")
        }
        execOperations.exec {
            workingDir = repo
            commandLine(args)
            environment("CARGO_BUILD_JOBS", cargoJobs.get())
            if (androidCi.get()) {
                environment("CARGO_INCREMENTAL", "0")
            }
        }
        val lib = repo.resolve("target/$target/$profile/libcutout_mobile_ffi.so")
        check(lib.isFile) { "Expected Android Rust library at ${lib.path}" }
        val link = jniLibsDir.get().asFile.resolve("${abi.get()}/libcutout_mobile_ffi.so")
        link.parentFile.mkdirs()
        val linkPath = link.toPath()
        val libPath = lib.toPath().toRealPath()
        val alreadyLinked = Files.isSymbolicLink(linkPath) &&
            runCatching { linkPath.toRealPath() == libPath }.getOrDefault(false)
        if (!alreadyLinked) {
            Files.deleteIfExists(linkPath)
            Files.createSymbolicLink(linkPath, libPath)
        }
    }
}

buildscript {
    repositories {
        mavenCentral()
    }
    dependencies {
        // AGP owns Kotlin application; this selects its compiler implementation.
        classpath("org.jetbrains.kotlin:kotlin-gradle-plugin:2.5.0")
    }
}

plugins {
    id("com.android.application") version "9.5.3"
}

val nativeAbi = providers.gradleProperty("cutout.android.abi").orElse("arm64-v8a").get()
val androidRustTarget = when (nativeAbi) {
    "arm64-v8a" -> "aarch64-linux-android"
    "x86_64" -> "x86_64-linux-android"
    else -> throw IllegalArgumentException("Unsupported Cutout JNI ABI: $nativeAbi")
}
val isAndroidCi = providers.environmentVariable("CUTOUT_ANDROID_CI").orNull == "1"
val defaultCargoJobs = if (isAndroidCi) "3" else "1"
val isMacHost = System.getProperty("os.name").lowercase().contains("mac")
val useAndroidRelease = providers.gradleProperty("cutout.android.release")
    .map { it.equals("true", ignoreCase = true) }
    .orElse(false)

val repository = rootDir.parentFile
val hostLibraryDir = repository.resolve("target/debug")
val hostLibraryFile = hostLibraryDir.resolve(
    if (isMacHost) "libcutout_mobile_ffi.dylib" else "libcutout_mobile_ffi.so",
)
val kotlinBindingsDir = repository.resolve("target/uniffi-smoke/kotlin")
val bindingsStampFile = repository.resolve("target/uniffi-smoke/.host-library-stamp")
val sharedLabelsDir = repository.resolve("target/android-tests/resources")
val androidJniLibsDir = repository.resolve("target/android-tests/jniLibs")
val replayFixtureSource = repository.resolve("crates/cutout-cli/fixtures/pevcap/aero-veteran-live.jsonl")
val replayResourcesDir = repository.resolve("target/android-tests/replay-resources")

val androidApi = providers.environmentVariable("CUTOUT_ANDROID_API").get().toInt()
val androidMinorApi = providers.environmentVariable("CUTOUT_ANDROID_API_MINOR").get().toInt()
val configuredDebugKeystore = providers.gradleProperty("cutout.android.debugKeystore")
    .orElse(providers.environmentVariable("CUTOUT_ANDROID_DEBUG_KEYSTORE"))
    .orNull
    ?.trim()
    ?.takeIf { it.isNotEmpty() }
val resolvedDebugKeystore = when {
    configuredDebugKeystore != null -> rootProject.file(configuredDebugKeystore).also { candidate ->
        require(candidate.isFile) {
            "CUTOUT_ANDROID_DEBUG_KEYSTORE does not exist: ${candidate.path} " +
                "(refusing to generate a throwaway debug keystore)"
        }
    }
    else -> file("${System.getProperty("user.home")}/.config/secrets/android-debug.keystore")
        .takeIf { it.isFile }
}
val debugStorePassword = providers.environmentVariable("CUTOUT_ANDROID_DEBUG_STORE_PASSWORD")
    .orElse("android").get()
val debugKeyAlias = providers.environmentVariable("CUTOUT_ANDROID_DEBUG_KEY_ALIAS")
    .orElse("androiddebugkey").get()
val debugKeyPassword = providers.environmentVariable("CUTOUT_ANDROID_DEBUG_KEY_PASSWORD")
    .orElse("android").get()

val releaseKeystorePath = providers.environmentVariable("CUTOUT_ANDROID_RELEASE_KEYSTORE")
    .orNull?.trim()?.takeIf { it.isNotEmpty() }
val releaseKeyAlias = providers.environmentVariable("CUTOUT_ANDROID_RELEASE_KEY_ALIAS")
    .orElse(providers.environmentVariable("CUTOUT_ANDROID_RELEASE_KEYSTORE_ALIAS"))
    .orNull?.trim()?.takeIf { it.isNotEmpty() }
val releasePassword = providers.environmentVariable("CUTOUT_ANDROID_RELEASE_KEYSTORE_PASSWORD")
    .orNull?.takeIf { it.isNotEmpty() }
    ?: providers.environmentVariable("CUTOUT_ANDROID_RELEASE_PASSWORD_FILE")
        .orElse(providers.environmentVariable("CUTOUT_ANDROID_RELEASE_KEYSTORE_PASSWORD_FILE"))
        .orNull?.trim()?.takeIf { it.isNotEmpty() }
        ?.let { path -> file(path).takeIf { it.isFile }?.readText()?.trimEnd('\r', '\n') }

// Must match rustls-platform-verifier-android in Cargo.lock.
val rustlsPlatformVerifierVersion = "0.2.0"

layout.buildDirectory.set(repository.resolve("target/android-tests/build"))

allprojects {
    plugins.withId("com.android.application") {
        extensions.configure(ApplicationExtension::class.java) {
            signingConfigs {
                getByName("debug") {
                    if (resolvedDebugKeystore != null) {
                        storeFile = resolvedDebugKeystore
                        storePassword = debugStorePassword
                        keyAlias = debugKeyAlias
                        keyPassword = debugKeyPassword
                    }
                }
            }
        }
    }
}

android {
    namespace = "lol.cutout"
    compileSdk {
        version = release(androidApi) {
            minorApiLevel = androidMinorApi
        }
    }
    buildToolsVersion = providers.environmentVariable("CUTOUT_ANDROID_BUILD_TOOLS").get()
    ndkPath = providers.environmentVariable("ANDROID_NDK_ROOT").get()
    val hasReleaseSigning = releaseKeystorePath != null && releaseKeyAlias != null && releasePassword != null
    if (hasReleaseSigning) {
        signingConfigs {
            create("release") {
                val store = rootProject.file(releaseKeystorePath!!)
                require(store.isFile) { "CUTOUT_ANDROID_RELEASE_KEYSTORE does not exist: ${store.path}" }
                storeFile = store
                storePassword = releasePassword
                keyAlias = releaseKeyAlias
                keyPassword = releasePassword
            }
        }
    }
    defaultConfig {
        applicationId = "lol.cutout"
        manifestPlaceholders["appName"] = "CutOut"
        minSdk = providers.environmentVariable("CUTOUT_ANDROID_MIN_API").get().toInt()
        targetSdk = androidApi
        versionCode = 1
        versionName = "1.0"
        ndk { abiFilters += nativeAbi }
        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
    }
    buildTypes {
        release {
            manifestPlaceholders["appName"] = "CutOut PEV"
            if (hasReleaseSigning) {
                signingConfig = signingConfigs.getByName("release")
            }
        }
    }
    sourceSets["main"].apply {
        kotlin.directories += kotlinBindingsDir.path
        jniLibs.directories += androidJniLibsDir.path
        res.directories += sharedLabelsDir.path
    }
    sourceSets["androidTest"].apply {
        resources.directories += replayResourcesDir.path
    }
    sourceSets["test"].apply {
        // Compile the same behavioral tests for instrumentation and Robolectric.
        kotlin.directories += repository.resolve("android/src/androidTest/java").path
        resources.directories += replayResourcesDir.path
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    packaging { jniLibs.useLegacyPackaging = true }
    testOptions { unitTests.isIncludeAndroidResources = true }
}
kotlin { compilerOptions.jvmTarget.set(JvmTarget.JVM_17) }

val generateSharedLabels = tasks.register<GenerateSharedLabelsTask>("generateSharedLabels") {
    catalogs.from(
        repository.resolve("swift/CutoutMobile/Sources/CutoutMobile/Localizable.xcstrings"),
        repository.resolve("swift/CutoutMobile/Apps/CutoutApp/Localizable.xcstrings"),
    )
    prefixes.set(
        listOf(
            "device.", "settings.", "actions.", "controls.", "euc.", "vesc.", "ride.", "status.",
            "footpad.", "music.", "bms.", "lighting.", "charging.", "setup.", "navigation.",
            "ride_map.", "camera.", "captures.", "capture.",
        ),
    )
    outputDir.set(sharedLabelsDir)
}

val prepareReplayFixture = tasks.register<Sync>("prepareReplayFixture") {
    from(replayFixtureSource)
    into(replayResourcesDir)
}

val prepareHostRustFfi = tasks.register<PrepareHostRustFfiTask>("prepareHostRustFfi") {
    outputs.upToDateWhen { false }
    repositoryDir.set(repository)
    hostLibrary.set(hostLibraryFile)
    bindingsDir.set(kotlinBindingsDir)
    stampFile.set(bindingsStampFile)
    cargoJobs.set(defaultCargoJobs)
    androidCi.set(isAndroidCi)
}

val prepareAndroidRustFfi = tasks.register<PrepareAndroidRustFfiTask>("prepareAndroidRustFfi") {
    outputs.upToDateWhen { false }
    repositoryDir.set(repository)
    jniLibsDir.set(androidJniLibsDir)
    abi.set(nativeAbi)
    rustTarget.set(androidRustTarget)
    releaseBuild.set(useAndroidRelease)
    cargoJobs.set(defaultCargoJobs)
    androidCi.set(isAndroidCi)
}

tasks.matching {
    it.name == "preBuild" ||
        (it.name.startsWith("map") && it.name.endsWith("SourceSetPaths")) ||
        (it.name.startsWith("generate") && it.name.endsWith("Resources")) ||
        (it.name.startsWith("merge") && it.name.endsWith("Resources")) ||
        (it.name.startsWith("package") && it.name.endsWith("Resources")) ||
        (it.name.startsWith("parse") && it.name.endsWith("LocalResources"))
}.configureEach {
    dependsOn(generateSharedLabels)
}

tasks.matching {
    it.name == "preBuild" ||
        it.name.endsWith("JavaRes") ||
        it.name.endsWith("JavaResource")
}.configureEach {
    dependsOn(prepareReplayFixture)
}

tasks.matching {
    it.name in setOf(
        "compileDebugKotlin",
        "compileReleaseKotlin",
        "compileDebugUnitTestKotlin",
        "compileDebugAndroidTestKotlin",
    )
}.configureEach {
    dependsOn(prepareHostRustFfi)
}

tasks.matching {
    it.name in setOf("mergeDebugJniLibFolders", "mergeReleaseJniLibFolders")
}.configureEach {
    dependsOn(prepareAndroidRustFfi)
}

tasks.withType<Test>().configureEach {
    maxParallelForks = 1
    maxHeapSize = "768m"
    jvmArgs("-XX:MaxMetaspaceSize=256m")
    filter { includeTestsMatching("lol.cutout.local.*") }
    systemProperty("cutout.ui.artifacts", providers.gradleProperty("cutout.ui.artifacts")
        .orElse(layout.buildDirectory.dir("ui-artifacts").map { it.asFile.absolutePath }).get())
    val nativeLibraryDir = providers.gradleProperty("cutout.native.library.dir")
        .orElse(hostLibraryDir.absolutePath)
        .get()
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
    if (name.endsWith("UnitTestRuntimeClasspath")) {
        exclude(group = "net.java.dev.jna", module = "jna")
    }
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
