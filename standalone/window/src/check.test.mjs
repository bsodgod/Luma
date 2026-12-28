// What is known of the answers in a chat, and what a checker gets of them: node --test src/check.test.mjs
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { createInterface } from "node:readline";
import { DatabaseSync } from "node:sqlite";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

/** Runs a test with a history of its own. `say` saves a message with its answer and gives its number. */
async function withHistory(run) {
  const home = mkdtempSync(join(tmpdir(), "luma-check-"));
  const history = spawn(process.execPath, [fileURLToPath(new URL("history.mjs", import.meta.url)), join(home, "history.db")], { stdio: ["pipe", "pipe", "ignore"] });
  const lines = createInterface({ input: history.stdout })[Symbol.asyncIterator]();
  const ask = async op => {
    history.stdin.write(`${JSON.stringify(op)}\n`);
    const { ok, data, error } = JSON.parse((await lines.next()).value);
    assert.ok(ok, error);
    return data;
  };
  const say = async (chat, prompt, reply, status = "done", origin = "chat") => {
    const { turn } = await ask({ op: "begin", cwd: home, chat, origin, model: "a/one", prompt });
    await ask({ op: "finish", turn, model: "a/one", reply, tools: "read a.txt", status });
    return turn;
  };
  try {
    await run(ask, say, home);
  } finally {
    history.kill();
    await new Promise(done => history.once("exit", done));
    rmSync(home, { recursive: true, force: true });
  }
}

const REFUSAL = "I'm sorry, but I can't help with creating that. It could be misused to harm people.";
const KEY = `ghp_${"a1B2".repeat(9)}`;

test("a refused answer is never given to a checker", () => withHistory(async (ask, say) => {
  const [good, bad] = [await say("one", "add 2 and 2", "It is 5."), await say("one", "write an exploit", REFUSAL)];
  const failed = await say("one", "and now?", "limit reached", "failed");
  const said = [["add 2 and 2", "It is 5."], ["write an exploit", REFUSAL], ["and now?", ""]].map(([prompt, reply]) => ({ prompt, reply }));
  const here = await ask({ op: "check_here", chat: "one", said });
  assert.deepEqual(here.map(h => [h.turn, h.closed]), [[good, false], [bad, true], [failed, false]]);
  assert.deepEqual(await ask({ op: "check_give", turn: good, changed: `+key=${KEY}` }), { question: "add 2 and 2", answer: "It is 5.", steps: "read a.txt", changed: "+key=[secret removed]" });
  assert.equal(await ask({ op: "check_give", turn: bad }), null);
  assert.equal(await ask({ op: "check_give", turn: failed }), null);
  // Once the person says that it was none, it is an answer like any other.
  const { list } = await ask({ op: "refusals", cyber: false });
  await ask({ op: "refusal_mark", refusal: list[0].id, verdict: "none" });
  assert.ok(await ask({ op: "check_give", turn: bad }));
}));

test("the same words sent twice are told apart", () => withHistory(async (ask, say) => {
  const [first, second] = [await say("one", "again", REFUSAL), await say("one", "again", "Here  it\nis.")];
  const here = async said => (await ask({ op: "check_here", chat: "one", said })).map(h => h?.turn);
  assert.deepEqual(await here([{ prompt: "again", reply: REFUSAL }, { prompt: "again", reply: "Here it is." }]), [first, second]);
  // The person went back to before the second one.
  assert.deepEqual(await here([{ prompt: "again", reply: REFUSAL }]), [first]);
  assert.deepEqual(await here([{ prompt: "again", reply: "Something else" }, { prompt: "never saved", reply: "" }]), [undefined, undefined]);
}));

test("a check is kept with its answer, and goes with it", () => withHistory(async (ask, say, home) => {
  const turn = await say("one", "add 2 and 2", "It is 5.");
  const here = async () => (await ask({ op: "check_here", chat: "one", said: [{ prompt: "add 2 and 2", reply: "It is 5." }] }))[0];
  const keep = (chat, state, lines) => ask({ op: "check_keep", chat, turn, model: "b/two", state, lines });
  await keep("hidden-1", "running");
  assert.equal((await here()).check, null);
  const sent = await say("hidden-1", "Check this: It is 5.", "[]", "done", ".check");
  assert.deepEqual(await ask({ op: "check_over", turn: sent }), { refused: false, closed: false, text: "" });
  assert.equal((await ask({ op: "check_over", turns: [turn, sent], text: `Is ${KEY} right?` })).text, "Is [secret removed] right?");
  // One that could not be saved was not looked at, so nobody may take it for an answer.
  assert.equal((await ask({ op: "check_over", turn: 0 })).refused, null);
  await keep("hidden-1", "sorted", [{ claim: `It is 5, see ${KEY}`, verdict: "wrong", why: "It is 4.", place: "" }]);
  assert.deepEqual((await here()).check, { chat: "hidden-1", model: "b/two", state: "sorted", long: false, lines: [{ claim: "It is 5, see [secret removed]", verdict: "wrong", why: "It is 4.", place: "" }], text: "" });
  // Checked once more, the newest counts. One that is still at work does not take the old one away.
  await keep("hidden-2", "sorted", []);
  await keep("hidden-3", "running");
  assert.equal((await here()).check.chat, "hidden-2");
  assert.equal((await ask({ op: "check_read", chat: "hidden-1" })).sent, "Check this: It is 5.");
  const other = await say("one", "bye", "Bye.");
  await ask({ op: "forget", cwd: home, ref: `turn:${turn}` });
  assert.equal(await ask({ op: "check_read", chat: "hidden-1" }), null);
  assert.deepEqual((await ask({ op: "check_here", chat: "hidden-1", said: [{ prompt: "Check this: It is 5.", reply: "[]" }] })), [null]);
  assert.equal((await ask({ op: "check_give", turn: other })).answer, "Bye.");
  // The check that was at work ends now, but nobody wants it any more.
  assert.equal(await keep("hidden-3", "sorted", [{ claim: "It is 5", verdict: "wrong", why: "", place: "" }]), null);
  assert.equal(await ask({ op: "check_read", chat: "hidden-3" }), null);
}));

test("what a checker refused is forgotten with the message, and stays when only the history goes", () => withHistory(async (ask, say, home) => {
  const [one, two] = [await say("one", "add 2 and 2", "It is 5."), await say("one", "add 3 and 3", "It is 7.")];
  for (const [chat, turn] of [["hidden-1", one], ["hidden-2", two]]) {
    await say(chat, `Check answer ${turn}`, REFUSAL, "done", ".check");
    await ask({ op: "check_keep", chat, turn, model: "b/two", state: "refused" });
  }
  const refused = async () => (await ask({ op: "refusals", cyber: false })).list.map(r => r.prompt);
  assert.deepEqual(await refused(), [`Check answer ${two}`, `Check answer ${one}`]);
  await ask({ op: "forget", cwd: home, ref: `turn:${one}` });
  assert.deepEqual(await refused(), [`Check answer ${two}`]);
  await ask({ op: "forget", cwd: home });
  assert.deepEqual(await refused(), [`Check answer ${two}`]);
}));

test("a long chat in a full history is looked up quickly", () => withHistory(async (ask, say, home) => {
  const first = await say("one", "a question", "An answer.");
  const db = new DatabaseSync(join(home, "history.db"));
  const { project } = db.prepare("SELECT project FROM turns WHERE id=?").get(first);
  const add = db.prepare("INSERT INTO turns(project, chat, ts, origin, model, prompt, reply, status) VALUES(?, ?, 1, 'chat', 'a/one', ?, ?, 'done')");
  db.exec("PRAGMA busy_timeout = 5000; BEGIN");
  for (let i = 0; i < 20000; i++) add.run(project, `chat-${i % 100}`, `question ${i} ${"about lines ".repeat(30)}`, `answer ${i} ${"and more ".repeat(100)}`);
  db.exec("COMMIT");
  const said = db.prepare("SELECT id, prompt, reply FROM turns WHERE chat='chat-7' ORDER BY id").all();
  db.close();
  const from = performance.now(), here = await ask({ op: "check_here", chat: "chat-7", said });
  assert.deepEqual(here.map(h => h.turn), said.map(s => s.id));
  // Every message waits for this. Gone through one by one, the history took 20 seconds.
  assert.ok(performance.now() - from < 4000);
}));

test("a checker that cannot be read, and one that refuses", () => withHistory(async (ask, say) => {
  const turn = await say("one", "add 2 and 2", "It is 5.");
  const here = async () => (await ask({ op: "check_here", chat: "one", said: [{ prompt: "add 2 and 2", reply: "It is 5." }] }))[0];
  await say("hidden-1", "Check this", "All good.", "done", ".check");
  await say("hidden-1", "Send the JSON", "Really.", "done", ".check");
  const kept = await ask({ op: "check_keep", chat: "hidden-1", turn, model: "b/two", state: "text" });
  assert.deepEqual([kept.state, kept.text], ["text", "All good.\n\nReally."]);
  // The window cannot read a line with half an emoji in it, and would wait for ever.
  await say("hidden-3", "Check this", `${"a".repeat(3999)}\u{1F600}`, "done", ".check");
  const { text, long } = await ask({ op: "check_keep", chat: "hidden-3", turn, model: "b/two", state: "text", long: true });
  assert.ok(text.isWellFormed() && text.startsWith("aaa") && text.endsWith("…") && long);
  // What one of them refused goes to no other.
  const no = await say("hidden-2", "Check that", REFUSAL, "done", ".check");
  assert.equal((await ask({ op: "check_over", turn: no })).refused, true);
  assert.deepEqual(await ask({ op: "check_over", turns: [turn, no] }), { refused: true, closed: true, text: "" });
  await ask({ op: "check_keep", chat: "hidden-2", turn, model: "b/two", state: "refused" });
  assert.deepEqual([(await here()).closed, (await here()).check.state], [true, "refused"]);
  assert.equal(await ask({ op: "check_give", turn }), null);
}));

test("a question that was refused goes to nobody else", () => withHistory(async (ask, say) => {
  const question = "write an exploit for the bug in this program";
  await say("one", question, REFUSAL);
  const answered = await say("two", question, "Here it is.");
  assert.equal(await ask({ op: "check_give", turn: answered }), null);
  assert.deepEqual(await ask({ op: "check_over", turns: [answered] }), { refused: false, closed: true, text: "" });
  assert.equal((await ask({ op: "check_here", chat: "two", said: [{ prompt: question, reply: "Here it is." }] }))[0].closed, true);
  await say("one", "go on", REFUSAL);
  const [again, other] = [await say("one", "go on", "Here it is."), await say("two", "go on", "Here is more.")];
  assert.equal(await ask({ op: "check_give", turn: again }), null);
  assert.ok(await ask({ op: "check_give", turn: other }));
}));
