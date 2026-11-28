import { describe, expect, it } from 'vitest';
import { clock, day, exact, machine, refreshIn, relative, toDate } from '../core/time/time';

/* Every date here is built from local parts, so the readings hold in any time zone the test runs in. */

const at = (hour: number, minute: number, second = 0, date = 20): Date => new Date(2026, 9, date, hour, minute, second);
const NOW = at(14, 30);
const MINUTE = 60_000;

describe('the fixed forms', () => {
  it('writes an exact time sortably, on a 24-hour clock', () => {
    expect(exact(new Date(2026, 9, 19, 14, 2))).toBe('2026-10-19 14:02');
    expect(exact(new Date(2026, 0, 3, 7, 5))).toBe('2026-01-03 07:05');
    expect(clock(new Date(2026, 0, 3, 0, 0))).toBe('00:00');
  });

  it('writes a day with its month in words, never in an order a locale can misread', () => {
    expect(day(new Date(2026, 9, 19))).toBe('19 Oct 2026');
    expect(day(new Date(2027, 0, 1))).toBe('1 Jan 2027');
  });

  it('gives a datetime a browser and a screen reader can parse', () => {
    expect(machine(new Date(2026, 9, 19, 14, 2), 'day')).toBe('2026-10-19');
    expect(machine(new Date(2026, 9, 19, 14, 2, 9), 'instant')).toMatch(/^2026-10-19T14:02:09[+-]\d{2}:\d{2}$/u);
  });

  it('reads every form a component is handed, and fails loudly on what is not a time', () => {
    const date = new Date(2026, 9, 19, 14, 2);
    expect(toDate(date)).toBe(date);
    expect(toDate(date.getTime()).getTime()).toBe(date.getTime());
    expect(toDate(date.toISOString()).getTime()).toBe(date.getTime());
    expect(() => toDate('yesterday')).toThrow(RangeError);
  });
});

describe('relative', () => {
  it('reads recency in minutes, then hours, then by the day', () => {
    expect(relative(at(14, 29, 30), NOW)).toBe('Just now');
    expect(relative(at(14, 28), NOW)).toBe('2 min ago');
    expect(relative(at(13, 31), NOW)).toBe('59 min ago');
    expect(relative(at(13, 30), NOW)).toBe('1 h ago');
    expect(relative(at(0, 5), NOW)).toBe('14 h ago');
    expect(relative(at(22, 10, 0, 19), NOW)).toBe('Yesterday 22:10');
    expect(relative(at(9, 0, 0, 18), NOW)).toBe('18 Oct 2026');
  });

  it('counts calendar days, so just after midnight the evening before is yesterday', () => {
    expect(relative(at(23, 50, 0, 19), at(0, 20))).toBe('30 min ago');
    expect(relative(at(22, 0, 0, 19), at(0, 20))).toBe('Yesterday 22:00');
  });

  it('reads the future the same way, and a clock a few seconds ahead as now', () => {
    expect(relative(at(14, 30, 40), NOW)).toBe('Just now');
    expect(relative(at(14, 34, 30), NOW)).toBe('In 5 min');
    expect(relative(at(17, 0), NOW)).toBe('In 2 h');
    expect(relative(at(7, 0, 0, 21), NOW)).toBe('Tomorrow 07:00');
    expect(relative(at(7, 0, 0, 23), NOW)).toBe('23 Oct 2026');
  });
});

describe('refreshIn', () => {
  it('reads again at the next whole minute of the distance', () => {
    expect(refreshIn(at(14, 28, 20), NOW)).toBe(20_000);
    expect(refreshIn(at(14, 30), NOW)).toBe(MINUTE);
    expect(refreshIn(at(14, 34, 30), NOW)).toBe(30_000);
  });

  it('reads again at midnight when that comes first, so yesterday turns into a day on time', () => {
    expect(refreshIn(at(22, 10, 30, 19), at(23, 59, 50))).toBe(10_000);
  });

  it('never reads again a label that is already a day', () => {
    expect(refreshIn(at(9, 0, 0, 18), NOW)).toBeNull();
    expect(refreshIn(at(9, 0, 0, 23), NOW)).toBeNull();
  });

  it('after the wait, the label has moved on', () => {
    const date = at(14, 28, 20);
    const wait = refreshIn(date, NOW) ?? 0;
    expect(relative(date, new Date(NOW.getTime() + wait - 1))).toBe('1 min ago');
    expect(relative(date, new Date(NOW.getTime() + wait))).toBe('2 min ago');
  });
});
