import { writeStored } from './layout';

export type SidebarSectionId = 'actions' | 'outputs' | 'prs' | 'changes' | 'details';

const STORAGE_KEY = 'eliv.sidebarCollapsed';
const DEFAULT_COLLAPSED: readonly SidebarSectionId[] = ['details'];
const VALID_SECTIONS: ReadonlySet<string> = new Set<SidebarSectionId>([
  'actions',
  'outputs',
  'prs',
  'changes',
  'details',
]);

export function parseCollapsedSections(raw: string | null): readonly SidebarSectionId[] {
  if (raw === null) return [...DEFAULT_COLLAPSED];
  try {
    const parsed: unknown = JSON.parse(raw);
    if (!Array.isArray(parsed)) return [...DEFAULT_COLLAPSED];
    const seen = new Set<SidebarSectionId>();
    for (const item of parsed) {
      if (typeof item === 'string' && VALID_SECTIONS.has(item)) {
        /* oxlint-disable-next-line typescript/no-unsafe-type-assertion -- guarded by VALID_SECTIONS */
        seen.add(item as SidebarSectionId);
      }
    }
    return [...seen].toSorted();
  } catch {
    return [...DEFAULT_COLLAPSED];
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

export function readCollapsedSections(): readonly SidebarSectionId[] {
  try {
    return parseCollapsedSections(globalThis.localStorage.getItem(STORAGE_KEY));
  } catch {
    return [...DEFAULT_COLLAPSED];
  }
}

export function writeCollapsedSections(collapsed: readonly SidebarSectionId[]): void {
  writeStored(STORAGE_KEY, serializeCollapsedSections(collapsed));
}
