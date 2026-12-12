plugins {
    id("com.android.application") version "9.4.1"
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
    implementation("com.google.android.gms:play-services-wearable:19.0.0")
    implementation("androidx.wear.tiles:tiles:1.6.2")
    implementation("androidx.wear.watchface:watchface-complications-data-source:1.2.1")
    implementation("com.google.guava:guava:33.4.8-android")
}
