import java.util.Properties

plugins {
    alias(libs.plugins.android.application)
    alias(libs.plugins.kotlin.compose)
}

val appVersion = Properties().apply {
    rootProject.file("version.properties").inputStream().use { load(it) }
}
val debugAbi = rootProject.extra["debugAbi"] as String
val releaseAbi = rootProject.extra["releaseAbi"] as String
val releaseCheckEnabled = providers.gradleProperty("fumoReleaseCheck").orElse("false").get().toBooleanStrict()

android {
    namespace = "org.furrysoftwarefoundation.fumokeyboard"
    compileSdk {
        version = release(37)
    }

    defaultConfig {
        applicationId = "org.furrysoftwarefoundation.fumokeyboard"
        minSdk = 34
        targetSdk = 37
        versionCode = providers.gradleProperty("fumoVersionCode").orNull?.toInt() ?: appVersion.getProperty("versionCode").toInt()
        versionName = providers.gradleProperty("fumoVersionName").orNull ?: appVersion.getProperty("versionName")

        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
    }
    testBuildType = if (releaseCheckEnabled) "releaseCheck" else "debug"

    buildTypes {
        debug {
            ndk { abiFilters += debugAbi }
        }
        release {
            // Each release is a complete standalone installer for one ABI.
            ndk { abiFilters += releaseAbi }
            optimization {
                enable = false
            }
        }
        if (releaseCheckEnabled) {
            create("releaseCheck") {
                initWith(getByName("release"))
                isDebuggable = false
                applicationIdSuffix = ".releasecheck"
                signingConfig = signingConfigs.getByName("debug")
                matchingFallbacks += "release"
            }
        }
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    buildFeatures {
        compose = true
    }
    androidResources { noCompress += listOf("dict", "pack") }
    sourceSets.getByName("main").assets.srcDir("../../ime-engine/licenses")
    sourceSets.getByName("main").assets.srcDir("../../ime-engine/data/language-packs")
    if (releaseCheckEnabled && providers.gradleProperty("fumoSpeechFixture").orNull == "true") {
        // Optional offline test files live only in the instrumentation APK.
        sourceSets.getByName("androidTest").assets.directories.add("build/speech-fixture")
    }
    if(releaseCheckEnabled) sourceSets.getByName("releaseCheck").apply {
        // Fixtures are confined to the isolated QA APK. Shipping release keeps
        // its original manifest and source inventory and remains non-debuggable.
        kotlin.srcDir("src/debug/java")
        res.srcDir("src/debug/res")
        manifest.srcFile("src/debug/AndroidManifest.xml")
    }
    // Direct-download APKs do not receive Play's transport compression. Android
    // extracts these once during installation, then loads normal mmap-backed
    // files; opening the keyboard never decompresses native libraries.
    packaging.jniLibs.useLegacyPackaging = true
    packaging.jniLibs.excludes += setOf("**/libQnnDsp*.so", "**/libQnnGpu.so")
}

androidComponents {
    val nativeSourceFiles = files(
        rootProject.file("../ime-engine/Cargo.toml"), rootProject.file("../ime-engine/Cargo.lock"),
        rootProject.file("ime-bridge/build.gradle.kts"), rootProject.file("build.gradle.kts"),
        file("build.gradle.kts"), rootProject.file("gradle/libs.versions.toml"),
        rootProject.file("gradle.properties"), rootProject.file("settings.gradle.kts"),
        rootProject.file("../utils/build_prediction.py"),
        rootProject.file("../utils/build_moonshine.py"),
        fileTree(rootProject.file("ime-bridge/src/main/cpp/rwkv")),
        fileTree(rootProject.file("ime-bridge/src/main/cpp/moonshine")),
        // Required fixed encoder graphs/shared weights are ordinary checked-in
        // assets. Replacing them must invalidate AGP's complete APK inventory
        // just like a native payload replacement; no conversion runs in Gradle.
        fileTree("src/main/assets/speech-qnn"),
        rootProject.file("../ime-engine/data/language-packs/catalog.json"),
        fileTree(rootProject.file("../ime-engine")) {
            include("src/**", "crates/**/src/**", "crates/**/assets/**", "crates/**/Cargo.toml", "crates/**/build.rs", "data/**", "vendor/**")
            exclude("**/target/**", "**/.git/**", "**/__pycache__/**", "**/*.md")
        },
    )
    onVariants { variant ->
        val packageTask = "package" + variant.name.replaceFirstChar { it.uppercaseChar() }
        tasks.matching { it.name == packageTask }.configureEach {
            // A scalar input change makes Gradle request a complete packaging
            // action when native payloads change. AGP then recreates both its
            // archive and entry inventory together. Deleting only the APK in
            // doFirst is unsafe: incremental packaging omits unchanged entries.
            // Kotlin-only updates and no-op builds retain normal caching.
            // Source changes are already visible before dependent native build
            // tasks refresh their outputs in this invocation.
            inputs.property("nativeSourceRevision", providers.provider {
                nativeSourceFiles.files.filter { it.isFile }.sortedBy { it.path }
                    .joinToString(";") { "${it.path}:${it.length()}:${it.lastModified()}" }
            })
            inputs.property("nativeAbiConfiguration", if(variant.buildType=="debug")
                rootProject.extra["debugAbi"].toString() else rootProject.extra["releaseAbi"].toString())
        }
    }
}

dependencies {
    // Exactly one full ORT is shared by gesture and source-built Moonshine.
    // QNN is a plugin of that runtime, not a second ORT with the same SONAME.
    runtimeOnly("com.microsoft.onnxruntime:onnxruntime-android:1.29.0@aar")
    runtimeOnly("com.qualcomm.qti:onnxruntime-android-qnn:2.7.0@aar")
    runtimeOnly("com.qualcomm.qti:qnn-runtime:2.51.0@aar")
    implementation(libs.androidx.autofill)
    implementation(project(":keyboard-core"))
    implementation(project(":ime-bridge"))
    implementation(platform(libs.androidx.compose.bom))
    implementation(libs.androidx.activity.compose)
    implementation(libs.androidx.compose.material3)
    implementation(libs.androidx.compose.foundation)
    implementation(libs.androidx.compose.ui)
    implementation(libs.androidx.compose.ui.graphics)
    implementation(libs.androidx.compose.ui.tooling.preview)
    implementation(libs.androidx.core.ktx)
    implementation(libs.androidx.lifecycle.runtime.ktx)
    implementation(libs.androidx.lifecycle.viewmodel)
    implementation(libs.androidx.savedstate)
    implementation(libs.androidx.datastore.preferences)
    implementation(libs.kotlinx.coroutines.android)
    testImplementation(libs.junit)
    // The test editor runs in the test APK's own :editor process. Its
    // classloader cannot see the app's stdlib, which AGP normally deduplicates.
    val editorRuntime = configurations.detachedConfiguration(
        create("org.jetbrains.kotlin:kotlin-stdlib:${libs.versions.kotlin.get()}@jar")
    )
    androidTestRuntimeOnly(files(editorRuntime))
    androidTestImplementation(platform(libs.androidx.compose.bom))
    androidTestImplementation(libs.androidx.compose.ui.test.junit4)
    androidTestImplementation(libs.androidx.espresso.core)
    androidTestImplementation(libs.androidx.junit)
    androidTestImplementation(libs.androidx.test.runner)
    debugImplementation(libs.androidx.compose.ui.test.manifest)
    debugImplementation(libs.androidx.compose.ui.tooling)
}
