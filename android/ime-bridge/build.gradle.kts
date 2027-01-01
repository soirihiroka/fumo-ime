import java.util.Properties
import java.io.File
import java.io.IOException
import java.nio.file.Files
import java.nio.file.LinkOption
import java.nio.file.Path
import java.nio.file.StandardCopyOption

plugins { alias(libs.plugins.android.library) }

// Pure NIO helper: no extra buildSrc project or worker JVM on each iteration.
private object NativeLibraryStaging {
    data class Result(val linked: Int, val copied: Int, val unchanged: Int, val removed: Int)

    private fun tryLink(target: Path, source: Path): Boolean = try {
        Files.createLink(target, source)
        true
    } catch (_: UnsupportedOperationException) {
        false
    } catch (_: IOException) {
        false
    } catch (_: SecurityException) {
        false
    }

    fun stage(buildDirectory: File, destination: File, libraries: Map<String, File>): Result {
        val buildRoot = buildDirectory.canonicalFile.toPath()
        val requestedOutput = destination.toPath().toAbsolutePath().normalize()
        require(!Files.isSymbolicLink(requestedOutput)) { "Native staging root must not be a symlink: $destination" }
        val output = destination.canonicalFile.toPath()
        require(output != buildRoot && output.startsWith(buildRoot)) {
            "Native staging must remain inside its managed build directory: $destination"
        }
        // Validate all producers before deleting anything from the old staging.
        val selected = libraries.map { (relative, sourceFile) ->
            val target = output.resolve(relative).normalize()
            require(!Path.of(relative).isAbsolute && target != output && target.startsWith(output)) {
                "Invalid native staging path: $relative"
            }
            require(Files.isRegularFile(sourceFile.toPath())) { "Missing native producer output: $sourceFile" }
            val source = sourceFile.canonicalFile.toPath()
            require(source != target && !source.startsWith(output)) {
                "Native producer and staging paths must be separate: $sourceFile"
            }
            target to source
        }
        val expected = selected.map { it.first }.toSet()
        require(expected.size == selected.size) { "Duplicate native staging destination" }
        require(expected.none { path -> expected.any { other -> other != path && other.startsWith(path) } }) {
            "Native staging destinations must not overlap"
        }
        Files.createDirectories(output)
        var removed = 0
        // walk() does not follow symlinks; stale ABI links are unlinked, never traversed.
        Files.walk(output).use { entries ->
            entries.sorted(Comparator.reverseOrder()).forEach { path ->
                if (path != output) {
                    if (Files.isDirectory(path, LinkOption.NOFOLLOW_LINKS)) {
                        Files.newDirectoryStream(path).use { children ->
                            if (!children.iterator().hasNext()) Files.delete(path)
                        }
                    } else if (path !in expected) {
                        Files.delete(path)
                        removed++
                    }
                }
            }
        }
        var linked = 0
        var copied = 0
        var unchanged = 0
        for ((target, source) in selected) {
            if (Files.isRegularFile(target, LinkOption.NOFOLLOW_LINKS)) {
                // Same-inode staging never reads the model-bearing DSO. A
                // previous cross-filesystem/Windows copy also stays untouched
                // when attributes and actual bytes still match its producer.
                val same = Files.isSameFile(target, source) || (
                    Files.size(target) == Files.size(source) &&
                    Files.getLastModifiedTime(target) == Files.getLastModifiedTime(source) &&
                    Files.mismatch(target, source) == -1L
                )
                if (same) {
                    unchanged++
                    continue
                }
            }
            Files.createDirectories(target.parent)
            // Never copy over a previous hardlink: unlink first so a changed
            // producer/fallback cannot write through into another source file.
            Files.deleteIfExists(target)
            if (tryLink(target, source)) {
                linked++
            } else {
                Files.copy(source, target, StandardCopyOption.COPY_ATTRIBUTES)
                // Some JDKs truncate sub-microsecond timestamps during copy.
                Files.setLastModifiedTime(target, Files.getLastModifiedTime(source))
                copied++
            }
        }
        return Result(linked, copied, unchanged, removed)
    }
}

val localProperties = Properties().apply {
    val config = rootProject.file("local.properties")
    if (config.isFile) config.inputStream().use(::load)
}
val androidSdk = file(requireNotNull(
    localProperties.getProperty("sdk.dir") ?: providers.environmentVariable("ANDROID_HOME").orNull
        ?: providers.environmentVariable("ANDROID_SDK_ROOT").orNull
) { "Set sdk.dir in local.properties or ANDROID_HOME" })
val androidNdkVersion = "30.0.16248370"
val androidNdk = androidSdk.resolve("ndk/$androidNdkVersion")
val engine = rootProject.projectDir.parentFile.resolve("ime-engine")
val generator = rootProject.projectDir.parentFile.resolve("utils/uniffi-bindgen")
val debugAbi = rootProject.extra["debugAbi"] as String
val releaseAbi = rootProject.extra["releaseAbi"] as String

android {
    namespace = "org.furrysoftwarefoundation.fumokeyboard.bridge"
    compileSdk { version = release(37) }
    defaultConfig {
        minSdk = 34
    }
    buildTypes {
        debug {
            ndk { abiFilters += debugAbi }
        }
        release {
            ndk { abiFilters += releaseAbi }
        }
    }
}

androidComponents {
    onVariants { variant ->
        val variantName = variant.name.replaceFirstChar { it.uppercaseChar() }
        val abis = listOf(if (variant.buildType == "debug") debugAbi else releaseAbi)
        val outputPath = "generated/uniffi/${variant.name}"
        val rustOutput = layout.buildDirectory.dir("$outputPath/native")
        val nativeOutput = layout.buildDirectory.dir("$outputPath/jniLibs")
        val bindingOutput = layout.buildDirectory.dir("$outputPath/bindings")
        val renderBindings = layout.buildDirectory.dir("$outputPath/renderBindings")
        val kotlinOutput = layout.buildDirectory.dir("$outputPath/kotlin")
        val bindingExperiment = providers.gradleProperty("fumoBindingExperiment").orElse("compact").get()
        require(bindingExperiment in setOf("none", "compact", "trace", "omit")) {
            "fumoBindingExperiment must be none, compact, trace, or omit"
        }
        // Typed metadata retains future helpers for any actual async API.
        // Compact generation preserves every ABI check and callback vtable.
        val bindingFlags = buildList {
            if (bindingExperiment in setOf("trace", "omit")) add("--trace-init")
            if (bindingExperiment in setOf("compact", "omit")) add("--omit-unused-futures")
        }

        // Resolve one feature graph for the two DSOs. Separate Cargo runs make
        // speech's additive serde features rebuild the common input crates.
        val buildNative = tasks.register<Exec>("build${variantName}Native") {
            workingDir(engine)
            environment("ANDROID_NDK_HOME", androidNdk.absolutePath)
            // Keep rust-skia's source-build fallback target convention.
            environment("ANDROID_NDK", androidSdk.resolve("ndk/28.2.13676358").absolutePath)
            environment("RUSTFLAGS", "-C link-arg=-Wl,-z,max-page-size=16384")
            environment("CARGO_BUILD_JOBS", providers.environmentVariable("CARGO_BUILD_JOBS").getOrElse("8"))
            commandLine(
                listOf("cargo", "ndk", "--platform", "34") +
                    abis.flatMap { listOf("-t", it) } +
                    listOf(
                        "-o", rustOutput.get().asFile.absolutePath,
                        "build", "--release", "--locked", "-p", "ime-bindings", "-p", "ime-render",
                    )
            )
            inputs.property("abis", abis)
            inputs.property("ndkVersion", androidNdkVersion)
            inputs.property("skiaFallbackNdkVersion", "28.2.13676358")
            inputs.property("rustflags", "-C link-arg=-Wl,-z,max-page-size=16384")
            inputs.dir(engine.resolve("src"))
            inputs.files(fileTree(engine.resolve("crates")) {
                include("**/src/**", "**/assets/**", "**/Cargo.toml", "**/build.rs")
            })
            inputs.dir(engine.resolve("vendor"))
            inputs.files(fileTree(engine.resolve("data")) { exclude("**/*.md") })
            inputs.files(engine.resolve("Cargo.toml"), engine.resolve("Cargo.lock"))
            // qnn_assets.rs embeds this manifest from outside the Rust tree.
            // Run Cargo when it changes so APK assets and the native pin agree.
            inputs.file(rootProject.file("app/src/main/assets/speech-qnn/english-tiny-v1/manifest.json"))
            outputs.dir(rustOutput)
        }
        // Preserve existing direct build entry points without another Cargo run.
        tasks.register("build${variantName}Rust") {
            dependsOn(buildNative)
        }
        tasks.register("build${variantName}Renderer") {
            dependsOn(buildNative)
        }
        val predictionOutput = layout.buildDirectory.dir("$outputPath/prediction")
        val speechOutput = layout.buildDirectory.dir("$outputPath/speech")
        val speechTasks = abis.map { abi ->
            tasks.register<Exec>("build${variantName}Moonshine${abi.replace("-", "").replace("_", "")}") {
                val output = speechOutput.get().dir(abi).asFile
                commandLine("python3", rootProject.projectDir.parentFile.resolve("utils/build_moonshine.py"),
                    "--cache", layout.buildDirectory.dir("moonshine-source").get().asFile,
                    "--build", layout.buildDirectory.dir("moonshine-cmake/$abi").get().asFile,
                    "--ndk", androidNdk, "--abi", abi, "--output", output, "--jobs", "4")
                inputs.dir("src/main/cpp/moonshine")
                inputs.file(rootProject.projectDir.parentFile.resolve("utils/build_moonshine.py"))
                inputs.property("abi", abi)
                inputs.property("ndkVersion", androidNdkVersion)
                inputs.property("onnxRuntimeVersion", "1.29.0")
                outputs.files(output.resolve("libmoonshine.so"), output.resolve("libmoonshine-jni.so"))
            }
        }
        val predictionTasks = abis.map { abi ->
            tasks.register<Exec>("build${variantName}Prediction${abi.replace("-", "").replace("_", "")}") {
                val output = predictionOutput.get().file("$abi/librwkv.so").asFile
                commandLine("python3", rootProject.projectDir.parentFile.resolve("utils/build_prediction.py"),
                    "--source", projectDir.resolve("src/main/cpp/rwkv"),
                    "--build", layout.buildDirectory.dir("prediction-cmake/$abi").get().asFile,
                    "--ndk", androidNdk, "--abi", abi, "--output", output)
                inputs.dir("src/main/cpp/rwkv")
                inputs.file(rootProject.projectDir.parentFile.resolve("utils/build_prediction.py"))
                inputs.property("abi", abi)
                inputs.property("ndkVersion", androidNdkVersion)
                outputs.file(output)
            }
        }
        // cargo-ndk also copies dependency cdylibs. Keep an explicit five-file
        // allowlist per ABI; never expose its raw directory (libime_engine.so).
        val nativeLibraries = buildMap {
            for (abi in abis) {
                put("$abi/libime_bindings.so", rustOutput.get().file("$abi/libime_bindings.so").asFile)
                put("$abi/libime_render.so", rustOutput.get().file("$abi/libime_render.so").asFile)
                put("$abi/librwkv.so", predictionOutput.get().file("$abi/librwkv.so").asFile)
                put("$abi/libmoonshine.so", speechOutput.get().file("$abi/libmoonshine.so").asFile)
                put("$abi/libmoonshine-jni.so", speechOutput.get().file("$abi/libmoonshine-jni.so").asFile)
            }
        }
        val managedBuildDirectory = layout.buildDirectory.get().asFile
        val stagedNativeDirectory = nativeOutput.get().asFile
        val prepareNativeLibraries = tasks.register("prepare${variantName}NativeLibraries") {
            dependsOn(buildNative, predictionTasks, speechTasks)
            inputs.property("abis", abis)
            inputs.property("libraryPaths", nativeLibraries.keys.toList())
            inputs.files(nativeLibraries.values).withPathSensitivity(PathSensitivity.ABSOLUTE)
            outputs.dir(nativeOutput)
            doLast {
                val staged = NativeLibraryStaging.stage(managedBuildDirectory, stagedNativeDirectory, nativeLibraries)
                logger.info("Native staging: ${staged.linked} linked, ${staged.copied} copied, ${staged.unchanged} unchanged, ${staged.removed} stale files removed")
            }
        }
        // Optimizing the build-time generator preserves byte-identical Kotlin
        // while avoiding debug-mode ELF/template work on the model-bearing DSO.
        val bindingToolTarget = engine.resolve("target/bindgen-tools-release")
        val generateRenderBindings = tasks.register<Exec>("generate${variantName}RenderBindings") {
            dependsOn(buildNative)
            workingDir(engine)
            val bindingLibrary = rustOutput.get().file("${abis.first()}/libime_render.so").asFile
            if (bindingExperiment == "none") {
                commandLine("cargo", "run", "--release", "--manifest-path", generator.resolve("Cargo.toml"), "--locked", "--target-dir", bindingToolTarget, "--",
                    "generate", "--library", bindingLibrary, "--language", "kotlin", "--out-dir", renderBindings.get().asFile,
                    "--config", projectDir.resolve("uniffi.toml"), "--no-format")
            } else {
                commandLine(listOf("cargo", "run", "--release", "--manifest-path", generator.resolve("Cargo.toml"),
                    "--locked", "--features", "kotlin-experiment", "--target-dir", bindingToolTarget, "--",
                    "kotlin-experiment", bindingLibrary, "--out-dir", renderBindings.get().asFile,
                    "--config", projectDir.resolve("uniffi.toml")) + bindingFlags)
            }
            inputs.property("bindingExperiment", bindingExperiment)
            inputs.property("bindingToolProfile", "release")
            inputs.file(bindingLibrary)
            inputs.dir(generator.resolve("src"))
            inputs.files(generator.resolve("Cargo.toml"), generator.resolve("Cargo.lock"), file("uniffi.toml"))
            outputs.dir(renderBindings)
            doFirst { renderBindings.get().asFile.deleteRecursively() }
        }
        val generateBindings = tasks.register<Exec>("generate${variantName}Bindings") {
            dependsOn(buildNative)
            workingDir(engine)
            val bindingLibrary = rustOutput.get().file("${abis.first()}/libime_bindings.so").asFile
            if (bindingExperiment == "none") {
                commandLine(
                    "cargo", "run", "--release", "--manifest-path", generator.resolve("Cargo.toml"), "--locked", "--target-dir", bindingToolTarget, "--",
                    "generate", "--library", bindingLibrary,
                    "--language", "kotlin", "--out-dir", bindingOutput.get().asFile,
                    "--config", projectDir.resolve("uniffi.toml"), "--no-format",
                )
            } else {
                commandLine(listOf("cargo", "run", "--release", "--manifest-path", generator.resolve("Cargo.toml"),
                    "--locked", "--features", "kotlin-experiment", "--target-dir", bindingToolTarget, "--",
                    "kotlin-experiment", bindingLibrary, "--out-dir", bindingOutput.get().asFile,
                    "--config", projectDir.resolve("uniffi.toml")) + bindingFlags)
            }
            inputs.property("bindingExperiment", bindingExperiment)
            inputs.property("bindingToolProfile", "release")
            inputs.file(bindingLibrary)
            inputs.dir(generator.resolve("src"))
            inputs.files(generator.resolve("Cargo.toml"), generator.resolve("Cargo.lock"), file("uniffi.toml"))
            outputs.dir(bindingOutput)
            val generatedDirectory = bindingOutput.get().asFile
            doFirst { generatedDirectory.deleteRecursively() }
        }
        // Native implementation changes usually leave the API unchanged. Sync
        // preserves identical Kotlin files, keeping Kotlin/D8 work up-to-date.
        val syncBindings = tasks.register<Sync>("sync${variantName}Bindings") {
            dependsOn(generateBindings, generateRenderBindings)
            from(bindingOutput)
            // Common engine/core types bind to the primary DSO exactly once.
            // The render component imports those types and owns its own DSO.
            from(renderBindings) { include("uniffi/ime_render/**", "uniffi/ime_layout/**") }
            into(kotlinOutput)
        }
        variant.sources.java?.addStaticSourceDirectory(kotlinOutput.get().asFile.absolutePath)
        variant.sources.jniLibs?.addStaticSourceDirectory(nativeOutput.get().asFile.absolutePath)
        tasks.matching { it.name == "pre${variantName}Build" }.configureEach {
            dependsOn(syncBindings, prepareNativeLibraries)
        }
    }
}

dependencies {
    implementation(project(":keyboard-core"))
    implementation(libs.kotlinx.coroutines.android)
    implementation("net.java.dev.jna:jna:5.19.1@aar")
    implementation("androidx.annotation:annotation:1.10.0")
    testImplementation(libs.junit)
}
