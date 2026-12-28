// node --test src/idalog/ida.test.mjs
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { once } from "node:events";
import { appendFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { test } from "node:test";
import { changes, ida, listed, offset, sortOf } from "./ida.mjs";

const read = (tool, input, reply = "", failed = false) => changes({ tool, input: { database: "db-1", ...input }, reply: typeof reply === "string" ? reply : JSON.stringify(reply), failed }).map(({ kind, ea, new: now, ok, why }) => [kind, ea, now, ok, ...(why ? [why] : [])]);

test("a call is read place by place, by the names of its parameters", () => {
  const batch = { func: [{ addr: "0x10", name: "Start" }, { func_addr: 0x140001000, new_name: "Stop" }], local: { func_addr: "0x10", old: "v5", new: "health" }, stop_on_error: true };
  assert.deepEqual(read("rename", { batch }), [["func", "0x10", "Start", 1], ["func", "0x140001000", "Stop", 1], ["local", "0x10", "v5 → health", 1]]);
  assert.deepEqual(read("set_comments", { items: [{ addr: "0x10", comment: "Lowers health" }] }), [["", "0x10", "Lowers health", 1]]);
  assert.deepEqual(read("set_type", { edits: [{ kind: "function", addr: "0x10", signature: "int f(int a)" }, { addr: "0x20", variable: "v1", ty: "int" }, "0x30: char *" ] }), [["function", "0x10", "int f(int a)", 1], ["", "0x20", "variable: v1, ty: int", 1], ["", "0x30", "char *", 1]]);
  assert.deepEqual(read("declare_type", { decls: "struct A { int b; };" }), [["", "", "struct A { int b; };", 1]]);
  assert.deepEqual(read("patch", { patches: [{ addr: "0x10", data: "90 90" }] }), [["", "0x10", "90 90", 1]]);
  assert.deepEqual(read("define_func", { items: { addr: "0x10", end: "0x40" } }), [["", "0x10", "end: 0x40", 1]]);
  assert.deepEqual(read("add_bookmark", { addr: "0x10", name: "Look here" }), [["", "0x10", "Look here", 1]]);
  assert.deepEqual(read("idb_save", {}), [["", "", "", 1]]);
});

test("what cannot be read is shown as it came, and a trial is no change", () => {
  assert.deepEqual(read("something_new", { how: { deep: { much: 3 } }, mode: "fast" }), [["", "", '{"how":{"deep":{"much":3}},"mode":"fast"}', 1]]);
  assert.deepEqual(changes({ tool: "rename", input: '{"database":"x","batch":{"func":[{"ad', reply: "", failed: false }).map(c => [c.new, c.ok]), [['{"database":"x","batch":{"func":[{"ad', null]]);
  assert.deepEqual(read("rename", { batch: { func: [{ addr: "0x10", name: "A" }], dry_run: true } }), []);
  for (const input of [null, 5, [], [[[]]], { batch: null }, { batch: [null, 3, "x"] }]) assert.ok(Array.isArray(changes({ tool: "rename", input, reply: "[", failed: false })));
});

test("what the tool says about each place counts", () => {
  const two = { items: [{ addr: "0x10", comment: "a" }, { addr: "0x20", comment: "b" }] };
  assert.deepEqual(read("set_comments", two, [{ addr: "0x10" }, { addr: "0x20", error: "Not mapped" }]).map(c => c.slice(3)), [[1], [0, "Not mapped"]]);
  // Some servers give each part of a list by itself.
  assert.deepEqual(read("set_comments", two, '{"addr":"0x10","error":"No"}\n{"addr":"0x20"}').map(c => c.slice(3)), [[0, "No"], [1]]);
  assert.deepEqual(read("set_comments", two, "", true).map(c => c[3]), [0, 0]);
  assert.deepEqual(read("set_comments", two, { error: "No such database" }).map(c => c[4]), ["No such database", "No such database"]);
  assert.deepEqual(read("set_comments", two, [{ error: { code: 5, message: "Locked" } }, { error: true }]).map(c => c.slice(3)), [[0, "Locked"], [0, "The tool says that it did not work."]]);
  assert.deepEqual(read("set_comments", two, [{ error: null }, { error: [] }]).map(c => c[3]), [1, 1]);
  const batch = { func: [{ addr: "0x10", name: "A" }, { addr: "0x20", name: "B" }, { addr: "0x30", name: "C" }], data: [{ addr: "0x40", name: "D" }] };
  assert.deepEqual(read("rename", { batch }, { func: [{}, { error: "Taken" }], data: [{}], summary: { failed: 1 } }).map(c => c[3]), [1, 0, null, 1]);
  assert.deepEqual(read("rename", { batch }, { summary: { failed: 1 } }).map(c => c[3]), [null, null, null, null]);
});

test("nobody knows what a call without an answer did", () => {
  const lost = (tool, input) => changes({ tool, input, reply: "Operation aborted", failed: false, lost: true }).map(c => [c.ok, c.why]), none = [null, "IDA gave no answer. Operation aborted"];
  assert.deepEqual([lost("rename", { batch: { func: [{ addr: "1", name: "a" }] } }), lost("idb_save", {}), lost("py_eval", { code: "1" }), lost("rename", "{")], [[none], [none], [none], [none]]);
});

test("a script may have changed anything", () => {
  assert.deepEqual(read("py_eval", { code: "idc.set_name(1, 'a')" }), [["", "", "", null]]);
  assert.deepEqual(read("py_exec_file", { file_path: "a.py" }, "", true), [["", "", "", 0]]);
  assert.deepEqual(["rename", "append_comments", "set_type", "patch_asm", "py_eval", "idb_save"].map(sortOf), ["names", "comments", "types", "bytes", "scripts", "other"]);
});

test("a call with very many places is not listed to its end", () => {
  const found = read("rename", { batch: { func: Array.from({ length: 5003 }, (_, i) => ({ addr: `0x${i.toString(16)}`, name: `f${i}` })) } });
  assert.deepEqual([found.length, found.at(-1)[2]], [5001, "3 more places, which are not listed"]);
});

const PATH = ["D:", "games", "Game.exe.i64"].join("\\");
test("the list of databases says which file one is", () => {
  assert.deepEqual(listed(JSON.stringify({ databases: [{ id: "DB-1", path: PATH, imagebase: "0x140000000" }, { id: 7, input_file: "b.dll" }, { id: "x" }] })), [{ db: "db-1", file: PATH, base: "0x140000000" }, { db: "7", file: "b.dll", base: "" }]);
  assert.deepEqual([listed("nothing"), listed("null"), listed("[[{}]]")], [[], [], []]);
  assert.deepEqual([offset("0x1401A2B30", "0x140000000"), offset("0x10", "0x140000000"), offset("main", "0x1"), offset("0x10", "0x0")], ["0x1A2B30", "", "", ""]);
});

function log() {
  const folder = mkdtempSync(join(tmpdir(), "luma-ida-")), db = new DatabaseSync(":memory:"), [all, one, run] = ["all", "get", "run"].map(how => (sql, ...args) => db.prepare(sql)[how](...args));
  db.exec("CREATE TABLE turns(id INTEGER PRIMARY KEY, project TEXT, chat TEXT, ts INTEGER, prompt TEXT)");
  const it = ida({ db, all, one, run, redact: text => String(text ?? "").replaceAll("KEY", "***"), projectOf: cwd => cwd.toLowerCase() });
  let n = 0;
  const line = (more = {}) => ({ id: `call-${++n}`, at: n * 1000, chat: "a", cwd: "Work", agent: "", model: "vendor/one", server: "ida", db: "DB-1", tool: "rename", input: { batch: { func: [{ addr: `0x${n}0`, name: `name${n}` }] } }, failed: false, reply: "{}", ...more });
  const write = (...lines) => appendFileSync(join(folder, "changes.jsonl"), lines.map(one => `\n${typeof one === "string" ? one : JSON.stringify(one)}\n`).join(""));
  const take = keys => it.ops.ida_take({ folder, keys }).changes + it.ops.ida_take({ folder, keys }).changes;
  const list = (more = {}) => it.ops.ida_changes({ cwd: "Work", ...more });
  return { ...it, folder, all, run, line, write, take, list, end: () => rmSync(folder, { recursive: true, force: true }) };
}

test("lines are taken in once, and half a line is left out", () => {
  const l = log(), one = l.line(), two = l.line({ tool: "py_eval", input: { database: "DB-1", code: "print(KEY)" }, reply: "KEY" });
  l.write(one, two, '{"id":"half","tool":"ren');
  assert.equal(l.take(), 2);
  assert.ok(!existsSync(join(l.folder, "changes.jsonl")) && !existsSync(join(l.folder, "taken.jsonl")));
  // The window ended before it could take the file away.
  writeFileSync(join(l.folder, "taken.jsonl"), `${JSON.stringify(one)}\n${JSON.stringify(l.line())}`);
  assert.equal(l.take(), 1);
  const { list, total, counts } = l.list();
  assert.deepEqual([total, counts, list.map(c => c.new)], [3, { names: 2, scripts: 1, "": 3, failed: 0 }, ["name3", "", "name1"]]);
  const script = l.ops.ida_change({ cwd: "Work", change: list[1].id });
  assert.deepEqual([script.code, script.reply, script.ok], ["print(***)", "***", null]);
  l.end();
});

test("a search knows the capitals of every language, and takes signs as they are", () => {
  const l = log(), named = name => l.line({ input: { batch: { func: [{ addr: "0x10", name }] } } });
  l.write(named("Übergang"), named("Счёт"), named("read_file"), named("readXfile"));
  l.take();
  const found = query => l.list({ query }).list.map(c => c.new);
  assert.deepEqual(["übergang", "ÜBERGANG", "счёт", "СЧЁТ", "D_F"].map(found), [["Übergang"], ["Übergang"], ["Счёт"], ["Счёт"], ["read_file"]]);
  l.end();
});

test("a line that somebody else wrote there does no harm", () => {
  const l = log();
  l.write("null", "[]", "7", { id: 1, tool: 2 }, { id: "x", tool: "rename", input: { batch: 5 }, at: "soon", chat: { a: 1 }, reply: { b: 2 }, model: 9 }, { lists: "{" }, l.line({ at: 1e300, cwd: null, db: undefined }));
  assert.equal(l.take(), 2);
  l.end();
});

test("a line that cannot be read holds up no other", () => {
  const l = log(), deep = JSON.stringify(l.line({ input: "HERE" })).replace('"HERE"', `${'{"a":'.repeat(6000)}1${"}".repeat(6000)}`);
  l.write(deep, l.line({ chat: "constructor" }), l.line());
  assert.equal(l.take(), 3);
  assert.deepEqual(l.list().list.map(c => [c.chat, c.new, c.ok]), [["a", "name3", 1], ["constructor", "name2", 1], ["a", "", null]]);
  l.end();
});

test("what was taken in counts, also while something else has the file open", async () => {
  const l = log(), file = join(l.folder, "changes.jsonl");
  writeFileSync(join(l.folder, "taken.jsonl"), JSON.stringify(l.line()));
  mkdirSync(file);
  const other = spawn(process.execPath, ["-e", "console.log(1); setTimeout(() => {}, 30_000)"], { cwd: file });
  await once(other.stdout, "data");
  assert.deepEqual(l.ops.ida_take({ folder: l.folder }), { lines: 1, changes: 1 });
  assert.ok(existsSync(file));
  other.kill();
  await once(other, "exit");
  l.end();
});

test("a change knows its chat, its message and its file", () => {
  const l = log();
  l.run("INSERT INTO turns VALUES(1, 'other', 'a', 500, 'Name them'), (2, 'work', 'team/ann', 900, 'Your part')");
  l.write(l.line(), l.line({ chat: "b", agent: "Helper" }), { at: 1, server: "ida", lists: JSON.stringify([{ id: "db-1", path: PATH, base: "0x0" }]) }, l.line({ at: 100, chat: "c", db: "2" }));
  l.take({ b: "team/ann" });
  // The first belongs to the folder where it was asked for.
  assert.deepEqual(l.ops.ida_changes({ cwd: "Other" }).list.map(c => [c.chat, c.file]), [["a", PATH]]);
  const { list, chats, dbs, agents } = l.list();
  assert.deepEqual(list.map(c => [c.chat, c.who, c.file]), [["team/ann", "Helper", PATH], ["c", "", ""]]);
  assert.deepEqual(l.list().files, { "db-1": PATH });
  assert.deepEqual([chats, dbs, agents].map(all => all.map(one => [one.id, one.name, one.n])), [[["team/ann", "Your part", 1], ["c", "", 1]], [["db-1", PATH, 1], ["2", "", 1]], [["Helper|vendor/one", "", 1], ["|vendor/one", "", 1]]]);
  const { said } = l.ops.ida_change({ cwd: "Work", change: list[0].id });
  assert.deepEqual([said.ref, said.chat, said.before], ["turn:2", "team/ann", 0]);
  l.forget(2);
  assert.equal(l.ops.ida_change({ cwd: "Work", change: list[0].id }).said, null);
  l.end();
});

test("the plugin in IDA is asked about each call, and an answer that came too late is no \"no\"", () => {
  const l = log(), late = { failed: true, reply: '{"error":"timed out","note":"No launch"}' }, open = () => l.all("SELECT c.tool, o.began, o.late FROM ida_open o JOIN ida_calls c ON c.id=o.call ORDER BY o.call").map(Object.values);
  l.write(l.line({ from: 900 }), l.line({ from: 0 }), l.line(), l.line({ from: 3000, ...late }), l.line({ from: 4000, tool: "py_eval", input: { code: "a()" }, ...late, reply: "Tool timed out after 60.00s" }), l.line({ from: 5000, failed: true, reply: "No such name" }), l.line({ from: 6000, tool: "py_eval", input: { code: "b()" } }), l.line({ from: "x" }));
  l.take();
  assert.deepEqual(open(), [["rename", 900, 0], ["rename", 3000, 1], ["rename", 5000, 0], ["py_eval", 6000, 0]]);
  assert.deepEqual(l.list().list.map(c => [c.ok, c.why]).slice(2, 5), [[0, ""], [null, "IDA gave no answer. It took too long."], [null, "IDA gave no answer. It took too long."]]);
  l.ops.ida_drop({ cwd: "Work" });
  assert.deepEqual(open(), []);
  l.end();
});

test("what stood there before is beside what was set", () => {
  const l = log(), was = (call, log, kind, at, before, now, state = "done") => l.run("INSERT INTO ida_was(call, log, ts, file, sum, base, kind, at, was, now, state) VALUES(?,?,0,'','','',?,?,?,?,?)", call, log, kind, at, before, now, state);
  l.write(l.line(), l.line(), l.line({ tool: "py_eval", input: { code: "a()" } }), l.line({ tool: "py_eval", input: { code: "b()" } }));
  l.take();
  was(1, 1, "cmt", "0x10", "", "x"); was(1, 1, "rfcmt", "0x10", "Old", "x"); was(2, 2, "name", "0x20", "Kept", "name2", "no");
  for (let i = 0; i < 230; i++) was(3, null, "name", `0x${i}`, "", `f${i}`, "maybe");
  was(3, null, "", "", null, "12", "seen"); was(4, null, "", "", null, "0", "seen");
  const { list } = l.list(), [none, script, no, one] = list.map(c => l.ops.ida_change({ cwd: "Work", change: c.id }));
  assert.deepEqual(list.map(c => c.before), [null, null, null, "Old"]);
  assert.deepEqual([one.was.map(w => [w.kind, w.was, w.maybe]), one.more, one.none], [[["cmt", "", false], ["rfcmt", "Old", false]], 0, false]);
  assert.deepEqual([no.was, no.none], [[], false]);
  assert.deepEqual([script.was.length, script.was[0].maybe, script.more, script.none], [200, true, 42, false]);
  assert.deepEqual([none.was, none.more, none.none], [[], 0, true]);
  l.end();
});

test("the page is asked by database, chat, agent, sort, time and words", () => {
  const l = log(), found = more => l.list(more).list.map(c => c.new);
  l.write(l.line(), l.line({ chat: "b", db: "db-2" }), l.line({ model: "maker/two", tool: "set_comments", input: { items: [{ addr: "0x10", comment: "100% sure" }] } }), l.line({ failed: true }));
  l.take();
  assert.deepEqual(found(), ["name4", "100% sure", "name2", "name1"]);
  assert.deepEqual([found({ db: "db-2" }), found({ chat: "b" }), found({ agent: "|maker/two" }), found({ sort: "comments" }), found({ sort: "failed" }), found({ since: 3500 })], [["name2"], ["name2"], ["100% sure"], ["100% sure"], ["name4"], ["name4"]]);
  assert.deepEqual([found({ query: "0X10" }), found({ query: "rename name" }), found({ query: "0%" }), found({ query: "_" })], [["100% sure", "name1"], ["name4", "name2", "name1"], ["100% sure"], ["100% sure"]]);
  assert.deepEqual(l.list({ sort: "names", most: 1 }).counts, { names: 3, comments: 1, "": 4, failed: 1 });
  // What the same place was called before.
  const again = l.list({ query: "sure" }).list[0];
  assert.deepEqual(l.ops.ida_change({ cwd: "Work", change: again.id }).others.map(o => o.new), ["name1"]);
  // A phone asks with the folder that is open.
  assert.deepEqual([l.ops.ida_change({ cwd: "Else", change: again.id }), l.ops.ida_change({ change: again.id }).id], [null, again.id]);
  assert.deepEqual([l.ops.ida_count({ chat: "a", db: "DB-1" }), l.ops.ida_count({ chat: "z", db: "DB-1" })], [3, 0]);
  l.end();
});

test("a table has what the page shows, and the list can be emptied", () => {
  const l = log(), file = join(l.folder, "out.csv"), home = ["C:", "Users", "x", "a.i64"].join("\\");
  l.write({ lists: JSON.stringify([{ id: "db-1", path: home, base: "0x0" }]) }, l.line({ input: { items: [{ addr: "0x10", comment: "=1+1" }] }, tool: "set_comments" }), l.line({ tool: "py_eval", input: { code: "a()" } }), l.line({ cwd: "Else" }));
  l.take();
  assert.deepEqual(l.ops.ida_export({ cwd: "Work", file, titles: { a: "My chat" } }), { saved: 2 });
  const [head, one, two] = readFileSync(file, "utf8").split("\r\n");
  assert.ok(head.startsWith("\u{feff}time,database,tool,kind,address,offset,set_to,worked"));
  assert.equal(one, "1970-01-01T00:00:01.000Z,~\\a.i64,set_comments,,0x10,,'=1+1,yes,,My chat,,vendor/one,");
  assert.ok(two.includes('"ran a script, changes unknown",unknown'));
  l.ops.ida_drop({ cwd: "Work" });
  assert.deepEqual([l.list().total, l.ops.ida_changes({ cwd: "Else" }).total], [0, 1]);
  l.end();
});
