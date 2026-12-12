/* oxlint-disable prefer-readonly-parameter-types -- binds live WorkbenchStore and Toaster callbacks */
import type { PaletteCommand, Toaster } from 'veil-ui';
import { basename, sessionJumpEntries, type WorkbenchStore, type WorkspaceTab } from '$core';
import { desktopUpdateCommands, profileUpdateCommands } from './palette-update-commands';
import { buildSessionLifecycleEntries } from './titlebar-menu';

/** Outputs past this many stay out of the palette; Activity still lists them all. */
const OUTPUT_LIMIT = 50;
/** How many open/settled sessions and inline project entries show before the user starts typing. */
const OPEN_VISIBLE = 6;
const SETTLED_VISIBLE = 3;
const PROJECTS_INLINE_LIMIT = 6;

function jumpCommand(
  store: WorkbenchStore,
  entry: ReturnType<typeof sessionJumpEntries>[number],
  searchOnly: boolean,
): PaletteCommand {
  const base: PaletteCommand = {
    id: `jump:${entry.sessionId}`,
    label: entry.label,
    group: entry.group,
    words: entry.words,
    act: () => {
      store.selectSession(entry.sessionId);
    },
  };
  return searchOnly ? { ...base, searchOnly: true } : base;
}

function jumpCommands(store: WorkbenchStore): readonly PaletteCommand[] {
  const projectName = (projectId: string): string | undefined => store.projectById.get(projectId)?.name;
  const currentId = store.view === 'terminal' ? store.selectedSessionId : null;
  let openSeen = 0;
  let settledSeen = 0;
  return sessionJumpEntries(store.sessions, projectName, currentId).map((entry) => {
    const searchOnly = entry.group === 'Sessions' ? openSeen++ >= OPEN_VISIBLE : settledSeen++ >= SETTLED_VISIBLE;
    return jumpCommand(store, entry, searchOnly);
  });
}

function currentSessionCommands(
  store: WorkbenchStore,
  toaster: Toaster,
  rename: (sessionId: string) => void,
): readonly PaletteCommand[] {
  const session = store.selectedSession;
  if (store.view !== 'terminal' || session === undefined) return [];
  const group = 'This session';
  const out: PaletteCommand[] = [];
  if (session.pty_alive) {
    const toTranscript = store.sessionMode === 'terminal';
    out.push({
      id: 'session:mode',
      label: toTranscript ? 'Show transcript' : 'Show terminal',
      group,
      icon: toTranscript ? 'book' : 'terminal',
      act: () => {
        store.setSessionMode(toTranscript ? 'transcript' : 'terminal');
      },
    });
  }
  for (const entry of buildSessionLifecycleEntries(store, session, toaster)) {
    const icon = entry.icon === undefined ? {} : { icon: entry.icon };
    out.push({ id: `session:${entry.label}`, label: entry.label, group, ...icon, act: entry.act });
  }
  out.push({
    id: 'session:rename',
    label: 'Rename session…',
    group,
    icon: 'tag',
    act: () => {
      rename(session.id);
    },
  });
  return out;
}

function goCommand(
  id: string,
  label: string,
  icon: NonNullable<PaletteCommand['icon']>,
  act: () => void,
  extra?: Readonly<{ keys?: readonly string[]; words?: readonly string[] }>,
): PaletteCommand {
  return { id, label, group: 'Go to', icon, act, ...extra };
}

function settingsNavCommands(store: WorkbenchStore): readonly PaletteCommand[] {
  return [
    goCommand(
      'go:settings',
      'Settings',
      'sliders',
      () => {
        store.openSettings();
      },
      { words: ['projects', 'profiles', 'harnesses', 'terminal'] },
    ),
    goCommand(
      'go:profiles',
      'Manage profiles',
      'sliders',
      () => {
        store.openSettings('profiles');
      },
      { words: ['claude', 'codex', 'agy', 'pi', 'shell', 'cli', 'presets', 'harnesses'] },
    ),
  ];
}

function navigationCommands(store: WorkbenchStore): readonly PaletteCommand[] {
  return [
    goCommand(
      'go:new',
      'New session…',
      'plus',
      () => {
        store.openNewSession();
      },
      { keys: ['Ctrl', 'N'] },
    ),
    goCommand('go:overview', 'Overview', 'activity', () => {
      store.openOverview();
    }),
    goCommand(
      'go:usage',
      'Usage',
      'activity',
      () => {
        store.openUsage();
      },
      { keys: ['Ctrl', 'U'], words: ['tokens', 'cost', 'cache', 'pricing', 'analytics', 'spend'] },
    ),
    goCommand(
      'go:search',
      'Search transcripts…',
      'search',
      () => {
        store.view = 'search';
      },
      { words: ['find', 'grep', 'history'] },
    ),
    ...settingsNavCommands(store),
    ...desktopUpdateCommands(store),
  ];
}

function sideTerminalCommands(store: WorkbenchStore, toaster: Toaster): readonly PaletteCommand[] {
  const group = 'Layout';
  return [
    {
      id: 'layout:side-terminal',
      label: store.previewOpen && store.activeTab?.kind === 'terminal' ? 'Hide side terminal' : 'Open side terminal',
      group,
      icon: 'terminal',
      keys: ['Ctrl', '`'],
      act: () => {
        void store.openSideTerminal(undefined, toaster);
      },
    },
    {
      id: 'layout:new-side-terminal',
      label: 'New side terminal',
      group,
      icon: 'terminal',
      act: () => {
        void store.openSideTerminal({ forceNew: true }, toaster);
      },
    },
  ];
}

/** Center or fill, offered only where the stage is wide enough for the two to differ. */
function wideTerminalCommands(store: WorkbenchStore): readonly PaletteCommand[] {
  if (!store.workbenchLayout.soloTerminalIsWide) return [];
  const fills = store.termPrefs.wideLayout === 'fill';
  return [
    {
      id: 'layout:wide-terminal',
      label: fills ? 'Center terminal' : 'Fill window with terminal',
      group: 'Layout',
      act: () => {
        store.termPrefs.setWideLayout(fills ? 'center' : 'fill');
      },
    },
  ];
}

function panelCommands(store: WorkbenchStore, toaster: Toaster): readonly PaletteCommand[] {
  if (store.view !== 'terminal' || store.selectedSession === undefined) return [];
  const group = 'Layout';
  const out: PaletteCommand[] = [
    ...sideTerminalCommands(store, toaster),
    {
      id: 'layout:files',
      label: store.previewOpen ? 'Hide panel' : 'Show panel',
      group,
      words: ['files', 'preview', 'workspace'],
      keys: ['Ctrl', 'Shift', 'F'],
      act: () => {
        store.togglePreview();
      },
    },
    {
      id: 'layout:session',
      label: store.sessionSidebarOpen ? 'Hide activity' : 'Show activity',
      group,
      icon: 'activity',
      words: ['session', 'sidebar', 'inspector', 'outputs', 'changes', 'actions'],
      keys: ['Ctrl', 'Shift', 'I'],
      act: () => {
        store.toggleSessionSidebar();
      },
    },
  ];
  if (!store.previewOpen) return [...out, ...wideTerminalCommands(store)];
  out.push(
    {
      id: 'layout:tree',
      label: store.fileTreeOpen ? 'Hide file tree' : 'Show file tree',
      group,
      act: () => {
        store.toggleFileTree();
      },
    },
    {
      id: 'layout:wide',
      label: store.previewIsWide ? 'Narrow panel' : 'Widen panel',
      group,
      act: () => {
        store.togglePreviewWide();
      },
    },
  );
  return out;
}

function railCommands(store: WorkbenchStore): readonly PaletteCommand[] {
  const group = 'Layout';
  const flat = store.railMode === 'flat';
  return [
    {
      id: 'layout:rail',
      label: store.railCollapsed ? 'Show session list' : 'Hide session list',
      group,
      icon: 'menu',
      keys: ['Ctrl', 'B'],
      act: () => {
        store.toggleRail();
      },
    },
    {
      id: 'layout:rail-mode',
      label: flat ? 'Group sessions by project' : 'List sessions flat',
      group,
      icon: 'layers',
      act: () => {
        store.setRailMode(flat ? 'grouped' : 'flat');
      },
    },
  ];
}

function tabName(tab: WorkspaceTab): string {
  if (tab.kind === 'terminal') return tab.title;
  return tab.kind === 'file' ? basename(tab.path) : `${basename(tab.relPath)} diff`;
}

function tabIcon(tab: WorkspaceTab): 'terminal' | 'commit' | 'file' {
  if (tab.kind === 'terminal') return 'terminal';
  return tab.kind === 'diff' ? 'commit' : 'file';
}

function tabSearchWord(tab: WorkspaceTab): string {
  if (tab.kind === 'terminal') return tab.cwd;
  return tab.kind === 'file' ? tab.path : tab.filePath;
}

function projectActionCommands(store: WorkbenchStore, toaster: Toaster): readonly PaletteCommand[] {
  if (store.view !== 'terminal' || store.selectedSession === undefined) return [];
  const project = store.projectById.get(store.selectedSession.project_id);
  if (project === undefined || project.actions.length === 0) return [];
  return project.actions.map((action) => ({
    id: `action:${project.id}:${action.id}`,
    label: `Run: ${action.label}`,
    group: 'Project actions',
    icon: action.mode === 'terminal' ? 'terminal' : 'play',
    words: [action.command, ...(action.cwd === null ? [] : [action.cwd])],
    act: () => {
      void store.runProjectAction(project, action, toaster);
    },
  }));
}

function fileCommands(store: WorkbenchStore): readonly PaletteCommand[] {
  if (store.view !== 'terminal' || store.selectedSession === undefined) return [];
  const group = 'Files';
  const active = store.activeTab;
  const out: PaletteCommand[] = store.openTabs
    .filter((tab) => tab.id !== active?.id)
    .map((tab) => ({
      id: `tab:${tab.id}`,
      label: `Switch to ${tabName(tab)}`,
      group,
      icon: tabIcon(tab),
      words: [tabSearchWord(tab)],
      act: () => {
        store.selectPreviewTab(tab.id);
      },
    }));
  if (active !== null) {
    out.push({
      id: 'tab:close',
      label: `Close ${tabName(active)}`,
      group,
      icon: 'x',
      act: () => {
        store.closePreviewTab(active.id);
      },
    });
  }
  for (const file of store.sessionFiles.slice(0, OUTPUT_LIMIT)) {
    out.push({
      id: `output:${String(file.id)}`,
      label: `Open ${basename(file.path)}`,
      group,
      icon: 'file',
      words: [file.rel_path ?? file.path],
      act: () => {
        store.openPreviewFile(file.path, { line: file.line });
      },
    });
  }
  return out;
}

function projectSettingsCommand(
  store: WorkbenchStore,
  id: string,
  name: string,
  rootPath: string,
  searchOnly: boolean,
): PaletteCommand {
  const base: PaletteCommand = {
    id: `project:settings:${id}`,
    label: `Project settings: ${name}`,
    group: 'Projects',
    icon: 'sliders',
    words: [rootPath],
    act: () => {
      store.openSettings('projects', id);
    },
  };
  return searchOnly ? { ...base, searchOnly: true } : base;
}

function projectCommands(store: WorkbenchStore): readonly PaletteCommand[] {
  const searchOnly = store.projects.length > PROJECTS_INLINE_LIMIT;
  return [
    {
      id: 'project:add',
      label: 'Add project…',
      group: 'Projects',
      icon: 'folder',
      act: () => {
        store.openAddProject();
      },
    },
    ...store.projects.map((project) =>
      projectSettingsCommand(store, project.id, project.name, project.root_path, searchOnly),
    ),
  ];
}

/**
 * Everything the palette offers, in the order its groups appear: open sessions to jump to, the session on screen,
 * navigation, layout, files and projects, then recent settled sessions last.
 */
export function buildPaletteCommands(
  store: WorkbenchStore,
  toaster: Toaster,
  rename: (sessionId: string) => void,
): readonly PaletteCommand[] {
  const jumps = jumpCommands(store);
  return [
    ...jumps.filter((command) => command.group === 'Sessions'),
    ...currentSessionCommands(store, toaster, rename),
    ...projectActionCommands(store, toaster),
    ...navigationCommands(store),
    ...profileUpdateCommands(store, toaster),
    ...railCommands(store),
    ...panelCommands(store, toaster),
    ...fileCommands(store),
    ...projectCommands(store),
    ...jumps.filter((command) => command.group === 'Settled'),
  ];
}
