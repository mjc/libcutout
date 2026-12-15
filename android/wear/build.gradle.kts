plugins {
    id("com.android.application") version "9.5.3"
}

val configuredDebugKeystore = providers.gradleProperty("cutout.android.debugKeystore")
    .orElse(providers.environmentVariable("CUTOUT_ANDROID_DEBUG_KEYSTORE"))
    .orNull
    ?.trim()
    ?.takeIf { it.isNotEmpty() }
val resolvedDebugKeystore = when {
    configuredDebugKeystore != null -> file(configuredDebugKeystore).also { candidate ->
        require(candidate.isFile) {
            "CUTOUT_ANDROID_DEBUG_KEYSTORE does not exist: ${candidate.path} " +
                "(refusing to generate a throwaway debug keystore)"
        }
    }
    else -> file("${System.getProperty("user.home")}/.config/secrets/android-debug.keystore")
        .takeIf { it.isFile }
}

android {
    namespace = "lol.cutout.wear"
    val wearApi = providers.environmentVariable("CUTOUT_WEAR_OS_COMPILE_API").get()
    compileSdk {
        version = release(wearApi.substringBefore('.').toInt()) {
            minorApiLevel = wearApi.substringAfter('.', "0").toInt()
        }
    }
    buildToolsVersion = providers.environmentVariable("CUTOUT_ANDROID_BUILD_TOOLS").get()
    signingConfigs {
        getByName("debug") {
            if (resolvedDebugKeystore != null) {
                storeFile = resolvedDebugKeystore
                storePassword = providers.environmentVariable("CUTOUT_ANDROID_DEBUG_STORE_PASSWORD")
                    .orElse("android").get()
                keyAlias = providers.environmentVariable("CUTOUT_ANDROID_DEBUG_KEY_ALIAS")
                    .orElse("androiddebugkey").get()
                keyPassword = providers.environmentVariable("CUTOUT_ANDROID_DEBUG_KEY_PASSWORD")
                    .orElse("android").get()
            }
        }
    }
    defaultConfig {
        applicationId = "lol.cutout"
        minSdk = 33
        targetSdk = 37
        versionCode = 1
        versionName = "1.0"
    }
}

dependencies {
    testImplementation("junit:junit:4.13.2")
    implementation("androidx.core:core:1.19.1")
    implementation("androidx.wear:wear-phone-interactions:1.1.1")
    implementation("com.google.android.gms:play-services-wearable:20.0.1")
    implementation("androidx.wear.tiles:tiles:1.6.2")
    implementation("androidx.wear.watchface:watchface-complications-data-source:1.3.0")
    implementation("com.google.guava:guava:33.8.0-android")
}
