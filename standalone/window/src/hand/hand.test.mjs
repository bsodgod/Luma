// node --test src/hand/hand.test.mjs
import assert from "node:assert/strict";
import fs, { mkdirSync, mkdtempSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { syncBuiltinESMExports } from "node:module";
import { tmpdir, uptime } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { test } from "node:test";
import { ida } from "../idalog/ida.mjs";
import { chain, hand, joined, sameFile } from "./hand.mjs";

const FILE = "D:\\work\\demo.exe.i64", SUM = "3f2a9c01b7de";

/** A history with the two parts, in a folder of its own. "KEY" is a key here. */
function book() {
  const folder = mkdtempSync(join(tmpdir(), "luma-hand-")), db = new DatabaseSync(join(folder, "history.db"));
  const all = (sql, ...of) => db.prepare(sql).all(...of), one = (sql, ...of) => db.prepare(sql).get(...of), run = (sql, ...of) => db.prepare(sql).run(...of);
  db.exec("CREATE TABLE turns(id INTEGER PRIMARY KEY, project TEXT, chat TEXT, ts INTEGER, prompt TEXT)");
  db.exec("CREATE TABLE findings(id INTEGER PRIMARY KEY, name TEXT, claim TEXT, kind TEXT, status TEXT, doubt TEXT, program TEXT, build TEXT, rva TEXT, base_known INTEGER)");
  const tools = { db, all, one, run, redact: text => String(text ?? "").replaceAll("KEY", "***"), projectOf: cwd => cwd.toLowerCase() };
  const log = ida(tools), it = hand({ ...tools, file: join(folder, "history.db"), where: log.where });
  /** What an agent did, as the guard writes it down. */
  let n = 0;
  const agent = (more = {}) => {
    writeFileSync(join(folder, "changes.jsonl"), `${JSON.stringify({ id: `call-${++n}`, at: n * 1000, chat: "a", cwd: "Work", agent: "", model: "vendor/one", server: "ida", db: "DB-1", tool: "rename", input: {}, failed: false, reply: "{}", ...more })}\n`);
    for (const _ of [1, 2]) log.ops.ida_take({ folder });
  };
  const plan = (go, places, more = {}) => it.ops.hand_plan({ cwd: "Work", go, tool: "put into IDA", database: FILE, sum: SUM, base: "0x140000000", places, ...more });
  const list = (more = {}) => log.ops.ida_changes({ cwd: "Work", ...more });
  /** An agent's hold on a database, as the guard writes it down. */
  const holds = (name, who) => {
    mkdirSync(join(folder, "ida"), { recursive: true });
    writeFileSync(join(folder, "ida", `${name}.1.lock`), JSON.stringify({ id: "x", pid: process.ppid, up: uptime(), chat: "a", agent: "", ...who }));
  };
  return { ...it.ops, folder, db, all, run, agent, plan, list, holds, one: change => log.ops.ida_change({ cwd: "Work", change }), drop: () => log.ops.ida_drop({ cwd: "Work" }), end: () => { db.close(); rmSync(folder, { recursive: true, force: true }); } };
}
const name = (ea, was, set) => ({ kind: "name", ea, was, new: set }), note = (ea, was, set) => ({ kind: "rfcmt", ea, was, new: set });
const free = b => readdirSync(join(b.folder, "ida")).length === 1 && b.hand_agents({ database: FILE }) === null;

test("what goes into IDA is written down first, and is on the page", () => {
  const b = book(), { ids } = b.plan("one", [name("0x140001000", "", "Update"), note("0x140001000", "", "Runs once a frame."), name("0x140002000", "auto aHello", "Greeting")]);
  assert.equal(ids.length, 3);
  assert.deepEqual(b.list().list.map(c => [c.chat, c.who, c.tool, c.sort, c.ea, c.new, c.ok]).sort(), [
    ["you", "You", "put into IDA", "comments", "0x140001000", "Runs once a frame.", null],
    ["you", "You", "put into IDA", "names", "0x140001000", "Update", null],
    ["you", "You", "put into IDA", "names", "0x140002000", "Greeting", null],
  ]);
  assert.deepEqual(b.hand_open().map(o => [o.go, o.database, o.sum, o.base, o.places.length]), [["one", FILE, SUM, "0x140000000", 3]]);
  assert.deepEqual(b.hand_open()[0].places[2], { id: ids[2], kind: "name", ea: "0x140002000", was: "auto aHello", new: "Greeting" });
  // Two at once would mix.
  assert.throws(() => b.plan("two", []), /already/);
  b.hand_done({ marks: [[ids[0], "done", "Update", ""], [ids[1], "no", "", "Something else stands there now."]] });
  b.hand_done({ marks: [[ids[2], "done", "Greeting_0", "IDA made Greeting_0 of it."]], end: true });
  assert.deepEqual(b.list().list.map(c => [c.new, c.ok, c.why]).sort(), [["Greeting", 1, "IDA made Greeting_0 of it."], ["Runs once a frame.", 0, "Something else stands there now."], ["Update", 1, ""]]);
  const said = b.hand_said({ go: "one" });
  assert.deepEqual([said.names, said.comments, said.open, said.left.map(l => [l.kind, l.ea, l.done])], [2, 0, 0, [["comments", "0x140001000", false], ["names", "0x140002000", true]]]);
  // A word that comes late changes nothing.
  b.hand_done({ marks: [[ids[1], "done", "x", ""]] });
  assert.deepEqual([b.hand_open(), b.hand_said({ go: "one" }).comments], [[], 0]);
  assert.ok(free(b));
  b.end();
});

test("it comes back in the other order, as it was", () => {
  const b = book(), first = b.plan("one", [name("0x10", "", "A"), note("0x10", "Old. ", "New.")]);
  b.hand_done({ marks: [[first.ids[0], "done", "A_0", ""], [first.ids[1], "done", "New.", ""]], end: true });
  const second = b.plan("two", [name("0x10", "A_0", "B"), name("0x20", "", "C"), name("0x30", "", "D")]);
  b.hand_done({ marks: [[second.ids[0], "done", "B", ""], [second.ids[1], "no", "", "x"], [second.ids[2], "no", "", "It was not written."]], end: true });
  assert.deepEqual([b.hand_said({ go: "two" })].map(s => [s.names, s.rest, s.left.length]), [[1, 1, 1]]);
  const go = go => b.hand_go({ go }).map(p => ({ ...p }));
  assert.deepEqual(go("two"), [{ kind: "name", ea: "0x10", was: "B", new: "A_0" }]);
  // Letter by letter, also the space at the end.
  assert.deepEqual(go("one"), [{ kind: "rfcmt", ea: "0x10", was: "New.", new: "Old. " }, { kind: "name", ea: "0x10", was: "A_0", new: "" }]);
  b.end();
});

test("a place with a key is left out, and the key is not kept", () => {
  const b = book(), { ids } = b.plan("one", [note("0x10", "The KEY is here", "Runs."), note("0x20", "", "Sends KEY"), name("0x20", "", "Send")]);
  assert.deepEqual(ids.map(id => id === null), [true, true, false]);
  assert.ok(!JSON.stringify([b.all("SELECT * FROM ida_was"), b.all("SELECT * FROM ida_log")]).includes("KEY"));
  b.hand_done({ marks: [[ids[2], "done", "Send", ""]], end: true });
  assert.deepEqual([b.hand_said({ go: "one" }).left.map(l => l.why), b.hand_go({ go: "one" }).length], [Array(2).fill("It looks like it holds a key, so it was left out."), 1]);
  b.end();
});

test("it is known who gave a name, whatever the folder and the name of the database", () => {
  const b = book(), rename = func => ({ input: { batch: { func } } });
  b.agent({ lists: JSON.stringify([{ id: "db-1", path: FILE, base: "0x0" }, { id: "db-2", path: "D:\\other\\demo.exe.i64", base: "0x0" }]) });
  b.agent({ cwd: "Else", ...rename([{ addr: "0x140001000", name: "ByAgent" }]) });
  b.agent({ db: "DB-2", ...rename([{ addr: "0x140001000", name: "Elsewhere" }]) });
  b.agent({ ...rename([{ addr: "0x140004000", name: "Failed" }]), failed: true });
  b.agent({ input: { batch: { local: { func_addr: "0x140001000", old: "v5", new: "credit" } } } });
  b.agent({ input: { batch: { data: [{ old: "dword_140005000", new: "g_count" }] } } });
  b.agent({ tool: "set_comments", input: { items: [{ addr: "0x140001000", comment: "Lowers credit" }] } });
  const { ids } = b.plan("one", [name("0x140003000", "", "ByYou"), name("0x140006000", "", "Later")]);
  b.hand_done({ marks: [[ids[0], "done", "ByYou_0", ""]], end: true });
  const { names, comments } = b.hand_known({ database: "d:/WORK/demo.exe.idb" });
  assert.deepEqual(names, { ByAgent: { by: "agent", ea: "0x140001000" }, g_count: { by: "agent", ea: "" }, ByYou_0: { by: "you", ea: "0x140003000" } });
  assert.deepEqual(comments, { "0x140001000": { by: "agent", text: "Lowers credit" } });
  // An agent that sets once more what stands there has not given it.
  b.agent({ ...rename([{ addr: "0x140003000", name: "ByYou_0" }]) });
  b.agent({ input: { batch: { data: [{ old: "Other", new: "ByYou_0" }] } } });
  assert.equal(b.hand_known({ database: FILE }).names.ByYou_0.by, "you");
  // What was put back belongs to whoever gave it first.
  const back = b.plan("two", [name("0x140001000", "Put", "ByAgent")], { tool: "undo" });
  b.hand_done({ marks: [[back.ids[0], "done", "ByAgent", ""]], end: true });
  assert.equal(b.hand_known({ database: FILE }).names.ByAgent.by, "agent");
  b.end();
});

test("an agent that changes this database, or perhaps this one, comes first", () => {
  const b = book(), mine = "0123456789abcdef";
  b.agent({ lists: JSON.stringify([{ id: "db-1", path: FILE, base: "0x0" }, { id: "db-2", path: "D:\\other.i64", base: "0x0" }]) });
  b.holds(mine, { db: "db-2" });
  assert.equal(b.hand_agents({ database: FILE }), null);
  b.holds(mine, { db: "db-1", agent: "Helper" });
  assert.deepEqual(b.hand_agents({ database: FILE }), { chat: "a", agent: "Helper", db: "db-1", known: true });
  assert.deepEqual([b.plan("one", [name("0x10", "", "A")]), b.hand_open()], [{ held: true }, []]);
  b.holds(mine, { db: "gui-7" });
  assert.equal(b.hand_agents({ database: FILE }).known, false);
  assert.deepEqual(b.plan("one", [name("0x10", "", "A")]), { held: true });
  b.holds(mine, { free: true });
  const { ids } = b.plan("one", [name("0x10", "", "A")]);
  b.hand_done({ marks: [[ids[0], "no", "", "x"]], end: true });
  b.end();
});

test("the turn ends also when nothing could be written down", () => {
  const b = book();
  assert.throws(() => b.plan("one", [name(null, "", "A")]));
  assert.deepEqual([free(b), b.hand_open(), b.all("SELECT * FROM ida_calls")], [true, [], []]);
  const { ids } = b.plan("two", [name("0x10", "", "A")]);
  assert.equal(ids.length, 1);
  b.end();
});

test("a full disk keeps nobody away from IDA", () => {
  const b = book(), long = Array.from({ length: 2000 }, (_, i) => note(`0x${(i + 16).toString(16)}`, "", "x".repeat(300)));
  const room = n => b.db.exec(`PRAGMA max_page_count = ${n}`), full = () => room(b.all("PRAGMA page_count")[0].page_count + 3);
  full();
  // SQLite goes back by itself then, and the person reads why and not that.
  assert.throws(() => b.plan("one", long), /full/);
  assert.deepEqual([free(b), b.hand_open()], [true, []]);
  room(1_000_000);
  const { ids } = b.plan("two", long);
  full();
  assert.throws(() => b.hand_done({ marks: ids.map(id => [id, "done", "y".repeat(3000), ""]) }), /full/);
  // They are in IDA, and what came of them is still open.
  assert.equal(b.hand_open()[0].places.length, 2000);
  assert.throws(() => b.hand_done({ marks: ids.map(id => [id, "no", "", "z".repeat(300)]), end: true }), /full/);
  assert.ok(free(b));
  room(1_000_000);
  b.hand_done({ marks: ids.map(id => [id, "done", "x", ""]) });
  assert.deepEqual([free(b), b.plan("three", [name("0x10", "", "A")]).ids.length], [true, 1]);
  b.end();
});

test("the turn ends also where nothing can be written any more", () => {
  const b = book(), { ids } = b.plan("one", [name("0x10", "", "A")]), { writeFileSync } = fs;
  fs.writeFileSync = () => { throw new Error("The disk is full"); };
  syncBuiltinESMExports();
  try {
    b.hand_done({ marks: [[ids[0], "done", "A", ""]] });
    assert.equal(readdirSync(join(b.folder, "ida")).length, 1);
    b.hand_done({ marks: [], end: true });
  } finally { fs.writeFileSync = writeFileSync; syncBuiltinESMExports(); }
  assert.deepEqual([readdirSync(join(b.folder, "ida")), b.hand_said({ go: "one" }).names], [[], 1]);
  assert.equal(b.plan("two", [name("0x10", "A", "B")]).ids.length, 1);
  b.end();
});

test("emptied is emptied", () => {
  const b = book(), { ids } = b.plan("one", [name("0x10", "", "A")]);
  b.hand_done({ marks: [[ids[0], "done", "A", ""]], end: true });
  b.drop();
  assert.deepEqual([b.all("SELECT * FROM ida_was"), b.all("SELECT * FROM ida_log"), b.all("SELECT * FROM ida_calls"), b.hand_go({ go: "one" })], [[], [], [], []]);
  b.end();
});

// What the plugin in IDA says of a change.
const seen = (kind, at, was, now, more = {}) => ({ t: 50, turn: 1, person: false, func: true, end: "", kind, at, was, now, ...more });
const call = (sort, tool, more = {}) => ({ sort, tool, began: 0, ts: 100, ...more });
const ids = all => all.map(it => [it.at, it.log, it.state]);

test("a name counts by itself, so an address inside the function and an old name do as well", () => {
  const rows = [{ id: 1, kind: "func", ea: "0x140001250", new: "New" }, { id: 2, kind: "data", ea: "", new: "dword_1 → Speed" }, { id: 3, kind: "local", ea: "0x140001250", new: "v5 → credit" }];
  const all = [seen("name", "0x140001200", "", "New"), seen("name", "0x140009000", "auto aX", "Speed"), seen("name", "0x140003000", "", "ByHand"), seen("name", "0x140004000", "", "New", { person: true }), seen("name", "0x140005000", "", "credit")];
  assert.deepEqual(ids(joined(call("names", "rename"), rows, all)), [["0x140001200", 1, "done"], ["0x140009000", 2, "done"]]);
});

test("a comment at a function's start is two in IDA, and one the tool called failed counts too", () => {
  const rows = [{ id: 3, kind: "", ea: "0x140001000", new: "does it" }, { id: 4, kind: "", ea: "0x140001010", new: "x", ok: 0 }];
  assert.deepEqual(ids(joined(call("comments", "set_comments"), rows, [seen("cmt", "0x140001000", "", "does it"), seen("rfcmt", "0x140001000", "", "does it"), seen("cmt", "0x140001010", "", "x"), seen("cmt", "0x140001020", "", "y")])), [["0x140001000", 3, "done"], ["0x140001000", 3, "done"], ["0x140001010", 4, "done"]]);
  assert.deepEqual(ids(joined(call("comments", "append_comments"), [{ id: 5, kind: "", ea: "0x140001010", new: "more" }], [seen("cmt", "0x140001010", "old", "old\nmore")])), [["0x140001010", 5, "done"]]);
  const long = "word ".repeat(2000);
  assert.deepEqual(ids(joined(call("comments", "set_comments"), [{ id: 6, kind: "", ea: "0x10", new: `${long.slice(0, 4000).trimEnd()}…` }], [seen("cmt", "0x10", "", long)])), [["0x10", 6, "done"]]);
});

test("two comments of the same words go to their own lines, and one at a place given by name is found by its words", () => {
  const rows = [{ id: 1, kind: "", ea: "0x140001010", new: "x" }, { id: 2, kind: "", ea: "0x140001020", new: "x" }, { id: 3, kind: "", ea: "main+0x10", new: "y → z" }];
  assert.deepEqual(ids(joined(call("comments", "set_comments"), rows, [seen("cmt", "0x140001020", "", "x"), seen("cmt", "0x140001010", "", "x"), seen("cmt", "0x140005010", "", "y → z"), seen("cmt", "0x140001030", "", "x")])), [["0x140001020", 2, "done"], ["0x140001010", 1, "done"], ["0x140005010", 3, "done"]]);
});

test("bytes by their run, a declaration by its function, also from an address inside it", () => {
  assert.deepEqual(ids(joined(call("bytes", "patch"), [{ id: 6, kind: "", ea: "0x140001002", new: "cc" }], [seen("bytes", "0x140001000", "90909090", "9090cccc"), seen("bytes", "0x140002000", "90", "cc")])), [["0x140001000", 6, "done"]]);
  assert.deepEqual(ids(joined(call("types", "set_type"), [{ id: 8, kind: "function", ea: "0x140001050", new: "int f()" }], [seen("type", "0x140001000", "", "int()", { end: "0x140001100" }), seen("type", "0x140002000", "", "int()", { end: "0x140002100" })])), [["0x140001000", 8, "done"]]);
});

test("all in a script's time is its, unless something else ran then or it was late", () => {
  const two = [seen("name", "0x1", "", "A"), seen("cmt", "0x2", "", "b"), seen("name", "0x3", "", "C", { person: true }), seen("name", "0x4", "", "D", { t: 101 })];
  assert.deepEqual(ids(joined(call("scripts", "py_eval"), [], two)), [["0x1", null, "done"], ["0x2", null, "done"]]);
  assert.deepEqual(ids(joined(call("scripts", "py_eval"), [], [...two, seen("name", "0x5", "", "E", { turn: 2 })])).map(it => it[2]), ["maybe", "maybe", "maybe"]);
  assert.deepEqual(joined(call("scripts", "py_eval", { late: true }), [], two), []);
});

test("a place goes back to what stood there before the first of them", () => {
  const all = [{ who: "a", was: "Mine", now: "A1" }, { who: "a", was: "A1", now: "A2" }], a = it => it.who === "a", b = { who: "b", was: "A2", now: "B" };
  assert.deepEqual(chain(all, a), { now: "A2", back: "Mine", later: null, over: false });
  assert.deepEqual(chain([...all, b], a), { now: "A2", back: "Mine", later: b, over: false });
  assert.equal(chain([...all, b, { who: "a", was: "B", now: "A3" }], a).back, "B");
  // Somebody unknown was there between them.
  assert.deepEqual(chain([all[0], { who: "a", was: "Hand", now: "A2" }], a), { now: "A2", back: "Hand", later: null, over: true });
  assert.equal(chain([{ who: "a", was: "auto aHello", now: "A" }, { who: "a", was: "A", now: "B" }], a).back, "auto aHello");
  assert.equal(chain([{ who: "a", was: "", now: "auto aHello" }, { who: "a", was: "aHello", now: "B" }], a).back, "");
  assert.equal(chain(all, () => false), null);
});

/** Four calls of an agent as `ida-pro-mcp` answers them, then what the plugin saw in their time. */
const LISTS = { lists: JSON.stringify([{ database: "db-1", available: true, idb_path: FILE, credit: { imagebase: "0x140000000" } }]) };
const RENAMED = { input: { batch: { func: [{ addr: "0x140001250", name: "New" }], data: [{ old: "dword_1", new: "Speed" }] } }, reply: JSON.stringify({ func: [{ addr: "0x140001250", old: "sub_140001200", name: "New" }], data: [{ addr: "0x140009000", old: "dword_1", new: "Speed" }], summary: { total: 2, ok: 2, failed: 0 } }) };
const NOTED = { tool: "set_comments", input: { items: [{ addr: "0x140001200", comment: "does it" }, { addr: "0x140001210", comment: "x" }] }, reply: JSON.stringify([{ addr: "0x140001200", ok: true }, { addr: "0x140001210", error: "Failed to set decompiler comment at 0x140001210" }]) };
const TYPED = { tool: "set_type", input: { edits: [{ addr: "0x140001210", kind: "function", signature: "int f(int)" }] }, reply: JSON.stringify([{ edit: { addr: "0x140001210" }, kind: "function", ok: true }]) };
const RAN = { tool: "py_eval", input: { code: "a()" }, reply: JSON.stringify({ result: "", stdout: "", stderr: "Traceback (most recent call last)" }) };
const PLACE = { file: FILE, sum: SUM, base: "0x140000000", since: 0, lost: false };
const back = (b, more = {}) => b.hand_back({ cwd: "Work", ...more }), asked = (b, changes, more = {}) => b.hand_past({ calls: b.hand_wait().map(c => c.id), ...PLACE, changes, ...more });
const sets = it => it.places.map(p => [p.ea, ...p.sets.map(s => `${s.kind}: ${s.was} > ${s.new}`)]);
/** The hours are so late that the wait for a late answer is not over yet. */
const now = Date.now(), at = (from, to) => ({ from: now + from, at: now + to });

test("what the plugin saw goes beside the calls that did it, and what it saw counts more than what the tool said", () => {
  const b = book();
  b.agent(LISTS);
  b.agent({ ...RENAMED, ...at(0, 100) });
  b.agent({ ...NOTED, ...at(200, 300) });
  b.agent({ ...TYPED, ...at(400, 500) });
  b.agent({ ...RAN, ...at(600, 700) });
  b.agent({ ...RAN, ...at(800, 900) });
  assert.deepEqual(b.hand_wait().map(c => [c.began - now, c.ts - now, c.late, c.wide, c.file]), [[0, 100, false, false, FILE], [200, 300, false, false, FILE], [400, 500, false, false, FILE], [600, 700, false, true, FILE], [800, 900, false, true, FILE]]);
  assert.equal(asked(b, [
    seen("name", "0x140001200", "", "New", { t: now + 50 }), seen("name", "0x140009000", "auto dword_1", "Speed", { t: now + 50 }), seen("name", "0x140002000", "", "ByHand", { t: now + 50, person: true }),
    seen("cmt", "0x140001200", "", "does it", { t: now + 250 }), seen("rfcmt", "0x140001200", "Old", "does it", { t: now + 250 }), seen("cmt", "0x140001210", "The KEY", "x", { t: now + 250 }),
    seen("type", "0x140001200", "", "int(int)", { t: now + 450, end: "0x140001300" }),
    seen("name", "0x140003000", "", "ByScript", { t: now + 650 }), seen("type", "0x14000a000", "int", "char", { t: now + 650 }), seen("bytes", "0x140003010", "9090", "cccc", { t: now + 650 }),
  ]), 9);
  assert.deepEqual(b.hand_wait(), []);
  const { list } = b.list();
  assert.deepEqual(list.map(c => [c.sort, c.ok, c.before]), [["scripts", null, null], ["scripts", null, null], ["types", 1, ""], ["comments", 1, "Old"], ["comments", 1, null], ["names", 1, ""], ["names", 1, "auto dword_1"]]);
  assert.match(list[4].why, /^Failed to set/);
  assert.deepEqual([b.one(list[0].id).none, b.one(list[1].id).was.map(w => w.kind)], [true, ["name", "data", "bytes"]]);
  assert.ok(!JSON.stringify(b.all("SELECT * FROM ida_was")).includes("KEY"));
  const it = back(b);
  assert.deepEqual([it.file, it.sum, it.base, it.unknown, it.cut, it.files.map(f => f.n)], [FILE, SUM, "0x140000000", 1, 0, [9]]);
  assert.deepEqual(sets(it).sort(), [
    ["0x140001200", "name: New > "], ["0x140001200", "rfcmt: does it > Old", "cmt: does it > "], ["0x140001200", "type: int(int) > "], ["0x140003000", "name: ByScript > "],
    ["0x140003010", "bytes: cccc > 9090"], ["0x140009000", "name: Speed > auto dword_1"], ["0x14000a000", "data: char > int"],
  ].sort());
  b.end();
});

test("what the plugin cannot know is not stored", () => {
  const b = book(), one = more => { b.agent({ input: { batch: { func: [{ addr: "0x10", name: "A" }] } }, ...at(0, 100), ...more }); return b.hand_wait().length; }, change = [seen("name", "0x10", "", "A", { t: now + 50 })];
  // IDA was started after the call began, too much came at once, and nobody could be asked.
  for (const more of [{ since: now + 1 }, { lost: true }]) assert.deepEqual([one(), asked(b, change, more), b.hand_wait().length], [1, 0, 0]);
  assert.deepEqual([one(), asked(b, null), b.hand_wait().length], [1, 0, 0]);
  assert.deepEqual([b.all("SELECT * FROM ida_was"), back(b).unknown, back(b).places], [[], 3, []]);
  b.end();
});

test("a late answer is waited for, for a day", () => {
  const b = book(), late = { input: { batch: { func: [{ addr: "0x10", name: "A" }] } }, failed: true, reply: '{"error":"timed out","note":"No launch, reload or save was attempted"}' };
  b.agent({ ...late, ...at(0, 100) });
  b.agent({ ...late, ...at(-90_000_000, -89_000_000) });
  // The second is older than a day.
  assert.deepEqual(b.hand_wait().map(c => [c.began - now, c.late]), [[0, true]]);
  assert.deepEqual([asked(b, []), asked(b, null), b.hand_wait().length], [0, 0, 1]);
  assert.deepEqual([asked(b, [seen("name", "0x10", "Mine", "A", { t: now + 3000 })]), b.hand_wait().length], [1, 0]);
  assert.deepEqual(b.list().list.map(c => [c.ok, c.before]), [[1, "Mine"], [null, null]]);
  // In an IDA that was started since it does not come any more.
  b.agent({ ...late, ...at(0, 100) });
  assert.deepEqual([asked(b, [], { since: now + 5000 }), b.hand_wait().length], [0, 0]);
  b.end();
});

test("a very long call is kept to 5000 places, and says how many more there were", () => {
  const b = book();
  b.agent({ ...RAN, ...at(0, 100) });
  asked(b, Array.from({ length: 5003 }, (_, i) => seen("name", `0x${(i + 16).toString(16)}`, "", `f${i}`, { t: now + 50 })));
  const it = b.one(b.list().list[0].id), all = back(b);
  assert.deepEqual([it.was.length, it.more, all.places.length, all.unknown], [200, 4803, 5000, 0]);
  b.end();
});

/** An agent's rename that the plugin saw. */
function named(b, ea, was, set, from, more = {}, place = {}) {
  b.agent({ input: { batch: { func: [{ addr: ea, name: set }] } }, ...at(from, from + 10), ...more });
  asked(b, [seen("name", ea, was, set, { t: now + from + 5 })], place);
}

test("a row, a chat, an agent, a time or one and all after it are taken back", () => {
  const b = book();
  named(b, "0x10", "Mine", "A1", 0);
  named(b, "0x20", "", "A2", 100, { agent: "Helper" });
  named(b, "0x10", "A1", "B1", 200, { chat: "b" });
  named(b, "0x30", "", "B2", 300, { chat: "b", cwd: "Else" });
  const [last, second, first] = b.list().list.map(c => c.id), of = more => sets(back(b, more)).map(s => s.join(" "));
  assert.deepEqual(of({}), ["0x10 name: B1 > Mine", "0x20 name: A2 > "]);
  assert.deepEqual([of({ only: second }), of({ chat: "b" }), of({ agent: "Helper|vendor/one" }), of({ since: now + 150 })], [["0x20 name: A2 > "], ["0x10 name: B1 > A1"], ["0x20 name: A2 > "], ["0x10 name: B1 > A1"]]);
  assert.deepEqual([of({ after: second }), of({ after: first, chat: "a" }), of({ after: last }), of({ after: 999 })], [["0x10 name: B1 > A1", "0x20 name: A2 > "], ["0x20 name: A2 > ", "0x10 name: A1 > Mine"], ["0x10 name: B1 > A1"], []]);
  // Who came after it is known, whatever folder that chat was in.
  const later = back(b, { chat: "a" }).places.find(p => p.ea === "0x10").later;
  assert.deepEqual(later, { chat: "b", who: "", now: "B1" });
  named(b, "0x20", "A2", "Else", 400, { chat: "c", cwd: "Else" });
  assert.equal(back(b, { only: second }).places[0].later.chat, "c");
  b.end();
});

test("one database at a time, and never another build in the same file", () => {
  const b = book(), other = "D:\\other\\demo.exe.i64";
  named(b, "0x10", "", "A", 0);
  named(b, "0x20", "", "B", 100, { db: "DB-2" }, { file: other });
  named(b, "0x20", "", "C", 200, { db: "DB-2" }, { file: other });
  named(b, "0x30", "", "D", 300, {}, { sum: "ffffffffffff" });
  const it = back(b);
  assert.deepEqual(it.files.map(f => [f.file, f.sum, f.n]), [[FILE, "ffffffffffff", 1], [other, SUM, 1], [FILE, SUM, 1]]);
  assert.deepEqual([sets(it), sets(back(b, { file: it.files[2].id }))], [[["0x30", "name: D > "]], [["0x10", "name: A > "]]]);
  b.end();
});

test("what is taken back is a change of the person's own, and can be taken back again", () => {
  const b = book(), places = [{ kind: "type", ea: "0x10", was: "int(int)", new: "" }, { kind: "bytes", ea: "0x20", was: "cc", new: "90" }, name("0x10", "A", "Mine"), note("0x10", "x", "")];
  const { ids } = b.plan("back-1", places, { tool: "take back", chat: "back" });
  b.hand_done({ marks: ids.map((id, i) => [id, i ? "done" : "no", places[i].new, i ? "" : "type"]), end: true });
  assert.deepEqual(b.list().list.map(c => [c.chat, c.sort, c.kind, c.new, c.before, c.ok]).sort(), [["back", "bytes", "bytes", "90", "cc", 1], ["back", "comments", "comment", "", "x", 1], ["back", "names", "name", "Mine", "A", 1], ["back", "types", "function", "", null, 0]]);
  const said = b.hand_said({ go: "back-1" });
  assert.deepEqual([said.names, said.comments, said.others, said.places, said.left.map(l => [l.kind, l.ea, l.done])], [1, 1, 1, 3, [["types", "0x10", false]]]);
  assert.deepEqual(sets(back(b, { chat: "back" })).map(s => s.join(" ")).sort(), ["0x10 name: Mine > A", "0x10 rfcmt:  > x", "0x20 bytes: 90 > cc"]);
  assert.equal(b.hand_go({ go: "back-1" }).length, 3);
  b.end();
});

test("findings come in the order that was asked for, with their place as text", () => {
  const b = book(), add = (id, more) => { const f = { id, name: `f${id}`, claim: "Runs.", kind: "function", status: "guess", doubt: "", program: "demo.exe", build: `1.0.4 ${SUM}`, rva: "0000000000001000", base_known: 1, ...more }; b.run(`INSERT INTO findings(${Object.keys(f)}) VALUES(${Object.keys(f).map(() => "?")})`, ...Object.values(f)); };
  add(1); add(2, { kind: "field" }); add(3, { rva: "", doubt: "No", build: "" }); add(4, { rva: "ffffffffffffffff", base_known: 0 });
  assert.deepEqual(b.hand_findings({ ids: [4, 2, 9, 3, 1] }).map(f => [f.name, f.rva, f.base, f.doubt, f.sum]), [["f4", "0xffffffffffffffff", false, false, SUM], ["f2", "", true, false, SUM], ["f3", "", true, true, ""], ["f1", "0x1000", true, false, SUM]]);
  b.end();
});

test("the same file, however it is written", () => {
  assert.deepEqual([["D:\\Demos\\A.i64", "d:/demos/a.idb"], ["D:\\Demos\\A.i64", "D:\\Demos\\B.i64"], ["a.i64", "a.i64"], ["", ""]].map(([a, b]) => sameFile(a, b)), [true, false, false, false]);
});
