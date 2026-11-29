export type SidebarSectionId = 'actions' | 'outputs' | 'prs' | 'changes' | 'details';

export const DEFAULT_COLLAPSED_SECTIONS: readonly SidebarSectionId[] = ['details'];
const VALID_SECTIONS: ReadonlySet<string> = new Set<SidebarSectionId>([
  'actions',
  'outputs',
  'prs',
  'changes',
  'details',
]);

export function normalizeCollapsedSections(items: readonly string[]): readonly SidebarSectionId[] {
  const seen = new Set<SidebarSectionId>();
  for (const item of items) {
    if (VALID_SECTIONS.has(item)) {
      /* oxlint-disable-next-line typescript/no-unsafe-type-assertion -- guarded by VALID_SECTIONS */
      seen.add(item as SidebarSectionId);
    }
  }
  return [...seen].toSorted();
}

export function parseCollapsedSections(raw: string | null): readonly SidebarSectionId[] {
  if (raw === null) return [...DEFAULT_COLLAPSED_SECTIONS];
  try {
    const parsed: unknown = JSON.parse(raw);
    if (!Array.isArray(parsed)) return [...DEFAULT_COLLAPSED_SECTIONS];
    return normalizeCollapsedSections(parsed.filter((item): item is string => typeof item === 'string'));
  } catch {
    return [...DEFAULT_COLLAPSED_SECTIONS];
  }
}

export function serializeCollapsedSections(collapsed: readonly SidebarSectionId[]): string {
  return JSON.stringify([...new Set(collapsed)].toSorted());
}

export function toggleCollapsedSection(
  collapsed: readonly SidebarSectionId[],
  id: SidebarSectionId,
): readonly SidebarSectionId[] {
  if (collapsed.includes(id)) return collapsed.filter((item) => item !== id);
  return [...collapsed, id].toSorted();
}

export function setCollapsedSection(
  collapsed: readonly SidebarSectionId[],
  id: SidebarSectionId,
  isCollapsed: boolean,
): readonly SidebarSectionId[] {
  const present = collapsed.includes(id);
  if (present === isCollapsed) return collapsed;
  return isCollapsed ? [...collapsed, id].toSorted() : collapsed.filter((item) => item !== id);
}
