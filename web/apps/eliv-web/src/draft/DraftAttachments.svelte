<script lang="ts">
  import { Icon } from 'veil-ui';
  import { attachmentExtension, formatBytes } from '$core';
  import type { AttachmentsControl, PendingUpload } from './attachments-control.svelte';
  import './draft-attachments.css';

  let { files }: { files: AttachmentsControl } = $props();

  function progressText(upload: PendingUpload): string {
    return upload.progress === null ? 'Copying' : `${String(Math.round(upload.progress * 100))}%`;
  }

  function fileMeta(name: string, size: number): string {
    const ext = attachmentExtension(name);
    return ext === null ? formatBytes(size) : `${ext} · ${formatBytes(size)}`;
  }
</script>

{#if files.hasFiles}
  <ul class="eliv-dr-files" data-disabled={files.takesFiles ? undefined : ''} aria-label="Attached files">
    {#each files.saved as attachment (attachment.id)}
      {@const preview = files.preview(attachment)}
      {@const ext = attachmentExtension(attachment.name)}
      {#if preview !== null}
        <li class="eliv-dr-tile" title={`${attachment.name} · ${formatBytes(attachment.size)}`}>
          <div class="eliv-dr-tile-frame">
            <img class="eliv-dr-tile-img" src={preview} alt={attachment.name} />
          </div>
          <button
            type="button"
            class="eliv-dr-file-x"
            aria-label={`Remove ${attachment.name}`}
            onclick={() => void files.remove(attachment)}
          >
            <Icon name="x" />
          </button>
        </li>
      {:else}
        <li class="eliv-dr-file" title={`${attachment.name} · ${formatBytes(attachment.size)}`}>
          <span class="eliv-dr-file-badge" aria-hidden="true">
            {#if ext !== null}
              {ext}
            {:else}
              <Icon name="file" />
            {/if}
          </span>
          <span class="eliv-dr-file-meta">
            <span class="eliv-dr-file-name">{attachment.name}</span>
            <span class="eliv-dr-file-size">{fileMeta(attachment.name, attachment.size)}</span>
          </span>
          <button
            type="button"
            class="eliv-dr-file-x"
            aria-label={`Remove ${attachment.name}`}
            onclick={() => void files.remove(attachment)}
          >
            <Icon name="x" />
          </button>
        </li>
      {/if}
    {/each}
    {#each files.pending as upload (upload.key)}
      {#if upload.preview !== null}
        <li class="eliv-dr-tile" data-pending="" title={`${upload.name} · ${progressText(upload)}`}>
          <div class="eliv-dr-tile-frame">
            <img class="eliv-dr-tile-img" src={upload.preview} alt={upload.name} />
            <span class="eliv-dr-file-bar" style:width={`${String(Math.round((upload.progress ?? 0) * 100))}%`}></span>
          </div>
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
        </li>
      {:else}
        <li class="eliv-dr-file" data-pending="" title={upload.name}>
          <span class="eliv-dr-file-badge" aria-hidden="true"><Icon name="upload" /></span>
          <span class="eliv-dr-file-meta">
            <span class="eliv-dr-file-name">{upload.name}</span>
            <span class="eliv-dr-file-size">{progressText(upload)}</span>
          </span>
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
      {/if}
    {/each}
  </ul>
{/if}
