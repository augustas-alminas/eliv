/** Copies text for the reader. Rejects when the platform refuses, so the caller can say so instead of claiming it. */
export async function copyText(text: string): Promise<void> {
  if (typeof navigator === 'undefined' || navigator.clipboard === undefined) {
    throw new Error('Clipboard not available');
  }
  await navigator.clipboard.writeText(text);
}
