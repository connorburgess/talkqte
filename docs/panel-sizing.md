# Adjustable notebook panels

11 November 2026. Drag the divider beside the notebook list to change its width, or the divider between Notes/Transcript and the question to share the available space. Notebook, the meeting list and Settings now share one resizable sidebar; there is no separate fixed navigation rail. (Since 14 November 2026 the sidebar has no meeting list or search. Its divider is named **Sidebar** and its slider **Sidebar width**; resizing is unchanged.) This is column resizing; panels are not reordered or detached.

The user task is to make context readable without squeezing the current question out of view. The existing paper and evergreen appearance, optional setup and cue controls remain. The notebook column has a bounded width and scrolls when its contents are taller than the window. Notes and the question each retain a minimum width; they stack when their container cannot fit both. Smaller windows use the existing full-width notebook layout.

Focus a divider and use Left/Right to resize, Shift for larger steps, and Home/End for the limits. Escape cancels an active drag. Widths survive Settings navigation and window resizing. Since 22 December 2026 the columns are measured again as the window resizes, so the first frame at a new size already fits. Since 23 December 2026 the same holds for the notes and cues when the sidebar changes width. Both were checked in browsers, not in the desktop app. Since 24 November 2026 the desktop app keeps the sidebar width and the notes share in the settings file ([privacy](../PRIVACY.md)), written once a drag settles, and **Reset panel sizes** in **Settings → Privacy & setup** restores and saves the defaults; the browser preview still forgets them on reload. No meeting data, capture command or provider request is added. The former toolbar **Panel sizes** disclosure and redundant sidebar **Set up a live session** checklist were removed in a later UI distill pass.

The separator labels, controlled-pane references and value properties are informed by the [W3C window splitter pattern](https://www.w3.org/WAI/ARIA/apg/patterns/windowsplitter/) (checked 11 November 2026). That page notes its pattern review is incomplete. This implementation preserves non-collapsible panels and does not claim full pattern conformance or native assistive-technology acceptance.

## UI/UX checkpoint

| Before: fixed widths                                                     | After: adjusted notebook and notes widths                                                      |
| ------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------- |
| ![Fictional notebook with fixed column widths](assets/panels-before.png) | ![Fictional notebook with wider columns and a focused resize divider](assets/panels-after.png) |

These browser captures use the bundled fictional demo at 1320 × 880 with reduced motion. The [600-pixel stacked view](assets/panels-narrow.png) keeps the question above the editor. The toolbar menu, focused dividers and scrollable notebook were also visually inspected. No owner's screenshot or account content is included.

Seven scenarios pass in Chromium and WebKit (14 checks): dragging both boundaries, readable limits, keyboard values, Escape and pointer cancellation, clickable sliders/reset, session-only sizing, and responsive restoration without losing typed notes. Fifty-four surrounding notebook and Granola checks also pass across both browsers. Frontend build and formatting pass. Browser checks use fictional preview/IPC state and do not establish native webview dragging, VoiceOver, or improved listening and participation.

Acceptance: the bounded browser interaction is ready. Next native check: resize both dividers in the desktop app, navigate the controls with keyboard/VoiceOver, and confirm the question and existing capture controls remain reachable. Whether adjustable widths reduce effort during a conversation remains a user-validation question.

## Single-sidebar follow-up — 12 November 2026

The previous layout devoted two columns to one notebook destination and its meeting list. Navigation and the list now share one column, returning 224 pixels to the conversation at the default 1320-pixel viewport. Settings stays at the bottom, and widths survive switching between Settings and Notebook. On narrow windows the brand and navigation form one header above the list. Search, optional setup, notes, capture status and Stop retain their controls. This does not anticipate additional tabs or add a meeting archive.

The seven resizing scenarios and four existing quiet-notebook scenarios pass in Chromium and WebKit (22 checks). Fictional renders at 1320 and 390 pixels, including narrow Settings, were visually reviewed. Native webview and VoiceOver acceptance remain open. The older comparison images above document the earlier resizing milestone, not the current navigation. Compact prior-context management and voiced practice remain separate work.
