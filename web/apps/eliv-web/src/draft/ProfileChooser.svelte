<script lang="ts">
  import { Button, Icon, Popover } from 'veil-ui';
  import { EFFORT_CHOICES, HarnessMark, useWorkbench, type ModelChoice } from '$core';
  import type { DraftControl } from './draft-control.svelte';
  import './draft-choosers.css';

  let { ctrl }: { ctrl: DraftControl } = $props();

  const store = useWorkbench();
  const drafts = store.drafts;
  let query = $state('');

  /** The profile's models matching the search, with what was typed offered as a model of its own. */
  const models = $derived.by((): readonly ModelChoice[] => {
    const typed = query.trim();
    const needle = typed.toLowerCase();
    if (needle === '') return ctrl.models;
    const matched = ctrl.models.filter(
      (m) =>
        m.label.toLowerCase().includes(needle) ||
        m.value.toLowerCase().includes(needle) ||
        (m.detail?.toLowerCase().includes(needle) ?? false),
    );
    if (ctrl.models.some((m) => m.value.toLowerCase() === needle)) return matched;
    return [...matched, { value: typed, label: typed, detail: 'Custom model' }];
  });

  function done(close: () => void): void {
    query = '';
    close();
    drafts.focusSeq += 1;
  }

  function onModelKey(event: KeyboardEvent, close: () => void): void {
    if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
      event.preventDefault();
      if (models.length === 0) return;
      const at = Math.max(
        0,
        models.findIndex((m) => m.value === ctrl.working.model),
      );
      const next = models[(at + (event.key === 'ArrowDown' ? 1 : -1) + models.length) % models.length];
      if (next !== undefined) drafts.edit({ model: next.value });
    } else if (event.key === 'Enter') {
      event.preventDefault();
      // A search that leaves the chosen model out of the list picks its first match.
      const first = models[0];
      const chosenListed = models.some((m) => m.value === ctrl.working.model);
      if (query.trim() !== '' && first !== undefined && !chosenListed) drafts.edit({ model: first.value });
      done(close);
    }
  }
</script>

<span class="eliv-dr-pick eliv-dr-pick-profile" data-effort={ctrl.canChooseEffort ? '' : undefined}>
  <Popover
    label={ctrl.profileLabel}
    variant="ghost"
    size="sm"
    align="end"
    onopen={() => {
      query = '';
    }}
  >
    {#snippet leading()}
      {#if ctrl.profile !== undefined}
        <HarnessMark
          harness={ctrl.profile.harness}
          size="sm"
          badge={store.profileBadges.get(ctrl.profile.name)}
        />
      {:else}
        <Icon name="cpu" />
      {/if}
    {/snippet}
    {#snippet children(close)}
      <div class="eliv-dr-prof" data-effort={ctrl.canChooseEffort ? '' : undefined}>
        <div class="eliv-dr-prof-rail" role="radiogroup" aria-label="Harness profile">
          {#each store.profiles as profile (profile.name)}
            {@const chosen = profile.name === ctrl.working.profile}
            {@const ready = ctrl.project !== undefined && store.isProfileReadyForProject(ctrl.project.id, profile)}
            <button
              type="button"
              role="radio"
              aria-checked={chosen}
              class="eliv-dr-prof-btn"
              data-selected={chosen ? '' : undefined}
              disabled={!profile.available}
              title={`${profile.label} (${profile.name})${!profile.available ? ' — not installed' : ready ? '' : ' — hooks required'}`}
              onclick={() => {
                query = '';
                drafts.setProfile(store, profile.name);
              }}
            >
              <HarnessMark harness={profile.harness} size="lg" badge={store.profileBadges.get(profile.name)} />
              {#if profile.available && !ready}
                <span class="eliv-dr-prof-warn" aria-hidden="true"></span>
              {/if}
            </button>
          {/each}
        </div>

        <div class="eliv-dr-prof-main">
          {#if ctrl.profile === undefined}
            <div class="eliv-dr-prof-note">
              <div class="eliv-dr-prof-note-title">No profile chosen</div>
              <p>Pick a harness on the left.</p>
            </div>
          {:else if !ctrl.ready}
            <div class="eliv-dr-prof-note">
              <div class="eliv-dr-prof-note-title">{ctrl.profile.label} is not ready here</div>
              <p>Enable its hooks for this project first.</p>
              {#if ctrl.notice?.action !== undefined}
                <Button variant="secondary" size="sm" icon="sliders" onclick={ctrl.notice.action.act}>
                  {ctrl.notice.action.label}
                </Button>
              {/if}
            </div>
          {:else if !ctrl.takesPrompt}
            <div class="eliv-dr-prof-note">
              <div class="eliv-dr-prof-note-title">{ctrl.profile.label}</div>
              <p>A plain terminal. It takes no prompt and no model.</p>
            </div>
          {:else}
            <div class="eliv-dr-pop-search">
              <Icon name="search" />
              <input
                class="eliv-dr-pop-input"
                type="search"
                bind:value={query}
                placeholder={`Search or type a ${ctrl.profile.label} model…`}
                aria-label="Search or type a model"
                onkeydown={(event) => onModelKey(event, close)}
              />
            </div>
            <div class="eliv-dr-pop-list" role="listbox" aria-label="Models">
              {#each models as choice (choice.value)}
                {@const chosen = choice.value === ctrl.working.model}
                <button
                  type="button"
                  role="option"
                  aria-selected={chosen}
                  class="eliv-dr-pop-row"
                  data-active={chosen ? '' : undefined}
                  onclick={() => {
                    drafts.edit({ model: choice.value });
                    if (!ctrl.canChooseEffort) done(close);
                  }}
                  ondblclick={() => done(close)}
                >
                  <span class="eliv-dr-pop-name">{choice.label}</span>
                  {#if choice.detail !== null}
                    <span class="eliv-dr-pop-detail">{choice.detail}</span>
                  {/if}
                  {#if chosen}
                    <span class="eliv-dr-pop-check"><Icon name="check" /></span>
                  {/if}
                </button>
              {/each}
            </div>
          {/if}
        </div>

        {#if ctrl.canChooseEffort}
          <div class="eliv-dr-prof-effort" role="radiogroup" aria-label="Reasoning effort">
            <div class="eliv-dr-prof-head">Reasoning</div>
            {#each EFFORT_CHOICES as option (option.value)}
              {@const chosen = option.value === ctrl.working.effort}
              <button
                type="button"
                role="radio"
                aria-checked={chosen}
                class="eliv-dr-pop-row"
                data-active={chosen ? '' : undefined}
                onclick={() => drafts.edit({ effort: option.value })}
              >
                <span class="eliv-dr-pop-name">{option.label}</span>
                {#if chosen}
                  <span class="eliv-dr-pop-check"><Icon name="check" /></span>
                {/if}
              </button>
            {/each}
          </div>
        {/if}
      </div>
    {/snippet}
  </Popover>
</span>
