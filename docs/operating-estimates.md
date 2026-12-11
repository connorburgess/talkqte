# Operating estimates

Status: artifact evidence updated 30 November 2026 for the source delivered through PR #519; Deepgram and Anthropic prices rechecked 11 December 2026 (unchanged since 6 December; the OpenAI, Google and ElevenLabs rows keep their 6 December check, one of them unverified, marked below); cue request rates and costs per call measured on saved sessions and lab replays up to 7 December 2026; the cost of a live session, and whether Deepgram bills gated silence, measured on two fictional sessions on 7 December 2026; the per-hour totals recomputed on 11 December 2026 for the defaults on `main` at `b1cac898`, which now include the quiet live list and whole utterances. Historical artifact measurements retain their original dates. It separates what was measured from what is estimated or still unknown. It is planning input for the [product readiness plan](product-readiness.md#production-and-scaling-approach), not a budget or a commitment. Nothing here is a current call to download.

## Measured

### Live session cost (7 December 2026)

Two short fictional sessions on this Mac ran through the app's own code at commit `2b7744d1`. Each used the two transcription feeds the app opens for a session, one for the microphone and one for call audio. Each feed used the Deepgram request, silence gate and KeepAlive of [`deepgram.rs`](../src-tauri/src/transcription/deepgram.rs). The cues came from the engine the app builds for an own-key Anthropic session: Claude Haiku 5.5 at low effort, with the running list on, the live list off and a 2-second minimum gap, ticked every 200 ms as the app does. The audio was generated speech of invented dialogue, rendered to files and fed in real time in 100 ms blocks. Nothing was played aloud, and no microphone or call was captured. This was a test harness around that code, not the packaged app: capture devices, the notebook and the companion were not involved. Feeding the packaged app fictional audio without playing it aloud needs a virtual audio device, and this Mac has none.

|                                                              | Silence-heavy session |         Talk-dense session |
| ------------------------------------------------------------ | --------------------: | -------------------------: |
| Wall-clock length                                            |                 300 s |                      165 s |
| Speech above the gate's level, You / Them                    |           38 s / 47 s |                49 s / 61 s |
| Deepgram billed seconds, You / Them                          |         62.88 / 76.20 |              79.66 / 97.48 |
| Billed share of the time each stream was open                |                   23% |                        54% |
| Deepgram charge                                              |              $0.01595 |                   $0.02027 |
| Cue requests                                                 |                    26 |                         28 |
| Tokens per cue request: uncached input / cache read / output |     369 / 1,856 / 239 |          458 / 2,011 / 298 |
| Cue cost                                                     |              $0.00504 |       $0.00603 to $0.00762 |
| **Transcription per session hour**                           |             **$0.19** |                  **$0.44** |
| **Cues per session hour**                                    | **$0.06** (312 calls) | **$0.13–0.17** (611 calls) |
| **Total per session hour**                                   |             **$0.25** |             **$0.57–0.61** |

**Deepgram does not bill gated silence.** The Deepgram figures come from Deepgram's own request log (`GET /v1/projects/{id}/requests`, read with the lab key), which gives each streaming request's billed `duration` and `usd`. Each gated stream stayed open for the whole session, but Deepgram billed only the audio the app's gate let through. The billed seconds match, to the tenth of a second, what the app's `VadGate` passes for the same tracks when run locally (62.9 s and 76.2 s; 79.7 s and 97.5 s). The time spent sending KeepAlive messages was not billed. In the first session, a control stream sent the whole 300 s Them track ungated on the same request. Deepgram billed it for 300.0 s, $0.03417. That is $0.00683 per stream-minute: the promotional English rate plus diarization ($0.0048 + $0.0020) [listed below](#transcription-two-streams-per-meeting-hour-is-the-expected-case).

**Cue figures** come from the `usage` field of each streamed reply as Anthropic returned it, priced at the list rates below. Anthropic's usage and cost API needs an admin key, which the lab key is not, so the console was not read. In the first session the app's own estimate agreed with the reply totals to within 0.3%. In the second, Stop cut off the last request before its usage arrived. The app charged its worst case for that request ($0.00762 in all), while the replies' own usage shows only part of it ($0.00603); the true figure lies between the two. The first session's first request also wrote the system prompt to the cache (4,005 tokens, $0.0005); the second session found it still cached.

**Extrapolation:** each session's billed seconds, requests and spend, multiplied by 3,600 divided by the session's length. This assumes a whole hour with that session's speech density.

**Limits:** two sessions, 7.75 minutes of wall-clock time in all, generated voices and digital silence between turns. In a real room or call, background noise above the gate's level (about −42 dBFS) is billed as audio, so the billed share for a real meeting is still unmeasured. A stream whose gate stays open the whole time is billed like the ungated control. Each cue request cost less here (194 to 215 µ$ reported, 272 µ$ at the app's worst case) than in the lab replays (302 µ$), because the transcripts were short and the cost of a request grows with the transcript it carries. During the second session, Deepgram's log also shows an 8.6 s request on the same key that neither of the session's streams made; it was most likely another lab run's, and it is left out. These runs cost $0.084 in all, reserved and settled in the lab ledger.

### Current development artifact

The [29 November unsigned hosted build](https://github.com/connorburgess/talkqte/actions/runs/46280205521) produced these arm64, release-profile packages for PR #519. Its manifest pins commit `88bd9ee4e184e15b412918c6f0030d7e19f88756`; its source tree `065055c25e1bd5d3682a2da53b91171183ed96a9` matches PR head `5b7d6de` and merged `d586b499`. The downloaded file sizes and SHA-256 checksums were verified again on 30 November.

| Unsigned development package |      Bytes | Decimal MB |
| ---------------------------- | ---------: | ---------: |
| Disk image (`.dmg`)          | 10,508,509 |     10.509 |
| Zip (`.zip`)                 |  8,569,113 |      8.569 |

These are alternative packages of the same app, not two downloads a person needs. Both filenames explicitly say `unsigned-not-for-release`. They measure this development build only: no speech model is bundled or downloaded, and no Developer ID signature, notarization, universal/Intel build or public distribution readiness is established. Later features can change the sizes.

### Historical measurements

The following older artifacts are retained for comparison; they do not describe the current app.

| Item                     | Size                            | How it was measured                                                                                                                       |
| ------------------------ | ------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------- |
| App bundle               | 15.3 MiB on disk, 4.7 MB zipped | `npm run tauri -- build --bundles app --features local-whisper`, ad-hoc signed, Apple silicon (arm64) only, compressed with `ditto -c -k` |
| Speech model (`tiny.en`) | 77.7 MB (77,704,715 bytes)      | The pinned file in [model delivery](model-delivery.md); gzip shrinks it only to 70.5 MB, so compressing it for delivery saves little      |

Derived from these: a first download is about 82 MB (4.7 MB app plus 77.7 MB model), and about 94 MB on disk once installed. At the time of that measurement, the model was optional and needed only for live sessions. Local transcription was removed on 16 November 2026, so the model and its bandwidth on this page no longer apply and the first download is the app alone. The historical app bundle above used the former `local-whisper` feature; the current development packages measured above do not.

A debug bundle without the speech feature or a Developer ID signature measured 46.0 MiB (48,270,947 bytes) on 13 November 2026 ([release path](release-path.md#what-the-debug-bundle-contains)); it is a development artifact, not a download size.

A current unsigned arm64 disk image is measured above. A universal build that also runs on Intel Macs and a Developer ID signed/notarized build remain unmeasured. A universal build carries a second copy of the executable, so expect a larger app download than the arm64 figure.

## Release bandwidth assumptions

There is no speech-model download in the current app. The former 82 MB first-install estimate and model-download scale table are retired, not current delivery forecasts. Signed/notarized arm64 and universal package sizes still need measurement from the actual release candidate. The current unsigned arm64 measurements provide a development reference, not a signed-release forecast; neither the historical bundles nor the unsigned packages substitute for release-candidate evidence.

For a measured artifact of `A` MB, `N` new installations and `U` full updates per existing installation, delivery is approximately `A × N` MB initially and `A × N × U` MB for those updates, before retries or mirrors. For illustration only, a hypothetical 50 MB artifact delivered to 1,000 people is 50 GB per full rollout (decimal units). This is arithmetic, not a measured package size or hosting bill. GitHub Releases remains the planned distribution path ([release path](release-path.md)); provider terms, current limits and actual traffic must be reviewed before a release or hosting commitment.

## Provider cost assumptions

The Deepgram and Anthropic rates the default session uses were rechecked against the providers' own pages on **11 December 2026** and are unchanged from 6 December. The OpenAI, Google and ElevenLabs rows were last rechecked on **6 December 2026** (first recorded 27 November 2026). All figures are USD before tax, using public first-party API rates. One row could not be rechecked on 6 December: the Google page did not show Gemini 2.5 Flash, so that row keeps its 27 November figures and is marked unverified. These are planning inputs, not quotes, account access checks or billing receipts. Alpha users pay their chosen transcription and cue providers through their own keys; there is no TalkQTE-run inference server. Free credits, subscription allowances, negotiated discounts, batch discounts, tools, generation of synthetic voices and support are excluded. Model availability, region/tier and price changes need rechecking before dispatch, release or any pricing decision.

### Transcription: two streams per meeting hour is the expected case

Source uses Nova-3 with `diarize=true` and `mip_opt_out=true` ([request contract](../src-tauri/src/transcription/deepgram.rs)). [Deepgram pricing](https://deepgram.com/pricing) (checked 11 December, unchanged since 6 December) lists promotional Pay-as-you-go streaming rates of $0.0048/minute monolingual or $0.0058 multilingual, plus $0.0020/minute for speaker diarization. The page labels these "Promo pricing" with no end date; the only end date on the page (31 December 2026) belongs to a text-to-speech credit offer, not to these rates. Its [MIP pricing update](https://developers.deepgram.com/changelog/2026/3/5) still states that opt-out does not change listed rates. Do not budget from the base transcription price alone.

| Assumed Nova-3 configuration | One stream, 60 audio minutes | Two streams, 60 audio minutes each |
| ---------------------------- | ---------------------------: | ---------------------------------: |
| Monolingual + diarization    |                       $0.408 |                             $0.816 |
| Multilingual + diarization   |                       $0.468 |                             $0.936 |

These are derived totals: `sum(stream minutes) × (base rate + diarization rate)`. The microphone and the meeting's system audio are separate streams. In the 20 sessions saved in the installed app from 25 November to 5 December (334.9 wall minutes), 331.4 minutes used both sources. So **two streams are open for nearly every wall-clock hour**, 120 stream-minutes per hour. Because of the silence gate below, Deepgram bills only the part of those minutes that carries audio; the table gives the cost when all of it does. The regular rates the promotion replaces are $0.0077/$0.0092 per minute. With diarization that is $1.164 (monolingual) or $1.344 (multilingual) for two streams over one hour.

A local silence gate ([`vad.rs`](../src-tauri/src/transcription/vad.rs)) sends KeepAlive messages instead of audio while a stream is quiet. **Deepgram bills only the audio the gate lets through, not the gated silence** (measured 7 December 2026 from Deepgram's request log; see [live session cost](#live-session-cost-7-december-2026)). In the two fictional sessions it billed 23% and 54% of the time each stream was open, $0.19 and $0.44 per session hour. What share a real meeting is billed depends on how long each side's level stays above the gate (about −42 dBFS), background noise included; that is still unmeasured. A stream whose gate never closes is billed in full, as in the table above. Reconnects and Stop's bounded drain can also change submitted duration.

The alternate adapter selects `scribe_v2_realtime`. [ElevenLabs API pricing](https://elevenlabs.io/pricing/api) (checked 6 December) still lists Scribe v2 Realtime at $0.22/audio hour, so two fully submitted streams would be $0.44 before optional features and tax. It has no local silence gate. Account terms, actual metering and compatibility need separate validation; this is not a recommendation to switch providers.

### Cues: measured request rates and cost per call

The app sends a cue request as the transcript grows, at most one every 2 seconds, and every request counts, including the quiet replies that show nothing. These are the app's curated Anthropic choices and the default OpenAI/Gemini text choices ([source table](../src-tauri/src/llm_provider.rs)); a configured model ID does not prove current provider availability.

**Request rate, measured on real sessions:** 8 saved sessions that record cue outcomes (212.5 minutes, one person's meetings) dispatched 2,071 requests, about **585 per hour**. The rate per session ranged from **83 to 1,259 per hour**, depending on how much was said. Lab replays of real transcripts (round 18: 34 runs, 12.62 replayed hours) made 7,414 Haiku 5.5 calls, **588 per hour**. The app does not save spend or token counts with a session, so the cost of a real session is its request count multiplied by the cost per call measured in the lab.

**Cost per call, measured in lab replays** (estimated from recorded token usage at list rates, not invoices). Round 18 averaged 1,366 uncached input tokens, 2,591 cache-read tokens (the system prompt) and 277 output tokens per Haiku call: about 302 µ$ per call (p90 467 µ$, maximum 902 µ$).

**Live, at the app's own cadence** (7 December 2026, two short fictional sessions; see [live session cost](#live-session-cost-7-december-2026)): 312 and 611 requests per session hour, at 194 and 215 µ$ per request from the token usage Anthropic reported (272 µ$ in the second session with the app's worst-case charge for the reply cut off at Stop), or $0.06 and $0.13 to $0.17 per session hour. The transcripts were short, so each request carried less than in the replays of hour-long meetings.

**Whole utterances, on by default since PR #794** (11 December 2026). Joining each speaker's split lines changes how the same lines are written, not which lines are sent or when a request goes out. In the 7 December lab replays of six saved meetings (12 runs per arm, about 4.2 replayed hours each, Haiku 5.5; [replay counts](own-key-cues.md#whole-utterances-on-by-default-and-owner-or-date-wording-lab-flag)), the shipped request made 2,728 requests for $0.32 and whole utterances 2,731 for $0.35: the same request count and about **9% more per request**, estimated from recorded token usage. The totals below scale the cue cost per call by 1.09. That factor comes from one lab comparison on meetings where the model stayed quiet; it has not been measured in a live session.

| Cue model                                 | Input | Output | Cue cost per meeting hour                                                |
| ----------------------------------------- | ----: | -----: | ------------------------------------------------------------------------ |
| Claude Haiku 5.5, prompts ≤100,000 tokens | $0.10 |  $0.50 | **$0.18** measured (round 18); $0.11 across all 594 replayed Haiku hours |
| Claude Sonnet 5.5                         | $2.00 | $10.00 | **$1.20** measured (17 runs, 9.6 replayed hours)                         |
| Claude Opus 5.5                           | $4.00 | $20.00 | **$3.04** measured (2 runs only; too few to rely on)                     |
| GPT-5 mini                                | $0.25 |  $2.00 | about $0.56, estimated from the round 18 request shape; not measured     |
| Gemini 2.5 Flash, text input (unverified) | $0.30 |  $2.50 | about $0.76, estimated from the round 18 request shape; not measured     |

The Anthropic rates were rechecked on 11 December and the GPT-5 mini rates on 6 December; both are unchanged. The per-hour figures in this table are the measured shipped request, before the whole-utterance factor above. Haiku prompts over 100,000 tokens are billed at $0.50/$2.50, and the prompt length includes cache reads. The two estimated rows apply each provider's own cached-input rate to the round 18 token counts and assume the same cache hits; they leave out reasoning tokens.

References: [Anthropic pricing](https://platform.claude.com/docs/en/about-claude/pricing) (checked 11 December 2026), [official OpenAI GPT-5 mini rates](https://developers.openai.com/api/docs/models/gpt-5-mini), [Google Gemini pricing](https://aistudio.google.com/docs/pricing#gemini-2.5-flash). OpenAI marks GPT-5 mini deprecated (no shutdown date shown on 6 December). On 27 November, Google marked Gemini 2.5 Flash deprecated and said its requests would route to Gemini 3.5 Flash-Lite from 1 December 2026. That date has passed, and the source still sends `gemini-2.5-flash` at $0.30/$2.50. On 6 December the Google pricing page no longer showed Gemini 2.5 Flash, so its price, deprecation and routing could not be rechecked. The same page lists Gemini 3.5 Flash-Lite at $0.30 input and $2.50 output, including thinking tokens, so the routed rates match the row above. Model selection and response compatibility still need review.

The measured request rate comes from one person's meetings (8 sessions, 3.5 hours) and is not representative of other users. Replays use the same request as the app but are not live sessions. Quiet, rejected or failed work may still incur provider usage; the number of displayed cues is not the request count.

### Meeting notes and Ask

**Notes** are one request per meeting, made when someone asks for them. The default notes model is **Claude Opus 5.5** at medium effort ([`meeting_notes.rs`](../src-tauri/src/meeting_notes.rs)). The app's own estimate is 3,000 output tokens (16,000 maximum), with a $1 worst-case estimate per request. An hour's transcript is about 26,000 input tokens, so an hour-long meeting costs about **$0.16** for notes, and up to about $0.42 at the output maximum. The same notes on Haiku 5.5 would cost about $0.004. No real notes request has been measured, and how often people ask for notes is unknown.

**Ask** answers a question from the transcript and uses the cue model ([`meeting_qa.rs`](../src-tauri/src/meeting_qa.rs)), with at most 1,200 output tokens. Over an hour's transcript a question costs about **$0.003** on Haiku 5.5 or about $0.06 on Sonnet 5.5. Its estimate is capped at $1 per question and $5 per session. How often people use Ask is unknown.

### Live list

The quiet live list is on by default in own-key sessions since PR #750 (8 December 2026); turn it off in Settings or for one session to pay nothing for it. When on, it sends at most one request a minute, and only when there is new speech since the last one (`CADENCE_MS` and `QUIET_RECHECK_MS` in [`live_list.rs`](../src-tauri/src/live_list.rs)), plus one at Stop, to the same cue provider and model. So an hour makes at most about 61 list requests, and fewer when there are minutes without speech. In pre-registered lab rounds replaying recorded meetings with Claude Haiku 5.5 at that 60-second cadence, the prompt this build uses cost **$0.033 per meeting hour** in round 2 and $0.029 in round 3 (6 December 2026; round 1's shorter prompt was $0.023). Those are lab estimates on replayed meetings, not billing measurements; no live session has measured the list. A bound from the source limits: each request carries at most 48 lines (16 KiB) and the list so far, and may reply with at most 2,048 output tokens, so a Haiku list request costs at most about $0.0018 (about 8,000 input tokens and the full 2,048 output tokens) and an hour at most about **$0.11**. Other models scale these by their rates above. The session's usage line counts list updates separately from cue requests.

### Total per meeting hour with today's defaults

Two Deepgram streams, Haiku 5.5 cues with whole utterances, the quiet live list on Haiku 5.5, and Opus 5.5 notes, as on `main` at `b1cac898`. There is no per-session request or spend cap (removed in PR #677 and on 6 December, owner decisions), so nothing in the app bounds an hour's cost; requests are paced instead, at most one cue request every 2 seconds and one list request a minute. The low and typical transcription figures are the two measured fictional live sessions; everything else is estimated from the figures above. None of it is an invoice.

| Case    | Transcription | Cues | Live list | Notes |  Ask |     Total |
| ------- | ------------: | ---: | --------: | ----: | ---: | --------: |
| Low     |          0.19 | 0.06 |      0.02 |     0 |    0 | **$0.27** |
| Typical |          0.44 | 0.20 |      0.03 |  0.16 | 0.01 | **$0.84** |
| High    |          1.16 | 0.64 |      0.11 |  0.42 | 0.03 | **$2.36** |

Low takes the billed share of the silence-heavy fictional session (23%), about 300 cue requests per hour at 180 µ$ each, a live list with fewer minutes of speech than the lab rounds, and no notes or Ask. Typical takes the billed share of the talk-dense fictional session (54%), about 600 cue requests per hour at 300 µ$ each, the lab rounds' live list cost, one hour-long meeting's notes and a few questions. High assumes both gates stay open the whole hour (a noisy room or constant call audio) at the regular Deepgram rate, the busiest real session's 1,260 cue requests per hour at the p90 cost per call, the live list at its source bound, the notes output maximum and ten questions. Each cue figure includes the 1.09 whole-utterance factor (before it: 0.05, 0.18 and 0.59). Multilingual transcription with Sonnet cues comes to about $5 per hour. Payment fees, tax, retries, reconnects and billed failures are excluded.

What is measured and what is estimated:

| Figure                                                               | Basis                                                                                          |
| -------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------- |
| Deepgram billing only gated audio, and the 23% and 54% billed shares | Measured from Deepgram's request log, two fictional live sessions, 7 December                  |
| Cue requests per hour (300, 600, 1,260)                              | Measured on saved real sessions (one person's meetings) and lab replays                        |
| Cost per cue request (180, 300, 467 µ$)                              | Estimated from recorded token usage at list rates, lab replays and two fictional live sessions |
| Whole-utterance factor (1.09)                                        | Estimated from one lab replay comparison, 7 December                                           |
| Live list cost (0.02, 0.03, 0.11)                                    | Estimated: lab rounds for typical, source limits for high                                      |
| Notes and Ask                                                        | Estimated from source limits; no real request measured                                         |
| A real meeting hour's bill                                           | Not measured                                                                                   |

### Lab evidence is replayed, not live

The cue lab's cumulative token-priced estimate on 6 December 2026 is about **$96.47** across 2,036 recorded runs, including judging and design rounds that are not cue-cost measurements. It is an estimate from recorded usage, not an invoice. The cost per hour above comes from replay runs with receipts (594 replayed Haiku hours at $0.106 per hour; the middle 80% of runs fell between $0.051 and $0.175). Replays use the app's request, but they are not live sessions: they do not include live transcription, reconnects or real speaking patterns. The 6 December and 11 December updates made no paid call; the 7 December live sessions above cost $0.084.

Next measurements, each needing owner approval: the billed share of a real meeting hour (the gate's pass-through on real rooms and calls, which the local audio recording could measure without sending anything); the app saving each session's cue request count, token totals and estimated spend (counts only), so that real cost per hour can be read directly; and one measured notes request on an hour-long fictional transcript, for both Opus and Haiku.

## Pro (planned): what $1 per meeting hour would cover

Pro is planned as pay-as-you-go with prepaid top-ups (owner decision, 24 November 2026), with TalkQTE choosing and paying for the providers. **No price is set.** About $1 per meeting hour has been discussed. The figures below are estimates built from the measured rates and the 11 December prices above, not quotes.

| Pro assumption (TalkQTE chooses the models)                                     |   Low | Typical |  High | Left from $1 at typical |
| ------------------------------------------------------------------------------- | ----: | ------: | ----: | ----------------------: |
| Today's defaults: two Deepgram streams, Haiku cues and live list, Opus notes    | $0.27 |   $0.84 | $2.36 |                  +$0.16 |
| Deepgram gates never close, promotional rate, Haiku cues, live list and notes   | $0.90 |   $1.06 | $1.61 |                  −$0.06 |
| Deepgram gated, talk-dense share measured ($0.44), Haiku cues, live list, notes | $0.52 |   $0.68 | $1.23 |                  +$0.32 |
| ElevenLabs Scribe v2 Realtime, two streams, Haiku cues, live list and notes     | $0.52 |   $0.68 | $1.23 |                  +$0.32 |
| Deepgram gates never close, regular rate, Haiku cues, live list and notes       | $1.24 |   $1.41 | $1.95 |                  −$0.41 |

Each row fixes the transcription cost except the first, which uses the three transcription cases from the table above. The low, typical and high columns then add the same cue, live list and Ask cases as that table, with Haiku notes at about $0.004 per meeting (up to $0.01 at the output maximum). The ElevenLabs row has not been validated for compatibility or transcript quality. Card fees of about 2.9% + $0.30 per top-up (about 6% of a $10 top-up, 3.5% of a $50 one) come out of what is left. So does support.

Since Deepgram bills only gated audio (measured 7 December), a typical hour with today's defaults costs about $0.84 and leaves about $0.16 of $1, before card fees and support; transcription is about 52% of it, and Haiku notes would leave $0.16 more. The margin rests on the billed share: where background noise keeps the gates open, an hour costs what the "gates never close" rows show, which is now a loss at both Deepgram rates. A Pro build would also need server-side metering and a per-hour ceiling, since the app does not record spend per session today and has no per-session cap. For comparison, a $14-per-month notes subscription equals 14 meeting hours a month at $1 per hour.

## Operating costs

- **Inference in the app:** per-stream transcription and per-token cue decisions are core operating costs under the own-key alpha. The per-hour figures above multiply measured request rates by lab costs per call. Two short fictional live sessions measured the transcription bill and the cue cost at the app's cadence (7 December); a real meeting hour's bill is still unmeasured. Pro (above) needs a separate operating model ([cloud providers](product-readiness.md#cloud-providers-for-a-shipped-product)).
- **Inference in development:** the [cue lab](claude-cue-lab.md) has separately selected subscription and paid API paths. Subscription allowance is not an API budget or a production distribution entitlement. Paid development calls require explicit owner approval and a cumulative cap; no provider calls run in CI/tests.
- **Hosting:** none for app delivery today; see above. The public concept site is a separate repository with its own hosting and domain, outside this estimate.
- **Signing and notarization:** needs a paid annual Apple Developer Program membership. On 10 December 2026 the owner deferred Developer ID signing and notarization until the app is ready for other people, so there is no signing cost today; it returns before anyone else installs the app. Signed updates also need an update-signing key whose custody (where it is kept, who can use it, and how it is recovered) must be decided before the first signed release.
- **Telemetry:** none, by design ([privacy](../PRIVACY.md)). Usage and failure rates must therefore come from opt-in reports or support conversations, not automatic collection.

## Support effort

Not measured: no completed pilot support dataset is recorded here. The likely first topics, from the features most dependent on each person's setup, are microphone permission, provider setup (keys, the session approval and network access), and companion placement on different displays and meeting apps. A pilot should record, per participant: setup time, the issues raised and their topics, and time spent resolving them. Those numbers, not guesses, should set support capacity.

## When more infrastructure would be justified

Record the evidence first, as the [product readiness plan](product-readiness.md#production-and-scaling-approach) requires. Signals that would justify a change:

- **Provider failures or rate limits** for a noticeable share of sessions: clear per-session messages and caps first, then revisit the operating model ([cloud providers](product-readiness.md#cloud-providers-for-a-shipped-product)).
- **Update traffic or failed updates** becoming a support topic: consider delta updates or a dedicated update host.
- **Support volume** beyond what the owner can answer within a stated response time: a help page and a structured issue template first, then a support channel.
- **Hosted features** such as shared sessions or hosted inference: each needs its own data boundary, cost model, and decision; none is planned.

## Follow-up

- Measure signed/notarized arm64 packages and universal builds when signing resumes; the [release path](release-path.md#remaining-steps-in-order) lists the steps that produce them.
