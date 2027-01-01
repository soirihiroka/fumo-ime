// Appended to the exact NIO helper extracted from the Gradle script by the test runner.
fun digest(file: File): String {
    val md=MessageDigest.getInstance("SHA-256")
    file.inputStream().use { stream -> val buffer=ByteArray(1024*1024);while(true){val n=stream.read(buffer);if(n<0)break;md.update(buffer,0,n)} }
    return md.digest().joinToString(""){"%02x".format(it)}
}
fun expectFailure(block:()->Unit) {var failed=false;try{block()}catch(_:IllegalArgumentException){failed=true};check(failed)}
fun main(args:Array<String>) {
    val root=File(args[0]).canonicalFile
    check(root.isDirectory)
    val functional=File(root,"functional");functional.mkdirs()
    val source=File(functional,"sources");source.mkdirs()
    val fixture=File(source,"fixture.so");fixture.writeBytes(ByteArray(65536){(it%251).toByte()})
    Files.setLastModifiedTime(fixture.toPath(),FileTime.fromMillis(1577836800123))
    val output=File(functional,"jniLibs")
    val selected=linkedMapOf("arm64-v8a/libone.so" to fixture)
    val first=NativeLibraryStaging.stage(functional,output,selected)
    check(first.linked==1&&first.copied==0)
    val target=File(output,"arm64-v8a/libone.so")
    check(Files.isSameFile(target.toPath(),fixture.toPath()))
    val inode=Files.readAttributes(target.toPath(),BasicFileAttributes::class.java).fileKey()
    val mtime=Files.getLastModifiedTime(target.toPath())
    val again=NativeLibraryStaging.stage(functional,output,selected)
    check(again.unchanged==1&&again.linked==0&&again.copied==0)
    check(Files.readAttributes(target.toPath(),BasicFileAttributes::class.java).fileKey()==inode&&Files.getLastModifiedTime(target.toPath())==mtime)
    File(output,"arm64-v8a/libime_engine.so").writeText("stale forbidden library")
    File(output,"x86/stale.so").apply{parentFile.mkdirs();writeText("stale ABI")}
    val external=File(functional,"external");external.mkdirs();val sentinel=File(external,"keep.txt");sentinel.writeText("outside-managed-staging")
    Files.createSymbolicLink(File(output,"external-link").toPath(),external.toPath())
    val clean=NativeLibraryStaging.stage(functional,output,selected)
    check(clean.removed==3&&sentinel.readText()=="outside-managed-staging")
    check(output.walkTopDown().filter{it.isFile}.map{it.relativeTo(output).invariantSeparatorsPath}.toList()==listOf("arm64-v8a/libone.so"))
    val saved=digest(target);File(output,"old-extra.so").writeText("retain-on-producer-failure")
    expectFailure{NativeLibraryStaging.stage(functional,output,selected+ ("arm64-v8a/missing.so" to File(source,"missing.so")))}
    check(digest(target)==saved&&File(output,"old-extra.so").isFile)
    expectFailure{NativeLibraryStaging.stage(functional,output,mapOf("arm64-v8a/libone.so" to target))}
    expectFailure{NativeLibraryStaging.stage(functional,File(root,"outside-managed-functional"),selected)}
    expectFailure{NativeLibraryStaging.stage(functional,output,mapOf("../escape.so" to fixture))}
    expectFailure{NativeLibraryStaging.stage(functional,output,mapOf("a.so" to fixture,"x/../a.so" to fixture))}
    expectFailure{NativeLibraryStaging.stage(functional,output,mapOf("a.so" to fixture,"a.so/nested.so" to fixture))}
    check(File(output,"old-extra.so").readText()=="retain-on-producer-failure")
    val escaped=File(root,"outside-parent").apply{mkdirs()};File(escaped,"keep").writeText("outside-root")
    val parentLink=File(functional,"parent-link");Files.createSymbolicLink(parentLink.toPath(),escaped.toPath())
    expectFailure{NativeLibraryStaging.stage(functional,File(parentLink,"jniLibs"),selected)}
    check(File(escaped,"keep").readText()=="outside-root")
    val outputLink=File(functional,"output-link");Files.createSymbolicLink(outputLink.toPath(),output.toPath())
    expectFailure{NativeLibraryStaging.stage(functional,outputLink,selected)}
    // Existing selected destination symlink must be unlinked, never written through.
    Files.delete(target.toPath());Files.createSymbolicLink(target.toPath(),sentinel.toPath())
    NativeLibraryStaging.stage(functional,output,selected)
    check(!Files.isSymbolicLink(target.toPath())&&sentinel.readText()=="outside-managed-staging")
    // Likewise a selected ABI directory symlink must be replaced without touching its target.
    Files.delete(target.toPath());Files.delete(target.parentFile.toPath())
    Files.createSymbolicLink(target.parentFile.toPath(),source.toPath())
    NativeLibraryStaging.stage(functional,output,selected)
    check(!Files.isSymbolicLink(target.parentFile.toPath())&&digest(target)==digest(fixture))
    // Source symlinks preserve Sync's dereferenced-file semantics.
    val sourceLink=File(source,"linked-source.so");Files.createSymbolicLink(sourceLink.toPath(),fixture.toPath())
    NativeLibraryStaging.stage(functional,output,mapOf("arm64-v8a/libone.so" to sourceLink))
    check(!Files.isSymbolicLink(target.toPath())&&Files.isSameFile(target.toPath(),fixture.toPath()))
    // A producer atomically replaces its inode; staging must relink, not stay stale.
    val retained=File(source,"retained-old.so");Files.createLink(retained.toPath(),fixture.toPath())
    val replacement=File(source,"replacement.so");replacement.writeText("updated producer bytes")
    Files.move(replacement.toPath(),fixture.toPath(),StandardCopyOption.REPLACE_EXISTING,StandardCopyOption.ATOMIC_MOVE)
    NativeLibraryStaging.stage(functional,output,selected)
    check(target.readText()=="updated producer bytes"&&retained.length()==65536L)
    // Exercise cross-filesystem fallback where a second filesystem is available.
    val cross=Files.createTempDirectory("fumo-native-stage-cross-").toFile()
    try {
        if (Files.getFileStore(cross.toPath()) != Files.getFileStore(fixture.toPath())) {
            Files.setLastModifiedTime(fixture.toPath(), FileTime.from(1577836800123456789L, TimeUnit.NANOSECONDS))
            val fallback=NativeLibraryStaging.stage(cross,File(cross,"jniLibs"),selected)
            val copied=File(cross,"jniLibs/arm64-v8a/libone.so")
            check(fallback.copied==1&&fallback.linked==0&&!Files.isSameFile(copied.toPath(),fixture.toPath()))
            check(digest(copied)==digest(fixture)&&Files.getLastModifiedTime(copied.toPath())==Files.getLastModifiedTime(fixture.toPath()))
            val copyIdentity=Files.readAttributes(copied.toPath(),BasicFileAttributes::class.java).fileKey()
            val copyTime=Files.getLastModifiedTime(copied.toPath())
            val repeatedFallback=NativeLibraryStaging.stage(cross,File(cross,"jniLibs"),selected)
            check(repeatedFallback.unchanged==1&&repeatedFallback.copied==0)
            check(Files.readAttributes(copied.toPath(),BasicFileAttributes::class.java).fileKey()==copyIdentity)
            check(Files.getLastModifiedTime(copied.toPath())==copyTime)
            // A stale copy with spoofed matching size+mtime still needs a byte check.
            val poisoned=copied.readBytes();poisoned[0]=(poisoned[0].toInt() xor 1).toByte();copied.writeBytes(poisoned)
            Files.setLastModifiedTime(copied.toPath(),Files.getLastModifiedTime(fixture.toPath()))
            val repaired=NativeLibraryStaging.stage(cross,File(cross,"jniLibs"),selected)
            check(repaired.copied==1&&digest(copied)==digest(fixture))
        } else {
            println("SKIP cross-filesystem copy: temporary directory shares the build filesystem")
        }
    } finally {
        cross.deleteRecursively()
    }
    println("FUNCTIONAL PASS: stale/ABI pruning, no-op inode+mtime, selected and root symlink safety, source/destination separation, producer missing/replacement")
    if(args.size<2)return
    val bridge=File(args[1]);val abi="arm64-v8a"
    val real=linkedMapOf(
        "$abi/libime_bindings.so" to File(bridge,"native/$abi/libime_bindings.so"),
        "$abi/libime_render.so" to File(bridge,"native/$abi/libime_render.so"),
        "$abi/librwkv.so" to File(bridge,"prediction/$abi/librwkv.so"),
        "$abi/libmoonshine.so" to File(bridge,"speech/$abi/libmoonshine.so"),
        "$abi/libmoonshine-jni.so" to File(bridge,"speech/$abi/libmoonshine-jni.so"),
    )
    val before=real.mapValues{digest(it.value)}
    val copiedRoot=File(root,"benchmark-copy");copiedRoot.mkdirs()
    val copyStart=System.nanoTime()
    for((relative,input)in real){val dest=File(copiedRoot,relative);dest.parentFile.mkdirs();Files.copy(input.toPath(),dest.toPath(),StandardCopyOption.COPY_ATTRIBUTES)}
    val copyMs=(System.nanoTime()-copyStart)/1e6
    val linkedRoot=File(root,"benchmark-link")
    val linkStart=System.nanoTime();val linked=NativeLibraryStaging.stage(root,linkedRoot,real);val linkMs=(System.nanoTime()-linkStart)/1e6
    val times=real.keys.associateWith{Files.getLastModifiedTime(File(linkedRoot,it).toPath())}
    val noopStart=System.nanoTime();val noop=NativeLibraryStaging.stage(root,linkedRoot,real);val noopMs=(System.nanoTime()-noopStart)/1e6
    check(linked.linked==5&&noop.unchanged==5)
    for((relative,input)in real){
        check(before[relative]==digest(input)) // no source writes
        check(before[relative]==digest(File(copiedRoot,relative)))
        check(before[relative]==digest(File(linkedRoot,relative)))
        check(Files.isSameFile(input.toPath(),File(linkedRoot,relative).toPath()))
        check(times[relative]==Files.getLastModifiedTime(File(linkedRoot,relative).toPath()))
        println("SHA $relative ${before[relative]}")
    }
    println("BENCHMARK selected_files=5 bytes=${real.values.sumOf{it.length()}} nio_copy_ms=$copyMs hardlink_stage_ms=$linkMs noop_ms=$noopMs")
    println("This times isolated staging actions, not full Gradle hashing/packaging.")
}
