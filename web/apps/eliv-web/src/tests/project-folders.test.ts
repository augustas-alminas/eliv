import { describe, expect, it } from 'vitest';
import { folderKey, folderParent, folderSuggestions } from '$core';

describe('additional folders', () => {
  it('compares Windows paths case-insensitively and preserves case on Unix', () => {
    expect(folderKey('D:\\Docs\\')).toBe(folderKey('d:/docs'));
    expect(folderKey('\\\\Server\\Share\\')).toBe(folderKey('//server/share'));
    expect(folderKey('/Docs')).not.toBe(folderKey('/docs'));
    expect(folderParent('D:\\project')).toBe('D:\\');
    expect(folderParent('/project')).toBe('/');
    expect(folderParent('/home/dev/project')).toBe('/home/dev');
  });

  it('suggests unique paths without copying provider permissions or context', () => {
    const legacy = { root: '/refs', guide: 'AGENTS.md', skills: null };
    const args = ['--add-dir', '/refs', '--add-dir=/other', '--add-dir=/main', '--', '--add-dir=/ignored'];
    const view = {
      project: { root_path: '/main' },
      project_context: { folders: [{ root: '/used', access: 'inherit' as const, instructions: null, skills: null }] },
      codex_context: [legacy],
      launch_args: { codex: args, claude: ['--add-dir=/used', '--add-dir=/other'] },
    };
    expect(folderSuggestions(null)).toEqual([]);
    expect(folderSuggestions(view)).toEqual(['/refs', '/other']);
    expect(legacy.guide).toBe('AGENTS.md');
    expect(view.project_context.folders).toHaveLength(1);
  });
});
