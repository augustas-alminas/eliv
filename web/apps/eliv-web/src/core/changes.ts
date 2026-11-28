/** A run of Changes repos under one task heading (`null`: repos that belong to no task). */
export interface TaskGroup<T> {
  readonly task: string | null;
  readonly items: readonly T[];
}

/**
 * Groups repos under their task in first-appearance order, so the most recently changed task leads; repos that belong
 * to no task (shared checkouts) come after every task.
 */
export function groupByTask<T extends { readonly task?: string | null }>(items: readonly T[]): readonly TaskGroup<T>[] {
  const order: (string | null)[] = [];
  const byTask = new Map<string | null, T[]>();
  for (const item of items) {
    const task = item.task ?? null;
    const list = byTask.get(task);
    if (list === undefined) {
      byTask.set(task, [item]);
      order.push(task);
    } else {
      list.push(item);
    }
  }
  const tasksFirst = [...order.filter((task) => task !== null), ...order.filter((task) => task === null)];
  return tasksFirst.map((task) => ({ task, items: byTask.get(task) ?? [] }));
}

/** A repo's name in Changes: the repo folder under its task heading, else its label without `repos/` or `worktrees/`. */
export function repoDisplayName(label: string, task: string | null): string {
  if (task !== null) return label.split('/').findLast((part) => part !== '') ?? label;
  return label.replace(/^(?:worktrees|repos)\//u, '');
}

/** Whether a repo's branch says anything its task heading does not (`dev/<task>` under `<task>` does not). */
export function branchAddsInfo(branch: string | null, task: string | null): boolean {
  if (branch === null) return false;
  return task === null || (branch !== task && !branch.endsWith(`/${task}`));
}
