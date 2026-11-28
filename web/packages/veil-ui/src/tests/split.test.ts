import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';
import { SplitControl, TWO_PANES } from '../components/split/split-control.svelte';
import { ROOT } from './sources';

describe('a split on a narrow window', () => {
  it('shows its list first, and the record once one is chosen', () => {
    const split = new SplitControl();
    expect(split.showing).toBe('list');
    split.showDetail();
    expect(split.showing).toBe('detail');
  });

  it('shows the record first when the view was opened on it, with the way back to the list', () => {
    const split = new SplitControl('detail');
    expect(split.showing).toBe('detail');
    split.showList();
    expect(split.showing).toBe('list');
  });
});

describe('a split following the record its address names', () => {
  it('shows the record once one is named, and the list once it is gone', () => {
    const split = new SplitControl('detail');
    split.follow(false);
    expect(split.showing).toBe('list');
    split.follow(true);
    expect(split.showing).toBe('detail');
  });

  it('takes the reader back to the list on the way back, whatever the address still names', () => {
    const split = new SplitControl('detail');
    split.back();
    expect(split.showing).toBe('list');
  });
});

describe('the width a split shows both panes from', () => {
  it('is the one its stylesheet narrows below', () => {
    const sheet = readFileSync(resolve(ROOT, 'components/split/split.css'), 'utf8');
    const from = Number(/min-width: (\d+)px/u.exec(TWO_PANES)?.[1]);
    expect(sheet).toContain(`@media (max-width: ${String(from - 1)}px)`);
  });
});
