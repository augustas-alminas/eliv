/** A number moved by steps, held inside its bounds and rounded to the step's own precision, so 0.1 + 0.2 reads 0.3. */
export function stepped(value: number, by: number, min: number, max: number): number {
  const places = (String(by).split('.')[1] ?? '').length;
  const next = Number((value + by).toFixed(places));
  return Math.min(max, Math.max(min, next));
}
