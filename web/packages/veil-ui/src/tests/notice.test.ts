import { describe, expect, it } from 'vitest';
import { noticeRole } from '../components/notice/role';

describe('a notice as a screen reader hears it', () => {
  it('interrupts with a problem and waits its turn with a fact', () => {
    expect(noticeRole('fail', true)).toBe('alert');
    expect(noticeRole('warn', true)).toBe('alert');
    expect(noticeRole('info', true)).toBe('status');
    expect(noticeRole('ok', true)).toBe('status');
  });

  it('is not announced when it was already on screen as its view opened', () => {
    expect(noticeRole('fail', false)).toBeUndefined();
    expect(noticeRole('info', false)).toBeUndefined();
  });
});
