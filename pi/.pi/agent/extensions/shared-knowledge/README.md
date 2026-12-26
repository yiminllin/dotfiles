# Shared knowledge

Pi reads optional files in `~/notes/pi-memory/shared/`. Use only reviewed text
that is appropriate to send to the model. This extension never writes notes.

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
node --test pi/.pi/agent/extensions/shared-knowledge/test.mjs
```

## Nightly proposals (optional, home-fedora only)

The [runner](../../../../../scripts/consolidate_memory.py) sends at most ten changed records and up to twelve related shared notes or skill summaries to the configured Pi model. It disables tools, extensions and session saving. It never applies decisions or changes Git.

On a new installation, `dotfiles restow pi` connects Hermes to `~/notes/pi-memory/hosts/<host>/`.
The database link points to local state. The skills link points to the common global skills.
For legacy migration, see the [setup instructions](../../../../../README.md).
The host is fixed at setup, not switched per session. Do not share an agent directory between hosts.

Fedora reads global and project memory from the existing `~/notes/pi-memory/` store,
and its `hosts/<host>/` directories. It only scans
`USER.md`, `MEMORY.md`, `failures.md` and `projects/<project>/MEMORY.md`. It does
not migrate files, read sessions or search databases. Sync is separate.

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
- `proposal-*.json`: private input snapshots, decisions and checkpoints. Keep these files to avoid resubmitting unchanged records. Failed validation leaves the batch pending. A proposal is not approval to publish.

Run `python3 -B scripts/test_consolidate_memory.py` offline. The [notes sync schedule](../../../../../README.md#notes-sync) checks for proposals at 03:00 local time only on `home-fedora`, after a successful sync and separate opt-in. No changed input means no model request. Remove `~/.config/dotfiles/pi-consolidate` to stop future proposal runs.
