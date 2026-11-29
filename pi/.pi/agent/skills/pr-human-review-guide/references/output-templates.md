# PR Human Review Guide Output Templates

Follow `../SKILL.md` for review procedure, labels, permissions, and persistent updates. Return raw Markdown or JSON without an outer fence.

## Shared contract

Use the six sections below. Through `../../code-explainer/SKILL.md`, follow the snippet and diagram procedures; preserve renderer output unchanged. Show one explicit before/after comparison at the same abstraction level, with source references for each revision. A companion view may be labeled after-only. Disclose missing evidence instead of inventing a side.

Use two passes: whole-PR understanding first, then granular review of each chunk in the same top-down order. In Diffview, put the numbered rendered overview in the existing top-level `diagram` field. Each `[n]` maps to the nth entry in `chunks`; use the existing stable chunk IDs for navigation and references. Show exact source names and types. Do not use a numbered text list instead of the overview. Give the whole-PR route as a short numbered list; start every second-pass chunk with a one-sentence purpose/change summary. Place relevant proposed comments inside that chunk, next to its source checks, not in a detached end-of-guide list. Include all changed files and all substantive review items, without a count cap. Separate findings from questions and validation gaps; state when no evidence-backed findings were established. Proposed comments need author-facing wording, evidence, impact or reason for asking, and uncertainty.

## Markdown skeleton

````markdown
## Goal
<one high-level sentence: problem and intended outcome>

## Behavior change
- Before (`<base SHA>`): <old behavior>
- After (`<head SHA>`): <same path, new behavior>
- Key difference: <observable consequence>

## PR flow
```text
<source-backed BEFORE / AFTER diagram, or labeled AFTER ONLY companion>
```
Sources: <paths/symbols and revisions; identify unchanged context>

## Core code
**Core pseudocode — Before (`<base SHA>`)**
```text
<old mechanism>
```
**Core pseudocode — After (`<head SHA>`)**
```text
<same mechanism and abstraction level; expose the difference>
```
Sources: <actual symbols and verified path:line ranges for each side, with revisions; place beside each block>

## Review route
### 🧭 Pass 1 — Whole PR
<check intent, end-to-end behavior, boundaries, and cross-cutting risks>
1. <chunk name> — <short role and connection to the next chunk>
<continue in recommended order>

### 🔬 Pass 2 — Chunk 1: <name matching pass 1>
<one-sentence summary of this chunk's purpose/change>
- **Source** — `path:line-range` / `actual_symbol` (revision, LEFT/RIGHT) [🔎 read carefully]
  - Verify: <specific behavior or invariant>
- **💬 Suggested review comments**
  - **<category> · <severity if meaningful>** — `path:lines` (LEFT/RIGHT)
    - Proposed comment: "<concern or question; requested change or evidence where appropriate>"
    - Evidence / why: <trigger, impact, source support, and uncertainty>
  - <use Finding, Needs a check, Question, Curiosity, or Nit as the label>
<repeat chunks through wiring, core behavior, effects/errors, tests, and supporting details; do not invent comments for empty chunks>

## Review focus
<cross-cutting items only; do not repeat chunk comments. State explicitly if no evidence-backed findings were established.>

### Validation / coverage
- Review depth: <deeply inspected versus mapped/skimmed; remaining scope>
- Observed checks: <actually run and results; distinguish inspected tests and PR claims>
- Gaps / internal follow-ups: <missing evidence or validation>
- Comment status: <draft only; nothing posted>

### Context
- Boundary: <exact comparison and mode>
- Base/head: <exact SHAs>
- PR: <number/title/URL, if supplied or verified>
````

Use `Source excerpt` or `Simplified code` labels when appropriate. If the diagram provides the paired comparison, one labeled after-only code block is sufficient.

## JSON skeleton

```json
{
  "context": {
    "diff_boundary": "exact inspected boundary",
    "base_oid": "exact comparison-base SHA",
    "head_oid": "exact head SHA",
    "pr_number": null,
    "title": null,
    "url": null
  },
  "summary": "problem and intended outcome",
  "behavior_change": {"before": "old behavior", "after": "new behavior and consequence"},
  "diagram": ["unchanged rendered overview with [1], [2], ... matching chunks in order"],
  "core_code": [
    {
      "label": "Core pseudocode",
      "id": "core-before",
      "title": "Before: mechanism at base SHA",
      "code": ["old mechanism"],
      "sources": [{"path": "path/from/source", "side": "LEFT", "line": 10, "end_line": 12, "revision": "exact base_oid"}]
    },
    {
      "label": "Core pseudocode",
      "id": "core-after",
      "title": "After: same mechanism at head SHA",
      "code": ["same abstraction level; expose the difference"],
      "sources": [{"path": "path/from/source", "side": "RIGHT", "line": 15, "end_line": 17, "revision": "exact head_oid"}]
    }
  ],
  "chunks": [
    {
      "id": "configuration-boundary",
      "title": "Configuration boundary",
      "summary": "Purpose and behavior change for this small review unit.",
      "relationship": "Consumes scenario inputs; supplies the runtime chunk.",
      "depends_on": [],
      "depth": "careful",
      "diagram": ["actual_entry -> [actual_config] -> actual_runtime"],
      "checks": ["Check that a missing input stops the worker before it starts the job."],
      "hunks": ["<first exact ID>", "<second exact ID>"],
      "related": [
        {
          "title": "Reuse the terrain lookup",
          "hunks": ["<first exact ID>", "<second exact ID>"],
          "motivation": "The caller and validator need the same ground elevation. Compute it once so both use the same result.",
          "code": ["- validate(point)", "+ validate(point, ground_elevation)"],
          "lines": [
            {"hunk": "<first exact ID>", "side": "RIGHT", "line": 15, "label": "`ground_elevation`", "text": "Capture the lookup result at the caller."},
            {"hunk": "<second exact ID>", "side": "RIGHT", "line": 42, "label": "`validate`", "text": "Use the supplied result instead of querying the terrain again."}
          ]
        }
      ],
      "file_summaries": {"path/from/diff": "Build the terrain profile from delivery points"},
      "hunk_notes": {
        "<same exact ID>": {
          "title": "Reuse the cached ground elevation",
          "motivation": "Why this code changes here, and the effect.",
          "code": ["- before: old mechanism", "+ after: changed mechanism"],
          "lines": [
            {"side": "RIGHT", "line": 15, "label": "`ground_elevation`", "text": "Explain a consequence specific to this hunk."}
          ]
        }
      }
    }
  ],
  "files": [
    {
      "path": "path/from/diff",
      "stage": "1. Entry point",
      "reason": "Chunk summary: purpose and change. actual_symbol — why here; what to verify [🔎 read carefully]",
      "suggestions": [
        {
          "id": "stable-observation-id",
          "category": "verification_gap",
          "severity": "Medium",
          "side": "RIGHT",
          "line": 10,
          "end_line": 12,
          "body": "Could we test what happens when the worker starts without a required input?",
          "why": "source evidence, impact, and uncertainty"
        }
      ]
    }
  ],
  "high_risk": ["cross-cutting item with anchor and uncertainty"],
  "validation": {
    "review_scope": "deeply inspected versus mapped/skimmed; state if no findings established",
    "observed": ["checks actually run and results"],
    "gaps": ["missing evidence or uncovered scope"]
  }
}
```

For persistent Diffview reviews, read the host-owned `review-hunks.json` beside the guide. Check its pinned context. `chunks` defines the review route: partition every inventory hunk ID into exactly one nonempty semantic chunk, including the inventory's file-level units for renames, binary/mode changes, submodules, and empty files. Attributes accompanying code appear with the first hunk. Copy IDs exactly; do not invent IDs, truncate the partition, or edit the inventory. If it is unavailable, report that rather than fabricate a plan. Order the chunks by verified call flow: put the highest-level entry point first (link to it as context if unchanged). For each call in that flow, trace its changed implementation from caller to callee before returning to the next call. Explain a shared helper once and link back to it on later paths. Do not group all helpers into a separate low-level pass. A chunk may span files, and different hunks in one file may belong to different chunks. `depends_on` names earlier chunks the reader needs for context, not runtime dependencies that would put callees first. Preserve IDs across refinement. Leave numbers out of chunk titles; Diffview adds them. Give each chunk one concise summary and its own reading checks. Add a local diagram only when the whole-PR diagram does not explain that section. These are slices of the original base/head, not intermediate commits or independently buildable PRs. Use optional `related` groups when two or more hunks in the same section implement one behavior. A group may span files. Give it one short, action-oriented title, list its distinct hunk IDs, and keep its hunks together in the section's route. Do not group unrelated changes. In each chunk, use `file_summaries` for ungrouped files with several hunks: map the exact repository-relative path to one short, source-backed line describing their combined change. Omit an entry if a `related` title already covers it.

Explain each `related` group once, in this order:

1. **Motivation** (`motivation`): State the problem and why these hunks belong together. Do not repeat the section summary.
2. **Core code change** (`code`): Show the shortest faithful before/after excerpt. Use actual identifiers and omit unrelated code.
3. **Line-by-line explanation** (`lines`): Follow the excerpt or execution order. Explain each consequential changed line or step, not mechanical edits. Use a short code fragment or symbol as the visible `label`. Store the exact `hunk` ID, `side`, and `line` separately; Guide validates these against the pinned patch without displaying them. Use `LEFT` for deletions and `RIGHT` for additions. Omit uncertain anchors.

Keep file paths and source line numbers out of all Guide titles, labels, and explanation prose. Use `hunk_notes` for the same three parts on standalone hunks; their map key supplies the hunk ID. For grouped hunks, add a distinct child title and only details not covered by the group. File-level hunks can have just a motivation. Leave source locations to the individual hunk details and the diff.

Keep one `files` entry per changed path for file metadata and anchored suggestions. Its `reason` describes the file's role; `stage` remains a legacy fallback, not chunk ownership. Unchanged entry points belong in diagram/code references, not the changed-file list. Preserve the whole-PR overview at the top level; granular explanations belong in `chunks`. Neovim validates coverage, displays focused native hunks, and owns per-hunk read progress.

Keep file-specific comments in `suggestions`. Set `category` and `severity` separately using the [comment categories](../SKILL.md#review-comment-categories). Write `body` as the proposed author-facing comment, without a category prefix or icon. Use `why` for supporting evidence. Keep one or two short, concrete reading cues in each section's `checks`. Phrase each cue as an observable behavior or question. Place important cross-cutting concerns in the most relevant section, not only in `high_risk`. Keep audit details in `validation`; the viewer does not display either top-level audit field. Empty lists are valid. `end_line` and `why` are optional; use `null` for approximate lines. Anchor LEFT to `base_oid` and RIGHT to `head_oid`; preserve stable suggestion IDs.

Keep core-code `id` values stable across refinements. Put actual source symbol names in code and block titles; do not replace them with conceptual aliases alone. Use repository-relative source paths, verified numeric ranges, and the exact pinned revision. Sources may reference unchanged context files. Do not invent approximate source targets; leave unverified references as plain strings.

## Review TUI

Guide starts with a short plain-English PR summary, followed by the before/after explanation, source-backed diagram, core code, and section list. Each active section starts with its purpose and `checks` (“What to look for”), followed by code, hunks, and anchored discussions. The viewer does not show a bottom-of-guide audit appendix. The JSON schema still uses `chunks` for semantic sections; preserve its keys and IDs.

`go` selects Overview. Enter on Overview opens the full patch in Scrollview. Enter on a section or hunk jumps to pinned code. Tab switches Guide and Threads; both stay in the same dock. Threads shows full conversations and local actions. GitHub import is read-only. Native Diffview folds regions outside the active section without replacing pinned source. `]r`/`[r` cycles Overview and sections. Hunk progress survives regrouping.

Guide `r` updates the guide; `gu` sends refinement feedback to the main Pi session. These requests do not start comment workers. Explain changes and uncertainty in the main session. Update the same JSON atomically; do not create a Markdown artifact for Diffview.
