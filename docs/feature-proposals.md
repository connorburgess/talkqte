# What would make TalkQTE worth opening every meeting?

Today, on a Mac with permissions and your own provider keys, TalkQTE can transcribe a call, show a running topic list and surface an occasional cue. You can bring in earlier notes, ask questions about one transcript, or only some of its lines, and request cited notes afterward. Non-empty meetings save locally by default. If someone changes a deadline while you're taking notes, you still have to hunt for the change or send a question and wait. The app can't reliably tell you what went unmentioned or suggest an answer before you speak.

Live search, marks, catch-up and questions about selected lines are built. The [roadmap](../ROADMAP.md) tracks the remaining checks for following a call while looking back. The estimates below describe the original proposals. “Local” means no additional provider call beyond the processing already chosen for the meeting.

## Decisions, 15 December 2026

- **First-round order, revised below** — 1 live search, 5 follow-up, 4 loose ends, 2 marks, then 3 catch-up. Follow-up and loose ends connect this week’s commitments to next week’s meeting.
- **Deferred** — 6 selected-exchange Ask. Review the test request count and cost ceiling after the five builds. The owner approved building it on 25 December 2026, without any provider request.
- **Declined** — 7 comparing records needs too much history to help early. Revisit 8 direct export only if people using 5 want to skip the paste and account access is approved.

## 1. Find a phrase while the call continues

Someone asks which delivery date changed. Type “delivery” in the live transcript, step through matching lines with their neighbors and choose **Back to live** when you're ready.

**Why open it?** Check the speaker's exact words without interrupting or waiting for Ask. Saved meetings already have [transcript search](meeting-history.md). This brings it to the moving transcript.

**First version** · 2 days · Local. **Proof** · A new match arrives while you're reading an earlier date. Your position stays put, Next reaches the correction and Back to live follows new speech again.

## 2. Mark the moment you want to come back to

A supplier mentions a fee just as the conversation moves on. Press **Mark** once, then open the time-stamped line from a short list when it's your turn.

**Why open it?** Keep listening without typing a reminder or remembering the exact phrase.

**First version** · 2 days · Local, current session only. **Proof** · Two marks a minute apart return to the right lines, removing one leaves the other intact and the next session starts empty.

**Built in #859.** The fictional browser checks covered marking, jumping, removal and session reset. PRs #861, #862 and #864 cover restored echo lines, their marks and keyboard focus as the visible lines change. When an echo correction regroups a line, keyboard focus stays on the same visible action, **Mark** or **My definitions**. Choosing **It was me** puts focus on **Mark** when that button is visible. The app’s Rust core now holds the marks for the running session and drops one when its line is removed or becomes a likely echo. Native use has not been tried.

**Kept with the meeting.** Approved on 25 December 2026. Marks are now saved with the meeting. In **Meetings**, **Marks** lists them, jumps to the line, plays the recording from there and removes one with **Undo** ([behavior and limits](meeting-history.md)). A new session still starts without marks. Adding a mark to a saved meeting and including marks in exports are not part of this version. Playing a real recording from a mark has not been tried.

## 3. Catch up after stepping away

You're called to the door during a planning call. On return, choose **Last two minutes** and read a still view of the recent exchange beside the last topic the live list identified. Its update time is measured from the start of the call. The topic can predate the excerpt.

**Why open it?** Rejoin without asking for a recap or guessing a search term.

**First version** · 2 days · Local. **Proof** · New speech leaves the excerpt still, the excerpt says so when audio is known to have been missed in this session without claiming when, and closing returns to the latest line.

**Built in #860.** The live session reports audio loss without timestamps, so a warning applies to the session as a whole. The excerpt keeps its original wording while open. Lines can disappear when their sources are removed. If the topic disappears or an audio warning arrives while you’re reading farther down, the excerpt keeps a visible line in place when the remaining scroll range allows.

## 4. Bring last week's loose ends to this call

At the next planning meeting you open last week's kept notes and tick two open questions. They appear on a private checklist beside this call, where you can cross one off yourself.

**Why open it?** Start a recurring meeting with unfinished business in sight, without relying on the failed [automatic coverage check](focus-coverage-design.md).

**First version** · 3 days · Local, session only. **Proof** · Only checked questions appear, speech never marks one done and the checklist stays out of provider requests and exports.

**First slice built** (PR #885, PR #887; fictional Rust and browser coverage; native desktop, VoiceOver, real-meeting, and four-of-five human evaluation remain open). See [Since last time · first slice design](loose-ends.md). Confirmed commitments from proposal 10 can now [join the same checklist](loose-ends.md#bring-a-confirmed-commitment). A question whose saved line is unchanged stays when its meeting changes, and one that leaves [says why](loose-ends.md#when-an-open-question-leaves).

## 5. Make a follow-up from selected commitments

At wrap-up, you select two actions from reviewed meeting notes and inspect their cited lines. Edit the short handoff and choose **Copy** to paste it into your team's existing tool.

**Why open it?** Turn a long record into something a colleague can act on without sharing the transcript.

**First version** · 2 days · Local with existing notes. **Proof** · Preview and clipboard agree exactly, a missing owner stays blank and nothing is sent automatically.

**Built in #854** (accessibility polish in PR #884; fictional Rust and browser coverage; native clipboard, relaunch deletion, and post-call usefulness remain open). See **U15** in the [roadmap](../ROADMAP.md#first-usable-version).

## 6. Ask about just the exchange you select

Two teams discuss different budgets in one call. Select the second exchange, review its boundaries and ask “What amount did we settle on?” in a separate conversation.

**Why open it?** Limit what leaves the device and keep unrelated numbers out of the answer.

**First version** · 4 days · One paid request per Send, with separate approval for provider testing. **Proof** · A fictional request contains only the selected lines and question, excludes prior chat and rejects citations outside the selection.

**Built.** [Select lines](live-questions.md#only-the-lines-you-select) works in the live transcript and in saved meetings, tested with fictional meetings and authored replies. [One paid run](live-questions.md#one-run-with-a-real-provider) of ten fictional questions met the proof above, outside the app. VoiceOver and the installed app are unchecked.

## 7. Compare two meeting records

A date in today's kept notes differs from last week's. Open the two cited decisions side by side and follow each back to its transcript.

**Why drop it?** Useful in a dispute, but it requires two saved meetings with cited notes before it helps once.

**First version** · 3 days · Local. **Proof** · Each citation opens the correct meeting even when the two timestamps match.

## 8. Send a recap directly to a notes app

At the end of a call you choose a destination page and preview the recap. Confirm once and open the saved page from TalkQTE.

**Why drop it?** It saves a paste, but adds account access and the risk of sending to the wrong place. Try 5 first.

**First version** · 5 days · One explicitly enabled integration, account access and hands-on approval for a test destination. **Proof** · Cancel sends nothing, the destination matches the preview and retrying after a lost reply creates no duplicate.

## Round two · From one call to the next

I'd try 9 first. If people come back to check earlier decisions, 10 lets them follow a promise across different calls. Keep 11 at the research stage. These are proposed checks on fictional material. None requires a provider call or new recording. The time estimates include deletion tests. Any study with people needs separate approval.

### Round two decisions, 15 December 2026

Build 1, then 5, then 9 with [4 as its first step](loose-ends.md), then 10, 2 and 3. Design 5 so a confirmed action can later keep its source in 10. People link identities explicitly. Build deletion into each first version. Calendar access, research with people and use of private material require separate approval.

Accept 11 only as a fictional offline test. Someone who has never seen the matcher must write the cases and expected sources. Freeze both before running anything.

### 9. Since last time

Before a weekly planning call, choose **Link meetings** and select two or more saved meetings in order. See cited decisions, open questions and actions immediately, newest meeting first, and follow any line back to the words behind it.

**Why open it?** See why the venue changed without rereading two transcripts. No pairing is required. Optionally link two entries to mark a change and show both sources. Never infer a change or resolution. The page lists old questions under **Open questions**, as the notes had them.

**First version** · 5 days · Local. A named series works without a calendar. A repeating calendar event can now suggest the series after a call, with no added permission ([proposal 18](#18-a-series-suggested-by-the-calendar)). A repeated title alone never links meetings.

**Proof and stop** · Give someone two similar fictional series and five changes to find. Continue only if they find at least four faster than by opening the records separately and every cited line opens the correct source. Stop on any mix-up between series.

**Delete** · Delete a meeting in Meetings to remove its membership, entries and cached excerpts. Remove comparisons that used it on either side. Rebuild the page from surviving sources.

**First slice built** (PR #885, PR #887; explicit linking, newest-first kept-note extraction with saved note-line citations, unlink/dissolution, and fail-closed deletion invalidation; covered by fictional Rust and browser tests). Native desktop checks, VoiceOver, real meetings, and the four-of-five lookup comparison with people remain open. See [Since last time · first slice design](loose-ends.md).

**Pair two entries.** Approved on 25 December 2026. Choose one entry from each of two linked meetings and keep them side by side with both sources. TalkQTE never suggests a pair and never says that anything changed. Fictional Rust, Chromium and WebKit checks only. See [Pair two entries](loose-ends.md#pair-two-entries).

### 10. Commitments across meetings

During wrap-up, review an action beside its quote, correct who promised what and choose **Confirm**. Before the next call, filter confirmed commitments by person, revisit the citation and close completed work.

**Why open it?** A promise made on a supplier call can matter at the next planning call. Unconfirmed suggestions stay out of the list. Missing owners and dates stay blank.

**First version** · 5 days · Local, starting with existing cited actions. Keep the person's corrections separate from the quoted words. Require fresh confirmation if the underlying action changes.

**Proof and stop** · Across three fictional calls, confirm four of six actions, correct one and close one. Reopen to find exactly three open and one closed, each with the right source. Stop if an unconfirmed promise appears, two similar names get combined or a correction rewrites a quote.

**Delete** · Delete the source meeting to remove its commitments, including edits, closed history and search entries. Recheck after restart. Keep independently confirmed items from other calls separate.

**First version built** (PR #886, PR #889; Rust co-located storage and Notebook wrap-up + Meetings **Commitments** UI, with exact-match person filtering, separate immutable quotes, stale reconfirmation on notes edits, saved note-line jumps, and atomic single/bulk deletion cleanup; covered by fictional Rust and Chromium/WebKit browser tests). Native macOS relaunch/deletion checks, VoiceOver verification, and real-meeting usefulness remain open. See [Confirmed commitments](meeting-history.md#confirmed-commitments-rust-backend-and-notebook-ui).

**Undo.** The last removed commitment [can be brought back](meeting-history.md#undo-after-removing-a-commitment) until the page is left. Fictional Rust, Chromium and WebKit checks only.

**Brought into a call.** Approved on 25 December 2026. Choose an open commitment before or during a call and it joins the private **Loose ends** checklist, checked against its source before it shows. Ticking it covers it for that call only. Fictional Chromium and WebKit checks only. See [Bring a confirmed commitment](loose-ends.md#bring-a-confirmed-commitment).

### From a search result to the exact line

Someone remembers that a deposit was mentioned, but not in which call. Search **Meetings**, see the line in each match and open the meeting there.

**First version built** (approved 25 December 2026; fictional Rust and Chromium/WebKit tests only). Results come from the existing word search, on this Mac, with nothing new stored. A result that no longer matches its meeting is refused rather than opened elsewhere. VoiceOver, the installed app and use with real meetings remain open. See [saved meetings](meeting-history.md).

### 11. Meeting memory · research only

**Not going ahead as designed.** The [offline result](meeting-memory-rules.md#result--stop) showed 11 wrong references in 25 displays and 26 missed opportunities out of 40.

Someone mentions the rehearsal room during a call. A quiet panel shows a dated line from a meeting you chose, with a link to its source and no advice or claim about what went unsaid.

**Why investigate?** A past decision may help while the topic is still active. Earlier [coverage](focus-coverage-design.md) and [reply timing](suggested-answers.md) results leave this question open. A wrong reference could still distract someone.

**First version** · 2 days for an offline test only. Match a distinctive topic phrase or unambiguous person label against a local index of selected past items. Show at most one item. Leave ties blank.

**Proof and stop** · Before writing cases, publish the [offline test rules](meeting-memory-rules.md) separately for review and checks. Freeze 60 fictional mentions across recurring meetings, 40 with one useful source and 20 with none, including similar names and superseded decisions. Set expected sources before replay. Measure from delivery of the completed transcript line to the first frame with a readable item and citation. This excludes speech recognition delay.

Require all three conditions. At most 5% of displayed items may be wrong, at most 10% may take over one second, and at most 8 of 40 useful opportunities may lack the correct item. Count a wrong selection as a miss on a useful opportunity. Stop if any limit is exceeded or nothing appears. Missing timing data leaves speed unresolved. A pass on these 60 cases means only “worth a next step”. Live delay and attention costs would remain unknown. A live panel needs a new decision.

**Delete** · Delete a meeting to remove its indexed phrases, names, cached results and any visible reference. Discard pending results from that source. Repeat the mention after restart and stop if the deleted item returns.

## Round three · Make the pieces add up

Proposed on 25 December 2026. Until then, everything across meetings started from notes a provider writes on request, and the one cheap thing a person does during a call, pressing **Mark**, could be seen afterwards only by opening the saved meeting. Items 12, 13, 14 and 18 are built, and the local half of 16. Drafting a follow-up from marks is not offered: it [failed its deciding test](live-questions.md#the-deciding-test) on 26 December 2026, no more tuning of that design is planned, and only a Rust part that no page uses is in `main`.

### 12. Wrap-up page

Stop a supplier call. The ended session shows the lines you marked, the checklist rows you never ticked and the topics. Open a mark at its line, or choose **Bring to next call** on a row.

**Why open it?** The call ends with what you flagged and what you left unticked, instead of only a saved file.

**First version built** · Local, in the ended session's Focus column; no provider request, stored format, permission or prompt. Marks are read from the saved meeting. Unticked rows are held in memory only while that page is on screen. **Bring to next call** stores the row's choice again, as [item 14](#14-before-this-call) does, so it is there after a quit. See [After Stop](loose-ends.md#after-stop-what-was-not-ticked). Covered by fictional Chromium and WebKit tests; the installed app, VoiceOver and real calls remain open.

**Proof and stop** · Fictional session: two marks, one of two rows ticked. The page shows exactly those; a window that closes before it opens shows no checklist. Stop if any checklist text reaches a saved file or a request.

**Delete** · Leaving the page drops the rows. Marks go with the meeting.

### 13. A mark becomes an item

Open a saved meeting. Beside a line you marked, choose **Keep as commitment** and type who it is for, and when if you know. It is now in **Meetings → Commitments**, where you can correct it, close it, or bring it to the next call.

**Why open it?** A mark made during the call turns into something to follow up, without asking a provider for notes.

**First version built** · Local; no provider request, spend, permission, new file or format version. One action only: **Add to follow-up** and carrying a bare marked line are not built. The commitment stores the line's time, place and a fingerprint of its words, never the words, and a line that changed shows none of its old words. See [Commitments from a marked line](meeting-history.md#commitments-from-a-marked-line). Covered by fictional Rust tests and Chromium and WebKit tests; the installed app, VoiceOver, an older build and whether anyone uses it remain open.

**Proof and stop** · Three fictional calls with seven marks: four kept, one corrected, one closed, and three open after reopening, each with its line. Stop if an edited or echoed line ever shows its old words, or if a mark alone makes a commitment.

**Delete** · Remove the commitment, or delete the meeting. Removing the mark keeps the commitment and says so.

### 14. Before this call

Before the weekly supplier call, open the series' **Since last time** page. At the top are the commitments still open, below them last week's open questions and the lines you marked. Tick five. Quit, come back tomorrow, start the call: the five are on the checklist beside it, unticked.

**Why open it?** What you chose to raise is still chosen when the call starts, also after TalkQTE was closed in between.

**First version built** · Local, on the existing page: no new page, tab, provider request, spend or permission. What is ticked is stored as IDs and numbers in `meetings/index.json`, never words, and every row on screen is read again from its meeting. The next live session takes the choices, whatever it is, and Stop empties the list; what was not ticked is offered once after Stop. A bare mark is shown but cannot be ticked. See [Before this call](loose-ends.md#before-this-call) and [Choices for the next call](meeting-history.md#choices-for-the-next-call). Covered by fictional Rust tests and Chromium and WebKit tests; the installed app, a real quit and relaunch, VoiceOver, an older build and whether anyone uses it remain open.

**Proof and stop** · Two fictional series with similar names, three meetings each. Tick five on one and two on the other, reopen: the first page shows exactly its five, the checklist all seven with their meetings. Stop if a row ever shows words its meeting no longer holds, if a row of one series shows on the other's page, or if a row's words reach a command or a stored file.

**Delete** · Untick, **Clear** on the checklist, or Stop. Deleting or unlinking a meeting removes its choices.

### 16. Lines from several meetings

Search “deposit” across Meetings. Add one line from each of three calls to a tray and read them in date order.

**Why open it?** Search finds a line; this answers a question that spans calls. It needs no notes and no pairing.

**First version built** · The local half only, on the existing page: no new page, tab, command, stored format, provider request, spend or permission. The tray is in memory, holds 12 lines and is empty after a quit. Every row is read again from its meeting, and a line leaves when its meeting no longer holds it. Asking about only those lines is on hold and not built. See [the tray](meeting-history.md#keeping-a-meeting). Covered by fictional Chromium and WebKit tests; the installed app, VoiceOver and whether anyone uses it remain open.

**Proof and stop** · Three fictional calls, one line from each, added in another order: exactly those three in date order. Edit one line and delete one meeting: both rows leave, each said once, and the third stays. Stop if a row ever shows words its meeting no longer holds, or if a row's words reach a file, storage or a provider.

**Delete** · Take a line off, **Empty tray**, or quit. Deleting a meeting removes its lines.

### 18. A series suggested by the calendar

Stop the second weekly planning call you prepared from the calendar. The ended session asks once: "Part of Thursday planning?" Press **Link meetings** and the two saved meetings become a series; later ones join when they are saved.

**Why open it?** Since last time works only for meetings someone remembered to link. The calendar already knows which meetings repeat.

**First version built** · Approved on 25 December 2026. Local. Google Calendar only: one more field in the list request the sync already makes, no new scope or prompt. A fingerprint of the repeating event is kept with the saved meetings' IDs in `meetings/index.json`, never the event ID or title. **Not a series** is remembered. **Settings → Capture & prompts → Suggest a series for repeating meetings** is off until the person turns it on, since 29 December 2026; off removes every fingerprint. See [A series suggested by the calendar](loose-ends.md#a-series-suggested-by-the-calendar). Covered by fictional Rust, Chromium and WebKit tests; no real calendar account, installed app or VoiceOver yet.

**Proof and stop** · Two fictional repeating events with the same title never link; a one-off event leaves the list of meetings byte for byte unchanged; the first occurrence shows nothing. Stop if a repeated title could ever link, if a new scope is needed, or if an event identifier would be stored unhashed.

**Delete** · A deleted meeting leaves its record. **Delete all meetings**, the setting turned off, **Reset settings**, and disconnecting the account remove the fingerprints. Series already linked stay as ordinary series.

## A rundown of the meeting · designed, not built

### 19. Rundown

Open last week's fair planning call. At the top are four moments: who said what, and when. Press **Play rundown** and hear each one, about thirty seconds in all, with its caption and the screen that was up.

**Why open it?** See how a meeting went without rereading it, from moments that can each be checked against their line. Proposed by the owner on 30 December 2026.

**Designed, not built.** Three to five real moments of a saved meeting, with no generated voice, picture or video. Marks and commitments come first and can make one with no provider request; otherwise one request chooses the rest. See the [design](rundown-design.md) and its [specimen sheet](brand/rundown.html). **U19** in the [roadmap](../ROADMAP.md#first-usable-version).

**Proof and stop** · A blind replay on invented and public meetings, with the bars set first: at least 60% of chosen moments among those a blind judge marked as important, at most 5% of captions wrong or misleading, and at most $0.01 per meeting hour. Not run. It is not on by default until that passes.

**Delete** · **Remove** on the rundown, or delete the meeting. No audio or picture is copied, so there is nothing else to remove.
