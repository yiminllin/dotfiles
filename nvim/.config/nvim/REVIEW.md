# Review with Diffview

From the dotfiles root, run `cargo install --locked --path review-tui`. Then run `review` for a committed local branch or `review <PR-number-or-URL>` for a remote PR. The command starts in Scrollview with code focused and Guide tracking the current change. For `review <PR>`, the launcher fetches the PR and base, then opens a clean worktree at the exact PR head. It prefers your current checkout if it matches. If no worktree matches, it creates a detached one under `~/.pi/review-worktrees/` without switching or resetting any existing checkout. These worktrees are kept for reuse. Completing a linked PR-review task in td can remove one if it is unchanged and unused by other reviews. Use `review --no-agent` to review without Pi. Pi requires tmux; the dock does not.

For a review without guide generation, run `review --quick <PR-number-or-URL>` (`qr` in Fish) from a checkout inside tmux. It opens the same pinned patch as `review` in native Diffview and starts a fresh Pi session without sending a prompt. Press `Ctrl-j` to switch to Pi. In td, press `R` on a single-PR review task to open the same mode in a new tmux window and link Pi to the task. td asks before replacing an existing link. Standalone quick reviews use Pi names such as `quick_review:dotfiles/main` or `quick_review:dotfiles#42`. Pi can read the pinned diff and repository, and query the selected PR on GitHub with existing authentication. Quick review does not grant permission to edit files or post to GitHub.

## Guide and Threads

`Tab` switches Guide and Threads. Move with `j`/`k`, `gg`/`G`, or `Ctrl-d`/`Ctrl-u`. Press `?` for shortcuts. `Z` toggles full screen. In Diffview Guide, use `Ctrl-j`/`Ctrl-k` for stacked details/list, or `Ctrl-h`/`Ctrl-l` side by side in full screen. `Ctrl-h` from the wide list or balanced dock returns to code. In Diffview, `z` expands Guide details; use `←`/`→` to pan and `Esc` to return.

Previews use an indigo background and a solid bar on the target side. A lighter background and muted bar show the corresponding lines opposite it. Guide previews show the selected hunk, or the first hunk of a file in Scrollview. Returning to code clears the preview.

- **Scrollview Guide:** The index groups changes by section, or by file without a guide. `j`/`k` preview code without marking it viewed. `C` opens details in the middle pane. `Esc` returns to the index; `Esc` in the index restores your original code position. `Enter` jumps to the change. `Shift-Tab` cycles All → Unviewed → Viewed. `/` searches sections, paths and explanations. `z` switches to the file tree and back.
- **Diffview Guide:** `go` selects Overview; `gs` selects the current section; `=` selects the current hunk. Guide expands the selected section and collapses the others. Amber ● marks the active section. Indigo ● marks the current unviewed hunk. `Space` toggles a section or group. `j`/`k` preview the selected section, hunk, or file in code without leaving Guide. Overview and folder rows do not move the code cursor. `Enter` moves focus into pinned code. In code, only changed lines select a specific hunk. Group details show **Motivation**, **Core code change**, then **Line-by-line explanation**. The explanation uses code fragments as labels. Exact source locations stay in individual hunk details and in the diff. Press `r` to update the guide or `gu` to give Pi feedback.
- **Threads:** The index groups open threads by file and line. The counts above the list cover the whole review, even when filtered. Read `−L42` as Before line 42 and `+L42–48` as After lines 42–48. Summaries wrap to two lines. ` 3` on the right means three messages, including the original comment. Bold summaries need attention. Done threads are muted. On entry, Threads selects the nearest matching thread in the current file. `j`/`k` preview its range in code without moving keyboard focus, marking messages read or marking hunks viewed. `Enter` jumps to the selected thread. `C` opens the conversation inline. `Esc` restores the original code position.
- **Filters:** `Shift-Tab` cycles Open → Unread → Done → All → Open. Press `C` to read the selected conversation. Type `/` to search paths and summaries. `Enter` applies the search and `Esc` cancels it. Use `/` then `Enter` to clear it.
- **State:** `s` cycles Unread → Pending (read but open) → Done → Unread. `d` marks Done or reopens as Pending. If the new state falls outside the filter, the thread stays selected until you move or change the filter or search. Press `A` to answer a waiting Pi question.
- **Thread actions:** `gm` opens **Review thread**. Edit a private note, answer a waiting Pi prompt, or queue all open unreplied private notes in one Pi session. The menu shows the note count before you start.
- **Replies:** Press `r` in the index or inline conversation to reply. The editor opens beside the conversation. Use `Esc` then `:wq` to save or `:q!` to discard.

The middle header shows a blue **Diffview** or teal **Scrollview** label beside the current file. An underlined header and indigo separators mark the focused pane. Both separators light up when the middle pane has focus. The section number and its bar segment are amber. The section title and both bars stay at the top while you scroll. In Diffview, the upper dot starts at the left edge of each section and moves evenly across it in Guide order. A single hunk stays at the left edge. In Scrollview or without a guide, it tracks diff rows across files. Aligned Before and After lines count as one row. In the lower bar, thick lines show viewed hunks and thin lines show unviewed hunks. Thread counts hide zeros. Teal ● means unread, blue  open and green  Done. Unread threads are a subset of open threads.

Each bracket points toward the code and covers one thread's range. The number beside  counts messages. A dot marks unread activity; its number counts unread messages.  means Pi is working. A faint check marks Done threads. Focus Before for stronger deletion colors.

Focus the middle pane to see Guide, Threads and shortcuts. From Before press `Ctrl-l` to enter it; from After press `Ctrl-h`. In the stacked dock, `Ctrl-l` moves to After and `Ctrl-h` moves to Before. The dock follows the code cursor and moves with you between Diffview and Scrollview. `:DiffviewClose` stops the dock client but leaves Pi running. `:q` closes only the current Neovim window.

## Diffview and Scrollview

In code, press `Space` then `Tab` to switch between Diffview and the full patch in Scrollview. Both views share viewed marks. The switch keeps the source line, column and side when available. For lines outside the patch, Scrollview shows nearby context. If scope excludes the file, switch to All with `<leader>gdf` first.

In Diffview Guide, select Overview and press `Enter` to open the full pinned patch. In the Scrollview file tree, `Enter` opens a file or folds a folder; `n` adds a file note. `q` does nothing in Scrollview. Press `Space gdx` in either code pane to close the whole review. Both views start in All scope. Switching views keeps your scope; Scrollview still shows the full patch. An excluded section can open in Scrollview without changing scope.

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
| `<leader>gdv` / `<leader>gdV` | Toggle the current hunk viewed in either view / toggle the whole active section in native Diffview |
| `<leader>gda` / `<leader>gdA` | Add a private note / ask Pi about a line or range |
| `<leader>gdr` | Refresh the diff and saved review data without regenerating |
| `<leader>gds` | Open **Review & Submit** for a GitHub PR; use a line or visual range to add an inline draft |
| `C` | Read the conversation in the middle pane without leaving code. The icons identify your messages (󰀄) and agent replies (󰚩). Press `C` again or move to another line to dismiss it. For overlapping threads, press the number shown in the middle pane (unread first). `Esc` cancels, `e` switches to editing, `n` starts a note, and `Ctrl-d`/`Ctrl-u` change pages. Without a comment, `C` changes to end of line. |

Long conversations show the opening message and the two latest replies. `za` shows or hides earlier replies. Hidden replies stay unread. `]m`/`[m` jump between messages and expand hidden replies when needed. `Ctrl-d`/`Ctrl-u` scroll the conversation without moving code. Press `a` to answer a waiting Pi question. `d` toggles Done. `Esc` closes the conversation and restores the normal keys.

A message becomes read when its last line appears in an expanded conversation. Jumping over messages leaves them unread. The inline card returns to the first unread message or your saved position. A new Pi reply reopens a Done thread.

Diffview restores the last code position in each section. Scrollview restores its last patch position when you return. Code-pane `]t`/`[t` leave focus in code.

In the note editor, press `Esc` then `:wq` to save or `:q!` to discard. Use `:DiffviewReviewReanchor` to relocate a stale comment, with a range for a multi-line anchor. `K` remains available for LSP. Use `:DiffviewReviewAllChanges` to leave native section focus. Normal Diffview commands remain available.

## Submit a GitHub review

Open a GitHub PR review, then press `<leader>gds` in code. The menu lists all queued inline drafts and lets you edit the top-level review message. Choose **Preview and submit**, select **Comment**, **Approve**, or **Request changes**, then confirm the exact batch. A failed or stale submission keeps the draft. If GitHub did not confirm submission, check the PR before retrying. Private notes and Pi conversations are never included.

## Main Pi and guide updates

Pi runs in a separate tmux window. Press `Ctrl-j` from code or the bottom of the dock to switch to Pi. Press `Ctrl-k` in Pi to return. In the stacked Diffview Guide, the first `Ctrl-j` moves from the list to details. Reopening the same review resumes its saved Pi session if the pane is closed. After updating the integration, run `/reload` in any existing review agent and reopen `review`.

Pi owns `guide.json`. Its overview explains the goal, changed behavior, and code flow. Its sections partition the exact pinned hunks from Neovim's `review-hunks.json`. Invalid updates keep the last valid plan. Regrouping does not change hunk progress. Guide shows update status and errors without taking focus. Regeneration updates the existing guide. Sections lead with the schema and flow, then use concrete examples to explain structures and review comments. You can also ask Pi directly to refine the guide.

## Ownership and safety

- Children inherit the main session's most recent complete turn at first launch.
  Initial questions wait for that context. A batch processes its notes in order in one
  session and saves each answer in its own thread. Workers do not mirror the main conversation.
- The main session receives questions and completed replies as background
  context. These updates do not interrupt it or start an extra model turn.
- Workers use `review_source` for pinned Git source. They can read the current
  worktree and the shared guide under `~/notes/`. Each request includes recent
  replies from its own thread and a summary from the matching guide, when available.
  Workers use `ask_user_question` to ask for clarification. If you explicitly ask for a file change, workers can edit tracked files or create a new file in an existing directory of the matching checkout. Creation cannot overwrite a file. Ask the main session for commands or external research.
- Workers have no tmux panes. Only the main review agent
  remains visible on the board.
- Closing Diffview leaves work running in the main Pi session. Closing or
  reloading that Pi session stops its workers. Reopen review and retry to resume
  a thread. Do not resume the same child manually while it is running.
- The host owns reply artifacts; Neovim owns comments; only the main agent owns
  guide updates. Only the user-confirmed **Review & Submit** action writes to GitHub.

The service stores requests, replies, controls, and child histories beside
`guide.json`. This includes inherited main-session context. Treat these files as
private review data. They persist until you remove the review directory.

Without a guide, Diffview stores live state in Neovim's private state directory. It migrates a readable legacy `diffview-review.json` from the worktree root when no current state file exists.

Diffview automatically saves comments, questions, replies, and source anchors in
`review-history.json`. Stage it with the guide. The archive does not restore live
UI state or worker sessions.

## Local edits and re-review

Use the LSP inspection keys in pinned code, including Scrollview opened by `review`. The checkout must be clean and match the selected side. These keys query the real file without attaching Rust Analyzer to the pinned buffer:

| Keys | Action |
| --- | --- |
| `K` | Show hover in the pinned pane |
| `gd`, `gD`, `gt` | Go to definition, declaration, or type definition |
| `gr`, `gI` | Find references or implementations |
| `gai`, `gao` | Find incoming or outgoing calls |
| `Space s s`, `Space s S` | List document symbols or search workspace symbols |

Navigation opens a source tab. If there are multiple results, use its location list. Close that tab with `:tabclose` to return to the exact review layout, including the Guide if it was open. `Space g d O` (`:DiffviewReviewOpenSource`) opens the selected line in a source tab from native Diffview. Use a normal source buffer for rename, code actions, and formatting.

After amending, press `Space g d R` in pinned code (`:DiffviewReviewAdvance`). This advances the open local branch review to HEAD without changing its base. Unchanged hunks stay read. New or changed hunks start unread, and changed files lose any legacy viewed flag. With Pi connected, the advance queues a focused Guide update. Run `:DiffviewReviewTui` to reopen the dock.

Threads keep their replies and original anchors. If a comment's text is missing or ambiguous, select the new source and use `:DiffviewReviewReanchor`.

In FlightSystems, `review` and `review <PR>` prepare `rust-project.json` automatically when the checkout is clean and matches the reviewed head. If the graph is missing, does not cover the changed Rust files, or is older than the relevant build files, the launcher runs `rust_analyzer_json` for the changed files' Bazel packages before starting Neovim. Ordinary Rust edits do not invalidate a graph that still covers the files. `review --quick` skips this setup unless you pass `--rust-target`.

Put `rust_analyzer_json` on `PATH` to enable generation. If generation fails, the review still opens. Use `--rust-target //package:target` only to force generation for a specific target. Close any older review session to avoid running two analyzers.

## Verification

Run `bash nvim/.config/nvim/tests/review.sh` and `cargo test --locked --manifest-path review-tui/Cargo.toml`. These tests do not call a model provider or GitHub.
