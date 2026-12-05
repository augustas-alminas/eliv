import { findTypeDescriptor } from './workflow-canvas-ports';
import type { InputSpec, NodeDescriptor, SideEffectLevel, WorkflowCatalogSnapshot } from './workflow-types';

/** Canonical workflow pipeline order for role categories across Studio surfaces. */
export const WORKFLOW_CATEGORY_ORDER: readonly string[] = [
  'Triggers',
  'Agents',
  'Logic',
  'Read',
  'Tools',
  'Capabilities',
  'Actions',
  'Outputs',
  'Values',
  'Primitives',
  'Structure',
];

/** Canonical integration/pack order for orthogonal Area browsing across Studio surfaces. */
export const WORKFLOW_AREA_ORDER: readonly string[] = ['Core', 'Agents', 'ELIV', 'System', 'Git', 'GitHub'];

export interface TextRun {
  readonly text: string;
  readonly code: boolean;
}

export interface NodeCategoryGroup {
  readonly category: string;
  readonly nodes: readonly NodeDescriptor[];
}

export interface NodeAreaGroup {
  readonly area: string;
  readonly nodes: readonly NodeDescriptor[];
}

export interface NodeSafetyPresentation {
  readonly label: string;
  readonly tone: 'neutral' | 'info' | 'warn';
}

export function categorySortRank(category: string): number {
  const idx = WORKFLOW_CATEGORY_ORDER.indexOf(category);
  return idx === -1 ? WORKFLOW_CATEGORY_ORDER.length : idx;
}

export function compareCategories(a: string, b: string): number {
  const rankDiff = categorySortRank(a) - categorySortRank(b);
  if (rankDiff !== 0) return rankDiff;
  return a.localeCompare(b);
}

/** Resolves a node's human-readable Area label (`Core`, `Agents`, `ELIV`, `System`, `Git`, `GitHub`). */
export function areaLabelOf(desc: Pick<NodeDescriptor, 'area_label' | 'area' | 'subcategory'>): string {
  if (desc.area_label !== undefined && desc.area_label !== '') return desc.area_label;
  if (desc.subcategory !== undefined && desc.subcategory !== null && desc.subcategory !== '') return desc.subcategory;
  if (desc.area !== undefined && desc.area !== '') {
    return desc.area.charAt(0).toUpperCase() + desc.area.slice(1);
  }
  return 'Core';
}

export function compareAreas(a: string, b: string): number {
  const ia = WORKFLOW_AREA_ORDER.indexOf(a);
  const ib = WORKFLOW_AREA_ORDER.indexOf(b);
  const ra = ia === -1 ? WORKFLOW_AREA_ORDER.length : ia;
  const rb = ib === -1 ? WORKFLOW_AREA_ORDER.length : ib;
  if (ra !== rb) return ra - rb;
  return a.localeCompare(b);
}

/** Returns browsable non-deprecated catalog nodes (excluding internal subgraph boundary markers). */
export function activeCatalogNodes(catalog: WorkflowCatalogSnapshot | null): readonly NodeDescriptor[] {
  if (catalog === null) return [];
  return catalog.nodes.filter(
    (n) => n.deprecated !== true && n.kind !== 'subgraph.input' && n.kind !== 'subgraph.output',
  );
}

/** Groups catalog nodes by orthogonal integration Area (`Core`, `Agents`, `ELIV`, `System`, `Git`, `GitHub`). */
export function groupCatalogNodesByArea(nodes: readonly NodeDescriptor[]): readonly NodeAreaGroup[] {
  const sorted = nodes.toSorted((a, b) => {
    const areaDiff = compareAreas(areaLabelOf(a), areaLabelOf(b));
    if (areaDiff !== 0) return areaDiff;
    const catDiff = compareCategories(a.category, b.category);
    if (catDiff !== 0) return catDiff;
    return a.label.localeCompare(b.label);
  });
  const groups = new Map<string, NodeDescriptor[]>();
  for (const desc of sorted) {
    const area = areaLabelOf(desc);
    const list = groups.get(area);
    if (list === undefined) groups.set(area, [desc]);
    else list.push(desc);
  }
  const out: NodeAreaGroup[] = [];
  for (const [area, list] of groups) {
    out.push({ area, nodes: list });
  }
  return out;
}

/** Sorts catalog nodes into canonical pipeline category order, then alphabetically by label. */
export function sortCatalogNodes(nodes: readonly NodeDescriptor[]): readonly NodeDescriptor[] {
  return nodes.toSorted((a, b) => {
    const catDiff = compareCategories(a.category, b.category);
    if (catDiff !== 0) return catDiff;
    return a.label.localeCompare(b.label);
  });
}

/** Groups catalog nodes by category in canonical pipeline order. */
export function groupCatalogNodes(nodes: readonly NodeDescriptor[]): readonly NodeCategoryGroup[] {
  const sorted = sortCatalogNodes(nodes);
  const groups = new Map<string, NodeDescriptor[]>();
  for (const desc of sorted) {
    const list = groups.get(desc.category);
    if (list === undefined) groups.set(desc.category, [desc]);
    else list.push(desc);
  }
  const out: NodeCategoryGroup[] = [];
  for (const [category, list] of groups) {
    out.push({ category, nodes: list });
  }
  return out;
}

/** Splits backtick-delimited inline code spans into structured runs so UIs never show raw backticks. */
export function splitInlineCode(text: string): readonly TextRun[] {
  if (!text.includes('`')) return [{ text, code: false }];
  const runs: TextRun[] = [];
  const pattern = /`([^`]+)`/gu;
  let lastIndex = 0;
  for (const match of text.matchAll(pattern)) {
    const start = match.index;
    const codeText = match[1];
    if (start > lastIndex) {
      runs.push({ text: text.slice(lastIndex, start), code: false });
    }
    if (codeText !== undefined) {
      runs.push({ text: codeText, code: true });
    }
    lastIndex = start + match[0].length;
  }
  if (lastIndex < text.length) {
    runs.push({ text: text.slice(lastIndex), code: false });
  }
  return runs.length > 0 ? runs : [{ text, code: false }];
}

/** Formats a node's side-effect / approval posture into a concise human-readable label. */
export function nodeSafetyPresentation(
  desc: Pick<NodeDescriptor, 'side_effect_level' | 'inputs'>,
): NodeSafetyPresentation {
  const requiresApprovalByDefault = desc.inputs.some((inp) => inp.id === 'require_approval' && inp.default === true);
  if (requiresApprovalByDefault) {
    return { label: 'Approval gate', tone: 'warn' };
  }
  const level: SideEffectLevel = desc.side_effect_level;
  if (level === 'mutating') return { label: 'Side effect', tone: 'warn' };
  if (level === 'read_only') return { label: 'Read-only', tone: 'info' };
  return { label: 'Pure', tone: 'neutral' };
}

/** Returns a concise human-readable type label for port documentation tables and previews. */
export function formatPortTypeLabel(typeId: string): string {
  if (typeId === 'flow') return 'run flow';
  const tail = typeId.includes('.') ? (typeId.split('.').at(-1) ?? typeId) : typeId;
  return tail.replaceAll('_', ' ');
}

/**
 * Normalizes generic execution spine labels (`In` / `Entry` -> `Run`, `Out` -> `Next`) while keeping
 * semantic branch exit names (`Pass (0)`, `Approve`, `True`, etc.) and all data port labels untouched.
 */
export function formatPortDisplayLabel(
  port: Readonly<{ readonly id: string; readonly label: string; readonly type_id: string }>,
  side: 'input' | 'output',
): string {
  if (port.type_id !== 'flow') return port.label;
  const lowerLabel = port.label.trim().toLowerCase();
  if (side === 'input' && (lowerLabel === 'in' || lowerLabel === 'entry')) {
    return 'Run';
  }
  if (side === 'output' && lowerLabel === 'out') {
    return 'Next';
  }
  return port.label;
}

/** Separates execution flow ports from typed data & capability ports for Blueprints-style dual-lane cards. */
export function partitionPortsByFlow<
  TIn extends { readonly type_id: string },
  TOut extends { readonly type_id: string },
>(
  inputs: readonly TIn[],
  outputs: readonly TOut[],
): {
  readonly flowInputs: readonly TIn[];
  readonly dataInputs: readonly TIn[];
  readonly flowOutputs: readonly TOut[];
  readonly dataOutputs: readonly TOut[];
} {
  return {
    flowInputs: inputs.filter((p) => p.type_id === 'flow'),
    dataInputs: inputs.filter((p) => p.type_id !== 'flow'),
    flowOutputs: outputs.filter((p) => p.type_id === 'flow'),
    dataOutputs: outputs.filter((p) => p.type_id !== 'flow'),
  };
}

/** Resolves the visual socket shape for a port type from the catalog snapshot. */
export function socketShapeFor(
  typeId: string,
  catalog: WorkflowCatalogSnapshot | null,
): 'circle' | 'square' | 'diamond' {
  const found = findTypeDescriptor(catalog, typeId)?.socket_shape;
  if (found === 'circle' || found === 'square' || found === 'diamond') return found;
  if (typeId === 'flow') return 'diamond';
  if (typeId === 'json' || typeId === 'files') return 'square';
  return 'circle';
}

/** Splits node inputs into wired ports, configurable parameters, and non-wirable policy controls. */
export function partitionNodeInputs(inputs: readonly InputSpec[]): {
  readonly wired: readonly InputSpec[];
  readonly params: readonly InputSpec[];
  readonly policy: readonly InputSpec[];
} {
  const wired: InputSpec[] = [];
  const params: InputSpec[] = [];
  const policy: InputSpec[] = [];
  for (const inp of inputs) {
    if (inp.mode === 'wire_only') wired.push(inp);
    else if (inp.mode === 'policy_static') policy.push(inp);
    else params.push(inp);
  }
  return { wired, params, policy };
}
