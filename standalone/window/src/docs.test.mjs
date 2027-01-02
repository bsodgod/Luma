// The documentation site: every link leads somewhere, the pages are made from the texts as they are now, and the names
// of buttons and settings in them are those of the window.
import assert from "node:assert/strict";
import { existsSync, readFileSync, readdirSync } from "node:fs";
import { test } from "node:test";
import { GROUPS, HOME, page, site } from "../../../docs/make.mjs";

const docs = new URL("../../../docs/", import.meta.url), names = GROUPS.flatMap(g => g[1]), files = site();
const plain = text => text.replaceAll("\r\n", "\n");

test("the pages are made from the texts as they are now", () => {
  for (const [name, text] of files) assert.equal(plain(readFileSync(new URL(name, docs), "utf8")), text, `${name} is old: node docs/make.mjs`);
  assert.deepEqual(readdirSync(new URL("pages/", docs)).sort(), names.map(n => `${n}.md`).sort());
  assert.deepEqual(readdirSync(docs).filter(n => n.endsWith(".html") && !files.has(n)), []);
});

test("the window's button goes to the address of the pages", () => {
  const button = readFileSync(new URL("main.rs", import.meta.url), "utf8").match(/const DOCS: &str = "(.+?)"/)[1];
  assert.equal(button, HOME);
});

test("every link and picture is there", () => {
  const ids = new Map([...files].map(([name, text]) => [name, new Set([...text.matchAll(/ id="([^"]+)"/g)].map(m => m[1]))]));
  for (const [name, text] of files) if (name.endsWith(".html")) for (const [, to] of text.matchAll(/ (?:href|src)="([^"]+)"/g)) {
    if (/^https:/.test(to)) continue;
    const [file, id] = to.split("#");
    if (file) assert.ok(files.has(file) || existsSync(new URL(file, docs)), `${name}: ${to}`);
    if (id) assert.ok(ids.get(file || name)?.has(id), `${name}: ${to}`);
  }
  const shown = [...files.values()].join("");
  for (const picture of readdirSync(new URL("pictures/", docs))) assert.ok(shown.includes(`pictures/${picture}`), `${picture} is on no page`);
});

test("the lines that install what Luma needs are those of START.txt", () => {
  const start = plain(readFileSync(new URL("../../release/START.txt", import.meta.url), "utf8")).split("\n");
  const lines = [...page("install").text.matchAll(/```\n\s*(.+)\n\s*```/g)].map(m => m[1]);
  assert.equal(lines.length, 3);
  for (const line of lines) assert.ok(start.includes(line), line);
});

test("what a page shows in bold is called so in the window", () => {
  const all = folder => readdirSync(folder, { withFileTypes: true, recursive: true }).filter(f => f.isFile() && /\.(rs|js|py)$/.test(f.name)).map(f => readFileSync(`${f.parentPath}/${f.name}`, "utf8")).join("\n");
  const window = all(new URL(".", import.meta.url).pathname.replace(/^\/(\w:)/, "$1").replaceAll("%20", " ")).replaceAll("...", "…");
  const theirs = new Set(["Copy", "Paste", "Yes", "More info", "Run anyway", "Pin to taskbar", "Add to Home Screen"]);
  for (const name of names) for (const [, words] of page(name).text.replace(/```[\s\S]*?```/g, "").matchAll(/\*\*(.+?)\*\*/g)) {
    // A few words that begin a point end with a sign, and are no name.
    if (/[:.,]$/.test(words) || theirs.has(words)) continue;
    for (const part of words.split(", ")) assert.ok(window.includes(part.replace(/ …$/, "")), `${name}: ${part}`);
  }
});
