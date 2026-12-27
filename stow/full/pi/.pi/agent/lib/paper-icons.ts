import { readFileSync, realpathSync } from "node:fs";
import { homedir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

type Catalog = Record<string, Record<string, string>>;

function load(path: string): Catalog {
  try {
    return JSON.parse(readFileSync(path, "utf8")) ?? {};
  } catch {
    return {};
  }
}

const installed = load(join(process.env.XDG_CONFIG_HOME || join(homedir(), ".config"), "paper/icons.json"));
const source = dirname(realpathSync(fileURLToPath(import.meta.url)));
const defaults = load(join(source, "../../../../../shared/paper/.config/paper/icons.json"));

export function icon(category: string, name: string): string {
  for (const catalog of [installed, defaults]) {
    const glyph = catalog[category]?.[name];
    if (typeof glyph === "string" && /^\S$/u.test(glyph)) return glyph;
  }
  return "";
}
