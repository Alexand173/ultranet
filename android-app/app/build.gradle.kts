plugins {
    alias(libs.plugins.android.application)
    alias(libs.plugins.kotlin.compose)
}

// Production signing comes from the environment, never from the tree. All four values are required for the release
// variant to be signed at all: a partial set counts as none, so a half-configured shell cannot produce an APK.
val releaseStoreFilePath = System.getenv("ANDROID_RELEASE_STORE_FILE")
val releaseStorePasswordValue = System.getenv("ANDROID_RELEASE_STORE_PASSWORD")
val releaseKeyAliasValue = System.getenv("ANDROID_RELEASE_KEY_ALIAS")
val releaseKeyPasswordValue = System.getenv("ANDROID_RELEASE_KEY_PASSWORD")
val releaseSigningConfigured =
    listOf(releaseStoreFilePath, releaseStorePasswordValue, releaseKeyAliasValue, releaseKeyPasswordValue)
        .none { it.isNullOrBlank() }

// A release artefact is never debug-signed by default. The local UI walk still needs a release variant signed with the
// debug key (it installs in place of the debug build and is AOT-compiled at install time), so that case has to be
// asked for by name.
val allowDebugSignedRelease =
    System.getenv("ANDROID_RELEASE_ALLOW_DEBUG_SIGNING")?.lowercase() in setOf("1", "true", "yes")

android {
    namespace = "cc.ultranet.ultraverse"
    compileSdk = 37

    defaultConfig {
        applicationId = "cc.ultranet.ultraverse"
        minSdk = 23
        targetSdk = 36
        // 2 / 0.2.0 is the first build signed with the production key. A debug-signed install cannot be
        // upgraded in place over it: same applicationId, different signing identity, so the platform
        // refuses the update and the stored wallet must be backed up and re-imported first.
        versionCode = 2
        versionName = "0.2.0"
        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
        ndk {
            abiFilters += listOf("arm64-v8a", "x86_64")
        }
    }

    externalNativeBuild {
        cmake {
            path = file("src/main/cpp/CMakeLists.txt")
            version = "3.31.6"
        }
    }

    // A debug build is always interpreted: ART caps the compiler filter for debuggable apps, so
    // `pm compile -m speed` is a no-op and first composition costs ~30 s of main-thread CPU plus
    // ~30 s of JIT on a software-rendered emulator. That is enough for the CPU-starved SystemUI to
    // ANR and for `am start -W` / ActivityScenario to time out. With ANDROID_RELEASE_ALLOW_DEBUG_SIGNING set, the
    // release variant is signed with the debug key so it installs in place of the debug build (same applicationId,
    // same data, so the stored wallet survives), and it is not debuggable, so the platform AOT-compiles it at install
    // time. That is the local UI-walk build; keep the debug build for tests and debugging.
    // The four ANDROID_RELEASE_* variables read above are what sign a release: with them `assembleRelease` produces a
    // distributable, v1-v4 signed APK. Without them the release variant is left unsigned and the three tasks that
    // package it — `assembleRelease`, `packageRelease`, `bundleRelease` — fail; a debug-signed release exists only when
    // ANDROID_RELEASE_ALLOW_DEBUG_SIGNING is set.
    signingConfigs {
        create("release") {
            if (releaseSigningConfigured) {
                storeFile = file(releaseStoreFilePath!!)
                storePassword = releaseStorePasswordValue
                keyAlias = releaseKeyAliasValue
                keyPassword = releaseKeyPasswordValue
                enableV1Signing = true
                enableV2Signing = true
                enableV3Signing = true
                enableV4Signing = true
            }
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = false
            signingConfig = when {
                releaseSigningConfigured -> signingConfigs.getByName("release")
                allowDebugSignedRelease -> {
                    logger.warn(
                        "ANDROID_RELEASE_ALLOW_DEBUG_SIGNING is set: the release variant is debug-signed for a local " +
                            "UI walk and must not be distributed.",
                    )
                    signingConfigs.getByName("debug")
                }
                else -> null
            }
        }
    }

    buildFeatures {
        compose = true
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    testOptions {
        unitTests.isIncludeAndroidResources = true
    }
}

// Nothing packages a release artefact without a release key, unless the debug signing was asked for by name: an APK
// signed with the debug key is not a release, so the build refuses here instead of at the distribution step.
gradle.taskGraph.whenReady {
    val packagingRelease = allTasks.any { it.name in setOf("assembleRelease", "packageRelease", "bundleRelease") }
    if (packagingRelease && !releaseSigningConfigured && !allowDebugSignedRelease) {
        throw GradleException(
            "Release signing is not configured: set ANDROID_RELEASE_STORE_FILE, ANDROID_RELEASE_STORE_PASSWORD, " +
                "ANDROID_RELEASE_KEY_ALIAS and ANDROID_RELEASE_KEY_PASSWORD. To build a debug-signed release for a " +
                "local UI walk, set ANDROID_RELEASE_ALLOW_DEBUG_SIGNING=1 as well.",
        )
    }
}

kotlin {
    compilerOptions {
        jvmTarget.set(org.jetbrains.kotlin.gradle.dsl.JvmTarget.JVM_17)
    }
}

dependencies {
    implementation(libs.androidx.core.ktx)
    implementation(libs.androidx.lifecycle.runtime.compose)
    implementation(libs.androidx.activity.compose)
    implementation(platform(libs.androidx.compose.bom))
    implementation(libs.androidx.compose.ui)
    implementation(libs.androidx.compose.ui.graphics)
    implementation(libs.androidx.compose.ui.tooling.preview)
    implementation(libs.androidx.compose.material3)
    implementation(libs.androidx.compose.material.icons.extended)

    // CameraX + ML Kit barcode scanning power the in-app QR reader on the Pay screen.
    // The barcode model is bundled in the APK, so scanning works without Play Services.
    implementation(libs.androidx.camera.core)
    implementation(libs.androidx.camera.camera2)
    implementation(libs.androidx.camera.lifecycle)
    implementation(libs.androidx.camera.view)
    implementation(libs.mlkit.barcode.scanning)
    // Encoding the receive QR is arithmetic, not camera work: zxing's core is pure Java, so the
    // Profile screen can draw the code without a second scanner dependency.
    implementation(libs.zxing.core)

    // JVM tests for the logic that has no business needing a device: payload admission, node
    // address validation, and the idle-session policy.
    testImplementation("junit:junit:4.13.2")
    // Android's org.json is a throwaway stub on the JVM; a real implementation lets the prepared
    // payload parser be tested as written instead of around the stub.
    testImplementation("org.json:json:20240303")

    debugImplementation(libs.androidx.compose.ui.test.manifest)
    androidTestImplementation(platform(libs.androidx.compose.bom))
    androidTestImplementation(libs.androidx.compose.ui.test.junit4)
    androidTestImplementation(libs.androidx.test.runner)
    androidTestImplementation(libs.androidx.test.ext.junit)
}
