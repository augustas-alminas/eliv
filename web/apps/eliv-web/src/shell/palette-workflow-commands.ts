/* oxlint-disable prefer-readonly-parameter-types -- binds live WorkbenchStore navigation callbacks */
import type { PaletteCommand } from 'veil-ui';
import type { WorkbenchStore } from '$core';

function pinnedWorkflowCommands(store: WorkbenchStore): readonly PaletteCommand[] {
  return store.workflows.pinnedActionBindings.map((binding) => {
    const projectName =
      binding.project_id === null ? 'Global' : (store.projectById.get(binding.project_id)?.name ?? '');
    return {
      id: `wf-action:${binding.id}`,
      label: `Run Action: ${binding.name}`,
      group: 'Workflows',
      icon: 'play',
      words: [projectName, 'workflow', 'action'],
      act: () => {
        store.openWorkflows('actions', binding.id);
      },
    };
  });
}

/** Command palette entries for Workflows, Run Action, Workflows settings, and pinned project workflows. */
export function workflowPaletteCommands(store: WorkbenchStore): readonly PaletteCommand[] {
  return [
    {
      id: 'go:workflows',
      label: 'Open Workflows',
      group: 'Go to',
      icon: 'layers',
      words: ['automation', 'studio', 'agents', 'dag', 'runs'],
      act: () => {
        store.openWorkflows('actions');
      },
    },
    {
      id: 'go:run-action',
      label: 'Run Action…',
      group: 'Go to',
      icon: 'play',
      keys: ['Ctrl', 'Shift', 'A'],
      words: ['workflow', 'triage', 'screenshots', 'action'],
      act: () => {
        store.openWorkflows('actions');
      },
    },
    {
      id: 'go:workflows-settings',
      label: 'Workflows settings',
      group: 'Go to',
      icon: 'layers',
      words: [
        'api',
        'backends',
        'openai',
        'ollama',
        'anthropic',
        'gemini',
        'keyring',
        'secrets',
        'tokens',
        'workflows',
      ],
      act: () => {
        store.openSettings('workflows');
      },
    },
    ...pinnedWorkflowCommands(store),
  ];
}
