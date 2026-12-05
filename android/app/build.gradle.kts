plugins {
    id("com.android.application")
}

android {
    namespace = "com.bibleown.mobile"
    compileSdk = 35

    defaultConfig {
        applicationId = "com.bibleown.mobile"
        minSdk = 26
        targetSdk = 35
        versionCode = 1
        versionName = "0.1.0"

        ndk {
            abiFilters += listOf("arm64-v8a", "x86_64")
        }
        manifestPlaceholders["nativeLibraryName"] = "bibleown_android"
    }

    buildTypes {
        debug {
            isDebuggable = true
            isJniDebuggable = true
        }
        release {
            isMinifyEnabled = false
            // Development releases remain directly installable. A Play Store
            // build should replace this with a private release keystore.
            signingConfig = signingConfigs.getByName("debug")
            proguardFiles(
                getDefaultProguardFile("proguard-android-optimize.txt"),
                "proguard-rules.pro",
            )
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    sourceSets.getByName("main") {
        jniLibs.srcDirs("src/main/jniLibs")
    }

    packaging {
        jniLibs {
            useLegacyPackaging = true
        }
    }

    lint {
        abortOnError = true
        // Local release APKs are debug-signed performance builds. On this
        // Windows host AGP's vital-lint worker is terminated externally and
        // leaves Gradle waiting forever, so keep lint as an explicit CI/Play
        // task instead of blocking local packaging.
        checkReleaseBuilds = false
    }
}

