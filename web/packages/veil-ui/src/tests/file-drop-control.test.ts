/* oxlint-disable prefer-readonly-parameter-types -- fakes stand in for live File System entries, inputs and events */
/* oxlint-disable typescript/no-unsafe-type-assertion -- each fake carries every member the code reads of what it fakes */
import { describe, expect, it, vi } from 'vitest';
import { DropControl, type DropRules } from '../components/file-drop/drop.svelte';
import { filesIn } from '../components/file-drop/folder';

const asEntry = (members: object): FileSystemEntry => members as FileSystemEntry;
const asInput = (members: object): HTMLInputElement => members as HTMLInputElement;
const asDrag = (members: object): DragEvent => members as DragEvent;

const file = (name: string): File => new File([], name);
const names = (files: readonly File[]): string[] => files.map((one) => one.name);

const entry = (one: File): FileSystemEntry =>
  asEntry({
    name: one.name,
    isFile: true,
    isDirectory: false,
    file: (take: (found: File) => void) => {
      take(one);
    },
  });

/** A folder whose reader hands its entries on two at a time, as a real one hands them on in batches. */
const folder = (name: string, children: readonly FileSystemEntry[]): FileSystemEntry =>
  asEntry({
    name,
    isFile: false,
    isDirectory: true,
    createReader: () => {
      let at = 0;
      return {
        readEntries: (take: (batch: FileSystemEntry[]) => void) => {
          take(children.slice(at, at + 2));
          at += 2;
        },
      };
    },
  });

/** A folder the browser cannot read. */
const locked = asEntry({
  name: 'locked',
  isFile: false,
  isDirectory: true,
  createReader: () => ({
    readEntries: (_take: unknown, fail: (problem: Error) => void) => {
      fail(new Error('NotReadableError'));
    },
  }),
});

describe('filesIn', () => {
  it('walks a folder to any depth, through every batch its reader hands on', async () => {
    const nested = folder('nested', [
      entry(file('item-2.json')),
      entry(file('item-3.json')),
      entry(file('item-4.json')),
    ]);
    const dir = folder('docs-set', [entry(file('item-1.json')), nested, entry(file('item-5.json'))]);
    expect(names(await filesIn([dir]))).toEqual([
      'item-1.json',
      'item-2.json',
      'item-3.json',
      'item-4.json',
      'item-5.json',
    ]);
  });

  it("leaves out a folder's hidden files, and keeps a hidden file dropped by itself", async () => {
    const dir = folder('docs-set', [entry(file('.DS_Store')), entry(file('item-1.json'))]);
    expect(names(await filesIn([dir, entry(file('.config.json'))]))).toEqual(['item-1.json', '.config.json']);
  });
});

interface Taken {
  readonly files: readonly string[];
  readonly error: string | undefined;
}

/** A zone over `.json` files, recording what it hands on. */
function zone(rules: Partial<DropRules> = {}): { control: DropControl; taken: Taken[] } {
  const taken: Taken[] = [];
  const control = new DropControl(
    () => ({ accept: '.json', wrongType: 'Not JSON', disabled: false, multiple: true, ...rules }),
    (files, error) => {
      taken.push({ files: names(files), error });
    },
  );
  return { control, taken };
}

/** The chooser as the control reads it: its files, and its value, which it clears to forget a choice. */
const chooser = (files: readonly File[]): HTMLInputElement => asInput({ files, value: 'C:\\fakepath' });

/** A drop as the browser hands one on: its loose files, and an entry for each item. */
function dropOf(
  loose: readonly File[],
  entries: readonly FileSystemEntry[] = [],
): { event: DragEvent; prevented: () => boolean } {
  let prevented = false;
  const event = asDrag({
    preventDefault: () => {
      prevented = true;
    },
    dataTransfer: { types: ['Files'], files: loose, items: entries.map((one) => ({ webkitGetAsEntry: () => one })) },
  });
  return { event, prevented: () => prevented };
}

describe('a multiple zone', () => {
  it('takes every accepted file in name order, names what it left out, and forgets the choice', () => {
    const { control, taken } = zone();
    control.input = chooser([file('item-10.json'), file('notes.txt'), file('item-2.json')]);
    control.onchange();
    expect(taken).toEqual([{ files: ['item-2.json', 'item-10.json'], error: 'Not JSON: notes.txt' }]);
    expect(control.input.value).toBe('');
  });

  it('counts several files left out', () => {
    const { control, taken } = zone();
    control.input = chooser([file('item-1.json'), file('notes.txt'), file('cover.png')]);
    control.onchange();
    expect(taken).toEqual([{ files: ['item-1.json'], error: 'Not JSON: 2 files' }]);
  });

  it('takes nothing while disabled', () => {
    const { control, taken } = zone({ disabled: true });
    const drop = dropOf([file('item-1.json')], [entry(file('item-1.json'))]);
    control.ondrop(drop.event);
    expect(drop.prevented()).toBe(false);
    expect(taken).toEqual([]);
  });
});

describe('a multiple zone given a folder', () => {
  it('walks it and hands on its files in name order', async () => {
    const { control, taken } = zone();
    const dir = folder('docs-set', [entry(file('item-10.json')), entry(file('.DS_Store')), entry(file('item-9.json'))]);
    const drop = dropOf([file('docs-set')], [dir]);
    control.ondrop(drop.event);
    expect(drop.prevented()).toBe(true);
    await vi.waitFor(() => {
      expect(taken).toEqual([{ files: ['item-9.json', 'item-10.json'], error: undefined }]);
    });
  });

  it('says so when it holds no files, in place of an earlier refusal', async () => {
    const { control, taken } = zone();
    control.input = chooser([file('notes.txt')]);
    control.onchange();
    control.ondrop(dropOf([file('docs-set')], [folder('docs-set', [entry(file('.DS_Store'))])]).event);
    await vi.waitFor(() => {
      expect(taken).toEqual([
        { files: [], error: 'Not JSON: notes.txt' },
        { files: [], error: 'No files in the folder' },
      ]);
    });
  });

  it('says so when it cannot be read', async () => {
    const { control, taken } = zone();
    control.ondrop(dropOf([file('locked')], [locked]).event);
    await vi.waitFor(() => {
      expect(taken).toEqual([{ files: [], error: 'Cannot read the folder. Drop its files instead.' }]);
    });
  });
});

describe('a single zone', () => {
  it('takes one accepted file and keeps the choice', () => {
    const { control, taken } = zone({ multiple: false });
    control.input = chooser([file('item-1.json')]);
    control.onchange();
    expect(taken).toEqual([{ files: ['item-1.json'], error: undefined }]);
    expect(control.input.value).not.toBe('');
  });

  it('refuses a file of another type, and more than one file', () => {
    const { control, taken } = zone({ multiple: false });
    control.ondrop(dropOf([file('notes.txt')]).event);
    control.ondrop(dropOf([file('item-1.json'), file('item-2.json')]).event);
    expect(taken).toEqual([
      { files: [], error: 'Not JSON: notes.txt' },
      { files: [], error: 'Drop one file, not 2' },
    ]);
  });
});
