# Commit and PR writing

Use simple English. Keep sentences short. Name the action and its effect.
Use the same term throughout. Cut filler, file inventories and repeated facts.
In PRs, let illustrations explain the mechanism. Keep test results easy to scan.

## Choose the convention

Use the target repository, not the current machine or worktree name.
Check its instructions, contribution guide and applicable template first.
Use recent titles for context, not as a substitute for explicit rules.
Preserve required prefixes, ticket IDs, trailers and exact user wording.
Ask if requirements conflict or the target is unclear.

## Personal defaults

Use `[Component] Imperative Summary in Title Case` for both titles.
Capitalize the component, keep acronyms and code identifiers intact, and
prefer one tag. No colon or final period. Aim for 72 characters or fewer.
Reuse the commit subject for a single-commit PR if it describes the whole change.

Keep TLDR, Why and How in order, even for tiny changes. TLDR gives the outcome,
Why the problem, and How the mechanism. If self-evident, use “As titled.” or
“Obvious.” rather than repeating the same sentence.
