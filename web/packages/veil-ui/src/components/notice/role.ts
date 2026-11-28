export type NoticeTone = 'info' | 'ok' | 'warn' | 'fail';

/** How a notice is announced: a problem interrupts, a fact waits its turn, and one already on screen when its view
 * opens, rather than arriving while the reader is there, is not announced at all. */
export function noticeRole(tone: NoticeTone, announce: boolean): 'alert' | 'status' | undefined {
  if (!announce) return undefined;
  return tone === 'fail' || tone === 'warn' ? 'alert' : 'status';
}
