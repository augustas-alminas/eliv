import {
  asRecord,
  buildEditDiffLines,
  buildInputFields,
  classifyTool,
  computeEditDelta,
  describeToolStep,
  formatWorkHeadline,
} from './transcript-tool-format';
import type { CompactionBlock, TranscriptBlock, TranscriptItem } from './types';

export type ToolCategory = 'edit' | 'write' | 'command' | 'read' | 'search' | 'skill' | 'other';
export type ToolDetailKind = 'command' | 'diff' | 'write' | 'kv' | 'raw';

export interface ToolDiffLine {
  readonly kind: 'add' | 'remove';
  readonly text: string;
}

export interface ToolInputField {
  readonly label: string;
  readonly value: string;
}

export interface ToolWorkStep {
  readonly kind: 'tool';
  readonly key: string;
  readonly name: string;
  readonly category: ToolCategory;
  readonly verb: string;
  readonly target: string | null;
  readonly targetTitle: string | null;
  readonly codeTarget: boolean;
  readonly filePath: string | null;
  readonly lineRange: string | null;
  readonly detailKind: ToolDetailKind;
  readonly commandText: string | null;
  readonly diffLines: readonly ToolDiffLine[];
  readonly writeContent: string | null;
  readonly inputFields: readonly ToolInputField[];
  readonly args: unknown;
  readonly output: string | null;
  readonly isError: boolean;
  readonly truncated: boolean;
  readonly addedLines: number;
  readonly removedLines: number;
}

export interface ThoughtWorkStep {
  readonly kind: 'thought';
  readonly key: string;
  readonly text: string;
  readonly preview: string;
}

export interface NoteWorkStep {
  readonly kind: 'note';
  readonly key: string;
  readonly text: string;
}

export type WorkStep = ToolWorkStep | ThoughtWorkStep | NoteWorkStep;

export type RenderSegment =
  | { readonly kind: 'text'; readonly key: string; readonly text: string }
  | { readonly kind: 'notice'; readonly key: string; readonly text: string }
  | { readonly kind: 'compaction'; readonly key: string; readonly label: string; readonly summary: string | null }
  | {
      readonly kind: 'work';
      readonly key: string;
      readonly steps: readonly WorkStep[];
      readonly headline: string;
      readonly thoughtCount: number;
      readonly toolCount: number;
      readonly addedLines: number;
      readonly removedLines: number;
      readonly errorCount: number;
      readonly hasError: boolean;
    };

type ToolResultBlock = Extract<TranscriptBlock, { readonly kind: 'tool_result' }>;
type ToolCallBlock = Extract<TranscriptBlock, { readonly kind: 'tool_call' }>;

function summarizeThoughtPreview(text: string): string {
  const firstLine = text
    .split('\n')
    .map((l) => l.trim())
    .find((l) => l !== '');
  if (firstLine === undefined) return '';
  return firstLine.length > 90 ? `${firstLine.slice(0, 90).trimEnd()}...` : firstLine;
}

function chooseDetailKind(
  category: ToolCategory,
  commandText: string | null,
  diffLines: readonly ToolDiffLine[],
  writeContent: string | null,
  inputFields: readonly ToolInputField[],
): ToolDetailKind {
  if (category === 'command' && commandText !== null) return 'command';
  if (category === 'edit' && diffLines.length > 0) return 'diff';
  if (category === 'write' && writeContent !== null) return 'write';
  if (inputFields.length > 0) return 'kv';
  return 'raw';
}

// Codex custom tools send a unified patch as raw input. Keep the original
// args for inspection and only link a file when the patch has a single target.
function toolArguments(block: ToolCallBlock): Readonly<Record<string, unknown>> | null {
  const args = asRecord(block.args);
  const input = args?.['input'];
  if (block.name !== 'apply_patch' || typeof input !== 'string') return args;
  const lines = input.split(/\r?\n/u);
  const paths = lines.flatMap((line) => {
    const path = /^\*\*\* (?:Update|Add|Delete) File: (.+)$/u.exec(line)?.[1];
    return path === undefined ? [] : [path];
  });
  if (paths.length !== 1) return args;
  const changes = (prefix: string): string =>
    lines
      .filter((line) => line.startsWith(prefix))
      .map((line) => line.slice(1))
      .join('\n');
  return { file_path: paths[0], old_string: changes('-'), new_string: changes('+') };
}

function buildToolWorkStep(key: string, block: ToolCallBlock, matched: ToolResultBlock | undefined): ToolWorkStep {
  const category = classifyTool(block.name);
  const argsRec = toolArguments(block);
  const output = matched?.output ?? null;
  const desc = describeToolStep(block.name, category, block.summary, argsRec, output);
  const delta = computeEditDelta(category, argsRec);
  const diffLines = category === 'edit' ? buildEditDiffLines(argsRec) : [];
  const inputFields =
    category === 'command' || category === 'edit' || category === 'write' ? [] : buildInputFields(argsRec);
  const detailKind = chooseDetailKind(category, desc.commandText, diffLines, desc.writeContent, inputFields);

  return {
    kind: 'tool',
    key,
    name: block.name,
    category,
    verb: desc.verb,
    target: desc.target,
    targetTitle: desc.targetTitle,
    codeTarget: desc.codeTarget,
    filePath: desc.filePath,
    lineRange: desc.lineRange,
    detailKind,
    commandText: desc.commandText,
    diffLines,
    writeContent: desc.writeContent,
    inputFields,
    args: block.args,
    output,
    isError: matched?.is_error ?? false,
    truncated: matched?.truncated ?? false,
    addedLines: delta.added,
    removedLines: delta.removed,
  };
}

function buildOrphanToolStep(key: string, block: ToolResultBlock): ToolWorkStep {
  return {
    kind: 'tool',
    key,
    name: block.name ?? 'Tool output',
    category: 'other',
    verb: block.name ?? 'Tool output',
    target: null,
    targetTitle: null,
    codeTarget: false,
    filePath: null,
    lineRange: null,
    detailKind: 'raw',
    commandText: null,
    diffLines: [],
    writeContent: null,
    inputFields: [],
    args: null,
    output: block.output,
    isError: block.is_error,
    truncated: block.truncated,
    addedLines: 0,
    removedLines: 0,
  };
}

function buildWorkSegment(steps: readonly WorkStep[]): RenderSegment {
  let thoughtCount = 0;
  let toolCount = 0;
  let addedLines = 0;
  let removedLines = 0;
  let errorCount = 0;
  for (const step of steps) {
    if (step.kind === 'thought') {
      thoughtCount += 1;
    } else if (step.kind === 'tool') {
      toolCount += 1;
      addedLines += step.addedLines;
      removedLines += step.removedLines;
      if (step.isError) errorCount += 1;
    }
  }
  return {
    kind: 'work',
    key: `work-${steps[0]?.key ?? '0'}`,
    steps,
    headline: formatWorkHeadline(steps),
    thoughtCount,
    toolCount,
    addedLines,
    removedLines,
    errorCount,
    hasError: errorCount > 0,
  };
}

function isWorkBlock(block: TranscriptBlock): boolean {
  return block.kind === 'tool_call' || block.kind === 'tool_result' || block.kind === 'thinking';
}

function collectToolResults(item: TranscriptItem): {
  readonly resultsById: ReadonlyMap<string, ToolResultBlock>;
  readonly consumed: Set<number>;
} {
  const resultsById = new Map<string, ToolResultBlock>();
  const consumed = new Set<number>();
  item.blocks.forEach((block, idx) => {
    if (block.kind === 'tool_result' && block.call_id !== null) {
      resultsById.set(block.call_id, block);
      consumed.add(idx);
    }
  });
  return { resultsById, consumed };
}

function toWorkStep(itemId: string, idx: number, block: TranscriptBlock, matched?: ToolResultBlock): WorkStep | null {
  if (block.kind === 'tool_call') {
    return buildToolWorkStep(`${itemId}-c-${String(idx)}`, block, matched);
  }
  if (block.kind === 'tool_result') {
    return buildOrphanToolStep(`${itemId}-r-${String(idx)}`, block);
  }
  if (block.kind === 'thinking') {
    return {
      kind: 'thought',
      key: `${itemId}-k-${String(idx)}`,
      text: block.text,
      preview: summarizeThoughtPreview(block.text),
    };
  }
  if (block.kind === 'text' && block.text.trim() !== '') {
    return { kind: 'note', key: `${itemId}-m-${String(idx)}`, text: block.text };
  }
  return null;
}

function thousands(tokens: number): string {
  return tokens >= 1000 ? `${String(Math.round(tokens / 1000))}k` : String(tokens);
}

/** `Compacted · 120k → 12k tokens`, with whatever the harness recorded. */
export function compactionLabel(block: CompactionBlock): string {
  const head = block.trigger === 'auto' ? 'Compacted automatically' : 'Compacted';
  const { tokens_before: before, tokens_after: after } = block;
  if (before === undefined) return head;
  const size = after === undefined ? `from ${thousands(before)}` : `${thousands(before)} → ${thousands(after)}`;
  return `${head} · ${size} tokens`;
}

/** Everything that is not agent work: prose, notices, harness commands and compactions. */
function toPlainSegment(itemId: string, idx: number, block: TranscriptBlock): RenderSegment | null {
  const key = (tag: string): string => `${itemId}-${tag}-${String(idx)}`;
  if (block.kind === 'text') return block.text.trim() === '' ? null : { kind: 'text', key: key('t'), text: block.text };
  if (block.kind === 'notice') return { kind: 'notice', key: key('n'), text: block.text };
  if (block.kind === 'command') {
    const line = block.args === undefined ? block.name : `${block.name} ${block.args}`;
    return { kind: 'text', key: key('c'), text: `\`${line}\`` };
  }
  if (block.kind === 'compaction') {
    return { kind: 'compaction', key: key('x'), label: compactionLabel(block), summary: block.summary ?? null };
  }
  return null;
}

/**
 * Pairs tool calls with results and collapses all work before an assistant turn's final reply
 * (thoughts, tool calls, and intermediate progress narration) into a single expandable work block.
 */
export function groupTurnBlocks(item: TranscriptItem): readonly RenderSegment[] {
  const { resultsById, consumed } = collectToolResults(item);

  let lastWorkIdx = -1;
  if (item.role === 'assistant') {
    for (let i = 0; i < item.blocks.length; i += 1) {
      const block = item.blocks[i];
      if (!consumed.has(i) && block !== undefined && isWorkBlock(block)) lastWorkIdx = i;
    }
  }

  const segments: RenderSegment[] = [];
  const workSteps: WorkStep[] = [];

  for (let i = 0; i < item.blocks.length; i += 1) {
    if (consumed.has(i)) continue;
    const block = item.blocks[i];
    if (block === undefined) continue;

    if (i <= lastWorkIdx && block.kind !== 'notice') {
      let matched = block.kind === 'tool_call' && block.id !== null ? resultsById.get(block.id) : undefined;
      const next = item.blocks[i + 1];
      if (block.kind === 'tool_call' && matched === undefined && next?.kind === 'tool_result' && !consumed.has(i + 1)) {
        matched = next;
        consumed.add(i + 1);
      }
      const step = toWorkStep(item.id, i, block, matched);
      if (step !== null) workSteps.push(step);
      continue;
    }
    if (workSteps.length > 0) {
      segments.push(buildWorkSegment([...workSteps]));
      workSteps.length = 0;
    }
    if (isWorkBlock(block)) {
      const step = toWorkStep(item.id, i, block);
      if (step !== null) workSteps.push(step);
    } else {
      const segment = toPlainSegment(item.id, i, block);
      if (segment !== null) segments.push(segment);
    }
  }

  if (workSteps.length > 0) segments.push(buildWorkSegment(workSteps));
  return segments;
}
