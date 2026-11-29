import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';
import { readBrowserStorage, scanBrowserStorageSource } from '../core/browser-storage';
import { apps } from '../core/surfaces';

/**
 * Apps persist preferences and workbench state through the Rust daemon rather than browser storage,
 * so desktop, browser, and future native clients stay in sync.
 */

const WORKSPACE = fileURLToPath(new URL('../../../../', import.meta.url));
const found = apps(WORKSPACE);

describe('the scanner', () => {
  it('flags localStorage, sessionStorage, indexedDB, and document.cookie in code', () => {
    expect(scanBrowserStorageSource('globalThis.localStorage.getItem("k")')).toEqual(['localStorage']);
    expect(scanBrowserStorageSource('sessionStorage.setItem("k", "v")')).toEqual(['sessionStorage']);
    expect(scanBrowserStorageSource('indexedDB.open("db"); document.cookie = "a=b";')).toEqual([
      'document.cookie',
      'indexedDB',
    ]);
  });

  it('ignores mentions inside comments', () => {
    expect(scanBrowserStorageSource('// Zero localStorage or sessionStorage.\n/* indexedDB */\nconst ok = 1;')).toEqual(
      [],
    );
  });
});

describe.each(found)('$name', ({ src }) => {
  const report = readBrowserStorage(src);

  it('examines app source files', () => {
    expect(report.examined).toBeGreaterThan(10);
  });

  it('contains zero browser storage usage', () => {
    const reason = 'browser storage found — persist state through the Rust daemon API instead';
    expect(report.usages, reason).toEqual([]);
  });
});
