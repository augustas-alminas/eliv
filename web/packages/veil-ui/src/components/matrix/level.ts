/** A matrix's fill steps, faint to strong. */
export type Step = 1 | 2 | 3 | 4 | 5;

const STEPS: readonly Step[] = [1, 2, 3, 4, 5];

/** The lowest and highest of the present values, or the fixed range when several matrices must compare. */
export function span(values: readonly (number | undefined)[], range?: readonly [number, number]): [number, number] {
  if (range !== undefined) return [range[0], range[1]];
  const present = values.filter((value) => value !== undefined);
  return present.length === 0 ? [0, 0] : [Math.min(...present), Math.max(...present)];
}

/** Each value's fill step by where it falls in the span, in five equal bands; a missing value has none. Equal values
 * all take the middle step, so a matrix with nothing to compare shows no extremes. */
export function levels(
  values: readonly (number | undefined)[],
  range?: readonly [number, number],
): (Step | undefined)[] {
  const unreadable = values.find((value) => value !== undefined && !Number.isFinite(value));
  if (unreadable !== undefined) throw new RangeError(`a matrix cell needs a finite value; ${unreadable} has none`);
  const [low, high] = span(values, range);
  if (high < low) throw new RangeError(`a matrix's range runs low to high; ${low} to ${high} does not`);
  const step = (value: number): Step => {
    if (high === low) return 3;
    const share = Math.min(1, Math.max(0, (value - low) / (high - low)));
    return STEPS[Math.min(STEPS.length - 1, Math.floor(share * STEPS.length))] ?? 5;
  };
  return values.map((value) => (value === undefined ? value : step(value)));
}

/** The key in words: the span the fill runs across, which way is better, and what the frame marks; or that there is
 * nothing to fill by, rather than a span from zero to zero that no figure holds. */
export function matrixKey(parts: {
  readonly span: readonly [string, string] | undefined;
  readonly verdict?: string | undefined;
  readonly note?: string | undefined;
}): string {
  if (parts.span === undefined) return parts.note === undefined ? 'No figures' : `No figures · marked: ${parts.note}`;
  const [low, high] = parts.span;
  return [
    low === high ? `all ${low}` : `${low} – ${high}`,
    parts.verdict,
    parts.note === undefined ? undefined : `marked: ${parts.note}`,
  ]
    .filter((part) => part !== undefined)
    .join(' · ');
}
