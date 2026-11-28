/** Each value's length as a share of the longest, or of `max` when the scale is fixed: every bar starts at zero, so a
 * length is the value's own size and never a difference made to look large. */
export function shares(values: readonly number[], max?: number): number[] {
  const unmeasurable = values.find((value) => !Number.isFinite(value) || value < 0);
  if (unmeasurable !== undefined) throw new RangeError(`a bar measures from zero; ${unmeasurable} has no length`);
  const top = max ?? Math.max(0, ...values);
  return values.map((value) => (top === 0 ? 0 : Math.min(1, value / top)));
}
