# Model-decided cues: design

Status: design note, 14 November 2026. Updated the same day: the development backend is implemented behind the `claude-cli` Cargo feature and tested against a fake `claude` executable. No model has been called from the app. The first real call needs the owner's go-ahead. The owner has decided that the real app's cues come from a model, and that the phrase rules in `src-tauri/src/engine.rs` will be removed, because they do not decide what a conversation needs.

A build without a model connection shows no cues and says so. This note says how the model is reached from the app, what leaves the device, and what happens when it fails.

It builds on parts that already exist and are tested only with fictional adapters:

- the provider-independent [evaluator worker and session permission](cue-evaluator.md);
- the [processing proposal](processing-plan.md), whose failure table this note keeps;
- the [lab](claude-cue-lab.md) and [simulation](cue-simulation.md), whose request, prompt and CLI isolation it reuses rather than forks.

## The order of work

1. This note.
2. A development backend that calls the Claude Code CLI with the owner's own subscription, behind an explicit connection, with a visible sending indicator, a development decision log, and disclosure in the app, [PRIVACY.md](../PRIVACY.md) and the README.
3. Removing the phrase rules, their cues and their tests, and rewriting the documents that describe on-device cue decisions.

The development backend is for the owner's own use and the lab only. A shipped product cannot share one person's subscription among its users. The Anthropic API was selected as the cue provider on 16 November 2026 and exists as a development lab backend; the shipped key and billing arrangement and production acceptance remain open. That release blocker is recorded in the [product readiness plan](product-readiness.md#cloud-providers-for-a-shipped-product).

## Where it runs

All of it runs in the Rust engine; React stays a renderer.

The engine already owns these, and keeps them:

- when to ask;
- what goes in a request;
- checking the reply;
- applying it under the lifecycle rules: one cue at a time, the 18-second unread lifetime, counted since 12 December 2026 from when the newest cited line reached the app rather than from when it began, cooldown, hold, dismissal, pause and Stop;
- the permission that allows sending at all.

The evaluator worker in `src-tauri/src/cue_evaluator.rs` runs the backend on its own thread, never in an audio callback or a UI command.

React sends only controls, through narrow commands: connect, disconnect, approve, pause, dismiss and hold. It receives the existing cue snapshot plus a content-free status. It never sees a prompt, a raw reply, a command line or a credential.

The backend is replaceable behind the existing `Evaluator` trait. The engine does not know which backend answers, only that a validated decision came back in time. The browser preview keeps its fictional simulation and never calls a backend.

## The listener's name, beside the model

Two phrase rules for the name set in Settings run on every line, with or without a model, before any request (`src-tauri/src/engine/addressed.rs`, since 1 December 2026):

- **"Asked you"** when a line asks the listener something by name. Besides the comma forms of the earlier rule, it takes the shapes streamed transcription writes: no comma and no "?" ("Mara can you send that over"), the name at the end ("what do you think Mara"), the name in the middle as the person spoken to ("the date moved Mara can you confirm it"), a request ("Mara I need the numbers by Friday", "Mara send me the deck"), lower case or a common respelling ("Marra"), a sentence that is only the name followed by the question ("Thanks Mara. Could you share the deck?"), and the name and its question in two fragments from one speaker label within six seconds. It stays quiet for a name that is the object or subject of something else ("send it to Mara", "ask Mara", "Mara did that"), another person with the same first name ("Mara from finance", "the other Mara", or a different surname when the listener gave one), a name inside another word ("Marathon", "Tamara"), and a possessive ("Mara's slides"). A first name that is also an everyday word ("Will", "Grace") keeps only the comma forms. It lasts 20 seconds with a model connected, 45 seconds without, and takes the place of any unread cue and of an opened "Mentioned you" card. A question to the listener and one other person by name counts, at the start of the sentence or after a clause with a pause and a request to "you" after it ("Mara and Dana, can you check the van?", "…but I'm passing it to Mara and Dana, you could take this banner"). Since 2 December 2026 it also takes discourse words before the name as an opening ("Anyway, Mara, …", "You know, Mara, …"), indirect requests ("it would be great if you…", "I'd like you to…", "what we'll want to do…"), and a line that opens a sentence with the name and a pause and puts a request to "you" anywhere in it.
- **Not "Asked you"** (since 2 December 2026, after blind judging on real meetings), whichever reading found the question: a greeting or small talk ("Hi Mara, how are you?", "how's it going", "welcome back"), a check that they are there or can hear ("Mara, are you there?", "Mara can you hear us", "you're on mute"), the name just after "say", "imagine", "suppose", "if", "for example" and the like, or inside quotation marks that do not take in the whole line ("He wrote "Mara, can you send it?" in the chat"); thanks with only a short fragment, or a bare question word, and no "you" ("Thanks again for what, Mara?", "Dana, what now, Mara?"). Not covered: a task put to someone else with the listener as its object ("follow up with Mara"), and the name between commas mid-sentence before a "to…" clause, which reads the same as an appositive ("the new lead, Mara, who starts Monday").
- **"Mentioned you"** (experimental, **off by default** since 2 December 2026; Settings, Cues & companion) when a line says something to the listener by name without asking: the name opens a sentence, after a greeting but not after thanks or praise, and a pause or "I", "we", "you"… follows ("Mara, I'm still chasing the supplier", "Mara I have the keys"), or the name closes a sentence that speaks to "you" ("I'll send you the deck later Mara"). Not a third-person mention ("Mara did that", "as Mara said"), credit or thanks ("great job Mara", "Mara, great work"), small talk, an example or quoted speech, or an everyday-word name. It shows the line, lasts 10 seconds, is raised at most once every three minutes, only into an empty slot, and leaves no pause when it expires or is dismissed. Neither its limit nor its card ever keeps an "Asked you" question off the screen. The setting is saved as `mentionCuesOn`; the earlier `mentionCues` key is ignored, since it was written on every save while the default was on.

With both sources, a microphone line ("You") never raises either: it is the listener, or the call heard through their speakers that the echo guard missed. The remote speaker's words arrive once from the application, and that line counts. The listener's own lines also hold cards back:

- **Already talking:** no card when a "You" line of three or more words ended less than 3 seconds before the question or mention began (`LISTENER_NEAR_MS`, `LISTENER_TURN_WORDS`). A one- or two-word backchannel ("yeah", "mm-hmm") is not a turn. Microphone lines still on their echo hold count, since copies of the call are removed from the transcript once recognized; a copy the echo guard misses can wrongly hold a card back.
- **Answer under way:** no "Asked you" card when, as the question's final line reaches the engine, the listener's microphone has a turn in progress (updated in the last 2 seconds) that began after the question ended and has three or more words. Only the turn's timing is read, never its interim words. If the call began a turn of its own within 1.5 seconds of it, it is more likely the call heard through the speakers and does not count. The question's final line is the end of the asking turn, and it usually arrives a second or more after the speaker stopped, so by then the listener has had about that long to start; there is no separate wait before showing.
- **Answered:** an unread "Asked you" or "Mentioned you" card goes when a "You" line that began after it reaches the cue engine. Microphone lines reach it only after the 6-second echo hold (`ECHO_HOLD_MS`; up to 15 seconds while a call turn overlapping the line is still forming), so an immediate answer clears the card about 6 seconds later, not at once.

- With the microphone alone there is no "You" label, so neither applies.

**Blind judging, December 2026.** Two blind judges scored the rules as they were before these changes on 18 real meeting transcripts and one owner call (37 moments; counts only, kept in the private lab). "Mentioned you", 20 to 21 cards: helpful 1 and 0, partly 2 and 6, not helpful 18 and 14. "Asked you", 5 cards: helpful 0 and 1, partly 1 and 1, not helpful 4 and 3. Of 12 lines naming the listener that raised no card because of the mention limit or a taken slot, the judges rated 5 to 7 at least partly worth one. The changes above answer those findings; they have not been re-judged.

The model is still asked about every line, and a "Mentioned you" cue is not sent to it as the cue on screen. A model cue may take an unread "Mentioned you" cue's place (an opened one keeps its slot). So when someone tells the listener how something stands and then makes a soft commitment ("I'll call them today, maybe tomorrow"), the mention appears first and the model's cue about the commitment, with the running list on, replaces it: one card at a time, not two for the moment. Without a model the commitment's hedge keeps the "Said" quote from firing, and the mention stays. Live transcripts do not yet carry who said a line; when a real speaker name is available, it belongs in the lead ("Dana mentioned you", "Dana asked you") in place of the generic one.

## The request

It has the same shape as the lab's app-style request (`buildPrompt` in `scripts/cue-lab.mjs`, with the simulation's cue history and listener name), so a decision measured in the lab is a decision the app would get.

```json
{
  "events": [{ "id": "transcript:…", "speaker": "Speaker", "text": "…" }],
  "existingCue": { "text": "…", "sourceIds": ["transcript:…"] },
  "userName": "…",
  "earlierCues": [
    { "text": "…", "state": "resolved", "sourceIds": ["transcript:…"] }
  ]
}
```

- **`events`:** the newest six fresh transcript lines, plus any older lines the cue on screen cites. Every line carries the one label "Speaker", as live transcripts do today. With the running list on (**on by default** for own-key live sessions; part of the reviewed configuration), `events` also holds up to 8 older lines of the session that state a date, a commitment, a decision or a numeric constraint, picked by fixed word rules, within 16,384 serialized bytes and in time order. Such a request also carries `"runningList": true`, which chooses a fixed prompt variant with the stricter reminder rule and the promise-and-close rule (a missing date or owner may get one short cue; at the close, one cue may name the most consequential open item). A cue still needs one cited line under 18 seconds old. Under one blind judge the running list alone was no better than the app without it. With the whole bundle (the two rules, the short-line skip and both wording guards), two blind independent judges on six unseen meetings found 40% and 55% of shown cues useful or partly useful (36% where both agreed) against 8%, 22% and 8% for the app as it was; clearly useful cues remain rare (1 to 4 of 47). See [the running list](own-key-cues.md#running-list-on-by-default) for what it sends, the review wording and the lab evidence.
- **`existingCue`:** the cue on screen, or `null`.
- **`userName`:** the listener's session name, only when Settings has one.
- **`earlierCues`:** up to four cues this session has shown, oldest first, each with how it ended (`resolved`, `withdrawn` or `expired`). A cue the person dismissed is listed as `expired`. Each also lists the lines it cited when shown (`sourceIds`, one to four), which may have left the window. The field is present only when there is something to list. A cue decided but never shown is not listed.

The system prompt is the lab's compact prompt, with its glance rule, the sentence that says whose name `userName` is, and the sentence about earlier cues. The prompt text, the CLI arguments and the inherited-credential list will move into one shared file, read both by the lab scripts and by the Rust build (`include_str!`). The lab and the app then cannot drift apart, and a test on each side checks that the copy it uses is that file. Its location is chosen when the lab scripts are changed to read it.

The existing request bounds stay:

- at most 32 sources;
- at most 4,096 bytes of text per line;
- at most 32 KiB in all;
- an oversized request fails before anything is sent, with no truncation and no partial batch.

Prior notes are never sent by the development backend. Its review screen does not offer them, and the permission refuses a review that selects one. The approved-note path in the evaluator stays for other backends; offering notes needs a separate review.

**When a request is made.** A request is made on a new transcript line, at least two seconds after the previous request, as in the simulation. Only one request is ever in flight. A line that arrives while one is in flight cancels it, and one catch-up request follows with the latest lines, using the existing coalesced scheduling. No backlog is kept and nothing is replayed.

The simulation's rule that sets aside "Mm" and "Yeah" is a phrase list that decides when to ask. It is not adopted in the first version, which keeps the app free of phrase rules. It can be revisited with the lab's evidence on overtaken decisions.

## The reply and its validation

The reply is the lab's compact reply, exactly three fields:

```json
{
  "action": "show|quiet|resolved|withdraw",
  "cue": null,
  "sourceIds": ["transcript:…"]
}
```

Anything else fails validation and shows nothing. Each rule below is checked:

- the reply is a single JSON object of at most 4,096 bytes;
- no field is unknown, missing or repeated;
- `action` is one of the four values;
- `show` comes only when no cue is on screen, with a non-empty cue of at most 240 characters;
- `quiet`, `resolved` and `withdraw` carry `"cue": null`;
- `resolved` and `withdraw` come only when a cue is on screen;
- `sourceIds` holds one to four distinct IDs, each from the request's `events`.

The glance rule asks for at most ten words; a longer cue is still shown, and its length is recorded in the decision log.

The current evaluator expects five fields, including `reason` and `observedUse`. It will accept the three-field reply instead, and those two fields are dropped. Nothing from a reply is kept beyond the cue it shows.

The CLI's own JSON wrapper is checked before the decision inside it:

- the result reports success;
- its model usage names only the requested model, or the reply is refused.

A valid decision is applied only if the request it answers still matches the current session, sources, cue on screen and permission. A reply that has gone stale is dropped and recorded as stale. The development lab backend is the one exception: a reply in time to a transcript that has only grown is still applied, so a lab cue reflects speech up to 8 s before it appears and newer speech is checked next ([details](development-lab-evaluator.md#one-request-and-one-newest-context)).

## Timeouts and failure

Each request has a deadline of eight seconds (`DEADLINE` in `src-tauri/src/claude_cli.rs`), within the worker's existing ten-second ceiling. The first request of a session also runs the version and sign-in checks inside that deadline, so a slow cold start can time out once. A cue that would arrive more than 18 seconds after its newest cited line is refused, as it is now.

There is no retry, no fallback to another model, no fallback to phrase rules and no queue. Capture and the transcript carry on whatever happens.

**Slow replies (the owner's rule, 14 November 2026).**

- **One reply over the deadline is skipped.** No cue is shown that time, the late result is dropped when it arrives, and the next new line is sent as usual.
- **Two timeouts in a row stop cues for the session**, with the plain reason.
- **A reply in time resets the count**, and so does turning the connection back on. A request overtaken by newer speech neither counts nor resets it, so a timeout, overtaken requests, and a second timeout count as two in a row. Because newer speech overtakes a request, a timeout happens only when the conversation is quiet for the whole deadline.

The count is `TIMEOUTS_TO_STOP` in `src-tauri/src/engine/evaluation.rs`, so changing it is a one-line edit.

**Every other failure stops sending at once** for the rest of the session: usage limit, sign-in, inherited credentials, an unusable reply, and a CLI error. The reason is shown in plain words in the notebook. Sending starts again only when the person reviews and turns the connection back on.

| What happened                                                                   | What the person sees                                                                                               | Sent?                    |
| ------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------ | ------------------------ |
| The connection is off, or this build has no backend                             | "Cues are off until you turn on the model connection." or "No model cues: this build has no model connection."     | Nothing                  |
| The Claude Code CLI is missing, too old, or not signed in to a subscription     | "Cues are off: Claude Code is not installed / needs updating / is not signed in."                                  | Nothing                  |
| An API key, provider switch, gateway or proxy setting is inherited              | "Cues are off: an API key or provider setting is present, and this connection uses only your Claude subscription." | Nothing                  |
| A usage or rate limit was reached                                               | "Cues stopped: your Claude usage limit was reached."                                                               | No more                  |
| No connection, or the CLI reported an error                                     | "Cues stopped: the model could not be reached."                                                                    | No more                  |
| The deadline passed once                                                        | Nothing; that request is skipped                                                                                   | The next line, as usual  |
| The deadline passed twice in a row                                              | "Cues stopped: the model took too long to reply twice in a row."                                                   | No more                  |
| The reply was unreadable, malformed, from another model, or cited unknown lines | "Cues stopped: the model's reply could not be used."                                                               | No more                  |
| The request would be too large                                                  | "Cues stopped: the conversation lines were too long to send."                                                      | Nothing for that request |

The wording above is what the notebook shows. The companion shows a cloud with an alert and one word, "Limit" for a usage, rate, spend, request or input limit and "Error" for anything else, so a stop the person did not choose reads apart from their own pause ("Cues off") and from processing turned off (a crossed-out cloud and "Off"); when the live list or prepared notes are in the bar the word stands under the glyphs; why cues stopped stays there after the person presses Pause, and a microphone that is not heard ("No mic") comes before it; the same reason is in its tooltip and for screen readers, and it never says "Local" while lines may be sent. A usage limit and a rate limit share one message, because the CLI's wording does not reliably tell them apart.

## What leaves the device, and when

**Nothing is sent until the person turns the connection on.** It is off at every start and lasts only for the session, except for the explicit [development launch consent](real-app-lab.md#model-connection-without-clicks) in debug builds with both development features. That setting approves conversation only, with no notes, and these builds enforce a session-wide call cap (default 100). Turning it on shows a review screen stating where lines go, what is sent and when:

- **Where:** to Anthropic, through the Claude Code CLI on this Mac, using the person's own signed-in Claude subscription and its usage allowance.
- **What:** the request above. That is up to six recent transcript lines and the lines the cue on screen cites (plus, only with the optional running list on, up to 8 older lines of the session), the cue on screen, up to four earlier cue texts with how each ended, and the session name if one is set.
- **When:** after a new transcript line, at most once every two seconds, one request at a time, until the session stops, the person turns the connection off, or a failure stops it.
- **Live list:** this development backend never sends list requests. The quiet live list (on by default; topics only) runs only in own-key sessions, as separate requests described in [own-key cues](own-key-cues.md#live-list).

**Never sent:**

- audio, or the full transcript in one request; but because a request follows each new line, over a session nearly every transcript line is sent, a few at a time;
- notes typed in the notebook, or imported notes;
- focus lines;
- file paths, account details, or device or input names.

**Visible while it is on.** The notebook and the companion both show that the connection is on, and show when a request is being sent. The indicator stays visible as long as the connection is on. Stop, ending the session and quitting the app turn the connection off. Pause cues cancels any request in flight and sends nothing until speech resumes.

**What Anthropic does with what is sent** follows the person's own Claude account terms and settings. The CLI runs with session persistence off. That does not remove the provider's own retention, or any local state the CLI keeps, and the app does not claim either is removed. Lines already sent cannot be recalled.

## The development backend

- **Build.** A Cargo feature, `claude-cli`, used in development builds only.
- **Arguments.** It starts `claude` with the lab's isolated arguments: print mode, no tools, no MCP, no slash commands, no session persistence, hooks off, `switchModelsOnFlag: false`, only the requested model available, and JSON output.
- **Environment.** It passes an allowlisted environment, and refuses to start if any inherited credential name from the lab's list is present.
- **Model and effort.** Chosen from the lab's options with the development settings `TALKQTE_CUE_MODEL` (`opus-5.5` or `haiku-5.5`) and `TALKQTE_CUE_EFFORT` (`low` or `medium`), read when a live session starts. The default is the lab's, Opus 5.5 at medium. An unknown name leaves cues off with that reason shown ("Cues are off: TALKQTE_CUE_MODEL or TALKQTE_CUE_EFFORT names an option this build does not have"), and no review can be prepared.
- **Checks.** Version and subscription sign-in are checked once per session, on the first request, before that request is sent. Running them when the connection is turned on would need a separate call outside the request worker, so they stay on the first request. Inherited credentials are checked before every request.
- **Limits.** Standard output is capped at 128 KiB. Each call runs in a fresh empty folder, removed afterwards, and in its own process group. That group is ended on cancellation, at the deadline, as soon as the call itself finishes (so a helper it left behind cannot hold its output), when the app quits, and on Ctrl-C, a terminal hang-up or a polite kill.
- **No retries.** There is no `--fallback-model` and no API path.

**The decision log** is development-only and shares one file and one format with the real-app timing log (`src-tauri/src/timing_log.rs`). It is behind the `timing-log` feature and an explicit file path, and nothing is sent anywhere. The backend records four events beside the timing log's own:

- `evaluator`: the connection turned on or off, with model, effort, backend and approval origin (`review` or `launchSetting`);
- `evaluation_stopped`: no further request sent because the session call cap was reached, with failure `call_limit`;
- `evaluation_requested`: session, request number, the last line covered, the number of lines sent, and whether a cue was on screen;
- `evaluation_result`: one of `show`, `quiet`, `resolved`, `withdraw`, `failed`, `stale` or `cancelled`, with latency and a fixed failure code. A decision that arrived but was not applied (`stale`, or a `timeout` read after the deadline) keeps its `action` code. An applied lab decision adds `through_segment` (the newest line it was evaluated through), `lag_lines` (lines after that line when it was applied) and `lag_ms` (the newest of those lines' `at_ms` minus the through line's, 0 when there are none; not the reply's latency);
- `cue_dropped`: a `show` that was not displayed, with its request number and one fixed reason: `slot` (a cue was on screen), `asked` (it cites a line that already raised "Asked you"), `spoken_question` (a copied question without new cited speech), `expired_source` (its newest cited line is 18 seconds old), `cooldown`, `focus` (Focused mode and not about a focus line), `repeat` (the same cue within two minutes), `repeat_sources` (every cited line was cited by one listed earlier cue, however the cue is worded), `echo_overlap` (with the running list on, in meeting mode, 70% or more of the cue's content words are in the lines it cites; owner-or-date questions are exempt), `conflict_wording` (in meeting mode, the cue's words match "conflict", "conflicts", "versus", "vs", "which is it", "which is right", "which is correct", "which date", "or not", "but now" or "now says" as whole words, ignoring case), `stale` (no cited line is fresh speech) or `stale_request` (the reply came back after new speech or a change to the cue on screen, notes, name or focus; a line passing 18 seconds while the model answers is not such a change). It never holds the cue's words;
- `cue_decision` with `decider: "model"`, the request number and the first line it cites, recorded where the engine accepts the cue, without the cue's words. Phrase-rule cues carry `decider: "phrase_rule"`.

`evaluation_result` failure codes are `timeout`, `invalid_reply`, `rate_limited`, `input_limit`, `sign_in`, `credentials` and `unavailable`. A request ended by Stop, Pause, turning the connection off or newer speech is recorded as `cancelled`. These events carry ids, counts and fixed codes, never the prompt or the raw reply. A reviewer joins them to the timing log's lines and cue text. Tools such as the dialogue simulation's listener can read the real app's cues from those same events, or from the existing cue snapshot, with no new interface.

## Acceptance for the later changes

**Development backend**, with a fake `claude` executable, no model call:

- nothing is sent before the connection is on, after it is off, or after Stop;
- the review screen's content matches the request;
- inherited credentials, an old version and a missing sign-in are refused before any request;
- the arguments and environment match the lab's;
- a slow child is ended at the deadline;
- each failure row above produces its plain reason and stops sending;
- a reply from another model is refused;
- the indicator is visible while sending;
- the decision log carries no text.

The first real call needs the owner's go-ahead, on fictional speech.

**Removing the phrase rules:**

- a build without the backend raises no cue from any line and says why;
- the lifecycle rules stay covered by tests that use fictional evaluators;
- no document claims on-device cue decisions.

**Still open whatever these changes pass:**

- latency against the [budgets](budgets.md) in a live session;
- cue quality and usefulness, which the [comparison study](comparison-study.md) is for;
- a production provider.
