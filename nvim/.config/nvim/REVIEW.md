# Review with Diffview

From the dotfiles root, run `cargo install --locked --path review-tui`. Then run `review` for a committed local branch or `review <PR-number-or-URL>` for a remote PR. The command starts in Scrollview with code focused and Guide showing Overview. For `review <PR>`, the launcher fetches the PR and base, then opens a clean worktree at the exact PR head. It prefers your current checkout if it matches. If no worktree matches, it creates a detached one under `~/.pi/review-worktrees/` without switching or resetting any existing checkout. These worktrees are kept for reuse. Completing a linked PR-review task in td can remove one if it is unchanged and unused by other reviews. Use `review --no-agent` to review without Pi. Pi requires tmux; the dock does not.

For a review without guide generation, run `review --quick <PR-number-or-URL>` (`qr` in Fish) from a checkout inside tmux. It opens the same pinned patch as `review` in native Diffview and starts a fresh Pi session without sending a prompt. Press tmux `prefix` + `z` to reveal Pi. In td, press `R` on a single-PR review task to open the same mode in a new tmux window and link Pi to the task. td asks before replacing an existing link. Standalone quick reviews use Pi names such as `quick_review:dotfiles/main` or `quick_review:dotfiles#42`. Pi can read the pinned diff and repository, and query the selected PR on GitHub with existing authentication. Quick review does not grant permission to edit files or post to GitHub.

## Guide and Threads

`Tab` switches Guide and Threads. Move with `j`/`k`, `gg`/`G`, or `Ctrl-d`/`Ctrl-u`. Press `?` for shortcuts. `Z` toggles full screen. Use `Ctrl-j`/`Ctrl-k` for stacked details/list, or `Ctrl-h`/`Ctrl-l` side by side in full screen. `Ctrl-h` from the wide list or balanced dock returns to code. `z` expands Guide details; use `←`/`→` to pan and `Esc` to return. A blue `◆` marks the focused pane.

- **Guide:** `go` selects Overview; `gs` selects the current section; `=` selects the current hunk. `Space` folds sections and groups. `j`/`k` preview the selected section, hunk, or file in code without leaving Guide. Overview and folder rows do not move the code cursor. `Enter` moves focus into pinned code. In code, only changed lines select a specific hunk. Group details show **Motivation**, **Core code change**, then **Line-by-line explanation**. The explanation uses code fragments as labels. Exact source locations stay in individual hunk details and in the diff. Press `r` to update the guide or `gu` to give Pi feedback.
- **Threads:** `]t`/`[t` wrap through unread threads without moving the code cursor or marking them read. `j`/`k` browse all threads; `Enter` jumps to code. `Space` marks a thread read. `C` expands the conversation and marks it read; `h`/`l` pan, `C` returns to the list, and `Ctrl-j` focuses the tmux pane below. If Pi needs input, the conversation shows the question and options. Press `a` to answer. Red means unread, yellow means queued or replying, and green means read or done. `S` cycles local state.
- **Thread actions:** `gm` opens **Review thread**. Edit a private note, answer a waiting Pi prompt, or queue all open unreplied private notes in one Pi session. The menu shows the note count before you start.
- **Replies:** Press `r` in Threads, with or without zoom. The editor starts in Insert mode. `Enter` adds a line, and `Ctrl-u`/`Ctrl-d` scroll the conversation. In Normal mode, `dd` deletes a line and `dw` deletes a word. `:wq` saves without switching threads; `:q!` discards. New replies scroll into view only if you were at the bottom.

The dock sits between Before and After in both views. The focused code pane has a colored header and adjacent separator. Both code headers return to their normal style when you focus the dock. From Before press `Ctrl-l` to enter it; from After press `Ctrl-h`. In the stacked dock, `Ctrl-l` moves to After and `Ctrl-h` moves to Before. The dock follows the code cursor and moves with you between Diffview and Scrollview. `:DiffviewClose` stops the dock client but leaves Pi running. `:q` closes only the current Neovim window.

## Diffview and Scrollview

From native Diffview, select Guide Overview and press `Enter` to return to the full pinned patch. In Scrollview, Guide stays on Overview. Press `z` on Overview to show or hide the file tree in the dock. `Enter` opens a file or folds a folder; `n` adds a file note. `q` returns to native Diffview. Both views start in All scope. Switching views keeps your scope; Scrollview still shows the full patch. An excluded section can open in Scrollview without changing scope.

| Keys | Diffview code | Scrollview code | Review TUI |
| --- | --- | --- | --- |
| `]r` / `[r` | Cycle Overview and in-scope sections; focus Guide | Same | Same |
| `]c` / `[c` | Move across all hunks in the active section without marking them; regular diff jumps outside section focus | Move across all hunks | Select the hunk in Guide and show its group details |
| `]t` / `[t` | Next / previous unread comment in the active section | Next / previous comment across the patch | Threads: next / previous unread thread |
| `Tab` / `Shift-Tab` | Cycle hunks in code or files in the Files panel | Cycle hunks | Switch Guide and Threads |

The Scrollview file tree opens fully expanded. Folder folds last until you close the review.

Native section focus folds unrelated lines without changing the source buffers. A double rail `║` marks every changed line in a viewed hunk. Unviewed hunks use a single rail `┃`. The current hunk group is amber; all other groups are green. Conversations keep their gutter signs until Done. Done conversations remain available in Threads and through `C`. Guide shows one bracket per section of the pinned patch, regardless of scope. Wider brackets represent more changed lines. Green fill shows the share of hunks viewed. A fraction appears below each partially viewed section, and amber brackets mark the selected section.

| Key in code | Action |
| --- | --- |
| `<leader>gde` | Toggle the native Diffview Files panel |
| `<leader>gdo` | Toggle After-only in either view. Deletion-only hunks show a marker instead of removed text. |
| `<leader>gdf` | Toggle All/Phoenix scope |
| `<leader>gdv` / `<leader>gdV` | Toggle the current hunk viewed in either view / toggle the whole active section in native Diffview |
| `<leader>gda` / `<leader>gdA` | Add a private note / ask Pi about a line or range |
| `<leader>gdr` | Refresh the diff and saved review data without regenerating |
| `<leader>gds` | Open **Review & Submit** for a GitHub PR; use a line or visual range to add an inline draft |
| `C` | Open the conversation at the cursor. For overlaps, use the unread-first picker to open, edit a private note, or add a new one. With no comment, change to end of line. |

Diffview restores the last code position in each section. Scrollview restores its last patch position when you return. Code-pane `]t`/`[t` leave focus in code.

In the note editor, press `Esc` then `:wq` to save or `:q!` to discard. Use `:DiffviewReviewReanchor` to relocate a stale comment, with a range for a multi-line anchor. `K` remains available for LSP. Use `:DiffviewReviewAllChanges` to leave native section focus. Normal Diffview commands remain available.

## Submit a GitHub review

Open a GitHub PR review, then press `<leader>gds` in code. The menu lists all queued inline drafts and lets you edit the top-level review message. Choose **Preview and submit**, select **Comment**, **Approve**, or **Request changes**, then confirm the exact batch. A failed or stale submission keeps the draft. If GitHub did not confirm submission, check the PR before retrying. Private notes and Pi conversations are never included.

## Main Pi and guide updates

Pi runs beside Neovim in tmux. Press tmux `prefix` + `z` to reveal its pane. Reopening the same review resumes its saved Pi session if the pane is closed. After updating the integration, run `/reload` in any existing review agent and reopen `review`.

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
