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
        versionCode = 6
        versionName = "0.1.3"

        ndk {
            // Only package the library built for this flavor, even if another
            // architecture from a previous build is still in jniLibs.
            abiFilters += providers.gradleProperty("bibleAbi").orNull?.let { listOf(it) }
                ?: listOf("arm64-v8a", "x86_64")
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
            // scripts/build-android.ps1 signs the unsigned APK with apksigner.
            isDebuggable = false
            isJniDebuggable = false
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
        // On this Windows host AGP's vital-lint worker is terminated externally and
        // leaves Gradle waiting forever, so keep lint as an explicit CI/Play
        // task instead of blocking local packaging.
        checkReleaseBuilds = false
    }
}

