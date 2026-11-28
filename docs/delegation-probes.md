# Delegation Harness Probes

Empirical verification of hook, launch, message delivery, and teardown behaviour behind [`delegation.md`](delegation.md), run unattended on Windows 11 through `eliv-pty` (no browser attached) against **claude 2.1.330**, **pi 1.6.0**, and **agy 1.5.14**.

**Scenario.** Launch prompt: "run `echo one`, then `echo two`, then reply with exactly one word: DONE". A "parent message" queued from the start says "reply BANANA instead" and is delivered at the first mid-turn checkpoint. claude and pi get a second message, "reply WOKEN", 75 s in, while idle. agy's idle path was tested by resuming the conversation with that message.

## Results

| Check | claude 2.1.330 | pi 1.6.0 | agy 1.5.14 |
| --- | --- | --- | --- |
| Starts with a prompt | ✓ positional argument | ✓ `@prompt.md` (arrives wrapped in a `<file>` tag) | ✓ `-i "<prompt>"` |
| Turn start / end hooks | `UserPromptSubmit` / `Stop` | `agent_start` / `agent_end` | `PreInvocation` (`invocationNum` 0) / `Stop` |
| Final answer | In the `Stop` payload (`last_assistant_message`) | Session transcript | Transcript (last `PLANNER_RESPONSE`) |
| Message while working | ✓ `PostToolUse` `additionalContext` → BANANA | ✓ `sendUserMessage` steer → BANANA | ✓ `PreInvocation` `injectSteps` → BANANA |
| Message while idle | ✓ `asyncRewake` Stop hook woke it → WOKEN | ✓ `sendUserMessage` → WOKEN | ✓ `--conversation <id> -i` resume → WOKEN |
| Runs with nobody watching | ✓ | ✓ | ✓ only in a folder agy trusts |
| Kill leaves no orphans | ✓ | ✓ (incl. node behind `pi.cmd`) | ✓ |

## Observations

### claude 2.1.330
- Hook order: `SessionStart` (before the prompt runs) → `UserPromptSubmit` (`prompt` = launch argument) → `PostToolUse` ×2 → `Stop`.
- `PostToolUse` response `{"hookSpecificOutput":{"hookEventName":"PostToolUse","additionalContext":"…"}}` was applied within the same turn.
- `Stop` payload includes `stop_hook_active` and `last_assistant_message` (the final answer — no transcript parsing needed).
- `asyncRewake`: a second `Stop` entry `{"type":"command","command":"…","asyncRewake":true,"timeout":110}` waited for a message file; exiting `2` with the text on stderr woke the idle session. It arrived as a user prompt, followed by `UserPromptSubmit` → reply → `Stop` (`stop_hook_active: true`):
  ```text
  <task-notification>
  <summary>Stop hook feedback</summary>
  </task-notification>
  <system-reminder>
  Stop hook blocking error from command "Stop": MESSAGE FROM THE DELEGATING AGENT: …
  </system-reminder>
  ```
- Settings schema strings in `claude.exe`: `asyncRewake` — "If true, hook runs in background and wakes the model on exit code 2 (blocking error). Implies async." (public). The rewake message prefix/summary overrides are marked `@internal` — do not rely on them.
- ~60 s after going idle: `Notification` `{"message":"Claude is waiting for your input","notification_type":"idle_prompt"}`.
- **Environment leak:** the probe inherited the parent Claude Code session's variables; the child showed `⚠ Transcript saving is off — inherited CLAUDE_CODE_CHILD_SESSION marker` and wrote no transcript. See [`delegation.md` §12](delegation.md#12-prerequisite-fixes-shipped-in-slice-2c).
- The repo folder was already trusted, so no trust dialog appeared (untrusted-folder behaviour not yet tested).
- Headless flags that exist, should `--headless` return later: `--permission-prompts host|none`, `--effort`, `--include-partial-messages`, `--no-session-persistence`, `--input-format`.

### pi 1.6.0
- Usage `pi [options] [--] [@files...] [messages...]`; `@prompt.md` arrives as `<file name="…prompt.md">…</file>` inside the user message.
- Events: `session_start` → `agent_start` → `tool_result` ×2 → `agent_end`; each turn is bracketed by `agent_start` / `agent_end`. Note: `agent_end` also fires between automatic retries, so ELIV completes turns on `agent_settled` — see [`providers.md`](providers.md).
- `pi.sendUserMessage(msg, { deliverAs: "steer" })` mid-turn → delivered before the next LLM call → BANANA. Idle `pi.sendUserMessage(msg)` → new turn → WOKEN. Semantics (from the package's `docs/extensions.md`): `steer` = after the current tool calls, `followUp` = when the agent has no more tool calls, `nextTurn` = with the next user prompt; while streaming, `deliverAs` is required.
- The model visibly deliberated whether to obey "MESSAGE FROM THE DELEGATING AGENT" → framing and the child preamble matter.
- `--session-id <id>` pre-assigns the session; `--no-session` exists.
- On Windows `pi` resolves to `pi.cmd` → `node pi-launcher.js`.

### agy 1.5.14
- **Trust prompt:** in an untrusted folder agy blocks at "Do you trust the contents of this project?"; no hooks fire. `--dangerously-skip-permissions` does not skip it, and trust does not extend to subfolders. The trusted list is `trustedWorkspaces` in `~/.gemini/antigravity-cli/settings.json` (read-only for ELIV).
- `-i "<prompt>"` = interactive session with an initial prompt. `SessionStart` carries `conversationId`, `transcriptPath`, `lastUserInput`.
- `PreInvocation` fires per model call (`invocationNum` 0, 1, 2 …). Response `{"injectSteps":[{"userMessage":"…"}]}` was shown in the TUI as a user message and obeyed → BANANA.
- `Stop` payload: `terminationReason: "NO_TOOL_CALL"`, `fullyIdle: true`, `continuationActive: false`, `executionNum`, `lastUserInput`, `modelName`, `error`.
- Transcript `~/.gemini/antigravity-cli/brain/<conversationId>/.system_generated/logs/transcript_full.jsonl`: steps with `type` `USER_INPUT` / `PLANNER_RESPONSE` / `GENERIC` / `SYSTEM_MESSAGE`; final answer = last `PLANNER_RESPONSE` `content`.
- Resume with a message: `agy --conversation <id> -i "<msg>"` → same conversation, **no `SessionStart`**, `PreInvocation(0)` → `Stop` → WOKEN.
- `--mode auto` auto-approved `echo`.
- Documented hook outputs ([antigravity.google/docs/hooks.md](https://antigravity.google/docs/hooks.md)): `PreToolUse` `decision` (allow / auto_approve / deny / ask / …); `PostToolUse` only `{}`; `PreInvocation` / `PostInvocation` `injectSteps` (`systemMessage` / `userMessage` / `ephemeralMessage` / `errorMessage`) + `terminationBehavior`; `Stop` `{"decision":"continue","reason":"…"}`; default timeout 30 s; no async/wake mechanism.

### Process teardown
Killing the process abruptly (simulating a daemon crash) and the normal kill path both left no claude, agy, pi/node or hook processes behind.

References: [Antigravity hooks documentation](https://antigravity.google/docs/hooks.md)
