---
name: commit-writer
description: Write a commit title or message before committing, amending or rewording. Use for "commit", "commit this", "commit all changes", "write a commit message", "amend the commit message" and the commit part of "commit and make PR". Not for reviewing existing commits or writing PR bodies.
---

# Commit writer

Read [shared writing rules](../pr-writer/references/writing-style.md).
Use simple English. Write for someone scanning `git log`.

1. Check status and inspect the exact diff to commit. Respect staged scope.
   For an amend, include the existing commit and message. If scope is unclear
   or mixes unrelated changes, ask before staging.
2. Follow repository commit rules. Otherwise use the personal format below
   for personal projects. For work, follow the repository’s established style.
   Keep each section to one short sentence when possible. Plain text only.
   No diagrams, Markdown headings or Test section.
3. For a draft, return just the message. Commit or rewrite history only when
   requested. Check the final staged diff, respect hooks and verify the resulting
   commit. Do not push without approval. For a requested PR, then load `pr-writer`.

## Personal commit

```text
[TD] Keep the Selected Task After Refresh

TLDR
  As titled.

Why
  Sorting can move a different task under the cursor.

How
  Restore the selection by task ID instead of row number.
```
