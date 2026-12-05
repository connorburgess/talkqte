"""Synthetic policy tests only: no native build, signing or app invocation."""
import importlib.util
from pathlib import Path
import unittest
from unittest import mock
import tempfile
import signal
from types import SimpleNamespace

SPEC = importlib.util.spec_from_file_location("host_artifact", Path(__file__).with_name("native-acceptance-artifact.py"))
HOST = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(HOST)


class ArtifactPolicy(unittest.TestCase):
    def test_only_effective_sandbox_true(self):
        HOST.validate_entitlements({"com.apple.security.app-sandbox": True})
        for value in [{}, {"com.apple.security.app-sandbox": False},
                      {"com.apple.security.app-sandbox": 1},
                      {"com.apple.security.app-sandbox": True, "com.apple.security.network.client": True},
                      {"com.apple.security.app-sandbox": True, "com.apple.security.device.audio-input": True},
                      {"com.apple.security.app-sandbox": True, "keychain-access-groups": []}]:
            with self.subTest(value=value), self.assertRaises(RuntimeError):
                HOST.validate_entitlements(value)

    def test_compiled_acl_exact_not_only_source_manifest(self):
        commands = ["snapshot", "native_fixture_step"]
        compiled = {"has_app_acl": True, "commands": commands + ["plugin:event|listen", "plugin:event|unlisten"]}
        HOST.validate_allowed(compiled, commands)
        for extra in ["live_status", "provider_keys_status", "start_microphone", "plugin:shell|execute"]:
            with self.subTest(extra=extra), self.assertRaises(RuntimeError):
                HOST.validate_allowed({**compiled, "commands": compiled["commands"] + [extra]}, commands)
        with self.assertRaises(RuntimeError):
            HOST.validate_allowed({**compiled, "has_app_acl": False}, commands)

    def test_resource_headroom_precedes_floor(self):
        self.assertIsNone(HOST.resource_error(15 * HOST.GIB, 10))
        self.assertIsNotNone(HOST.resource_error(5 * HOST.GIB, 1))
        self.assertIsNotNone(HOST.resource_error(15 * HOST.GIB, 21))

    def test_manual_workflow_is_not_a_release_or_launch_trigger(self):
        source = Path(__file__).parents[1].joinpath(".github/workflows/native-acceptance.yml").read_text()
        self.assertIn("  workflow_dispatch:", source)
        self.assertNotIn("  push:", source)
        self.assertNotIn("  pull_request:", source)
        self.assertIn("timeout-minutes: 30", source)
        self.assertIn("persist-credentials: false", source)
        self.assertNotIn("secrets.", source)
        self.assertNotIn("build:release", source)
        self.assertNotIn("rustup toolchain install", source)
        self.assertNotIn("cargo run", source)
        self.assertIn("save-if: false", source)
        self.assertIn("expected_source_sha", source)
        self.assertEqual(source.count("runs-on:"), 1)
        self.assertIn("runs-on: macos-15", source)
        self.assertIn("CARGO_BUILD_JOBS: '1'", source)

    def test_workflow_source_gate_is_literal_and_cleanup_requires_it(self):
        source = Path(__file__).parents[1].joinpath(".github/workflows/native-acceptance.yml").read_text()
        self.assertIn("cache-mode: read", source)
        self.assertNotIn("ref: ${{ inputs.expected_source_sha }}", source)
        self.assertNotIn("cache-mode: write", source)
        gate = source.split("        id: source_gate\n", 1)[1].split("      - name:", 1)[0]
        self.assertNotIn("scripts/", gate)
        self.assertIn('subprocess.check_output(["git", "rev-parse", "HEAD"]', gate)
        self.assertIn('os.environ["GITHUB_SHA"]', gate)
        for step in source.split("      - name:"):
            if "if:" in step and "always()" in step:
                self.assertIn("if: ${{ always() && steps.source_gate.outputs.validated == 'true' }}", step)
        self.assertLess(source.index("id: source_gate"), source.index("python3 scripts/"))

    def test_inline_gate_rejects_drift_without_publishing_cleanup_authority(self):
        source = Path(__file__).parents[1].joinpath(".github/workflows/native-acceptance.yml").read_text()
        gate = source.split("          python3 - <<'PYTHON'\n", 1)[1].split("          PYTHON", 1)[0]
        code = "\n".join(line[10:] for line in gate.splitlines())
        expected = "a" * 40
        for actual, dispatch, value, valid in [
            (expected, expected, expected, True),
            ("b" * 40, expected, expected, False),
            (expected, "b" * 40, expected, False),
            (expected, expected, "not-a-sha", False),
        ]:
            with self.subTest(actual=actual, dispatch=dispatch, value=value), tempfile.TemporaryDirectory() as tmp:
                output = Path(tmp) / "gate-output"
                environment = {"EXPECTED_SOURCE_SHA": value, "GITHUB_SHA": dispatch, "GITHUB_OUTPUT": str(output)}
                with mock.patch.dict(HOST.os.environ, environment), mock.patch.object(HOST.subprocess, "check_output", return_value=actual + "\n"):
                    if valid:
                        exec(compile(code, "literal-workflow-source-gate", "exec"), {})
                        self.assertEqual(output.read_text(), "validated=true\n")
                    else:
                        with self.assertRaises(SystemExit):
                            exec(compile(code, "literal-workflow-source-gate", "exec"), {})
                        self.assertFalse(output.exists())

    def test_locked_offline_cargo_passthrough(self):
        with tempfile.TemporaryDirectory() as tmp, mock.patch.object(HOST, "run_checked") as command:
            HOST.build(Path(tmp))
            argv = command.call_args.args[1]
            self.assertEqual(argv[-3:], ["--", "--locked", "--offline"])
            self.assertEqual(command.call_args.args[2]["CARGO_NET_OFFLINE"], "true")

    def test_spawn_breach_reaps_owned_sigterm_ignoring_group(self):
        child = mock.Mock(pid=424242, returncode=None)
        child.poll.return_value = None
        clock = [0.0]
        def sleep(seconds):
            clock[0] += seconds
        with tempfile.TemporaryDirectory() as tmp, \
                mock.patch.object(HOST.subprocess, "Popen", return_value=child) as spawn, \
                mock.patch.object(HOST.os, "waitid", return_value=None), \
                mock.patch.object(HOST, "guard", side_effect=[None, RuntimeError("breach after spawn")]), \
                mock.patch.object(HOST.os, "killpg") as kill, \
                mock.patch.object(HOST.time, "monotonic", side_effect=lambda: clock[0]), \
                mock.patch.object(HOST.time, "sleep", side_effect=sleep):
            with self.assertRaisesRegex(RuntimeError, "breach after spawn"):
                HOST.run_checked(Path(tmp), ["synthetic-child"])
            self.assertTrue(spawn.call_args.kwargs["start_new_session"])
            self.assertIn(mock.call(424242, signal.SIGTERM), kill.call_args_list)
            self.assertIn(mock.call(424242, signal.SIGKILL), kill.call_args_list)
            self.assertEqual({call.args[0] for call in kill.call_args_list}, {424242})
            child.wait.assert_called_once_with(timeout=2)

    def test_stale_watcher_is_refused_before_command(self):
        with tempfile.TemporaryDirectory() as tmp, mock.patch.object(HOST.subprocess, "Popen") as spawn:
            out = Path(tmp)
            (out / "watch.pid").write_text("synthetic")
            with self.assertRaisesRegex(RuntimeError, "heartbeat missing/stale"):
                HOST.run_checked(out, ["synthetic-child"])
            spawn.assert_not_called()

    def test_completed_leader_live_descendant_is_cleaned_before_reap(self):
        for problem in [None, RuntimeError("breach after leader exit")]:
            child = mock.Mock(pid=424242, returncode=None)
            clock = [0.0]
            def sleep(seconds):
                clock[0] += seconds
            status = SimpleNamespace(si_code=HOST.os.CLD_EXITED, si_status=0)
            guards = [None, problem] if problem else [None, None, None]
            with self.subTest(problem=problem), tempfile.TemporaryDirectory() as tmp, \
                    mock.patch.object(HOST.subprocess, "Popen", return_value=child), \
                    mock.patch.object(HOST.os, "waitid", return_value=status) as observe, \
                    mock.patch.object(HOST, "guard", side_effect=guards), \
                    mock.patch.object(HOST.os, "killpg") as kill, \
                    mock.patch.object(HOST.time, "monotonic", side_effect=lambda: clock[0]), \
                    mock.patch.object(HOST.time, "sleep", side_effect=sleep):
                if problem:
                    with self.assertRaisesRegex(RuntimeError, "breach after leader exit"):
                        HOST.run_checked(Path(tmp), ["synthetic-child"])
                else:
                    HOST.run_checked(Path(tmp), ["synthetic-child"])
                self.assertIn(mock.call(424242, signal.SIGTERM), kill.call_args_list)
                self.assertIn(mock.call(424242, signal.SIGKILL), kill.call_args_list)
                self.assertTrue(observe.call_args.args[2] & HOST.os.WNOWAIT)
                child.poll.assert_not_called()
                child.wait.assert_called_once_with(timeout=2)

    def test_nonzero_exited_leader_still_cleans_its_group(self):
        child = mock.Mock(pid=424242, returncode=None)
        status = SimpleNamespace(si_code=HOST.os.CLD_EXITED, si_status=1)
        with tempfile.TemporaryDirectory() as tmp, \
                mock.patch.object(HOST.subprocess, "Popen", return_value=child), \
                mock.patch.object(HOST.os, "waitid", return_value=status), \
                mock.patch.object(HOST, "guard"), \
                mock.patch.object(HOST, "stop_owned") as stop:
            with self.assertRaisesRegex(RuntimeError, "command failed status1"):
                HOST.run_checked(Path(tmp), ["synthetic-child"])
            stop.assert_called_once_with(child)
            child.poll.assert_not_called()
            child.wait.assert_not_called()


if __name__ == "__main__":
    unittest.main()
