/** The fix that always works when macOS keeps an old Calendars switch for an
 * earlier copy of TalkQTE: reset TalkQTE's Calendar entry, then allow again. */
export function CalendarAccessHelp() {
  return (
    <details className="settings-more calendar-access-help">
      <summary>Still not working?</summary>
      <p>
        Quit TalkQTE, run this command in Terminal, then open TalkQTE and choose
        Allow Calendar access. macOS asks again; choose Allow.
      </p>
      <code>tccutil reset Calendar com.talkqte.desktop</code>
    </details>
  );
}
