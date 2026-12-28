import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import { test } from "node:test";
import { shelf } from "./shelf.mjs";

const DAY = 86_400_000, NOW = 1_800_000_000_000;

function fresh() {
  const db = new DatabaseSync(":memory:");
  db.exec("CREATE TABLE turns(id INTEGER PRIMARY KEY, project TEXT, chat TEXT, ts INTEGER, origin TEXT, model TEXT, prompt TEXT, reply TEXT, tools TEXT)");
  const ask = kind => (text, ...args) => db.prepare(text)[kind](...args);
  const { ops } = shelf({ db, all: ask("all"), one: ask("get"), run: ask("run"), redact: text => String(text).replaceAll("KEY-1", "[secret removed]") });
  const say = (id, chat, prompt) => db.prepare("INSERT INTO turns(id, project, chat, ts, origin, model, prompt) VALUES(?,?,?,?,?,?,?)").run(id, "p", chat, NOW, "chat", "m", prompt);
  const add = (turn, items, more = {}) => ops.shelf_add({ chat: "c1", project: "D:\\work", turn, model: "mock/mock-1", now: NOW, items: items.map((i, n) => ({ call: `call-${turn}-${n}`, made: true, fresh: true, ...i })), ...more });
  return { db, ops, say, add };
}
const picture = (hash, more) => ({ kind: "picture", name: `${hash}.png`, hash: `${hash}.png`, size: 10, ...more });
const names = list => list.items.map(i => i.name);

test("what an answer made comes back under it, and on the shelf the newest is first", () => {
  const { ops, add } = fresh();
  add(1, [picture("a"), { kind: "bars", name: "Tests", columns: ["Part", "n"], rows: [["Chat", "4"]] }]);
  const all = add(2, [{ kind: "file", name: "plan.md", path: "docs\\plan.md" }]);
  assert.deepEqual(all.map(i => [i.name, i.call, i.turn, i.star, i.made]), [["a.png", "call-1-0", 1, false, true], ["Tests", "call-1-1", 1, false, true], ["plan.md", "call-2-0", 2, false, true]]);
  assert.deepEqual([all[1].columns, all[1].rows, all[1].total], [["Part", "n"], [["Chat", "4"]], 1]);
  assert.deepEqual(names(ops.shelf_list({})), ["plan.md", "Tests", "a.png"]);
  assert.deepEqual(["pictures", "tables", "files", "starred"].map(pick => names(ops.shelf_list({ pick })).length), [1, 1, 1, 0]);
  assert.deepEqual(names(ops.shelf_list({ query: "PLAN docs" })), ["plan.md"]);
  assert.deepEqual(names(ops.shelf_list({ query: "%" })), []);
  assert.deepEqual([ops.shelf_list({ query: "zzz" }).total, ops.shelf_of({ chat: "other" }).length], [3, 0]);
});

test("a search knows the capitals of every language, and takes signs as they are", () => {
  const { ops, add } = fresh();
  add(1, ["Übersicht.md", "Отчёт.docx", "100%_done.md", "1000 done.md"].map(name => ({ kind: "file", name, path: name })));
  const found = query => names(ops.shelf_list({ query }));
  assert.deepEqual(["übersicht", "ÜBERSICHT", "отчёт", "ОТЧЁТ"].map(found), [["Übersicht.md"], ["Übersicht.md"], ["Отчёт.docx"], ["Отчёт.docx"]]);
  assert.deepEqual(["0%", "%_d", "DONE"].map(q => found(q).length), [1, 1, 2]);
});

test("a picture that was only looked at is not on the shelf until it gets a star", () => {
  const { ops, add } = fresh();
  const [seen] = add(1, [picture("a", { made: false })]);
  assert.equal(ops.shelf_list({}).total, 0);
  ops.shelf_star({ item: seen.id, on: true });
  assert.deepEqual(names(ops.shelf_list({ pick: "starred" })), ["a.png"]);
  // Made again, it is there once, with its star.
  add(2, [picture("a")]);
  assert.deepEqual(ops.shelf_list({}).items.map(i => [i.name, i.turn, i.star]), [["a.png", 2, true]]);
});

test("a new version takes the place of the old one, with its star", () => {
  const { ops, add } = fresh();
  const [old] = add(1, [{ kind: "file", name: "plan.md", path: "plan.md" }]);
  ops.shelf_star({ item: old.id, on: true });
  add(2, [{ kind: "file", name: "plan.md", path: "plan.md", fresh: false }, { kind: "file", name: "readme.md", path: "readme.md", fresh: false }]);
  const { items } = ops.shelf_list({});
  assert.deepEqual(items.map(i => [i.name, i.turn, i.star]), [["plan.md", 2, true]]);
  // The same file of another folder is another one, and the first answer still has its own.
  add(3, [{ kind: "file", name: "plan.md", path: "plan.md" }], { project: "D:\\other" });
  assert.equal(ops.shelf_list({}).total, 2);
  assert.equal(ops.shelf_of({ chat: "c1" }).length, 3);
});

test("a long table goes along with its first rows, and is whole when it is opened", () => {
  const { ops, add } = fresh();
  const rows = Array.from({ length: 300 }, (_, i) => [String(i), "KEY-1"]);
  const [table, line] = add(1, [{ kind: "table", name: "Long KEY-1", columns: ["a", "b"], rows }, { kind: "line", name: "Line", columns: ["a", "b"], rows }]);
  assert.deepEqual([table.rows.length, table.total, line.rows.length, ops.shelf_read({ item: table.id }).rows.length], [20, 300, 300, 300]);
  assert.deepEqual([table.name, table.rows[0][1]], ["Long [secret removed]", "[secret removed]"]);
  assert.equal(ops.shelf_read({ item: 99 }), null);
});

test("what is forgotten or taken off goes, and its message is found", () => {
  const { db, ops, say, add } = fresh();
  [1, 2, 3].forEach(id => say(id, "c1", id === 2 ? "other" : "draw it"));
  const all = [1, 2, 3].map(id => add(id, [picture(`p${id}`)]).at(-1));
  assert.deepEqual(ops.shelf_place({ item: all[2].id }), { ref: "turn:3", chat: "c1", prompt: "draw it", before: 1, text: "", when: NOW });
  db.exec("DELETE FROM turns WHERE id=2");
  ops.shelf_drop({ item: all[0].id });
  assert.deepEqual(names(ops.shelf_list({})), ["p3.png"]);
  assert.equal(ops.shelf_place({ item: all[1].id }), null);
});

test("what has a star stays when its message is forgotten", () => {
  const { db, ops, say, add } = fresh();
  // As the database of an older Luma has it.
  db.exec("DROP TRIGGER shelf_gone; CREATE TRIGGER shelf_gone AFTER DELETE ON turns BEGIN DELETE FROM shelf WHERE turn=OLD.id; END;");
  const ask = kind => (text, ...args) => db.prepare(text)[kind](...args);
  shelf({ db, all: ask("all"), one: ask("get"), run: ask("run"), redact: String });
  say(1, "c1", "draw it");
  const [loved] = add(1, [picture("loved"), picture("other"), { kind: "table", name: "Table", columns: ["a"], rows: [["1"]] }]);
  ops.shelf_star({ item: loved.id, on: true });
  db.exec("DELETE FROM turns");
  assert.deepEqual(names(ops.shelf_list({})), ["loved.png"]);
  assert.deepEqual(ops.shelf_tidy({ files: ["loved.png", "other.png"].map(name => ({ name, size: 1 })), now: NOW }), ["other.png"]);
});

test("tidying keeps what has a star", () => {
  const { ops, add } = fresh();
  const old = add(1, [picture("old"), picture("loved"), { kind: "table", name: "Old table", columns: ["a"], rows: [["1"]] }], { now: NOW - 31 * DAY });
  ops.shelf_star({ item: old[1].id, on: true });
  add(2, [picture("one", { size: 600 }), picture("two", { size: 600 }), picture("three", { size: 300 })]);
  const files = [["old", 10], ["loved", 500], ["one", 600], ["two", 600], ["three", 300], ["stray", 5]].map(([name, size]) => ({ name: `${name}.png`, size }));
  // The one with a star takes no room from the others. The first of the newest answer goes when they are too much.
  assert.deepEqual(ops.shelf_tidy({ files, now: NOW, room: 1500 }), ["old.png", "stray.png"]);
  assert.deepEqual(ops.shelf_tidy({ files, now: NOW, room: 1400 }), ["old.png", "one.png", "stray.png"]);
  assert.deepEqual(names(ops.shelf_list({})), ["three.png", "two.png", "loved.png"]);
  // Nothing takes away what has a star, however little room there is.
  assert.deepEqual(ops.shelf_tidy({ files: files.slice(1, 2), now: NOW + 100 * DAY, room: 1 }), []);
  assert.deepEqual(names(ops.shelf_list({})), ["loved.png"]);
});

test("a picture with a star stays when a new one gets its file", () => {
  const { ops, add } = fresh();
  const [first] = add(1, [picture("a", { name: "chart.png", path: "out\\chart.png" })]);
  ops.shelf_star({ item: first.id, on: true });
  add(2, [picture("b", { name: "chart.png", path: "out\\chart.png" })]);
  const seen = () => ops.shelf_list({}).items.map(i => [i.hash, i.star]);
  assert.deepEqual(seen(), [["b.png", false], ["a.png", true]]);
  // The next one takes the place of the one without a star.
  add(3, [picture("c", { name: "chart.png", path: "out\\chart.png" })]);
  assert.deepEqual(seen(), [["c.png", false], ["a.png", true]]);
  // The very same picture keeps its star.
  add(4, [picture("a", { name: "chart.png", path: "out\\chart.png" })]);
  assert.deepEqual(seen(), [["a.png", true]]);
});

test("a key that goes over several cells does not break the table", () => {
  const { db } = fresh();
  const ask = kind => (text, ...args) => db.prepare(text)[kind](...args);
  const { ops } = shelf({ db, all: ask("all"), one: ask("get"), run: ask("run"), redact: text => String(text).replace(/BEGIN[\s\S]*?END/g, "[secret removed]") });
  const items = [{ kind: "table", name: "T", call: "c", made: true, fresh: true, columns: ["a", "BEGIN"], rows: [["x", "END"], ["BEGIN 1 END", "BEGIN"], ["END", "y"]] }];
  ops.shelf_add({ chat: "c1", project: "p", turn: 1, model: "m", items });
  assert.deepEqual(ops.shelf_list({}).items[0].rows, [["x", "END"], ["[secret removed]", "BEGIN"], ["END", "y"]]);
});
