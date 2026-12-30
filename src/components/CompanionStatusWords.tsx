import { useCallback, useLayoutEffect, useRef, useState } from 'react';

/** The bar's glyphs in words, laid over the bar and inside it: the window
 * keeps its height and a waiting cue is not covered. Words that do not fit
 * are scrolled, and while more of them is below, the lower edge fades, so a
 * sentence that is cut there is not taken for the end. Any press on the
 * words puts the bar back. */
export function CompanionStatusWords({
  words,
  onPress,
}: {
  words: string[];
  onPress: () => void;
}) {
  const scroll = useRef<HTMLDivElement>(null);
  const [moreBelow, setMoreBelow] = useState(false);
  const text = words.join('\n');

  const measure = useCallback(() => {
    const area = scroll.current;
    setMoreBelow(
      !!area && area.scrollHeight - area.clientHeight - area.scrollTop > 2,
    );
  }, []);

  useLayoutEffect(() => {
    measure();
    const area = scroll.current;
    if (!area || typeof ResizeObserver === 'undefined') return;
    const observer = new ResizeObserver(measure);
    observer.observe(area);
    return () => observer.disconnect();
  }, [measure, text]);

  return (
    <div
      id="companion-status-words"
      className={`companion-status-words${moreBelow ? ' has-more-below' : ''}`}
      data-drags
      onClick={onPress}
    >
      <div
        ref={scroll}
        className="companion-status-words-scroll"
        onScroll={measure}
      >
        <div>
          {words.map((line) => (
            <p key={line}>{line}</p>
          ))}
        </div>
      </div>
    </div>
  );
}
