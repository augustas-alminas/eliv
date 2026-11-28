/* oxlint-disable prefer-readonly-parameter-types -- Svelte context provider for the live WorkbenchStore */
import { getContext, setContext } from 'svelte';
import type { WorkbenchStore } from './store.svelte';

const CONTEXT_KEY = Symbol('eliv-workbench-store');

export function provideWorkbench(store: WorkbenchStore): WorkbenchStore {
  return setContext(CONTEXT_KEY, store);
}

export function useWorkbench(): WorkbenchStore {
  const store = getContext<WorkbenchStore | undefined>(CONTEXT_KEY);
  if (store === undefined) throw new Error('useWorkbench requires provideWorkbench above it');
  return store;
}
