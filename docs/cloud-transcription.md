# Cloud transcription

TalkQTE transcribes live sessions through **Deepgram** (default) or **ElevenLabs** (`scribe_v2_realtime`).
On-device transcription was removed on 16 November 2026. Both streaming adapters
are compiled into every build and use the person's own API key for the chosen
provider from the Keychain ([provider keys](provider-keys.md)). A debug build with the
development `cloud-transcription` feature (which `lab-evaluator` switches on)
can instead point a launch at a short-lived Deepgram token file, as the lab does.

A live session also needs a [cue connection](own-key-cues.md). Ordinary
builds require the selected Anthropic, OpenAI or Gemini key. Development
builds can use `claude-cli` or the lab evaluator.
Deepgram and ElevenLabs are implemented behind the `StreamingTranscriber`
boundary in `src-tauri/src/transcription/cloud.rs`.

This page describes source behavior and offline checks. These checks do not
establish live provider reliability or timing.

## Selecting it

**The person's own key.** Choose **Deepgram** (default) or **ElevenLabs** under
**Settings → Transcription provider** before a live session; the choice is saved
in `settings.json` (`transcriptionProvider`) and cannot change while a session is
starting, running, or finishing. With the chosen provider's key stored and no
development selection, every live session uses it. The key is read from the
Keychain on the stream's own thread when the stream opens, after approval, and is
sent once in the WebSocket handshake (`Authorization: Token …` for Deepgram,
`xi-api-key: …` for ElevenLabs); replacement streams after a connection failure
read it again. Each stream attempt reads the Keychain once: a missing key, or a
Keychain that refuses, is not asked again while the stream waits, and the stream
stops with `settings` or `key_unavailable`. A session may send at most 480
minutes of audio (`OWN_KEY_MINUTE_CAP`), across its reconnects; the chosen
provider bills the person's account for it. The budget is made once per live
start, after the start gate is taken, and handed to that session's stream and
its replacements only, so another start cannot replace or reuse it. An
application started into a microphone session (both sides of a call) opens its
own stream, but spends that session's budget: the 480 minutes are counted
across both streams, so two streams at once use them twice as fast, as
both providers bill each stream. From ten minutes of meeting left (counting both
streams when both are heard) the notebook says how many minutes remain before
the session ends on the cap; it is read out once, when it first appears. A
session for an application alone has no such notice yet; it has a budget
of its own, being a session of its own. The caps are per session only: there is
no per-launch or per-day cap with the person's key. A 401 or 403 (or ElevenLabs
`auth_error`) marks that provider's key rejected, so Settings says so and the
next start is refused with "{Provider} rejected your API key. Replace it in
Settings to start a live session." Without the chosen provider's key, a start is
refused with "Add your {Provider} API key in Settings to start a live session."
Development token-file launches (`TALKQTE_DEV_STT_BACKEND=deepgram`) always use
Deepgram regardless of the saved setting.

**A development token file.** The developer selects it per launch, before the
app starts, in a debug build with the `cloud-transcription` feature. It wins
over a stored key, and invalid settings are refused rather than falling back
to the key:

| Setting                            | Meaning                                                                                                                                                                                                                                |
| ---------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `TALKQTE_DEV_STT_BACKEND=deepgram` | Use Deepgram for every live session of this launch, microphone and application audio alike. Nothing else is accepted.                                                                                                                  |
| `TALKQTE_DEV_STT_TOKEN_FILE`       | Absolute path of a file holding a short-lived Deepgram access token. The file must be a regular file (not a symlink), mode `0600`, owned by the user running the app, at most 4 KiB, in a directory of mode `0700` owned by that user. |
| `TALKQTE_DEV_STT_MINUTE_CAP`       | Most minutes of audio this launch may send, across all its sessions and both capture sources, from 1 to 60.                                                                                                                            |
| `TALKQTE_DEV_STT_LANGUAGE`         | Optional. Absent or `en` for English, `multi` for Multilingual ([language](#language)). Anything else is refused.                                                                                                                      |

With this selection only the token reaches the app. The Deepgram API key
stays in the owner's own file; the lab launcher uses it to mint a token
(Deepgram's `/v1/auth/grant`, with a lifetime set by the launcher) and writes
that token into the run folder. The token is sent as `Authorization: Bearer
…`. The app never logs a key or token and never passes one on a command line.
The token is read when a stream opens, so it must still be valid then.

With the backend selected, unusable settings refuse the start of a live
session ("The cloud transcription settings are not usable."). There is no
other recognizer to fall back to.

## When audio is sent

**Ordinary sessions.** With both keys configured, **Start live session** or
**Start** on a macOS companion offer approves new speech immediately. The
[offer](call-prompt.md) is on by default. Automatic start is off by default.
If enabled, a qualifying call can start streaming without another prompt.
Pausing or turning off cues stops cue and live list requests. Audio keeps
streaming until the session ends. See [What stops it](#what-stops-it).

**Development Deepgram token and lab review.** Where a separate review is
required, choose **Enable for this session**. A launch setting never opens the
stream: `TALKQTE_DEV_MODEL_CONNECTION=on` fails closed whenever cloud
transcription is selected, whatever the cue backend, and even a grant made by a
launch setting is not accepted for audio. The review lists Deepgram under
**Audio**, beside the cue destination, and its text says what is sent, the
opt-out request and the launch's minute cap. Until approval the session
captures audio and throws it away: it is not queued for later, and nothing is
transcribed. Audio captured before the approval is never sent, even when it
reaches the stream after it; the first audio sent starts at the approval's
time on the session clock. The notebook says "transcribed by Deepgram once cue
processing is enabled", and the companion says "not transcribing yet". From the
approval on, the notebook says "transcribed by Deepgram", also while cues are
paused, turned off or stopped by an error, because the audio is still sent.

With a development selection, the token file's presence and permissions are checked, without reading the
token, when Settings checks readiness and when a session starts, so a bad
setup is refused before anyone is asked to approve. The token itself is read
on the stream's own thread after approval. The file may still be an empty
placeholder then: the lab launcher writes the token only after it has seen
the review, by renaming a new file over the placeholder. The stream looks for
a valid token every 50 ms for up to 10 seconds after approval, keeping the
audio captured since approval in its bounded queue, and stops with `settings`
if none arrives. The queue holds 128 pushes. For the microphone, which pushes
100 ms chunks, that is 12.8 seconds, more than the wait. Behind the queue, `SendQueue`
(`src-tauri/src/transcription/send_queue.rs`) holds up to 30 more seconds of
audio, counted in audio rather than in pushes, and sends it late, in order,
once the socket thread drains again. Only audio beyond that is dropped and
reported, as described under [what stops it](#what-stops-it). Dropped audio
counts toward a stalled connection only once the stream has said it is
connected: before that the thread is still waiting on the token or the
handshake, and a replacement stream would wait the same way.

After approval, each capture source opens one WebSocket stream to the chosen
provider. Deepgram uses a local RMS energy gate on the stream's worker thread
(`src-tauri/src/transcription/vad.rs`): 20 ms frames, a 300 ms pre-roll buffer,
and a 1,400 ms trailing tail. Quiet frames beyond that tail are suppressed.
This reduces audio sent, but an energy threshold is not a speech classifier:
quiet speech can be missed and background noise can keep the gate open.
Actual savings and speech accuracy remain unmeasured. `StreamTimeline` maps
provider timestamps back across suppressed gaps.

Deepgram documents [KeepAlive during silence](https://developers.deepgram.com/docs/audio-keep-alive).
ElevenLabs continues streaming audio, including silence: its
[keepalive guidance](https://elevenlabs.io/docs/eleven-api/guides/how-to/speech-to-text/realtime/transcripts-and-commit-strategies)
requires continued audio and does not establish WebSocket Ping as an audio-free
replacement. Local gating for ElevenLabs remains deferred pending provider validation.

- **Deepgram** (`wss://api.deepgram.com/v1/listen`): sends 16 kHz mono 16-bit
  binary PCM in 100 ms frames while VAD is active/hangover, `KeepAlive`
  messages every 5 s during suppressed silence or gaps, `Finalize` when
  a result has stayed unfinished for 6 seconds, and `CloseStream` at the end.
  Requests `model=nova-3`, the session's language (below), interim results,
  punctuation, speaker labels, endpointing, utterance-end events, and
  voice-activity events.
- **ElevenLabs** (`wss://api.elevenlabs.io/v1/speech-to-text/realtime`): sends
  16 kHz mono 16-bit PCM encoded as RFC 4648 base64 inside JSON
  `input_audio_chunk` frames (`sample_rate: 16000`), asks to `commit` when
  speech runs 6 seconds without a committed transcript, and sends a final empty
  chunk with `commit: true` at Stop or cap before closing cleanly after the
  final transcript or close wait. Requests `model_id=scribe_v2_realtime`,
  `audio_format=pcm_16000`, `commit_strategy=vad`, `include_timestamps=true`,
  and `language_code=en` for English (omitted for automatic language detection
  when Multilingual is selected). Both `committed_transcript` and
  `committed_transcript_with_timestamps` arrive from the server; TalkQTE drops
  un-timestamped `committed_transcript` frames and delivers `Final` lines only
  from `committed_transcript_with_timestamps` so lines are never duplicated.

### Language

Deepgram cannot detect a language on a live stream (`detect_language` is for
recorded audio only, per its
[language detection](https://developers.deepgram.com/docs/language-detection)
page), so the app cannot start in English and switch by itself. **Settings →
Transcription language** applies to the chosen provider:

| Provider & Choice                  | Query                                                                                                                                                                                                                  |
| ---------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Deepgram — English** (default)   | `model=nova-3&language=en&encoding=linear16&sample_rate=16000&channels=1&interim_results=true&punctuate=true&smart_format=true&diarize=true&endpointing=600&utterance_end_ms=1000&vad_events=true&mip_opt_out=true`    |
| **Deepgram — Multilingual**        | `model=nova-3&language=multi&encoding=linear16&sample_rate=16000&channels=1&interim_results=true&punctuate=true&smart_format=true&diarize=true&endpointing=100&utterance_end_ms=1000&vad_events=true&mip_opt_out=true` |
| **ElevenLabs — English** (default) | `model_id=scribe_v2_realtime&audio_format=pcm_16000&commit_strategy=vad&include_timestamps=true&language_code=en`                                                                                                      |
| **ElevenLabs — Multilingual**      | `model_id=scribe_v2_realtime&audio_format=pcm_16000&commit_strategy=vad&include_timestamps=true`                                                                                                                       |

Multilingual is Deepgram's code-switching mode for Nova-3: several languages,
following switches within one stream
([multilingual code-switching](https://developers.deepgram.com/docs/multilingual-code-switching)).
It uses the 100 ms endpointing that page recommends; nothing else differs.
Deepgram bills it at a higher rate than English
([pricing](https://deepgram.com/pricing)); the review says so and states no
price. For ElevenLabs Scribe v2 Realtime, Multilingual omits `language_code` so
the model detects languages automatically.

- The choice applies to dictation and to the next live session. A session's streams and
  reconnects keep the language they started with, and the setting cannot be
  changed while a session is starting, running or finishing ("Change the
  transcription language when no live session is running."), so the review
  and the stream always name the same one.
- The session review names both provider and language: e.g. `"Deepgram (US,
model Nova-3, English)"`, `"Deepgram (US, model Nova-3, Multilingual, which
Deepgram bills at a higher rate than English)"`, `"ElevenLabs (model Scribe v2
Realtime, English)"`, or `"ElevenLabs (model Scribe v2 Realtime, Multilingual,
automatic language detection)"`.
- Unlike earlier prototypes that reset settings at launch, `transcriptionProvider`
  is saved in `settings.json` (English remains the default for language).
- The fixed phrase-rule questions (an owner, a date, a choice, a date said)
  match English words only, so lines in other languages raise none of them.
  The "Asked you" rule needs only the person's name opening a sentence that
  ends in a question mark, so a question put to them by name raises it in any
  language and quotes the line as said; its other English question openers
  do not apply. Model cues work on whatever the model understands.
- A development launch with a token file takes its language from
  `TALKQTE_DEV_STT_LANGUAGE` instead (absent or `en`: English; `multi`:
  Multilingual; anything else refuses the start). A lab plan keeps English
  unless its `transcription.language` is `multi`; the lab's evidence accepts
  the Deepgram queries and checks that the one used matches the plan. Every
  Deepgram request carries `mip_opt_out=true`, asking Deepgram to opt out of its
  Model Improvement Program; ElevenLabs carries no zero-retention or opt-out
  query flag, and retention/opt-out follows ElevenLabs' own
  [terms](https://elevenlabs.io/terms) (and Deepgram's
  [terms](https://deepgram.com/terms) for Deepgram). Both builders refuse any URL
  carrying a credential query parameter, and offline unit tests check the
  queries and headers sent to fake sockets. No request has reached Deepgram or
  ElevenLabs from this code yet: the first live run's evidence must record the
  URL parameters actually sent, without the token or key. Credentials are sent
  only in HTTP headers (`Authorization` or `xi-api-key`). Notes, names, focus
  lines, meeting titles and the transcript are never sent to either provider.

Only final results become transcript lines. Interim results (Deepgram's
`is_final: false` results, ElevenLabs' `partial_transcript`) never do: they
become the source's forming line, the turn so far (for Deepgram, the turn's
settled pieces followed by the latest interim), which the engine holds in
memory for the companion's transcript peek alone and shows there, marked as
still forming, only while the peek is open in a running session. A final line
from that source replaces it in place; a forming line not updated for 10
seconds is not shown. With both the microphone and call audio, the
microphone's forming line is never shown, since until its final line and the
call's arrive it cannot be told from the call heard through the speakers.
Forming text is never in the transcript, a saved meeting, an export, a cue
request, the running list or notes.

**One line per turn (Deepgram).** Deepgram marks a result final (`is_final`)
each time it settles a stretch of audio, which on continuous speech is every
few words; earlier builds made each one a line, so one person's sentence came
out as a column of fragments. The socket thread now keeps a turn's final
results together (`src-tauri/src/transcription/turns.rs`) and gives them out
as one line when the turn ends: `speech_final` (endpointing heard a 600 ms
pause; 100 ms for Multilingual), an `UtteranceEnd` message (a 1,000 ms gap
between words), the reply to a `Finalize` (`from_finalize`), the stream
closing or failing, or, if none of these has come, 2 seconds after the
6-second `Finalize`. So a line still reaches the engine within about 8 to 9
seconds of its first word, as before, and nothing already final is held back
when a stream fails. The request sent to Deepgram is unchanged.

Diarization labels each word. A turn is split between speakers only where
the new label has at least 4 words and the sentence before it has ended; a
shorter run, or one inside an unfinished sentence, keeps the label it
interrupts, and a turn starting within 10 seconds of the previous line keeps
that line's label the same way. A line that opens on a short run with no
earlier label is labelled by most of its words. With several people on one
conference-room microphone, diarization works on one mixed channel: voices
that sound alike, or speak over each other, can still share a label or swap
labels between turns. These rules stop one or two words flipping a line's
label; they cannot separate voices the provider does not.

ElevenLabs commits whole utterances on its own voice-activity detection and
returns no speaker labels, so it is unchanged.
Any provider speaker label is untrusted: the cue model still receives the
fixed label "Speaker", while remote (`Them`) lines in a two-source or
application session surface distinct diarized speaker IDs as `Speaker 1`,
`Speaker 2`, etc. (falling back to `Them` when no speaker ID is present)
and allow inline renaming on the device. After a reconnect, new remote lines
use `Them` without a speaker ID for the rest of the session, preventing a
replacement connection from inheriting earlier custom names.

**What the review says.** The review's audio sentence names the chosen provider
and model plus the session's capture sources, fixed when the session starts:
"the live audio from your microphone"; "the live audio of _App_ (audio from all
of its windows may be included), not your microphone"; or, for both, "the live
audio from your microphone and, as a second stream, from _App_ (audio from all
of its windows may be included)", with the cap "counted across both streams".
With macOS or Windows call audio the sentence names "macOS system audio (all
apps except TalkQTE)" or "Windows system audio (all apps except TalkQTE)" in
place of _App_. When the microphone never started and the session runs on call
audio alone (PR #733), an unapproved review is replaced by one that names only
"… system audio (all apps except TalkQTE), not your microphone", and the
earlier review can no longer be approved; an approval already given stays,
because it covered more than is now captured. Since PR #735 the same words
(`SessionSources::heard` in `engine/sources.rs`) also reach the line before
**Start live session** and a **Transcription** line under **Approved sources
for this session**, because with the person's own keys cues are approved at
Start and the review itself is not shown. One
approval covers both streams; only ending the session ends both. An
application can join only a session started with it, and only that exact
reviewed selection (its listing identity and bundle identifier, never a
name), once: after it ends, the session takes no other application. An
approval therefore never covers a source it did not name. With the person's
key a joining application must spend the session's budget; without it the
application is refused rather than given a fresh cap.

**Line times.** Lines are timed by when their audio was captured. The
microphone counts captured samples from the moment capture began, which the
session runner now takes from the capture start itself rather than from when
it attached: a runner held up behind the session lock or a dialog used to date
every microphone line late by that wait, for the whole session, while
application audio, anchored to the wall clock, stayed on time. Application
audio anchors the end of all audio its tap has accounted for, dropped audio
included, to the wall clock, so audio kept through a stall is not dated late
by the stretch dropped after it.

**Both sides of a call.** In a session with both sources, microphone lines are
labelled **You**. Remote lines from the application or system audio are
labelled **Speaker 1**, **Speaker 2**, etc. when Deepgram returns diarized
speaker IDs (and **Them** when no speaker ID is present), and can be renamed
inline in the transcript. These labels stay on the Mac for the live cue
model, which still receives the fixed label "Speaker". A saved meeting writes
the source and speaker labels, with any custom names the person assigned.
When the microphone also hears the application through the speakers, the same
words arrive twice. On macOS and Windows, a session with both sources can
first remove that copy from the microphone's audio, on the computer, before it
is sent or recorded (`echo_cancel.rs`; on Windows since PR #716, not yet run on
a device). **It is off by default** and runs only with
`TALKQTE_ECHO_CANCEL=on` (`TALKQTE_ECHO_CANCEL=off`, or no value, leaves it
off): Replayed through Deepgram on 7 December 2026 (six saved meetings, 89 minutes; aggregates only), the canceller cut You lines copying Them by a third (396 to 261, strict test) but left garbled residue, and copies the text echo guard does not flag rose from 42 to 137, because Deepgram turns the quieter residue into looser copies
the guard is tuned never to flag. Arming the guard's looser rule from the start
did not help (135). With it off the microphone's audio is sent and recorded as
captured, and the text guard below handles the copies. It stays off until
residual suppression lands. When on: the call's own audio is the reference, its delay in the
microphone is measured from call speech and checked again every minute, and an
80 ms adaptive filter subtracts the copy. On saved meetings it removed about
10 dB of the copy (median, seconds where only the call was heard), so some of
it still reaches the transcriber, and the text guard below stays.
**Residual suppression** (`echo_cancel/suppress.rs`, off by default, only
with both `TALKQTE_ECHO_CANCEL=on` and `TALKQTE_ECHO_SUPPRESS=on`) then turns
down, band by band in 32 ms frames, what the filter's echo estimate says is
still echo: per band it learns how much of the estimate is left behind while
the call plays (quickly downwards, slowly upwards, so speech over the call
barely moves it), and each band keeps only the share of its power that is not
expected echo, down to -40 dB. It adds 16 ms of delay. On the same six saved
meetings (first 10 minutes each, aggregates only) it removed a median 11.9 dB
more than the filter alone in seconds where only the call was heard, and
changed the microphone by 0.0 dB (pooled) where only the person spoke; when
the person's own speech was added over call-only seconds, it lost a median
1.9 dB more of that speech than the filter alone. Replayed through Deepgram (89 minutes), copies the guard
did not flag fell to 7 (42 with no cancellation, 137 with the filter alone)
and no real line was wrongly flagged (8 with no cancellation); 12 of 198
near-end lines were missing, against 3 with the filter alone, 11 of them while
the call was speaking (Deepgram's own run-to-run variation is about 8 lines).
A double-talk-aware version (11 December 2026: a residual from the spread
of the echo ratio, a band-energy or a coherence double-talk detector) was
tried offline and not adopted: every setting traded the person's lines lost
for echo copies left, and none met the bar set before replaying it. Where the
person speaks over the call and the suppressor cuts most, their speech is no
louder than the echo the filter leaves, so suppression alone cannot keep it.
Neither is checked in a live call. The
microphone passes through unchanged while no call audio plays, before a delay
is found, when no copy is found (headphones), and in any 16 ms block that
cancelling would make louder; its audio may wait up to 300 ms for the call's,
and goes out as soon as the call's audio covering it arrives: the call side
drains early (at most every 20 ms) while the microphone waits, instead of on
its own 250 ms pace. When the call is silent the tap may deliver nothing at
all; a call-side drain that finds its device has delivered nothing for 50 ms
releases the microphone audio held before it at once, cancelled against
silence as at the end of the 300 ms wait. The guard runs live, on each microphone line as it
arrives and again on recent microphone lines when an application line
arrives (`engine/sources.rs`). A microphone line is treated as a likely echo
when it is a close copy of one application line timed within 4 seconds (at
least six words, shorter line at least 70% of the longer, and longest common
word run at least 85% of the longer line), when it is a 1-2 word exact
normalized match or a short-phrase character-bigram match within 1.5 seconds,
or, for a line of 4 to 80 words, when it is a contiguous copy of a stretch of
the application lines from 12 seconds before to 6 seconds after it, run
together (a copy can be cut to start several seconds before the application
line that holds its end). The two streams cut the same speech into lines at different places,
so a copy rarely matches one application line. That pooled match must start
at the line's first word (or its second, in a line of eight words or more,
which counts as one difference), sit close in time (1.5 seconds for a line
under six words, 4 seconds otherwise, estimating each word at 350 ms into its
line), and differ by no more than one word in eight (one in five from ten
words, since the copy through the speakers is recognized less well); words count as equal
when equal or, at four letters or more, one letter apart. A line of five to
seven words may still differ by one word substituted in place, if it is not
the first word and neither word is a number or a negation: a reply such as
"The fictional budget is 4,800" after "The fictional budget is 4,500", or
"We can't ship the fictional release" after "We can ship the fictional
release", stays the person's. An exact copy of eight words or more may sit up
to 8 seconds before its estimated time (a copy cut to start early; a person repeating words can only be timed after them). Replies such as "I don't know", "yes I
agree" or "Yes, the budget is 4,500." are kept. Text alone cannot tell an echo from the person repeating the exact
words at the same moment; such a line is marked, not deleted, and **It was
me** keeps it. Once three microphone lines have been marked within five
minutes of a new line, the call is evidently playing through speakers, and a
looser copy counts too: a line of 3 to 80 words is a likely echo when at
least 85% of its words appear, in order, among the pooled application words
close together; the first of them is within 2 seconds of the line; the line
starts no later than 600 ms after the last of them (a copy overlaps what it
copies, while a person can only repeat words after hearing them); and no
word left over is a number or a negation. This catches copies the speakers'
path garbled or split across application lines. With headphones the strict
rules mark nothing, so it never arms; keeping a marked line with **It was
me** stops it counting. When the microphone line arrives
slightly ahead of the application line, the engine retroactively moves that
microphone line into the suppressed echo list once the matching application line
arrives. If you’ve scrolled up to read earlier speech, the live transcript
adjusts for the first echo notice and button when there’s room to scroll.
**Jump to latest** resumes following new lines.

A likely echo is never silent: it is hidden by default in the transcript behind
a `Show N likely echo lines` toggle (marked "Likely an echo of Them · not used for cues",
with **It was me** and **Remove** when expanded), and is
kept in the meeting marked "You (likely an echo of Them)" unless the person
removes it. It is never sent to a cue model or meeting notes, even after **It was me**.
Regenerating a saved meeting's notes, and Ask on it, leave out lines still marked
as likely echoes; a line kept with **It was me** is saved as the person's and is
included. Because a copy is often recognized only when the
application's line holding the same words arrives, a few seconds later, a
microphone line in a session with both sources is shown at once but held from
the cue engine and the live list for 6 seconds (`ECHO_HOLD_MS`): until then it
neither starts a cue request nor goes in one. When the application's turn in
progress overlaps the line in time, the hold lasts until that turn's line
arrives and rechecks it, since a long turn can finish well after its copy, up
to 15 seconds after the line arrived (`ECHO_HOLD_MAX_MS`). A line marked as an
echo meanwhile never reaches the cue engine; any other line is then treated as
usual, so a cue raised by the listener's own words comes about 6 seconds later
than in a microphone-only session, and up to 15 when they speak over the other
side. The
guard cannot catch every copy (copies of three words or fewer, or with
several words heard differently, stay the person's); headphones avoid the
problem. If the application's stream fails, or the application stops or
never starts, the session runs on with the microphone and says "Audio from
_App_ stopped. Only your microphone is heard now"; a microphone stream failure
ends the session and its application as before. The other way round, on macOS
and Windows, a microphone that never started leaves the session on call audio
alone once that call audio has attached (PR #733): both windows say **Call
audio only · microphone unavailable**, lines from the call stay `Them`, the
echo guard is off because there is one source, and a failure of the call
audio's stream then ends the session. A session started with one chosen
application still needs the microphone.

## What stops it

To end transcription yourself, choose **Stop live session** in the notebook
and confirm (**End and save** or **Keep the meeting going**, with focus on
the second). The menu bar's **Stop session…** opens that same question.
The companion bar has no general Stop button. On macOS, either
[end prompt](call-prompt.md#when-the-meeting-ends) can stop the session and
request a save if you choose **Stop & save** or leave it unanswered. A lack
of final transcript lines can trigger one even while people are speaking.
The rows for **Stop live session** below apply to these stops too.
Closing the notebook window does not end a session.

| Event                                                                                                                                                                                                                                                                                                                                                                                                                         | What happens                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Stop live session**, microphone or system audio                                                                                                                                                                                                                                                                                                                                                                             | Each healthy stream can send already-captured audio and wait up to 10 seconds for final results. With both sources, the system audio worker finishes before the microphone worker. Stop does not open a replacement stream during backoff.                                                                                                                                                                                                                                                                                                                                                                                   |
| **Stop live session**, separate single-application test source                                                                                                                                                                                                                                                                                                                                                                | This source closes without sending its queued audio.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| The application's stream fails, in a session with both sources                                                                                                                                                                                                                                                                                                                                                                | That stream ends; the microphone's continues. The session says the application stopped and why.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| End, quit, or a source that is not attached                                                                                                                                                                                                                                                                                                                                                                                   | The stream is closed at once. Queued audio is discarded.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| Cues are turned off (**Turn off cues** in the notebook), or a cue provider failure, provider rate limit, development lab request limit or changed note scope ends the cue grant                                                                                                                                                                                                                                               | Automatic cue and live list requests stop. [Ask](live-questions.md) uses separate permission. The session's transcription consent, given at Start or review, is separate and still holds, so audio is still sent to the chosen transcription provider and the transcript continues until the session ends (`audio_approval` in `engine/evaluation/permission.rs`). Turning cues back on keeps the stream open: the consent's time does not move. Before this change, turning processing off withdrew both and ended the session ("cue processing was turned off"); that code now means only that the session's consent no longer holds, for example a stream of an earlier session. |
| Pause cues, with your own cue provider key                                                                                                                                                                                                                                                                                                                                                                                       | Cue and live list requests stop and audio approval still holds, so audio is still sent to the chosen transcription provider (Deepgram or ElevenLabs) and billed to your account, and the transcript continues. The review, the Pause help in the notebook and the companion ("Mic still on · audio to {Provider}") say so. Only ending the session ends the audio.                                                                                                                                                                                                                                             |
| Pause cues, with the `claude-cli` backend                                                                                                                                                                                                                                                                                                                                                                                     | Cues stop, the review still holds, and audio is still transcribed. The companion says "Mic still on · audio to {Provider}".                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| Pause cues, or any end of the run, with the lab evaluator                                                                                                                                                                                                                                                                                                                                                                     | The lab's cue run ends, which ends its approval, so sending stops and the session ends with "the lab run ended, so audio stopped being sent". With the lab evaluator, turning the review off also ends the lab's cue run, so the code there is `lab_ended`, not `withdrawn` (`invalidate_evaluation` in `engine/evaluation.rs`).                                                                                                                                                                                                                                                                                             |
| The minute cap is reached (including ElevenLabs `session_time_limit_exceeded`)                                                                                                                                                                                                                                                                                                                                                | The stream is closed and the session ends ("the transcription minute limit was reached"). With the person's key the cap is the session's 480 minutes; with a development token file it counts all sessions and both sources of the launch.                                                                                                                                                                                                                                                                                                                                                                                   |
| The send queue is full because the connection fell behind                                                                                                                                                                                                                                                                                                                                                                     | Up to 12.8 s of audio waits in the queue and up to 30 s more is held behind it and sent late. Only audio beyond that is dropped. The session continues, and the notebook says "Some audio was not sent to {Provider} because the connection fell behind; lines from it are missing."                                                                                                                                                                                                                                                                                                                                         |
| Provider refuses the key or token (401/403 or ElevenLabs `auth_error`), cannot pay (402 or `quota_exceeded`), or rate-limits (429 or `rate_limited`)                                                                                                                                                                                                                                                                          | The session ends with a fixed reason naming the active provider. There is no retry and no fallback.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| Provider answers the handshake with a server error (5xx) or ElevenLabs `transcriber_error`                                                                                                                                                                                                                                                                                                                                    | Treated as an outage on the provider's side (`unavailable` / `network`) and replaced like a lost connection; if it cannot be, the session ends with "the service is having a problem on its side".                                                                                                                                                                                                                                                                                                                                                                                                                           |
| The person's provider key cannot be read from the Keychain when a stream opens (for example after the Mac locked it), or it was removed                                                                                                                                                                                                                                                                                       | The stream stops at once with "your {Provider} key could not be read from the Keychain, or it was removed" (code `key_unavailable`). It is not retried.                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| The connection drops, closes, or a reply cannot be read                                                                                                                                                                                                                                                                                                                                                                       | The stream is replaced, as described under [reconnecting](#reconnecting). If it cannot be, the session ends with a fixed reason.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| The connection stops keeping up: no reply of any kind while audio is going out, for 5 s after one `Finalize` / commit that asks for one (sent once nothing has been heard for 5 s; on a busy machine it can go out later, but the stream is never declared stalled before it has gone out and had its 5 s), one 100 ms frame taking more than 3 s to send, or more than 1 s of audio dropped for a full send queue within 5 s | The stream is closed (code `stalled`) and replaced, as described under [reconnecting](#reconnecting). If it cannot be, the session ends with "the connection stopped responding". Audio is sent at most a second at a time between reads, so replies and a close are not left unread while audio is backed up, and at most two seconds wait on the socket thread beyond the send queue: audio a slow connection cannot take backs up in the queue, where it is dropped and disclosed, never collected without limit. Any reply counts, including partial/interim results.                                                    |

### Resuming a meeting

When a session has ended, **Resume this meeting** in the notebook starts a new
session to continue it. That is a new stream under a new approval and a new
minute budget, exactly as **Start live session** gives: the key is read again
before capture and the review is approved again. No audio from before the new
approval is sent, and nothing from the earlier part is sent to the
transcription provider again. The time between the two parts is not
transcribed and is marked as a gap in the saved meeting
([meeting history](meeting-history.md#keeping-a-meeting)).

### Reconnecting

A stream that fails for a network reason (lost, closed, `stalled`, a server
error, or an unreadable reply) is replaced by a new one, under the same approval, the same
session and the same minute budget, for as long as the session runs: there is
no fixed number of reconnects (`CloudFeed` in
`src-tauri/src/transcription/cloud.rs`). A refused or unreadable key or token,
a spent budget or quota, rate limiting, bad settings, a session whose
transcription consent no longer holds, Stop, End and the end of a lab run are
not retried.

- The first replacement after a working stream fails opens at once. If it, or
  the next, fails too, each further attempt waits longer: 1 s, then 2, 4, 8 and
  16 s, then 30 s between attempts for as long as the network stays down
  (`RECONNECT_BACKOFF_BASE_MS`, `RECONNECT_BACKOFF_MAX_MS`). A replacement that
  returns a line, or stays connected for 60 s, starts the waits over. Stop or
  End during a wait opens nothing.
- Audio the failed stream had been given but had not yet returned as a line,
  and audio captured while no stream is open, is kept and sent to the
  replacement first, in order, then the live audio after it. At most two
  minutes of audio is kept per capture source (`REPLAY_MAX_MS`, about 7.3 MiB);
  older audio beyond that is dropped, the notebook says "Some audio was not
  sent to {Provider} because the connection fell behind; lines from it are
  missing.", and the dropped time is counted as speech not transcribed. Only
  this kept audio is sent again; nothing else about the request changes.
- Audio captured after the failure follows the kept audio, so the transcript
  carries on. Line numbers continue, so line ids stay unique, and lines already
  returned are not sent again.
- Only a replacement's confirmed connection reports a successful reconnect;
  starting its worker does not. A pending or refused connection cannot report
  success. Loss across failed pending attempts is included when a later
  replacement connects. A retired approval or Stop cannot publish a late success.
- The notebook says "Transcription by {Provider} reconnected once after a
  connection problem. About N s of speech was not transcribed." A positive
  subsecond gap is described as less than one second. Every reconnect measures
  its loss, so a zero is said plainly as "No speech was lost." (nothing when
  audio was also dropped, which the dropped-audio notice already says); only a
  report without the measurement says the amount is unknown.
- The timing log writes `stt_state` `reconnecting` with the failure's code and
  `gap_ms` (the time between the failed stream's last line and its last audio,
  which is now sent again rather than lost), then `connected` for the new
  stream.
- The new stream reads the token file again, so the token must still be there.
  For a lab run that means the launcher keeps the short-lived token in the
  owner-only run folder until Stop, rather than deleting it once connected.
  That is a trade: a valid token on disk, in a 0700 folder, for the length of
  the run, in exchange for surviving a network drop. The lab launcher still
  accepts at most ten reconnects in a lab run.

In every case the notebook shows "Transcription by {Provider} stopped: …
nothing fell back to another transcription service." No provider message
reaches the interface or a log; only fixed codes do.

## What is kept

TalkQTE writes no key or token to disk, and writes audio only when the
person turns on the local audio recording
([meeting history](meeting-history.md#storage)), which keeps it on this Mac
and never sends it anywhere. On macOS, in a session with both sources, the kept
recording's microphone track is the microphone after echo cancellation (the
call's copy reduced, as sent to the transcriber), not the raw capture. The transcript stays in memory
as for any live session. A `timing-log` build also writes `stt_state` rows
(started, connected, dropping, finished, ended or stopped, with a fixed code
and the audio sent so far; the connected row also holds the query string of
the URL the connection actually used, which never contains the token or key) and `stt_final` rows (line number, times, and the untrusted speaker
label); recognized text is in the existing `segment` rows. The chosen provider
handles the audio under the key holder's terms with that provider. TalkQTE cannot
recall audio once it is sent.

## Latency and the cue window

A cue is raised only from a line spoken less than 18 seconds earlier
(`CUE_MS`), and a lab model request has an 8 second deadline. A long
utterance with no pause long enough for endpointing gets its final only when
the app sends `Finalize`, 6 seconds after the first interim result, plus the
round trip. That puts the line about 7 to 8 seconds behind its start. A model
request at its 8 second deadline then lands 15 to 16 seconds after the line
began, leaving 2 to 3 seconds of the 18 second window. Anything slower than
that misses the window, and the cue is not shown. A model cue that is shown
stays until 18 seconds after its line reached the app (since 12 December
2026), so a late line no longer leaves it only a few seconds on screen. A
benchmark of fictional audio, run by 16 November 2026 when the English setting
waited for 300 ms of silence, measured a median final delay of 0.65 to 0.8
seconds and a maximum of about 10 seconds. English has waited for 600 ms since
26 November 2026, and the delay has not been measured again. That maximum, with the
full 8 second deadline, would miss the window. Latency on real hardware with
this code has not been measured.

## Evidence

Offline tests with a fake socket and scripted streams only:

- `transcription::vad` tests: RMS energy threshold (including non-finite
  sanitization), zero-allocation silence suppression, 300 ms pre-roll flush on
  speech onset without clipping, 1,400 ms trailing hangover and brief-pause
  continuity, sub-frame boundary flushing, `StreamTimeline` timestamp mapping
  across suppressed silence gaps, and process-isolated zero-leak/zero-log
  verification.
- `transcription::deepgram` tests: the opt-out parameter on the request sent,
  framing, finals only, refusals, the cap, `Finalize` and `KeepAlive`, VAD
  silence gating + pre-roll/hangover + timestamp mapping, and a
  lost connection.
- `transcription::cloud` tests: nothing sent before approval, audio captured
  before the approval never sent however late it arrives, finals on the
  capture clock with no speaker label, failure without fallback, withdrawal,
  the lab run ending as its own reason, the last audio sent during Stop but no
  stream opened by it, a full queue reported once, one budget shared by the
  launch, the settings, and the token file rules; for reconnecting, a two-hour
  call with forty drops and no repeated line, the waits growing to the 30 s
  ceiling and starting over once a replacement works, the two-minute bound on
  kept audio with the dropped time reported, a refused key ending retries, and
  Stop or End during a wait opening nothing.
- `transcription::deepgram` tests also cover queued audio not going out once
  the stream is stopped, two streams sharing the launch's cap, a token handed
  over after approval being waited for with no audio lost, the connected
  event carrying the query used, and a token that never arrives stopping the
  stream with `settings`.
- Engine and launch tests: a launch setting approves nothing when cloud
  transcription is selected and a launch-setting grant never opens audio
  (`dev_model`), and Pause in the lab ends audio with the lab reason
  (`lab_tests`).
- `live` and `native_source` tests: both capture paths deliver finals only,
  Stop sends the last audio, End discards it, a block from another capture
  operation is never sent, and an unapproved session never opens a stream.
- `transcription::elevenlabs` tests: English (`language_code=en`) and
  Multilingual (`language_code` omitted) URL builders, credential-query
  refusal, RFC 4648 base64 `input_audio_chunk` framing, deduplication of
  `committed_transcript` against `committed_transcript_with_timestamps`,
  error mapping (`auth_error`, `quota_exceeded`, `rate_limited`,
  `transcriber_error`, `session_time_limit_exceeded`), periodic 6-second
  commits, Stop drain wait vs close, and minute-cap enforcement with
  fake sockets.
- Browser tests: the companion and notebook wording, and the stop and failure
  messages naming Deepgram or ElevenLabs.
- `transcription::turns` and `transcription::deepgram` tests (fictional,
  audio-free): a burst of final fragments becomes one line when the speaker
  pauses or an utterance ends; a single word under another label neither
  splits nor relabels a sentence; another label inside an unfinished sentence
  waits for its end; a short turn soon after a line keeps that line's label;
  a turn in progress is delivered before a failure; a turn without a pause is
  given out after the Finalize wait.
- `transcription::send_queue` and `transcription::cloud` tests: audio the
  socket thread cannot take yet is held, bounded by audio and not by pushes,
  and sent late in order; audio refused before the connection opens is
  reported but does not end the stream as stalled.
- `engine::sources` and `engine` tests: microphone copies cut at other places
  than the application lines, with timing jitter and a misheard letter, are
  marked, also when the copy arrives first; what the listener says over the
  call, a short reply and a phrase with one word changed are kept.
- `cue_budget_tests`: a fictional call heard on laptop speakers, played
  through the own-key cue engine as fragments with the old guard, as fragments
  with the pooled guard, and as turns with the pooled guard, measuring cue
  requests a minute, stale replies and copies left as the listener's.

- `transcription::cloud` and `transcription::deepgram` tests also cover the
  person's key and provider switch: a development selection wins over both, a
  missing or rejected key for the selected provider refuses the start without
  falling back, the review names the selected provider, billing and the
  per-session cap, the key is read after approval and sent only in its HTTP
  header (`Authorization: Token …` or `xi-api-key`), a removed key opens no
  stream, and only a refusal of the key (not of a lab token) marks it rejected.

Still unverified: a session against the real Deepgram or ElevenLabs service,
actual ElevenLabs `scribe_v2_realtime` WebSocket latency/commit timing on real
hardware, behaviour with an expired token or a real refused key, and native
microphone and application-audio acceptance.

Next acceptance check: run an explicitly approved fictional Deepgram call with
long silent intervals followed by quiet and normal speech; verify connection
continuity, complete word onsets, transcript timestamps and billed audio duration.
Offline fake sockets establish framing and control behavior, not provider billing
or microphone accuracy.
