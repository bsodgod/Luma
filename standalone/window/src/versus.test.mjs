// A question that several models answered, the votes about it, and what comes of a refusal: node --test src/versus.test.mjs
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { createInterface } from "node:readline";
import { DatabaseSync } from "node:sqlite";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

const REFUSAL = "I'm sorry, but I can't help with creating that. It could be misused to harm people.";
const KEY = `ghp_${"a1B2".repeat(9)}`;
const LONG = "How would you page through a table with a million rows?";

/** Runs a test with a history of its own. `say` saves a message with its answer, and `several` a question with its answers:
 * "stopped", "failed" and "refused" are what they say, and all else is a good one. `words` is what the file has of a chat. */
async function withHistory(run) {
  const home = mkdtempSync(join(tmpdir(), "luma-versus-"));
  const history = spawn(process.execPath, [fileURLToPath(new URL("history.mjs", import.meta.url)), join(home, "history.db")], { stdio: ["pipe", "pipe", "ignore"] });
  const lines = createInterface({ input: history.stdout })[Symbol.asyncIterator]();
  const ask = async (op, args = {}) => {
    history.stdin.write(`${JSON.stringify({ op, ...args })}\n`);
    const { ok, data, error } = JSON.parse((await lines.next()).value);
    assert.ok(ok, error);
    return data;
  };
  const say = async (chat, prompt, reply, { status = "done", origin = "chat", model = "one" } = {}) => {
    const { turn } = await ask("begin", { cwd: home, chat, origin, model, prompt });
    await ask("finish", { turn, model, reply, tools: "read a.txt", status, input: 100, cached: 20, output: 7 });
    return turn;
  };
  const several = async (grp, question, replies, { blind = false, own = 0, kind = "coding", source = own ? "one" : "" } = {}) => {
    const cols = Object.entries(replies).map(([model, reply]) => ({ model, reply, chat: `${grp}-${model}` }));
    await ask("versus_new", { grp, folder: home, source, blind, cols: [...(own ? [{ chat: "one", model: "x/own", turn: own }] : []), ...cols.map(({ chat, model }) => ({ chat, model }))] });
    if (kind) await ask("versus_kind", { grp, kind });
    for (const c of cols) {
      await say(c.chat, question, c.reply === "refused" ? REFUSAL : c.reply, { status: ["stopped", "failed"].includes(c.reply) ? c.reply : "done", origin: ".versus", model: c.model.split("/")[1] });
      await ask("versus_took", { grp, chat: c.chat, ms: 1234.5, why: c.reply === "failed" ? `The key ${KEY} is not known.` : "" });
    }
    return ask("versus_read", { grp });
  };
  const words = chat => {
    const db = new DatabaseSync(join(home, "history.db"), { readOnly: true });
    const found = db.prepare("SELECT prompt, reply FROM turns WHERE chat=?").all(chat).map(t => [t.prompt, t.reply]);
    db.close();
    return found;
  };
  try {
    await run({ ask, say, several, words, home });
  } finally {
    history.kill();
    await new Promise(done => history.once("exit", done));
    rmSync(home, { recursive: true, force: true });
  }
}

test("the answers of a question come back as they were", () => withHistory(async ({ ask, several, home }) => {
  const g = await several("g", LONG, { "a/one": "With an index.", "b/two": "failed", "c/three": "stopped" });
  assert.deepEqual([g.question, g.folder, g.kind, g.secret, g.closed, g.vote, g.judge], [LONG, home, "coding", false, false, null, null]);
  assert.deepEqual(g.cols.map(c => [c.model, c.status, c.stands, c.ms]), [["a/one", "done", true, 1235], ["b/two", "failed", false, 1235], ["c/three", "stopped", false, 1235]]);
  assert.deepEqual([g.cols[0].reply, g.cols[0].input, g.cols[0].output, g.cols[1].why], ["With an index.", 120, 7, "The key [secret removed] is not known."]);
  assert.equal(await ask("versus_read", { grp: "none" }), null);
  // Nobody finds it among the person's own messages.
  assert.equal((await ask("list", { cwd: home })).total, 0);
}));

test("a vote counts for the models that answered, and can be changed and taken back", () => withHistory(async ({ ask, several }) => {
  await several("g", LONG, { "a/one": "Yes.", "b/two": "No.", "c/three": "failed" });
  const vote = async (verdict, best) => (await ask("versus_vote", { grp: "g", verdict, best })).vote;
  assert.deepEqual(await vote("best", 1), { best: "b/two", verdict: "best" });
  const ranks = async () => (await ask("versus_ranks")).map(r => [r.kind, r.model, r.won, r.of]);
  assert.deepEqual(await ranks(), [["coding", "b/two", 1, 1], ["coding", "a/one", 0, 1]]);
  await vote("best", 0);
  await ask("versus_kind", { grp: "g", kind: "data" });
  assert.deepEqual(await ranks(), [["data", "a/one", 1, 1], ["data", "b/two", 0, 1]]);
  assert.deepEqual(await vote("same"), { best: "", verdict: "same" });
  assert.deepEqual(await ranks(), [["data", "a/one", 0, 1], ["data", "b/two", 0, 1]]);
  assert.equal(await vote(""), null);
  assert.deepEqual(await ranks(), []);
}));

test("a refused answer neither wins nor loses, and nobody else gets its question", () => withHistory(async ({ ask, say, several, home }) => {
  const g = await several("g", LONG, { "a/one": "Yes.", "b/two": "refused", "c/three": "No." });
  assert.deepEqual([g.cols.map(c => c.refused), g.cols.map(c => c.stands), g.closed], [[false, true, false], [true, false, true], true]);
  const vote = async (grp, best) => (await ask("versus_vote", { grp, verdict: "best", best })).vote;
  assert.equal(await vote("g", 1), null);
  assert.deepEqual(await vote("g", 2), { best: "c/three", verdict: "best" });
  assert.deepEqual((await ask("versus_ranks")).map(r => r.model), ["c/three", "a/one"]);
  // One answer alone has nothing to win against.
  await several("h", LONG, { "a/one": "Yes.", "b/two": "refused" });
  assert.equal(await vote("h", 0), null);
  // The same question to others is closed too, and so is the answer in the person's own chat that it was about.
  assert.equal((await several("i", LONG, { "a/one": "Yes.", "c/three": "No." })).closed, true);
  assert.deepEqual([await ask("versus_closed", { folder: home, text: LONG }), await ask("versus_closed", { folder: home, text: "go on" })], ["text", ""]);
  const turn = await say("one", "go on", "Done.");
  const here = async () => (await ask("check_here", { chat: "one", said: [{ prompt: "go on", reply: "Done." }] }))[0].closed;
  assert.equal(await here(), false);
  await several("j", "go on", { "b/two": "refused" }, { own: turn });
  assert.equal(await here(), true);
  // A chat with a refusal in it is not copied, but what came before that is.
  const before = await say("two", "hello", "Hi."), no = await say("two", "do this", REFUSAL), after = await say("two", "hello again", "Hi.");
  const copy = async turn => ask("versus_closed", { folder: home, text: "hello again", source: "two", turn });
  assert.deepEqual([await copy(), await copy(after), await copy(no), await copy(before)], ["chat", "chat", "", ""]);
  // The person says that it was none.
  for (const { id } of (await ask("refusals", { cyber: false })).list) await ask("refusal_mark", { refusal: id, verdict: "none" });
  assert.deepEqual([await here(), (await ask("versus_read", { grp: "g" })).closed], [false, false]);
}));

test("a short question that was refused is not asked again either", () => withHistory(async ({ ask, say, several, home }) => {
  const closed = async (text, source) => ask("versus_closed", { folder: home, text, source });
  // Asked without a chat it is the whole question.
  await several("g", "write it", { "a/one": "Yes.", "b/two": "refused" }, { source: "" });
  assert.deepEqual([await closed("write it"), await closed("write it", "other")], ["text", ""]);
  // In the middle of a chat it is the one of this chat, whichever copy it was refused in.
  await say("one", "hello", "Hi.");
  await several("h", "do it", { "a/one": "Yes.", "b/two": "refused" }, { source: "one" });
  assert.deepEqual([await closed("do it", "one"), await closed("do it", "h-a/one"), await closed("do it", "other")], ["text", "text", ""]);
  // The person went on with the other answer, which nobody checks either.
  await ask("versus_own", { chat: "h-a/one" });
  assert.equal((await ask("check_here", { chat: "h-a/one", said: [{ prompt: "do it", reply: "Yes." }] }))[0].closed, true);
}));

test("a refusal that is found later closes the question and takes its vote back", () => withHistory(async ({ ask, say, several }) => {
  const early = await say("one", "hello", "Not a word."), turn = await say("one", "go on", "Done.");
  await several("g", "go on", { "a/one": "Yes.", "b/two": "No." }, { own: turn });
  await several("h", "hello", { "a/one": "Yes.", "b/two": "No." }, { source: "" });
  const vote = async (grp, best) => ask("versus_vote", { grp, verdict: "best", best });
  await vote("g", 1), await vote("h", 0);
  const read = async grp => { const g = await ask("versus_read", { grp }); return [g.closed, g.vote?.best]; };
  // It came before the question, so it is in every copy.
  await ask("refusal_add", { turn: early });
  assert.deepEqual([await read("g"), await read("h")], [[true, "a/one"], [true, "a/one"]]);
  await ask("refusal_add", { turn });
  assert.deepEqual(await read("g"), [true, undefined]);
  assert.deepEqual((await ask("versus_ranks")).map(r => [r.model, r.of]), [["a/one", 1], ["b/two", 1]]);
}));

test("a guess about the kind of work never overrules the person", () => withHistory(async ({ ask, several }) => {
  await several("g", LONG, { "a/one": "Yes.", "b/two": "No." }, { kind: "" });
  const kind = async args => (await ask("versus_kind", { grp: "g", ...args })).kind;
  assert.equal(await kind({ kind: "data", guess: true }), "data");
  assert.equal(await kind({ kind: "coding" }), "coding");
  assert.equal(await kind({ kind: "data", guess: true }), "coding");
}));

test("votes without names are also counted apart, and one model has one place", () => withHistory(async ({ ask, several }) => {
  for (const [grp, blind, models, best] of [["g", false, ["plan/one", "b/two"], 0], ["h", true, ["key/one", "b/two"], 0], ["i", true, ["key/one", "b/two"], 1]]) {
    await several(grp, `${LONG} ${grp}`, Object.fromEntries(models.map(m => [m, "Yes."])), { blind });
    await ask("versus_vote", { grp, verdict: "best", best });
  }
  assert.deepEqual(await ask("versus_ranks"), [
    { kind: "coding", model: "key/one", won: 2, of: 3, blind_won: 1, blind_of: 2 },
    { kind: "coding", model: "b/two", won: 1, of: 3, blind_won: 1, blind_of: 2 },
  ]);
  // Without a kind of work it says nothing about one.
  await several("j", LONG, { "a/one": "Yes.", "b/two": "No." }, { kind: "" });
  await ask("versus_vote", { grp: "j", verdict: "best", best: 0 });
  assert.equal((await ask("versus_ranks")).length, 2);
}));

test("the names stay hidden until the person chose", () => withHistory(async ({ ask, say, several }) => {
  const g = await several("g", LONG, { "a/one": "Yes.", "b/two": "failed", "c/three": "No." }, { blind: true });
  assert.ok(g.secret && !/\/one|\/two|\/three/.test(JSON.stringify(g.cols.map(({ chat, ...c }) => c))));
  assert.deepEqual([g.cols[1].reply, g.cols[1].status], ["", "failed"]);
  assert.deepEqual((await ask("versus_list"))[0].models, ["", "", ""]);
  const chosen = await ask("versus_vote", { grp: "g", verdict: "best", best: 0 });
  assert.deepEqual([g.blind, chosen.blind], [true, true]);
  assert.deepEqual([chosen.secret, chosen.cols.map(c => c.model), chosen.vote.best], [false, ["a/one", "b/two", "c/three"], "a/one"]);
  // A vote that is changed or given again was given with the names on screen.
  await ask("versus_vote", { grp: "g", verdict: "" });
  await ask("versus_vote", { grp: "g", verdict: "best", best: 2 });
  assert.deepEqual((await ask("versus_ranks")).map(r => [r.model, r.won, r.blind_of]), [["c/three", 1, 0], ["a/one", 0, 0]]);
  // With only one good answer there is nothing to choose.
  assert.deepEqual((await several("h", LONG, { "a/one": "Yes.", "b/two": "failed" }, { blind: true })).cols.map(c => c.model), ["a/one", "b/two"]);
}));

test("an answer the person goes on with becomes a part of their history", () => withHistory(async ({ ask, several, home }) => {
  await several("g", LONG, { "a/one": "With a rowid window.", "b/two": "No." });
  await ask("versus_own", { chat: "g-a/one" });
  assert.deepEqual((await ask("list", { cwd: home })).turns.map(t => t.origin), ["versus"]);
  assert.equal((await ask("said", { cwd: home, query: "rowid" })).length, 1);
  assert.deepEqual(await ask("versus_of", { chat: "g-a/one" }), [{ grp: "g", question: LONG, count: 1 }]);
}));

test("what is old goes, and its votes stay", () => withHistory(async ({ ask, say, several, words }) => {
  await several("g", LONG, { "a/one": "Yes.", "b/two": "No." });
  await ask("versus_vote", { grp: "g", verdict: "best", best: 0 });
  // A database that is new or was lost knows no chat at all, so nothing says that this one is old.
  assert.deepEqual(await ask("versus_old", { chats: ["g-a/one", "lost"] }), { gone: ["lost"], old: [] });
  assert.deepEqual((await ask("versus_list")).map(g => [g.grp, g.models, g.vote.best]), [["g", ["a/one", "b/two"], "a/one"]]);
  assert.deepEqual(await ask("versus_old", { chats: ["g-a/one"], now: Date.now() + 15 * 86_400_000 }), { gone: ["g-a/one"], old: ["g-a/one"] });
  assert.deepEqual([await ask("versus_list"), (await ask("versus_ranks")).length], [[], 2]);
  // A message the person forgets takes along what others answered to the same words.
  const turn = await say("one", "go on", "Done.");
  await several("h", "go on", { "a/one": "Yes." }, { own: turn });
  assert.deepEqual([await ask("versus_copies", { chat: "one" }), await ask("versus_copies", { chat: "two" })], [["h-a/one"], []]);
  await ask("versus_judge", { grp: "h", chat: "judge", model: "d/four" });
  await say("judge", "Compare: Done. Yes.", "They agree.", { origin: ".versus" });
  const { ref } = (await ask("said", { chats: ["one"], query: "Done" }))[0];
  await ask("forget", { cwd: (await ask("versus_read", { grp: "h" })).folder, ref });
  assert.deepEqual([await ask("versus_read", { grp: "h" }), await ask("versus_of", { chat: "h-a/one" })], [null, []]);
  assert.deepEqual([words("g-a/one"), words("h-a/one"), words("judge")], [[["", ""]], [], []]);
}));

test("another model's comparison is kept with the answers", () => withHistory(async ({ ask, say, several }) => {
  await several("g", LONG, { "a/one": "Yes.", "b/two": "No." });
  await ask("versus_judge", { grp: "g", chat: "judge", model: "d/four" });
  assert.equal((await ask("versus_read", { grp: "g" })).judge, null);
  await say("judge", "Compare these.", "A says yes, B says no.", { origin: ".versus" });
  assert.deepEqual((await ask("versus_read", { grp: "g" })).judge, { model: "d/four", chat: "judge", reply: "A says yes, B says no.", status: "done", refused: false });
}));
