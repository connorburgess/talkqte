import { Fragment } from 'react';
import type {
  FoundInMeeting,
  SearchHit,
  SearchPlace,
} from '../lib/meetingHistory';
import { splitWordMatches } from '../lib/transcriptSearch';
import { clockTime } from '../lib/types';

const PLACES: Record<SearchPlace, string> = {
  transcript: 'Transcript',
  notes: 'Your notes',
  meetingNotes: 'Meeting notes',
  cue: 'Cue',
  title: 'Title',
  folder: 'Folder',
  speaker: 'Speaker name',
};

/** Identifies a result's button, so Back can return focus to it. */
export const searchHitKey = (meetingId: string, place: SearchPlace) =>
  `${meetingId}:${place}`;

/** Where a search found its words in one meeting: a button per place that
 * opens the meeting at that line. */
export function MeetingSearchHits({
  title,
  found,
  words,
  disabled,
  onOpen,
  buttonRef,
}: {
  title: string;
  found: FoundInMeeting;
  words: readonly string[];
  disabled: boolean;
  onOpen: (hit: SearchHit) => void;
  buttonRef: (place: SearchPlace, node: HTMLButtonElement | null) => void;
}) {
  return (
    <div className="history-hits">
      {!found.whole && (
        <p className="history-hits-partial">
          {words.length === 2
            ? 'No single line has both words.'
            : `No single line has all ${words.length} words.`}{' '}
          {found.hits.length === 1
            ? 'Closest line:'
            : 'Closest line in each place:'}
        </p>
      )}
      <ul aria-label={`Found in ${title}`}>
        {found.hits.map((hit) => (
          <li key={hit.place}>
            <button
              ref={(node) => buttonRef(hit.place, node)}
              type="button"
              className="history-hit"
              disabled={disabled}
              onClick={() => onOpen(hit)}
            >
              <span className="history-hit-place">
                <span>{PLACES[hit.place]}</span>
                {hit.atMs !== undefined && <time>{clockTime(hit.atMs)}</time>}
                {hit.speaker && <span>{hit.speaker}</span>}
                {hit.echo && <span className="history-tag">Likely echo</span>}
                {!found.whole && (
                  <span>
                    {hit.words} of {words.length} words
                  </span>
                )}
                {found.whole && !!hit.more && (
                  <span>
                    +{hit.more} more {hit.more === 1 ? 'line' : 'lines'}
                  </span>
                )}
              </span>
              <span className="history-hit-text">
                {splitWordMatches(hit.excerpt, words).map((part, index) =>
                  part.match ? (
                    <mark key={index} className="transcript-search-match">
                      {part.text}
                    </mark>
                  ) : (
                    <Fragment key={index}>{part.text}</Fragment>
                  ),
                )}
              </span>
            </button>
          </li>
        ))}
      </ul>
    </div>
  );
}
