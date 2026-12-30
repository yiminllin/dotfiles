# Pi compaction

## Automatic trigger

`dotfiles sync` converts `compaction.triggerPercent` (60% in this repo) to native
`compaction.modelOverrides` using Pi's installed and cached catalog and the installed
Claude Bridge extension. Sync again after installing Claude Bridge or changing its context
window settings. Models without an override use Pi's fallback threshold.

Pi triggers compaction just above the threshold. Large tool batches can overshoot it.
The reserve sets the trigger, not the summary length. Pi uses the model's output limit
for summaries, reduced when needed to fit the context window. `compaction.enabled: false`
disables automatic compaction. The 60% threshold is not a proven quality boundary.

## File inventories

- Inventories below 4,000 JSON characters stay inline. Larger inventories move to
  `<project>/.pi/compaction-inventories/<uuid>.json`, with one reference in the summary.
- Cumulative paths remain in session metadata. Once externalized, later compactions
  keep using a snapshot. A later successful compaction recreates a deleted snapshot.
- Snapshots contain historical paths and provenance, not current Git status or copies
  of source files. They are not automatically deleted and never go into `~/notes`.
- Essential current paths stay in the summary. The assistant must explicitly read an
  inventory when needed; references do not load automatically.
- Summary generation keeps Pi's model, thinking level, recent-message boundary, and
  retry policy. Virtual selections use Pi's default path. Summaries remain lossy.
- Exhausted retries, permanent errors, cancellation, or storage failure leave no new
  checkpoint; the extension does not start an extra default compaction.

Load through the stowed user extensions directory. Run `/reload` in existing Pi sessions
to reload settings and the extension. For a one-off load: `pi --extension <directory>`.

Offline tests (no provider calls):

```sh
node --test stow/full/pi/.pi/agent/extensions/compaction-inventory/test.mjs
```
