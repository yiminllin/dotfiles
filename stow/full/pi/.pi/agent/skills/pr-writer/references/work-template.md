# Work PRs and stacks

Keep the repository template, comments and order. Preserve title capitalization,
ticket prefixes, component tags and test-only markers. Do not add personal headings.

| Section | Content |
|---|---|
| Reason for Change | Problem, shared motivation and verified context links. |
| Description of Change | Lead with this PR's outcome. Show how it works against its own base. |
| Criticality of Change | Preserve the full repository checklist. |
| Verification | Follow [Test or Verification](../SKILL.md#test-or-verification). |
| Release Notes | Preserve the full repository checklist. |

Check selections for each PR. Never infer checked defaults from a style PR.
For new stacks, reuse the shared motivation. Preserve distinct existing reasons
unless asked to align them. Use the same architecture layout across the stack
and highlight this PR's changes. Label future stages and integration evidence.

Under Reason for Change, include a flat PR Tree for stacks unless explicitly
omitted. Use verified order, bare PR numbers and only one current marker.
Use branch names before publication. Put the verified tracking link below it.

```markdown
### PR Tree
- #101
- #102 ◀
- #103
```

## Existing work PRs

For a full rewrite of published PRs with this template, use the bundled
[generator](../scripts/generate_pr_chain_descriptions.py)
from this skill directory. It reads GitHub via `gh`. Supply only requested
PRs, in stack order, with existing authentication. Use only an approved
style reference from the same repository.

```bash
python3 scripts/generate_pr_chain_descriptions.py 101 102 103 --repo OWNER/REPO --stdout
```

Use `--help` for options such as `--reason`, `--context-link`, `--style-pr`,
`--omit-pr-tree` and `--write-dir`. Treat output as a draft. Replace generic
prose and unverified defaults using the diff and live body. Restore any
extra required sections the generator omitted. Keep reviewer maps
or Watchouts only for a concrete review need. Never run the generator for a
local branch, a partial edit or another template.
