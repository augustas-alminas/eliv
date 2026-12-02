import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { SLOT_LINGER_MS, SLOT_REVEAL_TIMEOUT_MS, SlotPresence } from '$core';

interface Presence {
  readonly placed: boolean;
  readonly shown: boolean;
}

function snapshot(presence: Presence): Presence {
  return { placed: presence.placed, shown: presence.shown };
}

function shownThenHidden(): SlotPresence {
  const presence = new SlotPresence();
  presence.setActive(true);
  presence.markDrawn();
  presence.setActive(false);
  return presence;
}

beforeEach(() => {
  vi.useFakeTimers();
});

afterEach(() => {
  vi.useRealTimers();
});

describe('SlotPresence activation', () => {
  it('keeps an inactive slot off the stage and unpainted', () => {
    const presence = new SlotPresence();
    expect(snapshot(presence)).toEqual({ placed: false, shown: false });
    presence.markDrawn();
    expect(snapshot(presence)).toEqual({ placed: false, shown: false });
  });

  it('places an activated slot at once but paints it only after a fresh frame', () => {
    const presence = new SlotPresence();
    presence.setActive(true);
    expect(snapshot(presence)).toEqual({ placed: true, shown: false });
    presence.markDrawn();
    expect(snapshot(presence)).toEqual({ placed: true, shown: true });
  });

  it('paints an activated slot after the reveal timeout when no frame arrives', () => {
    const presence = new SlotPresence();
    presence.setActive(true);
    vi.advanceTimersByTime(SLOT_REVEAL_TIMEOUT_MS - 1);
    expect(presence.shown).toBe(false);
    vi.advanceTimersByTime(1);
    expect(presence.shown).toBe(true);
  });

  it('stops its timers on dispose', () => {
    const presence = new SlotPresence();
    presence.setActive(true);
    presence.dispose();
    vi.advanceTimersByTime(SLOT_REVEAL_TIMEOUT_MS);
    expect(presence.shown).toBe(false);
  });
});

describe('SlotPresence deactivation', () => {
  it('keeps a painted slot on the stage until the linger ends, longer than any reveal', () => {
    expect(SLOT_LINGER_MS).toBeGreaterThan(SLOT_REVEAL_TIMEOUT_MS);
    const presence = shownThenHidden();
    expect(snapshot(presence)).toEqual({ placed: true, shown: true });
    vi.advanceTimersByTime(SLOT_LINGER_MS);
    expect(snapshot(presence)).toEqual({ placed: false, shown: false });
  });

  it('takes a slot straight off the stage when it was never painted', () => {
    const presence = new SlotPresence();
    presence.setActive(true);
    presence.setActive(false);
    expect(snapshot(presence)).toEqual({ placed: false, shown: false });
    vi.advanceTimersByTime(SLOT_REVEAL_TIMEOUT_MS);
    expect(snapshot(presence)).toEqual({ placed: false, shown: false });
  });

  it('shows a slot reactivated while lingering at once, since it never stopped rendering', () => {
    const presence = shownThenHidden();
    presence.setActive(true);
    expect(snapshot(presence)).toEqual({ placed: true, shown: true });
    vi.advanceTimersByTime(SLOT_LINGER_MS);
    expect(snapshot(presence)).toEqual({ placed: true, shown: true });
  });

  it('waits for a fresh frame again once a slot has left the stage', () => {
    const presence = shownThenHidden();
    vi.advanceTimersByTime(SLOT_LINGER_MS);
    presence.setActive(true);
    expect(snapshot(presence)).toEqual({ placed: true, shown: false });
  });
});
