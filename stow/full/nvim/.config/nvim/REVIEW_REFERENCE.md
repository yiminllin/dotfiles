# Review with Diffview

Press `c` in [td](../../../../../tools/td/README.md#task-agents) for an isolated workspace. When Pi finishes, Review checks for saved changes. In the background it refreshes automatically. While you read code, it flags changes until you return to Review or refresh manually. Requested thread fixes refresh when safe. If you are in the Guide or an editor, refresh waits until you return to code. Use `:ReviewStack` in Diffview to choose a branch or PR. Only the active checkout has automatic LSP preparation. The checked-out development branch and the first PR get automatic Guide generation.

The first nonempty development diff starts a separate Pi worker unless a matching Guide exists. The worker sees the pinned diff, not your development conversation. It cannot use tools. Automatic updates use model credits. A commit with the same tree reuses the generated Guide.

You can read the previous Guide in Overview while an update runs. Its old links are disabled. The worker reuses unchanged sections and prioritizes recent hunks. Edits during generation produce one follow-up for the latest snapshot. Temporary failures retry once. Press `u` in Guide to request a fresh result.

Press `]n` or `[n` to jump between recent changes. In Guide, press `R` to show only recent changes. The header shows UPDATING in indigo while the diff or Guide needs a refresh and UPDATED in teal when both are current. Press `?` for the icon key.

Full setup and `dotfiles sync` install `td` and `review-tui`. Open TD inside tmux. Use `C` to attach an existing checkout.

## Guide and Threads

`Tab` switches Guide and Threads. Both Guides show the list and details together. Press `Z` to zoom and focus details, or `Ctrl-j` to focus details without zooming. Scroll with `j`/`k` or `Ctrl-d`/`Ctrl-u`, pan with `←`/`→`, and press `Esc` to return to the list. Press `Z` again to unzoom. `Ctrl-h` from the wide list or balanced dock returns to code. Press `?` for shortcuts.

Previews use an indigo background and a solid bar on the target side. A lighter background and muted bar show the corresponding lines opposite it. Guide previews show the selected hunk, or the first hunk of a file in Scrollview. Returning to code clears the preview.

- **Scrollview Guide:** The index groups changes by section, or by file without a guide. `j`/`k` preview code without marking it viewed. `Space` toggles folders in the file browser. `Esc` in the list restores your original code position. `Enter` jumps to the change. `Shift-Tab` cycles All → Unviewed → Viewed. `/` searches sections, paths and explanations.
- **Diffview Guide:** Guide expands the selected section and collapses the others. Amber ● marks the active section. Indigo ● marks the current unviewed hunk. `j`/`k` preview the selected section, hunk, or file in code without leaving Guide. Overview and folder rows do not move the code cursor. `Enter` moves focus into pinned code. In code, only changed lines select a specific hunk. Group details show **Motivation**, **Core code change**, then **Line-by-line explanation**. The explanation uses code fragments as labels. Exact source locations stay in individual hunk details and in the diff.
- **Guide conversations:** Press `a` on an item and save with `:wq`. Guide items use the same message count, unread dot, and Done check as code comments. Press `C` on the item to open its conversation over the Guide. If the item has several threads, the picker shows each thread’s badge and lists unread threads first. `Esc` closes the picker without marking anything read. In side-by-side zoom, the draft or reader fills the details pane. The item list stays visible. A reply uses the bottom third of the pane. Scroll with `j`/`k`, the arrows, or `Ctrl-d`/`Ctrl-u`. Press `r` to reply below the conversation. Press `C` or `Esc` to return to the same item. You can also open the conversation from Threads. Ask from **Overview** to update the whole guide, or from another item to update only that item. Discussion alone does not change the guide, and the diff stays pinned.
- **Threads:** The index groups code threads by file and line. The counts above the list cover the whole review, even when filtered. Read `−L42` as Before line 42 and `+L42–48` as After lines 42–48. Summaries wrap to two lines. ` 3` on the right means three messages, including the original comment. Bold summaries need attention. Done threads are muted. On entry, Threads selects the nearest matching thread in the current file. `j`/`k` preview its range in code without moving keyboard focus, marking messages read or marking hunks viewed. `Enter` jumps to the selected thread. `C` opens the conversation inline. `Esc` restores the original code position.
- **Filters:** `Shift-Tab` cycles Open → Unread → Done → All → Open. Press `C` to read the selected conversation. Type `/` to search paths and summaries. `Enter` applies the search and `Esc` cancels it. Use `/` then `Enter` to clear it.
- **State:** `d` toggles Open and Done. Reading clears the unread badge without closing the thread. If the new state falls outside the filter, the thread stays selected until you move or change the filter or search. Old private notes stay local and can be marked Done.
- **Replies:** Press `r` in the index or inline conversation to reply. The editor opens beside the conversation. Use `Esc` then `:wq` to save or `:q!` to discard.

The middle header shows a blue **Diffview** or teal **Scrollview** label beside the current file. An underlined header and indigo separators mark the focused pane. Both separators light up when the middle pane has focus. The section number and its bar segment are amber. The section title and both bars stay at the top while you scroll. The upper track fills up to the cursor. Its counter shows the current changed line and the total for the current file. A replacement counts both the deletion and the addition. Context lines do not count. In the lower bar, thick lines show viewed hunks and thin lines show unviewed hunks. Thread counts hide zeros. Teal ● means unread, blue  open and green  Done. Unread threads are a subset of open threads.

Each bracket points toward the code and covers one thread's range. The number beside  counts messages. A dot marks unread activity; its number counts unread messages.  means Pi is working. A faint check marks Done threads. Focus Before for stronger deletion colors.

Focus the middle pane to see Guide, Threads and shortcuts. From Before press `Ctrl-l` to enter it; from After press `Ctrl-h`. In the stacked dock, `Ctrl-l` moves to After and `Ctrl-h` moves to Before. The dock follows the code cursor and moves with you between Diffview and Scrollview. `:DiffviewClose` stops the dock client but leaves Pi running. `:q` closes only the current Neovim window.

## Diffview and Scrollview

In code, press `Space` then `Tab` to switch between Diffview and the full patch in Scrollview. Both views share viewed marks. The switch keeps the source line, column and side when available. For lines outside the patch, Scrollview shows nearby context. If scope excludes the file, switch to All with `<leader>gdf` first.

In Diffview Guide, select Overview and press `Enter` to open the full pinned patch. In the Scrollview file tree, `Enter` opens a file or folds a folder. `q` does nothing in Scrollview. Press `Space gdx` in either code pane to close the whole review. Both views start in All scope. Switching views keeps your scope; Scrollview still shows the full patch. An excluded section can open in Scrollview without changing scope.

| Keys | Diffview code | Scrollview code | Review TUI |
| --- | --- | --- | --- |
| `Ctrl-d` / `Ctrl-u` | Scroll half a page without animation | Same | Scroll half a page |
| `Space Tab` | Switch to Scrollview | Switch to Diffview | — |
| `]r` / `[r` | Cycle in-scope sections without switching views | Same | Same |
| `]c` / `[c` | Move across all hunks in the active section without marking them; regular diff jumps outside section focus | Move across all hunks | Select the hunk in Guide and show its group details |
| `]t` / `[t` | Open threads in the active section, or visible files without a section | Open threads across the patch | Open threads |
| `]T` / `[T` | Same scope, including Done | Same | Same |
| `]u` / `[u` | Same scope, unread only | Same | Same |
| `Tab` / `Shift-Tab` | Cycle hunks in code or files in the Files panel | Cycle hunks | `Tab` switches Guide and Threads. `Shift-Tab` cycles filters in Threads or Scrollview Guide. |

The Scrollview file tree opens fully expanded. Folder folds last until you close the review.

Native section focus folds unrelated lines. Blank space around folds does not change the source buffers. Without a dock, code panes show file badges and comment signs. Wider progress segments represent more changed lines. Focus Guide for exact fractions on partially viewed sections.

| Key in code | Action |
| --- | --- |
| `<leader>gde` | Toggle the native Diffview Files panel |
| `<leader>gdo` | Toggle After-only in either view. Deletion-only hunks show a marker instead of removed text. |
| `<leader>gdf` | Toggle All/Phoenix scope |
| `Space .` / `Space >` | Toggle viewed for the current hunk in either view / the active section in native Diffview |
| `<leader>gda` | Start a Pi conversation on a line or range, or a file header in Scrollview |
| `<leader>gdr` | Refresh the diff and saved review data without regenerating |
| `C` | Read the conversation in the middle pane without leaving code. The icons identify your messages (󰀄) and agent replies (󰚩). Press `C` again or move to another line to dismiss it. For overlapping threads, press the number shown in the middle pane (unread first). `Esc` cancels, `e` switches to editing old private notes, `n` starts a Pi conversation, and `Ctrl-d`/`Ctrl-u` change pages. Without a comment, `C` changes to end of line. |

Long conversations show the opening message and the two latest replies. `za` shows or hides earlier replies. Hidden replies stay unread. `]m`/`[m` jump between messages and expand hidden replies when needed. `Ctrl-d`/`Ctrl-u` scroll the conversation without moving code. Press `a` to answer a waiting Pi question. `d` toggles Done. `Esc` closes the conversation and restores the normal keys.

A message becomes read when its last line appears in an expanded conversation. Jumping over messages leaves them unread. The inline card returns to the first unread message or your saved position. A new Pi reply reopens a Done thread.

Diffview restores the last code position in each section. Scrollview restores its last patch position when you return. Code-pane `]t`/`[t` leave focus in code.

In the conversation editor, press `Esc` then `:wq` to save or `:q!` to discard. If Pi is unavailable, the message stays in Threads. Press `r` to send a new prompt when Pi is available. From a commit-only view, open the full patch before starting a new conversation. Use `:DiffviewReviewReanchor` to relocate a stale comment, with a range for a multi-line anchor. `K` remains available for LSP. Use `:DiffviewReviewAllChanges` to leave native section focus. Normal Diffview commands remain available.

## Main Pi and guide updates

Pi runs in a separate tmux window. Press `Ctrl-j` from code or the bottom of the dock to switch to Pi. Press `Ctrl-k` in Pi to return. In either stacked Guide, the first `Ctrl-j` moves from the list to details. Reopening the same review resumes its saved Pi session if the pane is closed. After updating the integration, run `/reload` in any existing review agent and reopen the task with `c` in TD.

Pi owns `guide.json`. Its overview explains the goal, changed behavior, and code flow. Its sections partition the exact pinned hunks from Neovim's `review-hunks.json`. Invalid updates keep the last valid plan. Regrouping does not change hunk progress. Guide shows update status and errors without taking focus. Regeneration updates the existing guide. Sections lead with the schema and flow, then use concrete examples to explain structures and review comments. You can also ask Pi directly to refine the guide.

## Ownership and safety

- Answered means Pi replied. Press `d` to mark a conversation Done. Offline means the worker is unavailable. New offline comments stay local; reply when Pi is available.
- A worker reply lists successful edits by file. Counts include repeated edits. In the inline conversation, press `Enter` to jump to the latest reply’s edits. For multiple files, select one.
- Thread workers inherit the main session's most recent complete turn at first launch. The development Guide worker does not.
  Initial questions wait for that context. Workers do not mirror the main conversation.
- The main session receives questions and completed replies as background
  context. These updates do not interrupt it or start an extra model turn.
- Thread workers use `review_source` for pinned Git source. They can read the current
  worktree and the shared guide under `~/notes/`. Each request includes recent
  replies from its own thread and a summary from the matching guide, when available.
  Workers use `ask_user_question` to ask for clarification. If you explicitly ask for a file change, workers can edit tracked files or create a new file in an existing directory of the matching checkout. Development workers can also edit new files included in the snapshot. If the file no longer matches the snapshot, refresh and ask again. Creation cannot overwrite a file. Ask the main session for commands or external research.
- Workers have no tmux panes. Only the main review agent
  remains visible on the board.
- Closing Diffview leaves work running in the main Pi session. Closing or
  reloading that Pi session stops its workers. Reopen the review and reply to resume
  a thread. Do not resume the same child manually while it is running.
- Neovim owns comments. The review service publishes replies and validated development Guides. The main Pi agent writes PR Guides. Diffview imports GitHub comments but does not post to GitHub.

The service stores requests, replies, controls, and child histories beside
`guide.json`. This includes inherited main-session context. Treat these files as
private review data. They persist until you remove the review directory.

Without a guide, Diffview stores live state in Neovim's private state directory. It migrates a readable legacy `diffview-review.json` from the worktree root when no current state file exists.

Diffview automatically saves comments, questions, replies, and source anchors in
`review-history.json`. Stage it with the guide. The archive does not restore live
UI state or worker sessions.

## Local edits and re-review

Use the LSP inspection keys in pinned code, including Scrollview. Files on disk must match the selected revision. These keys query the real file without attaching Rust Analyzer to the pinned buffer:

| Keys | Action |
| --- | --- |
| `K` | Show hover in the pinned pane |
| `gd`, `gD`, `gt` | Go to definition, declaration, or type definition |
| `gr`, `gI` | Find references or implementations |
| `gai`, `gao` | Find incoming or outgoing calls |
| `Space s s`, `Space s S` | List document symbols or search workspace symbols |

Navigation opens a source tab. If there are multiple results, use its location list. Close that tab with `:tabclose` to return to the exact review layout, including the Guide if it was open. `Space g d O` (`:DiffviewReviewOpenSource`) opens the selected line in a source tab from native Diffview. Use a normal source buffer for rename, code actions, and formatting.

To refresh manually, press `Space g d R` in Diffview or Scrollview code (`:DiffviewReviewAdvance` in native Diffview). This refreshes the local branch review against the same base. TD includes new non-ignored files without changing the index or moving the branch. Keep private files ignored: new file contents enter local Git objects and can go to the Guide model. Outside TD, stage new files or use `git add -N`. In a TD development workspace, LSP can use a snapshot that matches the files on disk.

Unchanged hunks keep their read status. The full diff compares the branch base with the working copy. `HEAD` separates committed and uncommitted changes. Recent marks only uncommitted hunks that changed in this review cycle. Opening an existing diff sets the first baseline. After a visit, the next main Pi edit or write starts a new cycle. Thread fixes accumulate. Reading, asking questions and switching windows do not clear marks. Committing clears the committed hunks. Reverting a change completely can leave no full-diff hunk to mark. Review saves the view, file, cursor, viewport and conversation locally. On refresh or restart, it restores them when the target still exists. Check Overview for Guide errors. A Guide for an older snapshot is not shown as current. Use lowercase `Space g d r` to reload native Diffview without changing its comparison.

Threads keep their replies and original anchors. If a comment's text is missing or ambiguous, select the new source and use `:DiffviewReviewReanchor`.

In FlightSystems, put `rust_analyzer_json` on `PATH`. TD reviews prepare `rust-project.json` in the background for changed Rust packages if the graph is missing, stale or incomplete. If generation fails, the review stays open.

## Verification

Run `bash stow/full/nvim/.config/nvim/tests/review.sh` and `cargo test --locked --manifest-path tools/review-tui/Cargo.toml`. These tests do not call a model provider or GitHub.
