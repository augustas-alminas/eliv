<script lang="ts">
  import { Icon, type IconName } from '../icon';
  import './identity.css';

  let {
    icon,
    name,
    meta,
  }: {
    icon: IconName;
    /** A project, a profile, or a session. */
    name: string;
    meta?: string;
  } = $props();
</script>

<div class="vl-identity">
  <span class="vl-identity-icon"><Icon name={icon} size="lg" /></span>
  <div class="vl-identity-text">
    <div class="vl-identity-name">{name}</div>
    {#if meta !== undefined}<div class="vl-identity-meta">{meta}</div>{/if}
  </div>
</div>
