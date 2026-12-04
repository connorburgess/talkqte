"""Opt-in default-libtest receipt and retention; never launches the libtest.

Raw Cargo output stays in bounded private scratch. Public forwarding is fixed
allowlisted metadata only. No installer, compiler runner, native inventory or decoder.
"""
import argparse
import hashlib
import json
import math
import os
from pathlib import Path
import re
import resource
import shutil
import stat
import subprocess
import sys
import tomllib
from urllib.parse import unquote, urlsplit

SOURCE = "dd4d89d8e30e94b18aee5b53aa36ae82cd69c075"
TREE = "07e68badb459a3e69fcdf57a700886fa454b34d6"
MIB = 1024 * 1024
RECEIPT_CAP = 10 * MIB
RECEIPT_RESERVE = 64 * 1024
LINE_CAP = 128 * 1024
STAGE_CAP = 100 * MIB
METADATA_RESERVE = MIB
FAILURE_RESERVE = 64 * 1024
FREE_FLOOR = 5 * 1024 ** 3
PUBLIC_CAP = 32 * 1024
MEMBERS = ("LICENSE", "SHA256SUMS", "THIRD-PARTY-NOTICES.txt",
           "provenance.json", "talkqte_lib.default")
PHASES = ("before-copy", "final-before-publish")
PROGRESS = ("candidate", "before-copy-guard", "copy", "headers", "metadata",
            "final-before-publish-guard", "payload")
PUBLIC_REASONS = frozenset("""
binary-arch binary-over-stage-cap binary-platform binary-sdk-missing-or-invalid
build-failed cargo-or-collector-failed compiler-version copy-hash copy-headroom
copy-short default-features disk-sample duplicate-root executable-field executable-path
feature-fields final-binary-hash final-stage-cap fresh-field header-output-budget
header-output-cap header-scratch-remains header-tool-failed helper-hash host-arch
library-target load-guard malformed-message metadata-cap metadata-reserve
minimum-os-missing missing-linkage non-system-linkage non-system-rpath
non-test-executable not-regular notice-size path-component path-symlink profile-fields
public-arch public-cap public-identity public-incomplete public-integer public-linkage
public-load public-members public-progress public-reason public-resources
public-run-identity public-sample-error public-sdk public-short-write public-signature
public-version receipt-refused resource-count resource-phase root-manifest root-package
root-source signature-status-missing source-changed-before-copy source-changed-during-copy
source-directory source-dirty source-pin stage-already-exists stage-file-type stage-members
staged-path status-fields test-profile tool-sha tool-workflow-dispatch
OSError FileNotFoundError FileExistsError PermissionError NotADirectoryError
IsADirectoryError BrokenPipeError BlockingIOError InterruptedError TimeoutError
ValueError UnicodeDecodeError JSONDecodeError KeyError SubprocessError CalledProcessError TimeoutExpired
""".split())
CASE = "meeting_history::playback::descriptor::codec::tests::native_descriptor_callback_roundtrip"


class Refused(RuntimeError):
    """Only fixed, non-sensitive codes may be forwarded."""


def require(value, code):
    if not value:
        raise Refused(code)


def digest(path):
    h = hashlib.sha256()
    with path.open("rb") as stream:
        for block in iter(lambda: stream.read(65536), b""):
            h.update(block)
    return h.hexdigest()


def json_bytes(value):
    return (json.dumps(value, sort_keys=True, indent=2) + "\n").encode()


def write_json(path, value, cap=METADATA_RESERVE):
    data = json_bytes(value)
    require(len(data) <= cap, "metadata-cap")
    path.write_bytes(data)


def candidate(message, root):
    """Return only the root target; paths stay private until normalized."""
    target = message.get("target")
    if not isinstance(target, dict) or target.get("name") != "talkqte_lib":
        return None
    manifest = root / "src-tauri/Cargo.toml"
    src = root / "src-tauri/src/lib.rs"
    require(message.get("manifest_path") == str(manifest), "root-manifest")
    require(target.get("src_path") == str(src), "root-source")
    package = tomllib.loads(manifest.read_text())["package"]
    identity = urlsplit(message.get("package_id", ""))
    require(identity.scheme in ("path+file", "file") and not identity.netloc,
            "root-package")
    require(Path(unquote(identity.path)) == manifest.parent and
            identity.fragment in (package["version"],
                                  package["name"] + "@" + package["version"]),
            "root-package")
    kinds = {"staticlib", "cdylib", "rlib"}
    require(set(target.get("kind", [])) == kinds and
            set(target.get("crate_types", [])) == kinds and target.get("test") is True,
            "library-target")
    profile = message.get("profile")
    require(isinstance(profile, dict) and type(profile.get("test")) is bool, "test-profile")
    require(profile.get("opt_level") in ("0", "1", "2", "3", "s", "z") and
            profile.get("debuginfo") in (None, 0, 1, 2, "line-directives-only", "line-tables-only") and
            type(profile.get("debug_assertions")) is bool and
            type(profile.get("overflow_checks")) is bool, "profile-fields")
    require(isinstance(message.get("features"), list) and
            all(isinstance(feature, str) for feature in message["features"]), "feature-fields")
    require(isinstance(message.get("fresh"), bool), "fresh-field")
    require("executable" in message, "executable-field")
    executable = message.get("executable")
    if profile["test"] is False:
        # Whole cargo test also builds this ordinary library for linked targets.
        # A valid non-test/null record is not the libtest and must not poison it.
        require(executable is None, "non-test-executable")
        return None
    require(message["features"] == [], "default-features")
    require(isinstance(executable, str) and len(executable) <= 4096, "executable-field")
    path = Path(executable)
    require(path.is_absolute() and ".." not in path.parts, "executable-path")
    try:
        relative = path.relative_to(root)
    except ValueError:
        raise Refused("executable-path") from None
    require(relative.parent == Path("src-tauri/target/debug/deps"), "executable-path")
    return {"executable": relative.as_posix(), "package": package["name"],
            "version": package["version"], "target": "talkqte_lib",
            "kind": sorted(kinds), "features": [], "test_profile": True,
            "profile": {key: profile[key] for key in
                        ("opt_level", "debuginfo", "debug_assertions", "overflow_checks", "test")},
            "fresh": message["fresh"]}


def collect(stream, raw, root):
    """Bound before write/parse. Drain after refusal without growing buffers.

    Artifact recognition ends at the first build-finished. Later test output
    cannot forge a second Cargo phase. No arbitrary line is printed.
    """
    seen = 0
    stored = 0
    errors = set()
    matches = []
    boundary = False
    success = False
    lines = 0
    while True:
        line = stream.readline(LINE_CAP)
        if not line:
            break
        seen += len(line)
        lines += 1
        if len(line) == LINE_CAP and not line.endswith(b"\n"):
            errors.add("line-cap")
        if stored + len(line) > RECEIPT_CAP - RECEIPT_RESERVE:
            errors.add("receipt-cap")
        if errors & {"line-cap", "receipt-cap"}:
            # Do not parse/store this chunk or any later chunk. Cargo is still
            # drained so a receipt refusal is not silently converted to SIGPIPE.
            continue
        raw.write(line)
        stored += len(line)
        if boundary or not line.lstrip().startswith(b"{"):
            continue
        try:
            message = json.loads(line)
            require(isinstance(message, dict), "malformed-message")
            reason = message.get("reason")
            if reason == "build-finished":
                boundary = True
                success = message.get("success") is True
                require(success, "build-failed")
            elif reason == "compiler-artifact":
                selected = candidate(message, root)
                if selected is not None:
                    require(not matches, "duplicate-root")
                    matches.append(selected)
            # build-script-executed/env/out_dir and rendered diagnostics never
            # leave private scratch. Unknown/mixed output is not forwarded.
        except (ValueError, TypeError, KeyError, Refused) as error:
            errors.add(str(error) if isinstance(error, Refused) else "malformed-message")
    if not boundary:
        errors.add("missing-build-finished")
    if not success:
        errors.add("build-not-successful")
    if len(matches) != 1:
        errors.add("root-count")
    return {"ok": not errors, "errors": sorted(errors), "received_bytes": seen,
            "stored_bytes": stored, "lines": lines, "build_finished": boundary,
            "build_success": success, "candidate": matches[0] if len(matches) == 1 else None}


def check_source(root, tool):
    require(re.fullmatch(r"[0-9a-f]{40}", tool) is not None, "tool-sha")
    require(tool == os.environ.get("GITHUB_SHA") == os.environ.get("D2_WORKFLOW_SHA"),
            "tool-workflow-dispatch")
    require(digest(Path(__file__)) == os.environ.get("D2_HELPER_SHA256"), "helper-hash")
    def git(*args):
        return subprocess.check_output(["git", *args], cwd=root, text=True,
                                       timeout=5).strip()
    require(git("rev-parse", "HEAD") == SOURCE and
            git("rev-parse", "HEAD^{tree}") == TREE, "source-pin")
    require(not git("diff", "--name-only", "HEAD"), "source-dirty")
    return {"source_sha": SOURCE, "source_tree": TREE, "tool_sha": tool,
            "helper_sha256": digest(Path(__file__))}


def checked_file(root, relative):
    path = root
    require(not root.is_symlink() and root.is_dir(), "source-directory")
    for part in Path(relative).parts:
        require(part not in ("", ".", "..") and not Path(part).is_absolute(), "path-component")
        path = path / part
        require(not stat.S_ISLNK(path.lstat().st_mode), "path-symlink")
    info = path.lstat()
    require(stat.S_ISREG(info.st_mode), "not-regular")
    return path, info


def headroom(directory, binary_bytes, phase="before-copy", observations=None):
    require(phase in PHASES, "resource-phase")
    if observations is None:
        observations = []
    require(len(observations) < 2, "resource-count")
    sample = {"phase": phase, "load": [], "free_bytes": None,
              "load_error": None, "free_error": None,
              "reserved_binary_bytes": binary_bytes}
    observations.append(sample)
    # Exactly one attempt per existing sampling call. Preserve both failures
    # independently; never forward exception arguments or resample to pass.
    try:
        loads = os.getloadavg()
        sample["load"] = [n if type(n) in (int, float) and math.isfinite(n)
                          else "invalid" for n in loads[:3]]
        valid_load = (len(loads) == 3 and all(type(n) in (int, float) and
                      math.isfinite(n) and 0 <= n < 20 for n in loads))
        if len(loads) != 3:
            sample["load_error"] = "invalid-count"
    except OSError:
        sample["load_error"] = "sampling-error"
        valid_load = False
    try:
        free = shutil.disk_usage(directory).free
        valid_free = type(free) is int and free >= 0
        sample["free_bytes"] = free if valid_free else None
        if not valid_free:
            sample["free_error"] = "invalid-value"
    except OSError:
        sample["free_error"] = "sampling-error"
        valid_free = False
    require(valid_load, "load-guard")
    require(valid_free, "disk-sample")
    require(free - binary_bytes - METADATA_RESERVE >= FREE_FLOOR, "copy-headroom")
    return sample


def public_record(provenance, refusal, members, headers, complete):
    """Construct a fresh allowlist, never serialize a tool result/refusal wholesale."""
    def hex_value(value, length):
        require(isinstance(value, str) and re.fullmatch(r"[a-f0-9]{%d}" % length, value),
                "public-identity")
        return value
    def integer(value):
        require(type(value) is int and 0 <= value <= 2**63 - 1, "public-integer")
        return value
    def version(value):
        require(isinstance(value, str) and re.fullmatch(r"\d{1,5}(?:\.\d{1,3}){0,2}", value),
                "public-version")
        return value
    result = {"schema": "talkqte.d2-retention.v1", "stage_complete": complete,
              "uploaded": False, "native_case_executed": False,
              "identity": {key: hex_value(provenance[key], length) for key, length in
                           (("source_sha", 40), ("source_tree", 40),
                            ("tool_sha", 40), ("helper_sha256", 64))},
              "status": {key: value if type(value := refusal[key]) is int and
                         0 <= value <= 255 else "invalid" for key in
                         ("cargo_exit", "collector_exit")},
              "limits": {"stage_bytes": STAGE_CAP, "metadata_bytes": METADATA_RESERVE,
                         "load_below": 20, "free_floor": FREE_FLOOR},
              "members": [], "resources": [], "progress": {}, "headers": None}
    for key in ("GITHUB_RUN_ID", "GITHUB_RUN_ATTEMPT"):
        value = os.environ[key]
        require(re.fullmatch(r"[1-9]\d{0,19}", value), "public-run-identity")
        result["identity"]["run_id" if key == "GITHUB_RUN_ID" else "run_attempt"] = value
    if "binary_bytes" in refusal:
        result["binary_bytes"] = integer(refusal["binary_bytes"])
    reason = refusal.get("reason")
    if reason is not None:
        # Fixed internal Refused codes/class names only, never error arguments.
        require(reason in PUBLIC_REASONS, "public-reason")
        result["reason"] = reason
    for key in ("started", "completed"):
        value = refusal["progress"][key]
        require(value is None or value in PROGRESS, "public-progress")
        result["progress"][key] = value
    samples = refusal["resources"]
    require(len(samples) <= 2, "public-resources")
    for sample in samples:
        require(sample["phase"] in PHASES and len(sample["load"]) <= 3, "public-resources")
        loads = sample["load"]
        require(all(n == "invalid" if isinstance(n, str) else
                    type(n) in (int, float) and math.isfinite(n) for n in loads), "public-load")
        errors = (None, "invalid-count", "invalid-value", "sampling-error")
        require(sample["load_error"] in errors and sample["free_error"] in errors, "public-sample-error")
        result["resources"].append({"phase": sample["phase"], "load": list(loads),
            "free_bytes": None if sample["free_bytes"] is None else integer(sample["free_bytes"]),
            "load_error": sample["load_error"], "free_error": sample["free_error"],
            "reserved_binary_bytes": integer(sample["reserved_binary_bytes"])})
    require(set(members).issubset(MEMBERS), "public-members")
    for name in sorted(members):
        entry = members[name]
        result["members"].append({"name": name, "bytes": integer(entry["bytes"]),
                                  "sha256": hex_value(entry["sha256"], 64)})
    header_keys = {"arch", "libraries", "rpaths", "minimum_os", "sdk_load_commands", "signature"}
    if headers is not None and (complete or header_keys.issubset(headers)):
        require(headers["arch"].strip() == "arm64", "public-arch")
        portable = {}
        for key in ("libraries", "rpaths"):
            values = headers[key]
            require(isinstance(values, list) and len(values) <= 128, "public-linkage")
            require(all(isinstance(v, str) and len(v) <= 512 and
                        re.fullmatch(r"/(?:System/Library|usr/lib)/[A-Za-z0-9_./+-]+", v) and
                        ".." not in v.split("/") for v in values), "public-linkage")
            portable[key] = list(values)
        require(portable["libraries"], "public-linkage")
        sdks = headers["sdk_load_commands"]
        require(isinstance(sdks, list) and 0 < len(sdks) <= 4, "public-sdk")
        signature = headers["signature"]
        require(isinstance(signature, list) and signature, "public-signature")
        portable.update(arch="arm64", minimum_os=version(headers["minimum_os"]),
                        sdk_load_commands=[version(v) for v in sdks],
                        signature="unsigned" if signature == ["unsigned"] else
                        "adhoc" if "Signature=adhoc" in signature else "present")
        result["headers"] = portable
    if complete:
        require(set(members) == set(MEMBERS) and headers is not None and
                result["status"] == {"cargo_exit": 0, "collector_exit": 0} and
                len(samples) == 2 and [s["phase"] for s in samples] == list(PHASES) and
                result["progress"] == {"started": "payload", "completed": "payload"},
                "public-incomplete")
    encoded = (json.dumps(result, sort_keys=True, separators=(",", ":"), allow_nan=False) + "\n").encode()
    require(len(encoded) <= PUBLIC_CAP, "public-cap")
    return encoded


def emit_public(encoded):
    # One record, flushed before main can expose complete=true to the uploader.
    written = sys.stdout.write(encoded.decode("ascii"))
    require(written == len(encoded), "public-short-write")
    sys.stdout.flush()


def copy_exact(source, destination, before):
    flags = os.O_RDONLY | os.O_NOFOLLOW
    with os.fdopen(os.open(source, flags), "rb") as incoming:
        opened = os.fstat(incoming.fileno())
        stamp = lambda s: (s.st_dev, s.st_ino, s.st_size, s.st_mtime_ns)
        require(stamp(opened) == stamp(before), "source-changed-before-copy")
        h = hashlib.sha256()
        remaining = before.st_size
        with destination.open("xb") as outgoing:
            while remaining:
                block = incoming.read(min(remaining, 65536))
                require(block, "copy-short")
                outgoing.write(block)
                h.update(block)
                remaining -= len(block)
        require(not incoming.read(1) and stamp(os.fstat(incoming.fileno())) == stamp(before),
                "source-changed-during-copy")
    os.chmod(destination, stat.S_IMODE(before.st_mode))
    require(digest(destination) == h.hexdigest(), "copy-hash")
    return h.hexdigest()


def header_command(argv, scratch, output_cap):
    """Fixed metadata tools only; bounded regular-file output, no raw logging.

    subprocess.run owns/kills/waits its direct child on timeout. It does not
    establish a process-group/OS fence. Stage is single-threaded.
    """
    require(0 < output_cap <= METADATA_RESERVE, "header-output-budget")
    def limit():
        resource.setrlimit(resource.RLIMIT_FSIZE, (output_cap, output_cap))
    with scratch.open("wb") as output:
        env = {**os.environ, "RUSTUP_AUTO_INSTALL": "0"}
        result = subprocess.run(argv, stdout=output, stderr=subprocess.STDOUT,
                                timeout=5, check=False, preexec_fn=limit, env=env)
    require(scratch.stat().st_size < output_cap, "header-output-cap")
    return result.returncode, scratch.read_text(errors="replace")


def inspect_headers(binary, stage):
    # No libtest --list, help, inventory, native case or build invocation.
    commands = [
        ("rustc", ["rustc", "+1.97.1", "-vV"]),
        ("cargo", ["cargo", "+1.97.1", "-V"]),
        ("arch", ["uname", "-m"]),
        ("os", ["sw_vers"]),
        ("sdk", ["xcrun", "--show-sdk-version"]),
        ("file", ["file", "-b", str(binary)]),
        ("libraries", ["otool", "-L", str(binary)]),
        ("load_commands", ["otool", "-l", str(binary)]),
        ("signature", ["codesign", "--display", "--verbose=4", str(binary)]),
    ]
    results = {}
    used = 0
    scratch = stage / ".header-output"
    try:
        for key, argv in commands:
            code, text = header_command(argv, scratch, METADATA_RESERVE // 4 - used)
            used += len(text.encode())
            if key == "signature" and code != 0 and "code object is not signed at all" in text:
                text, code = "unsigned", 0
            require(code == 0, "header-tool-failed")
            results[key] = text
    finally:
        scratch.unlink(missing_ok=True)
    require(results["arch"].strip() == "arm64", "host-arch")
    require(results["file"].strip().startswith("Mach-O 64-bit executable arm64"), "binary-arch")
    require(results["rustc"].startswith("rustc 1.97.1 "), "compiler-version")
    libraries = []
    for line in results.pop("libraries").splitlines()[1:]:
        library = line.strip().split(" (", 1)[0]
        require(library.startswith(("/System/Library/", "/usr/lib/")), "non-system-linkage")
        libraries.append(library)
    require(libraries, "missing-linkage")
    loads = results.pop("load_commands")
    rpaths = re.findall(r"cmd LC_RPATH\s+cmdsize \d+\s+path (.*?) \(offset", loads)
    require(all(p.startswith(("/System/Library/", "/usr/lib/")) for p in rpaths), "non-system-rpath")
    minimum = re.search(r"\bminos (\d+(?:\.\d+)*)", loads)
    if "cmd LC_BUILD_VERSION" in loads:
        require(re.search(r"(?m)^\s*platform (?:1|macos)\s*$", loads), "binary-platform")
    if minimum is None:
        minimum = re.search(r"cmd LC_VERSION_MIN_MACOSX\s+cmdsize \d+\s+version (\d+(?:\.\d+)*)", loads)
    require(minimum is not None, "minimum-os-missing")
    # xcrun reports the HOST SDK. It cannot substitute for missing/invalid
    # SDK fields encoded in this actual Mach-O file.
    binary_sdks = re.findall(r"(?m)^\s*sdk\s+(\S+)\s*$", loads)
    require(0 < len(binary_sdks) <= 4 and all(
        re.fullmatch(r"[1-9]\d{0,4}(?:\.\d{1,3}){0,2}", version) and
        int(version.split(".")[0]) <= 65535 and
        all(int(part) <= 255 for part in version.split(".")[1:])
        for version in binary_sdks), "binary-sdk-missing-or-invalid")
    signature = results.pop("signature")
    results["signature"] = [line for line in signature.splitlines()
                            if line == "unsigned" or line.startswith(
                                ("Signature=", "Identifier=", "TeamIdentifier=", "CodeDirectory ", "Runtime Version="))]
    require(results["signature"], "signature-status-missing")
    results.update(libraries=libraries, rpaths=rpaths, minimum_os=minimum.group(1),
                   sdk_load_commands=binary_sdks)
    return results


def stage(root, out, tool, cargo_exit, collector_exit):
    provenance = check_source(root, tool)
    diagnostics = out / "diagnostics"
    diagnostics.mkdir(exist_ok=True)
    payload = out / "payload"
    work = out / "staging"
    refusal = {**provenance, "cargo_exit": cargo_exit, "collector_exit": collector_exit,
               "complete": False, "executable_included": False, "stage_cap": STAGE_CAP,
               "metadata_reserve": METADATA_RESERVE, "resources": [],
               "progress": {"started": "candidate", "completed": None}}
    members = {}
    metadata = None
    emission_attempted = False
    def started(value):
        refusal["progress"]["started"] = value
    def completed(value):
        refusal["progress"]["completed"] = value
    try:
        require(all(type(code) is int and 0 <= code <= 255
                    for code in (cargo_exit, collector_exit)), "status-fields")
        require(cargo_exit == 0 and collector_exit == 0, "cargo-or-collector-failed")
        receipt = json.loads((out / "receipt.json").read_text())
        require(receipt["ok"] and receipt["build_success"] and receipt["build_finished"], "receipt-refused")
        selected = receipt["candidate"]
        relative = Path(selected["executable"])
        require(relative.parent == Path("src-tauri/target/debug/deps") and
                not relative.is_absolute() and ".." not in relative.parts, "staged-path")
        binary, info = checked_file(root, relative)
        refusal["binary_bytes"] = info.st_size
        # Fixed reserved metadata budget BEFORE copy or header inspection.
        require(0 < info.st_size <= STAGE_CAP - METADATA_RESERVE, "binary-over-stage-cap")
        completed("candidate")
        started("before-copy-guard")
        limits = headroom(out, info.st_size, "before-copy", refusal["resources"])
        completed("before-copy-guard")
        require(not payload.exists() and not work.exists(), "stage-already-exists")
        work.mkdir(mode=0o700)
        copied = work / "talkqte_lib.default"
        started("copy")
        binary_hash = copy_exact(binary, copied, info)
        members[copied.name] = {"bytes": info.st_size, "sha256": binary_hash}
        completed("copy")
        started("headers")
        metadata = inspect_headers(copied, work)
        completed("headers")
        started("metadata")
        def metadata_room(size):
            present = sum(p.stat().st_size for p in work.iterdir()) - info.st_size
            require(present + size <= METADATA_RESERVE - FAILURE_RESERVE, "metadata-reserve")
        source_hashes = {name: digest(root / name) for name in (
            "src-tauri/Cargo.toml", "src-tauri/Cargo.lock", "rust-toolchain.toml",
            "src-tauri/build.rs", "src-tauri/src/lib.rs",
            "src-tauri/src/meeting_history/descriptor.rs",
            "src-tauri/src/playback/decoder/descriptor_macos.rs")}
        for name in ("LICENSE", "THIRD-PARTY-NOTICES.txt"):
            item, item_info = checked_file(root, Path(name))
            require(item_info.st_size <= METADATA_RESERVE // 4, "notice-size")
            metadata_room(item_info.st_size)
            copy_exact(item, work / name, item_info)
        manifest = {**provenance, "run_id": os.environ["GITHUB_RUN_ID"],
                    "run_attempt": os.environ["GITHUB_RUN_ATTEMPT"],
                    "workflow_ref": os.environ["GITHUB_WORKFLOW_REF"],
                    "runner_image": {k: os.environ.get(k) for k in ("ImageOS", "ImageVersion")},
                    "candidate": selected, "source_hashes": source_hashes, "metadata": metadata,
                    "binary": {"name": copied.name, "bytes": info.st_size, "sha256": binary_hash,
                               "mode": stat.S_IMODE(info.st_mode)},
                    "resources_before_copy": limits, "cargo_exit": cargo_exit,
                    "collector_exit": collector_exit, "ignored_case": CASE,
                    "native_case_executed": False, "complete": True, "retention_days": 3,
                    "limits": {"stage_bytes": STAGE_CAP, "metadata_bytes": METADATA_RESERVE},
                    "disclosures": ["debug binary can contain CI/source paths; not scrubbed",
                                    "action ZIP/spool size unmeasured; acquisition budget separate",
                                    "no executable inventory or native/host compatibility acceptance"]}
        encoded = json_bytes(manifest)
        metadata_room(len(encoded))
        (work / "provenance.json").write_bytes(encoded)
        names = sorted(p.name for p in work.iterdir())
        # Reuse the existing checksum pass for exposure: no extra file reads.
        hashes = {name: digest(work / name) for name in names}
        checksums = "".join(f"{hashes[name]}  {name}\n" for name in names)
        metadata_room(len(checksums.encode()))
        (work / "SHA256SUMS").write_text(checksums)
        all_files = list(work.iterdir())
        require(all(p.is_file() and not p.is_symlink() for p in all_files), "stage-file-type")
        require(set(p.name for p in all_files) == set(MEMBERS), "stage-members")
        members = {p.name: {"bytes": p.stat().st_size, "sha256":
                   hashlib.sha256(checksums.encode()).hexdigest() if p.name == "SHA256SUMS"
                   else hashes[p.name]} for p in all_files}
        total = sum(v["bytes"] for v in members.values())
        require(total <= STAGE_CAP and total - info.st_size <= METADATA_RESERVE - FAILURE_RESERVE,
                "final-stage-cap")
        require(digest(copied) == binary_hash, "final-binary-hash")
        require(not (work / ".header-output").exists(), "header-scratch-remains")
        completed("metadata")
        started("final-before-publish-guard")
        headroom(out, 0, "final-before-publish", refusal["resources"])
        completed("final-before-publish-guard")
        started("payload")
        work.rename(payload)
        completed("payload")
        # Any validation/encoding/write/flush failure refuses eligible upload.
        # Do not try a second record after even a partial write of this one.
        emission_attempted = True
        emit_public(public_record(provenance, refusal, members, metadata, True))
        return True
    except (Refused, OSError, ValueError, KeyError, subprocess.SubprocessError) as error:
        refusal["reason"] = str(error) if isinstance(error, Refused) else type(error).__name__
        refusal["errno"] = getattr(error, "errno", None)
        write_json(diagnostics / "refusal.json", refusal, FAILURE_RESERVE)
        if not emission_attempted:
            emission_attempted = True
            emit_public(public_record(provenance, refusal, members, metadata, False))
        # Owned partial staging is never uploaded. No broad cleanup/caches.
        return False


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("phase", choices=("collect", "stage"))
    parser.add_argument("--root", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--tool-sha", required=True)
    parser.add_argument("--cargo-exit", type=int, default=255)
    parser.add_argument("--collector-exit", type=int, default=255)
    args = parser.parse_args()
    root = args.root.resolve()
    if args.phase == "collect":
        check_source(root, args.tool_sha)
        args.out.mkdir(mode=0o700, exist_ok=False)
        with (args.out / "receipt.raw").open("xb") as raw:
            receipt = collect(sys.stdin.buffer, raw, root)
        write_json(args.out / "receipt.json", receipt, RECEIPT_RESERVE - 4096)
        print("Default Cargo receipt accepted." if receipt["ok"] else "Default Cargo receipt refused.")
        return 0 if receipt["ok"] else 1
    status_path = args.out / "status.json"
    status = json.loads(status_path.read_text()) if status_path.exists() else {}
    ok = stage(root, args.out, args.tool_sha,
               status.get("cargo_exit", args.cargo_exit),
               status.get("collector_exit", args.collector_exit))
    if ok:
        with open(os.environ["GITHUB_OUTPUT"], "a") as output:
            output.write("complete=true\n")
    print("Default libtest staged." if ok else "Default libtest retention refused; metadata only.")
    return 0 if ok else 1


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (Refused, OSError, ValueError, KeyError, subprocess.SubprocessError) as error:
        # Never echo arbitrary exception arguments, raw Cargo lines or env.
        print("D2 retention refused: " + (str(error) if isinstance(error, Refused) else type(error).__name__),
              file=sys.stderr)
        sys.exit(1)
