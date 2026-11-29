import {
  DEFAULT_PREFERENCES_VIEW,
  EMPTY_PREFERENCE_LOCKS,
  type ModelCatalog,
  type PreferenceConfigKeys,
  type PreferencesPatch,
  type PreferencesView,
  type RegisterPreference,
  type ThemePreference,
  type WideLayoutPreference,
} from './preferences-types';
import type { TerminalPrefs, TerminalRenderer, UiPublic } from './types';

export const TERMINAL_FONT_PRESETS: readonly { readonly value: string; readonly label: string }[] = [
  { value: 'Cascadia Mono', label: 'Cascadia Mono (NF fallback)' },
  { value: 'Hack Nerd Font Mono', label: 'Hack Nerd Font Mono' },
  { value: 'CaskaydiaMono Nerd Font', label: 'CaskaydiaMono Nerd Font' },
  { value: 'JetBrainsMono Nerd Font', label: 'JetBrainsMono Nerd Font' },
  { value: 'FiraCode Nerd Font', label: 'FiraCode Nerd Font' },
  { value: 'MesloLGS NF', label: 'MesloLGS NF' },
  { value: 'JetBrains Mono', label: 'JetBrains Mono' },
  { value: 'IBM Plex Mono', label: 'IBM Plex Mono' },
  { value: 'Consolas', label: 'Consolas' },
];

export const TERMINAL_LINE_HEIGHTS: readonly { readonly value: string; readonly label: string }[] = [
  { value: '1', label: '1.0 (flush)' },
  { value: '1.05', label: '1.05 (tight)' },
  { value: '1.1', label: '1.1 (balanced)' },
  { value: '1.2', label: '1.2 (relaxed)' },
];

/** A solo Terminal on a very wide window: a centered reading column, or the full width. */
export type TerminalWideLayout = WideLayoutPreference;

export function terminalFontStack(primary: string): string {
  const clean = primary.trim() === '' ? 'Cascadia Mono' : primary.trim();
  return `'${clean}', 'CaskaydiaMono Nerd Font', 'Hack Nerd Font Mono', 'JetBrainsMono Nerd Font', 'Symbols Nerd Font Mono', 'Cascadia Mono', 'JetBrains Mono', Consolas, ui-monospace, monospace`;
}

type PersistFn = (patch: PreferencesPatch) => Promise<void>;

/**
 * Reactive view over Rust-owned user preferences (`GET/PATCH /api/preferences`).
 * Uses zero browser storage; writes optimistically and reconciles with server responses/events.
 */
export class TerminalPrefsStore {
  theme = $state<ThemePreference>(DEFAULT_PREFERENCES_VIEW.theme);
  register = $state<RegisterPreference>(DEFAULT_PREFERENCES_VIEW.register);
  wideLayout = $state<TerminalWideLayout>(DEFAULT_PREFERENCES_VIEW.wide_layout);
  fontFamily = $state(DEFAULT_PREFERENCES_VIEW.terminal.font_family);
  fontSize = $state(DEFAULT_PREFERENCES_VIEW.terminal.font_size);
  lineHeight = $state(DEFAULT_PREFERENCES_VIEW.terminal.line_height);
  renderer = $state<TerminalRenderer>(DEFAULT_PREFERENCES_VIEW.terminal.renderer);
  configLocks = $state.raw<PreferenceConfigKeys>(EMPTY_PREFERENCE_LOCKS);
  recentModels = $state.raw<Readonly<Record<string, readonly string[]>>>({});
  lastDraftProjectId = $state<string | null>(null);
  modelCatalog = $state.raw<ModelCatalog | null>(null);

  #persist: PersistFn | null = null;

  readonly value = $derived<TerminalPrefs>({
    fontFamily: this.fontFamily,
    fontSize: this.fontSize,
    lineHeight: this.lineHeight,
    renderer: this.renderer,
  });

  bindPersist(fn: PersistFn): void {
    this.#persist = fn;
  }

  hydrate(prefs: PreferencesView, catalog?: ModelCatalog): void {
    this.theme = prefs.theme;
    this.register = prefs.register;
    this.wideLayout = prefs.wide_layout;
    this.fontFamily = prefs.terminal.font_family;
    this.fontSize = prefs.terminal.font_size;
    this.lineHeight = prefs.terminal.line_height;
    this.renderer = prefs.terminal.renderer === 'dom' ? 'dom' : 'webgl';
    this.configLocks = prefs.config;
    this.recentModels = prefs.recent_models;
    this.lastDraftProjectId = prefs.last_draft_project_id ?? null;
    if (catalog !== undefined) this.modelCatalog = catalog;
  }

  seedDefaults(ui: UiPublic): void {
    if (ui.font_family !== '') this.fontFamily = ui.font_family;
    if (ui.font_size >= 11) this.fontSize = Math.min(22, Math.max(11, Math.round(ui.font_size)));
    if (ui.line_height >= 1) this.lineHeight = Math.min(1.4, Math.max(1, ui.line_height));
    this.renderer = ui.renderer === 'dom' ? 'dom' : 'webgl';
  }

  setTheme(theme: ThemePreference): void {
    if (this.configLocks.theme) return;
    this.theme = theme;
    this.#save({ theme });
  }

  setRegister(register: RegisterPreference): void {
    if (this.configLocks.register) return;
    this.register = register;
    this.#save({ register });
  }

  setFontFamily(family: string): void {
    const trimmed = family.trim();
    if (this.configLocks.font_family || trimmed === '') return;
    this.fontFamily = trimmed;
    this.#save({ font_family: trimmed });
  }

  setFontSize(size: number): void {
    if (this.configLocks.font_size) return;
    const clamped = Math.min(22, Math.max(11, Math.round(size)));
    this.fontSize = clamped;
    this.#save({ font_size: clamped });
  }

  setLineHeight(height: number): void {
    if (this.configLocks.line_height) return;
    const clamped = Math.min(1.4, Math.max(1, height));
    this.lineHeight = clamped;
    this.#save({ line_height: clamped });
  }

  setRenderer(renderer: TerminalRenderer): void {
    if (this.configLocks.renderer) return;
    this.renderer = renderer;
    this.#save({ renderer });
  }

  setWideLayout(layout: TerminalWideLayout): void {
    if (this.configLocks.wide_layout) return;
    this.wideLayout = layout;
    this.#save({ wide_layout: layout });
  }

  #save(patch: PreferencesPatch): void {
    void this.#persist?.(patch);
  }
}
