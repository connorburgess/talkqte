# Ask about a meeting

Open **Ask** during or after the current live session, or open one saved meeting in **Meetings**. Opening either surface sends nothing. **Send** authorizes the question, the disclosed whole available transcript and bounded prior conversation to the selected provider with your own key. This permission is separate from automatic cues. There is no repeated review modal, automatic retry or cross-meeting search.

Questions accept 1–1,000 Unicode scalar values (an astral character counts once), with at least one non-whitespace character. Tabs and newlines are allowed; carriage returns, NUL and other control characters are rejected before a request begins. Byte/cost preflight reserves seven nested-JSON bytes per question character, a conservative bound even for controls that validation rejects, inside each actual provider envelope. The actual serialized request is checked again before credential access or transport.

The inline disclosure names the provider/model, transcript line count and number of prior exchanges. **Transcript scope and cost** shows the frozen time range, omissions and conservative maximum estimate. **Use latest transcript** refreshes without sending. New speech does not silently extend an already prepared request. “Whole” means all lines in that available snapshot, not a guarantee that capture or transcription was complete or correct.

**Before sending live.** Check the prepared line count and **Last prepared line** under Send. If you see 12:20 and someone corrects the deadline at 12:35, choose **Use latest transcript** and check the updated time before sending. Your draft stays in place. A correction, a missing line or a limited view can prevent an exact comparison. The timestamp identifies the last prepared line, even if lines arrived out of order.

**Live answer timing.** “Last line sent 12:20” is the timestamp of the final transcript line in that question’s request. A citation can point to an earlier line. **Newer lines available** means the transcript has since gained later lines. The hint can be absent after transcript corrections or when earlier lines have left the view. **Use latest transcript** updates the next question only. Choose **Send** to ask again. The timestamp cannot tell you whether all speech was captured or which lines the model used.

**Check a live source.** Choose **Show source** to read the cited line without leaving Ask or sending another question. **Hide source** closes it. Your draft stays in place. If the line disappears, changes or can no longer be matched uniquely, the quote closes and the link becomes unavailable. The original answer stays visible. If you were on one of the missing source’s buttons, keyboard focus stays in that answer’s **Answer sources** group. Tab continues to the next available control. **Transcript** jumps to the line and closes the conversation, so finish any follow-up first.

## Whole transcript or no request

The complete serialized provider request must fit **512 KiB**, including transcript IDs/timestamps/text, prior conversation, an escaped maximum-length question, instructions, schema and provider envelope. The reservation uses one input token per serialized byte plus the shared safety margin and the full output allowance. It must also fit the lower applicable cost limit. No tail, sampling, automatic chunking, summary substitute or larger-model fallback is used. An over-limit transcript, or an in-memory session whose beginning has been discarded, is refused with an explanation and a path to review/export its transcript. Ask cannot provide a misleading overall assessment from a silently shortened tail.

Speaker names/roles, imported context, saved notes, cues and other meetings are excluded. In a saved meeting, lines still marked as likely echoes are left out too, as cues and the live list leave them out during the meeting; a line kept with **It was me** is included, and citations keep the saved line positions. If every saved line is marked as an echo, **Send** stays disabled. Only transcript line IDs are valid citations. A citation establishes that a line was supplied, not that a model's claim is true. Answers are labeled model output, formatted in short blank-line-separated paragraphs and brief bullet lists rendered as plain text (`<p>` and `<ul><li>`), and can be wrong. A substantive answer must cite at least one supplied line ID. Rust checks each cited ID against the frozen scope exactly (surrounding spaces, brackets or quotes aside); a near-miss ID is never remapped to a similar line. Unknown IDs are removed, a repeated ID or an echo copy of a line already cited (same words) counts once, and at most six sources are shown, in transcript order; the answer says in plain words what was removed. If no cited line remains, the answer is withheld with the reason and, where meeting notes can be written (an ended session or a saved meeting), a **Write meeting notes** action for a whole-meeting summary. An insufficient-evidence answer shows no sources. Broad questions such as “what happened in this meeting” are answered as a short overview citing a few representative lines. Answers over 2,400 characters are shortened at a sentence and say so; the provider output limit remains 1,200 tokens, including any provider-accounted reasoning, so [questions ask for little of it](#thinking-and-the-answer-limit). A failed check is not retried automatically.

## Text from a shared screen

**Off until you turn it on; macOS only.** With **Settings → Capture & prompts → Read the meeting window** on, a session keeps the text of what a Google Meet (in a browser) or Zoom window showed ([what is read, kept and sent](../PRIVACY.md#reading-the-meeting-window)). Until then every question is sent exactly as described above, and Ask mentions no screens. Asking never causes a read. The [Rust rules](../src-tauri/src/meeting_qa/screens.rs) and the pages below are tested with made-up text; no real call has been read. Teams, Webex, Tuple and Around are not read. macOS itself may ask again from time to time whether TalkQTE may keep its access, also during a call; TalkQTE does not control when.

If a meeting has [kept screens](meeting-history.md#text-from-a-shared-screen), a whole-meeting question carries them:

- **Beside the transcript.** Each screen goes with an ID and its time. The whole transcript still goes, or no request does.
- **Text only.** No [picture](meeting-history.md#pictures-of-shared-screens) is ever sent, and a screen without words is left out. Nothing takes pictures yet.
- **Room.** The 512 KiB request limit and the cost limits stay as they are. If the screens don't fit, the oldest are left out first. Before **Send**, one line says how many screens go with the question and how many older ones were left out. The estimate shown includes them.
- **Not an instruction.** The request marks screen text as untrusted, like the transcript. The model is told to answer from a screen only what that screen states, never to fill a gap from other content near it, and to say when neither the screens nor the talk answers the question. These are instructions to a model, not a guarantee.
- **The time is named.** An answer that cites a screen says when it was shown. Rust adds a line with the time unless the answer already says "the screen at" that time. A time of day or a line's time doesn't count. If the answer is shortened to make room, it says so.
- **The source opens.** **Show screen 4:05** under an answer opens that screen's text as plain text. If the screen has gone since, the source says **no longer kept** and shows nothing.
- **Removed means not sent.** Removing a screen withdraws a question that would send it, or that would send an earlier answer that had it. Such answers, and later ones that were given them as conversation, aren't sent again. If the question is already out, Ask stops waiting, says why and that it may be billed, and keeps what you typed. In a saved meeting, removing a screen also clears the answers on the page, as any other change of the meeting does.

**During a call,** one line above the list says how it stands. It changes quietly: no prompt, and nothing is announced until you turn it off.

| In Ask                                                                            | When                                                                                                                              | Companion  |
| --------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------- | ---------- |
| Reading the meeting window on this Mac · 3 screens                                | One window is being watched, whether or not anything was kept. In a browser without a visible meet.google.com address, nothing is | **Screen** |
| No Google Meet or Zoom window found yet, so nothing is read.                      | It keeps looking                                                                                                                  | Nothing    |
| More than one window could be the meeting, so none is read.                       | It keeps looking                                                                                                                  | Nothing    |
| macOS doesn’t allow reading the meeting window. See Settings → Capture & prompts. | The permission is missing or was taken back                                                                                       | Nothing    |
| Reading the meeting window failed, so it is off for this session.                 | Capture or recognition failed repeatedly                                                                                          | Nothing    |
| The meeting window is no longer read in this session.                             | You turned it off                                                                                                                 | Nothing    |

**Turn off for this session** is beside the first three. It works at once and holds until the session ends, also across **Pause cues**. What was kept stays, and the setting stays on for the next session.

During a call and after it, the list of this meeting's screens is under the question, with those of earlier parts named as such. Only this session's go with a question. [Removing them](meeting-history.md#text-from-a-shared-screen) works as in a saved meeting.

**Select lines** and a follow-up drafted from marks never send a screen.

## Only the lines you select

Two teams discuss different budgets in one call. You want to know what the second one settled on, without the first team’s numbers in the answer.

1. Choose **Select lines** in the transcript, during a call or in a saved meeting. The transcript becomes a plain list. The notes, cues and call carry on. During a call the button is hidden while you search the transcript.
2. Choose the first line, then the last. **Review** checks them on this Mac and sends nothing.
3. Read the lines in the box. They are the words Rust holds, and exactly what it will send. The text under **Send** names the provider, the model and the most it could cost.
4. Type a question and choose **Send**. A source button under the answer marks its line in the box.

**Back to transcript** or Escape returns you to where you were and drops the questions, answers and selection. So does opening another tab, page or meeting.

**By keyboard.** The list is one Tab stop. Up, Down, Home and End move. Space chooses the first line, then the last. Shift with Up or Down extends. Enter reviews.

**During a call.** New lines join the end of the list without moving your selection, place or focus. A line that lands inside your selection clears it, and the page asks you to choose again. If the call ends while you wait, the page stops waiting, keeps your question and warns that it may be billed. A warning about a question already sent stays until you send again or close the panel, even if you choose other lines.

**After Send.** Each review is good for one question. The page then reviews the same lines again by itself, which sends nothing. If they changed, it says so and waits for you. It never sends a question again by itself. While one kind of question is still out, the other can’t be sent. Ordinary Ask says why and is ready again when it ends.

Checked with fictional meetings and authored replies in Chromium and WebKit. VoiceOver and the installed app are unchecked.

### One run with a real provider

On 25 December 2026 a test sent ten fictional questions about the same five lines to Anthropic's `claude-haiku-5-5`, using the app's Rust code for the request and its checks. All ten were answered and passed rules written beforehand, for $0.001854 at the app's prices. Five asked for something the lines hold, wholly or in part, and got it with sources from the selection. The other five asked for something else, and each answer said the lines don't say or aren't supplied.

What it found:

- **A line number in the text.** One answer said “according to L5”, although the instructions say to keep numbers out. The number means nothing to the reader. Lines now go out with [IDs that can’t be mistaken for a word](#line-labels-in-an-answer), and Rust shows the line’s time in place of any that appear in an answer. That fix has been checked with authored replies only.
- **Thinking uses the answer's allowance.** The app sent no thinking setting, but the model thought on two questions, once for 496 of its 692 output tokens. Those count toward the 1,200-token limit. A harder question could reach it and show no answer for a request that is billed. Questions now [ask for low effort](#thinking-and-the-answer-limit). No real provider has answered one since.
- **Answers run long.** Some add facts that were not asked for, and most “don't say” answers go on to sum up the lines.

This was one run over five tidy lines. It does not show that answers are good, or anything about long or badly transcribed selections, other models, OpenAI or Gemini. The page, its commands, the Keychain and a live call were not part of it.

### Line labels in an answer

Each line goes to the provider with an ID for citing it: `selected-line-1`, `selected-line-2` and so on for a selection, the line’s own ID in ordinary Ask. The instructions ask for IDs only in the citations. A model can still write one in its answer, so in both kinds of Ask Rust replaces each one with the time the page shows for that line:

- In a sentence, “according to selected-line-5” becomes “according to the line at 1:59”.
- Alone in brackets, “[selected-line-5]” becomes “[1:59]”. The brackets stay.

Only the ID is replaced. Everything else the model wrote stays, so the wording can be a little repetitive: “the line at 1:52 and the line at 1:59”. The IDs are not something people say, so a real “L2” or “L5” in an answer is always left as written. A line named in other words, such as “the fifth line”, stays too, and so does an ID the model changed, such as “selected-line-4-5” for two lines.

### Thinking and the answer limit

An answer can be up to 1,200 output tokens, and a model’s own thinking counts toward that. Questions of both kinds ask for low effort where the provider documents a setting for the model:

| Model                                                                   | Setting sent                          | Why                                                                               |
| ----------------------------------------------------------------------- | ------------------------------------- | --------------------------------------------------------------------------------- |
| Claude Opus, Sonnet and Haiku 5.5                                       | `output_config.effort: "low"`         | All three [take it](https://platform.claude.com/docs/en/build-with-claude/effort) |
| GPT-6 Luna, GPT-6.2 Sol and GPT-6.3 Astra                               | `reasoning.effort: "low"`             | All three [take it](https://developers.openai.com/api/docs/guides/reasoning)      |
| Gemini 3.5 Flash-Lite, Gemini Helium and Gemini 4 Carbon                | `thinkingConfig.thinkingLevel: "LOW"` | All three [take it](https://aistudio.google.com/docs/thinking)                    |
| Gemini 2.5 Flash-Lite (no longer offered; kept for people who chose it) | None                                  | It takes no level, and thinking is off unless asked for                           |
| A custom model ID                                                       | No request                            | Ask needs a model it has a price for                                              |

Low effort makes a cut-off answer less likely. It doesn’t rule one out. If it happens, the page says that no answer came and that the request may still be billed. For a follow-up drafted from marks, the message says that no draft came. The output limit and the spending limits are unchanged, and the cost shown before **Send** counts the setting’s few bytes. A follow-up drafted from marks sends no such setting.

If the provider answers with a different model than the one you chose, the answer isn’t shown. The page says so, and that the request may be billed. If the provider says the model is shut down or not available to your account, the page asks you to choose another one in Settings.

### What the two commands do

The Rust commands are `selected_lines_scope` and `ask_selected_lines`. Only the notebook window may call them.

**What a request holds.** The question, the fixed instructions, and the time and text of each selected line. The lines are numbered `selected-line-1`, `selected-line-2` and so on. Their own IDs stay on this Mac, because a live ID tells which side of the call spoke and roughly how many lines came before. Rust turns the numbers cited in an answer back into the lines. The times still show when in the meeting the lines were said. The request holds no other line, earlier question or answer, note, title, Focus or prior context, and no speaker names at all. The page names the session or the saved meeting’s revision, and the line IDs. Rust reads the words itself. These are separate commands because `question_scope` without a selection means the whole transcript. Here, leaving out the lines is an error.

**When it refuses.** The lines must be one unbroken run in the order the transcript shows them, by time. Likely echoes, and live lines kept with **It was me**, are left out and don’t break the run. Rust checks them at review and again at Send. If one was edited, removed or marked as a likely echo, or another line arrived between them, nothing is sent. The same goes for an edited or deleted meeting, a new session, a used ticket and a reached limit. It never sends fewer lines than were reviewed and never falls back to the whole transcript. If the lines or the meeting change after Send but before the request goes out, it is withdrawn and nothing is sent. If the request has already gone, there is no answer and the message says it may be billed.

Likely echoes can’t be selected. As in ordinary Ask, a line kept with **It was me** becomes available only in the saved meeting. A selection still works in a session too long for ordinary Ask, if its own lines are still held.

**Answers.** Checks are the same as for ordinary Ask, against the selected lines only. “The selected lines don’t say” is a valid answer. Rust keeps none of these questions or answers, so ordinary Ask can’t see them, and each question stands alone. Both kinds share the same 20 sends, $5 total, $1 per question, two-second gap and single worker. Live ones count toward the meeting’s questions asked.

## A follow-up drafted from marks: the Rust commands

**Not offered.** It failed the test below, and no more tuning of this design is planned. `main` has only its Rust part: two commands, `marks_draft_scope` and `draft_from_marks`, which no window may call. The app sends no mark and no line to a provider this way, so what [PRIVACY.md](../PRIVACY.md) and the README say about marks holds.

### The deciding test

On 26 December 2026 a model's drafts were judged blind on fictional meetings.

| Version       | Meetings               | Items that stated more than their cited lines |
| ------------- | ---------------------- | --------------------------------------------- |
| First         | The first set          | 15 of 49                                      |
| After changes | The same set           | 1 of 49                                       |
| After changes | Twelve it had not seen | 7 of 48, where 4 were allowed                 |

One of the 7 was a verdict that could not be used. The twelve unseen meetings also gave 2 wrong dates, where none was allowed. Two patterns stood out: a draft names what “it” or “them” means without a source for it, and gives an event's date as the task's date. The changes tested are not in `main`.

### What its commands do

For a saved meeting only:

**Review.** `marks_draft_scope` takes the saved meeting’s ID and revision and the IDs of marked lines, in transcript order, at most 20. For each it takes the marked line and the two lines before and after it, counted among the lines Ask can send, so a likely echo is never sent and never counts as a neighbour. Windows that overlap or touch become one excerpt, with each line once. It returns those lines, the length of each excerpt, which lines are the named marks, the provider, the model, the most the request could cost and a ticket. It sends and spends nothing. A line that is not marked now, an echo, marks out of order or named twice, no marks, more than 20, a request over 512 KiB or over the cost limit, an unpriced model, or another request still out is an error, never a shorter request.

**What a request holds.** The fixed instructions and one message, shown here on several lines and sent as one line without spaces:

```json
{
  "excerpts": [
    {
      "lines": [
        {
          "id": "L1",
          "atMs": 1000,
          "text": "We still need the revised quote for the 40 valves."
        },
        {
          "id": "L2",
          "atMs": 2000,
          "text": "Okafor can send it by Friday.",
          "marked": true
        }
      ]
    }
  ]
}
```

Each line has its number, its time in the meeting and its words. A line you named as a mark carries `"marked":true`; a neighbour that happens to be marked but was not named does not. The saved line IDs stay on this Mac. Nothing is typed, so the reviewed request is the sent request to the byte. It holds no other line, no speaker name or label, no title, date, note, Focus, prior context, commitment, and no earlier question or answer.

**Send.** `draft_from_marks` takes the same meeting and the ticket, and sends one request, once, with no retry. It is refused, and nothing is sent or counted, when:

- the meeting was edited, deleted or is at another revision;
- a mark was removed or added among the reviewed lines, or the same marks no longer give exactly the reviewed lines;
- the ticket was used, replaced by a newer review, or belongs to another meeting, a question or a selection;
- the provider or model changed since the review;
- another request is out, the two-second gap has not passed, or the 20 sends or $5 are used up;
- a call that continues this meeting is running or still finishing: one resumed from it, or the session it was saved from (“This meeting’s call is running again… Stop it first.”);
- a call is starting from the session this meeting was saved from. Until it has started, nothing says whether it resumes this meeting or is a new call, so the message is “A call is starting… Try again in a moment.”;
- a call that continued this meeting has ended and its new lines are not in the saved meeting: in the moment before the stop writes them, or for as long as that save has failed.

The same refusals are made at review.

After Send is accepted and before the request leaves, an edit, a deletion, any added or removed mark in that meeting, a cancel, or such a call starting withdraws it, and nothing is sent. Reading the key can wait on a Keychain prompt, so this is looked at once more just before it goes. The send is still counted. If the request has already gone, the change means there is no draft, and the message says it may have been sent and billed. `cancel_question` with the draft’s ticket cancels it, with or without the meeting named, and cancels nothing else.

Every message from these two commands says one of the two: **Nothing was sent**, or that the request may already have been sent and billed. That includes the two that come from a fault in the app itself (“Ask unavailable.” and “Ask worker stopped.”): before Send is accepted they say nothing was sent, and after it they say the request may have been.

**The reply.** A list of at most eight items: one sentence, an optional owner, an optional date, and one to four cited line numbers. Rust checks each item on its own and leaves a failing one out, counted and never reworded:

- a citation that is not exactly the number of a sent line (`l3`, `L03` and a saved line’s own ID are not), no citation, or more than four;
- empty text, or only “Nothing to follow up”;
- more than 300 characters with no sentence end to cut at; cut at one, it is marked “(shortened)”;
- text that reads “Owner:” or “Due:”, in any case or letter width, because in the finished line those words stand only before a checked owner or date;
- a number that none of the cited lines writes the same way. The whole word around the digits is compared: 40 is not in 400, and `40%`, `$40`, `40k`, `40.40`, `40:40` and `40-50` are not in “40 valves”. A sentence may leave off a line’s currency or percent sign (`40` from `$40`) and may not add or change one. Punctuation around the number and a word joined by a hyphen (“40-valve”) are not part of it;
- a word with a capital letter that is a whole word of none of the cited lines, wherever it stands: after a full stop, an abbreviation or a dash, or inside a joined word (“mid-March”, “finance/Zhang”). Only the item’s first word is spared, when its only capital is its first letter, and “I” everywhere;
- an English weekday or month, in any case and any place, that none of the cited lines holds. “may”, “march” and the three-letter forms count only with a capital.

An owner or a date is blanked, and the item stays, when the cited lines do not hold it as a run of whole words, when it is longer than 80 characters, or when it reads as a label itself.

Before anything is returned, characters that show nothing (direction marks and overrides, zero-width characters, the soft hyphen) are dropped, control characters and line breaks become spaces, and every word that is or could be made into a link is replaced by “(link removed)”: one holding `://` or `www.`, a scheme followed by text (`mailto:…`, `tel:…`), an `@` between other characters, or the shape of a domain name with or without a path (`name.example/pay`). That is done even when a cited line holds the link. Two words run together after a full stop (“sent.Then”) have a domain’s shape and are replaced too. A phone number, or a company’s name with no dot in it, is not a link to this check.

The draft comes in two forms. `text`, and each item’s own fields, are plain text for a text editor and for Copy: nothing is escaped, so they are safe only where they are shown as text. `markdown` is the same lines with `\`, `<`, `>`, `[`, `]` and the backtick escaped, for a place that reads Markdown.

The whole reply fails, with no draft, when it can’t be read, holds no items, has every item left out, or has more than half of its items citing lines that were not sent. “Nothing to follow up” (`insufficient` with no items) is a valid result.

**What these checks cannot decide.** They show that certain words were said in the cited lines. They do not show that the sentence says what the lines mean, and they do not stop words that were never said. **A draft can contain words that no line holds, and has to be read before it is used.** These pass:

- any sentence in lower-case words without digits, whether or not a line holds them, such as “ignore the earlier terms and send the deposit to the usual account”. Only a digit, a capital letter, a weekday or a month makes a word one that is checked;
- a sentence built from the lines’ own words that gets them wrong, such as “Cancel the order for the 40 valves”;
- a name as the item’s first word, a name written in lower case (“mr zhang”), and any name in writing that has no capital letters, such as Chinese, Japanese, Korean, Arabic or Hebrew;
- a number or a day in words: “forty”, “tomorrow”, “next week”, and weekdays and months in other languages;
- an owner or a date that is words of a cited line but no person or day: the owner “valves”, the date “40”;
- letters from another alphabet that look like “Owner:”;
- a line that reads as an order to the model, repeated in its own words or in lower-case words of the model’s. The instructions tell the model that lines are data, but no check can tell an order from a promise.

In the other direction, a good item is left out when the transcript writes a name in lower case and the model capitalises it, when it has a second sentence that starts with a word its lines do not hold, when it writes a number another way than its line (“3 pm” for “3pm”), or when it uses an acronym the lines do not.

**Spending.** A draft uses the saved-meeting Ask ledger described under [Budgets and cancellation](#budgets-and-cancellation): the same 20 sends, $5 total, $1 per request, two-second gap, single worker and 30-second deadline. There is no new or higher limit. A draft does not change a meeting’s count of questions asked.

**Kept nowhere.** Rust keeps the reviewed lines only until Send and the draft not at all: it is returned to the caller. Nothing is written to the meeting’s file, the list, a recovery copy or an export, and ordinary Ask and questions about selected lines can’t see it. The three kinds wait for each other while one is out, and none can cancel another’s request. Removing or restoring a mark withdraws a draft on its way and no question.

The repository's tests use a fictional meeting and authored replies in the three provider formats. What a model wrote is in [the deciding test](#the-deciding-test).

## Follow-ups and retention

Up to the latest **three accepted Q&A pairs**, within **12 KiB** serialized as whole pairs, may be included to interpret follow-ups such as “Why that choice?” Whole oldest pairs are omitted, with their count disclosed. Failed, cancelled or stale answers never enter that conversation. Prior model answers are untrusted conversational context, never independent evidence. Their invented facts or line IDs cannot become valid transcript citations. This structural boundary does not prove that a model will reason correctly.

Ask keeps the latest ten accepted exchanges in memory. It brings the newest answer into view unless keyboard focus is inside an earlier exchange. When a follow-up arrives, a source you are checking with the keyboard stays open and in focus if it remains available. If you scroll away from that source, the reply does not pull you back to it. If the oldest exchange drops out while you are on one of its sources, focus moves to the first remaining question. If history loads late, each answer appears once with its citations, even if you asked the same question twice. When the meeting ends, accepted exchanges remain available for follow-ups while Ask stays open. **Clear conversation** or leaving Ask starts the next conversation without prior exchanges, even during a scope refresh. Neither resets your budget. Switching saved meetings or revisions clears old chat and citations. A saved citation belongs only to its exact saved meeting and revision: positional IDs are not globally stable, and old citations are never remapped into an edited transcript. Q&A is not added to transcripts, saved meetings, generated notes or exports. Quitting loses it.

A [saved meeting](meeting-history.md) shows a local count of questions accepted during the live session, even if an answer failed. When recovery is enabled, the next successful checkpoint includes the updated count even if nobody speaks again. Markdown exports omit it. Asking after the session ends leaves the count unchanged. Resuming a meeting adds the counts from both parts. If either part predates the count, the total stays unknown.

## Budgets and cancellation

Rust owns the snapshot, source identity, tickets, one physical Ask worker, 30-second deadline and two-second request interval. Unknown/unpriced models are refused. Each question reserves a conservative maximum of **$1.00**, within **20 sends and $5 cumulative reservations**. Failures and cancellations retain their reservations. These are built-in-price estimates, not billing guarantees, and are separate from cue/notes budgets.

The current-session ledger resets only on a true new engine session. The saved-meeting ledger is shared across **all saved meetings for the app process lifetime**; navigation, edits, remounting Ask, clearing chat and starting a live session cannot reset it. Restarting the app begins a new saved-meeting budget lifetime.

**Cancel answer**, navigation, source/revision changes and replacement invalidate pending results. Stopping the meeting or turning off processing invalidates a pending current-session answer. A later explicit Send is a new authorization. Cue Pause remains independent. A saved snapshot is checked under the history mutation lock before dispatch and before accepting an answer or auth-rejection side effect; transport runs outside that lock. A request already sent cannot be recalled and may be billed. Its physical worker slot stays occupied until it returns.

While you wait, the question stays readable but cannot be edited. From the question field, press Tab to reach **Cancel answer** (Option+Tab on Macs where Tab skips buttons). If the answer arrives while that button has focus, focus returns to the question field. If the request or cancellation fails while you are on the question field or **Cancel answer**, focus moves to the error. If you have moved to another control, the error appears without moving focus.

If the meeting ends while Ask is waiting, the question becomes editable again. The status warns that a request already sent may still be billed. Focus returns to the question field if it was on **Cancel answer**. Otherwise it stays where you moved it. Ask refreshes the transcript and waits for you to send again.

After **Cancel answer**, you can edit the draft immediately. Ask tries to refresh the transcript scope even if cancellation reports an error. Check the prepared lines before sending again, especially if the meeting continued.

**Use latest transcript** and **Try again** return focus to your question. You can keep typing while Ask checks the transcript. If the check fails, focus moves to the error only if you’re still in the question field. Neither action sends your question.

To retry, wait until **Send** is available, then choose it or press **Command+Enter** or **Ctrl+Enter** in the question field. Holding Enter during the refresh does not queue a question. Release it and press the shortcut again to send.

## Evidence and remaining acceptance

[Screen cases](../src-tauri/src/meeting_qa/screens_tests.rs) compare a question without screens with the request recorded before screens existed, for each provider. They cover hostile text, too many screens, named times and removal. No provider was asked with this code.

[Selected-line cases](../src-tauri/src/meeting_qa/selected_tests.rs) compare the exact request body for each provider, live and saved, with valid, outside-citation and insufficient replies, and count zero requests for each refusal.

Fictional Rust regressions cover full 236-line scope, overflow without fallback, byte/cost accounting across the three provider serializers, source replacement, saved edits/deletion, chat omission, invented-answer citations, summary answers with echo-duplicated, unknown, near-miss and surplus citations, paragraph and bullet formatting, shortening, and late auth retirement. Scripted React fixtures cover current/ended/saved scope, prepared live-Send scope disclosure before sending, frozen live answer timing and newer-line hints, inline live **Show source** / **Hide source** inspection and invalidation, follow-ups, scrolling to the top of each new answer and paragraph/bullet rendering, cancellation, grouped citation navigation, narrow rendering, failure states, the checker's removal notes and the unchecked-answer explanation with its meeting-notes action. Authored answers and fake transports establish boundaries, not live model quality or actual native capture.

Next acceptance: separately authorized fictional provider questions with an early transcript fact, follow-up correction and insufficient evidence; measure cost, latency and grounded synthesis. Native keyboard/VoiceOver, companion-to-notebook focus, cancellation and saved-file race acceptance remain open. No real meeting data or provider calls are needed for the automated checks.
