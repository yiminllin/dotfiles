# Dotfiles

My terminal workspace for macOS and Linux: Fish, tmux, Neovim and Pi.

## 1. How to use

**New machine**

```sh
git clone https://github.com/yiminllin/dotfiles.git ~/dotfiles
cd ~/dotfiles
./bootstrap          # Or ./bootstrap --minimal for a lightweight setup
```

If upgrading from before `stow/`, unstow the old packages and remove any old notes scheduler registration before updating. After updating, rerun `./bootstrap` for your profile.

**Routine updates**

```sh
cd ~/dotfiles
dotfiles sync        # Get the latest config and tools, including the CLI
dotfiles sync notes  # Sync all eligible notes now, without running consolidation
dotfiles update      # Upgrade external packages (full setup only)
dotfiles doctor      # Check what needs fixing
```

## 2. Daily workflow

```sh
tmux attach
```

Pick a task in [Desk](tools/td/README.md), work with Pi, then [review the diff](stow/full/nvim/.config/nvim/REVIEW.md) in the same workspace.

```text
╭─ Desk ─────────────────────────────────────────────────────────────────╮
│ Board  │  host-b   All projects                                        │
│                                                                        │
│  Next  3                Doing  3                 On hold  2            │
│ ────────────────────── ──────────────────────── ────────────────────── │
│   – Task B               ! INPUT    Task C        ◇ Task F             │
│   – Review PR #42          <question>             – Task G             │
│   – Task D             ❯ ● IDLE     Task A                             │
│                            <milestone>   2/3                           │
│                          ⟳ RUNNING  Task E                             │
│                            <milestone>   1/4                           │
╰────────────────────────────────────────────────────────────────────────╯
             │
             │  Resume Task A
             ▼
╭─ tmux  /  repo ────────────────────────────────────────────────────────╮
│ You    <task instructions>                                             │
│ Pi     <summary of changes>                                            │
│                                                                        │
│ Task A  ·  <goal>                                                      │
│   ✓ <first milestone>                                                  │
│   ✓ <second milestone>                                                 │
│   ▶ <current milestone>                                                │
│                                                                        │
│ ────────────────────────────────────────────────────────────────────── │
│ > <follow-up>                                                          │
│ ────────────────────────────────────────────────────────────────────── │
│ repo · td/task-a                                        <model> · high │
│────────────────────────────────────────────────────────────────────────│
│              0 › shell      1* › agent-1      2 › Review               │
╰────────────────────────────────────────────────────────────────────────╯
             │
             │  Inspect the changes
             ▼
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
```

Run the tests in **shell**. If they pass and the diff looks right, return to **Desk** and mark the task done.

For PRs, open a [Review task in td](tools/td/README.md#task-agents) or inspect the stack with `git tree`.

## 3. Architecture

| Directory | Contents |
| --- | --- |
| `stow/full/`, `stow/minimal/`, `stow/shared/` | Config packages for each profile and the shared Paper theme |
| `tools/` | Rust tools, notes sync, and Pi memory tools |
| `scripts/` | Setup and checks, plus stable helper paths for installed configs |
| `hardware/` | Keyboard layouts and key remapping |
| `docs/` | [Plugin inventory](docs/PLUGINS.md), [retired tools](docs/GONE_BUT_NOT_FORGOTTEN.md), and [Tunnel](docs/CLOUDFLARE_TUNNEL.md) |
| `local/` | Private tooling. Git ignores it. |

| Where | What lives there | How it stays current |
| --- | --- | --- |
| `~/dotfiles` | Configuration and tools | `dotfiles sync` |
| `~/notes` | Tasks and scratchpads | Every 5 minutes |
| `~/notes` | Documents, reviews and Pi memory | Publish at 08:00 and 20:00 local time |
| Each machine | Worktrees, running sessions and credentials | Local only |

Each poll pulls all remote notes. No local changes or pending commits means no push.
Fedora also runs a full sync and [memory consolidation](stow/full/pi/.pi/agent/extensions/shared-knowledge/README.md#nightly-consolidation) at 03:00.
