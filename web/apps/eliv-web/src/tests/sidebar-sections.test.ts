import { describe, expect, it } from 'vitest';
import { parseCollapsedSections, serializeCollapsedSections, setCollapsedSection, toggleCollapsedSection } from '$core';

describe('sidebar-sections', () => {
  it('defaults to only details collapsed when storage is absent or corrupt', () => {
    expect(parseCollapsedSections(null)).toEqual(['details']);
    expect(parseCollapsedSections('not json')).toEqual(['details']);
    expect(parseCollapsedSections('{}')).toEqual(['details']);
  });

  it('keeps valid section IDs and drops unknown entries', () => {
    expect(parseCollapsedSections(JSON.stringify(['changes', 'outputs', 'bogus', 42]))).toEqual(['changes', 'outputs']);
    expect(parseCollapsedSections('[]')).toEqual([]);
  });

  it('toggles, explicitly sets, and round-trips deterministically', () => {
    const initial = parseCollapsedSections(null);
    const withChanges = toggleCollapsedSection(initial, 'changes');
    expect(withChanges).toEqual(['changes', 'details']);

    const expandedChanges = setCollapsedSection(withChanges, 'changes', false);
    expect(expandedChanges).toEqual(['details']);
    expect(setCollapsedSection(expandedChanges, 'changes', false)).toBe(expandedChanges);

    const raw = serializeCollapsedSections(withChanges);
    expect(raw).toBe('["changes","details"]');
    expect(parseCollapsedSections(raw)).toEqual(['changes', 'details']);
  });
});
