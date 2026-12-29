import com.android.build.api.dsl.ApplicationExtension
import org.jetbrains.kotlin.gradle.dsl.JvmTarget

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
require(nativeAbi in setOf("arm64-v8a", "x86_64")) { "Unsupported Cutout JNI ABI: $nativeAbi" }

val repository = rootDir.parentFile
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
        kotlin.directories += repository.resolve("target/uniffi-smoke/kotlin").path
        jniLibs.directories += repository.resolve("target/android-tests/jniLibs").path
        res.directories += repository.resolve("target/android-tests/resources").path
    }
    sourceSets["androidTest"].apply {
        kotlin.directories += listOf(
            repository.resolve("tests/mobile-ffi/shared").path,
            repository.resolve("target/uniffi-smoke/replay").path,
        )
    }
    sourceSets["test"].apply {
        // Compile the same behavioral tests for instrumentation and Robolectric.
        kotlin.directories += listOf(
            repository.resolve("android/src/androidTest/java").path,
            repository.resolve("tests/mobile-ffi/shared").path,
            repository.resolve("target/uniffi-smoke/replay").path,
        )
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    packaging { jniLibs.useLegacyPackaging = true }
    testOptions { unitTests.isIncludeAndroidResources = true }
}
kotlin { compilerOptions.jvmTarget.set(JvmTarget.JVM_17) }

tasks.withType<Test>().configureEach {
    maxParallelForks = 1
    maxHeapSize = "768m"
    jvmArgs("-XX:MaxMetaspaceSize=256m")
    filter { includeTestsMatching("lol.cutout.local.*") }
    systemProperty("cutout.ui.artifacts", providers.gradleProperty("cutout.ui.artifacts")
        .orElse(layout.buildDirectory.dir("ui-artifacts").map { it.asFile.absolutePath }).get())
    providers.gradleProperty("cutout.native.library.dir").orNull?.let { libraryDir ->
        systemProperty("jna.library.path", libraryDir)
        systemProperty("java.library.path", libraryDir)
    }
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
    implementation("com.garmin.connectiq:ciq-companion-app-sdk:2.4.0@aar")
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
