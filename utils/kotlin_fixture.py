"""Compile standalone JVM test fixtures using a cached Gradle Kotlin compiler."""

import os
import re
import subprocess
from pathlib import Path
from unittest import SkipTest


def compile_fixture(source: Path, classes: Path) -> str:
    home = Path(os.environ.get("GRADLE_USER_HOME", Path.home() / ".gradle"))
    # Some Gradle distributions ship a stripped "-min" compiler. Only use
    # full compiler distributions for these standalone command-line tests.
    candidates = []
    for jar in (home / "wrapper/dists").rglob("kotlin-compiler-embeddable-*.jar"):
        version = re.fullmatch(
            r"kotlin-compiler-embeddable-(\d+\.\d+\.\d+)\.jar", jar.name
        )
        if version:
            candidates.append((tuple(map(int, version[1].split("."))), jar.parent))
    if not candidates:
        raise SkipTest("A cached Gradle Kotlin compiler is required")
    _, lib = max(candidates)
    stdlib = next(lib.glob("kotlin-stdlib-*.jar"))
    annotations = next(lib.glob("annotations-*.jar"))
    result = subprocess.run(
        [
            "java",
            "-Xmx512m",
            "-cp",
            str(lib / "*"),
            "org.jetbrains.kotlin.cli.jvm.K2JVMCompiler",
            "-no-stdlib",
            "-no-reflect",
            "-classpath",
            os.pathsep.join(map(str, [stdlib, annotations])),
            "-d",
            str(classes),
            str(source),
        ],
        capture_output=True,
        text=True,
        timeout=120,
    )
    if result.returncode:
        raise AssertionError(result.stdout + result.stderr)
    return os.pathsep.join(map(str, [classes, stdlib]))
