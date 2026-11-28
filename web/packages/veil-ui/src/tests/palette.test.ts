import { describe, expect, it } from 'vitest';
import { PaletteControl, type PaletteCommand } from '../components/command-palette/palette.svelte';

const ran: string[] = [];
const command = (id: string, label: string, group?: string, words?: readonly string[]): PaletteCommand => ({
  id,
  label,
  ...(group === undefined ? {} : { group }),
  ...(words === undefined ? {} : { words }),
  act: () => {
    ran.push(id);
  },
});

const COMMANDS: readonly PaletteCommand[] = [
  command('start', 'Start session', 'Sessions', ['launch', 'open']),
  command('stop', 'Stop session', 'Sessions'),
  command('add-profile', 'Add profile', 'Profiles'),
  command('delete-profile', 'Delete profile', 'Profiles', ['remove']),
  command('lint', 'Run lint', 'Checks'),
  command('gate', 'Run the gate', 'Checks'),
  command('go-sessions', 'Go to sessions', 'Go to'),
];

const ids = ({ matches }: Pick<PaletteControl, 'matches'>): string[] => matches.map((match) => match.id);

interface Press {
  readonly key: string;
  readonly preventDefault: () => void;
  readonly taken: () => boolean;
}

/** A key press as the field hands it on, recording whether the palette took it. */
function press(key: string): Press {
  let taken = false;
  return {
    key,
    preventDefault: () => {
      taken = true;
    },
    taken: () => taken,
  };
}

const chord = (
  key: string,
  held: {
    readonly ctrlKey?: boolean;
    readonly metaKey?: boolean;
    readonly shiftKey?: boolean;
    readonly code?: string;
    readonly repeat?: boolean;
  },
): boolean =>
  PaletteControl.isShortcut({
    key,
    code: '',
    repeat: false,
    ctrlKey: false,
    metaKey: false,
    altKey: false,
    shiftKey: false,
    ...held,
  });

describe('the palette', () => {
  it('lists every command in its groups, in the order the groups first appear', () => {
    const palette = new PaletteControl(() => COMMANDS);
    expect(palette.groups.map((group) => group.label)).toEqual(['Sessions', 'Profiles', 'Checks', 'Go to']);
    expect(palette.matches).toHaveLength(COMMANDS.length);
    expect(palette.groups.flatMap((group) => group.entries.map((entry) => entry.index))).toEqual([0, 1, 2, 3, 4, 5, 6]);
  });

  it('matches every term anywhere in a command, its other words and its group, ignoring case', () => {
    const palette = new PaletteControl(() => COMMANDS);
    palette.search('PROF');
    expect(ids(palette)).toEqual(['add-profile', 'delete-profile']);
    palette.search('launch');
    expect(ids(palette)).toEqual(['start']);
    palette.search('run gate');
    expect(ids(palette)).toEqual(['gate']);
    palette.search('check');
    expect(ids(palette)).toEqual(['lint', 'gate']);
  });

  it('puts the closest match first within its group, and keeps equals in their order', () => {
    const palette = new PaletteControl(() => COMMANDS);
    palette.search('session');
    expect(ids(palette)).toEqual(['start', 'stop', 'go-sessions']);
    palette.search('se');
    expect(ids(palette).slice(0, 2)).toEqual(['start', 'stop']);
    expect(ids(palette)).toContain('go-sessions');
    palette.search('v');
    expect(ids(palette)).toEqual(['delete-profile']);
  });

  it('says what it found, and what it did not', () => {
    const palette = new PaletteControl(() => COMMANDS);
    expect(palette.summary).toBe('7 commands');
    palette.search('gate');
    expect(palette.summary).toBe('1 command');
    palette.search('  deploy ');
    expect(palette.summary).toBe('No commands match “deploy”');
    expect(palette.current).toBeUndefined();
  });
});

describe('searchOnly commands', () => {
  it('hides searchOnly commands while the query is empty and finds them once the user types', () => {
    const withHidden: readonly PaletteCommand[] = [
      ...COMMANDS,
      { ...command('hidden-proj', 'Project settings: atlas', 'Projects'), searchOnly: true },
    ];
    const palette = new PaletteControl(() => withHidden);
    expect(ids(palette)).not.toContain('hidden-proj');
    expect(palette.groups.map((group) => group.label)).not.toContain('Projects');
    palette.search('atlas');
    expect(ids(palette)).toEqual(['hidden-proj']);
  });
});

describe('moving through the list', () => {
  it('moves the active command with the arrows, wrapping at both ends', () => {
    const palette = new PaletteControl(() => COMMANDS);
    const down = press('ArrowDown');
    palette.onkeydown(down);
    expect(down.taken()).toBe(true);
    expect(palette.current?.id).toBe('stop');
    palette.onkeydown(press('ArrowUp'));
    palette.onkeydown(press('ArrowUp'));
    expect(palette.current?.id).toBe('go-sessions');
    palette.onkeydown(press('ArrowDown'));
    expect(palette.current?.id).toBe('start');
  });

  it('starts again at the top whenever the query changes', () => {
    const palette = new PaletteControl(() => COMMANDS);
    palette.move(3);
    palette.search('run');
    expect(palette.active).toBe(0);
    expect(palette.current?.id).toBe('lint');
  });

  it('leaves the keys a field needs to the field', () => {
    const palette = new PaletteControl(() => COMMANDS);
    for (const key of ['Home', 'End', 'ArrowLeft', 'a']) {
      const event = press(key);
      palette.onkeydown(event);
      expect(event.taken()).toBe(false);
    }
  });
});

describe('running and opening', () => {
  it('runs the active command on Enter, and leaves Enter alone when nothing matches', () => {
    ran.length = 0;
    const palette = new PaletteControl(() => COMMANDS);
    palette.search('profile');
    palette.move(1);
    palette.onkeydown(press('Enter'));
    expect(ran).toEqual(['delete-profile']);
    palette.search('nothing like this');
    const enter = press('Enter');
    palette.onkeydown(enter);
    expect(enter.taken()).toBe(false);
    expect(ran).toEqual(['delete-profile']);
  });

  it('opens on Ctrl K or ⌘ K and on nothing else', () => {
    expect(chord('k', { ctrlKey: true })).toBe(true);
    expect(chord('K', { metaKey: true })).toBe(true);
    expect(chord('k', {})).toBe(false);
    expect(chord('k', { ctrlKey: true, shiftKey: true })).toBe(false);
    expect(chord('j', { ctrlKey: true })).toBe(false);
    expect(chord('л', { ctrlKey: true, code: 'KeyK' })).toBe(true);
    expect(chord('k', { ctrlKey: true, repeat: true })).toBe(false);
  });
});
