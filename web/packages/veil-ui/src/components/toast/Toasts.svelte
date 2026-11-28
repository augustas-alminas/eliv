<script lang="ts">
  import type { Snippet } from 'svelte';
  import { Icon } from '../icon';
  import { provideToaster, Toaster } from './toaster.svelte';
  import './toasts.css';

  let {
    children,
  }: {
    /** The app: anything inside can show a toast through useToaster(). */
    children: Snippet;
  } = $props();

  const toaster = provideToaster(new Toaster());
</script>

{@render children()}

<section class="vl-toasts" aria-label="Notifications" role="status" aria-live="polite">
  {#each toaster.toasts as toast (toast.id)}
    <div
      class="vl-toast"
      role="presentation"
      onpointerenter={() => toaster.hold(toast.id)}
      onpointerleave={() => toaster.release(toast.id)}
      onfocusin={() => toaster.hold(toast.id)}
      onfocusout={() => toaster.release(toast.id)}
    >
      <span class="vl-toast-message">{toast.message}</span>
      {#if toast.action !== undefined}
        {@const action = toast.action}
        <button
          class="vl-toast-act"
          type="button"
          onclick={() => {
            action.act();
            toaster.dismiss(toast.id);
          }}>{action.label}</button
        >
      {/if}
      <button class="vl-toast-act" type="button" aria-label="Dismiss" onclick={() => toaster.dismiss(toast.id)}><Icon name="x" /></button>
    </div>
  {/each}
</section>
