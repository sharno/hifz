plugins {
    id("com.android.application") version "8.11.2"
    id("org.jetbrains.kotlin.android") version "2.2.20"
}

val abi = providers.gradleProperty("abi").getOrElse("arm64-v8a")

fun generate(name: String, command: String, directory: String) = tasks.register<Exec>(name) {
    inputs.files("rust-toolchain.toml", "Cargo.lock", "Cargo.toml", "tools", "book", "src/main/assets/names.txt")
    outputs.dir(layout.buildDirectory.dir("generated/$directory"))
    commandLine("cargo", "run", "--locked", "-p", "xtask", "--", command)
}

val prepareAssets = generate("prepareAssets", "assets", "book")
val prepareHost = generate("prepareHost", "host", "rune")
val prepareClip = generate("prepareClip", "clip", "clip")
val nativeLibrary by tasks.registering(Exec::class) {
    inputs.files("rust-toolchain.toml", "Cargo.lock", "Cargo.toml", "book", fileTree("src") { include("**/*.rs") })
    inputs.property("abi", abi)
    outputs.dir(layout.buildDirectory.dir("generated/jniLibs/$abi"))
    commandLine("cargo", "ndk", "-P", "26", "-t", abi, "-o", "build/generated/jniLibs",
        "build", "--locked", "--lib", "--release")
}

android {
    namespace = "com.sharno.hifz"
    compileSdk = 36
    ndkVersion = "28.2.13676358"

    defaultConfig {
        applicationId = "com.sharno.hifz"
        minSdk = 26
        targetSdk = 36
        versionCode = providers.gradleProperty("hifzVersionCode").getOrElse("1").toInt()
        versionName = providers.gradleProperty("hifzVersionName").getOrElse("0.1.0")
        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
        ndk.abiFilters += abi
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    sourceSets["main"].apply {
        assets.srcDir(prepareAssets)
        java.srcDir("build/generated/rune")
        jniLibs.srcDir("build/generated/jniLibs")
    }
    sourceSets["androidTest"].assets.srcDir(prepareClip)
}

dependencies {
    implementation("dev.tilawa:tilawa-android:2.5.1")
    // ORT 1.32 hits SIGILL during session creation on the arm64 API 35 emulator.
    implementation("com.microsoft.onnxruntime:onnxruntime-android") { version { strictly("1.24.3") } }
    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-android:1.10.2")
    androidTestImplementation("androidx.test.ext:junit:1.3.0")
    androidTestImplementation("androidx.test:runner:1.7.0")
}

tasks.named("preBuild") { dependsOn(prepareAssets, prepareHost, nativeLibrary) }
tasks.matching { it.name == "preDebugAndroidTestBuild" }.configureEach { dependsOn(prepareClip) }
