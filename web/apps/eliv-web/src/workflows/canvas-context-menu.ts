/* oxlint-disable prefer-readonly-parameter-types -- builds context menu actions bound to live canvas callbacks */
import type { IconName } from 'veil-ui';
import type { CanvasPoint, GraphNode, NodeGroup, WorkflowCatalogSnapshot, WorkflowGraph } from '$core';
import type { CanvasControl } from './canvas-control.svelte';

export type ContextMenuItem =
  | { readonly kind: 'sep'; readonly id: string }
  | {
      readonly kind: 'action';
      readonly id: string;
      readonly label: string;
      readonly icon?: IconName;
      readonly shortcut?: string;
      readonly danger?: boolean;
      readonly disabled?: boolean;
      readonly checked?: boolean;
      readonly run: () => void;
    };

export type CanvasContextTarget =
  | { readonly kind: 'stage'; readonly worldPos: CanvasPoint; readonly screenPos: CanvasPoint }
  | { readonly kind: 'node'; readonly nodeId: string }
  | { readonly kind: 'edge'; readonly edgeId: string }
  | { readonly kind: 'group'; readonly groupId: string };

export interface CanvasMenuContext {
  readonly target: CanvasContextTarget;
  readonly graph: WorkflowGraph;
  readonly catalog: WorkflowCatalogSnapshot | null;
  readonly ctrl: CanvasControl;
  readonly readOnly: boolean;
  readonly onChange: (next: WorkflowGraph) => void;
  readonly onFit: () => void;
  readonly onOpenInfo?: (() => void) | undefined;
  readonly onEnterSubgraph?: ((nodeId: string) => void) | undefined;
  readonly onRequestAddNode?: ((worldPos: CanvasPoint, screenPos: CanvasPoint) => void) | undefined;
}

interface ActionOpts {
  readonly icon?: IconName;
  readonly shortcut?: string;
  readonly danger?: boolean;
  readonly disabled?: boolean;
  readonly checked?: boolean;
}

function act(id: string, label: string, run: () => void, opts: ActionOpts = {}): ContextMenuItem {
  return { kind: 'action', id, label, run, ...opts };
}

function sep(id: string): ContextMenuItem {
  return { kind: 'sep', id };
}

function toggleNodeCollapsed(graph: WorkflowGraph, nodeId: string): WorkflowGraph {
  const nextNodes: GraphNode[] = [];
  for (const n of graph.nodes) {
    nextNodes.push(n.id === nodeId ? { ...n, collapsed: !n.collapsed } : n);
  }
  return { ...graph, nodes: nextNodes };
}

function stageEditItems(
  ctx: CanvasMenuContext,
  worldPos: CanvasPoint,
  screenPos: CanvasPoint,
): readonly ContextMenuItem[] {
  const { graph, ctrl, readOnly, onChange, onRequestAddNode } = ctx;
  if (readOnly) return [];
  return [
    act(
      'add-node',
      'Add node…',
      () => {
        onRequestAddNode?.(worldPos, screenPos);
      },
      { icon: 'plus', shortcut: 'Shift+A' },
    ),
    act(
      'paste',
      'Paste',
      () => {
        ctrl.pasteSelection(graph, onChange);
      },
      {
        icon: 'copy',
        shortcut: 'Ctrl+V',
        disabled: ctrl.clipboard === null,
      },
    ),
    sep('sep-stage-1'),
    act(
      'select-all',
      'Select all nodes',
      () => {
        ctrl.selectAllNodes(graph);
      },
      { disabled: graph.nodes.length === 0 },
    ),
  ];
}

function buildStageItems(
  ctx: CanvasMenuContext,
  worldPos: CanvasPoint,
  screenPos: CanvasPoint,
): readonly ContextMenuItem[] {
  const { ctrl, readOnly, onFit } = ctx;
  const items: ContextMenuItem[] = [
    ...stageEditItems(ctx, worldPos, screenPos),
    act('fit', 'Fit view', onFit, { shortcut: 'F' }),
    act('reset-zoom', 'Reset zoom (100%)', () => {
      ctrl.resetZoom(ctrl.stageWidth, ctrl.stageHeight);
    }),
    sep('sep-stage-2'),
    act(
      'toggle-map',
      'Show minimap',
      () => {
        ctrl.showMinimap = !ctrl.showMinimap;
      },
      {
        shortcut: 'M',
        checked: ctrl.showMinimap,
      },
    ),
    act(
      'toggle-wires',
      'Show wires',
      () => {
        ctrl.showWires = !ctrl.showWires;
      },
      { checked: ctrl.showWires },
    ),
  ];
  if (!readOnly) {
    items.push(
      act(
        'toggle-grid',
        'Snap to grid',
        () => {
          ctrl.snapToGrid = !ctrl.snapToGrid;
        },
        { checked: ctrl.snapToGrid },
      ),
    );
  }
  return items;
}

function nodeStateItems(ctx: CanvasMenuContext, node: GraphNode): readonly ContextMenuItem[] {
  const { graph, ctrl, onChange } = ctx;
  return [
    sep('sep-node-1'),
    act(
      'bypass',
      node.state === 'bypass' ? 'Enable node' : 'Bypass',
      () => {
        ctrl.applyState(graph, node.state === 'bypass' ? 'normal' : 'bypass', onChange);
      },
      { shortcut: 'Ctrl+B' },
    ),
    act('mute', node.state === 'mute' ? 'Unmute' : 'Mute', () => {
      ctrl.applyState(graph, node.state === 'mute' ? 'normal' : 'mute', onChange);
    }),
    act(
      'pin',
      node.pinned ? 'Unpin position' : 'Pin position',
      () => {
        ctrl.togglePin(graph, onChange);
      },
      { icon: 'pin' },
    ),
    act(
      'collapse',
      node.collapsed ? 'Expand node' : 'Collapse node',
      () => {
        onChange(toggleNodeCollapsed(graph, node.id));
      },
      {
        icon: 'fold',
      },
    ),
  ];
}

function nodeStructureItems(ctx: CanvasMenuContext, node: GraphNode): readonly ContextMenuItem[] {
  const { graph, catalog, ctrl, onChange, onEnterSubgraph } = ctx;
  if (ctrl.selectedNodes.size >= 2) {
    return [
      sep('sep-node-group'),
      act(
        'group',
        'Group into container',
        () => {
          ctrl.groupSelection(graph, onChange);
        },
        { icon: 'layers', shortcut: 'Ctrl+G' },
      ),
      act(
        'subgraph',
        'Convert to subgraph',
        () => {
          ctrl.packSubgraph(graph, catalog, onChange);
        },
        { icon: 'box' },
      ),
    ];
  }
  if (node.kind === 'workflow.subgraph') {
    return [
      sep('sep-node-sub'),
      act(
        'enter-sub',
        'Enter subgraph',
        () => {
          onEnterSubgraph?.(node.id);
        },
        { icon: 'external' },
      ),
      act(
        'unpack-sub',
        'Unpack subgraph',
        () => {
          ctrl.unpackSelectedSubgraph(graph, onChange);
        },
        { icon: 'fold' },
      ),
    ];
  }
  return [];
}

function nodeEditItems(ctx: CanvasMenuContext, node: GraphNode, count: number): readonly ContextMenuItem[] {
  const { graph, ctrl, onChange } = ctx;
  const multi = count >= 2;
  return [
    act(
      'rename',
      'Rename',
      () => {
        ctrl.renamingNodeId = node.id;
      },
      { shortcut: 'F2', disabled: multi },
    ),
    act(
      'duplicate',
      multi ? `Duplicate (${String(count)})` : 'Duplicate',
      () => {
        ctrl.duplicateSelection(graph, onChange);
      },
      { icon: 'copy' },
    ),
    act(
      'copy',
      'Copy',
      () => {
        ctrl.copySelection(graph);
      },
      { shortcut: 'Ctrl+C' },
    ),
  ];
}

function buildNodeItems(ctx: CanvasMenuContext, node: GraphNode): readonly ContextMenuItem[] {
  const { graph, ctrl, readOnly, onChange, onOpenInfo } = ctx;
  const inspect = act(
    'inspect',
    'Inspect node',
    () => {
      onOpenInfo?.();
    },
    { icon: 'sliders', shortcut: 'I' },
  );
  if (readOnly) return [inspect];
  const count = ctrl.selectedNodes.size;
  return [
    inspect,
    ...nodeEditItems(ctx, node, count),
    ...nodeStateItems(ctx, node),
    ...nodeStructureItems(ctx, node),
    sep('sep-node-del'),
    act(
      'delete',
      count >= 2 ? `Delete ${String(count)} nodes` : 'Delete node',
      () => {
        ctrl.deleteSelection(graph, onChange);
      },
      { icon: 'trash', shortcut: 'Del', danger: true },
    ),
  ];
}

function buildGroupItems(ctx: CanvasMenuContext, group: NodeGroup): readonly ContextMenuItem[] {
  const { graph, ctrl, readOnly, onChange } = ctx;
  if (readOnly) return [];
  return [
    act('bypass-grp', group.state === 'bypass' ? 'Enable group' : 'Bypass group', () => {
      ctrl.applyState(graph, group.state === 'bypass' ? 'normal' : 'bypass', onChange);
    }),
    act('mute-grp', group.state === 'mute' ? 'Unmute group' : 'Mute group', () => {
      ctrl.applyState(graph, group.state === 'mute' ? 'normal' : 'mute', onChange);
    }),
    act(
      'pin-grp',
      group.pinned ? 'Unpin container' : 'Pin container',
      () => {
        ctrl.togglePin(graph, onChange);
      },
      { icon: 'pin' },
    ),
    sep('sep-grp-del'),
    act(
      'delete-grp',
      'Delete container',
      () => {
        ctrl.deleteSelection(graph, onChange);
      },
      {
        icon: 'trash',
        shortcut: 'Del',
        danger: true,
      },
    ),
  ];
}

export function buildCanvasMenuItems(ctx: CanvasMenuContext): readonly ContextMenuItem[] {
  const { target } = ctx;
  if (target.kind === 'stage') {
    return buildStageItems(ctx, target.worldPos, target.screenPos);
  }
  if (target.kind === 'node') {
    const node = ctx.graph.nodes.find((n) => n.id === target.nodeId);
    return node === undefined ? [] : buildNodeItems(ctx, node);
  }
  if (target.kind === 'edge') {
    if (ctx.readOnly) return [];
    const edgeId = target.edgeId;
    return [
      act(
        'disconnect',
        'Disconnect wire',
        () => {
          ctx.ctrl.disconnectEdge(ctx.graph, edgeId, ctx.onChange);
        },
        { icon: 'trash', shortcut: 'Del', danger: true },
      ),
    ];
  }
  const group = ctx.graph.groups.find((g) => g.id === target.groupId);
  return group === undefined ? [] : buildGroupItems(ctx, group);
}
