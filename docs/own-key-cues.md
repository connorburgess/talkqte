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
  stream, curated models `gpt-5-mini` (default), `gpt-4.1-mini`, `gpt-4.1`,
  `gpt-5`, or a custom model ID (without hardcoded `reasoning` parameters so
  non-reasoning and custom models work uniformly).
- **Gemini:** `POST https://generativelanguage.googleapis.com/v1beta/models/{id}:streamGenerateContent?alt=sse`
  with `x-goog-api-key` in the request header only (never in the URL query
  string), `systemInstruction`, `responseMimeType: "application/json"`,
  `responseJsonSchema`, SSE stream ignoring `thought: true` parts, curated models
  `gemini-2.5-flash` (default), `gemini-2.5-flash-lite`, `gemini-2.5-pro`, or a
  custom model ID.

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

`scripts/fixtures/anthropic-request.json` holds four fictional requests, one
of them in Interview mode. The lab's Node test and the app's Rust test both
build them and must match the fixture exactly: model, system text, user
message string, schema, thinking setting and the spend estimate.

The system prompt has two fixed variants, chosen only by the request's
`sessionMode`: Meeting mode (the field absent) never includes the interview
paragraph or its `"Earlier:"` framing; Interview mode adds that paragraph.
Each variant is byte-stable, so the provider caches each separately; the
approved selected-notes projection appends its rule to either.

## Optional running list (off by default)

**Settings → Your API keys → Send a running list of earlier key lines** is off
for everyone, and nothing turns it on or migrates anyone to it. It applies from
the next live session; it cannot change during one.

**Off (today's request):** the transcript part of each request is the fresh
slice, the last six lines under 18 seconds old, plus any lines the cue on screen
cites. With the option off the request bytes and the system prompt are
unchanged; the shared request fixture and engine and prompt tests pin them.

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
  chooses the interview paragraph. Each variant is byte-stable and cached on its
  own: meeting or interview, with or without the running list, each optionally
  with the selected-notes rule, so eight in all, enumerated in a test.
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

**Lab evidence** (Haiku 5.5, six real meetings replayed three times each and
six fictional scenarios; anonymized counts, no meeting content): with today's
request, 17% of shown cues were useful or partly useful. With the running list,
49% were, with no cues during small talk, at about 25% lower cost than sending
a 90-second window. With the running list on, the stricter reminder rule did
better than the softer one: 49% useful or partly useful with no cues in small
talk, against 39% with 5 cues in small talk (six real meetings, three times
each). The stricter rule only hurt on the default route, where there is no
earlier moment to join, which is why the default keeps the softer one. This is
replay evidence on a small set, not a measurement of live sessions; turning the
option on is an owner decision.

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

- **How long a cue stays**: since 30 November 2026 an unread model cue leaves
  18 seconds after the newest line it cites **reached the app**, not 18
  seconds after that line began. The app has no end time for a line, so
  arrival (the line's end plus the transcription delay) is what it counts
  from. A cue may still first appear only while that line is under 18 seconds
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
  - the request cap or the spend estimate cap

  There is no retry. Turning cues on again needs a new review.

- **Pause and Dismiss** cancel the request in flight but, unlike a lab run, do
  not end cues for the session; Resume continues with new speech. Pause does
  not end the approval, so the session's audio is still sent to Deepgram and
  billed while cues are paused; the review and the Pause help say so. Turning
  processing off, or Stop, ends both.

No provider text reaches a log, an error or the notebook.

## Caps and the spend estimate

These defaults are an owner decision that is still open:

- **Per session only**: there is no per-launch or per-day cap; each new
  session starts again from zero.
- **Requests**: at most 400 per session, at least two seconds apart, one at a
  time. In a scripted hour with both sources and a longer line about every
  three seconds (`anthropic_api::sustained_tests`), requests went out about
  every three seconds and the cap ended cues after about 22 minutes, at an
  estimated $0.07 with that test's token counts; the spend estimate was
  nowhere near its cap. In a fictional busy meeting of 18 turns a minute, half
  of them two words or fewer, with a model answering in 1.9 seconds
  (`cue_budget_tests`), the cap ended cues at about 28.7 minutes when every
  turn not on the filler list started a request (14 a minute) and at about
  44.5 minutes with short turns skipped (9 a minute). The lab's replays of
  real meetings reached the cap at about minute 32 to 35 before this change.
  A real meeting's rate and request size have not otherwise been measured.
- **Spend**: for built-in curated models, at most an estimated $0.50 per session
  computed from TalkQTE's pinned table before each request. Custom model IDs
  outside the built-in price table still enforce the 400-request session cap
  and omit dollar estimates rather than fabricating `$0.00` (nor do they enforce
  a dollar cap).
- **Charging & display**: `cue_usage` returns
  `{ provider, model, requests, requestCap, spentMicroUsd, spendCapMicroUsd, customModel }`.
  For curated models, completed replies charge reported tokens, errors/cuts
  charge the worst case, and missing keys / 401 / 402 / 403 / billing blocks /
  unsent network errors charge nothing. For custom models, `spentMicroUsd` and
  `spendCapMicroUsd` are `null`, and Settings displays `"Estimated spend
unavailable for custom model <id>."`. It is an estimate from the person's side,
  not the provider's bill. **Settings → Your API keys** shows it.

## Evidence

Offline Rust tests in `anthropic_api`, `openai_api`, `gemini_api`, and
`llm_provider` use scripted transports and fixed fictional keys; none reaches
the network:

- The shared Anthropic fixture matches (`scripts/fixtures/anthropic-request.json`); the Node test checks the same fixture.
- OpenAI Responses API (`store: false`, `json_schema`, snapshot model echo matching like `gpt-5-mini-2025-08-07`, 401/403/402/429 mapping) and Gemini REST (`x-goog-api-key` header only, unsafe model path rejection, `thought: true` part skipping, 400 `API_KEY_INVALID`/401/403/429 mapping) pass offline scripted transport tests.
- Custom model ID validation (`[A-Za-z0-9._:/-]+`, max 96 chars, no `..`), request-cap enforcement, and honest `null` spend reporting are verified offline.
- Request-scoped and terminal outcomes, with what each is charged.
- 401 and 403 mark the key rejected; a missing key sends nothing.
- The spend cap is checked before sending for curated models.
- The broker's reply normalisation, and three unusable replies in a row.
- The review text names both providers, the key, billing, the caps and the
  model, within the review's bound.
- In the engine:
  - nothing is sent before approval, and an approved line raises a cue
  - Pause and Resume continue
  - a refusal skips only its request
  - a refused key and the request cap stop cues with their own reasons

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
resume accepts new speech only. None of these operations resets cumulative
request/spend limits. A late response, including an authentication failure, must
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
