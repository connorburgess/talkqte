import { notMacos, type PlatformCapabilities } from './platform';

/** Copies previewed Markdown to the clipboard, falling back to selecting the
 * preview element so the person can copy it manually if clipboard access is
 * refused or unavailable. Nothing is sent off-device. */
export async function copyMarkdownToClipboard(
  markdown: string,
  previewEl: HTMLElement | null,
  platform: PlatformCapabilities | null,
): Promise<string> {
  try {
    if (typeof navigator !== 'undefined' && navigator.clipboard?.writeText) {
      await navigator.clipboard.writeText(markdown);
      return 'Copied to clipboard.';
    }
  } catch {
    /* Fall back to selecting the preview text below. */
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
      const shortcut = notMacos(platform) ? 'Ctrl+C' : '⌘C';
      return `Could not access clipboard. The preview text is selected—press ${shortcut} to copy.`;
    } catch {
      /* Fall through to generic manual copy guidance. */
    }
  }
  return 'Could not access clipboard. Select the preview text above and copy it yourself.';
}
