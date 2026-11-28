import { readFileSync, readdirSync, statSync } from 'node:fs';

/** One stylesheet's text: a `.css` file, or one `<style>` block of a component, which Svelte scopes. */
export interface Sheet {
  readonly path: string;
  readonly css: string;
  readonly global: boolean;
}

/** Every sheet under a directory, `node_modules` aside. */
export function sheetsIn(dir: string): Sheet[] {
  return readdirSync(dir).flatMap((entry): Sheet[] => {
    const path = `${dir}/${entry}`;
    if (statSync(path).isDirectory()) return entry === 'node_modules' ? [] : sheetsIn(path);
    if (entry.endsWith('.css')) return [{ path, css: readFileSync(path, 'utf8'), global: true }];
    if (!entry.endsWith('.svelte')) return [];
    const blocks: Sheet[] = [];
    for (const [, css = ''] of readFileSync(path, 'utf8').matchAll(/<style[^>]*>([\s\S]*?)<\/style>/gu)) {
      blocks.push({ path, css, global: false });
    }
    return blocks;
  });
}
