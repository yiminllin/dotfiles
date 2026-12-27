import { AssistantMessageComponent, SkillInvocationMessageComponent, UserMessageComponent, parseSkillBlock, type ExtensionAPI, type ExtensionContext } from "@earendil-works/pi-coding-agent";
import { Input, SelectList, Text, matchesKey, replaceControlCharacters, stripTerminalSequences, truncateToWidth, visibleWidth, wrapTextWithAnsi, type TUI } from "@earendil-works/pi-tui";

// Pi 1.6 internals: the fullscreen scroll box owns the rendered document.
// Use component identity for scroll targets: text can repeat, and live components can lack an ID.
const MARK_ENTRY = "transcript-reply-mark";
const ZONE_START = "\x1b]133;A\x07";
import { icon } from "../../lib/paper-icons.js";

const BOOKMARK = icon("actions", "bookmark");
const MAX_PREVIEW_ROWS = 4;

type RenderedComponent = {
  text?: unknown;
  messageId?: string;
  lastMessage?: { role: string; content: readonly { type: string; text?: string }[] };
  skillBlock?: { name: string; userMessage?: string };
  childLines?: {
    children: readonly RenderedComponent[];
    parts: readonly (readonly string[])[];
    lines: readonly string[];
  };
};

type ScrollView = {
  scrollTop: number;
  viewportHeight: number;
  scrollTo(row: number, options: { disableFollow: boolean }): void;
};
type LayoutBox = {
  component: RenderedComponent;
  children: readonly LayoutBox[];
  scrollView?: ScrollView;
  scrollContentLines?: readonly string[];
};

function readTranscript(tui: unknown, messageIds: WeakMap<object, string>) {
  const screen = tui as {
    mode?: string;
    currentLayout?: { root: LayoutBox; primaryScrollView?: ScrollView };
  };
  const frame = screen.mode === "fullscreen" ? screen.currentLayout : undefined;
  const scroll = frame?.primaryScrollView;
  const box = frame?.root?.children.find((child) => child.scrollView === scroll);
  const document = box?.children[0]?.component;
  if (!scroll || !document?.childLines || !box?.scrollContentLines) return;

  const messages: { component: RenderedComponent; row: number; lastRow: number; text: string; isReply?: boolean; id?: string }[] = [];
  function visit(component: RenderedComponent, lines: readonly string[], row: number) {
    if (!lines.length) return;
    const lastRow = row + lines.length - 1;
    if (component.lastMessage?.role === "assistant") {
      const reply = component.lastMessage;
      const id = component.messageId ?? messageIds.get(reply);
      const text = reply.content.filter((block) => block.type === "text").map((block) => block.text).join("\n");
      if (text.trim()) messages.push({ component, row, lastRow, text, isReply: true, id });
    } else if (typeof component.text === "string" && "messageId" in component && lines[0].startsWith(ZONE_START)) {
      messages.push({ component, row, lastRow, text: component.text, id: component.messageId ?? messageIds.get(component) });
    } else if (component.skillBlock && !component.skillBlock.userMessage) {
      messages.push({ component, row, lastRow, text: `/skill:${component.skillBlock.name}`, id: component.messageId ?? messageIds.get(component) });
    } else if (component.childLines?.lines === lines) {
      const { children, parts } = component.childLines;
      for (let i = 0; i < children.length; i++) {
        visit(children[i], parts[i], row);
        row += parts[i].length;
      }
    }
  }
  visit(document, box.scrollContentLines, 0);
  return { scroll, messages };
}

export default function (pi: ExtensionAPI) {
  const messageIds = new WeakMap<object, string>();
  const marked = new Set<string>();
  function loadMarks(ctx: ExtensionContext) {
    marked.clear();
    for (const entry of ctx.sessionManager.getEntries()) {
      if (entry.type === "message" && entry.message.role === "assistant") {
        messageIds.set(entry.message, entry.id);
      } else if (entry.type === "custom" && entry.customType === MARK_ENTRY && typeof entry.data?.id === "string") {
        if (entry.data.marked) marked.add(entry.data.id);
        else marked.delete(entry.data.id);
      }
    }
  }

  function toggleMark(id: string) {
    const mark = !marked.has(id);
    pi.appendEntry(MARK_ENTRY, { id, marked: mark });
    if (mark) marked.add(id);
    else marked.delete(id);
  }

  const cache = new WeakMap<readonly string[], readonly string[]>();
  const restoreRender: (() => void)[] = [];
  pi.on("session_start", (_event, ctx) => {
    if (!ctx.hasUI) return;
    loadMarks(ctx);
    if (restoreRender.length) return;
    for (const { prototype } of [AssistantMessageComponent, UserMessageComponent, SkillInvocationMessageComponent]) {
      const render = prototype.render;
      function renderBookmark(this: unknown, width: number) {
        const lines = render.call(this, width);
        const component = this as RenderedComponent;
        const id = component.messageId ?? messageIds.get(component.lastMessage ?? component);
        if (!id || !marked.has(id) || component.skillBlock?.userMessage || !lines.length || width < visibleWidth(BOOKMARK)) return lines;
        let bookmarked = cache.get(lines);
        if (!bookmarked) {
          // Use the existing blank first row to preserve scroll and mouse positions.
          if (stripTerminalSequences(lines[0]).trim()) return lines;
          const zone = lines[0].startsWith(ZONE_START) ? ZONE_START : "";
          const first = truncateToWidth(BOOKMARK + lines[0].slice(zone.length), width, "");
          bookmarked = [zone + first, ...lines.slice(1)];
          cache.set(lines, bookmarked);
        }
        return bookmarked;
      }
      const ownRender = Object.hasOwn(prototype, "render");
      prototype.render = renderBookmark;
      restoreRender.push(() => {
        if (prototype.render !== renderBookmark) return;
        if (ownRender) prototype.render = render;
        else Reflect.deleteProperty(prototype, "render");
      });
    }
  });
  const stopMarking = pi.events.on("transcript:toggle-latest-reply-mark", (data) => {
    const { tui, ctx } = data as { tui: TUI; ctx: ExtensionContext };
    loadMarks(ctx);
    const latest = readTranscript(tui, messageIds)?.messages.findLast(({ isReply }) => isReply);
    if (!latest?.id) return;
    toggleMark(latest.id);
    tui.requestRender();
  });
  pi.on("session_shutdown", () => {
    stopMarking();
    for (const restore of restoreRender.splice(0)) restore();
  });

  async function recallPrompt(ctx: ExtensionContext) {
    const prompts = ctx.sessionManager.getBranch().flatMap((entry) => {
      if (entry.type !== "message" || entry.message.role !== "user") return [];
      const content = entry.message.content;
      const text = typeof content === "string" ? content : content.flatMap((part) => part.type === "text" ? [part.text] : []).join("");
      const skill = parseSkillBlock(text);
      const prompt = skill ? skill.userMessage || `/skill:${skill.name}` : text;
      return prompt.trim() ? [prompt] : [];
    }).reverse();
    const items = [...new Set(prompts)].reverse().map((value) => ({
      value,
      label: replaceControlCharacters(stripTerminalSequences(value).replace(/\s+/g, " ").trim()),
    }));
    const prompt = await ctx.ui.custom<string | undefined>((tui, theme, keys, done) => {
      const input = new Input({ prompt: "/ ", placeholder: "Search previous prompts" });
      const muted = (text: string) => theme.fg("muted", text);
      const accent = (text: string) => theme.fg("accent", text);
      function makeList() {
        const query = input.getValue().trim().toLowerCase();
        const matches = items.filter(({ label }) => label.toLowerCase().includes(query));
        const list = new SelectList(matches, Math.max(1, Math.min(8, tui.terminal.rows - 5)), {
          selectedPrefix: accent,
          selectedText: accent,
          description: muted,
          scrollInfo: muted,
          noMatch: () => muted(items.length ? "No matching prompts" : "No prompts in this session"),
        });
        const index = Math.max(0, matches.length - 1);
        list.setSelectedIndex(index);
        return { list, count: matches.length, index };
      }
      let { list, count, index } = makeList();
      return {
        get focused() { return input.focused; },
        set focused(focused: boolean) { input.focused = focused; },
        render(width: number) {
          return [
            accent(truncateToWidth("Prompt history", width)),
            ...list.render(width),
            ...input.render(width),
          ];
        },
        invalidate() { input.invalidate(); list.invalidate(); },
        handleInput(data: string) {
          if (keys.matches(data, "tui.select.cancel")) return done(undefined);
          if (keys.matches(data, "tui.select.confirm")) {
            const item = list.getSelectedItem();
            if (item) done(item.value);
          } else if (count && (matchesKey(data, "ctrl+r") || keys.matches(data, "tui.select.up"))) {
            list.setSelectedIndex(index = (index + count - 1) % count);
          } else if (count && keys.matches(data, "tui.select.down")) {
            list.setSelectedIndex(index = (index + 1) % count);
          } else {
            const previous = input.getValue();
            input.handleInput(data);
            if (input.getValue() !== previous) {
              ({ list, count, index } = makeList());
            }
          }
        },
      };
    });
    if (prompt !== undefined) ctx.ui.setEditorText(prompt);
  }
  pi.events.on("transcript:recall-prompt", ({ ctx }) => {
    void recallPrompt(ctx).catch((error) => ctx.ui.notify(String(error), "error"));
  });
  pi.registerShortcut("ctrl+r", {
    description: "Search and reuse prompts from the current session",
    handler: recallPrompt,
  });

  for (const markedOnly of [false, true]) {
    const title = markedOnly ? "Marked messages" : "Transcript messages";
    pi.registerShortcut(markedOnly ? "alt+m" : "alt+p", {
      description: `Find ${markedOnly ? "a marked message" : "a prompt or reply"} in the fullscreen transcript`,
      handler: async (ctx) => {
        loadMarks(ctx);
        const status = await ctx.ui.custom<string | undefined>((tui, theme, keys, done) => {
          const transcript = readTranscript(tui, messageIds);
          if (!transcript) {
            queueMicrotask(() => done("Message picker requires Pi's fullscreen transcript"));
            return new Text("");
          }

          const { messages, scroll } = transcript;
          const top = scroll.scrollTop;
          const bottom = top + Math.max(0, scroll.viewportHeight - 1);
          // Live prompts lack IDs. Match the ordered suffix of the active branch so
          // repeated text cannot select a different copy of a prompt.
          if (ctx.isIdle()) {
            const live = messages.filter(({ component, isReply }) => !isReply && !component.messageId);
            if (live.length) {
              const saved = ctx.sessionManager.getBranch().flatMap((entry) => {
                if (entry.type !== "message" || entry.message.role !== "user") return [];
                const content = entry.message.content;
                const text = typeof content === "string" ? content : content.flatMap((part) => part.type === "text" ? [part.text] : []).join("");
                if (!text) return [];
                const skill = parseSkillBlock(text);
                return [{ id: entry.id, text: skill ? skill.userMessage || "/skill:" + skill.name : text }];
              }).slice(-live.length);
              if (saved.length === live.length && live.every(({ text }, i) => text === saved[i].text)) {
                live.forEach((message, i) => {
                  message.id = saved[i].id;
                  messageIds.set(message.component, saved[i].id);
                });
              }
            }
          }
          const oneLine = (text: string) => replaceControlCharacters(text).replace(/\s+/g, " ").trim();
          const clipLabel = (text: string, width: number) => stripTerminalSequences(truncateToWidth(text, width, icon("navigation", "ellipsis")));
          const items = messages.map(({ text, id }, i) => {
            const plain = stripTerminalSequences(text).trim();
            const firstLine = plain.split(/\r\n|\r|\n/, 1)[0];
            return {
              value: String(i),
              id,
              searchText: oneLine(plain).toLowerCase(),
              label: clipLabel(oneLine(firstLine), 60),
            };
          }).reverse();
          const muted = (line: string) => theme.fg("muted", line);
          const panel = (line: string) => theme.bg("customMessageBg", line);
          const messageBackground = (line: string) => theme.bg("userMessageBg", line);
          const border = (line: string) => panel(theme.fg("border", line));
          const fit = (line: string, width: number) => truncateToWidth(line, width, "", true);
          let bodyWidth = 0;
          const selected = (line: string) => theme.bg("selectedBg", theme.fg("accent", theme.bold(fit(line, bodyWidth))));

          let filtering = false;
          const input = new Input({ prompt: "/ ", placeholder: "Filter messages", placeholderStyle: muted });

          const listTheme = {
            selectedPrefix: selected,
            selectedText: selected,
            description: muted,
            scrollInfo: muted,
            noMatch: () => muted(markedOnly && !input.getValue() ? "  No marked messages" : "  No matching messages"),
          };
          let listHeight = tui.terminal.rows;
          function getLayout() {
            const gap = listHeight >= 11;
            // Four border rows, one filter row, and one status row.
            const contentHeight = listHeight - (gap ? 7 : 6);
            const previewHeight = Math.max(1, Math.min(MAX_PREVIEW_ROWS, Math.floor(contentHeight / 2)));
            const visible = Math.max(1, Math.min(10, contentHeight - previewHeight));
            return { gap, previewHeight, visible };
          }
          function makeList() {
            const query = input.getValue().trim().toLowerCase();
            listHeight = tui.terminal.rows;
            const { visible } = getLayout();
            const matches = items.filter(({ searchText, id }) =>
              (!markedOnly || (id && marked.has(id))) && searchText.includes(query),
            );
            const list = new SelectList(matches, visible, listTheme, {
              truncatePrimary: ({ item, text, isSelected, maxWidth }) => {
                const { id, isReply } = messages[Number(item.value)];
                const mark = id && marked.has(id) ? BOOKMARK : " ";
                const role = isReply ? "  " + theme.fg("success", icon("roles", "agent"))
                  : theme.fg("accent", icon("roles", "user"));
                const prefix = `${mark} ${role}`;
                const label = clipLabel(`: ${text}`, maxWidth - visibleWidth(prefix));
                return prefix + theme.fg(isReply && !isSelected ? "muted" : "text", label);
              },
            });
            let nearest = 0;
            let distance = Infinity;
            for (let i = 0; i < matches.length; i++) {
              const { row, lastRow } = messages[Number(matches[i].value)];
              // Prefer visible messages, starting near the bottom of the viewport.
              const outside = Math.max(row - bottom, top - lastRow, 0);
              const gap = outside ? scroll.viewportHeight + outside : Math.max(0, bottom - lastRow);
              if (gap < distance) {
                nearest = i;
                distance = gap;
              }
            }
            if (matches.length) list.setSelectedIndex(nearest);
            list.onSelect = ({ value }) => {
              const target = messages[Number(value)].component;
              const current = readTranscript(tui, messageIds);
              const match = current?.messages.find(({ component }) => component === target);
              if (!current || !match) return done("This message is no longer in the transcript");
              current.scroll.scrollTo(match.row, { disableFollow: true });
              done(undefined);
            };
            return { list, matches };
          }
          let { list, matches } = makeList();
          return {
            render(width: number) {
              if (width < 4) return [];
              bodyWidth = width - 2;
              if (listHeight !== tui.terminal.rows) {
                const value = list.getSelectedItem()?.value;
                ({ list, matches } = makeList());
                const index = matches.findIndex((item) => item.value === value);
                if (index >= 0) list.setSelectedIndex(index);
              }
              const rule = "─".repeat(bodyWidth);
              const topBorder = (label: string) => {
                const heading = truncateToWidth(` ${label} `, bodyWidth - 1, "");
                const tail = "─".repeat(bodyWidth - 1 - visibleWidth(heading));
                return panel(theme.fg("border", "╭─") + theme.fg("accent", heading) + theme.fg("border", tail + "╮"));
              };
              const row = (line: string, background = panel) =>
                border("│") + background(theme.fg("text", fit(line, bodyWidth))) + border("│");
              const { gap, previewHeight, visible } = getLayout();
              const listRows = list.render(bodyWidth);
              const picker = Array.from({ length: visible }, (_, i) => {
                const line = listRows[i];
                return row(line ?? "", line && i % 2 === 1 ? messageBackground : panel);
              });
              const count = listRows[visible] ?? "";
              const hint = filtering ? "Tab Mark · Enter Apply " : "/ Filter · m Mark · Enter Jump ";
              const hintPadding = bodyWidth - visibleWidth(count) - visibleWidth(hint);
              const status = row(count + (hintPadding > 0 ? " ".repeat(hintPadding) + theme.fg("dim", hint) : ""));

              const selectedItem = list.getSelectedItem();
              const messageEntry = selectedItem && messages[Number(selectedItem.value)];
              const previewTitle = messageEntry ? (messageEntry.isReply ? "Reply preview" : "Prompt preview") : "Preview";
              let lines: string[] = [];
              if (messageEntry && bodyWidth >= 8) {
                const previewWidth = bodyWidth - 4;
                const message = stripTerminalSequences(messageEntry.text).trim();
                const clean = message.split(/\r\n|\r|\n/, previewHeight + 1).map(replaceControlCharacters).join("\n");
                lines = wrapTextWithAnsi(clean, previewWidth);
                if (lines.length > previewHeight) {
                  lines.length = previewHeight;
                  lines[previewHeight - 1] = truncateToWidth(lines[previewHeight - 1], previewWidth - 1, "") + icon("navigation", "ellipsis");
                }
              }
              const bottomBorder = border("╰" + rule + "╯");
              return [
                topBorder(title),
                row(filtering || input.getValue().trim() ? " " + input.render(bodyWidth - 1)[0] : ""),
                ...picker,
                status,
                bottomBorder,
                ...(gap ? [panel(" ".repeat(width))] : []),
                topBorder(previewTitle),
                ...Array.from({ length: previewHeight }, (_, i) => row("  " + (lines[i] ?? ""), messageBackground)),
                bottomBorder,
              ];
            },
            invalidate() {
              input.invalidate();
              list.invalidate();
            },
            handleInput(data: string) {
              if (keys.matches(data, "tui.select.cancel")) return done(undefined);
              if (filtering && keys.matches(data, "tui.select.confirm")) {
                filtering = false;
                input.focused = false;
                return;
              }
              const selectionKeys = ["tui.select.up", "tui.select.down", "tui.select.pageUp", "tui.select.pageDown", "tui.select.confirm"] as const;
              if (matchesKey(data, "tab") || (!filtering && matchesKey(data, "m"))) {
                const selected = list.getSelectedItem();
                if (!selected) return;
                const id = messages[Number(selected.value)].id;
                if (!id) return;
                const index = matches.findIndex(({ value }) => value === selected.value);
                toggleMark(id);
                ({ list, matches } = makeList());
                if (matches.length) list.setSelectedIndex(Math.min(index, matches.length - 1));
              } else if (selectionKeys.some((key) => keys.matches(data, key))) {
                list.handleInput(data);
              } else if (!filtering) {
                if (matchesKey(data, "/")) {
                  filtering = true;
                  input.focused = true;
                } else if (matchesKey(data, "j")) list.handleInput("\x1b[B");
                else if (matchesKey(data, "k")) list.handleInput("\x1b[A");
              } else {
                const previous = input.getValue();
                input.handleInput(data);
                if (previous !== input.getValue()) ({ list, matches } = makeList());
              }
            },
          };
        }, { overlay: true, overlayOptions: { anchor: "center", width: "80%", maxHeight: "100%" } });
        if (status) ctx.ui.notify(status, "info");
      },
    });
  }
}
