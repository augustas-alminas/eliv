<script lang="ts">
  import {
    ActivityRail,
    Button,
    ContextMenu,
    ContextMenuControl,
    Empty,
    Field,
    Input,
    JsonTree,
    ListItem,
    NumberInput,
    Segmented,
    Select,
    Status,
    Switch,
    Tag,
    Textarea,
    type ActivityRailItem,
    type MenuEntry,
    type Segment,
    type SelectOption,
  } from 'veil-ui';
  import { GraphCanvas, GraphField, type GraphNodeModel, type GraphPoint } from 'veil-graph';
  import { GraphGalleryControl } from './graph-gallery-control.svelte';
  import './graph-gallery.css';

  const ctrl = new GraphGalleryControl();
  const ctx = new ContextMenuControl();

  const modeSegments: readonly Segment[] = [
    { value: 'edit', label: 'Interactive' },
    { value: 'trace', label: 'Read-only trace' },
  ];

  const leftItems: readonly ActivityRailItem[] = [
    { id: 'nodes', label: 'Palette', icon: 'box' },
    { id: 'outline', label: 'Outline', icon: 'layers', badge: 5 },
  ];

  const rightItems: readonly ActivityRailItem[] = [
    { id: 'inspector', label: 'Inspector', icon: 'sliders' },
    { id: 'json', label: 'Graph JSON', icon: 'file' },
  ];

  const runnerOpts: readonly SelectOption[] = [
    { value: 'direct_api', label: 'Direct API' },
    { value: 'local_pty', label: 'Local PTY' },
  ];

  const gitModeOpts: readonly SelectOption[] = [
    { value: 'diff', label: 'git diff' },
    { value: 'status', label: 'git status' },
    { value: 'log', label: 'git log' },
  ];

  function stageMenu(world: GraphPoint): readonly MenuEntry[] {
    return [
      { label: 'Add logic step', icon: 'plus', act: () => ctrl.addSampleNode('step', world) },
      { label: 'Add tool node', icon: 'box', act: () => ctrl.addSampleNode('tool', world) },
      'separator',
      { label: 'Fit graph', shortcut: 'F', act: () => ctrl.canvas.fitToStage(ctrl.displayDoc) },
      { label: 'Reset zoom', act: () => ctrl.canvas.resetZoom() },
    ];
  }

  function nodeMenu(nodeId: string): readonly MenuEntry[] {
    const node = ctrl.doc.nodes.find((n) => n.id === nodeId);
    return [
      { label: 'Rename', shortcut: 'F2', act: () => (ctrl.canvas.renamingNodeId = nodeId) },
      { label: node?.collapsed === true ? 'Expand' : 'Collapse', act: () => ctrl.toggleCollapse(nodeId) },
      { label: node?.state === 'bypass' ? 'Clear bypass' : 'Bypass', act: () => ctrl.setState(node?.state === 'bypass' ? 'normal' : 'bypass') },
      { label: node?.state === 'mute' ? 'Unmute' : 'Mute', act: () => ctrl.setState(node?.state === 'mute' ? 'normal' : 'mute') },
      'separator',
      { label: 'Delete', icon: 'trash', danger: true, shortcut: 'Del', act: () => ctrl.deleteSelection() },
    ];
  }
</script>

<div class="sp-graph-shell">
  <div class="sp-graph-bar">
    <div class="sp-graph-bar-left">
      <Segmented bind:value={ctrl.mode} segments={modeSegments} label="Graph mode" size="sm" />
      <Tag>{String(ctrl.doc.nodes.length)} nodes</Tag>
      <Tag>{String(ctrl.doc.edges.length)} wires</Tag>
    </div>
    <div class="sp-graph-bar-right">
      <Button variant="ghost" size="sm" disabled={!ctrl.history.canUndo} onclick={() => ctrl.undo()}>Undo</Button>
      <Button variant="ghost" size="sm" disabled={!ctrl.history.canRedo} onclick={() => ctrl.redo()}>Redo</Button>
      <Button variant="secondary" size="sm" icon="refresh" onclick={() => ctrl.resetSample()}>Reset sample</Button>
    </div>
  </div>

  <div class="sp-graph-body">
    <ActivityRail
      side="left"
      items={leftItems}
      bind:active={ctrl.leftPanel}
      bind:width={ctrl.leftWidth}
      label="Graph palette"
      panelTitle={ctrl.leftPanel === 'outline' ? 'Nodes in graph' : 'Insert node'}
    >
      {#snippet children(panelId)}
        {#if panelId === 'nodes'}
          <div class="sp-palette-list">
            <Button variant="secondary" size="sm" icon="plus" onclick={() => ctrl.addSampleNode('step')}>
              Add logic step
            </Button>
            <Button variant="secondary" size="sm" icon="box" onclick={() => ctrl.addSampleNode('tool')}>
              Add tool node
            </Button>
            <p class="sp-palette-note">
              Right-click the stage, any node, or a wire to test Veil ContextMenu. Scroll to verify crisp zoom.
            </p>
          </div>
        {:else}
          <ul class="sp-outline">
            {#each ctrl.displayDoc.nodes as node (node.id)}
              <ListItem
                title={node.title}
                side={node.badge}
                dense
                current={ctrl.canvas.selectedNodes.has(node.id)}
                onselect={() => ctrl.canvas.selectNode(node.id, false)}
              />
            {/each}
          </ul>
        {/if}
      {/snippet}
    </ActivityRail>

    <div class="sp-graph-canvas-wrap">
      <GraphCanvas
        doc={ctrl.displayDoc}
        ctrl={ctrl.canvas}
        readonly={ctrl.mode === 'trace'}
        autoFitKey="specimen"
        interactions={{
          onMoveNodes: (nodes, groups, first) => ctrl.moveEntities(nodes, groups, first),
          onResizeEntity: (kind, id, w, h, first) => ctrl.resizeEntity(kind, id, w, h, first),
          onConnect: (fn, fp, tn, tp) => ctrl.connect(fn, fp, tn, tp),
        }}
        onToggleCollapse={(id) => ctrl.toggleCollapse(id)}
        onCommitRename={(id, title) => ctrl.renameNode(id, title)}
        onSetTone={(tone) => ctrl.setTone(tone)}
        onSetState={(state) => ctrl.setState(state)}
        onTogglePin={() => ctrl.togglePin()}
        onDeleteSelection={() => ctrl.deleteSelection()}
        onDisconnectEdge={(id) => ctrl.disconnectEdge(id)}
        onUndo={() => ctrl.undo()}
        onRedo={() => ctrl.redo()}
        onDoubleClickEmpty={(world) => ctrl.addSampleNode('step', world)}
        onContextMenuStage={(world, event) => ctx.openEvent(event, stageMenu(world), 'Canvas actions')}
        onContextMenuNode={(id, event) => ctx.openEvent(event, nodeMenu(id), 'Node actions')}
        onContextMenuEdge={(id, event) =>
          ctx.openEvent(
            event,
            [{ label: 'Disconnect wire', icon: 'trash', danger: true, act: () => ctrl.disconnectEdge(id) }],
            'Wire actions',
          )}
      >
        {#snippet nodeBody(node: GraphNodeModel)}
          {@const cfg = ctrl.configs[node.id] ?? {}}
          {#if node.id === 'trigger'}
            <GraphField label="Repo">
              <Input
                size="xs"
                mono
                label="Repository"
                value={cfg.repo ?? ''}
                disabled={ctrl.mode === 'trace'}
                onchange={(v) => ctrl.patchConfig(node.id, { repo: v })}
              />
            </GraphField>
            <GraphField label="Interval">
              <NumberInput
                size="xs"
                min={15}
                max={600}
                step={15}
                unit="s"
                label="Poll interval"
                value={cfg.interval ?? 120}
                disabled={ctrl.mode === 'trace'}
                onchange={(v) => ctrl.patchConfig(node.id, { interval: v })}
              />
            </GraphField>
          {:else if node.id === 'tool-git' || node.badge === 'Tool'}
            <GraphField label="Mode">
              <Select
                size="xs"
                label="Git read mode"
                options={gitModeOpts}
                value={cfg.mode ?? 'diff'}
                disabled={ctrl.mode === 'trace'}
                onchange={(v) => ctrl.patchConfig(node.id, { mode: v })}
              />
            </GraphField>
          {:else if node.id === 'agent'}
            <GraphField label="Runner">
              <Select
                size="xs"
                label="Runner"
                options={runnerOpts}
                value={cfg.runner ?? 'direct_api'}
                disabled={ctrl.mode === 'trace'}
                onchange={(v) => ctrl.patchConfig(node.id, { runner: v })}
              />
            </GraphField>
            <GraphField label="Instructions" stacked>
              <Textarea
                size="xs"
                rows={3}
                label="Instructions"
                value={cfg.notes ?? ''}
                disabled={ctrl.mode === 'trace'}
                onchange={(v) => ctrl.patchConfig(node.id, { notes: v })}
              />
            </GraphField>
          {:else}
            <GraphField label="Body">
              <Input
                size="xs"
                label="Message"
                value={cfg.prompt ?? ''}
                disabled={ctrl.mode === 'trace'}
                onchange={(v) => ctrl.patchConfig(node.id, { prompt: v })}
              />
            </GraphField>
            <GraphField label="Approval">
              <Switch
                size="sm"
                label="Require approval"
                checked={cfg.approveRequired ?? true}
                disabled={ctrl.mode === 'trace'}
                onchange={(checked) => ctrl.patchConfig(node.id, { approveRequired: checked })}
              />
            </GraphField>
          {/if}
        {/snippet}

        {#snippet nodeFooter(node: GraphNodeModel)}
          {#if ctrl.mode === 'trace' && node.status !== undefined && node.status !== 'idle'}
            {@const statusTone =
              node.status === 'skipped' ? 'neutral' : node.status === 'running' ? 'info' : node.status}
            <Status tone={statusTone}>
              {node.status === 'warn' ? 'Waiting approval' : node.status === 'ok' ? 'Succeeded' : 'Skipped'}
            </Status>
          {:else if node.id === 'review-ok' || node.id === 'review-comment'}
            <Status tone={ctrl.configs[node.id]?.approveRequired === false ? 'warn' : 'ok'}>
              {ctrl.configs[node.id]?.approveRequired === false ? 'Autonomous' : 'Approval gate'}
            </Status>
          {/if}
        {/snippet}
      </GraphCanvas>
    </div>

    <ActivityRail
      side="right"
      items={rightItems}
      bind:active={ctrl.rightPanel}
      bind:width={ctrl.rightWidth}
      label="Graph inspector"
      panelTitle={ctrl.rightPanel === 'json' ? 'Graph JSON' : 'Inspector'}
    >
      {#snippet children(panelId)}
        {#if panelId === 'json'}
          <div class="sp-insp-pad"><JsonTree value={ctrl.displayDoc} label="Graph document" /></div>
        {:else if ctrl.selectedNode === null}
          <div class="sp-insp-pad">
            <Empty title="No node selected" compact>Click any node on the canvas to inspect its fields.</Empty>
          </div>
        {:else}
          <div class="sp-insp-pad">
            <Field label="Title">
              {#snippet children(wiring)}
                <Input
                  {wiring}
                  size="sm"
                  value={ctrl.selectedNode?.title ?? ''}
                  disabled={ctrl.mode === 'trace'}
                  onchange={(v) => {
                    if (ctrl.selectedNode !== null) ctrl.renameNode(ctrl.selectedNode.id, v);
                  }}
                />
              {/snippet}
            </Field>
            <div class="sp-insp-meta">
              <Tag>{ctrl.selectedNode.id}</Tag>
              <Tag tone={ctrl.selectedNode.tone ?? 'neutral'}>{ctrl.selectedNode.tone ?? 'neutral'}</Tag>
            </div>
          </div>
        {/if}
      {/snippet}
    </ActivityRail>
  </div>
</div>

<ContextMenu control={ctx} />
