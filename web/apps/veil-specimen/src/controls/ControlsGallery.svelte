<script lang="ts">
  import {
    ActivityRail,
    Badge,
    Button,
    Checkbox,
    ContextMenu,
    ContextMenuControl,
    Field,
    Group,
    Input,
    ListItem,
    NavItem,
    NavList,
    Notice,
    NumberInput,
    Page,
    PageHead,
    Popover,
    Search,
    SectionTitle,
    Segmented,
    Select,
    Switch,
    Tag,
    Textarea,
    useToaster,
    type MenuEntry,
  } from 'veil-ui';
  import { GRAPH_TONES, toneDotVar } from 'veil-graph';
  import {
    DENSITY_SEGMENTS,
    FILTER_SEGMENTS,
    LIST_RECORDS,
    RAIL_ITEMS,
    RUNNER_OPTIONS,
  } from './gallery-fixtures';
  import './controls-gallery.css';

  const toaster = useToaster();
  const ctx = new ContextMenuControl();

  let density = $state<'md' | 'sm' | 'xs'>('sm');
  let textValue = $state('owner/eliv');
  let monoValue = $state('cargo test --workspace');
  let selectValue = $state('direct_api');
  let numberValue = $state(120);
  let areaValue = $state('Review changed files and verify tests pass.');
  let checkA = $state(true);
  let checkB = $state(false);
  let switchA = $state(true);
  let segValue = $state('all');
  let searchValue = $state('');
  let activeNav = $state('studio');
  let activeList = $state('pr-review');
  let railSide = $state<'left' | 'right'>('left');
  let railActive = $state<string | null>('templates');
  let railWidth = $state(240);
  let showGridOpt = $state(true);

  function sampleMenuEntries(): readonly MenuEntry[] {
    return [
      { label: 'Duplicate item', icon: 'copy', shortcut: 'Ctrl+D', act: () => toaster.show('Duplicated item') },
      { label: 'Rename', icon: 'file', shortcut: 'F2', act: () => toaster.show('Rename requested') },
      'separator',
      {
        label: 'Snap to grid',
        checked: showGridOpt,
        act: () => {
          showGridOpt = !showGridOpt;
        },
      },
      { label: 'Unavailable act', disabled: true, act: () => {} },
      'separator',
      {
        label: 'Delete item',
        icon: 'trash',
        danger: true,
        shortcut: 'Del',
        act: () => toaster.show('Delete item clicked'),
      },
    ];
  }
</script>

<Page width="wide">
  <PageHead title="Veil UI extensions" desc="Compact controls, button nav items, context menus, and activity rails.">
    {#snippet actions()}
      <Segmented bind:value={density} segments={DENSITY_SEGMENTS} label="Control density" size="sm" />
    {/snippet}
  </PageHead>

  <section class="sp-section">
    <SectionTitle title="Form controls" />
    <div class="sp-two-col">
      <Group title={`Interactive (${density === 'xs' ? 'canvas 24px' : density === 'sm' ? 'compact 28px' : 'default 32px'})`}>
        <div class="sp-form-grid">
          <Field label="Repository">
            {#snippet children(wiring)}
              <Input {wiring} size={density} bind:value={textValue} placeholder="owner/repo" />
            {/snippet}
          </Field>
          <Field label="Command (mono)">
            {#snippet children(wiring)}
              <Input {wiring} size={density} mono bind:value={monoValue} />
            {/snippet}
          </Field>
          <Field label="Runner">
            {#snippet children(wiring)}
              <Select {wiring} size={density} options={RUNNER_OPTIONS} bind:value={selectValue} />
            {/snippet}
          </Field>
          <Field label="Poll interval">
            {#snippet children(wiring)}
              <NumberInput {wiring} size={density} full min={15} max={600} step={15} unit="s" bind:value={numberValue} />
            {/snippet}
          </Field>
          <Field label="Instructions">
            {#snippet children(wiring)}
              <Textarea {wiring} size={density} rows={3} bind:value={areaValue} />
            {/snippet}
          </Field>
          <div class="sp-check-row">
            <Checkbox size={density} bind:checked={checkA}>Require approval gate</Checkbox>
            <Checkbox size={density} bind:checked={checkB}>Agent-callable</Checkbox>
            <label class="sp-switch-lbl"
              ><Switch size={density === 'md' ? 'md' : 'sm'} label="Enabled" bind:checked={switchA} /><span
                >Enabled</span
              ></label
            >
          </div>
          <Segmented bind:value={segValue} segments={FILTER_SEGMENTS} label="Status filter" size={density === 'md' ? 'md' : 'sm'} full />
          <Search bind:value={searchValue} size={density === 'md' ? 'md' : 'sm'} label="Search items" placeholder="Filter records…" />
          <div class="sp-quiet-bar">
            <Search bind:value={searchValue} quiet label="Search sidebar" placeholder="Search" />
            <Popover label="Filter" icon="filter" words={false} variant="ghost" size="sm" align="end">
              {#snippet children(close)}
                <div class="sp-filter-pop">
                  {#each FILTER_SEGMENTS as seg (seg.value)}
                    <button
                      type="button"
                      class="sp-filter-row"
                      data-active={segValue === seg.value ? '' : undefined}
                      onclick={() => {
                        segValue = seg.value;
                        close();
                      }}
                    >
                      <span>{seg.label}</span>
                    </button>
                  {/each}
                </div>
              {/snippet}
            </Popover>
          </div>
        </div>
      </Group>

      <Group title="States (invalid, read-only, disabled)">
        <div class="sp-form-grid">
          <Field label="Invalid input" error="Enter owner/repo format.">
            {#snippet children(wiring)}
              <Input {wiring} size={density} value="bad value" />
            {/snippet}
          </Field>
          <Field label="Read-only value">
            {#snippet children(wiring)}
              <Input {wiring} size={density} readonly value="sha256:9595ed0" mono />
            {/snippet}
          </Field>
          <Field label="Disabled select">
            {#snippet children(wiring)}
              <Select {wiring} size={density} disabled options={RUNNER_OPTIONS} value="direct_api" />
            {/snippet}
          </Field>
          <Field label="Disabled number">
            {#snippet children(wiring)}
              <NumberInput {wiring} size={density} disabled value={30} unit="s" />
            {/snippet}
          </Field>
          <div class="sp-check-row">
            <Checkbox size={density} disabled checked>Locked checked</Checkbox>
            <Checkbox size={density} disabled>Locked unchecked</Checkbox>
          </div>
          <Notice tone="info" title="Field focus rule">
            Focus colors the bottom edge only; no outer halo or second box.
          </Notice>
        </div>
      </Group>
    </div>
  </section>

  <section class="sp-section">
    <SectionTitle title="Unified selection: NavItem (button mode) & ListItem (dense)" />
    <div class="sp-two-col">
      <Group title="Sidebar navigation (button-backed NavItem)">
        <div class="sp-nav-box">
          <NavList label="Workflows">
            <NavItem icon="play" current={activeNav === 'actions'} onclick={() => (activeNav = 'actions')}>
              Run Action
            </NavItem>
            <NavItem icon="clock" current={activeNav === 'automations'} onclick={() => (activeNav = 'automations')}>
              Automations
              {#snippet end()}<Badge value={2} />{/snippet}
            </NavItem>
            <NavItem icon="layers" current={activeNav === 'studio'} onclick={() => (activeNav = 'studio')}>
              Templates &amp; Studio
            </NavItem>
          </NavList>
        </div>
      </Group>

      <Group title="Selectable list rows (ListItem dense + trailing actions)">
        <ul class="sp-list">
          {#each LIST_RECORDS as item (item.id)}
            <ListItem
              title={item.title}
              side={item.side}
              dense
              current={activeList === item.id}
              onselect={() => (activeList = item.id)}
            >
              {#snippet meta()}<span>{item.meta}</span>{/snippet}
              {#snippet actions()}
                <Button
                  variant="ghost"
                  size="sm"
                  icon="copy"
                  label={`Duplicate ${item.title}`}
                  onclick={() => toaster.show(`Duplicated ${item.title}`)}
                />
              {/snippet}
            </ListItem>
          {/each}
        </ul>
      </Group>
    </div>
  </section>

  <section class="sp-section">
    <SectionTitle title="ContextMenu & ActivityRail" />
    <div class="sp-two-col">
      <Group title="ContextMenu (right-click anywhere inside)">
        <!-- svelte-ignore a11y_no_static_element_interactions -->
        <div
          class="sp-ctx-pad"
          oncontextmenu={(event) => ctx.openEvent(event, sampleMenuEntries(), 'Specimen actions')}
        >
          <p class="sp-ctx-hint">Right-click here or near the viewport edge to test flipping and keyboard nav.</p>
          <Button
            variant="secondary"
            size="sm"
            onclick={(event) => {
              const rect = (event.currentTarget as HTMLElement).getBoundingClientRect();
              ctx.openAt(rect.left, rect.bottom + 4, sampleMenuEntries(), 'Specimen actions');
            }}
          >Open at button</Button>
        </div>
      </Group>

      <Group title="ActivityRail (collapsible & drag-resizable)">
        <div class="sp-rail-demo-head">
          <Segmented
            bind:value={railSide}
            segments={[
              { value: 'left', label: 'Left edge' },
              { value: 'right', label: 'Right edge' },
            ]}
            label="Rail side"
            size="sm"
          />
          <Tag>{String(railWidth)}px</Tag>
        </div>
        <div class="sp-rail-stage" data-side={railSide}>
          <ActivityRail
            side={railSide}
            items={RAIL_ITEMS}
            bind:active={railActive}
            bind:width={railWidth}
            minWidth={180}
            maxWidth={320}
            label="Studio tools"
            panelCount={railActive === 'templates' ? 4 : undefined}
          >
            {#snippet headerActions()}
              <Button variant="secondary" size="sm" icon="plus" onclick={() => toaster.show('New item')}>New</Button>
            {/snippet}
            {#snippet children(panelId)}
              <ul class="sp-rail-list">
                <ListItem title="Active panel" side={panelId} dense current onselect={() => {}} />
                <ListItem title="Resize handle" side={`${String(railWidth)}px`} dense onselect={() => {}} />
                <ListItem title="Collapse" side="Click icon" dense onselect={() => (railActive = null)} />
              </ul>
            {/snippet}
          </ActivityRail>
          <div class="sp-rail-work">Workspace surface</div>
        </div>
      </Group>
    </div>
  </section>

  <section class="sp-section">
    <SectionTitle title="Measured OKLCH categorical tones (6 Veil scales)" />
    <div class="sp-tones">
      {#each GRAPH_TONES as tone (tone)}
        <div class="sp-tone-card">
          <span class="sp-tone-dot" style:background={toneDotVar(tone)}></span>
          <span class="sp-tone-name">{tone}</span>
          <Tag {tone}>{tone}</Tag>
        </div>
      {/each}
    </div>
  </section>
</Page>

<ContextMenu control={ctx} />
