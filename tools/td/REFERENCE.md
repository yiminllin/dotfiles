# td

`td` is a Rust todo CLI/TUI backed by append-only JSONL event logs.

## Build and install

```bash
cargo build --manifest-path ~/dotfiles/tools/td/Cargo.toml
cargo install --path ~/dotfiles/td --locked
```

## Data path

Each host reads all host logs in `~/notes/todo/` and appends only to
`<host>.jsonl`. Set a unique `DOTFILES_HOST` or save the name in
`~/.config/dotfiles/host`. The name `events` is reserved. Sync files separately.

Each new event gets the highest observed logical clock plus one. Concurrent
events with the same clock replay in host-name order. Later updates win for
fields they set. Old events keep their file order, independent of timestamps.

To migrate, stop old writers, back up `events.jsonl` outside the log directory,
and rename it to the original host's log, e.g. `work-fs.jsonl`. A lone
`events.jsonl` still works. Mixing it with host logs is an error.

For tests, pass a standalone file:

```bash
TD_EVENTS_PATH=/tmp/td-events.jsonl td list
td --events /tmp/td-events.jsonl add "try td" --project note
```

## Common usage

```bash
td                                      # open TUI
td list                                 # pending tasks
td list --status completed                 # done tasks
td list --status all --json
td add "write note" --project note
td show <id-prefix>
td edit <id-prefix> --description "new text"
td done <id-prefix>
td delete <id-prefix>
td edit <id-prefix> --project work --state waiting
td edit <id-prefix> --project "" --state none
```

The CLI displays full UUIDs. Unambiguous UUID prefixes also work as input.
Use an empty value to clear the project. Use `--state none` to clear
state. `add` and `edit` accept `none`, `next`, `in-progress`, or `waiting`.
Descriptions cannot be empty.

Loading rejects malformed logs, unsupported schemas, duplicate events or task
creations, and updates without a preceding task creation.

The full setup installs `td` in `~/.cargo/bin` without sudo. To rebuild this version, run `cargo install --path ~/dotfiles/td --locked`.

## Task agents

Press `c` in tmux to open or resume a task. For a new development task, choose a repository and type a stable agent name. Confirm **Create workspace and open**. td creates `td/<name>` from `main` (`develop` for FlightSystems) in `~/.pi/task-worktrees/<repo>/<name>`. It opens Shell, Agent and Review windows and focuses Pi. Review checks for saved edits when Pi finishes and when you return to Review. Recent markers show uncommitted hunks changed in the latest review cycle, including new non-ignored files. A separate Pi worker receives the diff to update the [Guide](../../stow/full/nvim/.config/nvim/REVIEW.md). Keep private files ignored.

Use `C` to attach an existing worktree or Pi session instead. Saving settings does not launch anything. A new Pi process cannot use a worktree already linked to another pending local task or occupied by a detected Pi session.

`Tab` changes fields:
- **Worktree:** `Enter` opens Session Finder. `F2` or `Ctrl-P` also browses;
  you can type a path instead.
- **Session ID:** Press `Enter` to search running Pi sessions by name, path,
  or ID. Press `Enter` to link the selection or `Esc` to return to settings
  without changes. Selection saves its exact ID, worktree, and displayed name,
  then returns to settings. It does not launch, move, rename, or jump to Pi.
- **Session ID with a saved link:** In Normal mode, `dd` unlinks it and clears
  the field and Agent column. Pi keeps running, and its history stays intact.
- **Agent name:** `Enter` focuses **Save settings**. Saving validates and stores
  the settings without launching Pi. In tmux, saving a new name for a running
  linked agent updates the tmux pane name immediately.

Leave Session ID blank for a new session, or paste a full, exact session ID.
Text fields start in Insert mode. Press `Esc` for Normal mode and `i` to resume typing.
`Ctrl-U` clears a field. `Esc` in Normal mode closes settings and discards draft
edits; applied links and unlinks remain saved. To jump to a linked agent, close settings and
press `c`. If identity metadata is missing, run `/reload` in that Pi session.

The picker uses `~/.tmux/tmux-session-finder --print` with `fd` and `fzf`. It runs
in the current terminal, including inside the td popup; it does not open a nested
popup, invoke sessionizer, or create workspace windows.

The log containing the latest link identifies the agent's host. The dashboard
shows the current host and uses monochrome work/home icons. A dot marks a
remote link whose host does not report status. A linked task is read-only on other machines.
Desk and the CLI tell you which host to use. Unlink the agent on that host
to make the task editable everywhere again.

Board uses the same status badges and layout for local and remote agents.
It checks local sessions about once a second and reads remote agents from the
[status server](../td-status-server/README.md) every five seconds. An agent is offline when
its session closes or its host is silent for 90 seconds. Board starts with the last
known remote agents. Beside Remote, `󰘿` means that the
server has not confirmed them yet. `󰇚 1 incoming` means that one agent's task has not arrived
through notes sync. Reopen td after the next sync to load it. Press `L` to expand the roadmap.

`dotfiles 2 behind` in the top line means that `dotfiles sync` has two commits to pull.
Notes sync checks for them every five minutes. Board counts them when it opens.

Each five-minute notes sync checks pending tasks linked to local tmux sessions.
It publishes changes in `~/notes/todo/agents-<host>.json`, keyed by session ID.
Only status and visible progress are shared. Missing tmux data
leaves the last snapshot in place. A successful scan removes closed sessions.

Each task saves one Pi session ID, worktree path, and agent name. If exactly one
live Pi pane has that ID, td shows it as active and `c` jumps to it even if its
worktree changed. If multiple live panes share the ID, close the extra panes and
retry. If none are live, `c` uses the saved worktree to restart Pi. If the
existing task window is running another conversation, switch back to the linked
conversation or close the other Pi pane before retrying. With prefix + `t`, the
popup closes after a successful launch or jump. Creating a new window moves a
pending task to Doing. Jumping to a running session moves only Next tasks to Doing.

New windows go into the agent worktree's tmux workspace, not the calling
session. `tmux-sessionizer --ensure` reuses a workspace by path or creates a tmux
session with one shell window. It creates no Git worktree or extra Pi agent.
Workspace names start with the directory name; different paths with the same
name get separate sessions. Existing running agents are reused in place.

For a Review task with PR links, `c` finds the matching repository in the current directory or open tmux panes. For a number without a URL, choose the repository with `C`. td prepares a detached checkout, focuses Review and starts Pi in a separate window. It requests a Guide if the saved Guide does not match the pinned revisions.

Use `:ReviewStack` in Diffview to select a git-spice branch or a PR from the same repository. The picker does not switch your checkout. The checked-out branch or first PR has automatic LSP preparation. Other revisions use pinned diffs only. The first PR owns the Pi review service. Press tmux `prefix + t` to select the task from either window.

The session picker shows the confirmed name. Windows use `󰚩 agent-1`, `󰚩 review-1`, etc.,
choosing the first free number in the destination workspace. Older unnamed links
use the short default. Existing windows are not renamed when jumping.

Table shows an **Agent** column. It refreshes about once per second:
- **●** (green): the linked Pi session is running in tmux.
- **○** (amber): a session is saved but not detected running in tmux.
- **Blank**: no session is linked.

PR review
launches do not switch or reset an existing checkout. Existing Pi sessions need
`/reload` once to publish their identity for jumps and Active status.

### Completing a task with an agent

`s` → `c` (or `td done <task-id>`) asks before closing a linked Pi pane or a
window owned by td. For paired reviews, the prompt covers both the review and Pi windows.
Confirming closes all panes in the named windows. If Pi has exited, td can still close the review window. If the window
contains another live Pi conversation or lacks td's ownership tag, td closes
only the linked Pi pane, if it is running. Closing can discard unsaved work.

Cancel leaves the task and session unchanged. For a TD-created development or PR workspace, td asks before removing an eligible worktree. It keeps the branch, review files and history. The prompt warns about untracked or ignored items. Press `k` in the TUI or answer `n` to the CLI cleanup prompt to mark the task Done and keep the worktree. td keeps attached checkouts and worktrees with tracked edits, a different branch, a changed detached head, or another active task or review.

If `bazel-out` points to a verified output base for that worktree under `~/.cache/bazel/`, the same prompt includes its Bazel outputs. td uses the cached Bazel binary to expunge that output base before removing the worktree. If expunge fails, td keeps the worktree. Shared Bazel caches are not removed.

Completion keeps the saved session ID and history. To reopen a review after cleanup, select an existing checkout of the repository in `C` settings. If closing fails after completion was saved, td reports that the item is Done but the agent could not be closed.

```bash
td agent <task-id> --worktree /path/to/worktree --name "Review startup" # create and open
td agent <task-id>                              # jump or resume
td agent <task-id> --worktree /path/to/worktree --session <pi-session-id> --link-only
td agent <task-id> --unlink                     # keep session files
```

Associations use append-only events. Rebuild older `td` binaries before they read
logs containing these events. Completion can close a confirmed live agent, but it
never deletes session history.

From Pi, Diffview, or a window opened by `td`, `prefix + t` selects the linked
task. If it opens Board, TD filters by the task's project. Press Esc to return
to All projects without changing the selected task.
Table and sessions without a unique linked project start in All projects.
A Pi session can only be linked to one task. For existing duplicates, unlink it
from the extra task with `td agent <id> --unlink`.

## Scratch notes

In a Pi pane, press `tmux prefix + b` to open its Markdown note in the
**Pi [B]uffer** popup, or `prefix + B` to open it full-screen. Both create the
same note if needed. Use `:wq` to save and close, or `:q` to close an unchanged note.

New notes use the agent name, for example
`~/notes/docs/td-scratch/<task-id>/review-123.md`. If there is no saved agent
name, the note uses the original task title. Standalone notes use
`~/notes/docs/pi-scratch/<session-id>/`. Renames do not move existing notes,
and older filenames still work.
`tmux prefix + N` toggles `~/notes/scratch/<host>.md` from any pane. Reload older Pi sessions
with `/reload` if they do not publish their tmux pane metadata.

## Task ordering

Pending tasks sort by Doing → Next → Backlog → On hold, oldest added
first within each state. The TUI Pending view shows tasks completed in the last
24 hours first, then recurring tasks (including On hold), then pinned tasks,
then other pending tasks. Pins persist across sessions and clear when you
complete the task.
The separate TUI Done view shows newest completions first. Priority and estimate
are no longer editable or used for sorting. Legacy events and JSON fields stay
readable.

## Board and Table

TD opens Board for pending tasks in Next, Doing, and On hold. If none
qualify or the focused task is outside these columns, it opens Table. Press
`Space` to switch layouts. Both layouts keep the project,
category, search, and the selected task when visible.
Table includes the backlog and completed tasks. Use `f` in Work or Improve
to reveal category choices.

- Board: `h/l` or left/right arrows move between cards horizontally. `j/k` move
  vertically. Ctrl-H/Ctrl-L jump between Next, Doing, and On hold.
- Doing always shows Local, Remote and Inactive, including zero counts.
- At 128 columns or wider, Doing takes half the width and pairs active cards within each section.
  The colored rail matches the agent status. The border shows selection.
  Next and On hold use compact rows except for pins and expanded tasks.
  Below 72 columns, only the focused stage is visible.
- Each column sorts on entry and on `r`: Input → Error/Conflict → Idle → Running →
  Unknown → Offline → None → Dimmed. Within a group, recurring tasks come first,
  then pinned tasks, then other tasks in their usual order. Live updates do not
  move cards. Press `r` to re-sort without losing the selected task.
- Offline, unlinked, and dimmed tasks stay on one line when selected. A copper
  `❯` marks the selection. Press `L` for details. Pinned cards stay full-sized.
  Only active pins have a red outline.
- If polling fails, `! STALE` marks the last known Pi status and progress.
  Dimming is unavailable until the next successful refresh.
- Linked cards show one progress row: blocker first, otherwise the current or
  next milestone. A done/total count appears when it fits. `L` widens the focused
  column for the full description, links, and plan. On narrow screens it shows
  just that column. Page Up/Down scroll long cards. Press `L` again to collapse.
  Leaving the card or switching to Table also collapses it.
- `– NONE` means no linked session. `◇ OFFLINE` means a saved session is not running.
- `! INPUT` means Pi needs a response. `× ERROR` means Pi reported an error.
  `● IDLE` means Pi is available. `⟳ RUNNING` means Pi is working.
  Agent status does not change task state.
- Press `d` to dim or restore a live session. Dimmed rows show `󰒲`. Full cards
  show the actual status and `󰒲 DIM`. Idle time never dims a session.
  To link an existing session, press `C`, select Session ID, and press `Enter`.
- On Board, `a` and non-recurring `A` templates default to the selected
  column. On Table they default to Backlog. Merge opens Table.

## TUI keys

Press `?` on the dashboard, in Agent settings, or in a task form or Useful links list to see shortcuts. While typing in a text field, press `F1` so `?` stays available as text. Press Esc to return to your draft.

- In Table, Tab cycles Pending → Backlog → Next → Doing → On hold → Done. Shift-Tab cycles backward. Both wrap around.
- `p` then project initial: switch project view (`i` improve, `w` work, `c` code,
  `n` note, `r` read, `o` opensource, `u` recurring); `-` selects No project, `a` selects All projects
- In the project picker, use arrows or `j`/`k` to move, Enter to apply, or Esc to cancel. `✓` marks the applied project.
- `j`/`k` or arrows: move one task. Type a count before `j` or `k` to move more (for example, `5j` or `12k`). Esc cancels a pending count.
- `gg` / `G`: first / last task in the current view
- `zz` in Table: center the selected task without changing the selection
- Ctrl-U / Ctrl-D: move up / down half a page (based on the visible table height)
- `a`: open the add form with the cursor in Title
- `A` (Shift+a): add from a preset template
- `e`: open the edit form for the selected task
- `L`: expand or collapse the description and links for the selected task
- `c`: open or resume the task workspace. A successful open or jump moves Next to Doing.
- `C`: agent settings; Session ID + Enter links a running session, `dd` unlinks
- `y`: copy the selected task's title and description to the clipboard.
  Uses tmux clipboard forwarding inside tmux, or OSC 52 otherwise. Your terminal
  must allow clipboard writes; this also works over SSH.
- `m`: mark/unmark the current pending task for merging; move and press `m` on
  each additional task. Enter opens the populated merge form; edit any field and
  use `:wq` to save. Esc cancels with a discard check; `:q!` discards immediately.
- `x`: delete the selected task. Press `y` to confirm or Esc, Enter, or `n` to cancel.
- `*`: pin or unpin a non-recurring pending task. Board shows a copper pushpin beside the title. Table outlines the pinned group in red.
- `s`: open the state picker in any project. Use arrows or `j`/`k` to move, Enter to apply, or Esc to cancel. Press the bracketed letter to choose a state. On a completed task, choosing a workflow state reopens it in that state.
- `S` (Shift+s): advance Backlog → Next → Doing → On hold → Done. On Board, both `S` and `s` → `c` ask before marking a task Done. Press `y` to confirm or `Esc` to cancel. `S` does not reopen completed tasks.
- `/`: preview matching tasks as you type. Enter applies the filter; Esc restores the previous filter.
- Esc on the dashboard: clear an applied filter first. With no filter, return to All projects or quit if already there.
- `q`: quit from any task list

Merge mode shows `[1]` for the task that keeps its ID and metadata, and `+2`, `+3`, … for tasks that join it. Merging keeps the first task's title and appends the other tasks' titles and descriptions in marking order. All fields remain editable in the preview. Saving soft-deletes
the other tasks, preserving their original data in the event log. Completed tasks
cannot be marked. Selection and preview do not write changes.

Compact rows show a bold title and up to one description preview line. If a task has no title, its first non-empty description line is the headline. `…` marks hidden text.

The dashboard header shows the current project view. Each project view matches the
project field exactly, not words in the description. Task views and `/` text
filtering work within that project. Switching projects keeps the task view and
text filter. Each workflow view shows only pending tasks in that state. New tasks default to the current project; you can change it in the form.
Project views are session-only; starting `td` opens All projects. In Pending,
opening a dashboard selects and centers the first pending task in the current sort order.

### Workflow state

Every task has a state, including tasks without a project.
Changing project or category preserves state. Standard add/edit forms include State;
quick-add templates keep their minimal fields.

| Picker key | State | Meaning | Background |
|---|---|---|---|
| `b` | Backlog | Tracked, but not a current focus | Gray |
| `n` | Next | You intend to work on it next | Cyan |
| `d` | Doing | You are working on it | Purple |
| `o` | On hold | Waiting on someone or something before continuing | Amber |
| `c` | Complete | Complete the task (dashboard picker only) | Green |

Tasks on hold stay Pending. Choosing Done replaces the workflow badge with a green Done badge. Choose a workflow state to reopen a Done task. On hold rows are dimmed outside the state badge.

### Quick-add templates

Press `A` from a task list. Choose a template with a letter (either case),
a number from `1` to `7`, or arrows and Enter. Each template offers State and, when available, Category.

| Key | Template | Inputs | Presets |
|---|---|---|---|
| `p` | PR review | One PR link or number | Work / Reviews |
| `i` | Improvement | Description | Improve |
| `f` | Feature work | One Jira ticket link or key | Work / Features |
| `d` | Design doc review | Description, document list | Work / Reviews |
| `c` | Code idea | Description | Code |
| `r` | Reading | One HTTP or HTTPS link with an optional tag | Read |
| `u` | Recurring | Description and cadence | Recurring |

Bare PR numbers use FlightSystems; bare Jira numbers use `FSW`.
Improve tasks default to Uncategorized.

Templates with a Title field start there. Press Tab then `i` to type or paste a description.
PR, Jira, and reading templates start at their required reference. Multiline pasted descriptions stay intact. In Description insert mode, Enter adds a line. In single-line Title, PR, and Jira fields, Enter advances instead. Tab advances without saving; Shift-Tab moves back. Enter on Useful links opens the editor; Tab
accepts the current link and moves to State. Choose a state with its bracketed letter or the arrows.
Choose a category with the displayed number or the arrows. Text fields support the same Vim keys.
Esc leaves insert mode, then `:wq` and Enter save. `:q!` and Enter discard.
Esc in normal/select mode cancels, with confirmation for unsaved changes.
Ctrl-S does not save.

PR and Feature templates look up titles in the background using `gh` and
configured-host `jira issue view --raw`. These tools are optional: lookup failure,
missing tools, or a five-second timeout uses the reference as the task description.
Existing authentication is used; quick-add does not log in. Esc during lookup
returns to the draft without saving.

Design doc review keeps your Description and requires a document link in **Useful links**.
Reading opens **Useful links** directly. Enter `URL | tag` or just the URL, then press Tab.
The URL becomes the Description. The optional tag stays on the link.

For a recurring task, press `A`, then `u`. Enter a description, press Tab, and
pick Daily (`d`), Weekly (`w`), or Monthly (`m`). Save with `:wq`. The task starts
in **Next**. Mark it Done with `s`, then `c`. Board hides it until its next date.
Table shows it as **On hold**. When due, it returns to **Next** with the same ID. The countdown
starts from the completion date (UTC), not the previous scheduled date. Monthly
tasks use the last day of the next month if it is shorter.
Neither waits for title lookup.

Saving opens the template's project/category and clears the text filter so the
new task is visible. Use ordinary `e` afterward to change any other field.

### Improve categories

Use `p`, then `i` to open Improve. In Improve and Work, press `f` to reveal the category numbers. Press a number to apply the filter or Esc to cancel.

- `f0` / `f1` / `f2` / `f3` / `f4` / `f5` / `f6`: All / td / nvim / agents / terminal / system / Uncategorized
- Add or edit an Improve task to choose Category with `1`–`6` or arrows.
- In Table, Tab / Shift-Tab cycle task views within the selected category; `/` filters descriptions.

Board adds start in the focused category. Table adds start Uncategorized;
saving switches the filter to the new task's category.
Changing projects preserves saved category metadata. Improve categories are separate
from Work categories and do not affect sorting. `td show` and `td list --json` include
`improve_category`; category editing is currently TUI-only, like Work metadata.
Old events need no rewrite: category changes append update events.

### Work dashboard (draft)

Use `p`, then `w` to open Work in either layout.

- `f0` / `f1` / `f2` / `f3` / `f4` / `f5`: All / Features / Reviews / Design and learning / Administrative / Uncategorized
- `a` / `e`: add / edit; Board adds use the focused category and column.
- `A`: quick-add from a template with a preset category
- `r`: refresh the selected task's PR and document titles in the background
- In Table, Tab / Shift-Tab cycle task views within the selected category.
- `/`: search descriptions and link references
- Esc from the dashboard: All projects; `q`: quit

All shows one continuous list without category headers. Focused categories use
the same ordering as other Pending views. Administrative covers Jira housekeeping,
messages, and similar work. Only the selected task has an outline.

Dashboard columns, form labels, and related popup titles share Octicons. Project headings and the project switcher reuse the dashboard project icons. Use a Nerd Font to see them.
Link icons distinguish PRs, PR chains, tickets, documents, spreadsheets, slides,
forms, videos, threads, wikis, repositories, folders, and other web links.
Each PR in a chain has its own URL. Each link uses one line; long titles end with an ellipsis.
If there is no cached title, td uses readable text from supported URLs or a
short label such as `#123` or `Google Doc 1`. It uses filenames for PDFs
without downloading them. For arXiv links it fetches the abstract page title.

To name an existing web link, run `td edit <id> --link-label '<url>' 'My label'`.
This name takes priority over fetched titles. Pass `''` to clear it.

### Cached link titles and PR status

GitHub PR links start with ``. Child PRs in a stack are indented and start with `↳`.
After the PR number, a colored icon shows `` Open, `` Draft, `` Queued, `` Merged,
`` Closed, or `` Unknown. The title appears when there is room.

Work, Read, and Improve fetch uncached links in the background and refresh them
when the cache is at least 10 minutes old.
They check tasks in the current project list after applying its filters.
Requests run one at a time with a five-second timeout. `r` refreshes the selected
task's links without waiting for the 10-minute interval. Failed requests keep
cached titles and PR status. Jira summaries use the configured `jira` CLI for tickets on
`flyzipline.atlassian.net`. If no summary is available, td shows the ticket key.

The cache is `$XDG_CACHE_HOME/td/pr-titles.json`, or
`~/.cache/td/pr-titles.json` by default. It stores titles, PR status, and refresh times
by full link URL, separately from the task event log. Cached titles appear immediately;
first-time fetches do not block navigation, editing, saving, or quitting. Quitting
cancels an active refresh. Missing, corrupt, or unwritable caches do not prevent
task entry. Deleting the cache is safe. Task descriptions are never overwritten.
PR lookup uses ordinary `gh` requests, not conditional ETag requests.
Document titles share this cache and refresh policy. Public pages use `curl`
without browser authentication. Confluence page links on `flyzipline.atlassian.net`
use the read-only page API with existing `JIRA_API_USERNAME` and `JIRA_API_TOKEN`.
Credentials pass through stdin, not command arguments; authenticated requests do
not follow redirects or send credentials to other hosts. Missing credentials or
failed lookups keep the short label. Private Google Docs may not provide a title.

When testing with an isolated event log, also set `XDG_CACHE_HOME` to a temporary
directory to keep test titles separate from your normal cache.

### Task fields

Add, Edit, Merge, and Quick Add open in centered panels that stay in place as you move between fields. Long descriptions scroll inside their field. Enter a Title, a Description, or both. Description forms start in Description; press Shift-Tab to reach Title. Existing tasks keep their descriptions and start with no title. Work and Improve offer their own category choices. Other projects and tasks without a project show Uncategorized. Work and Improve tasks default to Uncategorized,
even from a focused category view. Use arrows, `j` / `k`, or Space for category
and state. Use the displayed number for a category. Use `s` / `n` / `i` / `w` for state. Tab moves between fields. Enter on **Useful links** opens the reference editor.

- Paste URLs, Jira keys such as `FSW-12345`, or PR numbers such as `#123`.
  A bare number means a FlightSystems PR. Spaces, commas, and newlines separate entries.
- To link a file in `~/notes`, paste a relative path such as `projects/repo/docs/plan.md`.
  Use `notes:path` for other file types, or start the path with `~/notes/`. Use paths without spaces.
  td stores relative paths and shows icons for docs, reviews, tables, and images.
  Opening local links depends on the terminal.
- Paste one or more links, then press Enter to add them. You can paste links one at a time or all at once. Multiple PRs in the same entry form a stack in input order; put the base PR first. `www.` links default to HTTPS.
- To add a board tag, enter `link | tag`. For example, `https://buildkite.com/org/pipeline/builds/42 | Nightly` shows `[Nightly]` beside the title with a Buildkite icon. Submit tagged entries one at a time. For a PR stack, the tag appears on the first PR. To remove a tag, edit the entry and delete the ` | tag` suffix.
- Use arrows or `j`/`k` to select an entry. Enter edits it; `x` deletes it.
  `J`/`K` reorders entries of the same type. Esc cancels the current input.
- Tab accepts the input and advances to the next field. Esc from the list returns
  to the current field. Save the form with `:wq` and Enter.

Existing links and chains need no migration. PR and Jira URLs use their canonical
paths. Document URLs keep their queries and fragments.

#### Keyboard hyperlinks over SSH

Each link in the table emits its own OSC 8 hyperlink. Wrapped lines
keep their target. Unrecognized legacy references appear as plain text.

Bare Jira IDs resolve to `https://flyzipline.atlassian.net/browse/<ID>`; bare
`#123` or `123` references resolve to `https://github.com/ZiplineTeam/FlightSystems/pull/123`.
For another site/repository, enter its full Jira `/browse/` or GitHub `/pull/` URL.
Note references under `~/notes` use `file://` targets. These links come from saved
Work metadata, not task descriptions.

- **Kitty `Ctrl+Shift+E`** hints plain HTTP(S) URLs and HTTP(S) hyperlinks in
  the visible terminal. The browser opens on the computer running Kitty.
- **tmux `Ctrl+Space`, then `e`** hints existing paths and `file://` hyperlinks
  in the pane. In the td popup, it opens a linked note from the selected task
  or shows a picker if there are several. Neovim opens in a pane on the tmux
  host. Plain `e` still edits the task.

Inside tmux, use a server with native hyperlinks (tmux 3.4+). The repository tmux
config enables `hyperlinks` for xterm-family clients, including Kitty. tmux 3.3a
strips these links; passthrough alone is not a substitute for native support.
A newer client attached to an old server is insufficient. Nested sessions also
need hyperlink support in the outer tmux.

A user-local tmux 3.8 is available on this development machine as
`~/.local/bin/tmux-3.8`; the existing default server was not stopped or replaced.
To try a separate newer server, run this from a fresh SSH shell **outside tmux**:

```bash
env PATH="$HOME/.local/opt/tmux-3.8/bin:$PATH" \
  "$HOME/.local/bin/tmux-3.8" -L td-links -f /dev/null -T hyperlinks \
  new-session -s work "$HOME/.cargo/bin/td"
```

This launches td directly with a minimal tmux configuration. Quitting td ends the
trial session.
The PATH selects the matching tmux executable. Existing sessions stay on their
current server; switching the usual server is a separate action.

Legacy logs load without rewriting history. Legacy Blocked becomes Waiting;
otherwise the saved Work state is preserved, or defaults to No state.
Active/Reviewing/Exploring → In progress; To review/Follow-up → Next;
Idea/Paused → No state; Waiting stays Waiting. New saves use task-wide state,
which overrides later legacy state/blocked updates. New events and task JSON omit
Blocked and nested Work state. Taskwarrior imports map Blocked to Waiting.
The old Blocked flag, shortcut, and urgency penalty are removed. Update older
`td` binaries on other machines before reading new saves; they require the retired
Blocked field.

Work tasks without category metadata appear as Uncategorized. Explicit categories
are preserved. Saving a new Work task from a focused category view opens its saved
category, so it stays visible. Ordinary edits preserve unrelated Work metadata.

For an isolated trial, use the locally prepared sample log (edits persist there):

```bash
~/dotfiles/tools/td/target/debug/td --events ~/dotfiles/tools/td/target/work-demo/events.jsonl
```

Then press `p`, `w`. The sample references are fictional. This does not use
`~/notes/todo/events.jsonl` and does not replace the installed binary.

### General task behavior

State icons: `󰄬` Done, `󰓦` Next, `󰔟` Doing, `󰏤` On hold, and `󰉢` Backlog.
Project icons (Nerd Font): `󰃖` Work, `󰖷` Improve, `󰅴` Code, `󰎞` Note,
`󰂺` Read, and `󰘬` Open source. Custom projects show their names.
Agent icons: `●` Active and `○` Inactive; blank means no linked agent.

Every Pending view keeps tasks completed within the last 24 hours and puts them
first. Completed rows are dimmed, with strikethrough on the description only. Project colors stay unchanged. Dimming depends on your
terminal; it does not change background transparency. Use `s` and choose a workflow state to undo a completion.
After 24 hours they disappear from Pending on the next interaction, but remain
in Done. This uses a rolling 24-hour window, not the calendar day.

The dashboard header shows the project, active filter, and visible counts. Pending counts include tasks done in the past 24 hours. The form header shows
`INSERT`, `NORMAL`, `SELECT`, or `COMMAND`.
The active field has a `>` marker. Text editing shows the cursor. Colors use the
dim borders and muted accents without reverse video. The palette suits the
Solarized Light terminal configuration. Project labels use green. State badges use the colors listed above.

Task rows have pale project backgrounds: improve sage, work blue, code lavender,
note sand, read blush, and opensource mint. Wrapped continuation lines share the
same background, except for state badges. Unset or custom projects keep the terminal background.

The table shows **State | Agent | Description | Links**. All projects adds the **Project** column after State.
Project categories are filters, not columns.
Only the title is bold. The description wraps in regular text. The Links column aligns counts by type: PRs (``), Jira tickets (``), documents (``), web links (``), and videos (``). Press `L` to see and open individual links, including links on Reading tasks. A Reading task saved from a URL shows a plain label instead of the raw URL.
Ctrl-U/Ctrl-D move by screen lines so even descriptions taller than the popup can
be read fully. `j`/`k` still move between tasks. The `>` marker identifies the
selected line without changing category colors or intensity. Deleted tasks are
hidden in the TUI; the CLI can still list them.

Descriptions wrap across lines in add, edit, and merge forms. The form scrolls
to keep the description cursor or selected metadata field visible.

In the add/edit form:

- Tab: move to the next field (wraps after the last field)
- Enter: insert a newline in Description insert mode; otherwise advance or open Useful links
- Up / Down: move between description lines. In normal mode, `j` / `k` also move by line.
- `o` / `O` in Description normal mode: open a line below / above and start typing
- Shift-Tab: move to the previous field
- `:wq` then Enter: save all fields and return to the task list
- `:q!` then Enter: discard the form immediately, without confirmation
- Esc: leave text insert mode; from normal mode or a choice field, request cancellation

If the form has unsaved changes, cancellation asks for confirmation: `y` discards;
`n`, Esc, or Enter keeps editing. An unchanged form closes without a prompt.
A merge always asks before discarding.
Opening a form or moving between fields does not count as a change.

Use `:wq` or `:q!` from text normal mode or any choice field. In text
insert mode, press Esc first; `:` remains ordinary text while inserting.
Esc from the command prompt returns to the form without saving.

Description uses a small set of Vim bindings. Add starts in insert mode; edit
starts in normal mode. Useful links drafts start in insert mode and support the
same single-line keys. Press Esc to switch to normal mode without losing the
draft. Press Enter in either mode to accept it, or Esc in normal mode to discard it.

- `h`/`l` or arrows: move left/right in normal mode
- `0`/`$`: start/end; `w`/`b`: next/previous word; `e`: end of word
- `f{char}`/`F{char}`: find the next/previous character on the current line.
  `;` repeats the last find in the same direction. These also work in Agent settings.
- `i`/`a`: insert before/after the cursor; `I`/`A`: insert at start/end
- `x`: delete the character under the cursor
- `dw`: delete from the cursor to the next word on the same line
- `dd`: delete the current line, including any text that wraps on screen
- In insert mode: type text, use arrows/Home/End, Backspace, or Delete

For Project, use left/right arrows or Space to cycle, first letters to select,
or Backspace/Delete to clear. `h`/`l` also cycle projects. Use `1`–`4` to select
State, or arrows, `j`/`k`, or Space to cycle. Esc requests cancellation.

Existing custom imported values stay unchanged until you select a replacement. The CLI still accepts free-form field values.
Description is required. In the filter view, Enter applies the filter and Esc cancels.

After changing the source, rebuild with `cargo build --manifest-path tools/td/Cargo.toml`
and run `./td/target/debug/td`, or reinstall with `cargo install --path ./td --locked --force`.

## tmux popup

Prefix + `t` opens Desk at 85% of the terminal width. Board fits the tallest
column plus two spare lines, normally between 40% and 75% of terminal height.
Table opens at 75%. The popup keeps its opening height until you close it,
including when you switch layouts with Space. Press `q` from the task list
to close it. The binding in `stow/full/tmux/.tmux.conf` calls `stow/full/tmux/.tmux/td-desk`.
Reinstall TD after Rust changes.
