<script lang="ts">
  import { HoverCardHost, Register, Theme, Toasts } from 'veil-ui';
  import {
    desktopUpdates,
    installBrowserFileDropGuard,
    isDesktopHost,
    isStandaloneDisplayMode,
    provideWorkbench,
    shouldGuardStandaloneShortcut,
    trackPointerHeld,
    WorkbenchStore,
  } from '$core';
  import {
    AddProjectDialog,
    DeleteParentDialog,
    ImportSessionDialog,
    ProfileUpdateDialog,
    SettleParentDialog,
  } from '../dialogs';
  import { DraftPane } from '../draft';
  import { OverviewPane } from '../overview';
  import { PreviewPane } from '../preview';
  import { SessionRail } from '../rail';
  import { SearchPane } from '../search';
  import { SessionSidebar } from '../session';
  import { SettingsPane } from '../settings';
  import { TerminalInstance, TerminalPane } from '../terminal';
  import { TranscriptView } from '../transcript';
  import TitleBar from './TitleBar.svelte';
  import RailFooter from './RailFooter.svelte';
  import WorkbenchPalette from './WorkbenchPalette.svelte';
  import './workbench.css';

  type WorkflowsModule = typeof import('../workflows');
  let workflowsModPromise = $state<Promise<WorkflowsModule> | null>(null);

  function ensureWorkflowsModule(): Promise<WorkflowsModule> {
    if (workflowsModPromise === null) {
      workflowsModPromise = import('../workflows');
    }
    return workflowsModPromise;
  }

  const initialTheme = document.documentElement.dataset['theme'];
  const initialRegister = document.documentElement.dataset['register'];
  const theme = new Theme(document.documentElement, undefined);
  const register = new Register(document.documentElement, undefined);
  const store = provideWorkbench(new WorkbenchStore());
  if (initialTheme === 'light' || initialTheme === 'dark') store.termPrefs.theme = initialTheme;
  if (initialRegister === 'grid' || initialRegister === 'studio' || initialRegister === 'terminal') {
    store.termPrefs.register = initialRegister;
  }

  $effect(() => {
    theme.set(store.termPrefs.theme);
  });
  $effect(() => {
    register.set(store.termPrefs.register);
  });
  $effect(() => store.start());
  $effect(() => trackPointerHeld(globalThis, document.documentElement));
  $effect(() => installBrowserFileDropGuard(globalThis));
  $effect(() =>
    desktopUpdates.startBackgroundPolling({
      getAutoDownload: () => store.termPrefs.autoDownloadUpdates,
      onOpenSettings: () => {
        store.openSettings('general');
      },
    }),
  );

  $effect(() => {
    if (store.view === 'workflows' || store.workflows.activeApprovalId !== null) {
      void ensureWorkflowsModule();
    }
  });

  let viewportWidth = $state(globalThis.innerWidth);
  $effect(() => {
    store.setViewportWidth(viewportWidth);
  });

  const wb = $derived(store.workbenchLayout);
  const hasSheet = $derived(wb.railMode === 'sheet' || wb.previewMode === 'sheet' || wb.sessionMode === 'sheet');
  const gridColumns = $derived(
    `${String(wb.left)}px 0 minmax(0, 1fr) 0 ${String(wb.right)}px 0 ${String(wb.session)}px`,
  );

  function onGlobalKey(event: KeyboardEvent): void {
    if (event.key === 'Escape' && hasSheet && !event.defaultPrevented) {
      event.preventDefault();
      store.dismissSheet();
      return;
    }
    const mod = event.ctrlKey || event.metaKey;
    const key = event.key.toLowerCase();
    if (mod && !event.altKey && !event.shiftKey && key === 'b') {
      event.preventDefault();
      store.toggleRail();
      return;
    }
    if (mod && !event.altKey && !event.shiftKey && key === 'n') {
      event.preventDefault();
      store.openNewSession();
      return;
    }
    if (mod && event.shiftKey && !event.altKey && key === 'a') {
      event.preventDefault();
      store.openWorkflows('actions');
      return;
    }
    if (mod && !event.altKey && !event.shiftKey && event.code === 'Backquote' && store.view === 'terminal') {
      event.preventDefault();
      void store.openSideTerminal();
      return;
    }
    if (mod && event.shiftKey && !event.altKey && store.view === 'terminal') {
      if (key === 'f') {
        event.preventDefault();
        store.togglePreview();
        return;
      }
      if (key === 'i') {
        event.preventDefault();
        store.toggleSessionSidebar();
        return;
      }
    }
    if (!event.defaultPrevented && shouldGuardStandaloneShortcut(event, isStandaloneDisplayMode() || isDesktopHost())) {
      event.preventDefault();
    }
  }
</script>

<svelte:window bind:innerWidth={viewportWidth} onkeydown={onGlobalKey} />

<Toasts>
  <HoverCardHost>
    <div class="eliv-shell">
      <TitleBar />
      <div
        class="eliv-wb"
        data-resizing={store.resizing ? '' : undefined}
        style:grid-template-columns={gridColumns}
      >
        <div
          class="eliv-wb-slot eliv-wb-rail"
          data-closed={wb.railMode === 'closed' ? '' : undefined}
          data-sheet={wb.railMode === 'sheet' ? 'left' : undefined}
          style:--eliv-sheet-w={`${String(wb.railSheetWidth)}px`}
          inert={wb.railMode === 'closed'}
        >
          <div class="eliv-wb-rail-body">
            {#if store.view === 'workflows' && workflowsModPromise !== null}
              {#await workflowsModPromise}
                <SessionRail />
              {:then wfMod}
                <wfMod.WorkflowsRail />
              {/await}
            {:else}
              <SessionRail />
            {/if}
          </div>
          <RailFooter />
        </div>

        <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
        <div
          class="eliv-wb-handle eliv-wb-handle-rail"
          data-hidden={wb.railMode === 'dock' ? undefined : ''}
          role="separator"
          aria-orientation="vertical"
          aria-label="Resize sessions rail"
          onpointerdown={(event) => store.startResizeRail(event)}
        ></div>

        <div class="eliv-wb-center">
          {#if store.view === 'overview'}
            <OverviewPane />
          {:else if store.view === 'settings'}
            <SettingsPane />
          {:else if store.view === 'search'}
            <SearchPane />
          {:else if store.view === 'draft'}
            <DraftPane />
          {:else if store.view === 'workflows' && workflowsModPromise !== null}
            {#await workflowsModPromise then wfMod}
              <wfMod.WorkflowsWorkspace />
            {/await}
          {/if}
          <TerminalPane visible={store.view === 'terminal'}>
            {#snippet transcript()}
              <TranscriptView />
            {/snippet}
          </TerminalPane>
        </div>

        <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
        <div
          class="eliv-wb-handle eliv-wb-handle-preview"
          data-hidden={wb.previewMode === 'dock' ? undefined : ''}
          role="separator"
          aria-orientation="vertical"
          aria-label="Resize panel"
          onpointerdown={(event) => store.startResizePreview(event)}
        ></div>

        <div
          class="eliv-wb-slot eliv-wb-preview"
          data-closed={wb.previewMode === 'closed' ? '' : undefined}
          data-sheet={wb.previewMode === 'sheet' ? 'right' : undefined}
          style:--eliv-sheet-w={`${String(wb.previewSheetWidth)}px`}
          inert={wb.previewMode === 'closed'}
        >
          <PreviewPane>
            {#snippet terminalTab(ptyId, active, ownerSessionId)}
              <TerminalInstance sessionId={ptyId} {active} harness="shell" linkSessionId={ownerSessionId} />
            {/snippet}
          </PreviewPane>
        </div>

        <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
        <div
          class="eliv-wb-handle eliv-wb-handle-session"
          data-hidden={wb.sessionMode === 'dock' ? undefined : ''}
          role="separator"
          aria-orientation="vertical"
          aria-label="Resize activity"
          onpointerdown={(event) => store.startResizeSession(event)}
        ></div>

        <div
          class="eliv-wb-slot eliv-wb-session"
          data-closed={wb.sessionMode === 'closed' ? '' : undefined}
          data-sheet={wb.sessionMode === 'sheet' ? 'right' : undefined}
          style:--eliv-sheet-w={`${String(wb.sessionSheetWidth)}px`}
          inert={wb.sessionMode === 'closed'}
        >
          <SessionSidebar visible={wb.sessionMode !== 'closed'} />
        </div>

        {#if hasSheet}
          <button
            type="button"
            class="eliv-wb-scrim"
            aria-label="Close overlay panel"
            onclick={() => store.dismissSheet()}
          ></button>
        {/if}
      </div>
    </div>

    <AddProjectDialog />
    <ImportSessionDialog />
    <ProfileUpdateDialog>
      {#snippet terminal(ptyId)}
        <TerminalInstance sessionId={ptyId} active={true} harness="shell" renderer="dom" ephemeral />
      {/snippet}
    </ProfileUpdateDialog>
    <SettleParentDialog />
    <DeleteParentDialog />
    {#if store.workflows.activeApprovalId !== null && workflowsModPromise !== null}
      {#await workflowsModPromise then wfMod}
        <wfMod.ApprovalDrawer />
      {/await}
    {/if}
    <WorkbenchPalette />
  </HoverCardHost>
</Toasts>
