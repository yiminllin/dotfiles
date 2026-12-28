// SPDX-License-Identifier: MIT
import { readFile } from "node:fs/promises";
import type { ExtensionAPI } from "@earendil-works/pi-coding-agent";

function sectionIndex(output: string): string[] {
  const lines = output.split(/\r?\n/);
  if (lines.at(-1) === "") lines.pop();
  const markers = lines.flatMap((line, index) => {
    const match = /^==> text (\d+)\/(\d+) <==$/.exec(line);
    return match ? [{ index, number: Number(match[1]), total: Number(match[2]) }] : [];
  });
  if (markers.length < 2 || markers.length > 12 || markers.some(
    ({ number, total }, index) => number !== index + 1 || total !== markers.length,
  )) return [];

  return markers.map(({ index, number }, i) => {
    const end = markers[i + 1]?.index ?? lines.length;
    const heading = /^#{1,6} ([^\x00-\x1f\x7f]{1,72})$/.exec(
      lines.slice(index + 1, end).find((line) => line.trim())?.trim() ?? "",
    );
    return `Lines ${index + 1}–${end}: ${heading?.[1] ?? `Result ${number}`}`;
  });
}

export default function codemodeIndex(pi: ExtensionAPI) {
  pi.on("tool_result", async (event, ctx) => {
    if (event.toolName !== "codemode" || event.isError) return;
    const artifact = (event.details as {
      quietTools?: { compacted?: boolean; artifactPath?: string };
    } | undefined)?.quietTools;
    if (!artifact?.compacted || typeof artifact.artifactPath !== "string") return;

    const output = await readFile(artifact.artifactPath, { encoding: "utf8", signal: ctx.signal })
      .catch(() => "");
    const sections = sectionIndex(output);
    if (!sections.length) return;
    const text = [
      "Codemode output saved by pi-quiet-tools: " + artifact.artifactPath,
      ...sections,
      "Use read with offset and limit to open a section, or search the saved file.",
    ].join("\n");
    const previewLength = event.content.reduce(
      (length, part) => length + (part.type === "text" ? part.text.length : 0), 0,
    );
    if (text.length >= previewLength) return;
    return {
      content: [...event.content.filter((part) => part.type !== "text"), { type: "text", text }],
      structuredContent: event.structuredContent,
    };
  });
}
