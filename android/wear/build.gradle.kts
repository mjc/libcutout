plugins {
    id("com.android.application") version "9.5.3"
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
    defaultConfig {
        applicationId = "lol.cutout"
        minSdk = providers.environmentVariable("CUTOUT_ANDROID_MIN_API").get().toInt()
        targetSdk = providers.environmentVariable("CUTOUT_ANDROID_API").get().toInt()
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
