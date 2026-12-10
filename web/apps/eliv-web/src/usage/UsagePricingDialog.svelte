<script lang="ts">
  import { Button, Dialog, Field, Input, Segmented, Select, type Segment, type SelectOption } from 'veil-ui';
  import { parseUsageRate, type ModelPrice, type ModelUsageSummary, type PricingCatalogEntry } from '$core';

  let {
    target = $bindable<ModelUsageSummary | null>(null),
    catalog,
    saving,
    onSave,
  }: {
    target: ModelUsageSummary | null;
    catalog: readonly PricingCatalogEntry[];
    saving: boolean;
    onSave: (model: string, opts: { readonly price?: ModelPrice | null; readonly alias?: string | null }) => void;
  } = $props();

  const MODES: readonly Segment[] = [
    { value: 'alias', label: 'Map to model' },
    { value: 'custom', label: 'Custom USD / 1M' },
  ];

  let open = $state(false);
  let mode = $state<'alias' | 'custom'>('alias');
  let aliasTarget = $state('free');
  let inputRate = $state('0');
  let outputRate = $state('0');
  let cacheReadRate = $state('0');
  let cacheWrite5mRate = $state('0');
  let cacheWrite1hRate = $state('0');
  let validationError = $state<string | null>(null);

  const catalogOptions = $derived<readonly SelectOption[]>(
    catalog.map((c) => ({
      value: c.id,
      label: `${c.label} ($${c.price.input_per_mtok} / $${c.price.output_per_mtok})`,
    })),
  );

  $effect(() => {
    const model = target;
    open = model !== null;
    if (model === null) return;
    validationError = null;
    mode = model.has_custom_price ? 'custom' : 'alias';
    aliasTarget = model.alias_target ?? model.catalog_id ?? catalog[0]?.id ?? 'free';
    const base = model.active_price;
    inputRate = String(base?.input_per_mtok ?? 0);
    outputRate = String(base?.output_per_mtok ?? 0);
    cacheReadRate = String(base?.cache_read_per_mtok ?? 0);
    cacheWrite5mRate = String(base?.cache_write_5m_per_mtok ?? 0);
    cacheWrite1hRate = String(base?.cache_write_1h_per_mtok ?? 0);
  });

  function handleSave(): void {
    if (target === null) return;
    if (mode === 'alias') {
      onSave(target.model, { price: null, alias: aliasTarget });
      return;
    }
    const inp = parseUsageRate(inputRate);
    const out = parseUsageRate(outputRate);
    const cr = parseUsageRate(cacheReadRate);
    const cw5 = parseUsageRate(cacheWrite5mRate);
    const cw1 = parseUsageRate(cacheWrite1hRate);
    if (inp === null || out === null || cr === null || cw5 === null || cw1 === null) {
      validationError = 'Enter non-negative USD rates per 1M tokens.';
      return;
    }
    onSave(target.model, {
      alias: null,
      price: {
        input_per_mtok: inp,
        output_per_mtok: out,
        cache_read_per_mtok: cr,
        cache_write_5m_per_mtok: cw5,
        cache_write_1h_per_mtok: cw1,
      },
    });
  }

  function handleReset(): void {
    if (target === null) return;
    onSave(target.model, { price: null, alias: null });
  }
</script>

<Dialog
  bind:open
  title={target === null ? 'Model pricing' : `Pricing for ${target.model}`}
  onclose={() => {
    target = null;
  }}
>
  <div class="eliv-usg-dialog-stack">
    <Segmented
      label="Pricing mode"
      value={mode}
      segments={MODES}
      onchange={(v) => {
        mode = v as 'alias' | 'custom';
        validationError = null;
      }}
    />

    {#if mode === 'alias'}
      <Field
        label="Map to catalog model"
        hint="Useful for preview codenames or local models (pick Free / Local for $0)."
      >
        {#snippet children(wiring)}
          <Select bind:value={aliasTarget} options={catalogOptions} {wiring} />
        {/snippet}
      </Field>
    {:else}
      <div class="eliv-usg-rate-grid">
        <Field label="Input ($/1M)">
          {#snippet children(wiring)}<Input bind:value={inputRate} mono {wiring} />{/snippet}
        </Field>
        <Field label="Output ($/1M)">
          {#snippet children(wiring)}<Input bind:value={outputRate} mono {wiring} />{/snippet}
        </Field>
        <Field label="Cache read ($/1M)">
          {#snippet children(wiring)}<Input bind:value={cacheReadRate} mono {wiring} />{/snippet}
        </Field>
        <Field label="Cache write 5m ($/1M)">
          {#snippet children(wiring)}<Input bind:value={cacheWrite5mRate} mono {wiring} />{/snippet}
        </Field>
        <Field label="Cache write 1h ($/1M)">
          {#snippet children(wiring)}<Input bind:value={cacheWrite1hRate} mono {wiring} />{/snippet}
        </Field>
      </div>
    {/if}

    {#if validationError !== null}
      <p class="eliv-usg-err">{validationError}</p>
    {/if}
  </div>

  {#snippet foot()}
    {#if target?.has_custom_price === true || (target?.alias_target !== undefined && target.alias_target !== null)}
      <Button variant="ghost" disabled={saving} onclick={handleReset}>Reset default</Button>
    {/if}
    <Button variant="secondary" onclick={() => (target = null)}>Cancel</Button>
    <Button variant="primary" busy={saving} onclick={handleSave}>Save pricing</Button>
  {/snippet}
</Dialog>
