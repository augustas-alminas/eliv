<script lang="ts">
  import { Button, Icon } from 'veil-ui';
  import {
    classifyFileBadge,
    normalizePathKey,
    pathBaseName,
    pathParentDir,
    readCollapsedSections,
    setCollapsedSection,
    toggleCollapsedSection,
    trailingDir,
    useWorkbench,
    writeCollapsedSections,
    type SidebarSectionId,
  } from '$core';
  import ChildRunsSection from './ChildRunsSection.svelte';
  import ProjectActionsSection from './ProjectActionsSection.svelte';
  import RunSection from './RunSection.svelte';
  import SessionChangesSection from './SessionChangesSection.svelte';
  import SessionDetails from './SessionDetails.svelte';
  import SessionPullRequests from './SessionPullRequests.svelte';
  import './session-sidebar.css';

  let { visible }: { visible: boolean } = $props();

  const store = useWorkbench();

  let collapsed = $state<readonly SidebarSectionId[]>(readCollapsedSections());

  const session = $derived(store.selectedSession);
  const project = $derived(session === undefined ? undefined : store.projectById.get(session.project_id));
  const childRuns = $derived(session === undefined ? [] : (store.childrenByParent.get(session.id) ?? []));
  const activeFileKey = $derived(store.activePreviewFile === null ? '' : normalizePathKey(store.activePreviewFile));
  const outputsOpen = $derived(!collapsed.includes('outputs'));
  const infoOpen = $derived(!collapsed.includes('details'));

  function toggleSection(id: SidebarSectionId): void {
    collapsed = toggleCollapsedSection(collapsed, id);
    writeCollapsedSections(collapsed);
  }

  function expandSection(id: SidebarSectionId): void {
    const next = setCollapsedSection(collapsed, id, false);
    if (next === collapsed) return;
    collapsed = next;
    writeCollapsedSections(collapsed);
  }
</script>

<aside class="eliv-ss" aria-label="Activity">
  <header class="eliv-ss-head">
    <span class="eliv-ss-title">Activity</span>
    <Button
      variant="ghost"
      size="sm"
      icon="x"
      label="Close activity"
      onclick={() => store.toggleSessionSidebar()}
    />
  </header>

  {#if session === undefined}
    <div class="eliv-ss-body">
      <div class="eliv-ss-empty">No session selected</div>
    </div>
  {:else}
    <div class="eliv-ss-body">
      {#key session.id}
        {#if session.kind === 'delegated'}
          <RunSection {session} />
        {/if}
        {#if childRuns.length > 0}
          <ChildRunsSection childrenRuns={childRuns} />
        {/if}
      {/key}

      {#if project !== undefined && project.actions.length > 0}
        <ProjectActionsSection {project} open={!collapsed.includes('actions')} onToggle={() => toggleSection('actions')} />
      {/if}

      <section class="eliv-ss-section">
        <div class="eliv-ss-sec-head">
          <button
            type="button"
            class="eliv-ss-collapse-head"
            aria-expanded={outputsOpen}
            onclick={() => toggleSection('outputs')}
          >
            <span class="eliv-ss-chev" data-open={outputsOpen ? '' : undefined}>
              <Icon name="chevron-right" />
            </span>
            <span class="eliv-ss-heading">
              Outputs
              {#if store.sessionFiles.length > 0}
                <span class="eliv-ss-count">{store.sessionFiles.length}</span>
              {/if}
            </span>
          </button>
          {#if outputsOpen && store.sessionFiles.length > 0}
            <Button variant="ghost" size="sm" onclick={() => void store.clearSessionFiles()}>Clear</Button>
          {/if}
        </div>

        {#if outputsOpen}
          {#if store.sessionFiles.length === 0}
            <div class="eliv-ss-empty">Files the agent writes appear here.</div>
          {:else}
            <div class="eliv-ss-files">
              {#each store.sessionFiles as file (file.id)}
                {@const display = file.rel_path ?? file.path}
                {@const base = pathBaseName(display)}
                {@const dir = pathParentDir(display)}
                {@const badge = classifyFileBadge(display)}
                <div class="eliv-ss-file-row">
                  <button
                    type="button"
                    class="eliv-ss-file-btn"
                    data-active={normalizePathKey(file.path) === activeFileKey ? '' : undefined}
                    title={file.path}
                    onclick={() => store.openPreviewFile(file.path, { line: file.line })}
                  >
                    {#if badge !== null}
                      <span class="eliv-file-badge" data-tone={badge.tone} aria-hidden="true">{badge.label}</span>
                    {:else}
                      <Icon name="file" />
                    {/if}
                    <span class="eliv-ss-file-text">
                      <span class="eliv-ss-file-name">
                        {base}{#if file.line !== null}<span class="eliv-ss-line">:{file.line}</span>{/if}
                      </span>
                      {#if dir !== null}
                        <span class="eliv-ss-file-dir">{trailingDir(dir)}</span>
                      {/if}
                    </span>
                  </button>
                  <button
                    type="button"
                    class="eliv-ss-file-act"
                    aria-label={`Remove ${base}`}
                    title="Remove from outputs"
                    onclick={() => void store.removeSessionFile(file.id)}
                  >
                    <Icon name="x" />
                  </button>
                </div>
              {/each}
            </div>
          {/if}
        {/if}
      </section>

      <SessionPullRequests {session} {visible} open={!collapsed.includes('prs')} onToggle={() => toggleSection('prs')} />

      <SessionChangesSection
        sessionId={session.id}
        {visible}
        open={!collapsed.includes('changes')}
        onToggle={() => toggleSection('changes')}
        onExpand={() => expandSection('changes')}
      />

      <section class="eliv-ss-section">
        <button
          type="button"
          class="eliv-ss-collapse-head"
          aria-expanded={infoOpen}
          onclick={() => toggleSection('details')}
        >
          <span class="eliv-ss-chev" data-open={infoOpen ? '' : undefined}>
            <Icon name="chevron-right" />
          </span>
          <span class="eliv-ss-heading">Details</span>
          {#if !infoOpen}
            <span class="eliv-ss-summary-pill">{session.profile_name}</span>
          {/if}
        </button>
        {#if infoOpen}
          <SessionDetails {session} />
        {/if}
      </section>
    </div>
  {/if}
</aside>
