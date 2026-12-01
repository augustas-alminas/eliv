<script lang="ts">
  import { Icon } from 'veil-ui';
  import {
    closeWindow,
    isDesktopHost,
    isWindowMaximized,
    minimizeWindow,
    startWindowDrag,
    toggleMaximizeWindow,
    useWorkbench,
  } from '$core';
  import UpdateMenu from './UpdateMenu.svelte';
  import './titlebar.css';

  const store = useWorkbench();
  const desktop = isDesktopHost();

  let maximized = $state(false);

  const wb = $derived(store.workbenchLayout);
  const railVisible = $derived(wb.railMode !== 'closed');
  const previewVisible = $derived(wb.previewMode !== 'closed');
  const sessionVisible = $derived(wb.sessionMode !== 'closed');
  const showSessionControls = $derived(store.view === 'terminal' && store.selectedSession !== undefined);
  const railTitle = $derived(railVisible ? 'Hide sessions (Ctrl+B)' : 'Show sessions (Ctrl+B)');
  const panelTitle = $derived(previewVisible ? 'Hide panel (Ctrl+Shift+F)' : 'Show panel (Ctrl+Shift+F)');
  const activityTitle = $derived(sessionVisible ? 'Hide activity (Ctrl+Shift+I)' : 'Show activity (Ctrl+Shift+I)');

  function syncMaximized(): void {
    if (!desktop) return;
    void isWindowMaximized().then((next) => {
      maximized = next;
    });
  }

  $effect(() => {
    syncMaximized();
  });

  function onDragMouseDown(event: MouseEvent): void {
    if (!desktop || event.button !== 0 || event.target !== event.currentTarget) return;
    if (event.detail === 2) {
      void toggleMaximizeWindow().then((next) => {
        maximized = next;
      });
      return;
    }
    startWindowDrag();
  }

  function onToggleMaxClick(): void {
    void toggleMaximizeWindow().then((next) => {
      maximized = next;
    });
  }
</script>

<svelte:window onresize={syncMaximized} />

<header class="eliv-tb">
  <div class="eliv-tb-left">
    <button
      class="eliv-tb-brand"
      type="button"
      title="Overview"
      data-active={store.view === 'overview' ? '' : undefined}
      onclick={() => store.openOverview()}
    >
      <Icon name="terminal" />
      <span class="eliv-tb-brand-word">ELIV</span>
    </button>

    <button
      class="eliv-tb-icon"
      type="button"
      aria-label={railTitle}
      aria-pressed={railVisible}
      data-active={railVisible ? '' : undefined}
      title={railTitle}
      onclick={() => store.toggleRail()}
    >
      <svg class="eliv-tb-glyph" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.3" aria-hidden="true">
        <rect x="2" y="2.5" width="12" height="11" rx="1.5" />
        <path d="M5.75 2.5v11" />
      </svg>
    </button>
  </div>

  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="eliv-tb-drag" onmousedown={onDragMouseDown}></div>

  <div class="eliv-tb-right">
    <UpdateMenu hasTools={showSessionControls} />
    {#if showSessionControls}
      <div class="eliv-tb-tools">
        <button
          class="eliv-tb-icon"
          type="button"
          aria-label={panelTitle}
          aria-pressed={previewVisible}
          data-active={previewVisible ? '' : undefined}
          title={panelTitle}
          onclick={() => store.togglePreview()}
        >
          <svg
            class="eliv-tb-glyph"
            viewBox="0 0 16 16"
            fill="none"
            stroke="currentColor"
            stroke-width="1.3"
            stroke-linecap="round"
            stroke-linejoin="round"
            aria-hidden="true"
          >
            <rect x="2" y="2.5" width="12" height="11" rx="1.5" />
            <path d="M7.5 2.5v11M7.5 5.5H14" />
          </svg>
        </button>

        <button
          class="eliv-tb-icon"
          type="button"
          aria-label={activityTitle}
          aria-pressed={sessionVisible}
          data-active={sessionVisible ? '' : undefined}
          title={activityTitle}
          onclick={() => store.toggleSessionSidebar()}
        >
          <svg
            class="eliv-tb-glyph"
            viewBox="0 0 16 16"
            fill="none"
            stroke="currentColor"
            stroke-width="1.3"
            stroke-linecap="round"
            aria-hidden="true"
          >
            <path d="M3 4.25h10M3 8h7M3 11.75h8.5" />
          </svg>
        </button>
      </div>
    {/if}

    {#if desktop}
      <div class="eliv-tb-win">
        <button class="eliv-tb-win-btn" type="button" aria-label="Minimize" title="Minimize" onclick={minimizeWindow}>
          <svg class="eliv-tb-cap" viewBox="0 0 10 10" fill="none" stroke="currentColor" stroke-width="1" aria-hidden="true">
            <path d="M1 5h8" />
          </svg>
        </button>
        <button
          class="eliv-tb-win-btn"
          type="button"
          aria-label={maximized ? 'Restore' : 'Maximize'}
          title={maximized ? 'Restore' : 'Maximize'}
          onclick={onToggleMaxClick}
        >
          {#if maximized}
            <svg class="eliv-tb-cap" viewBox="0 0 10 10" fill="none" stroke="currentColor" stroke-width="1" aria-hidden="true">
              <rect x="1.5" y="3" width="5.5" height="5.5" />
              <path d="M3 3V1.5h5.5V7H7" />
            </svg>
          {:else}
            <svg class="eliv-tb-cap" viewBox="0 0 10 10" fill="none" stroke="currentColor" stroke-width="1" aria-hidden="true">
              <rect x="1.5" y="1.5" width="7" height="7" />
            </svg>
          {/if}
        </button>
        <button
          class="eliv-tb-win-btn eliv-tb-win-close"
          type="button"
          aria-label="Close to tray"
          title="Close to tray"
          onclick={closeWindow}
        >
          <svg class="eliv-tb-cap" viewBox="0 0 10 10" fill="none" stroke="currentColor" stroke-width="1" aria-hidden="true">
            <path d="M1.5 1.5l7 7M8.5 1.5l-7 7" />
          </svg>
        </button>
      </div>
    {/if}
  </div>
</header>
