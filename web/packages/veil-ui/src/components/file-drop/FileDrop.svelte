<script lang="ts">
  import { Button } from '../button';
  import { Icon } from '../icon';
  import { DropControl, type DropMode } from './drop.svelte';
  import { formatSize } from './file';
  import '../button/button.css';
  import './file-drop.css';

  let {
    title,
    hint,
    label,
    accept,
    wrongType = 'Not an accepted type',
    multiple = false,
    onfiles,
    file = $bindable(),
    error = $bindable(),
    disabled = false,
  }: DropMode & {
    /** What goes here, as an instruction: "Drop a ZIP archive here", "Drop files or a folder". */
    title?: string;
    /** What it must be: "Up to 200 MB". */
    hint?: string;
    /** The zone's name for a screen reader, where its title is one several zones share: "Add files to slot 1". */
    label?: string;
    /** The file input's accept list: ".zip". A drop is checked against it as well. */
    accept?: string;
    /** What a file of another type is: "Not a ZIP archive". The zone adds its name, or for several, their count. */
    wrongType?: string;
    /** A single zone's file. A multiple zone hands its files to `onfiles` and keeps waiting, since more may follow. */
    file?: File | undefined;
    /** Why a file was refused. The zone sets it for a wrong type; the app sets it for what only it can check. */
    error?: string | undefined;
    disabled?: boolean;
  } = $props();

  const id = $props.id();
  const drop = new DropControl(
    () => ({ accept, wrongType, disabled, multiple }),
    (taken, problem) => {
      error = problem;
      if (!multiple) file = taken[0];
      else if (taken.length > 0) onfiles?.(taken);
    },
  );
  const state = $derived.by(() => {
    if (drop.over) return 'over';
    if (error !== undefined) return 'error';
    return file === undefined || multiple ? 'idle' : 'chosen';
  });
  const noted = $derived(state === 'chosen' || state === 'error' || hint !== undefined);
  const named = $derived(title ?? (multiple ? 'Drop files or a folder here' : 'Drop a file here'));
</script>

<!-- A multiple zone's title names a folder as well ("Drop files or a folder"), so its chooser follows a comma. -->
{#snippet choose()}{multiple ? ', or ' : ' or '}<span class="vl-drop-choose">{multiple ? 'choose files' : 'choose a file'}</span>{/snippet}

<div
  class="vl-drop"
  data-state={state}
  data-disabled={disabled ? '' : undefined}
  role="group"
  aria-label={label}
  aria-labelledby={label === undefined ? `${id}-title` : undefined}
  ondragenter={drop.ondragenter}
  ondragover={drop.ondragover}
  ondragleave={drop.ondragleave}
  ondrop={drop.ondrop}
>
  <input
    class="vl-drop-input"
    type="file"
    {id}
    {accept}
    {multiple}
    {disabled}
    aria-label={label}
    aria-labelledby={label === undefined ? `${id}-title` : undefined}
    aria-describedby={noted ? `${id}-note` : undefined}
    bind:this={drop.input}
    onchange={drop.onchange}
  />
  <div class="vl-drop-inner">
    <label class="vl-drop-target" for={id}>
      <Icon name={state === 'error' ? 'alert' : state === 'chosen' ? 'file' : 'upload'} size="lg" />
      <span class="vl-drop-words">
        {#if state === 'chosen' && file !== undefined}
          <span class="vl-drop-title" data-name="" id={`${id}-title`}>{file.name}</span>
          <span class="vl-drop-note" id={`${id}-note`}>{formatSize(file.size)}</span>
        {:else if state === 'error'}
          <span class="vl-drop-title" id={`${id}-title`} role="alert">{error}</span>
          <span class="vl-drop-note" id={`${id}-note`}>{named}{@render choose()}</span>
        {:else}
          <span class="vl-drop-title" id={`${id}-title`}
            >{named}{#if !disabled}<span class="vl-drop-or">{@render choose()}</span>{/if}</span
          >
          {#if hint !== undefined}<span class="vl-drop-note" id={`${id}-note`}>{hint}</span>{/if}
        {/if}
      </span>
    </label>
    {#if state === 'chosen'}
      <span class="vl-drop-acts">
        <label class="vl-button" data-size="sm" for={id}>Replace</label>
        <Button size="sm" variant="ghost" onclick={drop.clear}>Remove</Button>
      </span>
    {/if}
  </div>
</div>
