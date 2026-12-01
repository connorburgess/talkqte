import { useEffect, useRef } from 'react';

/** Calls `recheck` when the person comes back to TalkQTE (the window regains
 * focus or the page becomes visible again), while `active`. Used to re-read a
 * macOS permission after the person changes it in System Settings, so they
 * need not press Check again. At most once per `minGapMs`. */
export function useRecheckOnReturn(
  active: boolean,
  recheck: () => void,
  minGapMs = 1500,
) {
  const latest = useRef(recheck);
  latest.current = recheck;
  useEffect(() => {
    if (!active) return;
    let last = 0;
    const onReturn = () => {
      if (document.visibilityState !== 'visible') return;
      const now = Date.now();
      if (now - last < minGapMs) return;
      last = now;
      latest.current();
    };
    window.addEventListener('focus', onReturn);
    document.addEventListener('visibilitychange', onReturn);
    return () => {
      window.removeEventListener('focus', onReturn);
      document.removeEventListener('visibilitychange', onReturn);
    };
  }, [active, minGapMs]);
}
