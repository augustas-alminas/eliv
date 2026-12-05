/* oxlint-disable prefer-readonly-parameter-types -- Map entries are mutable tuples; they are read here and never written */
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';
import { appCopy, breaches, shownCopy } from '../core/app-copy';

/**
 * Component templates held to the content rules: no shown line past twelve words, none that explains.
 */

const WORKSPACE = fileURLToPath(new URL('../../../../', import.meta.url));
const ROOTS = ['packages/veil-ui/src', 'packages/veil-graph/src'];

describe('what a template shows', () => {
  it('reads text between tags and the static values a reader meets, never script, style or expressions', () => {
    const source = `<script>const long = 'a b c d e f g h i j k l m n';</script>
      <Row title="Listen port" desc="Applies after a daemon restart." aria-label={label} />
      <p>Updated {when} by installer</p>
      <code>&lt;tag&gt;</code>
      <style>.x { content: 'not shown at all, however long this line becomes'; }</style>`;
    expect(shownCopy(source)).toEqual([
      'Listen port',
      'Applies after a daemon restart.',
      'Updated by installer',
      'tag',
    ]);
  });

  it('flags a line that runs long or explains, and passes a fact or an instruction', () => {
    expect(breaches(['Applies after a daemon restart.', 'Configure a profile in Settings.'])).toEqual([]);
    expect(breaches(['The port stays local; remote connections are rejected.'])).toHaveLength(1);
    expect(breaches(['Retry, so the connection resumes.'])).toHaveLength(1);
    expect(breaches(['one two three four five six seven eight nine ten eleven twelve thirteen'])).toHaveLength(1);
  });
});

describe('the checked templates', () => {
  it('show no line that runs long or explains', () => {
    const found = [...appCopy(WORKSPACE, ROOTS)].map(([file, lines]) => `${file}: ${lines.join(' | ')}`);
    expect(found).toEqual([]);
  });
});
