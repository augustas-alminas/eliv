import { afterEach, describe, expect, it } from 'vitest';
import { hasCachedUiToken, parseHashUiToken, resolveUiToken, setUiTokenForTests } from '$core';

describe('ui-token capability boundary', () => {
  afterEach(() => {
    setUiTokenForTests(null);
  });

  it('extracts #ui_token= from standalone launch URLs and strips it cleanly', () => {
    const parsed = parseHashUiToken('#ui_token=abc123def&tab=studio');
    expect(parsed.token).toBe('abc123def');
    expect(parsed.restHash).toBe('#tab=studio');

    const onlyToken = parseHashUiToken('#ui_token=onlytoken');
    expect(onlyToken.token).toBe('onlytoken');
    expect(onlyToken.restHash).toBe('');

    const missing = parseHashUiToken('#section=runs');
    expect(missing.token).toBeNull();
    expect(missing.restHash).toBe('#section=runs');
  });

  it('holds the token in memory only and resolves cleanly', async () => {
    expect(hasCachedUiToken()).toBe(false);
    setUiTokenForTests('mem-token-999');
    expect(hasCachedUiToken()).toBe(true);
    expect(await resolveUiToken()).toBe('mem-token-999');
  });
});
