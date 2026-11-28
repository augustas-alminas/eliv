<script module lang="ts">
  export type DiffLine =
    | { readonly kind: 'hunk'; readonly text: string }
    | { readonly kind: 'same' | 'add' | 'del'; readonly old?: number; readonly new?: number; readonly text: string };
</script>

<script lang="ts">
  import { Icon } from '../icon';
  import './diff.css';

  let {
    file,
    note,
    lines,
  }: {
    file: string;
    /** "main → feat/auth" */
    note?: string;
    lines: readonly DiffLine[];
  } = $props();

  const sign = { same: ' ', add: '+', del: '−' } as const;
  // A label on a bare span is not read, so the kind is said in hidden words; an unchanged line says nothing extra.
  const said = { same: '', add: 'added', del: 'removed' } as const;
</script>

<figure class="vl-diff">
  <figcaption class="vl-diff-head"><Icon name="file" /><span class="vl-diff-file">{file}</span>{#if note !== undefined}<span class="vl-diff-note">{note}</span>{/if}</figcaption>
  {#each lines as line, index (index)}
    {#if line.kind === 'hunk'}
      <div class="vl-diff-hunk">{line.text}</div>
    {:else}
      <div class="vl-diff-line" data-kind={line.kind}>
        <span class="vl-diff-n">{line.old ?? ''}</span>
        <span class="vl-diff-n">{line.new ?? ''}</span>
        <span class="vl-diff-sign" aria-hidden="true">{sign[line.kind]}</span>
        {#if said[line.kind] !== ''}<span class="vl-diff-said">{said[line.kind]}</span>{/if}
        <span class="vl-diff-text">{line.text}</span>
      </div>
    {/if}
  {/each}
</figure>
