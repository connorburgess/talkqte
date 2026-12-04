"""Pure parser/staging mocks only. No permission to execute is implied."""
import importlib.util
import io
import json
from pathlib import Path
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import patch

SPEC = importlib.util.spec_from_file_location(
    "retention", Path(__file__).with_name("d2-libtest-retention.py"))
h = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(h)


class Receipt(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        manifest = self.root / "src-tauri/Cargo.toml"
        manifest.parent.mkdir()
        manifest.write_text('[package]\nname="talkqte"\nversion="0.1.0"\n')
        self.message = {
            "reason": "compiler-artifact",
            "manifest_path": str(manifest),
            "package_id": self.root.joinpath("src-tauri").as_uri().replace("file:", "path+file:") + "#talkqte@0.1.0",
            "target": {"name": "talkqte_lib", "src_path": str(self.root / "src-tauri/src/lib.rs"),
                       "kind": ["staticlib", "cdylib", "rlib"],
                       "crate_types": ["staticlib", "cdylib", "rlib"], "test": True},
            "profile": {"test": True, "opt_level": "0", "debuginfo": 2,
                        "debug_assertions": True, "overflow_checks": True},
            "features": [], "fresh": False,
            "executable": str(self.root / "src-tauri/target/debug/deps/talkqte_lib-synthetic"),
        }
        self.finish = {"reason": "build-finished", "success": True}

    def collect(self, *messages):
        raw = io.BytesIO()
        data = b"".join(m if isinstance(m, bytes) else (json.dumps(m) + "\n").encode() for m in messages)
        result = h.collect(io.BytesIO(data), raw, self.root)
        return result, raw.getvalue()

    def test_default_root_before_success_boundary(self):
        result, _ = self.collect(self.message, self.finish, b"test fictional ... ok\n")
        self.assertTrue(result["ok"])
        self.assertEqual(result["candidate"]["features"], [])
        self.assertTrue(result["candidate"]["test_profile"])

    def test_normal_root_library_then_default_libtest_is_accepted(self):
        ordinary = {**self.message, "profile": {**self.message["profile"], "test": False},
                    "executable": None}
        result, _ = self.collect(ordinary, self.message, self.finish)
        self.assertTrue(result["ok"])
        self.assertEqual(result["candidate"]["executable"],
                         "src-tauri/target/debug/deps/talkqte_lib-synthetic")

    def test_only_normal_root_library_has_no_test_candidate(self):
        ordinary = {**self.message, "profile": {**self.message["profile"], "test": False},
                    "executable": None}
        result, _ = self.collect(ordinary, self.finish)
        self.assertFalse(result["ok"])
        self.assertIn("root-count", result["errors"])
        self.assertNotIn("test-profile", result["errors"])

    def test_mixed_and_build_script_env_remain_private(self):
        result, raw = self.collect(
            b"fictional mixed text\n", {"reason": "build-script-executed",
            "env": [["FICTIONAL", "private-synthetic-value"]], "out_dir": "/synthetic/private"},
            self.message, self.finish)
        self.assertTrue(result["ok"])
        self.assertIn(b"private-synthetic-value", raw)
        self.assertNotIn("private-synthetic-value", json.dumps(result))
        self.assertNotIn("/synthetic/private", json.dumps(result))

    def test_malformed_json_fails_without_echoing_input(self):
        result, _ = self.collect(b'{"fictional-secret": broken\n', self.message, self.finish)
        self.assertFalse(result["ok"])
        self.assertIn("malformed-message", result["errors"])
        self.assertNotIn("fictional-secret", json.dumps(result))

    def test_duplicate_root_before_boundary_refused(self):
        result, _ = self.collect(self.message, self.message, self.finish)
        self.assertIn("duplicate-root", result["errors"])

    def test_post_boundary_cannot_add_or_replace_root(self):
        other = {**self.message, "features": ["timing-log"]}
        result, _ = self.collect(self.message, self.finish, other)
        self.assertTrue(result["ok"])
        self.assertEqual(result["candidate"]["features"], [])

    def test_root_only_after_boundary_is_not_selected(self):
        result, _ = self.collect(self.finish, self.message)
        self.assertIn("root-count", result["errors"])

    def test_missing_boundary_refused(self):
        result, _ = self.collect(self.message)
        self.assertIn("missing-build-finished", result["errors"])

    def test_unsuccessful_build_boundary_refused(self):
        result, _ = self.collect(self.message, {"reason": "build-finished", "success": False})
        self.assertIn("build-failed", result["errors"])

    def test_wrong_default_profile_features_and_root_refused(self):
        changes = [
            {"features": ["native-audio-spike"]},
            {"profile": {"test": False}},
            {"manifest_path": "/synthetic/other/Cargo.toml"},
            {"package_id": "registry+https://example.com/#talkqte@0.1.0"},
            {"target": {**self.message["target"], "src_path": "/synthetic/other/lib.rs"}},
            {"target": {**self.message["target"], "kind": ["lib"]}},
        ]
        for change in changes:
            with self.subTest(change=change):
                result, _ = self.collect({**self.message, **change}, self.finish)
                self.assertFalse(result["ok"])

    def test_null_and_escaping_executable_refused(self):
        for name in (None, "/synthetic/outside", str(self.root / "src-tauri/target/debug/deps/../other")):
            with self.subTest(name=name):
                result, _ = self.collect({**self.message, "executable": name}, self.finish)
                self.assertFalse(result["ok"])

    def test_line_cap_checked_before_storage(self):
        with patch.object(h, "LINE_CAP", 32):
            result, raw = self.collect(b"x" * 64 + b"\n")
        self.assertIn("line-cap", result["errors"])
        self.assertEqual(raw, b"")

    def test_total_receipt_reserves_status_and_summary_space(self):
        with patch.object(h, "RECEIPT_CAP", 1024), patch.object(h, "RECEIPT_RESERVE", 128):
            result, raw = self.collect(b"x\n" * 600)
        self.assertIn("receipt-cap", result["errors"])
        self.assertLessEqual(len(raw), 896)

    def test_non_root_artifact_is_not_substituted(self):
        other = {**self.message, "target": {**self.message["target"], "name": "other_lib"}}
        result, _ = self.collect(other, self.finish)
        self.assertIn("root-count", result["errors"])


class Staging(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name) / "source"
        self.root.mkdir()
        self.out = Path(self.temp.name) / "owned"
        self.out.mkdir()
        self.relative = "src-tauri/target/debug/deps/talkqte_lib-synthetic"
        binary = self.root / self.relative
        binary.parent.mkdir(parents=True)
        binary.write_bytes(b"fictional-not-a-native-executable")
        binary.chmod(0o700)
        for name in ("LICENSE", "THIRD-PARTY-NOTICES.txt", "src-tauri/Cargo.toml",
                     "src-tauri/Cargo.lock", "rust-toolchain.toml", "src-tauri/build.rs",
                     "src-tauri/src/lib.rs", "src-tauri/src/meeting_history/descriptor.rs",
                     "src-tauri/src/playback/decoder/descriptor_macos.rs"):
            path = self.root / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text("fictional source")
        h.write_json(self.out / "receipt.json", {
            "ok": True, "build_success": True, "build_finished": True,
            "candidate": {"executable": self.relative}})
        self.tool = "a" * 40
        self.source = patch.object(h, "check_source", return_value={
            "source_sha": h.SOURCE, "source_tree": h.TREE, "tool_sha": self.tool})
        self.headers = patch.object(h, "inspect_headers", return_value={"arch": "arm64"})
        self.resources = patch.object(h, "headroom", return_value={"free_bytes": 20 * 1024**3})
        self.process = patch.object(h.subprocess, "run", side_effect=AssertionError("no real process"))
        for mocker in (self.source, self.headers, self.resources, self.process):
            mocker.start()
            self.addCleanup(mocker.stop)
        self.environment = patch.dict(h.os.environ, {
            "GITHUB_RUN_ID": "1", "GITHUB_RUN_ATTEMPT": "1",
            "GITHUB_WORKFLOW_REF": "fictional/workflow@ref"})
        self.environment.start()
        self.addCleanup(self.environment.stop)

    def run_stage(self, cargo=0, collector=0):
        return h.stage(self.root, self.out, self.tool, cargo, collector)

    def test_success_hashes_caps_and_complete_before_payload(self):
        self.assertTrue(self.run_stage())
        payload = self.out / "payload"
        manifest = json.loads((payload / "provenance.json").read_text())
        self.assertTrue(manifest["complete"])
        self.assertFalse(manifest["native_case_executed"])
        self.assertEqual(h.digest(payload / "talkqte_lib.default"), manifest["binary"]["sha256"])
        self.assertLessEqual(sum(p.stat().st_size for p in payload.iterdir()), h.STAGE_CAP)

    def test_cargo_and_collector_statuses_independently_block_copy(self):
        for cargo, collector in ((7, 0), (0, 1), (7, 1)):
            with self.subTest(cargo=cargo, collector=collector), patch.object(h, "copy_exact") as copy:
                self.assertFalse(self.run_stage(cargo, collector))
                copy.assert_not_called()
                refusal = json.loads((self.out / "diagnostics/refusal.json").read_text())
                self.assertEqual(refusal["cargo_exit"], cargo)
                self.assertEqual(refusal["collector_exit"], collector)

    def test_oversize_measured_before_copy_and_headers(self):
        binary = self.root / self.relative
        _, info = h.checked_file(self.root, Path(self.relative))
        fake = type("Info", (), {"st_size": h.STAGE_CAP})()
        with patch.object(h, "checked_file", return_value=(binary, fake)), \
                patch.object(h, "copy_exact") as copy, patch.object(h, "inspect_headers") as headers:
            self.assertFalse(self.run_stage())
            copy.assert_not_called()
            headers.assert_not_called()
        refusal = json.loads((self.out / "diagnostics/refusal.json").read_text())
        self.assertEqual(refusal["reason"], "binary-over-stage-cap")
        self.assertEqual(refusal["binary_bytes"], h.STAGE_CAP)
        self.assertFalse((self.out / "payload").exists())

    def test_symlink_file_refused(self):
        binary = self.root / self.relative
        binary.unlink()
        binary.symlink_to(self.root / "LICENSE")
        self.assertFalse(self.run_stage())
        self.assertFalse((self.out / "payload").exists())

    def test_symlink_ancestor_refused(self):
        deps = (self.root / self.relative).parent
        deps.rename(deps.with_name("real-deps"))
        deps.symlink_to(deps.with_name("real-deps"), target_is_directory=True)
        self.assertFalse(self.run_stage())

    def test_path_escape_refused(self):
        receipt = json.loads((self.out / "receipt.json").read_text())
        receipt["candidate"]["executable"] = "../unrelated"
        h.write_json(self.out / "receipt.json", receipt)
        self.assertFalse(self.run_stage())

    def test_headroom_failure_precedes_copy(self):
        with patch.object(h, "headroom", side_effect=h.Refused("copy-headroom")), \
                patch.object(h, "copy_exact") as copy:
            self.assertFalse(self.run_stage())
            copy.assert_not_called()

    def test_header_failure_never_publishes_partial_binary(self):
        with patch.object(h, "inspect_headers", side_effect=h.Refused("non-system-linkage")):
            self.assertFalse(self.run_stage())
        self.assertFalse((self.out / "payload").exists())
        self.assertTrue((self.out / "diagnostics/refusal.json").is_file())

    def test_hash_change_after_headers_refused(self):
        def changed(binary, _work):
            binary.write_bytes(b"changed synthetic bytes")
            return {}
        with patch.object(h, "inspect_headers", side_effect=changed):
            self.assertFalse(self.run_stage())
        self.assertFalse((self.out / "payload").exists())

    def test_metadata_reserve_checked_before_growth(self):
        with patch.object(h, "json_bytes", return_value=b"x" * h.METADATA_RESERVE):
            # The refusal writer is separately capped; this synthetic encoder
            # also exceeds that cap, so refusal itself must fail closed.
            with self.assertRaises(h.Refused):
                self.run_stage()
        self.assertFalse((self.out / "payload").exists())

    def test_copy_short_or_raced_failure_is_not_rebuilt(self):
        with patch.object(h, "copy_exact", side_effect=h.Refused("copy-short")):
            self.assertFalse(self.run_stage())
        self.assertFalse((self.out / "payload").exists())

    def test_invalid_status_type_refused(self):
        self.assertFalse(self.run_stage(cargo="0"))
        self.assertFalse((self.out / "payload").exists())


class HeaderMetadata(unittest.TestCase):
    def test_load_and_pre_copy_disk_budgets_refuse(self):
        for loads, free in (((1, 1, 20), 20 * 1024**3),
                            ((1, float("nan"), 1), 20 * 1024**3),
                            ((1, 1), 20 * 1024**3),
                            ((1, 1, 1), h.FREE_FLOOR + h.METADATA_RESERVE)):
            with self.subTest(loads=loads, free=free), \
                    patch.object(h.os, "getloadavg", return_value=loads), \
                    patch.object(h.shutil, "disk_usage", return_value=SimpleNamespace(free=free)):
                with self.assertRaises(h.Refused):
                    h.headroom(Path("."), 1)

    def test_fixed_metadata_tools_are_mocked_and_paths_not_forwarded(self):
        result = self.inspect()
        self.assertEqual(result["minimum_os"], "13.0")
        self.assertEqual(result["sdk_load_commands"], ["15.0"])
        self.assertNotIn("/synthetic/native", json.dumps(result))

    def inspect(self, library="/System/Library/Frameworks/AudioToolbox.framework/AudioToolbox",
                platform="1", signature=(0, "Executable=/synthetic/native\nSignature=adhoc\n"),
                tool_failure=False, sdk="15.0"):
        with tempfile.TemporaryDirectory() as directory:
            stage = Path(directory)
            binary = Path("/synthetic/native")
            def fake(argv, _scratch, _cap):
                if tool_failure:
                    return 1, "synthetic failure"
                if argv[0] == "rustc":
                    return 0, "rustc 1.97.1 (synthetic)\n"
                if argv[0] == "cargo":
                    return 0, "cargo 1.97.1\n"
                if argv[0] == "uname":
                    return 0, "arm64\n"
                if argv[0] == "sw_vers":
                    return 0, "ProductName: macOS\nProductVersion: 15.0\n"
                if argv[0] == "xcrun":
                    return 0, "15.0\n"
                if argv[0] == "file":
                    return 0, "Mach-O 64-bit executable arm64\n"
                if argv[:2] == ["otool", "-L"]:
                    return 0, f"{binary}:\n\t{library} (compatibility version 1.0.0, current version 1.0.0)\n"
                if argv[:2] == ["otool", "-l"]:
                    sdk_line = "" if sdk is None else f" sdk {sdk}\n"
                    return 0, f"{binary}:\n cmd LC_BUILD_VERSION\n cmdsize 32\n platform {platform}\n minos 13.0\n{sdk_line}"
                return signature
            with patch.object(h, "header_command", side_effect=fake), \
                    patch.object(h.subprocess, "run", side_effect=AssertionError("no real metadata process")):
                return h.inspect_headers(binary, stage)

    def test_non_system_dependency_refused(self):
        with self.assertRaisesRegex(h.Refused, "non-system-linkage"):
            self.inspect(library="@rpath/synthetic.dylib")

    def test_wrong_sdk_platform_refused(self):
        with self.assertRaisesRegex(h.Refused, "binary-platform"):
            self.inspect(platform="2")

    def test_binary_sdk_missing_or_invalid_is_not_replaced_by_host_sdk(self):
        for sdk in (None, "n/a", "0.0", "999999.0", "15.1000", "15." + "0" * 100):
            with self.subTest(sdk=sdk), self.assertRaisesRegex(h.Refused, "binary-sdk-missing-or-invalid"):
                self.inspect(sdk=sdk)

    def test_unsigned_status_is_recorded_without_signing(self):
        result = self.inspect(signature=(1, "synthetic: code object is not signed at all"))
        self.assertEqual(result["signature"], ["unsigned"])

    def test_metadata_tool_failure_is_not_launch_fallback(self):
        with self.assertRaisesRegex(h.Refused, "header-tool-failed"):
            self.inspect(tool_failure=True)


class WorkflowGate(unittest.TestCase):
    def test_conflict_guard_precedes_old_lab_checkout_and_setup(self):
        workflow = (Path(__file__).parents[1] / ".github/workflows/checks.yml").read_text()
        lab = workflow.split("  lab-artifact:\n", 1)[1]
        first = lab.split("      - uses:", 1)[0]
        self.assertIn("RETAIN_D2: ${{ inputs.retain_d2_libtest }}", first)
        commands = first.split("        run: |\n", 1)[1].strip().splitlines()
        self.assertEqual(commands[0].strip(), 'test "$RETAIN_D2" != true')
        self.assertIn('test "$REQUESTED_NATIVE_SHA" = "$NATIVE_SHA"', commands[1])


if __name__ == "__main__":
    unittest.main()
