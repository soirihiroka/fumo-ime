private fun fixtureAssets(): Map<String, ByteArray> = linkedMapOf(
    "manifest.json" to "{\"pinned\":true}".toByteArray(),
    "encoder-b64.onnx" to ByteArray(8192) { (it * 7).toByte() },
    "encoder-weights.bin" to ByteArray(131072) { (it * 13).toByte() },
)

fun main(args: Array<String>) {
    val work = File(args[0])
    val values = fixtureAssets()
    val specs = values.map { (name, bytes) ->
        EncoderAssetPublication.Asset(name, bytes.size.toLong(), EncoderAssetPublication.sha256(bytes))
    }
    if (args.getOrNull(1) == "child") {
        val marker = File(work, "opened-${ProcessHandle.current().pid()}.txt")
        EncoderAssetPublication.publish(File(work, "multiprocess"), "key", specs) { name ->
            marker.appendText(name + "\n")
            values.getValue(name).inputStream()
        }
        return
    }
    val model = File(work, "source-model/encoder.ort").apply { parentFile.mkdirs(); writeText("preserve existing model") }
    val modelHash = EncoderAssetPublication.sha256(model)
    val root = File(work, "cache")
    val currentKey = "ort-1.29.0-" + EncoderAssetPublication.sha256(values.getValue("manifest.json"))
    var opened = 0
    fun prepare() = EncoderAssetPublication.publish(root, currentKey, specs) { name ->
        opened++
        values.getValue(name).inputStream()
    }
    val target = prepare()
    check(opened == values.size)
    val times = specs.associate { it.name to Files.getLastModifiedTime(File(target, it.name).toPath()) }
    val keys = specs.associate { it.name to Files.readAttributes(File(target, it.name).toPath(), java.nio.file.attribute.BasicFileAttributes::class.java).fileKey() }
    EncoderAssetPublication.publish(root, currentKey, specs) { error("Healthy cache must not copy assets") }
    check(specs.all { times[it.name] == Files.getLastModifiedTime(File(target, it.name).toPath()) })
    check(specs.all { keys[it.name] == Files.readAttributes(File(target, it.name).toPath(), java.nio.file.attribute.BasicFileAttributes::class.java).fileKey() })

    // Same size corruption must be caught by SHA, not accepted by metadata.
    val weight = File(target, "encoder-weights.bin")
    check(weight.setWritable(true))
    RandomAccessFile(weight, "rw").use { it.writeByte(123) }
    prepare()
    check(opened == values.size * 2)
    check(EncoderAssetPublication.sha256(weight) == specs.single { it.name == weight.name }.sha256)

    val failure = runCatching {
        EncoderAssetPublication.publish(root, "failed", specs) { "invalid".byteInputStream() }
    }
    check(failure.isFailure && !File(root, "failed").exists())
    check(root.listFiles().orEmpty().none { it.name.startsWith(".partial-") || it.name.startsWith(".invalid-") })
    check(EncoderAssetPublication.sha256(model) == modelHash)

    // A corrupt inner link never follows or changes the unrelated target.
    val outside = File(work, "outside.onnx").apply { writeBytes(values.getValue("encoder-b64.onnx")) }
    val graph = File(target, "encoder-b64.onnx")
    Files.delete(graph.toPath())
    Files.createSymbolicLink(graph.toPath(), outside.toPath())
    prepare()
    check(!Files.isSymbolicLink(graph.toPath()) && outside.readBytes().contentEquals(values.getValue(graph.name)))
    val outsideDirectory = File(work, "outside-directory").apply { mkdir() }
    File(outsideDirectory, "user-data").writeText("untouched")
    val linked = File(root, "linked")
    Files.createSymbolicLink(linked.toPath(), outsideDirectory.toPath())
    EncoderAssetPublication.publish(root, "linked", specs) { values.getValue(it).inputStream() }
    check(File(outsideDirectory, "user-data").readText() == "untouched" && !Files.isSymbolicLink(linked.toPath()))

    fun previousVersion(version: String, digest: String = EncoderAssetPublication.sha256(values.getValue("manifest.json"))): File {
        val old = File(root, "ort-$version-$digest").apply { mkdir() }
        values.forEach { (name, bytes) -> File(old, name).writeBytes(bytes) }
        return old
    }
    val ownedOld = previousVersion("1.28.0")
    val unknownExtra = previousVersion("1.27.0").apply { File(this, "user-data").writeText("keep") }
    val invalidIdentity = previousVersion("1.26.0", "0".repeat(64))
    val unknown = File(root, "unknown-cache").apply { mkdir(); File(this, "keep").writeText("keep") }
    prepare()
    check(!ownedOld.exists() && target.isDirectory)
    check(File(unknownExtra, "user-data").readText() == "keep" && invalidIdentity.isDirectory)
    check(File(unknown, "keep").readText() == "keep")

    val invalidSpecs = listOf(EncoderAssetPublication.Asset("../encoder.ort", 1, "0".repeat(64)))
    check(runCatching { EncoderAssetPublication.publish(root, "unsafe", invalidSpecs) { error("Must reject before opening") } }.isFailure)
    check(runCatching { EncoderAssetPublication.publish(root, "..", specs) { error("Must reject key") } }.isFailure)
    val linkedRoot = File(work, "linked-root")
    Files.createSymbolicLink(linkedRoot.toPath(), outsideDirectory.toPath())
    check(runCatching { EncoderAssetPublication.publish(linkedRoot, "key", specs) { error("Must reject root link") } }.isFailure)

    val concurrentOpens = java.util.concurrent.atomic.AtomicInteger()
    val pool = java.util.concurrent.Executors.newFixedThreadPool(6)
    try {
        val tasks = (0 until 6).map {
            pool.submit<File> {
                EncoderAssetPublication.publish(root, "concurrent", specs) { name ->
                    concurrentOpens.incrementAndGet()
                    values.getValue(name).inputStream()
                }
            }
        }
        check(tasks.map { it.get() }.distinct().size == 1 && concurrentOpens.get() == values.size)
    } finally { pool.shutdown() }

    val java = File(System.getProperty("java.home"), "bin/java").absolutePath
    val children = (0 until 4).map {
        ProcessBuilder(java, "-cp", System.getProperty("java.class.path"), "QnnAssetsAuditKt", work.absolutePath, "child")
            .redirectErrorStream(true).start()
    }
    children.forEach { child ->
        val output = child.inputStream.bufferedReader().readText()
        check(child.waitFor() == 0) { output }
    }
    val childCopies = work.listFiles().orEmpty().filter { it.name.startsWith("opened-") }.sumOf { it.readLines().size }
    check(childCopies == values.size)
    println("FUNCTIONAL PASS: hash, corruption repair, atomic failure, no-op inode/mtime, source preservation, symlink/path rejection, thread/process concurrency, strictly owned old-version cleanup")
}
