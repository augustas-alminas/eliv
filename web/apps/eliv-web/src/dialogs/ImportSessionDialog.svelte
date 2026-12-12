<script lang="ts">
  import {
    Button,
    Checkbox,
    Dialog,
    Empty,
    Icon,
    Notice,
    Search,
    Segmented,
    Switch,
    Tag,
    Time,
    useToaster,
  } from 'veil-ui';
  import { useWorkbench, type ImportableSession } from '$core';
  import { importItemKey, importProfileSegments, ImportSessionControl } from './import-control.svelte';
  import './import-dialog.css';

  const store = useWorkbench();
  const toaster = useToaster();
  const ctrl = new ImportSessionControl();
  const uid = $props.id();
  const otherDirsId = `${uid}-other`;
  const settledId = `${uid}-settled`;

  const project = $derived(
    store.importProjectId === null ? undefined : store.projectById.get(store.importProjectId),
  );
  const open = $derived(store.importProjectId !== null);
  const segments = $derived(importProfileSegments(store.profiles));
  const profileMap = $derived(new Map(store.profiles.map((p) => [p.name, p])));
  const hasMoreOnDisk = $derived(ctrl.totalAvailable > ctrl.sessions.length);

  let lastProjectId: string | null = null;

  $effect(() => {
    const pid = store.importProjectId;
    if (pid === null) {
      lastProjectId = null;
      return;
    }
    if (pid !== lastProjectId) {
      lastProjectId = pid;
      ctrl.reset();
    }
    void ctrl.load(store, pid);
  });

  function canResumeProfile(item: ImportableSession): boolean {
    const profile = profileMap.get(item.profile_name);
    if (profile === undefined || store.importProjectId === null) return false;
    return store.isProfileReadyForProject(store.importProjectId, profile);
  }

  function resumeDisabledReason(item: ImportableSession): string | undefined {
    const profile = profileMap.get(item.profile_name);
    if (profile === undefined) return 'Profile is no longer configured';
    if (!profile.available) return `${profile.label} binary is not available on PATH`;
    if (store.importProjectId !== null && !store.isProfileReadyForProject(store.importProjectId, profile)) {
      return `Enable ${profile.label} hooks for this project in Settings → Projects to resume`;
    }
    return undefined;
  }
</script>

<Dialog
  {open}
  title={project === undefined ? 'Import session' : `Import session — ${project.name}`}
  onclose={() => store.closeImportSessions()}
>
  <div class="eliv-imp">
    <div class="eliv-imp-controls">
      <div class="eliv-imp-seg-row">
        <Segmented
          label="Profile"
          bind:value={ctrl.selectedProfile}
          {segments}
          onchange={() => {
            if (store.importProjectId !== null) void ctrl.load(store, store.importProjectId);
          }}
        />
        <Button
          variant="ghost"
          size="sm"
          icon="refresh"
          label="Refresh sessions"
          busy={ctrl.loading}
          onclick={() => {
            if (store.importProjectId !== null) void ctrl.load(store, store.importProjectId);
          }}
        />
      </div>

      <div class="eliv-imp-filter-row">
        <div class="eliv-imp-search">
          <Search
            bind:value={ctrl.query}
            label="Filter native sessions"
            placeholder="Filter by title, prompt, branch, or ID..."
          />
        </div>
        <label class="eliv-imp-toggle" for={otherDirsId}>
          <Switch
            bind:checked={ctrl.includeOtherDirs}
            labelledby={otherDirsId}
            onchange={() => {
              if (store.importProjectId !== null) void ctrl.load(store, store.importProjectId);
            }}
          />
          <span id={otherDirsId}>Other folders</span>
        </label>
      </div>

      {#if ctrl.unimportedFiltered.length > 0}
        <div class="eliv-imp-bulk-bar">
          <Checkbox
            checked={ctrl.allSelected}
            indeterminate={ctrl.someSelected}
            onchange={() => ctrl.toggleSelectAll()}
          >
            Select all ({ctrl.unimportedFiltered.length})
          </Checkbox>
          <label
            class="eliv-imp-toggle"
            for={settledId}
            title="Import bulk sessions directly into Settled so your active rail stays focused"
          >
            <Switch bind:checked={ctrl.bulkAsSettled} labelledby={settledId} />
            <span id={settledId}>As settled</span>
          </label>
        </div>
      {/if}
    </div>

    {#if ctrl.error !== undefined}
      <Notice tone="fail" title="Import failed">{ctrl.error}</Notice>
    {/if}

    <div class="eliv-imp-list" role="list">
      {#if ctrl.loading && ctrl.sessions.length === 0}
        <div class="eliv-imp-empty">Scanning session history…</div>
      {:else if ctrl.filtered.length === 0}
        <div class="eliv-imp-empty-wrap">
          <Empty icon="download" title="No importable sessions" compact>
            {#if ctrl.query.trim() !== ''}
              No sessions match "{ctrl.query.trim()}".
            {:else if !ctrl.includeOtherDirs}
              No native sessions found for this folder. Try enabling "Other folders" to browse sessions from other
              directories.
            {:else}
              No native Claude, Codex, Antigravity, or Pi sessions were found on disk.
            {/if}
          </Empty>
        </div>
      {:else}
        {#each ctrl.filtered as item (importItemKey(item))}
          {@const key = importItemKey(item)}
          {@const busy = ctrl.importingKey === key}
          {@const resumable = canResumeProfile(item)}
          {@const resumeTip = resumeDisabledReason(item)}
          {@const imported = item.already_imported_session_id !== null}
          <div class="eliv-imp-row" role="listitem">
            <div class="eliv-imp-check">
              {#if !imported}
                <Checkbox
                  checked={ctrl.selectedKeys.has(key)}
                  label={`Select ${item.title}`}
                  onchange={() => ctrl.toggleSelect(key)}
                />
              {/if}
            </div>

            <div class="eliv-imp-main">
              <div class="eliv-imp-head">
                <span class="eliv-imp-title" title={item.title}>{item.title}</span>
                {#if item.updated_at > 0}
                  <span class="eliv-imp-time"><Time value={item.updated_at} mode="relative" tip={false} /></span>
                {/if}
              </div>

              {#if item.preview !== null}
                <div class="eliv-imp-preview" title={item.preview}>{item.preview}</div>
              {/if}

              <div class="eliv-imp-meta">
                <Tag face="mono">{item.profile_name}</Tag>
                {#if item.git_branch !== null}
                  <span class="eliv-imp-chip"><Icon name="branch" />{item.git_branch}</span>
                {/if}
                {#if item.message_count !== null}
                  <span class="eliv-imp-chip">{item.message_count} steps</span>
                {/if}
                {#if !item.matches_project && item.cwd !== null}
                  <span class="eliv-imp-chip eliv-imp-path" title={item.cwd}>
                    <Icon name="folder" />{item.cwd}
                  </span>
                {/if}
                {#if item.active_externally}
                  <span
                    class="eliv-imp-warn"
                    title="Modified within the last minute or active in an external CLI — close the external terminal before resuming"
                  >
                    <Icon name="alert" />Active externally
                  </span>
                {/if}
              </div>
            </div>

            <div class="eliv-imp-acts">
              {#if imported}
                <Tag face="ui">{item.already_imported_settled ? 'Settled' : 'In ELIV'}</Tag>
                <Button
                  variant="secondary"
                  size="sm"
                  {busy}
                  onclick={() => void ctrl.openExisting(store, item, toaster)}
                >
                  {item.already_imported_settled ? 'Reopen' : 'Open'}
                </Button>
              {:else}
                <Button
                  variant="secondary"
                  size="sm"
                  {busy}
                  onclick={() => {
                    if (store.importProjectId !== null) {
                      void ctrl.importItem(store, store.importProjectId, item, false, toaster);
                    }
                  }}
                >
                  Import
                </Button>
                <span title={resumeTip ?? 'Import and resume in live terminal'}>
                  <Button
                    variant="ghost"
                    size="sm"
                    icon="play"
                    label="Import and resume in terminal"
                    disabled={!resumable}
                    {busy}
                    onclick={() => {
                      if (store.importProjectId !== null) {
                        void ctrl.importItem(store, store.importProjectId, item, true, toaster);
                      }
                    }}
                  />
                </span>
              {/if}
            </div>
          </div>
        {/each}

        {#if hasMoreOnDisk}
          <div class="eliv-imp-more">
            <Button
              variant="ghost"
              size="sm"
              busy={ctrl.loading}
              onclick={() => {
                if (store.importProjectId !== null) void ctrl.loadAll(store, store.importProjectId);
              }}
            >
              Load all {ctrl.totalAvailable} sessions
            </Button>
          </div>
        {/if}
      {/if}
    </div>
  </div>

  {#snippet foot()}
    <span class="eliv-imp-foot-note">
      {#if hasMoreOnDisk}
        Showing {ctrl.filtered.length} of {ctrl.totalAvailable} sessions
      {:else}
        {ctrl.filtered.length} {ctrl.filtered.length === 1 ? 'session' : 'sessions'}
      {/if}
    </span>
    <Button variant="secondary" onclick={() => store.closeImportSessions()}>Close</Button>
    <Button
      variant="primary"
      disabled={ctrl.bulkTargets.length === 0 || ctrl.loading}
      busy={ctrl.bulkImporting}
      onclick={() => {
        if (store.importProjectId !== null) void ctrl.importBulk(store, store.importProjectId, toaster);
      }}
    >
      {#if ctrl.selectedItems.length > 0}
        Import selected ({ctrl.selectedItems.length})
      {:else}
        Import all ({ctrl.unimportedFiltered.length})
      {/if}
    </Button>
  {/snippet}
</Dialog>
