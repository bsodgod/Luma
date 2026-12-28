// node --test src/phone/notify.test.mjs
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { runInNewContext } from "node:vm";

const page = name => readFileSync(new URL(`page/${name}.js`, import.meta.url), "utf8");

/** What the page opens when a notice about each of these is touched. */
function opens(...notices) {
  const before = "const MORE = [], WIPES = [], SCREENS = {}, ICONS = {}, opened = []; let inside = true, at = { at: 'chats' }; const open = (...to) => opened.push(to);";
  const after = `${JSON.stringify(notices)}.forEach(follow); JSON.stringify(opened);`;
  return JSON.parse(runInNewContext([before, page("work"), page("jobs"), page("notify"), after].join("\n"), { navigator: { userAgent: "", maxTouchPoints: 0 }, window: {} }));
}

test("a notice opens what it is about", () => {
  assert.deepEqual(opens("work", "jobs", "chat/1a-2b", "team/3c"), [["work"], ["jobs"], ["chat", { id: "1a-2b" }], ["team", { id: "3c" }]]);
  assert.deepEqual(opens("inbox", "chat/../x", "elsewhere", null), []);
});
