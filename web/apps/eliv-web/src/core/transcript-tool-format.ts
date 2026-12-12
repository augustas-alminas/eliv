import type { ToolCategory, ToolDiffLine, ToolInputField, ToolWorkStep, WorkStep } from './transcript-groups';

const MAX_DIFF_LINES = 160;
const MAX_WRITE_CHARS = 4000;

export function asRecord(value: unknown): Readonly<Record<string, unknown>> | null {
  if (typeof value !== 'object' || value === null || Array.isArray(value)) return null;
  /* oxlint-disable-next-line typescript/no-unsafe-type-assertion -- guarded plain JSON object */
  return value as Record<string, unknown>;
}

export function readStr(obj: Readonly<Record<string, unknown>> | null, keys: readonly string[]): string | null {
  if (obj === null) return null;
  for (const key of keys) {
    const val = obj[key];
    if (typeof val === 'string' && val.trim() !== '') return val.trim();
  }
  return null;
}

function readNum(obj: Readonly<Record<string, unknown>> | null, keys: readonly string[]): number | null {
  if (obj === null) return null;
  for (const key of keys) {
    const val = obj[key];
    if (typeof val === 'number' && Number.isFinite(val)) return val;
  }
  return null;
}

export function basename(path: string): string {
  const parts = path.replaceAll('\\', '/').split('/').filter(Boolean);
  return parts.at(-1) ?? path;
}

function cleanToolDisplayName(name: string): string {
  if (name.startsWith('mcp__')) {
    const parts = name.split('__').filter(Boolean);
    return parts.at(-1) ?? name;
  }
  return name;
}

export function classifyTool(name: string): ToolCategory {
  const low = name.toLowerCase();
  if (low === 'skill') return 'skill';
  if (
    low === 'edit' ||
    low === 'apply_patch' ||
    low === 'multiedit' ||
    low === 'edit_file' ||
    low === 'replace_file_content' ||
    low === 'multi_replace_file_content'
  ) {
    return 'edit';
  }
  if (low === 'write' || low === 'write_file' || low === 'write_to_file') return 'write';
  if (low === 'exec_command' || low === 'shell_command') return 'command';
  if (low === 'bash' || low === 'run_command' || low === 'shell' || low === 'exec') return 'command';
  if (low === 'read' || low === 'read_file' || low === 'view_file') return 'read';
  if (low === 'grep' || low === 'glob' || low === 'grep_search' || low === 'find_by_name' || low === 'search') {
    return 'search';
  }
  return 'other';
}

function countLines(text: string): number {
  if (text === '') return 0;
  return text.split('\n').length;
}

export function computeEditDelta(
  category: ToolCategory,
  args: Readonly<Record<string, unknown>> | null,
): { readonly added: number; readonly removed: number } {
  if (args === null) return { added: 0, removed: 0 };
  if (category === 'write') {
    const content = readStr(args, ['content', 'Content', 'CodeContent']);
    return { added: content === null ? 0 : countLines(content), removed: 0 };
  }
  if (category !== 'edit') return { added: 0, removed: 0 };
  return sumEditEntries(args);
}

function sumEditEntries(args: Readonly<Record<string, unknown>>): { readonly added: number; readonly removed: number } {
  let added = 0;
  let removed = 0;
  const applyPair = (rec: Readonly<Record<string, unknown>> | null): void => {
    const oldStr = readStr(rec, ['old_string', 'oldText', 'Target', 'TargetContent']);
    const newStr = readStr(rec, ['new_string', 'newText', 'Replacement', 'ReplacementContent']);
    if (oldStr === null && newStr === null) return;
    const o = oldStr === null ? 0 : countLines(oldStr);
    const n = newStr === null ? 0 : countLines(newStr);
    if (n >= o) added += n - o;
    else removed += o - n;
  };
  applyPair(args);
  const edits = args['edits'];
  if (Array.isArray(edits)) {
    for (const entry of edits) applyPair(asRecord(entry));
  }
  return { added, removed };
}

export function buildEditDiffLines(args: Readonly<Record<string, unknown>> | null): readonly ToolDiffLine[] {
  if (args === null) return [];
  const lines: ToolDiffLine[] = [];
  const pushPair = (rec: Readonly<Record<string, unknown>> | null): void => {
    const oldStr = readStr(rec, ['old_string', 'oldText', 'Target', 'TargetContent']);
    const newStr = readStr(rec, ['new_string', 'newText', 'Replacement', 'ReplacementContent']);
    if (oldStr !== null) {
      for (const text of oldStr.split('\n')) {
        if (lines.length < MAX_DIFF_LINES) lines.push({ kind: 'remove', text });
      }
    }
    if (newStr !== null) {
      for (const text of newStr.split('\n')) {
        if (lines.length < MAX_DIFF_LINES) lines.push({ kind: 'add', text });
      }
    }
  };
  pushPair(args);
  const edits = args['edits'];
  if (Array.isArray(edits)) {
    for (const entry of edits) pushPair(asRecord(entry));
  }
  return lines;
}

export function readLineRange(args: Readonly<Record<string, unknown>> | null): string | null {
  const start = readNum(args, ['StartLine', 'start_line', 'offset']);
  const end = readNum(args, ['EndLine', 'end_line']);
  const limit = readNum(args, ['limit']);
  if (start !== null && end !== null) return `(${String(start)}–${String(end)})`;
  if (start !== null && limit !== null) return `(${String(start)}–${String(start + limit - 1)})`;
  if (start !== null) return `(from L${String(start)})`;
  return null;
}

function formatFieldLabel(key: string): string {
  const spaced = key
    .replaceAll('_', ' ')
    .replaceAll(/([a-z])([A-Z])/gu, '$1 $2')
    .trim();
  return spaced.charAt(0).toUpperCase() + spaced.slice(1).toLowerCase();
}

function formatFieldValue(val: unknown): string | null {
  if (typeof val === 'string') return val.trim() === '' ? null : val;
  if (typeof val === 'number' || typeof val === 'boolean') return String(val);
  if (Array.isArray(val) && val.every((x) => typeof x === 'string' || typeof x === 'number')) {
    return val.join(', ');
  }
  return null;
}

export function buildInputFields(args: Readonly<Record<string, unknown>> | null): readonly ToolInputField[] {
  if (args === null) return [];
  const fields: ToolInputField[] = [];
  for (const [key, val] of Object.entries(args)) {
    const formatted = formatFieldValue(val);
    if (formatted === null || formatted.length > 240) return [];
    fields.push({ label: formatFieldLabel(key), value: formatted });
  }
  return fields;
}

export interface StepDescription {
  readonly verb: string;
  readonly target: string | null;
  readonly targetTitle: string | null;
  readonly codeTarget: boolean;
  readonly filePath: string | null;
  readonly lineRange: string | null;
  readonly commandText: string | null;
  readonly writeContent: string | null;
}

function formatToolSearchQuery(raw: string | null): string | null {
  if (raw === null) return null;
  if (!raw.startsWith('select:')) return raw;
  const body = raw.slice('select:'.length);
  if (body.startsWith('mcp__')) {
    const parts = body.split('__').filter(Boolean);
    if (parts.length >= 3) {
      const ns = (parts[1] ?? '').replaceAll('_', ' ');
      const fn = (parts[2] ?? '').replaceAll('_', ' ');
      return `${ns}: ${fn}`;
    }
  }
  return body;
}

function describeOtherTool(
  name: string,
  summary: string | null,
  args: Readonly<Record<string, unknown>> | null,
  output: string | null,
): { readonly verb: string; readonly target: string | null; readonly codeTarget: boolean } {
  const clean = cleanToolDisplayName(name);
  const low = clean.toLowerCase();
  if (low === 'toolsearch') {
    const target = formatToolSearchQuery(readStr(args, ['query'])) ?? summary;
    return { verb: 'Loaded tools', target, codeTarget: true };
  }
  if (low === 'update_plan' || low === 'todowrite') {
    const firstLine = output?.split('\n')[0] ?? '';
    const planNote = firstLine.replace(/^Plan updated:\s*/iu, '').trim();
    return { verb: 'Updated plan', target: planNote === '' ? summary : planNote, codeTarget: false };
  }
  if (low === 'add_directory' || low === 'add_folder' || low === 'request_directory') {
    const dir = readStr(args, ['directory', 'folder', 'path', 'name', 'repo']);
    return { verb: 'Added folder', target: dir === null ? summary : basename(dir), codeTarget: true };
  }
  if (low === 'sendmessage') {
    const to = readStr(args, ['to', 'recipient', 'Recipient']);
    const verb = to === null ? 'Sent message' : `Messaged ${to}`;
    return { verb, target: readStr(args, ['summary']) ?? summary, codeTarget: false };
  }
  if (low === 'agent' || low === 'invoke_subagent') {
    const target = readStr(args, ['description', 'Role', 'subagent_type']) ?? summary;
    return { verb: 'Delegated', target, codeTarget: false };
  }
  if (low === 'webfetch' || low === 'websearch' || low === 'search_web') {
    const verb = low === 'webfetch' ? 'Fetched' : 'Searched web';
    return { verb, target: readStr(args, ['url', 'query']) ?? summary, codeTarget: false };
  }
  return { verb: clean, target: summary ?? firstShortArg(args), codeTarget: false };
}

function firstShortArg(args: Readonly<Record<string, unknown>> | null): string | null {
  if (args === null) return null;
  for (const val of Object.values(args)) {
    if (typeof val === 'string' && val.trim() !== '') {
      const line = val.trim().split('\n')[0] ?? '';
      return line.length > 72 ? `${line.slice(0, 72).trimEnd()}...` : line;
    }
  }
  return null;
}

const EMPTY_STEP = { filePath: null, lineRange: null, commandText: null, writeContent: null } as const;

function describeFileStep(
  category: 'edit' | 'write' | 'read',
  summary: string | null,
  args: Readonly<Record<string, unknown>> | null,
): StepDescription {
  const filePath = readStr(args, ['file_path', 'path', 'Path', 'TargetFile']);
  const verb = category === 'edit' ? 'Edited' : category === 'write' ? 'Created' : 'Read';
  const rawWrite = category === 'write' ? readStr(args, ['content', 'Content', 'CodeContent']) : null;
  return {
    ...EMPTY_STEP,
    verb,
    target: filePath === null ? summary : basename(filePath),
    targetTitle: filePath,
    codeTarget: true,
    filePath,
    lineRange: category === 'read' ? readLineRange(args) : null,
    writeContent: rawWrite === null ? null : rawWrite.slice(0, MAX_WRITE_CHARS),
  };
}

export function describeToolStep(
  name: string,
  category: ToolCategory,
  summary: string | null,
  args: Readonly<Record<string, unknown>> | null,
  output: string | null,
): StepDescription {
  if (category === 'skill') {
    const skill = readStr(args, ['skill', 'name']) ?? summary;
    const formatted = skill === null ? null : skill.startsWith('/') ? skill : `/${skill}`;
    return { ...EMPTY_STEP, verb: 'Ran skill', target: formatted, targetTitle: formatted, codeTarget: true };
  }
  if (category === 'edit' || category === 'write' || category === 'read') {
    return describeFileStep(category, summary, args);
  }
  if (category === 'command') {
    const desc = readStr(args, ['description', 'toolSummary']);
    const cmd = readStr(args, ['command', 'CommandLine', 'cmd']);
    if (desc !== null) {
      return { ...EMPTY_STEP, verb: '', target: desc, targetTitle: cmd ?? desc, codeTarget: false, commandText: cmd };
    }
    const target = cmd ?? summary;
    return { ...EMPTY_STEP, verb: 'Ran', target, targetTitle: target, codeTarget: true, commandText: cmd };
  }
  if (category === 'search') {
    const q = readStr(args, ['pattern', 'query', 'Query', 'Pattern']) ?? summary;
    return { ...EMPTY_STEP, verb: 'Searched', target: q, targetTitle: q, codeTarget: true };
  }
  const other = describeOtherTool(name, summary, args, output);
  return {
    ...EMPTY_STEP,
    verb: other.verb,
    target: other.target,
    targetTitle: other.target,
    codeTarget: other.codeTarget,
  };
}

function plural(count: number, singular: string, pluralForm: string): string {
  return `${String(count)} ${count === 1 ? singular : pluralForm}`;
}

function singleNameOrCount(names: readonly string[], verb: string): string {
  if (names.length === 1 && names[0] !== undefined) return `${verb} ${names[0]}`;
  return `${verb} ${plural(names.length, 'file', 'files')}`;
}

interface HeadlineClause {
  readonly text: string;
  readonly count: number;
}

function buildToolClauses(tools: readonly ToolWorkStep[]): {
  readonly primary: readonly HeadlineClause[];
  readonly otherCount: number;
} {
  const edited = new Map<string, string>();
  const created = new Map<string, string>();
  const read = new Map<string, string>();
  let [editCalls, createCalls, readCalls, commands, skills, searches, otherCount] = [0, 0, 0, 0, 0, 0, 0];

  for (const t of tools) {
    const key = t.targetTitle ?? t.target ?? t.key;
    const label = t.target ?? 'file';
    if (t.category === 'edit') {
      edited.set(key, label);
      editCalls += 1;
    } else if (t.category === 'write') {
      created.set(key, label);
      createCalls += 1;
    } else if (t.category === 'command') commands += 1;
    else if (t.category === 'read') {
      read.set(key, label);
      readCalls += 1;
    } else if (t.category === 'skill') skills += 1;
    else if (t.category === 'search') searches += 1;
    else otherCount += 1;
  }

  const primary: HeadlineClause[] = [];
  if (edited.size > 0) primary.push({ text: singleNameOrCount([...edited.values()], 'edited'), count: editCalls });
  if (created.size > 0) primary.push({ text: singleNameOrCount([...created.values()], 'created'), count: createCalls });
  if (commands > 0) primary.push({ text: `ran ${plural(commands, 'command', 'commands')}`, count: commands });
  if (read.size > 0) primary.push({ text: singleNameOrCount([...read.values()], 'read'), count: readCalls });
  if (skills > 0) primary.push({ text: skills === 1 ? 'ran skill' : `ran ${String(skills)} skills`, count: skills });
  if (searches > 0) primary.push({ text: `searched ${String(searches)}×`, count: searches });
  return { primary, otherCount };
}

export function formatWorkHeadline(steps: readonly WorkStep[]): string {
  const tools = steps.filter((s): s is ToolWorkStep => s.kind === 'tool');
  const thoughts = steps.filter((s) => s.kind === 'thought').length;

  if (tools.length === 0) {
    return thoughts === 1 ? 'Thought' : plural(thoughts, 'thought', 'thoughts');
  }
  if (tools.length === 1 && thoughts === 0) {
    const only = tools[0];
    if (only !== undefined) {
      if (only.verb === '') return only.target ?? 'Ran command';
      return only.target === null ? only.verb : `${only.verb} ${only.target}`;
    }
  }

  const { primary, otherCount } = buildToolClauses(tools);
  if (primary.length === 0) return `Used ${plural(otherCount, 'tool', 'tools')}`;

  const shown = primary.slice(0, 3);
  const overflowCount = primary.slice(3).reduce((sum, item) => sum + item.count, 0) + otherCount;
  const first = shown[0]?.text ?? plural(tools.length, 'action', 'actions');
  const capped = first.charAt(0).toUpperCase() + first.slice(1);
  const joined = [capped, ...shown.slice(1).map((c) => c.text)].join(', ');
  if (overflowCount === 0) return joined;
  return `${joined}, and ${plural(overflowCount, 'more action', 'more actions')}`;
}
