/** One run of a line's text, and whether it is part of a match. */
export interface Run {
  readonly text: string;
  readonly match: boolean;
}

/** A line cut at every case-insensitive occurrence of a query, in order, so a viewer can mark what was found. */
export function splitMatches(text: string, query: string): readonly Run[] {
  const needle = query.trim().toLowerCase();
  if (needle === '') return [{ text, match: false }];
  const haystack = text.toLowerCase();
  const runs: Run[] = [];
  let from = 0;
  for (let at = haystack.indexOf(needle); at !== -1; at = haystack.indexOf(needle, at + needle.length)) {
    if (at > from) runs.push({ text: text.slice(from, at), match: false });
    runs.push({ text: text.slice(at, at + needle.length), match: true });
    from = at + needle.length;
  }
  if (from < text.length) runs.push({ text: text.slice(from), match: false });
  return runs;
}
