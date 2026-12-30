/** Said where the clipboard is refused and the text has been selected for
 * the person instead. It names no key: a phone has none, and a selection
 * there offers its own Copy. */
export const copyBlocked = (what: string) =>
  `Copying is blocked here. ${what} is selected, so you can copy it yourself.`;

/** Copies previewed Markdown, or a text field's text, to the clipboard,
 * falling back to selecting that element so the person can copy it manually if clipboard access is
 * refused or unavailable. Nothing is sent off-device. */
export async function copyMarkdownToClipboard(
  markdown: string,
  previewEl: HTMLElement | null,
): Promise<string> {
  try {
    if (typeof navigator !== 'undefined' && navigator.clipboard?.writeText) {
      await navigator.clipboard.writeText(markdown);
      return 'Copied to clipboard.';
    }
  } catch {
    /* Fall back to selecting the preview text below. */
  }
  if (previewEl instanceof HTMLTextAreaElement) {
    previewEl.focus();
    previewEl.select();
    return copyBlocked('The text');
  }
  if (
    previewEl &&
    typeof window !== 'undefined' &&
    typeof document !== 'undefined' &&
    typeof window.getSelection === 'function'
  ) {
    try {
      previewEl.focus();
      const range = document.createRange();
      range.selectNodeContents(previewEl);
      const selection = window.getSelection();
      selection?.removeAllRanges();
      selection?.addRange(range);
      return copyBlocked('The preview text');
    } catch {
      /* Fall through to generic manual copy guidance. */
    }
  }
  return 'Copying is blocked here. Select the preview text above and copy it yourself.';
}
