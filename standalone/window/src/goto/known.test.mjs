// node --test src/goto/known.test.mjs
import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import { test } from "node:test";
import { findings } from "../findings/findings.mjs";
import { ida } from "../idalog/ida.mjs";
import { places } from "./known.mjs";

const ONE = "1.0.3 aaaabbbbcccc", TWO = "1.0.4 ddddeeeeffff";

function home() {
  const db = new DatabaseSync(":memory:"), [all, one, run] = ["all", "get", "run"].map(how => (sql, ...args) => db.prepare(sql)[how](...args));
  db.exec("CREATE TABLE turns(id INTEGER PRIMARY KEY, project TEXT, chat TEXT, ts INTEGER, model TEXT, prompt TEXT, status TEXT); CREATE TABLE given(chat TEXT, ref TEXT, PRIMARY KEY(chat, ref))");
  const at = { db, all, one, run, redact: text => text, projectOf: folder => folder }, book = findings(at);
  ida(at);
  let calls = 0;
  const save = (more = {}, cwd = "work") => book.ops.finding_save({ cwd, chat: "c", by: "vendor/one", kind: "function", name: "TakeAmount", claim: "Lowers the credit.", program: "demo.exe", build: ONE, address: "0x1401A2B30", image_base: "0x140000000", proof: "It writes to +0x40.", ...more });
  const call = ({ project = "work", chat = "c", db = "d1", file = "D:/work/demo.exe.i64", base = "0x140000000", sort = "names" } = {}, ...lines) => {
    calls += 1;
    run("INSERT INTO ida_calls(id, call, ts, project, chat, who, model, db, file, base, tool, sort, places, code, reply) VALUES(?,?,?,?,?,'','',?,?,?,'rename',?,1,'','')", calls, `${calls}`, calls, project, chat, db, file, base, sort);
    for (const [ea, name, kind = "func", ok = 1] of lines) run("INSERT INTO ida_log(call, kind, ea, new, ok, why) VALUES(?,?,?,?,?,'')", calls, kind, ea, name, ok);
  };
  return { run, save, call, known: (cwd = "work") => places(at).ops.goto_known({ cwd }) };
}

test("findings give their names in every build, but not the wrong ones", () => {
  const { run, save, known } = home();
  save();
  save({ build: TWO, address: "0x1401A3000" });
  save({ name: "NoPlace", address: undefined, image_base: undefined });
  save({ name: "NoBase", image_base: undefined, address: "0x140005000" });
  save({ kind: "field", name: "m_credit", address: "demo.exe+0x40", image_base: undefined });
  save({ name: "Mistake", address: "0x140006000" });
  run("UPDATE findings SET status='wrong' WHERE name='Mistake'");
  assert.deepEqual(known().findings.map(f => [f.name, f.build, f.rva, f.base_known]), [["NoBase", ONE, "0000000140005000", 0], ["TakeAmount", TWO, "00000000001a3000", 1], ["TakeAmount", ONE, "00000000001a2b30", 1]]);
});

test("another project counts only for the same program", () => {
  const { save, known } = home();
  save({ name: "Theirs" }, "other");
  save({ name: "Elsewhere", program: "tool.exe" }, "other");
  assert.deepEqual(known().findings, []);
  save({ name: "Ours", address: "0x140007000" });
  assert.deepEqual(known().findings.map(f => f.name).sort(), ["Ours", "Theirs"]);
});

test("what was named in IDA counts as it is now", () => {
  const { call, known } = home();
  call({}, ["0x1401A2B30", "OldName"], ["0x1401A2B40", "Second"], ["sub_1401A2B50", "CReader::Third"]);
  call({}, ["0x1401a2b30", "NewName"], ["0x1401A2B60", "a1 → credit", "local"], ["0x1401A2B70", "v5", "stack"], ["0x1401A2B80", "Failed", "func", 0], ["0x1401A2B90", "Fine, comment: x"], ["TakeAmount", "Hit"], ["", "Nowhere"]);
  call({ sort: "comments" }, ["0x1401A2C00", "A_comment"]);
  call({ project: "other" }, ["0x1401A2C10", "Theirs"]);
  assert.deepEqual(known().changes.map(c => [c.name, c.ea]), [["NewName", "0x1401a2b30"], ["CReader::Third", "sub_1401A2B50"], ["Second", "0x1401A2B40"]]);
  assert.deepEqual(known().changes[0], { name: "NewName", ea: "0x1401a2b30", file: "D:/work/demo.exe.i64", base: "0x140000000" });
});

test("a chat is about the databases it changed", () => {
  const { call, known } = home();
  call({ chat: "one" }, ["0x1", "Name"]);
  call({ chat: "one", sort: "scripts" }, ["", ""]);
  call({ chat: "team-x/3" }, ["0x1", "Name"]);
  // The path is all that this one knows its database by, and where it begins is not known.
  call({ chat: "two", db: "d:/new/tool.exe.i64", file: "", base: "" }, ["0x1401A2B30", "Name"]);
  // The server never said which file these are.
  for (const db of ["d2", "the open database of ida"]) call({ chat: "three", db, file: "" }, ["0x1401A2B40", "Other"]);
  assert.deepEqual(known().chats, [{ chat: "two", file: "d:/new/tool.exe.i64", base: "" }, { chat: "one", file: "D:/work/demo.exe.i64", base: "0x140000000" }]);
  assert.deepEqual(known().changes.map(c => [c.ea, c.base]), [["0x1401A2B30", ""], ["0x1", "0x140000000"]]);
});
