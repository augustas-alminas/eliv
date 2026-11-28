/* oxlint-disable prefer-readonly-parameter-types -- the viewer follows a live scrolling element */
import type { LogLine } from '../log/line';

export type LevelFilter = 'all' | 'warn' | 'error';

const RANK = { debug: 0, info: 1, warn: 2, error: 3 } as const;

/** A log viewer's state: what is searched, which levels show, whether lines wrap, and whether the view follows the
 * newest line. Following stops as soon as the reader scrolls away from the end, as a terminal's does. */
export class LogViewerControl {
  query = $state('');
  level = $state<LevelFilter>('all');
  wrap = $state(true);
  follow = $state(true);
  element = $state<HTMLElement>();

  shown(lines: readonly LogLine[]): readonly LogLine[] {
    const floor = this.level === 'all' ? 0 : RANK[this.level];
    const needle = this.query.trim().toLowerCase();
    return lines.filter(
      (line) =>
        RANK[line.level] >= floor && (needle === '' || `${line.source} ${line.message}`.toLowerCase().includes(needle)),
    );
  }

  setLevel(value: string): void {
    if (value === 'all' || value === 'warn' || value === 'error') this.level = value;
  }

  /** Brings the newest line into view, when following. */
  keepUp(): void {
    if (this.follow && this.element !== undefined) this.element.scrollTop = this.element.scrollHeight;
  }

  onscroll = (): void => {
    const element = this.element;
    if (element === undefined) return;
    const atEnd = element.scrollHeight - element.scrollTop - element.clientHeight < 1;
    if (!atEnd) this.follow = false;
  };
}
