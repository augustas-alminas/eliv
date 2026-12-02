/* oxlint-disable prefer-readonly-parameter-types -- binds live WorkbenchStore and Toaster callbacks */
import type { Toaster } from 'veil-ui';
import { buildSessionLifecycleMenuEntries, type SessionMenuAction, type SessionView, type WorkbenchStore } from '$core';

/**
 * The session's lifecycle actions (stop or resume, cancel a delegation, settle or reopen), used by the command
 * palette so lifecycle actions follow the same rules as the rail menus.
 */
export function buildSessionLifecycleEntries(
  store: WorkbenchStore,
  session: SessionView,
  toaster: Toaster,
): readonly SessionMenuAction[] {
  return buildSessionLifecycleMenuEntries(store, session, toaster, { verboseSettle: true });
}
