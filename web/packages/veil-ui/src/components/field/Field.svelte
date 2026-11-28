<script module lang="ts">
  /** What a field hands its control, so the label, hint and error reach it by id. */
  export interface FieldWiring {
    readonly id: string;
    readonly describedBy: string | undefined;
    readonly invalid: boolean;
  }
</script>

<script lang="ts">
  import type { Snippet } from 'svelte';
  import { Icon } from '../icon';
  import './field.css';

  let {
    label,
    hint,
    error,
    children,
  }: {
    label: string;
    hint?: string | undefined;
    /** Why the value cannot be used, in words that say how to fix it. */
    error?: string | undefined;
    children: Snippet<[FieldWiring]>;
  } = $props();

  const id = $props.id();
  const hintId = `${id}-hint`;
  const errorId = `${id}-error`;
  const describedBy = $derived(
    [hint === undefined ? null : hintId, error === undefined ? null : errorId].filter(Boolean).join(' ') || undefined,
  );
</script>

<div class="vl-field">
  <label class="vl-field-label" for={id}>{label}</label>
  {@render children({ id, describedBy, invalid: error !== undefined })}
  {#if hint !== undefined}<span class="vl-field-hint" id={hintId}>{hint}</span>{/if}
  {#if error !== undefined}
    <span class="vl-field-error" id={errorId}><Icon name="alert" />{error}</span>
  {/if}
</div>
