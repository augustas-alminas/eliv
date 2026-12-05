/* oxlint-disable prefer-readonly-parameter-types -- builds veil-ui MenuEntry lists for canvas context menus */
import type { GraphDocument, GraphPoint } from 'veil-graph';
import type { MenuEntry } from 'veil-ui';
import type { GraphNode, WorkflowCatalogSnapshot, WorkflowGraph } from '$core';
import type { CanvasControl } from './canvas-control.svelte';

export interface CanvasMenuCallbacks {
  readonly graph: WorkflowGraph;
  readonly doc: GraphDocument;
  readonly catalog: WorkflowCatalogSnapshot | null;
  readonly ctrl: CanvasControl;
  readonly readonly: boolean;
  readonly onChange: (next: WorkflowGraph) => void;
  readonly onOpenInfo?: (() => void) | undefined;
  readonly onEnterSubgraph?: ((nodeId: string) => void) | undefined;
  readonly onRequestAddNode?: ((worldPos: GraphPoint, screenPos: GraphPoint) => void) | undefined;
  readonly onSavePreset?: (() => void) | undefined;
}

function stageEditEntries(cb: CanvasMenuCallbacks, worldPos: GraphPoint, screenPos: GraphPoint): MenuEntry[] {
  const { graph, catalog, ctrl, onChange, onRequestAddNode } = cb;
  return [
    {
      label: 'Add node…',
      icon: 'plus',
      shortcut: 'Shift+A',
      act: () => {
        onRequestAddNode?.(worldPos, screenPos);
      },
    },
    {
      label: 'Auto-layout graph',
      icon: 'sort',
      ...(graph.nodes.length === 0 ? { disabled: true as const } : {}),
      act: () => {
        ctrl.autoLayout(graph, catalog, onChange, false);
      },
    },
    {
      label: 'Paste',
      icon: 'copy',
      shortcut: 'Ctrl+V',
      ...(ctrl.clipboard === null ? { disabled: true as const } : {}),
      act: () => {
        ctrl.pasteSelection(graph, onChange);
      },
    },
    'separator',
    {
      label: 'Select all nodes',
      ...(graph.nodes.length === 0 ? { disabled: true as const } : {}),
      act: () => {
        ctrl.view.clearSelection();
        ctrl.view.selectedNodes = new Set(graph.nodes.map((n) => n.id));
      },
    },
  ];
}

export function buildStageMenu(
  cb: CanvasMenuCallbacks,
  worldPos: GraphPoint,
  screenPos: GraphPoint,
): readonly MenuEntry[] {
  const { doc, ctrl, readonly } = cb;
  const entries: MenuEntry[] = readonly ? [] : stageEditEntries(cb, worldPos, screenPos);
  entries.push(
    {
      label: 'Fit view',
      shortcut: 'F',
      act: () => {
        ctrl.view.fitToStage(doc);
      },
    },
    {
      label: 'Reset zoom (100%)',
      act: () => {
        ctrl.view.resetZoom();
      },
    },
    'separator',
    {
      label: 'Show minimap',
      checked: ctrl.view.showMinimap,
      act: () => {
        ctrl.view.showMinimap = !ctrl.view.showMinimap;
      },
    },
    {
      label: 'Show wires',
      checked: ctrl.view.showWires,
      act: () => {
        ctrl.view.showWires = !ctrl.view.showWires;
      },
    },
  );
  if (!readonly) {
    entries.push({
      label: 'Snap to grid',
      checked: ctrl.view.snapToGrid,
      act: () => {
        ctrl.view.snapToGrid = !ctrl.view.snapToGrid;
      },
    });
  }
  return entries;
}

function nodeStateEntries(cb: CanvasMenuCallbacks, node: GraphNode): MenuEntry[] {
  const { graph, ctrl, onChange } = cb;
  return [
    {
      label: node.state === 'bypass' ? 'Clear bypass' : 'Bypass',
      checked: node.state === 'bypass',
      act: () => {
        ctrl.setSelectionState(graph, node.state === 'bypass' ? 'normal' : 'bypass', onChange);
      },
    },
    {
      label: node.state === 'mute' ? 'Unmute' : 'Mute',
      checked: node.state === 'mute',
      act: () => {
        ctrl.setSelectionState(graph, node.state === 'mute' ? 'normal' : 'mute', onChange);
      },
    },
    {
      label: node.pinned ? 'Unpin position' : 'Pin position',
      icon: 'pin',
      checked: node.pinned,
      act: () => {
        ctrl.toggleSelectionPin(graph, onChange);
      },
    },
  ];
}

function selectionActionEntries(cb: CanvasMenuCallbacks, node: GraphNode): MenuEntry[] {
  const { graph, catalog, ctrl, onChange } = cb;
  const entries: MenuEntry[] = [];
  if (ctrl.view.selectedNodes.size >= 2) {
    entries.push(
      {
        label: 'Tidy selection',
        icon: 'sort',
        act: () => {
          ctrl.autoLayout(graph, catalog, onChange, true);
        },
      },
      {
        label: 'Pack into subgraph',
        icon: 'box',
        act: () => {
          ctrl.packSelection(graph, catalog, onChange);
        },
      },
    );
  }
  if (cb.onSavePreset !== undefined) {
    entries.push({ label: 'Save as preset…', icon: 'tag', act: cb.onSavePreset });
  }
  if (node.kind === 'workflow.subgraph') {
    entries.push({
      label: 'Unpack subgraph',
      icon: 'box',
      act: () => {
        ctrl.unpackSelectedSubgraph(graph, onChange);
      },
    });
  }
  return entries;
}

function nodeStructureEntries(cb: CanvasMenuCallbacks, node: GraphNode): MenuEntry[] {
  const { graph, ctrl, onChange } = cb;
  const entries: MenuEntry[] = [];
  if (node.kind === 'agent' || node.kind === 'logic.router') {
    entries.push({
      label: 'Add branch / exit port',
      icon: 'plus',
      act: () => {
        ctrl.addDynamicBranch(graph, node.id, onChange);
      },
    });
  }
  entries.push(
    'separator',
    {
      label: 'Group selection',
      icon: 'layers',
      act: () => {
        ctrl.groupSelection(graph, onChange);
      },
    },
    ...selectionActionEntries(cb, node),
    'separator',
    {
      label: 'Delete',
      icon: 'trash',
      danger: true,
      shortcut: 'Del',
      act: () => {
        ctrl.deleteSelection(graph, onChange);
      },
    },
  );
  return entries;
}

function nodeLeadEntries(cb: CanvasMenuCallbacks, node: GraphNode): MenuEntry[] {
  const entries: MenuEntry[] = [];
  if (cb.onOpenInfo !== undefined) {
    entries.push({ label: 'Inspect node', icon: 'sliders', act: cb.onOpenInfo });
  }
  const hasSub =
    (node.kind === 'workflow.subgraph' || node.kind === 'logic.for_each') &&
    node.subgraph !== null &&
    node.subgraph !== undefined;
  if (hasSub) {
    entries.push({
      label: 'Enter subgraph',
      icon: 'layers',
      act: () => {
        cb.onEnterSubgraph?.(node.id);
      },
    });
  }
  return entries;
}

export function buildNodeMenu(cb: CanvasMenuCallbacks, nodeId: string): readonly MenuEntry[] {
  const { graph, ctrl, readonly, onChange } = cb;
  const node = graph.nodes.find((n) => n.id === nodeId);
  if (node === undefined) return [];
  const entries = nodeLeadEntries(cb, node);
  if (readonly) return entries;
  if (entries.length > 0) entries.push('separator');

  entries.push(
    {
      label: 'Rename',
      shortcut: 'F2',
      act: () => {
        ctrl.view.renamingNodeId = nodeId;
      },
    },
    {
      label: node.collapsed ? 'Expand' : 'Collapse',
      act: () => {
        ctrl.toggleNodeCollapsed(graph, nodeId, onChange);
      },
    },
    {
      label: 'Duplicate',
      icon: 'copy',
      shortcut: 'Ctrl+D',
      act: () => {
        ctrl.duplicateSelection(graph, onChange);
      },
    },
    'separator',
    ...nodeStateEntries(cb, node),
    ...nodeStructureEntries(cb, node),
  );
  return entries;
}

export function buildGroupMenu(cb: CanvasMenuCallbacks, groupId: string): readonly MenuEntry[] {
  const { graph, ctrl, readonly, onChange } = cb;
  const group = graph.groups.find((g) => g.id === groupId);
  if (group === undefined || readonly) return [];
  return [
    {
      label: group.state === 'bypass' ? 'Clear bypass' : 'Bypass group',
      checked: group.state === 'bypass',
      act: () => {
        ctrl.setSelectionState(graph, group.state === 'bypass' ? 'normal' : 'bypass', onChange);
      },
    },
    {
      label: group.state === 'mute' ? 'Unmute group' : 'Mute group',
      checked: group.state === 'mute',
      act: () => {
        ctrl.setSelectionState(graph, group.state === 'mute' ? 'normal' : 'mute', onChange);
      },
    },
    {
      label: group.pinned ? 'Unpin group' : 'Pin group',
      icon: 'pin',
      checked: group.pinned,
      act: () => {
        ctrl.toggleSelectionPin(graph, onChange);
      },
    },
    'separator',
    {
      label: 'Delete group',
      icon: 'trash',
      danger: true,
      shortcut: 'Del',
      act: () => {
        ctrl.deleteSelection(graph, onChange);
      },
    },
  ];
}

export function buildEdgeMenu(cb: CanvasMenuCallbacks, edgeId: string): readonly MenuEntry[] {
  const { graph, ctrl, readonly, onChange } = cb;
  if (readonly) return [];
  return [
    {
      label: 'Disconnect wire',
      icon: 'trash',
      danger: true,
      shortcut: 'Del',
      act: () => {
        ctrl.disconnectEdge(graph, edgeId, onChange);
      },
    },
  ];
}
