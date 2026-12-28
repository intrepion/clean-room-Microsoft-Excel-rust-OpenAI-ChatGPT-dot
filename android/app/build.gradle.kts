import org.gradle.api.file.DirectoryProperty
import org.gradle.api.tasks.OutputDirectory

plugins {
    id("com.android.application")
}

android {
    namespace = "com.intrepion.cellweave"
    compileSdk {
        version = release(37) { minorApiLevel = 0 }
    }
    buildToolsVersion = "37.0.0"
    ndkVersion = "30.0.16248370"

    defaultConfig {
        applicationId = "com.intrepion.cellweave"
        minSdk = 28
        targetSdk = 37
        versionCode = 2
        versionName = "0.2.0"
        ndk.abiFilters.addAll(listOf("arm64-v8a", "x86_64"))
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    signingConfigs {
        getByName("debug") {
            // Generated privately by build.sh; never a production identity.
            storeFile = rootProject.file(".local/qa-signing/debug.keystore")
            storePassword = "android"
            keyAlias = "androiddebugkey"
            keyPassword = "android"
        }
    }
    buildTypes {
        getByName("release") {
            isMinifyEnabled = false
            signingConfig = null
        }
    }
    // Uncompressed native libraries are page-aligned by modern AGP.
    packaging.jniLibs.useLegacyPackaging = false
}

abstract class GeneratedFiles : Exec() {
    @get:OutputDirectory
    abstract val directory: DirectoryProperty
}

val buildRustJni = tasks.register<GeneratedFiles>("buildRustJni") {
    directory.set(layout.buildDirectory.dir("rust-jni"))
    workingDir(rootProject.projectDir.parentFile)
    commandLine("bash", "android/build-native.sh", directory.get().asFile.absolutePath)
    inputs.dir(rootProject.file("../crates"))
    inputs.files(rootProject.file("../Cargo.toml"), rootProject.file("../Cargo.lock"), rootProject.file("../rust-toolchain.toml"),
        rootProject.file("build-native.sh"), project.file("src/main/cpp/cellweave_jni.c"))
}
val prepareNotices = tasks.register<GeneratedFiles>("prepareNotices") {
    directory.set(layout.buildDirectory.dir("notices"))
    workingDir(rootProject.projectDir.parentFile)
    dependsOn(buildRustJni)
    commandLine("python3", "android/notices.py", directory.get().asFile.absolutePath)
    inputs.files(rootProject.file("../LICENSE"), rootProject.file("../Cargo.lock"), rootProject.file("notices.py"))
    inputs.dir(rootProject.file("licenses"))
}
androidComponents.onVariants { variant ->
    variant.sources.jniLibs?.addGeneratedSourceDirectory(buildRustJni, GeneratedFiles::directory)
    variant.sources.assets?.addGeneratedSourceDirectory(prepareNotices, GeneratedFiles::directory)
}

dependencies {
    // Matches the stable AGP 9.5.3 built-in compiler's runtime dependency.
    implementation("org.jetbrains.kotlin:kotlin-stdlib:2.2.10")
}
