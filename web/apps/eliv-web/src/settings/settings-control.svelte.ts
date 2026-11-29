/* oxlint-disable prefer-readonly-parameter-types -- settings controller writing terminal preferences on the store */
import { REGISTERS, type IconName, type RegisterChoice, type Segment, type SelectOption, type Toaster } from 'veil-ui';
import type { HarnessKind, HookMode, SettingsTab, ThemePreference, WorkbenchStore } from '$core';

export interface SettingsNavItem {
  readonly id: SettingsTab;
  readonly label: string;
  readonly desc: string;
  readonly icon: IconName;
}

export const SETTINGS_NAV: readonly SettingsNavItem[] = [
  { id: 'projects', label: 'Projects', desc: 'Folders, layout & hooks', icon: 'folder' },
  { id: 'profiles', label: 'Profiles', desc: 'CLIs, accounts & delegation', icon: 'sliders' },
  { id: 'terminal', label: 'Terminal', desc: 'Fonts, glyphs & renderer', icon: 'terminal' },
  { id: 'general', label: 'General', desc: 'Theme & style', icon: 'layers' },
];

export const REGISTER_OPTIONS: readonly SelectOption[] = REGISTERS.map((r) => ({
  value: r.value,
  label: r.label,
}));

export const RENDERER_SEGMENTS: readonly Segment[] = [
  { value: 'webgl', label: 'WebGL' },
  { value: 'dom', label: 'DOM' },
];

export const WIDE_LAYOUT_SEGMENTS: readonly Segment[] = [
  { value: 'center', label: 'Center' },
  { value: 'fill', label: 'Fill' },
];

export const THEME_SEGMENTS: readonly Segment[] = [
  { value: 'light', label: 'Light', icon: 'sun', iconOnly: true },
  { value: 'auto', label: 'Match the system', icon: 'monitor', iconOnly: true },
  { value: 'dark', label: 'Dark', icon: 'moon', iconOnly: true },
];

export function asThemePreference(value: string): ThemePreference {
  return value === 'light' || value === 'auto' ? value : 'dark';
}

export function themeLabel(value: ThemePreference): string {
  return value === 'light' ? 'Light' : value === 'auto' ? 'System' : 'Dark';
}

export function registerLabel(value: RegisterChoice): string {
  return REGISTERS.find((r) => r.value === value)?.label ?? value;
}

export const FONT_SIZE_OPTIONS: readonly SelectOption[] = [12, 13, 14, 15, 16, 17, 18].map((n) => ({
  value: String(n),
  label: `${String(n)} px`,
}));

export function hookModeLabel(mode: HookMode, harness: HarnessKind): string {
  if (mode === 'ephemeral_cli') {
    return harness === 'claude' ? 'Ephemeral --settings' : 'Ephemeral --extension';
  }
  if (mode === 'project_local') return 'Per-project .agents/hooks.json';
  return 'No hooks';
}

export function asRegisterChoice(value: string): RegisterChoice {
  return value === 'grid' || value === 'studio' || value === 'terminal' ? value : 'current';
}

export class SettingsControl {
  customFont = $state('');

  applyCustomFont(store: WorkbenchStore, toaster: Toaster): void {
    const trimmed = this.customFont.trim();
    if (trimmed === '') return;
    store.termPrefs.setFontFamily(trimmed);
    toaster.show(`Terminal font set to ${trimmed}`);
  }
}
