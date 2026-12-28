// A damaged file with messages is set aside, and what can be read goes on: node --test src/mend.test.mjs
import assert from "node:assert/strict";
import { closeSync, copyFileSync, cpSync, existsSync, mkdirSync, openSync, readFileSync, readdirSync, renameSync, statSync, truncateSync, writeFileSync, writeSync } from "node:fs";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { test } from "node:test";
import { say, started, withHistory } from "./history-kit.mjs";
import { asides, damaged, mend, tidy } from "./mend.mjs";

const TURNS = 400;
const list = (ask, cwd, query = "") => ask({ op: "list", cwd, query });
const aside = home => asides(join(home, "history.db"));
/** What the person was told, without that it takes a while. */
const said = told => told.flatMap(line => line.say ?? []);

/** A file with messages, a refusal, a finding, a list and an old chat, before it is damaged. */
async function fill(ask, home) {
  for (let i = 1; i <= TURNS; i++) await say(ask, home, `chat ${i % 9}`, `Question ${i} about marker${i}`, i === 7 ? "I'm sorry, but I can't help with that request." : `Answer ${i} of GetTakeDamage. ${"word ".repeat(100)}`, { tokens: 0 });
  await say(ask, home, "chat", "Look at it", "Seen.", { origin: ".check", tokens: 0 });
  await ask({ op: "finding_save", cwd: home, chat: "x", by: "b/two", kind: "function", name: "TakeDamage", claim: "Takes health away.", program: "game.exe", proof: "It writes to the health." });
  await ask({ op: "many_new", cwd: home, title: "All of it", spec: { text: "Look" }, state: {}, items: Array.from({ length: 50 }, (_, i) => [`item ${i}`]) });
  const folder = join(home, ".claude", "projects", "C--work"), file = join(folder, "one.jsonl"), line = (type, uuid, message, more) => JSON.stringify({ type, uuid, timestamp: "2026-01-05T10:00:00.000Z", sessionId: "s", message, ...more });
  mkdirSync(folder, { recursive: true });
  writeFileSync(file, `${line("user", "u1", { role: "user", content: "Where is the giraffe?" }, { cwd: home })}\n${line("assistant", "a1", { id: "m", role: "assistant", model: "claude-test", content: [{ type: "text", text: "In the zoo." }], stop_reason: "end_turn" }, { parentUuid: "u1" })}\n`);
  assert.equal((await ask({ op: "brought_add", source: "claude-code", file })).news, 1);
}
/** Writes zeros over pages of the file. */
function zero(file, page, many = 1) {
  const at = openSync(file, "r+");
  writeSync(at, Buffer.alloc(4096 * many), 0, 4096 * many, page * 4096);
  closeSync(at);
}
const inFile = (file, work) => {
  const db = new DatabaseSync(file, { readOnly: true });
  try {
    return work(db);
  } finally {
    db.close();
  }
};
const rootOf = (file, name) => inFile(file, db => db.prepare("SELECT rootpage FROM sqlite_master WHERE name=?").get(name).rootpage - 1);
/** The pages that hold the lines of a table. */
const leaves = (file, name) => inFile(file, db => db.prepare("SELECT pageno FROM dbstat WHERE name=? AND pagetype='leaf' ORDER BY path").all(name).map(p => p.pageno - 1));
/** All that has words can be found again, also by the middle of one. */
async function findable(ask, home, what) {
  assert.equal((await list(ask, home, "marker*")).turns.length, 100, what);
  assert.equal((await list(ask, home, "takedam")).turns.length, 100, what);
  assert.match(await ask({ op: "tool", cwd: home, name: "history_search", args: { query: "marker300" } }), /\[turn:300\]/, what);
  assert.equal((await ask({ op: "findings", cwd: home, query: "health" })).total, 1, what);
  assert.equal((await ask({ op: "brought_list", query: "giraffe zoo" })).length, 1, what);
}

test("what can still be read of a damaged file is saved, and numbers are never given out twice", () => withHistory(fill, async home => {
  const file = join(home, "history.db"), pages = Math.floor(statSync(file).size / 4096), some = leaves(file, "turns");
  const all = "Luma saved what could still be read: 400 messages, 1 old chat, 1 finding and 1 list.", none = "nothing in it could be read, so Luma began a new one. Your chats are still there.";
  const cases = {
    "the first page": [f => zero(f, 0), 0, 0, none],
    "the root of the messages": [f => zero(f, rootOf(f, "turns")), 0, 0, "none of the messages in it could be read. Your chats are still there. Luma saved the rest: 1 old chat, 1 finding and 1 list."],
    "pages of the messages": [f => [0.1, 0.4, 0.9].forEach(part => zero(f, some[Math.floor(some.length * part)])), TURNS - 3 * 10, TURNS - 3, "messages, 1 old chat, 1 finding and 1 list."],
    "the index of the words": [f => zero(f, rootOf(f, "search_data")), TURNS, TURNS, all],
    "one letter in the list of tables": [f => {
      const bytes = readFileSync(f);
      for (let at = -1; (at = bytes.indexOf("CREATE TRIGGER shelf_gone", at + 1)) >= 0;) bytes[at + 8] = 88;
      writeFileSync(f, bytes);
    }, TURNS, TURNS, all],
    "a page of the list of tables": [f => zero(f, leaves(f, "sqlite_schema").at(-1)), TURNS, TURNS, "Luma saved what could still be read: 400 messages"],
    "the last quarter of the file": [f => truncateSync(f, Math.floor(pages * 0.75) * 4096), 100, TURNS, "Luma saved what could still be read: "],
  };
  for (const [what, [harm, least, most, words]] of Object.entries(cases)) {
    const own = join(home, what);
    mkdirSync(own);
    copyFileSync(file, join(own, "history.db"));
    harm(join(own, "history.db"));
    await started(own, async (ask, _, told) => {
      let { total } = await list(ask, home);
      const { turn } = await ask({ op: "begin", cwd: home, chat: "new", model: "a/one", prompt: "Something new", tokens: 1200 });
      await list(ask, home, "marker*");
      // Some damage shows only once that place is read.
      if (what === "pages of the messages") ({ total } = await ask({ op: "list", cwd: home, most: TURNS + 9 }));
      if (what === "pages of the messages") total--;
      console.log(what, total, said(told)[0]);
      assert.ok(total >= least && total <= most, `${what}: ${total}`);
      const [text, ...more] = said(told);
      assert.ok(more.length === 0 && text?.includes(words) && text.endsWith(`The damaged file is kept as ${aside(own)[0]}. Settings shows it under “OMP and Vault”.`), `${what}: ${text}`);
      assert.match(told[0].wait, /your next message waits for it/);
      assert.ok(turn > TURNS && (await ask({ op: "begin", cwd: home, chat: "new", model: "a/one", prompt: "Once more", tokens: 0 })).turn > 10_000, `${what}: ${turn}`);
      if (least === TURNS && !what.startsWith("a page")) await findable(ask, home, what);
    });
    assert.deepEqual([aside(own).length, existsSync(join(own, "history.db.new"))], [1, false], what);
  }
}));

test("damage that shows while it runs is mended too, and the request is answered", () => withHistory(fill, async home => {
  const file = join(home, "history.db"), old = join(home, "old");
  mkdirSync(old);
  copyFileSync(file, join(old, "history.db"));
  await started(home, async (ask, _, told) => {
    const some = leaves(file, "turns");
    for (const part of [0.1, 0.4, 0.6]) zero(file, some[Math.floor(some.length * part)]);
    const { total, turns } = await ask({ op: "list", cwd: home, most: TURNS });
    assert.ok(total > TURNS - 40 && total < TURNS && turns.length === total, `${total}`);
    const { turn } = await ask({ op: "begin", cwd: home, chat: "new", model: "a/one", prompt: "Something new", tokens: 1200 });
    assert.ok(said(told).length === 1 && turn > 10_000 && aside(home).length === 1);
  });
  // What takes long answers later. It says that it failed, and the next one works.
  await started(old, async (ask, _, told) => {
    for (const page of leaves(join(old, "history.db"), "brought")) zero(join(old, "history.db"), page);
    assert.match(await ask.wrong({ op: "brought_read", chat: "claude-code:one" }), /malformed/);
    assert.equal((await list(ask, home)).total, TURNS);
    assert.equal(said(told).length, 1);
  });
}));

test("Luma can end at any moment while it mends, and nothing is lost", () => withHistory(fill, async home => {
  const file = join(home, "history.db");
  zero(file, rootOf(file, "search_data"));
  const whole = async (own, what, heard = 0) => {
    await started(own, async (ask, _, told) => {
      assert.equal((await list(ask, home)).total, TURNS, what);
      await findable(ask, home, what);
      // Once, or twice if it ended just after it was said.
      const times = said(told).length + heard;
      assert.ok(times === 1 || times === 2 && heard === 1, `${what}: said ${times} times`);
      assert.ok((await ask({ op: "begin", cwd: home, chat: "new", model: "a/one", prompt: "New", tokens: 0 })).turn > 10_000, what);
    });
    assert.deepEqual([aside(own).length, readdirSync(own).filter(name => name.includes(".new"))], [1, []], what);
  };
  const copy = name => {
    const own = join(home, name);
    mkdirSync(own);
    copyFileSync(file, join(own, "history.db"));
    return own;
  };
  // Half of the new file is written.
  const half = copy("half");
  writeFileSync(join(half, "history.db.new"), Buffer.alloc(9000, 7));
  writeFileSync(join(half, "history.db.new-journal"), "x");
  await whole(half, "half");
  // All is in it, and the damaged one has its other name. What belonged to that one still lies there.
  const between = copy("between"), place = join(between, "history.db");
  mend(place);
  renameSync(place, `${place}.new`);
  writeFileSync(`${place}-wal`, "x");
  await whole(between, "between");
  // It has its name, but no word is in its indexes yet.
  const words = copy("words");
  mend(join(words, "history.db"));
  await whole(words, "words");
  // And for real, wherever it is then.
  for (const wait of [0, 15, 40, 80, 160, 320]) {
    const own = copy(`after ${wait}`);
    let heard = 0;
    await started(own, async (ask, _, told, ended, kill) => {
      list(ask, home).catch(() => {});
      while (!told.length) await new Promise(done => setTimeout(done, 5));
      await new Promise(done => setTimeout(done, wait));
      kill();
      await ended;
      heard = said(told).length;
    });
    await whole(own, `after ${wait} ms`, heard);
  }
}));

test("what a model refused stays with that, also if the list of refusals was damaged", () => withHistory(fill, async home => {
  zero(join(home, "history.db"), rootOf(join(home, "history.db"), "refusals"));
  await started(home, async ask => {
    await ask({ op: "refusals" }).catch(() => {});
    assert.equal(await ask({ op: "tool", cwd: home, name: "history_read", args: { ref: "turn:7" } }), "A model refused this, so it is not passed on.");
    assert.doesNotMatch(await ask({ op: "tool", cwd: home, name: "history_search", args: { query: "marker7" } }), /\[turn:7\]/);
    assert.doesNotMatch(await say(ask, home, "other", "What about marker7", "Nothing."), /\[turn:7\]/);
  });
}));

test("a file that is in use, or a disk without room, is no damage", () => withHistory(async (ask, home) => {
  await say(ask, home, "one", "The zebra", "Here.");
}, async home => {
  const file = join(home, "history.db"), before = readdirSync(home), other = new DatabaseSync(file);
  assert.deepEqual([5, 13, 11, 26, 267].map(errcode => damaged({ errcode })), [false, false, true, true, true]);
  assert.equal(damaged(new Error("no")), false);
  other.exec("PRAGMA locking_mode = EXCLUSIVE; BEGIN IMMEDIATE; UPDATE turns SET ts=ts+1; COMMIT");
  await started(home, async (ask, _, told, ended) => {
    await ended;
    assert.deepEqual(told, [{ stop: "Another program holds the file with your messages, so they are not saved. Close it, then press Start again." }]);
  });
  other.close();
  // To save what is left takes the room of the file once more.
  assert.throws(() => mend(file, 1000), error => error.told && /the disk is too full to save what can still be read\. Make room, then press Start again\.$/.test(error.message));
  assert.deepEqual(readdirSync(home).filter(name => !/-(?:wal|shm)$/.test(name)), before.filter(name => !/-(?:wal|shm)$/.test(name)));
  // Somebody reads the damaged one, so it cannot get its other name.
  const held = new DatabaseSync(file, { readOnly: true });
  held.prepare("SELECT count(*) FROM turns").get();
  try {
    assert.throws(() => mend(file), error => error.told && /another program holds it/.test(error.message));
  } finally {
    held.close();
  }
  assert.deepEqual(readdirSync(home).filter(name => !/-(?:wal|shm)$/.test(name)), before.filter(name => !/-(?:wal|shm)$/.test(name)));
  await started(home, async ask => assert.equal((await list(ask, home, "zebra")).turns.length, 1));
}));

test("what could not be cleaned is cleaned at a later start, and nobody is in the way of that", () => withHistory(async (ask, home) => {
  for (let i = 0; i < 300; i++) await say(ask, home, "one", `Tell of quuxmarker ${i}`, `Here. ${"quuxmarker word ".repeat(100)}`, { tokens: 0 });
}, async home => {
  const file = join(home, "history.db"), there = () => readFileSync(file).includes("quuxmarker"), held = join(home, "held");
  const db = new DatabaseSync(file), run = (sql, ...values) => db.prepare(sql).run(...values);
  // As "Forget all" leaves it on a full disk.
  run("INSERT INTO brought_rules VALUES('shrink', 1)");
  db.exec("DELETE FROM turns; DELETE FROM search; DELETE FROM places");
  assert.equal(tidy({ db, run, free: () => 1000 }), "full");
  db.close();
  assert.ok(there());
  mkdirSync(held);
  cpSync(file, join(held, "history.db"));
  const clean = db => db.prepare("SELECT count(*) AS n FROM brought_rules WHERE name='shrink'").get().n === 0;
  // Somebody still reads what was there before, so it cannot be overwritten yet.
  const read = join(home, "read.db");
  cpSync(file, read);
  const [writer, reader] = [new DatabaseSync(read), new DatabaseSync(read, { readOnly: true })];
  reader.exec("BEGIN");
  assert.ok(!clean(reader));
  const why = tidy({ db: writer, run: sql => writer.prepare(sql).run(), free: () => 2 ** 40 });
  assert.deepEqual([why, readFileSync(read).includes("quuxmarker"), clean(writer)], ["held", true, false]);
  reader.close();
  writer.close();
  await started(home, async ask => {
    await list(ask, home);
    for (let i = 0; i < 200 && !inFile(file, clean); i++) await new Promise(done => setTimeout(done, 50));
    assert.ok(inFile(file, clean));
  }, { quiet: "50" });
  assert.ok(!there() && statSync(file).size < 600_000, `${statSync(file).size}`);
  // Another program holds the file just then. That ends nothing, and the start after it does it.
  const other = new DatabaseSync(join(held, "history.db"));
  await started(held, async ask => {
    await list(ask, home);
    other.exec("BEGIN IMMEDIATE");
    await new Promise(done => setTimeout(done, 6500));
    assert.equal((await list(ask, home)).total, 0);
    other.exec("ROLLBACK");
    assert.equal((await ask({ op: "begin", cwd: home, chat: "a", model: "a/one", prompt: "It goes on", tokens: 0 })).turn > 0, true);
    assert.ok(!inFile(join(held, "history.db"), clean));
  }, { quiet: "50" });
  other.close();
}));
