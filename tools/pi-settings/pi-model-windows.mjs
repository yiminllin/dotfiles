// SPDX-License-Identifier: MIT
import { existsSync, readFileSync, realpathSync } from "node:fs";
import { dirname, join } from "node:path";
import { pathToFileURL } from "node:url";

const [, , pi, agent] = process.argv;
process.env.PI_CODING_AGENT_DIR = agent;
let root = dirname(realpathSync(pi));
while (!existsSync(join(root, "dist/core/model-runtime.js"))) {
  const parent = dirname(root);
  if (parent === root) throw new Error(`Cannot find the Pi model runtime for ${pi}`);
  root = parent;
}
const load = (name) => import(pathToFileURL(join(root, `dist/core/${name}.js`)).href);
const { ModelRuntime } = await load("model-runtime");
const { AuthStorage } = await load("auth-storage");
const { InMemoryCodingAgentModelsStore } = await load("models-store");

const modelsStore = new InMemoryCodingAgentModelsStore();
const cache = join(agent, "models-store.json");
if (existsSync(cache)) {
  const entries = JSON.parse(readFileSync(cache, "utf8").replace(/^\uFEFF/, ""));
  for (const [provider, entry] of Object.entries(entries)) await modelsStore.write(provider, entry);
}
const runtime = await ModelRuntime.create({
  credentials: AuthStorage.inMemory(),
  modelsPath: null,
  modelsStore,
  allowModelNetwork: false,
});

// The bridge declares its context windows when Pi loads the extension.
const bridge = join(agent, "npm", "node_modules", "pi-claude-bridge");
const manifestPath = join(bridge, "package.json");
if (existsSync(manifestPath)) {
  const manifest = JSON.parse(readFileSync(manifestPath, "utf8"));
  const { loadExtensions } = await load("extensions/loader");
  const entries = manifest.pi.extensions.map((entry) => join(bridge, entry));
  const { errors, runtime: extensions } = await loadExtensions(entries, process.cwd());
  for (const { path, error } of errors) console.error(`Cannot load ${path}: ${error}`);
  for (const { name, config } of extensions.pendingProviderRegistrations) {
    runtime.registerProvider(name, config);
  }
}

const windows = runtime.getModels()
  .filter(({ contextWindow }) => Number.isSafeInteger(contextWindow) && contextWindow > 0)
  .map(({ provider, id, contextWindow }) => [`${provider}/${id}`, contextWindow]);
console.log(JSON.stringify(Object.fromEntries(windows)));
