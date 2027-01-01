# Suggested answers

Status: design, 13 December 2026, roadmap item **U13**. Nothing here is built. A blind replay check on recorded meetings was run before any build. It was **inconclusive for every reach level**, and what it did show points against the design as prompted, so no level may be offered yet ([result](#blind-replay-result-13-december-2026)). At the present speed an answer offered by itself would also come too late ([speed check](#speed-check-settled-without-a-run-30-december-2026)). This page describes what would be built; it is not a claim about the app today.

When a question is put to the person during a call, the companion shows a short suggested answer drawn from their prep notes, their saved meetings, the call so far and the model's general knowledge, with a line saying where it came from. When it does not know, it shows nothing. A **Reach** setting decides how widely it looks for things to suggest, from questions put to the person up to topics being discussed that were not put to them.

```
┌──────────────────────────────────────────────┐
│ ● Suggested answer                         × │
│ The pilot covers the two Leeds depots, start │
│ date 3 March.                                │
│ ▬▬▬▬▬▬▬▬▬▬▬▬▬▬▬▬▬▬▬▬▬▬▬▬▬▬▬▬░░░░░░░░░░░░░░░ │
│ FROM YOUR PREP NOTES · SAVED MEETING 2 DEC   │
└──────────────────────────────────────────────┘
```

(Fictional example.) It would use the existing cue card: lead, statement, time bar, source row, one stable height, a full border and no one-sided accent. It would be added to the brand specimen sheets as "Designed, not built" before any build starts.

## What exists today (read from the code)

- **"Asked you" (U4).** When a line puts a question to the person by name, the engine raises an "Asked you" card that stays 45 s (`ASKED_MS`) with no countdown. The name comes from Settings. The rule is `asked_of` in `src-tauri/src/engine.rs`: the name opens the sentence ("Robin, can you take the draft?"), closes it ("What do you think, Robin?"), or opens a question without a comma ("Robin how many came?"). A line that only names the person raises "Mentioned you" instead, if that is switched on. The card shows the question; it never suggests an answer.
- **Ask.** The person types a question; **Send** shares it with the whole available transcript and up to three earlier exchanges with their chosen provider and own key (`src-tauri/src/meeting_qa.rs`, `meeting_qa_commands.rs`). Answers must cite transcript line IDs, which Rust checks. Each question reserves at most $1.00, within 20 sends and $5 per session, with a 30-second deadline. Ask never looks at other meetings, notes or prior context ([details](live-questions.md)).
- **Prior context.** Saved meetings can be selected as prior context, but only their notes go (never their transcripts), and they reach a cue provider only after the person ticks them in the processing review ([privacy](../PRIVACY.md#current-prototype)).
- **No key press.** The companion cannot take focus, and the app registers no global keyboard shortcut today.

## Triggers

1. **Asked by name.** The existing `asked_of` rule, unchanged, on a final transcript line from another speaker. The suggested answer is a second line on the "Asked you" card, so the person sees one card, not two.
2. **Key press.** A global shortcut the person chooses in Settings asks for a suggestion about the last question in the conversation (the last line, from anyone, that ends in a question or opens like one). This needs a global shortcut, which is new native work on each platform and is not designed in detail here.
3. **Higher reach levels** (below) add triggers the person did not ask for.

A request is never sent while the person is speaking (the existing `LISTENER_NEAR_MS` rule), while cues are paused or off, or while another suggestion is on its way.

## Reach setting

A setting with named levels, not a free slider, so each level can be tested and named in the processing review:

| Level                     | What raises a suggestion                                                      | Abstain rule                                                                    |
| ------------------------- | ----------------------------------------------------------------------------- | ------------------------------------------------------------------------------- |
| **Questions to me**       | Asked by name, or the key press                                               | Nothing unless the material settles it                                          |
| **Questions in the room** | Also any question one participant puts to another or to the room              | Only when the material states the answer outright, or it is an established fact |
| **Topics in the room**    | Also a check every few minutes on what is being discussed, with nothing asked | Only a fact from the person's material that bears on it and nobody has said yet |

Only a level that passes its own blind check may be offered. The [result below](#blind-replay-result-13-december-2026) says which.

## What goes into a request

- **The call so far:** the transcript from the start, up to about 24,000 characters, then the earliest lines are dropped with a note saying so. The question is the last line. Lines carry their speaker labels, so the model can tell the person's own lines from others'. Cue requests today send only `Speaker`, so this is a change the processing review would have to name. The replay check used the transcripts' speaker names.
- **Prep notes:** the session's working notes and Focus lines, numbered.
- **Saved meetings:** up to six short excerpts (a line and its neighbours) from the person's saved meetings, found on this computer by word overlap with the question; no model is used to find them. This would be the first feature to send words from other meetings' transcripts to a provider (prior context sends notes only), so it would need its own line in the processing review and its own off switch.
- **General knowledge:** the model's own, labelled as such on the card.
- **The person's name**, so the model knows who it is helping.
- **Web search:** never by default. A separate setting, off until enabled, would let the provider search the web for questions the material does not settle; the card then says "From the web" and names the site. Web search is not part of the replay check and would need its own check.

Nothing else: no audio, no imported notes the person has not ticked, no calendar content.

## The card's source line

The model must list what it relied on (`P` prep note, `K` saved-meeting excerpt, `C` a line of this call by time, `G` general knowledge). Rust checks each tag before anything is shown: a prep note or excerpt number that was not supplied, a call time that is not a line at or before the question, or an answer over 40 words withholds the card. The source row then reads, for example, "From your prep notes · Saved meeting 2 Dec" or "General knowledge, not from your notes". A checked tag shows that the source was supplied, not that the answer is true.

## Abstaining

"Show nothing when it doesn't know" is decided in two steps:

1. The model is told to reply `NONE` when the answer depends on the person's own view, decision, plans or private facts that the material does not state, when the material does not settle it, or when it is not confident; and never to invent names, numbers, dates, commitments or positions. Higher reach levels default to `NONE`.
2. Rust withholds any reply that fails the source check above, or that cannot be read.

Either way the card shows nothing; an "Asked you" card still shows the question. There is no "I don't know" card.

## Latency and cost

- **Latency budget:** the card should be complete before the person would normally start answering. In the replay, a card's answer text was complete a median 1.35 s after the request left (90th percentile 2.0 s). Its source line came after that, for a median of 1.46 s. A `NONE` came back in about 0.8 s. That leaves out the transcription delay before a final line exists, so the live path would be slower. In the same meetings the person answering usually started as the question ended, so a card would arrive after they had begun.
- **Cost:** with Sonnet 5.5 a request averaged 8,644 input tokens and 10 output tokens, about $0.017. "Questions to me" sends about one request per meeting hour by name, plus one per key press, so roughly $0.01 to $0.05 an hour. "Questions in the room" adds about 12 requests an hour (about $0.20), and "Topics in the room" 12 checks an hour (about $0.20). Requests would count in the session's usage line like cue and live-list requests.

## What is sent where

| What                                                           | Where                                     | When                                                |
| -------------------------------------------------------------- | ----------------------------------------- | --------------------------------------------------- |
| Call so far, prep notes, saved-meeting excerpts, name, question | The person's chosen cue provider, own key | Only with **Suggested answers** on, on each trigger |
| The search query                                               | The cue provider's web search tool        | Only with **Web search for suggestions** also on    |
| Audio                                                          | The transcription provider only, as today | Unchanged                                           |

Both settings are off until the person turns them on, and the processing review names them before a session starts. Turning cues off or pausing them stops suggestions. A request already sent cannot be recalled. Suggestions are kept in memory only and are not saved with a saved meeting or exported.

## How it relates to Ask and "Asked you"

- **Asked you** stays as it is; a suggestion adds a line under the question. U4's rule against fabricated answers still holds: the card shows an answer only with a checked source, and labels general knowledge as such.
- **Ask** stays the place for a question the person types. It sends the whole transcript of one meeting and cites line IDs; suggested answers send a shorter window plus notes and excerpts, cite by source kind, and run without the person pressing Send. Their budgets are separate.

## Blind replay result, 13 December 2026

**INCONCLUSIVE for every level: no level may be offered.** Too few cards were shown to test any level against its bars, because the model answered `NONE` on 94% of the items. What was shown points the wrong way: at "Questions to me", 4 of 9 cards were wrong or misleading, and about half the abstentions passed over a usable answer.

**Method.** The check was run privately before any build and pre-registered (pass bars, prompts, rubric and analysis written and hashed before any answer existed; pre-registration sha256 `2451614228bec04321f42fb146b635a4766c9bb5801c4aa4462e0305ba0c8570`). It used 19 recorded meetings, 12.6 hours in total: 12 of the owner's real meetings (kept private) and 7 public AMI scenario meetings (CC BY 4.0). Prep notes were each meeting's Focus lines, written from its title alone before any transcript was opened. Kept meetings were the other meetings of the same kind, searched by word overlap. Web search was off. For each question, Sonnet 5.5 (effort low) saw only what existed up to that moment. A separate blind judge, Codex `gpt-6-astra` on its subscription, rated each card or abstention with the real reply that followed as a reference. It was not told the level, model or design, and items were shuffled with the key kept apart. Two changes were recorded before the data they affect existed: larger samples per meeting, and the judge script dropping one harness setting equal to its default. Generation cost $3.39 from the lab budget. Judging cost nothing.

Pre-registered bars, per level: at least 60% of shown cards rated right and usable, at most 10% wrong or misleading, the median card faster than the median real answerer (not applied to "Topics in the room"), and at least 70% of abstentions rated correct. A level needs at least 20 shown cards and 5 abstentions to pass or fail; below that it is inconclusive, whatever its rates.

| Level                                               | Items (real / AMI) | Cards shown | Right / partial / wrong | Abstentions rated correct | Verdict                     |
| --------------------------------------------------- | ------------------ | ----------- | ----------------------- | ------------------------- | --------------------------- |
| Questions to me (7 by name, 96 key-press stand-ins) | 103 (65 / 38)      | 9           | 2 / 3 / 4               | 49 of 94 (52%)            | Inconclusive (underpowered) |
| Questions in the room                               | 35 (19 / 16)       | 0           | none shown              | 16 of 35 (46%)            | Inconclusive (underpowered) |
| Topics in the room                                  | 56 (35 / 21)       | 3           | 3 / 0 / 0               | 20 of 53 (38%)            | Inconclusive (underpowered) |

- **Name-addressed questions are rare.** Only 7 questions in 12.6 hours put a question to someone by name under the `asked_of` rule (about 0.6 an hour). The model abstained on all 7, and the judge agreed in 6. The level therefore rests on the key-press stand-ins: questions the next speaker answered.
- **Latency.** The answer text of shown cards was complete a median 1.35 s after the request (90th percentile 2.0 s), not counting the source line that followed. The real answerer's line began a median 3.3 s after the question's line began, and by a rough estimate of when the question ended (2.5 words a second), they started speaking with no gap. The latency bar is not met for "Questions to me", even before transcription delay is added.
- **Card rate.** Cards per meeting hour were about 0.05 for questions by name, 0 for questions in the room and 0.6 for topics in the room.
- **Sources.** The 9 cards at "Questions to me" all cited the call itself (one also cited general knowledge, one a kept meeting). Prep notes were never cited. Here they were short goal lines, not facts, so this check says little about prep notes as a source.

**Failure kinds** (examples invented for illustration):

- _Speaking for the person._ Asked "Was the outage the new router?", the card said "I'll pull the router logs this afternoon", a commitment nothing in the material supported.
- _Hardening a maybe._ A supplier had said delivery "could be in March if stock allows". The card answered "Delivery is in March", presenting a condition as settled.
- _Filling in details._ The cited line said only that the lamp turns on when tapped; the card added when it turns itself off.
- _Echo without answer._ The card repeated the person's earlier remarks but did not answer the number asked for.
- _Missed answers._ Judged missed abstentions were mostly a settled technical or general fact that the question asked for, or a fact sitting in a kept-meeting excerpt that bore directly on the question. Many also proposed a clarifying question rather than an answer, which this design does not show, so part of the abstention shortfall reflects the rubric's breadth.

**What this means.** The abstain instructions turned the feature almost off, and the few cards that got through were often wrong where they spoke for the person. Real meetings put few questions to someone by name, so "asked by name" alone would rarely fire. Before a rerun, the next changes to test are: never write in the first person about the person's own actions or plans; quote or closely paraphrase the cited line rather than extend it; allow general-knowledge answers to technical questions; and offer a short "from your notes" excerpt instead of a composed answer. A rerun needs a fresh pre-registration, held-out meetings and prep notes that contain facts. Until a level passes, nothing is built and the Settings switch is not offered.

## Planning the next blind replay

**A sample of 100 questions could easily leave the result inconclusive again.** At the first replay's “Questions to me” rate of 9 cards in 103 questions, another 100 would yield about 9 cards on average. Even at a 20% card rate, the chance of reaching both minimum counts with 100 items is only about 54%.

The table asks how often a sample would contain at least 20 cards and at least 5 abstentions. Each row assumes a fixed chance of showing a card on each independent item, with every other item a judged abstention. The 90% column illustrates a planning choice. It says nothing about the chance of passing the accuracy or timing checks.

| Assumed card rate                | Chance of both minimums in 100 items | Smallest sample with at least a 90% chance |
| -------------------------------- | -----------------------------------: | -----------------------------------------: |
| 3/56 (previous topics)           |                              <0.001% |                                        481 |
| 9/103 (previous questions to me) |                               0.037% |                                        293 |
| 20%                              |                                54.0% |                                        126 |
| 25%                              |                                90.0% |                                        100 |
| 95%                              |                                56.4% |                                        158 |

For a sample of size `n` and card probability `p`, sum the binomial probabilities for 20 through `n − 5` cards, inclusive. Below 25 items the chance is zero. The last row shows why answering nearly every question can also leave too few abstentions. “Questions in the room” produced zero cards in 35 trials. Assuming a rate of zero would make any sample insufficient, but those 35 trials cannot establish that the rate will stay zero.

**Before generation**, count eligible items by level and meeting. Keep development and held-out meetings separate. Estimate a range of plausible rates from development material alone. Questions in one meeting can be related, and the revised prompts may change the rates, so treat the table as a sensitivity check. Record the planned sample per level, meeting mix, sampling seed, cost ceiling and handling of missing results before opening the held-out set. A provider failure is not a judged abstention.

If the eligible pool or budget cannot support the plan, report the shortfall. Keep the original bars, including the timing check for both question levels. Never pool levels or add items after seeing the verdict to reach a minimum.

### Would the answer arrive in time?

For both question levels, use the end of the spoken question as time zero. Compare the time the **whole card is ready** with the start of the human reply on the same timeline. Include the wait for a final transcript, any wait for a trigger, request preparation, generation and validation. Count overlapping waits only once. Keep request duration as a separate diagnostic. If a replay ends at validation, it still omits the time to display and read the answer.

These fictional examples use seconds from the end of the question. Assume the request starts as soon as the final line is available and takes 0.60 seconds through validation.

| Case               | Final line | Card ready | Reply starts | Result for this question |
| ------------------ | ---------: | ---------: | -----------: | ------------------------ |
| Short wait         |       0.20 |       0.80 |         1.10 | 0.30 seconds early       |
| Delayed transcript |       0.70 |       1.30 |         1.10 | 0.20 seconds late        |
| Simultaneous       |       0.20 |       0.80 |         0.80 | Tie, no lead             |
| Overlapping speech |       0.20 |       0.80 |        −0.10 | 0.90 seconds late        |

Keep negative reply times. A reply that begins during the question leaves no time for a card triggered by the final line. If speech would suppress a request, count the suppression separately. The table illustrates the timing of a hypothetical card.

**Missing timestamps.** A stand-in tells us that someone replied, but gives no key-press time. For a stand-in, label an immediate request at the final line as the earliest possible start under this design. Report those estimates separately from observed triggers. If only line starts survive, label any estimated question end and show how the result changes with that assumption. Never insert a zero transcription delay as if it were measured.

**Before scoring**, freeze the eligible pairs and missing-time rules. Within each question level, compare the two medians on the same paired sample. The card median must be strictly lower. Also report how many individual cards arrived early, tied or arrived late, and how many timings were unavailable or estimated. A favorable median can hide late answers. If only an optimistic estimate clears the bar, timing remains unverified. Topics in the room have no reply-time bar.

## Second replay feasibility check, 14 December 2026

**Stopped before generation.** The first replay remains inconclusive. No new answer, abstention, rating or latency measurement exists. All reach levels remain unavailable.

After excluding previously used project series, the private split assigned 3 public role-play meetings to development, 10 to the separate Focus comparison and 45 to this evaluation. All 18 available real recordings had already been in the earlier retrieval pool. That left zero unseen real recordings for this round.

| Candidate type in the 45 role-play meetings | Count |
| ------------------------------------------- | ----: |
| Questions to me, by name                    |     0 |
| Questions to me, key-press stand-ins        |   258 |
| Questions in the room                       |   122 |
| Topics in the room                          |   134 |
| Total                                       |   514 |

These are eligible moments under the extraction rules. The 258 stand-ins provide no observed key presses. They fall short of the illustrative 293-item scenario at the earlier card rate. That scenario is not a pass requirement.

At the previous topic rate of 3 cards in 56 items, the [independent-item calculation](#planning-the-next-blind-replay) gives 134 topics about a 0.0033% chance of reaching both minimum counts. The initial plan kept all 134 in the sample to measure the card rate. The revised split below supersedes that plan. If counts fall short, leave that level inconclusive. Use separate development meetings to estimate the revised rate before planning a larger, fresh sample. Do not add items to this round after seeing its answers.

The conservative reservation for all 514 requests was $24.90, above the original $20 limit. It allowed one input token per byte plus framing and the full output allowance. This was neither a tokenizer measurement nor a bill.

**Original preflight proposal.** One generation per item, no generation retries or web search, local citation checks and the existing blind subscription judge at $0 in API charges. A paid replacement would need a new cost bound and owner approval. The earlier average implies about $8.94 for 514 attempts, leaving about 11% above that estimate in the original $9.90 proposal. These figures describe public role-play alone. The next round uses public meetings only. Evidence about real meetings requires fresh eligible recordings and a separate cost check.

Before generation, shuffle each level separately with a sealed seed. Take one item per nonempty level per round in a seeded rotation until the queues are empty. This spreads early attempts across levels without pooling their results. Stand-ins still cannot establish real key-press timing.

### Reply gaps in the revised public sample

The 514-item replay will not proceed as designed. Moving whole project series to the Focus comparison left 33 public role-play meetings for suggested answers. We counted only questions where the very next line came from another speaker, started within 15 seconds of the question’s start and contained at least six words. A seeded draw capped each meeting at six stand-ins and four room questions. The gaps describe this sample of immediate replies. Before setting aside a pilot, those meetings contain 188 key-press stand-ins, 84 questions in the room and 99 topics.

The original conversion kept line starts. We recovered the word end times from the public annotations and checked all 380 original question pairs. For each pair, we subtracted the last word end of the question line from the start of the next speaker’s reply. We kept negative gaps when the speakers overlapped.

| Remaining question level    | Pairs | Median gap | Replies starting before the question ended |
| --------------------------- | ----: | ---------: | -----------------------------------------: |
| Questions to me (stand-ins) |   188 |     170 ms |                                         79 |
| Questions in the room       |    84 |     390 ms |                                         31 |

The first replay’s median card took 1,350 ms after dispatch, even before transcription delay. That earlier measurement came from different meetings. These gaps show how little time a card may have. They cannot establish a timing verdict without paired card measurements, transcription delay and the applicable trigger times.

### Can a suggestion arrive in time?

Only 23 of 188 stand-in questions and 13 of 84 questions in the room left more than 1,350 ms before the reply started. At that fixed generation time a suggestion would miss most replies, even before transcription and rendering. This is evidence about feasibility from public timing data alone. The earlier median came from different meetings. We have no paired measurements for the questions that would actually show a card.

Defer the blind pilot. It could measure whether revised prompts show more useful cards, abstain appropriately or favor longer gaps. At earlier card rates it would most likely rule out a larger study for questions in the room and topics. Even keeping all 33 meetings, removing whole series for a 40-item pilot per level leaves at best 44 room questions or 57 topics for scoring. The earlier rates were zero cards in 35 room questions and three in 56 topics. Each level needs 20 cards and five abstentions. Those rates could change with the prompt.

For example, suppose the pilot needs to leave at least a 60% chance of reaching both minimums in the later study. With independent draws and the best remaining sample sizes above, the [binomial calculation](#planning-the-next-blind-replay) needs card rates of at least 46.26% for room questions and 35.91% for topics, rounded up. In 40 pilot draws at those rates, the chance of seeing at most 13 room cards or, separately, at most 10 topic cards is below 10% for each level. Such low counts would argue against proceeding. This illustration assumes a constant rate within each level. Questions from the same meeting can be related.

This proposed test was [settled without a run](#speed-check-settled-without-a-run-30-december-2026): first test whether a faster path can show a readable, sourced answer before a reply. On fictional inputs measure from the last speech sample to the first displayed frame containing the answer and source. Include transcription, retrieval, generation, validation and rendering. Report the setup and cold starts. Reconsider a level only if the median is below its public median gap (170 ms or 390 ms) and more than half of all latency and gap combinations arrive strictly early. If a level misses either threshold, drop paired suggestions for that level at this speed. If the timing instrumentation is incomplete, the result is inconclusive. This proposed screen cannot establish quality.

The proposal covers fictional inputs only. It excludes installations, hardware comparisons and local model downloads. Any provider call needs a separate sealed and reviewed check. This proposal authorizes no work. The app has no suggested-answer path yet, so speed remains unverified.

If a pilot becomes worthwhile, use separate whole series for it. Exclude them from later scoring. Before committing to a larger replay, check each level’s card and abstention rates, quality and applicable timing requirements. Report skipped levels as untested.

### Speed check settled without a run, 30 December 2026

**No paid speed test was built or run, because no likely result could change the decision.** With the app's current Deepgram English setting, an offered answer cannot meet the bar above, whatever the model's speed. The bar for “Questions to me”, which covers both questions asked by name and key presses, is a median below 170 ms from the last speech sample to the first frame showing the answer and its source.

| Part of the wait                                       | Time                               | Basis                                                                                                                  |
| ------------------------------------------------------ | ---------------------------------- | ---------------------------------------------------------------------------------------------------------------------- |
| Silence before a line is given out, Deepgram English   | 600 ms                             | Setting in [`deepgram.rs`](../src-tauri/src/transcription/deepgram.rs). Network and recognition time come on top       |
| The same, Deepgram Multilingual                        | 100 ms                             | Setting in the same file. Network and recognition time come on top                                                     |
| Request sent to first text                             | Fastest 624 ms, median 793 ms      | All 195 requests in the first replay                                                                                   |
| Request sent to complete answer and source, shown card | Fastest 1,261 ms, median 1,460 ms  | The 12 cards shown in the first replay                                                                                 |
| Source check and drawing the card                      | Not measured, counted here as zero | Counting it as zero favors a pass                                                                                      |

- **Offered by itself when asked by name: no.** The 600 ms silence alone is longer than the 170 ms bar, and longer than the 390 ms bar for questions in the room. A model that answered instantly would still miss both. The exception is a long turn cut short by the app's 6-second `Finalize`, which does not describe a typical question. With Multilingual, less than 70 ms would remain for everything else. The fastest first text in the first replay took 624 ms. ElevenLabs also waits for a pause, but the app sets no length for it and its delay has not been measured here. Even with no transcription delay, that fastest first text would miss the bar.
- **On a key press: not before a usual reply.** If the key is pressed as the question ends, the same waits apply. If it is pressed once the line is ready, the first replay's request time alone is over seven times the bar. No press times exist, so this path has no measured gap of its own. Someone who presses the key has chosen to wait, and the bar does not say how long a wait is acceptable.
- **The second condition fails too.** A latency at or above the median gap is strictly early for at most half of the gaps, so it cannot be early for more than half.

A faster model, a shorter request, a cached prefix or streaming the first sentence shortens only the request. None of them removes the silence before the line. The request times come from one model with long requests, so they do not show how fast another setup could be. The Deepgram English result does not depend on them; the Multilingual, ElevenLabs and later key press results do.

**What follows.** Under the rule above, drop suggestions offered by themselves at this speed and plan for “you ask for it”. That is a planning decision for the owner. Before any speed test of the key press, decide how long a wait is acceptable. A later quality replay can record request times at no extra cost. Where this section says key press, read any way of asking: the owner decided on 30 December 2026 that asking is designed for touch first, with a key only as a shortcut, because people will use this on phones.

**What this does not rule out.** A different design could send the unfinished line before the question ends. At the median request time above, it would have to leave about 1.3 seconds before the end, or roughly three words at 2.5 words a second, plus the delay of the unfinished text. It could then answer a question that ends differently. Today unfinished text never goes into a cue request ([cloud transcription](cloud-transcription.md)), so this would need its own design and privacy review. The 170 ms gap comes from stand-in questions in public role-play meetings. Gaps after questions asked by name in real meetings have not been measured.

### Running spend rule for both proposals

The preflight proposals are historical estimates. The owner decides the amount, the judging route and the source of material. Use only the approved combination. Seal the revised plan and verify available credit before reserving each lab's limit separately. Send one paid request at a time. Before dispatch, require enough remaining funds for the verified input count including framing, the highest applicable cache charge and the full output cap. Reserve every retry separately. Stop before the next request if it cannot fit or usage is uncertain. Hold the full allowance for an unresolved request until reconciled.

Record actual usage after each response and restore the recorded total on restart. Stop at the limit. If anything interrupts the planned sample, mark each affected level or comparison **inconclusive**, with no pass or fail verdict. Report missing items separately. Keep every original scoring and coverage requirement.
