import { describe, expect, it } from 'vitest';
import { findTerminalLinks, parseOsc8Link } from '$core';

describe('findTerminalLinks', () => {
  it('matches full extensions instead of shorter prefixes like js inside json', () => {
    const links = findTerminalLinks('- package.json and tsconfig.json and app.tsx and logs.jsonl');
    expect(links.map((l) => l.target)).toEqual([
      { kind: 'file', path: 'package.json', line: null },
      { kind: 'file', path: 'tsconfig.json', line: null },
      { kind: 'file', path: 'app.tsx', line: null },
      { kind: 'file', path: 'logs.jsonl', line: null },
    ]);
  });

  it('matches README.md, Windows absolute paths, and backslash relative paths with line numbers', () => {
    const links = findTerminalLinks(
      'See README.md, docs\\architecture.md:42, .\\src\\main.rs:10:4, and C:\\workspace\\sample-app\\package.json:5',
    );
    expect(links.map((l) => l.target)).toEqual([
      { kind: 'file', path: 'README.md', line: null },
      { kind: 'file', path: 'docs\\architecture.md', line: 42 },
      { kind: 'file', path: '.\\src\\main.rs', line: 10 },
      { kind: 'file', path: 'C:\\workspace\\sample-app\\package.json', line: 5 },
    ]);
  });

  it('matches URLs and strips trailing sentence punctuation', () => {
    const links = findTerminalLinks('Visit https://example.com/docs/intro.md, or open src/core/api.ts:18.');
    expect(links.map((l) => l.target)).toEqual([
      { kind: 'url', href: 'https://example.com/docs/intro.md' },
      { kind: 'file', path: 'src/core/api.ts', line: 18 },
    ]);
  });

  it('matches tilde home-relative paths with leading ~ intact', () => {
    const links = findTerminalLinks(
      'Open ~/.gemini/antigravity-cli/brain/abc/.user_uploaded/shot.png and ~\\AppData\\Roaming\\eliv\\config.toml:14',
    );
    expect(links.map((l) => l.target)).toEqual([
      { kind: 'file', path: '~/.gemini/antigravity-cli/brain/abc/.user_uploaded/shot.png', line: null },
      { kind: 'file', path: '~\\AppData\\Roaming\\eliv\\config.toml', line: 14 },
    ]);
  });
});

describe('parseOsc8Link', () => {
  it('handles 3-slash, 2-slash Windows, and bare relative OSC 8 URIs', () => {
    expect(parseOsc8Link('file:///C:/workspace/sample-app/package.json#L12')).toEqual({
      kind: 'file',
      path: 'C:/workspace/sample-app/package.json',
      line: 12,
    });
    expect(parseOsc8Link('file://C:/workspace/sample-app/README.md:8')).toEqual({
      kind: 'file',
      path: 'C:/workspace/sample-app/README.md',
      line: 8,
    });
    expect(parseOsc8Link('docs/architecture.md:30')).toEqual({
      kind: 'file',
      path: 'docs/architecture.md',
      line: 30,
    });
  });
});
