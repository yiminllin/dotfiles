# td

A task board for the terminal. Open a task to pick up its code, Pi session and review.

## 1. How to use

```sh
tmux attach
td add "Task A" --project improve --state next
td
```

## 2. Daily workflow

### Board and Table

**Board** shows Next, Doing and On hold. **Table** also includes the backlog and completed tasks.

### Task agents

Open a new development task in Desk. Choose a repository and name the agent.

```text
╭─ Desk ─────────────────────────────────────────────────────────────────╮
│ host-b  │  All projects   Pending                                      │
│                                                                        │
│   State      Proj      Agent      Description               Links      │
│ ────────────────────────────────────────────────────────────────────── │
│ ❯ Next       Improve   – NONE     Task A                               │
│   Next       Work      – NONE     Review PR #42             #42        │
│   Doing      Work      ! INPUT    Task C                    <ticket>   │
│   Doing      Improve   ⟳ RUNNING  Task E                    <PR>       │
│   On hold    Work      ◇ OFFLINE  Task F                    <ticket>   │
│   Backlog    Note      – NONE     Task H                    <doc>      │
╰────────────────────────────────────────────────────────────────────────╯
             │
             │  Open Task A
             ▼
╭─ New workspace ────────────────────────────────────────────────────────╮
│ Repository    ~/repo                                                   │
│ Agent name    task-a                                                   │
│                                                                        │
│              [ Create workspace and open ]                             │
╰────────────────────────────────────────────────────────────────────────╯
             │
             │  Start work on tools/td/task-a
             ▼
╭─ tmux  /  repo ────────────────────────────────────────────────────────╮
│ You    <task instructions>                                             │
│ Pi     <plan for Task A>                                               │
│                                                                        │
│ Task A  ·  <goal>                                                      │
│   ▶ <first milestone>                                                  │
│   ○ <second milestone>                                                 │
│   ○ <third milestone>                                                  │
│────────────────────────────────────────────────────────────────────────│
│              0 › shell      1* › agent-1      2 › Review               │
╰────────────────────────────────────────────────────────────────────────╯
```

Test the change in **shell** and [inspect the diff in Review](../../stow/full/nvim/.config/nvim/REVIEW.md). Return to Desk to mark the task done. Reopening a pending task resumes its linked workspace.

For a PR, open a Review task with a PR link. It starts in Review on a detached checkout.

## 3. Architecture

### Data model

Rust pseudocode · [Task and events](src/data.rs) · [Workflow states](src/state.rs)

```rust
struct Task {
    description: String,
    status: TaskStatus,           // Task lifetime
    state: TaskState,             // Board column
    agent: Option<AgentSession>,  // Linked workspace
}

enum TaskStatus { Pending, Completed, Deleted }
enum TaskState  { None, Next, InProgress, Waiting }
```

### Data flow

Create “Task A” on `host-a`. After notes sync, move it to **Doing** on `host-b`.

```text
+----------------------------+     +----------------------------+
| 1. host-a.jsonl            |     | 2. host-b.jsonl            |
| TaskCreated: Next          |     | TaskUpdated: InProgress    |
+---------------+------------+     +------------+---------------+
                |                               |
                | creation              update  |
                v                               v
          +-----+-------------------------------+-----+
          | 3. Replay events by task ID               |
          | Order by logical clock, then host.        |
          +---------------------+---------------------+
                                |
                                | current task
                                v
                  +-------------+-------------+
                  | 4. Desk: Doing            |
                  | Task A                    |
                  +---------------------------+
```

Each machine appends tasks to `~/notes/todo/<host>.jsonl` and reads all synced logs.
Board shows [agents on other machines](REFERENCE.md#task-agents) from the [status server](../td-status-server/README.md).
Open the session or change the linked task on its original machine.

### Software architecture

```text
td
+-- cli.rs        Handle commands such as td add
+-- tui.rs        Show tasks in Board or Table
+-- data.rs       Append events and rebuild tasks
\-- agent.rs      Open or resume a tmux workspace
    +-- shell     Edit and test in the worktree
    +-- Pi        Resume the linked session
    \-- Review    Inspect saved changes
```

The [CLI](src/cli.rs) and [Desk](src/tui.rs) share the [event store](src/data.rs). The [agent module](src/agent.rs) saves the workspace link as a task event.

[Full reference](REFERENCE.md) · [Build](REFERENCE.md#build-and-install) · [Task agents](REFERENCE.md#task-agents) · [Controls](REFERENCE.md#tui-keys)
