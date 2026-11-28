<script lang="ts">
  import type { Theme, ThemeChoice as Choice } from '../../core/theme/theme.svelte';
  import { Segmented } from '../segmented';

  let { theme }: { theme: Theme } = $props();
</script>

<Segmented
  label="Theme"
  value={theme.choice}
  segments={[
    { value: 'light', label: 'Light', icon: 'sun', iconOnly: true },
    { value: 'auto', label: 'Match the system', icon: 'monitor', iconOnly: true },
    { value: 'dark', label: 'Dark', icon: 'moon', iconOnly: true },
  ]}
  onchange={(value) => theme.set(value as Choice)}
/>
