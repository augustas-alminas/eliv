<script lang="ts">
  import { Button, Notice, Tag, Textarea, useToaster } from 'veil-ui';
  import { useWorkbench } from '$core';

  const store = useWorkbench();
  const toaster = useToaster();

  const approval = $derived(store.workflows.activeApproval);
  let editedJson = $state('');
  let submitting = $state(false);
  let parseError = $state<string | null>(null);

  $effect(() => {
    if (approval !== null) {
      editedJson = JSON.stringify(approval.preview, null, 2);
      parseError = null;
    }
  });

  async function submit(decision: 'approved' | 'rejected'): Promise<void> {
    if (approval === null) return;
    let payload: Readonly<Record<string, unknown>> | null = null;
    if (decision === 'approved') {
      try {
        const parsed: unknown = JSON.parse(editedJson);
        if (typeof parsed === 'object' && parsed !== null) {
          payload = parsed as Readonly<Record<string, unknown>>;
        }
      } catch (err) {
        parseError = err instanceof Error ? err.message : 'Invalid JSON payload';
        return;
      }
    }
    submitting = true;
    try {
      await store.workflows.api.decideApproval(approval.id, decision, payload);
      toaster.show(decision === 'approved' ? 'Approved — resuming workflow' : 'Rejected approval');
      store.workflows.closeApprovalDrawer();
    } catch (err) {
      toaster.show(err instanceof Error ? err.message : 'Failed to decide approval');
    } finally {
      submitting = false;
    }
  }
</script>

{#if approval !== null}
  <div
    class="eliv-wf-drawer-backdrop"
    role="presentation"
    onclick={(e) => {
      if (e.target === e.currentTarget) store.workflows.closeApprovalDrawer();
    }}
  >
    <aside class="eliv-wf-drawer" aria-label="Approval preview">
      <header class="eliv-wf-inspector-head">
        <div>
          <strong>{approval.title}</strong>
          <div class="eliv-wf-row" style:margin-top="4px">
            <Tag face="mono">{approval.action_kind}</Tag>
            <Tag face="mono">node: {approval.node_id}</Tag>
          </div>
        </div>
        <Button variant="ghost" size="sm" icon="x" label="Close drawer" onclick={() => store.workflows.closeApprovalDrawer()} />
      </header>

      <div class="eliv-wf-inspector-body">
        <Notice tone="warn" title="Human approval required">
          Review or edit the payload below before ELIV executes this side-effect.
        </Notice>

        <Textarea label="Editable payload (JSON)" bind:value={editedJson} rows={14} />

        {#if parseError !== null}
          <Notice tone="fail" title="Invalid JSON">{parseError}</Notice>
        {/if}

        <div class="eliv-wf-row-between">
          <Button
            variant="ghost"
            size="sm"
            onclick={() => {
              store.workflows.closeApprovalDrawer();
              store.openWorkflows('run', approval.run_id);
            }}
          >
            Inspect run graph
          </Button>
          <div class="eliv-wf-row">
            <Button variant="secondary" disabled={submitting} onclick={() => void submit('rejected')}>
              Reject
            </Button>
            <Button variant="primary" icon="check" disabled={submitting} onclick={() => void submit('approved')}>
              {submitting ? 'Resuming…' : 'Approve & run'}
            </Button>
          </div>
        </div>
      </div>
    </aside>
  </div>
{/if}
