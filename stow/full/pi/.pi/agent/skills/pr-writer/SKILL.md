---
name: pr-writer
description: Write reviewer-facing pull request titles and descriptions for local branches, single PRs and stacks. Use for "make PR", "make a PR", "create a PR", "draft a PR", "update PR title", "rewrite Verification" and the PR part of "commit and make PR". Not for chat explanations, private guides or review comments.
---

# PR writer

Read [shared writing rules](references/writing-style.md). Use simple English.
Show how the change works. Keep tests short and evidence visible.

## Choose the template

1. Resolve the target from the request, PR or checkout. Check the target
   repository's contribution rules and applicable PR template.
2. For edits, read the live title and body first. Change only the requested
   parts. Preserve other wording, checklist states and presentation.
3. For the work template with Reason for Change, Description of Change,
   Criticality of Change, Verification and Release Notes, follow
   [work and stack rules](references/work-template.md). If a required template
   is missing, obtain it before drafting. Never substitute personal headings.
4. Follow other repositories' own templates. Otherwise use the personal format.

## Personal PR

Use the shared title format and all four Markdown headings:

```markdown
## TLDR
Keep the selected task after refresh, even if the list changes order.

## Why
The cursor follows the row number.

## How
Restore selection by task ID. If sorting moves task A from row 1 to 3,
the cursor follows it to row 3.

## Test
- [ ] Not run: no local build.
```

## Draft from evidence

- Inspect the actual base-to-head diff. For stacks, verify order with Git and
  `git-spice log long` where applicable. Compare each branch to its parent.
  Local drafts need no GitHub access. Flag excluded uncommitted changes.
- Honor explicit title, context, scope and style choices. Use previous PRs for
  style only. Never copy their claims, private notes or verification results.
- Pick the presentation without asking unless the user requests a menu.
  Use [code-explainer](../code-explainer/SKILL.md) to choose and render views.
  Pass the scope and choices directly. For an opt-in menu, follow
  [explanation choices](../code-explainer/choices.md). No nested menu.
- Start with one main view. Show routing with a flow diagram, usage with an
  example, or a simple fix in one sentence. Reserve tables for comparisons.
  Add a view only for a distinct question. Avoid a table per section.
  For complex changes, number the overview and expand only what needs detail.
- Verify names, links, rendered diagrams, evidence and required checkboxes.
  Remove filler, emoji, placeholders and repeated captions.

## Test or Verification

- Group related checks by outcome, not by command. Default to one visible
  line, two for distinct outcomes or a gap. Use a noun (`CI`, `Unit tests`)
  or a short verb-first check. Link the result. Omit routine subchecks.
- Check only confirmed passes. Leave failures, pending and unrun checks unchecked.
  If nothing ran, say why. If unknown, use `- [ ] Verification not confirmed.`
- Keep material differences, retries, exclusions and coverage gaps visible.
  Identify evidence from another revision or PR. Equal pass counts alone do
  not prove equivalent behavior.
- State a single comparison inline. Use a table for multiple results with
  baselines and units. Fold supporting evidence, logs and setup. Put exact reproduction commands in a fenced
  `bash` block inside `<details>` with `<summary>Reproduce locally</summary>`
  when supported. Keep flags, targets and seeds. Label unrun examples.

## Delivery

Draft locally by default. For a section edit, show the minimal diff.
Only create or update a PR when explicitly requested. Confirm the target,
base and head. Use existing authentication. Never log in or push without
approval. Delegate stack submission to `stacked-pr-workflow`. Report draft
status or verify each published URL and note any blockers.
