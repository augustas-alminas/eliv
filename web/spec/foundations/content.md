# Content: the words on screen

The tools speak like an operator's console. Every word the interface says itself (not content it shows: a session's
transcript, a user's text, a log line) says what a thing is and what happens, in the terms an engineer would use, and
says it short.

## The rules

- **Name the thing:** "Daemon running", "Session stopped", "Indexing transcripts · 40%", "Update available · v0.2.0",
  "Uptime 6 h 12 min", "Unreachable since 09:12".
- **Name the act on its button:** "Delete profile", "Install & restart", "Stop session". Not "OK", "Yes" or "Continue".
- **An error says what failed, then the fix:** "Binary not found. Set a full path in Profiles."
- **A state is a word beside its mark**, from a short fixed list per thing: Working, Waiting, Idle, Stopped, Error.
- **Times are exact where they matter**, as `2026-06-15 14:02` in a table, and relative where recency is the
  point, as `2 min ago` in a list, with a machine-readable `<time datetime>` underneath.
- **Sentence case**, no exclamation marks, no emoji, no jokes.

## Short, not explained

Copy in a tool is what a shipping tool would show. The opposite is prose that explains.

- **A label** names the thing or the act.
- **A row's or a page's description** states one fact, or is left out: "Applies after a daemon restart", "Configured
  CLI profiles and overrides".
- **Help** appears only where someone cannot go on without it: one short sentence that says what to do.
- **Never on screen:**
  - reasons, mechanics or design rationale;
  - "so that", "because", "which means", "by itself", "rather than";
  - things that hold, ask or know;
  - narration of what the page does;
  - a note about the design.

  Those belong in this tree or the project's docs.

## Never

Personifying or soft status words for software and machines, or personal pronouns for a program. State exact technical
states instead: a session is working, waiting, idle, or stopped, and a daemon is running, stopped, or unreachable.

## The check, before anything is committed or published

1. List every visible string over about twelve words, or carrying one of the connectors above, and cut each to a
   fact or a short instruction. Figures joined by " · " are data, not prose.
2. Scan the page's visible text for the words above, and for personal pronouns used of software.
3. Read each hit. Keep it only if it is content the interface shows rather than its own words: a transcript excerpt, a
   user's text, a quoted log line.
4. Fix every other hit in the same change.

Remembering the rule while writing does not hold it. The check is what holds it, and its first step is in the
gate: `packages/architecture/src/tests/app-copy.test.ts` fails on any shown line in checked views over twelve words or with
a connector.
