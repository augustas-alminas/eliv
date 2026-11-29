import type { CacheWarningRule } from './profile-types';
import type { WorkspaceTab } from './preview-types';

export type ThemePreference = 'light' | 'dark' | 'auto';
export type RegisterPreference = 'current' | 'grid' | 'studio' | 'terminal';
export type WideLayoutPreference = 'center' | 'fill';
export type TerminalRendererPreference = 'dom' | 'webgl';

export interface TerminalPreferences {
  readonly font_family: string;
  readonly font_size: number;
  readonly line_height: number;
  readonly renderer: TerminalRendererPreference;
}

export interface PreferenceConfigKeys {
  readonly theme: boolean;
  readonly register: boolean;
  readonly wide_layout: boolean;
  readonly font_family: boolean;
  readonly font_size: boolean;
  readonly line_height: boolean;
  readonly renderer: boolean;
  readonly cache_warnings: readonly string[];
}

export interface PreferencesView {
  readonly theme: ThemePreference;
  readonly register: RegisterPreference;
  readonly wide_layout: WideLayoutPreference;
  readonly terminal: TerminalPreferences;
  readonly cache_warnings: Readonly<Record<string, CacheWarningRule>>;
  readonly recent_models: Readonly<Record<string, readonly string[]>>;
  readonly last_draft_project_id?: string | null;
  readonly config: PreferenceConfigKeys;
}

export interface PreferencesPatch {
  readonly theme?: ThemePreference;
  readonly register?: RegisterPreference;
  readonly wide_layout?: WideLayoutPreference;
  readonly font_family?: string;
  readonly font_size?: number;
  readonly line_height?: number;
  readonly renderer?: TerminalRendererPreference;
  readonly cache_warnings?: Readonly<Record<string, CacheWarningRule | null>>;
  readonly last_draft_project_id?: string | null;
}

export interface WorkbenchState {
  readonly rail_mode: 'flat' | 'grouped';
  readonly rail_width?: number | null;
  readonly rail_collapsed: boolean;
  readonly preview_width?: number | null;
  readonly preview_ratio?: number | null;
  readonly file_tree_open: boolean;
  readonly session_sidebar_open?: boolean | null;
  readonly session_width?: number | null;
  readonly sidebar_collapsed: readonly string[];
}

export interface WorkbenchStatePatch {
  readonly rail_mode?: 'flat' | 'grouped';
  readonly rail_width?: number | null;
  readonly rail_collapsed?: boolean;
  readonly preview_width?: number | null;
  readonly preview_ratio?: number | null;
  readonly file_tree_open?: boolean;
  readonly session_sidebar_open?: boolean | null;
  readonly session_width?: number | null;
  readonly sidebar_collapsed?: readonly string[];
}

export interface SessionUiServerState {
  readonly preview_open: boolean;
  readonly preview_wide: boolean;
  readonly preview_width?: number | null;
  readonly tree_root?: string | null;
  readonly mode?: 'terminal' | 'transcript' | null;
  readonly active_tab_id?: string | null;
  readonly open_tabs?: readonly WorkspaceTab[];
  readonly touched_at: number;
}

export interface SessionUiServerPatch {
  readonly preview_open?: boolean;
  readonly preview_wide?: boolean;
  readonly preview_width?: number | null;
  readonly tree_root?: string | null;
  readonly mode?: 'terminal' | 'transcript' | null;
  readonly active_tab_id?: string | null;
  readonly open_tabs?: readonly WorkspaceTab[];
}

export interface ModelChoice {
  readonly value: string;
  readonly label: string;
  readonly detail: string | null;
}

export interface EffortChoice {
  readonly value: string;
  readonly label: string;
}

export interface ModelCatalog {
  readonly efforts: readonly EffortChoice[];
  readonly builtin_models: Readonly<Record<string, readonly ModelChoice[]>>;
}

export type PreferencesServerEvent =
  | { readonly type: 'preferences.updated'; readonly preferences: PreferencesView }
  | { readonly type: 'ui_state.updated'; readonly workbench_state: WorkbenchState }
  | {
      readonly type: 'session.ui_state_updated';
      readonly session_id: string;
      readonly state: SessionUiServerState;
    };

export const EMPTY_PREFERENCE_LOCKS: PreferenceConfigKeys = {
  theme: false,
  register: false,
  wide_layout: false,
  font_family: false,
  font_size: false,
  line_height: false,
  renderer: false,
  cache_warnings: [],
};

export const DEFAULT_PREFERENCES_VIEW: PreferencesView = {
  theme: 'dark',
  register: 'current',
  wide_layout: 'center',
  terminal: {
    font_family: 'Cascadia Mono',
    font_size: 14,
    line_height: 1,
    renderer: 'webgl',
  },
  cache_warnings: {},
  recent_models: {},
  last_draft_project_id: null,
  config: EMPTY_PREFERENCE_LOCKS,
};

export const DEFAULT_WORKBENCH_STATE: WorkbenchState = {
  rail_mode: 'flat',
  rail_collapsed: false,
  file_tree_open: false,
  sidebar_collapsed: ['details'],
};
