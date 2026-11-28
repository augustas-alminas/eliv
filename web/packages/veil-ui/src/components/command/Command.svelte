<script lang="ts">
  import { CopyButton } from '../copy-button';
  import './command.css';

  let {
    text,
    hint,
  }: {
    /** The command, exactly as it is typed. */
    text: string;
    /** What it needs first, in a line. */
    hint?: string;
  } = $props();
</script>

<div class="vl-command-set">
  <div class="vl-command">
    <code class="vl-command-text">{text}</code>
    <CopyButton {text} label="Copy the command" words />
  </div>
  {#if hint !== undefined}<span class="vl-command-hint">{hint}</span>{/if}
</div>
