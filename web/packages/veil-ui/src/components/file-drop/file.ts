/** What a file shows of itself before it is read. A File is one. */
export interface FileFacts {
  readonly name: string;
  readonly size: number;
  readonly type: string;
}

/** Whether a file meets an `accept` list as a file input reads one: ".zip" by name, "application/zip" by type, or
 * "image/*" by the type's family. A drop bypasses the chooser's filter, so the drop is checked against it too. */
export function accepts(file: FileFacts, accept?: string): boolean {
  const rules = (accept ?? '')
    .split(',')
    .map((rule) => rule.trim().toLowerCase())
    .filter(Boolean);
  if (rules.length === 0) return true;
  const name = file.name.toLowerCase();
  const type = file.type.toLowerCase();
  return rules.some((rule) => {
    if (rule.startsWith('.')) return name.endsWith(rule);
    if (rule.endsWith('/*')) return type.startsWith(rule.slice(0, -1));
    return type === rule;
  });
}

/** Files in the order a person reads their names: a number by its value, so "page-2" comes before "page-10". A folder
 * is read in no order of its own, so this is the order a drop of many hands them on in. */
export function byName<T extends FileFacts>(files: readonly T[]): T[] {
  return files.toSorted((a, b) => a.name.localeCompare(b.name, undefined, { numeric: true }));
}

/** What a drop left out, said with what it is not: "Not a ZIP archive: notes.txt", or for several "Not Markdown: 3 files". */
export function refusal(refused: readonly FileFacts[], wrongType: string): string | undefined {
  const [first] = refused;
  if (first === undefined) return undefined;
  return refused.length === 1 ? `${wrongType}: ${first.name}` : `${wrongType}: ${String(refused.length)} files`;
}

const UNITS = ['B', 'KB', 'MB', 'GB', 'TB'] as const;

/** A size as read beside a file: "24.5 MB", "640 MB", "512 B". Decimal units, as a disk and a store count them; one
 * decimal under a hundred, none from a hundred up. A size that would round to a thousand is said in the next unit, so
 * 999,960 bytes read "1.0 MB", never "1000 KB". */
export function formatSize(bytes: number): string {
  let value = bytes;
  let unit = 0;
  while (value >= 999.5 && unit < UNITS.length - 1) {
    value /= 1000;
    unit += 1;
  }
  const digits = unit === 0 || value >= 99.95 ? 0 : 1;
  return `${value.toFixed(digits)} ${UNITS[unit] ?? ''}`;
}
