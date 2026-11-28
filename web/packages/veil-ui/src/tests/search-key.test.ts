import type { ComponentProps } from 'svelte';
import { render } from 'svelte/server';
import { describe, expect, it } from 'vitest';
import Search from '../components/search/Search.svelte';
import { captures } from './sources';

/* A search field's key is two things: the hint drawn at its end, and the name assistive technology hears, which must
   be a key name in ARIA's syntax. A glyph or a spaced "Ctrl K" is not one. */

const announced = (html: string): string | undefined => /aria-keyshortcuts="([^"]*)"/u.exec(html)?.[1];
const shown = (html: string): string[] => captures(html, /<kbd class="vl-kbd">([^<]*)<\/kbd>/gu);

describe('a search field and its key', () => {
  it('shows the hint and announces the key by its ARIA name', () => {
    const { body } = render(Search, { props: { label: 'Search commands', shortcut: 'Ctrl K', keys: 'Control+K' } });
    expect(shown(body)).toEqual(['Ctrl K']);
    expect(announced(body)).toBe('Control+K');
  });

  it('announces a key it does not show', () => {
    const { body } = render(Search, { props: { label: 'Search reports', keys: '/' } });
    expect(shown(body)).toEqual([]);
    expect(announced(body)).toBe('/');
  });

  it('neither shows nor announces a key it was not given', () => {
    const { body } = render(Search, { props: { label: 'Search the log' } });
    expect(shown(body)).toEqual([]);
    expect(announced(body)).toBeUndefined();
  });

  it('cannot show a hint without its ARIA name', () => {
    // @ts-expect-error A shown hint needs `keys`, so it is never shown unannounced.
    const props: ComponentProps<typeof Search> = { label: 'Search apps', shortcut: '/' };
    // Forced past the type, the hint is shown and not announced: what the type rules out.
    const { body } = render(Search, { props });
    expect(shown(body)).toEqual(['/']);
    expect(announced(body)).toBeUndefined();
  });
});
