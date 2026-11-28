/** The space scale's steps a layout may gap by, each as the token it reads. */
export const SPACE = {
  1: 'var(--vl-space-1)',
  2: 'var(--vl-space-2)',
  3: 'var(--vl-space-3)',
  4: 'var(--vl-space-4)',
  5: 'var(--vl-space-5)',
  6: 'var(--vl-space-6)',
  8: 'var(--vl-space-8)',
} as const;

export type SpaceStep = keyof typeof SPACE;
