# Operating estimates

Status: artifact evidence updated 30 November 2026 for the source delivered through PR #519; provider prices rechecked 6 December 2026 (one row unverified, marked below); cue request rates and costs per call measured on saved sessions and lab replays up to 6 December 2026. Historical artifact measurements retain their original dates. It separates what was measured from what is estimated or still unknown. It is planning input for the [product readiness plan](product-readiness.md#production-and-scaling-approach), not a budget or a commitment. Nothing here is a current call to download.

## Measured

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

Prices rechecked against the provider pages on **6 December 2026** (first recorded 27 November 2026), USD before tax, using public first-party API rates. One row could not be rechecked: the Google page did not show Gemini 2.5 Flash, so that row keeps its 27 November figures and is marked unverified. These are planning inputs, not quotes, account access checks or billing receipts. Alpha users pay their chosen transcription and cue providers through their own keys; there is no TalkQTE-run inference server. Free credits, subscription allowances, negotiated discounts, batch discounts, tools, generation of synthetic voices and support are excluded. Model availability, region/tier and price changes need rechecking before dispatch, release or any pricing decision.

### Transcription: two streams per meeting hour is the expected case

Source uses Nova-3 with `diarize=true` and `mip_opt_out=true` ([request contract](../src-tauri/src/transcription/deepgram.rs)). [Deepgram pricing](https://deepgram.com/pricing) (checked 6 December) lists promotional Pay-as-you-go streaming rates of $0.0048/minute monolingual or $0.0058 multilingual, plus $0.0020/minute for speaker diarization. The page labels these "Promo pricing" with no end date. Its [MIP pricing update](https://developers.deepgram.com/changelog/2026/3/5) still states that opt-out does not change listed rates. Do not budget from the base transcription price alone.

| Assumed Nova-3 configuration | One stream, 60 audio minutes | Two streams, 60 audio minutes each |
| ---------------------------- | ---------------------------: | ---------------------------------: |
| Monolingual + diarization    |                       $0.408 |                             $0.816 |
| Multilingual + diarization   |                       $0.468 |                             $0.936 |

These are derived totals: `sum(stream minutes) × (base rate + diarization rate)`. The microphone and the meeting's system audio are separate streams. In the 20 sessions saved in the installed app from 25 November to 5 December (334.9 wall minutes), 331.4 minutes used both sources. So **120 billable audio minutes per wall-clock hour is the expected case**, not the worst case. The regular rates the promotion replaces are $0.0077/$0.0092 per minute. With diarization that is $1.164 (monolingual) or $1.344 (multilingual) for two streams over one hour.

A local silence gate ([`vad.rs`](../src-tauri/src/transcription/vad.rs)) sends KeepAlive messages instead of audio while a stream is quiet. **Whether Deepgram bills the gated silence has not been verified.** If it bills only the audio the gate lets through, a typical meeting hour could cost about half the two-stream figure (about $0.41 at the promotional English rate). Until a usage-console reading for a known session settles it, count all transmitted time, as the [transcription cost evaluation](transcription-cost-evaluation.md#official-rates-and-billing-boundaries) does. Reconnects and Stop's bounded drain can also change submitted duration.

The alternate adapter selects `scribe_v2_realtime`. [ElevenLabs API pricing](https://elevenlabs.io/pricing/api) (checked 6 December) still lists Scribe v2 Realtime at $0.22/audio hour, so two fully submitted streams would be $0.44 before optional features and tax. It has no local silence gate. Account terms, actual metering and compatibility need separate validation; this is not a recommendation to switch providers.

### Cues: measured request rates and cost per call

The app sends a cue request as the transcript grows, at most one every 2 seconds, and every request counts, including the quiet replies that show nothing. These are the app's curated Anthropic choices and the default OpenAI/Gemini text choices ([source table](../src-tauri/src/llm_provider.rs)); a configured model ID does not prove current provider availability.

**Request rate, measured on real sessions:** 8 saved sessions that record cue outcomes (212.5 minutes, one person's meetings) dispatched 2,071 requests, about **585 per hour**. The rate per session ranged from **83 to 1,259 per hour**, depending on how much was said. Lab replays of real transcripts (round 18: 34 runs, 12.62 replayed hours) made 7,414 Haiku 5.5 calls, **588 per hour**. The app does not save spend or token counts with a session, so the cost of a real session is its request count multiplied by the cost per call measured in the lab.

**Cost per call, measured in lab replays** (estimated from recorded token usage at list rates, not invoices). Round 18 averaged 1,366 uncached input tokens, 2,591 cache-read tokens (the system prompt) and 277 output tokens per Haiku call: about 302 µ$ per call (p90 467 µ$, maximum 902 µ$).

| Cue model                                 | Input | Output | Cue cost per meeting hour                                                |
| ----------------------------------------- | ----: | -----: | ------------------------------------------------------------------------ |
| Claude Haiku 5.5, prompts ≤100,000 tokens | $0.10 |  $0.50 | **$0.18** measured (round 18); $0.11 across all 594 replayed Haiku hours |
| Claude Sonnet 5.5                         | $2.00 | $10.00 | **$1.20** measured (17 runs, 9.6 replayed hours)                         |
| Claude Opus 5.5                           | $4.00 | $20.00 | **$3.04** measured (2 runs only; too few to rely on)                     |
| GPT-5 mini                                | $0.25 |  $2.00 | about $0.56, estimated from the round 18 request shape; not measured     |
| Gemini 2.5 Flash, text input (unverified) | $0.30 |  $2.50 | about $0.76, estimated from the round 18 request shape; not measured     |

The Anthropic rates and the GPT-5 mini rates were rechecked on 6 December and are unchanged. Haiku prompts over 100,000 tokens are billed at $0.50/$2.50, and the prompt length includes cache reads. The two estimated rows apply each provider's own cached-input rate to the round 18 token counts and assume the same cache hits; they leave out reasoning tokens.

References: [Anthropic pricing](https://platform.claude.com/docs/en/about-claude/pricing), [official OpenAI GPT-5 mini rates](https://developers.openai.com/api/docs/models/gpt-5-mini), [Google Gemini pricing](https://aistudio.google.com/docs/pricing#gemini-2.5-flash). OpenAI marks GPT-5 mini deprecated (no shutdown date shown on 6 December). On 27 November, Google marked Gemini 2.5 Flash deprecated and said its requests would route to Gemini 3.5 Flash-Lite from 1 December 2026. That date has passed, and the source still sends `gemini-2.5-flash` at $0.30/$2.50. On 6 December the Google pricing page no longer showed Gemini 2.5 Flash, so its price, deprecation and routing could not be rechecked. The same page lists Gemini 3.5 Flash-Lite at $0.30 input and $2.50 output, including thinking tokens, so the routed rates match the row above. Model selection and response compatibility still need review.

The measured request rate comes from one person's meetings (8 sessions, 3.5 hours) and is not representative of other users. Replays use the same request as the app but are not live sessions. Quiet, rejected or failed work may still incur provider usage; the number of displayed cues is not the request count.

### Meeting notes and Ask

**Notes** are one request per meeting, made when someone asks for them. The default notes model is **Claude Opus 5.5** at medium effort ([`meeting_notes.rs`](../src-tauri/src/meeting_notes.rs)). The app's own estimate is 3,000 output tokens (16,000 maximum), with a $1 worst-case estimate per request. An hour's transcript is about 26,000 input tokens, so an hour-long meeting costs about **$0.16** for notes, and up to about $0.42 at the output maximum. The same notes on Haiku 5.5 would cost about $0.004. No real notes request has been measured, and how often people ask for notes is unknown.

**Ask** answers a question from the transcript and uses the cue model ([`meeting_qa.rs`](../src-tauri/src/meeting_qa.rs)), with at most 1,200 output tokens. Over an hour's transcript a question costs about **$0.003** on Haiku 5.5 or about $0.06 on Sonnet 5.5. Its estimate is capped at $1 per question and $5 per session. How often people use Ask is unknown.

### Live list

The quiet live list is off by default; it costs nothing unless turned on in Settings (own-key sessions only). When on, it makes about one extra request a minute, plus one at Stop, to the same cue provider and model. In pre-registered lab rounds replaying recorded meetings with Claude Haiku 5.5 at a 60-second cadence, the prompt this build uses cost **$0.033 per meeting hour** in round 2 and $0.029 in round 3 (6 December 2026; round 1's shorter prompt was $0.023). Those are lab estimates on replayed meetings, not billing measurements, and the totals below do not include the list; other models scale it by their rates above. The session's usage line counts list updates separately from cue requests.

### Total per meeting hour with today's defaults

Two Deepgram streams, Haiku 5.5 cues and Opus 5.5 notes. These are estimates built from the figures above, not measured bills.

| Case    | Transcription | Cues | Notes |  Ask |     Total |
| ------- | ------------: | ---: | ----: | ---: | --------: |
| Low     |          0.41 | 0.05 |     0 |    0 | **$0.46** |
| Typical |          0.82 | 0.18 |  0.16 | 0.01 | **$1.17** |
| High    |          1.16 | 0.59 |  0.42 | 0.03 | **$2.20** |

Low assumes Deepgram bills only gated audio (unverified), about 300 requests per hour at 180 µ$ each, and no notes or Ask. Typical assumes two full streams at the promotional rate, about 600 requests per hour at 300 µ$ each, one hour-long meeting's notes and a few questions. High assumes the regular Deepgram rate, the busiest real session's 1,260 requests per hour at the p90 cost per call, the notes output maximum and ten questions. Multilingual transcription with Sonnet cues comes to about $5 per hour. Payment fees, tax, retries, reconnects and billed failures are excluded.

### Lab evidence is replayed, not live

The cue lab's cumulative token-priced estimate on 6 December 2026 is about **$96.47** across 2,036 recorded runs, including judging and design rounds that are not cue-cost measurements. It is an estimate from recorded usage, not an invoice. The cost per hour above comes from replay runs with receipts (594 replayed Haiku hours at $0.106 per hour; the middle 80% of runs fell between $0.051 and $0.175). Replays use the app's request, but they are not live sessions: they do not include live transcription, reconnects or real speaking patterns. No paid call was made for this documentation update.

Next measurements, each needing owner approval: one Deepgram usage-console reading of billed minutes for a known two-stream session, to settle whether gated silence is billed; the app saving each session's cue request count, token totals and estimated spend (counts only), so that real cost per hour can be read directly; and one measured notes request on an hour-long fictional transcript, for both Opus and Haiku.

## Pro (planned): what $1 per meeting hour would cover

Pro is planned as pay-as-you-go with prepaid top-ups (owner decision, 24 November 2026), with TalkQTE choosing and paying for the providers. **No price is set.** About $1 per meeting hour has been discussed. The figures below are estimates built from the measured rates and the 6 December prices above, not quotes.

| Pro assumption (TalkQTE chooses the models)                        |   Low | Typical |  High |   Left from $1 at typical |
| ------------------------------------------------------------------ | ----: | ------: | ----: | ------------------------: |
| Today's defaults: two Deepgram streams, Haiku cues, Opus notes     | $0.46 |   $1.17 | $2.20 |             −$0.17 (loss) |
| Two Deepgram streams at the promotional rate, Haiku cues and notes | $0.87 |   $1.01 | $1.45 | about −$0.01 (break-even) |
| Deepgram bills gated audio only (unverified), Haiku cues and notes | $0.46 |   $0.60 | $1.04 |                    +$0.40 |
| ElevenLabs Scribe v2 Realtime, two streams, Haiku cues and notes   | $0.49 |   $0.63 | $1.07 |                    +$0.37 |
| Deepgram regular rate, two streams, Haiku cues and notes           | $1.21 |   $1.35 | $1.79 |                    −$0.35 |

Each row fixes the transcription cost except the first, which uses the three transcription cases from the table above. The low, typical and high columns then add the same cue and Ask cases as that table, with Haiku notes at about $0.004 per meeting (up to $0.01 at the output maximum). The ElevenLabs row has not been validated for compatibility or transcript quality. Card fees of about 2.9% + $0.30 per top-up (about 6% of a $10 top-up, 3.5% of a $50 one) come out of what is left. So does support.

At $1 per meeting hour, the price covers typical costs only with Haiku notes **and** either gated-audio billing or a cheaper speech provider. With today's defaults, a typical hour loses money; about 70% of its cost is the two Deepgram streams. A Pro build would also need server-side metering and a per-hour ceiling, since the app does not record spend per session today. For comparison, a $14-per-month notes subscription equals 14 meeting hours a month at $1 per hour.

## Operating costs

- **Inference in the app:** per-stream transcription and per-token cue decisions are core operating costs under the own-key alpha. The per-hour figures above multiply measured request rates by lab costs per call; they do not replace a measured bill for a live session. Pro (above) needs a separate operating model ([cloud providers](product-readiness.md#cloud-providers-for-a-shipped-product)).
- **Inference in development:** the [cue lab](claude-cue-lab.md) has separately selected subscription and paid API paths. Subscription allowance is not an API budget or a production distribution entitlement. Paid development calls require explicit owner approval and a cumulative cap; no provider calls run in CI/tests.
- **Hosting:** none for app delivery today; see above. The public concept site is a separate repository with its own hosting and domain, outside this estimate.
- **Signing and notarization:** needs a paid annual Apple Developer Program membership, an owner decision that is not yet made. Signed updates also need an update-signing key whose custody (where it is kept, who can use it, and how it is recovered) must be decided before the first signed release.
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

- Measure signed/notarized arm64 packages and universal builds when signing is decided; the [release path](release-path.md#remaining-steps-in-order) lists the steps that produce them.
