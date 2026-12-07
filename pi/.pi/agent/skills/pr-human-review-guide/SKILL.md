---
name: pr-human-review-guide
description: Review or refresh a private human-review guide from a PR URL/number, local Git branch, commit range, Diffview context, or saved guide. Use for review order, file-by-file guidance, anchored questions, or private Markdown/JSON review artifacts; not for public PR text or GitHub review mutations.
---

# PR Human Review Guide

## Purpose and boundary

Produce a private guide that helps a human inspect a change efficiently. Accept local Git evidence by default. A request to generate or refresh a guide authorizes read-only GitHub queries and fetching the needed PR/base refs for the named review in its repository, using existing authentication, without another approval prompt. For a PR URL or number, read current PR metadata and fetch/query the exact PR refs; do not require the user to fetch them. Online reads do not authorize GitHub writes, checkout, or source changes.

Default to private Markdown. Emit structured JSON only when requested or required by a local Diffview/prdv workflow. Read `references/output-templates.md` when exact artifact structure is needed.

Use the same six-part structure for Markdown and Diffview guides: goal, behavior change, PR flow, core code, top-down review route, and review focus. Load `../code-explainer/SKILL.md` to coordinate core-code and diagram procedures for the same verified scope and revisions. Let code explain behavior and the diagram explain relationships; do not repeat them in prose. Keep full-PR context even when the viewer filters ownership. An explicitly requested one-shot guide does not need a separate layout approval. Follow the persistent-guide rules below when maintaining a Diffview artifact.

## Inputs

Accept a PR number/URL, local branch, commit range, current-worktree diff boundary, Diffview/prdv context, or existing guide. For a bare PR number, establish the repo from the checkout or ask if ambiguous. If the local boundary is ambiguous, ask one short question rather than guessing. When remote access or existing authentication is unavailable, use a known local boundary if one exists; otherwise name the missing evidence and ask for a local ref or user-managed authentication. Do not initiate authentication.

## Workflow

1. If refreshing a guide, read it as prior context, not truth.
2. Resolve the exact boundary. For online PRs, use the scoped permission above to read the live PR body, head/base, and fetch only the needed refs if local objects are missing or stale. If Diffview supplied immutable revisions, preserve that boundary; report remote drift rather than silently switching revisions. Keep the review limited to the named PR; parent PRs provide context, not additional review scope. Do not checkout, reset, clean, or alter the working tree. Record head SHA and the boundary inspected; local refs alone do not prove current remote state.
3. Inspect the diff, changed-file list, relevant surrounding code, tests, and repository guidance. Do not modify source files.
4. Build a private context packet: PR metadata and body claims, exact diff boundary, intent, touched subsystems, file list, mechanical/generated churn, observed validation, and gaps. Check stated PR intent against code.
5. State the PR goal in plain language: the problem it addresses and intended outcome, not a file inventory. Explain the verified before/after behavior and observable consequence. If requested, offer three alternative one-line goal summaries before expanding the chosen framing; do not make this a startup checkpoint.
6. Pass the pinned scope and the guide's selected views to `code-explainer`; do not open a nested menu. Use it to produce a source-backed PR-flow diagram and the smallest faithful core-code view. Keep actual source identifiers and consequential conditions/error paths. Beside each core-code block, name the actual symbol and verified file/line range at its pinned revision so the reader can jump to source; pseudocode line numbers are not source anchors. For PR guides, make the central before/after comparison explicit in paired code or diagram views. Compare the same path or mechanism at the same abstraction level: do not compare an old call signature with a detailed new implementation. Choose a diagram comparison for structural changes and code for behavioral changes; use both only when complementary. Label each side and its revision. Label any after-only companion view as such. Verify both revisions independently; when evidence is missing, explain why a paired comparison cannot be shown rather than inventing it.
7. Use two passes: whole-PR intent, behavior, and boundaries first, then granular chunks. For Diffview, use [Numbered overview + details](../code-explainer/SKILL.md#numbered-overview--details) with exact names and types as the preset, without a presentation menu. Choose the review order first; use its numbers on the rendered overview and in the matching chunks. A separate focused view can provide the before/after comparison when the overview shows only the current flow. Start each chunk with a one-sentence summary, followed by its source checks and proposed comments. Order the chunks by verified call flow: put the highest-level entry point first (link to it as context if unchanged). For each call in that flow, trace its changed implementation from caller to callee before returning to the next call. Explain a shared helper once and link back to it on later paths. Do not group all helpers into a separate low-level pass. Keep supporting tests and generated details with the flow they support when practical. Include unchanged entry points as clearly labeled context references, not changed Diffview files. Give each changed file a stage and a short reason naming the relevant symbol and what to verify; label depth `read carefully`, `deep`, `skim`, or `optional/generated` in that reason. Include every changed file, even under ownership filtering; group mechanical files for skim coverage in Markdown.
8. Review the high-signal code, not just its structure: check correctness, assumptions, operational risk, edge cases, API/layering fit, compatibility, churn, and validation gaps. Include all substantive review questions and verified risks, grouped by route stage/file. A request to test guide generation still requires this source review; do not silently replace it with an orientation-only exercise. State actual review depth and uninspected scope without claiming an exhaustive audit. Remove repetition and generic checklist questions, not evidence-backed items to meet a count limit.
9. Put `Suggested review comments` inside each relevant chunk. Classify each comment using the categories below. Keep category separate from severity. Keep final review focus for cross-cutting items and coverage, without repeating chunk comments. Give each actionable item proposed comment wording, a label, a proven file and side/line/range, and its impact or reason for asking. Do not present a reading checklist as review comments. If no evidence-backed findings were established, say so; do not invent defects to fill the section. Keep internal follow-up checks in validation notes unless they merit an actionable author-facing comment. Mark approximate Markdown anchors `approx`; use `null` in JSON. Never invent line numbers.
10. Apply final review-quality rules in `~/.pi/agent/APPEND_SYSTEM.md` and repository guidance. Deliver the guide directly; save a file only when requested.

## Persistent Diffview guides

Write one JSON artifact atomically; do not create a separate Markdown guide. Reuse a valid guide unless it is missing, invalid, stale, lacks a source-backed diagram or representative core-code view, lacks a complete semantic chunk partition when the host provides `review-hunks.json`, or is explicitly requested for refresh. New optional template fields alone do not require regeneration.

The main Pi review session owns guide generation and iteration; parallel comment workers are read-only. For a requested update, read the existing guide, local comments, and completed worker replies. Verify substantive conclusions against the pinned source, then update the same code-diagram/core-code-based guide. Authorized ongoing updates may revise understanding or order, but do not rewrite the guide after every reply. Keep detailed discussion in threads. Explain changes and uncertainty in the visible main Pi conversation.

Put a two- or three-sentence plain-English summary first: name the problem, what changes, and why it matters. Start each section with its purpose and one or two concrete cues in `checks`: say what to look at and what should happen. Explain unfamiliar terms once and keep exact symbols in code and source links. Put important cross-cutting concerns in the section where the reader can check them. Keep detailed audit notes in `validation`; the viewer does not show a final focus or coverage section.

For related hunks, write one group explanation in this order: motivation, core code change, then line-by-line explanation. Use source symbols or code fragments as labels; keep paths and line numbers in structured anchors, not Guide prose.

Preserve exact revision stamps, stable chunk/core-code IDs, inventory hunk IDs, and still-relevant suggestion IDs. Use the template's structured source anchors for navigable code references. Neovim owns the hunk inventory, comment state, hunk/file progress, and ownership filters; do not edit them.

## Visual labels

Use restrained emoji in private guides: `🧭 Pass 1 — Whole PR`, `🔬 Pass 2 — Chunk …`, `[🔎 read carefully]` (or `[🔎 deep]`), `[👀 skim]`, `[📎 optional/generated]`, and `💬 Suggested review comments`. Keep the text labels; emoji supplement meaning, not severity or review-completion state. Do not change rendered diagrams, code, source anchors, or JSON keys/IDs to add decoration. Public PR descriptions remain emoji-free.

## Write concise review comments

Lead with the trigger and impact, then make the ask. When helpful, show one small example checked against pinned source. Name who writes or reads unfamiliar data when it matters. Label untested behavior and keep source anchors.

Example: “If `support.yaml` fails its checksum after `scenario.json` is copied, cleanup can publish that input as output even though the simulator never ran. Can we stage inputs separately?”

## Review comment categories

Pick one category per suggested comment:

| JSON `category` | Use it for |
| --- | --- |
| `finding` | A source-backed defect or concrete risk. Explain the trigger and impact. |
| `verification_gap` | A missing test, check, or piece of evidence. Say what it should verify. |
| `question` | A clarification or follow-up whose answer could affect the review. Do not assert a defect. |
| `curiosity` | A useful request for context, not a requested change. |
| `nit` | A minor local suggestion. Omit it unless useful. |

Set `severity` separately: `Blocker` or `High` (red) for serious issues, `Medium` (orange) for meaningful concerns, `Low` (yellow) for non-blocking concerns, and `Info` (slate gray) for informational comments and nits. Use `null` if there is no meaningful severity. A missing check can be high severity without being a finding. Use plain category labels in Markdown and keep icons out of JSON comment bodies.

## Output contract

For raw artifact requests, return only the Markdown guide or JSON object: no preface, status wrapper, redirect instructions, or fenced wrapper. Follow the six-part structure in `references/output-templates.md`. Start with a very high-level goal, then behavior change, PR flow, core code, review route, and review focus. Include exact revision context and validation/coverage notes without burying the goal. Keep the overview concise through organization, not by capping questions or findings. Require a directly comparable before/after view and explicit proposed review-comment wording; distinguish findings from questions and state review coverage. Follow the template's compatibility notes for fields the Diffview viewer does not yet display.

Outside raw artifact mode, report `draft only` and state that no GitHub review or source/Git state was changed. If authorized guide artifacts were updated, say so. Keep the packet private; do not turn it into public PR prose or reply only with an artifact path.

## Guardrails

- Local reads are the default. Requested guide generation or refresh includes scoped read-only GitHub queries and needed PR/base-ref fetches using existing authentication; do not ask again. Unrelated network access still requires approval. Never initiate login or read credentials.
- Do not post, approve, request changes, resolve threads, or edit PR bodies from this skill; route separately requested GitHub writes to their owning workflow.
- Treat uncertain intent as a question, not a defect. Include every substantive, actionable review item with evidence and uncertainty; do not impose an arbitrary count cap or pad the guide with speculative comments.
- If the change is too large for confident review, say so and provide a phased order.
