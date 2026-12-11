import { mkdir, readFile, writeFile, copyFile } from "node:fs/promises";
import { spawnSync } from "node:child_process";
import { resolve, join } from "node:path";

const source = resolve(import.meta.dirname, "..");
const output = resolve(process.argv[2] || "H:/DevelopmentTesting/FileNavigation/.tmp/lock-platform-check");
if (output === source || output.startsWith(`${source}\\src`)) throw new Error("Use an isolated test directory");
await mkdir(output, { recursive: true });
const metadata = spawnSync("cargo", ["metadata", "--manifest-path", join(source, "src-tauri/Cargo.toml"),
  "--no-deps", "--offline", "--format-version", "1"], { encoding: "utf8" });
if (metadata.status !== 0) throw new Error(metadata.stderr);
const pkg = JSON.parse(metadata.stdout).packages.find((entry) => entry.name === "filenavigation");
const selected = new Set(["chrono", "serde", "serde_json", "tokio", "windows-sys", "libc", "objc2", "objc2-app-kit", "objc2-foundation"]);
const groups = new Map();
for (const dep of pkg.dependencies.filter((dep) => dep.kind !== "dev" && selected.has(dep.name))) {
  const table = dep.target ? `target.'${dep.target}'.dependencies` : "dependencies";
  const entry = `${dep.rename || dep.name} = { version = ${JSON.stringify(dep.req)}, default-features = ${dep.uses_default_features}, features = ${JSON.stringify(dep.features)} }`;
  groups.set(table, [...(groups.get(table) || []), entry]);
}
const toml = `[package]\nname = "filenavigation-lock-platform-check"\nversion = "0.0.0"\nedition = "2024"\n[lib]\npath = "lib.rs"\n` +
  [...groups].map(([name, lines]) => `[${name}]\n${lines.join("\n")}\n`).join("\n");
await writeFile(join(output, "Cargo.toml"), toml);
await copyFile(join(source, "src-tauri/Cargo.lock"), join(output, "Cargo.lock"));
const locks = await readFile(join(source, "src-tauri/src/file_locks.rs"), "utf8");
await writeFile(join(output, "file_locks.rs"), locks.replaceAll("#[tauri::command]", ""));
await writeFile(join(output, "lib.rs"), `
#![allow(dead_code)]
extern crate self as tauri;
pub struct State<'a, T>(&'a T);
impl<T> State<'_, T> { pub fn inner(&self) -> &T { self.0 } }
impl<T> std::ops::Deref for State<'_, T> { type Target = T; fn deref(&self) -> &T { self.0 } }
pub mod async_runtime { pub use tokio::task::{spawn, spawn_blocking}; }
mod diagnostics {
  pub enum Level { Info, Warn, Error }
  pub fn record(_: Level, _: &str, _: serde_json::Value) {}
  pub fn failure(key: &str, _: impl std::fmt::Debug) -> String { key.into() }
  pub struct Operation;
  impl Operation {
    pub fn start(_: &'static str, _: serde_json::Value) -> Self { Self }
    pub fn finish<T>(&mut self, _: &Result<T, String>) {}
  }
}
mod file_locks;
`);
for (const target of ["x86_64-unknown-linux-gnu", "aarch64-unknown-linux-gnu", "x86_64-apple-darwin", "aarch64-apple-darwin"]) {
  console.log(`Checking native occupancy module for ${target}`);
  const result = spawnSync("cargo", ["check", "--offline", "--tests", "--target", target], {
    cwd: output, stdio: "inherit", env: { ...process.env, CARGO_TARGET_DIR: join(output, "target") }
  });
  if (result.status !== 0) process.exit(result.status || 1);
}
console.log("Native occupancy module cross-target type checks passed; these are not OS runtime tests.");
