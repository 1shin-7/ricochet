import java.util.Properties
import groovy.json.JsonSlurper

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.plugin.compose")
    kotlin("plugin.serialization")
}

val repository = rootDir.resolve("../..").canonicalFile
val material = repository.resolve("games/lastwar/resources/event_ricochet")
val calibration = material.resolve("calibration.json")
val analysisWidth = ((JsonSlurper().parse(calibration) as Map<*, *>)["width"] as Number).toInt()

val keystoreProperties = Properties().apply {
    val propertiesFile = repository.resolve("keystore.properties")
    if (propertiesFile.exists()) {
        propertiesFile.inputStream().use { load(it) }
    }
}

android {
    namespace = "dev.ricochet.demo"
    compileSdk = 37
    defaultConfig {
        applicationId = "dev.ricochet.demo"
        minSdk = 26
        targetSdk = 36
        versionCode = 11
        versionName = "0.5.1"
        buildConfigField("int", "ANALYSIS_WIDTH", analysisWidth.toString())
    }
    signingConfigs {
        if (keystoreProperties.isNotEmpty()) {
            create("release") {
                storeFile = repository.resolve(keystoreProperties.getProperty("storeFile"))
                storePassword = keystoreProperties.getProperty("storePassword")
                keyAlias = keystoreProperties.getProperty("keyAlias")
                keyPassword = keystoreProperties.getProperty("keyPassword")
            }
        }
    }
    buildTypes {
        release {
            if (keystoreProperties.isNotEmpty()) {
                signingConfig = signingConfigs.getByName("release")
            }
        }
    }
    buildFeatures { compose = true; buildConfig = true }
    compileOptions { sourceCompatibility = JavaVersion.VERSION_17; targetCompatibility = JavaVersion.VERSION_17 }
}
dependencies {
    implementation("androidx.navigation3:navigation3-runtime:1.2.2")
    implementation("androidx.navigation3:navigation3-ui:1.2.2")
    implementation("androidx.activity:activity-compose:1.12.2")
    implementation("androidx.compose.material3:material3:1.5.0")
    implementation("androidx.compose.foundation:foundation:1.10.0")
    implementation("androidx.compose.ui:ui:1.10.0")
    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-android:1.10.2")
}

val generatedLibs = layout.buildDirectory.dir("generated/rust/jniLibs")
val sdkRoot = androidComponents.sdkComponents.sdkDirectory
val compileRust = tasks.register<Exec>("compileRust") {
    workingDir(repository)
    inputs.files(fileTree(repository) {
        include("Cargo.toml", "Cargo.lock", "tools/build-android.ps1",
            "crates/*/src/**/*.rs", "crates/*/build.rs", "crates/*/Cargo.toml",
            "crates/sdk/declarations.md",
            "games/lastwar/src/**/*.rs", "games/lastwar/build.rs", "games/lastwar/Cargo.toml",
            "games/lastwar/resources/**", "apps/android/native/src/**",
            "apps/android/native/build.rs", "apps/android/native/Cargo.toml")
    })
    if (gradle.startParameter.isOffline) environment("CARGO_NET_OFFLINE", "true")
    outputs.dir(generatedLibs)
    commandLine("pwsh", "-NoProfile", "-File", "tools/build-android.ps1",
        "-Sdk", sdkRoot.get().asFile.absolutePath, "-Output", generatedLibs.get().asFile.absolutePath)
}
android.sourceSets["main"].jniLibs.directories.add(generatedLibs.get().asFile.absolutePath)
tasks.configureEach {
    if (name.startsWith("merge") && name.endsWith("JniLibFolders")) dependsOn(compileRust)
}
