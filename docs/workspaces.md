# Workspaces & Projects

> **Related:** [`architecture.md`](architecture.md) · [`api.md`](api.md) (`/changes`, `/diff`, `/repos`) ·
> [`usage.md`](usage.md) (`base_branches`)

How ELIV distinguishes single-repo and multi-repo wrapper workspaces, attributes git changes and pull requests to
sessions, and manages per-project settings.

## 1. Workspace Shapes

**Single repo (the default).** The project root is a git repo. Sessions and users edit it directly, on `main` or
on a feature branch. Agents may also change files through shell commands (codegen, `sed`, `git apply`) that
ELIV cannot attribute individually. Every uncommitted change in the repo is shown as work in progress, with files
written via tracked tools highlighted.

**Wrapper workspace.** The project root holds workspace-level configuration and contains nested git repositories or
linked worktrees:

| Kind | Example path | Branch | Who writes |
| --- | --- | --- | --- |
| Wrapper root | `.` | default | shared workspace config from any session or user |
| Main clones | `repos/<repo>/` | default | shared checkouts; only files written by the session are attributed |
| Task worktrees | `worktrees/<task>/<repo>/` | feature branch | dedicated to one task; all branch/working changes belong to it |

Sessions start at the root and typically touch a small subset of nested repositories inside a multi-repo workspace.

## 2. Signals ELIV Uses

- **Touched paths and repos:** every Write/Edit-family tool call records the file and its git root
  (`session_touched_paths`, `session_repos`), from hooks and backfilled from transcripts. Shell edits are invisible.
- **Starting folder:** `session.cwd`, never updated after launch.
- **Git, per repo:** status and numstat (Working), the diff from the fork point against the base (Branch, see below),
  the branch, and whether a checkout is a linked worktree (its `.git` is a file).
- **Branch base:** the base branch of the open pull request from this branch, when `origin/<base>` exists locally
  (what reviewers see, so it wins outright); otherwise the candidate `HEAD` is fewest commits ahead of, among the
  repo's default branch, the project's `base_branches`, `origin/main`, `origin/master`, `main` and `master`, a tie
  going to the default branch. Adding an extra ref such as `origin/staging` to `base_branches` leaves a branch cut
  from `main` anchored on `main`.
- **Default branch:** `refs/remotes/origin/HEAD`, read from the git dir without a process; `main` / `master` when absent.

## 3. Layout Detection

A project is a **wrapper** when its root repo has other git repos inside it, found by a bounded `stat`-only walk of
the root's children and grandchildren (skipping `.git`, `node_modules`, `target` and dot-folders, and ignoring
submodules listed in `.gitmodules`). It runs once per project per daemon start and is cached. Every other project is
a **single repo**. Setting `Layout` in **Settings → Projects** (`single` or `wrapper`) overrides the detection.

## 4. Change Attribution

Each repo a surface shows gets a scope:

| Layout | Repo | Scope | Shown |
| --- | --- | --- | --- |
| Single | the starting folder's repo | own | all changes; files this session wrote are marked |
| Single | any other repo the session wrote in | own | all changes |
| Wrapper | a checkout on a non-default branch (a task worktree) | own | all changes; Branch mode by default |
| Wrapper | a checkout on its default branch (root or shared clones) | shared | only files this session wrote |
| Wrapper | a repo the session never wrote in | none | nothing; the starting folder is never a fallback |

- A wrapper session that wrote nothing shows "No changes from this session".
- In a shared repo, other uncommitted files belong to other sessions or the user and stay out of the list.
- A single repo shows all changes even with several live sessions in it, with this session's edits marked.
- A task's label is the folder that holds its worktree (`worktrees/<task>/<repo>` → `<task>`). Changes groups repos
  under it, and a session that worked on multiple tasks shows each.

## 5. What each surface shows

- **Changes (Session sidebar):** repos grouped by task in a wrapper, by repo otherwise. Each file row shows enough of
  its path to tell `SKILL.md` from `SKILL.md` (parent folders, middle-truncated). Working / Branch stays per repo;
  `+ Add repo` stays for a repo the session only read or changed through the shell.
- **Rail card:** one line for the session's own work, from the same rules: in a wrapper `task · +54 −14` (the latest
  task, `+1` when there are more), in a single repo `branch · +54 −14`. Nothing when the session changed nothing.
- **Hover card:** the same line as the card (no git or GitHub call on hover); the per-repo breakdown lives in the
  sidebar. No second copy of the starting folder's git state.
- **Details:** see below.
- **Outputs:** a shorter empty state ("Files the agent writes appear here."); rows show their folder like Changes.

### Details

Every value stays on one line: a fixed label column, values truncated in the middle with the full value in a tooltip,
never wrapped a few characters at a time.

| Row | Shows | Replaces |
| --- | --- | --- |
| Profile | harness glyph + profile name | the separate Profile and Harness rows |
| Folder | the starting folder relative to the project (`project root`, `worktrees/<task>/<repo>`), copy button | the absolute path |
| Started | date and time | (hover only before) |
| Last active | relative time | (hover only before) |
| Session ID | first 8 characters, click copies the full ID | the full native ID |
| Transcript | `Open` (Transcript view) and a copy-path button | the absolute JSONL path |

The `Git` row goes (Changes sits above it). The profile pill on the collapsed header shows only while Details is
collapsed, so the open section never states it twice.

The card's line comes from the session's repos, at most six, in that session's chosen Changes mode (persisted in
`session_ui_state.changes_mode`, defaulting to Branch in a wrapper and Working in a single repo), probed asynchronously
and never inline on a request. Because both the Changes sidebar and the rail card follow the same per-session choice,
their counts stay in agreement; in a wrapper's Working mode, an existing task worktree with a clean working tree keeps
its task label with no diff counts and shows "Clean working tree." in Changes. Totals count every file; only the list
stops at 300.

### Pull requests

A session's PRs are found two ways: PRs whose head branch is one of the session's own branches (its task worktrees, or
a single repo's current branch when it is not the default), and PR links the session itself printed in its transcript.

- **Session sidebar:** a `Pull requests` section above Changes, hidden when there are none. Each row: `#142 Title`,
  a state chip (Open / Draft / Merged / Closed), a checks dot (passing / failing / pending) and the review decision
  (Approved / Changes requested); a click opens it in the browser.
- **Rail card & Overview Sessions table:** with an own open PR (`own: true`), the work line shows `#142 ●` (replacing
  the branch in a single repo, beside the task in a wrapper), the dot coloured by its checks. Referenced PRs authored
  by others (`own: false`) stay in the Session sidebar and never hijack cards or Overview.
- **Hover:** one row with the number, title and checks.
- **Sessions with open PRs (Overview):** a compact session-first panel in Overview's right column (hidden when empty,
  capped at 8 with `Show all N`). Each row is a session that owns ≥ 1 open/draft PR (settled sessions included, marked
  `Settled` so you can resume them if CI or review needs action), with clickable `repo#N` chips carrying their checks
  dot and actionable review/draft badge (`Changes requested`, `Draft`, `Approved`). Each open PR URL is claimed by its
  most recently active root session so repeated sessions on one branch never duplicate a PR. Settings → Project settings
  stays configuration-only (no PR card).

How: the repo's GitHub owner and name come from each repo's `origin` URL in its git config (a file read). Status comes
from the `gh` CLI with the user's existing login, so ELIV never holds a token:

- **Open PR feed (`gh api graphql`):** one GraphQL `search(query: "is:pr is:open author:@me user:<owner> sort:updated-desc")`
  call per GitHub owner of the projects' repos (at most eight owners, returning `headRefName`, `reviewDecision`,
  `commits(last: 1).statusCheckRollup.state`, `isDraft`, `updatedAt`, `repository.nameWithOwner`), kept to those repos
  (one owner's failed search keeps its previous results). A project's repos are its root plus, in a wrapper, the repos
  within two levels (`workspace::project_github_slugs`, cached ten minutes) plus any slugs persisted on `session_repos`.
- **Persisted session↔PR matching (Migration V6):** `session_repos` persists `repo_slug` and own `branch` (file reads
  only, surviving worktree deletion, branch switches and daemon restarts), `session_pr_links` persists PR URLs seen in
  transcripts, and `session_transcript_scans` tracks `(file_len, mtime_ms)` so a streaming background indexer scans
  unscanned recent transcripts (up to 150 per pass, covering imported and settled sessions) once and never re-reads
  unchanged files. Open PRs match Tier 1 by `(repo_slug, head_branch)` (excluding default branches `main`/`master`;
  single repos also match `sessions.git_branch`), falling back to Tier 2 (`session_pr_links` in the PR's projects) only
  when no session owns the branch. Matched PRs attach directly to `SessionView.prs` (`own: true`), lighting up rail
  cards and Overview without N+1 startup `gh` calls.
- **Per-session refresh (`gh pr list --head <branch>` / `gh pr view <url>`):** runs in the background when a session's
  sidebar is open (2 min TTL; refresh button forces) or its turn ends (30 s TTL), enriching `SessionView.prs` with
  merged/closed PRs and other authors' PRs (`own: false`). At most four `gh` processes run at once, each abandoned
  after 20 seconds.

Open PR matching runs on daemon startup, after session imports, when a repo is manually added, and while Overview is
open (every two minutes via `POST /api/prs/refresh`; the panel's refresh button forces it).

Never inline on a hook or request. Without `gh`, without a login, or with a non-GitHub remote, the PR sections are
absent and `eliv doctor` says why (`gh auth status` is checked once per ten minutes). ELIV only reads: it never creates,
merges or comments on a PR.

## 6. Per-project settings

| Setting | Default | Purpose |
| --- | --- | --- |
| Name | folder name | Shown in the rail, launcher and palette |
| Default profile | none | Preselected in `Start session` |
| `layout` | detected | `single` / `wrapper` when detection is wrong |
| `base_branches` | `[]` | Extra base refs for Branch mode; the nearest existing one wins (an open PR's base wins outright) |
| `actions` | `[]` | Custom runnable commands shown in Activity and the Command Palette |
| `launch_args` | `{}` | Per-harness extra CLI arguments (`claude`, `codex`, `agy`, `pi`) appended after profile flags on launch, resume, and delegation ([`providers.md`](providers.md) §1.2) |
| `project_context` | Empty folder list | Additional workspace access, guide files and skills across interactive CLIs ([setup](usage.md#additional-folders)) |
| `codex_context` | `[]` | Legacy Codex-only selections, preserved separately |
| `env` | `{}` | Project environment variables overlaid on profile `env` (also passed to side terminals and project actions) |

The wrapper rules need no project-specific names: "default branch = shared, branch checkout = own" and "the folder
holding a worktree names its task" hold for any wrapper laid out this way.

**Where they live.** Projects and all of their settings (`name`, `default_profile`, `layout`, `base_branches`, `actions`, `launch_args`, `project_context`, `codex_context`, `env`) live in SQLite and are edited live in **Settings → Projects** (or added/removed via `eliv projects`).

## 7. The Projects Screen

The **Projects** tab is the default landing tab in Settings:

- **List:** each project's name, leaf-preserving path (`PathText`), session count and live count, plus `Add project`
  and a toggle to show archived projects. Above eight projects, the list adds a name/folder filter.
- **Selected project** (with a `← Projects` link back):
  - **General:** name, folder (read-only with copy), default profile, layout (`Auto` / Single repo / Wrapper),
    and ordered `base_branches`.
  - **Launch:** tabbed per-harness CLI argument editors (`Claude`, `Codex`, `Antigravity`, `Pi`) with live appended preview,
    folder-path insertion, and batch-shim warnings, plus structured project environment variables.
  - **Actions:** custom runnable `Actions` (terminal tab or background).
  - **Profiles:** per-project harness readiness; Antigravity project hooks (`.agents/hooks.json`) are enabled,
    synced, and removed here. When a hook needs a sync, Settings badges `Projects` and opens directly on that project.
  - **Sessions:** counts, `Show in session list` (filters the rail to the project), `Import sessions…`.
  - **Remove project:** archives it after a confirmation; its sessions and transcripts stay.
- **Entry points:** the rail's project menu (`Project settings`), the command palette (`Project settings: <name>`),
  Overview, and `Add project` (which lands on the new project's settings).
- **Overview integration:** the Projects panel lists the eight most recently active projects (name opens its settings,
  `Sync needed` badge when a hook needs syncing, session count, `Start a session`, plus `All projects` / `Manage`),
  paired with **Sessions with open PRs** (backed by GraphQL + SQLite Migration V6 matching, with PR chips also shown
  in the Sessions table's `Work` column).

## 8. Out of Scope

- Project-specific workflow conventions outside standard git layout detection.
- Full code-review workflows; ELIV's Changes view stays a lightweight diff inspector.
