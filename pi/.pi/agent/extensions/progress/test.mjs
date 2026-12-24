import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { existsSync, realpathSync } from "node:fs";
import { createRequire } from "node:module";
import { dirname, join, parse } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import test from "node:test";

// Renderer tests must never publish into the caller's live tmux pane.
delete process.env.TMUX_PANE;

// Use the installed Pi loader and its dependency aliases, not a second SDK copy.
let sdk = dirname(realpathSync(execFileSync("which", ["pi"], { encoding: "utf8" }).trim()));
while (!existsSync(join(sdk, "dist/core/extensions/loader.js"))) {
  assert.notEqual(sdk, parse(sdk).root, "Cannot locate the installed Pi SDK");
  sdk = dirname(sdk);
}
const { loadExtensions } = await import(pathToFileURL(join(sdk, "dist/core/extensions/loader.js")));
const require = createRequire(join(sdk, "package.json"));
const { visibleWidth } = await import(pathToFileURL(require.resolve("@earendil-works/pi-tui")));
const { Check } = await import(pathToFileURL(require.resolve("typebox/value")));
const source = fileURLToPath(new URL("index.ts", import.meta.url));
const theme = { fg: (_color, text) => text, bold: (text) => text };
const plan = {
  action: "set",
  goal: "Make startup reliable",
  milestones: [
    { label: "Identify the failure", status: "done" },
    { label: "Fix readiness handling", status: "current" },
    { label: "Verify startup and cancellation", status: "pending" },
  ],
  now: "Checking early child exit",
};

async function fixture() {
  const loaded = await loadExtensions([source], process.cwd());
  assert.deepEqual(loaded.errors, []);
  const extension = loaded.extensions[0];
  const tool = extension.tools.get("progress").definition;
  const makeContext = (mode = "tui") => {
    const branch = [];
    const ui = {
      widget: undefined,
      setWidget(_key, content) { this.widget = content; },
      notify() {},
    };
    const otherEntries = [];
    return { mode, hasUI: mode === "tui", ui, branch, otherEntries, sessionManager: {
      getBranch: () => branch,
      getEntries: () => [...branch, ...otherEntries],
    } };
  };
  let active;
  loaded.runtime.appendEntry = (customType, data) => {
    active.branch.push({ type: "custom", customType, data: structuredClone(data) });
  };
  const call = async (ctx, params) => {
    assert.equal(Check(tool.parameters, params), true, "Arguments must satisfy the real tool schema");
    active = ctx;
    return tool.execute("test", params, undefined, undefined, ctx);
  };
  const event = async (name, ctx, payload = {}) => {
    active = ctx;
    let result;
    for (const handler of extension.handlers.get(name) || []) result = await handler(payload, ctx);
    return result;
  };
  const toggle = async (ctx) => {
    active = ctx;
    await extension.shortcuts.get("alt+t").handler(ctx);
  };
  const lines = (ctx, width = 80, colors = theme) => ctx.ui.widget?.({}, colors).render(width) || [];
  return { tool, makeContext, call, event, toggle, lines, extension, runtime: loaded.runtime };
}

test("bookmarks send one message only on explicit request", async () => {
  const f = await fixture();
  const ctx = f.makeContext();
  const message = (id, role, text) => ({ id, type: "message", message: {
    role, content: [{ type: "text", text }],
  } });
  const mark = (id, marked = true) => ({ type: "custom", customType: "transcript-reply-mark", data: { id, marked } });
  ctx.branch.push(message("plan", "assistant", "Keep cancellation visible"), mark("plan"),
    message("prompt", "user", "Preserve the startup limit"), mark("prompt"));
  ctx.otherEntries.push(message("other", "assistant", "Different branch"), mark("other"));
  const sent = [];
  f.runtime.sendMessage = (message, options) => sent.push({ message, options });
  const useBookmarks = () => f.extension.commands.get("progress").handler("bookmarks", ctx);
  await useBookmarks();
  assert.equal(sent.length, 0);

  await f.call(ctx, plan);
  assert.equal(f.extension.handlers.has("context"), false);
  await useBookmarks();
  assert.equal(sent.length, 1);
  const { message: injected, options } = sent[0];
  assert.deepEqual(options, { triggerTurn: true, deliverAs: "followUp" });
  assert.equal(injected.display, false);
  assert.match(injected.content, /Preserve the startup limit.*Keep cancellation visible/);
  assert.doesNotMatch(injected.content, /Different branch/);

  ctx.otherEntries.push(mark("prompt", false), mark("plan", false));
  await useBookmarks();
  assert.equal(sent.length, 1);

  await f.call(ctx, { ...plan, milestones: [{ label: "Check bookmarks", status: "pending", tasks: [
    { label: "Mark the plan", status: "done" },
    { label: "Check the update", status: "pending" },
    { label: "Unmark the plan", status: "pending" },
  ] }] });
  assert.match(f.lines(ctx).join("\n"), /○ Check bookmarks[^\n]*\n│   ✓ Mark the plan[^\n]*\n│   ○ Check the update[^\n]*\n│   ○ Unmark the plan/);
});

test("compact hierarchy preserves goals, colors, and nested tasks through replay", async () => {
  const f = await fixture();
  const ctx = f.makeContext();
  const { now, ...snapshot } = plan;
  snapshot.milestones = plan.milestones.map((m, i) => ({
    ...m,
    tasks: [{ label: `Detail ${i}`, status: m.status }],
  }));
  await f.call(ctx, snapshot);
  const output = f.lines(ctx).join("\n");
  assert.match(output, /╭─ Make startup reliable/);
  assert.match(output, /│   ▶ Detail 1/);
  assert.match(output, /│   ○ Detail 2/);
  assert.doesNotMatch(output, /Detail 0|Now|Block None|Progress ·/);
  const colors = [];
  const bold = [];
  f.lines(ctx, 80, {
    fg(color, text) { colors.push([color, text]); return text; },
    bold(text) { bold.push(text); return text; },
  });
  for (const text of ["✓", "▶", "○", "Fix readiness handling"]) assert.ok(bold.includes(text));
  assert.ok(!bold.includes("Identify the failure"), "Only the current label is bold");
  for (const [color, label] of [["success", "Identify"], ["warning", "Fix readiness"], ["muted", "Verify startup"]]) {
    assert.ok(colors.some(([c, text]) => c === color && text.includes(label)));
  }
  const count = ctx.branch.length;
  await f.call(ctx, snapshot);
  assert.equal(ctx.branch.length, count, "Identical snapshots must not add entries");
  await f.event("session_compact", ctx);
  assert.equal(f.lines(ctx).join("\n"), output);
  assert.deepEqual((await f.call(ctx, { action: "get" })).details.plan.milestones, snapshot.milestones);
  await assert.rejects(f.call(ctx, { ...snapshot, milestones: [{
    label: "Goal", status: "current", tasks: [
      { label: "One", status: "current" }, { label: "Two", status: "current" },
    ],
  }] }));
  await f.call(ctx, { ...snapshot, blocker: "Approval" });
  const blocked = [];
  f.lines(ctx, 80, { ...theme, fg(color, text) { blocked.push([color, text]); return text; } });
  assert.ok(blocked.some(([c, text]) => c === "error" && text.includes("Blocked: Approval")));
  for (const width of [1, 3, 12, 30]) {
    for (const line of f.lines(ctx, width)) assert.ok(visibleWidth(line) <= width);
  }
});

test("related refinements fold into a new milestone without losing their status", async () => {
  const f = await fixture();
  const ctx = f.makeContext();
  const outcomes = plan.milestones.map((milestone) => ({ ...milestone, status: "done" }));
  const refinements = [
    { label: "Tighten wording", status: "done" },
    { label: "Add review labels", status: "done" },
    { label: "Check consistency", status: "current" },
  ];
  await f.call(ctx, { ...plan, milestones: [...outcomes, ...refinements] });
  const grouped = [...outcomes, { label: "Polish review output", status: "current", tasks: refinements }];
  await f.call(ctx, { ...plan, milestones: grouped });
  await f.event("session_compact", ctx);
  const restored = await f.call(ctx, { action: "get" });
  assert.deepEqual(JSON.parse(restored.content[0].text).milestones, grouped);
  const output = f.lines(ctx).join("\n");
  assert.match(output, /│ ▶ Polish review output/);
  assert.match(output, /│   ✓ Tighten wording/);
  assert.match(output, /│   ✓ Add review labels/);
  assert.match(output, /│   ▶ Check consistency/);
  assert.doesNotMatch(output, /│ [✓▶] (Tighten wording|Add review labels|Check consistency)/);
});

test("snapshot replacement retires the old goal; clear survives replay", async () => {
  const f = await fixture();
  const ctx = f.makeContext();
  await f.call(ctx, plan);
  assert.match(f.lines(ctx).join("\n"), /▶ Fix readiness handling/);
  await f.call(ctx, { ...plan, goal: "A new goal", milestones: [{ label: "A new outcome", status: "current" }] });
  assert.doesNotMatch(f.lines(ctx).join("\n"), /Fix readiness/);
  await f.call(ctx, { action: "clear" });
  await f.event("session_start", ctx);
  assert.equal(ctx.ui.widget, undefined);
  assert.equal((await f.call(ctx, { action: "get" })).details.plan, null);
});

test("reload, compaction, and branch changes restore the selected snapshot", async () => {
  const f = await fixture();
  const ctx = f.makeContext();
  await f.call(ctx, plan);
  const original = structuredClone(ctx.branch);
  await f.call(ctx, { ...plan, blocker: "Needs a design decision" });
  assert.match(f.lines(ctx).join("\n"), /Blocked: Needs a design decision/);
  for (const name of ["session_start", "session_compact", "session_tree"]) {
    const restored = await fixture();
    const fresh = restored.makeContext();
    fresh.branch.push(...structuredClone(ctx.branch));
    await restored.event(name, fresh);
    assert.match(restored.lines(fresh).join("\n"), /Needs a design decision/);
    const context = await restored.event("before_agent_start", fresh);
    assert.equal(context.message.display, false);
    assert.match(context.message.content, /Needs a design decision/);
  }
  ctx.branch.splice(0, ctx.branch.length, ...original);
  await f.event("session_tree", ctx);
  assert.doesNotMatch(f.lines(ctx).join("\n"), /Needs a design decision/);
});

test("collapse keeps blockers visible; headless sessions do not overwrite the panel", async () => {
  const f = await fixture();
  const ctx = f.makeContext();
  await f.call(ctx, { ...plan, blocker: "Waiting for approval" });
  await f.toggle(ctx);
  assert.equal(f.lines(ctx).length, 3);
  assert.match(f.lines(ctx).join("\n"), /Waiting for approval/);
  const headless = f.makeContext("print");
  await f.call(headless, { ...plan, goal: "Separate session" });
  assert.equal(headless.ui.widget, undefined);
  assert.equal((await f.call(ctx, { action: "get" })).details.plan.goal, plan.goal);
  await f.toggle(ctx);
  assert.match(f.lines(ctx).join("\n"), /Verify startup and cancellation/);
});

test("rendering fits narrow terminals, Unicode, and long content", async () => {
  const f = await fixture();
  const ctx = f.makeContext();
  await f.call(ctx, {
    ...plan,
    milestones: plan.milestones.map((milestone) => ({ ...milestone, label: `📦 ${milestone.label}` })),
    now: "检查启动状态 👩‍💻 ".repeat(8),
    blocker: "A long blocker ".repeat(8),
  });
  assert.match(f.lines(ctx).join("\n"), /▶ Fix readiness handling/);
  assert.doesNotMatch(f.lines(ctx).join("\n"), /📦/);
  assert.doesNotMatch(f.lines(ctx).join("\n"), /检查启动状态/);
  for (const width of [1, 2, 3, 12, 30, 80, 160]) {
    for (const line of f.lines(ctx, width)) assert.ok(visibleWidth(line) <= width, `${width}: ${line}`);
  }
  for (const state of [false, true]) {
    if (state) await f.toggle(ctx);
    for (const line of f.lines(ctx, 40)) assert.ok(visibleWidth(line) <= 40);
  }
});

test("invalid updates preserve the last snapshot; completion and commands work", async () => {
  const f = await fixture();
  const ctx = f.makeContext();
  await f.call(ctx, plan);
  await assert.rejects(f.call(ctx, { ...plan, milestones: plan.milestones.map((m) => ({ ...m, status: "current" })) }));
  await assert.rejects(f.call(ctx, { ...plan, goal: "\n\t" }));
  assert.equal((await f.call(ctx, { action: "get" })).details.plan.goal, plan.goal);
  const milestones = Array.from({ length: 10 }, (_, i) => ({
    label: `Step ${i + 1}`, status: i < 4 ? "done" : i === 4 ? "current" : "pending",
  }));
  await f.call(ctx, { ...plan, milestones });
  const output = f.lines(ctx).join("\n");
  assert.equal(f.lines(ctx).length, 12, "All ten steps remain visible");
  for (const step of milestones) assert.ok(output.includes(step.label));
  assert.match(output, /▶ Step 5/);
  await f.call(ctx, { ...plan, milestones: plan.milestones.map((m) => ({ ...m, status: "done" })), now: "Targeted checks passed" });
  assert.match(f.lines(ctx).join("\n"), /✓ Verify startup and cancellation/);
  await f.toggle(ctx);
  assert.match(f.lines(ctx).join("\n"), /✓ Done/);
  await f.extension.commands.get("progress").handler("clear", ctx);
  assert.equal(ctx.ui.widget, undefined);
});
