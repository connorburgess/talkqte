# Since last time · first slice design

[Proposals 4 and 9](feature-proposals.md#9-since-last-time) start with a question someone left open last week. Before today's call, see what the linked meetings recorded. Pick two questions for a private checklist beside the notebook. Only the person can tick them off. A tick means “covered this time” and expires with this session. It never changes the historical record.

This is a design for local kept meetings. Calendar suggestions were outside this slice; one came later, as [a series suggested by the calendar](#a-series-suggested-by-the-calendar). [Pairs](#pair-two-entries) and confirmed commitments [on the checklist](#bring-a-confirmed-commitment) came later.

**Delivery split.** The Rust storage, explicit linking/unlinking, newest-first note extraction with exact saved note-line citations, deletion counter and stale-read invalidation, atomic deletion cleanup, dangling-membership reconciliation, and main-window Tauri commands landed in PR #885 (covered by offline fictional Rust tests). The follow-up UI slice landed in PR #887, wiring the **Meetings** picker and **Since last time** series view, saved note-line jump, temporary session-only **Loose ends** checklist beside the live notebook, deletion invalidation, and fictional Chromium/WebKit browser specs (`tests/since-last-time.spec.ts`). Native desktop acceptance, VoiceOver, real-meeting use, and any four-of-five lookup comparison with people remain open gates.

## Link records explicitly

In **Meetings**, open a record, choose **Link meetings**, name a series and select a second record. Show both titles and start dates, allow inspection, then require **Save links**. Add later meetings the same way. Never suggest membership from similar titles, people, folders, dates or prior context. The one suggestion TalkQTE makes comes from [the same repeating calendar event](#a-series-suggested-by-the-calendar), and it links nothing until the person chooses. Clearly mark archived records and require deliberate selection. Disable linking when history is unavailable, including lab runs.

Use the existing listing for the picker. Rust must check distinct IDs, expected revisions and readable records together under the history mutation lock. Refuse stale choices and refresh the picker. Store a new series ID, display name and ordered unique meeting IDs in a bounded, versioned extension of the history index. Preserve memberships on every unrelated index rewrite. Older indexes start with no series. Test downgrade protection before writing the new format.

Open the page immediately after saving. Group by meeting, newest start first, using selection order to break ties. Show decisions, questions labelled **Open at this meeting** and actions with their sources. No automatic pairing, provider request or claim that a later meeting settled an issue. A record without usable items still offers **Open notes** and explains what is missing.

## Pair two entries

In **Since last time**, choose **Pair two entries**, then one entry from each of two meetings. They stay side by side under **Entries you paired**, the earlier meeting first, each with its exact saved note line. Decisions, open questions and action items can be paired with each other. **Remove pair** offers **Undo** until the person leaves or removes another pair. TalkQTE never suggests a pair and never says that anything changed, was replaced or was settled.

- **Stored.** Each side is a meeting ID, a section, a line number and a fingerprint of the entry: the first 128 bits of its SHA-256. The words are not stored. Pairs are an optional `changes` list inside their series in `index.json`, and `seriesVersion` stays 1, so [an older build drops them](release-path.md#going-back-to-an-older-build).
- **Read.** Each read looks for the fingerprint in the same meeting and section. It takes the only entry with those words, wherever its line is now. If several entries have the same words, it takes the one at the stored line. Otherwise the side stays blank and says so, with **Open notes**, until the person removes the pair. The words of another line are never shown. A pair with a blank side has no **Undo**.
- **Same words twice.** If two entries in one section have the same words and both move, neither is guessed, so the side is blank. If one of them moves to the stored line, the pair points at that one. If the chosen line is edited or removed and one other entry in that section has the same words, the pair moves to that line, although the person did not choose it.
- **Damaged.** A damaged `changes` value reads as no pairs, and a damaged pair drops only itself. Neither makes Meetings or the series unavailable, and neither is rewritten until something else changes the index.
- **Removed.** Unlinking or deleting either meeting removes the pair, and dissolving a series removes all of its pairs. Unlinking says how many went. Linking the meeting again does not bring them back.
- **Refused.** Rust checks under the history lock that both meetings are linked and that both lines still hold the chosen entries. A higher revision alone does not refuse. After a refusal the page is read again and choosing ends. A copy of the app that no longer matches the deletion record can neither add nor remove a pair, and says to quit it and open TalkQTE again.
- **Double clicks.** A pair action can put another button under the pointer. For 500 ms after it changes the page, a second press in the same place does nothing, whatever is there now. A click elsewhere and Escape always count. Any key press on a button within that time is ignored.
- **Limits.** 200 pairs over all series. The same two entries again return the pair there is.
- **Never reaches.** Ask, notes requests, prior context, exports, recovery and the companion are built from a meeting's own content, which a pair does not change.

Opening a source while choosing leaves the page, so the first choice is lost. The bar repeats the chosen words to make that rarely necessary. Fictional checks are in `src-tauri/src/meeting_history/series_changes_tests.rs` and `tests/series-pairs.spec.ts`. The installed app, VoiceOver and real meetings have not been tried.

## What qualifies as a source

[Kept history](meeting-history.md) has an important limit. The live draft contains checked items, but the current keep command accepts Markdown. A saved summary or regeneration's checked Markdown does not by itself establish which transcript line supports an edited sentence.

- Read only linked records by ID and current revision. Use the effective kept notes, respecting local edits. For existing records, show verbatim entries under recognized decisions, open questions and action items headings. Cite the exact saved **note** line, including its section, and open it in that revision. Label it as a note. Never turn a typed timestamp into a transcript link. Leave ambiguous formatting in **Open notes**. Free-form personal notes, cues, audio and unkept drafts are outside this extraction.
- Where verified structured citations become available, resolve the source kind and line index against the exact frozen content in Rust. Require matching text and show whether the source is transcript or written notes. A metadata revision requires a fresh read. On edits, replacement, resume or failed validation, drop stale references before rebuilding. Never attach the old quote to new wording.
- Proposal 5 needs no new storage for copying. Keep the checked action and its source references together until preview. Selecting, editing or copying does not confirm anything. Selection positions expire with the draft.

## Future confirmed actions

_Proposal 10 now has a first Rust and Notebook UI slice merged on `main` (PR #886, PR #889; fictional Rust and browser coverage only; native relaunch/deletion, VoiceOver, and real-meeting checks remain open — see [Confirmed commitments](meeting-history.md#confirmed-commitments-rust-backend-and-notebook-ui)). The design rules below govern that implementation._

For proposal 10, identify a confirmation by saved meeting ID, notes revision and a stable action ID assigned by Rust. Never persist an array position or derive identity from a name or the action wording. Keep the verified source lines and original quote immutable. Store the person's correction separately, leaving missing owners and dates blank. Only an explicit link can associate people across meetings. Require fresh confirmation when the underlying action changes.

Keep confirmations with the source record. Deleting it must remove the action, corrections, open or closed history and any search entries. Verify absence after restart while retaining independent confirmations from other meetings.

## Keep the checklist separate

Project only selected questions and their source references into temporary session state. Make the destination session explicit and clear the list on removal, stop, replacement or restart. Rows left unticked at Stop are [shown once more](#after-stop-what-was-not-ticked) on the ended session, from memory. Speech and cues cannot tick a box. Keep the list out of written notes, recovery, provider inputs, prior context, exports and the companion. Existing independent prior-context settings still apply to the source meetings.

## Bring a confirmed commitment

In **Meetings → Commitments**, tick **Bring to next call**, or **Bring to this call** during a live session, on an open commitment. It joins the open questions on the same checklist, showing the person's own correction with the quote kept apart, the owner and due date only when recorded, the meeting and its date, and one link to the exact saved note line. During a call that link leaves the session running, and **Back to call** returns to the same tick marks, tab, transcript line and page position. A tick means covered in this call. It never closes the commitment, and closing one stays in **Meetings**.

- **Identity.** A choice is held by saved meeting ID, notes revision and the action ID assigned by Rust, never by name or wording. Two people with similar names stay two rows.
- **Checked before shown.** The app reads the commitments again when saved history changes, when the checklist opens and when a session starts. On opening and at session start the rows stay hidden until that read answers. During a history change they stay on screen until it answers. This uses the existing `list_meeting_commitments` command. It adds no command, stored format, permission or provider request.
- **What leaves.** A commitment that was closed, removed, needs confirming again or lost its meeting leaves the list. A short alert says which of these happened without a title, name or quote. If the read fails, every commitment leaves. Open questions keep their own check, so a failure of either kind does not remove the other.
- **What it never does.** The same limits as the open questions apply: memory only, bound to one session and cleared at Stop, with nothing in notes, recovery, provider requests, prior context, exports or the companion. One left unticked is [shown once more](#after-stop-what-was-not-ticked) after Stop.

Fictional Chromium and WebKit checks are in `tests/commitment-in-call.spec.ts`. Native use, VoiceOver and real calls have not been tried. An open **Last two minutes** excerpt closes when another page opens, as before.

## When an open question leaves

A meeting's revision rises when a commitment is closed or the meeting is renamed, not only when its notes change. A changed revision therefore starts a second look instead of ending the matter.

- **When it is checked.** The app checks the open questions when saved history changes, when the checklist opens and when a session starts. On opening and at session start the rows stay hidden until that check answers. Notes edits and renames are not announced to the checklist, so the check on opening is what finds them.
- **What stays.** If `verify_meeting_series_sources` refuses, the app reads the series again with `read_meeting_series_loose_ends`. A question stays, with its tick, when every meeting its series was read with is still linked and the same open question is still at the same line, word for word, under the same heading. It then carries the current title and revision. Linking another meeting takes nothing away.
- **What leaves.** Any other question leaves, and a short alert says whether its notes changed, its series changed, a source was deleted or it could not be checked. The alert has no title, name or quote. A line that moved counts as changed.
- **Only that series.** Questions from other series stay, also after a deletion. An alert about a commitment does not replace one about a question.

This adds no command, stored format, permission or provider request. Fictional Chromium and WebKit checks are in `tests/loose-ends-notices.spec.ts`.

## After Stop: what was not ticked

Stop a call with the Notebook page selected. The ended session lists, in its Focus column under the topics the Live list already shows there, the lines you marked and the checklist rows you never ticked ([proposal 12](feature-proposals.md#12-wrap-up-page)). It asks nothing, nothing new shows during the call, and Stop itself is unchanged.

- **Marks.** Read from the saved meeting with the read that opens it in **Meetings**. Every mark that meeting holds is listed, so a resumed meeting shows its earlier parts' marks too. Each opens that meeting at its line. A call that was not saved, or whose saved meeting can't be read, shows no marks here.
- **Not ticked.** The open questions and commitments left unticked, with their meeting. Ticked rows are dropped at Stop, and the page says nothing about them. "Not ticked" is all it claims: it does not say a row was missed.
- **Held in memory only, and only on this page.** The checklist still clears at Stop. The unticked rows are copied to a second in-memory list that exists while the ended session is the selected page. That is about the page, not the window: the rows stay while the window is hidden, minimised or behind another, for as long as TalkQTE runs. Opening another page (Meetings, Settings, a mark's line), starting or resuming a session, and returning home all drop it, and coming back shows none. If the session ends while another page is open, or the window reloads, crashes or quits, nothing is held. The rows go to no command, file, recovery copy, export, provider request, prior context or the companion.
- **One press, one row.** Carrying a row puts the next row's action under the pointer and the keyboard focus. For 500 ms after a carry, a second click in the same place and any key press do nothing, and a held key never repeats onto the next row. A click elsewhere always counts.
- **Carry to next call.** Puts the row back on the ordinary checklist for the next live session, exactly as **Bring to next call** and **Carry to session checklist** do: in memory, lost when TalkQTE quits. Storing such choices is part of proposal 14 and is not built.
- **Checked before shown, and again.** Each row is read again with the checklist's own checks as the page opens and whenever saved history changes. Until the first read answers, the rows keep their room and stay hidden, so one closed or deleted during the call never shows. A row whose meeting was deleted, closed or changed leaves, and one line says so in the checklist's words, without a title, name or quote. A read that fails takes its rows with it and says they couldn't be checked, as on the checklist.

This adds no command, stored format, permission or provider request. Fictional Chromium and WebKit checks are in `tests/wrap-up.spec.ts`: the stand-in records every command the page sends, and none carries a row's words. The installed app, VoiceOver and real meetings have not been tried.

## A series suggested by the calendar

After Stop of a meeting prepared from a repeating Google Calendar event, on its second or third saved occurrence, the ended session offers once to link it with the earlier meetings of that same event ([proposal 18](feature-proposals.md#18-a-series-suggested-by-the-calendar)). The same row sits under a saved meeting's header in **Meetings** until it is answered. Nothing is offered before or during a call, nothing links by itself, and titles, dates, people and folders are never compared.

- **What identifies the event.** While **Suggest a series for repeating meetings** is on (Settings → Capture & prompts, shown with a Google account, on by default), the calendar sync asks Google for one more field, `recurringEventId`, in the list request it already makes. No scope, permission prompt or request is added. The ID stays in memory with the event copies. Selecting a prepared meeting turns it into a fingerprint: the first 128 bits of a SHA-256 hash over the provider, account ID, calendar ID and repeating event ID, with a 64-bit hash of the account ID so that a disconnect can find its records. Two repeating events with the same title have different fingerprints. A one-off event, an ad hoc session, Apple Calendar and call prompts have none.
- **Held in memory until the save.** The fingerprint travels with the prepared meeting to the session and is written only with the saved meeting, as a second index write after the save. A crash before the save leaves nothing, and a meeting kept from a recovery or continued by a resume is not counted.
- **What is stored.** An optional `calendarSeries` list in `meetings/index.json`, absent when empty, so a history with no repeating meetings is written byte for byte as before. Each record is the fingerprint, the account hash and one of: the IDs of the saved meetings so far (the newest 20), the series they were linked as, or that the person said no. At most 100 records; the oldest one still collecting makes room, and if none is, a new event is not recorded. The list is read leniently: a damaged list or record drops itself and never makes Meetings unavailable.
- **The offer.** With no meeting of the record in a series: "Part of _name_?", naming the newest meeting's title, and **Link meetings** makes a series of exactly those meetings. With some in one series: **Add to series** adds the others and removes nothing. All in one series already, or spread over several: no offer. Rust checks IDs and revisions under the history lock as it does for **Save links**, and refuses a press on meetings that changed.
- **After a yes.** Later occurrences join that series in the write that records them, while it has room, and the ended session says "Added to _name_" with **Remove from series**, the ordinary unlink. A meeting removed that way stays out.
- **After a no.** The record keeps only the fingerprint and the answer. **Link meetings** by hand still works. Taking apart a series made this way counts as a no. A series lost because its meetings were deleted removes the record, so two later occurrences can ask once more.
- **Removal.** A deleted meeting's ID leaves every record in the write that takes it out of its series; the launch repair and the series reconcile prune records the same way after an interrupted deletion. **Delete all meetings**, turning the setting off, and disconnecting the account remove the records and the fingerprints in memory. If the write on disconnect fails, the records are unusable at once, because an offer is given only for a connected account, and the next launch removes them.
- **Where it does not go.** Providers, Ask, prior context, notes requests, Markdown exports, the recovery copy, the companion, logs and error messages. The page receives meeting IDs, dates and a series name only.
- **One press.** A yes puts another button under the pointer and the keyboard focus, so the row uses the 500 ms second-press guard. Focus moves to **Since last time** after a yes on the ended session, and to the sentence otherwise; the change is announced through `role="status"`.

Fictional Rust tests are in `meeting_history/calendar_series_tests.rs`, `direct_calendar/tests.rs` and `lib.rs`; Chromium and WebKit checks in `tests/calendar-series.spec.ts`. No real calendar account was connected. What Google returns for `recurringEventId` with this request, for a moved or separately edited occurrence, and after "this and following events" is assumed from its documentation and not checked here. The installed app and VoiceOver have not been tried. An older build drops the records when it rewrites the list ([Going back to an older build](release-path.md#going-back-to-an-older-build)).

## Unlink and delete

Unlink removes membership and any dependent selections without changing the original meeting. Dissolve a series below two members. No question text, excerpts, search index or comparison cache is stored with the links. Derive the page afresh from surviving records.

At the start of each read or generation, capture the deletion counter, source IDs and revisions. Carry them through selection, display, copy, export and save. Every successful single or bulk deletion advances the counter under the runtime lock. Check the counter under that lock before accepting a result. If it changed, proceed only when every source still exists at the expected revision with the same series membership. A surviving source cannot vouch for a missing one.

If any source is unknown, missing or deleted, discard the whole pending result, the selections and checklist questions from that series, and queued copies. Say “A source could not be verified after deletion. Open the series again.” Keep titles and excerpts out of the message. Rebuild from surviving records. A cancelled deletion or a failed deletion with the source intact preserves pending work.

Extend the shared Rust Store deletion path, including companion deletion. Under the same lock, prepare an index without the ID in any series before removing the meeting directory and committing the index. Revoke pending reads and invalidate visible pages, citations and pending checklists across windows. Ignore late results by request generation and revalidate membership and revision before display. Preserve the current refusal to delete during a live session.

Directory removal and index replacement can fail separately. Report failure, hide uncertain results and reconcile missing records on reload and startup before showing a series. Repair dangling memberships before further writes or keep linking unavailable if repair fails. **Delete all** must clear all series and temporary state along with the history root.

## Evidence needed before acceptance

Use two similarly titled fictional series. Verify immediate newest-first entries without pairing, exact note and transcript destinations, edited and legacy records, and a missing section. Choose two questions, tick one manually and verify that speech changes neither. Inspect provider payloads and export previews for checklist leakage. Exercise unlink, single and bulk deletion, an interrupted write, a late read and restart. During generation, delete one of two sources, an unrelated meeting or all meetings. Repeat with one source ID unavailable. Only the unrelated deletion with both sources verified can preserve the result. Inspect the reopened store for deleted references. Stop on a crossed series, stale quote or deleted reference. The separate four-of-five faster lookup comparison still needs approval for work with people.
