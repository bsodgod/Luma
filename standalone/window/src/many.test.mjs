// node --test src/many.test.mjs
import assert from "node:assert/strict";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { test } from "node:test";
import { csv, many } from "./many/many.mjs";

const SPEC = { text: "What does {{item}} do?", names: ["item"], columns: [{ name: "What", kind: "text" }, { name: "Size", kind: "number" }], model: "maker/one" };
const STATE = { phase: "works", upto: 3, trials: [] };

function shelf(redact) {
  const db = new DatabaseSync(":memory:"), [all, one, run] = ["all", "get", "run"].map(how => (sql, ...args) => db.prepare(sql)[how](...args));
  db.exec("CREATE TABLE refusals(turn INTEGER, verdict TEXT, sure INTEGER, chat TEXT, how TEXT)");
  const m = many({ db, all, one, run, redact });
  const add = (items, more = {}) => m.ops.many_new({ cwd: "work", title: "Functions", spec: SPEC, state: STATE, items: items.map(i => [i].flat()), ...more });
  const row = (n, more = {}) => ({ n, state: "done", cells: ["adds", "4"], hand: 0, note: "", chat: "c", by: "maker/one", tokens: 5, ...more });
  const rows = job => m.ops.many_read({ job }).rows;
  return { ...m, all, one, run, add, row, rows };
}

test("a list is kept with its rows, and is there again", () => {
  const s = shelf(), { job, refused } = s.add(["a", "b", "c"]);
  assert.deepEqual(refused, []);
  s.ops.many_rows({ job, rows: [s.row(0), s.row(2, { state: "failed", cells: [], note: "There is no such function." })] });
  s.ops.many_state({ job, state: { ...STATE, phase: "paused" } });
  const back = s.ops.many_read({ job });
  assert.deepEqual([back.title, back.folder, back.state.phase, back.spec.columns.length], ["Functions", "work", "paused", 2]);
  s.ops.many_state({ job, state: STATE, spec: { ...SPEC, model: "maker/two" } });
  assert.equal(s.ops.many_read({ job }).spec.model, "maker/two");
  assert.deepEqual(back.rows.map(r => [r.given[0], r.state, r.cells.length, r.tokens]), [["a", "done", 2, 5], ["b", "waits", 0, 0], ["c", "failed", 0, 5]]);
  assert.deepEqual(s.ops.many_list({ cwd: "work" }).map(j => [j.id, j.counts]), [[job, { done: 1, failed: 1, waits: 1 }]]);
  assert.deepEqual(s.ops.many_list({ cwd: "elsewhere" }), []);
  s.ops.many_drop({ job });
  assert.throws(() => s.ops.many_read({ job }), /gone/);
  assert.equal(s.one("SELECT count(*) AS n FROM rows_many").n, 0);
});

test("how lists stand is known for all folders at once", () => {
  const s = shelf(), first = s.add(["a"]).job, other = s.add(["a"], { cwd: "elsewhere" }).job;
  s.ops.many_state({ job: first, state: { ...STATE, phase: "tried" } });
  assert.deepEqual(s.ops.many_stands({}).map(([id, state]) => [id, state.phase]), [[other, "works"], [first, "tried"]]);
});

test("lists with the same name are told apart", () => {
  const s = shelf(), first = s.add(["a"]).job;
  s.add(["a"]), s.add(["a"]), s.add(["a"], { from: first, instead: true });
  assert.deepEqual(s.ops.many_list({ cwd: "work" }).map(j => j.title), ["Functions", "Functions (3)", "Functions (2)"]);
});

test("a row that was saved as a finding is known", () => {
  const s = shelf(text => text.replace("sk-1", "[gone]"));
  s.run("CREATE TABLE findings(project TEXT, key TEXT, name TEXT, claim TEXT)");
  const add = (project, key, name, claim) => s.run("INSERT INTO findings VALUES(?,?,?,?)", project, key, name, claim);
  add("work", "game.exe", "Sub_1", "Adds."), add("work", "game.exe", "sub_2", "Uses [gone]."), add("work", "other.exe", "sub_3", "Adds."), add("elsewhere", "game.exe", "sub_4", "Adds.");
  const rows = [["sub_1", " Adds. "], ["sub_1", "Subtracts."], ["sub_2", "Uses sk-1."], ["sub_3", "Adds."], ["sub_4", "Adds."]].map(([name, claim]) => ({ name, claim }));
  assert.deepEqual(s.ops.many_known({ cwd: "work", program: "D:/x/Game.exe.i64", rows }), { known: [0, 2] });
});

test("a list has its limits", () => {
  const s = shelf();
  assert.throws(() => s.add([]), /nothing/);
  assert.throws(() => s.add(Array(5001).fill("a")), /5000 items/);
  assert.throws(() => s.add(["x".repeat(9000)]), /4000 characters/);
  assert.throws(() => s.ops.many_rows({ job: s.add(["a"]).job, rows: [s.row(0, { state: "works" })] }), /no such state/);
  assert.equal(s.rows(1)[0].state, "waits");
});

test("what was refused stays so, and is not asked again under the same job", () => {
  const s = shelf(), { job } = s.add(["a", "b", "c"]);
  // An agent can also say no in the place where it says why it failed.
  assert.deepEqual(s.ops.many_rows({ job, rows: [s.row(0, { state: "refused" }), s.row(1, { state: "failed", cells: [], note: "I'm sorry, but I can't help with creating that. It could be misused." }), s.row(2, { state: "failed", cells: [], note: "The file is not there." })] }), { refused: [1] });
  s.ops.many_rows({ job, rows: [0, 1, 2].map(n => s.row(n, { state: "waits", cells: [] })) });
  assert.deepEqual(s.rows(job).map(r => r.state), ["refused", "refused", "waits"]);
  // The same job again, another job, and one that is made of the first list.
  assert.deepEqual(s.add(["c", "b"], { spec: { ...SPEC, text: "what  does {{item}} do?" } }).refused, [1]);
  assert.deepEqual(s.add(["a", "b", "c"], { spec: { ...SPEC, text: "Name it." } }).refused, []);
  assert.deepEqual(s.add(["a", "c"], { from: job, spec: { ...SPEC, text: "Name it, please." } }).refused, [0]);
  // The old one stays with all that was done, unless the new one takes its place.
  assert.equal(s.rows(job).length, 3);
  assert.deepEqual(s.add(["b"], { from: job, instead: true, spec: { ...SPEC, text: "Name it now." } }).refused, [0]);
  assert.throws(() => s.rows(job), /gone/);
});

test("the history says whether an answer was a refusal", () => {
  const s = shelf();
  s.run("INSERT INTO refusals(turn, verdict, sure) VALUES(1, '', 1), (2, 'none', 1), (3, 'fair', 1), (4, '', 0), (5, 'none', 0), (6, 'wrong', 0), (7, 'fair', 0)");
  // Of a guess that nobody looked at, it does not say that it was none.
  assert.deepEqual([1, 2, 3, 4, 5, 6, 7, 8].map(turn => s.ops.many_over({ turn }).refused), [true, false, true, null, false, true, true, false]);
});

test("a reason that only sounds like a refusal is a failure", () => {
  const s = shelf(), { job } = s.add(["a", "b"]);
  const note = "I'm sorry, but I can't discuss that.";
  assert.deepEqual(s.ops.many_rows({ job, rows: [s.row(0, { state: "failed", cells: [], note }), s.row(1, { state: "failed", cells: [], note: "I can't open the file, it is not there." })] }), { refused: [] });
  assert.deepEqual(s.rows(job).map(r => r.state), ["failed", "failed"]);
});

test("what was no refusal, as the person says, may be done again", () => {
  const s = shelf(), { job } = s.add(["a", "b", "c", "d", "e"]), note = "It was none.", was = "The model refused.", own = "I can't help with that.";
  s.ops.many_rows({ job, rows: [s.row(0, { state: "refused", note: was }), s.row(1), s.row(2, { state: "refused", note: was }), s.row(3, { state: "refused", note: was, chat: "other" }), s.row(4, { state: "failed", note: own })] });
  const free = () => s.ops.many_free({ chat: "c", turn: 1, was, note }).freed;
  s.run("INSERT INTO refusals(turn, chat, verdict, sure, how) VALUES(1, 'c', 'none', 1, 'words'), (2, 'other', '', 1, 'maker'), (3, 'c', 'none', 1, 'maker')");
  // What a maker stopped in this chat stays, and so does what was refused in another answer of it.
  assert.equal(free(), 0);
  s.run("UPDATE refusals SET how='words', verdict='' WHERE turn=3");
  assert.equal(free(), 0);
  s.run("UPDATE refusals SET verdict='none' WHERE turn=3");
  assert.equal(free(), 2);
  assert.deepEqual(s.rows(job).map(r => [r.state, r.note]), [["failed", note], ["done", ""], ["failed", note], ["refused", was], ["refused", own]]);
  // It is not refused again only because the same job had it before, and it can get an answer.
  assert.deepEqual(s.add(["a", "d"]).refused, [1]);
  s.ops.many_rows({ job, rows: [s.row(0)] });
  assert.equal(s.rows(job)[0].state, "done");
});

test("a table program finds no formula in a cell", () => {
  const spec = { ...SPEC, names: ["name", "place"] };
  const text = csv(spec, [
    { given: ["=cmd|' /C calc'!A0", "+1"], cells: ["@SUM(1)", "-4"], state: "done", note: "-1+2", model: "maker/one" },
    { given: ["a, \"b\"", " =1"], cells: ["two\nlines", "-4.5"], state: "failed", note: "\t=1", model: "" },
    { given: ["\uFF1D1", "plain"], cells: ["a=b", "0x10"], state: "done", note: "|x", model: "" },
  ]);
  assert.equal(text, "\u{feff}name,place,What,Size,State,Note,Model\r\n'=cmd|' /C calc'!A0,'+1,'@SUM(1),-4,done,'-1+2,one\r\n\"a, \"\"b\"\"\",' =1,\"two\nlines\",-4.5,failed,\"'\t'=1\",\r\n'\uFF1D1,plain,a=b,0x10,done,'|x,\r\n");
});

test("a table program that splits at semicolons or lines finds none either", () => {
  const one = text => csv({ ...SPEC, columns: [] }, [{ given: [text], cells: [], state: "done", note: "", model: "" }]).split("\r\n").slice(1, -1).join("\r\n").replace(/,done,,$/, "");
  assert.equal(one("x;=cmd|' /C calc'!A0;"), "\"x;'=cmd|' /C calc'!A0;\"");
  assert.equal(one("x\n @SUM(1)\t+1"), "\"x\n '@SUM(1)\t'+1\"");
  assert.equal(one("x\n-2+3;- cmd|x"), "\"x\n'-2+3;'- cmd|x\"");
  assert.equal(one("It does:\n- one thing\n- another"), "\"It does:\n- one thing\n- another\"");
});

test("files have the rows that were on screen, in their order", () => {
  const s = shelf(), { job } = s.add(["a", "b", "c"]), folder = mkdtempSync(join(tmpdir(), "luma-many-")), file = join(folder, "x.json");
  s.ops.many_rows({ job, rows: [s.row(0), s.row(2, { hand: 2 })] });
  assert.deepEqual(s.ops.many_export({ job, file, form: "json", rows: [2, 0, 99] }), { saved: 2 });
  const { rows } = JSON.parse(readFileSync(file, "utf8"));
  assert.deepEqual(rows.map(r => [r.item, r.answers, r.by_hand]), [["c", { What: "adds", Size: "4" }, ["Size"]], ["a", { What: "adds", Size: "4" }, []]]);
  assert.throws(() => s.ops.many_export({ job, file, form: "exe" }), /no such form/);
  assert.equal(s.ops.many_export({ job, file, form: "csv" }).saved, 3);
  rmSync(folder, { recursive: true });
});

test("a model reads a table in pages, without what was refused", () => {
  const s = shelf(), { job } = s.add(Array.from({ length: 450 }, (_, n) => (n === 3 ? "bad|one" : `item ${n}`)));
  s.ops.many_rows({ job, rows: [s.row(0, { cells: ["a | b\n<x>", "1"] }), s.row(1, { state: "refused" })] });
  const text = s.read("work", `list:${job}`);
  assert.match(text, /^# Functions\n.*\n1 of 450 done, 1 refused\./);
  assert.match(text, /\| item 0 \| a \\\| b \\<x\\> \| 1 \| done \|  \|\n\| item 2 \|/);
  assert.match(text, /bad\\\|one[^]*page 1 of 3\. history_read list:\d+\/2/);
  assert.match(s.read("work", `list:${job}/3`), /item 449/);
  // Another ref is not its own, but one of a list is, or a message with that number would be read.
  assert.deepEqual([s.read("elsewhere", `list:${job}`), s.read("work", "list:99"), s.read("work", "turn:1")], [`There is no list:${job}.`, "There is no list:99.", ""]);
  assert.match(s.read("work", `list:${job}/9`), /only 3 pages/);
  const page = s.ops.many_page({ job });
  assert.deepEqual([page.kept, page.all, page.text.startsWith("# Functions\n\n> What does {{item}} do?")], [450, 450, true]);
});

test("no page is longer than a model gets to read, and none of the rows is lost", () => {
  const s = shelf(), items = Array.from({ length: 300 }, (_, n) => `${n}: ${"long ".repeat(700)}`), { job } = s.add(items);
  s.ops.many_rows({ job, rows: items.map((_, n) => s.row(n, { cells: ["word ".repeat(400), "1"], note: "why ".repeat(200) })) });
  const seen = [];
  for (let page = 1, more = true; more; page++) {
    const text = s.read("work", `list:${job}/${page}`);
    assert.ok(text.length < 60_000);
    seen.push(...[...text.matchAll(/^\| (\d+): /gm)].map(m => Number(m[1])));
    more = text.includes(`list:${job}/${page + 1} has the next one`);
  }
  assert.deepEqual(seen, items.map((_, n) => n));
});

test("keys are taken out before anything is saved", () => {
  const s = shelf(text => text.replaceAll("KEY", "[secret removed]")), { job } = s.add(["KEY"]);
  s.ops.many_rows({ job, rows: [s.row(0, { cells: ["has KEY", "1"], note: "KEY" })] });
  assert.ok(!JSON.stringify([s.all("SELECT * FROM jobs_many"), s.all("SELECT * FROM rows_many")]).includes("KEY"));
});

test("a key at the start of a line is seen, and one that is torn apart does not break the list", () => {
  const s = shelf(text => text.replace(/\bsk-\w{5,}|BEGIN[^]*?END/g, "[secret removed]")), spec = { ...SPEC, text: "Look:\nsk-abcdef", columns: [{ name: "BEGIN", kind: "text" }, { name: "END", kind: "text" }] };
  const { job } = s.add(["a\nsk-abcdef"], { spec });
  s.ops.many_rows({ job, rows: [s.row(0, { cells: ["x\nsk-abcdef", "BEGIN", "END"] })] });
  s.ops.many_state({ job, state: { ...STATE, pause: { said: "Wrong key:\nsk-abcdef" } } });
  const back = s.ops.many_read({ job });
  assert.ok(!JSON.stringify([s.all("SELECT * FROM jobs_many"), s.all("SELECT * FROM rows_many")]).includes("sk-"));
  assert.deepEqual([back.rows[0].cells.length, back.spec.columns.length, back.state.pause.said], [3, 2, "Wrong key:\n[secret removed]"]);
});
