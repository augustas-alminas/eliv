import { describe, expect, it } from 'vitest';
import {
  appendArgsLine,
  appendFolderToken,
  envEntriesOf,
  flattenArgGroups,
  formatArgsLine,
  groupArgTokens,
  initialLaunchHarness,
  isReservedEnvKey,
  launchShimConflict,
  moveArgGroup,
  parseArgsLine,
  parseEnvPaste,
  removeArgGroup,
  removeEnvEntry,
  replaceArgGroup,
  shimUnsafeChar,
  upsertEnvEntry,
  validateEnvEntry,
  withLaunchArgs,
  type ProfilePublic,
} from '$core';

function makeProfile(
  name: string,
  harness: ProfilePublic['harness'],
  overrides: Partial<ProfilePublic> = {},
): ProfilePublic {
  return {
    name,
    harness,
    label: name,
    binary: harness,
    available: true,
    hook_mode: 'ephemeral_cli',
    supports_import: harness !== 'shell',
    supports_delegation: harness === 'pi',
    allow_delegation: harness === 'pi',
    model: null,
    effort: null,
    ...overrides,
  };
}

describe('parseArgsLine and formatArgsLine', () => {
  it('splits whitespace while preserving quoted paths with spaces', () => {
    const parsed = parseArgsLine('--add-dir "C:/My Docs/notes" --verbose \'a b\'');
    expect(parsed).toEqual(['--add-dir', 'C:/My Docs/notes', '--verbose', 'a b']);
    expect(formatArgsLine(parsed)).toBe('--add-dir "C:/My Docs/notes" --verbose "a b"');
  });

  it('appends picked folder paths cleanly after flags or equals signs', () => {
    expect(appendFolderToken('', 'D:/docs')).toBe('D:/docs');
    expect(appendFolderToken('--add-dir', 'D:/My Docs')).toBe('--add-dir "D:/My Docs"');
    expect(appendFolderToken('--add-dir=', 'D:/My Docs')).toBe('--add-dir="D:/My Docs"');
    expect(appendArgsLine(['--verbose'], '--add-dir D:/docs')).toEqual(['--verbose', '--add-dir', 'D:/docs']);
  });
});

describe('groupArgTokens and group edits', () => {
  it('pairs --flag value arguments while round-tripping flags, equals forms, and positionals', () => {
    const raw = ['--add-dir', 'D:/docs/notes', '--verbose', '--model=sonnet', 'extra'];
    const groups = groupArgTokens(raw);
    expect(groups).toEqual([
      { index: 0, flag: '--add-dir', value: 'D:/docs/notes', joined: false, tokens: ['--add-dir', 'D:/docs/notes'] },
      { index: 1, flag: '--verbose', value: null, joined: false, tokens: ['--verbose'] },
      { index: 2, flag: '--model', value: 'sonnet', joined: true, tokens: ['--model=sonnet'] },
      { index: 3, flag: null, value: 'extra', joined: false, tokens: ['extra'] },
    ]);
    expect(flattenArgGroups(groups)).toEqual(raw);
  });

  it('moves, replaces, and removes whole flag groups without splitting pairs', () => {
    const groups = groupArgTokens(['--add-dir', 'D:/one', '--system-prompt', 'D:/two', '--verbose']);
    expect(moveArgGroup(groups, 1, -1)).toEqual(['--system-prompt', 'D:/two', '--add-dir', 'D:/one', '--verbose']);
    expect(moveArgGroup(groups, 0, -1)).toEqual(['--add-dir', 'D:/one', '--system-prompt', 'D:/two', '--verbose']);
    expect(replaceArgGroup(groups, 0, '--add-dir "D:/new dir"')).toEqual([
      '--add-dir',
      'D:/new dir',
      '--system-prompt',
      'D:/two',
      '--verbose',
    ]);
    expect(removeArgGroup(groups, 1)).toEqual(['--add-dir', 'D:/one', '--verbose']);
  });
});

describe('project harness helpers and batch-shim detection', () => {
  it('drops empty lists in withLaunchArgs and picks a helpful initial tab', () => {
    const updated = withLaunchArgs({ claude: ['--verbose'] }, 'pi', ['--append-system-prompt', 'D:/prompt.md']);
    expect(updated).toEqual({ claude: ['--verbose'], pi: ['--append-system-prompt', 'D:/prompt.md'] });
    expect(withLaunchArgs(updated, 'claude', [])).toEqual({ pi: ['--append-system-prompt', 'D:/prompt.md'] });

    const profiles = [makeProfile('pi', 'pi'), makeProfile('claude', 'claude')];
    expect(initialLaunchHarness([makeProfile('codex', 'codex')], {}, null)).toBe('codex');
    expect(withLaunchArgs({}, 'codex', ['--profile', 'work'])).toEqual({ codex: ['--profile', 'work'] });
    expect(initialLaunchHarness(profiles, {}, 'pi')).toBe('pi');
    expect(initialLaunchHarness(profiles, { agy: ['--flag'] }, null)).toBe('agy');
    expect(initialLaunchHarness([makeProfile('pi', 'pi')], {}, null)).toBe('pi');
  });

  it('flags cmd.exe metacharacters only when a profile uses a batch shim', () => {
    expect(shimUnsafeChar('D:/docs/notes')).toBeNull();
    expect(shimUnsafeChar('a&b')).toBe('&');
    expect(shimUnsafeChar('a%PATH%')).toBe('%');

    const profiles = [
      makeProfile('claude', 'claude', { is_batch_shim: false }),
      makeProfile('pi-shim', 'pi', { label: 'Pi', is_batch_shim: true }),
    ];
    expect(launchShimConflict(profiles, 'claude', ['a&b'])).toBeNull();
    expect(launchShimConflict(profiles, 'pi', ['--add-dir', 'D:/docs'])).toBeNull();
    expect(launchShimConflict(profiles, 'pi', ['--note', 'a&b'])).toEqual({ profile: 'Pi', char: '&' });
  });
});

describe('environment variable helpers', () => {
  it('sorts entries, filters excluded keys, parses pasted KEY=value lines, and validates duplicates', () => {
    const entries = envEntriesOf({ Z_VAR: '2', CLAUDE_CONFIG_DIR: '~/.claude', A_VAR: '1' }, 'CLAUDE_CONFIG_DIR');
    expect(entries).toEqual([
      { key: 'A_VAR', value: '1' },
      { key: 'Z_VAR', value: '2' },
    ]);

    expect(parseEnvPaste('CLAUDE_CODE_ADDITIONAL_DIRECTORIES_CLAUDE_MD=1')).toEqual({
      key: 'CLAUDE_CODE_ADDITIONAL_DIRECTORIES_CLAUDE_MD',
      value: '1',
    });
    expect(parseEnvPaste('NO_EQUALS')).toBeNull();

    expect(isReservedEnvKey('eliv_session_id')).toBe(true);
    expect(validateEnvEntry(entries, 'ELIV_FOO')).toMatch(/ELIV_\*/u);
    expect(validateEnvEntry(entries, 'ELIV_FOO', { forbidReserved: false })).toBeNull();
    expect(validateEnvEntry(entries, 'a_var')).toMatch(/already set/u);
    expect(validateEnvEntry(entries, 'A_VAR', { editingKey: 'A_VAR' })).toBeNull();
    expect(validateEnvEntry(entries, 'CLAUDE_CONFIG_DIR', { excludeKey: 'CLAUDE_CONFIG_DIR' })).toMatch(
      /Config directory/u,
    );

    const added = upsertEnvEntry({ A_VAR: '1' }, 'B_VAR', 'two');
    expect(added).toEqual({ A_VAR: '1', B_VAR: 'two' });
    expect(upsertEnvEntry(added, 'C_VAR', '2', 'B_VAR')).toEqual({ A_VAR: '1', C_VAR: '2' });
    expect(removeEnvEntry(added, 'A_VAR')).toEqual({ B_VAR: 'two' });
  });
});
