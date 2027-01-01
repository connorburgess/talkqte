# Agenda time check

Status: design, 11 December 2026, roadmap item **U12**. On 12 December 2026, asked whether to build it, the owner said "you choose"; it is built as designed and not yet validated in meetings. The implementation is `src-tauri/src/engine/time_check.rs`; the sections below are the design it follows.

**Built, off (12 December 2026), pending a better coverage signal.** The blind replay check did not pass: 0 of 17 cards were rated helped and 17 of 17 distracting, because every card said Focus lines were "not raised" when the meeting had covered them in other words ([result](#blind-replay-result-12-december-2026-does-not-pass)). The word match is not a usable signal for this card. `TIME_CHECK_ENABLED` (false) in `time_check.rs` stops the card from firing and hides its Settings switch. The person's stored `timeCheckOn` choice is left as it is, on by default, so the card comes back on for them once the gate opens. The code and its tests stay; the tests run the logic with the gate overridden, and one checks that the gate blocks the card. Which signal replaces the word match is open. A proposed replacement, a quiet per-line "closest thing said so far" view that makes no coverage claim, is designed in [Focus coverage](focus-coverage-design.md) (13 December 2026, not built).

One new deterministic cue for keeping a meeting on target. Near the end of a calendar meeting, if some of the person's Focus lines have not come up, one card says how much time is left and how many lines are still open:

```
┌──────────────────────────────────────────────┐
│ ● Time check                               × │
│ 10 min left · 2 of 4 focus lines not raised  │
│ yet                                          │
│ ▬▬▬▬▬▬▬▬▬▬▬▬▬▬▬▬▬▬▬▬▬▬▬▬▬▬▬▬░░░░░░░░░░░░░░░ │
│ STILL TO RAISE · FROM YOUR FOCUS             │
│ Confirm contract sign-off window · Agree pi… │
└──────────────────────────────────────────────┘
```

It uses the existing cue card unchanged: lead, statement, time bar, source row, one stable height, a full border and no one-sided accent. The brand specimen sheet shows it as **15b–15d · Time check** (timed, held and every wording) under the companion cue states in [docs/brand/index.html](brand/index.html).

## What exists today (read from the code)

- **Focus lines.** There are up to five, each at most 80 characters (`MAX_FOCUS_LINES`, `MAX_FOCUS_CHARS`, `set_focus` in `src-tauri/src/engine.rs`). A line is _touched_ once any transcript line uses at least two of its identifying words, or three for a long line (`focus_match`). This is checked for every line before the cue-pause, cues-paused and model checks, so the touched flags stay current in rule-only sessions, model sessions and paused sessions alike. A mention counts even when it was taken back or put to someone else. This is a word match, not a judgment that the topic was dealt with.
- **Still open.** `maybe_still_open` shows the untouched lines once per session, as "Not covered: a · b" with the lead "From your focus" (`src/components/Question.tsx`). It fires only on a wrap-up phrase line (`wraps_up`: "anything else", "out of time", …), needs an empty cue slot, ignores the pause that follows another cue and stays 45 s. It is left out of a saved meeting's record, because it holds focus lines. **Off in this build** behind `STILL_OPEN_ENABLED` in `src-tauri/src/engine.rs`, for the same word-match reason as the time check ([gate](#still-open-release-gate-12-december-2026)).
- **Still open in model sessions.** Since PR #810, a session with a cue model raises Still open on a wrap-up line as a rule-only session does, ahead of the model, and sends no request while it holds the cue slot (`src-tauri/src/engine/evaluation/tests/still_open_tests.rs`). Before that change the model branch returned before reaching `maybe_still_open`, so own-key sessions never showed it.
- **End times.** The engine has no meeting end time today. One is available at Start from two places: the prepared Home agenda meeting (`prepared_meetings::Selected.end_epoch_s`, held as `prepared` in `src-tauri/src/lib.rs`) and the calendar event in the call-prompt window (`CalendarEvent.end_epoch_s` in `src-tauri/src/calendar.rs`). Only that event's title reaches the engine today (`take_active_title` → `set_meeting_title` in `live_control.rs`).
- **Model requests.** According to [own-key cues](own-key-cues.md), a request carries the cue on screen and up to four earlier cues, and never carries focus lines.

## Recommended behaviour

**When it fires.** It fires once per meeting. All of these must hold:

1. The session started from a calendar meeting with a known start and end: the prepared meeting, or the single event in the call-prompt window. Without that, there is no card.
2. The scheduled length is at least 20 minutes.
3. The trigger point has been reached: **10 minutes left** for meetings of 40 minutes or more, or **25% of the scheduled length left** (rounded down to the minute, at least 5) for shorter ones. A 30-minute meeting gets it at 7 minutes left, a 20-minute meeting at 5.
4. The session has been running for at least 10 minutes. This keeps it quiet for someone who joins late.
5. At least one Focus line is untouched.
6. The person can take it in: the slot is empty, there is no pause after another cue, cues are not paused, the session is not stopping, and the listener is not mid-turn (the existing `LISTENER_NEAR_MS` rule).

If condition 6 holds back the card, it waits. The window closes 3 minutes after the trigger point (for example, between 10 and 7 minutes left). If the card has not shown by then, it is skipped and never shown late.

It is timer-driven, polled like the quiet live list's once-a-minute poll (`poll_live_list`). It does not depend on a transcript line. As a result it works the same with and without a cue model.

**When the meeting runs over.** Nothing fires after the scheduled end, and there is no "over time" card. A meeting that wraps up before the trigger point is left to the Still open card, which is also off in this build.

**What it says.** The lead is **Time check**. The statement is one line on a standard card and wraps to two at most:

- `10 min left · 2 of 4 focus lines not raised yet` (recommended)
- with one line open: `10 min left · 1 of 3 focus lines not raised yet`
- with all lines open: `10 min left · none of your 3 focus lines raised yet`

The minute count is the real time left when the card appears, rounded up. The source row is the label **Still to raise · from your focus** over `<line> · <line>`, truncated to one line with an ellipsis (the design's single `Still to raise: <line> · <line>` row became a label and a line so the label matches the card's other source labels). The card's text and screen-reader announcement (`cueAnnouncement`) carry the full lines. The wording says "raised", not "covered", because the check is a word match: it can tell that a topic has not been named, not that it has been settled.

Alternatives considered: naming the lines in the statement (`10 min left · Not raised: Contract sign-off · Pilot owner`; long lines break the one-glance read), or putting time second (`2 focus lines still open · 10 min to go`; the time is what makes this card different from Still open).

**Where it shows.** It uses the single existing cue slot and the existing card component, in the call dock and the notebook's cue area. It adds no new surface, no sound and no change of focus, and the arrival animation is the standard one. The height stays stable because it is the same card. It lasts the standard 18 s and can be held or dismissed. Like Said and Mentioned you, which ask for nothing, it leaves no pause behind it.

**How it relates to Still open.** It comes first, and a meeting gets at most one focus-coverage card. If a time check has shown, Still open does not fire at wrap-up. If no time check showed (no end time, a short meeting, or an early wrap-up), Still open works as today (both cards are off in the current build). If Still open has already shown, at an early wrap-up phrase, the time check does not follow it; the blind replay found the build missing this order, and it is now tested.

Alternatives considered: replacing Still open entirely (this loses ad-hoc and early-ending meetings), or showing both (two cards about the same list).

**Inputs and what is sent.** The inputs are the calendar event's start and end (already on this Mac), the Focus lines and their touched flags. There is **no model call and nothing leaves the device**. Implementation must keep two requirements, and test both:

- A time check card on screen, or in the earlier-cues list, is left out of model requests. It holds Focus lines, and own-key requests promise never to carry them.
- Like Still open, it is left out of a saved meeting's record.

**Setting and default.** It is **on by default**, with an off switch in Settings next to the other cue settings: "Time check near the end of calendar meetings". The default follows the owner's rule that "defaults should just work" (owner, 1–2 December 2026). It also fits the rare-cue rule, because it fires only when the person both prepared Focus lines and joined a calendar meeting, it is limited to one card per meeting, and it takes the place of Still open, so it adds no extra card. It shows under every timing setting, including Focused, because by definition it is about the focus.

Alternative considered: off by default. Few people would find it, and it would never be judged on real meetings.

## Edge cases

| Case                                                                         | Behaviour                                                                                                                                                                |
| ---------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Calendar not connected, or ad-hoc meeting                                    | No end time, so there is no card and no prompt to connect a calendar. Still open covers wrap-up only once its gate opens.                                                |
| Focus empty                                                                  | No card. A bare "10 min left" repeats the clock the person already has.                                                                                                  |
| Two candidate events (back-to-back or overlapping) and no prepared selection | No end time, so there is no card. The wrong meeting's end is worse than silence.                                                                                         |
| Calendar event edited during the meeting                                     | The end captured at Start is used. Re-reading the calendar mid-meeting is out of scope.                                                                                  |
| Clock change (time zone, NTP, wake from sleep)                               | Calendar end and now are both epoch time, so a time zone change does nothing. A jump that lands inside the window can still fire; a jump past the window skips the card. |
| Focus lines edited mid-meeting                                               | Kept lines keep their touched flag (`set_focus` already does this). The count uses the lines as they are when the card appears.                                          |
| Session stopped and continued (resume)                                       | Uses the same end if the session was started from the same meeting. Whether the time check or Still open has shown carries over, so the meeting still gets one card.     |
| Interview session type                                                       | Same rules. Focus lines are just as useful there.                                                                                                                        |

## How it will be tested

- **Rust engine tests, fictional meetings, fake clock.** These cover:
  - The card fires once at the trigger point with untouched lines.
  - No card when:
    - all lines are touched
    - there is no end time
    - the meeting is under 20 minutes
    - it is within the first 10 minutes
    - the meeting is past its end
  - It waits for a busy slot or a listener turn, and skips once the window closes.
  - The copy for one line, some lines and all lines open.
  - A clock jump into the window and a jump past it.
  - It works with a fake evaluator connected.
  - Still open is suppressed after a time check, and the time check after Still open, also across a resumed session.
  - With `TIME_CHECK_ENABLED` false, the card never fires and the stored setting still reads on.
  - The card is left out of model requests and kept records.
- **Browser test.** The card renders with the lead, statement and truncated source row at the same height as other cues, and passes axe. The specimen passes `npm run test:borders`.

## How it will be judged

1. **Blind replay check.** The meetings are fictional scenarios plus replayed real transcripts from the private lab folder. For each one, Focus lines are written _before_ reading the transcript, and the replay marks where the card would fire. A judge who did not write the feature rates each firing as helped, neutral or distracting, against a no-card control. The proposed bar is at least 10 meetings, 60% helped and at most 10% distracting, reported as blind figures only. No paid model call is needed to fire the card. Judging cost stays within the cue lab budget.
2. **Real-meeting trial.** The owner uses it in at least 3 real calendar meetings with Focus lines and notes whether it appeared, whether it was in time, and whether anything changed because of it.

**Readiness.** The blind check above ran and did not pass, so the card is off (see the status at the top). The next blocker is a coverage signal that holds up under a new blind check; until then the gate stays closed. Acceptance check: in a real calendar meeting with an untouched Focus line, the card appears once between the trigger point and 3 minutes after it, causes no layout jump and sends nothing off the device.

## Blind replay result (12 December 2026): does not pass

**Method.** The check followed step 1 above.

- **Meetings.** There were 19: 12 real meetings replayed from the private lab folder and 7 fictional role-play design meetings from a public corpus.
- **Focus lines.** These were written from each meeting's title or kind only, before any transcript was opened, and then hashed. Two lines that the app's Focus validator refused were reworded from the title, also before any transcript was opened.
- **Calendar length.** A length named in the title was used. Otherwise it was the standard slot nearest the transcript's length (30, 45, 60 or 90 minutes).
- **Replay.** Every transcript line was fed through the merged engine at `bc386412` (card on, before PR #816) on a fake clock that ticked once a second, with default settings, by a private test harness that was not committed. No reimplementation was used.
- **Pre-registration.** The bar (at least 10 meetings, at least 60% helped, at most 10% distracting), the judge instructions and the item format were written and hashed before any item was built.
- **Judge.** One blind judge rated each card, Codex `gpt-6-astra` on the subscription runner at $0. For each card it saw the transcript up to the card, the next 5 minutes, and the card against a no-card control in random order. Its labels were hashed before the key was joined. There were two recorded deviations, both written before any label existed: the runner allows at most a 60 s deadline per item, and the dispatch cap went up by the 3 refused dispatches. Real meeting text, titles and names stay in private storage.

| Measure                       |                    Result |          Bar |
| ----------------------------- | ------------------------: | -----------: |
| Meetings replayed             | 19 (12 real, 7 fictional) |            — |
| Meetings where the card fired | 17 (10 real, 7 fictional) |  at least 10 |
| Card rated helped             |              0 of 17 (0%) | at least 60% |
| Card rated neutral            |                   0 of 17 |            — |
| Card rated distracting        |           17 of 17 (100%) |  at most 10% |
| No-card control rated neutral |                  17 of 17 |            — |

In the two meetings where the card did not fire, the transcript ended before the trigger point.

**Which part fell short.** Both rating bars failed: helped (0%, bar 60%) and distracting (100%, bar 10%). Only the meeting-count bar was met. The judge gave the same reason for every card: the card said Focus lines were "not raised" when the conversation had already dealt with them in other words. The word match recorded few lines as touched, so 11 of the 17 cards said none of the lines had been raised. This is the "False not raised" risk below, and it happened on every card. In several meetings, the judge noted that at least one line really was still open. The firing time was not the problem. The claim about which lines are open was.

**Also found.** In one meeting, Still open fired at an early wrap-up phrase 45 minutes in, and the time check then fired at 50 minutes. The design calls for at most one focus-coverage card per meeting, but the build tested here only suppressed Still open after a time check, not the reverse. PR #816 fixed this: a meeting now gets one focus card.

**Proposals and what has happened to them.**

1. Stop claiming coverage from the word match. One option keeps the time and lists the Focus lines as a reminder, for example `10 min left · your focus` over `<line> · <line>`, with no "not raised" count. The other finds a coverage check that holds up under a blind judge before any count is shown. This is still open; it is the next blocker above.
2. Skip the time check when Still open has already shown. Done in PR #816.
3. Decide whether the card stays on. PR #816 turned it off behind `TIME_CHECK_ENABLED` until a better signal passes a new blind check.

The bar itself is unchanged. With 0 of 17 rated helped, no reasonable threshold would pass the current wording.

## Still open blind replay (12 December 2026): inconclusive, too few cards

This check looked at the existing Still open card on its own, with the time check turned off. It changed no code, wording or threshold.

**Method.**

- **Build.** The merged engine at `0adc2243`, which includes PR #816. `TIME_CHECK_ENABLED` is false, so no time check fired.
- **Meetings.** The same 19 meetings as the U12 check (12 real, 7 fictional), with the same Focus lines. Those lines had been written from titles only and sealed before any transcript was read, and none was edited. Because these meetings were reused, this is a diagnostic check, not a held-out validation.
- **Replay.** The same private harness pattern as U12: every transcript line through the engine, a fake clock ticking once a second, default settings, no cue model. The harness was not committed. Nothing was added to any transcript, so every wrap-up line counted is one the meeting really had. For each wrap-up line, the harness recorded why Still open did or did not fire.
- **Pre-registration.** The bar, the judge instructions, the item format, the randomization and the rule for too few firings were written and hashed before the replay ran. The bar was the U12 one: at least 10 meetings with a card, at least 60% helped, at most 10% distracting. If fewer than 10 meetings fired, the result would be "inconclusive: too few cards" whatever the ratings, and any cards would still be judged as a diagnostic.
- **Judge.** The same blind judge, run the same way as for U12: Codex `gpt-6-astra` on the subscription runner, $0, a 60 s deadline and one stateless request per item. It saw the transcript up to the card, the next 5 minutes, and the card against a no-card control in random order. It was not shown the implementation or the U12 result. Its label was hashed before the key was joined.

| Measure                                      |                    Result |         Bar |
| -------------------------------------------- | ------------------------: | ----------: |
| Meetings replayed                            | 19 (12 real, 7 fictional) |           — |
| Meetings where Still open fired              |   1 (1 real, 0 fictional) | at least 10 |
| Meetings with no sentence-opening wrap-up    |                  18 of 19 |           — |
| Meetings with a wrap-up line, card not shown |                         0 |           — |
| Card rated helped / neutral / distracting    |                 0 / 0 / 1 |           — |
| No-card control rated neutral                |                    1 of 1 |           — |

**Why it did not fire.** In all 18 meetings without a card, no line opened a sentence with a wrap-up phrase (`wraps_up`), so Still open was never considered. No wrap-up line was lost because every Focus line was already touched, or because another cue held the slot. One more count was not pre-registered: a wrap-up phrase appeared anywhere in a line in 7 of the 19 meetings, 8 lines in all, and only 3 of those came in the last fifth of a transcript. Meetings here rarely close with the listed phrases, and when they do, the phrase seldom opens a sentence. The one card fired about four-fifths of the way through its meeting and listed 2 of 3 Focus lines.

**Result.** Inconclusive: too few cards (1 firing, bar 10). The bars were not lowered. The one card was rated distracting and its control neutral. One card cannot show a rate, but it points the same way as U12, not the other way.

**Limitations.** The corpus was reused, it was small, and the Focus lines were written from titles. Only the path without a cue model was replayed. In a model session Still open is checked ahead of the model, but a model cue already on screen could still block it, which this check did not exercise. Some transcripts may stop before the closing remarks; this was not measured.

**Next acceptance check.** Still open cannot be shown to help with this trigger on this corpus. Any change to its trigger or its coverage signal is a separate design that is shown before it is built. That change then needs a blind replay under the same protocol on meetings not used to tune it: at least 10 natural firings, at least 60% helped and at most 10% distracting. Until then the card is gated off; see the next section.

## Still open release gate (12 December 2026)

**Decision.** Still open is off in this build, as a temporary release gate. This is not a finding that the card fails to help: the replay above is inconclusive, and the card's benefit has not been measured either way.

**Why.** Still open makes the same claim from the same word match as the time check: the Focus lines it lists as "Not covered" are the ones no transcript line matched. In the U12 replay, that claim was wrong on all 17 cards, because meetings covered their Focus lines in other words. The one Still open card above was judged distracting for the same reason. Until a coverage signal passes a blind check, a card that may call discussed topics "not covered" stays off.

**What changed.** `STILL_OPEN_ENABLED` (false) in `src-tauri/src/engine.rs` stops `maybe_still_open` from firing, in rule-only sessions and in sessions with a cue model alike. A wrap-up line now goes on to the usual rules and, with a model, to the model. Focus lines, focus matching, Focused mode, the time check's own gate and every other cue are unchanged. There is no setting for it. Fictional Rust tests check the gate as built in a rule-only session, a model session and a resumed calendar meeting on a fake clock, and run the card's logic behind a test-only override.

**Next acceptance check.** First, a coverage approach shown as a design. Then an independent blind replay on meetings not used to tune it, with at least 10 natural firings, at least 60% helped and at most 10% distracting. Only after that come native and real-meeting checks, each separately authorized.

## Risks

- **False "not raised".** The word match misses a topic discussed in other words, so the card can point at something already dealt with. The "not raised yet" wording, a single card and the blind check address this.
- **Calendar time is not meeting time.** Meetings end early or run over. The card is a nudge, never a countdown, and nothing fires after the end.
- **Small audience.** It needs Focus lines and a calendar meeting. How often people write Focus lines is unknown, so the trial should record it.
- **Privacy regression.** If the card ever reaches a model request or a kept record, Focus lines would leave their boundary. Both requirements have tests listed above.
