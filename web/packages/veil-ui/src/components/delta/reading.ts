/** A change, as it is shown and as it is judged. */
export interface Reading {
  /** The signed figure: "+4.2", "−1.3" with a true minus, "0.0" with no sign. */
  readonly text: string;
  readonly direction: 'up' | 'down' | 'flat';
  /** Whether the change is good for this metric; absent for one that has no better direction (a size, a count). */
  readonly verdict: 'better' | 'worse' | 'unchanged' | undefined;
}

/** Reads a change at the precision it is shown: a change that rounds to zero is flat, never "+0.0". */
export function read(value: number, better: 'up' | 'down' | 'none', digits: number): Reading {
  const shown = Number(Math.abs(value).toFixed(digits));
  const direction = shown === 0 ? 'flat' : value > 0 ? 'up' : 'down';
  const sign = { up: '+', down: '−', flat: '' }[direction];
  let verdict: Reading['verdict'];
  if (better !== 'none') verdict = direction === 'flat' ? 'unchanged' : direction === better ? 'better' : 'worse';
  return { text: `${sign}${shown.toFixed(digits)}`, direction, verdict };
}
