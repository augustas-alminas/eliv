<script lang="ts">
  import {
    Button,
    DataTable,
    Empty,
    Icon,
    Menu,
    Search,
    Segmented,
    Status,
    Tag,
    Time,
    useToaster,
  } from 'veil-ui';
  import {
    HarnessMark,
    prChecksTone,
    primaryPullRequest,
    projectsByRecentActivity,
    projectSessionCounts,
    sessionCountLabel,
    sessionStatusPresentation,
    sessionWorkLabel,
    useWorkbench,
    watchPrs,
  } from '$core';
  import DelegationsPanel from './DelegationsPanel.svelte';
  import SessionsWithPrsPanel from './SessionsWithPrsPanel.svelte';
  import {
    attentionSummary,
    OVERVIEW_SEGMENTS,
    OverviewControl,
    overviewKpis,
    sessionColumns,
    shortHookMode,
    type OverviewFilter,
  } from './overview-control.svelte';
  import './overview.css';

  const store = useWorkbench();
  const toaster = useToaster();
  const ctrl = new OverviewControl();

  const kpis = $derived(overviewKpis(store));
  const countsByProject = $derived(projectSessionCounts(store.rootSessions));
  /** The Overview shows the most recently used projects; Settings → Projects lists them all. */
  const OVERVIEW_PROJECTS = 8;
  const recentProjects = $derived(
    projectsByRecentActivity(store.projects, countsByProject).slice(0, OVERVIEW_PROJECTS),
  );

  $effect(() => watchPrs(store.api));
  const columns = $derived(sessionColumns(store));
  const allRows = $derived(ctrl.filteredSessions(store));
  const rows = $derived(allRows.slice(0, ctrl.visibleLimit));
  const hiddenCount = $derived(Math.max(0, allRows.length - ctrl.visibleLimit));
</script>

<div class="eliv-ov">
  <div class="eliv-ov-scroll">
    <div class="eliv-ov-wrap">
      <header class="eliv-ov-head">
        <div class="eliv-ov-head-copy">
          <h1 class="eliv-ov-title">Overview</h1>
        </div>
        <div class="eliv-ov-head-acts">
          <Button variant="secondary" icon="folder" onclick={() => store.openAddProject()}>Add project</Button>
          <Button variant="primary" icon="plus" onclick={() => store.openNewSession()}>New session</Button>
        </div>
      </header>

      <section class="eliv-ov-kpis" aria-label="Workspace summary">
        {#each kpis as kpi (kpi.id)}
          {@const active = kpi.filter !== 'all' && ctrl.filter === kpi.filter}
          <button
            class="eliv-ov-kpi"
            type="button"
            data-tone={kpi.tone}
            data-active={active ? '' : undefined}
            onclick={() => ctrl.toggleFilter(kpi.filter)}
          >
            <div class="eliv-ov-kpi-top">
              <span class="eliv-ov-kpi-label">{kpi.label}</span>
              <span class="eliv-ov-kpi-icon"><Icon name={kpi.icon} /></span>
            </div>
            <div class="eliv-ov-kpi-value">{kpi.value}</div>
            {#if kpi.sub !== ''}
              <div class="eliv-ov-kpi-sub">{kpi.sub}</div>
            {/if}
          </button>
        {/each}
      </section>

      {#if store.waitingSessions.length > 0}
        {@const hasWaiting = store.waitingSessions.some((s) => s.status === 'waiting')}
        <section class="eliv-ov-alert" aria-label="Needs attention">
          <header class="eliv-ov-alert-head">
            <span class="eliv-ov-alert-title">
              <Status tone={hasWaiting ? 'warn' : 'fail'} live={hasWaiting}>Needs attention</Status>
            </span>
            <span class="eliv-ov-muted">{attentionSummary(store.waitingSessions)}</span>
          </header>
          <div class="eliv-ov-alert-list">
            {#each store.waitingSessions as session (session.id)}
              <div class="eliv-ov-alert-row">
                <div class="eliv-ov-alert-copy">
                  <span class="eliv-ov-alert-name">{session.title}</span>
                  <span class="eliv-ov-muted">
                    {store.projectById.get(session.project_id)?.name ?? session.project_id}
                  </span>
                </div>
                <div class="eliv-ov-acts">
                  <Tag face="mono">{session.profile_name}</Tag>
                  <Button variant="primary" size="sm" onclick={() => store.selectSession(session.id)}>Open</Button>
                </div>
              </div>
            {/each}
          </div>
        </section>
      {/if}

      {#if store.showWorkflowsChrome}
        <section class="eliv-ov-alert" aria-label="Workflows summary">
          <header class="eliv-ov-alert-head">
            <span class="eliv-ov-alert-title">
              <Status
                tone={store.workflows.pendingApprovals.length > 0 ? 'warn' : store.workflows.status.active_runs > 0 ? 'info' : 'ok'}
                live={store.workflows.status.active_runs > 0}
              >
                Workflows
              </Status>
            </span>
            <span class="eliv-ov-muted">
              {String(store.workflows.status.active_runs)} running · {String(store.workflows.pendingApprovals.length)} waiting approval
              {store.workflows.status.spent_today_cents > 0 ? ` · $${(store.workflows.status.spent_today_cents / 100).toFixed(2)} today` : ''}
            </span>
          </header>
          <div class="eliv-ov-alert-list">
            <div class="eliv-ov-alert-row">
              <div class="eliv-ov-alert-copy">
                <span class="eliv-ov-alert-name">Agentic Workflows &amp; Actions</span>
                <span class="eliv-ov-muted">Launch on-demand actions, manage automations, or edit DAG templates.</span>
              </div>
              <div class="eliv-ov-acts">
                <Button variant="secondary" size="sm" icon="play" onclick={() => store.openWorkflows('actions')}>Run Action</Button>
                <Button variant="primary" size="sm" icon="layers" onclick={() => store.openWorkflows('studio')}>Open Studio</Button>
              </div>
            </div>
          </div>
        </section>
      {/if}

      <DelegationsPanel />

      <div class="eliv-ov-grid">
        <section class="eliv-ov-panel" aria-label="Sessions">
          <header class="eliv-ov-panel-head">
            <div class="eliv-ov-panel-title-wrap">
              <h2 class="eliv-ov-panel-title">Sessions</h2>
              <span class="eliv-ov-count">{allRows.length} of {store.rootSessions.length}</span>
            </div>
            <Segmented
              label="Session status filter"
              value={ctrl.filter}
              segments={OVERVIEW_SEGMENTS}
              onchange={(val) => {
                ctrl.filter = val as OverviewFilter;
                ctrl.visibleLimit = 40;
              }}
            />
          </header>

          <div class="eliv-ov-search-bar">
            <Search
              bind:value={ctrl.query}
              label="Filter sessions"
              placeholder="Filter by title, project, profile, or work…"
            />
          </div>

          {#if rows.length === 0}
            <div class="eliv-ov-panel-pad">
              <Empty icon="terminal" title="No matching sessions" compact>
                {store.profiles.length === 0
                  ? 'Add a CLI profile in Settings → Profiles to start sessions.'
                  : store.rootSessions.length === 0
                    ? 'Start one from a project, or with New session (Ctrl+N).'
                    : 'Try clearing the search query or switching the status filter.'}
              </Empty>
            </div>
          {:else}
            <div class="eliv-ov-table">
              <DataTable
                caption="ELIV sessions"
                {rows}
                {columns}
                rowKey={(row) => row.id}
                bind:sort={ctrl.sort}
              >
                {#snippet cell(row, column)}
                  {#if column.key === 'title'}
                    <button
                      class="eliv-ov-sess-btn"
                      type="button"
                      title={`${row.title} (${row.profile_name})`}
                      onclick={() => store.selectSession(row.id)}
                    >
                      <span class="eliv-ov-sess-mark" aria-hidden="true">
                        <HarnessMark harness={row.harness} size="sm" badge={store.profileBadges.get(row.profile_name)} />
                      </span>
                      <span class="eliv-ov-ellipsis">{row.title}</span>
                    </button>
                  {:else if column.key === 'project'}
                    {@const proj = store.projectById.get(row.project_id)?.name ?? row.project_id}
                    <span class="eliv-ov-proj" title={proj}>{proj}</span>
                  {:else if column.key === 'status'}
                    {@const info = sessionStatusPresentation(row.status, row.pty_alive)}
                    <Status tone={info.tone} live={info.live}>{info.label}</Status>
                  {:else if column.key === 'branch'}
                    {@const workLabel = sessionWorkLabel(row)}
                    {@const pr = primaryPullRequest(row)}
                    {@const hideBranch =
                      row.work === undefined &&
                      (workLabel.toLowerCase() === 'main' || workLabel.toLowerCase() === 'master' || pr !== null)}
                    {@const visibleWork = hideBranch ? '' : workLabel}
                    {#if visibleWork !== '' || pr !== null}
                      <span class="eliv-ov-work">
                        {#if visibleWork !== ''}
                          <span class="eliv-ov-branch" title={visibleWork}>
                            <Icon name="branch" />
                            <span class="eliv-ov-ellipsis">{visibleWork}</span>
                          </span>
                        {/if}
                        {#if pr !== null}
                          <a
                            class="eliv-ov-pr-chip"
                            href={pr.url}
                            target="_blank"
                            rel="noopener noreferrer"
                            title={`${pr.title} · ${pr.repo} #${String(pr.number)}`}
                          >
                            {#if pr.checks !== 'none'}
                              <span class="eliv-ov-pr-dot" data-tone={prChecksTone(pr.checks)}></span>
                            {/if}#{pr.number}
                          </a>
                        {/if}
                      </span>
                    {:else}
                      <span class="eliv-ov-muted">—</span>
                    {/if}
                  {:else if column.key === 'activity'}
                    <span class="eliv-ov-time"><Time value={row.last_activity_at} mode="relative" tip={false} /></span>
                  {:else}
                    <div class="eliv-ov-acts">
                      {#if !row.pty_alive}
                        <Button
                          variant="ghost"
                          size="sm"
                          icon="play"
                          label="Resume in terminal"
                          onclick={() => void ctrl.resume(store, row.id, toaster)}
                        />
                      {:else}
                        <Button
                          variant="ghost"
                          size="sm"
                          icon="stop"
                          label="Stop terminal"
                          onclick={() => void ctrl.stop(store, row.id, toaster)}
                        />
                      {/if}
                      <Menu
                        label={`More actions for ${row.title}`}
                        entries={ctrl.rowMenuEntries(store, row, toaster)}
                      />
                    </div>
                  {/if}
                {/snippet}
              </DataTable>
            </div>

            {#if hiddenCount > 0}
              <footer class="eliv-ov-panel-foot">
                <Button variant="secondary" size="sm" onclick={() => (ctrl.visibleLimit += 40)}>
                  Show {Math.min(40, hiddenCount)} more ({hiddenCount} remaining)
                </Button>
              </footer>
            {/if}
          {/if}
        </section>

        <aside class="eliv-ov-side" aria-label="Projects, pull requests and profiles">
          <section class="eliv-ov-panel">
            <header class="eliv-ov-panel-head">
              <div class="eliv-ov-panel-title-wrap">
                <h2 class="eliv-ov-panel-title">Projects</h2>
                <span class="eliv-ov-count">{store.projects.length}</span>
              </div>
              <Button variant="ghost" size="sm" onclick={() => store.openSettings('projects')}>
                {store.projects.length > OVERVIEW_PROJECTS ? 'All projects' : 'Manage'}
              </Button>
            </header>
            {#if store.projects.length === 0}
              <div class="eliv-ov-panel-pad">
                <Empty icon="folder" title="No projects" compact>
                  Add a folder to start sessions in it.
                  {#snippet actions()}
                    <Button variant="primary" size="sm" icon="plus" onclick={() => store.openAddProject()}>
                      Add project
                    </Button>
                  {/snippet}
                </Empty>
              </div>
            {:else}
              <ul class="eliv-ov-projects">
                {#each recentProjects as project (project.id)}
                  {@const stale = (store.projectHooks[project.id] ?? []).some((p) => p.stale)}
                  <li class="eliv-ov-project">
                    <button
                      class="eliv-ov-project-name"
                      type="button"
                      title={`${project.root_path} · settings`}
                      onclick={() => store.openSettings('projects', project.id)}
                    >
                      {project.name}
                    </button>
                    {#if stale}
                      <Status tone="warn">Sync needed</Status>
                    {/if}
                    <span class="eliv-ov-project-count">{sessionCountLabel(countsByProject.get(project.id))}</span>
                    <Button
                      variant="ghost"
                      size="sm"
                      icon="plus"
                      label={`Start a session in ${project.name}`}
                      onclick={() => store.openNewSession(project.id)}
                    />
                  </li>
                {/each}
              </ul>
            {/if}
          </section>

          <SessionsWithPrsPanel />

          <section class="eliv-ov-panel">
            <header class="eliv-ov-panel-head">
              <div class="eliv-ov-panel-title-wrap">
                <h2 class="eliv-ov-panel-title">Profiles</h2>
                <span class="eliv-ov-count">{store.profiles.length}</span>
              </div>
              <Button variant="ghost" size="sm" onclick={() => store.openSettings('profiles')}>Manage</Button>
            </header>
            {#if store.profiles.length === 0}
              <div class="eliv-ov-panel-pad">
                <Empty icon="sliders" title="No profiles" compact>
                  Add a CLI profile (Claude, Antigravity, Pi, or Shell) to start sessions.
                  {#snippet actions()}
                    <Button variant="primary" size="sm" icon="plus" onclick={() => store.openSettings('profiles')}>
                      Add profile
                    </Button>
                  {/snippet}
                </Empty>
              </div>
            {:else}
              <div class="eliv-ov-harness-list">
                {#each store.profiles as profile (profile.name)}
                  <div class="eliv-ov-harness-row">
                    <div class="eliv-ov-harness-info">
                      <HarnessMark harness={profile.harness} size="md" badge={store.profileBadges.get(profile.name)} />
                      <span class="eliv-ov-harness-name">{profile.label}</span>
                      <span class="eliv-ov-harness-mode">{shortHookMode(profile.hook_mode)}</span>
                      {#if profile.allow_delegation}
                        <Tag face="mono">delegate</Tag>
                      {/if}
                    </div>
                    {#if !profile.available}
                      <Status tone="neutral">Missing</Status>
                    {:else if profile.hook_mode === 'project_local'}
                      <Status tone="info">Per-project</Status>
                    {:else}
                      <Status tone="ok">Ready</Status>
                    {/if}
                  </div>
                {/each}
              </div>
            {/if}
          </section>
        </aside>
      </div>
    </div>
  </div>
</div>
