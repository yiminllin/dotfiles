# Review with Diffview

From the dotfiles root, run `cargo install --locked --path review-tui`. Then run `review` for a committed local branch or `review <PR-number-or-URL>` for a remote PR. The command starts in Scrollview with code focused and Guide showing Overview. Remote reviews fetch pinned source without changing your checkout. Use `review --no-agent` to review without Pi. Pi requires tmux; the dock does not.

## Guide and Threads

`Tab` switches Guide and Threads. Move with `j`/`k`, `gg`/`G`, or `Ctrl-d`/`Ctrl-u`. Press `?` for shortcuts. `Z` toggles full screen. Use `Ctrl-j`/`Ctrl-k` for stacked details/list in the dock, or `Ctrl-h`/`Ctrl-l` side by side in full screen. `Ctrl-h` from the wide list or balanced dock returns to code. `z` expands details; use `←`/`→` to pan and `Esc` to return. A blue `◆` marks the focused pane.

- **Guide:** `go` selects Overview; `gs` selects the current section; `=` selects the current hunk. `Space` folds sections and groups. Browsing Guide does not move the code cursor. In code, only changed lines select a specific hunk. `Enter` jumps into pinned code. Group details show **Motivation**, **Core code change**, then **Line-by-line explanation**. The explanation uses code fragments as labels. Exact source locations stay in individual hunk details and in the diff. Press `r` to update the guide or `gu` to give Pi feedback.
- **Threads:** Browsing threads leaves the code cursor alone; `Enter` jumps to the selected thread. The conversation border shows the comment type and severity. `z` expands the conversation and marks it Pending. `Space` acknowledges Unread without expanding. `S` cycles Pending, Unread, and Done. New replies make the thread Unread. Pi job status and comment severity are separate. `gm` opens local thread actions, including answering Pi, cancelling or retrying a request, and resolving or dismissing the thread.
- **Replies:** Press `r` in Threads. `Enter` adds a line; `Ctrl-u`/`Ctrl-d` scrolls the conversation without editing the draft. Insert mode shows a bar cursor. Press `Esc` for Normal mode and a block cursor, then `:wq` to save or `:q!` to discard.

The dock sits between Before and After in both views. The focused code pane has a colored header and adjacent separator. Both code headers return to their normal style when you focus the dock. From Before press `Ctrl-l` to enter it; from After press `Ctrl-h`. In the stacked dock, `Ctrl-l` moves to After and `Ctrl-h` moves to Before. The dock follows the code cursor and moves with you between Diffview and Scrollview. `:DiffviewClose` stops the dock client but leaves Pi running. `:q` closes only the current Neovim window.

## Diffview and Scrollview

From native Diffview, select Guide Overview and press `Enter` to return to the full pinned patch. In Scrollview, Guide stays on Overview. Press `z` on Overview to show or hide the file tree in the dock. `Enter` opens a file or folds a folder; `n` adds a file note. `q` returns to native Diffview. Both views start in All scope. Switching views keeps your scope; Scrollview still shows the full patch. An excluded section can open in Scrollview without changing scope.

| Keys | Diffview code | Scrollview code | Review TUI |
| --- | --- | --- | --- |
| `]r` / `[r` | Cycle Overview and in-scope sections | Same | — |
| `]c` / `[c` | Next / previous unviewed hunk in the active section; regular diff jumps outside section focus | Move across all hunks | Guide: select hunk |
| `]t` / `[t` | Next / previous unread comment in the active section | Next / previous comment across the patch | Threads: next / previous thread |
| `Tab` / `Shift-Tab` | Cycle files in the Files panel only | Cycle files | Switch Guide and Threads |

The Scrollview file tree opens fully expanded. Folder folds last until you close the review.

Native section focus folds unrelated lines without changing the source buffers. A double rail `║` marks every changed line in a viewed hunk. Unviewed hunks use a single rail `┃`. The current hunk group is amber; all other groups are green. Conversations keep their gutter signs until Done. Done conversations remain available in Threads and through `C`. Section and hunk totals cover the pinned patch regardless of scope. The `|` in each bar shows position, not progress.

| Key in code | Action |
| --- | --- |
| `<leader>gde` | Toggle the native Diffview Files panel |
| `<leader>gdf` | Toggle All/Phoenix scope |
| `<leader>gdv` / `<leader>gdV` | Toggle the current hunk viewed in either view / toggle the whole active section in native Diffview |
| `<leader>gda` / `<leader>gdA` | Add a private note / ask Pi about a line or range |
| `<leader>gdr` | Refresh the diff and saved review data without regenerating |
| `C` | Focus the conversation at the cursor and mark it Pending only if Unread. With no comment, change to end of line. |

In Threads, `C` opens the selected conversation or returns to the thread list. Press `S` in the thread list or an open conversation to cycle local status. In an open conversation, `r` opens the reply editor. The conversation border shows its status. `]t`/`[t` leave focus in code.

In the note editor, press `Esc` then `:wq` to save or `:q!` to discard. Use `:DiffviewReviewReanchor` to relocate a stale comment, with a range for a multi-line anchor. `K` remains available for LSP. Use `:DiffviewReviewAllChanges` to leave native section focus. Normal Diffview commands remain available.

## Main Pi and guide updates

Pi runs beside Neovim in tmux. Press tmux `prefix` + `z` to reveal its pane. If you reuse a Pi session after updating the integration, run `/reload` and reopen `review`.

Pi owns `guide.json`. Its overview explains the goal, changed behavior, and code flow. Its sections partition the exact pinned hunks from Neovim's `review-hunks.json`. Invalid updates keep the last valid plan. Regrouping does not change hunk progress. Guide shows update status and any error without taking focus. You can also ask Pi directly to refine the same guide.

## Ownership and safety

- Children inherit the main session's most recent complete turn at their first
  launch. Initial questions wait until that context exists. Each question points
  them to the shared guide and current comments. They are not live copies of the
  main conversation.
- The main session receives questions and completed replies as background
  context. These updates do not interrupt it or start an extra model turn.
- Workers read pinned Git source through `review_source`, even when the checkout
  is on another branch. They can also use `read`, `grep`, `find`, `ls`, and
  `ask_user_question`. Questions use the installed questionnaire extension's RPC
  dialogs. Other tool calls are blocked. Ask the main session for edits,
  arbitrary commands, or external research.
- Workers have no tmux panes or Agent Board entries. Only the main review agent
  remains visible on the board.
- Closing Diffview leaves work running in the main Pi session. Closing or
  reloading that Pi session stops its workers. Reopen review and retry to resume
  a thread. Do not resume the same child manually while it is running.
- The host owns reply artifacts; Neovim owns comments; only the main agent owns
  guide updates. GitHub access is read-only. There is no comment-publishing action.

The service stores requests, replies, controls, and child histories beside
`guide.json`. This includes inherited main-session context. Treat these files as
private review data. They persist until you remove the review directory.

Diffview automatically saves comments, questions, replies, and source anchors in
`review-history.json`. Stage it with the guide. The archive does not restore live
UI state or worker sessions.

## LSP boundary

`:DiffviewReviewOpenSource` preserves the pinned diff and opens a separate source tab only when HEAD
matches the selected side and tracked files are clean. Use normal LSP mappings
there, then return to the Diffview tab. It does not attach Rust Analyzer to
historical `diffview://` buffers or create worktrees. Other revisions require a
matching checkout; navigation must not silently use a different revision.

## Verification

Run `bash nvim/.config/nvim/tests/review.sh` and `cargo test --locked --manifest-path review-tui/Cargo.toml`. These tests do not call a model provider or GitHub.
