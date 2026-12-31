plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
}

// Test the client sources in an empty app with its own UID and no network permission.
android {
    namespace = "org.bluefin.android.strongbox"
    compileSdk = 36
    defaultConfig {
        applicationId = "org.bluefin.android.strongbox"
        minSdk = 31
        targetSdk = 36
        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
    }
    compileOptions { sourceCompatibility = JavaVersion.VERSION_17; targetCompatibility = JavaVersion.VERSION_17 }
    kotlinOptions { jvmTarget = "17" }
}
androidComponents { beforeVariants(selector().withBuildType("release")) { it.enable = false } }

kotlin.sourceSets.named("main") {
    kotlin.srcDir("../app/src/main/java")
    kotlin.include("org/bluefin/android/MeshRecord.kt", "org/bluefin/android/MeshVault.kt")
}

dependencies {
    androidTestImplementation("androidx.test:runner:1.6.2")
    // Align runner dependencies with the client.
    androidTestImplementation("androidx.annotation:annotation:1.9.1")
    androidTestImplementation("androidx.tracing:tracing:1.2.0")
}
