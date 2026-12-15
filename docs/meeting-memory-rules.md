# Can a past meeting help with the present line?

This is the offline test plan for [proposal 11](feature-proposals.md#11-meeting-memory--research-only). No cases have been scored. Use only fictional records and an isolated local replay. No microphone, calendar, provider or live meeting panel is involved.

## Freeze before replay

1. Review these rules and pass the repository checks on their own revision before writing any cases.
2. An independent author who has never seen the matcher writes all 60 mentions, the past meetings and the answer key. Use recurring meetings with similar names, unrelated series and superseded decisions. Include tempting matches outside the selected meetings. Give each case a stable ID, the selected meeting IDs and revisions, a time for the current meeting and one completed transcript line. Each past item needs a date, quoted line and stable source ID within its meeting revision.
3. For 40 mentions, identify exactly one useful dated item and its exact meeting, revision and line. For 20, require silence. Explain the choice in the key. If two sources are equally plausible, expect silence. A later decision can make an earlier line misleading even when its wording matches.
4. Freeze inputs and key in a reviewed commit. Record its hash and the matcher revision before the first run. Check counts, unique IDs, source references and chronology without invoking the matcher. Do not give the matcher expected answers, rationales or case IDs. Any later tuning makes these cases development evidence. A new independent set would be needed to claim a fresh result.

## Run once and retain every outcome

Start each case with only its chosen records indexed. Deliver the completed line once. Allow one dated reference with a working citation or silence. End the case when matching and rendering finish. A crash, unfinished run or missing case prevents a pass. Keep every first result, including slow ones. Never replace one with a retry.

Use a monotonic clock from line delivery to the first painted frame with readable text and citation in the offline harness. Retain frame evidence, environment and clock resolution. A returned match or DOM update alone cannot establish paint time. Exclude speech recognition. Record missing frame times as unknown.

For each ID report the expected and displayed source, quote, date, citation destination, elapsed time and verdict. Verify that the citation opens the exact frozen line. A wrong date, text, source or destination counts as wrong, as does any display on a silence case. A wrong display on a useful case also counts as a miss.

## Decide from raw counts

Let D be displays, W wrong displays, S displays over 1,000 ms and M useful mentions without the correct reference. Publish all four counts and the denominators. Do not round before comparing.

- Stop if D is zero, 20 × W exceeds D, 10 × S exceeds D, or M exceeds 8 of 40.
- Stop on multiple references or disclosure from an unselected meeting. Separately delete a matched meeting, including its index, cached and visible references. Repeat with a result in flight and after restart. Stop if any deleted reference survives or returns. Keep these checks outside the 60 scores.
- If any display lacks timing evidence, speed remains unresolved. Missing evidence cannot turn a failure into a pass.
- Passing all checks means only **worth a next step**. These mentions cannot establish live delay, distraction or usefulness in a real call. A live panel requires a new decision.
