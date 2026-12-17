plugins {
    id("com.android.application") version "8.11.2"
    id("org.jetbrains.kotlin.android") version "2.2.20"
    id("org.jetbrains.kotlin.plugin.compose") version "2.2.20"
}

val prepareAssets by tasks.registering(Exec::class) {
    inputs.file("tools/assets.go")
    outputs.dir(layout.buildDirectory.dir("generated/mushaf"))
    commandLine("go", "run", "tools/assets.go")
}

android {
    namespace = "com.sharno.hifz"
    compileSdk = 36

    defaultConfig {
        applicationId = "com.sharno.hifz"
        minSdk = 26
        targetSdk = 36
        versionCode = providers.gradleProperty("hifzVersionCode").getOrElse("1").toInt()
        versionName = providers.gradleProperty("hifzVersionName").getOrElse("0.1.0")
        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
        ndk.abiFilters += providers.gradleProperty("abi").getOrElse("arm64-v8a")
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    buildFeatures { compose = true }
    sourceSets["main"].assets.srcDir(prepareAssets)
}

dependencies {
    implementation("dev.tilawa:tilawa-android:2.5.1")
    // ORT 1.32 hits SIGILL during session creation on the arm64 API 35 emulator.
    implementation("com.microsoft.onnxruntime:onnxruntime-android") { version { strictly("1.24.3") } }
    implementation("androidx.activity:activity-compose:1.11.0")
    implementation("androidx.lifecycle:lifecycle-viewmodel-compose:2.9.4")
    implementation(platform("androidx.compose:compose-bom:2025.11.01"))
    implementation("androidx.compose.material3:material3")
    implementation("androidx.compose.material:material-icons-core")
    testImplementation("junit:junit:4.13.2")
    androidTestImplementation("androidx.test.ext:junit:1.3.0")
    androidTestImplementation("androidx.test:runner:1.7.0")
}

tasks.named("preBuild") { dependsOn(prepareAssets) }

val prepareClip by tasks.registering(Exec::class) {
    inputs.file("tools/assets.go")
    outputs.dir(layout.buildDirectory.dir("generated/clip"))
    commandLine("go", "run", "tools/assets.go", "-test-clip")
}
android.sourceSets["androidTest"].assets.srcDir(prepareClip)
tasks.matching { it.name == "preDebugAndroidTestBuild" }.configureEach { dependsOn(prepareClip) }
