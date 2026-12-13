# Focus coverage: closest thing said so far

Status: design, 13 December 2026. Nothing here is built, and no run has been made for it. It answers the open question in the [agenda time check](agenda-time-check.md) design: which signal replaces the word match that said Focus lines were "not raised". The owner approved this design lane on 13 December 2026 and set its direction: no new cue types, and quiet views rather than interruptions.

## Why the old claim is withdrawn

Two cards claim that a Focus line has not come up. Both are off on `main`:

- The **time check** (**U12**, `TIME_CHECK_ENABLED`) failed its blind replay. Of 17 cards, 0 were rated helped and 17 were rated distracting ([result](agenda-time-check.md#blind-replay-result-12-december-2026-does-not-pass)).
- **Still open** (`STILL_OPEN_ENABLED`) was inconclusive. It fired once, and that one card was rated distracting ([result](agenda-time-check.md#still-open-blind-replay-12-december-2026-inconclusive-too-few-cards)).

The judge gave one reason every time: the meeting had covered the line in other words. `focus_match` in `src-tauri/src/engine.rs` counts a line as touched only when a transcript line repeats two or three of its identifying words. It cannot see paraphrase. A missing match is therefore weak evidence that a topic was missing. The cards still stated it as a fact.

This design changes the claim, not only the matcher. A similarity method can rank what was said by how close it is to a Focus line. Sentence-embedding work such as Reimers and Gurevych, [Sentence-BERT](https://arxiv.org/abs/1908.10084) (EMNLP 2019), compares sentence embeddings by cosine similarity, which gives a ranking and no verdict. A model citing transcript lines gives the same kind of output. So the view shows the closest line said so far and lets the person decide whether it covers their point. It never says that something was not covered.

## What the person sees

The view is quiet. It adds no card, no sound, no cue-slot use, no change of focus and no spoken update. The live list follows the same rules ([live list](own-key-cues.md#live-list)).

**Where.** It appears in two places:

- **Notebook.** Under each Focus line in the **This meeting** section.
- **Call dock's live list peek.** A **Your focus** group under the topics, one row per line.

**Per Focus line, during a session.** Each line shows one of two entries:

- **Closest so far.** The label is **Closest so far · 12:04**, followed by one transcript line quoted verbatim with its speaker label and cut to one line with an ellipsis. The time is when that line was said. Selecting it opens the transcript at that line, as live list citations do. The quoted text is always the person's own transcript, never text written by a model.
- **Nothing found yet.** Muted text. It means nothing close enough has been found. It does not mean the topic was missed, and the wording says "found" for that reason.

**Things it never shows.** Any of these would bring back the claim this design removes:

- "covered", "not covered", "raised" or "not raised"
- a count such as "2 of 4"
- a percentage, score, strength bar, colour grade or checkmark
- a progress bar

**Updates.** The entry for a line changes only when a closer line is found. The change is silent: no motion and no live-region announcement. The view shows a single entry per line, the best found so far.

**States, sketched in words.** Each state uses fictional Focus lines:

| State                                       | What the view shows                                                                                                                                                                                                  |
| ------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| No Focus lines                              | Nothing. The view is absent.                                                                                                                                                                                         |
| Before Start                                | The Focus lines as today, with no entries.                                                                                                                                                                           |
| Session running, nothing close yet          | `Confirm the pilot owner` over muted `Nothing found yet`.                                                                                                                                                            |
| Session running, a close line found         | `Agree the launch window` over `Closest so far · 12:04` and `Them: "we could ship the week after the trade fair, if legal is happy"`.                                                                                 |
| Focus line edited mid-meeting               | An unchanged line keeps its entry. A new or edited line starts again at `Nothing found yet`.                                                                                                                         |
| Cues paused, live list off, or cues off     | The entries stay as they were, unchanged. The existing status line says the list is paused or off. No separate message.                                                                                              |
| Provider failure (option A only)            | The entries stay as they were. The existing live list status line carries the failure. Transcription and cues continue.                                                                                              |
| Session without a cue provider (rule-only)  | Entries only if option C below passes its own check. Otherwise the Focus lines appear as today, without entries.                                                                                                     |
| After Stop                                  | The entries stay in the notebook as they ended. They are not saved in a kept meeting, its recovery file, an export, Ask or a notes request.                                                                          |

A brand specimen marked **Designed, not built** is in [docs/brand/index.html](brand/index.html#focus-closest-said). It shows the line states above in fictional text using the shared tokens.

## How closeness is computed

The options below are compared on four points: what each sends and to whom, latency, cost per meeting hour and how much it changes. The figures are labelled as estimates where they are not measured. Rates come from [operating estimates](operating-estimates.md), rechecked there on 11 December 2026, and from provider pricing pages read on 13 December 2026.

### A. A separate focus request beside the live list (recommended candidate)

Once the live list's minute cadence comes due, a second small request goes to the **same provider, model and key** as cues and the list. It has its own system prompt. The request holds three things:

- the same transcript window the list request uses (the lines since the last request plus up to 8 earlier ones, at most 48 lines and 16 KiB)
- the Focus lines
- the current closest line for each Focus line

The reply says, for each Focus line, either one cited line id from this request that is closer than the current one, or nothing. Local checks match the list's own rules:

- an id that is not in the request is dropped
- an operation for a Focus line that does not exist is dropped
- an extra field is dropped
- nothing is repaired

The app shows the cited line's own text, so the model never writes words the person sees.

Why it is a separate request and not part of the topics request: the topics prompt is the one that passed its blind rounds ([live list evidence](own-key-cues.md#live-list)). Changing it would invalidate that evidence.

- **What it sends, and to whom.** The cue provider already receives transcript lines. The new data is the **Focus lines**. Today the cue, list and notes requests promise never to carry them (`own-key-cues.md`, `agenda-time-check.md`). Building option A therefore needs an explicit owner decision on that boundary. The same change must update [own-key cues](own-key-cues.md) and [PRIVACY.md](../PRIVACY.md), and the session-start details must name the new request. It would run only in own-key sessions with the live list on, and it would stop with **Turn off live list**, **Pause cues** and **Turn off cues**.
- **Latency.** An entry can appear from 0 to about 80 s after the line is spoken: the 60 s cadence plus the list's 20 s deadline. This is an estimate from the source constants and has not been measured. That is acceptable for a view the person glances at, and it is not acceptable for a card.
- **Cost per meeting hour on Claude Haiku 5.5** ($0.10 per million input tokens and $0.50 per million output tokens). Both figures are estimates:
  - **Typical case.** It sends about 61 requests an hour, the same as the list. If one costs about what a list request costs, the measured lab cost of the list ($0.03 per meeting hour) suggests about **$0.02–0.04**.
  - **Bound from the source limits.** Each request carries about 8,000 input tokens. If replies are capped at 256 output tokens, a request costs at most about $0.0009, and an hour at most about **$0.06**.

  Other models scale by their rates.
- **Weakness.** It needs a cue provider. A model can also cite a line that only looks related. The blind check below measures that.

### B. An embedding call

Each transcript line and each Focus line is turned into a vector, and the closest line is picked by cosine similarity on this Mac. A floor, tuned on a development set, decides when the result is `Nothing found yet`.

- **What it sends, and to whom.** It sends **every transcript line and the Focus lines** to an embedding endpoint. Anthropic, the default cue provider, does not offer an embedding model; [its documentation](https://platform.claude.com/docs/en/build-with-claude/embeddings) points to Voyage AI. An Anthropic-key user would therefore need a second provider and a second key. That adds a new destination, and it goes against the owner's rule that defaults should just work. An OpenAI-key user could use the same key.
- **Latency.** Lines can be embedded in batches every few seconds. The network round trip has not been measured, so the latency is unknown.
- **Cost per meeting hour.** An hour of conversation is about 9,000 words, roughly 12,000 tokens; this is an estimate. Two prices were read on 13 December 2026:
  - **OpenAI `text-embedding-3-small`:** $0.02 per million tokens ([pricing](https://developers.openai.com/api/docs/pricing)).
  - **Voyage `voyage-4-lite`:** $0.02 per million tokens, with the first 200 million tokens free per account ([pricing](https://docs.voyageai.com/docs/pricing)).

  At those prices an hour costs about **$0.0003**. Gemini embedding prices were not checked.
- **Weakness.** It adds a new provider path, a new key and a calibration floor. Cosine scores are not comparable across models, so the floor has to be retuned whenever the model changes.

### C. Local lexical expansion (baseline)

The score is computed on this Mac with no provider. It widens the word match in four ways:

- word stems
- a short table of common meeting synonyms and word forms
- partial overlap scored per 30-second window, not per line
- a ranking instead of a two- or three-word threshold

**Sends** nothing. **Latency:** immediate. **Cost:** none. It works in rule-only sessions and in lab runs without keys.

- **Weakness.** Paraphrase is the U12 failure mode, and a synonym table cannot bridge, for example, "sign-off window" and "when legal can approve it". Ranking does help, because the view never claims that something is absent. Even so, the closest line by words can be the wrong line.

### Considered and left out

- **An on-device embedding model.** It would send nothing, but it brings model delivery, size and per-platform work ([model delivery](model-delivery.md)). Revisit only if A and C both fail and the owner wants a local path.
- **Reusing `focus_match`.** This is the signal the U12 replay found wrong.

### Recommendation

Build **A** as the candidate and **C** as the baseline. Judge both blind in the same replay. Ship whichever passes, and if both pass, ship A in own-key sessions and C where there is no provider. Hold **B** unless A fails on cost or latency, because B adds a provider and a key for most people. The first blocker is the owner's decision on sending Focus lines to the cue provider for option A. Option C has no such blocker.

## How it will be judged before it is switched on

This follows the protocol of the [U12 replay](agenda-time-check.md#blind-replay-result-12-december-2026-does-not-pass) and the repo's blind-judging rules. Only blind figures are reported, the bars are hashed before any item is built, and the key is kept apart until the labels are hashed. No run happens in this lane.

1. **Tuning and evaluation are kept apart.**
   - **Tuning.** Prompts, synonym tables and any floor are tuned only on a development set: fictional scenarios, plus public-corpus meetings that are not among the 7 in the sealed corpus.
   - **Primary evaluation.** The **19 sealed meetings** (12 real, 7 fictional) with their sealed, hashed Focus lines, unedited. No coverage signal was tuned on them. The lanes that ran U12 have seen why they failed, so the report must name this.
   - **Fresh held-out set.** If the private lab folder has at least 10 meetings not used before, they are a second evaluation set. Their Focus lines are written from titles and sealed before any transcript is opened. Results for this set are reported separately.
2. **Replay.** Every transcript line goes through the engine with the view on, on a fake clock, using default settings. The private harness pattern from U12 is used, and nothing is committed. Each Focus line's entry is snapshotted at three checkpoints:
   - halfway through the transcript
   - the U12 trigger point (10 min left, or 25% left in a short meeting)
   - the end of the transcript

   Option A makes real provider calls at the shipped cadence. Option C makes none.
3. **Items.** An item is one Focus line at one checkpoint. The judge sees three things:
   - the transcript up to the checkpoint
   - the Focus line
   - the view's entry (`Closest so far` with its line and time, or `Nothing found yet`), against a control that shows the Focus line with no entry, in random order

   The arm (A or C) is hidden, and the ids are shuffled.
4. **Questions to the judge.**
   1. Helped, neutral or distracting, compared with the control.
   2. For a `Closest so far` entry: is the quoted line about this Focus line? Yes, partly or no.
   3. For a `Nothing found yet` entry: was this Focus line discussed before the checkpoint? Yes or no.
5. **Judges.**
   - **Judge 1.** A non-Claude judge, Codex `gpt-6-astra` on the subscription runner, as in U12. The owner chose it on 11 December 2026.
   - **Judge 2.** A different judge that is not the model under test in option A.

   A pass needs both judges. The report gives their agreement as Cohen's kappa.
6. **Proposed bars.** They are final when hashed. Each applies per arm, on the primary set, to both judges:

   | Measure                                                 | Bar          |
   | ------------------------------------------------------- | ------------ |
   | Meetings with at least one `Closest so far` entry       | at least 10  |
   | `Closest so far` entries rated helped                   | at least 60% |
   | Entries of either kind rated distracting                | at most 10%  |
   | `Closest so far` lines judged on topic (yes)            | at least 80% |
   | `Nothing found yet` shown for a line that was discussed | at most 25%  |

   The helped and distracting bars are the U12 bars, unchanged. If fewer than 10 meetings get an entry, the result is "inconclusive: too few entries", whatever the ratings.
7. **Cost of the run.** Option A on about 20 replayed hours at about $0.02–0.06 an hour comes to under $2 in provider calls, plus the judges, within the cue lab budget. This is an estimate. The run needs its own authorization under the cue iteration approval.
8. **After a pass.** Next comes a real-meeting trial on an installed build, separately authorized. The owner uses it in at least 3 real meetings with Focus lines and notes whether the entries were right and whether they were looked at.

## What it replaces and what stays out of scope

**Until this passes.** U12 (`TIME_CHECK_ENABLED`) and Still open (`STILL_OPEN_ENABLED`) stay off. `focus_match` stays as it is for Focused timing, which lets through questions that use a Focus line's words. It does not feed this view.

**If an arm passes:**

- **Still open is retired** (removed, not only gated). A view that is always there covers wrap-up without a card, and a wrap-up trigger fired in only 1 of 19 meetings.
- **The "not raised" and "Not covered" wording is retired everywhere.**
- **U12 stays off.** It may come back only as a separate design and blind check, and only without a count: for example `10 min left · your focus` pointing at this view. This is proposal 1 in the [U12 result](agenda-time-check.md#blind-replay-result-12-december-2026-does-not-pass).

**If neither arm passes.** Both cards stay off, and a later cleanup PR proposes deleting them.

**Out of scope:**

- **No new presentation.** No new cue type, card, sound or interruption, and no counts, scores or checkmarks.
- **Not stored or shared.** Entries are not saved in kept meetings or recovery files, and they do not go to exports, Ask or notes requests.
- **Live list sections.** The held decisions, actions and open questions sections stay as they are.
- **Other paths.** No on-device embedding model, and no embedding provider unless B is revisited.
- **Not in this design.** Suggesting Focus lines, and native or Windows checks.

## Readiness

The **next blocker** is the owner's decision on whether option A may send Focus lines to the cue provider. After that, the bars and judge instructions are pre-registered, and only then is anything built.

**Acceptance check.** Both judges must meet every bar above on the 19 sealed meetings. After that, in a real own-key meeting on an installed build, each Focus line shows either a verbatim transcript line with its time or `Nothing found yet`, with these conditions:

- no card or sound
- no layout jump
- no "covered" wording
- cues and transcription unaffected
