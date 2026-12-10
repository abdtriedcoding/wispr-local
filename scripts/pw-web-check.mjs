// Playwright smoke test for the web UI (module WF-02 in docs/REVERSE-ENGINEERING.md).
// Prereq: a server is running, e.g. `wispr-local serve --no-hotkey --port 7879`
// from the repo root, then from the repo root: `node scripts/pw-web-check.mjs`
import { chromium } from "playwright";
import fs from "node:fs";

const BASE = "http://127.0.0.1:7879";
const outDir = "shots-verify-wf";
fs.mkdirSync(outDir, { recursive: true });

const browser = await chromium.launch();
const page = await browser.newPage({ viewport: { width: 1100, height: 900 } });
const consoleErrors = [];
page.on("console", (m) => { if (m.type() === "error") consoleErrors.push(m.text()); });
page.on("pageerror", (e) => consoleErrors.push(String(e)));

const health = await page.request.get(`${BASE}/health`).then((r) => r.json());
const devices = await page.request.get(`${BASE}/devices`).then((r) => r.json());
console.log("health:", JSON.stringify(health));
console.log("devices:", JSON.stringify(devices));

await page.goto(BASE + "/", { waitUntil: "networkidle" });
console.log("title:", await page.title());
await page.screenshot({ path: `${outDir}/web-ui-load.png` });

await page.setInputFiles("#file", "test.wav");
await page.waitForTimeout(500);
await page.click("#go");
await page.waitForFunction(
  () => {
    const el = document.getElementById("text");
    return el && el.value.trim().length > 0;
  },
  null,
  { timeout: 90000 }
);
let text = (await page.locator("#text").inputValue()).trim();
const timing = await page.locator("#timing").innerText().catch(() => "");
console.log("transcript:", text);
console.log("timing:", timing);
await page.screenshot({ path: `${outDir}/web-ui-transcribed.png` });

console.log("consoleErrors:", JSON.stringify(consoleErrors));
await browser.close();

if (!health.ok) throw new Error("health not ok");
if (!text.includes("Hello, this is a test")) throw new Error("unexpected transcript: " + text);
if (consoleErrors.length) throw new Error("console errors: " + consoleErrors.join(" | "));
console.log("PLAYWRIGHT WEB CHECK: PASS");
