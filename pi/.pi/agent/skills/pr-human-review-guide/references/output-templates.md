# PR Human Review Guide Output Templates

Follow `../SKILL.md` for review procedure, labels, permissions, and persistent updates. Return raw Markdown or JSON without an outer fence.

## Shared contract

Use Overview → Section → Hunk. Follow `../../code-explainer/SKILL.md` for diagrams and snippets. Compare the same input and the same level of detail before and after. Show what stayed the same in a refactor. Label unchanged code as context. Use short sentences and common words. Avoid jargon and semicolons in prose.

Choose the section order first. In the top-level **Review flow**, number the sections in that order. Render each section's copy from the same diagram spec. Highlight only the active section with `=====` box borders or a marker in a tree. Keep the labels, order, and connections. Use the renderer's highlight option for boxes. When an example helps, follow the same input through the overview, the relevant sections, and the affected code. Use an extra illustration only when it explains something new. Keep comments and audit notes separate from the explanation.

## Markdown skeleton

````markdown
## Goal
<one high-level sentence: problem and intended outcome>

## Behavior change
- Before (`<base SHA>`): <old behavior>
- After (`<head SHA>`): <same path, new behavior>
- Key difference: <observable consequence>

## Review flow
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
**Review flow**
```text
<same overview diagram with this section highlighted>
```
**Why:** <why this part changes>

**What:** <what it does and how it connects to the rest>

#### Hunk: <specific change>
**Why:** <why the change is needed here>

**Core code change:** <small source excerpt or pseudocode with real names>

**Example:** <one concrete input and what happens to it, or a small diagram>

**Walkthrough:** <one short point per meaningful step. Use short code fragments and anchor them to source. Do not repeat lines shown in the snippet.>

<repeat for substantive hunks. Use a small example or diagram to clarify behavior. Group skim work.>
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
      "summary": "**Why:** The worker needs its inputs before it can start.",
      "relationship": "**What:** Load the inputs and pass them to the worker.",
      "depends_on": [],
      "depth": "careful",
      "diagram": ["same rendered Review flow, with this section highlighted"],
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
          "motivation": "Why this change is needed here.",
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

For persistent Diffview reviews, read the host-owned `review-hunks.json` and check its pinned context. Assign every exact hunk ID to one nonempty section, including file-level entries. If the inventory is missing, report it. Do not edit it or invent IDs. Keep one review question per section. Group related schema and type changes across files. Group mechanical and visibility-only edits for skimming. Split a large section only at a clear change in the question. Order behavior sections by verified flow where it helps. Keep stable IDs and leave numbers out of section titles. A section can span files. A file can span sections. `depends_on` lists earlier sections needed to understand this one. Sections are slices of the pinned diff, not separate commits. Use `related` for hunks that work together and keep them next to each other in the route. Use `file_summaries` only when a related group does not already explain the file's combined change.

For sections, put Why in `summary` and What in `relationship`. Add the matching highlighted Review flow to `diagram`. For substantive hunks, use `hunk_notes`. If several hunks share one change, explain the common steps once in `related` and add each hunk's distinct contribution in its note. Use this order:

1. **Why** (`motivation`): Explain the need for the change here. Do not repeat the section summary.
2. **Core code change** (`code`): Use `code-explainer` to show the smallest faithful excerpt or labeled pseudocode. Keep real function, variable, and type names. Use before/after when it helps. Format the snippet for a narrow pane. Wrap long expressions at meaningful points and omit boilerplate.
3. **Example** (`example`): Show a short input → result example or a small diagram when it makes the behavior clear. Prefer this to another paragraph. Use an array of lines. Keep the example tied to the pinned source or label it illustrative.
4. **Walkthrough** (`lines`): Explain only the steps that need context. Use a short symbol or code fragment as the visible `label`, not the full source line. Explain each step in one short sentence. Store the exact `side` and `line` separately. Use `LEFT` for deletions and `RIGHT` for additions. For `related`, also give the exact `hunk` ID. Omit uncertain anchors.

Keep paths and line numbers out of Guide titles and prose. Let the diff show the source location. For skim and file-level hunks, one short note or a shared explanation is enough. Do not manufacture code for them.

Keep one `files` entry per changed path for file metadata and anchored suggestions. Its `reason` describes the file's role; `stage` remains a legacy fallback, not chunk ownership. Unchanged entry points belong in diagram/code references, not the changed-file list. Preserve the whole-PR overview at the top level; granular explanations belong in `chunks`. Neovim validates coverage, displays focused native hunks, and owns per-hunk read progress.

Keep author-facing comments in `suggestions`. Use `category` and `severity` separately. Put wording in `body` and evidence in `why`. Leave section `checks` empty or omit it for new guides. Keep audit notes in `validation`. Anchor LEFT to `base_oid` and RIGHT to `head_oid`. Preserve still-relevant suggestion IDs. See the [comment categories](../SKILL.md#review-comment-categories).

Keep core-code `id` values stable across refinements. Put actual source symbol names in code and block titles; do not replace them with conceptual aliases alone. Use repository-relative source paths, verified numeric ranges, and the exact pinned revision. Sources may reference unchanged context files. Do not invent approximate source targets; leave unverified references as plain strings.

## Review TUI

Guide shows the overview and its Review flow first. A section shows the highlighted flow, Why and What, its hunks, and anchored discussions. Hunk details show Why, Core code change, Example, and a walkthrough when present. Shared explanations appear on the group row, not above every hunk. The viewer does not show the audit appendix. Keep the existing JSON keys and IDs.

`go` selects Overview. Enter on Overview opens the full patch in Scrollview. Enter on a section or hunk jumps to pinned code. Tab switches Guide and Threads; both stay in the same dock. Threads shows full conversations and local actions. GitHub import is read-only. Native Diffview folds regions outside the active section without replacing pinned source. `]r`/`[r` cycles Overview and sections. Hunk progress survives regrouping.

In Guide, press `a` to start a conversation or `C` then `r` to reply to one. Ask for the edit in that conversation. Overview can update the whole Guide; other items can update only that item. The worker sends the request automatically. Do not direct the reviewer to another shortcut or session. The main Pi session updates the same JSON atomically and reports the result. Do not create a Markdown artifact for Diffview.
