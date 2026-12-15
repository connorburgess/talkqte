# What would make TalkQTE worth opening every meeting?

Today, on a Mac with permissions and your own provider keys, TalkQTE can transcribe a call, show a running topic list and surface an occasional cue. You can bring in earlier notes, ask questions about one transcript and request cited notes afterward. Non-empty meetings save locally by default. If someone changes a deadline while you're taking notes, you still have to hunt for the change or send a question and wait. The app can't reliably tell you what went unmentioned or suggest an answer before you speak.

**Build 1 first.** Finding the exact words while people are still talking solves a problem on the first call, even without a meeting history. It also gives 2 and 3 a place to take you. I'd build 1–3, keep 4–6 in reserve and drop 7–8. Pick by number. Estimates cover a first version with fictional tests. “Local” means no additional provider call beyond any processing already chosen for the meeting.

## Decisions, 15 December 2026

- **Accepted in build order** — 1 live search, 2 marks, 3 catch-up, 5 follow-up, then 4 loose ends. Follow-up comes before preparation because it gives people something to take away from the call.
- **Deferred** — 6 selected-exchange Ask. Review the test request count and cost ceiling after the five builds.
- **Declined** — 7 comparing records needs too much history to help early. Revisit 8 direct export only if people using 5 want to skip the paste and account access is approved.

## 1. Find a phrase while the call continues

Someone asks which delivery date changed. Type “delivery” in the live transcript, step through matching lines with their neighbors and choose **Back to live** when you're ready.

**Why open it?** Check the speaker's exact words without interrupting or waiting for Ask. Saved meetings already have [transcript search](meeting-history.md). This brings it to the moving transcript.

**First version** · 2 days · Local. **Proof** · A new match arrives while you're reading an earlier date. Your position stays put, Next reaches the correction and Back to live follows new speech again.

## 2. Mark the moment you want to come back to

A supplier mentions a fee just as the conversation moves on. Press **Mark** once, then open the time-stamped line from a short list when it's your turn.

**Why open it?** Keep listening without typing a reminder or remembering the exact phrase.

**First version** · 2 days · Local, current session only. **Proof** · Two marks a minute apart return to the right lines, removing one leaves the other intact and the next session starts empty.

## 3. Catch up after stepping away

You're called to the door during a planning call. On return, choose **Last two minutes** and read a still view of the recent exchange beside the current topic.

**Why open it?** Rejoin without asking for a recap or guessing a search term.

**First version** · 2 days · Local. **Proof** · New speech leaves the excerpt still, a capture gap is visible when known and closing the view returns to the latest line.

## 4. Bring last week's loose ends to this call

At the next planning meeting you open last week's kept notes and tick two open questions. They appear on a private checklist beside this call, where you can cross one off yourself.

**Why open it?** Start a recurring meeting with unfinished business in sight, without relying on the failed [automatic coverage check](focus-coverage-design.md).

**First version** · 3 days · Local, session only. **Proof** · Only checked questions appear, speech never marks one done and the checklist stays out of provider requests and exports.

## 5. Make a follow-up from selected commitments

At wrap-up, you select two actions from reviewed meeting notes and inspect their cited lines. Edit the short handoff and choose **Copy** to paste it into your team's existing tool.

**Why open it?** Turn a long record into something a colleague can act on without sharing the transcript.

**First version** · 2 days · Local with existing notes. **Proof** · Preview and clipboard agree exactly, a missing owner stays blank and nothing is sent automatically.

## 6. Ask about just the exchange you select

Two teams discuss different budgets in one call. Select the second exchange, review its boundaries and ask “What amount did we settle on?” in a separate conversation.

**Why open it?** Limit what leaves the device and keep unrelated numbers out of the answer.

**First version** · 4 days · One paid request per Send, with separate approval for provider testing. **Proof** · A fictional request contains only the selected lines and question, excludes prior chat and rejects citations outside the selection.

## 7. Compare two meeting records

A date in today's kept notes differs from last week's. Open the two cited decisions side by side and follow each back to its transcript.

**Why drop it?** Useful in a dispute, but it requires two kept records with cited notes before it helps once.

**First version** · 3 days · Local. **Proof** · Each citation opens the correct meeting even when the two timestamps match.

## 8. Send a recap directly to a notes app

At the end of a call you choose a destination page and preview the recap. Confirm once and open the saved page from TalkQTE.

**Why drop it?** It saves a paste, but adds account access and the risk of sending to the wrong place. Try 5 first.

**First version** · 5 days · One explicitly enabled integration, account access and hands-on approval for a test destination. **Proof** · Cancel sends nothing, the destination matches the preview and retrying after a lost reply creates no duplicate.
