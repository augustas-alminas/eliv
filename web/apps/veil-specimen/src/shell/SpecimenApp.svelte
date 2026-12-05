<script lang="ts">
  import {
    AppFrame,
    HoverCardHost,
    Nav,
    NavItem,
    NavList,
    Register,
    Segmented,
    Theme,
    Toasts,
    TopBar,
    type RegisterChoice,
    type Segment,
    type ThemeChoiceValue,
  } from 'veil-ui';
  import { ControlsGallery } from '../controls';
  import { GraphGallery } from '../graph';
  import './specimen.css';

  const theme = new Theme(document.documentElement, undefined);
  const register = new Register(document.documentElement, undefined);

  let section = $state<'controls' | 'graph'>('controls');
  let themeVal = $state<ThemeChoiceValue>('dark');
  let regVal = $state<RegisterChoice>('current');

  $effect(() => {
    theme.set(themeVal);
  });
  $effect(() => {
    register.set(regVal);
  });

  const themeSegments: readonly Segment[] = [
    { value: 'light', label: 'Light', icon: 'sun' },
    { value: 'dark', label: 'Dark', icon: 'moon' },
  ];

  const registerSegments: readonly Segment[] = [
    { value: 'current', label: 'Plex' },
    { value: 'grid', label: 'Grid' },
    { value: 'studio', label: 'Studio' },
    { value: 'terminal', label: 'Terminal' },
  ];
</script>

<Toasts>
  <HoverCardHost>
    <div class="sp-root">
      <AppFrame>
        {#snippet nav()}
          <Nav title="Veil Specimen" mark="VL" sub="Design system">
            <NavList label="Galleries">
              <NavItem icon="sliders" current={section === 'controls'} onclick={() => (section = 'controls')}>
                Controls &amp; Chrome
              </NavItem>
              <NavItem icon="layers" current={section === 'graph'} onclick={() => (section = 'graph')}>
                Node Graph (veil-graph)
              </NavItem>
            </NavList>
          </Nav>
        {/snippet}

        <TopBar crumbs={[{ label: 'Veil' }, { label: section === 'controls' ? 'Controls & Chrome' : 'veil-graph' }]}>
          {#snippet end()}
            <div class="sp-top-acts">
              <Segmented bind:value={regVal} segments={registerSegments} label="Typography register" size="sm" />
              <Segmented bind:value={themeVal} segments={themeSegments} label="Theme" size="sm" />
            </div>
          {/snippet}
        </TopBar>

        <div class="sp-main" data-fill={section === 'graph' ? '' : undefined}>
          {#if section === 'controls'}
            <ControlsGallery />
          {:else}
            <GraphGallery />
          {/if}
        </div>
      </AppFrame>
    </div>
  </HoverCardHost>
</Toasts>
