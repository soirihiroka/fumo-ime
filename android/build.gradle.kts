// Top-level build file where you can add configuration options common to all sub-projects/modules.
plugins {
    alias(libs.plugins.android.application) apply false
    alias(libs.plugins.android.library) apply false
    alias(libs.plugins.kotlin.compose) apply false
}

val supportedAbis = listOf("arm64-v8a", "x86_64")
val debugAbi = providers.gradleProperty("debugAbi")
    .orElse(providers.gradleProperty("android.injected.build.abi").map { value ->
        val deviceAbis = value.split(',').map(String::trim)
        deviceAbis.firstOrNull { it in supportedAbis } ?: deviceAbis.first()
    })
    .orElse("arm64-v8a")
    .get()
require(debugAbi in supportedAbis) {
    "Unsupported debug ABI '$debugAbi'. Use -PdebugAbi=arm64-v8a or -PdebugAbi=x86_64."
}
extra["supportedAbis"] = supportedAbis
extra["debugAbi"] = debugAbi
val releaseAbi = providers.gradleProperty("fumoReleaseAbi").orElse("arm64-v8a").get()
require(releaseAbi in supportedAbis) { "Unsupported release ABI '$releaseAbi'." }
extra["releaseAbi"] = releaseAbi
