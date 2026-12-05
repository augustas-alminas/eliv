import {
  defaultCanConnect,
  type GraphCanConnect,
  type GraphEdgeModel,
  type GraphNodeModel,
  type GraphPortDef,
  type GraphWireDraft,
} from '../core/types';

export interface SplitPorts {
  readonly flowInputs: readonly GraphPortDef[];
  readonly flowOutputs: readonly GraphPortDef[];
  readonly dataInputs: readonly GraphPortDef[];
  readonly dataOutputs: readonly GraphPortDef[];
}

export function splitNodePorts(node: GraphNodeModel): SplitPorts {
  return {
    flowInputs: node.inputs.filter((p) => p.kind === 'flow'),
    flowOutputs: node.outputs.filter((p) => p.kind === 'flow'),
    dataInputs: node.inputs.filter((p) => p.kind === 'data' && p.hiddenAtRest !== true),
    dataOutputs: node.outputs.filter((p) => p.kind === 'data'),
  };
}

export function isPortConnected(nodeId: string, port: GraphPortDef, edges: readonly GraphEdgeModel[]): boolean {
  return port.side === 'input'
    ? edges.some((e) => e.to === nodeId && e.toPort === port.id)
    : edges.some((e) => e.from === nodeId && e.fromPort === port.id);
}

export function portWireState(
  nodeId: string,
  port: GraphPortDef,
  wireDraft: GraphWireDraft | null,
  canConnect: GraphCanConnect = defaultCanConnect,
): 'idle' | 'snapped' | 'compat' | 'incompat' {
  if (wireDraft === null) return 'idle';
  if (
    wireDraft.snapTarget !== null &&
    wireDraft.snapTarget.side === port.side &&
    wireDraft.snapTarget.nodeId === nodeId &&
    wireDraft.snapTarget.portId === port.id
  ) {
    return 'snapped';
  }
  const wantSide = wireDraft.side === 'from_output' ? 'input' : 'output';
  if (port.side !== wantSide || nodeId === wireDraft.nodeId) return 'incompat';
  const dragEp = {
    nodeId: wireDraft.nodeId,
    portId: wireDraft.portId,
    kind: wireDraft.kind,
    typeId: wireDraft.typeId,
  };
  const portEp = { nodeId, portId: port.id, kind: port.kind, typeId: port.typeId };
  const ok = wantSide === 'input' ? canConnect(dragEp, portEp) : canConnect(portEp, dragEp);
  return ok ? 'compat' : 'incompat';
}
