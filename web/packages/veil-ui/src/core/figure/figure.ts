const figures = new Intl.NumberFormat('en', { maximumFractionDigits: 1 });

/** A figure as the charts say it unless told otherwise: "1,284", "42.3", "−4.2", thousands grouped, one decimal at
 * most, and a true minus as Delta writes it rather than a hyphen. */
export function figure(value: number): string {
  return figures.format(value).replace('-', '−');
}

/** A unit said after a figure: one word ("ms"), or a singular and a plural ("file", "files") the figure chooses. */
export type Unit = string | readonly [one: string, many: string];

/** A figure with its unit, kept together on one line: "4.1 MiB", "1 file", "16 files". */
export function withUnit(value: number, formatted: string, unit?: Unit): string {
  if (unit === undefined) return formatted;
  const word = typeof unit === 'string' ? unit : value === 1 ? unit[0] : unit[1];
  return `${formatted} ${word}`;
}

/** A unit as a key names it, which is its plural. */
export function unitName(unit?: Unit): string | undefined {
  return unit === undefined || typeof unit === 'string' ? unit : unit[1];
}
