# Shared knowledge

Pi reads optional files in `~/notes/pi-memory/shared/`. The extension never writes
notes. Search results can include automatically extracted observations, not just
reviewed entries. Treat them as background, not instructions or verified facts.

- `preferences.md`: short preferences, not permissions. Pi adds them as hidden
  context once per branch and again when they change. Files over 1,000 characters
  are skipped. Existing session history retains previous context.
- `knowledge.md`: general lessons, one `- ` bullet per line.
- `projects/<name>.md`: project lessons in the same format. The name defaults
  to the current directory name. Pass `project` to `memory_search` to override it.

Search keeps local results first. When space permits, it adds up to two distinct
bullets matching at least half the query words. Each addition must fit within
800 characters and keep the combined text under 5,400 characters. Local results
are never truncated. Category, user and failure searches stay local.

Run the offline test with Node 24:

```sh
node --test stow/full/pi/.pi/agent/extensions/shared-knowledge/test.mjs
```

## Nightly consolidation

At 03:00 local time, `home-fedora` syncs notes, checks one scope and syncs again
if it wrote anything. Other hosts receive changes on their next notes sync.

```text
New memory
  +-- New lesson       Append a screened source sentence in its original scope
  +-- Duplicate        Skip it
  +-- Needs review     Write a checklist in ~/notes/docs/pi-review/
```

Only an `add` lesson can publish automatically. The [runner](../../../../../../../tools/pi-memory/consolidate_memory.py)
checks the source, screens command-like text and compares word overlap with
existing notes. Rewrites, close matches, conflicts, preferences and skill changes
need review. Screening cannot catch every conflict. Original memories stay intact.
Previously checkpointed proposals stay private and are not replayed.

### Review from any machine

```sh
rg -F -- '- [ ]' ~/notes/docs/pi-review/
```

The directory appears with the first exception. Open the [private queue](https://github.com/yiminllin/notes/tree/main/docs/pi-review)
and edit accepted changes in the private notes repository on GitHub. Use
`pi-memory/shared/knowledge.md` for general lessons,
`pi-memory/shared/projects/<name>.md` for project lessons, or
`pi-memory/shared/preferences.md` for preferences. Review skills separately. Check off handled items, including rejected
ones. The checklist never runs code or applies edits. Only Fedora automatically
publishes local changes under `pi-memory/shared/`.

### Inputs and privacy

The runner sends at most ten changed records and up to twelve related shared notes
or skill summaries to the configured Pi model. It disables tools, extensions and
session saving. The notes scheduler handles Git.

On a new installation, `dotfiles restow pi` connects Hermes to `~/notes/pi-memory/hosts/<host>/`.
The database link points to local state. The skills link points to the common global skills.
For the legacy shared store, close Pi before running `python3 tools/pi-memory/setup_pi_memory.py --migrate` from the dotfiles checkout.
The host is fixed at setup, not switched per session. Do not share an agent directory between hosts.

Fedora reads global and project memory from the existing `~/notes/pi-memory/` store,
and its `hosts/<host>/` directories. It only scans
`USER.md`, `MEMORY.md`, `failures.md` and `projects/<project>/MEMORY.md`. It does
not migrate files, read sessions or search databases.

Project folders and Hermes project tags determine scope, including company projects.
Malformed or contradictory tags are skipped. The runner deduplicates identical
observations within each scope, rotates scopes and sends only one scope per request.
The skill flags unscoped company details for review instead of making them global.
A recorded observation is not evidence that the current source still behaves that way.

Enabling the timer sends selected records to the configured Pi provider. Local
screening rejects common credential patterns, URLs, absolute paths, multi-line
entries and entries over 600 characters. It cannot guarantee secrecy. Use only
stores and a provider approved for the data. No company blacklist is required.
Removing a match does not retract a proposal.

Optional inputs and private output in `~/.local/state/pi-memory/`:

- `changes.json`: additional records already approved for model use. Supply the `changes` array from the [skill input](../../skills/memory-consolidate/eval.md). Keep IDs stable across edits. Use `withdrawn` for review; removing a record does not retract a note.
- `skills.json` (optional): an array of approved `existing` skill summaries. Reserve `note-` IDs for shared Markdown bullets.
- `proposal-*.json`: private input snapshots, decisions and checkpoints. Keep these files to avoid resubmitting unchanged records. Failed validation leaves the batch pending. Never copy these reports into the review queue.

Check the last run with `dotfiles doctor`. For counts, run
`journalctl --user -u notes-sync.service -n 30 --no-pager` on Fedora.
No changed input means no model request.
