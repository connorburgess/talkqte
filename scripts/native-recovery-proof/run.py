#!/usr/bin/env python3
"""Crash recovery in the built app, on a GitHub-hosted Mac.

Writes a fictional `meetings` folder as a killed TalkQTE leaves it: one unsaved
meeting queued in `undecided/`, a newer one in `recovery.json`, each naming a
recording with synthetic audio and holding its own invented word. Then it
starts the app on that folder, presses its real buttons through macOS
accessibility, force-quits and relaunches it, and compares the files on disk.

Text only: it takes no picture and makes no recording of the app. It refuses
to run anywhere but a GitHub-hosted runner, because it writes to the app's
real data folder.
"""

import argparse
import hashlib
import json
import math
import os
import plistlib
import secrets
import signal
import stat
import struct
import subprocess
import sys
import time
import wave
from pathlib import Path

BUNDLE = "com.talkqte.desktop"
HOME = Path.home()
LIBRARY = HOME / "Library"
DATA = LIBRARY / "Application Support" / BUNDLE
MEETINGS = DATA / "meetings"
# Everywhere the app or its web view can write.
ROOTS = [
    DATA,
    LIBRARY / "Caches" / BUNDLE,
    LIBRARY / "WebKit" / BUNDLE,
    LIBRARY / "HTTPStorages" / BUNDLE,
    LIBRARY / "Saved Application State" / f"{BUNDLE}.savedState",
    LIBRARY / "Preferences" / f"{BUNDLE}.plist",
    LIBRARY / "Logs" / BUNDLE,
]
AX = Path(__file__).with_name("ax.applescript")
OFFER = "Unsaved meeting found"
SAMPLE_RATE = 16_000

# Two invented meetings. The first is discarded, the second kept.
DISCARDED = {
    "word": "Quillvane",
    "title": "Quillvane harbour schedule",
    "started_at_ms": 1_797_584_400_000,
    "seconds": 20,
    "lines": [
        ("you", "The Quillvane harbour schedule moves the ferry to Tuesday."),
        ("them", "Then the Quillvane crane crew needs one more day."),
        ("you", "Agreed, Quillvane loading starts on Wednesday."),
    ],
    "notes": "Quillvane: confirm the ferry day with the harbour office.",
    "tones": (330.0, 415.0),
}
KEPT = {
    "word": "Brackenmoor",
    "title": "Brackenmoor orchard budget",
    "started_at_ms": 1_797_757_200_000,
    "seconds": 40,
    "lines": [
        ("you", "The Brackenmoor orchard budget covers forty new trees."),
        ("them", "Brackenmoor also needs a second ladder."),
        ("you", "Put the Brackenmoor ladder under tools."),
        ("them", "And the Brackenmoor cider press stays for next year."),
        ("you", "Good, the Brackenmoor budget is settled."),
    ],
    "notes": "Brackenmoor: order the trees before March.",
    "tones": (523.0, 659.0),
}

evidence = Path(".")
step = 0
launch_logs = []
app_bundle = Path(".")
executable = ""


def log(text=""):
    print(text, flush=True)
    with open(evidence / "log.txt", "a", encoding="utf-8") as out:
        out.write(text + "\n")


def run(command, **options):
    return subprocess.run(command, capture_output=True, text=True, **options)


def sha256(path):
    digest = hashlib.sha256()
    with open(path, "rb") as file:
        for block in iter(lambda: file.read(1 << 20), b""):
            digest.update(block)
    return digest.hexdigest()


def files_under(roots):
    for root in roots:
        if root.is_file():
            yield root
        elif root.is_dir():
            for folder, _, names in os.walk(root):
                for name in names:
                    path = Path(folder) / name
                    if path.is_file() and not path.is_symlink():
                        yield path


def holding(word):
    """Every file the app could have written that holds `word`."""
    needles = [word.encode("utf-8"), word.encode("utf-16-le")]
    found = []
    for path in files_under(ROOTS + launch_logs):
        try:
            content = path.read_bytes()
        except OSError as error:
            fail(f"cannot read {path}: {error}")
        if any(needle in content for needle in needles):
            found.append(path)
    return sorted(found)


def with_hashes(hashes):
    return sorted(path for path in files_under(ROOTS) if sha256(path) in hashes)


def short(path):
    try:
        return "~/" + str(Path(path).relative_to(HOME))
    except ValueError:
        return str(path)


def listing(tag):
    """Mode, size, digest and path of everything under the app's folders."""
    global step
    step += 1
    lines = []
    for root in ROOTS:
        if not root.exists():
            lines.append(f"(absent)                              {short(root)}")
            continue
        entries = [root]
        if root.is_dir():
            for folder, folders, names in os.walk(root):
                entries += [Path(folder) / name for name in folders + names]
        for path in sorted(entries):
            info = path.lstat()
            mode = stat.filemode(info.st_mode)
            if stat.S_ISREG(info.st_mode):
                lines.append(f"{mode} {info.st_size:>9} {sha256(path)[:16]} {short(path)}")
            else:
                lines.append(f"{mode} {'':>9} {'':16} {short(path)}/")
    name = f"{step:02d}-{tag}.files.txt"
    (evidence / name).write_text("\n".join(lines) + "\n", encoding="utf-8")
    log(f"\n--- files: {tag} ({name}) ---")
    for line in lines:
        # The web view's own caches are long; the log keeps the data folder.
        if "Application Support" in line or "(absent)" in line:
            log(line)
    return lines


class Screen:
    def __init__(self, raw):
        self.records = []
        for record in raw.split("\x1e"):
            fields = [part.strip() for part in record.strip("\n").split("\x1f")]
            fields = ["" if part == "missing value" else part for part in fields]
            if any(fields):
                self.records.append(fields + [""] * (5 - len(fields)))
        self.text = " ".join(
            part for record in self.records for part in record[1:4] if part
        )

    def buttons(self):
        return [
            record[1] or record[2]
            for record in self.records
            if record[0] == "AXButton" and (record[1] or record[2])
        ]

    def shows(self, text):
        return text in self.text

    def lines(self):
        return [" | ".join(record) for record in self.records]


def look():
    result = run(["osascript", str(AX), "dump", BUNDLE], timeout=330)
    if result.returncode != 0:
        return None, result.stderr.strip()
    return Screen(result.stdout), ""


def screen(tag):
    """What the app shows now, as text, saved and logged."""
    global step
    step += 1
    seen, error = look()
    name = f"{step:02d}-{tag}.screen.txt"
    lines = seen.lines() if seen else [f"(accessibility gave nothing: {error})"]
    (evidence / name).write_text("\n".join(lines) + "\n", encoding="utf-8")
    log(f"\n--- on screen: {tag} ({name}) ---")
    for line in lines:
        log(line)
    return seen


def others():
    """Which apps have windows, for when ours shows nothing."""
    script = (
        'tell application "System Events" to get '
        "{name, count of windows} of "
        "(every application process whose background only is false)"
    )
    result = run(["osascript", "-e", script], timeout=120)
    log(f"apps with a menu bar, and their windows: {result.stdout.strip()} {result.stderr.strip()}")


def fail(reason):
    log(f"\nFAILED: {reason}")
    try:
        if pids():
            screen("at-failure")
        others()
        listing("at-failure")
    except Exception as error:  # the first failure is the one to report
        log(f"(could not record the state at failure: {error})")
    for pid in pids():
        os.kill(pid, signal.SIGKILL)
    sys.exit(1)


def expect(condition, reason):
    if not condition:
        fail(reason)
    log(f"ok: {reason}")


def wait_for(what, ready, seconds=90):
    """Looks until `ready(screen)` holds, and fails with what was last seen."""
    deadline = time.monotonic() + seconds
    error = ""
    while time.monotonic() < deadline:
        seen, error = look()
        if seen and ready(seen):
            return seen
        if not pids():
            fail(f"the app is not running while waiting for {what}")
        time.sleep(2)
    fail(f"after {seconds} s the app does not show {what} {error}")


def press(name, which="only"):
    result = run(["osascript", str(AX), "press", BUNDLE, name, which], timeout=330)
    if result.returncode != 0:
        fail(f"the button “{name}” could not be pressed: {result.stderr.strip()}")
    log(f"pressed “{name}”")


def pids():
    result = run(["pgrep", "-x", executable])
    return [int(pid) for pid in result.stdout.split()]


def wait_gone(seconds):
    deadline = time.monotonic() + seconds
    while time.monotonic() < deadline:
        if not pids():
            return True
        time.sleep(0.5)
    return False


def load():
    log(f"load: {run(['uptime']).stdout.strip()}")


def launch(tag):
    expect(not pids(), f"no TalkQTE is running before the launch “{tag}”")
    load()
    out = evidence / f"launch-{len(launch_logs) + 1}-{tag}.app-output.txt"
    launch_logs.append(out)
    opened = run(["open", "-n", "--stdout", str(out), "--stderr", str(out), str(app_bundle)])
    if opened.returncode != 0:
        fail(f"macOS did not open the app: {opened.stderr.strip()}")
    deadline = time.monotonic() + 60
    while time.monotonic() < deadline and not pids():
        time.sleep(0.5)
    expect(len(pids()) == 1, f"one TalkQTE process runs after the launch “{tag}”")
    log(f"launched ({tag}), process {pids()[0]}")


def force_quit():
    for pid in pids():
        os.kill(pid, signal.SIGKILL)
    expect(wait_gone(20), "the app is gone after SIGKILL")


def quit_app():
    result = run(["osascript", str(AX), "menu", BUNDLE, "Quit TalkQTE"], timeout=330)
    if result.returncode != 0:
        fail(f"the menu item “Quit TalkQTE” could not be chosen: {result.stderr.strip()}")
    log("chose “Quit TalkQTE”")
    expect(wait_gone(30), "the app is gone after Quit TalkQTE")


def past_setup(tag):
    """With no keys, setup covers the notebook at each launch."""
    seen = wait_for(
        "setup or the notebook",
        lambda s: "Skip setup" in s.buttons() or s.shows(OFFER),
    )
    if "Skip setup" in seen.buttons():
        press("Skip setup", "first")
        deadline = time.monotonic() + 30
        while time.monotonic() < deadline:
            seen, _ = look()
            if seen and seen.shows("Skip setup for now?"):
                press("Skip setup", "last")
            elif seen and "Skip setup" not in seen.buttons():
                break
            time.sleep(1)
        else:
            fail("setup is still open after Skip setup")
    return screen(tag)


def tone(path, hertz, seconds):
    with wave.open(str(path), "wb") as out:
        out.setnchannels(1)
        out.setsampwidth(2)
        out.setframerate(SAMPLE_RATE)
        frames = (
            struct.pack("<h", int(9000 * math.sin(2 * math.pi * hertz * n / SAMPLE_RATE)))
            for n in range(SAMPLE_RATE * seconds)
        )
        out.writeframes(b"".join(frames))


def private(path, content=None):
    if content is None:
        path.mkdir(mode=0o700, parents=True, exist_ok=True)
        path.chmod(0o700)
    else:
        path.write_bytes(content)
        path.chmod(0o600)


def record(meeting, work):
    """A recording folder as the app leaves it: two AAC tracks and timing."""
    folder = MEETINGS / ".recording" / meeting["folder"]
    private(folder)
    tracks = {}
    for name, hertz in zip(("microphone", "call"), meeting["tones"]):
        wav = work / f"{meeting['word']}-{name}.wav"
        tone(wav, hertz, meeting["seconds"])
        aac = folder / f"{name}.aac"
        made = run(["afconvert", "-f", "adts", "-d", "aac", "-b", "24000", str(wav), str(aac)])
        if made.returncode != 0:
            fail(f"afconvert made no audio: {made.stderr.strip()}")
        aac.chmod(0o600)
        head = aac.read_bytes()[:2]
        expect(
            len(head) == 2 and head[0] == 0xFF and head[1] & 0xF0 == 0xF0,
            f"{short(aac)} is AAC in ADTS ({aac.stat().st_size} bytes)",
        )
        tracks[name] = {"file": aac.name, "durationMs": meeting["seconds"] * 1000}
    manifest = {
        "version": 1,
        "format": "aac-adts",
        "sampleRate": SAMPLE_RATE,
        "channels": 1,
        "offsetMs": 0,
        "tracks": tracks,
    }
    private(folder / "audio.json", (json.dumps(manifest, indent=2) + "\n").encode())
    # The lock of the process that recorded it, which no longer runs.
    private(folder.with_name(folder.name + ".lock"), b"")
    meeting["audio"] = {
        name: sha256(folder / f"{name}.aac") for name in ("microphone", "call")
    }


def copy_of(meeting):
    """A recovery copy in the format `meeting_history.rs` writes."""
    gap = meeting["seconds"] * 1000 // (len(meeting["lines"]) + 1)
    transcript = [
        {"atMs": gap * (at + 1), "label": label, "text": text}
        for at, (label, text) in enumerate(meeting["lines"])
    ]
    copy = {
        "version": 1,
        "title": meeting["title"],
        "content": {
            "recordingIds": [meeting["recording_id"]],
            "transcriptCut": False,
            "startedAtMs": meeting["started_at_ms"],
            "durationMs": meeting["seconds"] * 1000,
            "sources": "both",
            "transcript": transcript,
            "notes": meeting["notes"],
            "cues": [],
        },
        "recording": {"folder": meeting["folder"], "offsetMs": 0},
    }
    return (json.dumps(copy, indent=2) + "\n").encode()


def prepare(work):
    expect(not DATA.exists(), f"{short(DATA)} does not exist yet on this machine")
    for meeting in (DISCARDED, KEPT):
        for key in ("recording_id", "folder", "queued_as"):
            meeting[key] = secrets.token_hex(16)
    private(DATA)
    private(MEETINGS)
    private(MEETINGS / ".recording")
    private(MEETINGS / "undecided")
    for meeting in (DISCARDED, KEPT):
        record(meeting, work)
    DISCARDED["copy"] = MEETINGS / "undecided" / DISCARDED["queued_as"]
    KEPT["copy"] = MEETINGS / "recovery.json"
    for meeting in (DISCARDED, KEPT):
        private(meeting["copy"], copy_of(meeting))
        meeting["copy_digest"] = sha256(meeting["copy"])
        log(
            f"{meeting['word']}: copy {short(meeting['copy'])}, recording "
            f".recording/{meeting['folder']}, {len(meeting['lines'])} lines, "
            f"{meeting['seconds']} s"
        )


def on_disk(meeting, tag):
    """The word and both tracks are there, so that finding none later means something."""
    found = holding(meeting["word"])
    # The app may move a copy from recovery.json into the queue, as it is.
    waits = len(found) == 1 and (
        found[0] == MEETINGS / "recovery.json" or found[0].parent == MEETINGS / "undecided"
    )
    expect(waits, f"{tag}: “{meeting['word']}” is in one copy, {[short(p) for p in found]}")
    if found[0] != meeting["copy"]:
        log(f"{tag}: the copy of {meeting['word']} moved from {short(meeting['copy'])}")
        meeting["copy"] = found[0]
    expect(
        sha256(meeting["copy"]) == meeting["copy_digest"],
        f"{tag}: the copy of {meeting['word']} is unchanged",
    )
    folder = MEETINGS / ".recording" / meeting["folder"]
    tracks = with_hashes(set(meeting["audio"].values()))
    expect(
        tracks == sorted(folder / f"{name}.aac" for name in meeting["audio"]),
        f"{tag}: both tracks of {meeting['word']} are in {short(folder)}",
    )
    expect((folder / "audio.json").is_file(), f"{tag}: its timing file is there")


def offered(seen, meeting, waiting, tag):
    lines = f"{len(meeting['lines'])} lines"
    expect(seen.shows(OFFER), f"{tag}: “{OFFER}” is shown")
    expect(seen.shows(lines), f"{tag}: the offer says “{lines}”")
    more = "1 more unsaved meeting is waiting"
    expect(seen.shows(more) == waiting, f"{tag}: “{more}” shown: {waiting}")
    for name in ("Keep in Meetings", "Discard"):
        expect(name in seen.buttons(), f"{tag}: the button “{name}” is there")
    for meeting in (DISCARDED, KEPT):
        expect(
            not seen.shows(meeting["word"]),
            f"{tag}: the offer shows no text of {meeting['word']}",
        )


def main():
    global evidence, app_bundle, executable
    parser = argparse.ArgumentParser()
    parser.add_argument("--app", required=True, type=Path)
    parser.add_argument("--evidence", required=True, type=Path)
    parser.add_argument("--work", required=True, type=Path)
    parser.add_argument("--stage", choices=("probe", "full"), default="full")
    options = parser.parse_args()
    evidence, app_bundle = options.evidence, options.app
    evidence.mkdir(parents=True, exist_ok=True)
    options.work.mkdir(parents=True, exist_ok=True)

    hosted = (
        os.environ.get("GITHUB_ACTIONS") == "true"
        and os.environ.get("RUNNER_ENVIRONMENT") == "github-hosted"
    )
    if not hosted:
        sys.exit("This writes to TalkQTE's real data folder. It runs only on a GitHub-hosted runner.")

    with open(app_bundle / "Contents" / "Info.plist", "rb") as file:
        info = plistlib.load(file)
    executable = info["CFBundleExecutable"]
    binary = app_bundle / "Contents" / "MacOS" / executable
    expect(info["CFBundleIdentifier"] == BUNDLE, f"the app is {BUNDLE}")
    log(f"app: {info.get('CFBundleName')} {info.get('CFBundleShortVersionString')}")
    log(f"executable sha256: {sha256(binary)}")
    log(f"macOS: {' '.join(run(['sw_vers']).stdout.split())}")
    log(f"machine: {run(['uname', '-m']).stdout.strip()}")
    log(f"signature: {' / '.join(run(['codesign', '-dv', str(app_bundle)]).stderr.split(chr(10)))}")
    load()

    prepare(options.work)
    listing("prepared")
    for meeting in (DISCARDED, KEPT):
        on_disk(meeting, "before the first launch")

    # A crash left both. The older, queued one is offered first.
    launch("first")
    screen("first-launch-as-opened")
    seen = past_setup("first-launch")
    offered(seen, DISCARDED, True, "first launch")
    force_quit()
    listing("after-force-quit")
    for meeting in (DISCARDED, KEPT):
        on_disk(meeting, "after the force-quit")
    if options.stage == "probe":
        log("\nPROBE PASSED: the app opens, shows the offer and can be read and pressed.")
        return

    launch("after-force-quit")
    seen = past_setup("after-force-quit")
    offered(seen, DISCARDED, True, "after the force-quit")
    press("Discard")
    seen = wait_for(
        "the question before a Discard",
        lambda s: "Discard for good" in s.buttons(),
        30,
    )
    screen("discard-question")
    expect("Keep it for now" in seen.buttons(), "the question offers “Keep it for now”")
    for meeting in (DISCARDED, KEPT):
        on_disk(meeting, "while the question is open")
    press("Discard for good")
    lines = f"{len(DISCARDED['lines'])} lines"
    wait_for("the first offer to go", lambda s: not s.shows(lines), 30)
    # The second meeting is offered at once, with nothing waiting behind it.
    offered(screen("after-discard"), KEPT, False, "after Discard for good")
    quit_app()
    listing("after-discard-and-quit")
    gone(DISCARDED, "after Discard and Quit")
    on_disk(KEPT, "after Discard and Quit")

    launch("after-discard")
    seen = past_setup("after-discard")
    offered(seen, KEPT, False, "after the Discard")
    press("Keep in Meetings")
    wait_for("the offer to go", lambda s: not s.shows(OFFER), 30)
    screen("after-keep")
    quit_app()
    listing("after-keep-and-quit")
    kept(KEPT, "after Keep and Quit")

    launch("after-keep")
    seen = past_setup("after-keep")
    expect(not seen.shows(OFFER), "after the Keep, no offer is shown at launch")
    listed(KEPT)
    quit_app()
    listing("at-the-end")
    kept(KEPT, "at the end")
    gone(DISCARDED, "at the end")
    log("\nPASSED")


def gone(meeting, tag):
    found = holding(meeting["word"])
    expect(not found, f"{tag}: no file holds “{meeting['word']}” {[short(p) for p in found]}")
    tracks = with_hashes(set(meeting["audio"].values()))
    expect(not tracks, f"{tag}: no file is a track of {meeting['word']} {[short(p) for p in tracks]}")
    folder = MEETINGS / ".recording" / meeting["folder"]
    expect(not folder.exists(), f"{tag}: its recording folder is gone")
    expect(not meeting["copy"].exists(), f"{tag}: its copy is gone")
    left = [short(p) for p in files_under([MEETINGS]) if meeting["folder"] in str(p)]
    log(f"{tag}: other files named after its recording: {left}")


def kept(meeting, tag):
    index = json.loads((MEETINGS / "index.json").read_text(encoding="utf-8"))
    entries = index["meetings"]
    expect(
        [entry["title"] for entry in entries] == [meeting["title"]],
        f"{tag}: the list holds one meeting, “{meeting['title']}”",
    )
    saved = MEETINGS / entries[0]["id"]
    body = json.loads((saved / "meeting.json").read_text(encoding="utf-8"))
    expect(
        [line["text"] for line in body["transcript"]] == [text for _, text in meeting["lines"]],
        f"{tag}: the saved meeting holds its {len(meeting['lines'])} lines",
    )
    expect(body["notes"] == meeting["notes"], f"{tag}: and its notes")
    part = saved / "audio" / "0"
    tracks = with_hashes(set(meeting["audio"].values()))
    expect(
        tracks == sorted(part / f"{name}.aac" for name in meeting["audio"]),
        f"{tag}: both tracks are in {short(part)}, unchanged, and nowhere else",
    )
    expect((part / "audio.json").is_file(), f"{tag}: with their timing file")
    expect(not (MEETINGS / ".recording" / meeting["folder"]).exists(), f"{tag}: the recording left .recording")
    expect(not (MEETINGS / "recovery.json").exists(), f"{tag}: recovery.json is gone")
    queue = sorted(p.name for p in (MEETINGS / "undecided").iterdir()) if (MEETINGS / "undecided").is_dir() else []
    expect(not queue, f"{tag}: nothing waits in undecided/ {queue}")
    found = [p for p in holding(meeting["word"]) if DATA in p.parents]
    expect(
        found == sorted([MEETINGS / "index.json", saved / "meeting.json"]),
        f"{tag}: in the data folder “{meeting['word']}” is in {[short(p) for p in found]}",
    )


def listed(meeting):
    """Meetings lists it once, and opens it with its lines and no audio notice."""
    press("Meetings", "first")
    wait_for("the kept meeting in Meetings", lambda s: s.shows(meeting["title"]), 30)
    seen = screen("meetings")
    rows = [name for name in seen.buttons() if name.startswith(meeting["title"] + " ")]
    expect(len(rows) == 1, f"Meetings lists “{meeting['title']}” once {rows}")
    expect(not seen.shows(DISCARDED["word"]), "Meetings shows nothing of the discarded meeting")
    press(rows[0])
    first, last = meeting["lines"][0][1], meeting["lines"][-1][1]
    wait_for("the kept meeting's lines", lambda s: s.shows(first) and s.shows(last), 30)
    seen = screen("kept-meeting")
    for notice in ("wasn’t saved", "isn’t in place yet", "isn’t in the meeting yet"):
        expect(not seen.shows(notice), f"the kept meeting shows no notice that audio “{notice}”")
    log(f"buttons of the kept meeting: {seen.buttons()}")


if __name__ == "__main__":
    main()
