/* oxlint-disable prefer-readonly-parameter-types -- a Date has no readonly form; every one here is read, never set */

/** A moment as a component may be handed one: a Date, an ISO string, or milliseconds since the epoch. */
export type Moment = Date | string | number;

const MINUTE = 60_000;
const HOUR = 60 * MINUTE;
const DAY = 24 * HOUR;
const MONTHS = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec'] as const;

const two = (value: number): string => String(value).padStart(2, '0');

/** The moment as a Date. A value that is not a time fails here, loudly, rather than printing "Invalid Date". */
export function toDate(value: Moment): Date {
  const date = value instanceof Date ? value : new Date(value);
  if (Number.isNaN(date.getTime())) throw new RangeError(`not a time: ${String(value)}`);
  return date;
}

/** "14:02", in local time on a 24-hour clock. */
export function clock(date: Date): string {
  return `${two(date.getHours())}:${two(date.getMinutes())}`;
}

/** "2026-10-19 14:02": exact, sortable, the same width in every row. */
export function exact(date: Date): string {
  return `${date.getFullYear()}-${two(date.getMonth() + 1)}-${two(date.getDate())} ${clock(date)}`;
}

/** "19 Oct 2026": a day, unambiguous in every locale. */
export function day(date: Date): string {
  return `${date.getDate()} ${MONTHS[date.getMonth()] ?? ''} ${date.getFullYear()}`;
}

/** A local calendar day as a count that steps by exactly one day, whatever the clock did that day. */
function dayStamp(at: Date): number {
  return Date.UTC(at.getFullYear(), at.getMonth(), at.getDate());
}

/** How many calendar days lie between the two in local time: 1 for yesterday, -1 for tomorrow. Counted on dates, not
 * hours, so a day with a clock change still counts once. */
function daysBetween(date: Date, now: Date): number {
  return Math.round((dayStamp(now) - dayStamp(date)) / DAY);
}

/** Recency as read in a list: "Just now", "2 min ago", "3 h ago", "Yesterday 22:10", then the day; and the same ahead,
 * "In 5 min", "In 2 h", "Tomorrow 07:00". Within a minute either way is "Just now", so a clock a few seconds apart
 * never prints a time a moment in the future. */
export function relative(date: Date, now: Date): string {
  const elapsed = now.getTime() - date.getTime();
  const days = daysBetween(date, now);
  if (Math.abs(elapsed) < MINUTE) return 'Just now';
  if (elapsed > 0) {
    if (elapsed < HOUR) return `${Math.floor(elapsed / MINUTE)} min ago`;
    if (days === 0) return `${Math.floor(elapsed / HOUR)} h ago`;
    if (days === 1) return `Yesterday ${clock(date)}`;
    return day(date);
  }
  const ahead = -elapsed;
  if (ahead < HOUR) return `In ${Math.ceil(ahead / MINUTE)} min`;
  if (days === 0) return `In ${Math.floor(ahead / HOUR)} h`;
  if (days === -1) return `Tomorrow ${clock(date)}`;
  return day(date);
}

/** Milliseconds until the relative label could next read differently: the next whole minute of the distance, or the
 * next local midnight, whichever is sooner. Null once the label is a day that will never change. */
export function refreshIn(date: Date, now: Date): number | null {
  const elapsed = now.getTime() - date.getTime();
  const days = daysBetween(date, now);
  if ((elapsed > 0 && days >= 2) || (elapsed < 0 && days <= -2)) return null;
  const minute = elapsed >= 0 ? MINUTE - (elapsed % MINUTE) : -elapsed % MINUTE || MINUTE;
  const midnight = new Date(now.getFullYear(), now.getMonth(), now.getDate() + 1).getTime() - now.getTime();
  return Math.min(minute, midnight);
}

/** The value of a `<time datetime>`: a day as "2026-10-19", an instant with its offset as "2026-10-19T14:02:00+02:00". */
export function machine(date: Date, precision: 'day' | 'instant'): string {
  const ymd = `${date.getFullYear()}-${two(date.getMonth() + 1)}-${two(date.getDate())}`;
  if (precision === 'day') return ymd;
  const offset = -date.getTimezoneOffset();
  const sign = offset < 0 ? '-' : '+';
  const zone = `${sign}${two(Math.floor(Math.abs(offset) / 60))}:${two(Math.abs(offset) % 60)}`;
  return `${ymd}T${clock(date)}:${two(date.getSeconds())}${zone}`;
}
