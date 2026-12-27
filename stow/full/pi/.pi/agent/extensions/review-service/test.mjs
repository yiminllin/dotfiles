import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { EventEmitter } from "node:events";
import { execFileSync } from "node:child_process";
import { fileURLToPath, pathToFileURL } from "node:url";
import { PassThrough } from "node:stream";
import { mkdtempSync, writeFileSync, rmSync, readFileSync, existsSync, realpathSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, dirname, parse } from "node:path";
import { planGuide } from "./live-guide.mjs";
import { ReviewService, atomicJson, checkEditTarget, createReviewFile, guidePrompt, readJson } from "./service.mjs";

const directory = mkdtempSync(join(process.env.TMPDIR || tmpdir(), "review-service-"));
const children = [];
const published = [];
const threadGuidePrompts = [];
let forks = 0;
let ready = false;
const service = new ReviewService({
  directory, cwd: directory, limit: 2, ready: () => ready,
  forkSession: (path) => { forks++; const file = join(path, "session.jsonl"); writeFileSync(file, "{}"); return file; },
  publish: (message) => published.push(message),
  sendGuide: (prompt) => threadGuidePrompts.push(prompt),
  spawnWorker: (command, args, options) => {
    assert.equal(command, "pi");
    assert(args.includes("--review-worker"));
    const writeTools = options.env.PI_REVIEW_GUIDE_THREAD === "1" ? ["request_guide_update"] : ["edit", "review_create_file"];
    assert.deepEqual(args[args.indexOf("--tools") + 1].split(","), ["read", "grep", "find", "ls", "review_source", "ask_user_question", ...writeTools]);
    assert.equal(options.env.TMUX_PANE, undefined);
    assert.equal(options.env.TMUX, undefined);
    assert.equal(options.env.PI_PROGRAM_STATUS, undefined);
    assert.equal(options.env.PI_REVIEW_WORKER, "1");
    const child = new EventEmitter();
    child.stdin = new PassThrough(); child.stdout = new PassThrough(); child.stderr = new PassThrough();
    child.commands = [];
    child.session = args[args.indexOf("--session") + 1];
    child.guideThread = options.env.PI_REVIEW_GUIDE_THREAD === "1";
    child.stdin.on("data", (value) => child.commands.push(JSON.parse(String(value))));
    child.kill = () => {};
    child.event = (event) => child.stdout.write(JSON.stringify(event) + "\n");
    child.done = (body) => {
      child.event({ type: "message_end", message: { role: "assistant", content: [{ type: "text", text: body }], stopReason: "stop" } });
      child.event({ type: "agent_settled" });
      child.emit("close", 0);
    };
    children.push(child);
    return child;
  },
});
const request = (comment, id, batch_id) => {
  const value = { comment_id: comment, request_id: id, prompt: `Question ${id}`, batch_id };
  atomicJson(join(directory, "agent-requests", `${id}.json`), value);
  return value;
};
const artifact = (value) => readJson(service.artifact(value));
try {
  const a = request("a", "request-1");
  Object.assign(a, { base_oid: "a".repeat(40), head_oid: "b".repeat(40) });
  atomicJson(join(directory, "agent-requests", `${a.request_id}.json`), a);
  atomicJson(join(directory, "guide.json"), { context: { base_oid: a.base_oid, head_oid: a.head_oid }, summary: "Pinned guide summary" });
  atomicJson(join(directory, "diffview-review.json"), { comments: [
    { local_id: "other", body: `Unrelated thread ${"x".repeat(60000)}` },
    { local_id: "a", body: "Original comment A", replies: [{ body: "Previous reply A" }] },
  ] });
  const b = request("b", "request-2");
  const c = request("c", "request-3");
  service.tick();
  assert.equal(children.length, 0, "questions wait for a complete parent context instead of forking an unfinished tool call");
  assert(published.some((message) => message.includes("Question request-3")), "the main agent knows queued questions before workers start");
  ready = true;
  service.tick();
  assert.equal(children.length, 2, "independent threads run concurrently with bounded concurrency");
  assert.equal(forks, 2);
  assert.match(children[0].commands[0].message, /Pinned guide summary[\s\S]*Original comment A[\s\S]*Previous reply A/);
  assert.doesNotMatch(children[0].commands[0].message, /Unrelated thread/);
  assert.doesNotMatch(children[1].commands[0].message, /Original comment A|Pinned guide summary/);
  assert.equal(artifact(a).status, "pending", "dispatch is not evidence of investigation");
  children[0].event({ type: "agent_start" });
  children[0].event({ type: "message_update", assistantMessageEvent: { type: "text_delta", delta: "A\u2028B" } });
  assert.equal(artifact(a).body, "A\u2028B", "JSON framing preserves Unicode separators");
  children[0].event({ type: "tool_execution_start", toolName: "read", args: { path: "src/main.rs" } });
  assert.match(artifact(a).activity, /src\/main.rs/);
  children[0].event({ type: "extension_ui_request", id: "input-1", method: "confirm", title: "Continue?" });
  assert.equal(artifact(a).status, "blocked");
  children[1].event({ type: "agent_start" });
  assert.equal(artifact(b).status, "running", "a blocked thread does not block another");
  atomicJson(join(directory, "agent-controls", `${a.request_id}.json`), { id: "wrong", confirmed: true });
  service.tick();
  assert.equal(children[0].commands.length, 1, "unrelated UI replies are ignored");
  atomicJson(join(directory, "agent-controls", `${a.request_id}.json`), { id: "input-1", confirmed: false });
  service.tick();
  assert.deepEqual(children[0].commands[1], { id: "input-1", confirmed: false, type: "extension_ui_response" });
  children[0].event({ type: "extension_ui_request", id: "input-2", method: "input", title: "First?" });
  children[0].event({ type: "extension_ui_request", id: "input-3", method: "input", title: "Second?" });
  atomicJson(join(directory, "agent-controls", `${a.request_id}.json`), { id: "input-2", value: "one" });
  service.tick();
  assert.equal(artifact(a).status, "blocked", "answering one dialog must not clear another");
  assert.equal(artifact(a).input.id, "input-3");
  atomicJson(join(directory, "agent-controls", `${a.request_id}.json`), { id: "input-3", cancelled: true });
  service.tick();
  children[0].event({ type: "agent_end" });
  assert.equal(artifact(a).status, "running", "agent_end is not final completion");
  const finished = service.active.get("a");
  children[0].event({ type: "tool_execution_start", toolName: "edit", toolCallId: "fix", args: { path: "a.rs" } });
  children[0].event({ type: "tool_execution_end", toolName: "edit", toolCallId: "fix", isError: false,
    result: { details: { firstChangedLine: 7, diff: "-7 old\n+7 new\n+8 extra" } } });
  children[0].done("Answer A");
  atomicJson(join(directory, "agent-controls", `${a.request_id}.json`), { action: "cancel" });
  service.control(finished);
  assert.deepEqual(artifact(a).changes, [{ path: "a.rs", added: 2, removed: 1, line: 7 }]);
  assert.equal(artifact(a).body, "Answer A");
  assert.equal(artifact(a).status, "completed");
  service.tick();
  assert(readJson(join(directory, "review-service.json")).refresh.thread);
  assert.equal(children.length, 3, "the next queued thread starts when capacity is available");
  const follow = request("a", "request-4");
  children[1].done("Answer B");
  service.tick();
  assert.equal(children.length, 4);
  assert.equal(forks, 3, "follow-up resumes the existing thread session");
  children[3].done("Follow-up A");
  assert.equal(artifact(follow).status, "completed");
  atomicJson(join(directory, "agent-controls", `${c.request_id}.json`), { action: "cancel" });
  service.tick();
  assert.equal(artifact(c).status, "cancelled");
  children[2].emit("close", 0);
  const failed = request("d", "request-5");
  service.tick();
  children.at(-1).event({ type: "message_end", message: { role: "assistant", stopReason: "error", errorMessage: "provider unavailable" } });
  assert.equal(artifact(failed).status, "failed");
  assert.match(artifact(failed).error, /provider unavailable/);
  children.at(-1).emit("close", 1);
  const exited = request("e", "request-6");
  service.tick();
  children.at(-1).stderr.write("startup failed");
  children.at(-1).emit("close", 1);
  assert.equal(artifact(exited).status, "failed");
  assert(published.some((message) => message.includes("Question request-1")));
  assert(published.some((message) => message.includes("Answer A")));
  assert(!published.some((message) => message.includes("A\u2028B")), "only completed answers enter the main context");
  const cancelled = request("f", "request-7");
  atomicJson(join(directory, "agent-controls", `${cancelled.request_id}.json`), { action: "cancel" });
  const count = children.length;
  service.tick();
  assert.equal(children.length, count, "cancelling queued work must not launch a model");
  assert.equal(artifact(cancelled).status, "cancelled");
  assert.equal(JSON.parse(readFileSync(join(directory, "review-service.json"))).cwd, directory);
  const batchA = request("batch-note-a", "request-8a", "batch-1");
  const batchB = request("batch-note-b", "request-8b", "batch-1");
  service.tick();
  assert.equal(children.length, count + 1, "one batch runs one note at a time");
  const batchWorker = children.at(-1);
  batchWorker.done("First batch answer");
  service.tick();
  assert.equal(children.length, count + 2);
  assert.equal(children.at(-1).session, batchWorker.session, "the batch shares one Pi session");
  children.at(-1).done("Second batch answer");
  assert.equal(artifact(batchA).body, "First batch answer");
  assert.equal(artifact(batchB).body, "Second batch answer");
  const guideDiscussion = { ...request("guide-discussion", "guide-discussion-1"), guide_thread: true };
  atomicJson(join(directory, "agent-requests", "guide-discussion-1.json"), guideDiscussion);
  atomicJson(join(directory, "diffview-review.json"), {
    comments: [{ local_id: "guide-discussion", body: "Wrong conversation" }],
    guide_notes: [{ local_id: "guide-discussion", body: "Question about the Guide item" }],
  });
  service.tick();
  const guideWorker = children.at(-1);
  assert(guideWorker.guideThread);
  assert.match(guideWorker.commands[0].message, /Question about the Guide item/);
  assert.doesNotMatch(guideWorker.commands[0].message, /Wrong conversation/);
  guideWorker.done("Guide answer");
  assert.equal(artifact(guideDiscussion).body, "Guide answer");
  service.tick();
  assert.equal(threadGuidePrompts.length, 0, "discussion alone cannot queue a Guide update");

  function guideUpdate(id, quoted, head = a.head_oid) {
    const instruction = "Can you add the before/after diagram from this thread to the Guide?";
    const update = {
      ...guideDiscussion, request_id: id, base_oid: a.base_oid, head_oid: head, guide_instruction: instruction,
    };
    atomicJson(join(directory, "diffview-review.json"), { guide_notes: [{
      local_id: update.comment_id, agent_request_id: id, guide_base_oid: a.base_oid, guide_head_oid: a.head_oid,
      guide_row: "section:behavior", guide_section: "behavior", body: "Question about the Guide item",
      replies: [{ request_id: guideDiscussion.request_id, body: "Guide answer" }, { body: instruction }],
    }] });
    atomicJson(join(directory, "agent-requests", `${id}.json`), update);
    service.tick();
    const child = children.at(-1);
    child.event({ type: "tool_execution_end", toolName: "request_guide_update", result: { details: { instruction: quoted ?? instruction } } });
    assert(!existsSync(join(directory, "guide-requests", `guide-thread-${id}.json`)), "wait for the worker to finish");
    child.done("The change should explain why the condition is sufficient.");
    service.tick();
    return update;
  }
  assert.match(artifact(guideUpdate("guide-discussion-2", "Invented authorization")).body, /not queued/);
  assert.match(artifact(guideUpdate("guide-discussion-3", undefined, "c".repeat(40))).body, /not queued/);
  assert.equal(threadGuidePrompts.length, 0, "wrong text or pins must not start the main session");
  const update = guideUpdate("guide-discussion-4");
  assert.match(artifact(update).body, /Guide update queued. No other action is needed/);
  assert.equal(threadGuidePrompts.length, 1);
  assert.match(threadGuidePrompts[0], /section:behavior/);
  assert.match(threadGuidePrompts[0], /Guide answer/);
  assert(threadGuidePrompts[0].includes(`User feedback:\n${update.guide_instruction}`));
  service.tick();
  assert.equal(threadGuidePrompts.length, 1, "do not replay the handoff");
  const closing = [request("g", "request-8"), request("h", "request-9"), request("i", "request-10")];
  service.tick();
  service.close();
  for (const value of closing) assert.equal(artifact(value).status, "failed", "shutdown stops active and queued work; reopening must not silently replay it");
  console.log("review-service: parallelism, resume, streaming, UI routing, cancellation and failures passed");
} finally {
  service.close();
  for (const child of children) child.emit("close", 0);
  rmSync(directory, { recursive: true, force: true });
}

const guideDirectory = mkdtempSync(join(process.env.TMPDIR || tmpdir(), "review-guide-"));
const guidePrompts = [];
const guideService = new ReviewService({
  directory: guideDirectory, cwd: guideDirectory,
  forkSession: () => { throw new Error("Guide updates must not fork a worker"); },
  publish: () => {}, sendGuide: (prompt) => guidePrompts.push(prompt),
});
const base = "a".repeat(40), head = "b".repeat(40);
const guideRequest = (id, action = "generate", body) => {
  atomicJson(join(guideDirectory, "guide-requests", `${id}.json`), { request_id: id, root: guideDirectory, base_oid: base, head_oid: head, action, body });
};
const guideResult = (id) => readJson(join(guideDirectory, "guide-replies", `${id}.json`));
const applyPrompt = guidePrompt(guideDirectory, {
  request_id: "fixture-apply", root: guideDirectory, base_oid: base, head_oid: head, action: "refine",
  guide_item: { id: "hunk:h-test", conversation: [{ author: "pi", body: "Explain the checked condition." }] },
});
for (const text of ["Revise only the selected item", "hunk:h-test", "Explain the checked condition.", base, head]) {
  assert(applyPrompt.includes(text), text);
}
const overviewPrompt = guidePrompt(guideDirectory, {
  request_id: "fixture-overview", root: guideDirectory, base_oid: base, head_oid: head, action: "refine",
  guide_item: { id: "overview" }, body: "Update the whole guide.",
});
assert.match(overviewPrompt, /Update any part of the guide/);
assert.doesNotMatch(overviewPrompt, /Revise only the selected item/);
const validGuide = { context: { base_oid: base, head_oid: head }, summary: "Explain the changed gate", diagram: ["before -> after"], core_code: [{ code: ["if ready && fresh { dispatch(); }"] }] };
try {
  guideRequest("guide-01");
  guideRequest("guide-02", "refine", "Show the failure branch\nand preserve source names.");
  guideService.tick();
  assert.equal(guidePrompts.length, 1, "guide updates are serialized in the main session");
  assert.equal(guideResult("guide-01").status, "queued");
  assert(guidePrompts[0].startsWith("/skill:pr-human-review-guide"));
  for (const text of [base, head, "Overview → Section → Hunk", "active section highlighted", "hunk_notes", "LEFT/RIGHT line numbers", "agent-replies", "Do not edit review state", "guide.json.tmp", "review-hunks.json", "exactly once"]) assert(guidePrompts[0].includes(text), text);
  guideService.startGuide("An unrelated main-session prompt");
  guideService.completeGuide();
  assert.equal(guideResult("guide-01").status, "queued", "an unrelated main turn cannot complete the guide request");
  guideService.startGuide(guidePrompts[0]);
  assert.equal(guideResult("guide-01").status, "running");
  atomicJson(join(guideDirectory, "guide.json"), validGuide);
  guideService.completeGuide();
  assert.equal(guideResult("guide-01").status, "completed");
  guideService.tick();
  assert.equal(guidePrompts.length, 2);
  assert(guidePrompts[1].includes("Show the failure branch\nand preserve source names."), "refinement preserves multiline user feedback");
  guideService.startGuide(guidePrompts[1]);
  atomicJson(join(guideDirectory, "guide.json"), { ...validGuide, context: { base_oid: base, head_oid: "c".repeat(40) } });
  guideService.completeGuide();
  assert.equal(guideResult("guide-02").status, "failed", "a different boundary is never reported as an updated guide");
  guideRequest("guide-03"); guideService.tick(); guideService.startGuide(guidePrompts.at(-1));
  atomicJson(join(guideDirectory, "guide.json"), { ...validGuide, core_code: [] });
  guideService.completeGuide();
  assert.match(guideResult("guide-03").error, /core code/, "a diagram-only artifact cannot satisfy a code-centered guide request");
  guideRequest("guide-04"); guideService.tick(); guideService.startGuide(guidePrompts.at(-1));
  atomicJson(join(guideDirectory, "guide.json"), validGuide);
  guideService.guideMessage({ role: "assistant", stopReason: "error", errorMessage: "provider unavailable" });
  guideService.completeGuide();
  assert.match(guideResult("guide-04").error, /provider unavailable/, "an old valid guide cannot hide a failed model run");
  guideRequest("guide-05"); guideService.tick(); guideService.startGuide(guidePrompts.at(-1));
  guideService.completeGuide(true);
  assert.equal(guideResult("guide-05").status, "cancelled");
  assert.match(guideResult("guide-05").error, /cancelled/);
  guideRequest("guide-06"); guideRequest("guide-07", "refine", "Keep the route top-down.");
  guideService.tick(); guideService.close();
  assert.equal(guideResult("guide-06").status, "failed");
  assert.equal(guideResult("guide-07").status, "failed", "closing the main session retires queued guide requests too");
  console.log("review-service: main-session guide generation, refinement, revisions, errors and shutdown passed");
} finally {
  guideService.close();
  rmSync(guideDirectory, { recursive: true, force: true });
}

let sdk = dirname(realpathSync(execFileSync("which", ["pi"], { encoding: "utf8" }).trim()));
while (!existsSync(join(sdk, "dist/core/extensions/loader.js"))) {
  assert.notEqual(sdk, parse(sdk).root, "Cannot locate installed Pi SDK");
  sdk = dirname(sdk);
}
const { loadExtensions } = await import(pathToFileURL(join(sdk, "dist/core/extensions/loader.js")));
const loaded = await loadExtensions([fileURLToPath(new URL("index.ts", import.meta.url))], process.cwd());
assert.deepEqual(loaded.errors, [], "the actual installed Pi loader accepts the extension");
const extension = loaded.extensions[0];
loaded.runtime.flagValues.set("review-worker", true);
let activeTools;
loaded.runtime.setActiveTools = (names) => { activeTools = names; };
const title = process.title;
for (const handler of extension.handlers.get("session_start")) await handler({}, { mode: "rpc" });
assert.equal(process.title, "pi-review-worker", "workers retain a distinct process identity even when Pi replaces argv");
process.title = title;
assert.deepEqual(activeTools, ["read", "grep", "find", "ls", "review_source", "ask_user_question", "edit", "review_create_file"]);
const source = extension.tools.get("review_source").definition;
const previousHead = process.env.PI_REVIEW_HEAD;
try {
  const head = execFileSync("git", ["rev-parse", "HEAD"], { encoding: "utf8" }).trim();
  process.env.PI_REVIEW_HEAD = head;
  const pinned = execFileSync("git", ["show", `${head}:setup.toml`], { encoding: "utf8" }).split("\n")[39];
  const result = await source.execute("source", { path: "setup.toml", offset: 40, limit: 1 }, undefined, undefined, { cwd: process.cwd() });
  assert(result.content[0].text.includes(`40: ${pinned}`), "source inspection reads Git objects, not the potentially different checkout");
  await assert.rejects(source.execute("source", { path: "../outside" }, undefined, undefined, { cwd: process.cwd() }), /repository-relative/);
} finally {
  if (previousHead === undefined) delete process.env.PI_REVIEW_HEAD;
  else process.env.PI_REVIEW_HEAD = previousHead;
}
for (const handler of extension.handlers.get("tool_call")) {
  assert.equal((await handler({ toolName: "bash" }, {})).block, true);
  assert.equal((await handler({ toolName: "write" }, {})).block, true);
  assert.equal((await handler({ toolName: "codemode" }, {})).block, true);
  assert.equal((await handler({ toolName: "request_guide_update" }, {})).block, true);
  assert.equal(await handler({ toolName: "read" }, {}), undefined);
  assert.equal(await handler({ toolName: "ask_user_question" }, {}), undefined);
}
const previousGuideThread = process.env.PI_REVIEW_GUIDE_THREAD;
try {
  process.env.PI_REVIEW_GUIDE_THREAD = "1";
  const guideLoaded = await loadExtensions([fileURLToPath(new URL("index.ts", import.meta.url))], process.cwd());
  assert.deepEqual(guideLoaded.errors, []);
  const guideExtension = guideLoaded.extensions[0];
  guideLoaded.runtime.flagValues.set("review-worker", true);
  guideLoaded.runtime.setActiveTools = (names) => { activeTools = names; };
  for (const handler of guideExtension.handlers.get("session_start")) await handler({}, { mode: "rpc" });
  assert(activeTools.includes("request_guide_update") && !activeTools.includes("edit"));
  const tool = guideExtension.tools.get("request_guide_update").definition;
  const result = await tool.execute("fixture", { instruction: "Update the guide." });
  assert.deepEqual(result.details, { instruction: "Update the guide." });
  for (const handler of guideExtension.handlers.get("tool_call")) {
    assert.equal((await handler({ toolName: "edit" }, {})).block, true);
    assert.equal((await handler({ toolName: "review_create_file" }, {})).block, true);
    assert.equal(await handler({ toolName: "review_source" }, {}), undefined);
  }
} finally {
  if (previousGuideThread === undefined) delete process.env.PI_REVIEW_GUIDE_THREAD;
  else process.env.PI_REVIEW_GUIDE_THREAD = previousGuideThread;
}
for (const handler of extension.handlers.get("before_agent_start")) {
  assert.match((await handler({ systemPrompt: "Original" }, {})).systemPrompt, /Answer questions without editing/);
}
// SETUP: Exercise the child protocol without a provider or a development Pi turn.
const liveRoot = mkdtempSync(join(tmpdir(), "review-live-"));
const oldPath = process.env.PATH;
const live = new ReviewService({ directory: liveRoot, cwd: liveRoot, sendGuide: () => assert.fail("interactive turn") });
try {
  const git = (...args) => execFileSync("git", ["-c", "user.name=Test", "-c", "user.email=test@example.org",
    "-c", "commit.gpgsign=false", "-c", "core.hooksPath=/dev/null", ...args], { cwd: liveRoot, encoding: "utf8" }).trim();
  git("init", "-q");
  git("commit", "--allow-empty", "-qm", "base");
  const base_oid = git("rev-parse", "HEAD");
  writeFileSync(join(liveRoot, "demo"), "test");
  writeFileSync(join(liveRoot, "oversized"), "x".repeat(130000));
  writeFileSync(join(liveRoot, "settings"), "password = synthetic-test-value");
  git("add", "demo", "oversized", "settings");
  writeFileSync(join(liveRoot, "pi"), `#!/usr/bin/env node
    if (!process.argv.includes("--no-tools")) process.exit(1);
    const fs = require("node:fs");
    if (fs.existsSync("called")) process.exit(2);
    fs.writeFileSync("called", "yes");
    process.stdin.resume();
    const guide = { summary:"Test", diagram:"a -> b", core_code:"test",
      sections:[{ id:"demo", title:"Demo", summary:"Change", hunks:[{number:1, motivation:"Example"}] }] };
    console.log(JSON.stringify({ type:"message_end", message:{ role:"assistant", stopReason:"stop",
      content:[{type:"text",text:JSON.stringify(guide)}] } }));
  `, { mode: 0o755 });
  process.env.PATH = liveRoot + ":" + oldPath;
  // TEST: The second commit changes only the head. The stub rejects a second call.
  for (const id of ["first", "repinned"]) {
    git("commit", "--allow-empty", "-qm", id);
    const context = { base_oid, head_oid: git("rev-parse", "HEAD") };
    atomicJson(join(liveRoot, "review-hunks.json"), { context, hunks: [{id, path:"demo", fingerprint:"fixture"}] });
    atomicJson(join(liveRoot, "guide-requests", id + ".json"), {
      ...context, request_id:id, action:"generate", development:true, root:liveRoot,
    });
    live.tick();
    for (let i = 0; live.guideActive && i < 200; i++) await new Promise(resolve => setTimeout(resolve, 20));
    // VERIFY: Guide anchors follow the new head without charging twice.
    const result = readJson(join(liveRoot, "guide-status.json"));
    assert.equal(result.status, "completed", result.error);
    assert.equal(Boolean(result.reused), id === "repinned");
    const section = readJson(join(liveRoot, "guide.json")).chunks[0];
    assert.deepEqual(section.hunks, [id]);
    assert.equal(section.hunk_notes[id].motivation, "Example");
    assert.equal(readJson(join(liveRoot, "guide-usage.json")).requests, 1);
  }
  // TEST: Retain a section while adding sensitive paths and more than one request's budget.
  const previous = readJson(join(liveRoot, "guide.json"));
  const hunks = [{path:"config/.env.local", id:"private"}, {path:"settings", id:"sensitive"},
    {path:"oversized", id:"large"}, {path:"demo", id:"old", fingerprint:"fixture"},
    ...Array.from({length:42}, (_, i) => ({id:"change-" + i, path:"demo", fingerprint:String(i)}))];
  const plan = await planGuide({ root:liveRoot, recent: { "change-41": true }, ...previous.context }, {context:previous.context, hunks}, previous);
  // VERIFY: Every hunk remains navigable, but private paths do not reach the model.
  assert.deepEqual(plan.kept[0].hunks, ["old"]);
  assert(!plan.input.includes(".env.local"));
  assert(!plan.input.includes("synthetic-test-value"));
  assert.deepEqual(plan.kept[1].hunks.slice(-3), ["private", "sensitive", "large"]);
  assert.equal(plan.selected.length, 40);
  assert.equal(plan.selected[0].id, "change-41");
  assert.equal(plan.kept.flatMap(section => section.hunks).length + plan.selected.length, hunks.length);
} finally {
  process.env.PATH = oldPath;
  live.close();
  rmSync(liveRoot, { recursive:true, force:true });
}

const editRoot = mkdtempSync(join(process.env.TMPDIR || tmpdir(), "review-edit-"));
const gitEdit = (...args) => execFileSync("git", args, { cwd: editRoot, encoding: "utf8" }).trim();
try {
  gitEdit("init", "-q");
  writeFileSync(join(editRoot, "README.md"), "Before\n");
  gitEdit("add", "README.md");
  gitEdit("-c", "user.name=Fixture", "-c", "user.email=fixture@example.invalid", "-c", "commit.gpgsign=false",
    "-c", "core.hooksPath=/dev/null", "commit", "-qm", "Fixture");
  const head = gitEdit("rev-parse", "HEAD");
  assert.throws(() => checkEditTarget(editRoot, "f".repeat(40), "README.md"), /does not match/);
  assert.throws(() => checkEditTarget(editRoot, head, "../README.md"), /repository-relative/);
  assert.throws(() => checkEditTarget(editRoot, head, "guide.json"), /review artifacts/);
  writeFileSync(join(editRoot, "README.md"), "Before\nLocal work\n");
  writeFileSync(join(editRoot, "other.md"), "Untracked\n");
  gitEdit("add", "README.md", "other.md");
  const snapshot = gitEdit("-c", "user.name=Test", "-c", "user.email=test@example.org",
    "commit-tree", gitEdit("write-tree"), "-p", head, "-m", "Diffview working copy");
  gitEdit("restore", "--staged", "README.md", "other.md");
  gitEdit("update-ref", "refs/td-review/" + createHash("sha256").update(realpathSync(editRoot)).digest("hex"), snapshot);
  assert.throws(() => checkEditTarget(editRoot, snapshot, "README.md"), /does not match/);
  process.env.PI_REVIEW_DEVELOPMENT = "1";
  checkEditTarget(editRoot, snapshot, "README.md");
  checkEditTarget(editRoot, snapshot, "other.md");
  writeFileSync(join(editRoot, "README.md"), "Concurrent edit\n");
  assert.throws(() => checkEditTarget(editRoot, snapshot, "README.md"), /differs/);
  delete process.env.PI_REVIEW_DEVELOPMENT;
  writeFileSync(join(editRoot, "README.md"), "Before\nLocal work\n");
  process.env.PI_REVIEW_HEAD = head;
  createReviewFile(editRoot, head, "new.md", "New file\n");
  assert.equal(readFileSync(join(editRoot, "new.md"), "utf8"), "New file\n");
  assert.throws(() => createReviewFile(editRoot, head, "other.md", "Overwrite"), /EEXIST/);
  assert.throws(() => createReviewFile(editRoot, head, "README.md", "Overwrite"), /tracked path/);
  assert.throws(() => createReviewFile(editRoot, head, "../new.md", "Escape"), /repository-relative/);
  for (const handler of extension.handlers.get("tool_call")) {
    const ctx = { cwd: editRoot };
    assert((await handler({ toolName: "edit", input: { path: "other.md" } }, ctx)).block);
    assert((await handler({ toolName: "bash" }, ctx)).block);
    const input = { path: "README.md", edits: [{ oldText: "Before", newText: "After" }] };
    assert.equal(await handler({ toolName: "edit", input }, ctx), undefined);
    const { createEditTool } = await import(pathToFileURL(join(sdk, "dist/index.js")));
    await createEditTool(editRoot).execute("fixture", input);
    assert.equal(readFileSync(join(editRoot, "README.md"), "utf8"), "After\nLocal work\n");
    assert.equal(gitEdit("show", "HEAD:README.md"), "Before");
    assert.equal(await handler({ toolName: "edit", input }, ctx), undefined, "follow-ups can edit the file again");
  }
} finally {
  if (previousHead === undefined) delete process.env.PI_REVIEW_HEAD;
  else process.env.PI_REVIEW_HEAD = previousHead;
  process.title = title;
  rmSync(editRoot, { recursive: true, force: true });
}
loaded.runtime.flagValues.set("review-worker", false);
for (const handler of extension.handlers.get("tool_call")) assert.equal(await handler({ toolName: "write" }, {}), undefined);
const mainDirectory = mkdtempSync(join(process.env.TMPDIR || tmpdir(), "review-main-"));
const mainCalls = [];
loaded.runtime.sendUserMessage = (content, options) => mainCalls.push({ content, options });
const mainSession = join(mainDirectory, "main.jsonl");
const mainContext = {
  mode: "tui", cwd: mainDirectory, isIdle: () => false,
  sessionManager: { getSessionFile: () => mainSession }, ui: { setStatus() {}, notify() {} },
};
try {
  const requests = join(mainDirectory, "guide-requests");
  // Start the service before publishing, just as Neovim connects to the review.
  await extension.commands.get("review-service").handler(mainDirectory, mainContext);
  assert.equal(readJson(join(mainDirectory, "review-service.json")).session, mainSession);
  atomicJson(join(requests, "guide-main.json"), { request_id: "guide-main", root: mainDirectory, action: "generate", base_oid: base, head_oid: head });
  await new Promise((resolve) => setTimeout(resolve, 600));
  assert.equal(mainCalls.length, 1);
  assert.deepEqual(mainCalls[0].options, { deliverAs: "followUp", expandPromptTemplates: true }, "guide generation queues a main-session turn without steering its current work");
  for (const handler of extension.handlers.get("before_agent_start")) await handler({ prompt: "Current unrelated main run", systemPrompt: "Main" }, mainContext);
  assert.equal(readJson(join(mainDirectory, "guide-status.json")).status, "queued");
  // Queued follow-ups enter through message_start without a second before_agent_start.
  for (const handler of extension.handlers.get("message_start")) await handler({ message: { role: "user", content: [{ type: "text", text: mainCalls[0].content }] } }, mainContext);
  assert.equal(readJson(join(mainDirectory, "guide-status.json")).status, "running");
  atomicJson(join(mainDirectory, "guide.json"), validGuide);
  for (const handler of extension.handlers.get("agent_settled")) await handler({ aborted: false }, mainContext);
  assert.equal(readJson(join(mainDirectory, "guide-status.json")).status, "completed");
  await new Promise((resolve) => setTimeout(resolve, 600));
  assert.equal(readJson(join(mainDirectory, "review-service.json")).refresh.edited, false);
  for (const handler of extension.handlers.get("tool_result")) await handler({ toolName: "edit", isError: false }, mainContext);
  for (const handler of extension.handlers.get("agent_settled")) await handler({ aborted: false }, mainContext);
  await new Promise((resolve) => setTimeout(resolve, 600));
  assert.equal(readJson(join(mainDirectory, "review-service.json")).refresh.edited, true);
} finally {
  for (const handler of extension.handlers.get("session_shutdown")) await handler({}, mainContext);
  rmSync(mainDirectory, { recursive: true, force: true });
}
console.log("review-service: real extension loading, main guide dispatch and fail-closed worker tools passed");
