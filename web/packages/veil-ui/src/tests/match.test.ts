import { describe, expect, it } from 'vitest';
import { splitMatches } from '../core/log/match';

describe('splitMatches', () => {
  it('returns the whole line when nothing is searched', () => {
    expect(splitMatches('step 3 of 9', '  ')).toEqual([{ text: 'step 3 of 9', match: false }]);
  });

  it('marks every occurrence, keeping the line case as written', () => {
    expect(splitMatches('Check step 3, then check step 4', 'CHECK')).toEqual([
      { text: 'Check', match: true },
      { text: ' step 3, then ', match: false },
      { text: 'check', match: true },
      { text: ' step 4', match: false },
    ]);
  });

  it('marks a match at either end without empty runs', () => {
    expect(splitMatches('error', 'error')).toEqual([{ text: 'error', match: true }]);
  });
});
