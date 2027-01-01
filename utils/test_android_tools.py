"""Host-only tests. All ADB commands and package inspection are simulated."""

import argparse
import json
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import android_tools
from audit_release_startup import verify_apk
from android_ui import Device


class AndroidToolsTest(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        self.config = self.root / "device.json"
        self.enterContext(patch.object(android_tools, "DEVICE_CONFIG", self.config))
        self.check_output = self.enterContext(
            patch.object(android_tools.subprocess, "check_output")
        )
        self.enterContext(
            patch(
                "android_tools.open",
                create=True,
                side_effect=lambda *a: (self.root / "lock").open("a"),
            )
        )
        self.config.write_text(
            json.dumps(dict(serial="target", manufacturer="Vendor", model="Example"))
        )

    def test_no_adb_without_explicit_approval(self):
        for target in ("other", "target-alias", "../invalid"):
            with self.assertRaises(RuntimeError), android_tools.device_session(target):
                self.fail("Unapproved device reached test setup")
        self.config.unlink()
        with self.assertRaises(RuntimeError), android_tools.device_session("target"):
            self.fail("Missing configuration reached test setup")
        self.check_output.assert_not_called()

    def test_offline_and_wrong_model_cannot_enter_setup_or_cleanup(self):
        for responses in (
            ["other device\ntarget offline\n"],
            ["target device\n", "Vendor", "Wrong"],
            ["target device\n", "Other"],
        ):
            self.check_output.side_effect = responses
            with (
                self.assertRaises(RuntimeError),
                android_tools.device_session("target"),
            ):
                self.fail("Incorrect identity reached the audit")
        for call in self.check_output.call_args_list:
            command = call.args[0]
            if command != ["adb", "devices", "-l"]:
                self.assertEqual(
                    command[:-1], ["adb", "-s", "target", "shell", "getprop"]
                )

    def test_verified_session_pins_commands(self):
        self.check_output.side_effect = [
            "target device product:test\nother device",
            "vendor\n",
            "Example\n",
        ]
        with android_tools.device_session("target") as command:
            self.assertEqual(command, ["adb", "-s", "target"])

    def test_failed_probe_is_never_treated_as_missing_app_data(self):
        def shell(*args):
            self.assertEqual(args[:2], ("run-as", "example.app"))
            return subprocess.run(
                args[2:], text=True, capture_output=True, check=True
            ).stdout.strip()

        path = str(self.root / "file with spaces")
        probe = android_tools.app_path_exists
        self.assertFalse(probe(shell, "example.app", path))
        Path(path).touch()
        self.assertTrue(probe(shell, "example.app", path))
        self.assertTrue(probe(shell, "example.app", str(self.root), directory=True))
        with self.assertRaises(subprocess.CalledProcessError):
            probe(shell, "example.app", path, directory=True)
        with self.assertRaises(RuntimeError):
            probe(lambda *args: "offline", "example.app", path)

    def test_build_tool_version_is_numeric_and_stable(self):
        for version in ("9.0.1", "10.0.2", "11.0.0-rc1"):
            tool = self.root / "build-tools" / version / "aapt2"
            tool.parent.mkdir(parents=True)
            tool.touch()
        with patch.object(android_tools, "sdk_path", return_value=self.root):
            self.assertEqual(android_tools.build_tool("aapt2").parent.name, "10.0.2")
            with self.assertRaises(RuntimeError):
                android_tools.build_tool("absent")

    def test_diagnostic_paths_resolve_before_validation(self):
        root = android_tools.ROOT
        report = root / "android/build/reports/ui.png"
        self.assertEqual(android_tools.report_path(report), report)
        self.assertEqual(android_tools.report_path(self.root), self.root)
        link = self.root / "sources"
        link.symlink_to(root / "utils", target_is_directory=True)
        for path in (root / "AGENTS.md", root / "dump.xml", link / "dump.xml"):
            with self.assertRaises(argparse.ArgumentTypeError):
                android_tools.report_path(path)

    def test_ui_dump_is_unique_and_removed_on_failure(self):
        device = Device(Path("adb"), "target")
        paths = []
        for data in [b"<hierarchy/>", RuntimeError("failed")]:
            with patch.object(Device, "run", side_effect=[b"", data, b""]) as run:
                if isinstance(data, Exception):
                    with self.assertRaises(RuntimeError):
                        device.nodes()
                else:
                    self.assertEqual(device.nodes(), [])
                path = run.call_args_list[0].args[-1]
                paths.append(path)
                run.assert_called_with("shell", "rm", "-f", path)
        self.assertNotEqual(*paths)

    def test_qa_apk_identity_and_debuggable_flag(self):
        valid = "package: name='app.releasecheck' versionCode='2'\nnative-code: 'arm64-v8a'\n"
        for badging in (
            valid.replace(".releasecheck", ""),
            valid + "application-debuggable\n",
            valid.replace("arm64-v8a", "x86_64"),
        ):
            self.check_output.return_value = badging
            with self.assertRaises(RuntimeError):
                verify_apk("aapt2", "qa.apk", "app.releasecheck", release=True)
        self.check_output.return_value = valid
        verify_apk("aapt2", "qa.apk", "app.releasecheck", release=True)


class EncoderReportTest(unittest.TestCase):
    def test_encoder_verification_checks_both_padded_and_valid_frames(self):
        from qnn_probe.run_encoder_probe import validate_report

        fixture = {
            "files": {
                "features.f32": "padded",
                "original-features.f32": "input",
                "encoder.onnx": "model",
            },
            "frames": 8,
            "validFrames": 4,
        }
        report = {
            "featuresSha256": "padded",
            "originalFeaturesSha256": "input",
            "modelSha256": "model",
        }
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            for name in ("cpu-output.f32", "qnn-output.f32"):
                (root / name).write_bytes(bytes(4 * 320 * 4))
            padded = root / "qnn-full-output.f32"
            padded.write_bytes(bytes(8 * 320 * 4))
            validate_report(report, fixture, root, False)
            with self.assertRaises(ValueError):
                validate_report(dict(report, modelSha256="other"), fixture, root, False)
            padded.write_bytes(bytes(4 * 320 * 4))
            with self.assertRaises(ValueError):
                validate_report(report, fixture, root, False)

    def test_cpu_sweep_must_pass_all_expected_cases(self):
        from qnn_probe.run_encoder_probe import validate_report

        report = {"cpuSweepPassed": True, "expectedCases": 2, "cases": [{}, {}]}
        validate_report(report, {}, None, True)
        for change in ({"cpuSweepPassed": False}, {"expectedCases": 3}, {"cases": []}):
            with self.assertRaises(ValueError):
                validate_report(report | change, {}, None, True)


class TraceCleanupTest(unittest.TestCase):
    def test_profile_removes_only_its_trace_even_if_pull_fails(self):
        import profile_android_keyboard as profiler

        paths = set()
        for fail in (False, True):
            with (
                tempfile.TemporaryDirectory() as output,
                patch.object(profiler.subprocess, "run") as run,
                patch.object(profiler.subprocess, "Popen"),
                patch.object(profiler.time, "sleep"),
                patch.object(profiler, "run_benchmark"),
            ):

                def invoke(command, **kwargs):
                    if fail and "pull" in command:
                        raise RuntimeError("pull failed")
                    return subprocess.CompletedProcess(command, 0, "42\n", "")

                run.side_effect = invoke
                args = argparse.Namespace(output=Path(output))
                prefix = ["adb", "-s", "target"]
                if fail:
                    with self.assertRaisesRegex(RuntimeError, "pull failed"):
                        profiler.profile(args, "fixture", prefix)
                else:
                    profiler.profile(args, "fixture", prefix)
                commands = [call.args[0][len(prefix) :] for call in run.call_args_list]
                remote = next(c[-1] for c in commands if "perfetto" in c)
                paths.add(remote)
                self.assertIn(
                    ["pull", remote, str(args.output / "native.trace")], commands
                )
                self.assertIn(["shell", f"rm -f {remote}"], commands)
                self.assertIn(
                    ["shell", "setprop debug.fumo.egl_timestamps 42"], commands
                )
        self.assertEqual(len(paths), 2)
