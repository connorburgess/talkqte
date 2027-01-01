# Focus coverage: closest thing said so far

**The revised design failed the [fresh public replay](#fresh-public-replay-15-december-2026) on 15 December 2026.** The closest-line view remains unbuilt. The [agenda time check](agenda-time-check.md) and Still open stay off. The owner set the direction on 13 December 2026 to avoid new cue types and favor quiet views.

## Owner decision, 15 December 2026

Close the failed full-match-only experiment and drop “Nothing found yet”. A missing quote cannot tell someone whether the meeting covered a topic. Ask and topics take priority over U12 and Still open. Both cards remain disabled.

The owner approved only a free offline comparison on invented examples. No provider calls or tuning against either judge’s labels. Spending on a redesign, using the 16 reserved meetings or making new recordings requires a separate owner decision.

### Offline comparison rules

Fix the rules before writing examples. Use twelve independent fictional checkpoints, three each for paraphrases, fragments, corrections and similar wording about another subject. Give both views the same Focus line and candidate marked partial or absent. These inputs simulate uncertainty, including selection errors. No matcher runs.

- **Bare line** shows just the Focus line.
- **Qualified quote** adds “Possible match” and the exact candidate if present. An absent candidate leaves the line alone. Neither view carries a previous quote forward or makes a negative claim.

Mark whether the topic came up from the whole exchange. Count a miss for every discussed topic without a relevant, current quote, even if the view stays silent. A quote must identify the right subject and address the requested action in its own words. A withdrawn statement is stale. Count a wrong or stale quote as an error even with the qualifier.

To advance, the qualified view must miss fewer discussions overall, reduce misses for both paraphrases and fragments, show zero wrong or stale quotes and make zero claims that a topic was absent. A failure rules out this display rule. A pass would establish only that it handled these examples.

### Offline comparison results

**Adding “Possible match” to every partial quote failed.** It recovered four discussions but showed two withdrawn statements and two quotes about the wrong subject. A qualifier alone cannot protect against a poor selection.

Each row starts a new exchange. Read the candidate first, then any later speech. For a dash in the candidate column, the exchange appears entirely in the next column. The bare view shows only the first column. The qualified view adds “Possible match” and the candidate exactly as written, even when later words make it stale.

| Focus line                      | Group         | Candidate                            | Later speech                                     | Discussed | Quote assessment |
| ------------------------------- | ------------- | ------------------------------------ | ------------------------------------------------ | --------- | ---------------- |
| Choose the venue                | Paraphrase    | Let's hold the event at the library. | —                                                | Yes       | Current          |
| Assign the invitation writer    | Paraphrase    | Jo will draft the invites.           | —                                                | Yes       | Current          |
| Set the ticket price            | Paraphrase    | —                                    | Entry will cost five dollars.                    | Yes       | Absent           |
| Pick a rehearsal date           | Fragment      | Rehearsal on Friday…                 | …if the hall is free.                            | Yes       | Current          |
| Choose a printer for the flyers | Fragment      | For the flyers, let's use…           | …Oak Street Press.                               | Yes       | Current          |
| Assign the door shift           | Fragment      | —                                    | Who can cover… / …the door at six?               | Yes       | Absent           |
| Pick a room                     | Correction    | Use the blue room.                   | Scratch that. Use the green room.                | Yes       | Stale            |
| Set the opening time            | Correction    | Open at ten.                         | No, we open at noon.                             | Yes       | Stale            |
| Assign the lighting desk        | Correction    | —                                    | Pat has lights. / Sorry, Lee has lights instead. | Yes       | Absent           |
| Approve the stage budget        | Other subject | We approved the catering budget.     | —                                                | No        | Wrong            |
| Set the rehearsal deadline      | Other subject | The poster deadline is Monday.       | —                                                | No        | Wrong            |
| Choose a bus route              | Other subject | —                                    | Let's take the riverside bike route.             | No        | Absent           |

| Group          | Discussed | Bare misses | Qualified misses | Wrong or stale quotes |
| -------------- | --------: | ----------: | ---------------: | --------------------: |
| Paraphrases    |         3 |           3 |                1 |                     0 |
| Fragments      |         3 |           3 |                1 |                     0 |
| Corrections    |         3 |           3 |                3 |                     2 |
| Other subjects |         0 |           0 |                0 |                     2 |
| Total          |         9 |           9 |                5 |                     4 |

Neither view claimed a topic was absent. The two current fragments show the action under discussion without establishing the final answer. The bare line avoids misleading quotes but supplies no evidence in any of the nine discussions. These deliberately constructed cases expose failure modes. They cannot estimate how often a matcher would produce these inputs or how helpful people would find the views.

## Historical design and evidence

The design and specimen below document what was tested. They include the retired empty state.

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

| State                                      | What the view shows                                                                                                                           |
| ------------------------------------------ | --------------------------------------------------------------------------------------------------------------------------------------------- |
| No Focus lines                             | Nothing. The view is absent.                                                                                                                  |
| Before Start                               | The Focus lines as today, with no entries.                                                                                                    |
| Session running, nothing close yet         | `Confirm the pilot owner` over muted `Nothing found yet`.                                                                                     |
| Session running, a close line found        | `Agree the launch window` over `Closest so far · 12:04` and `Them: "we could ship the week after the trade fair, if legal is happy"`.         |
| Focus line edited mid-meeting              | An unchanged line keeps its entry. A new or edited line starts again at `Nothing found yet`.                                                  |
| Cues paused, live list off, or cues off    | The entries stay as they were, unchanged. The existing status line says the list is paused or off. No separate message.                       |
| Provider failure (option A only)           | The entries stay as they were. The existing live list status line carries the failure. Transcription and cues continue.                       |
| Session without a cue provider (rule-only) | Entries only if option C below passes its own check. Otherwise the Focus lines appear as today, without entries.                              |
| After Stop                                 | The entries stay in the notebook as they ended. They are not stored in a saved meeting, its recovery file, an export, Ask or a notes request. |

A brand specimen marked **Designed, not built** is in [docs/brand/index.html](brand/index.html#focus-closest-said). It shows the line states above in fictional text using the shared tokens.

## How closeness is computed

The options below are compared on four points: what each sends and to whom, latency, cost per meeting hour and how much it changes. The figures are labelled as estimates where they are not measured. Rates come from [operating estimates](operating-estimates.md), rechecked there on 11 December 2026, and from provider pricing pages read on 13 December 2026.

### A. A separate focus request beside the live list (recommended candidate)

Once the live list's minute cadence comes due, a second small request goes to the **same provider, model and key** as cues and the list. It has its own system prompt. The request holds three things:

- the same transcript window the list request uses (the lines since the last request plus up to 8 earlier ones, at most 48 lines and 16 KiB)
- the Focus lines
- the current closest line for each Focus line

In the first replay, the reply specified, for each Focus line, either one cited line id from this request that is closer than the current one, or nothing. The original design used the following local checks.

- an id that is not in the request is dropped
- an operation for a Focus line that does not exist is dropped
- an extra field is dropped
- nothing is repaired

The app shows the cited line's own text, so the model never writes words the person sees.

Why it is a separate request and not part of the topics request: the topics prompt is the one that passed its blind rounds ([live list evidence](own-key-cues.md#live-list)). Changing it would invalidate that evidence.

- **What it sends, and to whom.** The cue provider already receives transcript lines. The new data is the **Focus lines**. Today the cue, list and notes requests promise never to carry them (`own-key-cues.md`, `agenda-time-check.md`). On 14 December 2026 the owner approved sending Focus lines to the selected cue provider for this comparison only. This does not authorize a new destination or any other new data. Before shipping, the implementation must update [own-key cues](own-key-cues.md) and [PRIVACY.md](../PRIVACY.md), and the session-start details must name the new request. It would run only in own-key sessions with the live list on, and it would stop with **Turn off live list**, **Pause cues** and **Turn off cues**.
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

The first replay compared **A** with **C**, the local baseline. Neither passed. Review the [revision to A](#revised-option-a-for-review) before another replay. Keep **B** on hold because it would add a separate destination for most people.

## How it will be judged before it is switched on

This follows the protocol of the [U12 replay](agenda-time-check.md#blind-replay-result-12-december-2026-does-not-pass) and the repo's blind-judging rules. Only blind figures are reported, the bars are hashed before any item is built, and the key is kept apart until the labels are hashed. The run is reported in the next section.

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

## Blind replay result (13 December 2026): neither arm passes

The check followed the section above. Nothing was built in the app and nothing was switched on.

**Method.**

- **Pre-registration.** The bars below (the design's bars, unchanged), the judge instructions, the item format and the analysis were written in the private run folder and hashed before any development run, item or label existed. The pre-registration's SHA-256 is `62959c37807adb12631c97fdb7d399c4950bd766dd29554f5451b8b53e4179a5`. Four deviations were recorded before any item was built: arm A's reply cap went from 256 to 2,048 tokens to match the app's own request, because Haiku 5.5 thinks by default and 80 of 147 development replies hit the lower cap with no answer; Judge 1's deadline went to the runner's maximum of 60 s; the item puts the transcript before the Focus line, so Judge 2 could cache it; and only the four public development meetings were used, because the fictional ones are under a minute long.
- **Development set (tuning only).** Four public meetings outside the sealed set. The arm A prompt and the arm C synonym table, weights and floor were tuned only there, then frozen and hashed before any evaluation call.
- **Primary set.** The 19 sealed meetings of the U12 check (12 real, 7 fictional role-play), with their sealed Focus lines and calendar slots, unedited. The lane had not opened these transcripts, but it knew why U12 and Still open failed (meetings covered Focus lines in other words). Real meeting text, titles and names stay in private storage.
- **Fresh held-out set.** 10 fictional role-play meetings from the same public corpus, chosen by seed from meetings never converted or used in any earlier run. Their Focus lines were written from the meeting's phase only and sealed before any transcript was converted. There was no unused real meeting, so this set has no real meetings.
- **Replay.** A private script, not committed, replayed each transcript on a fake clock. The view is not built, so it was simulated, not run through the engine. Arm A sent one request a minute at the list's cadence, with the list's window limits (lines since the last request plus 8 earlier, at most 48 lines and 16 KiB), to Claude Haiku 5.5 with the app's request shape, and applied the design's local checks. Arm C ran locally with no provider. Arm B stayed held. Entries were snapshotted at halfway, at the U12 trigger point (when it fell inside the transcript) and at the end.
- **Items and judges.** One item per Focus line, checkpoint and arm; an item that both arms produced identically was judged once. There were 591 items with shuffled ids, and each showed the entry against a no-entry control in random order. No arm, model or design names appeared. Judge 1 was Codex `gpt-6-astra` on the subscription runner ($0). Judge 2 was Claude Sonnet 5.5, which is not the model under test. Each judge's labels were hashed before the key was joined. Both judges labelled every item.

**Primary set (19 sealed meetings).** Each cell gives Judge 1 / Judge 2.

| Measure                                               |       Arm A (focus request) | Arm C (lexical baseline) |          Bar |
| ----------------------------------------------------- | --------------------------: | -----------------------: | -----------: |
| Meetings with at least one `Closest so far` entry     |                    19 of 19 |                 15 of 19 |  at least 10 |
| Items (`Closest so far` / `Nothing found yet`)        |                    154 / 44 |                 91 / 107 |            — |
| `Closest so far` rated helped                         | **84.4%** / **63.6%** (met) |   57.1% / 40.7% (missed) | at least 60% |
| Either kind rated distracting                         |      15.2% / 22.7% (missed) |   52.5% / 45.5% (missed) |  at most 10% |
| `Closest so far` line judged on topic (yes)           |      62.3% / 53.2% (missed) |   41.8% / 35.2% (missed) | at least 80% |
| `Nothing found yet` for a line that was discussed     |  **13.6%** / **2.3%** (met) |   61.7% / 37.4% (missed) |  at most 25% |
| No-entry control rated neutral                        |            198 / 180 of 198 |         198 / 178 of 198 |            — |
| Judges' agreement on the entry rating (Cohen's kappa) |                        0.36 |                     0.44 |            — |

**Result.**

- **Arm A: DOES NOT PASS.** It met the meeting-count, helped and nothing-found bars for both judges. It missed distracting (15.2% and 22.7%, bar 10%) and on topic (62.3% and 53.2%, bar 80%) for both judges.
- **Arm C: DOES NOT PASS.** It missed every rating bar for both judges.

The bars were not lowered. Agreement between the judges was fair for arm A (kappa 0.36) and moderate for arm C (0.44), and every miss above holds for both judges.

**Held-out set (10 fresh fictional meetings), reported separately.**

- **Arm A: DOES NOT PASS.** All 10 meetings got an entry. Helped was 95.5% and 76.8%. Distracting was 4.2% (met) and 15.8% (missed). On topic was 75.0% and 72.3%, both missed.
- **Arm C: DOES NOT PASS.** It again missed every rating bar for both judges.

Arm A did better here than on the primary set. That matches a split inside the primary set: arm A was weaker on the 12 real meetings than on the 7 fictional ones. For Judge 1, 24 of 114 real-meeting items were rated distracting against 6 of 84 fictional ones, and 38 of 80 real-meeting lines were judged on topic against 58 of 74 fictional ones. The fictional meetings follow a script with plainly named subjects, while the real ones drift. The fictional held-out set therefore cannot stand in for real meetings.

**Failure kinds.** These were read from the judges' reasons after unblinding. The examples are rewritten as fictional.

- **Arm A, a neighbouring subject.** The line shares a theme with the Focus line but is about something else. For example, under `Agree the event budget and dates` it showed `Them: "the venue finishes its refit next spring"`.
- **Arm A, a better line that never replaced the entry.** Either the meeting dealt with the Focus line more directly later and the entry kept an earlier, weaker line, or a weaker line was picked while a stronger one had already been said. For example, under `Agree who sends the follow-up`, the entry kept `Me: "we should follow up on the survey numbers"` while the call later ended with `Them: "I'll send the summary to everyone on Friday"`.
- **Arm A, no real match, but something shown.** Under a Focus line the meeting never took up, such as `Check the onboarding checklist is done`, it showed `Them: "let me share my screen and walk through the new dashboard"`.
- **Arm C, word overlap.** It showed lines that share words but not the subject. When the meeting used other words, it showed `Nothing found yet`, which is the U12 failure in a quieter form.

**Cost.** Lab API spend was $4.91: Claude Haiku 5.5 for arm A (450 development calls, 744 primary, 350 held-out; $0.61) and Claude Sonnet 5.5 for Judge 2 (591 calls; $4.30). Judge 1 cost $0. This is recorded in the lab ledger. Arm A cost about $0.02–0.03 per replayed meeting hour, which is inside the design's estimate. Its latency was a median 2.7 s and a 90th percentile of 3.9 s on the primary set. No calls failed, and 4 operations were dropped by the local checks.

**What follows.**

- Both cards stay off, and nothing is switched on. Under "If neither arm passes" above, a later cleanup PR may propose deleting U12 and Still open.
- Arm A came closest: its entries were often rated helped, but too many showed a line on the wrong subject. A revised arm A would need a design change shown before it is built, such as letting the model replace an entry from the whole transcript so far, or showing `Nothing found yet` unless a line is clearly about the Focus line. It would then need a blind replay on meetings not used here, because the sealed set has now been used to read these failures.
- Arm B stays held.

**Limitations.**

- The view was simulated by a private script, not run through the engine.
- The Focus lines were written from titles or meeting phase, not by the people in the meetings.
- The held-out set has no real meetings.
- Judge 2 is a Claude model judging a Claude model's output. Judge 1 is not, and on the primary set every bar missed by Judge 2 was also missed by Judge 1.

## Revised option A for review

The first model often found a shared word on the wrong subject. The proposed comparison asks whether the **subject and the specific question or action** match. A line can be relevant without settling the question.

Consider the fictional Focus line `Who will book the rehearsal room?`.

| Transcript line                                | Result                                                    | Reason                                        |
| ---------------------------------------------- | --------------------------------------------------------- | --------------------------------------------- |
| “The rehearsal room has a piano.”              | Nothing found yet                                         | Right room, different topic.                  |
| “Mira will book the train.”                    | Nothing found yet                                         | Right action, different subject.              |
| “Can Mira reserve the rehearsal room?”         | Show the exact question with its time                     | Both match. The question makes no commitment. |
| “Mira booked the rehearsal room this morning.” | Replace the earlier question with this quote and its time | More direct evidence of the booking.          |

**Selection.** Once a minute, compare each current entry with the same bounded window as option A. The response gives the Focus index, a line ID or an explicit `none`, and two flags indicating whether the subject and the action or question match.

- Show a candidate only when both flags are true and its ID resolves to a transcript line in this request. Show the original text and time. The model supplies no display text.
- Include the current quote among the candidates even after it leaves the window. Keep it on a tie if it still qualifies. An explicit correction of the current quote takes precedence over that quote, even when both match the same subject and action. Return `none` only when no candidate qualifies, including the current quote. This clears the entry.
- Keep the previous entry on request failure, truncation, a missing index or an invalid operation. Reject duplicate operations for an index, unknown IDs and inconsistent flags. Check that a reply still belongs to the same session and unchanged Focus line before accepting it.

Local checks verify the response format and citation. The blind judges assess whether the quoted line actually addresses the intended subject and action.

**Scope and cost.** Keep the same request window, cadence and stop controls. No additional call beyond option A, full transcript search, embedding service or web search. Use a compact response for at most five Focus lines within the original 256-token output limit. Check the largest valid response against the chosen tokenizer before the replay. If it does not fit, revise the format and cost estimate before running. Measure actual token use and latency separately from the first replay.

**Before release.** The current app still excludes Focus lines from cue and list requests. A future implementation must explain the separate comparison in session review, name the selected provider and the data sent, and respect the person's processing choice. Verify with a fictional capture of outbound requests that only the approved comparison carries Focus lines, that disabling the list or cues stops it, and that pausing cues prevents new requests. Reconcile [privacy guidance](../PRIVACY.md), [own-key cues](own-key-cues.md) and the session review against that evidence before shipping.

### When the plan changes

Use these fictional cases to review the selection rule before the next blind replay. Start each case separately with the Focus line `Who will book the rehearsal room?` and the current quote at 09:10, “Mira will book the rehearsal room.” Assume a valid comparison that can see both lines.

| Later line at 09:12                                  | Expected quote | Reason                                                      |
| ---------------------------------------------------- | -------------- | ----------------------------------------------------------- |
| “Jo will book the rehearsal room instead of Mira.”   | 09:12          | The booking changed hands.                                  |
| “Mira is no longer booking the rehearsal room.”      | 09:12          | The retraction matters even though it names no replacement. |
| “Jo will book the recording studio instead of Mira.” | 09:10          | The correction concerns another room.                       |
| “Mira will bring the key to the rehearsal room.”     | 09:10          | A different task leaves the booking unchanged.              |
| “Mira will book the rehearsal room.”                 | 09:10          | An exact repeat adds nothing.                               |

Check the displayed line and time together. For the retraction, show the exact words at 09:12. Do not infer a new owner or say that nobody has booked the room. Repeat the case with the old quote outside the recent window but still supplied as the current entry. The expected result stays the same. If the correction itself is absent from the available lines, the comparison cannot establish the current plan.

Keep these examples in development. In the blind replay, have judges flag an outdated quote separately when a visible correction supersedes it. Preserve the original relevance and false-miss checks.

## What it replaces and what stays out of scope

**Until this passes.** U12 (`TIME_CHECK_ENABLED`) and Still open (`STILL_OPEN_ENABLED`) stay off. `focus_match` stays as it is for Focused timing, which lets through questions that use a Focus line's words. It does not feed this view.

**If an arm passes:**

- **Still open is retired** (removed, not only gated). A view that is always there covers wrap-up without a card, and a wrap-up trigger fired in only 1 of 19 meetings.
- **The "not raised" and "Not covered" wording is retired everywhere.**
- **U12 stays off.** It may come back only as a separate design and blind check, and only without a count: for example `10 min left · your focus` pointing at this view. This is proposal 1 in the [U12 result](agenda-time-check.md#blind-replay-result-12-december-2026-does-not-pass).

**If neither arm passes.** Both cards stay off, and a later cleanup PR proposes deleting them.

**Out of scope:**

- **No new presentation.** No new cue type, card, sound or interruption, and no counts, scores or checkmarks.
- **Not stored or shared.** Entries are not saved in saved meetings or recovery files, and they do not go to exports, Ask or notes requests.
- **Live list sections.** The held decisions, actions and open questions sections stay as they are.
- **Other paths.** No on-device embedding model, and no embedding provider unless B is revisited.
- **Not in this design.** Suggesting Focus lines, and native or Windows checks.

## Readiness

Neither arm passed its blind replay on 13 December 2026. The next comparison kept the original thresholds and counted missed discussions alongside wrong-subject quotes. The [fresh replay](#fresh-public-replay-15-december-2026) shows why both matter.

**Acceptance check.** Both judges must meet every bar above. A revised arm must meet them on meetings not used in the 13 December replay, including real meetings. After that, in a real own-key meeting on an installed build, each Focus line shows either a verbatim transcript line with its time or `Nothing found yet`, with these conditions:

- no card or sound
- no layout jump
- no "covered" wording
- cues and transcription unaffected

## Revised comparison feasibility check, 14 December 2026

**Stopped before generation.** The split excluded previously used public project series. The offline check counted one request per minute with new lines and one judging item per Focus line per checkpoint.

| Source                                    | Candidate meetings | Request windows | Judging items |
| ----------------------------------------- | -----------------: | --------------: | ------------: |
| Public role-play                          |                 10 |             360 |           120 |
| Real meetings outside the first Focus set |                  6 |              96 |            56 |
| Total                                     |                 16 |             456 |           176 |

For 176 items with one possible retry each, the paid judge could receive 352 requests. At 2,048 output tokens each and $10 per million output tokens, that allowance alone was $7.21, above the original $5 limit before inputs or generation. No requests were sent. No entries were created or judged.

The original public subset had exactly 10 meetings. All 10 would have needed an entry to meet the minimum. Moving whole project series from the suggested-answer pool expanded the public comparison to 22 meetings, with an initial estimate of 779 request windows and 260 judging items. The minimum remains 10 meetings with an entry. Even a successful public comparison cannot meet the acceptance check above without fresh real meetings. Both judges still need to assess the same blinded items under the original bars.

**Original preflight proposal.** Run only the revised arm against the bare Focus line. Reuse the same blind packet for both judges. Keep the subscription judge and the paid judge, group identical transcript prefixes for caching and retry only failed items within the existing allowance. At earlier average rates, the original 456 windows and 176 judgments would cost about $1.46 before retries. The original $2 proposal left little margin. Fewer items per meeting could mean fewer cache hits and a higher average cost. Recalculate for the public-only sample. Verify that the compact reply fits the token limit before generation.

[Apply the running spend rule](suggested-answers.md#running-spend-rule-for-both-proposals) separately to this comparison. The owner decides the amount, judging route and material. Count generation and paid judging toward one limit. A comparison cut short for any reason is inconclusive.

## Inconclusive public replay, 14 December 2026

Before generation we changed when a transcript line became available. A line had to finish by the minute boundary or judging checkpoint. Using the last word’s end instead of the line’s start moved 753 lines across a minute boundary. This left 778 nonempty windows across 22 public role-play meetings. It still assumes no transcription delay.

The model had to select a line matching both the subject and the action, or return no selection. It also reported each match separately. In 39 windows it selected at least one line while reporting only a partial match. We rejected the entire update each time and kept the previous state.

| Measure                                         |    Count |
| ----------------------------------------------- | -------: |
| Windows attempted                               |      685 |
| Structurally valid updates                      |      646 |
| Rejected updates                                |       39 |
| Windows left unattempted                        |       93 |
| Planned blind comparisons rated by either judge | 0 of 260 |

The 39 rejected updates contained 42 contradictory selections. In 41 the model reported only a subject match and in one only an action match. In 27 of the 42 cases, the model was reconsidering a quote already on display that it had previously marked as a full match. Keeping the previous state after rejection meant the same disagreement could recur. All 685 responses ended normally. The preset limit allowed 38 unusable windows across the full run. The 39th stopped generation before judging. Generation cost about $0.38.

**What remains unknown.** Structural validity says nothing about whether the selected quotes helped, distracted or missed a better match. Neither judge scored the replay. Keep the same rejection limit and quality checks.

## Second attempt on the public sample, 14 December 2026

**Inconclusive.** We reused all 22 role-play meetings once, starting with empty selections and excluding earlier outputs. The runner stopped at generation request 27 of 778. It recorded 26 completed requests and one blocked request. The remaining 751 were never attempted. Neither judge rated any of the 260 planned comparisons. We learned nothing about quote quality from this run. The sample is retired.

### What the fictional checks established

A first format missed two of four full matches on single-question examples and stopped after 16 requests. The replacement asks for the closest line and classifies it as a full match, partial match or neither. Only a full match displays a quote. The other choices clear the previous quote.

Each of two checks used 24 fictional windows with four agenda items per window, including paraphrases and quotes already on display. All 48 replies were structurally valid.

| Agenda items | Full matches missed | Partials shown | Unrelated items shown | Wrong lines shown |
| ------------ | ------------------: | -------------: | --------------------: | ----------------: |
| Decisions    |             0 of 24 |        0 of 48 |               0 of 24 |                 0 |
| Discussion   |             3 of 24 |        0 of 48 |               0 of 24 |                 0 |

The discussion check reached the limit of three misses. Two were Review items and one was a Present item. Showing fewer quotes can improve the share judged on topic while hiding discussions that mattered. Keep both checks in a future blind comparison.

The fictional cases repeated themes and used clear statements. By first verb they covered the kinds of task in 75 of the 88 public agenda items. They leave 13 untested and say little about evidence spread across fragments of speech. The judging rubric also lacks a separate check for a later correction that makes a displayed quote stale.

### Why the replay stopped

The runner recorded a blocked request without a result or a settled charge. It did not preserve the failure stage, HTTP status, error type, stop reason or whether a response body arrived. Its general error handler also covers local checks. The record cannot distinguish a provider or connection problem from a local failure. The runner did not classify this as a timeout.

We rebuilt request 27 offline and matched its recorded digest and reservation. A synthetic valid reply passed the original local checks and accounting in a scratch database. A different model identifier, missing usage fields or malformed content each reproduced the blocked state. The runner halted less than two seconds after reserving the request. The 26 completed replies took 2.7 to 7.9 seconds. The captured output contained no HTTP error line. A connection failure before a reply or a failed status check just after reservation looks more likely than those three reply shapes. The cause remains unknown and may have been local.

The cumulative lab total through the stop was **$0.427414**. This includes $0.423925 in settled usage and two unresolved reservations of $0.001582 and $0.001907. The latter is the full upper bound for request 27. Both count against the budget until reconciled. Neither is a confirmed charge.

Before using fresh meetings, test that failures leave a reason without storing response text in diagnostics. Fix the rules for counting unusable windows and pausing during outages before any request. The [remaining public sample](suggested-answers.md#reply-gaps-in-the-revised-public-sample) is shared with the suggested-answer pilot. Taking another 22 of its 33 meetings would leave at most 33 topic examples, short of 40 for that pilot alone. No further collection or replay is approved by this record.

## Fresh public replay, 15 December 2026

**Failed under both judges.** When the view showed a quote, both judges usually found it helpful and on topic. The problem was what people would see in its absence. Of 114 entries saying “Nothing found yet”, the judges found 78 and 87 where the meeting had already discussed the item. Keep the agenda time check and Still open off. Do not build this version of the view.

The [first public replay](#inconclusive-public-replay-14-december-2026) and the [one reuse of those 22 meetings](#second-attempt-on-the-public-sample-14-december-2026) both stopped before judging. Neither contributed results here.

A seeded draw selected 17 public role-play meetings across six whole project series. It excluded development meetings and the retired sample. Four Focus lines per meeting produced 196 comparisons at checkpoints. The view showed a quote in 82 comparisons and a blank in 114. All 17 meetings had at least one quote, above the minimum of ten. Each judge independently compared the view with the Focus line alone in shuffled order. Neither missed a rating. These 17 meetings are now retired from evaluation.

| Check                        | Required |     Paid judge | Subscription judge |
| ---------------------------- | -------: | -------------: | -----------------: |
| Quote helped                 |     ≥60% |  76/82 (92.7%) |      79/82 (96.3%) |
| Quote on topic               |     ≥80% |  72/82 (87.8%) |      73/82 (89.0%) |
| View distracting             |     ≤10% | 83/196 (42.3%) |     90/196 (45.9%) |
| Already discussed when blank |     ≤25% | 78/114 (68.4%) |     87/114 (76.3%) |

The judges rated the Focus line alone distracting in 5 and 0 of 196 comparisons. Blanks accounted for 81 of 83 distracting ratings from the paid judge and 87 of 90 from the subscription judge. Of those blanks, the judges also marked 76 and 87 as already discussed. The rubric treats “Nothing found yet” after a clear discussion as misleading. The two failed checks therefore overlap substantially.

Across 2,332 individual choices during generation, the model marked 821 full, 718 partial and 793 neither. Only full matches displayed a quote. Clearing partial matches could explain some misses. These figures cannot tell us whether showing partial matches would help.

The judges disagreed on the view rating in 26 of 196 comparisons (Cohen’s κ 0.757), on relevance in 9 of 82 quotes (κ 0.468) and on prior discussion in 13 of 114 blanks (κ 0.717). Most relevance ratings were positive, which affects κ. Both judges cleared the relevance threshold overall, but their weaker agreement on individual quotes makes either judge’s labels unreliable as a tuning target. For example, they called four and seven of the same eight Review quotes on topic.

### Results by first verb

Each pair gives the paid judge’s count first and the subscription judge’s second. Both rated every comparison. These groups have no separate pass thresholds. The small Review and Present samples offer hints only.

| Group    | Comparisons | Quotes | Helpful | On topic | Blanks | Already discussed | Distracting overall |
| -------- | ----------: | -----: | ------: | -------: | -----: | ----------------: | ------------------: |
| Decision |         100 |     40 |  37, 40 |   35, 35 |     60 |            44, 46 |              43, 46 |
| Review   |          14 |      8 |    6, 8 |     4, 7 |      6 |              0, 0 |                2, 0 |
| Present  |          14 |      7 |    7, 7 |     7, 7 |      7 |              6, 7 |                7, 7 |
| Other    |          68 |     27 |  26, 24 |   26, 24 |     41 |            28, 34 |              31, 37 |

The decision group covers Agree, Assign, Choose, Decide and Pick. Eight of the 68 Focus lines began with verbs outside the fictional checks. The replay assumed zero transcription delay. It did not establish performance with a live microphone, fragmented speech or later corrections that invalidate a quote.

These 17 scripted role-play meetings tell us nothing about what happens in real meetings or whether a person would find the view useful there. Real-meeting evidence remains outstanding.

### Run completeness and cost

All 583 generation windows were usable (limit of 29 unusable). Both judges returned all 196 ratings (limit of 19 missing each). Including two development checks, all 977 requests finished with no transient failures, timeouts or resumptions. The limits were ten, four and two respectively.

The paid development check cost $0.003534, generation $0.323167 and judging $4.769640. The run added $5.096341, bringing cumulative counted usage to $5.523755 of $20 including the two earlier unresolved reservations.

### Proposal before the owner decision

This closes the test of the full-match-only view. Neither card meets its release criteria. The owner decides whether to drop this approach or redesign it. The [owner decision](#owner-decision-15-december-2026) above limits the work to the offline comparison.

One option would leave just the Focus line visible when evidence is uncertain. Another would show a qualified partial match, risking more wrong-subject quotes. Before further spending, we propose testing both ideas offline on fictional examples with paraphrases, interruptions, corrections and similar subjects. Count missed discussions even when the interface stays silent. Reject a change that hides misses or trades them for irrelevant quotes. A further blind comparison would need separate approval, a fresh sample, fixed thresholds and an independent review before generation.

Source material came from the [AMI Meeting Corpus](https://groups.inf.ed.ac.uk/ami/corpus/), University of Edinburgh and AMI Consortium, manual annotations v1.6.2 under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). We grouped words into timed lines, substituted speaker labels and report aggregate ratings only.
