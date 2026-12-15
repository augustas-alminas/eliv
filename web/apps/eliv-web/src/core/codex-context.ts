import { groupArgTokens } from './launch-args';
import type { CodexContextSource } from './types';

export function contextSuggestions(args: readonly string[], sources: readonly CodexContextSource[]): readonly string[] {
  const choices = new Set<string>();
  for (const { flag, value, tokens } of groupArgTokens(args)) {
    if (tokens[0] === '--') break;
    if (flag === '--add-dir' && value !== null && absolute(value) && !sources.some((s) => s.root === value)) {
      choices.add(value);
    }
  }
  return [...choices];
}

function absolute(path: string): boolean {
  return /^(?:\/|[a-z]:[\\/]|\\\\)/iu.test(path);
}

export function contextError(source: CodexContextSource, others: readonly CodexContextSource[]): string | null {
  if (!absolute(source.root)) return 'Choose an absolute folder path.';
  if (others.some((s) => s.root === source.root)) return 'This folder is already listed. Edit its existing row.';
  if (source.guide === null && source.skills === null) return 'Select instructions, skills, or both.';
  for (const part of [source.guide, source.skills]) {
    if (part !== null && (!part || absolute(part) || part.includes(':') || part.split(/[\\/]/u).includes('..'))) {
      return 'Use relative paths inside the selected folder.';
    }
  }
  if (source.guide !== null && !source.guide.toLowerCase().endsWith('.md')) return 'Choose a Markdown (.md) file.';
  return null;
}
