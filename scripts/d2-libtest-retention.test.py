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
            "source_sha": h.SOURCE, "source_tree": h.TREE, "tool_sha": self.tool,
            "helper_sha256": "b" * 64})
        self.headers = patch.object(h, "inspect_headers", return_value={
            "arch": "arm64", "libraries": ["/usr/lib/libSystem.B.dylib"], "rpaths": [],
            "minimum_os": "13.0", "sdk_load_commands": ["15.0"], "signature": ["unsigned"]})
        # Exercise actual sampling/guard code against synthetic values only.
        self.loads = patch.object(h.os, "getloadavg", return_value=(1.0, 2.0, 3.0))
        self.resources = patch.object(h.shutil, "disk_usage", return_value=SimpleNamespace(free=20 * 1024**3))
        self.public = patch.object(h, "emit_public")
        self.process = patch.object(h.subprocess, "run", side_effect=AssertionError("no real process"))
        for mocker in (self.source, self.headers, self.loads, self.resources, self.public, self.process):
            value = mocker.start()
            if mocker is self.public:
                self.emitter = value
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

    def test_initial_load_refusal_exposes_exact_sample_without_copy(self):
        with patch.object(h.os, "getloadavg", return_value=(1.0, 20.0, 3.0)) as loads, \
                patch.object(h, "copy_exact") as copy, patch.object(h, "inspect_headers") as headers:
            self.assertFalse(self.run_stage())
            loads.assert_called_once_with()
            copy.assert_not_called()
            headers.assert_not_called()
        value = json.loads(self.emitter.call_args.args[0])
        self.assertEqual(value["reason"], "load-guard")
        self.assertEqual(value["resources"][0]["load"], [1.0, 20.0, 3.0])
        self.assertEqual(value["resources"][0]["phase"], "before-copy")
        self.assertEqual(value["resources"][0]["free_bytes"], 20 * 1024**3)
        self.assertEqual(value["progress"], {"started": "before-copy-guard", "completed": "candidate"})
        self.emitter.assert_called_once()

    def test_final_load_refusal_preserves_both_samples_and_honest_progress(self):
        with patch.object(h.os, "getloadavg", side_effect=[(1, 2, 3), (21, 2, 3)]) as loads:
            self.assertFalse(self.run_stage())
            self.assertEqual(loads.call_count, 2)
        value = json.loads(self.emitter.call_args.args[0])
        self.assertEqual([s["phase"] for s in value["resources"]], list(h.PHASES))
        self.assertEqual(value["progress"], {"started": "final-before-publish-guard", "completed": "metadata"})
        self.assertFalse(value["stage_complete"])
        self.assertFalse((self.out / "payload").exists())

    def test_low_free_refusal_at_each_guard_retains_actual_free(self):
        for phase in h.PHASES:
            # Initial refusal leaves no staging directory for the final subcase.
            if phase == "final-before-publish":
                free_values = [SimpleNamespace(free=20 * 1024**3), SimpleNamespace(free=0)]
            else:
                free_values = [SimpleNamespace(free=0)]
            with self.subTest(phase=phase), patch.object(h.shutil, "disk_usage", side_effect=free_values):
                self.assertFalse(self.run_stage())
                value = json.loads(self.emitter.call_args.args[0])
                self.assertEqual(value["reason"], "copy-headroom")
                self.assertEqual(value["resources"][-1]["phase"], phase)
                self.assertEqual(value["resources"][-1]["free_bytes"], 0)

    def test_started_headers_does_not_claim_completed_headers(self):
        with patch.object(h, "inspect_headers", side_effect=h.Refused("non-system-linkage")):
            self.assertFalse(self.run_stage())
        value = json.loads(self.emitter.call_args.args[0])
        self.assertEqual(value["progress"], {"started": "headers", "completed": "copy"})
        self.assertIsNone(value["headers"])

    def test_complete_public_record_has_exact_members_identities_and_portable_fields(self):
        self.assertTrue(self.run_stage())
        self.emitter.assert_called_once()
        encoded = self.emitter.call_args.args[0]
        value = json.loads(encoded)
        self.assertLessEqual(len(encoded), 32 * 1024)
        self.assertEqual(value["schema"], "talkqte.d2-retention.v1")
        self.assertTrue(value["stage_complete"])
        self.assertFalse(value["uploaded"])
        self.assertEqual(value["identity"]["source_sha"], h.SOURCE)
        self.assertEqual(value["identity"]["tool_sha"], self.tool)
        self.assertEqual(value["identity"]["helper_sha256"], "b" * 64)
        self.assertEqual({e["name"] for e in value["members"]}, set(h.MEMBERS))
        for entry in value["members"]:
            item = self.out / "payload" / entry["name"]
            self.assertEqual(entry["bytes"], item.stat().st_size)
            self.assertEqual(entry["sha256"], h.digest(item))
        self.assertEqual(value["headers"], {"arch": "arm64", "minimum_os": "13.0",
                         "sdk_load_commands": ["15.0"], "libraries": ["/usr/lib/libSystem.B.dylib"],
                         "rpaths": [], "signature": "unsigned"})
        self.assertEqual(len(value["resources"]), 2)
        self.assertNotIn(str(self.root), encoded.decode())

    def test_public_record_drops_raw_tool_environment_path_and_signature_strings(self):
        private = {"arch": "arm64", "libraries": ["/usr/lib/libSystem.B.dylib"],
                   "rpaths": [], "minimum_os": "13.0", "sdk_load_commands": ["15.0"],
                   "signature": ["Identifier=synthetic-private", "Signature=adhoc"],
                   "rustc": "synthetic-private", "os": "/synthetic/private", "env": "synthetic-private"}
        with patch.object(h, "inspect_headers", return_value=private):
            self.assertTrue(self.run_stage())
        encoded = self.emitter.call_args.args[0]
        self.assertNotIn(b"synthetic-private", encoded)
        self.assertNotIn(b"/synthetic/private", encoded)
        self.assertEqual(json.loads(encoded)["headers"]["signature"], "adhoc")

    def test_public_cap_failure_prevents_success_without_second_emission(self):
        with patch.object(h, "PUBLIC_CAP", 32):
            self.assertFalse(self.run_stage())
        self.emitter.assert_not_called()
        refusal = json.loads((self.out / "diagnostics/refusal.json").read_text())
        self.assertEqual(refusal["reason"], "public-cap")

    def test_public_write_or_flush_failure_refuses_upload_without_retry(self):
        self.emitter.side_effect = OSError("synthetic-private failure")
        self.assertFalse(self.run_stage())
        self.emitter.assert_called_once()
        refusal = json.loads((self.out / "diagnostics/refusal.json").read_text())
        self.assertEqual(refusal["reason"], "OSError")
        self.assertNotIn("synthetic-private", json.dumps(refusal))

    def test_public_identity_failure_prevents_success(self):
        with patch.dict(h.os.environ, {"GITHUB_RUN_ID": "/synthetic/private"}):
            self.assertFalse(self.run_stage())
        self.emitter.assert_not_called()

    def test_extra_stage_member_refuses_fixed_membership(self):
        def extra(binary, work):
            (work / "unexpected.txt").write_text("fictional")
            return {"arch": "arm64", "libraries": ["/usr/lib/libSystem.B.dylib"],
                    "rpaths": [], "minimum_os": "13.0", "sdk_load_commands": ["15.0"],
                    "signature": ["unsigned"]}
        with patch.object(h, "inspect_headers", side_effect=extra), \
                patch.object(h, "emit_public"):
            self.assertFalse(self.run_stage())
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


class ResourceDiagnostics(unittest.TestCase):
    def sample(self, loads=(1, 2, 3), free=20 * 1024**3, phase="before-copy"):
        observations = []
        with patch.object(h.os, "getloadavg", return_value=loads) as load_mock, \
                patch.object(h.shutil, "disk_usage", return_value=SimpleNamespace(free=free)) as disk_mock:
            try:
                result = h.headroom(Path("/synthetic/never-read"), 1, phase, observations)
            except h.Refused as error:
                result = str(error)
            load_mock.assert_called_once_with()
            disk_mock.assert_called_once()
        return result, observations

    def test_threshold_unchanged_below_twenty_accepts_twenty_refuses(self):
        accepted, _ = self.sample(loads=(19.999, 0, 1))
        self.assertIsInstance(accepted, dict)
        refused, samples = self.sample(loads=(20, 0, 1))
        self.assertEqual(refused, "load-guard")
        self.assertEqual(samples[0]["load"], [20, 0, 1])

    def test_nonfinite_negative_and_missing_samples_are_strict_json_and_refuse(self):
        for loads in ((float("nan"), 2, 3), (float("inf"), 2, 3), (-1, 2, 3), (1, 2)):
            with self.subTest(loads=loads):
                result, samples = self.sample(loads=loads)
                self.assertEqual(result, "load-guard")
                encoded = json.dumps(samples, allow_nan=False)
                self.assertNotIn("NaN", encoded)
                self.assertNotIn("Infinity", encoded)

    def test_sampling_errors_keep_both_markers_and_never_exception_arguments(self):
        samples = []
        with patch.object(h.os, "getloadavg", side_effect=OSError("/synthetic/private")) as loads, \
                patch.object(h.shutil, "disk_usage", side_effect=OSError("synthetic-secret")) as disk:
            with self.assertRaisesRegex(h.Refused, "load-guard"):
                h.headroom(Path("."), 1, "before-copy", samples)
            loads.assert_called_once_with()
            disk.assert_called_once()
        self.assertEqual(samples[0]["load_error"], "sampling-error")
        self.assertEqual(samples[0]["free_error"], "sampling-error")
        self.assertNotIn("synthetic", json.dumps(samples))

    def test_disk_sampling_error_preserved_without_second_load_sample(self):
        samples = []
        with patch.object(h.os, "getloadavg", return_value=(1, 2, 3)) as loads, \
                patch.object(h.shutil, "disk_usage", side_effect=OSError("synthetic-secret")):
            with self.assertRaisesRegex(h.Refused, "disk-sample"):
                h.headroom(Path("."), 0, "final-before-publish", samples)
            loads.assert_called_once_with()
        self.assertEqual(samples[0]["phase"], "final-before-publish")
        self.assertIsNone(samples[0]["free_bytes"])

    def test_third_sample_refused_before_sampling(self):
        samples = [{}, {}]
        with patch.object(h.os, "getloadavg") as loads, patch.object(h.shutil, "disk_usage") as disk:
            with self.assertRaisesRegex(h.Refused, "resource-count"):
                h.headroom(Path("."), 0, "final-before-publish", samples)
            loads.assert_not_called()
            disk.assert_not_called()


class PublicDiagnostics(unittest.TestCase):
    def setUp(self):
        self.identity = {"source_sha": h.SOURCE, "source_tree": h.TREE,
                         "tool_sha": "a" * 40, "helper_sha256": "b" * 64}
        self.refusal = {"cargo_exit": 0, "collector_exit": 0, "resources": [],
                        "progress": {"started": "candidate", "completed": None}}
        self.environment = patch.dict(h.os.environ, {"GITHUB_RUN_ID": "1", "GITHUB_RUN_ATTEMPT": "1"})
        self.environment.start()
        self.addCleanup(self.environment.stop)

    def test_allowlist_discards_unknown_identity_and_refusal_keys_without_io(self):
        self.identity["private"] = "/synthetic/secret"
        self.refusal["env"] = "synthetic-secret"
        with patch.object(h, "digest", side_effect=AssertionError("no new reads")), \
                patch.object(h.subprocess, "run", side_effect=AssertionError("no process")):
            value = h.public_record(self.identity, self.refusal, {}, None, False)
        self.assertNotIn(b"synthetic", value)
        self.assertEqual(set(json.loads(value)["identity"]),
                         {"source_sha", "source_tree", "tool_sha", "helper_sha256", "run_id", "run_attempt"})

    def test_unknown_filename_cannot_become_public(self):
        with self.assertRaisesRegex(h.Refused, "public-members"):
            h.public_record(self.identity, self.refusal, {"/synthetic/private": {}}, None, False)

    def test_unknown_reason_and_progress_cannot_become_public(self):
        self.refusal["reason"] = "synthetic-secret"
        with self.assertRaisesRegex(h.Refused, "public-reason"):
            h.public_record(self.identity, self.refusal, {}, None, False)
        del self.refusal["reason"]
        self.refusal["progress"]["started"] = "/synthetic/private"
        with self.assertRaisesRegex(h.Refused, "public-progress"):
            h.public_record(self.identity, self.refusal, {}, None, False)

    def test_incomplete_success_cannot_enable_upload(self):
        with self.assertRaisesRegex(h.Refused, "public-incomplete"):
            h.public_record(self.identity, self.refusal, {}, None, True)

    def test_fixed_size_and_hash_fields_reject_arbitrary_text(self):
        for entry in ({"bytes": 3, "sha256": "synthetic-secret"},
                      {"bytes": "synthetic-secret", "sha256": "b" * 64}):
            with self.subTest(entry=entry), self.assertRaises(h.Refused):
                h.public_record(self.identity, self.refusal, {"talkqte_lib.default": entry}, None, False)

    def test_emit_one_record_and_flush_without_raw_output(self):
        encoded = h.public_record(self.identity, self.refusal, {}, None, False)
        with patch.object(h.sys, "stdout") as output:
            output.write.return_value = len(encoded)
            h.emit_public(encoded)
            output.write.assert_called_once_with(encoded.decode("ascii"))
            output.flush.assert_called_once_with()

    def test_short_stdout_write_refuses_before_flush(self):
        with patch.object(h.sys, "stdout") as output:
            output.write.return_value = 0
            with self.assertRaisesRegex(h.Refused, "public-short-write"):
                h.emit_public(b"{}\n")
            output.write.assert_called_once()
            output.flush.assert_not_called()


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
