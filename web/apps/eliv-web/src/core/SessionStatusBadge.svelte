<script lang="ts">
  import { Icon, Spinner } from 'veil-ui';
  import { sessionErrorDetail, sessionStatusBadge } from './status';
  import type { SessionView } from './types';
  import './session-status-badge.css';

  let {
    session,
    hideReady = false,
  }: {
    session: SessionView;
    /** Hide the default live Ready state (used in the session header bar where Terminal | Transcript already shows liveness). */
    hideReady?: boolean;
  } = $props();

  const model = $derived(sessionStatusBadge(session));
  const visible = $derived(!(hideReady && model.kind === 'ready'));
  const title = $derived(model.kind === 'fail' ? (sessionErrorDetail(session) ?? undefined) : undefined);
</script>

{#if visible}
  <span class="eliv-sstate" data-kind={model.kind} data-tone={model.tone} {title}>
    {#if model.kind === 'spinner'}
      <Spinner size="sm" tone={model.tone === 'info' ? 'info' : 'neutral'} />
    {:else if model.kind === 'warn'}
      <Icon name="alert" />
    {:else if model.kind === 'fail'}
      <Icon name="circle-x" />
    {:else if model.kind === 'ok'}
      <Icon name="check" />
    {:else if model.kind === 'ready'}
      <span class="eliv-sstate-pip" aria-hidden="true"></span>
    {/if}
    <span>{model.label}</span>
  </span>
{/if}
