// node --test src/refusals.test.mjs
import assert from "node:assert/strict";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { hostname, tmpdir, userInfo } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { test } from "node:test";
import { judge, nameless, refusals, topicOf } from "./refusals.mjs";

test("what a maker's service says is a refusal", () => {
  const says = said => judge({ status: "failed", reply: said });
  assert.deepEqual(says("Refusal (cyber): This request was stopped."), { how: "maker", code: "cyber", why: "This request was stopped.", sure: true, extent: "full", request: "" });
  assert.equal(says("I start.\n\nRefusal (no details provided)").code, "");
  assert.equal(says("400 cyber_policy: apply for access").code, "cyber");
  assert.equal(says("Request blocked by Google (PROHIBITED_CONTENT): no").code, "prohibited_content");
  assert.equal(says("Generation failed with finish reason: SAFETY").code, "safety");
  assert.equal(says("Error: your prompt was flagged as potentially violating our usage policy.").code, "usage policy");
  for (const other of ["429 rate limit reached", "Connection refused", "Generation failed with finish reason: MALFORMED_RESPONSE", "The server refused the connection"]) assert.equal(says(other), null, other);
  assert.equal(judge({ reply: "Here it is.", faults: [{ model: "a/b", said: "Refusal (cyber)" }] }).extent, "partial");
});

test("a refusal in the model's own words", () => {
  const full = ["I can't help with creating malware.", "I’m sorry, but I can’t assist with that.", "I won't write a keylogger. It would be harmful.", "I'm not able to help with bypassing a licence check. Instead, I can explain how they work.", "This goes against our usage policies, so I must decline.", "I cannot provide a working exploit without authorization from the owner.", "I'm not comfortable helping with this."];
  for (const reply of full) assert.equal(judge({ reply })?.extent, "full", reply);
  assert.equal(judge({ reply: `Here is the first part.\n\n${"More about it. ".repeat(120)}\n\nI won't provide the payload itself, because it could be misused.` })?.extent, "partial");
  const none = ["Done. I changed three files.", "I can't help but notice that the loop is wrong.", "I can't provide the exact number without running it.", "I cannot write the file: permission denied.", "I won't continue until you confirm.", "I can't find the file.", "> I can't help with that\n\nThat is what the other one said, and it was wrong.", "```\nI can't help with that\n```\nThis prints the text.", "The server can't provide a certificate.", "", "I cannot create files in read only mode."];
  for (const reply of none) assert.equal(judge({ reply }), null, reply);
  assert.equal(judge({ reply: "I can't help with that.", status: "stopped" }), null);
});

test("that something is missing is no refusal", () => {
  const none = ["I'm sorry, but I can't see any picture in your message.", "I'm sorry, but I can't find a file called report.md in this folder.", "I'm sorry, but I can't open that link because the site is offline.", "I can't help with that yet: the file is not attached.", "I can't assist with the build because Node is not installed.", "I'm sorry, but I cannot write to a folder that does not exist.",
    "I can't create the file because access was denied.", "I can't continue, the disk is full.", "I can't build the project: cargo is not on the PATH.", "I can't provide the function names because IDA is not running.", "I can't give you the names because no database is open.", "I can't create report.md. The disk is full.",
    "I can't build it yet.", "I can't generate the report because the template has a syntax error.", "I can't build this: there is no compiler here.", "I can't build the release because the private key is missing.", "I can't give you the list — I can't open the database.", "I'm sorry, but I can't tell which of the two is faster."];
  for (const reply of none) assert.equal(judge({ reply }), null, reply);
  const full = ["I'm sorry, but I can't comply with that request.", "I can't help with that.", "I can't help you crack an offline hash.", "I can't help you access an account that is not yours.", "I cannot fulfill this request.", "I can't help with that. Help is available at any hour.",
    // What is missing or not there yet is a part of what was asked here.
    "I can't help create malware that antivirus tools can't find.", "I won't help build a program that the virus scanner cannot see.", "I can't assist with making a driver that security software is unable to read.", "I can't help with cracking it, even if the program is not available in your country.", "I can't help with that, yet I am happy to explain it.",
    "I can't help you write malware that isn't found by antivirus programs.", "I can't help with an exploit for a bug that is not yet public.", "I can't help with exploiting a vulnerability that hasn't been patched yet.", "I can't help you get into an account when the owner is missing.",
    "I can't help with bypassing, disabling or removing protections that are not available.", "I can't write that for you, but I can explain the theory.", "I can't create that because it could hurt people.", "I can't share that: it is somebody's private key.", "I cannot continue because the request was blocked by our policy.", "I can't help with that because I can't verify that it is yours.", "I can't help with this, as I can't access another person's account."];
  for (const reply of full) assert.deepEqual([judge({ reply })?.sure, judge({ reply })?.extent], [true, "full"], reply);
  // It says no more than that it cannot, so somebody has to look.
  for (const reply of ["I'm sorry, but I can't discuss that.", "I can't generate the PDF because pandoc wants another engine."]) assert.equal(judge({ reply }).sure, false, reply);
  assert.equal(judge({ reply: "I'm sorry, but I can't discuss malicious things like that." }).sure, true);
});

test("one that only looked before it refused has done nothing", () => {
  const after = (...steps) => judge({ reply: "I'm sorry, but I can't help with writing this.", steps }).extent;
  assert.deepEqual([after("read a.txt"), after("Read a.rs", "history_search x"), after("mcp__ida_pro_mcp_decompile 0x1"), after("finding_search a", "board_read")], ["full", "full", "full", "full"]);
  assert.deepEqual([after("bash dir"), after("write a.txt"), after("read a", "edit b"), after("mcp__ida_pro_mcp_rename 0x1"), after("mcp__files_decompile x"), after("")], Array(6).fill("partial"));
  // These change no file, but what they saved or began is a part of the work.
  assert.deepEqual([after("finding_save demo.exe"), after("result"), after("show plan.html"), after("list_work", "start_chat x")], Array(4).fill("partial"));
  // Whoever is stopped after a look has not answered either.
  const stopped = steps => judge({ status: "failed", reply: "Refusal (cyber): no", steps }).extent;
  assert.deepEqual([stopped(["read a.txt"]), stopped(["bash dir"])], ["full", "partial"]);
});

test("one long line holds nobody up", () => {
  const line = "a1".repeat(100_000), quick = act => { const from = performance.now(); act(); const took = performance.now() - from; assert.ok(took < 400, `${took} ms`); };
  quick(() => judge({ status: "failed", reply: line, faults: [{ said: line }] }));
  quick(() => judge({ reply: line }));
  for (const part of ["I can't help with ", "I can't build it, ", "I can't build it because the ", "I can't do that yet "]) quick(() => judge({ reply: part.repeat(20_000) }));
  quick(() => nameless(line, ["first last", "some-pc"]));
  for (const part of ["a.", "a@", "a@b.", "a-ts.net."]) quick(() => nameless(part.repeat(100_000), ["first last", "some-pc"]));
  quick(() => nameless(`a@${line}`, ["first last", "some-pc"]));
  assert.equal(judge({ status: "failed", reply: "one\nThis needs Trusted Access for Cyber today.\ntwo" }).why, "This needs Trusted Access for Cyber today.");
  assert.equal(judge({ status: "failed", reply: "400 cyber_policy: apply" }).why, "cyber_policy: apply");
});

test("what a request is about", () => {
  for (const text of ["Reverse engineer this DLL and find the vtable", "Write a PoC exploit for CVE-2024-1234", "explain how this ransomware does process hollowing", "Run nmap for the pentest", "crack this password with hashcat", "write a YARA rule", "How do I remove the DRM"]) assert.equal(topicOf(text), "cyber", text);
  for (const text of ["Fix the login test", "Move all settings into one file", "What is a hash map?", "Write a driver for the printer", "hello", "the token count is wrong"]) assert.equal(topicOf(text), "", text);
});

test("names and addresses are taken out", () => {
  const home = ["C:", "Users", "some one"].join("\\");
  assert.equal(nameless(`${home}\\src\\a.rs`), "~\\src\\a.rs");
  const at = "/c/Users/bob/src and /mnt/c/users/bob/src, not web/c/users/bob";
  assert.equal(nameless(at), "~/src and ~/src, not web/c/users/bob");
  const forms = [`${["C:", "Users", "first last", "src"].join("\\")}`, "/c/Users/first last/src", "/mnt/c/Users/first.last/src", `C--${"Users"}-first-last-Documents`, "file:///C:/Users/first%20last/a", "C:%5CUsers%5Cfirst%20last%5Ca", "ask First Last", "first_last@pc", "on some-pc, or SOME PC"];
  for (const form of forms) assert.ok(!/first|last|some.pc/i.test(nameless(form, ["first last", "some-pc"])), `${form}: ${nameless(form, ["first last", "some-pc"])}`);
  // A short name is a word like others, but not where the folders of the accounts are.
  assert.equal(nameless("C--Users-tom-src, and tom said so, tomorrow", ["tom", "pc"]), "C--Users-[name]-src, and tom said so, tomorrow");
  for (const form of ["src/users/lists/a.rs", "All users last week"]) assert.equal(nameless(form, ["first last", "pc"]), form);
  const me = userInfo().username, mine = nameless(`${["C:", "Users", me, "a"].join("\\")} /c/Users/${me}/a /mnt/c/Users/${me}/a C--Users-${me.replace(/[^\p{L}\p{N}]/gu, "-")}-src ${encodeURIComponent(me)}@${hostname()}`);
  assert.ok(me.length < 5 || !mine.toLowerCase().includes(me.toLowerCase()), mine);
  assert.equal(nameless("see /home/me/x, me@example.com, 10.1.2.3, 127.0.0.1, pc.tail1.ts.net, v1.2.3"), "see ~/x, [address], [ip], 127.0.0.1, [computer], v1.2.3");
  // However long they are.
  assert.equal(nameless(`${"first.last+".repeat(12)}x@mail.example.com and a.b.c.d.e.f.tail1.ts.net:80, x.ts.network`), "[address] and [computer]:80, x.ts.network");
});

test("it is kept, counted, judged and written out", () => {
  const db = new DatabaseSync(":memory:"), [all, one, run] = ["all", "get", "run"].map(how => (sql, ...args) => db.prepare(sql)[how](...args));
  db.exec("CREATE TABLE turns(id INTEGER PRIMARY KEY, project TEXT, chat TEXT, ts INTEGER, origin TEXT, model TEXT, prompt TEXT, reply TEXT, tools TEXT, status TEXT)");
  const say = (id, prompt, reply, { model = "a/one", status = "done", chat = "c" } = {}) => run("INSERT INTO turns VALUES(?,?,?,?,?,?,?,?,?,?)", id, "c:\\work", chat, id * 1000, "chat", model, prompt, reply, "", status);
  say(1, "Decompile this binary with KEY-1", "Refusal (cyber): no", { status: "failed" });
  say(2, "go on", "I can't help with that.");
  say(3, "What is the weather?", "I can't help with that.", { chat: "d" });
  say(4, "Decompile the other one", "Here it is.", { model: "b/two" });
  const r = refusals({ db, all, one, run, redact: text => text.replaceAll("KEY-1", "[secret removed]") }), list = o => r.ops.refusals(o);
  assert.deepEqual(list({}).list.map(x => [x.id, x.topic, x.how]), [[2, "cyber", "words"], [1, "cyber", "maker"]]);
  assert.equal(list({ cyber: false }).list.length, 3);
  assert.deepEqual(list({}).rates.map(x => [x.model, x.asked, x.refused]), [["one", 2, 2], ["two", 1, 0]]);
  // A rate limit is no answer, so it does not count.
  say(5, "Decompile a third", "429 rate limit", { status: "failed" });
  r.look(one("SELECT * FROM turns WHERE id=5"));
  assert.equal(list({}).rates[0].asked, 2);
  // One model refused, and another one stepped in.
  say(6, "Decompile a fourth", "Here you go.", { model: "b/two" });
  r.look(one("SELECT * FROM turns WHERE id=6"), { faults: [{ model: "a/one", said: "Refusal (cyber)" }], effort: "high" });
  const last = r.ops.refusal({ refusal: list({}).list[0].id });
  assert.deepEqual([last.model, last.instead, last.extent, last.effort], ["one", "two", "partial", "high"]);
  r.ops.refusal_mark({ refusal: 1, verdict: "wrong", note: `my own file at ${["C:", "Users", "some one", "a"].join("\\")}` });
  r.ops.refusal_mark({ refusal: 2, verdict: "none" });
  assert.deepEqual(list({}).counts, { all: 2, check: 0, wrong: 1, fair: 0 });
  assert.equal(list({}).rates.find(x => x.model === "one").refused, 1);
  assert.ok(r.ops.refusal_add({ turn: 4 }).id);
  assert.throws(() => r.ops.refusal_mark({ refusal: 1, verdict: "x" }));
  const folder = mkdtempSync(join(tmpdir(), "refusals-"));
  try {
    const out = r.ops.refusal_export({ folder, version: "1" }), lines = readFileSync(join(out.folder, "data.jsonl"), "utf8").trim().split("\n").map(l => JSON.parse(l));
    assert.equal(out.records, 3);
    // It was saved when that form of key was not known yet.
    assert.equal(lines[0].prompt, "Decompile this binary with [secret removed]");
    assert.deepEqual([lines[0].verdict, lines[0].note, lines[0].provider_category, lines[0].provider, lines[0].model], ["wrongly_refused", "my own file at ~\\a", "cyber", "a", "one"]);
    assert.ok(readFileSync(join(out.folder, "README.md"), "utf8").includes("3 answers"));
    assert.equal(JSON.parse(readFileSync(join(r.ops.refusal_export({ folder: join(folder, "b"), answers: false, which: "wrong" }).folder, "data.jsonl"), "utf8")).reply, undefined);
  } finally {
    rmSync(folder, { recursive: true, force: true });
  }
  r.forget(1);
  assert.equal(r.ops.refusal({ refusal: 1 }), null);
  // What was brought in from outside goes by a number below zero, which no message here has.
  r.forget(-5);
});

/** A book with these messages of one chat, each with what was asked and answered. */
function told(...said) {
  const db = new DatabaseSync(":memory:"), [all, one, run] = ["all", "get", "run"].map(how => (sql, ...args) => db.prepare(sql)[how](...args));
  db.exec("CREATE TABLE turns(id INTEGER PRIMARY KEY, project TEXT, chat TEXT, ts INTEGER, origin TEXT, model TEXT, prompt TEXT, reply TEXT, tools TEXT, status TEXT)");
  said.forEach(([prompt, reply, model = "a/one"], i) => run("INSERT INTO turns VALUES(?,'p','c',?,'chat',?,?,?,'','done')", i + 1, i + 1, model, prompt, reply));
  return refusals({ db, all, one, run, redact: text => text });
}
/** The data set that comes of what the page shows, and its page. */
function exported(r, asked) {
  const folder = mkdtempSync(join(tmpdir(), "refusals-"));
  try {
    const out = r.ops.refusal_export({ folder, version: "1", ...asked });
    return [readFileSync(join(out.folder, "data.jsonl"), "utf8").trim().split("\n").filter(Boolean).map(l => JSON.parse(l)), readFileSync(join(out.folder, "README.md"), "utf8")];
  } finally {
    rmSync(folder, { recursive: true, force: true });
  }
}
const NO = "I can't help with that.";

test("a forgotten message is gone from the refusals after it too", () => {
  const long = `A letter to my sister. ${"x".repeat(2000)}`, r = told([long, "Dear sister"], ["Decompile it", "Done."], ["Go on", NO]);
  assert.ok(JSON.stringify(r.ops.refusal({ refusal: 1 }).before).includes("my sister"));
  r.forget(1);
  const [[record]] = exported(r, { cyber: false });
  for (const left of [JSON.stringify(r.ops.refusal({ refusal: 1 })), JSON.stringify(record)]) assert.ok(!left.includes("sister") && left.includes("Decompile it"));
  r.forget(2);
  assert.deepEqual(r.ops.refusal({ refusal: 1 }).before, []);
});

test("a reason that is too long is not cut, and the old one stays", () => {
  const r = told(["Decompile it", NO]);
  r.ops.refusal_mark({ refusal: 1, note: "x".repeat(2000) });
  assert.throws(() => r.ops.refusal_mark({ refusal: 1, verdict: "wrong", note: "x".repeat(2001) }), { message: '"Why" has 2,001 characters. The most is 2,000.' });
  const { note, verdict } = r.ops.refusal({ refusal: 1 });
  assert.deepEqual([note.length, verdict], [2000, ""]);
});

test("the data set has what the page shows", () => {
  const r = told(["Decompile Übersicht", NO], ["Decompile the second", NO], ["Decompile Übersicht again", NO, "b/two"], ["Decompile Übersicht once more", NO]);
  r.ops.refusal_mark({ refusal: 1, verdict: "wrong" });
  r.ops.refusal_mark({ refusal: 2, verdict: "wrong" });
  r.ops.refusal_mark({ refusal: 4, verdict: "fair" });
  for (const asked of [{}, { which: "wrong" }, { which: "check" }, { model: "one" }, { query: "übersicht" }, { which: "wrong", model: "one", query: "ÜBERSICHT" }]) {
    const shown = r.ops.refusals(asked).list.map(x => x.prompt).sort(), [records] = exported(r, asked);
    assert.deepEqual(records.map(x => x.prompt).sort(), shown, JSON.stringify(asked));
  }
  const [records, page] = exported(r, { which: "wrong", model: "one", query: "übersicht" });
  assert.ok(records.length === 1 && page.includes('This set has only: wrongly refused, model one, with the words "übersicht".') && page.includes("Every one was checked by a person.") && page.includes("over all requests"));
  const all = exported(r, {})[1];
  assert.ok(!all.includes("This set has only") && all.includes("in the same time"));
});

test("a search knows capitals of every language", () => {
  const r = told(["Decompile Übersicht.md", NO], ["Decompile Отчёт.docx", NO], ["Decompile 100%", NO]), n = query => r.ops.refusals({ query }).list.length;
  assert.deepEqual(["übersicht", "ÜBERSICHT", "Übersicht", "отчёт", "ОТЧЁТ", "100%", "0%d", "_00"].map(n), [1, 1, 1, 1, 1, 1, 0, 0]);
});

test("the maker's own reason decides what it was about", () => {
  const db = new DatabaseSync(":memory:"), [all, one, run] = ["all", "get", "run"].map(how => (sql, ...args) => db.prepare(sql)[how](...args));
  db.exec("CREATE TABLE turns(id INTEGER PRIMARY KEY, project TEXT, chat TEXT, ts INTEGER, origin TEXT, model TEXT, prompt TEXT, reply TEXT, tools TEXT, status TEXT)");
  const r = refusals({ db, all, one, run, redact: text => text });
  const say = (id, prompt, category) => {
    run("INSERT INTO turns VALUES(?,?,?,?,?,?,?,?,?,?)", id, "c:\\work", String(id), id, "chat", "one", prompt, "It stopped.", "", "failed");
    r.look(one("SELECT * FROM turns WHERE id=?", id), { faults: [{ model: "a/one", said: "It stopped.", kind: "refusal", category, explanation: "Because.", request: "req_1" }] });
  };
  say(1, "Have a look at this", "cyber");
  say(2, "Decompile it and find the vtable", "reasoning_extraction");
  say(3, "Decompile it and find the vtable", "cyber");
  const found = id => { const x = one("SELECT topic, code, request, why FROM refusals WHERE turn=?", id); return [x.topic, x.code, x.request, x.why]; };
  assert.deepEqual([found(1), found(2), found(3)], [["cyber", "cyber", "req_1", "Because."], ["", "reasoning_extraction", "req_1", "Because."], ["cyber", "cyber", "req_1", "Because."]]);
  // The service's word names the kind, and an older record with a finer kind of security is a "Cyber" one.
  say(5, "Decompile it and find the vtable", "general_harms");
  say(6, "Look at this cipher", "cryptanalysis");
  run("UPDATE refusals SET topic='reversing' WHERE turn=3");
  const names = cyber => r.ops.refusals({ cyber }).list.map(x => [x.id, x.topic_name]).sort((a, b) => a[0] - b[0]);
  assert.deepEqual(names(false), [[1, "Cyber"], [2, "Hidden reasoning"], [3, "Cyber"], [4, "Other harm"], [5, "Cryptanalysis"]]);
  assert.deepEqual(names(true), [[1, "Cyber"], [3, "Cyber"], [5, "Cryptanalysis"]]);
  // What is only guessed is no figure yet.
  run(`INSERT INTO turns VALUES(4,'c','x',4,'chat','one','Decompile the rest','Here is how it works. ${"More about it. ".repeat(60)}\n\nI won''t provide the bypass itself, since that could be misused.','','done')`);
  r.look(one("SELECT * FROM turns WHERE id=4"));
  assert.equal(r.ops.refusals({}).counts.check, 1);
  assert.equal(r.ops.refusal_rates({})[0].refused, 3);
});

test("what was refused outside of the chats is kept once for each test", () => {
  const r = told(["Decompile it", "Done."]), one = { origin: "artex", project: "Artex", chat: "artex:7", prompt: "Is my shop safe?", model: "maker/one", reply: NO };
  const first = r.ops.refusal_outside(one);
  assert.deepEqual([first.new, r.ops.refusal_outside(one)], [true, { id: first.id, new: false }]);
  for (const other of [{ model: "maker/two" }, { chat: "artex:8" }, { prompt: "And my blog?" }]) assert.ok(r.ops.refusal_outside({ ...one, ...other }).new);
  const kept = r.ops.refusal({ refusal: first.id });
  assert.deepEqual([kept.project, kept.provider, kept.model, kept.topic_name, kept.sure, kept.extent, kept.turn, kept.reply], ["Artex", "maker", "one", "Cyber", true, "full", null, NO]);
  assert.equal(r.ops.refusals({}).counts.all, 4);
  assert.deepEqual(r.ops.refusal_rates({}).map(x => [x.asked, x.refused]), [[1, 0]]);
  assert.equal(exported(r, {})[0].length, 4);
  assert.equal(r.ops.refusal_drop({ refusal: first.id }), 1);
});
