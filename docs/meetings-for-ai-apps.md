# Meetings for AI apps (built, off until a person turns it on)

The goal: in Claude Desktop, Claude Code or another app that speaks the [Model Context Protocol](https://modelcontextprotocol.io) (MCP), a person adds TalkQTE once and then asks "what did we decide in Tuesday's supplier call?" The app reads only the saved meetings that person chose to share with it.

**Status, 2 January 2027.** Both halves are built and tested with made-up meetings: the Rust side that answers, and the two controls a person presses. It is off until someone turns it on in **Settings → Meetings & storage → AI apps** and then ticks **AI apps can read this meeting** on a saved meeting. One real MCP client without any AI model, the official MCP Inspector, was run against a debug build on made-up meetings and got the right answers in both generations of the protocol ([the client check](#the-client-check)). **No AI app has been connected**, on any computer. The build installed on one Mac on 31 December has both halves, but only `talkqte mcp` with its input closed was run in it: it ended with status 0 and printed nothing, and with no request it reads no setting and no meeting. The three builds that followed it, two on 1 January and one on 2 January, have both halves too, and neither switch was tried in them.

| Built                                                                              | Not checked                                                              |
| ---------------------------------------------------------------------------------- | ------------------------------------------------------------------------ |
| `talkqte mcp`: the same executable, started without the app, answering three tools | An AI app of any name, and what it does with the entry                   |
| The switch in Settings and the tick box on a saved meeting, both off by default    | The installed app: the switch, the path it shows, and a client beside it |
| The entry to copy into an AI app, with this computer's path of TalkQTE             | A release build, a signed bundle                                         |
| Tests of every rule on this page, on macOS; CI runs them on Windows and Linux too  | Windows outside CI's debug build; a screen reader; a phone or tablet     |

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
| One saved meeting | `sharedWithAiApps` in that meeting's `meeting.json` | The meeting is not listed, read or searched, and its ID answers like one that does not exist |

Both are read from disk again **at every tool call**. A change in the app therefore applies to the AI app's next request, without restarting the AI app. A test turns each off and on between two calls of one running process.

- **Absent means off.** Neither key is written until it is turned on, so the files of someone who never uses this are written exactly as before. Only the value `true` counts: any other value is off, and a damaged value in a meeting's file does not make the meeting unreadable in the app.
- **The sentence while off** is `Sharing meetings with AI apps is off in TalkQTE, so there is nothing to read. The person using TalkQTE can turn it on in its Settings, under Meetings, and choose there which saved meetings to share.` It holds no title and no count. The three tools are still listed, because the list of tools holds nothing of the person's.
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

Saved meetings are **unencrypted files** in TalkQTE's data folder ([saved meetings](meeting-history.md)). Any program that runs as this person can already read all of them, shared or not, without TalkQTE. And any such program can start `talkqte mcp`.

So the two switches are **not a lock**. What they do:

- They decide what TalkQTE itself hands to an app that asks through this door. An AI app that keeps to MCP gets the shared meetings and nothing else.
- They let the person stop it from the app, at the next request.

What they do not do:

- They do not stop a program from reading the files directly, or from changing `settings.json` or a meeting's file to turn sharing on. A program that can write there needs neither.
- They do not tell one AI app from another. Whatever is shared is shared with every program that starts this mode. There is no per-app choice and no sign-in.
- They keep no record of what was read: this mode writes nothing.
- They do not reach what an AI app already read. See below.

**What happens after an answer is not TalkQTE's.** TalkQTE sends nothing to anyone in this mode. The AI app receives what it asked for and may send it to its own AI provider, under the person's own account and that provider's terms, and may keep it in its own history. Unsharing or deleting a meeting in TalkQTE removes none of that.

## Connecting an AI app (not tried with one)

TalkQTE changes no other app's settings. While the switch is on, Settings shows the entry below with the path of the TalkQTE that is running, a **Copy entry** button, and the same text in a read-only field that can be selected where copying is blocked. The person adds it to their AI app's list of MCP servers themselves:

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

That path is where a macOS build's executable is; on Windows it is `talkqte.exe` in the installation folder. In the app the path is the one the system reports for the running program (`std::env::current_exe`, through `meetings_for_ai_apps_status`); it is shown and copied, never logged or sent. A development build therefore shows its own path under `target`, and a path that is not text gives no entry at all. The form above is the common one for a local MCP server, and Settings also says which part is the command and which the argument. **No AI app was connected** while building this, so no client's own steps are described, here or in the app.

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

## The commands behind the controls

Only the notebook window may call them (`capabilities/main.json`). The companion may not: a test reads the capability files and fails if any other window is allowed (`sharing_meetings_with_ai_apps_is_for_the_notebook_alone` in `src-tauri/tests/command_permissions.rs`), and each command also refuses a window that is not the notebook.

| Command                                | Does                                                                                                                                                      |
| -------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `meetings_for_ai_apps_status`          | Whether the feature is on, whether it can be changed and if not why (a lab run, a newer settings file, no folder), and the path of the running executable |
| `set_meetings_for_ai_apps`             | Turns it on or off in `settings.json`. If the file cannot be written, nothing changes and the command says so                                             |
| `set_kept_meeting_shared_with_ai_apps` | Shares one saved meeting, or stops that. Refuses an ID that is no meeting's                                                                               |

A meeting's flag is read with the meeting: `kept_meetings` and `open_kept_meeting` return `sharedWithAiApps` when it is on.

The first command's answer follows the file and not what the app holds in memory, because the other process reads the file. That is why a choice that could not be saved is undone and reported, where other settings stay in effect until quit.

## Going back to an older build

See the rows in the [release path](release-path.md#going-back-to-an-older-build). In short: an older build has no `mcp` mode, and both switches fall to off there by themselves, which stops sharing and never widens it.

## The controls in the app

| Where                                  | What                                                                                                                                                                                                                                                                                                                                                        |
| -------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Settings → Meetings & storage, AI apps | One switch, off. Beside it, before it is turned on: sharing is with every AI app or other program on this computer that is given the entry; an AI app may send what it reads to its own AI provider under the person's own account; what was read cannot be taken back; turning it off stops AI apps reading from their next request on. No second question |
| The same place, while on               | How many meetings are shared, **Choose in Meetings**, and **Connect an AI app**: the entry, **Copy entry**, and the sentence that TalkQTE changes no other app's settings                                                                                                                                                                                   |
| The same place, while off              | If meetings were ticked before: how many, and that turning it on shares them again                                                                                                                                                                                                                                                                          |
| A saved meeting, only while it is on   | One tick box under the meeting's details, **AI apps can read this meeting**, and the mark **AI apps can read** beside its date. No button is added to the meeting's actions                                                                                                                                                                                 |
| The Meetings list, only while it is on | The same mark on each shared meeting. Sharing is not changed from the list                                                                                                                                                                                                                                                                                  |

- **The controls show what is saved, not what was pressed.** The switch and the tick move when Rust answers. While a change is being saved they show the earlier state, and a second press during it, or within half a second after it, is taken for the same press.
- **A choice that could not be saved** is said in Rust's own sentence, and the state is read again. For the switch that means AI apps read what they could before.
- **Where it cannot be changed** the switch is there, off and not pressable, with the reason: a lab run, a settings file from a newer TalkQTE, or no folder for settings.
- **A meeting deleted while its tick is pressed** is closed, and the list says it is no longer saved.
- **Outside the desktop app, and when the state cannot be read,** the switch is unticked and fixed, with the reason that the setting could not be read, so it may be on or off: nothing is offered that may fail. The words under it do not say Off. They say that if it was on before, AI apps still can read: the settings file decides, and `talkqte mcp` reads it by itself.

Browser tests cover each of these on the native stand-in with made-up meetings, in Chromium and WebKit, with a mouse, a keyboard and a phone-sized touch screen (`tests/meetings-for-ai-apps.spec.ts`); the states are drawn in [the specimen sheet](brand/meetings-for-ai-apps.html). The stand-in answers the commands in memory, so these tests say nothing about the built app.

## The client check

The engine was written from the specification. On 30 December 2026 it was tried with a real client that has no AI model in it: the official **MCP Inspector, `@modelcontextprotocol/inspector` 2.21.0**, in its command-line mode (`--cli`), installed in a temporary folder outside the repository with a temporary home folder. It started the **debug** executable built from this change, with `TALKQTE_DEV_MCP_DATA_DIR` naming a temporary folder of made-up meetings. Nothing was sent to any AI provider and no AI app was connected.

| The Inspector's setting               | How it opened                                                                                     | What TalkQTE answered                                               |
| ------------------------------------- | ------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------- |
| `--protocol-era legacy` (its default) | `initialize` with `2025-11-25`, then `notifications/initialized`                                  | `2025-11-25`, the tools capability alone, the server's instructions |
| `--protocol-era modern`, and `auto`   | `server/discover` with `2026-07-28` in `_meta`, then each request by itself with the same `_meta` | `supportedVersions: ["2026-07-28"]`, the tools capability alone     |

In each of the three ways, against three folders with the same two made-up meetings ("Supplier call" and "Private review"):

| Folder                              | `tools/list`    | `list_shared_meetings`              | `read_shared_meeting` (Supplier call's ID)     | `search_shared_meetings` ("marlow")    |
| ----------------------------------- | --------------- | ----------------------------------- | ---------------------------------------------- | -------------------------------------- |
| The feature off                     | The three tools | The sentence while off, as an error | The same sentence                              | The same sentence                      |
| On, nothing shared                  | The three tools | No meetings, `total` 0              | `No shared meeting has that ID.`, as an error  | No hits                                |
| On, Supplier call shared of the two | The three tools | Supplier call alone, `total` 1      | Its notes and both lines, the first one marked | Both of its lines, none of the other's |

- The Inspector showed each answer as the JSON above and ended with status 0, or with its status 5 (`tool_is_error`) where the tool answered with an error, which is what those rows expect.
- "Private review" and its line appear nowhere in what was exchanged, in any of the 36 runs. Both directions were recorded by a small script between the Inspector and the executable.
- The executable wrote nothing to standard error, and the three data folders were byte for byte the same afterwards.
- The Inspector's check of the tools' schemas (`--strict`) reported no problem.
- **Nothing in the engine had to be changed.**

What this does not show: an AI app, which may open differently or pass other arguments; a release build, which ignores `TALKQTE_DEV_MCP_DATA_DIR` and reads the real folder; Windows; and the Inspector's other modes (its web page and terminal interface were not used).

To write the same three folders again: `TALKQTE_CLIENT_CHECK_DIR=<an empty folder> cargo test --manifest-path src-tauri/Cargo.toml --test meetings_for_ai_apps_process -- --ignored`. It refuses a folder that is not empty.

## Acceptance and what is next

Checked, with made-up meetings only: every rule of the engine in `src-tauri/src/meetings_for_ai_apps/tests.rs`, the switch's commands and the path they give in `src-tauri/src/meetings_for_ai_apps_commands.rs`, who may call them in `src-tauri/tests/command_permissions.rs`, the real executable started with pipes on a temporary folder in `src-tauri/tests/meetings_for_ai_apps_process.rs`, the controls in `tests/meetings-for-ai-apps.spec.ts`, and the client check above.

Not checked:

- any real AI app: whether it accepts the entry, which generation it speaks, and whether it treats meeting content as data, which is its part and not TalkQTE's;
- the installed app: the switch and the tick box in a built app, and the path it shows;
- a release build and a signed bundle;
- Windows outside CI's debug build;
- how long a call takes with a large history;
- the controls with a screen reader, and on a real phone or tablet.

**Next readiness blocker:** the acceptance check on an installed build, by the owner, with made-up meetings. It no longer waits for a build: the one installed on 2 January has the feature. **Acceptance check:** in the installed app turn the switch on, copy the entry into one MCP client, share one of two made-up meetings and see that the client lists and reads that one only; untick it and ask again without restarting the client; turn the switch off and ask again.
