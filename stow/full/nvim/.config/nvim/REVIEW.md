# Neovim Review

Read a change in context, compare both sides and ask Pi about a specific line.

## 1. How to use

```sh
tmux attach
td
```

| In [Desk](../../../../../tools/td/README.md#task-agents) | Where to start |
| --- | --- |
| Development task | Save your edits, then open the Review window. |
| Review task with a PR link | Open the task. Review starts on a detached checkout. |

## 2. Daily workflow

New reviews open in **Scrollview**. Use the **Guide** to preview changes on both sides.

```text
╭─ Review  /  file.rs ───────────────────────────────────────────────────╮
│ Before              │ Guide     Threads       │ After                  │
│─────────────────────┼─────────────────────────┼────────────────────────│
│ 10  fn run() {      │ Overview                │ 10  fn run() {         │
│ 11      setup();    │ ● Change 1              │ 11      setup();       │
│ 12      old();      │   ├ file.rs             │ 12      new();         │
│ 13  }               │   └ tests.rs            │ 13  }                  │
│                     │   Change 2              │                        │
│                     │─────────────────────────│                        │
│                     │ Motivation              │                        │
│                     │ <reason for change>     │                        │
│────────────────────────────────────────────────────────────────────────│
│              0 › shell      1 › agent-1      2* › Review               │
╰────────────────────────────────────────────────────────────────────────╯
             │
             │  Ask about file.rs, line 12
             ▼
╭─ Review  /  Threads ───────────────────────────────────────────────────╮
│ file.rs                                                                │
│ ❯ +L12     <question about the new call>                  2 messages   │
│   +L18     <follow-up question>                           1 message    │
│ tests.rs                                                               │
│   +L30     <question about coverage>                      3 messages   │
│────────────────────────────────────────────────────────────────────────│
│ file.rs  +L12                                                          │
│                                                                        │
│ You    <question about the new call>                                   │
│ Pi     <answer based on the pinned code>                               │
│                                                                        │
│ ────────────────────────────────────────────────────────────────────── │
│ > <reply>                                                              │
╰────────────────────────────────────────────────────────────────────────╯
```

Mark the thread done when the answer resolves your question. Use **Diffview** to review one section at a time or **Scrollview** to read the whole patch.

Run `scripts/preview-review` in a tmux window to test the current dotfiles branch. It builds TD and Review TUI offline and runs the branch’s Neovim review configuration and Guide service in that window. Guide replies are simulated. Questions stay local. Press `Ctrl-h` from After to focus the Guide. Use `:qa` to exit. Restart the preview after changing the tools.

Treat review files as private. Review can import GitHub comments but never posts them. Automatic Guide updates use model credits.

## 3. Architecture

### Data model

Rust pseudocode · [Review TUI](../../../../../tools/review-tui/src/main.rs)

```rust
struct Snapshot {
    guide: Vec<Row>,
    thread_tree: Vec<Row>,
    scrollview: bool,
}

struct Row {
    path: Option<String>,
    viewed: Option<bool>,  // Code review progress
    unread: usize,         // Unread messages
}

enum Filter { Open, Unread, Done, All }  // Threads only
```

### Data flow

**Build the Guide.** Neovim identifies the changes. Pi groups them into sections.

```text
+---------------+  Neovim   +-------------------+ Pi groups  +-------------+
| Pinned diff   +---------->+ Hunk IDs          +----------->+ Guide       |
| file.rs       |           | review-hunks.json |            | guide.json  |
+---------------+           +-------------------+            +-------------+
```

**Ask about line 12.** The reply stays attached to the line you selected.

```text
+---------------+  request  +-------------------+   answer   +-------------+
| Question      +---------->+ Thread worker     +----------->+ Threads     |
| Line 12       |           | Reads pinned code |            | Line 12     |
+---------------+           +-------------------+            +-------------+
```

The counter beside the progress bar shows changed lines through the cursor divided by total changed lines. It counts additions and deletions, not context. The lower bar tracks read progress.

Regrouping hunks preserves review progress. Closing a thread does not mark the code viewed.

### Software architecture

```text
Review
+-- Review TUI (Rust)    Display Guide and Threads
+-- Neovim (Lua)         Manage the diff, anchors and comments
+-- Pi review service    Route requests and collect replies
|   +-- Guide worker     Group development changes into sections
|   \-- Thread worker    Answer a question using pinned source
\-- Main Pi agent        Write the Guide for a pull request
```

The TUI sends actions to [Neovim](lua/utils/diffview_review_tui.lua) and receives snapshots over a local socket. Neovim exchanges [request and reply files](lua/utils/diffview_review_agent.lua) with the [Pi service](../../../pi/.pi/agent/extensions/review-service/service.mjs).

[Full reference](REVIEW_REFERENCE.md) · [Guide and Threads](REVIEW_REFERENCE.md#guide-and-threads) · [Re-review](REVIEW_REFERENCE.md#local-edits-and-re-review)
