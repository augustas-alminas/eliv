<script lang="ts">
  import { Button, Icon, Popover, Tag } from 'veil-ui';
  import type { WorkflowGraphDiff } from '$core';

  let {
    templateName,
    isBuiltin,
    hasActiveGraph,
    canUndo,
    canRedo,
    saving,
    inspectorOpen,
    diff,
    onRename,
    onQuickAdd,
    onAutoLayout,
    onUndo,
    onRedo,
    onValidate,
    onRevert,
    onSave,
    onExportJson,
    onImportJson,
    onToggleInspector,
  }: {
    templateName: string | null;
    isBuiltin: boolean;
    hasActiveGraph: boolean;
    canUndo: boolean;
    canRedo: boolean;
    saving: boolean;
    inspectorOpen: boolean;
    diff: WorkflowGraphDiff;
    onRename: (nextName: string) => void;
    onQuickAdd: () => void;
    onAutoLayout: () => void;
    onUndo: () => void;
    onRedo: () => void;
    onValidate: () => void;
    onRevert: () => void;
    onSave: () => void;
    onExportJson: () => void;
    onImportJson: () => void;
    onToggleInspector: () => void;
  } = $props();

  function diffGlyph(kind: 'added' | 'removed' | 'changed'): string {
    if (kind === 'added') return '+';
    if (kind === 'removed') return '−';
    return '~';
  }
</script>

<header class="eliv-wf-studio-bar">
  <div class="eliv-wf-row">
    {#if templateName !== null}
      <input
        class="eliv-wf-title-input"
        aria-label="Template name"
        value={templateName}
        onchange={(e) => onRename(e.currentTarget.value)}
      />
    {/if}
    {#if isBuiltin}<Tag face="mono">starter</Tag>{/if}

    {#if diff.total > 0}
      <Popover label={diff.summary} title="Unsaved changes" variant="secondary" size="sm" align="start">
        {#snippet leading()}
          <span class="eliv-wf-dirty-dot" aria-hidden="true"></span>
        {/snippet}
        {#snippet children()}
          <div class="eliv-wf-changes-pop">
            <div class="eliv-wf-changes-list">
              {#each diff.entries as entry (entry.id)}
                <div class="eliv-wf-changes-row" data-kind={entry.kind}>
                  <span class="eliv-wf-changes-mark">{diffGlyph(entry.kind)}</span>
                  <div class="eliv-wf-changes-copy">
                    <span class="eliv-wf-changes-title">{entry.title}</span>
                    {#if entry.detail !== null}
                      <span class="eliv-wf-changes-detail">{entry.detail}</span>
                    {/if}
                  </div>
                </div>
              {/each}
            </div>
          </div>
        {/snippet}
        {#snippet foot(close)}
          <Button
            variant="ghost"
            size="sm"
            onclick={() => {
              close();
              onRevert();
            }}
          >
            Discard changes
          </Button>
          <Button
            variant="primary"
            size="sm"
            disabled={saving}
            onclick={() => {
              close();
              onSave();
            }}
          >
            Save
          </Button>
        {/snippet}
      </Popover>
    {/if}

    <div class="eliv-wf-bar-sep"></div>
    <Button variant="ghost" size="sm" icon="plus" disabled={!hasActiveGraph} onclick={onQuickAdd}>Quick add</Button>
    <Button variant="ghost" size="sm" icon="sort" disabled={!hasActiveGraph} onclick={onAutoLayout}>Tidy</Button>
  </div>

  <div class="eliv-wf-row">
    <Button variant="ghost" size="sm" icon="arrow-left" label="Undo (Ctrl+Z)" disabled={!canUndo} onclick={onUndo} />
    <Button
      variant="ghost"
      size="sm"
      icon="arrow-right"
      label="Redo (Ctrl+Shift+Z)"
      disabled={!canRedo}
      onclick={onRedo}
    />
    <div class="eliv-wf-bar-sep"></div>
    <Button variant="secondary" size="sm" icon="check" disabled={!hasActiveGraph} onclick={onValidate}>Validate</Button>
    {#if diff.total > 0}
      <Button variant="ghost" size="sm" disabled={saving} onclick={onRevert}>Revert</Button>
    {/if}
    <Button variant="primary" size="sm" disabled={saving || diff.total === 0} onclick={onSave}>
      {saving ? 'Saving…' : 'Save'}
    </Button>
    <div class="eliv-wf-bar-sep"></div>
    <Popover label="More template actions" icon="more" words={false} variant="ghost" size="sm" align="end">
      {#snippet children(close)}
        <div class="eliv-wf-overflow-menu" role="menu">
          <button
            type="button"
            role="menuitem"
            class="eliv-wf-filter-opt"
            disabled={!hasActiveGraph}
            onclick={() => {
              close();
              onExportJson();
            }}
          >
            <span class="eliv-wf-row">
              <Icon name="download" />
              <span>Export JSON</span>
            </span>
          </button>
          <button
            type="button"
            role="menuitem"
            class="eliv-wf-filter-opt"
            onclick={() => {
              close();
              onImportJson();
            }}
          >
            <span class="eliv-wf-row">
              <Icon name="upload" />
              <span>Import JSON…</span>
            </span>
          </button>
        </div>
      {/snippet}
    </Popover>
    <Button
      variant={inspectorOpen ? 'secondary' : 'ghost'}
      size="sm"
      icon="sliders"
      onclick={onToggleInspector}
    >
      Inspector
    </Button>
  </div>
</header>
