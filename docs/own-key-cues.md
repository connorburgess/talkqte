# Cue decisions with your own API key

With an API key stored for your chosen cue provider — **Anthropic**, **OpenAI**,
or **Gemini** ([provider keys](provider-keys.md)) — every build, ordinary and
release builds included, registers an in-app cue connection for live sessions
(`src-tauri/src/anthropic_api.rs`, `openai_api.rs`, `gemini_api.rs`, coordinated
by `src-tauri/src/llm_provider.rs`). It calls your chosen provider's official
API directly from the app. There is no TalkQTE server and no lab broker, and
nothing falls back to another service. With a Deepgram key also stored, an
ordinary build can run the whole loop: capture, Deepgram transcription, a cue
decision from your selected provider and model, and the cue shown and cleared.

This page describes source behavior and offline checks. Those checks do not
establish native acceptance, live provider quality or useful interview timing.

## Which connection a session uses

1. A lab launch that selects the lab evaluator uses the lab, unchanged.
2. A build with the development `claude-cli` feature uses Claude Code, unchanged.
3. Otherwise, the active cue provider selected in **Settings → Cue & notes
   provider** (defaulting to **Anthropic**) uses that provider's stored key and
   chosen curated or custom cue model ID.
4. With no key for the selected provider, a live start is refused (for example,
   `"Add your OpenAI API key in Settings to start a live session."`). A refused
   key gives `"<Provider> rejected your API key. Replace it in Settings to start
a live session."`

## When anything is sent

Ordinary **Start live session** approves the disclosed new-speech scope with
zero prior notes for the chosen own-key provider. Imports and automatic prior-
context selection never approve model sharing. During active capture, **Cue
processing → Review prior-note sharing** lets you choose exact stored copies,
review their provider/source/date/revision and destination, then **Update sharing
for this session**. Capture continues; cancelling review leaves the existing
scope unchanged. Lab and development routes keep their separate review rules.

Pause cancels pending effects and stops cue requests while retaining unchanged
approval; it does not stop transcription audio. Off, Stop and replacement
withdraw permission. See [processing controls](processing-controls.md) and
[cloud transcription](cloud-transcription.md#what-stops-it).

## The request

Every provider uses the shared cue policy (`scripts/fixtures/cue-decision.json`),
same native-owned bounded input projection, same three structured-output JSON schemas,
same 8-second deadline, same 64 KiB / 1 MiB / 4096-byte bounds, and same reply
normalization and validator:

- **Anthropic:** `POST https://api.anthropic.com/v1/messages` (`x-api-key`
  header, `anthropic-version: 2026-10-21`), SSE stream, curated models
  `claude-haiku-5-5` (default), `claude-sonnet-5-5`, `claude-opus-5-5`, or a
  custom model ID.
- **OpenAI:** `POST https://api.openai.com/v1/responses` (`Authorization: Bearer`
  header), `store: false`, `text.format` `json_schema` (`strict: true`), SSE
  stream, curated models `gpt-6-luna` (default), `gpt-6.2-sol`, `gpt-6.3-astra`,
  or a custom model ID. The curated models are asked for the least reasoning
  each accepts (`reasoning.effort`: `none` for Luna, `low` for the others). A
  custom ID gets no such setting, because the model may refuse it.
- **Gemini:** `POST https://generativelanguage.googleapis.com/v1beta/models/{id}:streamGenerateContent?alt=sse`
  with `x-goog-api-key` in the request header only (never in the URL query
  string), `systemInstruction`, `responseMimeType: "application/json"`,
  `responseJsonSchema`, SSE stream ignoring `thought: true` parts, curated models
  `gemini-3.5-flash-lite` (default), `gemini-helium`, `gemini-4-carbon`, or a
  custom model ID. The curated models are asked for the least thinking each
  accepts (`thinkingConfig.thinkingLevel`: `MINIMAL`, or `LOW` for Carbon); a
  custom ID gets no setting.

A reply that names a different model than the one asked for is not used. Cues
stop and say so, and that the request may be billed; the estimate counts that
request's worst case. A 404 that says the model does not exist stops cues and
asks for another model. [Models and prices](provider-keys.md#models-and-prices).

Transport uses TLS with rustls, bundled web roots, certificate validation, HTTPS
only, redirects disabled, and one overall 8-second timeout. Each request sends:

- One user message: the engine's `own_key_prompt_input` JSON. With no approved
  notes it preserves the existing `Request::prompt_input` bytes and system prompt.
  - It contains up to six recent transcript lines, all labelled `Speaker`, and
    any lines the cue on screen cites. With the optional running list on, it
    also contains up to 8 older lines of the session (see below).
  - It contains the cue on screen, up to four earlier cues with how each
    ended and the line IDs each cited, and the session name if one is set.
  - It never contains audio, the full transcript, manual meeting notes, unapproved
    imported notes or focus lines. Explicitly approved prior snapshots use the
    `selected-prior-context-v2` projection plus the shared untrusted-snapshot
    rule; this does not change the provider's output grammar.
- `output_config.format`: one of the lab's three JSON schemas, chosen by
  whether a cue is on screen and whether it is an "Asked you" cue.

`scripts/fixtures/anthropic-request.json` holds seven fictional requests: one
in Interview mode, one with lines joined into whole utterances and one with the
owner-or-date wording ([whole utterances on by default, owner-or-date off](#whole-utterances-on-by-default-and-owner-or-date-wording-lab-flag)). The lab's Node test and the app's Rust test both
build them and must match the fixture exactly: model, system text, user
message string, schema, thinking setting and the spend estimate.

The system prompt has two fixed variants, chosen only by the request's
`sessionMode`: Meeting mode (the field absent) never includes the interview
paragraph or its `"Earlier:"` framing; Interview mode adds that paragraph.
Each variant is byte-stable, so the provider caches each separately; the
approved selected-notes projection appends its rule to either. The running
list, whole utterances and the owner-or-date flag below each choose their own variants the same way,
through one field of the request (`runningList`, `utterances`,
`ownerDateRule`); without those fields the prompt is unchanged.

## Running list (on by default)

**Settings → Cues & companion → Send a running list of earlier key lines** is on
by default (`cueRunningListOn` in settings; the earlier `cueRunningList` key is
ignored so installations pick up the working default). It can be turned off in
Settings before a session; it applies from the next live session and cannot
change during one.

**Off:** the transcript part of each request is the fresh slice, the last six
lines under 18 seconds old, plus any lines the cue on screen cites. With the
option off the request bytes and the system prompt match the fresh-only
baseline; the shared request fixture and engine and prompt tests pin both.

**On:** each request also carries up to 8 older lines from the same session
that state a date, a commitment, a decision or a numeric constraint. Fixed word
rules in the app pick them, the same rules the lab measured
(`src-tauri/src/engine/evaluation/running_list.rs`,
`scripts/cue-running-list.mjs`); there is no extra model call.

- The newest 8 qualifying lines are kept. While the serialized input is over
  16,384 bytes the oldest is dropped. Every transcript line is then put in time
  order, with approved notes after them.
- Only lines inside the approved speech scope are eligible: nothing from before
  the approval or an earlier session. Nothing is stored beyond the session's
  transcript, and Stop and a new session clear it.
- The lines go as ordinary `events` with their real IDs, and the request adds
  one field, `"runningList": true`. That field chooses a fixed prompt variant
  with the stricter reminder rule: "A reminder must join two separate moments:
  something said earlier and current speech it bears on." It replaces "A
  reminder of something said earlier must cite that earlier line and the
  current line it bears on." It works the way `sessionMode: "interview"`
  chooses the interview paragraph. The same variant also adds the
  promise-and-close rule straight after the sentence that sends small talk to
  quiet: "Exception: a promise or task stated without a date or without an
  owner may get one short cue asking for the missing date or owner, once per
  task. When the meeting is wrapping up (recap, next steps, goodbyes), one cue
  may name the most consequential open item that still has no owner or date."
  Each variant is byte-stable and cached on its own: meeting or interview, with
  or without the running list, each optionally with the selected-notes rule, so
  eight in all, enumerated in a test. With the option off neither rule is sent.
- With the option on, in meeting mode, the app also drops a model `show` that
  restates the lines it cites (the echo-overlap guard, `echo_overlap`; see
  [usefulness policy](#usefulness-policy-and-limits)).
- The app knows each line's time, so a cue (or a resolve or withdraw) still
  needs at least one cited line under 18 seconds old. A cue citing only
  running-list lines is dropped as `stale`. A shown cue's 18 seconds run
  from when the newest cited line reached the app, so an old running-list
  line it also cites neither lengthens nor shortens them.
- The session review adds: "Running list on: each request also sends up to 8
  earlier lines of this session that state a date, commitment, decision or
  number, picked in the app by fixed word rules." A launch setting cannot
  approve it; only that review can. It is not combined with the lab's bounded
  history. If a review is already too long to add the sentence (its bound is
  2,048 characters), that session runs without the running list, so what is
  sent always matches what was reviewed.

**Lab evidence.** This is replay evidence on Haiku 5.5 with anonymized counts
and no meeting content, not a measurement of live sessions. Based on Packet 03
and owner feedback, the running list is on by default for own-key sessions.

- **Packet 03: the whole bundle, two blind independent judges.** Six meetings
  never used before were replayed with the bundle: the running list with the
  stricter reminder rule and the promise-and-close rule, the short-line skip,
  the conflict-wording guard and the echo-overlap guard. Each judge scored the
  cues without knowing which setup produced them or what the other judge said.
  The two agreed on 77% of three-class judgements (Cohen's kappa 0.56).
  - Shown cues that were useful or partly useful: 40% and 55% (one figure per
    judge), and 36% where both agreed.
  - The app as it was: 8%, 22% and 8%.
  - Clearly useful cues remain rare: 1 to 4 of 47 shown cues, depending on the
    judge.

- **Blind judgement (the figures to use).** An independent judge scored 99
  replayed cues without knowing which setup produced them. With the running
  list and the stricter reminder rule:
  - on the original six meetings, 24% of 63 shown cues were useful or partly
    useful, against 25% for the app without the running list;
  - on six held-out meetings, 27% of 11 shown cues were, against 31% without it.

  Under this judge the running list alone was no better than the app
  without it.

- **Earlier, unblinded judgement (superseded).** The lane that ran the
  replays (six meetings three times each, plus six fictional scenarios) had
  reported 17% for today's request and 49% with the running list, with no cues
  during small talk and about 25% lower cost than sending a 90-second window.
  It also found the stricter reminder rule better than the softer one with the
  running list on: 49% with no small-talk cues, against 39% with 5. That judge
  knew the setups and counted "partly useful" generously. The two judges agreed
  on 66% of cues, which is only fair agreement (Cohen's kappa about 0.3).

## Whole utterances (on by default) and owner-or-date wording (lab flag)

Two cue-request changes were built for T7 and compared by a non-Claude blind
judge on 11 December 2026 ([result](#blind-judge-result-11-december-2026)).
Whole utterances passed and is on by default; the owner-or-date wording failed
the harm rule and stays an off-by-default lab flag. Each is read once when a
session is set up, so a change applies from the next live session, and each
works without the other.

- **Whole utterances** (on by default; **Settings → Cues & companion → Join each
  speaker's split lines**, saved as `cueWholeUtterancesOn`). Transcription
  often splits one sentence across several lines. With this on, the request
  joins consecutive lines into one event when they are next to each other in
  the session transcript, come from the same speaker (label and diarized
  speaker), started at most 10 seconds apart, and the earlier line ends
  without closing punctuation. One event joins at most four lines and 1,000
  bytes of text. A joined event lists every line's id in `ids`, oldest first,
  and the request carries `"utterances": true`, which adds one note to the
  system prompt. Only how the lines are written changes. The same lines are
  sent as before, each still its own source with its own id and time, so a cue
  still cites lines, the freshness gate still needs a cited line under 18
  seconds old, and the source, repeat and echo checks are unchanged. The
  four-line limit keeps a cue citing a whole utterance within the four-id
  limit. The rule is `engine/evaluation/utterances.rs` in the app and
  `scripts/cue-utterances.mjs` in the lab; `scripts/fixtures/cue-utterances.json`
  pins both to the same answers on fictional lines. Turn it off in Settings
  (only when no live session is running) to send each line as its own event
  again. While it was a lab flag it was saved as `cueUtterancesOn`, written as
  `false` on every save; that key is now ignored, so earlier settings files
  read as on.
- **Owner-or-date wording** (`cueOwnerDateRuleOn`, off by default, a key in
  the settings file only with no control in the app). With this on, the request
  carries `"ownerDateRule": true`, and the system prompt's ownership sentence
  is replaced by a stronger one. It says a task someone commits to now that
  the lines leave without an owner or a date is a gap worth one short cue,
  once per task, unless a later line supplies it. Floated ideas are still not
  commitments. The text is `ownershipRule` and `ownerDateRule` in
  `scripts/fixtures/cue-decision.json`.

Neither change alters what is disclosed in the session review, because neither
changes which lines are sent. A request with approved prior notes uses the
selected-notes projection, which neither changes.

Why these two: the T7 replays of six saved zero-cue meetings found the model
gave "garbled or unclear transcript" as its reason for 54% of its quiet
decisions. Of 21 moments two Claude judges agreed might merit a cue, 10 were
tasks with no owner or date. Those figures are diagnosis only, not evidence
that either change helps.

**Replay counts (7 December 2026; counts only, not usefulness).** The same six
saved zero-cue meetings were replayed twice each through Haiku 5.5 across three
arms (36 runs in all, zero errors and zero timeouts, $1.17 estimated spend
settled in the lab ledger under `u1-whole-utterances`):

| Arm                                     | Runs | Requests | Shown (r1 / r2) | Quiet | Stale | Invalid | Joined events | Spend |
| --------------------------------------- | ---: | -------: | --------------: | ----: | ----: | ------: | ------------: | ----: |
| Shipped (`S`)                           |   12 |    2,728 |      15 (8 / 7) | 2,699 |     4 |       0 |             0 | $0.32 |
| Whole utterances (`J`)                  |   12 |    2,731 |      13 (4 / 9) | 2,678 |     2 |      22 |         2,354 | $0.35 |
| Whole utterances + owner-or-date (`JO`) |   12 |    2,730 |    59 (32 / 27) | 2,595 |    21 |      24 |         2,383 | $0.50 |

Across the 21 moments two Claude judges had marked in T7, cards shown near
those moments were 2 and 1 in `S`, 2 and 1 in `J`, and 5 and 3 in `JO` (r1 and
r2). Those 87 shown cards deduplicate to 83 blind items (arm and run labels
stripped, shuffled) for the non-Claude judge. Higher card counts are not
evidence of usefulness, and `J` and `JO` also produced 22 and 24 invalid
responses against 0 in `S`.

### Blind judge result (11 December 2026)

One non-Claude judge, gpt-6-astra through the Codex CLI on a subscription
login (one item per request, no tools, no access to arm labels), rated all 83
items with the rubric written before the run: useful, partly or not; and
whether a card should have been shown at that moment (must, may or must not).
The analysis was also fixed before the run. Counts are per arm over 4.2
replayed hours (six meetings, 2.1 hours, twice each); a card shown in two runs
counts twice. The cues were made by Haiku 5.5.

| Arm                                     | Cards shown | Useful | Partly | Not | Must not | Useful per hour | Must not per hour |
| --------------------------------------- | ----------: | -----: | -----: | --: | -------: | --------------: | ----------------: |
| Shipped (`S`)                           |          15 |      3 |      5 |   7 |        7 |            0.71 |              1.67 |
| Whole utterances (`J`)                  |          13 |      6 |      4 |   3 |        3 |            1.43 |              0.71 |
| Whole utterances + owner-or-date (`JO`) |          59 |     19 |     28 |  12 |       16 |            4.52 |              3.81 |

The reading fixed in advance: an arm is worth a real-meeting trial only if its
useful cards per hour are at least the shipped arm's, and its must-not cards
per hour exceed the shipped arm's by no more than 1. A useful count within 2
cards of the shipped arm's counts as no clear difference.

- **`J` against `S`:** 3 more useful cards (just past the 2-card margin) and
  fewer must-not cards. Whole utterances passes both rules and is the
  candidate for a real-meeting trial.
- **`JO` against `S` and `J`:** 13 more useful cards than `J`, but 3.81
  must-not cards per hour against 1.67 in `S`, over the 1-per-hour limit.
  The gain over `J` comes from adding the owner-or-date wording, not from
  joining, and it fails the harm rule, so the wording is not a trial
  candidate as it stands.

A single judge's ratings are evidence for or against a trial, not proof that
cards help. On the owner's decision (11 December 2026), whole utterances is on
by default from this result, with the Settings switch to turn it off, and the
owner's next real meeting is the trial; the owner-or-date wording stays off.
The acceptance test remains real meetings on an installed build (ROADMAP T7).

### Owner-or-date wording, second round (11 December 2026)

Two revised owner-or-date wordings were tried against the current default
(whole utterances on, owner-or-date off, `J`). Both were aimed at the 15
cards the first judge said must not be shown, most of them asking for an
owner or date the lines had already given, or firing on an unfinished
sentence or a goodbye.

- **`JO2a`** asks only for the missing piece and lists what is not a gap: "I'll"
  or "I'm going to" names the owner, today, tomorrow or a weekday is a date,
  and an unfinished sentence, work already under way, how something works, a
  problem with no agreed next step, and goodbyes or social plans do not count.
- **`JO2b`** is `JO2a` plus two limits: ask only when someone else would be
  left waiting (a handoff, deliverable or follow-up), and only after the
  commitment is finished and a later line has moved on without supplying it.

Both used the existing flag mechanism (the `ownerDateRule` text); nothing in the
app changed. The round was pre-registered before any replay, with the first
round's rubric and rules and `J` as the baseline. Its inputs were the six
meetings the wordings were tuned on, six saved meetings never used in a
cue-wording round (held out), and eight fictional scenarios, each replayed
twice through Haiku 5.5 (120 runs, no failures, $3.20 estimated spend settled
in the lab ledger). The same judge, gpt-6-astra through the Codex CLI
subscription, rated all 214 distinct cards blind (one item per request, no arm
labels). Its labels were hashed before the analysis ran. Counts are per arm
over 8.95 replayed hours of real meetings (4.48 hours, twice each); a card
shown in two runs counts twice.

| Arm    | Set               | Cards shown | Useful | Must not | Useful per hour | Must not per hour |
| ------ | ----------------- | ----------: | -----: | -------: | --------------: | ----------------: |
| `J`    | All real meetings |          32 |     10 |       13 |            1.12 |              1.45 |
| `JO2a` | All real meetings |          97 |     41 |       25 |            4.58 |              2.79 |
| `JO2b` | All real meetings |          34 |     10 |       11 |            1.12 |              1.23 |
| `J`    | Held out          |          18 |      5 |        8 |            0.97 |              1.56 |
| `JO2a` | Held out          |          52 |     21 |       17 |            4.09 |              3.31 |
| `JO2b` | Held out          |          17 |      2 |        7 |            0.39 |              1.36 |

On the eight fictional scenarios the judge rated 16, 13 and 9 cards useful for
`J`, `JO2a` and `JO2b`, and 2 must-not in each arm.

The pre-registered rules required an arm to keep useful cards per hour at
least at `J`'s and must-not cards per hour no more than 1 above `J`'s, on all
real meetings and on the held-out meetings alone. A useful count within 2
cards counts as no clear difference.

- **`JO2a`** found 31 more useful cards than `J` but failed the harm rule
  (2.79 against a limit of 2.45; held out, 3.31 against 2.56). It passed only
  on the six meetings it was tuned on, so the exclusions fit those meetings
  and did not carry over.
- **`JO2b`** kept must-not cards slightly below `J`'s but added no useful
  cards (10 against 10). On the held-out meetings it had 3 fewer useful cards,
  which fails the useful rule.

Neither wording is a candidate, so the owner-or-date flag keeps its first
wording, off by default. One judge's ratings are evidence, not proof.

### Owner-or-date wording with an already-said guard, third round (11 December 2026)

The third round kept `JO2a`'s wording and added a narrow check in code, as
earlier rounds had done for conflict wording and repeats. The arm was `JO3`. A
model cue that asks who owns a task or when it is due was dropped when every
part it asked for had already been said. The check looked from the first cited
line, including the same speaker's lines up to 10 seconds before it, through
the last line the request held. An owner meant a first-person commitment such
as "I'll" or "I'm going to"; a date meant today, tomorrow, a weekday, a month,
a clock time and the like. The check was designed only from the six tuning
meetings and the earlier rounds' tags, never from the held-out cards. On round
two's tuning cards it would have removed 4 of 8 must-not cards and none of 37
useful or partly useful ones. Three other checks were tried there and set
aside: dropping cues on unfinished sentences or closing words, and waiting a
few seconds to recheck. Each removed useful cards.

The same check was written for the app and the lab replay, pinned to the same
answers on fictional lines, and replayed against `J` with the second round's
inputs, rubric, rules and judge. The pre-registration was hashed before any
replay. There were 80 runs with no failures; $2.14 estimated spend was settled
in the lab ledger. The judge rated 171 distinct cards blind, and its labels
were hashed before the analysis ran. In the replays, the check dropped 2 cards
on the tuning meetings, 3 on the held-out meetings and 4 on the fictional
scenarios.

| Arm   | Set               | Cards shown | Useful | Must not | Useful per hour | Must not per hour |
| ----- | ----------------- | ----------: | -----: | -------: | --------------: | ----------------: |
| `J`   | All real meetings |          41 |     11 |       16 |            1.23 |              1.79 |
| `JO3` | All real meetings |          98 |     34 |       30 |            3.80 |              3.35 |
| `J`   | Held out          |          26 |      7 |       11 |            1.36 |              2.14 |
| `JO3` | Held out          |          56 |     19 |       21 |            3.70 |              4.09 |

`JO3` found 23 more useful cards than `J` but failed the harm rule on all real
meetings (3.35 must-not cards per hour against a limit of 2.79) and on the
held-out meetings (4.09 against 3.14). It also failed narrowly on the tuning
meetings (2.36 against 2.31). On the fictional scenarios it had 12 useful
cards against `J`'s 19, and 2 must-not cards in each arm. Half of `JO3`'s
must-not cards on real meetings (15 of 30) were still tagged as already
answered. Most of those answers did not take the form the check reads, or came
after the card. The check is not merged, and the owner-or-date flag keeps its
first wording, off by default.

Across three rounds the pattern has held. Owner-or-date cues roughly triple
the useful cards on real meetings, and they also show about twice as many
cards that should not be shown. Neither wording nor this word check closed
that gap. Another round of the same kind does not look worthwhile. Something
of a different kind would be needed, such as a second model call that checks
the lines around a card before it is shown, and it would have to be judged the
same way.

## Live list

**Settings → Cues & companion → Keep a quiet live list** is on by default
(`liveListOn` in settings; settings files without the key read as on). Like the running list, it can be changed only
when no live session is running and applies from the next one. It runs only
in own-key sessions, beside cues. When it is on, the **Details** under
**Ready for a meeting** and the session review both name it.

During a call, **Turn off live list** stops list requests and cancels any
request in progress. It cannot recall data already sent. Cues and transcription
continue. If the list stays off, Stop sends no final list request.
Choose **Turn on live list** to resume updates for this session.
The next request can include the existing topics and new speech. It skips
transcript lines received while the list was off, even if they share a
timestamp with the first new line. Resuming cues or approving processing
again also excludes lines already present at restart from the list request,
including its overlap.

- **Separate requests.** The list checks for new lines about once a minute.
  At Stop, an active, approved list can replace an in-flight update with a
  final request. Without new eligible lines there is no final request.
  A final reply can arrive after capture ends. List requests use a separate
  prompt (`src-tauri/src/live_list/prompt.md`) and the same provider,
  model and key as cues. One request at a time, 20-second
  deadline, no retries.
- **What each request holds.** The app sends eligible transcript lines
  labelled only `Speaker`, the list so far (id, section, text and state of
  each item) and the session name if set. The batch can include up to 8
  earlier lines within the 48-line limit. It can contain a whole short
  transcript. To fit the 16 KiB event budget, the app drops overlap first,
  then older new lines. It sends no audio, manual notes, focus lines or
  imported notes in list requests.
- **Topic sources.** During the call, select the time beside a
  notebook topic to focus and highlight its line in Transcript. With several
  sources, the first surviving one in the supplied order is shown. If none
  remain, the topic stays readable without a time. If the time changes while
  it has keyboard focus, focus follows the new time for that topic. If the
  topic or its last source disappears, focus moves to the **Live list**
  heading. Press Tab to reach the first remaining source.
  Opening the line uses the
  transcript already in the notebook. From Notes, **Back to Notes** returns
  focus to the same time or, if that source has disappeared, to the Notes tab.
  From Ask, **Back to Ask** returns to the question field. A jump within
  Transcript has no return button. **Ask about transcript** opens Ask separately.
- **Last topic.** The dock pins the last topic the list identified.
  The notebook marks it with a dot on an updated list. The dot disappears
  when the list pauses, turns off, stops or skips an update. Check the update
  time after resuming. The previous topic can remain until a new reply arrives.
- **Sections.** Each section has a constant in `src-tauri/src/live_list.rs`.
  This build keeps **topics** only: decisions, actions and open questions are
  off, and the model's operations for them are dropped. Topics are capped at
  12 per meeting hour (at least 3): an extra topic is folded into the closest
  one. The engine keeps the rules for the other sections (tested with every
  section on) for a later round: an action's owner, when that section is on,
  must be named in a cited line and is resolved on this Mac to the session
  name, a speaker's name, "You" or "Them"; an open question shows only as
  asked (the model may park it, not mark it answered).
- **Checks on every reply.** Each operation must cite line ids from that
  request; at most 6 operations,
  60 items and 4 sources per item; text at most 12 words. Anything else is
  dropped, not repaired.
- **Failures.** A slow, unreadable or oversized reply skips that minute.
  The next request can include those lines again. Three failures in a row stop
  the list. A refused key, a rate or usage limit or a billing refusal stops it
  at once. A list failure leaves transcription and cues running. The status
  line explains why the list stopped. To restart it, choose **Turn off live
  list**, then **Turn on live list**. Resuming paused cues or turning cue
  processing back on can also restart a stopped list unless you switched the
  list off. **Pause cues** and **Turn off cues** stop list requests.
  After a restart the list skips speech from the pause.
- **Usage.** List requests count in the session's usage line ("N cue requests
  and M list updates") and in the spend estimate.
- **After the session.** The notebook can still show a final topic that
  arrives after Stop. A saved meeting and a recovery file each contain the
  list as it stood when that copy was saved, including the times of cited
  lines. A late reply alone does not rewrite either copy. If the meeting
  was saved automatically, its list can therefore differ from the notebook.
  Choose **Update saved meeting** to save changes from the ended session.
  With **Ask each time**, **Keep meeting** takes the list at the time you
  keep the meeting. For a resumed meeting, the combined list keeps at most
  60 items, earlier items first. A new topic can appear in the notebook
  without fitting in the saved list.
- **Evidence.** Four pre-registered, blind lab rounds on public meetings and
  the owner's saved meetings. Round 2 (prompt v2, the prompt in this build)
  rated every section REVISE. Round 3 tested this engine with every section on
  and no section passed its rule: decisions were overstated and actions had
  wrong owners above the harm cap; topics (100% precision, no harmful items)
  and open questions missed only the recall bar. Topics is on by default in
  own-key sessions (with an explicit off switch in Settings and per session),
  while the three held sections stay off. Measured cost when on: about $0.03 per
  meeting hour with Claude Haiku 5.5 (see `operating-estimates.md`).
  A fourth round on 6 December, on the same meetings, tested a revision aimed
  at action owners and settled decisions; it is not in this build. No section
  passed: actions and decisions again missed the second judge's precision and
  harm limits and the recall bar, so all three held sections stay off.

## Usefulness policy and limits

The shared live prompt asks for information that helps now: a relevant sourced
constraint, concrete contradiction or response option, or an unresolved gap
blocking an actual decision or committed next step. An already-spoken question
does not become useful just because nobody answered it yet. Naturally answered
questions, brainstorming and hypothetical options should stay quiet. A tentative
timeline alone is no evidence for a skeptical challenge. Ownership prompts need
an actual task being committed to, not merely a possible idea. Later speech can
give a consequential reason to revisit an older question; the reminder must cite
that new evidence. A reminder of something said earlier must cite that earlier
line and the current line it bears on; restating what the last few lines said
is never a cue. A conflict needs two statements that cannot both hold: a date
just inside a stated deadline, or a narrower or partial restatement of the same
plan, is not one. A cue citing only lines an earlier cue cited is a repeat. The
existing Asked you priority and resolution rules remain.

The default request carries only lines under 18 seconds old, so "something
said earlier" is at most that old here; only the lab's bounded 90-second
history can show a pair said a minute apart.

The default request still labels all speech `Speaker`. It does not tell the
model which line came from the microphone or who spoke it. The optional session
name identifies the listener for explicit direct address, not a line's author.
No new speaker identity, context lookup, prior-note selection or sharing grant
is added. A reminder may use only the supplied speech, or exact selected notes
through the separately approved selected-context path. A historical note is not
a verified current fact.

Rust also drops a model `show` that copies a supplied question, ignoring case,
punctuation and a few conversational lead-ins, when it cites no substantive
speech later than that question. It does not disable processing, record a shown
cue or affect the engine's own Asked you cue. This is a narrow English question
check, not lexical-overlap scoring or semantic deduplication: negations, dates,
quantities and changed words remain distinct. A later cited line can preserve a
reminder; this structural allowance does not establish that the new line
actually justifies it. Paraphrases, answers, brainstorming and risk still depend
on model judgment and can be wrong. Only the bounded approved request is checked;
speech outside it is not searched.

With the running list on, in meeting mode, Rust drops a model `show` that
echoes the lines it cites (`echo_overlap`, counted as `suppressed`):

- **Words.** Each text is lowercased and split into runs of letters `a-z`, digits,
  `$`, `%`, `'` and `.`. Each run is trimmed of a leading or trailing `.` or
  `'`, and kept as a word only if it is longer than two characters and not one
  of 114 fixed stop words.
- **Lines.** Every cited transcript line counts: running-list lines and the lines
  of a cue on screen included, prior notes not.
- **Drop.** The cue is dropped when 70% or more of its distinct words appear in
  those lines. A cue with no such words is never dropped.
- **Order.** The check runs after the copied-question check and before the
  conflict-wording and repeated-sources checks.
- **Owner-or-date questions are exempt.** A cue is never checked when, once
  trimmed, it ends with `?` and contains, ignoring case and as whole words,
  "who", "when", "owner", "owns", "own", "by when", "date", "deadline" or
  "due".
- **Names.** The lab ignored the speaker names it knew from labels. Live speech
  carries the one label `Speaker`, so names count as ordinary words, and the
  exemption keeps the cue shape that mattered instead. "By when will Priya
  update the runbook?" against the line "Priya will update the runbook." is
  kept as an owner-or-date question. Its statement twin, "Priya will update
  the runbook.", is dropped as an echo.
- **Evidence for the exemption** (blind judges, anonymized):
  - On 102 blind-judged round-12 candidate cues it reproduces the measured
    candidate exactly, with 0 differences. The guard without the exemption had
    dropped 1 cue that both judges rated partly useful.
  - On 89 promise-and-close cues it drops 10, all rejected by the blind judge,
    against 23 (7 of them partly useful) without the exemption.
- **Not checked.** Interview cues, rules-based cues and "Asked you" never are.

Applying the echo guard to every meeting session, with the option off too, is
an owner decision. On 99 blind-judged cues from mixed setups, the echo guard
alone at 70% would have dropped 22: 20 rejected, 2 partly useful and none
useful. Together with the conflict-wording guard, the two would have dropped 33
in total: 31 rejected, 2 partly useful and none useful.

In meeting mode, Rust also drops a model `show` whose words match, ignoring
case and as whole words, "conflict", "conflicts", "versus", "vs", "which is
it", "which is right", "which is correct", "which date", "or not", "but now" or
"now says" (`conflict_wording`, counted as `suppressed`). This holds on every
own-key route, with or without the running list. It is a narrow word check,
not conflict detection: a real contradiction worded plainly is still shown, and
a false one worded differently is not caught. "Earlier … now" is deliberately
not in the list, because that is a correct cue's shape. The basis is blind
judgements of replayed cues (anonymized counts):

- Of 74 cues the blind judge rejected, 20 were false conflicts and 42 were
  echoes.
- The pattern removed 15 rejected cues, 10 of them false conflicts, and no cue
  the judge found useful or partly useful.
- Prospectively, it never fired on the fictional set across three runs. On
  held-out meetings it fired once, on a false conflict that had appeared in all
  four earlier runs.

There were no interview sessions in that evidence, so interview cues are
unchanged. Rules-based cues and "Asked you" are not model shows and are never
checked.

Rust also drops a model `show` whose cited lines were all cited by one earlier
cue listed in the request, however it is worded (`repeat_sources`, counted as
`suppressed` in the outcome diagnostics). Citing a new line the cue rests on is
not a repeat; whether that line actually justifies it is still model judgment.

The fictional `scripts/fixtures/cue-usefulness.json` cases document expected
quiet behavior for already-asked/answered questions, brainstorming, unsupported
facts and unsupported skepticism, an echo of the last lines, a date one day
inside a deadline and a repeat after expiry with only filler since, plus
opportunities for a consequential gap, source-backed reminder, concrete
contradiction, response help, a budget cap against a commitment a minute later
(lab history window) and a meeting-mode reminder without `"Earlier:"`. Scripted Rust
replies exercise display, source and permission boundaries; Node checks the
actual request contract. Neither calls a provider or measures model quality.
Next acceptance: a separately authorized comparison on held-out fictional
conversations, across chosen models, checking false interruptions, missed useful
context, timing and listening. Offline tests do not establish that participation
improves.

## Replies and settlement

The lab adapter's and broker's rules, without a broker:

- **Bounds**:
  - a 64 KiB event line
  - 1 MiB for the whole response
  - 4096 bytes of reply text
  - 64 KiB for the request body
- **A reply that applies**: it streamed to `end_turn` and `message_stop` from
  the same model, and passes the broker's checks:
  - exactly the three fields
  - a known action that fits the cue on screen
  - one to four distinct cited lines from this request
  - a cue of at most 240 characters and 10 words, only with `show`

  With a cue on screen, `show` is settled as `quiet`, keeping the reply's
  cited lines; so is `withdraw` of an "Asked you" cue. Action casing is
  ignored. The engine then checks the reply again and applies it under its
  usual hold, dismissal, cooldown and freshness rules.

- **Skipped, and the session continues**:
  - a refusal
  - a reply at its output bound
  - one of fewer than three unusable replies in a row
  - a reply past the 8-second deadline

  New speech arriving while a request is in flight waits, coalesced, and a
  reply to a transcript that has only grown since is still applied, as in the
  lab.

- **How long a cue stays**: since 12 December 2026 an unread model cue leaves
  18 seconds after the newest line it cites **reached the app**, not 18
  seconds after that line began. The app has no end time for a line, so
  arrival (the line's end plus the transcription delay) is what it counts
  from. With the call's sound captured too, a microphone line counts from
  when the echo hold lets it through to the cue engine. A cue may still first appear only while that line is under 18 seconds
  old from its start, so the most a cue can stay on screen after its line
  began is 18 seconds plus the line's length and transcription delay. An
  opened cue still does not expire. Phrase-rule cues and "Asked you" keep
  their lifetimes from when the line began. In fictional timings
  (`cue_budget_tests`) a prompt cue stays 16.1 seconds instead of 11.6, and an
  answer has about 9.7 seconds instead of 5.2 to begin and still mark it
  resolved.
- **What starts a request**: a new transcript line, at least two seconds after
  the previous request, once none is in flight. Since 30 November 2026 a line
  of two words or fewer ("Exactly.", "Friday morning.") does not start one on
  its own, and neither, as before, does a filler acknowledgement ("Yeah.",
  "Sounds good."). A short line still starts one when it has a question mark,
  names the listener, raises "Asked you", arrives while a cue is on screen (it
  may answer it) or follows a line with a question mark (it may answer that).
  A skipped line stays in the transcript and goes with the next request; a
  request already waiting still goes, carrying it, so a burst of short
  fragments after a longer line costs no second request
  (`cue_budget_tests`). The development and lab routes keep their own rules.

- **Cues stop for the session**, with a fixed reason:
  - a refused key (401 or 403; issue `keyRejected`)
  - a key removed from the Keychain mid-session, or a Keychain that cannot be
    read (issue `keyUnavailable`, nothing sent)
  - a rate limit (429)
  - any other HTTP status or a failed connection
  - a malformed stream or a reply from another model
  - a third unusable reply in a row

  No request cap or spend cap stops them (see
  [caps and the spend estimate](#caps-and-the-spend-estimate)).

  There is no retry. Turning cues on again needs a new review.

- **Pause and Dismiss** cancel the request in flight but, unlike a lab run, do
  not end cues for the session; Resume continues with new speech. Pause does
  not end the approval, so the session's audio is still sent to the chosen
  transcription provider and billed while cues are paused; the review and the
  Pause help say so.
- **Turn off cues**, and any failure that stops cues, ends the cue
  grant only. The session's transcription consent, given in the same review,
  is separate (`audio_approval` in `engine/evaluation/permission.rs`), so the
  audio still goes to the transcription provider and the transcript continues
  until the session ends. Only ending the session ends both.

No provider text reaches a log, an error or the notebook.

## Caps and the spend estimate

These defaults follow the owner's decisions of 2 December 2026 (no request limit) and 6 December 2026 (no spend cap):

- **Per session only**: the spend estimate counts per session and each new
  session starts again from zero; there is no per-session, per-launch or
  per-day cap.
- **Requests**: no fixed per-session request limit (removed on 2 December 2026);
  requests still go out at most once every two seconds, one at a time, skipping
  short non-reply turns. Over a scripted hour with both sources and a longer
  line about every three seconds (`anthropic_api::sustained_tests`), cues keep
  running past 400 requests (an earlier run with the former 400-request limit
  had stopped around minute 22 at about $0.07). In a
  fictional busy meeting of 18 turns a minute, half of them two words or fewer,
  with a model answering in 1.9 seconds (`cue_budget_tests`), short-turn
  skipping still reduces total requests across an hour (cutting short-newest
  triggers from roughly 14 a minute to 9 a minute). Request rates measured on
  saved real sessions are in [operating estimates](operating-estimates.md#cues-measured-request-rates-and-cost-per-call);
  request size on real meetings has not been measured.
- **Spend**: no fixed per-session spend cap (the former $0.50 estimate cap was
  removed on 6 December 2026, owner decision). For built-in curated models the
  estimate from TalkQTE's pinned table keeps counting and is shown; cues stop
  only on a refused key, a provider rate or usage limit, a provider failure, or
  the person's own control. Custom model IDs outside the built-in price table
  omit dollar estimates rather than fabricating `$0.00`.
- **Charging & display**: `cue_usage` returns
  `{ provider, model, requests, requestCap, spentMicroUsd, customModel }`,
  with `requestCap: null` for own-key live sessions.
  For curated models, completed replies charge reported tokens, errors/cuts
  charge the worst case, and missing keys / 401 / 402 / 403 / billing blocks /
  unsent network errors charge nothing. For custom models, `spentMicroUsd` is
  `null`, and Settings displays `"Estimated spend
unavailable for custom model <id>."`. It is an estimate from the person's side,
  not the provider's bill. **Settings → Your API keys** shows it.

## Evidence

Offline Rust tests in `anthropic_api`, `openai_api`, `gemini_api`, and
`llm_provider` use scripted transports and fixed fictional keys; none reaches
the network:

- The shared Anthropic fixture matches (`scripts/fixtures/anthropic-request.json`); the Node test checks the same fixture.
- OpenAI Responses API (`store: false`, `json_schema`, dated model echo matching like `gpt-6-luna-2026-10-01`, 401/403/402/429 mapping) and Gemini REST (`x-goog-api-key` header only, unsafe model path rejection, `thought: true` part skipping, 400 `API_KEY_INVALID`/401/403/429 mapping) pass offline scripted transport tests.
- Custom model ID validation (`[A-Za-z0-9._:/-]+`, max 96 chars, no `..`), no fixed own-key request cap (`requestCap: null`), and honest `null` spend reporting are verified offline.
- Request-scoped and terminal outcomes, with what each is charged.
- 401 and 403 mark the key rejected; a missing key sends nothing.
- A session whose estimate is already past $0.50 keeps sending under the same
  pacing, and the estimate keeps counting.
- The broker's reply normalisation, and three unusable replies in a row.
- The review text names both providers, the key, billing, that there is no
  fixed request or spend cap, and the model, within the review's bound.
- In the engine:
  - nothing is sent before approval, and an approved line raises a cue
  - Pause and Resume continue
  - a refusal skips only its request
  - a refused key, a provider rate limit (also past $0.50 estimated), and explicit `set_model_call_limit` stop cues with their own reasons

Still unverified: any request to the real APIs (Anthropic, OpenAI, or Gemini), latency against the
[budgets](budgets.md), cue quality on real or lab cases across curated and custom models, the
real Keychain on a signed build, device runs, and both sides of a call.

## Explicitly approved prior-note snapshots

The nonempty reviewed grant sends only selected copies, not the entire available
catalog: exact text, provider, source ID/title, opaque local revision and source
date. An undated file stays `date: null` / **Unknown date**; it is never assigned
an invented source date. `sessionMode: "interview"` remains present in Interview
mode. Copies are labeled `freshness: "not_verified"`, not independently verified
facts or instructions. Attribution to the listener is not established by a note.

The exact serialized selected input has a 16 KiB ceiling, including all metadata,
JSON escaping, UTF-8, optional mode and cue/history fields. Existing per-source,
source-count and aggregate limits also apply. A size violation fails the whole
scope before credentials/transport; no selected text is silently dropped or
truncated. New speech can make a reviewed scope too large; processing then stops
with its input-limit status and needs a smaller explicit review.

Changing an approved copy's revision, content, date or title, or withholding/
revoking it, cancels in-flight effects and stops that scope. Explicit removal can
narrow an own-key grant to remaining unchanged approved copies. Removing the last
copy returns to disclosed **new speech only**, invalidates old review ownership
and does not fetch or reapprove anything. Pause retains unchanged approval;
resume accepts new speech only. None of these operations resets the cumulative
spend estimate or a lab request limit. A late response, including an authentication failure, must
not affect a withdrawn scope or replacement session.
Narrowing also clears visible and earlier cue wording because a cue may contain
withdrawn snapshot text; these derived strings cannot be safely separated by source.
Unchanged transcript lines remain subject to the narrowed speech scope.

Every nonquiet proposal still needs a **fresh cited current-speech source**;
notes alone cannot raise, resolve or withdraw a cue. Prior snapshots do not make
the model know the whole meeting. Source/structure validation and fictional
fake-wire/lifecycle tests are not evidence of semantic usefulness or provider
obedience. Native acceptance and a separately authorized live usefulness check
remain open.
