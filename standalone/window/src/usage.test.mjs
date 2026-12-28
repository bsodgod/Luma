// node --test src/usage.test.mjs
import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { basename, join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { test } from "node:test";
import { refusals } from "./refusals.mjs";
import { marks, usage } from "./usage.mjs";

const HOUR = 3_600_000, NOW = new Date(2026, 11, 25, 14, 30).getTime();

/** A made-up history: each row is [ts, project, chat, origin, model, input, cached, output, seller, status]. */
function history(rows) {
  const db = new DatabaseSync(":memory:");
  db.exec(`CREATE TABLE turns(id INTEGER PRIMARY KEY, project TEXT NOT NULL, chat TEXT NOT NULL, ts INTEGER NOT NULL, origin TEXT NOT NULL, model TEXT NOT NULL, prompt TEXT NOT NULL, reply TEXT NOT NULL DEFAULT '', tools TEXT NOT NULL DEFAULT '',
    status TEXT NOT NULL DEFAULT 'running', input INTEGER NOT NULL DEFAULT 0, cached INTEGER NOT NULL DEFAULT 0, output INTEGER NOT NULL DEFAULT 0); CREATE INDEX turns_chat ON turns(chat, id)`);
  const known = new Map(), sql = text => known.get(text) ?? known.set(text, db.prepare(text)).get(text);
  const by = { db, all: (text, ...args) => sql(text).all(...args), one: (text, ...args) => sql(text).get(...args), run: (text, ...args) => sql(text).run(...args) };
  refusals(by);
  const { ops } = usage(by);
  const put = db.prepare("INSERT INTO turns(project, chat, ts, origin, model, prompt, reply, status, input, cached, output) VALUES(?,?,?,?,?,?,?,?,?,?,?)");
  db.exec("BEGIN");
  for (const [ts, project, chat, origin, model, input = 0, cached = 0, output = 0, seller, status = "done"] of rows) {
    const { lastInsertRowid } = put.run(project, chat, ts, origin, model, `Ask in ${chat}\nmore`, "words ".repeat(300), status, input, cached, output);
    if (seller) ops.usage_sold({ turn: Number(lastInsertRowid), seller });
  }
  db.exec("COMMIT");
  return { db, ...ops };
}

/** Runs something as if the clock were set to this place. */
function clock(place, act) {
  const own = process.env.TZ;
  process.env.TZ = place;
  try {
    act();
  } finally {
    if (own === undefined) delete process.env.TZ;
    else process.env.TZ = own;
  }
}

test("a span begins at midnight here, and only what is in it counts", () => {
  const midnight = new Date(2026, 11, 25).getTime(), { usage } = history([[midnight - 1, "p", "a", "chat", "m", 1], [midnight, "p", "a", "chat", "m", 10], [new Date(2026, 11, 19).getTime(), "p", "a", "chat", "m", 100], [new Date(2026, 11, 19).getTime() - 1, "p", "a", "chat", "m", 1000]]);
  const input = span => usage({ span, now: NOW }).total.input;
  assert.deepEqual(["today", "week", "month", "all"].map(input), [10, 111, 1111, 1111]);
  const week = usage({ span: "week", now: NOW });
  assert.deepEqual([week.step, week.bars.length, week.bars.map(b => b.input)], ["day", 7, [100, 0, 0, 0, 0, 1, 10]]);
  assert.equal(usage({ span: "today", now: NOW }).bars.length, 24);
  assert.equal(usage({ span: "month", now: NOW }).bars.length, 30);
  assert.deepEqual([week.bars[6].name, week.bars[6].short, usage({ span: "month", now: NOW }).bars[29].short, usage({ span: "today", now: NOW }).bars[9].name], ["Fri, Dec 25", "Fri", "Dec 25", "09:00"]);
});

test("a day with 23 or 25 hours is still one day", () => clock("Europe/Berlin", () => {
  const hours = (...day) => marks("today", 0, new Date(...day, 15).getTime()).from.length;
  assert.deepEqual([hours(2026, 2, 29), hours(2026, 9, 25), hours(2026, 5, 1)], [23, 25, 24]);
  for (const day of [[2026, 2, 31], [2026, 9, 28]]) {
    const { from } = marks("week", 0, new Date(...day, 9).getTime());
    assert.equal(from.length, 7);
    for (const at of from) assert.equal(new Date(at).getHours(), 0);
  }
  const late = new Date(2026, 9, 25, 23, 59).getTime(), { usage } = history([[late, "p", "a", "chat", "m", 5]]);
  assert.deepEqual(usage({ span: "week", now: new Date(2026, 9, 26, 9).getTime() }).bars.map(b => b.input), [0, 0, 0, 0, 0, 5, 0]);
}));

test("a long time is shown by weeks and by months", () => {
  const all = (...day) => marks("all", new Date(...day).getTime(), NOW);
  assert.deepEqual([all(2026, 11, 24).step, all(2026, 11, 24).from.length], ["day", 7]);
  assert.equal(all(2026, 10, 20).from.length, 36);
  const weeks = all(2026, 5, 3);
  assert.ok(weeks.step === "week" && weeks.from.every(at => new Date(at).getDay() === 1) && weeks.from[0] <= new Date(2026, 5, 3).getTime());
  const months = all(2024, 7, 17);
  assert.deepEqual([months.step, months.from.length, new Date(months.from[0]).getDate()], ["month", 29, 1]);
});

test("everything is counted once, under what used it", () => {
  const { usage } = history([
    [NOW - HOUR, "p", "a", "chat", "opus", 100, 9000, 20, "anthropic"],
    [NOW - HOUR, "p", "a", "chat", "luna", 30, 0, 5, "openai-codex"],
    [NOW - HOUR, "q", "team-1/0", "swarm", "opus", 40, 0, 1, "copilot"],
    [NOW - HOUR, "q", "team-1/3", "swarm", "luna", 60, 0, 1],
    [NOW - HOUR, "q", "h1", ".check", "opus", 7, 0, 1, "anthropic"],
    [NOW - HOUR, "q", "h2", ".check", "opus", 8, 0, 1, "anthropic"],
    [NOW - HOUR, "q", "old", "codex", "luna", 5000, 0, 5000],
    [NOW - HOUR, "q", "now", "chat", "maker/opus", 0, 0, 0, undefined, "running"],
    [NOW - HOUR, "q", "cut", "chat", "maker/opus", 0, 0, 0, undefined, "stopped"],
  ]);
  const { total, groups } = usage({ span: "today", now: NOW });
  assert.deepEqual([total.answers, total.input, total.cached, total.output], [7, 245, 9000, 29]);
  const seen = kind => groups[kind].list.map(g => [g.key, g.input + g.output]);
  assert.deepEqual(seen("model"), [["opus", 178], ["luna", 96]]);
  // One without a seller is from before that was noted. One that never got an answer still has it in its name.
  assert.deepEqual(seen("account"), [["anthropic", 137], ["", 61], ["copilot", 41], ["openai-codex", 35], ["maker", 0]]);
  assert.deepEqual(seen("folder"), [["p", 155], ["q", 119]]);
  assert.deepEqual(seen("chat"), [["a", 155], [".check", 17], ["cut", 0]]);
  assert.deepEqual(seen("swarm"), [["team-1", 102]]);
  assert.deepEqual(groups.folder.list[0].by, { opus: 120, luna: 35 });
  assert.deepEqual([groups.chat.list[0].name, groups.chat.list[0].ref, groups.swarm.list[0].name, groups.chat.list[1].name], ["Ask in a", "turn:2", "Ask in team-1/0", undefined]);
  for (const kind of ["model", "account", "folder"]) assert.equal(groups[kind].list.reduce((sum, g) => sum + g.input, 0), total.input, kind);
  const only = usage({ span: "today", now: NOW, only: { by: "account", key: "anthropic" } });
  assert.deepEqual([only.total.input, only.groups.folder.list.map(g => g.key)], [115, ["p", "q"]]);
});

test("what was brought in from other programs does not stretch the chart", () => {
  const { usage } = history([[NOW - 1100 * 24 * HOUR, "p", "old", "claude-code", "m", 5000], [NOW - 1000 * 24 * HOUR, "p", "old", "codex", "m", 5000], [NOW - HOUR, "p", "a", "chat", "m", 1]]);
  const all = usage({ span: "all", now: NOW });
  assert.deepEqual([all.step, all.bars.length, all.total.input], ["day", 7, 1]);
});

test("ten are listed, and the rest are one", () => {
  const { usage } = history(Array.from({ length: 14 }, (_, i) => [NOW, "p", `chat-${i}`, "chat", "m", 100 - i, 1, 0]));
  const { list, more, rest } = usage({ span: "today", now: NOW }).groups.chat;
  assert.deepEqual([list.length, more, rest.input, rest.answers, rest.cached, rest.by], [10, 4, 90 + 89 + 88 + 87, 4, 4, { m: 354 }]);
});

test("refusals are counted, and what was deleted is known to be missing", () => {
  const { db, usage } = history([[NOW, "p", "a", "chat", "m", 1], [NOW, "p", "a", "chat", "m", 1], [NOW, "p", "b", "chat", "n", 1]]);
  const put = (turn, model, sure, verdict) => db.exec(`INSERT INTO refusals(turn, ts, project, chat, origin, provider, model, topic, own, prompt, reply, how, sure, extent, verdict) VALUES(${turn}, ${NOW}, 'p', 'a', 'chat', 's', '${model}', '', 1, '', '', 'words', ${sure}, 'full', '${verdict}')`);
  put(1, "m", 1, "");
  put(2, "m", 0, "");
  put(3, "n", 1, "none");
  const now = NOW;
  assert.deepEqual([usage({ now }).refused, usage({ now }).deleted], [1, false]);
  assert.deepEqual(["m", "n"].map(key => usage({ now, only: { by: "model", key } }).refused), [1, 0]);
  // The newest one is only missed because its number was written down.
  db.exec("PRAGMA user_version = 3; DELETE FROM turns WHERE id=3");
  assert.equal(usage({ now }).deleted, true);
});

test("a folder has its name as it is written on disk", () => {
  const home = mkdtempSync(join(tmpdir(), "luma-usage-")), folder = join(home, "MyGame");
  mkdirSync(folder);
  try {
    const { usage } = history([[NOW, folder.toLowerCase(), "a", "chat", "m", 1], [NOW, join(home, "gone"), "a", "chat", "m", 1]]);
    assert.deepEqual(usage({ now: NOW }).groups.folder.list.map(f => basename(f.name)).sort(), ["MyGame", "gone"]);
  } finally {
    rmSync(home, { recursive: true, force: true });
  }
});

test("50,000 answers are added up in a moment", () => {
  const { usage } = history(Array.from({ length: 50_000 }, (_, i) => [NOW - (50_000 - i) * HOUR / 6, `p${i % 23}`, `chat-${i % 900}`, "chat", `m${i % 9}`, i % 5000, i % 90_000, i % 700, `s${i % 5}`]));
  usage({ span: "all", now: NOW });
  const start = performance.now(), { total } = usage({ span: "all", now: NOW });
  assert.equal(total.answers, 50_000);
  assert.ok(performance.now() - start < 1000, `${performance.now() - start} ms`);
  console.log(`50,000 answers in ${Math.round(performance.now() - start)} ms`);
});
