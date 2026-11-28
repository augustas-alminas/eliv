import { describe, expect, it } from 'vitest';
import { chartKey, draw, niceScale, reading, spread, xOf, xTicks, yOf } from '../components/line-chart/chart';

describe('niceScale', () => {
  it('starts at zero and ends on a round tick above the highest figure', () => {
    expect(niceScale([12, 38.4, 42.3], true)).toEqual({ min: 0, max: 50, ticks: [0, 10, 20, 30, 40, 50] });
  });

  it('starts at the round tick under the lowest figure when zero is off', () => {
    expect(niceScale([312, 334, 381], false)).toEqual({ min: 300, max: 400, ticks: [300, 320, 340, 360, 380, 400] });
  });

  it('counts in steps of 1, 2, 2.5 or 5, without floating-point residue', () => {
    expect(niceScale([0.1, 0.7], true).ticks).toEqual([0, 0.2, 0.4, 0.6, 0.8]);
    expect(niceScale([0, 9], true).ticks).toEqual([0, 2.5, 5, 7.5, 10]);
  });

  it('holds negative figures, gaps and a flat series', () => {
    expect(niceScale([-4, 6], true)).toMatchObject({ min: -5, max: 7.5 });
    expect(niceScale([undefined, 20, undefined], true).max).toBe(20);
    expect(niceScale([5, 5], false)).toMatchObject({ min: 5, max: 7.5 });
    expect(niceScale([0, 0], true)).toMatchObject({ min: 0, max: 1 });
    expect(niceScale([undefined], true)).toEqual({ min: 0, max: 1, ticks: [0, 1] });
  });
});

describe('placing', () => {
  const scale = { min: 0, max: 50, ticks: [0, 50] };

  it('puts the scale top at 0 and its floor at 100, and points evenly across', () => {
    expect([yOf(50, scale), yOf(0, scale), yOf(25, scale)]).toEqual([0, 100, 50]);
    expect([xOf(0, 3), xOf(1, 3), xOf(2, 3), xOf(0, 1)]).toEqual([0, 50, 100, 50]);
  });

  it('breaks a line at a missing figure and marks a point left alone', () => {
    const drawn = draw([10, 20, undefined, 30, undefined, 40, 50], scale);
    expect(drawn.runs).toEqual(['0,80 16.67,60', '83.33,20 100,0']);
    expect(drawn.lone).toEqual([{ x: 50, y: 40 }]);
    expect(drawn.end).toEqual({ x: 100, y: 0, value: 50 });
  });

  it('finds the last figure even when the series ends in a gap', () => {
    expect(draw([10, 20, undefined], scale).end).toEqual({ x: 50, y: 60, value: 20 });
    expect(draw([undefined, undefined], scale)).toEqual({ runs: [], lone: [], end: undefined });
  });
});

describe('spread', () => {
  it('leaves names that are already apart where they are', () => {
    expect(spread([10, 100, 180], 18, 200)).toEqual([10, 100, 180]);
  });

  it('pushes close names apart in their own order, keeping the input order', () => {
    expect(spread([100, 90, 95], 18, 200)).toEqual([126, 90, 108]);
  });

  it('keeps the lowest name within the height, moving the others up', () => {
    expect(spread([195, 198], 18, 200)).toEqual([182, 200]);
    expect(spread([0, 0, 0], 18, 20)).toEqual([0, 2, 20]);
  });
});

describe('xTicks', () => {
  it('names every point when there are few, and five spread out when there are many', () => {
    expect(xTicks(3)).toEqual([0, 1, 2]);
    expect(xTicks(20)).toEqual([0, 5, 10, 14, 19]);
    expect(xTicks(0)).toEqual([]);
  });
});

describe('words', () => {
  const series = [
    { key: 'a', label: 'p50', values: [41, 42.3] },
    { key: 'b', label: 'p95', values: [17.2, undefined] },
  ];

  it('reads every series at one point', () => {
    expect(reading('v1.4', series, 1, (value) => `${value} ms`)).toBe('v1.4: p50 42.3 ms, p95 no value');
  });

  it('says the unit, a scale that does not start at zero, and the ruled point', () => {
    expect(chartKey({ unit: 'ms' })).toBe('ms');
    expect(chartKey({ unit: 'ms', floor: '300', note: 'this build' })).toBe('ms · axis from 300 · marked: this build');
    expect(chartKey({ floor: '300' })).toBe('axis from 300');
    expect(chartKey({})).toBe('');
  });
});
