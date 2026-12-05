<script lang="ts">
  import { Icon } from 'veil-ui';
  import { formatBytes } from '$core';
  import type { AttachmentsControl, PendingUpload } from './attachments-control.svelte';
  import './draft-attachments.css';

  let { files }: { files: AttachmentsControl } = $props();

  function progressText(upload: PendingUpload): string {
    return upload.progress === null ? 'Copying' : `${String(Math.round(upload.progress * 100))}%`;
  }
</script>

{#if files.hasFiles}
  <ul class="eliv-dr-files" aria-label="Attached files">
    {#each files.saved as attachment (attachment.id)}
      {@const preview = files.preview(attachment)}
      <li class="eliv-dr-file" title={`${attachment.name} · ${formatBytes(attachment.size)}`}>
        {#if preview === null}
          <span class="eliv-dr-file-icon"><Icon name="file" /></span>
        {:else}
          <img class="eliv-dr-file-thumb" src={preview} alt="" />
        {/if}
        <span class="eliv-dr-file-name">{attachment.name}</span>
        <span class="eliv-dr-file-size">{formatBytes(attachment.size)}</span>
        <button
          type="button"
          class="eliv-dr-file-x"
          aria-label={`Remove ${attachment.name}`}
          onclick={() => void files.remove(attachment)}
        >
          <Icon name="x" />
        </button>
      </li>
    {/each}
    {#each files.pending as upload (upload.key)}
      <li class="eliv-dr-file" data-pending="" title={upload.name}>
        <span class="eliv-dr-file-icon"><Icon name="upload" /></span>
        <span class="eliv-dr-file-name">{upload.name}</span>
        <span class="eliv-dr-file-size">{progressText(upload)}</span>
        {#if upload.abort !== null}
          <button
            type="button"
            class="eliv-dr-file-x"
            aria-label={`Cancel ${upload.name}`}
            onclick={() => {
              files.cancel(upload);
            }}
          >
            <Icon name="x" />
          </button>
        {/if}
        <span class="eliv-dr-file-bar" style:width={`${String(Math.round((upload.progress ?? 0) * 100))}%`}></span>
      </li>
    {/each}
  </ul>
{/if}
