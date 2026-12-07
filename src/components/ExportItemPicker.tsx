import { useId } from 'react';
import type { KeptMeeting } from '../lib/meetingHistory';
import { speakerLabel } from '../lib/speakerMerges';
import { bothSources } from '../lib/transcription';
import { clockTime, type ExportSelection, type Snapshot } from '../lib/types';
import './export-picker.css';

export interface ExportSelectableCue {
  atMs: number;
  kind: string;
  question: string;
}

export interface ExportSelectableLine {
  atMs: number;
  speaker?: string;
  text: string;
}

export interface ExportPickerState {
  includeCues: boolean;
  selectedCueIndices: number[];
  includeTranscript: boolean;
  selectedLineIndices: number[];
}

export function defaultExportPickerState(
  cueCount: number,
  lineCount: number,
): ExportPickerState {
  return {
    includeCues: true,
    selectedCueIndices: Array.from({ length: cueCount }, (_, i) => i),
    includeTranscript: true,
    selectedLineIndices: Array.from({ length: lineCount }, (_, i) => i),
  };
}

export function toExportSelection(state: ExportPickerState): ExportSelection {
  return {
    includeCues: state.includeCues,
    cueIndices: state.selectedCueIndices,
    includeTranscript: state.includeTranscript,
    transcriptIndices: state.selectedLineIndices,
  };
}

/** Builds the ended-session transcript lines in the exact chronological order
 * used by Rust's `Engine::markdown_with_selection`, preserving speaker merges. */
export function buildSessionExportLines(
  snapshot: Snapshot,
): ExportSelectableLine[] {
  const two = bothSources(snapshot.sources);
  const echoes = snapshot.sources?.echoes ?? [];
  const combined: {
    atMs: number;
    speakerId?: number;
    speaker: string;
    text: string;
    echo?: boolean;
  }[] = [
    ...snapshot.transcript
      .filter((line) => !line.partial)
      .map((line) => ({
        atMs: line.atMs,
        speakerId: line.speakerId,
        speaker: line.speaker,
        text: line.text,
      })),
    ...echoes.map((echo) => ({
      atMs: echo.atMs,
      speaker: echo.speaker,
      text: echo.text,
      echo: !echo.kept,
    })),
  ];
  combined.sort((a, b) => a.atMs - b.atMs);
  return combined.map((line) => {
    let speaker: string | undefined;
    if (two && line.echo) {
      speaker = 'You (likely an echo of Them)';
    } else if (line.speakerId !== undefined) {
      speaker = speakerLabel(
        line.speakerId,
        snapshot.speakerNames,
        snapshot.speakerMerges,
      );
    } else if (two && (line.speaker === 'You' || line.speaker === 'Them')) {
      speaker = line.speaker;
    }
    return {
      atMs: line.atMs,
      speaker,
      text: line.text,
    };
  });
}

/** Builds the kept-meeting transcript lines in the exact order used by Rust's
 * `Meeting::markdown_with_selection`, preserving speaker merges. */
export function buildKeptExportLines(
  meeting: KeptMeeting,
): ExportSelectableLine[] {
  const both = meeting.sources === 'both';
  return meeting.transcript.map((line) => {
    let speaker: string | undefined;
    if (both && line.echo) {
      speaker = 'You (likely an echo of Them)';
    } else if (both && !line.echo && line.label === 'you') {
      speaker = 'You';
    } else if (!line.echo && line.speakerId !== undefined) {
      speaker = speakerLabel(
        line.speakerId,
        meeting.speakerNames,
        meeting.speakerMerges,
      );
    } else if (both && !line.echo && line.label === 'them') {
      speaker = 'Them';
    }
    return {
      atMs: line.atMs,
      speaker,
      text: line.text,
    };
  });
}

function toggleIndex(indices: number[], index: number, checked: boolean) {
  const set = new Set(indices);
  if (checked) set.add(index);
  else set.delete(index);
  return Array.from(set).sort((a, b) => a - b);
}

/** Progressive-disclosure picker for choosing which sections and individual
 * cues or transcript lines appear in the Markdown export preview. */
export function ExportItemPicker({
  cues,
  lines,
  selection,
  disabled = false,
  embedded = false,
  onChange,
}: {
  cues: ExportSelectableCue[];
  lines: ExportSelectableLine[];
  selection: ExportPickerState;
  disabled?: boolean;
  embedded?: boolean;
  onChange: (next: ExportPickerState) => void;
}) {
  const id = useId();
  if (cues.length === 0 && lines.length === 0) return null;

  const selectedCues = new Set(selection.selectedCueIndices);
  const selectedLines = new Set(selection.selectedLineIndices);
  const allCueIndices = Array.from({ length: cues.length }, (_, i) => i);
  const allLineIndices = Array.from({ length: lines.length }, (_, i) => i);

  return (
    <div
      className={embedded ? 'export-picker is-embedded' : 'export-picker'}
      role="group"
      aria-label="Export sections"
    >
      {cues.length > 0 && (
        <div className="export-picker-section">
          <div className="export-picker-section-row">
            <label
              className="export-picker-section-toggle"
              htmlFor={`${id}-cues`}
            >
              <input
                id={`${id}-cues`}
                type="checkbox"
                checked={selection.includeCues}
                disabled={disabled}
                onChange={(event) => {
                  const checked = event.target.checked;
                  onChange({
                    ...selection,
                    includeCues: checked,
                    selectedCueIndices:
                      checked && selection.selectedCueIndices.length === 0
                        ? allCueIndices
                        : selection.selectedCueIndices,
                  });
                }}
              />
              <span>Cues shown</span>
            </label>
          </div>
          {selection.includeCues && (
            <details className="export-picker-details">
              <summary className="export-picker-summary">
                Choose cues ({selection.selectedCueIndices.length} of{' '}
                {cues.length})
              </summary>
              <div className="export-picker-panel">
                <div className="export-picker-toolbar">
                  <button
                    type="button"
                    className="export-picker-action"
                    disabled={
                      disabled ||
                      selection.selectedCueIndices.length === cues.length
                    }
                    onClick={() =>
                      onChange({
                        ...selection,
                        selectedCueIndices: allCueIndices,
                      })
                    }
                  >
                    Select all
                  </button>
                  <button
                    type="button"
                    className="export-picker-action"
                    disabled={
                      disabled || selection.selectedCueIndices.length === 0
                    }
                    onClick={() =>
                      onChange({
                        ...selection,
                        selectedCueIndices: [],
                      })
                    }
                  >
                    None
                  </button>
                </div>
                <ul className="export-picker-list" aria-label="Cues shown">
                  {cues.map((cue, index) => (
                    <li key={`${cue.atMs}-${index}`}>
                      <label className="export-picker-item">
                        <input
                          type="checkbox"
                          checked={selectedCues.has(index)}
                          disabled={disabled}
                          onChange={(event) =>
                            onChange({
                              ...selection,
                              selectedCueIndices: toggleIndex(
                                selection.selectedCueIndices,
                                index,
                                event.target.checked,
                              ),
                            })
                          }
                        />
                        <span className="export-picker-time">
                          {clockTime(cue.atMs)}
                        </span>
                        <span className="export-picker-text">
                          <strong>{cue.kind}:</strong> {cue.question}
                        </span>
                      </label>
                    </li>
                  ))}
                </ul>
              </div>
            </details>
          )}
        </div>
      )}

      {lines.length > 0 && (
        <div className="export-picker-section">
          <div className="export-picker-section-row">
            <label
              className="export-picker-section-toggle"
              htmlFor={`${id}-transcript`}
            >
              <input
                id={`${id}-transcript`}
                type="checkbox"
                checked={selection.includeTranscript}
                disabled={disabled}
                onChange={(event) => {
                  const checked = event.target.checked;
                  onChange({
                    ...selection,
                    includeTranscript: checked,
                    selectedLineIndices:
                      checked && selection.selectedLineIndices.length === 0
                        ? allLineIndices
                        : selection.selectedLineIndices,
                  });
                }}
              />
              <span>Transcript</span>
            </label>
          </div>
          {selection.includeTranscript && (
            <details className="export-picker-details">
              <summary className="export-picker-summary">
                Choose lines ({selection.selectedLineIndices.length} of{' '}
                {lines.length})
              </summary>
              <div className="export-picker-panel">
                <div className="export-picker-toolbar">
                  <button
                    type="button"
                    className="export-picker-action"
                    disabled={
                      disabled ||
                      selection.selectedLineIndices.length === lines.length
                    }
                    onClick={() =>
                      onChange({
                        ...selection,
                        selectedLineIndices: allLineIndices,
                      })
                    }
                  >
                    Select all
                  </button>
                  <button
                    type="button"
                    className="export-picker-action"
                    disabled={
                      disabled || selection.selectedLineIndices.length === 0
                    }
                    onClick={() =>
                      onChange({
                        ...selection,
                        selectedLineIndices: [],
                      })
                    }
                  >
                    None
                  </button>
                </div>
                <ul
                  className="export-picker-list"
                  aria-label="Transcript lines"
                >
                  {lines.map((line, index) => (
                    <li key={`${line.atMs}-${index}`}>
                      <label className="export-picker-item">
                        <input
                          type="checkbox"
                          checked={selectedLines.has(index)}
                          disabled={disabled}
                          onChange={(event) =>
                            onChange({
                              ...selection,
                              selectedLineIndices: toggleIndex(
                                selection.selectedLineIndices,
                                index,
                                event.target.checked,
                              ),
                            })
                          }
                        />
                        <span className="export-picker-time">
                          {clockTime(line.atMs)}
                        </span>
                        <span className="export-picker-text">
                          {line.speaker ? (
                            <>
                              <strong>{line.speaker}:</strong> {line.text}
                            </>
                          ) : (
                            line.text
                          )}
                        </span>
                      </label>
                    </li>
                  ))}
                </ul>
              </div>
            </details>
          )}
        </div>
      )}
    </div>
  );
}
