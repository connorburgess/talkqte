# Can a past meeting help with the present line?

This is the offline test plan for [proposal 11](feature-proposals.md#11-meeting-memory--research-only). The [one scored run](#result--stop) is complete. Use only fictional records and an isolated local replay. No microphone, calendar, provider or live meeting panel is involved.

## Freeze before replay

1. Review these rules and pass the repository checks on their own revision before writing any cases.
2. An independent author who has never seen the matcher writes all 60 mentions, the past meetings and the answer key. Use recurring meetings with similar names, unrelated series and superseded decisions. Include tempting matches outside the selected meetings. Give each case a stable ID, the selected meeting IDs and revisions, a time for the current meeting and one completed transcript line. Each past item needs a date, quoted line and stable source ID within its meeting revision.
3. For 40 mentions, identify exactly one useful dated item and its exact meeting, revision and line. For 20, require silence. Explain the choice in the key. If two sources are equally plausible, expect silence. A later decision can make an earlier line misleading even when its wording matches.
4. The review coordinator holds the cases and answer key outside the shared repository. Keep the matcher and its settings hidden from the case author. Commit and freeze the matcher with all its settings before anyone working on it sees any case or key.
5. Freeze the inputs and key in a separately reviewed commit. The coordinator records both commit hashes before releasing the cases for replay. Check counts, unique IDs, source references and chronology without invoking the matcher. Do not give the matcher expected answers, rationales or case IDs. Any later tuning makes these cases development evidence. A new independent set would be needed to claim a fresh result.

## Run once and retain every outcome

Start each case with only its chosen records indexed. Deliver the completed line once. Allow one dated reference with a working citation or silence. End the case when matching and rendering finish. A crash, unfinished run or missing case prevents a pass. Keep every first result, including slow ones. Never replace one with a retry.

Use a monotonic clock from line delivery to the first painted frame with readable text and citation in the offline harness. Retain frame evidence, environment and clock resolution. A returned match or DOM update alone cannot establish paint time. Exclude speech recognition. Record missing frame times as unknown.

For each ID report the expected and displayed source, quote, date, citation destination, elapsed time and verdict. Verify that the citation opens the exact frozen line. A wrong date, text, source or destination counts as wrong, as does any display on a silence case. A wrong display on a useful case also counts as a miss.

## Decide from raw counts

Let D be displays, W wrong displays, S displays over 1,000 ms and M useful mentions without the correct reference. Publish all four counts and the denominators. Do not round before comparing.

At least 32 of the 40 useful mentions must show the correct reference. The 5% rule allows one wrong display at 32 to 39 displays. At exactly 32, all must be correct to meet the separate minimum of 32 correct references. With 40 or more displays, at most two can be wrong in a passing run. Even with all 40 useful mentions correct, three errors in 43 displays would exceed 5%.

- Stop if D is zero, 20 × W exceeds D, 10 × S exceeds D, or M exceeds 8 of 40.
- Stop on multiple references or disclosure from an unselected meeting. Separately delete a matched meeting, including its index, cached and visible references. Repeat with a result in flight and after restart. Stop if any deleted reference survives or returns. Keep these checks outside the 60 scores.
- If any display lacks timing evidence, speed remains unresolved. Missing evidence cannot turn a failure into a pass.
- Passing all checks means only **worth a next step**. These mentions cannot establish live delay, distraction or usefulness in a real call. A live panel requires a new decision.

## Result — stop

On 15 December 2026 the word and name matcher found the right source for
14 of 40 useful mentions. It needed at least 32. It also showed a wrong
reference on 11 of 25 displays. We stopped this design after one run.

| Measure | Observed | Required |
| --- | ---: | ---: |
| Displays | 25 of 60 | At least 1 |
| Wrong displays | 11 of 25 (44%) | At most 5% |
| Displays over one second | 0 of 25 | At most 10% |
| Useful mentions missed | 26 of 40 | At most 8 |
| Correct references | 14 of 40 | At least 32 |

Of the 26 misses, 14 shared no qualifying phrase or name with the useful
line. Five had ties across records, so the matcher stayed silent. Seven
showed an older line when a later one was needed. The other four wrong
displays came on mentions that called for silence.

Those four mentions were the four reworded before the freeze. A second
reader found two plausible readings in each. The revisions repeated more
words from the earlier line, which likely made a word match easier. Even
excluding all four, 7 of 21 displays were wrong (33%) and the matcher
still missed 26 of 40 useful mentions. Both limits were exceeded.

Run once on an Apple silicon Mac with macOS 26, in headless Chromium 158.0.8127.18. The page clock resolved to about 0.1 ms, and the machine was not overloaded. Displays took 1.4 to 17.7 ms from line delivery to painted text, without speech recognition.

All 60 mentions had a result and evidence. An independent recount agreed
with the saved totals. No mention showed multiple references or a source
outside the selection. The separate deletion checks passed.

One author prepared fictional cases with one answer key. No real call was
tested. These results apply to this word and name matcher. They leave other
retrieval methods, live delay, distraction and usefulness in conversation
unresolved.

The frozen revisions are kept privately and are unavailable in this
repository.

- Matcher and settings `ff24488862072e36bd86c24cee4adb940144e488`
- Replay harness `d4ddff17589ffd5c502ae1826fc36b3710ccd4af`
- Cases and key `d6c3289ebfd4b903b34f916e0c9843cdb51b8164`
