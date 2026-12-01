"""Seeds a throwaway ELIV database with made-up projects and sessions for measurements.

The same seed always writes the same rows, so the Tauri baseline and the native spike see identical lists. Nothing
here touches a real project: every project root is a folder inside the env directory.

    py -I native/perf/seed.py <env-dir> [--sessions 500] [--seed 7]

Run it while the env's daemon is stopped; `env.ps1 init` does.
"""

import argparse
import os
import random
import sqlite3
import time

CROCKFORD = "0123456789ABCDEFGHJKMNPQRSTVWXYZ"

PROJECTS = [
    ("atlas-api", 0.45),
    ("eliv", 0.2),
    ("cli-kit", 0.1),
    ("markdown-lab", 0.1),
    ("log-stream", 0.1),
    ("build-cache", 0.05),
]

PROFILES = [("claude", "claude", 0.55), ("pi", "pi", 0.2), ("agy", "agy", 0.1), ("shell", "shell", 0.15)]

AREAS = ["Parser", "HTTP", "Cache", "Docs", "Search", "Terminal", "CLI", "Storage", "Build"]
SUBJECTS = [
    "UTF-8 chunk boundary", "Retry backoff jitter", "Snapshot compaction", "Watch debounce window",
    "TLS cert reload", "SQLite busy timeout", "Arg quote escaping", "Theme contrast check",
    "Scrollback ring wrap", "Diff hunk folding", "Config schema defaults", "Worker pool drain",
    "Signal shutdown race", "Path symlink resolve", "Line wrap reflow", "Unicode width table",
    "WebSocket close frame", "Bookmark sync state", "Archive stream verify", "Keymap chord table",
    "Metrics export batch", "Token bucket burst", "Index rebuild lock", "Startup probe timeout",
]
BRANCH_WORDS = ["parser", "cache", "retry", "sqlite", "scroll", "reflow", "watch", "config", "hooks", "tests"]


def ulid(ms: int, rng: random.Random) -> str:
    chars = []
    for _ in range(10):
        chars.append(CROCKFORD[ms % 32])
        ms //= 32
    stamp = "".join(reversed(chars))
    return stamp + "".join(rng.choice(CROCKFORD) for _ in range(16))


def pick(rng: random.Random, weighted):
    roll = rng.random()
    for item in weighted:
        roll -= item[-1]
        if roll <= 0:
            return item
    return weighted[-1]


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("env_dir")
    parser.add_argument("--sessions", type=int, default=500)
    parser.add_argument("--seed", type=int, default=7)
    args = parser.parse_args()

    rng = random.Random(args.seed)
    env_dir = os.path.abspath(args.env_dir)
    db_path = os.path.join(env_dir, "data", "eliv.db")
    if not os.path.exists(db_path):
        raise SystemExit(f"No database at {db_path}: start the env's daemon once so it migrates")

    db = sqlite3.connect(db_path)
    db.execute("PRAGMA foreign_keys = ON")
    if db.execute("SELECT COUNT(*) FROM sessions").fetchone()[0]:
        raise SystemExit("The env database already has sessions; run `env.ps1 reset` first")

    now = int(time.time() * 1000)
    project_ids = {}
    for name, _ in PROJECTS:
        root = os.path.join(env_dir, "projects", name)
        os.makedirs(root, exist_ok=True)
        pid = ulid(now - 40 * 86_400_000, rng)
        project_ids[name] = (pid, root)
        db.execute(
            "INSERT INTO projects (id, name, root_path, default_profile, archived, created_at, updated_at)"
            " VALUES (?, ?, ?, 'claude', 0, ?, ?)",
            (pid, name, root, now, now),
        )

    # Activity spread over 30 days, densest in the last two; the most recent sessions are the unsettled ones.
    ages = sorted(int((rng.random() ** 2.5) * 30 * 86_400_000) for _ in range(args.sessions))
    parents = []
    for index in range(args.sessions):
        project, _ = pick(rng, PROJECTS)
        profile, harness, _ = pick(rng, PROFILES)
        pid, root = project_ids[project]
        last = now - ages[index]
        created = last - rng.randint(60_000, 6 * 3_600_000)
        sid = ulid(created, rng)
        recent = index < 24
        status = rng.choice(["idle", "idle", "waiting", "working"]) if recent else "settled"
        kind, parent = "interactive", None
        if parents and harness in ("pi", "claude") and rng.random() < 0.08:
            kind, parent = "delegated", rng.choice(parents)
        title = f"{rng.choice(AREAS)}: {rng.choice(SUBJECTS)}"
        branch = None
        if harness != "shell" and rng.random() < 0.7:
            branch = f"{rng.choice(['feat', 'fix', 'perf', 'chore'])}-{rng.choice(BRANCH_WORDS)}-{rng.randint(1, 99)}"
        dirty = rng.randint(1, 30) if branch and rng.random() < 0.6 else None
        db.execute(
            "INSERT INTO sessions (id, project_id, profile_name, harness, kind, parent_session_id, title, title_source,"
            " status, cwd, git_branch, git_dirty_files, git_insertions, git_deletions, created_at, updated_at,"
            " last_activity_at, settled_at)"
            " VALUES (?, ?, ?, ?, ?, ?, ?, 'user', ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            (
                sid, pid, profile, harness, kind, parent, title, status, root, branch,
                dirty, rng.randint(1, 900) if dirty else None, rng.randint(0, 300) if dirty else None,
                created, last, last, None if recent else last,
            ),
        )
        if kind == "interactive" and harness in ("claude", "pi"):
            parents.append(sid)

    db.commit()
    count = db.execute("SELECT COUNT(*) FROM sessions").fetchone()[0]
    print(f"seeded {len(PROJECTS)} projects and {count} sessions into {db_path}")


if __name__ == "__main__":
    main()
