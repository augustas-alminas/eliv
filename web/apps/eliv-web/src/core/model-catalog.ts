import type { HarnessKind, ProfilePublic } from './types';

export interface ModelChoice {
  readonly value: string;
  readonly label: string;
  readonly detail: string | null;
}

export interface EffortChoice {
  readonly value: string;
  readonly label: string;
}

export const EFFORT_CHOICES: readonly EffortChoice[] = [
  { value: '', label: 'Default' },
  { value: 'low', label: 'Low' },
  { value: 'medium', label: 'Medium' },
  { value: 'high', label: 'High' },
  { value: 'xhigh', label: 'Extra High' },
  { value: 'max', label: 'Max' },
];

const BUILTIN_MODELS: Readonly<Record<HarnessKind, readonly ModelChoice[]>> = {
  claude: [
    { value: 'opus', label: 'Claude Opus', detail: 'opus' },
    { value: 'sonnet', label: 'Claude Sonnet', detail: 'sonnet' },
    { value: 'haiku', label: 'Claude Haiku', detail: 'haiku' },
    { value: 'fable', label: 'Claude Fable', detail: 'fable' },
  ],
  agy: [],
  pi: [],
  shell: [],
};

const RECENT_MODELS_KEY = 'eliv.recentModels';
const MAX_RECENT_PER_PROFILE = 8;

type RecentModelsMap = Readonly<Record<string, readonly string[]>>;

function readRecentMap(): RecentModelsMap {
  try {
    const raw = globalThis.localStorage.getItem(RECENT_MODELS_KEY);
    if (raw === null) return {};
    const parsed: unknown = JSON.parse(raw);
    if (typeof parsed !== 'object' || parsed === null) return {};
    const out: Record<string, readonly string[]> = {};
    for (const [k, v] of Object.entries(parsed)) {
      if (Array.isArray(v)) {
        out[k] = v.filter((item): item is string => typeof item === 'string' && item.trim() !== '');
      }
    }
    return out;
  } catch {
    return {};
  }
}

export function rememberProfileModel(profileName: string, model: string): void {
  const trimmed = model.trim();
  if (trimmed === '') return;
  try {
    const current = readRecentMap();
    const prev = current[profileName] ?? [];
    const next = [trimmed, ...prev.filter((m) => m.toLowerCase() !== trimmed.toLowerCase())].slice(
      0,
      MAX_RECENT_PER_PROFILE,
    );
    globalThis.localStorage.setItem(RECENT_MODELS_KEY, JSON.stringify({ ...current, [profileName]: next }));
  } catch {
    // Storage unavailable.
  }
}

export function modelChoicesForProfile(profile: ProfilePublic | undefined): readonly ModelChoice[] {
  if (profile === undefined || profile.harness === 'shell') return [];
  const defaultChoice: ModelChoice = {
    value: '',
    label: 'Default',
    detail: profile.model ?? 'Harness default',
  };
  const seen = new Set<string>(['', ...(profile.model === null ? [] : [profile.model.trim().toLowerCase()])]);
  const out: ModelChoice[] = [defaultChoice];

  const pushRaw = (value: string, label?: string, detail?: string | null): void => {
    const trimmed = value.trim();
    const key = trimmed.toLowerCase();
    if (trimmed === '' || seen.has(key)) return;
    seen.add(key);
    out.push({ value: trimmed, label: label ?? trimmed, detail: detail ?? null });
  };

  for (const m of profile.models ?? []) pushRaw(m);
  for (const m of readRecentMap()[profile.name] ?? []) pushRaw(m, m, 'Recent');
  for (const preset of BUILTIN_MODELS[profile.harness]) pushRaw(preset.value, preset.label, preset.detail);

  return out;
}
