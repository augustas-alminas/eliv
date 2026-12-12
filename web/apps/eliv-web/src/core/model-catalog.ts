import type { EffortChoice, ModelCatalog, ModelChoice } from './preferences-types';
import type { HarnessKind, ProfilePublic } from './types';

export type { EffortChoice, ModelCatalog, ModelChoice } from './preferences-types';

export const EFFORT_CHOICES: readonly EffortChoice[] = [
  { value: '', label: 'Default' },
  { value: 'low', label: 'Low' },
  { value: 'medium', label: 'Medium' },
  { value: 'high', label: 'High' },
  { value: 'xhigh', label: 'Extra High' },
  { value: 'max', label: 'Max' },
];

const FALLBACK_BUILTIN_MODELS: Readonly<Record<HarnessKind, readonly ModelChoice[]>> = {
  claude: [
    { value: 'opus', label: 'Claude Opus', detail: 'opus' },
    { value: 'sonnet', label: 'Claude Sonnet', detail: 'sonnet' },
    { value: 'haiku', label: 'Claude Haiku', detail: 'haiku' },
    { value: 'fable', label: 'Claude Fable', detail: 'fable' },
  ],
  codex: [],
  agy: [],
  pi: [],
  shell: [],
};

export function effortChoicesFrom(catalog: ModelCatalog | null | undefined): readonly EffortChoice[] {
  return catalog !== null && catalog !== undefined && catalog.efforts.length > 0 ? catalog.efforts : EFFORT_CHOICES;
}

export function modelChoicesForProfile(
  profile: ProfilePublic | undefined,
  recentModels?: Readonly<Record<string, readonly string[]>>,
  catalog?: ModelCatalog | null,
): readonly ModelChoice[] {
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
  for (const m of recentModels?.[profile.name] ?? []) pushRaw(m, m, 'Recent');
  const builtins = catalog?.builtin_models[profile.harness] ?? FALLBACK_BUILTIN_MODELS[profile.harness];
  for (const preset of builtins) pushRaw(preset.value, preset.label, preset.detail);

  return out;
}
