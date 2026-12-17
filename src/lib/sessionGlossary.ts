const separator = String.raw`[^\p{L}\p{M}\p{N}]`;

export function glossaryMatch(text: string, term: string): boolean {
  const needle = term.trim().normalize('NFC');
  if (!needle) return false;

  const line = text.normalize('NFC');
  if (needle.length > line.length) return false;

  // Unicode simple case folding treats Σ, σ and ς alike without expanding ß to SS.
  const literal = needle.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
  const pattern = `(?:^|${separator})${literal}(?:$|${separator})`;
  return new RegExp(pattern, 'iu').test(line);
}
