"""Pure packaging regressions: no Android build, signing key, or deployment."""

import hashlib
import gzip
import io
import json
from pathlib import Path
import struct
import tempfile
import unittest
import warnings
import zipfile
from unittest.mock import patch
import publish_pages

import release_android as release


class ApkValidationTest(unittest.TestCase):
    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory(prefix="fumo-apk-validation-")
        self.addCleanup(self.temporary.cleanup)
        self.root = Path(self.temporary.name)
        self.licenses = self.root / "licenses"
        self.licenses.mkdir()
        for name in (
            *release.REQUIRED_SWIPE_NOTICES,
            *release.REQUIRED_QNN_NOTICES,
            "Existing-Renderer-NOTICE",
        ):
            (self.licenses / name).write_bytes(b"fixture notice: " + name.encode())
        self.entries = {
            "AndroidManifest.xml": b"fixture manifest",
            "resources.arsc": b"fixture resources",
            "classes.dex": b"dex\n035\x00fixture",
        }
        for abi in release.RELEASE_ABIS:
            for library in release.required_native_libraries(abi):
                self.entries[f"lib/{abi}/{library}"] = b"fixture native payload"
        for source in self.licenses.iterdir():
            self.entries["assets/" + source.name] = source.read_bytes()
        self.qnn_assets = self.root / "qnn-assets"
        self.qnn_assets.mkdir()

        def asset(name):
            data = b"fixture QNN asset: " + name.encode()
            (self.qnn_assets / name).write_bytes(data)
            self.entries["assets/" + release.QNN_ASSET_PATH + "/" + name] = data
            return {"sha256": hashlib.sha256(data).hexdigest(), "bytes": len(data)}

        metadata = {
            "source_sha256": release.QNN_ENCODER_SOURCE_SHA256,
            "runtime": "1.29.0",
            "source_sdk_revision": release.MOONSHINE_REVISION,
            "validated_input_alignment": 4,
            "valid_frames_input": "fumo_valid_frames",
            "valid_frames_dtype": "int64",
            "valid_frames_shape": [],
            "weights": {"file": "encoder-weights.bin", **asset("encoder-weights.bin")},
            "models": [
                {
                    "bucket": size,
                    "model": f"encoder-b{size}.onnx",
                    **asset(f"encoder-b{size}.onnx"),
                }
                for size in (64, 136, 256, 512)
            ],
        }
        asset("LICENSE.txt")
        asset("PROVENANCE.md")
        data = json.dumps(metadata).encode()
        (self.qnn_assets / "manifest.json").write_bytes(data)
        self.entries["assets/" + release.QNN_ASSET_PATH + "/manifest.json"] = data
        self.language_catalog = self.root / "catalog.json"
        self.pack_directory = self.root / "language-data"
        (self.pack_directory / "v1").mkdir(parents=True)
        raw = b"original dictionary bytes, unchanged"
        compressed = gzip.compress(raw, mtime=0)
        sha = hashlib.sha256(raw).hexdigest()
        self.pack_object = self.pack_directory / "v1" / (sha + ".gz")
        self.pack_object.write_bytes(compressed)
        self.pack_entry = {
            "path": "latin-dictionaries/en.bin",
            "sha256": sha,
            "bytes": len(raw),
            "gzip_sha256": hashlib.sha256(compressed).hexdigest(),
            "gzip_bytes": len(compressed),
            "url": f"language-data/v1/{sha}.gz",
        }
        self.language_catalog.write_text(
            json.dumps(
                {
                    "schema_version": 1,
                    "packs": [
                        {
                            "id": "en",
                            "revision": "f" * 64,
                            "bytes": len(raw),
                            "download_bytes": len(compressed),
                            "files": [self.pack_entry],
                        }
                    ],
                }
            )
        )
        self.entries["assets/catalog.json"] = self.language_catalog.read_bytes()

    def apk(self, *, omit=(), replace=None):
        path = self.root / "fixture.apk"
        with zipfile.ZipFile(path, "w", compression=zipfile.ZIP_STORED) as archive:
            for name, data in self.entries.items():
                if name not in omit:
                    archive.writestr(name, (replace or {}).get(name, data))
        return path

    def validate(self, apk):
        return release.validate_apk(
            apk,
            license_directory=self.licenses,
            qnn_asset_directory=self.qnn_assets,
            language_catalog=self.language_catalog,
        )

    def test_missing_and_same_size_stale_qnn_graphs_or_weights_fail(self):
        for source in self.qnn_assets.iterdir():
            name = "assets/" + release.QNN_ASSET_PATH + "/" + source.name
            with self.subTest(name=name):
                with self.assertRaisesRegex(RuntimeError, "required APK entry"):
                    self.validate(self.apk(omit=(name,)))
                data = source.read_bytes()
                with self.assertRaisesRegex(RuntimeError, "QNN asset differs"):
                    self.validate(
                        self.apk(replace={name: bytes([data[0] ^ 1]) + data[1:]})
                    )

    def test_invalid_source_qnn_payload_and_bucket_policy_fail(self):
        manifest = self.qnn_assets / "manifest.json"
        original = manifest.read_text()
        for mutate in (
            lambda data: data.update(source_sha256="0" * 64),
            lambda data: data.update(source_sdk_revision="0" * 40),
            lambda data: data.update(validated_input_alignment=1),
            lambda data: data.update(valid_frames_dtype="float32"),
            lambda data: data["weights"].update(file="../encoder-weights.bin"),
            lambda data: data["models"].pop(),
            lambda data: data["models"][0].update(sha256="0" * 64),
        ):
            with self.subTest(mutate=mutate):
                data = json.loads(original)
                mutate(data)
                manifest.write_text(json.dumps(data))
                with self.assertRaisesRegex(RuntimeError, "Invalid QNN asset"):
                    self.validate(self.apk())
        manifest.write_text(original)

    def test_complete_skeleton_passes_without_android_tools_or_real_binaries(self):
        self.assertEqual(list(release.RELEASE_ABIS), self.validate(self.apk()))

    def test_each_standalone_abi_passes_and_rejects_the_other_architecture(self):
        for abi in release.RELEASE_ABIS:
            omit = [
                name
                for name in self.entries
                if name.startswith("lib/") and not name.startswith(f"lib/{abi}/")
            ]
            apk = self.apk(omit=omit)
            self.assertEqual(
                [abi],
                release.validate_apk(
                    apk,
                    expected_abis=(abi,),
                    license_directory=self.licenses,
                    qnn_asset_directory=self.qnn_assets,
                    language_catalog=self.language_catalog,
                ),
            )
            with self.assertRaisesRegex(RuntimeError, "Unexpected APK ABIs"):
                self.validate(apk)

    def test_unused_qnn_backends_and_second_ort_are_rejected(self):
        for name in (*release.UNUSED_QNN_LIBRARIES, "libonnxruntime.so.1.23.2"):
            self.entries["lib/arm64-v8a/" + name] = (
                b"unused or duplicate native runtime"
            )
            with self.assertRaisesRegex(
                RuntimeError, "Unused non-HTP|Exactly one full"
            ):
                self.validate(self.apk())
            del self.entries["lib/arm64-v8a/" + name]

    def test_language_catalog_must_match_packaged_bytes(self):
        with self.assertRaisesRegex(RuntimeError, "language catalog differs"):
            self.validate(self.apk(replace={"assets/catalog.json": b"old catalog"}))

    def test_language_transport_and_original_bytes_are_both_verified(self):
        files = release.language_pack_files(self.language_catalog, self.pack_directory)
        self.assertEqual(2, len(files))
        original = self.pack_object.read_bytes()
        self.pack_object.write_bytes(original[:-1] + bytes([original[-1] ^ 1]))
        with self.assertRaisesRegex(RuntimeError, "gzip checksum"):
            release.language_pack_files(self.language_catalog, self.pack_directory)
        # Correct transport hash with a different original payload still fails.
        corrupt = gzip.compress(b"x" * self.pack_entry["bytes"], mtime=0)
        self.pack_object.write_bytes(corrupt)
        data = json.loads(self.language_catalog.read_text())
        entry = data["packs"][0]["files"][0]
        entry.update(
            gzip_sha256=hashlib.sha256(corrupt).hexdigest(), gzip_bytes=len(corrupt)
        )
        data["packs"][0]["download_bytes"] = len(corrupt)
        self.language_catalog.write_text(json.dumps(data))
        with self.assertRaisesRegex(RuntimeError, "original-byte checksum"):
            release.language_pack_files(self.language_catalog, self.pack_directory)

    def test_static_language_publication_never_mutates_hardlinked_old_catalog(self):
        old, site = self.root / "old", self.root / "new-site"
        (old / "language-data").mkdir(parents=True)
        (site / "language-data").mkdir(parents=True)
        (old / "language-data/catalog.json").write_text("old public release")
        import os

        os.link(old / "language-data/catalog.json", site / "language-data/catalog.json")
        with patch.object(release, "LANGUAGE_CATALOG", self.language_catalog):
            result = release.stage_language_data(site, self.pack_directory)
        self.assertEqual(
            "old public release", (old / "language-data/catalog.json").read_text()
        )
        self.assertEqual(
            self.language_catalog.read_bytes(),
            (site / "language-data/catalog.json").read_bytes(),
        )
        self.assertEqual(1, result["objects"])
        self.assertTrue((site / "language-data/licenses/Swipe-TCN-MIT.txt").is_file())

    def test_split_metadata_and_publish_identity_cover_both_installers(self):
        artifacts = [
            {
                "abi": abi,
                "abis": [abi],
                "file": f"fumo-keyboard-1.1.1-{abi}.apk",
                "size": 123,
                "sha256": "a" * 64,
            }
            for abi in release.RELEASE_ABIS
        ]
        metadata = {
            "schemaVersion": 2,
            "versionCode": 99,
            "defaultAbi": "arm64-v8a",
            "artifacts": artifacts,
        }
        self.assertEqual(artifacts, release.release_artifacts(metadata))
        before = publish_pages.publication_identity(metadata)
        artifacts[1]["sha256"] = "b" * 64
        self.assertNotEqual(before, publish_pages.publication_identity(metadata))
        artifacts[1]["abis"] = list(release.RELEASE_ABIS)
        with self.assertRaisesRegex(RuntimeError, "exactly its declared ABI"):
            release.release_artifacts(metadata)

    def test_prepare_site_keeps_two_complete_installers_separate(self):
        artifacts = []
        for abi in release.RELEASE_ABIS:
            omit = [
                name
                for name in self.entries
                if name.startswith("lib/") and not name.startswith(f"lib/{abi}/")
            ]
            apk = self.apk(omit=omit).rename(
                self.root / f"fumo-keyboard-1.1.1-{abi}.apk"
            )
            artifacts.append(
                {
                    "abi": abi,
                    "abis": [abi],
                    "file": apk.name,
                    "size": apk.stat().st_size,
                    "sha256": hashlib.sha256(apk.read_bytes()).hexdigest(),
                }
            )
        metadata = {
            "schemaVersion": 2,
            "version": "1.1.1",
            "versionCode": 99,
            "defaultAbi": "arm64-v8a",
            "artifacts": artifacts,
            "builtAt": "2026-11-14T00:00:00Z",
            "certificateSha256": "c" * 64,
        }
        (self.root / "release.json").write_text(json.dumps(metadata))
        validate = release.validate_apk

        def fixture_validate(apk, **kwargs):
            return validate(
                apk,
                license_directory=self.licenses,
                qnn_asset_directory=self.qnn_assets,
                language_catalog=self.language_catalog,
                **kwargs,
            )

        with (
            patch.object(release, "DIST", self.root / "dist"),
            patch.object(release, "LANGUAGE_CATALOG", self.language_catalog),
            patch.object(release, "validate_apk", fixture_validate),
        ):
            site = release.prepare_site(self.root, language_packs=self.pack_directory)
        published = json.loads((site / "release.json").read_text())
        for artifact in published["artifacts"]:
            chunks = artifact["chunks"]
            self.assertTrue(
                all(f"/{artifact['abi']}/" in chunk["path"] for chunk in chunks)
            )
            reconstructed = b"".join(
                (site / chunk["path"].lstrip("/")).read_bytes() for chunk in chunks
            )
            self.assertEqual(
                artifact["sha256"], hashlib.sha256(reconstructed).hexdigest()
            )
        self.assertEqual(1, published["languagePacks"]["objects"])
        self.assertIn('value="arm64-v8a" selected', (site / "index.html").read_text())

    def test_elf_audit_requires_one_runtime_exporter_and_shared_sdk_links(self):
        import subprocess

        native = self.root / "elf-native"
        for name in (
            "libonnxruntime.so",
            "libmoonshine.so",
            "libmoonshine-jni.so",
            "libime_bindings.so",
        ):
            path = native / "arm64-v8a" / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(b"fixture ELF source")
        duplicate = False

        def readelf(args, **kwargs):
            name = Path(args[-1]).name
            text = (
                " 1 GLOBAL DEFAULT 1 OrtGetApiBase"
                if name == "libonnxruntime.so"
                or (duplicate and name == "libime_bindings.so")
                else ""
            )
            if name.startswith("libmoonshine"):
                text += "\n0x01 (NEEDED) Shared library: [libonnxruntime.so]"
            return subprocess.CompletedProcess(args, 0, stdout=text)

        with patch.object(release.subprocess, "run", readelf):
            report = release.audit_shared_ort(
                native, ["arm64-v8a"], Path("fixture-readelf")
            )
            self.assertEqual(["libonnxruntime.so"], report["arm64-v8a"]["ortExporters"])
            duplicate = True
            with self.assertRaisesRegex(RuntimeError, "Exactly one full ORT exporter"):
                release.audit_shared_ort(native, ["arm64-v8a"], Path("fixture-readelf"))

    def test_crc_valid_partial_agp_package_is_rejected(self):
        apk = self.apk(omit=("AndroidManifest.xml", "resources.arsc", "classes.dex"))
        with zipfile.ZipFile(apk) as archive:
            self.assertIsNone(archive.testzip())
        with self.assertRaisesRegex(RuntimeError, "AndroidManifest.xml"):
            self.validate(apk)

    def test_missing_or_empty_application_entries_fail(self):
        for name in ("AndroidManifest.xml", "resources.arsc", "classes.dex"):
            for empty in (False, True):
                with self.subTest(name=name, empty=empty):
                    apk = (
                        self.apk(replace={name: b""})
                        if empty
                        else self.apk(omit=(name,))
                    )
                    with self.assertRaisesRegex(RuntimeError, name):
                        self.validate(apk)

    def test_every_runtime_is_required_for_both_abis_including_renderer_and_jni(self):
        for abi in release.RELEASE_ABIS:
            for library in release.REQUIRED_NATIVE_LIBRARIES:
                with self.subTest(abi=abi, library=library):
                    name = f"lib/{abi}/{library}"
                    with self.assertRaisesRegex(RuntimeError, name):
                        self.validate(self.apk(omit=(name,)))

    def test_missing_notices_and_changed_notice_bytes_fail(self):
        for source in self.licenses.iterdir():
            name = "assets/" + source.name
            with self.subTest(name=name):
                with self.assertRaisesRegex(RuntimeError, name):
                    self.validate(self.apk(omit=(name,)))
                with self.assertRaisesRegex(
                    RuntimeError, "differs from its tracked source"
                ):
                    self.validate(self.apk(replace={name: b"changed licence"}))

    def test_qnn_requires_every_vendor_runtime_on_arm64_without_demanding_x86_plugin(
        self,
    ):
        self.assertEqual(list(release.RELEASE_ABIS), self.validate(self.apk()))
        for library in release.REQUIRED_ARM64_QNN_LIBRARIES:
            name = f"lib/arm64-v8a/{library}"
            with (
                self.subTest(library=library),
                self.assertRaisesRegex(RuntimeError, name),
            ):
                self.validate(self.apk(omit=(name,)))

    def test_crc_corruption_is_detected_even_with_complete_central_directory(self):
        apk = self.apk()
        with zipfile.ZipFile(apk) as archive:
            offset = archive.getinfo("classes.dex").header_offset
        data = bytearray(apk.read_bytes())
        name_length, extra_length = struct.unpack_from("<HH", data, offset + 26)
        data[offset + 30 + name_length + extra_length] ^= 1
        apk.write_bytes(data)
        with self.assertRaisesRegex(RuntimeError, "CRC failure.*classes.dex"):
            self.validate(apk)

    def test_duplicate_and_malformed_archives_fail(self):
        apk = self.apk()
        with warnings.catch_warnings():
            warnings.simplefilter("ignore", UserWarning)
            with zipfile.ZipFile(apk, "a") as archive:
                archive.writestr("classes.dex", b"other dex")
        with self.assertRaisesRegex(RuntimeError, "Duplicate APK entries"):
            self.validate(apk)
        apk.write_bytes(b"not a ZIP")
        with self.assertRaisesRegex(RuntimeError, "APK validation failed"):
            self.validate(apk)

    def test_reused_release_is_validated_before_creating_pages_chunks(self):
        apk = self.apk(omit=("AndroidManifest.xml",))
        apk = apk.rename(self.root / "fumo-keyboard-fixture.apk")
        (self.root / "release.json").write_text(
            json.dumps(
                {
                    "file": apk.name,
                    "sha256": hashlib.sha256(apk.read_bytes()).hexdigest(),
                }
            )
        )
        with self.assertRaisesRegex(RuntimeError, "AndroidManifest.xml"):
            release.prepare_site(self.root)

    def test_complete_crc_valid_but_stale_native_payload_is_rejected(self):
        native = self.root / "stripped-native"
        for abi in release.RELEASE_ABIS:
            (native / abi).mkdir(parents=True)
            for library in release.required_native_libraries(abi):
                (native / abi / library).write_bytes(
                    self.entries[f"lib/{abi}/{library}"]
                )
        apk = self.apk()
        self.assertEqual(
            list(release.RELEASE_ABIS),
            release.validate_apk(
                apk,
                license_directory=self.licenses,
                native_directory=native,
                qnn_asset_directory=self.qnn_assets,
                language_catalog=self.language_catalog,
            ),
        )
        # Keep the same length, so this proves content freshness rather than
        # merely noticing a file-size difference or a corrupt ZIP CRC.
        producer = native / "arm64-v8a" / "libime_bindings.so"
        old = producer.read_bytes()
        producer.write_bytes(bytes([old[0] ^ 1]) + old[1:])
        with zipfile.ZipFile(apk) as archive:
            self.assertIsNone(archive.testzip())
        with self.assertRaisesRegex(
            RuntimeError, "native payload differs.*libime_bindings.so"
        ):
            release.validate_apk(
                apk,
                license_directory=self.licenses,
                native_directory=native,
                qnn_asset_directory=self.qnn_assets,
                language_catalog=self.language_catalog,
            )

    def test_native_producer_must_include_every_library_for_each_abi(self):
        with self.assertRaisesRegex(RuntimeError, "native producer output is missing"):
            release.validate_apk(
                self.apk(),
                license_directory=self.licenses,
                native_directory=self.root / "missing-producer",
            )

    def insert_before_central_directory(self, apk, data):
        body = bytearray(apk.read_bytes())
        eocd = body.rindex(b"PK\x05\x06")
        offset = struct.unpack_from("<I", body, eocd + 16)[0]
        body[offset:offset] = data
        struct.pack_into("<I", body, eocd + len(data) + 16, offset + len(data))
        apk.write_bytes(body)

    def test_complete_crc_valid_apk_with_large_abandoned_zip_hole_is_rejected(self):
        apk = self.apk()
        self.insert_before_central_directory(apk, bytes(2 * 1024 * 1024))
        with zipfile.ZipFile(apk) as archive:
            self.assertIsNone(archive.testzip())
            self.assertEqual(2 * 1024 * 1024, release.apk_unused_bytes(apk, archive))
        with self.assertRaisesRegex(RuntimeError, "unreferenced bytes"):
            self.validate(apk)

    def test_apk_signing_block_is_metadata_not_an_archive_hole(self):
        apk = self.apk()
        self.insert_before_central_directory(
            apk, struct.pack("<QQ", 24, 24) + b"APK Sig Block 42"
        )
        with zipfile.ZipFile(apk) as archive:
            self.assertEqual(0, release.apk_unused_bytes(apk, archive))
        self.assertEqual(list(release.RELEASE_ABIS), self.validate(apk))

    def test_streamed_zip64_descriptors_and_local_alignment_extra_are_counted(self):
        class NonSeekable(io.BytesIO):
            def seek(self, *args):
                raise OSError("streaming ZIP writer")

        output = NonSeekable()
        with zipfile.ZipFile(output, "w", compression=zipfile.ZIP_STORED) as archive:
            for name, data in self.entries.items():
                info = zipfile.ZipInfo(name)
                info.extra = struct.pack("<HH", 0x1234, 4096) + bytes(4096)
                with archive.open(info, "w", force_zip64=True) as entry:
                    entry.write(data)
        apk = self.root / "streamed.apk"
        apk.write_bytes(output.getvalue())
        with zipfile.ZipFile(apk) as archive:
            self.assertTrue(all(entry.flag_bits & 8 for entry in archive.infolist()))
            self.assertIsNone(archive.testzip())
            self.assertEqual(0, release.apk_unused_bytes(apk, archive))
        self.assertEqual(list(release.RELEASE_ABIS), self.validate(apk))


if __name__ == "__main__":
    unittest.main()
