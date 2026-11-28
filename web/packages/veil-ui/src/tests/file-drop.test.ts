import { describe, expect, it } from 'vitest';
import { accepts, byName, formatSize, refusal, type FileFacts } from '../components/file-drop/file';

const file = (name: string, type = ''): FileFacts => ({ name, size: 0, type });

describe('byName', () => {
  it('orders names as they are read, a number by its value', () => {
    const names = byName([file('page-10.md'), file('page-2.md'), file('Page-1.md'), file('index.md')]).map(
      (one) => one.name,
    );
    expect(names).toEqual(['index.md', 'Page-1.md', 'page-2.md', 'page-10.md']);
  });
});

describe('refusal', () => {
  it('says nothing when nothing was left out', () => {
    expect(refusal([], 'Not Markdown')).toBeUndefined();
  });

  it('names one file, and counts several', () => {
    expect(refusal([file('notes.txt')], 'Not Markdown')).toBe('Not Markdown: notes.txt');
    expect(refusal([file('notes.txt'), file('cover.png')], 'Not Markdown')).toBe('Not Markdown: 2 files');
  });
});

describe('accepts', () => {
  it('takes anything when nothing is asked', () => {
    expect(accepts(file('notes.txt'))).toBe(true);
    expect(accepts(file('notes.txt'), ' ')).toBe(true);
  });

  it('reads an extension by the end of the name, whatever its case', () => {
    expect(accepts(file('archive-1.4.0.zip'), '.zip')).toBe(true);
    expect(accepts(file('ARCHIVE.ZIP'), '.zip')).toBe(true);
    expect(accepts(file('archive.zip.txt'), '.zip')).toBe(false);
    expect(accepts(file('zip'), '.zip')).toBe(false);
  });

  it('reads a type exactly, a family by its prefix, and any rule of a list', () => {
    const zip = 'application/zip';
    expect(accepts(file('package', zip), zip)).toBe(true);
    expect(accepts(file('shot.png', 'image/png'), 'image/*')).toBe(true);
    expect(accepts(file('shot.png', 'image/png'), 'video/*')).toBe(false);
    expect(accepts(file('package.tar'), '.zip, .tar')).toBe(true);
  });
});

describe('formatSize', () => {
  it('says a size in decimal units, one decimal under a hundred', () => {
    expect(formatSize(512)).toBe('512 B');
    expect(formatSize(24_510_000)).toBe('24.5 MB');
    expect(formatSize(640_000_000)).toBe('640 MB');
    expect(formatSize(1_250_000_000)).toBe('1.3 GB');
    expect(formatSize(3_100)).toBe('3.1 KB');
  });

  it('moves to the next unit rather than print a thousand of one', () => {
    expect(formatSize(999_400)).toBe('999 KB');
    expect(formatSize(999_960)).toBe('1.0 MB');
    expect(formatSize(99_960_000)).toBe('100 MB');
  });
});
