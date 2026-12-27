import { basename } from "node:path";
import type { ExtensionAPI } from "@earendil-works/pi-coding-agent";
import { truncateToWidth, visibleWidth } from "@earendil-works/pi-tui";

function fitRow(left: string, right: string, width: number): string {
  if (width < 8) return truncateToWidth(right, width, "");
  const rightRoom = Math.max(Math.ceil(width / 2), width - visibleWidth(left) - 2);
  right = truncateToWidth(right, rightRoom, "…");
  left = truncateToWidth(left, width - visibleWidth(right) - 2, "…");
  return left + " ".repeat(width - visibleWidth(left) - visibleWidth(right)) + right;
}

function oneLine(text: string): string {
  return text.replace(/[\r\n\t]+/g, " ").trim();
}

function tokens(count: number): string {
  if (count >= 1_000_000) return `${+(count / 1_000_000).toFixed(1)}M`;
  if (count >= 1_000) return `${+(count / 1_000).toFixed(1)}k`;
  return String(count);
}

import { icon } from "../../lib/paper-icons.js";

export default function (pi: ExtensionAPI) {
  pi.on("session_start", (_event, ctx) => {
    if (ctx.mode !== "tui") return;

    ctx.ui.setFooter((tui, theme, footerData) => {
      let stats: { key: string; input: number; output: number; cost: number; cacheHit?: number; percent?: number | null } | undefined;

      return {
        dispose: footerData.onBranchChange(() => tui.requestRender()),
        invalidate() {},
        render(width) {
          const session = ctx.sessionManager;
          const model = ctx.model;
          const key = JSON.stringify([session.getSessionId(), session.getLeafId(), model?.provider, model?.id]);
          // Session entries are append-only. Avoid scanning them on every redraw.
          if (stats?.key !== key) {
            let input = 0;
            let output = 0;
            let cost = 0;
            let cacheHit: number | undefined;
            for (const entry of session.getEntries()) {
              const message = entry.type === "message" ? entry.message : undefined;
              const usage = message?.role === "assistant" || message?.role === "toolResult"
                ? message.usage
                : "usage" in entry ? entry.usage : undefined;
              if (!usage) continue;
              input += usage.input;
              output += usage.output;
              cost += usage.cost.total;
              if (message?.role === "assistant") {
                const prompt = usage.input + usage.cacheRead + usage.cacheWrite;
                cacheHit = prompt ? 100 * usage.cacheRead / prompt : undefined;
              }
            }
            stats = { key, input, output, cost, cacheHit, percent: ctx.getContextUsage()?.percent };
          }

          const branch = footerData.getGitBranch();
          const cwd = session.getCwd();
          const location = theme.fg("text", oneLine(basename(cwd) || cwd))
            + (branch ? ` · ${theme.fg("mdQuote", oneLine(branch))}` : "");
          const thinking = model?.reasoning ? ` · ${theme.fg("muted", ctx.thinkingLevel ?? "off")}` : "";
          const modelLabel = theme.fg("accent", oneLine(model?.id ?? "no model")) + thinking;
          const { input, output, cost, cacheHit, percent } = stats;
          const contextColor = percent == null ? "muted" : percent > 90 ? "error" : percent > 70 ? "warning" : "accent";
          const context = theme.fg("muted", "context ")
            + theme.fg(contextColor, percent == null ? "?" : `${Math.round(percent)}%`);
          const usage = [context, theme.fg("dim", "·"), theme.fg("text", `${icon("navigation", "up")}${tokens(input)}  ${icon("navigation", "down")}${tokens(output)}`)];
          if (cacheHit !== undefined) usage.push(theme.fg("muted", "cache ") + theme.fg("mdQuote", `${Math.round(cacheHit)}%`));
          if (cost) usage.push(theme.fg("muted", `$${cost.toFixed(3)}`));
          const usageLine = truncateToWidth(usage.join("  "), width, "…");
          const lines = [fitRow(location, modelLabel, width), usageLine];

          const statuses = [...footerData.getExtensionStatuses()]
            .sort(([a], [b]) => a.localeCompare(b))
            .map(([, status]) => oneLine(status))
            .filter(Boolean).join("  ");
          if (statuses) lines.push(truncateToWidth(statuses, width, "…"));
          return lines;
        },
      };
    });
  });
}
