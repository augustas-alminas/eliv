import { describe, expect, it } from 'vitest';
import { pageHolding, rangeLabel, span } from '../components/pagination/pages';

describe('span', () => {
  it('counts the rows of a page from 1, the last page short', () => {
    expect(span(1, 50, 312)).toEqual({ from: 1, to: 50, pages: 7 });
    expect(span(7, 50, 312)).toEqual({ from: 301, to: 312, pages: 7 });
  });

  it('holds a page past either end to the nearest page there is', () => {
    expect(span(9, 50, 312).from).toBe(301);
    expect(span(0, 50, 312).from).toBe(1);
  });

  it('is one empty page when there is nothing', () => {
    expect(span(1, 50, 0)).toEqual({ from: 0, to: 0, pages: 1 });
  });
});

describe('pageHolding', () => {
  it('keeps the first row the reader saw in view when the page size changes', () => {
    expect(pageHolding(151, 25)).toBe(7);
    expect(pageHolding(151, 100)).toBe(2);
    expect(pageHolding(1, 100)).toBe(1);
  });
});

describe('rangeLabel', () => {
  it('reads as a range of a total, thousands grouped', () => {
    expect(rangeLabel(span(1, 50, 312), 312)).toBe('1–50 of 312');
    expect(rangeLabel(span(26, 50, 1312), 1312)).toBe('1,251–1,300 of 1,312');
    expect(rangeLabel(span(1, 50, 0), 0)).toBe('0 of 0');
  });
});
