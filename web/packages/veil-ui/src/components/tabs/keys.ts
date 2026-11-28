/* oxlint-disable prefer-readonly-parameter-types -- a keyboard event is a mutable browser interface */

/** Tabs move focus with the arrow keys, Home and End, and select as they move (automatic activation): a page's own
 * views are cheap to show. */
export function onTabKey(
  event: KeyboardEvent,
  values: readonly string[],
  current: string,
  select: (value: string) => void,
): void {
  const at = values.indexOf(current);
  const to =
    event.key === 'ArrowRight'
      ? at + 1
      : event.key === 'ArrowLeft'
        ? at - 1
        : event.key === 'Home'
          ? 0
          : event.key === 'End'
            ? values.length - 1
            : null;
  if (to === null) return;
  event.preventDefault();
  const next = values.at(((to % values.length) + values.length) % values.length);
  if (next === undefined) return;
  select(next);
  if (event.currentTarget instanceof HTMLElement)
    event.currentTarget.querySelector<HTMLElement>(`[data-value="${CSS.escape(next)}"]`)?.focus();
}
