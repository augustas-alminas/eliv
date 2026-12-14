import { describe, expect, it } from 'vitest';
import { ApiClient, replyImage } from '$core';

describe('local image paths', () => {
  it('preserves local paths and decodes Markdown escapes once', () => {
    for (const path of ['C:/shots/a%20b.png', 'file:///C:/shots/a%20b.png', 'C:\\shots\\a b.png']) {
      expect(replyImage(path, ' Shot ')).toEqual({ path: 'C:/shots/a b.png', label: 'Shot' });
    }
    expect(replyImage('../shots/%23draft.JPEG?refresh=1#link', '')).toEqual({
      path: '../shots/#draft.JPEG',
      label: '#draft.JPEG',
    });
    expect(replyImage('file:///tmp/100%25.webp', '')?.path).toBe('/tmp/100%.webp');
    expect(replyImage('diagram.svg', 'Chart')?.path).toBe('diagram.svg');
  });

  it('does not request remote, device, non-image or active content as local images', () => {
    for (const href of [
      'https://example.org/a.png',
      'file://server/a.png',
      '//server/a.png',
      '\\\\server\\a.png',
      'data:image/png;base64,AAAA',
      'javascript:test.svg',
      'C:drive.png',
      'C:/file:stream.png',
      '/a.html',
      '/a.png%00.png',
      '%2F%2Fhost/a.png',
      '%20%2F%2Fhost/a.png',
      'file:////host/a.png',
      '\\\\?\\C:\\file.png',
    ])
      expect(replyImage(href, '')).toBeNull();
  });
});

describe('transcript images', () => {
  it('keeps the session and path separate in the scoped preview URL', () => {
    const api = new ApiClient('http://localhost:4000');
    const url = new URL(api.previewRawUrl('shots/file &raw=false.png', 'session/2'));
    expect(url.pathname).toBe('/api/preview/file');
    expect(url.searchParams.get('session_id')).toBe('session/2');
    expect(url.searchParams.get('path')).toBe('shots/file &raw=false.png');
    expect(url.searchParams.get('raw')).toBe('true');
  });
});
