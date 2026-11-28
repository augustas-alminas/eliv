<script lang="ts">
  import { Button, CopyButton, Time, useToaster } from 'veil-ui';
  import { HarnessMark, pathBaseName, projectRelativePath, useWorkbench, type SessionView } from '$core';

  let { session }: { session: SessionView } = $props();

  const store = useWorkbench();
  const toaster = useToaster();

  const projectRoot = $derived(store.projectById.get(session.project_id)?.root_path ?? null);
  // '' is the project root; null is a folder outside the project, shown whole.
  const folder = $derived(projectRoot === null ? null : projectRelativePath(session.cwd, projectRoot));
  const shortId = $derived(session.native_session_id?.slice(0, 8) ?? null);
  const canOpenTranscript = $derived(session.pty_alive && store.sessionMode === 'terminal');
  const transcriptName = $derived(
    session.transcript_path === null ? null : pathBaseName(session.transcript_path),
  );

  async function revealFolder(): Promise<void> {
    try {
      await store.api.revealInExplorer({ path: session.cwd, session_id: session.id });
    } catch (err) {
      toaster.show(err instanceof Error ? err.message : 'Failed to open folder');
    }
  }
</script>

<dl class="eliv-ss-dl">
  <dt class="eliv-ss-dt">Profile</dt>
  <dd class="eliv-ss-dd">
    <HarnessMark harness={session.harness} size="sm" badge={store.profileBadges.get(session.profile_name)} />
    <span class="eliv-ss-dd-text">{session.profile_name}</span>
  </dd>

  <dt class="eliv-ss-dt">Folder</dt>
  <dd class="eliv-ss-dd">
    <span class="eliv-ss-dd-text" title={session.cwd}>{folder === '' ? 'Project root' : (folder ?? session.cwd)}</span>
    <Button
      variant="ghost"
      size="sm"
      icon="folder-open"
      label="Open folder in Explorer"
      onclick={() => void revealFolder()}
    />
    <CopyButton text={session.cwd} label="Copy folder path" />
  </dd>

  <dt class="eliv-ss-dt">Started</dt>
  <dd class="eliv-ss-dd">
    <span class="eliv-ss-dd-text"><Time value={session.created_at} /></span>
  </dd>

  <dt class="eliv-ss-dt">Last active</dt>
  <dd class="eliv-ss-dd">
    <span class="eliv-ss-dd-text"><Time value={session.last_activity_at} mode="relative" /></span>
  </dd>

  {#if session.native_session_id !== null}
    <dt class="eliv-ss-dt">Session ID</dt>
    <dd class="eliv-ss-dd">
      <span class="eliv-ss-dd-text" title={session.native_session_id}>{shortId}</span>
      <CopyButton text={session.native_session_id} label="Copy session ID" />
    </dd>
  {/if}

  {#if session.transcript_path !== null}
    <dt class="eliv-ss-dt">Transcript</dt>
    <dd class="eliv-ss-dd">
      <span class="eliv-ss-dd-text" title={session.transcript_path}>{transcriptName}</span>
      {#if canOpenTranscript}
        <Button variant="ghost" size="sm" onclick={() => store.setSessionMode('transcript')}>Open</Button>
      {/if}
      <CopyButton text={session.transcript_path} label="Copy transcript path" />
    </dd>
  {/if}
</dl>
