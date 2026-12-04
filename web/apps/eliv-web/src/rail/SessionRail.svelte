<script lang="ts">
  import { Badge, Icon, Menu, Spinner, Status, useToaster } from 'veil-ui';
  import { desktopUpdates, filterByRailState, filterSessionsByQuery, useWorkbench, type SessionView } from '$core';
  import CacheExpiringSection from './CacheExpiringSection.svelte';
  import { RailContextControl } from './context-control.svelte';
  import DraftsSection from './DraftsSection.svelte';
  import { railCardKeys } from './rail-keys';
  import { profileMenuEntries, projectMenuEntries } from './rail-menu';
  import RailContextMenu from './RailContextMenu.svelte';
  import RailToolbar from './RailToolbar.svelte';
  import SessionCard from './SessionCard.svelte';
  import './session-rail.css';

  const store = useWorkbench();
  const toaster = useToaster();
  const ctx = new RailContextControl();
  const PAGE_SIZE = 25;
  let settledLimit = $state(PAGE_SIZE);
  let flatLimit = $state(30);
  let railSearch = $state('');
  let showEmptyProjects = $state(false);
  let projectLimits = $state<Readonly<Record<string, number>>>({});
  let nowMs = $state(Date.now());

  function projectLimitFor(projectId: string): number {
    return projectLimits[projectId] ?? PAGE_SIZE;
  }

  function showMoreProject(projectId: string): void {
    projectLimits = { ...projectLimits, [projectId]: projectLimitFor(projectId) + PAGE_SIZE };
  }

  $effect(() => {
    const timer = setInterval(() => {
      nowMs = Date.now();
    }, 15_000);
    return () => {
      clearInterval(timer);
    };
  });

  const isFlat = $derived(store.railMode === 'flat');
  const projectNameFor = (projectId: string): string | undefined => store.projectById.get(projectId)?.name;
  const expiringSessions = $derived(store.cacheWarnings.evaluate(store.rootSessions, store.profiles, nowMs));
  const expiringIds = $derived(new Set(expiringSessions.map((item) => item.session.id)));
  const searchedFlat = $derived.by(() => {
    const base =
      railSearch.trim() === ''
        ? store.flatSessions.filter((s) => !expiringIds.has(s.id))
        : store.flatSessions;
    return filterSessionsByQuery(base, projectNameFor, railSearch);
  });
  const visibleFlat = $derived(searchedFlat.slice(0, flatLimit));
  const hiddenFlatCount = $derived(Math.max(0, searchedFlat.length - flatLimit));
  const visibleGroups = $derived.by(() => {
    const q = railSearch.trim();
    const filtered =
      store.railProjectFilter === null
        ? store.projectGroups
        : store.projectGroups.filter((g) => g.project.id === store.railProjectFilter);
    const base =
      q === '' && expiringIds.size > 0
        ? filtered.map((g) => ({
            project: g.project,
            sessions: g.sessions.filter((s) => !expiringIds.has(s.id)),
          }))
        : filtered;
    if (q === '' && store.railStateFilter === null) return base;
    return base
      .map((g) => ({
        project: g.project,
        sessions: filterSessionsByQuery(g.sessions, projectNameFor, q),
      }))
      .filter((g) => g.sessions.length > 0 || (q !== '' && g.project.name.toLowerCase().includes(q.toLowerCase())));
  });

  $effect(() => {
    store.cacheWarnings.notifyNewExpiring(expiringSessions, projectNameFor, (id) => {
      store.selectSession(id);
    });
  });
  const activeGroups = $derived(visibleGroups.filter((g) => g.sessions.length > 0));
  const emptyGroups = $derived(visibleGroups.filter((g) => g.sessions.length === 0));
  const collapseEmptyGroups = $derived(
    railSearch.trim() === '' &&
      store.railProjectFilter === null &&
      emptyGroups.length > 0 &&
      (activeGroups.length > 0 || emptyGroups.length > 5),
  );
  const shownGroups = $derived(
    collapseEmptyGroups && !showEmptyProjects ? activeGroups : visibleGroups,
  );
  const waitingTotal = $derived(store.waitingSessions.length + store.workflows.pendingApprovals.length);
  const waitingLabel = $derived.by(() => {
    const hasWaiting = store.waitingSessions.some((s) => s.status === 'waiting') || store.workflows.pendingApprovals.length > 0;
    const hasError = store.waitingSessions.some((s) => s.status === 'error');
    if (hasWaiting && hasError) return 'Needs attention';
    return hasError ? 'Errors' : 'Waiting';
  });
  const waitingTone = $derived(
    store.waitingSessions.some((s) => s.status === 'waiting') || store.workflows.pendingApprovals.length > 0
      ? 'warn'
      : 'fail',
  );
  const settledSessions = $derived(filterByRailState(store.settledSessions, store.railStateFilter));
  const visibleSettled = $derived(settledSessions.slice(0, settledLimit));
  const hiddenSettledCount = $derived(Math.max(0, settledSessions.length - settledLimit));
  const showWorkingDrawer = $derived(store.workingSessions.length > 0);
  const hasDock = $derived(showWorkingDrawer || settledSessions.length > 0);

  const activeMenuSessionId = $derived(ctx.active?.sessionId ?? null);

  function openContext(event: MouseEvent, session: SessionView, beginRename: () => void): void {
    ctx.open(event, store, session, toaster, beginRename);
  }

  function openMenu(anchor: HTMLElement, session: SessionView, beginRename: () => void): void {
    ctx.openAt(anchor, store, session, toaster, beginRename);
  }
</script>

<aside class="eliv-rail" aria-label="Sessions" {@attach railCardKeys}>
  <RailToolbar bind:search={railSearch} onFilterChange={() => (flatLimit = 30)} />

  <div class="eliv-rail-body">
    {#if waitingTotal > 0}
      <section class="eliv-rail-split" aria-label="Waiting sessions and approvals">
        <button
          class="eliv-rail-split-head"
          type="button"
          aria-expanded={store.waitingOpen}
          onclick={() => (store.waitingOpen = !store.waitingOpen)}
        >
          <span class="eliv-rail-split-title">
            <span class="eliv-rail-split-dot" data-tone={waitingTone}></span>
            {waitingLabel}
          </span>
          <Badge value={waitingTotal} tone="accent" />
        </button>
        <div class="eliv-rail-collapse" data-closed={store.waitingOpen ? undefined : ''} inert={!store.waitingOpen}>
          <div class="eliv-rail-collapse-inner">
            <div class="eliv-rail-split-list">
              {#each store.workflows.pendingApprovals as appr (appr.id)}
                <button
                  type="button"
                  class="eliv-rail-foot-btn"
                  style:justify-content="space-between"
                  onclick={() => store.workflows.openApprovalDrawer(appr.id)}
                >
                  <span style:display="inline-flex" style:align-items="center" style:gap="6px" style:min-width="0">
                    <Icon name="shield" />
                    <span style:overflow="hidden" style:text-overflow="ellipsis" style:white-space="nowrap">{appr.title}</span>
                  </span>
                  <Badge value="Approve" tone="accent" />
                </button>
              {/each}
              {#each store.waitingSessions as session (session.id)}
                <SessionCard
                  {session}
                  {nowMs}
                  flat={isFlat}
                  selected={store.view === 'terminal' && store.selectedSessionId === session.id}
                  menuOpen={activeMenuSessionId === session.id}
                  projectName={store.projectById.get(session.project_id)?.name}
                  childrenRuns={store.childrenByParent.get(session.id) ?? []}
                  oncontext={openContext}
                  onopenmenu={openMenu}
                />
              {/each}
            </div>
          </div>
        </div>
      </section>
    {/if}

    <CacheExpiringSection items={expiringSessions} flat={isFlat} {nowMs} {activeMenuSessionId} oncontext={openContext} onopenmenu={openMenu} />
    <DraftsSection search={railSearch} {nowMs} />

    <section class="eliv-rail-projects" aria-label={isFlat ? 'Sessions list' : 'Projects'}>
      {#if store.projects.length === 0 && !store.loading}
        <div class="eliv-rail-empty">No projects registered</div>
      {:else if isFlat}
        {#if visibleFlat.length === 0}
          <div class="eliv-rail-empty">{railSearch.trim() === '' && store.railStateFilter === null ? 'No active sessions' : 'No matching sessions'}</div>
        {:else}
          <div class="eliv-rail-flat-list">
            {#each visibleFlat as session (session.id)}
              <SessionCard
                {session}
                {nowMs}
                flat
                selected={store.view === 'terminal' && store.selectedSessionId === session.id}
                menuOpen={activeMenuSessionId === session.id}
                projectName={store.projectById.get(session.project_id)?.name}
                childrenRuns={store.childrenByParent.get(session.id) ?? []}
                oncontext={openContext}
                onopenmenu={openMenu}
              />
            {/each}
            {#if hiddenFlatCount > 0}
              <button class="eliv-rail-more" type="button" onclick={() => (flatLimit += 30)}>
                Show {Math.min(30, hiddenFlatCount)} more ({hiddenFlatCount} remaining)
              </button>
            {/if}
          </div>
        {/if}
      {:else}
        {#each shownGroups as group (group.project.id)}
          {@const collapsed = store.collapsedProjects.has(group.project.id)}
          <div class="eliv-rail-group">
            <div class="eliv-rail-group-head">
              <button
                class="eliv-rail-group-toggle"
                type="button"
                aria-expanded={!collapsed}
                title={group.project.root_path}
                onclick={() => store.toggleProject(group.project.id)}
              >
                <span class="eliv-rail-chev" data-collapsed={collapsed ? '' : undefined}
                  ><Icon name="chevron-down" /></span
                >
                <Icon name="folder" />
                <span class="eliv-rail-group-name">{group.project.name}</span>
                {#if collapsed && group.sessions.length > 0}
                  <span class="eliv-rail-group-count">{group.sessions.length}</span>
                {/if}
              </button>
              <div class="eliv-rail-group-acts">
                <Menu
                  icon="plus"
                  label={`Start session in ${group.project.name}`}
                  entries={profileMenuEntries(store, group.project.id, toaster)}
                />
                <Menu
                  icon="more"
                  label={`Options for ${group.project.name}`}
                  entries={projectMenuEntries(store, group.project)}
                />
              </div>
            </div>

            <div class="eliv-rail-collapse" data-closed={collapsed ? '' : undefined} inert={collapsed}>
              <div class="eliv-rail-collapse-inner">
                <div class="eliv-rail-nested">
                  {#if group.sessions.length === 0}
                    <div class="eliv-rail-empty-group">No idle sessions</div>
                  {:else}
                    {@const limit = projectLimitFor(group.project.id)}
                    {@const visibleGroup = group.sessions.slice(0, limit)}
                    {@const hiddenGroup = Math.max(0, group.sessions.length - limit)}
                    {#each visibleGroup as session (session.id)}
                      <SessionCard
                        {session}
                        {nowMs}
                        selected={store.view === 'terminal' && store.selectedSessionId === session.id}
                        menuOpen={activeMenuSessionId === session.id}
                        childrenRuns={store.childrenByParent.get(session.id) ?? []}
                        oncontext={openContext}
                        onopenmenu={openMenu}
                      />
                    {/each}
                    {#if hiddenGroup > 0}
                      <button
                        class="eliv-rail-more"
                        type="button"
                        onclick={() => showMoreProject(group.project.id)}
                      >
                        Show {Math.min(PAGE_SIZE, hiddenGroup)} more ({hiddenGroup} remaining)
                      </button>
                    {/if}
                  {/if}
                </div>
              </div>
            </div>
          </div>
        {/each}
        {#if collapseEmptyGroups}
          <button
            class="eliv-rail-more"
            type="button"
            onclick={() => (showEmptyProjects = !showEmptyProjects)}
          >
            {showEmptyProjects
              ? 'Hide empty projects'
              : `Show ${String(emptyGroups.length)} empty ${emptyGroups.length === 1 ? 'project' : 'projects'}`}
          </button>
        {/if}
      {/if}
    </section>
  </div>

  {#if hasDock}
    <div class="eliv-rail-dock">
      {#if showWorkingDrawer}
        <section class="eliv-rail-drawer" aria-label="Working sessions">
          <button
            class="eliv-rail-drawer-toggle"
            type="button"
            aria-expanded={store.workingOpen}
            onclick={() => (store.workingOpen = !store.workingOpen)}
          >
            <span class="eliv-rail-drawer-label">
              <span class="eliv-rail-chev" data-collapsed={store.workingOpen ? undefined : ''}
                ><Icon name="chevron-down" /></span
              >
              <Spinner size="sm" tone="info" />
              Working
            </span>
            <Badge value={store.workingSessions.length} />
          </button>
          <div class="eliv-rail-collapse" data-closed={store.workingOpen ? undefined : ''} inert={!store.workingOpen}>
            <div class="eliv-rail-collapse-inner">
              <div class="eliv-rail-drawer-list">
                {#each store.workingSessions as session (session.id)}
                  <SessionCard
                    {session}
                    {nowMs}
                    flat={isFlat}
                    selected={store.view === 'terminal' && store.selectedSessionId === session.id}
                    menuOpen={activeMenuSessionId === session.id}
                    projectName={store.projectById.get(session.project_id)?.name}
                    childrenRuns={store.childrenByParent.get(session.id) ?? []}
                    oncontext={openContext}
                    onopenmenu={openMenu}
                  />
                {/each}
              </div>
            </div>
          </div>
        </section>
      {/if}

      {#if settledSessions.length > 0}
        <section class="eliv-rail-drawer" aria-label="Settled sessions">
          <button
            class="eliv-rail-drawer-toggle"
            type="button"
            aria-expanded={store.settledOpen}
            onclick={() => (store.settledOpen = !store.settledOpen)}
          >
            <span class="eliv-rail-drawer-label">
              <span class="eliv-rail-chev" data-collapsed={store.settledOpen ? undefined : ''}
                ><Icon name="chevron-down" /></span
              >
              Settled
            </span>
            <Badge value={settledSessions.length} />
          </button>
          <div class="eliv-rail-collapse" data-closed={store.settledOpen ? undefined : ''} inert={!store.settledOpen}>
            <div class="eliv-rail-collapse-inner">
              <div class="eliv-rail-drawer-list">
                {#each visibleSettled as session (session.id)}
                  <SessionCard
                    {session}
                    {nowMs}
                    compact
                    selected={store.view === 'terminal' && store.selectedSessionId === session.id}
                    menuOpen={activeMenuSessionId === session.id}
                    projectName={store.projectById.get(session.project_id)?.name}
                    childrenRuns={store.childrenByParent.get(session.id) ?? []}
                    oncontext={openContext}
                    onopenmenu={openMenu}
                  />
                {/each}
                {#if hiddenSettledCount > 0}
                  <button class="eliv-rail-more" type="button" onclick={() => (settledLimit += 25)}>
                    Show {Math.min(25, hiddenSettledCount)} more ({hiddenSettledCount} remaining)
                  </button>
                {/if}
              </div>
            </div>
          </div>
        </section>
      {/if}
    </div>
  {/if}

  <footer class="eliv-rail-foot">
    {#if desktopUpdates.isApplying || (!store.connected && !store.loading)}
      <div class="eliv-rail-foot-status">
        <Status tone={desktopUpdates.isApplying ? 'info' : 'warn'}>{desktopUpdates.isApplying ? 'Restarting to update…' : 'Reconnecting…'}</Status>
      </div>
    {/if}
    {#if store.showWorkflowsChrome}
      <button
        class="eliv-rail-foot-btn"
        type="button"
        data-active={store.view === 'workflows' ? '' : undefined}
        onclick={() => store.openWorkflows('actions')}
      >
        <Icon name="layers" />
        <span>Workflows</span>
        {#if store.workflows.pendingApprovals.length > 0}
          <Badge value={store.workflows.pendingApprovals.length} tone="accent" />
        {/if}
      </button>
    {/if}
    <button
      class="eliv-rail-foot-btn"
      type="button"
      data-active={store.view === 'settings' ? '' : undefined}
      onclick={() => store.openSettings()}
    >
      <Icon name="sliders" />
      <span>Settings</span>
    </button>
  </footer>
</aside>

<RailContextMenu {ctx} />
