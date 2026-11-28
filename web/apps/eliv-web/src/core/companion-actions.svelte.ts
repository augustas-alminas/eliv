/* oxlint-disable typescript/prefer-readonly-parameter-types -- orchestrates live WorkbenchStore API calls */
import type { ApiClient } from './api';
import {
  closeFileTabPatch,
  openDiffTabPatch,
  openFileTabPatch,
  openTerminalTabPatch,
  pinPreviewTabPatch,
  pruneDeadTerminalTabsPatch,
  resolveOpenTabs,
  type OpenDiffTabInput,
  type SessionUiPatch,
  type SessionUiState,
} from './session-state';
import type {
  CompanionTerminalView,
  OpenPreviewOptions,
  ProjectAction,
  ProjectActionRunResult,
  ProjectRecord,
  SessionView,
  WorkspaceTab,
} from './types';

export interface OpenSideTerminalOptions {
  readonly cwd?: string;
  readonly title?: string;
  readonly command?: string;
  readonly forceNew?: boolean;
}

export interface CompanionHost {
  readonly api: ApiClient;
  readonly selectedSession: SessionView | undefined;
  readonly projectById: ReadonlyMap<string, ProjectRecord>;
  readonly sessionUi: Readonly<Record<string, SessionUiState>>;
  readonly previewOpen: boolean;
  readonly openTabs: readonly WorkspaceTab[];
  readonly activeTab: WorkspaceTab | null;
  readonly fileTreeRoot: string | null;
  readonly activity: { readonly repos: readonly { readonly repo_root: string }[] };
  patchSessionUiState(sessionId: string, patch: SessionUiPatch): void;
}

export interface ActionToastSink {
  show(message: string): void;
}

/** Manages companion side-terminal PTYs and runnable per-project actions. */
export class CompanionActionsStore {
  runningActionKeys = $state<ReadonlySet<string>>(new Set());
  lastActionResults = $state.raw<Readonly<Record<string, ProjectActionRunResult>>>({});

  actionKey(projectId: string, actionId: string): string {
    return `${projectId}:${actionId}`;
  }

  isRunning(projectId: string, actionId: string): boolean {
    return this.runningActionKeys.has(this.actionKey(projectId, actionId));
  }

  resultFor(projectId: string, actionId: string): ProjectActionRunResult | undefined {
    return this.lastActionResults[this.actionKey(projectId, actionId)];
  }

  clearResult(projectId: string, actionId: string): void {
    const key = this.actionKey(projectId, actionId);
    if (this.lastActionResults[key] === undefined) return;
    const { [key]: _removed, ...rest } = this.lastActionResults;
    this.lastActionResults = rest;
  }

  async openSideTerminal(
    host: CompanionHost,
    opts?: OpenSideTerminalOptions,
    toaster?: ActionToastSink,
  ): Promise<CompanionTerminalView | null> {
    const session = host.selectedSession;
    if (session === undefined) return null;
    const hasCommand = opts?.command !== undefined && opts.command.trim() !== '';
    if (opts?.forceNew !== true && !hasCommand) {
      const existing = host.openTabs.find((tab) => tab.kind === 'terminal');
      if (existing !== undefined) {
        if (host.previewOpen && host.activeTab?.kind === 'terminal') {
          host.patchSessionUiState(session.id, { previewOpen: false });
        } else {
          host.patchSessionUiState(session.id, { previewOpen: true, activeTabId: existing.id });
        }
        return null;
      }
    }
    const cwd = opts?.cwd ?? host.fileTreeRoot ?? host.activity.repos[0]?.repo_root ?? session.cwd;
    try {
      const created = await host.api.createSessionTerminal(session.id, {
        cwd,
        ...(opts?.title === undefined ? {} : { title: opts.title }),
        ...(opts?.command === undefined ? {} : { command: opts.command }),
      });
      host.patchSessionUiState(
        session.id,
        openTerminalTabPatch(host.sessionUi[session.id], {
          ptyId: created.pty_id,
          title: created.title,
          cwd: created.cwd,
        }),
      );
      return created;
    } catch (err) {
      toaster?.show(err instanceof Error ? err.message : 'Could not open side terminal');
      return null;
    }
  }

  async runProjectAction(
    host: CompanionHost,
    project: ProjectRecord,
    action: ProjectAction,
    toaster?: ActionToastSink,
    forceTerminal = false,
  ): Promise<void> {
    if (forceTerminal || action.mode === 'terminal') {
      await this.openSideTerminal(
        host,
        {
          title: action.label,
          cwd: action.cwd ?? project.root_path,
          command: action.command,
          forceNew: true,
        },
        toaster,
      );
      return;
    }
    const key = this.actionKey(project.id, action.id);
    if (this.runningActionKeys.has(key)) return;
    this.runningActionKeys = new Set([...this.runningActionKeys, key]);
    try {
      const sid = host.selectedSession?.id;
      const res = await host.api.runProjectAction(
        project.id,
        action.id,
        sid === undefined ? undefined : { session_id: sid },
      );
      this.lastActionResults = { ...this.lastActionResults, [key]: res };
      if (res.ok) {
        toaster?.show(`${action.label} finished`);
      } else {
        toaster?.show(`${action.label} failed (exit ${String(res.exit_code)})`);
      }
    } catch (err) {
      const msg = err instanceof Error ? err.message : `Failed to run ${action.label}`;
      this.lastActionResults = {
        ...this.lastActionResults,
        [key]: { action_id: action.id, label: action.label, exit_code: -1, ok: false, output: msg },
      };
      toaster?.show(msg);
    } finally {
      this.runningActionKeys = new Set([...this.runningActionKeys].filter((k) => k !== key));
    }
  }

  async syncSessionTerminals(host: CompanionHost, sessionId: string): Promise<void> {
    const ui = host.sessionUi[sessionId];
    const hasTermTabs = resolveOpenTabs(ui).some((tab) => tab.kind === 'terminal');
    if (!hasTermTabs) return;
    try {
      const live = await host.api.listSessionTerminals(sessionId);
      const liveIds = live.filter((t) => t.alive).map((t) => t.pty_id);
      const patch = pruneDeadTerminalTabsPatch(host.sessionUi[sessionId], liveIds);
      if (patch !== null) host.patchSessionUiState(sessionId, patch);
    } catch {
      // Daemon temporarily unreachable; keep existing tabs.
    }
  }

  closeTab(host: CompanionHost, sessionId: string, tabId: string): void {
    const closing = host.openTabs.find((tab) => tab.id === tabId);
    if (closing?.kind === 'terminal') {
      void host.api.deleteSessionTerminal(sessionId, closing.ptyId).catch(() => {
        // Already exited or removed on daemon.
      });
    }
    host.patchSessionUiState(sessionId, closeFileTabPatch(host.sessionUi[sessionId], tabId));
  }

  openFileTab(host: CompanionHost & { previewJumpSeq: number }, path: string, opts?: OpenPreviewOptions): void {
    const targetId = opts?.sessionId ?? host.selectedSession?.id ?? null;
    if (targetId === null) return;
    if (opts?.source === 'terminal_link') {
      void this.#openTerminalLinkTab(host, targetId, path, opts);
      return;
    }
    this.#commitFileTab(host, targetId, path, opts);
  }

  async #openTerminalLinkTab(
    host: CompanionHost & { previewJumpSeq: number },
    targetId: string,
    path: string,
    opts: OpenPreviewOptions,
  ): Promise<void> {
    try {
      const res = await host.api.openPreview({
        path,
        line: opts.line ?? null,
        session_id: targetId,
        ...(opts.baseFile === undefined ? {} : { base_file: opts.baseFile }),
        source: 'terminal_link',
      });
      this.#commitFileTab(host, targetId, res.path, { ...opts, line: res.line });
    } catch {
      this.#commitFileTab(host, targetId, path, opts);
    }
  }

  #commitFileTab(
    host: CompanionHost & { previewJumpSeq: number },
    targetId: string,
    path: string,
    opts?: OpenPreviewOptions,
  ): void {
    const patch = openFileTabPatch(
      host.sessionUi[targetId],
      path,
      opts?.line ?? null,
      opts?.baseFile,
      opts?.preview === true,
    );
    host.patchSessionUiState(targetId, patch);
    host.previewJumpSeq += 1;
  }

  openDiff(host: CompanionHost, input: OpenDiffTabInput): void {
    const sid = host.selectedSession?.id;
    if (sid !== undefined) host.patchSessionUiState(sid, openDiffTabPatch(host.sessionUi[sid], input));
  }

  pinTab(host: CompanionHost, tabId?: string): void {
    const sid = host.selectedSession?.id;
    const id = tabId ?? host.activeTab?.id ?? null;
    if (sid === undefined || id === null) return;
    const patch = pinPreviewTabPatch(host.sessionUi[sid], id);
    if (patch !== null) host.patchSessionUiState(sid, patch);
  }
}
