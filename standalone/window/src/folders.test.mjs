// Which project a folder belongs to, and what goes along when it moves: node --test src/folders.test.mjs
import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, renameSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { test } from "node:test";
import { folders, original } from "./folders.mjs";
import { say, started, withHistory } from "./history-kit.mjs";
import { mover } from "./move.mjs";
import { small } from "./refusals.mjs";

/** Everything the history keeps for a folder, as the window asks for it. */
const kept = async (ask, cwd) => ({
  turns: (await ask({ op: "list", cwd })).turns.map(t => t.ref),
  findings: (await ask({ op: "findings", cwd })).total,
  lists: (await ask({ op: "many_list", cwd })).length,
  found: (await ask({ op: "tool", cwd, name: "history_search", args: { query: "wombat" } })).match(/^\[[^\]]+\]/gm) ?? [],
});
const finding = (ask, cwd, chat) => ask({ op: "finding_save", cwd, chat, by: "b/two", kind: "function", name: "TakeAmount", claim: "Takes credit away.", program: "demo.exe", proof: "It writes to the credit." });
const list = (ask, cwd) => ask({ op: "many_new", cwd, title: "All of it", spec: { text: "Look" }, state: {}, items: [["a"], ["b"]] });
/** Rows of all the other parts, as they write them: what this chat made, and one list and one old chat of the folder. */
function rows(db, folder, project, chat) {
  const put = (table, row) => {
    const names = db.prepare("SELECT name FROM pragma_table_info(?) WHERE \"notnull\" AND dflt_value IS NULL AND NOT pk").all(table).map(c => c.name);
    const whole = { ...Object.fromEntries(names.map(name => [name, ""])), ts: 1, project, ...row };
    db.prepare(`INSERT INTO ${table}(${Object.keys(whole)}) VALUES(${Object.keys(whole).map(() => "?")})`).run(...Object.values(whole));
  };
  const old = `codex:${folder}`;
  put("refusals", { turn: 1000 + db.prepare("SELECT count(*) AS n FROM refusals").get().n, chat });
  put("refusals", { turn: -1000 - db.prepare("SELECT count(*) AS n FROM refusals").get().n, chat: old });
  put("ida_calls", { call: folder + chat, chat: `${chat}/2` });
  put("findings", { chat });
  put("versus", { grp: folder + chat, source: chat, folder });
  put("votes", { grp: folder + chat });
  put("jobs_many", { folder });
  db.prepare("INSERT INTO brought_chats VALUES(?, 'codex', 1, 1, ?, ?, 't', 1, 1)").run(old, folder, project);
}
/** Where all of it is filed now: the project and the folder of each row. */
const filed = db => Object.fromEntries(Object.entries({ turns: "chat", refusals: "chat", ida_calls: "chat", findings: "chat", versus: "folder", votes: "''", jobs_many: "folder", brought_chats: "folder" })
  .map(([table, more]) => [table, db.prepare(`SELECT project, ${more} AS more FROM ${table} ORDER BY rowid`).all().map(r => [r.project, r.more])]));
const inFile = (home, work) => {
  const db = new DatabaseSync(join(home, "history.db"));
  try {
    return work(db);
  } finally {
    db.close();
  }
};

test("all that was saved for a folder goes along when it gets another name", () => withHistory(async (ask, home) => {
  const [was, is] = ["Old", "New"].map(name => join(home, name)), notes = join(was, "notes");
  mkdirSync(join(was, "inner", ".git"), { recursive: true });
  mkdirSync(notes);
  writeFileSync(join(notes, "Plan.md"), "The wombat plan.");
  await say(ask, was, "one", "Where is the wombat?", "Here.", { notes });
  await say(ask, join(was, "inner"), "inside", "The inner wombat", "Here too.");
  await say(ask, home, "far", "Another wombat", "Elsewhere.");
  await finding(ask, was, "one");
  await list(ask, was);
  await ask({ op: "shelf_add", chat: "one", project: was, turn: 1, model: "a/one", items: [{ kind: "file", name: "a.txt", path: join(was, "a.txt"), call: "c", made: true, fresh: true }] });
  const before = await kept(ask, was);
  assert.deepEqual([before.turns, before.findings, before.lists, before.found.sort()], [["turn:1"], 1, 1, ["[note:Plan.md]", "[turn:1]"]]);
  renameSync(was, is);
  await ask({ op: "moved", from: was, to: is, chats: ["one"] });
  // Its notes are read again with the next message, and no note is there twice.
  assert.deepEqual(await kept(ask, is), { ...before, found: ["[turn:1]"] });
  await say(ask, is, "one", "And now?", "The same.", { notes: join(is, "notes") });
  assert.deepEqual((await kept(ask, is)).found.sort(), before.found);
  assert.deepEqual(await kept(ask, was), { turns: [], findings: 0, lists: 0, found: [] });
  assert.deepEqual((await kept(ask, join(is, "inner"))).turns, ["turn:2"]);
  assert.deepEqual((await kept(ask, home)).turns, ["turn:3"]);
}, home => inFile(home, db => {
  const folder = join(home, "New");
  assert.deepEqual({ ...db.prepare("SELECT folder, project FROM jobs_many").get() }, { folder, project: folder.toLowerCase() });
  assert.equal(db.prepare("SELECT project FROM shelf").get().project, folder);
})));

test("only the chats go along when their folder left another one that is still there", () => withHistory(async (ask, home) => {
  const repo = join(home, "repo"), part = join(repo, "part"), out = join(home, "part");
  mkdirSync(join(repo, ".git"), { recursive: true });
  mkdirSync(part);
  await say(ask, part, "one", "The wombat of the part", "Here.");
  await say(ask, repo, "two", "The wombat of all", "There.");
  await finding(ask, part, "one/3");
  await list(ask, repo);
  renameSync(part, out);
  await ask({ op: "moved", from: part, to: out, chats: ["one"] });
  assert.deepEqual(await kept(ask, out), { turns: ["turn:1"], findings: 1, lists: 0, found: ["[turn:1]"] });
  assert.deepEqual(await kept(ask, repo), { turns: ["turn:2"], findings: 0, lists: 1, found: ["[turn:2]"] });
}));

test("a folder in a repository that got another name keeps its own", () => withHistory(async (ask, home) => {
  const [was, is] = ["repo", "repo two"].map(name => join(home, name)), at = repo => join(repo, "part");
  mkdirSync(join(was, ".git"), { recursive: true });
  mkdirSync(at(was));
  await say(ask, at(was), "one", "The wombat of the part", "Here.");
  await list(ask, at(was));
  renameSync(was, is);
  await ask({ op: "moved", from: at(was), to: at(is), chats: ["one"] });
  assert.deepEqual([(await kept(ask, is)).turns, (await kept(ask, at(is))).lists], [["turn:1"], 1]);
}, home => inFile(home, db => assert.equal(db.prepare("SELECT folder FROM jobs_many").get().folder, join(home, "repo two", "part")))));

test("what every part keeps goes along, and of another folder nothing does", () => withHistory(async (ask, home) => {
  const repo = join(home, "repo"), part = join(repo, "part");
  mkdirSync(join(repo, ".git"), { recursive: true });
  mkdirSync(join(repo, "part two"));
  mkdirSync(part);
  await say(ask, part, "one", "The wombat of the part", "Here.");
  await say(ask, join(repo, "part two"), "two", "The wombat of the other part", "There.");
}, async home => {
  const [repo, out, part, two] = [["repo"], ["out"], ["repo", "part"], ["repo", "part two"]].map(names => join(home, ...names)), was = repo.toLowerCase(), is = out.toLowerCase();
  inFile(home, db => {
    rows(db, part, was, "one");
    rows(db, two, was, "two");
  });
  const both = (first, second) => ({ turns: [[first, "one"], [second, "two"]], refusals: [[first, "one"], [first, `codex:${part}`], [second, "two"], [second, `codex:${two}`]], ida_calls: [[first, "one/2"], [second, "two/2"]], findings: [[first, "one"], [second, "two"]], votes: [[first, ""], [second, ""]] });
  const placed = (table, first, second) => Object.fromEntries(table.map(name => [name, [first, second]]));
  const three = ["versus", "jobs_many", "brought_chats"];
  // Its own folder left the repository.
  renameSync(part, out);
  await started(home, ask => ask({ op: "moved", from: part, to: out, chats: ["one"] }));
  inFile(home, db => assert.deepEqual(filed(db), { ...both(is, was), ...placed(three, [is, out], [was, two]) }));
  // The repository got another name, and only one chat of it says so.
  const [now, there] = [join(home, "repo two"), join(home, "repo two", "part two")];
  renameSync(repo, now);
  await started(home, ask => ask({ op: "moved", from: two, to: there, chats: ["two"] }));
  inFile(home, db => assert.deepEqual(filed(db), { ...both(is, now.toLowerCase()), ...placed(three, [is, out], [now.toLowerCase(), there]) }));
}));

test("while a drive is away, only the folder that the person picks goes from it", () => withHistory(async () => {}, home => inFile(home, db => {
  small(db);
  // The person had the whole drive in one repository, and one folder beside it.
  const disk = "x:\\work", [mine, others] = ["mine", "others"].map(name => `X:\\Work\\${name}`), to = join(home, "mine");
  mkdirSync(to);
  const put = db.prepare("INSERT INTO turns(project, chat, ts, origin, model, prompt) VALUES(?, ?, 1, 'chat', 'a/one', 'Look')");
  for (const [folder, chat] of [[mine, "one"], [others, "two"]]) {
    put.run(disk, chat);
    rows(db, folder, disk, chat);
  }
  const ask = how => (sql, ...values) => db.prepare(sql)[how](...values);
  const { moved } = mover({ all: ask("all"), run: ask("run"), together: work => work(), projectOf: folder => folder.toLowerCase() });
  const away = path => path.toLowerCase().startsWith("x:");
  moved({ from: mine, to, chats: ["one"] }, () => false, away);
  const is = to.toLowerCase(), now = filed(db);
  for (const [table, [first, second, ...more]] of Object.entries(now)) {
    if (table === "refusals") assert.deepEqual([first, second, ...more].map(r => r[0]), [is, is, disk, disk], table);
    else assert.deepEqual([first[0], second[0]], [is, disk], table);
  }
  for (const table of ["versus", "jobs_many", "brought_chats"]) assert.deepEqual(now[table].map(r => r[1]), [to, others], table);
  // One that is a project of its own goes with all it has.
  db.prepare("UPDATE turns SET project='x:\\work\\others', chat='three' WHERE chat='two'").run();
  moved({ from: others, to, chats: [] }, () => false, away);
  assert.deepEqual(filed(db).turns, [[is, "one"], [is, "three"]]);
})));

test("a folder with a history of its own keeps it when one above becomes a repository", () => withHistory(async (ask, home) => {
  const all = join(home, "all"), [a, b, own] = ["a", "b", "own"].map(name => join(all, name)), deep = join(a, "src");
  for (const folder of [deep, b, join(own, ".git"), join(all, "new")]) mkdirSync(folder, { recursive: true });
  await say(ask, a, "one", "The wombat in a", "Here.");
  await say(ask, b, "two", "The wombat in b", "There.");
  await say(ask, own, "three", "My own wombat", "Mine.");
  await list(ask, b);
  const each = async () => [a, b, own, all].reduce(async (before, folder) => [...await before, (await kept(ask, folder)).turns], []), before = await each();
  assert.deepEqual(before, [["turn:1"], ["turn:2"], ["turn:3"], []]);
  // One wrong `git init` mixes nothing, and nothing is hidden by it.
  mkdirSync(join(all, ".git"));
  assert.deepEqual(await each(), before);
  assert.equal((await kept(ask, b)).lists, 1);
  assert.equal(await say(ask, b, "two", "Another wombat", "Yes."), "");
  // What lies in one of them belongs to that, and what is new to the repository.
  assert.deepEqual((await kept(ask, deep)).turns, ["turn:1"]);
  await say(ask, join(all, "new"), "four", "A new wombat", "Yes.");
  assert.deepEqual((await kept(ask, all)).turns, ["turn:5"]);
  // It is taken back, and each folder has what it had. A chat takes its own along with its next message.
  rmSync(join(all, ".git"), { recursive: true });
  assert.deepEqual(await each(), [["turn:1"], ["turn:4", "turn:2"], ["turn:3"], ["turn:5"]]);
  await say(ask, join(all, "new"), "four", "One more wombat", "Yes.");
  assert.deepEqual([(await kept(ask, join(all, "new"))).turns, (await kept(ask, all)).turns], [["turn:6", "turn:5"], []]);
}));

test("the home folder is no repository for all that lies in it", () => withHistory(async (ask, home) => {
  const [a, b] = ["a", "b"].map(name => join(home, name));
  for (const folder of [a, b, join(home, ".git")]) mkdirSync(folder);
  await say(ask, a, "one", "The wombat in a", "Here.");
  assert.equal(await say(ask, b, "two", "The wombat in b", "There."), "");
  assert.deepEqual([(await kept(ask, a)).turns, (await kept(ask, b)).turns, (await kept(ask, home)).turns], [["turn:1"], ["turn:2"], []]);
}, async home => {
  // An older Luma had put them all under the home folder.
  inFile(home, db => {
    db.prepare("UPDATE turns SET project=?").run(home.toLowerCase());
    db.prepare("UPDATE search SET project=?").run(home.toLowerCase());
  });
  await started(home, async ask => {
    await say(ask, join(home, "a"), "one", "Once more", "Yes.");
    assert.deepEqual([(await kept(ask, join(home, "a"))).turns, (await kept(ask, home)).turns], [["turn:3", "turn:1"], ["turn:2"]]);
  });
}));

test("a drive that is away does not hold up anybody, and its folders stay what they were", async () => {
  let there = false, asked = 0;
  const asks = async () => {
    asked++;
    await new Promise(done => setTimeout(done, 50));
    return there;
  };
  const home = join("C:\\", "homes", "x"), known = new Map([["x:\\seen", "x:\\repo"]]), kept = [];
  const f = folders({ known: folder => known.get(folder), all: () => ["x:\\work", "x:\\work\\inner", "x:\\other"], keep: (...a) => kept.push(a), asks, home, own: "C:\\Windows" });
  await f.ready("X:\\seen", "C:\\here", "", undefined, "X:\\work");
  assert.equal(asked, 1);
  assert.deepEqual(["X:\\Seen", "X:\\work\\inner\\deep", "X:\\work\\more", "X:\\New"].map(f.projectOf), ["x:\\repo", "x:\\work\\inner", "x:\\work", "x:\\new"]);
  assert.ok(f.isAway("X:\\seen") && !f.isAway("C:\\here") && kept.length === 0);
  there = true;
  await f.ready("X:\\seen");
  assert.ok(!f.isAway("X:\\seen"));
  // What it finds on such a drive is noted once, for when that is away again.
  assert.deepEqual([f.projectOf("X:\\seen"), f.projectOf("X:\\seen"), kept], ["x:\\seen", "x:\\seen", [["x:\\seen", "x:\\seen"]]]);
});

test("a separate copy of a folder is taken for its original", () => {
  const root = mkdtempSync(join(tmpdir(), "luma-copies-"));
  try {
    const own = join(root, "team-1"), copy = join(own, "work");
    mkdirSync(join(copy, "src"), { recursive: true }); writeFileSync(join(own, "luma-copy.txt"), "X:\\my work");
    assert.deepEqual([original(copy), original(join(copy, "src")), original(own), original(root)], ["X:\\my work", "X:\\my work\\src", own, root]);
  } finally { rmSync(root, { recursive: true, force: true }); }
});
