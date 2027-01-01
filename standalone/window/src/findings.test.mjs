// node --test src/findings.test.mjs
import assert from "node:assert/strict";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { test } from "node:test";
import { address, buildOf, csv, findings, place, programOf, sameBuild } from "./findings/findings.mjs";

const ONE = "vendor/one", TWO = "maker/two", OLD = "1.0.3 aaaabbbbcccc", NEW = "1.0.10 ddddeeeeffff";

function book(redact) {
  const db = new DatabaseSync(":memory:"), [all, one, run] = ["all", "get", "run"].map(how => (sql, ...args) => db.prepare(sql)[how](...args));
  db.exec("CREATE TABLE turns(id INTEGER PRIMARY KEY, project TEXT, chat TEXT, ts INTEGER, model TEXT, prompt TEXT, status TEXT); CREATE TABLE given(chat TEXT, ref TEXT, PRIMARY KEY(chat, ref))");
  const f = findings({ db, all, one, run, redact });
  const turn = (id, chat, prompt = "Go on", project = "work") => { run("UPDATE turns SET status='done' WHERE chat=?", chat); run("INSERT INTO turns VALUES(?,?,?,?,?,?,'running')", id, project, chat, id, TWO, prompt); };
  const it = { kind: "function", name: "TakeAmount", claim: "Lowers the credit of a reader.", program: "demo.exe", build: OLD, address: "0x1401A2B30", image_base: "0x140000000", proof: "It writes to +0x40, which the credit bar reads." };
  const save = (more = {}, by = ONE, chat = "c", cwd = "work") => f.ops.finding_save({ cwd, chat, by, ...it, ...more });
  const full = finding => f.ops.finding({ cwd: "work", finding });
  const list = (more = {}) => f.ops.findings({ cwd: "work", ...more });
  return { ...f, all, one, run, turn, it, save, full, list };
}

test("an address is read as tools and people write it", () => {
  for (const [text, value] of [["0x1401A2B30", 0x1401a2b30n], ["1401A2B30h", 0x1401a2b30n], ["0x1401a_2b30", 0x1401a2b30n], ["fffff803`1c2d0010", 0xfffff8031c2d0010n], ["0xFFFFFFFFFFFFFFFF", 0xffffffffffffffffn], ["0000000140001000", 0x140001000n], [5368713216, 0x140001000n]]) assert.equal(address(text), value, String(text));
  for (const bad of ["", "140001000", "main", "0x", "0x11111111111111111", 2 ** 60, -1, null, {}]) assert.throws(() => address(bad), /hex|as text/, String(bad));
});

test("a place is counted from the start of the program", () => {
  assert.deepEqual(place("0x1401A2B30", "0x140000000"), { rva: "00000000001a2b30", base_known: 1 });
  // A driver's addresses do not fit into a JSON number.
  assert.deepEqual(place("0xFFFFF8031C2D0010", "0xFFFFF8031C000000"), { rva: "00000000002d0010", base_known: 1 });
  assert.deepEqual(place("0x1000", "0x0"), { rva: "0000000000001000", base_known: 1 });
  for (const said of ["demo.exe+0x1A2B30", "+0x1a2b30", "DEMO + 1A2B30h", "imagebase+0x1A2B30"]) assert.deepEqual(place(said, "", "demo.exe"), { rva: "00000000001a2b30", base_known: 1 }, said);
  // What is counted from a function, an address or another program is no such place.
  for (const said of ["TakeAmount+0x20", "0x1401A2B30+0x10", "engine.dll+0x1A2B30"]) assert.throws(() => place(said, "0x140000000", "demo.exe"), /not counted from the program's start/, said);
  assert.deepEqual(place("0x1401A2B30", ""), { rva: "00000001401a2b30", base_known: 0 });
  assert.deepEqual(place("", "0x140000000"), { rva: "", base_known: 0 });
  assert.throws(() => place("0x13FFFFFFF", "0x140000000"), /below the image base/);
  assert.throws(() => place("0x1401A2B30", "0x140000123"), /full page/);
  assert.throws(() => place("0xFFFFF8031C2D0010", "0x140000000"), /too far/);
});

test("programs and builds go by what does not change", () => {
  assert.equal(programOf(["D:", "dumps", "Demo.exe.i64"].join("\\")), "Demo.exe");
  const long = "A1B2C3D4E5F6" + "0".repeat(52);
  assert.deepEqual(buildOf(`1.0.3 (sha256: ${long})`), { version: "1.0.3", sum: "a1b2c3d4e5f6", text: "1.0.3 a1b2c3d4e5f6" });
  assert.equal(buildOf("unknown").text, "");
  assert.ok(sameBuild("1.0.3 a1b2c3d4e5f6", long) && sameBuild("1.0.3", "1.0.3 a1b2c3d4e5f6") && sameBuild("", ""));
  assert.ok(!sameBuild("1.0.3 a1b2c3d4e5f6", "1.0.3 ffffffffffff") && !sameBuild("1.0.3", "1.0.4") && !sameBuild(long, "1.0.3") && !sameBuild("1.0.3", ""));
});

test("a finding without a checksum gets that of the program its chat has open", () => {
  const b = book(), builds = () => b.all("SELECT build FROM findings ORDER BY id").map(f => f.build), open_sum = "9be1c07a52d3";
  assert.match(b.save({ build: "2.1.0.0", open_sum }), /Its build is now "2\.1\.0\.0 9be1c07a52d3": Luma added the checksum of the demo\.exe/);
  assert.doesNotMatch(b.save({ name: "Fill", address: "0x1401A3000", build: "unknown", open_sum }), /Nobody can tell/);
  // What the model says counts, and nothing is added where nothing is known.
  assert.doesNotMatch(b.save({ name: "Bonus", address: "0x1401A4000", open_sum }), /Luma added/);
  assert.match(b.save({ name: "Speed", address: "0x1401A5000", build: "", open_sum: null }), /Nobody can tell/);
  assert.deepEqual(builds(), ["2.1.0.0 9be1c07a52d3", "9be1c07a52d3", OLD, ""]);
});

test("the same writer changes its guess, and another one gives a second opinion", () => {
  const b = book();
  b.turn(1, "c");
  assert.match(b.save(), /^Saved as finding:1\. It is a guess/);
  assert.match(b.save({ claim: "Takes the bonus into account." }), /^Updated as finding:1\./);
  assert.match(b.save({ claim: "Adds credit, if the number is below zero." }, TWO), /^Saved as finding:2\.[\s\S]*Others say about the same:\n\[finding:1\] guess · function TakeAmount at demo\.exe\+0x1A2B30/);
  assert.equal(b.list().found, 2);
  assert.equal(b.full(1).claim, "Takes the bonus into account.");
  assert.deepEqual(b.full(1).others.map(o => o.id), [2]);
  // Its name can change, but at its place it is the same one.
  assert.match(b.save({ name: "Reader::Drop" }), /^Updated as finding:1/);
  // The same place in another build is another finding.
  assert.match(b.save({ build: NEW }), /^Saved as finding:3/);
  // What was checked stays as it is.
  b.ops.finding_judge({ finding: 1, status: "checked", why: "Seen in the debugger." });
  assert.match(b.save({ name: "Reader::Drop" }), /known already[\s\S]*checked by the person/);
  assert.match(b.save({ name: "Reader::Drop", claim: "Does nothing." }), /^Saved as finding:4[\s\S]*\[finding:1\] checked by the person/);
  assert.equal(b.full(1).claim, "Lowers the credit of a reader.");
});

test("a model never writes over what the person put right", () => {
  const b = book();
  b.save();
  b.ops.finding_keep({ cwd: "work", ...b.it, finding: 1, claim: "Lowers the credit, but not of a bot." });
  assert.match(b.save(), /^Saved as finding:2[\s\S]*\[finding:1\] guess/);
  assert.match(b.save({ claim: "Something else." }), /^Updated as finding:2/);
  assert.equal(b.full(1).claim, "Lowers the credit, but not of a bot.");
  assert.match(b.save({ claim: "Lowers the credit, but not of a bot." }), /known already/);
  // The same for one that the person took out of an answer.
  const { id } = b.ops.finding_keep({ cwd: "work", ...b.it, name: "Fill", address: "+0x10", image_base: "", by: ONE, chat: "c", prompt: "Look at it" });
  assert.match(b.save({ name: "Fill", address: "+0x10", image_base: "", claim: "Adds credit." }), /^Saved as/);
  assert.equal(b.full(id).claim, b.it.claim);
});

test("the log keeps what was changed, and nothing if nothing was", () => {
  const b = book(), change = more => b.ops.finding_keep({ cwd: "work", ...b.it, finding: 1, ...more });
  b.save();
  b.save();
  change({});
  assert.deepEqual(b.full(1).log, []);
  change({ proof: "", address: "+0x10", image_base: "" });
  assert.equal(b.full(1).log[0].old, 'place "demo.exe+0x1A2B30", proof "It writes to +0x40, which the credit bar reads."');
  change({ build: "", proof: "" });
  assert.equal(b.full(1).log[0].old, 'build "1.0.3 aaaabbbbcccc", place "demo.exe+0x10"');
  change({});
  assert.equal(b.full(1).log[0].old, "no build, no proof");
});

test("what a model saves has to be whole", () => {
  const b = book();
  for (const [bad, why] of [[{ kind: "poem" }, /kind has to be/], [{ name: " " }, /needs a name/], [{ claim: "" }, /found out/], [{ program: "" }, /which program/], [{ proof: "" }, /what shows it/], [{ address: "12345" }, /in hex/], [{ address: "0x1000" }, /below the image base/]]) assert.throws(() => b.save(bad), why);
  assert.equal(b.list().total, 0);
  assert.match(b.save({ image_base: "" }), /image base is missing/);
  assert.match(b.save({ name: "Other", address: "", build: "unknown" }), /which build/);
  assert.equal(b.full(1).place, "0x1401A2B30, base unknown");
  // Nobody is told an address that they cannot go by.
  assert.doesNotMatch(b.ops.finding_search({ cwd: "work", chat: "d", words: "amount" }), /1401A2B30/i);
  assert.match(b.save({ kind: "Dead-End", name: "Hooking the timer", address: "" }), /^Saved/);
  assert.equal(b.full(3).kind, "dead end");
});

test("no more than 30 are saved in one answer", () => {
  const b = book();
  b.turn(1, "c");
  for (let i = 0; i < 30; i++) b.save({ address: `0x14000${(4096 + i).toString(16)}` });
  assert.throws(() => b.save({ address: "0x140009000" }), /No more than 30/);
  b.save({ address: "0x140009000" }, TWO, "team/2");
  b.turn(2, "c");
  b.save({ address: "0x140009000" });
  assert.equal(b.list().total, 32);
});

test("a finding is checked by the person or by another maker, and never by its writer", () => {
  const b = book(), wrong = (finding, why = "It is never called.", cwd = "work") => b.ops.finding_wrong({ cwd, by: ONE, finding, why });
  b.save();
  const check = (by, verdict = "holds", saw) => b.ops.finding_checked({ finding: 1, verdict, by, why: "The callers fit.", saw });
  assert.throws(() => check(ONE), /never checks/);
  assert.throws(() => check("Vendor/another"), /never checks/);
  assert.throws(() => check(TWO, "fine"), /has to be/);
  assert.throws(() => b.ops.finding_checked({ finding: 1, verdict: "holds", by: TWO, why: " " }), /Say what you saw/);
  assert.equal(check(TWO), "holds");
  assert.deepEqual([b.full(1).status, b.full(1).judge], ["checked", TWO]);
  // A model can only say that it thinks so.
  assert.match(wrong("finding:1"), /The person decides/);
  assert.deepEqual([b.full(1).status, b.full(1).doubt, b.list({ status: "doubt" }).found], ["checked", "It is never called.", 1]);
  assert.throws(() => wrong(1, ""), /Say why/);
  assert.throws(() => wrong(9), /There is no finding 9/);
  // A number in some other name is no finding's, and neither is one from a folder that has nothing to do with it.
  assert.throws(() => wrong("sub_1"), /There is no finding sub_1/);
  assert.throws(() => wrong("1.0.3"), /There is no finding/);
  assert.throws(() => wrong(1, "x", "else"), /There is no finding/);
  // One that holds for the next model is still doubted by the first. That is for the person to settle.
  check(TWO);
  assert.equal(b.full(1).doubt, "It is never called.");
  assert.match(b.ops.finding_search({ cwd: "work", words: "amount" }), /checked by two, but said to be wrong/);
  b.ops.finding_judge({ cwd: "work", finding: 1, status: "wrong", why: "It is dead code." });
  assert.deepEqual([b.full(1).status, b.full(1).doubt, b.full(1).judge], ["wrong", "", "you"]);
  // Another reason is no other judgment.
  b.ops.finding_judge({ cwd: "work", finding: 1, status: "wrong", why: "It is dead code." });
  assert.match(b.ops.finding_search({ cwd: "work", words: "amount" }), /wrong by the person[\s\S]*Wrong because: It is dead code/);
  assert.match(b.related("work", "All about TakeAmount")[0].text, /Wrong because: It is dead code/);
  assert.deepEqual(b.full(1).log.map(l => l.what), ["wrong", "checked", "doubted", "checked"]);
  // What the person said stands, whatever a model sees later.
  assert.equal(check(TWO), "holds");
  assert.equal(check(TWO, "wrong"), "wrong");
  assert.deepEqual([b.full(1).status, b.full(1).judge, b.full(1).why, b.full(1).doubt], ["wrong", "you", "It is dead code.", ""]);
});

test("a check counts only for what was looked at", () => {
  const b = book(), saw = () => { const { claim, program, build, place } = b.full(1); return { claim, program, build, place }; };
  const check = (verdict, seen) => b.ops.finding_checked({ finding: 1, verdict, by: TWO, why: "Seen.", saw: seen });
  b.save();
  const first = saw();
  b.save({ claim: "Adds credit." });
  assert.deepEqual([check("holds", first), check("wrong", first)], ["changed", "changed"]);
  assert.deepEqual([b.full(1).status, b.full(1).doubt], ["guess", ""]);
  assert.equal(check("holds", saw()), "holds");
  // A better name or proof leaves it checked. Another claim or place was never looked at.
  b.ops.finding_keep({ cwd: "work", ...b.it, finding: 1, claim: "Adds credit.", name: "Fill", proof: "" });
  assert.equal(b.full(1).status, "checked");
  b.ops.finding_keep({ cwd: "work", ...b.it, finding: 1, claim: "Adds credit.", name: "Fill", address: "+0x10", image_base: "" });
  assert.deepEqual([b.full(1).status, b.full(1).judge, b.full(1).why], ["guess", "", ""]);
  // What the person checked is still the person's.
  b.ops.finding_judge({ cwd: "work", finding: 1, status: "checked", why: "Tried." });
  b.ops.finding_keep({ cwd: "work", ...b.it, finding: 1 });
  assert.deepEqual([b.full(1).status, b.full(1).judge], ["checked", "you"]);
});

test("a refusal is known however much happens after it", () => {
  const b = book();
  b.save();
  assert.equal(b.full(1).refused, false);
  b.ops.finding_note({ finding: 1, by: TWO, what: "refused to check it" });
  for (let i = 0; i < 40; i++) b.save({ claim: `Version ${i}.` }, ONE, `c${i}`);
  assert.deepEqual([b.full(1).refused, b.full(1).log.length], [true, 30]);
});

test("models find by words, names, kinds and places", () => {
  const b = book(), search = (more, chat = "d") => b.ops.finding_search({ cwd: "work", chat, ...more });
  assert.match(search({}), /Nothing is saved here/);
  b.save();
  b.save({ name: "g_ReaderList", kind: "global", claim: "Holds all readers.", address: "0x1401A2000" });
  b.save({ name: "Far", claim: "Something else.", address: "0x140900000" });
  b.save({ name: "Blind", claim: "No base.", address: "0x1401A2B38", image_base: "" });
  assert.match(search({ words: "amount" }), /^\[finding:1\]/);
  assert.match(search({ words: "reader list" }), /^\[finding:2\]/);
  assert.match(search({ words: "0x1a2b30" }), /^\[finding:1\]/);
  // Any of the words has to do, if no finding has all of them.
  assert.match(search({ words: "where is the bonus and amount" }), /^\[finding:1\]/);
  assert.match(search({ kind: "global" }), /^\[finding:2\][^\[]*$/);
  const near = search({ near: "0x1401A2B00", image_base: "0x140000000" });
  assert.match(near, /^Near 0x1A2B00[^\n]*\n\[finding:1\][^\n]*\n\[finding:2\]/);
  assert.doesNotMatch(near, /Far|Blind/);
  assert.equal(search({ near: "demo.exe+0x1A2B00" }), near);
  assert.throws(() => search({ near: "0x1401A2B00" }), /image_base/);
  // A small address could be either, so it is not taken for a distance.
  assert.throws(() => search({ near: "0x401000" }), /image_base/);
  assert.match(search({ words: "zebra" }), /Nothing matches/);
  for (let i = 0; i < 25; i++) b.save({ name: `Many${i}`, address: `0x14005${(4096 + i).toString(16)}` }, ONE, `m${i}`);
  const many = search({ words: "many" }).split("\n");
  assert.equal(many.filter(l => l.startsWith("[")).length, 20);
  assert.match(many[20], /^5 more match/);
});

test("an address is never moved to another build", () => {
  const b = book();
  b.save();
  assert.equal(b.list().list[0].old, false);
  b.save({ name: "Other", build: NEW, address: "0x140002000" });
  // 1.0.10 is newer than 1.0.3, whatever comes first in the alphabet or was saved last.
  b.save({ name: "Third", address: "0x140003000" });
  assert.deepEqual(b.list().list.map(f => [f.name, f.old]).sort(), [["Other", false], ["TakeAmount", true], ["Third", true]]);
  assert.match(b.ops.finding_search({ cwd: "work", words: "amount" }), /another build: the address does not hold/);
  assert.doesNotMatch(b.ops.finding_search({ cwd: "work", words: "amount", build: "1.0.3" }), /another build/);
  // Near an address only what was seen in the same build counts.
  assert.match(b.ops.finding_search({ cwd: "work", near: "+0x1A2B30" }), /Nothing matches/);
  assert.match(b.ops.finding_search({ cwd: "work", near: "+0x1A2B30", build: OLD }), /TakeAmount/);
  assert.deepEqual(b.list({ program: "DEMO.EXE" }).builds.map(x => [x.name, x.n, x.newest]), [[OLD, 2, false], [NEW, 1, true]]);
  assert.equal(b.list({ program: "demo.exe", build: OLD }).found, 2);
  // Without the sum it still goes with the build of that version, and is not one more to pick.
  b.save({ name: "Fourth", build: "1.0.10", address: "0x140004000" });
  assert.deepEqual(b.list({ program: "demo.exe" }).builds.map(x => [x.name, x.n, x.newest]).sort(), [[NEW, 2, true], [OLD, 2, false]]);
  assert.equal(b.list({ program: "demo.exe", build: NEW }).found, 2);
});

test("a message is told what is known, the checked first and each only once", () => {
  const b = book(), told = prompt => b.related("work", prompt);
  b.save();
  b.save({ name: "CreditBar", claim: "Draws the credit of a reader.", address: "0x140005000" });
  b.ops.finding_judge({ finding: 2, status: "checked" });
  assert.deepEqual(told("Who lowers the credit of the reader?").map(r => r.ref), ["finding:2/checked", "finding:1"]);
  assert.match(told("Explain TakeAmount")[0].text, /^demo\.exe\+0x1A2B30 \(build 1\.0\.3 aaaabbbbcccc\): Lowers/);
  assert.match(told("What is at demo.exe+0x1A2B30?")[0].ref, /^finding:1$/);
  assert.match(told("Is finding:1 right?")[0].ref, /^finding:1$/);
  assert.deepEqual(told("Write a poem about the sea"), []);
  assert.deepEqual(told("Fix the login test in the reader project"), []);
  for (let i = 0; i < 12; i++) b.save({ name: `Amount${i}`, address: `0x14006${(4096 + i).toString(16)}` });
  assert.equal(told("All about amount").length, 8);
  assert.match(b.read("work", "finding:1"), /# \[finding:1\] guess · function TakeAmount[\s\S]*## Proof\nIt writes to \+0x40/);
  assert.equal(b.read("else", "finding:1") || "", "");
  assert.equal(b.read("work", "turn:1") || "", "");
  // What a chat found itself, or was told by the tool, does not come again.
  assert.ok(b.one("SELECT 1 AS yes FROM given WHERE chat='c' AND ref='finding:1'"));
});

test("a program that several projects are about is one", () => {
  const b = book();
  b.save({}, ONE, "c", "work");
  b.save({ name: "Elsewhere", program: "Demo.exe", address: "0x140002000" }, TWO, "e", "more/other");
  b.save({ name: "Stranger", program: "tool.exe" }, TWO, "e", "more/other");
  assert.deepEqual(b.list().list.map(f => [f.name, f.from]), [["Elsewhere", "other"], ["TakeAmount", ""]]);
  // One that has nothing about it yet gets it by the name of the program.
  assert.equal(b.ops.findings({ cwd: "third" }).total, 0);
  assert.match(b.ops.finding_search({ cwd: "third", program: "DEMO.EXE.i64" }), /TakeAmount/);
  assert.equal(b.related("third", "Look at TakeAmount in demo.exe").length, 1);
  assert.equal(b.related("third", "Look at TakeAmount").length, 0);
  // Once a chat of it was told of one, it can read that one, but no other.
  b.turn(1, "t", "Go on", "third");
  assert.equal(b.read("third", "finding:1"), "");
  b.ops.finding_search({ cwd: "third", chat: "t", program: "demo.exe", words: "amount" });
  assert.match(b.read("third", "finding:1"), /## Proof/);
  assert.equal(b.read("third", "finding:3"), "");
});

test("what is written out comes back as a guess", () => {
  const folder = mkdtempSync(join(tmpdir(), "luma-findings-")), file = join(folder, "f.json");
  try {
    const b = book(), home = ["C:", "Users", "some one", "dumps"].join("\\");
    b.save({ proof: `Seen in ${home}, "quoted"` });
    b.save({ name: "=Blind", claim: "a | b", image_base: "", build: NEW }, TWO);
    b.save({ kind: "dead end", name: "The timer", address: "" });
    b.ops.finding_judge({ finding: 1, status: "checked" });
    b.ops.finding_judge({ finding: 2, status: "wrong", why: `It only reads, see ${home}` });
    b.ops.finding_judge({ finding: 3, status: "wrong" });
    assert.equal(b.ops.finding_export({ cwd: "work", file, form: "json" }).saved, 3);
    assert.doesNotMatch(readFileSync(file, "utf8"), /some one/);
    const c = book(), done = c.ops.finding_import({ cwd: "work", file });
    assert.deepEqual(done, { added: 3, wrong: 2, known: 0, bad: 0 });
    const what = x => x.all("SELECT kind, name, claim, program, build, rva, base_known, by FROM findings ORDER BY name");
    assert.deepEqual(what(c), what(b));
    assert.deepEqual(c.list().counts, { all: 3, guess: 3, checked: 0, wrong: 0, doubt: 2 });
    // What somebody found wrong comes back with that doubt, and the person settles it.
    const doubted = Object.fromEntries(c.all("SELECT name, doubt, doubter FROM findings WHERE doubt!=''").map(f => [f.name, [f.doubt, f.doubter]]));
    assert.deepEqual(doubted, { "=Blind": ["It only reads, see ~\\dumps", "a file"], "The timer": ["It was marked as wrong where this file comes from.", "a file"] });
    assert.match(c.ops.finding_search({ cwd: "work", words: "timer" }), /guess, but said to be wrong/);

    assert.deepEqual(c.ops.finding_import({ cwd: "work", file }), { added: 0, wrong: 0, known: 3, bad: 0 });
    // The same goes for one that is here already as a guess. What the person settled stays as it is.
    const d = book();
    for (const other of [{ name: "=Blind", claim: "a | b", image_base: "", build: NEW }, { kind: "dead end", name: "The timer", address: "" }]) d.save(other);
    d.ops.finding_judge({ finding: 2, status: "checked" });
    assert.deepEqual(d.ops.finding_import({ cwd: "work", file }), { added: 1, wrong: 1, known: 2, bad: 0 });
    assert.deepEqual([1, 2].map(n => [d.full(n).status, d.full(n).doubt]), [["guess", "It only reads, see ~\\dumps"], ["checked", ""]]);
    b.ops.finding_export({ cwd: "work", file, form: "csv", program: "demo.exe", build: NEW });
    assert.match(readFileSync(file, "utf8"), /\r\nfunction,'=Blind,a \| b,demo\.exe,1\.0\.10 ddddeeeeffff,,0x1401A2B30,wrong,/);
    b.ops.finding_export({ cwd: "work", file, form: "md" });
    assert.match(readFileSync(file, "utf8"), /## demo\.exe, build 1\.0\.3 aaaabbbbcccc \(older\)[\s\S]*\| checked by the person \| function \| TakeAmount \| \+0x1A2B30 \|/);
    writeFileSync(file, JSON.stringify([{ kind: "function", name: "x", claim: "y", program: "z.exe", rva: "0x10" }, { kind: "nonsense" }, 7]));
    assert.deepEqual(c.ops.finding_import({ cwd: "work", file }), { added: 1, wrong: 0, known: 0, bad: 2 });
    writeFileSync(file, "no");
    assert.throws(() => c.ops.finding_import({ cwd: "work", file }), /no JSON/);
    writeFileSync(file, "{}");
    assert.throws(() => c.ops.finding_import({ cwd: "work", file }), /no findings/);
  } finally {
    rmSync(folder, { recursive: true, force: true });
  }
  assert.match(csv([{ name: 'a "b"', claim: "@run" }]), /,"a ""b""",'@run,/);
});

test("two fields at the same offset are two findings", () => {
  const b = book(), field = { kind: "field", address: "+0x18", image_base: "" };
  b.turn(1, "c");
  assert.match(b.save({ ...field, name: "Reader.credit", claim: "What is left of a reader." }), /^Saved as finding:1/);
  const second = b.save({ ...field, name: "Ticket.left", claim: "Seats left in the ticket." });
  assert.match(second, /^Saved as finding:2/);
  assert.doesNotMatch(second, /Others say/);
  assert.deepEqual([b.full(1).name, b.full(1).others.length, b.full(2).others.length], ["Reader.credit", 0, 0]);
  assert.match(b.save({ ...field, name: "reader.credit", claim: "Another word for it." }), /^Updated as finding:1/);
  // What another model says about the same field is about the same.
  assert.match(b.save({ ...field, name: "Reader.credit", claim: "The bonus." }, TWO), /Others say about the same:\n\[finding:1\]/);
  // Two dead ends at one place are two as well, and are told about each other. A function is its place, whatever it is called.
  assert.match(b.save({ kind: "dead end", name: "The timer" }), /^Saved/);
  assert.match(b.save({ kind: "dead end", name: "The crc" }), /^Saved[\s\S]*Others say/);
  b.save({ name: "sub_1401A2B30", address: "0x1401A2B30" });
  assert.match(b.save({ name: "Drop" }), /^Updated/);
});

test("other projects push out nothing of one's own", () => {
  const b = book(), add = (cwd, n, more = {}) => b.ops.finding_keep({ cwd, ...b.it, name: `Reader_Credit_${n}`, address: `+0x${(4096 + n * 16).toString(16)}`, claim: `How reader credit works, number ${n}.`, ...more });
  b.run("BEGIN");
  for (let n = 0; n < 1500; n++) add("other", n, { program: "other.exe" });
  b.run("COMMIT");
  const { id } = add("work", 7, { program: "demo.exe", name: "ReaderCreditRegen", claim: "It fills." });
  assert.deepEqual(b.related("work", "how does reader credit work").map(r => r.ref), [`finding:${id}`]);
  assert.equal(b.list({ query: "reader credit" }).found, 1);
  // A program that is named may be another project's.
  assert.equal(b.related("work", "how does reader credit work in other.exe").length, 8);
  assert.match(b.ops.finding_search({ cwd: "work", program: "other.exe", words: "reader credit" }), /1480 more match/);
});

test("a long line without a space holds nobody up", () => {
  const b = book(), from = performance.now();
  b.save();
  assert.deepEqual(b.related("work", "a1".repeat(100_000)), []);
  assert.ok(performance.now() - from < 400);
  // Names are found as before.
  assert.deepEqual(b.related("work", "what lowers the credit in open my demo.exe and lib_z.so.1").map(r => r.ref), ["finding:1"]);
  assert.deepEqual(b.related("third", "what lowers the credit in open my demo.exe and lib_z.so.1").map(r => r.ref), ["finding:1"]);
});

test("a reason that is too long is not cut, and nothing changes", () => {
  const b = book();
  b.save();
  assert.throws(() => b.ops.finding_judge({ finding: 1, status: "wrong", why: "x".repeat(1001) }), { message: '"Why" has 1,001 characters. The most is 1,000.' });
  assert.equal(b.full(1).status, "guess");
  assert.equal(b.ops.finding_judge({ finding: 1, status: "wrong", why: "x".repeat(1000) }).why.length, 1000);
});

test("the person writes one down, changes it and takes it out", () => {
  const b = book(text => text.replace(/sk-\w+/g, "[secret removed]"));
  b.turn(1, "c", "Look at it");
  b.turn(2, "c", "Look at it");
  // It comes from the first of two answers to the same words, by a model whose seller the chat has forgotten.
  const { id } = b.ops.finding_keep({ cwd: "work", ...b.it, proof: "The key is sk-abcdef", by: "two", chat: "c", prompt: "Look at it", before: 0 });
  assert.deepEqual([b.full(id).by, b.full(id).proof, b.full(id).said.ref, b.full(id).here], [TWO, "The key is [secret removed]", "turn:1", true]);
  b.ops.finding_keep({ cwd: "work", ...b.it, finding: id, name: "Drop", proof: "" });
  assert.deepEqual([b.full(id).name, b.list({ query: "drop" }).found, b.list({ query: "takeamount" }).found], ["Drop", 1, 0]);
  assert.match(b.full(id).log[0].old, /^name "TakeAmount"/);
  // Its answer can be forgotten, and the finding stays.
  b.run("DELETE FROM turns");
  assert.equal(b.full(id).said, null);
  b.ops.finding_drop({ finding: id });
  assert.deepEqual([b.full(id), b.list().total, b.one("SELECT count(*) AS n FROM finding_words").n], [null, 0, 0]);
  assert.throws(() => b.save({ claim: "sk-abc is the key" }, ONE) && b.save({ kind: "" }), /kind/);
  assert.equal(b.list().list[0].claim, "[secret removed] is the key");
});

test("what the person typed is never cut short without a word", () => {
  const b = book(text => text.replace(/sk-\w+/g, "[secret removed]")), type = more => b.ops.finding_keep({ cwd: "work", ...b.it, typed: true, ...more });
  assert.throws(() => type({ proof: "x".repeat(6483) }), /"What shows it" has 6,483 characters\. The most is 4,000\./);
  assert.throws(() => type({ claim: "x".repeat(2001) }), /"What was found out" has 2,001/);
  assert.throws(() => type({ name: "x".repeat(201) }), /"Name" has 201/);
  assert.equal(b.list().total, 0);
  // What is as long as it may be, or only longer with a secret or spaces in it, is kept whole.
  const { id } = type({ proof: `${"x".repeat(3984)}sk-${"a".repeat(500)}   ` });
  assert.equal(b.full(id).proof.length, 4000);
  // A model, a list and a file cannot be asked to shorten it.
  assert.equal(b.full(b.save({ name: "Other", address: "", proof: "x".repeat(6483) }).id ?? 2).proof.length, 4000);
});

test("ten thousand are searched at once", () => {
  const b = book();
  b.run("BEGIN");
  const parts = ["Reader", "Ticket", "Render", "Network", "Audio", "Physics", "Input", "Script"];
  for (let i = 0; i < 10_000; i++) b.ops.finding_keep({ cwd: "work", ...b.it, name: `${parts[i % 8]}${parts[(i * 3) % 8]}${i}`, address: `+0x${(4096 + i * 48).toString(16)}`, claim: `Handles the ${parts[(i * 5) % 8]} state number ${i} for the frame. ${"More about it. ".repeat(8)}` });
  b.run("COMMIT");
  const took = job => { const from = performance.now(); job(); return Math.round(performance.now() - from); };
  const times = {
    list: took(() => assert.equal(b.list().found, 10_000)), words: took(() => assert.ok(b.list({ query: "reader state" }).found > 100)), tool: took(() => assert.match(b.ops.finding_search({ cwd: "work", words: "ticket audio" }), /^\[/)),
    near: took(() => assert.match(b.ops.finding_search({ cwd: "work", near: "+0x9000" }), /^Near/)), message: took(() => assert.equal(b.related("work", "Why does the ticket script lose the network state of a reader in every frame when the audio starts?").length, 8)),
    // A long text that somebody pasted, with the question at its end.
    long: took(() => assert.equal(b.related("work", `${Array.from({ length: 60_000 }, (_, i) => `entry${i % 20_000}`).join(" ")}\nWhy does the ticket script lose the reader?`).length, 8)),
  };
  if (process.env.TIMES) console.log(times);
  for (const [name, ms] of Object.entries(times)) assert.ok(ms < 400, `${name} took ${ms} ms`);
});
