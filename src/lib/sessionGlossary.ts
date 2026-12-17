export function glossaryMatch(text: string, term: string): boolean {
  const needle = term.trim().normalize('NFC').toLowerCase();
  if (!needle) return false;

  const line = text.normalize('NFC').toLowerCase();
  let start = line.indexOf(needle);
  while (start !== -1) {
    const end = start + needle.length;
    // A neighboring Unicode character can span two UTF-16 code units.
    const before = line.slice(Math.max(0, start - 2), start);
    const after = line.slice(end, end + 2);
    if (
      !/[\p{L}\p{M}\p{N}]$/u.test(before) &&
      !/^[\p{L}\p{M}\p{N}]/u.test(after)
    ) {
      return true;
    }
    start = line.indexOf(needle, start + 1);
  }
  return false;
}
