import { Component, type RefObject } from 'react';

interface Props {
  panel: RefObject<HTMLDivElement | null>;
  readingEarlier: boolean;
  count: number;
  open: boolean;
  onToggle: () => void;
}

interface Position {
  panelTop: number;
  firstTurn: Element;
  turnOffset: number;
}

// The first echo adds a notice above the panel and a control inside it.
// Measure both before React changes either part of the notebook.
export class TranscriptEchoToggle extends Component<Props, object, Position> {
  getSnapshotBeforeUpdate(previous: Props) {
    const { count, readingEarlier } = this.props;
    if (previous.count || !count || !readingEarlier || !previous.readingEarlier)
      return null;
    const panel = this.props.panel.current;
    if (
      !panel ||
      panel.scrollTop <= 0 ||
      document.querySelector('dialog[open]')
    )
      return null;
    // Leave the notebook alone when the reader has scrolled away.
    const bounds = panel.getBoundingClientRect();
    if (bounds.top >= innerHeight / 2 || bounds.bottom <= innerHeight / 2)
      return null;
    const firstTurn = panel.querySelector('.transcript-segment');
    if (!firstTurn) return null;
    return {
      panelTop: bounds.top,
      firstTurn,
      turnOffset: firstTurn.getBoundingClientRect().top - bounds.top,
    };
  }

  componentDidUpdate(_previous: Props, _state: object, position?: Position) {
    const panel = this.props.panel.current;
    if (!position || !panel?.contains(position.firstTurn)) return;

    // Correct only the shift left after the browser's own scroll anchoring.
    const top = panel.getBoundingClientRect().top;
    const offset = position.firstTurn.getBoundingClientRect().top - top;
    const drift = offset - position.turnOffset;
    if (Math.abs(drift) > 1) panel.scrollTop += drift;

    const active = document.activeElement;
    if (
      active !== document.body &&
      active?.id !== 'transcript-tab' &&
      !panel.contains(active)
    )
      return;
    const page = document.scrollingElement;
    const shift = top - position.panelTop;
    // Page Up can move only the focused transcript, leaving the page at zero.
    if (page && shift > 1 && (page.scrollTop > 0 || panel.contains(active)))
      page.scrollTop += shift;
  }

  render() {
    const { count, open, onToggle } = this.props;
    if (!count) return null;
    return (
      <div className="transcript-echo-toggle-row">
        <button
          type="button"
          className="transcript-echo-toggle"
          aria-expanded={open}
          onClick={onToggle}
        >
          {`${open ? 'Hide' : 'Show'} ${count} likely echo ${count === 1 ? 'line' : 'lines'}`}
        </button>
      </div>
    );
  }
}
