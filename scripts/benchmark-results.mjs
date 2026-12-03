import { execFileSync } from "node:child_process";
import { performance } from "node:perf_hooks";
import * as current from "../src/result-tree.js";

const baselineRef = process.argv[2] || "v0.1.15";
const baselineSource = execFileSync("git", ["show", `${baselineRef}:src/result-tree.js`], { encoding: "utf8" });
const baseline = await import(`data:text/javascript;base64,${Buffer.from(baselineSource).toString("base64")}`);
let seed = 42;
const entries = Array.from({ length: 30_000 }, (_, index) => {
  seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0;
  const name = `file${seed}.txt`;
  return { name, path: `H:/benchmark/folder/${name}`, relative_path: `folder/${name}`,
    kind: "file", is_dir: false, size: index, modified: null };
});

for (const [label, implementation] of [["baseline", baseline], ["optimized", current]]) {
  const samples = [];
  for (let round = 0; round < 3; round += 1) {
    const tree = implementation.buildResultTree(entries, "H:/benchmark");
    const start = performance.now();
    const sorted = implementation.sortResultTree(implementation.filterResultTree(tree, "", "all"), "name-asc", "en");
    samples.push(performance.now() - start);
    if (sorted[0].children.length !== entries.length) throw new Error("Incomplete results");
  }
  samples.sort((left, right) => left - right);
  console.log(JSON.stringify({ implementation: label, files: entries.length, filter_sort_median_ms: Math.round(samples[1]) }));
}
