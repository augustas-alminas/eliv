import { describe, expect, it } from 'vitest';
import { shares } from '../components/bars/share';
import { middleOf, readingOf, slotOf } from '../components/columns/columns';
import { read } from '../components/delta/reading';
import { levels, matrixKey, span } from '../components/matrix/level';
import { spark, sparkSummary } from '../components/sparkline/spark';
import { figure, unitName, withUnit } from '../core/figure/figure';
import { niceScale } from '../core/scale/scale';

describe('spark', () => {
  it('spans the box: the lowest on the floor, the highest on the ceiling, the latest marked', () => {
    expect(spark([2, 6, 4])).toEqual({ points: '0,100 50,0 100,50', end: { x: 100, y: 50 } });
  });

  it('runs a flat series through the middle, and draws one value as a point alone', () => {
    expect(spark([3, 3]).points).toBe('0,50 100,50');
    expect(spark([3])).toEqual({ points: '', end: { x: 100, y: 50 } });
    expect(spark([])).toEqual({ points: '', end: undefined });
  });

  it('says the series in words', () => {
    expect(sparkSummary([38.14, 44.7, 42.3], (value) => `${figure(value)} ms`)).toBe(
      'min 38.1 ms, max 44.7 ms, last 42.3 ms',
    );
    expect(sparkSummary([], figure)).toBe('no values');
  });
});

describe('shares', () => {
  it('measures every bar from zero against the longest, or a fixed end', () => {
    expect(shares([40, 20, 10])).toEqual([1, 0.5, 0.25]);
    expect(shares([40, 20], 80)).toEqual([0.5, 0.25]);
    expect(shares([120], 80)).toEqual([1]);
    expect(shares([0, 0])).toEqual([0, 0]);
  });

  it('refuses a value a bar cannot be the length of', () => {
    expect(() => shares([4, -1])).toThrow(RangeError);
    expect(() => shares([Number.NaN])).toThrow(RangeError);
  });
});

describe('read', () => {
  it('signs a change with a true minus, and judges it by the metric', () => {
    expect(read(4.2, 'up', 1)).toEqual({ text: '+4.2', direction: 'up', verdict: 'better' });
    expect(read(-1.3, 'down', 1)).toEqual({ text: '−1.3', direction: 'down', verdict: 'better' });
    expect(read(0.2, 'down', 1)).toEqual({ text: '+0.2', direction: 'up', verdict: 'worse' });
  });

  it('calls a change that rounds to nothing flat, never +0.0', () => {
    expect(read(0.04, 'up', 1)).toEqual({ text: '0.0', direction: 'flat', verdict: 'unchanged' });
    expect(read(-0.004, 'up', 2)).toEqual({ text: '0.00', direction: 'flat', verdict: 'unchanged' });
  });

  it('gives no verdict for a metric with no better direction', () => {
    expect(read(12, 'none', 0)).toEqual({ text: '+12', direction: 'up', verdict: undefined });
  });
});

describe('levels', () => {
  it('bands the figures in five equal steps from the lowest to the highest', () => {
    expect(levels([10, 20, 30, 40, 50])).toEqual([1, 2, 3, 4, 5]);
    expect(levels([0, 19.9, 20, 100])).toEqual([1, 1, 2, 5]);
  });

  it('leaves a missing cell without a step, and spans only the present figures', () => {
    expect(levels([12, undefined, 44])).toEqual([1, undefined, 5]);
    expect(span([12, undefined, 44])).toEqual([12, 44]);
    expect(span([undefined])).toEqual([0, 0]);
  });

  it('puts equal figures in the middle step, so nothing reads as an extreme', () => {
    expect(levels([7, 7, 7])).toEqual([3, 3, 3]);
    expect(levels([7])).toEqual([3]);
  });

  it('holds figures to a fixed range, clamping what falls outside it', () => {
    expect(levels([25, 50], [0, 100])).toEqual([2, 3]);
    expect(levels([-5, 140], [0, 100])).toEqual([1, 5]);
  });

  it('refuses a figure or a range it cannot place', () => {
    expect(() => levels([1, Number.NaN])).toThrow(RangeError);
    expect(() => levels([1, 2], [10, 0])).toThrow(RangeError);
  });
});

describe('matrixKey', () => {
  it('says the span, which way is better and what the frame marks', () => {
    expect(matrixKey({ span: ['11.6 ms', '61.8 ms'], verdict: 'lower is better', note: 'the default' })).toBe(
      '11.6 ms – 61.8 ms · lower is better · marked: the default',
    );
    expect(matrixKey({ span: ['1', '2'] })).toBe('1 – 2');
  });

  it('says one figure once rather than a span from it to itself', () => {
    expect(matrixKey({ span: ['42 ms', '42 ms'] })).toBe('all 42 ms');
  });

  it('says there are no figures rather than a span no figure holds', () => {
    expect(matrixKey({ span: undefined, verdict: 'higher is better' })).toBe('No figures');
    expect(matrixKey({ span: undefined, note: 'the default' })).toBe('No figures · marked: the default');
  });
});

describe('figure', () => {
  it('groups thousands, keeps one decimal, and writes a true minus', () => {
    expect([figure(1284), figure(42.34), figure(-4.2), figure(0)]).toEqual(['1,284', '42.3', '−4.2', '0']);
  });
});

describe('columns', () => {
  it('gives each column an equal slot, the pointer at either edge reading the end column', () => {
    expect(slotOf(0, 30)).toBe(0);
    expect(slotOf(0.5, 30)).toBe(15);
    expect(slotOf(0.999, 30)).toBe(29);
    expect(slotOf(1.2, 30)).toBe(29);
    expect(slotOf(-0.1, 30)).toBe(0);
  });

  it('names a column at its middle', () => {
    expect(middleOf(0, 4)).toBe(12.5);
    expect(middleOf(3, 4)).toBe(87.5);
    expect(middleOf(0, 1)).toBe(50);
  });

  it('reads one column in words', () => {
    expect(readingOf('12 May', 14, (value) => `${String(value)} sessions`)).toBe('12 May: 14 sessions');
    expect(readingOf('11 May', undefined, String)).toBe('11 May: no value');
  });
});

describe('a scale of whole things', () => {
  it('counts in whole steps of 1, 2 or 5, never 2.5', () => {
    expect(niceScale([0, 9], true, 4, true).ticks).toEqual([0, 2, 4, 6, 8, 10]);
    expect(niceScale([0, 3], true, 4, true).ticks).toEqual([0, 1, 2, 3]);
    expect(niceScale([0, 26], true, 4, true).ticks).toEqual([0, 5, 10, 15, 20, 25, 30]);
  });
});

describe('withUnit', () => {
  it('keeps a figure and its unit together, and lets a pair choose singular or plural', () => {
    expect(withUnit(4.1, '4.1', 'MiB')).toBe('4.1\u00A0MiB');
    expect(withUnit(1, '1', ['file', 'files'])).toBe('1\u00A0file');
    expect(withUnit(16, '16', ['file', 'files'])).toBe('16\u00A0files');
    expect(withUnit(0, '0', ['file', 'files'])).toBe('0\u00A0files');
    expect(withUnit(3, '3')).toBe('3');
  });

  it('names a unit by its plural where a key heads it', () => {
    expect([unitName(['file', 'files']), unitName('ms'), unitName()]).toEqual(['files', 'ms', undefined]);
  });
});
