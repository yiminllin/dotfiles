import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { tmpdir } from "node:os";
import test from "node:test";

test("shared recall respects local results, filters and prompt budgets", async (t) => {
  const home = mkdtempSync(join(tmpdir(), "pi-knowledge-"));
  t.after(() => rmSync(home, { recursive: true, force: true }));
  process.env.HOME = home;
  const { default: register } = await import("./index.ts");
  const hooks = {};
  register({ on: (name, fn) => { hooks[name] = fn; } });
  const branch = [];
  const ctx = { cwd: "/repo/dotfiles", sessionManager: { getBranch: () => branch } };
  const start = () => hooks.before_agent_start({ messageType: "user" }, ctx);
  const search = (input = {}, output = "") => hooks.tool_result({
    toolName: "memory_search", input: { query: "task log", ...input },
    details: { count: output ? 1 : 0, output },
  }, ctx);
  assert.equal(await start(), undefined);
  assert.equal(await search(), undefined);

  const root = join(home, "notes/pi-memory/shared");
  mkdirSync(join(root, "projects"), { recursive: true });
  const write = (file, text) => writeFileSync(join(root, file), text);
  write("preferences.md", "Prefer monochrome icons.");
  const { message } = await start();
  assert.equal(message.display, false);
  branch.push({ type: "custom_message", ...message });
  assert.equal(await start(), undefined);
  write("preferences.md", "x".repeat(1001));
  assert.equal(await start(), undefined);

  write("knowledge.md", "- Shared task log.\n- Unrelated lesson.\n- Shared task log.");
  write("projects/dotfiles.md", "- Project task log.");
  const result = await search({}, "Local task log.");
  assert.equal(result.details.count, 3);
  assert.match(result.content[0].text, /^Local task log\..*Project task log\..*Shared task log\.$/s);
  assert.equal((await search({ project: null })).details.count, 1);
  assert.equal((await search({ target: "project" })).details.count, 1);
  assert.equal((await search({ project: "dotfiles", target: "memory" })).details.count, 1);
  assert.equal(await search({ project: "../outside" }), undefined);
  assert.equal(await search({ project: "other" }), undefined);
  assert.equal(await search({ target: "failure" }), undefined);
  assert.equal(await search({ category: "correction" }), undefined);
  assert.equal(await search({ limit: 1 }, "Local"), undefined);
  assert.equal(await search({}, "x".repeat(5400)), undefined);
  assert.equal(await search({ project: null }, "Shared task log."), undefined);
});
