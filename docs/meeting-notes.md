# Meeting notes with your own key

After a live session ends, **Generate notes** requests a cited summary, decisions, action items and open questions using the configured **Cue & notes provider** (Anthropic, OpenAI or Gemini). The provider bills your account. Generating notes is separate from live cue processing and never happens automatically.

## Generate, check and keep

Choose **Include my notes** only if you want the notebook's written notes included; it is off by default. Generate notes obtains a Rust plan and sends only if the prepared request still matches it. The current initial action does not open a separate confirmation dialog. **Stop waiting** cancels waiting; anything already sent may still be billed. A new live session cancels the old request and drops its result.

Checked notes appear under **Check, edit, then keep or discard**. Inspect **Where each item came from**, edit the text and choose **Keep with this meeting** or **Discard**. Only kept model notes join the reviewed Markdown export. **Kept** means that the notes are part of this session in the notebook, not that they are saved: if the meeting is already in Meetings, choose **Update saved meeting**. A completed or discarded draft cannot be requested again. A new session clears this memory-only notes state; saving a meeting and export have their separate existing controls.

## Copy selected actions

Before keeping or discarding a draft with cited actions, expand **Prepare a follow-up**. Check each action against its quoted lines and select the ones to share. **Preview follow-up** lists them in draft order without the quotes. Missing owners and dates stay out. Edits in the notes above do not change the original actions, so make any corrections in **Follow-up to copy** too.

Choose a linked timestamp to inspect its transcript line and **Back to follow-up** to return. A link requires the original segment ID and matching words. If the line disappears or changes, the original quote stays without a link. Your selection and preview survive switching views during this draft. Keeping or discarding prompts first if your edits have no confirmed copy.

**Copy follow-up** writes the preview to the system clipboard. If that fails or takes more than two seconds, copy the selected text manually. A delayed write can still finish after you edit. Other apps or clipboard history may retain it. Check the destination before pasting. Preparing the follow-up makes no additional provider request and sends no message.

**Discard preview and reselect** drops your edits and unlocks the checkboxes. Keeping or discarding the notes or starting a new session clears the selection and preview. Deleting the associated saved meeting also clears its generated notes and follow-up, whether it was saved before or after generation started. Late results cannot restore them. An already sent request may still be billed. This leaves the original ended session transcript in the notebook. Other meetings are independent. Neither the selection nor the preview is saved with the meeting or exported. Clearing the preview leaves the clipboard alone.

## Checks keep what passes and say what was left out

A reply must be readable JSON in the schema's exact shape: the four sections, the exact item fields, every action's `owner` and `due` present (even as null) and no extra field. A reply that is not is unusable and fails as a whole. Within a readable reply each item is checked on its own, in reply order, and the notes keep every item that passes:

| Check | Limit | What happens |
| --- | --- | --- |
| Items per section | 5 summary points; 20 decisions, action items and open questions | Items past the limit are left out (the first ones are kept). |
| Empty text | Text after collapsing whitespace | Left out. |
| Placeholder | An item that only says "None stated.", "No action items" or similar | Left out; an empty section shows "None stated." itself. |
| Citations | 1 to 8 line IDs, each a line that was sent | Left out when it cites none, more than eight (counted before duplicates are removed) or any line that was not sent. |
| Length | 400 characters | Cut at the last sentence end (`.`, `!`, `?` or `…` before a space) that fits and marked “(shortened)”, keeping its citations. Left out when no sentence end fits. |
| Action owner and due date | Words of the value in a cited line; 80 characters | Left out, never repaired: an owner or date the lines do not mention is not turned into "not stated". |

Nothing is reworded or added: the only change ever made to an item is cutting it at a sentence end. No item is shown unless every line it cites was sent. When items are left out or shortened, the draft says so in plain words above the notes, for example “Left out 2 items that failed a check: 1 cited a line that is not in the transcript, 1 only said there was nothing to note. Shortened 1 item at a sentence end to fit 400 characters, marked “shortened”; the cited lines have the rest.” Shortened items are also marked in **Where each item came from**.

The whole reply fails only when it is unusable: not readable, no usable item remains although items were given, or more than half of the items cite lines that were not sent (citations made up throughout). A reply with every list empty is valid and gives empty notes. The failure message says in plain words what went wrong, for example “None of the notes that came back passed the checks (the items cited lines that are not in the transcript), so none are shown. No notes were written. Nothing will be sent automatically.”

Why real meetings tripped the old all-or-nothing check (reasoned from fictional transcripts of similar size and shape, not from any real meeting): spoken commitments become long action items with several clauses; speech recognition splits one point over many short or repeated segments, which pushes a claim past eight citations; models sometimes write “None stated.” as an item instead of an empty list; and an action may name a numbered speaker such as “Speaker 2” as its owner. Any one of these used to discard the whole paid reply. The fictional [157-segment fixture](../scripts/fixtures/meeting-notes-long.json) has each of them: before this change it failed as a whole, now it gives eleven checked items, one of them shortened, and a note that seven were left out.

The prompt and the schema state the limits: rule 11 asks for one plain sentence under 300 characters and says an item over 400 is cut at its last sentence end that fits or left out, rule 9 asks for an empty list rather than a placeholder item, and every item's `text` in the schema carries the description “One plain sentence, under 300 characters.” The 400-character check is kept: it leaves a 100-character margin over what the prompt asks for, which is about 60 to 70 English words, enough for one sentence. Cutting at a sentence end, rather than raising the limit, keeps notes glanceable while no longer throwing away a reply for one long item.

## When nothing usable comes back, one retry can be reviewed

**Review one retry** is available only after a validation failure, with at most two sent attempts for the meeting. Review sends nothing. The inline **Review the final retry** shows the transcript and optional written-note counts, destination, model, excluded sources, prior reserved estimate and the retry's likely and worst-case estimates. **Cancel review** sends nothing and restores focus. **Send final retry** explicitly sends the reviewed scope again; another charge is possible. The same validator applies, and another sent failure is final.

Rust conservatively reserves the full estimated worst case for each sent request, even when reported usage is smaller, zero or missing. The sum must fit the existing **$1.00 estimated limit for this meeting's notes**. This is an estimate, not a billing guarantee. A lower-cost notes model in Settings may fit the remaining estimate; changing provider/model requires a fresh review. Unknown pricing on either the previous or proposed request blocks retry. The original custom-model request remains supported with unavailable dollar estimates; it cannot be retried because the combined estimate cannot be bounded.

Nothing retries automatically. Network, key rejection, timeout, cancellation after sending, refusal, output-limit and malformed-stream failures do not unlock recovery. A key/offline/cancel failure known to occur before sending consumes no attempt and restores the previous state. Changing included notes invalidates review; Rust also checks provider, model, speaker names, source text and schema in the request digest. A changed retry returns to explicit review without automatically replanning or sending. Session, cancellation and request-generation guards also defer authentication observations until acceptance under the notebook lock, then drop stale worker results and prevent an old cancellation from releasing a newer attempt.

The transcript remains available to review and export even when generation fails. Retry does not start capture, alter history retention or automatically approve any other processing.

## What is sent and checked

The request contains only the fixed system prompt/schema, nonblank transcript segments numbered `L1`, `L2`, … with times and applicable remote speaker labels or assigned names, and optionally nonblank editor notes numbered `N…`. Grouped transcript display does not change the raw segment citation IDs. Imported prior context, cues, focus, session title, audio and device names are excluded. Source text is untrusted data, never instructions.

The Rust checks (above) require the exact reply shape, then check each item: at most five summary items and twenty per other section, nonblank item text up to 400 characters (or cut at a sentence end), and **one to eight supplied citation IDs per item**, each addressing a sent line. Owners and due dates must match whole words in the cited lines (including a named speaker where applicable); omitted owners/dates use null. These word checks establish presence, not correct responsibility or semantic entailment. Human review remains necessary. Model links/HTML/Markdown are neutralized before editing/export.

The prompt asks for narrow claims supported by at most eight lines, including when hundreds of short speech segments are supplied. It asks the model to split distinct claims within section limits or omit claims that cannot be grounded within bounds, never to remove necessary citations to fit.

The canonical schema declares section and citation `maxItems` for providers that support them. Anthropic receives a compatibility projection without unsupported `maxItems`, retaining descriptions and the prompt limits; local validation is identical for every provider. Official schema references: [Anthropic supported constraints](https://platform.claude.com/docs/en/build-with-claude/structured-outputs), [OpenAI structured outputs](https://developers.openai.com/api/docs/guides/structured-outputs), [Gemini structured output](https://ai.google.dev/gemini-api/docs/structured-output). Custom model compatibility, including fine-tuned model schema subsets, requires separate verification.

## Limits and provider transport

Existing bounds remain: 10,000 transcript segments, 240,000 transcript bytes, 512 KiB request body, 16,000 output tokens, 180-second overall deadline, 1 MiB streamed response, 64 KiB event line and 96 KiB reply text. Overlong input is refused, never silently truncated. Each retry has the same limits. Input estimates now count the entire serialized provider request, including escaped source text, instructions, schema and the outer provider envelope. A source below the raw transcript limit can therefore still exceed the request or $1 estimate limit and be refused before key access; shorten the source rather than expecting a tail-only request. Likely cost assumes about four serialized input bytes per token plus 1,500 structured-output tokens and 3,000 output tokens; worst case uses one token per input byte plus 1,500 and the entire output allowance at the app's configured price table. Neither is measured billing.

Keys are read only for an explicit request and sent only in provider headers. Fixed HTTPS endpoints, certificate validation and no redirects are retained. OpenAI uses Responses with `store: false`; Gemini uses streaming REST; Anthropic uses Messages streaming. No fallback provider/model or tools are added. Fixed safe errors expose no raw provider reply or key. After success, the UI labels reported cost as the **latest request** estimate; prior reserved estimates are separate from reported usage.

## Evidence and remaining acceptance

The shared prompt/schema/fictional cases live in [`scripts/fixtures/meeting-notes.json`](../scripts/fixtures/meeting-notes.json); Rust implementation and offline transport/lifecycle tests live in `src-tauri/src/meeting_notes.rs` and `meeting_notes_tests.rs`. Fictional 236-fragment regressions exercise eight valid citations, zero/nine/duplicate/range/unknown IDs, one reviewed retry, cumulative reservations, unknown pricing, unsent rollback, stale confirmations, late callbacks and replacement sessions. Existing grounding, ownership, date, export and transport tests remain applicable.

Chromium/WebKit stand-ins exercise the actual React component's explicit review, cancellation, excluded/included notes, changed-plan refusal, final failed retry, narrow layout and accessibility. These are scripted browser/transport evidence, not observed model quality or native capture proof.

Next acceptance: a separately authorized fictional provider run on each supported provider must check request acceptance, citation quality, validation frequency, latency and actual usage against estimates. Native keyboard/VoiceOver, stop/cancellation and replacement-session behavior also need platform acceptance. No real interview data or paid call is required for the offline regressions, and no roadmap human/native gate is completed by them.

Saved meetings have a separate [reviewed regeneration workflow](saved-notes-regeneration.md). It shares the current notebook allowance when Keep created that saved ID; reopening, renaming or revising it does not reset sent attempts or reservations during this app run. It never sends the previous summary as evidence.

## In brief

**Cited notes after the call.** Request cited meeting notes, then edit, keep, or discard them. A validation failure can be reviewed for one final retry within a combined $1 worst-case estimate; nothing retries automatically. Limits and estimates include the full serialized provider request, so escaped source text or a large request can be refused before sending even below the raw transcript limit. In **Meetings**, edit saved meeting notes locally or explicitly revert to their original kept text; the transcript stays unchanged and saving clears that saved meeting’s Ask conversation. Renaming or archiving keeps an unsaved draft; review the latest saved revision explicitly before saving it. **Review regeneration** can send the whole available saved transcript, optionally with your written notes, after an explicit frozen-revision/provider/estimate review. Check and edit its draft, then explicitly **Replace saved notes**; generation failures leave the existing summary unchanged. If a replacement write reports a failure, copy your draft before reopening to check the saved revision. Current and saved requests share at most two sent attempts and a $1 worst-case estimate in this app run; reopening does not reset the allowance. Known truncation and oversized/unpriced sources are refused. [Regeneration boundaries](saved-notes-regeneration.md). Review the exact Markdown before exporting. [Meeting notes](meeting-notes.md).
