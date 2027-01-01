# Rundown · design

**Designed, not built.** Nothing in TalkQTE makes, stores, plays or sends a rundown. This page and its [specimen sheet](brand/rundown.html) exist so the owner can look at the idea before deciding. No provider request was made and nothing was spent to write them. Every example is invented.

The idea, from the owner on 30 December 2026: a short "rundown" of how a meeting went, about thirty seconds, made by a button or by itself, at the top of the meeting when you open it.

## What it is

A rundown is three to five moments of one saved meeting, in the order they happened. Each moment has:

- a caption of one line, at most 90 characters;
- who said it and when;
- the clip of it being said, when the meeting has a [local audio recording](meeting-history.md#playback-files-and-deletion);
- the shared screen that was up, when the meeting has a [picture](meeting-history.md#pictures-of-shared-screens) of one.

Every moment opens its line in the transcript. **Play rundown** runs the moments in order with captions on.

**No generated media.** There is no synthetic voice, generated picture or generated video. The sound is the meeting's own recording and the picture is the meeting's own shared screen. This departs from the owner's "can gen whatever we want" for one reason: a real moment can be checked against its line, and generated accounts of meetings have been wrong in this project's own blind tests (overstated decisions and wrong owners in the [live list rounds](own-key-cues.md#live-list)). The only generated words are the captions, each tied to a line the person can open and hear.

## Where the moments come from

Two sources, in this order.

1. **Moments the person chose.** Lines marked during the call, and commitments kept from a marked line or confirmed from notes. These come first because a person already judged them worth keeping. Their caption is the person's own wording when a commitment has one, otherwise the line's own first sentence. No provider is asked and nothing new is stored.
2. **Moments a provider chooses.** One request after the meeting is saved fills the places that are left, up to five in all. It returns line numbers and a caption for each.

**From the person's moments alone.** A meeting with three or more marks or commitments gets a rundown with no provider request, no key and no cost. With more than five, the commitments come first, then the marks, spread across the meeting. With fewer than three, the person's moments are kept and a request fills the rest; without a provider the meeting shows no rundown, because one or two marks are already the **Marks** list.

Marks and commitments are not sent to the provider: [TalkQTE sends them to no provider today](../PRIVACY.md), and this design keeps that. The app puts the person's moments in place itself and drops a provider moment that covers the same lines.

## On the page

The rundown is the first section of a saved meeting, above **Your notes**. Since 1 January 2027 **View transcript**, the actions and the folder stand between the title and **Your notes**; the sheet was drawn before that, so its place among them is still to be drawn. See the [sheet](brand/rundown.html) for every state at 390 px and 1320 px.

- **Heading row.** **Rundown**, the number of moments and the running time, and one button: **Play rundown**, which becomes **Pause** while it plays.
- **Moments.** One row each: a play control for that moment when there is audio, the time, the speaker, the caption, and the line's own words under it. The words open the line in the transcript. A moment the person chose says **Marked** or **Commitment**.
- **Screen.** With pictures, the screen that was up shows beside the rows (above them at 390 px), labelled with its own time, because a picture is taken when the window holds still and can be older than the words.
- **Foot.** One line saying where the moments came from, and **Remake** and **Remove**.

**Playing.** Each clip starts at its line's time and ends at the line's reported end, cut at 8 seconds. The whole run aims at thirty seconds and never passes forty. Without audio each caption stays for a reading time of 4 to 6 seconds. The row being played is marked by a full background and the word **Playing**, not by colour alone. Nothing plays when a meeting opens.

**Touch first.** Every action is a visible button at least 44 px in each dimension. Nothing needs a key, a hover or a long press, so it works on a phone later. Pause is available at every moment. With Reduce Motion, captions and pictures change at once and the progress marks fill in whole steps.

## What it replaces, sits above and reuses

Below its [title, details and actions](meeting-history.md#the-top-of-a-saved-meeting), a saved meeting today shows **Your notes**, then **Focus**, kept **Meeting notes**, **Commitments**, **Cues shown**, **Ask**, **Audio**, **Marks**, shared screens and the transcript.

- **Sits above** all of them. It is the only new section.
- **Is not a summary.** It has no paragraph, no list of decisions or actions and no topics. It claims only that these lines were said. Kept **Meeting notes** stay the one written summary, where they are, and are never used to make a rundown.
- **Replaces nothing stored.** **Marks** stays, because it is a working list (play, **Keep as commitment**, remove with **Undo**) and can hold more than five. The rundown is read-only.
- **Not on the ended session.** The [Wrap-up page](feature-proposals.md#12-wrap-up-page) already lists the marks [after Stop](loose-ends.md#after-stop-what-was-not-ticked). Showing the same moments again there would be the duplication to avoid, so the first build adds nothing to the ended session or the companion. **Open** on the saved card leads to the rundown.
- **Since last time**, later: the **Last meeting** card could offer **Play rundown**. Not part of the first build.
- **Reuses** the audio player's bounded turn playback and its **Approximate** label, the picture thumbnail and viewer, the saved mark row, the jump from a search result to a line, the meeting notes check that every cited line was sent, and the commitments' way of pointing at a line by time, place and fingerprint.

## States

| State                     | What shows                                                                                                                |
| ------------------------- | ------------------------------------------------------------------------------------------------------------------------- |
| Being made                | **Rundown**, "Choosing moments…" and **Stop waiting**. The rows keep their room.                                          |
| Ready, audio and pictures | Screen, rows with play controls, **Play rundown**.                                                                        |
| Audio only                | Rows with play controls. No screen area.                                                                                  |
| Pictures only             | Screen and rows. Captions advance on a reading time.                                                                      |
| Neither                   | Rows only: captions that open their lines. **Play rundown** steps through them.                                           |
| Too short                 | Nothing. Under 3 minutes or 20 lines, no rundown is made or offered.                                                      |
| Provider off or no key    | The person's moments if there are three; otherwise one line naming the missing key, with a link to Settings.              |
| Failed                    | What went wrong in plain words, "Nothing was kept", and **Try again**. Nothing retries by itself.                         |
| A line that changed       | That row says its line is no longer in the transcript, or is hidden as a likely echo. No caption, no clip. Play skips it. |
| Older meeting             | **Make rundown**, with the provider, model and estimated cost beside it.                                                  |
| Remade                    | The new rundown and "Remade", with **Undo** until the page is left.                                                       |
| Removed                   | "Rundown removed", with **Undo** until the page is left, then **Make rundown**.                                           |
| After a resumed part      | "Made before the last part", with **Remake**.                                                                             |

## What it would send, keep and cost

### The request

One request per rundown, to the cue provider the person chose (Anthropic, OpenAI or Gemini), with the cue model, as **Ask** uses. It is the same projection of the transcript that a [meeting notes request](meeting-notes.md#what-is-sent-and-checked) sends: the lines with their times and speaker labels or names, likely echoes left out. It adds a fixed instruction and a schema.

|                                                                                       | Meeting notes today                      | Rundown request                                                                                                       |
| ------------------------------------------------------------------------------------- | ---------------------------------------- | --------------------------------------------------------------------------------------------------------------------- |
| Starts                                                                                | **Generate notes**, a press              | A press on **Make rundown**; by itself after Stop only once the [check](#the-check-before-it-is-on-by-default) passes |
| Model                                                                                 | Notes model (Claude Opus 5.5 by default) | Cue model (Claude Haiku 5.5 by default)                                                                               |
| Transcript                                                                            | Whole, with times and speaker labels     | The same                                                                                                              |
| Written notes                                                                         | Optional                                 | Never                                                                                                                 |
| Marks, commitments, Focus, title, cues, live list, shared-screen text, other meetings | Never                                    | Never                                                                                                                 |
| Audio and pictures                                                                    | Never                                    | Never                                                                                                                 |
| Reply                                                                                 | Up to 65 cited items                     | Up to 5 moments: 1 to 3 neighbouring line numbers and a caption each                                                  |

The same bounds as notes apply: 10,000 lines, 240,000 bytes of transcript and a 512 KiB request. A longer meeting is refused, never cut to its end. A reply is used only if every moment cites lines that were sent, and a name, date or number in a caption must be a whole word in its lines. A moment that fails is left out. Fewer than three left means no rundown, and the page says so. There is no automatic retry, no second provider and no repair request.

### What is stored

With the meeting, in its unencrypted `meeting.json`:

- for each provider moment, the line's place and time, a fingerprint of its words, and the caption;
- for each of the person's moments, a pointer to the mark or commitment and nothing else;
- when it was made, and by which provider and model.

Not stored: any audio, any picture, the line's words or the speaker's name. Those are read from the meeting each time, so a rundown never shows words its meeting no longer holds. A caption is new text about what someone said, kept until the rundown is remade or removed.

### Deleting

- **Remove** deletes the stored rundown and stops one being made again for that meeting until the person asks.
- Deleting the meeting, or **Delete all meetings**, deletes it with the file.
- A line removed or hidden as a likely echo takes its moment's caption off the page at once.
- Left out of Markdown exports, Ask, prior context, notes requests, search, the recovery copy and the companion. A build from before this version would drop it when it rewrites the meeting.

### Cost, estimated

Not measured. From the [recorded rates](operating-estimates.md#meeting-notes-and-ask): an hour's transcript is about 26,000 input tokens, the instruction adds about 1,500, and five captions with their line numbers are about 600 output tokens.

| Cue model                  | One rundown of an hour-long meeting |
| -------------------------- | ----------------------------------- |
| Claude Haiku 5.5 (default) | about $0.003                        |
| Claude Sonnet 5.5          | about $0.06                         |
| Claude Opus 5.5            | about $0.12                         |

That is about what one **Ask** question costs, and under 1% of the [typical $0.84 meeting hour](operating-estimates.md#total-per-meeting-hour-with-todays-defaults). A rundown made from the person's own moments costs nothing.

### For a person who does nothing

**In the first build, nothing changes.** No request is made that the person did not press for.

**If it later runs by default,** one thing changes: after Stop, once the meeting is saved, the whole transcript goes to the cue provider in one request, without a press. Today the transcript goes whole only when the person presses **Generate notes** or sends a question in **Ask**; during the call the same provider already receives nearly every line, a few at a time, for cues and the live list. PRIVACY.md and the line under **Ready for a meeting → Details** would have to say this before it ships.

It would run only:

- for a meeting that was saved, never under **Don't save**;
- once per meeting, and again once after a resumed part is saved;
- when cues were still on at Stop. **Turn off cues** for a session also means no rundown request for it;
- never for meetings saved before the feature existed. Those are sent only by **Make rundown**;
- never in a lab run.

**The off switch:** **Settings → Meetings → Make a rundown after each meeting**. Off stops the request. Rundowns already made stay until removed.

## Saving it as a video, later

Outline only. A saved file puts other people's voices and screens outside TalkQTE, where deleting the meeting no longer reaches them.

- **Made on this Mac**, from the same clips, into a file the person names in the system's save dialog. No provider, no upload, no link.
- **Told before saving:** the file holds other people's voices; TalkQTE can't remove or recall it once saved; telling them, and any consent the law requires, is the person's responsibility. The moments are listed so the person sees exactly what goes in.
- **Left out unless ticked:** shared screens, which can show more than the speaker meant to share, and speaker names.
- **Always left out:** the transcript, notes, anything not in the rundown, and moments whose lines are gone.
- **Marked as an excerpt:** the first frame says it is cut from a recording of a meeting, with the date.

It needs its own decision and its own check on a real file.

## The check before it is on by default

This project counts only blind-judged figures. Proposed bars, to be fixed and hashed before any run:

| Measure                                                                                                           | Bar                                              |
| ----------------------------------------------------------------------------------------------------------------- | ------------------------------------------------ |
| Chosen moments that a blind judge, working without the rundown, also put among the meeting's eight most important | at least 60%                                     |
| The same for lines picked at random, as a control                                                                 | the rundown must be at least 30 points above it  |
| Captions a second blind judge rates wrong or misleading against their lines                                       | at most 5%, and no meeting with more than one    |
| Wrong name, date or number in a caption                                                                           | counts as wrong                                  |
| Meetings with little in them (three invented)                                                                     | fewer than three moments returned, so no rundown |
| Cost from reported usage, default model                                                                           | at most $0.01 per meeting hour                   |

**What follows.** Pass on all: it can be on by default, after the disclosure above. Moments pass and captions fail: build it with the line's own words as captions and no model wording. Moments fail: it stays a press, or is not built.

**Size.** 24 meetings of 20 to 60 minutes, about 16 meeting hours: 12 invented and 12 from a public meeting corpus, none used to tune the prompt. Up to 120 moments. Two judges, at least one not a Claude model, each blind to which arm a moment came from. A zero-cost arm, the first cited line of each live-list topic, is judged beside it.

**Estimated cost.** About $0.05 to choose moments on Haiku 5.5, about $1 for a Sonnet 5.5 comparison, and about $2 to $3 for two judges reading 16 hours of transcript: about $4, with a $10 cap. An estimate from list rates, not a quote. It needs the owner's approval and the guard review first. **Nothing has been run.**

## What it waits for

- **Pictures.** Nothing takes pictures of shared screens yet ([**U10**](../ROADMAP.md#first-usable-version)). Until then no meeting has a screen to show.
- **Audio.** The local audio recording is off by default and macOS only. A meeting without one has no clips.

**First build, with what exists today:** the rundown at the top of a saved meeting, made from marks and commitments with no request, or by **Make rundown**; clips when that meeting was recorded; otherwise captions that open their lines. For a person who changed no setting, that is three to five captioned lines, not something to watch. The thirty-second run with voices needs the recording on, and the screens arrive with **U10**. No hint asks the person to turn recording on: the owner asked for less standing copy, and the setting says what it does.

**Not built on purpose:** nothing on a phone yet, no sharing, no export.

## Open questions for the owner

1. Is a rundown of real moments, with no generated voice or picture, the right thing to build?
2. Build the first slice (person's moments and **Make rundown**) before the blind check, or wait for it?
3. Approve the blind check at about $4, capped at $10?
