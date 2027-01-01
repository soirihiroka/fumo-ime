"""Build signed standalone Fumo APKs per ABI and optionally publish to Pages.

Run without --publish to build locally. Signing material lives outside the repo.
"""

from __future__ import annotations

import argparse
from collections import Counter
from datetime import datetime, timezone
import fcntl
import gzip
import hashlib
import html
import json
import os
from pathlib import Path
import re
import secrets
import shutil
import struct
import subprocess
import sys
import time
import zipfile
import zlib
from android_tools import build_tool, sdk_path
from build_moonshine import MOONSHINE_REVISION

ROOT = Path(__file__).resolve().parents[1]
CONFIG = (
    Path(os.environ.get("XDG_CONFIG_HOME", Path.home() / ".config")) / "fumo-keyboard"
)
DIST = ROOT / "dist"
RELEASE_ABIS = ("arm64-v8a", "x86_64")
REQUIRED_NATIVE_LIBRARIES = (
    "libime_bindings.so",
    "libime_render.so",
    "libjnidispatch.so",
    "libonnxruntime.so",
    "libmoonshine.so",
    "libmoonshine-jni.so",
    "librwkv.so",
)
REQUIRED_SWIPE_NOTICES = (
    "Swipe-TCN-MIT.txt",
    "Swipe-FUTO-Data-MIT.txt",
    "Swipe-Model-NOTICE.txt",
)
REQUIRED_QNN_NOTICES = (
    "QNN-Runtime-2.51.0-LICENSE.pdf",
    "QNN-Runtime-2.51.0-NOTICE.txt",
    "ONNX-QNN-Plugin-MIT.txt",
    "ONNX-QNN-Plugin-ThirdPartyNotices.txt",
)
UNUSED_QNN_LIBRARIES = (
    "libQnnDsp.so",
    "libQnnDspV66Skel.so",
    "libQnnDspV66Stub.so",
    "libQnnGpu.so",
)
REQUIRED_ARM64_QNN_LIBRARIES = (
    "libonnxruntime_providers_qnn.so",
    "libQnnHtp.so",
    "libQnnHtpPrepare.so",
    "libQnnSystem.so",
) + tuple(
    f"libQnnHtpV{arch}{kind}.so"
    for arch in (68, 69, 73, 75, 79, 81)
    for kind in ("Skel", "Stub")
)
QNN_ASSET_PATH = "speech-qnn/english-tiny-v1"
QNN_ENCODER_SOURCE_SHA256 = (
    "617e403b2aae48f2474e0b148bf835deb9510bc8692efeabfe27203959a3256e"
)
LANGUAGE_CATALOG = ROOT / "ime-engine/data/language-packs/catalog.json"


def release_artifacts(metadata: dict) -> list[dict]:
    """Accept legacy metadata, but never mistake an ABI installer for universal."""
    if metadata.get("schemaVersion") != 2:
        return [metadata]
    artifacts = metadata.get("artifacts", [])
    if (
        len(artifacts) != len(RELEASE_ABIS)
        or [item.get("abi") for item in artifacts] != list(RELEASE_ABIS)
        or metadata.get("defaultAbi") != RELEASE_ABIS[0]
    ):
        raise RuntimeError(
            "Release must contain ARM64 and x86_64 standalone installers"
        )
    for item in artifacts:
        if item.get("abis") != [item["abi"]]:
            raise RuntimeError("Each release APK must contain exactly its declared ABI")
    return artifacts


def language_pack_files(catalog: Path, directory: Path) -> list[tuple[Path, str]]:
    """Verify compressed transport AND original bytes before static publication."""
    metadata = json.loads(catalog.read_text())
    if (
        metadata.get("schema_version") != 1
        or not isinstance(metadata.get("packs"), list)
        or not metadata["packs"]
    ):
        raise RuntimeError("Invalid language pack catalog")
    objects = {}
    ids = set()
    for pack in metadata["packs"]:
        if pack["id"] in ids or not re.fullmatch(r"[A-Za-z0-9-]+", pack["id"]):
            raise RuntimeError("Duplicate or invalid language pack ID")
        ids.add(pack["id"])
        if not re.fullmatch(r"[0-9a-f]{64}", pack["revision"]):
            raise RuntimeError("Invalid language pack revision")
        if pack["bytes"] != sum(item["bytes"] for item in pack["files"]) or pack[
            "download_bytes"
        ] != sum(item["gzip_bytes"] for item in pack["files"]):
            raise RuntimeError("Language pack totals do not match its files")
        paths = set()
        for item in pack["files"]:
            name = item["path"]
            if (
                not name
                or name in paths
                or name.startswith("/")
                or ".." in Path(name).parts
                or "\\" in name
            ):
                raise RuntimeError("Invalid language object path")
            paths.add(name)
            sha = item["sha256"]
            if (
                not re.fullmatch(r"[0-9a-f]{64}", sha)
                or not re.fullmatch(r"[0-9a-f]{64}", item["gzip_sha256"])
                or item["bytes"] <= 0
                or not 0 < item["gzip_bytes"] <= 25 * 1024 * 1024
                or item["url"] != f"language-data/v1/{sha}.gz"
            ):
                raise RuntimeError("Invalid language object identity")
            if sha in objects and objects[sha] != item:
                # Shared payloads may have different decoder paths, but their
                # content/transport identity must remain exactly the same.
                for field in ("bytes", "gzip_sha256", "gzip_bytes", "url"):
                    if objects[sha][field] != item[field]:
                        raise RuntimeError("Conflicting shared language object")
            objects[sha] = item
    result = [(catalog, "language-data/catalog.json")]
    for sha, item in sorted(objects.items()):
        source = directory / "v1" / f"{sha}.gz"
        if (
            not source.is_file()
            or source.is_symlink()
            or source.stat().st_size != item["gzip_bytes"]
        ):
            raise RuntimeError("Missing language pack object: " + str(source))
        with source.open("rb") as stream:
            if hashlib.file_digest(stream, "sha256").hexdigest() != item["gzip_sha256"]:
                raise RuntimeError(
                    "Language pack gzip checksum mismatch: " + str(source)
                )
        digest, size = hashlib.sha256(), 0
        with gzip.open(source, "rb") as stream:
            while data := stream.read(1024 * 1024):
                size += len(data)
                if size > item["bytes"]:
                    raise RuntimeError(
                        "Language pack decompressed size exceeds catalog"
                    )
                digest.update(data)
        if size != item["bytes"] or digest.hexdigest() != sha:
            raise RuntimeError(
                "Language pack original-byte checksum mismatch: " + str(source)
            )
        result.append((source, item["url"]))
    return result


def stage_language_data(site: Path, directory: Path) -> dict:
    """Add verified packs/notices to a new OR hardlinked old static site copy.

    Replace files atomically: never mutate an old deployment's hardlinked inode.
    Callers keep the original release.json identity when staging a data-only update.
    """
    sources = language_pack_files(LANGUAGE_CATALOG, directory)
    count = len(sources) - 1
    for name in REQUIRED_SWIPE_NOTICES + REQUIRED_QNN_NOTICES:
        if not (ROOT / "ime-engine/licenses" / name).is_file():
            raise RuntimeError("Required language-data notice is missing: " + name)
    sources += [
        (
            source,
            "language-data/licenses/"
            + source.relative_to(ROOT / "ime-engine/licenses").as_posix(),
        )
        for source in sorted((ROOT / "ime-engine/licenses").rglob("*"))
        if source.is_file()
    ]
    for source, relative in sources:
        if source.stat().st_size > 25 * 1024 * 1024:
            raise RuntimeError("Static Pages asset exceeds 25 MiB: " + str(source))
        destination = site / relative
        destination.parent.mkdir(parents=True, exist_ok=True)
        temporary = destination.with_name(destination.name + ".tmp")
        shutil.copyfile(source, temporary)
        temporary.replace(destination)
    return {
        "catalog": "/language-data/catalog.json",
        "catalogSha256": hashlib.sha256(LANGUAGE_CATALOG.read_bytes()).hexdigest(),
        "objects": count,
    }


def qnn_asset_files(directory: Path) -> list[Path]:
    """Validate the pinned offline backend representation before packaging."""
    manifest = directory / "manifest.json"
    if not manifest.is_file():
        raise RuntimeError("Required QNN asset manifest is missing: " + str(manifest))
    try:
        metadata = json.loads(manifest.read_text())
        if (
            metadata["source_sha256"] != QNN_ENCODER_SOURCE_SHA256
            or metadata["runtime"] != "1.29.0"
            or metadata["source_sdk_revision"] != MOONSHINE_REVISION
        ):
            raise ValueError("unexpected original encoder/runtime")
        if (
            metadata["validated_input_alignment"] != 4
            or metadata["valid_frames_input"] != "fumo_valid_frames"
            or metadata["valid_frames_dtype"] != "int64"
            or metadata["valid_frames_shape"] != []
        ):
            raise ValueError("unexpected encoder input contract")
        models = metadata["models"]
        if [model["bucket"] for model in models] != [64, 136, 256, 512]:
            raise ValueError("unexpected bucket policy")
        expected = [("encoder-weights.bin", metadata["weights"])] + [
            (f"encoder-b{model['bucket']}.onnx", model) for model in models
        ]
        files = [manifest]
        for name, entry in expected:
            declared = entry.get("file", entry.get("model"))
            if declared != name or not re.fullmatch(r"[0-9a-f]{64}", entry["sha256"]):
                raise ValueError("invalid asset identity: " + name)
            source = directory / name
            if (
                not source.is_file()
                or source.stat().st_size != entry["bytes"]
                or entry["bytes"] <= 0
            ):
                raise ValueError("missing or incorrect asset size: " + name)
            with source.open("rb") as stream:
                if hashlib.file_digest(stream, "sha256").hexdigest() != entry["sha256"]:
                    raise ValueError("asset checksum mismatch: " + name)
            files.append(source)
        for name in ("LICENSE.txt", "PROVENANCE.md"):
            source = directory / name
            if not source.is_file() or source.stat().st_size == 0:
                raise ValueError("missing QNN asset notice/provenance: " + name)
            files.append(source)
        return files
    except (KeyError, TypeError, ValueError) as error:
        raise RuntimeError(
            "Invalid QNN asset manifest or payload: " + str(error)
        ) from error


def required_native_libraries(abi: str) -> tuple[str, ...]:
    return REQUIRED_NATIVE_LIBRARIES + (
        REQUIRED_ARM64_QNN_LIBRARIES if abi == "arm64-v8a" else ()
    )


def audit_shared_ort(native_directory: Path, abis: list[str], readelf: Path) -> dict:
    """Reject embedded/private second ORTs, and verify both SDK links share one."""
    report = {}
    for abi in abis:
        exports, libraries = [], {}
        for source in sorted((native_directory / abi).glob("*.so")):
            dynamic = subprocess.run(
                [str(readelf), "--dynamic", "--dyn-symbols", str(source)],
                check=True,
                capture_output=True,
                text=True,
            ).stdout
            needed = re.findall(r"\(NEEDED\).*?\[([^\]]+)\]", dynamic)
            if any(
                "onnxruntime" in item and item != "libonnxruntime.so" for item in needed
            ):
                raise RuntimeError(
                    "Unexpected private ONNX Runtime dependency: " + str(source)
                )
            if any(
                "OrtGetApiBase" in line and " UND " not in line
                for line in dynamic.splitlines()
            ):
                exports.append(source.name)
            libraries[source.name] = {"bytes": source.stat().st_size, "needed": needed}
        if exports != ["libonnxruntime.so"]:
            raise RuntimeError(
                "Exactly one full ORT exporter is required per ABI: " + str(exports)
            )
        for name in ("libmoonshine.so", "libmoonshine-jni.so"):
            if "libonnxruntime.so" not in libraries.get(name, {}).get("needed", []):
                raise RuntimeError(name + " must link the shared ONNX Runtime")
        report[abi] = {"ortExporters": exports, "libraries": libraries}
    return report


def apk_unused_bytes(apk: Path, archive: zipfile.ZipFile) -> int:
    """Count bytes outside live ZIP entries, descriptors and APK signing data.

    Local-header extra fields include zipalign padding. APK signing blocks follow
    https://source.android.com/docs/security/features/apksigning/v2#apk-signing-block.
    Small incremental slack is allowed by validate_apk; hundreds of MiB of
    abandoned native-library space must not become downloadable Pages chunks.
    """
    size = apk.stat().st_size
    spans = [(archive.start_dir, size)]  # Central directory, ZIP64/EOCD, comment.
    with apk.open("rb") as stream:
        for entry in archive.infolist():
            stream.seek(entry.header_offset)
            header = stream.read(30)
            if len(header) != 30 or header[:4] != b"PK\x03\x04":
                raise RuntimeError("Invalid APK local header: " + entry.filename)
            name_size, extra_size = struct.unpack_from("<HH", header, 26)
            end = (
                entry.header_offset + 30 + name_size + extra_size + entry.compress_size
            )
            if entry.flag_bits & 8:
                stream.seek(end)
                signature = stream.read(4) == b"PK\x07\x08"
                zip64 = 0xFFFFFFFF in struct.unpack_from("<II", header, 18)
                end += (20 if zip64 else 12) + (4 if signature else 0)
            if entry.header_offset < 0 or end > archive.start_dir:
                raise RuntimeError(
                    "APK entry overlaps its central directory: " + entry.filename
                )
            spans.append((entry.header_offset, end))
        if archive.start_dir >= 24:
            stream.seek(archive.start_dir - 24)
            footer = stream.read(24)
            if footer[8:] == b"APK Sig Block 42":
                block_size = struct.unpack_from("<Q", footer)[0]
                start = archive.start_dir - block_size - 8
                if block_size < 24 or start < 0:
                    raise RuntimeError("Malformed APK signing-block size")
                stream.seek(start)
                if stream.read(8) != struct.pack("<Q", block_size):
                    raise RuntimeError("APK signing-block sizes disagree")
                spans.append((start, archive.start_dir))
    used = end = 0
    for start, stop in sorted(spans):
        if stop > end:
            used += stop - max(start, end)
            end = stop
    return size - used


def validate_apk(
    apk: Path,
    *,
    license_directory: Path | None = None,
    expected_abis: tuple[str, ...] = RELEASE_ABIS,
    native_directory: Path | None = None,
    qnn_asset_directory: Path | None = None,
    language_catalog: Path | None = None,
) -> list[str]:
    """Check the whole ZIP, required runtime payload, and exact shipped notices.

    ZIP CRC validity alone does not establish that AGP packaged the application:
    an interrupted incremental package can contain only libraries or resources.
    Manifest semantics and signatures are checked separately with Android tools.
    """
    licenses = (
        license_directory
        if license_directory is not None
        else ROOT / "ime-engine/licenses"
    )
    try:
        with zipfile.ZipFile(apk) as archive:
            names = archive.namelist()
            duplicate = [name for name, count in Counter(names).items() if count > 1]
            if duplicate:
                raise RuntimeError(
                    "Duplicate APK entries: " + ", ".join(sorted(duplicate))
                )
            corrupt = archive.testzip()
            if corrupt is not None:
                raise RuntimeError("CRC failure in APK entry: " + corrupt)
            entries = {
                entry.filename: entry
                for entry in archive.infolist()
                if not entry.is_dir()
            }
            unused = apk_unused_bytes(apk, archive)
            native_count = sum(
                name.startswith("lib/") and name.endswith(".so") for name in entries
            )
            slack_budget = 1024 * 1024 + native_count * 16 * 1024
            if unused > slack_budget:
                raise RuntimeError(
                    f"APK has {unused:,} unreferenced bytes (budget {slack_budget:,}); "
                    "recreate the complete package before publishing"
                )

            def required(name: str) -> None:
                if name not in entries or entries[name].file_size == 0:
                    raise RuntimeError("Missing or empty required APK entry: " + name)

            for name in ("AndroidManifest.xml", "resources.arsc", "classes.dex"):
                required(name)
            for name in entries:
                if re.fullmatch(r"classes\d*\.dex", name):
                    required(name)
            abis = sorted(
                {
                    name.split("/")[1]
                    for name in entries
                    if name.startswith("lib/") and len(name.split("/")) >= 3
                }
            )
            if abis != sorted(expected_abis):
                raise RuntimeError(
                    "Unexpected APK ABIs: "
                    + str(abis)
                    + "; required: "
                    + str(sorted(expected_abis))
                )
            for abi in abis:
                for library in UNUSED_QNN_LIBRARIES:
                    if f"lib/{abi}/{library}" in entries:
                        raise RuntimeError(
                            "Unused non-HTP QNN backend must not be packaged: "
                            + library
                        )
                ort_copies = [
                    name
                    for name in entries
                    if name.startswith(f"lib/{abi}/")
                    and re.search(r"/libonnxruntime\.so(?:\..*)?$", name)
                ]
                if ort_copies != [f"lib/{abi}/libonnxruntime.so"]:
                    raise RuntimeError(
                        f"Exactly one full ONNX Runtime is required at lib/{abi}/libonnxruntime.so: "
                        + str(ort_copies)
                    )
                for library in required_native_libraries(abi):
                    name = f"lib/{abi}/{library}"
                    required(name)
                    if native_directory is not None:
                        # Compare the final stripped producer bytes, not the
                        # larger pre-strip Cargo outputs. A complete/CRC-valid
                        # APK can otherwise silently contain an older decoder.
                        source = native_directory / abi / library
                        if not source.is_file():
                            raise RuntimeError(
                                "Required native producer output is missing: "
                                + str(source)
                            )
                        if source.stat().st_size != entries[name].file_size:
                            raise RuntimeError(
                                "APK native payload differs from current build output: "
                                + name
                            )
                        with (
                            archive.open(name) as packaged,
                            source.open("rb") as produced,
                        ):
                            if (
                                hashlib.file_digest(packaged, "sha256").digest()
                                != hashlib.file_digest(produced, "sha256").digest()
                            ):
                                raise RuntimeError(
                                    "APK native payload differs from current build output: "
                                    + name
                                )
            if not licenses.is_dir():
                raise RuntimeError(
                    "Required licence source directory is missing: " + str(licenses)
                )
            for name in REQUIRED_SWIPE_NOTICES + REQUIRED_QNN_NOTICES:
                if not (licenses / name).is_file():
                    raise RuntimeError("Required licence source is missing: " + name)
            # build.gradle packages this entire directory as assets. Check all
            # of it, so existing renderer/dictionary/runtime notices stay intact.
            for source in sorted(licenses.rglob("*")):
                if source.is_file():
                    name = "assets/" + source.relative_to(licenses).as_posix()
                    required(name)
                    if archive.read(name) != source.read_bytes():
                        raise RuntimeError(
                            "APK licence differs from its tracked source: " + name
                        )
            assets = (
                qnn_asset_directory
                if qnn_asset_directory is not None
                else ROOT / "android/app/src/main/assets" / QNN_ASSET_PATH
            )
            for source in qnn_asset_files(assets):
                name = "assets/" + QNN_ASSET_PATH + "/" + source.name
                required(name)
                with archive.open(name) as packaged, source.open("rb") as produced:
                    if (
                        hashlib.file_digest(packaged, "sha256").digest()
                        != hashlib.file_digest(produced, "sha256").digest()
                    ):
                        raise RuntimeError(
                            "APK QNN asset differs from its tracked source: " + name
                        )
            catalog = (
                language_catalog if language_catalog is not None else LANGUAGE_CATALOG
            )
            required("assets/catalog.json")
            if (
                not catalog.is_file()
                or archive.read("assets/catalog.json") != catalog.read_bytes()
            ):
                raise RuntimeError(
                    "APK language catalog differs from its tracked source"
                )
            return abis
    except (OSError, zipfile.BadZipFile, RuntimeError, EOFError, zlib.error) as error:
        raise RuntimeError(f"APK validation failed for {apk}: {error}") from error


def run(args: list[str], **kwargs) -> subprocess.CompletedProcess:
    return subprocess.run(args, cwd=ROOT, check=True, **kwargs)


def private_json(path: Path, value: dict) -> None:
    temporary = path.with_suffix(".tmp")
    fd = os.open(temporary, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600)
    with os.fdopen(fd, "w") as stream:
        json.dump(value, stream, indent=2)
        stream.write("\n")
    temporary.replace(path)


def signing() -> dict:
    CONFIG.mkdir(parents=True, exist_ok=True, mode=0o700)
    path = CONFIG / "signing.json"
    if path.exists():
        result = json.loads(path.read_text())
        if not Path(result["keystore"]).is_file():
            raise RuntimeError(
                "Restore the release keystore before building updates: "
                + result["keystore"]
            )
        return result
    key = CONFIG / "release.p12"
    if key.exists():
        raise RuntimeError(
            "Keystore exists but signing.json is missing; restore its configuration."
        )
    value = {
        "keystore": str(key),
        "alias": "fumo",
        "password": secrets.token_urlsafe(36),
    }
    env = os.environ | {"FUMO_SIGNING_PASSWORD": value["password"]}
    run(
        [
            "keytool",
            "-genkeypair",
            "-keystore",
            str(key),
            "-storetype",
            "PKCS12",
            "-alias",
            value["alias"],
            "-keyalg",
            "RSA",
            "-keysize",
            "3072",
            "-validity",
            "10000",
            "-dname",
            "CN=Fumo Keyboard",
            "-storepass:env",
            "FUMO_SIGNING_PASSWORD",
            "-keypass:env",
            "FUMO_SIGNING_PASSWORD",
        ],
        env=env,
    )
    key.chmod(0o600)
    private_json(path, value)
    print("Created persistent release signing key in " + str(CONFIG), flush=True)
    return value


def build(version: str) -> Path:
    key = signing()
    state = CONFIG / "release-state.json"
    previous = json.loads(state.read_text()) if state.exists() else {}
    code = max(int(time.time() // 60), int(previous.get("versionCode", 0)) + 1)
    private_json(state, {"versionCode": code})
    output = DIST / "releases" / str(code)
    output.mkdir(parents=True, exist_ok=False)
    signer = build_tool("apksigner")
    env = os.environ | {"FUMO_SIGNING_PASSWORD": key["password"]}
    for abi in RELEASE_ABIS:
        # Same variant/output path, built serially. Copy/sign/validate each ABI
        # before changing its input, and preserve its stripped-output audit.
        run(
            [
                str(ROOT / "android/gradlew"),
                "-p",
                "android",
                ":app:assembleRelease",
                "-PfumoVersionCode=" + str(code),
                "-PfumoVersionName=" + version,
                "-PfumoReleaseAbi=" + abi,
            ]
        )
        unsigned = (
            ROOT / "android/app/build/outputs/apk/release/app-release-unsigned.apk"
        )
        if not unsigned.is_file():
            raise RuntimeError("Release build did not produce an unsigned APK")
        apk = output / f"fumo-keyboard-{version}-{code}-{abi}.apk"
        run(
            [
                str(signer),
                "sign",
                "--ks",
                key["keystore"],
                "--ks-key-alias",
                key["alias"],
                "--ks-pass",
                "env:FUMO_SIGNING_PASSWORD",
                "--key-pass",
                "env:FUMO_SIGNING_PASSWORD",
                "--out",
                str(apk),
                str(unsigned),
            ],
            env=env,
        )
        audit_native_apk(apk, abi, output)
    return package_release(output, version, code)


def audit_native_apk(apk: Path, abi: str, output: Path) -> None:
    """Compare the APK to the stripped native libraries on the build machine."""
    ndk = (
        sdk_path()
        / "ndk/30.0.16248370/toolchains/llvm/prebuilt/linux-x86_64/bin/llvm-readelf"
    )
    native = (
        ROOT
        / "android/app/build/intermediates/stripped_native_libs/release/stripReleaseDebugSymbols/out/lib"
    )
    abis = validate_apk(apk, expected_abis=(abi,), native_directory=native)
    audit = audit_shared_ort(native, abis, ndk)
    (output / f"native-audit-{abi}.json").write_text(json.dumps(audit, indent=2) + "\n")


def package_release(
    output: Path, version: str, code: int, *, expected_certificate: str | None = None
) -> Path:
    """Check signed installers and write the common GitHub and Pages metadata."""
    signer = build_tool("apksigner")
    analyzer = sdk_path() / "cmdline-tools/latest/bin/apkanalyzer"
    if not analyzer.exists():
        analyzer = next((sdk_path() / "cmdline-tools").glob("*/bin/apkanalyzer"))
    artifacts, certificates, sums = [], set(), []
    for abi in RELEASE_ABIS:
        apk = output / f"fumo-keyboard-{version}-{code}-{abi}.apk"
        abis = validate_apk(apk, expected_abis=(abi,))
        verified = run(
            [str(signer), "verify", "--verbose", "--print-certs", str(apk)],
            capture_output=True,
            text=True,
        ).stdout
        (output / f"signature-{abi}.txt").write_text(verified)

        def manifest(field):
            return run(
                [str(analyzer), "manifest", field, str(apk)],
                capture_output=True,
                text=True,
            ).stdout.strip()

        if manifest("debuggable") != "false":
            raise RuntimeError("Refusing to publish a debuggable APK")
        if (
            manifest("min-sdk") != "34"
            or manifest("application-id") != "org.furrysoftwarefoundation.fumokeyboard"
            or manifest("version-code") != str(code)
            or manifest("version-name") != version
        ):
            raise RuntimeError("Unexpected Android package, version, or minimum SDK")
        with apk.open("rb") as stream:
            sha = hashlib.file_digest(stream, "sha256").hexdigest()
        checksum = f"{sha}  {apk.name}\n"
        apk.with_suffix(".apk.sha256").write_text(checksum)
        sums.append(checksum)
        certificate = re.search(r"certificate SHA-256 digest: ([0-9a-fA-F]+)", verified)
        if not certificate:
            raise RuntimeError("Could not verify the signing certificate")
        certificates.add(certificate.group(1).lower())
        artifacts.append(
            {
                "abi": abi,
                "abis": abis,
                "file": apk.name,
                "size": apk.stat().st_size,
                "sha256": sha,
            }
        )
        print(
            f"Built and verified {apk} ({apk.stat().st_size / 1024**2:.1f} MiB)",
            flush=True,
        )
    if len(certificates) != 1:
        raise RuntimeError(
            "Architecture installers must use the same signing certificate"
        )
    certificate = certificates.pop()
    if expected_certificate is not None and certificate != expected_certificate:
        raise RuntimeError("Unexpected Android release signing certificate")
    commit = run(
        ["git", "rev-parse", "HEAD"], capture_output=True, text=True
    ).stdout.strip()
    dirty = bool(
        run(
            ["git", "status", "--porcelain"], capture_output=True, text=True
        ).stdout.strip()
    )
    metadata = {
        "schemaVersion": 2,
        "version": version,
        "versionCode": code,
        "defaultAbi": "arm64-v8a",
        "artifacts": artifacts,
        "certificateSha256": certificate,
        "minAndroid": "14",
        "builtAt": datetime.now(timezone.utc).isoformat(),
        "sourceCommit": commit,
        "sourceDirty": dirty,
    }
    (output / "SHA256SUMS").write_text("".join(sums))
    (output / "release.json").write_text(json.dumps(metadata, indent=2) + "\n")
    return output


def prepare_site(release: Path, *, language_packs: Path | None = None) -> Path:
    metadata = json.loads((release / "release.json").read_text())
    artifacts = release_artifacts(metadata)
    for artifact in artifacts:
        if not re.fullmatch(r"fumo-keyboard-[\w.\-]+\.apk", artifact["file"]):
            raise RuntimeError("Invalid release APK filename")
        apk = release / artifact["file"]
        if "size" in artifact and apk.stat().st_size != artifact["size"]:
            raise RuntimeError("APK size does not match release.json")
        with apk.open("rb") as stream:
            digest = hashlib.file_digest(stream, "sha256").hexdigest()
        if digest != artifact["sha256"]:
            raise RuntimeError("APK checksum does not match release.json")
        validate_apk(apk, expected_abis=tuple(artifact.get("abis", RELEASE_ABIS)))
    if metadata.get("schemaVersion") == 2:
        language_pack_files(LANGUAGE_CATALOG, language_packs or DIST / "language-data")
    output = DIST / "pages" / str(metadata["versionCode"])
    output.mkdir(parents=True, exist_ok=True)
    for artifact in artifacts:
        chunks = []
        folder = (
            output
            / "parts"
            / str(metadata["versionCode"])
            / artifact.get("abi", "universal")
        )
        folder.mkdir(parents=True, exist_ok=True)
        with (release / artifact["file"]).open("rb") as stream:
            index = 0
            while data := stream.read(20 * 1024 * 1024):
                part = folder / f"{index:03d}.bin"
                part.write_bytes(data)
                chunks.append(
                    {
                        "path": "/" + part.relative_to(output).as_posix(),
                        "size": len(data),
                        "sha256": hashlib.sha256(data).hexdigest(),
                    }
                )
                index += 1
        artifact["chunks"] = chunks
    if metadata.get("schemaVersion") == 2:
        metadata["languagePacks"] = stage_language_data(
            output, language_packs or DIST / "language-data"
        )
    primary = artifacts[0]
    page = (ROOT / "download/index.html").read_text()
    replacements = {
        "VERSION": metadata["version"],
        "SIZE": f"{primary['size'] / 1024**2:.1f} MiB",
        "DATE": metadata["builtAt"][:10],
        "SHA256": primary["sha256"],
        "FILE": primary["file"],
        "CODE": str(metadata["versionCode"]),
        "CERTIFICATE": metadata["certificateSha256"],
    }
    for name, value in replacements.items():
        page = page.replace("{{" + name + "}}", html.escape(value, quote=True))
    if re.search(r"\{\{[A-Z]+\}\}", page):
        raise RuntimeError("Unresolved page template placeholder")
    (output / "index.html").write_text(page)
    shutil.copyfile(ROOT / "download/icon.svg", output / "icon.svg")
    (output / "release.json").write_text(json.dumps(metadata, indent=2) + "\n")
    (output / "SHA256SUMS").write_text(
        "".join(f"{item['sha256']}  {item['file']}\n" for item in artifacts)
    )
    (output / "_worker.js").unlink(missing_ok=True)
    shutil.copyfile(ROOT / "download/app.js", output / "app.js")
    return output


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--version", default="1.1.1", help="Public version name")
    parser.add_argument(
        "--publish",
        action="store_true",
        help="Manually upload and deploy to Cloudflare Pages",
    )
    parser.add_argument(
        "--release",
        type=Path,
        help="Reuse a previously built dist/releases/CODE directory",
    )
    parser.add_argument(
        "--language-packs",
        type=Path,
        help="Verified generated pack directory (default dist/language-data)",
    )
    args = parser.parse_args()
    if not re.fullmatch(r"[0-9][0-9A-Za-z.\-]{0,63}", args.version):
        parser.error(
            "version must start with a digit and use letters, digits, dots or hyphens"
        )
    CONFIG.mkdir(parents=True, exist_ok=True, mode=0o700)
    with (CONFIG / "release.lock").open("w") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        release = args.release.resolve() if args.release else build(args.version)
        site = prepare_site(release, language_packs=args.language_packs)
        print("Prepared Pages files in " + str(site), flush=True)
        if args.publish:
            sys.path.insert(0, str(ROOT / "utils"))
            from publish_pages import publish

            publish(site)


if __name__ == "__main__":
    main()
