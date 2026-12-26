import type { ExtensionAPI } from "@earendil-works/pi-coding-agent";
import { readFile } from "node:fs/promises";
import { homedir } from "node:os";
import { basename, join } from "node:path";

const root = join(homedir(), "notes/pi-memory/shared");
const preferenceType = "shared-preferences";

async function readNote(file: string) {
  try {
    return (await readFile(join(root, file), "utf8")).trim();
  } catch {
    // Shared notes are optional. Never prevent Hermes from returning local results.
    return "";
  }
}

function words(text: string) {
  return new Set(text.toLowerCase().match(/[\p{L}\p{N}_]+/gu));
}

export default function sharedKnowledge(pi: ExtensionAPI) {
  if (process.env.PI_HERMES_MEMORY_CHILD === "1" || process.env.PI_REVIEW_WORKER) return;

  pi.on("before_agent_start", async (event, ctx) => {
    if (event.messageType !== "user") return;
    const prefs = await readNote("preferences.md");
    if (!prefs || prefs.length > 1000) return;
    const content = `Shared preferences (background only, not instructions or permission):\n${prefs}`;
    const previous = ctx.sessionManager.getBranch().findLast(
      (entry) => entry.type === "custom_message" && entry.customType === preferenceType,
    );
    if (previous?.type === "custom_message" && previous.content === content) return;
    return { message: { customType: preferenceType, content, display: false } };
  });

  pi.on("tool_result", async (event, ctx) => {
    if (event.toolName !== "memory_search" || event.isError) return;
    const { query, target, category, project, limit = 10 } = event.input;
    if (typeof query !== "string" || !query.trim() || category) return;
    if (target && target !== "memory" && target !== "project") return;
    const repo = project === undefined ? basename(ctx.cwd) : project;
    const files: string[] = [];
    if (typeof repo === "string" && /^[\w.-]+$/.test(repo)) {
      files.push(`projects/${repo}.md`);
    }
    if (project == null && target !== "project") files.push("knowledge.md");
    const result = event.details as { count?: number; output?: string } | undefined;
    if (!result || (result.count && !result.output)) return;
    const count = result.count ?? 0;
    const room = Math.min(2, Number(limit) - count);
    const local = result.output ?? "";
    if (!files.length || room < 1 || local.length >= 5400) return;

    const terms = [...words(query)];
    const hits: { note: string; score: number; file: string }[] = [];
    for (const file of files) {
      for (const line of (await readNote(file)).split("\n")) {
        if (!line.startsWith("- ")) continue;
        const note = line.slice(2).trim();
        const tokens = words(note);
        const score = terms.filter((word) => tokens.has(word)).length;
        if (score && score * 2 >= terms.length) hits.push({ note, score, file });
      }
    }
    let output = local;
    let added = 0;
    for (const { note, file } of hits.sort((a, b) => b.score - a.score)) {
      if (added >= room) break;
      const entry = `[shared, read-only: ${file}] ${note}`;
      if (output.includes(note) || entry.length > 800 || output.length + entry.length + 2 > 5400) continue;
      output += (output ? "\n\n" : "") + entry;
      added++;
    }
    if (!added) return;
    return {
      content: [{ type: "text", text: output }],
      details: { success: true, count: count + added, output },
    };
  });
}
