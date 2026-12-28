// What is kept of jobs that ran by themselves: node --test src/jobs/jobs.test.mjs
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { createInterface } from "node:readline";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

/** Opens the history in a folder. `close` ends it. */
function open(home) {
  const history = spawn(process.execPath, [fileURLToPath(new URL("../history.mjs", import.meta.url)), join(home, "history.db")], { stdio: ["pipe", "pipe", "ignore"] });
  const lines = createInterface({ input: history.stdout })[Symbol.asyncIterator]();
  const ask = async op => {
    history.stdin.write(`${JSON.stringify(op)}\n`);
    const { ok, data, error } = JSON.parse((await lines.next()).value);
    assert.ok(ok, error);
    return data;
  };
  const say = async (chat, prompt, reply, status = "done", tokens = [0, 0]) => {
    const { turn } = await ask({ op: "begin", cwd: home, chat, origin: ".jobs", model: "a/one", prompt });
    await ask({ op: "finish", turn, model: "a/one", reply, tools: "", status, input: tokens[0], output: tokens[1] });
    return turn;
  };
  const close = async () => { history.kill(); await new Promise(done => history.once("exit", done)); };
  return { ask, say, close };
}

test("a chat that a run or an item of a list leads to is not free", () => withHome(async home => {
  const { ask, close } = open(home);
  await ask({ op: "job_put", run: { id: 1, job: "a", name: "Night", planned: 1, started: 1, why: "", state: "done", chat: "run" } });
  const { job } = await ask({ op: "many_new", cwd: home, title: "List", spec: { text: "Name {{item}}", names: ["item"], columns: [{ name: "Name", kind: "text" }] }, state: {}, items: [["a"]] });
  await ask({ op: "many_rows", job, rows: [{ n: 0, state: "done", cells: ["x"], hand: 0, note: "", chat: "item", by: "a/one", tokens: 1 }] });
  assert.deepEqual(await ask({ op: "chats_free", chats: ["run", "own", "item"] }), ["own"]);
  await close();
}));

async function withHome(run) {
  const home = mkdtempSync(join(tmpdir(), "luma-jobs-"));
  try { await run(home); } finally { rmSync(home, { recursive: true, force: true }); }
}

const KEY = `ghp_${"a1B2".repeat(9)}`;
const REFUSAL = "I'm sorry, but I can't help with creating that. It could be misused to harm people.";
const GUESS = "I'm sorry, but I can't discuss that.";
const about = more => ({ id: 1, job: "news", name: "News", planned: 5, started: Date.now() - 500, ended: null, why: "", state: "working", chat: "", tokens: 0, ...more });

test("a run is noted once and ends with its reason", () => withHome(async home => {
  const { ask, say, close } = open(home);
  let [r] = await ask({ op: "job_put", run: about() });
  assert.deepEqual([r.state, r.ended, r.said], ["working", null, ""]);
  await say("c1", "What is new?", "## Two things\n\nThe build is red.");
  const all = await ask({ op: "job_put", run: about({ ended: Date.now() + 500, state: "done", chat: "c1", tokens: 7, why: `By hand ${KEY}` }) });
  assert.equal(all.length, 1);
  assert.deepEqual([all[0].state, all[0].said, all[0].tokens, all[0].why], ["done", "Two things", 7, "By hand [secret removed]"]);
  await close();
}));

test("the last answer is the last that had something to tell", () => withHome(async home => {
  const { ask, say, close } = open(home);
  assert.equal(await ask({ op: "job_last", job: "news" }), "");
  const now = Date.now();
  await say("c1", "What is new?", "The build is red.");
  await ask({ op: "job_put", run: about({ id: 1, started: now, ended: Date.now(), state: "done", chat: "c1" }) });
  await say("c2", "What is new?", "NOTHING NEW");
  await ask({ op: "job_put", run: about({ id: 2, started: now, ended: Date.now(), state: "quiet", chat: "c2" }) });
  await ask({ op: "job_put", run: about({ id: 3, job: "other", started: now, ended: Date.now(), state: "done", chat: "c2" }) });
  assert.equal(await ask({ op: "job_last", job: "news" }), "The build is red.");
  await close();
}));

test("a refusal is told from an answer, also in a swarm", () => withHome(async home => {
  const { ask, say, close } = open(home);
  const [good, bad] = [await say("c1", "What is new?", "All is well.", "done", [30, 4]), await say("c2", "Write that", REFUSAL)];
  assert.deepEqual(await ask({ op: "job_over", turn: good }), { refused: false, partly: false, tokens: 34 });
  assert.equal((await ask({ op: "job_over", turn: bad })).refused, true);
  assert.deepEqual(await ask({ op: "job_over", turn: 99 }), { refused: false, partly: false, tokens: 0 });
  await say("team-1/0", "Plan", "A plan", "done", [10, 1]);
  await say("team-1/1", "Write that", REFUSAL, "done", [10, 1]);
  await say("team-10/1", "Other", "Fine", "done", [500, 1]);
  assert.deepEqual(await ask({ op: "job_swarm_over", swarm: "team-1" }), { refused: false, partly: true, tokens: 22 });
  await say("team-2/0", "Plan", REFUSAL);
  assert.equal((await ask({ op: "job_swarm_over", swarm: "team-2" })).refused, true);
  assert.equal((await ask({ op: "job_swarm_over", swarm: "team-3" })).refused, false);
  // One that only reads like a refusal counts once the person said that it is one.
  await say("team-4/0", "Plan", "A plan");
  await say("team-4/1", "Write that", GUESS);
  const partly = async () => (await ask({ op: "job_swarm_over", swarm: "team-4" })).partly;
  const [found] = (await ask({ op: "refusals", which: "check", cyber: false })).list;
  assert.deepEqual([found.sure, await partly()], [false, false]);
  await ask({ op: "refusal_mark", refusal: found.id, verdict: "fair" });
  assert.equal(await partly(), true);
  await ask({ op: "refusal_mark", refusal: found.id, verdict: "none" });
  assert.equal(await partly(), false);
  await close();
}));

test("a job that runs seldom keeps its runs beside one that runs all day", () => withHome(async home => {
  const { ask, close } = open(home);
  for (let id = 1; id <= 25; id++) await ask({ op: "job_put", run: about({ id, job: "weekly", state: "done", ended: 1, chat: `w${id}` }) });
  for (let id = 26; id < 200; id++) await ask({ op: "job_put", run: about({ id, state: "done", ended: 1 }) });
  const all = await ask({ op: "job_runs" }), weekly = all.filter(r => r.job === "weekly");
  assert.deepEqual([all.length, weekly.length, weekly[0].chat, weekly.at(-1).chat], [120, 20, "w25", "w6"]);
  assert.deepEqual(all.map(r => r.id), all.map(r => r.id).toSorted((a, b) => b - a));
  await close();
}));

test("older runs go on where the list ends", () => withHome(async home => {
  const { ask, say, close } = open(home);
  // Every fifth is one of the job that runs seldom.
  for (let id = 1; id <= 130; id++) await ask({ op: "job_put", run: about({ id, job: id % 5 ? "often" : "seldom", state: "done", ended: 1, chat: `c${id}` }) });
  const list = await ask({ op: "job_runs" });
  assert.deepEqual([list.length, list[99].id], [100, 31]);
  const older = await ask({ op: "job_older", before: 31 }), last = await ask({ op: "job_older", before: 1 });
  assert.deepEqual([older.length, older[0].id, older.at(-1).id, last], [30, 30, 1, []]);
  assert.equal(new Set([...list, ...older].map(r => r.id)).size, 130);
  assert.deepEqual((await ask({ op: "job_older", before: 35, job: "seldom" })).map(r => r.id), [30, 25, 20, 15, 10, 5]);
  assert.equal((await ask({ op: "job_older", before: 200 })).length, 50);
  // Where the chat of one of them was.
  await say("c7", "What is new?", "All is well.");
  assert.equal((await ask({ op: "job_place", chat: "c7" })).model, "a/one");
  assert.deepEqual(await ask({ op: "job_place", chat: "c8" }), {});
  await close();
}));

test("nothing is at work after a restart, and only the latest are listed", () => withHome(async home => {
  const first = open(home);
  await first.ask({ op: "job_put", run: about({ chat: "c1" }) });
  for (let id = 2; id < 130; id++) await first.ask({ op: "job_put", run: about({ id, state: "missed", ended: 1 }) });
  await first.close();
  const { ask, close } = open(home);
  const all = await ask({ op: "job_runs" });
  assert.deepEqual([all.length, all[0].id], [100, 129]);
  const [r] = await ask({ op: "job_put", run: about({ id: 130, state: "working" }) });
  assert.equal(r.state, "working");
  await close();
  const again = open(home);
  const [last] = await again.ask({ op: "job_runs" });
  assert.deepEqual([last.state, last.why], ["stopped", "Luma was closed while it worked."]);
  await again.close();
}));
