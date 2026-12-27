#!/usr/bin/env node
import { ReviewService } from "../stow/full/pi/.pi/agent/extensions/review-service/service.mjs";

// Exercise the real development Guide pipeline with deterministic offline replies.
const args = process.argv.slice(2);
if (args.includes("--review-dir")) {
  const directory = args[args.indexOf("--review-dir") + 1];
  const service = new ReviewService({ directory, cwd: process.cwd(), ready: () => false,
    publish: console.log, sendGuide() { throw new Error("Only development Guides are supported"); } });
  console.log("Offline preview. Model replies are simulated. Review questions are not sent.");
  setInterval(() => service.tick(), 300);
} else if (args.includes("--no-tools")) {
  let input = "";
  for await (const chunk of process.stdin) input += chunk;
  const { hunks } = JSON.parse(input.trim().split("\n").at(-1));
  const sections = Object.entries(Object.groupBy(hunks, h => h.path)).map(([path, group], i) => ({
    id: `file-${i}`, title: path, summary: `${group.length} changes in ${path}`,
    hunks: group.map(({ number, header }) => ({ number, motivation: header || path })),
  }));
  const guide = { summary: "Offline preview: simulated Guide", diagram: "Snapshot -> Guide",
    core_code: sections[0].title, sections };
  console.log(JSON.stringify({ type: "message_end", message: { role: "assistant", stopReason: "stop",
    content: [{ type: "text", text: JSON.stringify(guide) }] } }));
} else {
  throw new Error("Unsupported offline Pi command");
}
