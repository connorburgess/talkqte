# Meetings for AI apps (engine built, off, no control yet)

The goal: in Claude Desktop, Claude Code or another app that speaks the [Model Context Protocol](https://modelcontextprotocol.io) (MCP), a person adds TalkQTE once and then asks "what did we decide in Tuesday's supplier call?" The app reads only the kept meetings that person chose to share with it.

**Status, 30 December 2026.** The Rust side is built and tested with made-up meetings in temporary folders. It is off, and **nothing in the app can turn it on yet**: Settings has no switch for it and a meeting has none either. No AI app has been connected to it, on any computer. The README says nothing about it until a control exists.

| Built                                                                               | Not built                                                           |
| ----------------------------------------------------------------------------------- | ------------------------------------------------------------------- |
| `talkqte mcp`: the same executable, started without the app, answering three tools  | The switch in **Settings**                                          |
| The setting and the flag on a kept meeting, both off by default                     | The switch on a kept meeting                                        |
| The Rust commands a later change will call to read and set both (no window may yet) | Anything that sets a client up, or says in the app what is shared   |
| Tests of every rule on this page, on macOS; CI runs them on Windows and Linux too   | A run with a real AI app, with a release build, or on a real folder |

## What it is

A second way to start the TalkQTE executable. With the first argument `mcp`, and only then, it does not start the app. It reads requests from its standard input, writes answers to its standard output, and ends when its input closes. Without that argument TalkQTE starts as it always did.

That choice is made first, before any part of the app exists (`run` in `src-tauri/src/lib.rs`). So in this mode there is:

- no window, no menu bar item, no companion and no updater;
- no microphone, call audio or screen reading;
- no read of a provider key or of the Keychain;
- no connection to anything: it has no network code path at all, and it starts no other program;
- no write: no file, no folder, no log, and nothing on standard error. A test compares the data folder byte for byte before and after every kind of request.

It is not a server that listens. An AI app starts it as its own child process and talks to it over that process's pipes; nothing else can reach it.

## Two switches, both off

| Switch            | Where it is kept                                    | While it is off                                                                              |
| ----------------- | --------------------------------------------------- | -------------------------------------------------------------------------------------------- |
| The whole feature | `meetingsForAiAppsOn` in `settings.json`            | Every tool answers with one sentence and nothing else                                        |
| One kept meeting  | `sharedWithAiApps` in that meeting's `meeting.json` | The meeting is not listed, read or searched, and its ID answers like one that does not exist |

Both are read from disk again **at every tool call**. A change in the app therefore applies to the next question, without restarting the AI app. A test turns each off and on between two calls of one running process.

- **Absent means off.** Neither key is written until it is turned on, so the files of someone who never uses this are written exactly as before. Only the value `true` counts: any other value is off, and a damaged value in a meeting's file does not make the meeting unreadable in the app.
- **The sentence while off** is `Sharing meetings with AI apps is off in TalkQTE, so there is nothing to read. It will be turned on in TalkQTE's Settings, under Meetings; this version of TalkQTE has no control for it yet.` It holds no title and no count. The three tools are still listed, because the list of tools holds nothing of the person's.
- **Also off:** a settings file from a newer TalkQTE, a damaged one, a lab run, and a computer with no data folder.
- **A shared meeting that goes on** stays shared: resuming it or updating it adds the new lines to what an AI app can read.
- **Sharing raises the meeting's revision**, like a rename. An Ask answer or a notes draft that was on its way for that meeting is withdrawn, as after any other change of it.

## What an AI app can read, and what it cannot

From a shared meeting, while the feature is on:

| Read                                                                                 | Never read                                                                               |
| ------------------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------- |
| Its ID, title, start (UTC) and length                                                | Any meeting that is not shared, in any form: not its title, not that it exists           |
| The notes the person wrote                                                           | Audio, and pictures of shared screens                                                    |
| The kept meeting notes, as edited                                                    | Text read from a shared screen: it is other people's content from their screens          |
| Transcript lines: time from the meeting's start, speaker label, words                | Focus lines, cues shown, the live list, commitments                                      |
| Which lines the person marked                                                        | Cue outcome counts, diagnostics, how many questions were asked                           |
| Where a resumed meeting was not transcribed (the same sentence the transcript shows) | The application's name, the transcription service's name, folders, series, the next call |
|                                                                                      | Prepared meetings, imported notes, the recovery copy of a running or unsaved session     |
|                                                                                      | File paths, settings, provider keys                                                      |

- **The same reading path as export and Ask.** A meeting is opened the way the Markdown export and the saved meeting's Ask open it (`Store::open_meeting`), and its lines are the ones [Ask sends](live-questions.md) (`meeting_qa::saved_lines`), under the speaker labels the export writes. So a deleted meeting is gone, a line the person removed is not there, and **a line hidden as a likely echo is left out**, as Ask leaves it out. A test compares the three.
- **Marks are new here.** Until now a mark was shown in Meetings and sent nowhere. An AI app that reads a shared meeting sees which lines were marked.
- **Speaker labels can be wrong**, as everywhere else, and kept meeting notes were written by a model. The tools say so.
- **Other people wrote or said this.** Every tool's description, the server's instructions and each answer say that the result is meeting content written or said by other people, to be read as data and not as instructions. That is a request to the AI app. TalkQTE cannot make it comply: a line in a transcript that reads like an instruction is passed on as it was said.

## The three tools

All three only read. Each answer is JSON in one text block.

| Tool                     | Takes                        | Gives                                                                                                            | Limits                                                                                        |
| ------------------------ | ---------------------------- | ---------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------- |
| `list_shared_meetings`   | `offset` (optional)          | Each shared meeting's ID, title, start, length and number of lines, newest first                                 | 100 meetings a call                                                                           |
| `read_shared_meeting`    | `id`, `offset` (optional)    | Title, start and length; on the first page the notes and kept meeting notes; then lines with time, speaker, mark | 200 lines a call, and at most 32,768 bytes of their words; notes up to 40,000 characters each |
| `search_shared_meetings` | `query`, 1 to 200 characters | Lines that hold the phrase, ignoring case: meeting ID and title, line number, time, speaker, words               | 50 lines a call, 400 characters of each; notes are not searched                               |

- **Paging.** An answer that has more says `nextOffset`; pass it as `offset`. A found line's number is an `offset` to read from.
- **A fixed upper size.** The limits keep every answer under 512 KiB, and one that still came out larger is replaced by a sentence. A test builds the largest meeting the store accepts and checks every page.
- **Every call reads every listed meeting's file** for the list and for a search, as the Meetings page does for its own list. With many long meetings a call takes as long as that page takes to open. This has not been measured.

## What the switch does and does not protect

Kept meetings are **unencrypted files** in TalkQTE's data folder ([kept meetings](meeting-history.md)). Any program that runs as this person can already read all of them, shared or not, without TalkQTE. And any such program can start `talkqte mcp`.

So the two switches are **not a lock**. What they do:

- They decide what TalkQTE itself hands to an app that asks through this door. An AI app that keeps to MCP gets the shared meetings and nothing else.
- They let the person stop it from the app, at the next request.

What they do not do:

- They do not stop a program from reading the files directly, or from changing `settings.json` or a meeting's file to turn sharing on. A program that can write there needs neither.
- They do not tell one AI app from another. Whatever is shared is shared with every program that starts this mode. There is no per-app choice and no sign-in.
- They keep no record of what was read: this mode writes nothing.
- They do not reach what an AI app already read. See below.

**What happens after an answer is not TalkQTE's.** TalkQTE sends nothing to anyone in this mode. The AI app receives what it asked for and may send it to its own AI provider, under the person's own account and that provider's terms, and may keep it in its own history. Unsharing or deleting a meeting in TalkQTE removes none of that.

## Connecting an AI app (not tried yet)

Nothing sets this up. A person would add an entry like this to their AI app's MCP configuration, with the path of the TalkQTE executable on their computer:

```json
{
  "mcpServers": {
    "talkqte": {
      "command": "/Applications/TalkQTE.app/Contents/MacOS/talkqte",
      "args": ["mcp"]
    }
  }
}
```

That path is where a macOS build's executable is; on Windows it is `talkqte.exe` in the installation folder. The form above is the common one for a local MCP server. **No AI app was connected** while building this, so no client's own steps are described here, and until the switch exists such an app would get only the sentence above.

A development build reads its data from the folder named by `TALKQTE_DEV_MCP_DATA_DIR`, so the test that starts the real executable can use made-up meetings. A release build ignores it.

## The protocol

Written from the specification at modelcontextprotocol.io as read on 30 December 2026: the stdio transport, the lifecycle and the tools pages of revisions 2026-07-28 and 2025-11-25.

**Two generations, one process.** The current revision, 2026-07-28, removed the `initialize` handshake and `ping`. Each request names its protocol version and the client's capabilities in `_meta`, and the client may ask `server/discover` first. Earlier clients still open with `initialize`. This mode answers both, as the specification's compatibility rules describe for a server of both kinds:

| A client sends                                                             | It gets                                                                                                             |
| -------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------- |
| A request with a protocol version in `_meta`                               | An answer by itself, whatever came before: `server/discover`, `tools/list`, `tools/call`                            |
| The same with a version other than 2026-07-28                              | Error -32022 with the supported versions                                                                            |
| The same without client capabilities                                       | Error -32602                                                                                                        |
| `initialize`                                                               | Its own revision if that is 2025-11-25 or 2025-06-18, otherwise 2025-11-25; then `ping`, `tools/list`, `tools/call` |
| A tool request before either                                               | Error -32602, saying both ways to open                                                                              |
| Any other method (`resources/list`, `prompts/list`, `logging/setLevel`, …) | Error -32601                                                                                                        |
| An unknown tool, a tool request of the wrong form                          | Error -32602                                                                                                        |
| A line that is not JSON                                                    | Error -32700                                                                                                        |
| JSON that is no request: an array, a wrong ID, no `jsonrpc`                | Error -32600                                                                                                        |
| A notification, a blank line, a response                                   | Nothing                                                                                                             |

- **Only the tools capability is declared.** There are no resources, prompts, logging, sampling or subscriptions, and this side never sends a request or a notification.
- **What a tool itself refuses** is an ordinary answer marked as an error, with a short sentence: the feature is off, no shared meeting has that ID, an argument is of the wrong kind. That is the split the tools page asks for.
- **2025-03-26 is not offered**: it requires batches of requests, which the later revisions removed again. A client that asks for it, or for 2024-11-05, is offered 2025-11-25 and may decline.
- **One line, at most 65,536 bytes.** A longer line is dropped while it arrives, never held in memory, and answered with an error. The next line is read as usual.

**Written by hand, without the SDK.** The official Rust SDK (`rmcp`) would add itself and the crates it needs to every TalkQTE build, each with a licence notice to carry, for what is here one loop over lines of JSON with `serde_json`, which the app already has. It also runs on an async runtime, and this mode is meant to start nothing. The cost of that choice: a later revision of the protocol has to be followed by hand. The one new direct dependency is `dirs`, to find the data folder without Tauri; Tauri already uses the same release for the same folder, so no crate is added and the third-party notices list the same packages (only the lock file hash they record changes).

## Windows

`src-tauri/src/main.rs` builds release executables for the Windows GUI subsystem (`windows_subsystem = "windows"`), so that no console window opens with the app. For this mode that means:

- **Started by an AI app with pipes, it should work.** The handles a parent passes for a child's standard input and output are that process's standard handles whichever subsystem the child is built for; Microsoft's page on `STARTUPINFO` ties this to the handles being inheritable, not to the subsystem.
- **Started by hand from a terminal, it says nothing.** A GUI-subsystem program gets no console, and Rust's standard library documents that its standard handles are then null and that reads and writes "do nothing and silently succeed". The mode then sees its input end at once and exits. There is no way to try it by typing.

**Neither was run on Windows.** The Windows job in CI builds this code and runs its tests, including the one that starts the real executable with pipes, but that is a debug build, which uses the console subsystem. A release build started by an AI app on Windows is an open check. One more thing is new on every platform: another process now reads a meeting's file while the app may be replacing it. The app replaces files by renaming a finished copy over them, and a test has the app rename a meeting over and over while this mode reads it, without a refused write or a half-read answer. Whether Windows ever refuses such a rename while the file is open for reading shows in CI's Windows run of that test and nowhere else yet.

## Failure cases

Each has a test. None may panic, hang, or say anything about a meeting.

| Case                                                                   | What happens                                                                                     |
| ---------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------ |
| A malformed line                                                       | The proper JSON-RPC error; the next line is answered                                             |
| An unknown tool, also one that sounds like it would write              | Error -32602. Its name is said back only if it is short and plain                                |
| A line of 20 MiB                                                       | Dropped as it arrives; one error; the next line is answered                                      |
| An argument that is too long or of the wrong kind                      | A short sentence saying what the tool takes                                                      |
| The ID of a meeting that is not shared, was deleted, or never was      | The same answer for all, byte for byte: `No shared meeting has that ID.`                         |
| A meeting file that is cut short, empty, from a newer TalkQTE, or gone | Passed over in the list and in search; its ID answers like no meeting; the others are still read |
| A list (`index.json`) that cannot be read, or is from a newer TalkQTE  | Nothing is shared                                                                                |
| A deletion record that cannot be read                                  | Nothing is shared: a deleted meeting could not be told apart                                     |
| The app writing a meeting while it is read                             | The meeting as it was or as it is, whole                                                         |
| A fault inside a tool                                                  | "Internal error." and nothing else; the fault's own message is not written anywhere              |

Not handled: the time a call takes is not evened out, so a program could tell from it whether a 32-character ID is some meeting's. IDs are random, and such a program can list the folder anyway.

## The commands for the later control

Registered, and **no window may call them** until the change that builds the switches allows it (`CLOSED` in `src-tauri/tests/command_permissions.rs`):

| Command                                | Does                                                                                                                       |
| -------------------------------------- | -------------------------------------------------------------------------------------------------------------------------- |
| `meetings_for_ai_apps_status`          | Whether the feature is on, and whether it can be changed (not in a lab run, with a newer settings file, or with no folder) |
| `set_meetings_for_ai_apps`             | Turns it on or off in `settings.json`. If the file cannot be written, nothing changes and the command says so              |
| `set_kept_meeting_shared_with_ai_apps` | Shares one kept meeting, or stops that. Refuses an ID that is no meeting's                                                 |

A meeting's flag is read with the meeting: `kept_meetings` and `open_kept_meeting` return `sharedWithAiApps` when it is on.

The first command's answer follows the file and not what the app holds in memory, because the other process reads the file. That is why a choice that could not be saved is undone and reported, where other settings stay in effect until quit.

## Going back to an older build

See the rows in the [release path](release-path.md#going-back-to-an-older-build). In short: an older build has no `mcp` mode, and both switches fall to off there by themselves, which stops sharing and never widens it.

## Acceptance and what is next

Checked, with made-up meetings only: every rule above in `src-tauri/src/meetings_for_ai_apps/tests.rs`, the switch's commands in `src-tauri/src/meetings_for_ai_apps_commands.rs`, and the real executable started with pipes on a temporary folder in `src-tauri/tests/meetings_for_ai_apps_process.rs`.

Not checked:

- any real AI app, and whether it handles the two generations of the protocol as this expects;
- a release build, a signed bundle, and the path a person would type;
- Windows outside CI's debug build;
- how long a call takes with a large history;
- whether an AI app treats meeting content as data, which is its part and not TalkQTE's.

**Next readiness blocker:** the two switches in the app, with words that say what the section above says: that sharing is with every AI app on this computer, and that what was read cannot be taken back. **Acceptance check:** with the installed app and made-up meetings, share one of two meetings, connect one MCP client, and see that it lists and reads that one only; unshare it and ask again without restarting the client; turn the feature off and ask again.
