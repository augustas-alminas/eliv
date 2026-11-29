<script lang="ts">
  import { Badge, Button, CopyButton, Icon, Input, Row, Rows, Segmented, Select, Tag, useToaster } from 'veil-ui';
  import {
    desktopUpdates,
    PathText,
    TERMINAL_FONT_PRESETS,
    TERMINAL_LINE_HEIGHTS,
    terminalFontStack,
    useWorkbench,
  } from '$core';
  import {
    asRegisterChoice,
    asThemePreference,
    FONT_SIZE_OPTIONS,
    REGISTER_OPTIONS,
    registerLabel,
    RENDERER_SEGMENTS,
    SETTINGS_NAV,
    SettingsControl,
    THEME_SEGMENTS,
    themeLabel,
    WIDE_LAYOUT_SEGMENTS,
  } from './settings-control.svelte';
  import ProfilesTab from './ProfilesTab.svelte';
  import ProjectSettings from './ProjectSettings.svelte';
  import ProjectsList from './ProjectsList.svelte';
  import UpdatesSection from './UpdatesSection.svelte';
  import './settings.css';
  import './projects.css';

  const store = useWorkbench();
  const toaster = useToaster();
  const ctrl = new SettingsControl();

  const locks = $derived(store.termPrefs.configLocks);
  const fontSelectValue = $derived(
    TERMINAL_FONT_PRESETS.some((p) => p.value === store.termPrefs.fontFamily)
      ? store.termPrefs.fontFamily
      : (TERMINAL_FONT_PRESETS[0]?.value ?? 'Cascadia Mono'),
  );
  const previewStack = $derived(terminalFontStack(store.termPrefs.fontFamily));
  const openProject = $derived(
    store.settingsProjectId !== null && store.projectById.has(store.settingsProjectId) ? store.settingsProjectId : null,
  );
</script>

{#snippet fromConfig(value: string)}
  <span class="eliv-proj-locked" title="Set in config.toml"><Icon name="lock" />{value}</span>
{/snippet}

<div class="eliv-set">
  <div class="eliv-set-scroll">
    <div class="eliv-set-wrap">
      <header class="eliv-set-head">
        <div class="eliv-set-head-copy">
          <h1 class="eliv-set-title">Settings</h1>
          <p class="eliv-set-subtitle">Settings in config.toml override matching options here.</p>
        </div>
        {#if store.configPath !== ''}
          <div class="eliv-set-config-pill">
            <PathText path={store.configPath} class="eliv-set-config-path" />
            <CopyButton text={store.configPath} label="Copy config path" />
          </div>
        {/if}
      </header>

      <div class="eliv-set-grid">
        <nav class="eliv-set-nav" aria-label="Settings sections">
          {#each SETTINGS_NAV as item (item.id)}
            <button
              class="eliv-set-nav-item"
              type="button"
              aria-current={store.settingsTab === item.id ? 'page' : undefined}
              onclick={() => store.openSettings(item.id)}
            >
              <span class="eliv-set-nav-icon"><Icon name={item.icon} /></span>
              <span class="eliv-set-nav-copy">
                <span class="eliv-set-nav-label">{item.label}</span>
                <span class="eliv-set-nav-desc">{item.desc}</span>
              </span>
              {#if item.id === 'projects' && store.staleHookCount > 0}
                <Badge value={store.staleHookCount} />
              {:else if item.id === 'general' && desktopUpdates.hasUpdate}
                <Badge value="1" tone="accent" />
              {/if}
            </button>
          {/each}
        </nav>

        {#key `${store.settingsTab}:${openProject ?? ''}`}
          <div class="eliv-set-panel" data-tab={store.settingsTab}>
            {#if store.settingsTab === 'projects'}
              {#if openProject === null}
                <ProjectsList />
              {:else}
                <ProjectSettings projectId={openProject} />
              {/if}
            {:else if store.settingsTab === 'profiles'}
              <ProfilesTab />
            {:else if store.settingsTab === 'terminal'}
              <section class="eliv-set-card">
                <header class="eliv-set-card-head">
                  <div class="eliv-set-card-copy">
                    <h2 class="eliv-set-card-title">Live preview</h2>
                    <p class="eliv-set-card-desc">Font metrics and box-drawing alignment.</p>
                  </div>
                  <Tag face="mono">{store.termPrefs.fontFamily} · {String(store.termPrefs.fontSize)}px</Tag>
                </header>
                <div class="eliv-set-card-pad">
                  <pre
                    class="eliv-set-preview"
                    style:font-family={previewStack}
                    style:font-size={`${String(store.termPrefs.fontSize)}px`}
                    style:line-height={String(store.termPrefs.lineHeight)}
                  >{`╭─ eliv ─────────────────────────────────────────╮
│  ~/projects/app   main   12/12 passing         │
│  $ claude --resume 9a4f1c02                    │
│  ✓ Ready — Nerd Font fallback enabled          │
╰────────────────────────────────────────────────╯`}</pre>
                </div>
              </section>

              <section class="eliv-set-card">
                <header class="eliv-set-card-head">
                  <div class="eliv-set-card-copy">
                    <h2 class="eliv-set-card-title">Typography & rendering</h2>
                    <p class="eliv-set-card-desc">Applies immediately to open terminals.</p>
                  </div>
                </header>
                <div class="eliv-set-card-body">
                  <Rows>
                    <Row title="Font family" desc="Nerd Font fallback is appended automatically.">
                      {#snippet control()}
                        {#if locks.font_family}
                          {@render fromConfig(store.termPrefs.fontFamily)}
                        {:else}
                          <Select
                            label="Terminal font family"
                            value={fontSelectValue}
                            options={TERMINAL_FONT_PRESETS}
                            fit
                            onchange={(val) => store.termPrefs.setFontFamily(val)}
                          />
                        {/if}
                      {/snippet}
                    </Row>
                    {#if !locks.font_family}
                      <Row title="Custom font" desc="Any locally installed font family name (e.g. Hack Nerd Font Mono).">
                        {#snippet control()}
                          <div class="eliv-set-inline">
                            <Input
                              bind:value={ctrl.customFont}
                              label="Custom font family"
                              placeholder={store.termPrefs.fontFamily}
                              mono
                              fit
                            />
                            <Button variant="secondary" size="sm" onclick={() => ctrl.applyCustomFont(store, toaster)}>
                              Apply
                            </Button>
                          </div>
                        {/snippet}
                      </Row>
                    {/if}
                    <Row title="Font size" desc="Terminal cell size in pixels.">
                      {#snippet control()}
                        {#if locks.font_size}
                          {@render fromConfig(`${String(store.termPrefs.fontSize)} px`)}
                        {:else}
                          <Select
                            label="Terminal font size"
                            value={String(store.termPrefs.fontSize)}
                            options={FONT_SIZE_OPTIONS}
                            fit
                            onchange={(val) => store.termPrefs.setFontSize(Number(val))}
                          />
                        {/if}
                      {/snippet}
                    </Row>
                    <Row title="Line height" desc="1.0 keeps TUI borders and block art flush.">
                      {#snippet control()}
                        {#if locks.line_height}
                          {@render fromConfig(String(store.termPrefs.lineHeight))}
                        {:else}
                          <Select
                            label="Terminal line height"
                            value={String(store.termPrefs.lineHeight)}
                            options={TERMINAL_LINE_HEIGHTS}
                            fit
                            onchange={(val) => store.termPrefs.setLineHeight(Number(val))}
                          />
                        {/if}
                      {/snippet}
                    </Row>
                    <Row title="Renderer" desc="WebGL keeps full frame rate under heavy output.">
                      {#snippet control()}
                        {#if locks.renderer}
                          {@render fromConfig(store.termPrefs.renderer === 'webgl' ? 'WebGL' : 'DOM')}
                        {:else}
                          <Segmented
                            label="Terminal renderer"
                            value={store.termPrefs.renderer}
                            segments={RENDERER_SEGMENTS}
                            onchange={(val) => store.termPrefs.setRenderer(val === 'webgl' ? 'webgl' : 'dom')}
                          />
                        {/if}
                      {/snippet}
                    </Row>
                    <Row title="Wide layout" desc="1680px column or full width.">
                      {#snippet control()}
                        {#if locks.wide_layout}
                          {@render fromConfig(store.termPrefs.wideLayout === 'fill' ? 'Fill' : 'Center')}
                        {:else}
                          <Segmented
                            label="Terminal wide layout"
                            value={store.termPrefs.wideLayout}
                            segments={WIDE_LAYOUT_SEGMENTS}
                            onchange={(val) => store.termPrefs.setWideLayout(val === 'fill' ? 'fill' : 'center')}
                          />
                        {/if}
                      {/snippet}
                    </Row>
                  </Rows>
                </div>
              </section>
            {:else}
              <section class="eliv-set-card">
                <header class="eliv-set-card-head">
                  <div class="eliv-set-card-copy">
                    <h2 class="eliv-set-card-title">Appearance</h2>
                  </div>
                </header>
                <div class="eliv-set-card-body">
                  <Rows>
                    <Row title="Theme">
                      {#snippet control()}
                        {#if locks.theme}
                          {@render fromConfig(themeLabel(store.termPrefs.theme))}
                        {:else}
                          <Segmented
                            label="Theme"
                            value={store.termPrefs.theme}
                            segments={THEME_SEGMENTS}
                            onchange={(val) => store.termPrefs.setTheme(asThemePreference(val))}
                          />
                        {/if}
                      {/snippet}
                    </Row>
                    <Row title="Interface style" desc="Font and density.">
                      {#snippet control()}
                        {#if locks.register}
                          {@render fromConfig(registerLabel(store.termPrefs.register))}
                        {:else}
                          <Select
                            label="Interface style"
                            value={store.termPrefs.register}
                            options={REGISTER_OPTIONS}
                            fit
                            onchange={(val) => store.termPrefs.setRegister(asRegisterChoice(val))}
                          />
                        {/if}
                      {/snippet}
                    </Row>
                  </Rows>
                </div>
              </section>

              <UpdatesSection />
            {/if}
          </div>
        {/key}
      </div>
    </div>
  </div>
</div>
