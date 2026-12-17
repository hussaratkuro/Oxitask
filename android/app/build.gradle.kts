import org.jetbrains.kotlin.gradle.dsl.JvmTarget

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
    id("org.jetbrains.kotlin.plugin.compose")
}

android {
    namespace = "io.oxitask"
    compileSdk = 36

    defaultConfig {
        applicationId = "io.oxitask"
        minSdk = 29
        targetSdk = 35
        versionCode = 1
        versionName = "0.1.0"
    }

    // Always the same key, so that an update installs over the old version
    // and the pairing stays. build-apk.sh makes it once, with its password in
    // a file next to it; both stay local.
    val keystorePass = rootProject.file("keystore.pass").takeIf { it.exists() }?.readText()?.trim() ?: ""
    signingConfigs {
        getByName("debug") {
            storeFile = rootProject.file("oxitask.keystore")
            storePassword = keystorePass
            keyAlias = "oxitask"
            keyPassword = keystorePass
        }
    }

    buildFeatures {
        compose = true
        buildConfig = false
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    lint {
        abortOnError = true
        // The app is installed by hand, not from a store.
        disable += setOf("ExpiredTargetSdkVersion", "OldTargetApi", "GradleDependency", "AndroidGradlePluginVersion")
    }
}

kotlin {
    compilerOptions {
        jvmTarget = JvmTarget.JVM_17
    }
}

dependencies {
    implementation(platform("androidx.compose:compose-bom:2025.11.01"))
    implementation("androidx.compose.material3:material3")
    implementation("androidx.activity:activity-compose:1.11.0")
    implementation("androidx.core:core-ktx:1.17.0")
    // Reads the pairing code with the camera; no Google services involved.
    implementation("androidx.camera:camera-camera2:1.5.3")
    implementation("androidx.camera:camera-lifecycle:1.5.3")
    implementation("androidx.camera:camera-view:1.5.3")
    implementation("com.google.zxing:core:3.5.4")
}
