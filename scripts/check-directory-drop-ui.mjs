import assert from "node:assert/strict";
import { mkdir } from "node:fs/promises";
import { pathToFileURL } from "node:url";

const { chromium } = await import(process.env.PLAYWRIGHT_MODULE_PATH
  ? pathToFileURL(process.env.PLAYWRIGHT_MODULE_PATH).href : "playwright");
const output = process.env.UI_SCREENSHOT_DIR || ".tmp/drop-ui";
await mkdir(output, { recursive: true });
const browser = await chromium.launch({
  executablePath: process.env.UI_BROWSER_PATH,
  headless: true
});
try {
  for (const [theme, width, height] of [["light", 1180, 760], ["dark", 1180, 760], ["light", 860, 640], ["dark", 860, 640], ["dark", 390, 844]]) {
    const page = await browser.newPage({ viewport: { width, height } });
    const errors = [];
    page.on("pageerror", (error) => errors.push(error.message));
    await page.addInitScript((theme) => {
      localStorage.setItem("filenavigation.theme", theme);
      localStorage.setItem("filenavigation.language", "zh-CN");
      window.isTauri = true;
      const callbacks = new Map();
      const listeners = new Map();
      let nextId = 0;
      window.testSearches = [];
      window.__TAURI_INTERNALS__ = {
        metadata: { currentWindow: { label: "main" }, currentWebview: { label: "main" } },
        transformCallback: (callback) => { callbacks.set(++nextId, callback); return nextId; },
        invoke: async (command, args) => {
          if (command === "plugin:event|listen") { listeners.set(args.event, args.handler); return ++nextId; }
          if (command === "resolve_dropped_directory") {
            const directory = args.paths.find((path) => !path.endsWith(".txt"));
            if (!directory) throw "invalidDirectory";
            return directory;
          }
          if (command === "search_files") {
            window.testSearches.push(args.request);
            return { search_id: args.request.search_id, cancelled: false,
              results: [{ name: "report.txt", path: `${args.request.root}/report.txt`,
                relative_path: "report.txt", kind: "file", is_dir: false, size: 8, modified: null }],
              stats: { files_scanned: 1, directories_scanned: 1, files_matched: 1,
                directories_matched: 0, skipped_entries: 0, elapsed_ms: 2 } };
          }
        }
      };
      window.emitTestEvent = (name, payload) => callbacks.get(listeners.get(name))({ event: name, id: 0, payload });
      window.dropListenerReady = () => listeners.has("tauri://drag-leave");
    }, theme);
    await page.goto(process.env.UI_TEST_URL || "http://127.0.0.1:5181/");
    await page.waitForFunction(() => window.dropListenerReady?.());
    await page.locator("#query").fill("report");
    const directory = "H:/drop test/中文目录";
    await page.evaluate((path) => window.emitTestEvent("tauri://drag-enter", { paths: [path], position: { x: 200, y: 200 } }), directory);
    await page.waitForSelector(".app-frame.is-directory-drag");
    const colors = await page.locator(".app-frame").evaluate((node) => ({
      border: getComputedStyle(node, "::after").borderColor,
      accent: getComputedStyle(node).getPropertyValue("--accent").trim()
    }));
    assert.ok(colors.border !== "rgba(0, 0, 0, 0)");
    await page.screenshot({ path: `${output}/${theme}-${width}.png` });
    await page.locator('[data-tool-target="integrity"]').click();
    await page.evaluate((path) => window.emitTestEvent("tauri://drag-drop", { paths: [path], position: { x: 200, y: 200 } }), directory);
    await page.waitForFunction((path) => window.testSearches.some((request) => request.root === path && request.query === "report"), directory);
    assert.equal(await page.locator("#root-path").inputValue(), directory);
    assert.equal(await page.locator('.app-frame.is-directory-drag').count(), 0);
    assert.equal(await page.locator('[data-tool-target="search"]').getAttribute("aria-selected"), "true");
    await page.waitForSelector(".result-row");
    const buttonColors = await page.locator("#search").evaluate((node) => {
      const style = getComputedStyle(node);
      return [style.color, style.backgroundColor];
    });
    const luminance = (rgb) => {
      const values = rgb.match(/[\d.]+/g).slice(0, 3).map((value) => {
        const channel = Number(value) / 255;
        return channel <= 0.04045 ? channel / 12.92 : ((channel + 0.055) / 1.055) ** 2.4;
      });
      return values[0] * 0.2126 + values[1] * 0.7152 + values[2] * 0.0722;
    };
    const levels = buttonColors.map(luminance).sort((a, b) => b - a);
    assert.ok((levels[0] + 0.05) / (levels[1] + 0.05) >= 4.5, "Primary button contrast");
    await page.screenshot({ path: `${output}/${theme}-${width}-results.png` });
    const layout = await page.evaluate(() => {
      const action = document.querySelector("#search").getBoundingClientRect();
      return { overflow: document.documentElement.scrollWidth > innerWidth,
        actionVisible: action.bottom <= innerHeight && action.top >= 0 };
    });
    assert.equal(layout.overflow, false);
    assert.equal(layout.actionVisible, true);
    await page.locator("#open-settings").click();
    await page.screenshot({ path: `${output}/${theme}-${width}-settings.png` });
    await page.keyboard.press("Escape");
    await page.evaluate(() => window.emitTestEvent("tauri://drag-drop", { paths: ["H:/file.txt"], position: { x: 100, y: 100 } }));
    await page.waitForFunction(() => document.querySelector("#progress-detail").textContent.includes("不存在"));
    assert.equal(await page.locator("#root-path").inputValue(), directory);
    assert.deepEqual(errors, []);
    console.log(`PASS ${theme} ${width}x${height}: drop, current query, tool switch, invalid file, theme highlight`);
    await page.close();
  }
} finally {
  await browser.close();
}
