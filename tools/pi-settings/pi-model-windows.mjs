// SPDX-License-Identifier: MIT
import { existsSync, readFileSync, realpathSync } from "node:fs";
import { dirname, join } from "node:path";
import { pathToFileURL } from "node:url";

const [, , pi, agent] = process.argv;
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
const windows = runtime.getModels()
  .filter(({ contextWindow }) => Number.isSafeInteger(contextWindow) && contextWindow > 0)
  .map(({ provider, id, contextWindow }) => [`${provider}/${id}`, contextWindow]);
console.log(JSON.stringify(Object.fromEntries(windows)));
