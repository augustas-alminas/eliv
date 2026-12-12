import { describe, expect, it } from 'vitest';
import { groupTurnBlocks, type TranscriptItem } from '$core';

const MIXED_TURN: TranscriptItem = {
  id: 'turn-1',
  role: 'assistant',
  timestamp: null,
  model: 'claude-opus',
  blocks: [
    {
      kind: 'tool_call',
      id: 'c0',
      name: 'Skill',
      summary: null,
      args: { skill: 'lint' },
    },
    {
      kind: 'tool_result',
      call_id: 'c0',
      name: 'Skill',
      output: 'Launching skill: lint',
      is_error: false,
      truncated: false,
    },
    {
      kind: 'tool_call',
      id: 'c1',
      name: 'Edit',
      summary: 'router.ts',
      args: { file_path: 'src/router.ts', old_string: 'a', new_string: 'a\nb\nc\nd\ne' },
    },
    { kind: 'tool_result', call_id: 'c1', name: 'Edit', output: 'ok', is_error: false, truncated: false },
    { kind: 'thinking', text: 'Need to rebuild the bundle next.' },
    {
      kind: 'tool_call',
      id: 'c2',
      name: 'Bash',
      summary: 'npm run build',
      args: { command: 'npm run build', description: 'Built the output bundle' },
    },
    { kind: 'tool_result', call_id: 'c2', name: 'Bash', output: 'done', is_error: false, truncated: false },
    {
      kind: 'tool_call',
      id: 'c3',
      name: 'Read',
      summary: 'README.md',
      args: { file_path: 'README.md', offset: 40, limit: 25 },
    },
    { kind: 'tool_result', call_id: 'c3', name: 'Read', output: '# Readme', is_error: false, truncated: false },
    { kind: 'text', text: 'Build finished.' },
  ],
};

const INTERLEAVED_NARRATION_TURN: TranscriptItem = {
  id: 'turn-narration',
  role: 'assistant',
  timestamp: null,
  model: null,
  blocks: [
    { kind: 'thinking', text: 'First thought' },
    { kind: 'text', text: 'Checking the changelog format before appending an entry:' },
    {
      kind: 'tool_call',
      id: 'n1',
      name: 'Write',
      summary: null,
      args: { file_path: 'docs/changelog.md', content: 'a\nb' },
    },
    { kind: 'tool_result', call_id: 'n1', name: 'Write', output: 'ok', is_error: false, truncated: false },
    { kind: 'text', text: 'Verifying that references resolve cleanly:' },
    {
      kind: 'tool_call',
      id: 'n2',
      name: 'Bash',
      summary: null,
      args: { command: 'rg foo', description: 'Check links' },
    },
    { kind: 'tool_result', call_id: 'n2', name: 'Bash', output: 'matched', is_error: false, truncated: false },
    { kind: 'text', text: 'Updated the changelog: [docs/changelog.md](docs/changelog.md).' },
  ],
};

const ERROR_TURN: TranscriptItem = {
  id: 'turn-2',
  role: 'assistant',
  timestamp: null,
  model: null,
  blocks: [
    { kind: 'thinking', text: 'Just thinking' },
    { kind: 'text', text: 'Running the check now.' },
    { kind: 'tool_call', id: 'e1', name: 'Bash', summary: 'exit 1', args: { command: 'exit 1' } },
    { kind: 'tool_result', call_id: 'e1', name: 'Bash', output: 'boom', is_error: true, truncated: false },
  ],
};

const MULTI_ACTION_TURN: TranscriptItem = {
  id: 'turn-3',
  role: 'assistant',
  timestamp: null,
  model: null,
  blocks: [
    { kind: 'tool_call', id: 'm1', name: 'Skill', summary: null, args: { skill: 'deploy' } },
    {
      kind: 'tool_call',
      id: 'm2',
      name: 'Bash',
      summary: null,
      args: { command: 'gh auth status', description: 'Check login' },
    },
    { kind: 'tool_result', call_id: 'm2', name: 'Bash', output: 'not logged in', is_error: true, truncated: false },
    {
      kind: 'tool_call',
      id: 'm3',
      name: 'Bash',
      summary: null,
      args: { command: 'git status', description: 'Check status' },
    },
    {
      kind: 'tool_call',
      id: 'm4',
      name: 'ToolSearch',
      summary: null,
      args: { query: 'select:mcp__ccd_directory__request_directory' },
    },
    {
      kind: 'tool_call',
      id: 'm5',
      name: 'mcp__ccd_directory__request_directory',
      summary: null,
      args: { path: 'C:/workspace/cedar-sdk' },
    },
    {
      kind: 'tool_call',
      id: 'm6',
      name: 'Read',
      summary: null,
      args: { file_path: 'README.md', StartLine: 40, EndLine: 64 },
    },
  ],
};

describe('Codex transcript details', () => {
  it('shows Codex commands and patch targets with their details', () => {
    const [work] = groupTurnBlocks({
      ...MIXED_TURN,
      blocks: [
        { kind: 'tool_call', id: 'cmd', name: 'exec_command', summary: null, args: { cmd: 'cargo test' } },
        {
          kind: 'tool_call',
          id: 'edit',
          name: 'apply_patch',
          summary: null,
          args: { input: '*** Begin Patch\n*** Update File: src/lib.rs\n@@\n-old\n+new\n*** End Patch' },
        },
      ],
    });
    if (work?.kind !== 'work') throw new Error('expected work segment');
    expect(work.steps[0]).toMatchObject({ detailKind: 'command', commandText: 'cargo test' });
    expect(work.steps[1]).toMatchObject({
      detailKind: 'diff',
      filePath: 'src/lib.rs',
      diffLines: [
        { kind: 'remove', text: 'old' },
        { kind: 'add', text: 'new' },
      ],
    });
  });
});

describe('groupTurnBlocks tool details', () => {
  it('collapses tools and thoughts with rich skill, diff, command, and line-range details', () => {
    const segments = groupTurnBlocks(MIXED_TURN);
    expect(segments).toHaveLength(2);
    const work = segments[0];
    if (work?.kind !== 'work') throw new Error('expected work segment');

    expect(work.steps).toHaveLength(5);
    expect(work.headline).toBe('Edited router.ts, ran 1 command, read README.md, and 1 more action');
    expect(work.addedLines).toBe(4);
    expect(work.thoughtCount).toBe(1);

    const skill = work.steps[0];
    if (skill?.kind !== 'tool') throw new Error('expected skill tool');
    expect(skill.verb).toBe('Ran skill');
    expect(skill.target).toBe('/lint');
    expect(skill.detailKind).toBe('kv');
    expect(skill.inputFields).toEqual([{ label: 'Skill', value: 'lint' }]);

    const edit = work.steps[1];
    if (edit?.kind !== 'tool') throw new Error('expected edit tool');
    expect(edit.detailKind).toBe('diff');
    expect(edit.diffLines.length).toBeGreaterThan(0);

    const cmd = work.steps[3];
    if (cmd?.kind !== 'tool') throw new Error('expected command tool');
    expect(cmd.verb).toBe('');
    expect(cmd.target).toBe('Built the output bundle');
    expect(cmd.detailKind).toBe('command');
    expect(cmd.commandText).toBe('npm run build');

    const read = work.steps[4];
    if (read?.kind !== 'tool') throw new Error('expected read tool');
    expect(read.lineRange).toBe('(40–64)');
  });

  it('folds intermediate narration into one work block and keeps only the final reply outside', () => {
    const segments = groupTurnBlocks(INTERLEAVED_NARRATION_TURN);
    expect(segments).toHaveLength(2);
    const work = segments[0];
    const reply = segments[1];
    if (work?.kind !== 'work' || reply?.kind !== 'text') throw new Error('expected work then final reply');

    expect(work.thoughtCount).toBe(1);
    expect(work.toolCount).toBe(2);
    expect(work.steps.map((s) => s.kind)).toEqual(['thought', 'note', 'tool', 'note', 'tool']);
    expect(work.headline).toBe('Created changelog.md, ran 1 command');
    expect(reply.text).toContain('Updated the changelog');
  });
});

describe('groupTurnBlocks headlines and errors', () => {
  it('counts remaining actions accurately and formats tool search and directory tools', () => {
    const segments = groupTurnBlocks(MULTI_ACTION_TURN);
    expect(segments).toHaveLength(1);
    const work = segments[0];
    if (work?.kind !== 'work') throw new Error('expected work segment');
    expect(work.headline).toBe('Ran 2 commands, read README.md, ran skill, and 2 more actions');
    expect(work.errorCount).toBe(1);
    const loaded = work.steps[3];
    const folder = work.steps[4];
    if (loaded?.kind !== 'tool' || folder?.kind !== 'tool') throw new Error('expected tools');
    expect(loaded.verb).toBe('Loaded tools');
    expect(loaded.target).toBe('ccd directory: request directory');
    expect(folder.verb).toBe('Added folder');
    expect(folder.target).toBe('cedar-sdk');
  });

  it('folds pre-tool narration and tracks error counts in one work segment', () => {
    const segments = groupTurnBlocks(ERROR_TURN);
    expect(segments).toHaveLength(1);
    const work = segments[0];
    if (work?.kind !== 'work') throw new Error('expected single work segment');
    expect(work.steps.map((s) => s.kind)).toEqual(['thought', 'note', 'tool']);
    expect(work.thoughtCount).toBe(1);
    expect(work.hasError).toBe(true);
    expect(work.errorCount).toBe(1);
    expect(work.headline).toBe('Ran 1 command');
  });

  it('keeps pure text assistant turns and user turns ungrouped', () => {
    const plain: TranscriptItem = {
      id: 'turn-plain',
      role: 'assistant',
      timestamp: null,
      model: null,
      blocks: [{ kind: 'text', text: 'All done.' }],
    };
    const segments = groupTurnBlocks(plain);
    expect(segments).toEqual([{ kind: 'text', key: 'turn-plain-t-0', text: 'All done.' }]);
  });
});
