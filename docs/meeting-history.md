# Saved meetings

Built 24 November 2026 (distilled UI copy updated 25 November 2026). The notebook can keep a meeting after it ends, so it works as a record for someone with no other note-taker. This page describes what the code does. The evidence below is offline tests with fictional meetings. Installed development builds have saved real meetings on one Mac since December 2026 (ROADMAP **T6**, **T7**), but the checks under [What a real run must confirm](#what-a-real-run-must-confirm) have not been run.

## Capture disclosure and transcript retention

Transcript saving is independent of cue processing: turning cues off doesn't change what is saved. [Keeping a meeting](#keeping-a-meeting) says when a meeting or a recovery file is written, also under **Ask each time** and **Don’t save**. Saved meetings and recovery files can include the live question count, but [Ask](live-questions.md#follow-ups-and-retention) keeps question and answer text in memory only.

### Local saved-summary edits

In a saved meeting with kept meeting notes, **Edit meeting notes** opens a local editor.
**Save edit** stores a separate override; **Cancel edit** discards typing. The original
kept text remains in **Original kept notes**. That text may already include edits made
before Keep; it is not claimed to be the unedited provider response. **Revert edit…**
asks inline before restoring it. Nothing in this workflow calls a provider, regenerates
notes, changes transcript lines or validates edited claims as transcript evidence.

Each Save/Revert compares the exact saved ID and revision under the Rust store lock.
A concurrent change or deletion refuses the write. Successful changes advance revision,
withdraw pending saved Ask work and clear its displayed chat/citations. Export, search
and a later Prior context import use the effective edited notes; existing import bounds
and explicit sharing approvals still apply. Once edited, the original kept notes remain
protected even after Revert and a later linked notebook update; other notebook content
can still update. [Regenerating saved notes](saved-notes-regeneration.md) is a separate reviewed workflow.

Edits allow 1–40,000 Unicode scalar values, including tabs, carriage returns and newlines;
other control characters are refused. Full serialized meeting files retain the 16 MiB cap.
Both replacement files are prepared/flushed before either commits. These file renames
are not a crash-atomic transaction: if the meeting file commits but the index rename
fails, the error explicitly asks you to reopen and check before retrying. Ordinary save
failures preserve the editor draft; copy it before reopening. Navigation discards unsaved
typing, and late callbacks cannot replace the newly opened meeting. Local storage remains
unencrypted. Optional edit metadata is backward readable here; downgrading to an older
app that does not understand edits is not a preservation guarantee.

Acceptance: fictional revision/deletion/write-failure/revert/Unicode/pending-Ask regressions
and Chromium/WebKit editing journeys. Native filesystem failure/recovery and assistive
technology checks remain release gates; no model usefulness or billing claim follows.

## Keeping a meeting

By default, non-empty live sessions save automatically into local **Meetings** history when they stop, with a floating companion card to review, write cited notes, open, or delete right away. Lab runs never read, write, or auto-save to saved meetings.

- **Save automatically (default, `auto`).** When a live session with transcript lines or manual notes stops, TalkQTE saves it under a date-and-time title (for example, `"Meeting, 24 Nov 2026, 14:05"`), or under the calendar meeting's title if the session was prepared from one, without recording the captured application's name. The floating companion shows **`Meeting saved`** with counts only (lines and whether notes exist, never transcript text, notes, titles, IDs, or app names) plus **Write notes** (when transcript lines exist, bringing Notebook forward to the explicit confirmation plan), **Open** (shows this meeting in **Meetings**), **Delete**, and **Dismiss**. The ended notebook shows **Saved** and the title, and **Open in Meetings** is its main button.
- **Ask each time (`ask`).** When a new meeting ends without a save request, TalkQTE offers **Keep meeting** before adding it to Meetings. The recovery file described below can already be on disk. After Stop, the floating companion shows **`Meeting ended`** with **Keep meeting** (then **`Meeting saved`** with **Open**), **Write notes**, and **Dismiss**, while Notebook shows **Keep this meeting?** directly under the session, before meeting notes, with an editable **Title** and optional **Include application name (…)** checkbox. **Not this one** hides the notebook offer. **Dismiss** closes the companion card. Neither action saves the meeting to history or deletes the recovery file. Until you decide, the notebook says that you can lose the meeting if you start another session, return home or quit. After a quit or a crash, a copy left at Stop can still be offered as **Unsaved meeting found**.
- **Exceptions to Ask each time and Don’t save.** **End and save** in the notebook and **Stop & save** in the companion request a save for a meeting with content. On macOS, either [companion prompt](call-prompt.md#when-the-meeting-ends) can trigger the same save if left unanswered. The timer starts when the prompt is raised and runs for 45 seconds for **Call ended** or 5 minutes for **No final transcript lines** unless the prompt clears. An automatic save records which prompt went unanswered in the meeting details (`ended_automatically`). If you resume, the gap marker carries that explanation.
- **Resume this meeting.** After a live session ends for any reason (a refused key, a failed connection, the minute limit, an automatic stop or the person's own End), the notebook offers **Resume this meeting** beside **Start live session** while the ended session is still the current one and has lines or notes. If another session starts and ends while TalkQTE loads the saved meeting, the earlier Resume request is refused. A successful Resume starts a new live session exactly as **Start live session** does: keys are read again before capture, the session's review is approved again, and its audio goes to transcription again. The new session continues the same meeting:
  - **Appended:** the new session's transcript lines, cues and gaps, with times counted from the meeting's original start; one **gap marker** (`gaps` in the meeting file: where transcription stopped, where it resumed, and a fixed reason such as "the transcription service refused the key.") shown between the two parts in Meetings and in an export ("Not transcribed for 02:10: … The meeting was resumed."). Remote speakers of the new part are numbered after the earlier ones, because a new transcription stream numbers them afresh.
  - **Not appended:** nothing of the earlier part is sent anywhere again. Its lines stay out of the live transcript a cue model reads, so cues use only new speech. The single-session `cueOutcomes` count remains absent from merged meetings; optional bounded [per-session outcome evidence](cue-outcome-history.md) retains distinct snapshots without inventing a combined count.
  - **If nothing is heard:** when a resumed saved meeting stops with no new lines and empty notes, the notebook is ready again and the saved meeting’s transcript and audio stay as they were. Notes or Focus that you emptied, before or after choosing Resume, are emptied there too, and Focus that you rewrote replaces the saved Focus. A field that is blank for any other reason is never written, and neither is one that was changed elsewhere meanwhile. The resumed part leaves no recovery copy.
  - **Where it is kept:** if the earlier part was saved (automatically, or by the person), the resumed session's end **updates that saved meeting** (`Store::update`, which keeps any local edit of its meeting notes) whatever the after-session setting says, instead of saving a second meeting. The earlier part is taken from the saved copy on disk, so renamed speakers survive. If an earlier update failed, the saved copy lacks the lines since: those come from the notebook, and the two are combined. For speakers already in the saved meeting, the names, joins and splits in Meetings win, including changes made while the resumed part runs. Speakers heard since keep their names from the notebook. Meeting notes edited in Meetings win; manual notes and Focus come from the notebook. If that meeting was deleted before the update, nothing is saved automatically. Review the new lines in the notebook and choose **Keep new transcript only** to create a separate meeting without notes, earlier lines or audio. If the earlier part was not saved, the resumed session ends like any other, with the whole meeting.
  - **Audio of an earlier part that was not saved:** with local audio recording on, every part stays on this Mac until you keep, discard or leave the meeting, however often you resume it. The table under **What counts as an answer** says what each does. Keeping the meeting saves every recorded part in order. A Resume that is refused or cancelled deletes nothing. A part that itself stopped under **Don’t save** was deleted then, and Resume cannot bring it back.
- **When meetings cannot be saved.** Two states save nothing, whatever the after-session setting says: a history written by a newer TalkQTE, and a launch in which macOS gives the app no data folder. **Start live session** still works. The session writes no recovery copy, and local audio recording does not start. **End meeting**, **Stop** on a companion prompt, and an unanswered prompt all end the session without saving, and no **Keep meeting** is offered. The session changes nothing in a newer history's folder.
  - **What the notebook says.** One notice under **Ready for a meeting**, in the live header, and after Stop in place of the usual "Not saved" line. The footer says that nothing is saved. With recording on, **Audio won’t be recorded** replaces **Saves audio on Start**.
  - **What to do.** With a newer history, open the newer TalkQTE before the meeting. Otherwise choose **Export Markdown…** after Stop and turn on **Include transcript and shown cues**. The export leaves the transcript out until you do. Exporting does not need the history folder.
  - **Prepared meetings.** With a newer history, notes prepared for a calendar meeting still save separately for 30 days after it. Without a data folder they last until you quit.
  - **An older unsaved meeting.** With a newer history, TalkQTE can’t tell whether a recovery copy is already saved. It keeps the copy and its audio and doesn’t offer it. Open the newer TalkQTE to answer it.
  - **Limit.** The state is read at launch and whenever the list of meetings is read. If a newer TalkQTE changes the folder while a session runs here, the notebook can say so only after a refused save.
- **Recovery after a crash.** With history available, TalkQTE checks every 15 seconds during capture for new speech, marks, notes, Focus edits, speaker changes, echo decisions or a changed [live Ask count](live-questions.md#follow-ups-and-retention). It can write the meeting so far, title, parent meeting ID and recording folder name to unencrypted `meetings/recovery.json` (mode 600 in the mode-700 folder on macOS and Linux). For a resumed call the meeting so far includes the saved meeting's earlier part and its notes, and none of its [confirmed commitments](#confirmed-commitments-rust-backend-and-notebook-ui). Audio stays separate. Lab runs skip recovery.
  - **During silence.** The next successful checkpoint reflects speaker renames, resets, joins and splits. **Remove** drops a likely echo and **It was me** keeps it as speech. On resume, an untouched empty Focus inherits earlier topics. Clearing Focus during the continuation clears them in the combined meeting.
  - **After a disk write fails.** The previous snapshot survives. The next eligible check retries with current content even if nobody speaks or edits again. Invalid or oversized snapshots wait for a change. You can lose edits since the last successful write. After the third refused try in a row, about 30 seconds after the first, the live notebook says since when the copy has not been updated, by the session clock, or that this session has no copy yet, and asks you to check free disk space. The line goes at the next good write, when an undone edit makes the last copy current again, under **Don’t save**, and when the session ends. The companion doesn’t show it. Stop ends periodic retries. **Don’t save** skips periodic writes, though a failed resumed update can still leave a recovery file.
  - **While you decide.** Under **Ask each time**, Stop can leave a snapshot. A late topic can appear in the notebook without updating it. A successful save clears the matching checkpoint.
  - **At launch.** **Unsaved meeting found** shows date, length and line count without transcript text. **Keep in Meetings** can update the meeting it continues. Read any [source warning](#write-failure-acceptance-and-remaining-recovery-work) before saving a separate copy. **Discard** asks for confirmation with **Keep it for now** focused. Damaged, unsupported or oversized files are skipped.
  - **Saving or discarding it from the ended session.** While the copy waits, the notebook offers **Keep meeting** and **Discard…** under every setting, also **Don’t save**. Keeping saves this meeting only; the setting stays, and nothing saves by itself. A resumed part is offered as **Keep the resumed part?**: **Update saved meeting** tries the same update again, and never makes a second meeting. **Discard…** asks first. Under **Don’t save**, a session with no waiting copy has no such offer.
  - **A save that failed.** If you or a setting asked to save a meeting and that failed (**Save automatically**, **End and save**, **Stop & save**, a call-end save, **Keep meeting**, **Keep new transcript only**, or the update of a saved meeting), TalkQTE writes it to the recovery file, even under **Don’t save**, and says that it waits. Starting another meeting then leaves its text and audio on disk, and the offer appears at the next launch, or after you answer an older one. **Discard** still deletes it.
    - **If you resume it,** the wish to save stands: the next Stop saves all of it as one meeting, whatever the setting, and it waits again if that fails.
    - **An update of a saved meeting** writes the meeting’s file, then the list of meetings. If the list is refused, TalkQTE puts the file back before it says that the update failed. So the saved meeting never holds a part that you can still discard, and anything you change in it meanwhile stays. If the file can’t be put back, or no recovery file holds the part, the part stays in the saved meeting and Stop reports it as saved.
    - **After a crash before the file is put back,** the next launch finishes the update instead of offering it. A [first save](#a-crash-during-the-first-save) is finished in the same way.
    - **Later changes** to the ended session’s notes and Focus are not added to the waiting copy; saving again includes them. The ended session says that a copy stays until you save or discard it. If the next start opens your own notes instead, those changes [stay on screen, marked **Not saved**](prepared-meetings.md#when-a-start-opens-other-text). Otherwise the ended meeting’s notes and Focus carry over into the next session.
    - **If the disk also refuses the recovery file,** the message doesn’t promise an offer, and only an earlier checkpoint, if there is one, can wait.
  - **What counts as an answer.** `LetGo` in `src-tauri/src/meeting_history/ownership.rs` holds this rule, and `waiting_offers_tests.rs` checks it path by path.

    The question before a Discard says what goes, also with draft meeting notes (`src/lib/leaveSession.ts`). A Discard that the disk refuses leaves the meeting open to try again, and says if the audio is already deleted. If only the queue can’t be read, or an earlier part of the meeting may be saved but [can’t be read](#known-limits-after-a-crash), the meeting closes and a message says that an older copy may be offered again. That earlier part’s copy and audio stay. **Discard & start** appears only when the saved meeting that the ended session continued was deleted. Otherwise **Start live session** leaves the ended meeting without asking.

    | What you do with an ended meeting that isn’t saved                                         | What it means          | What happens to its text and audio                                                        |
    | ------------------------------------------------------------------------------------------ | ---------------------- | ----------------------------------------------------------------------------------------- |
    | **Discard & return home**, **Discard & start**                                             | Answer                 | Deleted at once, also after a failed save, with every copy in the queue                   |
    | **Discard changes**, when a resumed part could not be added to its saved meeting           | Answer                 | The resumed part is deleted at once, with its audio. The saved meeting and its audio stay |
    | **Discard changes**, for edits since the save                                              | Answer                 | Only the edits go. The saved meeting and its audio stay                                   |
    | **Keep new transcript only** (the earlier meeting was deleted)                             | Answer                 | The new lines are saved, or wait if that fails. Notes, audio and earlier lines go         |
    | Stop under **Don’t save**                                                                  | Answer, by the setting | Deleted, unless an earlier part’s save was wanted and failed                              |
    | Delete the saved meeting it continues, **Delete all meetings**                             | Answer                 | Deleted                                                                                   |
    | Start another meeting                                                                      | Leaving                | An unanswered question goes with it. A failed save waits                                  |
    | Return home without a question (nothing is unsaved)                                        | Leaving                | The same. The saved meeting stays                                                         |
    | Resume                                                                                     | Neither                | It continues as one meeting                                                               |
    | **Not this one**, **Dismiss**, delete another meeting, **Reset settings**, quit or a crash | Neither                | What is on disk is offered at the next launch                                             |

  - **How many can wait.** There is no count limit, and none is deleted to make room. Each copy can take up to 16 MB, plus its audio, so disk space is the limit. If the disk refuses to queue an offer, it stays in `recovery.json` and the new session goes without a checkpoint until a later try succeeds. After three refused tries, the live notebook says that it has no recovery copy yet. If a Keep is refused, for example at 1,000 saved meetings, the offer keeps waiting. A recovery of a saved meeting that can’t be read, is damaged or is gone follows [its own rules](#known-limits-after-a-crash).
  - **Several recoveries.** TalkQTE offers eligible copies from `meetings/undecided` oldest first, ahead of the main checkpoint. An unanswered offer waits there or in `recovery.json`, with its audio, through later meetings and launches under every after-session setting, until you answer it, delete the meeting it continues or choose **Delete all meetings**. A later capture’s first checkpoint moves it to the queue with one rename; a Stop under **Don’t save** leaves it alone. When others wait, the card says how many, and the next one follows each answer. Answering one leaves the others and the later checkpoint alone. A meeting you were asked about under **Ask each time** and left by starting a different one in the same run is not an offer: the later checkpoint replaces it, whether or not older offers wait. If the app quits or crashes before that checkpoint, it can still be offered. Deleting the original retires its queued continuation and audio, even with a decision pending. A failed decision shows its error only on that offer or its retry. TalkQTE never offers a copy of the meeting open now, or of one already saved. If an answer reaches such a copy anyway, nothing changes and a message says why. **Delete all meetings** clears the queue and retires pending decisions.
- **Don’t save (`off`).** A new session ending without a save request leaves no entry in Meetings and shows no Keep offer. The explicit, automatic and resumed saves above still apply. The **Settings → Meetings → After a live session ends** preference persists in `settings.json` (and resets to **Save automatically (default)** on **Reset settings**).
- **Changes after saving.** Later edits to notes, newly kept meeting notes, echo answers and late topic updates can make the ended session differ from the saved meeting. Choose **Update saved meeting** or **Save & return home** to save the changes. **Discard changes** leaves the saved copy as it was. If the update after a Resume failed, it also deletes the resumed part and its audio. If the saved meeting's notes or focus were changed elsewhere since, the update is refused and nothing is overwritten: copy your text, or choose **Discard changes** (**Discard & return home** while meeting notes are a draft or being written). A new session ends that link. If it opens your own notes in place of an ended prepared meeting's, that meeting's changed notes and focus, also emptied ones, first replace those in its saved copy, unless the notes or focus there were changed since; see [prepared meetings](prepared-meetings.md#when-a-start-opens-other-text). Each saved meeting can only be updated from its own session.
- **Meetings page (`src/components/MeetingHistory.tsx`).** Lists unfiled meetings at the top in saved organization order, lets people optionally create collapsible folder sections (`+ New folder`, rename, or delete a folder without deleting its meetings), searches across titles, folders, notes, kept meeting notes, cues and transcript text (auto-expanding matching folders), opens any meeting (metadata, folder selector, notes, kept meeting notes, cues shown and transcript with `You`/`Them`, echo labels, inline cue markers controlled by an in-memory **Show cues (N)** toggle, and in-memory **Find in transcript** search and **Speaker** filter), moves a meeting between folders or back to unfiled, renames a meeting inline, archives/unarchives with a **Show archived** filter, deletes one with an inline confirmation, and exports a saved meeting as Markdown through the same preview-before-destination dialog (with a local **Copy Markdown** clipboard action).
- **Marks (`src/components/SavedMarks.tsx`).** Lines marked during the call are saved with the meeting. **Marks (n)**, between **Audio** and **Transcript**, lists them with time and speaker, and is left out when there are none.
  - **After Stop.** The ended session lists the saved meeting's marks beside its topics. Each opens this page at its line; play and remove stay here. See [After Stop](loose-ends.md#after-stop-what-was-not-ticked).
  - **Jump and play.** Choosing a line opens it in the transcript. **Play** starts the recording there and carries on into later parts. It is left out where no track was recorded at that moment. If only the chosen **Track** has no audio there, nothing plays and a message says so.
  - **Remove and Undo.** **Undo** stays until you leave the meeting or remove another mark. If the meeting changed in the meantime, the mark stays, a message says so and the next try uses the current copy. Marks can't be added to a saved meeting.
  - **The saved meeting decides.** Once a line is saved, only Meetings changes its mark. **Resume**, **Update saved meeting** and a kept recovery take the saved meeting's marks for the lines it holds, so a removed mark does not return with an older copy. The same goes for a recovery kept as a separate meeting while the saved one can still be read. New lines bring their own. Saved lines have no ID, so they are matched by time and words, then by the rest of the line, then in order (`take_saved_marks` in `src-tauri/src/meeting_history.rs`).
  - **No new revision.** Removing a mark checks the meeting's revision and does not raise it, because search results, Ask answers and note drafts hold nothing about marks.
  - **A follow-up drafted from marks** is [not offered](live-questions.md#a-follow-up-drafted-from-marks-the-rust-commands). Its two Rust commands remain, and no window may call them.
  - **Limits.** A recovery copy can still hold a mark removed in Meetings until the copy is answered or replaced, also after its session has ended. If the saved meeting can't be read by then, a separate meeting kept from that copy has the mark again. [An older build](release-path.md#going-back-to-an-older-build) drops marks.
- **From a search result to its line (`src-tauri/src/meeting_history/search.rs`, `src/components/MeetingSearchHits.tsx`).** Under each matching meeting, a search shows where it found the words: transcript (with time and speaker), your notes, meeting notes, cue, title, folder or speaker name, one line per place with a short excerpt. Choosing one opens the meeting at that line, outlined and focused. **Back to results** returns to the same search, scroll position and result.
  - **What matches is unchanged.** Every word must occur somewhere in the meeting. If a line holds them all, only such lines are shown, with a count of the others in that place. If none does, the result says **No single line has all … words** and shows the closest line in each place with how many of the words it holds.
  - **Likely echoes.** As in **Find in transcript**, a hidden echo does not count while a spoken line matches as well. When only an echo holds the words, the result is labelled **Likely echo**, and choosing it shows that echo without the others.
  - **Changed or deleted meetings.** A result belongs to one revision of its meeting. If the meeting has changed, been deleted or can't be read, it is not opened: the results refresh and a message says why.
  - **Limits.** Excerpts are plain text of at most 140 characters, for the first 200 matching meetings in the list; the page says when some have none. They stay in the page's memory for the current search. Nothing new is written, logged or sent.
- **The tray (`src/components/LineTray.tsx`, `src/lib/lineTray.ts`).** **Add to tray** beside a search result keeps that line in a tray above the results, so lines from several meetings can be read together, oldest meeting first ([proposal 16](feature-proposals.md#16-lines-from-several-meetings)). It is a place on this page, not the menu bar item.
  - **What can be added.** The line a search shows from a transcript, your notes, meeting notes or a cue. A title, folder or speaker name is not a line. Other lines counted as “+1 more line” need a search that shows them. The tray holds 12 lines and says when it is full; the same line is held once.
  - **A row.** The meeting's title and date, the speaker as that meeting names them, the time, and the whole line. Choosing it opens the meeting at that line; **Back to tray** returns to the row.
  - **Read again, never remembered.** Rows come from `open_kept_meeting`, not from the excerpt. All are read again when the tray comes on screen, when saved history changes and after a change made on this page; until that answers, the words are held back. Opening a row reads its meeting once more.
  - **When a line leaves.** If its words or time changed, its meeting was deleted, or its meeting can't be read. The tray says so once, with the reason and no title, name or quote. An unreadable meeting is not called deleted, and its line does not come back by itself. A line that only moved stays, if exactly one line there has its words and time. A new title or speaker name is simply shown.
  - **In memory only.** It stays while you use other pages and is empty after a quit or a window reload. Nothing in it is stored, exported, sent to a provider, used as prior context or shown in the companion.
  - **Evidence.** Fictional Chromium and WebKit tests in `tests/line-tray.spec.ts`. The installed app, VoiceOver and real meetings have not been tried.
- **Prior context (`Auto` selection & `Choose saved meetings`).** When **Settings → Meetings → Auto-select relevant past meetings as prior context** is on (default; never enabled or read/written in lab runs), TalkQTE pre-selects up to 3 non-archived saved meetings that hold kept meeting notes or user notes (`suggest_prior_context` in `src-tauri/src/meeting_history.rs`), ranking by keyword overlap with Focus and session title first and falling back to most recent. Auto-selected items appear in **Prior context** labelled `Auto` with **Remove** (stays removed for that session) and **Archive** (permanently excluded from auto-selection until unarchived). **Choose saved meetings** still lets the person manually pick any saved meeting's notes (`HistorySource`). In both cases, only the meeting's title, date, kept meeting notes and user notes (notes bounded to 2,000 characters; never transcripts, cues, or application names) enter memory. They go to the cue provider only if ticked and approved in the session's processing review (`prior:history:<id>`).
- The export preview's **Also keep this meeting** / **Cues shown** / **Transcript** toggles and **Choose cues** / **Choose lines** pickers only filter that one Markdown export (all items selected by default); they do not change what is stored on disk.

## What a saved meeting holds

| Kept                                                                                                                                                                                                            | Never kept                                         |
| --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------- |
| Title (editable)                                                                                                                                                                                                | Audio, when local audio recording is off           |
| Start date and time, and length                                                                                                                                                                                 | Provider keys or tokens                            |
| Sources used: microphone, application or both                                                                                                                                                                   | The application's name, unless the person ticks it |
| Transcript, times from the start                                                                                                                                                                                | The person's name setting                          |
| You/Them labels, 0-based remote speaker IDs, and custom speaker names                                                                                                                                           | Imported notes and note reminders                  |
| Likely-echo marks, for lines neither removed nor kept as their own                                                                                                                                              |                                                    |
| Lines the person marked during the call (`marked` on the line; excluded from exports, search results, Ask, Prior context, providers and companion; [AI apps](meetings-for-ai-apps.md) see a shared meeting's)   |                                                    |
| Whether [AI apps on this computer](meetings-for-ai-apps.md) may read the meeting (`sharedWithAiApps`; absent unless turned on, with the tick box on the saved meeting)                                          |                                                    |
| The person's notes, and the meeting's focus lines (read-only)                                                                                                                                                   | The Still open list                                |
| Cues shown from the conversation, with the line each quoted                                                                                                                                                     | Cue spend, request text or provider replies        |
| Counts of the session's cue outcomes (including optional fixed-category quiet-reason counts; no free text or content)                                                                                           |                                                    |
| How many Ask questions were accepted while the live session ran (a number only, no question or answer text; absent in meetings saved before it, which show nothing)                                             |                                                    |
| The live list, if it was on, as it stood (each item's cited line times)                                                                                                                                         |                                                    |
| [Text read from the meeting window](#text-from-a-shared-screen), only if that was turned on (macOS)                                                                                                             |                                                    |
| Which remote speakers were marked as the same person                                                                                                                                                            |                                                    |
| Meeting notes, only if the person kept them, as edited                                                                                                                                                          | Anything from a lab run                            |
| Commitments, only if the person confirmed a cited action from kept meeting notes or [kept a marked line](#commitments-from-a-marked-line) (excluded from exports, Prior context, Ask, providers, and companion) | Unconfirmed action suggestions                     |
| The transcription service's name                                                                                                                                                                                |                                                    |
| Which microphone backend the capture opened with, including any fixed VoiceProcessingIO fallback stage and optional numeric CoreAudio OSStatus (no device or audio; excluded from Markdown exports)             |                                                    |
| Local audio recording (only when turned on in Settings; Mac only)                                                                                                                                               |                                                    |

[Rust builds the session record](../src-tauri/src/engine/history.rs) separately
from the Markdown preview. The export excludes the recording, live list,
Ask count and microphone diagnostics.

## Text from a shared screen

A meeting has some only if **Settings → Capture & prompts → Read the meeting window** was on when its session started (macOS; off until you turn it on). [What is read, and what it can get wrong](../PRIVACY.md#reading-the-meeting-window). It is `screens` in `meeting.json`. No [picture](#pictures-of-shared-screens) is kept with it today.

- **What it holds.** An ID, the time in the meeting, and up to 2,000 characters of text. It is kept at most every 15 seconds and 120 times an hour. A meeting holds up to 480 screens or 256 KiB of them. After that the oldest go. If a very long meeting's file would be over 16 MiB, its oldest screens go first, before the record of cue outcomes and before the save is refused ([bounds](../src-tauri/src/screen_text.rs)).
- **Where it goes.** Into the saved meeting and its recovery copy, through **Resume**, **Update saved meeting**, **Keep meeting** and **Discard**. Only [Ask](live-questions.md#text-from-a-shared-screen) uses it. It is left out of the Markdown export, search, meeting notes, prior context, series pages, cues, the live list and lab runs. **Keep new transcript only** leaves it out too.
- **Don't save.** Nothing of it is written. As with the transcript, a part added to a meeting that is already saved is saved with that meeting.
- **On the page.** A meeting that has some shows **Text from shared screens** with their number: a saved meeting before its transcript, the current one in **Ask**. **Show text** lists each with its time, oldest first, as plain text. A meeting without any shows nothing about screens.
- **Removing.** One screen or all of them can be removed, from the running session or the saved meeting. It cannot be undone. **Remove all** asks first, and so does a screen with a [picture](#pictures-of-shared-screens); one with text only goes at once. If the saved meeting changed meanwhile, nothing is removed and the page shows it as it is now. The text is taken out of the recovery copies first and then out of the meeting's file, so after an error or a crash the meeting still shows what is still there. A removed screen doesn't come back with an older copy, and its text isn't kept again in that session while it is more than half of what the window shows. Shown with more other text, or after **Resume**, it can be kept again. A save, update or resume that had already copied the meeting drops the screen too. A recovery offer can still be kept or discarded, also if the removal failed partway. Removing all also clears entries that are damaged or over the bounds, which TalkQTE skips and never shows; opening a meeting clears nothing. The saved meeting's page says when its file holds some, and offers **Remove all** even if nothing else is left. The current meeting's page can't tell; open the saved meeting for that. A recovery copy written by another version loses only the screens that are removed by name. A recovery copy that can't be read is left alone, as when a meeting is deleted. A second meeting kept from a recovery keeps its own copy.
- **Deleting.** **Delete** and **Delete all** take it with the meeting.
- **An older build** [drops it](release-path.md#going-back-to-an-older-build).

### Pictures of shared screens

**The place for them exists, and nothing in TalkQTE takes one yet.** No meeting has a picture. This is what is built and tested with made-up ones.

- **What one is.** A JPEG of at most 1,920 pixels on its longest side and 500 KB. Its screen's entry in `meeting.json` gains `picture`: the width, the height and the bytes. The file's name is the entry's ID; no path is stored.
- **How many.** 200 pictures or 60 MB in a meeting, all its parts together, at the pace of the text. Then text goes on and pictures stop. No earlier picture goes to make room. When the text is over its bounds, screens without a picture go first, then the text of the oldest pictures.
- **Without words.** A chart or a photo can be kept too. Its entry then says "No text was read from this picture.", and Ask is not given it.
- **Before the meeting is saved** a picture waits in `.screens`, under the rules of the audio: Resume carries it, Discard and leaving the meeting delete it, a failed save keeps it with the recovery copy, and a crash leaves it to the next launch. It is not in `.recording`, because a session without audio has no folder there.
- **Don't save.** No picture is written. The text stays in memory, as without one.
- **Removing** a screen deletes the picture first, then the entry in the recovery copies, then the one in the meeting. If that stops halfway, the page says that pictures were deleted and shows them as missing. The entry is still there, and removing it again finishes. The same slide is not kept again in that session, also one without words. One limit: if TalkQTE restarted since, a picture without words from an earlier part isn't recognized.
- **On the page.** A saved meeting with pictures shows **Shared screens** above its transcript, and each picture small at its moment in it. A search or a chosen speaker shows its own lines only. A click opens the full picture with its text beside it, or under it in a narrow window, and there are **Save picture…** and **Remove…**, which asks first. Every picture is shown whole in a space of the same size, and a long text scrolls, so the buttons stay where they are from one to the next. The line that says a picture was saved or a screen removed keeps its room when it is empty, so they stay there when it speaks too. The arrow keys go through them. Small pictures are made as they come near the screen, two at a time. If a file is missing, its place says so and its entry can be removed. A full meeting says that later screens have only their text. Without pictures nothing of this shows. The current meeting's list in Ask has the text only; its pictures show once it is saved.
- **Deleting** the meeting, or all of them, deletes the pictures with the folder.
- **Never in** Ask, cues, the live list, meeting notes, prior context, search, the Markdown export, logs, the companion or lab runs.

## Storage

`src-tauri/src/meeting_history.rs`, under the app's data folder
(`~/Library/Application Support/com.talkqte.desktop/` on macOS; in the Windows
and Linux test builds `%APPDATA%\com.talkqte.desktop\` or
`~/.local/share/com.talkqte.desktop/`). Settings → Meetings shows the folder
the store actually uses (`platform::shown_folder`). The modes below apply on
macOS and Linux; on Windows the folder relies on the user profile's
permissions:

```text
meetings/                 mode 700
  index.json              mode 600: version, optional folder list, optional
                          explicit meeting series list (`seriesVersion: 1`;
                          IDs and names, and optional `changes`: the pairs
                          the person made, as pointers and fingerprints;
                          never excerpts), an optional `calendarSeries`
                          list (fingerprints of repeating calendar events
                          with the IDs of the saved meetings that came from
                          each, or the series they were linked as, or that
                          the person said no; never an event ID or title),
                          an optional `nextCall` list (what is chosen for
                          the next call, as IDs and numbers; never words,
                          titles or fingerprints), and per meeting
                          its id, title, revision, start, length, sources,
                          whether it has meeting notes, and optional folder
  <id>/meeting.json       mode 600: version and the whole meeting (including
                          optional folder, `notesRevision`, optional
                          confirmed commitments, and optional
                          `lineCommitments`: commitments made from marked
                          lines, each as the line's time, place and a
                          fingerprint of its words with what the person
                          typed; never the line's words)
  <id>/.first-save        mode 600, only while a first save is unfinished
  <id>/.keep-intent       the same, for a Keep of a queued recovery copy
  <id>/audio-missing.json mode 600, only if recorded audio was lost:
                          version and where each lost part starts
  <id>/audio/<part>/      mode 700, only with the local audio recording on:
    microphone.aac        mode 600, AAC-LC mono 16 kHz in ADTS
    call.aac              mode 600, the same, for system or application audio
    audio.json            mode 600, timing and format only (see below)
  <id>/screens/<screen>.jpg
                          mode 600, in a folder of mode 700: the picture of
                          the screen with that ID. Nothing takes one yet
  .screens/<screen>.jpg   the same, until its meeting is saved; `.lock` beside
                          them is held by each running app that wrote one
  .recording/<id>/        a live session's recording, the same three files,
                          until it is kept or deleted; `part-<offsetMs>/`
                          holds each part resumed before the first was kept
  .recording/<id>.lock    mode 600, empty, locked by the running app that made
                          the recording until it is kept or deleted
  recovery.json           mode 600, latest checkpoint, possibly from Stop
  undecided/              recovery copies awaiting a decision, one file each,
                          and those of audio that waits for a saved meeting
```

**Local audio recording** (`src-tauri/src/audio_recording.rs`,
`recording_lifecycle.rs`). Off by default (**Settings → Capture & prompts**),
macOS only, never in a lab run. The layout is stable so the lab can read it:

- `microphone.aac` and `call.aac`: AAC-LC, mono, 16 kHz, about 24 kbit/s (about
  11 MB an hour per track), in ADTS so every frame stands alone and complete frames
  can survive a crash. Each track starts at the part's session time 0;
  silence fills any stretch without audio, so a file's time is the
  transcript's time within that part. A track exists once it had audio.
- `audio.json`: `{"version":1,"format":"aac-adts","sampleRate":16000,
"channels":1,"offsetMs":0,"tracks":{"microphone":{"file":"microphone.aac",
"durationMs":…},"call":{…}}}`. `offsetMs` is where the part starts in the
  meeting; a resumed meeting's later part has the same offset its lines were
  moved by, so meeting time = `offsetMs` + file time. Nothing else is in it.
- Part folders are numbered `0`, `1`, … as they join the meeting, which is
  [nearly always](#audio-that-waits) the order they start in. Playback goes by
  `offsetMs`, not by number.

The recorder takes each 16 kHz chunk on the transcription workers' threads
through a bounded queue (`try_send`, never waiting; a full queue drops the
chunk, later filled with silence) and encodes on its own thread with macOS's
AudioToolbox. A write failure stops recording and raises a [notebook warning](product-readiness.md#current-session-recording-warning-acceptance). Transcription can continue independently.

### A crash during the first save

The first save of a meeting writes `meetings/<id>/meeting.json`, then the list,
`meetings/index.json`. Until the list names the meeting, a small `.first-save`
file in its folder holds a SHA-256 digest of exactly the file being saved, the
meeting's random recording IDs and the process ID of the app, and no text. The
person or a setting asked for that save, so the next launch finishes it: the
meeting is in Meetings once, with its audio, and is not offered as **Unsaved
meeting found**. Delete then removes it
(`src-tauri/src/meeting_history/first_save.rs`).

What a launch does with a meeting folder that the list does not name:

| In the folder                                                                                                | At launch                                                                    |
| ------------------------------------------------------------------------------------------------------------ | ---------------------------------------------------------------------------- |
| The mark, and the complete file it describes, in place or not yet renamed                                    | Added to the list                                                            |
| The same, but a listed meeting, not known to be damaged or gone, already holds every part of the recording   | Left as it is until that meeting is deleted                                  |
| The same, but every part of the recording was deleted with the meeting that held it                          | The file and the mark are deleted                                            |
| The same, but this meeting itself was deleted: its folder came back from a backup                            | Left as it is                                                                |
| The mark, only files (`.meeting.json.<process>.tmp`) that were read in full and don't match it, and no audio | They and the mark are deleted. The recovery copy is offered, if there is one |
| The mark, and a file changed since                                                                           | Left as it is, without the mark: the meeting was in the list once            |
| The mark of a process that still runs, such as a second copy of the app                                      | Left as it is                                                                |
| Anything that can't be read or renamed now                                                                   | Left as it is                                                                |
| No mark                                                                                                      | Left as it is: the list may be lost, or restored from an older backup        |

If the list or the deletion record can't be read, or the list can't be written
or is full, nothing is deleted either. While a save waits, its meeting is not
offered, because **Discard** could not take back its text and **Keep in
Meetings** would save it twice; each launch tries again. While the mark itself
can't be read, it could be of any meeting, so none is offered. If the list is
readable, **Settings → Meetings** counts the save in **Delete all meetings**.

The run that wrote a `meeting.json` and saw the list refused takes the file
back. It reads the list again first: if another copy of the app has listed the
meeting by then, it is saved, and if the list can't be read, the file stays. If
the disk refuses to remove the file, TalkQTE tries again before it saves or
discards the same recording, and a Discard that can't remove it says so.

Keeping a queued copy has its own mark (`.keep-intent`) and is finished in the
same way. If that Keep crashed before the mark, the offer returns and the
unfinished file goes, once it can be read.

[An older build](release-path.md#going-back-to-an-older-build) doesn't know the mark
and offers the recovery copy. After **Keep in Meetings** there, the unfinished file
stays, not shown, because it can hold later notes than the copy, and goes when you
delete that meeting.

**A recovery copy that never got its place.** `recovery.json` is replaced by
writing `.recovery.json.<process>.tmp` first. A crash in between leaves that
file. At launch, unless its process still runs, it can't be read or a newer
version wrote it, TalkQTE:

- deletes it if it is cut short, its meeting was deleted, or another copy holds
  the same recording and at least as much of it;
- otherwise finishes the write: it becomes `recovery.json`, or joins the queue
  if the copy there is of another meeting. A copy of a saved meeting is then
  cleared like any other.

With no `recovery.json` beside it, a complete file may be all there is of the
meeting, so it is offered, and only the person can discard it. That can ask
about a meeting already discarded:

- Earlier builds left such files for good, so the first launch after an update
  can ask about one.
- In this build, if an earlier copy is offered and discarded while the newer
  file can't be read, a later launch offers the meeting again, without the
  discarded audio.

**Leftovers of earlier builds.** Builds before #971 left no mark. Such a
folder looks the same as a saved meeting whose list was lost, so TalkQTE does
not list or delete it, even if its recovery copy is still offered. **Discard**
does not remove it; **Delete all meetings** does.

### Audio that waits

If the meeting is saved but the disk refuses to move its recording into it, the
recording stays in `.recording/`. Notebook and companion then say **This
session’s audio isn’t in the meeting yet. TalkQTE will try again.** beside
**Saved** or **Meeting saved**. That card stays open for you to dismiss. Earlier
recordings of a resumed meeting can still play. TalkQTE tries again when you
open the meeting, before a later part of it is added, and at each launch. Later
parts wait behind an earlier one, so the order holds. This includes a recovered
update kept meanwhile, whose audio is already in the meeting’s folder. The
meeting says **This meeting’s audio isn’t in place yet. TalkQTE will try again
when you reopen this meeting.**, or names the parts of a resumed one.

The recording of the session open now, running, or ended and not yet answered,
is not waiting audio. Opening the meeting leaves it alone. Only that session’s
own Stop, save or discard, or deleting its meeting, moves or deletes it.

What waits is named by a recovery copy in `undecided/`, in the same format as
the others: the meeting’s ID, its recording IDs, times and sources, the
recording’s folder, and where each of its parts starts, with no title,
transcript or notes. It is never offered as **Unsaved meeting found** by this
build.
[Builds from before `8c1a2680` offer it](release-path.md#going-back-to-an-older-build),
and **Keep** there empties the saved meeting. Deleting the meeting or everything
deletes it with the recording. The recording is not deleted to make room: the
text is already saved, and moving the audio needs almost none.

Something that could not be read or written just then never costs the audio: the
meeting list, the timing file, the deletion record or the copy itself. TalkQTE
writes `recovery.json`, which names the recording, before it saves the text. If
the copy can’t be written, `recovery.json` waits in its place, transcript
included. Only if neither could be written does nothing on disk say whose the
recording is: it is then named as lost at once and deleted at the next launch.
There is one exception: a later part that nothing can name, behind one that
still can’t move, joins the meeting ahead of it instead of being lost. It keeps
the lower number, and each part still plays at its own time.

A recording that is gone, has a missing or damaged timing file, or belongs to a
meeting that was deleted or already has 100 parts is given up. If there is room
for only some of its parts, the others are named and deleted, also those of a
recovered update already in the meeting’s folder. For a live session the same
places then say **This session’s audio wasn’t saved.** If some parts wait and
others are lost, they say that the audio waits, and the meeting names both.

The saved meeting keeps a quieter notice for lost audio where it would play:
**This meeting’s audio wasn’t saved.** For a resumed meeting it names the part,
such as **The recording that started at 12:00 wasn’t saved.** Other parts still
play above it. A later recording that is saved doesn’t clear the notice for the
earlier one. The notice also appears when a transcript recovered after a restart
is kept but its recording can’t be. If a part stopped under **Don’t save** and
you later keep the resumed meeting, that part’s recording is already deleted, so
the notice names it. A meeting held with local audio recording off has no
notice.

**Before a resumed meeting is saved**
(`src-tauri/src/meeting_history/resumed_audio.rs`), its first part owns one
folder, `.recording/<id>/`. Each later part records into `part-<offsetMs>/`
inside it. `recovery.json` keeps its format: it names that one folder, which
holds every part. Keep moves the folder into the meeting, then numbers the later
parts after it. If a crash or a full disk interrupts the numbering, the parts
wait inside the meeting’s own folder, and opening the meeting finishes it. Until
then the meeting says that they wait. A first part that can’t join as it is
moves into a `part-<offsetMs>/` of its own before the folder moves, so it is
numbered or named like the others. If it can be neither joined nor set aside,
[every part waits](#audio-that-waits). A part whose timing file is missing or
damaged is named and deleted, and the others still play; this includes a queued
recovery’s. An older build that opens such a recovery plays at most the first
part. A link in place of the recording folder or a part is never followed: that
audio counts as missing.

If saving a resumed part to its saved meeting fails, resuming again keeps the
link to that meeting: the next Stop updates it with all the text and audio since
the last save. A session that does not continue that meeting never replaces its
recovery copy.

A new session, or a resumed part of a saved meeting, in which nothing was heard
or noted loses its recording at Stop. Audio already kept stays.

After a crash, recovery offers the transcript up to the last checkpoint and
every recorded part. A part the checkpoint does not reach is deleted if **Don’t
save** is chosen at the next launch. Under the other settings it is offered with
the meeting, and choosing **Don’t save** later does not remove it.

**Launch cleanup** deletes each recording that no recovery copy names. While a
copy can’t be read, or [waits for its place](#a-crash-during-the-first-save),
TalkQTE can’t tell which recording it names. Then it deletes none, and no part
under **Don’t save** either; keeping the meeting keeps that part. This has no
end for a file that a newer version wrote, unless that version or **Delete all
meetings** removes it.

Deleting a recording first renames its folder to `.recording/deleted-<id>`, so
no recovery can keep it. If files remain, TalkQTE tries again when it next
deletes or starts a recording, and at launch.

**Two copies of the app on one folder**
(`src-tauri/src/meeting_history/recording_lock.rs`), such as an installed app
beside a development run. Each copy holds an advisory lock beside every
recording it makes. Launch cleanup in another copy leaves a locked recording
alone and does not offer its meeting. The system releases the lock when the app
quits or crashes, and the next launch treats the recording as any other. On a
disk without file locks, and with an older build, there is no such protection.
**Delete all meetings** in either copy still removes everything. Each copy sets
the other’s checkpoint aside in `undecided/` before writing its own, because
overwriting it would lose that meeting if the other copy crashed. A later copy
of the same recording takes the place of its earlier one, so there is at most
one per meeting. A session without a local recording has no lock: the other copy
of the app can offer it while it still runs.

`audio-missing.json` (`src-tauri/src/meeting_history/missing_audio.rs`) holds
`{"version":1,"offsetsMs":[720000]}`: start times only, no meeting content or
paths. It sits beside `meeting.json` because older builds drop fields they don’t
know when they rewrite a meeting. They ignore this file and leave it in place. A
missing file shows no notice. A file this build can’t use (damaged, oversized,
unreadable or from a newer version) shows none either and is left unchanged.
Deleting the meeting deletes it. Exports, Ask, Prior context and provider
requests never include it. If the notice itself can’t be written, a live session
still shows its own warning, but a kept recovery shows nothing. Losses from
before this version aren’t known. An encoder that stops partway, or a recording
that never starts, still shows only the session’s recording warning.

### Known limits after a crash

**When the recovered meeting is already in the list.** A crash can come between
saving the text and clearing the recovery copy. The next launch recognizes the
saved meeting by its recording IDs, moves the audio into it and asks nothing. If
the disk refuses the move, [the audio waits](#audio-that-waits). This works only
if TalkQTE can read the saved meeting’s file. If it can’t:

| The saved meeting’s file                                                        | What TalkQTE does with the recovery                                                                                                                                                    |
| ------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Can’t be opened or read in full, is too large, or a newer version wrote it      | It can’t tell whether the recovery is saved. It keeps the recovery and its audio, doesn’t offer it, and looks again at the next launch. Other recoveries are still offered             |
| Was read in full but is damaged (empty, cut short or not a meeting), or is gone | The recovery may be the only text left, so it is offered. **Keep in Meetings** makes a second meeting that takes the recovery’s audio. **Discard** deletes the recovery and that audio |

A damaged file stays as it is. Meetings counts each listed meeting that it can’t
show as one that could not be read.

If the list itself can’t be read, is damaged or was written by a newer version,
no recovery is offered. None could be kept, because nothing can be saved without
the list. Meetings then shows no meetings. It says that one could not be read,
or that a newer version saved them.

What is hidden stays so until the file can be read: restore it, open the newer
version, or choose **Delete all meetings**, which deletes the recoveries too.

**When the recovery is an update of a damaged or lost meeting.** The meeting was
resumed and its save failed. **Keep in Meetings** then makes a second meeting:

- **Transcript:** whole. The recovery holds the earlier parts too.
- **Meeting notes:** edits to them, and meeting notes drafted in Meetings, are
  not in the recovery, whether made before or after the resume. Unless the new
  part has meeting notes of its own, the second meeting shows the unedited
  original ones, or none. Nothing in the app says so.
- **Other changes** made in Meetings after the resume are missing too.
- **Audio:** only that of the new part. The meeting shows no notice that the
  earlier parts’ audio is missing.
- **Audio already in the old meeting’s folder** stays there, whatever you
  answer, and doesn’t play. That is the earlier parts’ and, if an interrupted
  **Keep in Meetings** had already added it, the new part’s. **Delete all
  meetings** removes it.
- **If the file is put back** before you answer, **Keep in Meetings** updates
  that meeting as before.
- **Two waiting updates** of the same lost meeting become two meetings, each
  with the earlier parts’ transcript.

**Other limits:**

- A recovery without recording IDs (from an older build) can’t be matched to its
  saved meeting, so it is offered. **Keep in Meetings** makes a second meeting
  that takes the audio, and **Discard** deletes the saved meeting’s audio.
- After a crash between saving a queued recovery whose recording is gone and
  writing its notice, no notice appears.
- If the listed first part of a longer meeting is deleted before a launch
  finishes that meeting’s [first save](#a-crash-during-the-first-save), the
  longer meeting is listed with its text but without its audio. No notice says
  so, and later updates to it are refused.
- After a part stopped under **Don’t save** and the meeting was resumed, the
  recovered copy doesn’t name that part’s deleted recording. Other earlier parts
  are recovered with their audio.

### Playback, files and deletion

For a queued recovery or a recovered continuation, attachment can fail before
the save completes. The recovery and its recording can remain available so you
can try **Keep in Meetings** again.

No export, prior context, Ask, notes, provider or companion path reads the saved
audio. [What counts as an answer](#keeping-a-meeting) says when unsaved audio is
deleted.

Timing-metadata write failures, including the final `audio.json` save, also
report the recording warning through the worker. A failed checkpoint stops
accepting further recording chunks; finalization still closes the encoders and
attempts the last metadata save. The recorder leaves existing track bytes and
the last valid manifest in place. If that final save fails, playback may omit a
track or stop at an older recorded duration; the returned in-memory manifest is
not proof of a successful disk save. TalkQTE cannot repair the metadata.

Tests inject these metadata failures in temporary folders. The
[native check](product-readiness.md#current-session-recording-warning-acceptance)
is open.

**Playback** (`src/components/MeetingAudioPlayer.tsx`). A saved meeting with a
recording shows **Audio** above its transcript: Play/Pause, a position slider,
and **Track**: Microphone, Call, or Both, mixed (the default when both exist).
Each turn's time toggles bounded playback for that turn (**Play m:ss** / **Pause
m:ss** or **m:ss–m:ss**) in the part of a resumed meeting it belongs to,
highlighting the active turn. Newly kept lines can retain optional reported end
times for local replay only; these are not included in model requests or
Markdown exports. Older builds ignore this optional metadata and can drop it if
they rewrite the meeting; the transcript remains readable. A turn with valid
ends for every included line stops at their latest end, including overlapping
speech, with no guessed padding. Older or incomplete timing is labelled
**Approximate** and bounded by the next grouped turn, or by a validated
available audio extent for the final turn. Without a trustworthy bound, the
timestamp is unavailable with **Use Audio Play** guidance. Early source EOF
shows the actual position and explains that audio ended before the replay
boundary; it does not establish a truncated saved file.

Moving the position slider clears the turn boundary. During playback it
continues from the new position. While paused, press **Play** to start there.
The notebook alone asks for a track's bytes (`kept_meeting_audio`,
notebook-only; never a path, file URL or the asset protocol). A worker indexes
the compressed AAC frames in memory on first use. Later jumps use that index,
including for existing recordings. Saved files stay unchanged. The player stops
at a damaged or incomplete tail. If more frames follow a break, it plays the
intact prefix and reports where that track stops. The other track can continue.
Corruption inside a frame with a valid header can go undetected and shift
playback within that piece (up to about eight seconds).

**Both** schedules the microphone and call together on one Web Audio clock. The
player decodes up to three pieces of about eight seconds per track at a time.
Each piece includes extra frames for decoder startup. The player counts back
from the end of the decoded samples and fills any missing leading samples with
silence. Jumps and pauses use a brief fade. A track that cannot be decoded shows
a warning while the other can still play. A new jump replaces the previous
playback request and can reuse work in progress. **Cancel playback** drops
unfinished loads but keeps completed indexes. Select the timestamp again for a
bounded turn. Leaving the meeting clears the player’s cache. A local read can
still finish after cancellation, but its reply cannot start audio.

After cancellation or a load timeout, **Play** retries unfinished tracks using
any completed indexes. A timeout or clock interruption preserves the selected
turn for retry. Otherwise **Play** resumes continuous playback. Move the slider
first to choose another position. Pause and natural completion suspend the clock
after a short fade. Play after the end starts over. The next **Play** resumes
it. If audio is loaded and scheduled but the resumed clock does not move for 2.5
seconds, the player starts the same request once on a fresh clock. Audio that
stops after it began, or a fresh clock that reports running without moving,
shows the interruption message. If a clock never finishes resuming, the
15-second load timeout applies and the message says the audio took too long to
load. Seeking, or changing turn or track, while a resumed clock is stuck loses
that recovery and shows the interruption message.

The browser tests compare synthetic output against uninterrupted decoding.
Playback, the fresh clock included, has not been checked in the native Mac app.
Device output timing and echo already recorded by the microphone (**T6**) are
separate checks.

- **No new dependency.** JSON files with `serde_json`; identifiers are 16
  random bytes as 32 hex digits (`getrandom`), checked before any use in a
  path.
- **Atomic writes.** Each file is written to a temporary file in the same
  folder at mode 600, flushed, then renamed over the old one. A keep writes
  the meeting before the list, and removes the meeting again if the list
  cannot be written, so a failure part-way leaves the list as it was.
- **Folder changes.** Optional names (up to 80 characters, 200 folders) and assignments live in the local index. Older version-1 files without folders remain readable. The index alone says which folder a meeting is in and is [written first](#write-failure-acceptance-and-remaining-recovery-work), so a move, rename or deletion that stops part-way leaves one answer. Folder names never enter provider context or exports. Deleting a folder unfiles its meetings and preserves their archive state.
- **Bounded and checked on read.** At most 1,000 meetings (a further keep
  asks the person to delete one; nothing is dropped on its own), an index of
  64 MiB, a meeting file of 16 MiB, 50,000 transcript lines of 8,000
  characters, notes of 20,000 characters, 1,000 cues, kept meeting notes of
  40,000 characters, titles of 200 characters, and no control characters
  other than line breaks and tabs. Labels appear only with both sources, and
  an application name only with an application source. A meeting file that
  fails any check, belongs to another id or states no version is not shown,
  is counted as "could not be read", and is never rewritten.
- **The list's size.** Everything the limits allow at once, 1,000 meetings of
  1,000 recording IDs each included, takes about 45 MiB, so the list never
  reaches 64 MiB unless its file was changed outside TalkQTE. The size is
  checked before each write as well as on read. A list that is too large is
  refused like a write to a full disk: the old one stays, and a meeting being
  saved for the first time waits as a recovery copy. Deleting a meeting goes
  ahead without a new list, and the deletion record hides the meeting. That
  record has no size limit, so its size never blocks a deletion.
- **An older build** can't read a list over 1 MiB, or a deletion record over
  1 MiB. [Going back](release-path.md#going-back-to-an-older-build) says what
  happens then.
- **Versions.** Both files carry `"version": 1`. A file from a newer version
  is never overwritten. With a newer index, no meeting is shown or changed and
  [no new one is saved](#keeping-a-meeting). A newer meeting file is not shown
  or changed.
  Only **Delete all meetings** removes them. This is the rule the release
  path sets for the settings file. A version-1 fixture is read in a test.
- **Deleting.** Before deleting any meeting content, TalkQTE prepares and
  flushes the replacement index to a temporary file. If that preparation
  fails (for example, because the disk is full), Delete reports a write error
  and leaves the saved meeting and committed index intact for retry. It then
  removes the meeting's folder and renames the prepared index into place.
  If the app stops in between, the next launch finishes or drops the deletion
  from its [record](#write-failure-acceptance-and-remaining-recovery-work).
  Deleting a meeting also takes it out of
  **Prior context** for the session, whether it was auto-selected or chosen
  with **Choose saved meetings**, and drops a recovered transcript that
  continues it (see Recovery after a crash).
  Deleting waits for the live session: while one is starting, running,
  paused or still stopping, **Delete meeting…** in Meetings and **Delete all
  meetings…** in Settings are disabled with the reason
  `Delete meetings when no live session is running.`, and the commands
  (including the companion card's **Delete**) refuse with that message, as
  **Reset settings** does. A resumed session would otherwise save the deleted
  meeting's earlier part again, and **Delete all meetings** would remove the
  running session's recording folder. The check and the deletion happen under
  the session lock, so a session cannot start part-way through.
  **Delete all meetings** (Settings, with an inline confirmation) removes the
  whole `meetings` folder, including files that could not be read, the
  recovery file and any recording; it also removes notes prepared for
  calendar meetings, takes every saved meeting out of **Prior context** and
  drops a recovered transcript still on offer. If you already chose **Keep**
  but the recovery is waiting to save, it cannot put the transcript back
  after **Delete all meetings** succeeds. Files are
  unlinked, not overwritten; copies in backups (Time Machine on macOS, system
  backups elsewhere) or exports are outside TalkQTE's control.
- **Not encrypted.** The files are plain JSON on the computer's disk under the
  person's account, protected by the folder's permissions and, if it is on,
  disk encryption (FileVault on macOS). [PRIVACY.md](../PRIVACY.md) says so.
- **Lab and development runs.** A launch with any lab setting
  (`TALKQTE_DEV_LAB_RUN_ID`, `TALKQTE_TIMING_LOG`, `TALKQTE_DEV_CUE_BACKEND`,
  `TALKQTE_DEV_LAB_DESCRIPTOR`, `TALKQTE_DEV_LAB_CONTEXT`,
  `TALKQTE_DEV_APPLICATION_SOURCE`, `TALKQTE_DEV_PLAYER_PID`; debug builds
  only) has no history: nothing is listed, read or written, and the offer is
  not shown. It calls `settings::lab_run()` so saved meetings and the settings
  file share the exact same guard.

## Commands

History storage and management commands are notebook-only
(`capabilities/main.json`, checked in `tests/privacy_boundaries.rs`). The
companion receives only `endPrompt` counts/state and permits only
`respond_to_end_prompt` (`capabilities/cue.json`). File work runs off the main
thread (`src-tauri/src/meeting_history_commands.rs`).

| Command                          | Does                                                                                                                                                                                                                                             |
| -------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `meeting_history_status`         | Availability, `afterSessionKeep` (`auto`, `ask`, `off`), `autoPriorContext`, session, saved meeting, audio warning, changes, recovery                                                                                                            |
| `answer_recovery`                | Keep or discard the specified offer by ID, including whether the user saw a source warning                                                                                                                                                       |
| `kept_meeting_missing_audio`     | Where each part starts whose recorded audio is lost, or still waits to be moved                                                                                                                                                                  |
| `kept_meeting_audio_parts`       | Lists a saved meeting's recorded parts and tracks for playback                                                                                                                                                                                   |
| `kept_meeting_audio`             | Read one track by meeting ID, part and track for notebook playback                                                                                                                                                                               |
| `set_after_session_keep`         | Persists `afterSessionKeep` (`auto`, `ask`, `off`) in `settings.json`                                                                                                                                                                            |
| `set_auto_prior_context`         | Persists `autoPriorContext` in `settings.json` and refreshes auto-selected prior context                                                                                                                                                         |
| `respond_to_end_prompt`          | Companion action for an ended non-empty live session (`keep`, `writeNotes`, `open`, `delete`, `dismiss`)                                                                                                                                         |
| `keep_meeting_in_history`        | Keeps the ended session under a title, optionally with the application's name; for a resumed part of a saved meeting, tries its failed update again                                                                                              |
| `update_kept_session_meeting`    | Writes the same session's later changes to its saved meeting                                                                                                                                                                                     |
| `kept_meetings`                  | The list in saved order, optionally filtered by a search with where its words are, and the open commitments count                                                                                                                                |
| `open_kept_meeting`              | One meeting in full, and whether its file holds [screens](#text-from-a-shared-screen) that can't be shown                                                                                                                                        |
| `edit_kept_meeting_notes`        | Saves or reverts a local edit of the kept meeting notes, for an exact revision                                                                                                                                                                   |
| `set_kept_line_mark`             | Removes the mark of one saved line, or puts it back (Undo), for an exact revision                                                                                                                                                                |
| `remove_kept_screens`            | Removes one or all [screens](#text-from-a-shared-screen) of a saved meeting, for an exact revision                                                                                                                                               |
| `kept_screen_picture`            | The [picture](#pictures-of-shared-screens) of one screen of a saved meeting, as bytes; nothing makes one yet                                                                                                                                     |
| `save_kept_screen_picture`       | Saves that picture as a JPEG where the person chooses                                                                                                                                                                                            |
| `session_screens`                | The screens of the meeting on screen: those of this session, and those of earlier parts                                                                                                                                                          |
| `remove_session_screens`         | Removes one or all of them, also from its recovery copy and saved meeting; says if a question was withdrawn                                                                                                                                      |
| `rename_kept_meeting`            | A new title                                                                                                                                                                                                                                      |
| `rename_kept_meeting_speaker`    | Renames a diarized remote speaker (`Speaker 1`, etc.) in a saved meeting                                                                                                                                                                         |
| `merge_kept_meeting_speaker`     | Marks one diarized speaker as the same person as another in a saved meeting (labels only)                                                                                                                                                        |
| `unmerge_kept_meeting_speaker`   | Undoes that merge, so the speaker shows its own label again                                                                                                                                                                                      |
| `set_kept_meeting_archived`      | Marks a saved meeting archived/unarchived (excluded from auto prior context when archived)                                                                                                                                                       |
| `delete_kept_meeting`            | Deletes one for good; refused while a live session is open                                                                                                                                                                                       |
| `delete_all_kept_meetings`       | Deletes the whole folder; refused while a live session is open                                                                                                                                                                                   |
| `kept_meeting_export_preview`    | Builds the Markdown preview for one saved meeting and holds it for save                                                                                                                                                                          |
| `export_kept_meeting`            | Saves the exact reviewed Markdown for a saved meeting through the native dialog                                                                                                                                                                  |
| `list_kept_meetings_for_context` | Lists saved meetings' notes and meeting notes (never transcripts) for Prior context selection                                                                                                                                                    |
| `create_meeting_folder`          | Creates an optional local folder name in `index.json`                                                                                                                                                                                            |
| `rename_meeting_folder`          | Renames a folder and updates every meeting assigned to it                                                                                                                                                                                        |
| `delete_meeting_folder`          | Removes a folder and moves its meetings back to unfiled (never deletes meetings)                                                                                                                                                                 |
| `set_kept_meeting_folder`        | Assigns a saved meeting to a folder or `null` to unfile                                                                                                                                                                                          |
| `position_kept_meeting`          | Moves a meeting in the saved order, optionally into another folder                                                                                                                                                                               |
| `list_meeting_series`            | Lists explicit **Since last time** meeting series and the current deletion counter                                                                                                                                                               |
| `create_meeting_series`          | Creates a named explicit series from two or more verified saved meetings                                                                                                                                                                         |
| `add_meetings_to_series`         | Appends verified saved meetings to an existing explicit series                                                                                                                                                                                   |
| `unlink_meeting_from_series`     | Removes one meeting from a series (dissolving the series below two members without changing the meeting)                                                                                                                                         |
| `read_meeting_series_loose_ends` | Extracts newest-first Decisions, Open questions, and Action items from surviving linked meetings' effective kept notes, with those meetings' open commitments and which of these rows are [chosen for the next call](#choices-for-the-next-call) |
| `add_series_change`              | Keeps two cited entries from two linked meetings as a [pair](loose-ends.md#pair-two-entries), if both lines still hold those words                                                                                                               |
| `remove_series_change`           | Removes one pair                                                                                                                                                                                                                                 |
| `set_next_call_choice`           | Ticks or unticks one open question or commitment [for the next call](#choices-for-the-next-call); a tick is checked against the meeting as it is now                                                                                             |
| `clear_next_call`                | Empties that list, or with `goneOnly` removes only the choices that lead to no row and counts them by reason                                                                                                                                     |
| `list_next_call`                 | Each stored choice as its source reads now, or a count by reason of those that lead to no row. Writes nothing                                                                                                                                    |
| `verify_meeting_series_sources`  | Checks deletion-counter provenance for an open series page, on refresh and before an action                                                                                                                                                      |
| `calendar_series_state`          | The [offer to link](loose-ends.md#a-series-suggested-by-the-calendar) a saved meeting, or the series it joined; none in a session                                                                                                                |
| `accept_calendar_series`         | Links the offered meetings, or adds them to the series that holds some, in one index write; refuses if any changed                                                                                                                               |
| `decline_calendar_series`        | Remembers **Not a series** for that event and drops its meeting IDs; refused during a session, as a yes is                                                                                                                                       |
| `suggest_calendar_series`        | Whether **Suggest a series for repeating meetings** is on; off until the person turns it on                                                                                                                                                      |
| `set_suggest_calendar_series`    | Changes it; off removes every record and every fingerprint held in memory, and on first removes any kept without agreement                                                                                                                       |
| `confirm_meeting_commitment`     | Confirms a cited action item inside its source `meeting.json` with immutable quote and optional separate correction                                                                                                                              |
| `keep_line_commitment`           | Keeps a marked line as a [commitment](#commitments-from-a-marked-line) for the person named, from the saved meeting's Marks                                                                                                                      |
| `update_meeting_commitment`      | Updates a commitment's correction or open/closed status (refusing stale `notesRevision`, or a marked line no longer found)                                                                                                                       |
| `remove_meeting_commitment`      | Removes one commitment, of either kind, from its source `meeting.json`                                                                                                                                                                           |
| `undo_remove_meeting_commitment` | [Puts the last removed commitment back](#undo-after-removing-a-commitment) as it was, from memory; takes only its ID                                                                                                                             |
| `list_meeting_commitments`       | Lists surviving commitments of both kinds newest-first across saved meetings with exact-match person filter options                                                                                                                              |

`set_kept_meeting_shared_with_ai_apps` shares a saved meeting with [AI apps on this computer](meetings-for-ai-apps.md), or stops that. Only the notebook may call it: the tick box **AI apps can read this meeting** on a saved meeting, shown while the feature is on in Settings.

## Evidence

All of it uses fictional meetings, temporary folders and synthetic audio.

- **Rust, screen text:** `screen_text/tests.rs` covers layout, limits and when a
  screen is read, `meeting_history/screens_tests.rs` the file and what must not
  read it, and `kept_screens_tests.rs` saving, resuming, removing, a crash at
  each write and a deletion while text is being recognised.
  `tests/shared-screens.spec.ts` covers the pages in Chromium and WebKit. All use made-up text.
- **Rust, pictures of screens:** `screen_pictures_tests.rs` covers the format and
  the limits, and `kept_pictures_tests.rs` each way a meeting is saved, left,
  resumed, deleted or crashes, removal, the launch cleanup, an older build's
  file and what a page can read. `tests/screen-pictures.spec.ts` covers
  the page in Chromium and WebKit. All pictures are made up.
- **Rust, screen reader:** `screen_reader/tests.rs` runs the reader on made-up
  windows and pictures: which window is read, Zoom's titles in each of its languages, a tab switched around a picture,
  lost access, Stop and **Turn off** while macOS holds it up, a full queue and a
  lab run. `page_tests.rs` covers what of a browser window is kept: tabs,
  bookmarks, lookalike addresses, no bar. `command_tests.rs` covers the setting and the companion's refusal.
  `vision_tests.rs` reads three made-up slides and a made-up browser window with Vision on macOS. No test
  looks at a screen or asks for access.
- **Rust, storage:** `meeting_history_tests.rs` covers the round trip, search,
  owner-only modes, damaged, oversized and newer files, limits, folders and the
  Markdown export. `meeting_history/search_tests.rs` covers where a search finds
  its words, and the limits on excerpts. `meeting_history/marks_tests.rs` covers
  saved marks: odd values, removal, races with other edits and equal lines.
  `meeting_history/series_tests.rs` and `series_changes_tests.rs` cover linked
  meetings and pairs, `next_call_tests.rs` and `next_call_command_tests.rs` the
  [choices for the next call](#choices-for-the-next-call),
  `calendar_series_tests.rs` the
  [series suggested by the calendar](loose-ends.md#a-series-suggested-by-the-calendar),
  and `index_size_tests.rs` the size of the list and of the
  deletion record. `meeting_history_upgrade_tests.rs` reads files from earlier
  builds.
- **Rust, recovery and deletion:** `waiting_offers_tests.rs` covers which ways of
  leaving a meeting are an answer, failed saves, the queue and two running copies.
  `resumed_audio_tests.rs` covers the audio of resumed parts,
  `refused_move_tests.rs` audio that waits, `lost_meeting_update_tests.rs` updates
  of a damaged or lost meeting, `kept_marks_tests.rs` marks through every way of
  saving, resuming and recovering, and `deletion_retention_tests.rs` what each
  deletion removes.
- **Rust, boundaries:** `tests/privacy_boundaries.rs` checks that the companion's
  end prompt carries counts only, never transcript text, notes, titles or app names.
- **Browser, with a stand-in for the commands:** `tests/meeting-history.spec.ts`,
  `tests/dock-end-prompt.spec.ts`, `tests/resume-meeting.spec.ts` and
  `tests/start-from-ended.spec.ts` cover saving, the companion cards, Meetings,
  recovery and the next start. `tests/search-to-line.spec.ts` covers search results,
  the jump to a line and refusals. `tests/saved-marks.spec.ts` covers saved marks.
  `tests/accessibility.spec.ts` runs axe-core on the
  Meetings list, an opened meeting and the export review.
- **Shared fixture:** `tests/fixtures/open-meeting-event.json` holds the event
  **Open** sends to the notebook. A Rust test (macOS and Windows) compares it with
  what the native sender emits, and the browser stand-in sends the same payload.

## What a real run must confirm

- A saved meeting written by a signed build on a device, at mode 700/600,
  under the real Application Support folder, and still there after an update.
- A long meeting (two hours or more) keeps and opens within a reasonable time.
- A rollback between two signed candidates leaves a newer history untouched.
- Time Machine and FileVault behaviour as described.

## Remote speaker names

Deepgram diarization IDs appear as **Speaker 1**, **Speaker 2**, and so on; missing IDs stay **Them**. Click a remote name in either Transcript to rename that speaker throughout the meeting. When editing a speaker name, one-click quick-label chips suggest parties parsed conservatively from the meeting title alongside **Teammate** and **External** without changing any label automatically. Enter or Save submits, leaving the editor also saves, and Escape or Cancel discards the draft. Blank input restores the numbered label. Names are limited to 80 characters, stored only with that meeting, searchable, and included in its transcript export. Existing v1 meetings without IDs or names still open unchanged. Renaming a saved meeting does not rewrite already generated notes.

**Same person.** When the provider numbers one voice twice, open either speaker's editor and choose **Same person as** another speaker. Every line of both then shows the other speaker's label (and a later rename names both). Lines keep their own speaker numbers: the merge is stored beside the names (`speakerMerges` in the meeting file, `speaker_merges` in the live session) and only changes labels: what Meetings and the live Transcript show, the transcript export, and the text of a meeting-notes request (live or regenerated from a saved meeting) all use the joined label, exactly as the notebook shows it. Cue requests are unchanged: they label every line "Speaker" and never carry speaker names. A merge adds no field to any request and sends nothing by itself. To undo, open the joined speaker's editor and choose **Split Speaker N**; the original labels return in the notebook and in later exports and notes requests (notes already written are not rewritten). Merges are kept with a saved meeting, survive reopening it, and a new session starts without any.

Speaker numbers are provider guesses, not verified identities. After a reconnect, new remote lines use Them without an editable speaker ID for the rest of the session, preventing a reused provider ID from inheriting an earlier custom name. Start a new session to restore numbering. Confirm attribution before naming someone or relying on generated notes. Native call accuracy remains unverified. The next acceptance check is an explicitly authorized fictional macOS call covering two remote voices, reconnect, rename, stop, reopen and export, with no cross-meeting names.

## The top of a saved meeting

**Back to meetings** comes first, then the meeting's title and details, then the
actions (**Link meetings**, **Rename**, **Export Markdown…**, **Archive**,
**Delete meeting…**) with whatever they open, then the folder and the page's
other choices. The order is the same at every width, for the eye, for Tab and in
the page a screen reader follows. **View transcript**, under the details, goes to
the Transcript heading and puts the focus there; a meeting without a transcript
does not show it. During a session, **View transcript** is in **Ask**, where it
opens the Transcript tab. See the [states](brand/saved-meeting-top.html) and the
[browser tests](../tests/saved-meeting-page.spec.ts). A real screen reader has
not been tried.

## Organizing and filtering meetings

New meetings start at the top of Unfiled. Drag a meeting by its handle onto a
folder header (even collapsed) to append it, onto another row to insert before
it, or onto Unfiled to move it out of a folder. **Folder for …** is the equivalent
non-drag move control. **Move … up/down** buttons move relative to the adjacent
visible meeting in the same group and work with Tab and Enter/Space. A successful
reorder returns focus to that meeting's drag handle and announces the move;
failed writes show an inline error and leave the previous list available to retry.
On a touch screen (a coarse pointer, or one that cannot hover) the drag handle is
not shown, since a tap on it does nothing: the Move buttons and the folder menu
are the way to move a meeting, their hint says so, and focus returns to the
meeting's first usable Move button.

The saved order survives reopening. Reordering changes only the moved meeting:
all other entries, including search-hidden, date-filtered and archived meetings,
keep their relative order. Clearing filters therefore restores them without
losing their places relative to each other. Renaming, notes updates and archiving
do not sort the list again. Folder deletion preserves the existing order while
unfiling its meetings. New saves start at the top; automatic prior-context ranking
continues to use relevance/recency rather than the manual display order.

**From date** and **To date** are inclusive, using the local calendar date of the
meeting's start. **Has notes** includes nonblank user notes or kept model meeting
notes; transcript and shown cues alone do not qualify. These filters combine with
search and **Show archived**. Clear filters resets date/notes choices while
preserving the search and archive choice. Invalid reversed dates explain how to
correct the range. Filters are view choices, not deletion or provider sharing.

`KeptSummary.hasNotes` is recomputed from actual readable meeting contents on
each listing, including older files whose index lacks that field. The full
listing supplies readable saved totals, archive states and unreadable counts;
turning future auto-save off does not hide existing history.

Order is an optional `order` ID list in the version-1 local index. Legacy files
without it start newest first; unknown order IDs are ignored and omitted IDs
retain date order at the end. The notebook-only `position_kept_meeting` command
validates the moved ID, canonical destination folder, distinct anchor ID and
anchor's folder scope. A [refused move](#write-failure-acceptance-and-remaining-recovery-work)
changes nothing. Older app builds may
ignore/reset custom order, so backward compatibility is content compatibility,
not preservation of this new preference across a downgrade.

Fictional Rust tests cover migration, reopen, scoped validation, hidden/archived
relative ordering, later edits, notes metadata and lab exclusion. Chromium and
WebKit checks cover drag, keyboard alternatives, combined filters, focus,
narrow layout, automated accessibility and error recovery. Real Tauri drag and
native VoiceOver behavior remain unverified. Next acceptance: an authorized
fictional native run moves/reorders with active filters, relaunches, clears them,
and confirms keyboard/VoiceOver feedback without lost meetings or note changes.

## Write-failure acceptance and remaining recovery work

Tests inject filesystem failures in temporary stores; they never fill the host
disk or read installed history. They check that:

- a refused checkpoint keeps the previous one and is retried without new speech,
  but never under **Don’t save** or after Stop;
- a refused or partial write leaves the previous meeting's bytes and no
  temporary file;
- an update whose list is refused puts the meeting's bytes back, also around a
  crash, and is reported as saved if they can't be put back
  (`half_saved_update_tests.rs`);
- a rename, an archive, a speaker name, join or split, a move or a folder change
  that is refused leaves every file as it was, and one that stays is reported as
  saved (`refused_change_tests.rs`);
- a crash at each step of a first save is finished once at the next launch, or
  leaves nothing after a Discard; a list that is damaged, newer, missing or
  older costs no saved meeting, and a file that can't be read is left for the
  next launch, with the audio it may name and without a question about it
  (`first_save_tests.rs`);
- a Delete whose index can't be prepared leaves the meeting listed, unchanged
  and deletable on retry, and a refused folder removal leaves the list as it
  was.

Each capture starts with a random ID. The optional `recordingIds` list in
version 1 content and index entries follows the recording from its first
recovery write through save and resume. Older readers ignore this addition. They
cannot enforce the deletion record and can strip the IDs when rewriting a
meeting.

Deletion writes a pending set of IDs and timestamps beside history. Moving the
affected directory commits deletion. A restart before the move drops the pending
change. After the move, the pending record blocks stale saves and recovery even
before the replacement index and cleanup finish. Cleanup retries on launch or
the next deletion. See [Privacy](../PRIVACY.md) for retention and limits.
Deleting a saved session clears its working copy. If only the earlier part was
saved, the new lines remain on screen. Starting another session asks whether to
discard those lines. Stay keeps them available for **Keep new transcript only**.

The index preserves the capture IDs even if the meeting file is damaged. When
deleting a meeting, TalkQTE reads capture IDs from the canonical meeting body
when readable and, when falling back to a damaged meeting's index entry, never
tombstones a remaining sibling's meeting ID or canonical capture IDs (PR #880).
Replacing a damaged deletion record on a clean launch also stamps a fresh random
`epoch` in `ids.json` so stale pre-replacement writers are refused. Launch
repairs stale index entries after an interrupted move. An empty marker records
that deletion happened even if the ID file disappears. When the app cannot
verify a recovery, it warns before saving a fresh copy. Resolving the offer
leaves other recordings alone. New sessions with a fresh ID can still save.
While the deletion record is damaged, Delete is refused until every recovery is
answered and the app is relaunched, which sets the damaged record aside. Older
builds and manually restored files after pruning can bypass these protections.

An edit of a saved meeting's notes can be saved although
[its listing was refused](#local-saved-summary-edits), and the error says so. After
other failed changes of a saved meeting in Meetings, neither file has the change:

- **Renaming, archiving, speaker names, joining and splitting speakers, and
  commitments with their Undo.** If the list write fails, the meeting's file is
  put back before the error is shown. If it can't be put back, the change is
  reported as saved.
- **Moving a meeting, and renaming or deleting a folder.** Every file is prepared,
  the list is written, and then the copy of the folder name in each meeting's
  file. If a meeting's file is refused after the list was written, the change is
  reported as saved: the list alone says which folder a meeting is in. That file
  keeps the old name until the meeting next changes.

A crash or a power loss between the two writes is not undone. Backups and exports
remain outside TalkQTE's control.

The next P1/P3/U6 acceptance gap is the
[native check of recovery](product-readiness.md#native-mac-checks-still-open).
Synthetic failure injection does not establish filesystem or power-loss behavior
on supported devices.

## Cue outcome metadata

Newly saved meetings retain fixed-size, content-free [cue outcome counts](cue-outcome-diagnostics.md) from their ended engine session. Older meetings without this field remain unknown; no cues does not imply model quiet. This adds no transcript logging or provider transmission. Saved meeting details shows a readable Session cue outcomes summary with expandable counts. Old or malformed metadata is shown as unavailable, never quiet.

## Confirmed commitments (Rust backend and Notebook UI)

`src-tauri/src/meeting_history/commitments.rs` stores confirmed commitments directly inside each saved meeting's `meeting.json` (never in a separate global store that could survive deletion). Each confirmation is identified by `(meetingId, notesRevision, actionId)`, where `actionId` is a stable random 32-hex-character ID assigned by Rust rather than an array position or a hash of a name or wording.

- **Wrap-up confirmation & immutable quote vs separate correction.** Inside any saved meeting with Action items in its kept notes (`src/components/MeetingCommitmentsPanel.tsx`), each cited action item can be confirmed as-is or with optional separate corrections (`owner`, `due`, `text`). Verified source line references (exact 1-based saved note lines under a recognized Action items section, plus optional exact transcript line references) and the original quoted action wording stay immutable and clearly labelled beside any corrected wording. Unconfirmed actions stay out of the cross-meeting list, and missing owners and dates remain blank (never inferred or saved as placeholders).
- **Fresh confirmation on underlying changes.** `notesRevision` advances whenever effective kept meeting notes change (while unrelated metadata edits such as rename, folder move, or archive leave it unchanged). Stale confirmations whose `notesRevision` or cited line changed are excluded from default active listings, flagged **Needs reconfirmation** (`needsReconfirmation: true`) in the meeting detail with a **Remove** control, and rejected on edit/close until freshly confirmed from the updated notes.
- **Cross-meeting Commitments view & exact-match filtering.** The **Commitments** tab inside **Meetings** (`src/components/CommitmentsView.tsx`) lists surviving confirmed commitments newest-first (`list_meeting_commitments`, main window only, excluded from `cue.json`), filters by **Open** / **Closed** / **All** and exact-match **Person** labels (`listing.owners`, never case-folding or merging similar names), supports inline **Edit**, **Close** / **Reopen**, and **Remove**, and jumps directly to the cited saved note line (or cited transcript line) with a return control. If the meeting changed after the list was read, a transcript line is not opened: the list is read again and a message says so.
- **Bring to a call.** An open commitment can be ticked **Bring to this call** or **Bring to next call**. Its choice is [stored for the next call](#choices-for-the-next-call), and it joins the [**Loose ends** checklist](loose-ends.md#bring-a-confirmed-commitment) for one session. Ticking it there changes nothing in the saved meeting.
- **Resumed calls and recovery copies.** The saved meeting is the only holder of its commitments. A session resumed from it takes no copy (`merge` in `src-tauri/src/engine/history.rs`), so `recovery.json` holds no commitment's ID, quote, owner, due date, wording or status. It does hold the meeting notes, and so the note line a commitment was confirmed from. Stop, a later update of the saved meeting, and **Keep** of a recovery into the same meeting leave the saved list exactly as it is, including changes made in Meetings during the call. A recovery kept as a separate meeting has no commitments, so none appears twice in **Commitments**. That also holds when the saved meeting's file can't be read: the recovery brings back its transcript and notes, not its commitments. Builds from #886 until #989 copied the resumed meeting's commitments into the recovery copy, and a recovery kept there as a separate meeting repeated each one as a second open commitment with the same `actionId` under the new meeting. Newer builds read such a file without them; [Privacy](../PRIVACY.md) says how long it stays.
- **Deletion, exclusions, and remaining gates.** Single **Delete** and **Delete all meetings** remove the source meeting's commitments, corrections, closed history, and person-filter entries along with its directory while keeping independent confirmations from other meetings intact, preserving live-session delete refusal and deletion tombstones/epoch guards. Confirmed commitments are excluded from Markdown exports, Prior context, provider cue/notes requests, and lab runs. Older version-1 meetings without `notesRevision` or `commitments` read cleanly with empty commitments. Automated evidence covers offline fictional Rust tests and Chromium/WebKit Playwright suites (`tests/commitments.spec.ts`); native macOS relaunch/deletion checks, VoiceOver verification, and real-meeting usefulness remain open.

### Undo after removing a commitment

After **Remove** in **Meetings → Commitments**, or in either list of a saved meeting's **Confirm commitments**, a line says "Commitment for Priya removed." with **Undo** (`src/components/RemovedCommitment.tsx`). `src-tauri/src/meeting_history/removed_commitment.rs` does the work.

- **The same record.** ID, sources, quote, correction, status, times and place in the meeting's list are as they were. The page sends only the ID; what goes back is what Rust took out.
- **One, in memory.** Rust holds the last removal only, never on disk. The next removal of any commitment replaces it, quitting ends it, and deleting its meeting or every meeting drops it.
- **On the page.** Focus goes to **Undo**, as after removing a mark, and after Undo to the commitment. A held key, or a second press within 500 ms, does nothing. Undo ends when the page is left, after another removal, and when the same note line is confirmed again.
- **If the source changed.** Undo follows the rules a commitment already has. One whose notes changed comes back as **Needs reconfirmation**. One from a marked line does not need the mark; if the line itself changed it comes back in its meeting's Marks without the line's words. **Commitments** lists neither, so it says where the commitment is.
- **Refused, with nothing changed,** when the meeting is gone, the commitment is there, its line has another by now, or the meeting has 200. Undo then goes. After a failed write it stays and can be tried again.
- **Next call.** Removing a commitment leaves its [choice](#choices-for-the-next-call) stored without a row, so Undo brings the tick back. A choice that has left the list meanwhile stays away: a call stopped, or the checklist was opened and said that a commitment left.

Fictional tests are in `removed_commitment_tests.rs` and `tests/undo-commitment.spec.ts`. The installed app and VoiceOver have not been tried.

### Commitments from a marked line

In a saved meeting's **Marks**, each marked line has one action, **Keep as commitment**. The person types who it is for, and optionally when. From there it is an ordinary commitment: listed in **Meetings → Commitments**, corrected, closed and removed there, and brought into a call like any other. A mark alone never makes one, and TalkQTE proposes none.

**On screen.**

- **The row.** Play, the line, then the action or, once kept, a plain tag such as "Commitment · Priya · Open", then the mark's removal. The tag takes the action's place, so the row keeps its height. Under 640 px the action or tag and the removal sit under the words. No action shows until the meeting's commitments have been read; if they cannot be read, the marks stay and a line says none can be kept now. A meeting with no marks says so too, since a commitment whose line is no longer found may be there unseen.
- **The form.** One at a time, under its row: **Owner**, **Due (optional)**, **Keep commitment** and **Cancel**. Focus goes to **Owner**. Enter keeps. Escape or **Cancel** closes it and returns focus to the action. With nobody typed it says "Type who this is for.", keeps focus and sends nothing.
- **After keeping.** A status line says "Kept as a commitment for Priya. It is listed in Commitments." with **Undo**, which removes it and returns focus to the action. Focus goes to the line, not to Undo. Undo stays until the person leaves the meeting or keeps another, and ends if its line changes. It cannot be corrected or closed meanwhile: that is done in **Commitments**, and leaving the meeting ends the section.
- **One press, one commitment.** One write at a time. Meanwhile the form, every **Keep as commitment**, **Undo**, **Remove commitment** and the removal of a mark do nothing; Play and the line itself still work, since they change nothing. For 500 ms after a commitment is kept or removed, or a mark is removed or put back, a second click in the same place and a key press do nothing, and a held key never repeats onto what takes focus. Rust refuses a second for the same line whatever the page does.
- **Removing the mark** keeps the commitment and says so: "Mark at 12:04 removed. Its commitment stays in Commitments." with **Undo**. The line then has no row here; the commitment is in **Commitments**.
- **A line that is no longer found.** The commitment leaves **Commitments**, the open count and the checklists, and stays at the end of its meeting's Marks as a plain row: "A commitment for Priya was made from a line that is no longer in this transcript as you marked it, so its words are not shown. It is left out of Commitments. Removing it cannot be undone.", what the person typed, and **Remove commitment**, which has no Undo. None of the line's old words are shown.
- **Refusals.** After any refusal the page reads the meeting and its commitments again. If the line changed, the form closes and the page says that nothing was kept, that what was typed is gone, and that it now shows the meeting as it is saved. If the line already has one, its tag shows; if the list cannot be read to say for whom, the form says "This line already has a commitment. Open the meeting again to see it." If another line with the same time and words has one, Rust's sentence is followed by where that one is: under **Open** or **Closed** in **Commitments**, or the row no longer found below. With several such rows the page says how many and that TalkQTE cannot tell which: the stored entry holds a fingerprint, not the words, and the list does not return it. The limit and a failed write show their reason under the fields, and the form stays.
- **A read never undoes a write.** These writes do not raise the meeting's revision, so every read is numbered and only the newest is shown. Each write ends by reading again, so a read that began before the write ended is dropped.
- **Words held in memory.** **Commitments**, the in-call checklist and the page after Stop hold a commitment's words while they are on screen. From the moment saved history changes until their own read answers, they hold back the words of a commitment made from a line, and its controls are named and described without them. If the line changed, it leaves. In **Commitments** the words are not in the page at all meanwhile, since **Bring to next call** is described by them; if that read fails, the card says "Not shown until the list has been read again." and stays so until a read answers.
- **The open meeting.** A saved meeting's lines change only when a session of that meeting writes to it: **Update saved meeting** or returning home with a save after it ended (an echo answer changes a line), and the Stop of a resumed meeting. Rust sends `meeting-history:changed` after each; `update_kept_session_meeting` sends it itself once the update is written, so no page has to remember to. The open meeting then reads itself and its commitments again. Until both have answered no row shows a tag or an action, so a commitment is never shown beside words its line no longer has. If the meeting cannot be read again, the line about commitments that could not be read shows. A form whose line changed closes, and the page says that what was typed is gone. Focus that was in the form goes to the section's heading; focus anywhere else stays.
- **In Commitments.** The words are labelled "Marked line" and the person's own "Your wording". The edit form requires **Owner**. **Transcript 12:04** opens the line.
- **One meeting, one file.** The saved meeting asks `list_meeting_commitments` for its own meeting only, and Rust then reads only that file, so opening a meeting never reads every other one. `owners` then holds that meeting's people only.

Browser tests with a fictional meeting are in `tests/line-commitments.spec.ts`, in Chromium and WebKit. The installed app, VoiceOver and what an older build does to the field have not been tried.

`src-tauri/src/meeting_history/line_commitments.rs` keeps a commitment the person makes from a marked line of a saved meeting, with no notes and no provider request. It needs who it is for; when it is due and the person's own wording are optional, with the limits of a correction above.

- **Stored apart, and without the line's words.** They are in the meeting's `meeting.json` as the optional `lineCommitments` list and never in `commitments`, where an entry without a note line makes the whole meeting unreadable, in this build and in every build since #886. An entry holds a random ID, the line's time (`atMs`), its place when made (`line`, a hint), a fingerprint of its words (`words`, the first 128 bits of their SHA-256, as for pairs), what the person typed (`correction`), `status`, `madeAtMs` and `updatedAtMs`. The format version is unchanged and there is no new file.
- **The fingerprint can outlive the line.** When an update leaves the line out, its words are gone from the file but the entry and its fingerprint stay, so that the line is found again if it comes back. They go when the commitment is removed or the meeting deleted. The fingerprint is a shortened SHA-256 hash without a salt, so someone who can read the unencrypted file could check a guess at a short line, as for a pair.
- **Found again on every read.** The line is the one at the stored place if it has that time and those words and is not a likely echo; otherwise the only such line in the transcript. If there is none, or two and neither is at the stored place, the line is not found and no nearby line is taken for it. A found line gives the record its words as they are now, as its only source. One that is not found gives no source and no words, is left out of the Commitments list, the open count and the checklists, can be removed and cannot be changed. If the line comes back with the same time and words, it is found again.
- **The same commands.** `update_meeting_commitment`, `remove_meeting_commitment` and `list_meeting_commitments` take both kinds. One from a line has `notesRevision` 0 in its ID, which no commitment from notes can have. Its `closedAtMs` is the time of its last change while it is closed. Changing or removing one is refused when the meeting's revision is not the one sent. Keeping one sends no revision: what could have changed is the line, and its place, time, exact words and mark are checked under the store's lock.
- **Like a mark, not like an edit.** Keeping, correcting, closing and removing one write only that meeting's file. The meeting's revision and `index.json` stay as they were, so a saved Ask answer or a reviewed draft made from that revision stays usable.
- **Where it lives.** The list belongs to the saved meeting and not to a session's content, so **Update saved meeting** and a resumed part leave it in place, and the running session and the recovery copy never hold it. A recovery kept as a separate meeting has none. It goes with the meeting on **Delete** and **Delete all meetings**. Both kinds count towards the 200 of one meeting. A line has at most one, and so do all lines of a meeting that share a time and words: a second is refused while the first is there, found or not, because the first would find the other line once its own is gone. The refusal says so, and the first can be removed in its meeting.
- **Reading is forgiving.** A `lineCommitments` value that is not a list reads as none, and an entry that is damaged or repeats an ID is left out alone. Neither makes the meeting unreadable. Reading also keeps at most 200 entries. What was left out is not written back, so the next write of that meeting drops it for good. A file without the field gains none when it is written back.
- **Where it does not go.** Exports, Prior context, search, Ask, a question about selected lines and notes requests build their input from other fields and are the same with and without one. The command is the notebook's alone and absent from `cue.json`. What `open_kept_meeting` returns holds the stored form nowhere.
- **Evidence and gaps.** Fictional Rust tests in `line_commitments_tests.rs` and `engine/history.rs` cover each point above, including three calls with four commitments from marks, one corrected and one closed, read by a fresh store. No older build was run against a file with the field, and nothing was tried in the installed app.

### Saved notes draft reconciliation

Renaming, archiving or moving the same meeting keeps an unsaved or failed-save
draft. The editor retains the exact revision on which typing began. When the
saved revision changes, saving is disabled until the person reviews the latest
full saved notes and explicitly chooses **Use latest revision, keep draft**, or
discards the draft with **Use saved notes and close editor**. Nothing rebases or
resends automatically. Leaving the meeting still discards an unsaved draft.

Metadata changes refetch full content rather than attaching a new revision to
cached notes. Every refresh is bound to its saved ID and selection generation;
navigation, deletion, unavailable history and unmount retire that generation.
A delayed response cannot reopen a cleared meeting or update a later visit,
even when IDs or revision numbers happen to match. Directly reopening the
same ID retires the old pending UI operation so the retained draft can be
reconciled; an old completion cannot unlock a newer save. The native exact-revision
write check remains authoritative. Fictional browser regressions cover dirty
and failed drafts, edit/rename response ordering, and held full-record reads
across navigation and deletion. Native filesystem recovery and webview focus
remain manual acceptance gaps.

## Choices for the next call

Rust can keep what the person ticked to bring to their next call (`src-tauri/src/meeting_history/next_call.rs`). A series' **Since last time** page, **Meetings → Commitments** and **Bring to next call** store choices, and the **Loose ends** checklist shows what `list_next_call` last answered: see [Before this call](loose-ends.md#before-this-call). This section covers storage and commands.

- **Stored.** An optional `nextCall` list at the top of `meetings/index.json`, absent when empty, so a history with nothing chosen is written byte for byte as before. It holds at most 50 choices, which add at most 11,720 bytes to the file (under 12 KB) when every ID and number is as long as it can be. `version` and `seriesVersion` are unchanged, so [an older build drops the list](release-path.md#going-back-to-an-older-build).
  - **An open question** is its series ID, its meeting ID, the revision of that meeting's kept notes (`notesRevision`) and the line number. That revision rises whenever the kept notes change, so the three name one line.
  - **A commitment** is the identity Rust already gave it: meeting ID, `notesRevision` (0 for one made from a marked line) and action ID. It also holds the series ID when it was ticked on a series page.
  - **Nothing else.** No words, title, name, fingerprint or time.
- **A choice never makes a row.** Every read builds the rows from what the meetings hold now and then looks for the rows that are chosen. A choice whose source changed matches nothing, so no old words can be shown, and a question never ticks another question that now sits on its line. A series read builds its rows from its own linked meetings only.
- **Ticking** (`set_next_call_choice`). Rust checks under the history lock, against the meeting's file as it is:
  - **A question:** the meeting is linked in that series, its revision is the one the page read, and that line is an open question. The meeting's current `notesRevision` is stored.
  - **A commitment:** it is open and its source still matches, the rule **Commitments** lists by. A named series must hold its meeting.
  - **Stored once.** Ticking what is ticked adds nothing. A commitment is one choice whichever page ticked it.
  - **Refusals.** A row that is not there as the page read it: "That changed since this page was read." A 51st choice: "The list for your next call is full. Untick something first." A failed write leaves the list as it was: "That could not be saved. Try again." A copy of the app that no longer matches the deletion record changes nothing and says to quit it and open TalkQTE again.
  - **Unticking** is never refused because something changed, and unticking what is not stored is not an error.
- **Before a tick, an untick or a clear writes.** The Keep of a queued recovery copy as its own meeting is finished after a crash only while `index.json` has the bytes it had when the Keep began. So each of these commands first finishes any such Keep, under the same hold of the history lock, as the reads that offer recoveries do.
  - **Cost.** One read of `meetings/undecided`, plus each copy waiting there. With nothing waiting, which is the usual case, it reads one folder.
  - **If it cannot be finished** (the deletion record does not permit it, the list of meetings is full, its files changed), the command is not refused: the choice is written, and that Keep stays unfinished as it would after a rename. Nothing of it is lost on disk.
  - **A page that clears at Stop must keep this:** the clear is its own command after the session has ended, never inside the save path, and neither waits for or depends on the other.
- **No meeting changes.** A tick, an untick and a clear write `index.json` only. No meeting file and no meeting revision changes, so a saved Ask answer or an open draft is not affected.
- **Reading** (`list_next_call`, and `chosen` in `read_meeting_series_loose_ends`). `list_next_call` returns the rows in the order they were ticked, each with the words, title and series name read now. The series read returns the linked meetings' open commitments and which of its rows are chosen. A question shows as chosen only on the series page it was ticked on. A commitment shows as chosen wherever it is listed.
- **What leads to no row.** Such a choice stays stored and is counted by reason, without saying which or what it said, until `clear_next_call` with `goneOnly` removes it. The command returns the counts of what it removed, so a page can say it once. One reason is kept: `goneOnly` leaves an `unavailable` choice whose meeting file is still there, because that meeting may read again after an update of TalkQTE or a passing read error. It is counted on every read until the meeting reads again, its file is gone, or the full clear ends it.

  | Reason         | When                                                                                                                                           |
  | -------------- | ---------------------------------------------------------------------------------------------------------------------------------------------- |
  | `notesChanged` | The kept notes behind a question changed anywhere, or a commitment from notes needs confirming again. Undoing the edit does not bring it back. |
  | `lineChanged`  | The line a commitment was made from changed, became a likely echo or went.                                                                     |
  | `closed`       | The commitment was closed.                                                                                                                     |
  | `removed`      | The commitment was removed from its meeting.                                                                                                   |
  | `unavailable`  | The meeting's file could not be read: it is missing, damaged, or saved by a newer build.                                                       |

- **What goes with its source.** These are removed and not counted. Renaming, moving and archiving a meeting change nothing.

  | Event                                                | What happens to the choices                                                                                                                                                                                                                                                                                |
  | ---------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
  | **Delete** a meeting                                 | Its choices leave the list in the index prepared before the folder is removed. A deletion that leaves a series with one meeting dissolves it, and the choices ticked under that series go too.                                                                                                             |
  | A deletion interrupted before the index was replaced | The old index still names them. Every read leaves out a choice whose meeting is in the deletion record, and the next launch rewrites the index without them.                                                                                                                                               |
  | **Unlink from series**                               | The questions ticked for that meeting on that series' page go in the unlink's own write, with commitments ticked there. A commitment ticked outside any series stays chosen. Linking again brings nothing back.                                                                                            |
  | A series dissolved                                   | Every choice ticked under it goes in that write.                                                                                                                                                                                                                                                           |
  | A meeting file missing at launch                     | The repair that drops it from its series drops what was ticked under that series in the same write, and nothing else. A commitment of that meeting ticked outside any series, and any choice of a missing meeting that is in no series, stays and is counted as `unavailable` until `goneOnly` removes it. |
  | **Delete all meetings**                              | The list goes with the folder.                                                                                                                                                                                                                                                                             |

- **Damaged.** A `nextCall` value that is not a list reads as nothing chosen. An entry that is damaged, repeats another or comes after the 50th drops itself alone, as does one that names a meeting that is not listed or a series that does not hold it. None of this makes Meetings unreadable, stops the cleanup at launch, or asks for a repair write. What was left out is gone at the next write of the index.
- **Where it does not go.** The running session never reads the index, so providers, cues and the live list cannot receive a choice. Exports, Prior context, Ask, a question about selected lines, notes requests and the recovery copy are built from a meeting's own content, which a choice does not touch. The three commands refuse any window but the notebook and are absent from `cue.json`. What the series commands return about a series holds no stored choice.
- **Limits.**
  - **Which call.** Nothing connects a choice to a call. The next live session takes the whole list, and the page empties it with `clear_next_call` once that session has ended, in a command of its own that no save waits for. If the page could not read the list when the session ended, it sends no clear and says that the choices stay.
  - **Stricter than pairs.** Any edit of a meeting's notes drops that meeting's question choices, also when the question's own line did not change.
  - **Two series.** A question in a meeting linked in two series can be ticked once on each page and is then two choices.
  - **After a failed clear** the choices are still stored.
- **Evidence and gaps.** Fictional Rust tests in `next_call_tests.rs` cover each point above with two similarly named series of three meetings each, read by a fresh store on the same folder; fictional Chromium and WebKit tests in `tests/before-this-call.spec.ts` cover the pages on a stand-in that mirrors these commands. Nothing was run in an installed app, and no older build was run against a file with the field.
