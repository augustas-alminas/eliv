import { describe, expect, it } from 'vitest';
import { contextError, contextSuggestions } from '$core';

const source = { root: 'C:\\Shared folder', guide: 'AGENTS.md', skills: null };

describe('optional Codex context', () => {
  it('offers explicit project folders once without changing access or selecting them', () => {
    const args = ['--add-dir', source.root, '--add-dir=/docs', '--add-dir=/docs', '--', '--add-dir=/text'];
    expect(contextSuggestions([], [])).toEqual([]);
    expect(contextSuggestions(args, [])).toEqual([source.root, '/docs']);
    expect(contextSuggestions(args, [source])).toEqual(['/docs']);
  });

  it('allows either or both and rejects conflicting or escaping paths', () => {
    expect(contextError(source, [])).toBeNull();
    expect(contextError({ ...source, guide: null, skills: '.claude/skills' }, [])).toBeNull();
    expect(contextError({ ...source, skills: '.agents/skills' }, [])).toBeNull();
    expect(contextError(source, [source])).toBeTruthy();
    for (const guide of [null, '', 'notes.txt', 'C:\\other.md', '/other.md', '..\\outside.md', 'a/../x.md']) {
      expect(contextError({ ...source, guide }, [])).toBeTruthy();
    }
    expect(contextError({ ...source, root: 'relative' }, [])).toBeTruthy();
  });
});
