import { describe, expect, it } from 'vitest';
import { codexImageLinkAt } from '$core';

describe('Codex fullscreen image rows', () => {
  it('routes a local image in a collapsed group, including spaces and wide characters', () => {
    const path = 'D:\\repo\\.local\\图 one.png';
    const line = '    ▸ 3 tool calls · Viewed image ' + path + '   ';
    expect(codexImageLinkAt(line, line.indexOf('图'))).toEqual({ kind: 'file', path, line: null });
    expect(codexImageLinkAt(line, 6)).toBeNull();
    expect(codexImageLinkAt(line, line.length - 1)).toBeNull();
  });

  it('recognizes standalone tool rows and ignores web URLs, clipped labels and prose', () => {
    const line = '• Viewed image /tmp/result.jpeg';
    expect(codexImageLinkAt(line, 5)).toEqual({ kind: 'file', path: '/tmp/result.jpeg', line: null });
    for (const text of [
      '• Viewed image https://example.org/a.png',
      '• Viewed image //server/share/a.png',
      '• Viewed image C:/…/a.png',
      '• Viewed image image.png',
      '• Viewed image /tmp/app.exe',
      'I clicked Viewed image /tmp/a.png',
    ]) {
      expect(codexImageLinkAt(text, text.length - 2)).toBeNull();
    }
  });
});
