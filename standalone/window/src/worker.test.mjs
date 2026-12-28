// node --test src/worker.test.mjs
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { copyFileSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, utimesSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { after, before, test } from "node:test";
import { fileURLToPath, pathToFileURL } from "node:url";

const here = name => fileURLToPath(new URL(name, import.meta.url));
const REFUSED = "400 This request was stopped. (cyber_policy)\nraw-http-request=C:\\x", LIMIT = "429 You have hit your limit. It will reset in 2h.";
let home, scripts;

/** The script as `stage` in hub.rs lays it down. */
before(() => {
  home = mkdtempSync(join(tmpdir(), "worker-")), scripts = join(home, "core/skills/luma/scripts");
  mkdirSync(scripts, { recursive: true });
  let text = readFileSync(here("../../../core/skills/luma/scripts/run-worker.mjs"), "utf8");
  for (const [old, now] of JSON.parse(readFileSync(here("worker.json"), "utf8"))) {
    assert.equal(text.split(old).length, 2, `run-worker.mjs no longer has this line once: ${old}`);
    text = text.replace(old, () => now);
  }
  writeFileSync(join(scripts, "run-worker.mjs"), text);
  copyFileSync(here("worker.mjs"), join(scripts, "worker.mjs"));
  for (const name of ["refusals.mjs", "secrets.mjs", "spent.mjs"]) copyFileSync(here(name), join(home, name));
  // It notes how it was started, and answers as the model's name says.
  writeFileSync(join(home, "omp.mjs"), `import { appendFileSync, readFileSync } from "node:fs";
const args = process.argv.slice(2), prompt = readFileSync(0, "utf8"), model = args[args.indexOf("--model") + 1], says = { no: ${JSON.stringify(REFUSED)}, full: ${JSON.stringify(LIMIT)} }[model.split("/")[1].replace(/late|long|key/, "")];
appendFileSync(process.env.SEEN, JSON.stringify({ model, args, prompt, mode: process.env.LUMA_MODE, opens: process.env.LUMA_OPENS, cwd: process.cwd() }) + "\\n");
const tell = message => console.log(JSON.stringify({ type: "message_end", message: { role: "assistant", ...message } }));
if (model.includes("late")) tell({ stopReason: "toolUse", content: [{ type: "text", text: "Half of it." }] });
if (model.includes("key")) console.log(JSON.stringify({ type: "tool_execution_start", toolName: "bash", args: { command: prompt } })), tell({ stopReason: "toolUse", content: [{ type: "text", text: prompt + " " + "x".repeat(5000) + " " + prompt }] });
if (model.includes("long")) tell({ stopReason: "toolUse", content: [{ type: "text", text: "START " + "x".repeat(9000) + " END" }] });
tell(says ? { stopReason: "error", errorMessage: says, content: [] } : { stopReason: "stop", content: [{ type: "text", text: "Done." }] });
process.exitCode = says ? 1 : 0;`);
  writeFileSync(join(home, "omp.cmd"), `@"${process.execPath}" "%~dp0omp.mjs" %*\r\n`);
});
after(() => rmSync(home, { recursive: true, force: true }));

/** Runs an agent whose route has these two models, and gives what OMP saw and what the script wrote down. */
function run(first, second, may = "acceptEdits", there = () => {}, prompt = "do it", mcps = {}) {
  const data = mkdtempSync(join(home, "data-")), seen = join(data, "seen.txt"), route = model => { const [provider, name] = model.includes("/") ? model.split("/") : ["mock", model]; return { provider, model: name }; };
  mkdirSync(join(data, "runs")), there(join(data, "runs"));
  writeFileSync(join(data, "config.json"), JSON.stringify({ version: 5.2, settings: { autoFallback: true }, categories: { art: { label: "Art", primary: route(first), fallback: route(second), effort: "balanced", systemHint: "" } }, mcps }));
  writeFileSync(join(data, "runs/run-now.prompt.txt"), prompt);
  writeFileSync(seen, "");
  spawnSync(process.execPath, [join(scripts, "run-worker.mjs"), "--category", "art", "--prompt-file", join(data, "runs/run-now.prompt.txt"), "--cwd", data, "--project", "own", "--run-id", "run-now", ...(may ? ["--profile", may] : [])], { env: { ...process.env, AI_ORCHESTRATOR_HOME: data, OMP_BIN: join(home, "omp.cmd"), SEEN: seen, LUMA_MODE: "" } });
  const runs = join(data, "runs"), record = () => JSON.parse(readFileSync(join(runs, "run-now.json"), "utf8"));
  return { seen: readFileSync(seen, "utf8").trim().split("\n").filter(Boolean).map(l => JSON.parse(l)), record, runs };
}
const give = (may, next = { mock: ["mock"] }, opens) => writeFileSync(join(scripts, `${may}.json`), JSON.stringify({ args: ["--no-extensions", "--extension", "guard"], env: { LUMA_MODE: "ask" }, cwd: home, next, opens }));

test("no agent runs without what protects the person", { skip: process.platform !== "win32" }, () => {
  assert.equal(run("yes", "yes").seen.length, 0);
  give("acceptEdits");
  const { seen: [omp], record } = run("yes", "yes");
  assert.deepEqual([omp.mode, omp.cwd, omp.args.includes("--no-extensions"), omp.args.includes("--auto-approve"), record().status], ["ask", home, true, false, "ok"]);
});

test("an agent may look into the program that its own prompt names", { skip: process.platform !== "win32" }, () => {
  give("acceptEdits", undefined, ["C:\\a\\one.exe", "C:\\a\\two.exe"]);
  const opens = prompt => run("full", "yes", "acceptEdits", undefined, prompt).seen.map(s => s.opens);
  // Also when it goes on to its next model.
  assert.deepEqual(opens("Analyze `C:\\a\\two.exe` now"), ["C:\\a\\two.exe", "C:\\a\\two.exe"]);
  assert.deepEqual(opens("Analyze C:\\a\\two.exe.bak"), [undefined, undefined]);
});

test("what a model's service refused goes to no other model", { skip: process.platform !== "win32" }, () => {
  give("acceptEdits");
  const { seen, record } = run("no", "yes");
  assert.deepEqual(seen.map(s => s.model), ["mock/no"]);
  assert.match(record().errorReason, /refused - A safety check of the model's maker stopped this\. No other model is asked\./);
  assert.match(record().outputTail, /cyber_policy\)$/);
});

test("at a limit the fallback takes over, and the reason is told", { skip: process.platform !== "win32" }, () => {
  give("acceptEdits");
  assert.deepEqual(run("full", "yes").seen.map(s => s.model), ["mock/full", "mock/yes"]);
  assert.match(run("full", "full").record().errorReason, /tokens_exhausted/);
});

test("one that is stopped half way is not done, and what it wrote stays", { skip: process.platform !== "win32" }, () => {
  give("acceptEdits");
  const { seen, record } = run("lateno", "yes");
  assert.deepEqual([seen.length, record().status], [1, "error"]);
  assert.match(record().outputTail, /^Half of it\.\n\nA safety check of the model's maker/);
  assert.deepEqual(run("latefull", "yes").seen.map(s => s.model), ["mock/latefull", "mock/yes"]);
  assert.equal(run("late", "yes").record().status, "ok");
});

test("a model that is paid by use never takes over from a plan", { skip: process.platform !== "win32" }, () => {
  const asked = (first, second) => run(first, second).seen.map(s => s.model);
  give("acceptEdits", { plan: ["other"], key: ["key", "plan"] });
  assert.deepEqual(asked("plan/full", "key/yes"), ["plan/full"]);
  assert.deepEqual(asked("plan/full", "other/yes"), ["plan/full", "other/yes"]);
  assert.deepEqual(asked("key/full", "key/yes"), ["key/full", "key/yes"]);
  // Nobody said which may take over.
  give("acceptEdits", null);
  assert.deepEqual(asked("plan/full", "other/yes"), ["plan/full"]);
});

test("the whole answer is kept beside the record", { skip: process.platform !== "win32" }, () => {
  give("acceptEdits");
  const { runs, record } = run("long", "yes");
  assert.match(readFileSync(join(runs, "run-now.answer.txt"), "utf8"), /^START x{9000} END\n\nDone\.$/);
  assert.ok(record().outputTail.length <= 4000);
  assert.ok(!readdirSync(run("yes", "yes").runs).includes("run-now.answer.txt"));
  // One that failed ends with why.
  assert.match(readFileSync(join(run("longfull", "longfull").runs, "run-now.answer.txt"), "utf8"), /^START x{9000} END[\s\S]*429 You have hit your limit/);
});

test("nothing of a run is kept with a key or a password in it", { skip: process.platform !== "win32" }, () => {
  give("acceptEdits");
  // Put together here, so that no file of Luma's holds something that looks like a password.
  const word = "the-new-one", prompt = `try --password=${word} there`;
  const { runs, record, seen: [omp] } = run("key", "yes", "acceptEdits", undefined, prompt);
  assert.equal(omp.prompt, prompt);
  const text = name => readFileSync(join(runs, name), "utf8"), clean = "try --password=[secret removed] there";
  assert.equal(text("run-now.prompt.txt"), clean);
  assert.equal(text("run-now.answer.txt"), `${clean} ${"x".repeat(5000)} ${clean}\n\nDone.`);
  const { steps, prompt: asked, promptPreview } = record();
  assert.deepEqual([asked, promptPreview, steps.some(s => s.summary.includes(clean)), text("run-now.json").includes(word)], [clean, clean, true, false]);
});

test("an MCP server brings no model that the form did not name", { skip: process.platform !== "win32" }, () => {
  give("acceptEdits", { plan: ["other"] });
  const docs = { enabled: true, triggerKeywords: ["library"], preferredProvider: "key", preferredModel: "yes" };
  assert.deepEqual(run("plan/yes", "other/yes", "acceptEdits", undefined, "look into the library", { docs }).seen.map(s => s.model), ["plan/yes"]);
});

test("the newest runs of each folder stay, with their texts", { skip: process.platform !== "win32" }, () => {
  give("acceptEdits");
  const { runs } = run("yes", "yes", "acceptEdits", runs => {
    const put = (name, age, text) => { writeFileSync(join(runs, name), text); utimesSync(join(runs, name), new Date(Date.now() - age), new Date(Date.now() - age)); };
    const one = (id, project, age, status = "ok") => { put(`${id}.json`, age, JSON.stringify({ id, status, project })); put(`${id}.prompt.txt`, age, "p"); };
    for (let i = 0; i < 20; i++) one(`run-a${i}`, "a", 9e8 + i * 1e3);
    for (let i = 0; i < 100; i++) one(`run-b${i}`, "b", 1e6 + i * 1e3);
    one("run-works", "b", 9e9, "running");
    put("run-lone.prompt.txt", 9e6, "p"), put("run-young.prompt.txt", 0, "p");
  });
  const left = readdirSync(runs), count = like => left.filter(f => like.test(f)).length;
  assert.deepEqual([count(/^run-a.*json$/), count(/^run-b.*json$/), count(/^run-b.*prompt\.txt$/)], [20, 80, 80]);
  assert.deepEqual(["run-b99.json", "run-works.json", "run-lone.prompt.txt", "run-young.prompt.txt"].map(f => left.includes(f)), [false, true, false, true]);
});

test("400 runs stay in all, whatever their folders are called", async () => {
  const { tidy } = await import(pathToFileURL(join(scripts, "worker.mjs"))), dir = mkdtempSync(join(home, "tidy-"));
  // The first name is one that every object of JavaScript has.
  ["constructor", "a", "b", "c", "d", "e"].forEach((project, n) => {
    for (let i = 0; i < 90; i++) {
      const file = join(dir, `run-${n}-${i}.json`), when = new Date(1e12 - (n * 100 + i) * 1e3);
      writeFileSync(file, JSON.stringify({ id: `run-${n}-${i}`, status: "ok", project })), utimesSync(file, when, when);
    }
  });
  tidy(dir);
  assert.deepEqual([0, 1, 2, 3, 4, 5].map(n => readdirSync(dir).filter(f => f.startsWith(`run-${n}-`)).length), [80, 80, 80, 80, 80, 0]);
});

test("a model that is used up is not tried again until it is back", { skip: process.platform !== "win32" }, () => {
  give("acceptEdits", { plan: ["other"], other: ["plan"], key: ["key", "plan"] });
  const hold = (models, more = {}) => runs => writeFileSync(join(runs, "../spent.json"), JSON.stringify(Object.fromEntries(models.map(m => [m, { until: Date.now() + 36e5, at: 0, ...more }]))));
  const asked = (first, second, there) => { const { seen, record, runs } = run(first, second, "acceptEdits", there); return { seen: seen.map(s => s.model), record: record(), left: () => JSON.parse(readFileSync(join(runs, "../spent.json"), "utf8")) }; };
  // It is learned from the failure, with the time that its service said.
  const { until, at } = asked("plan/full", "other/yes").left()["plan/full"];
  assert.equal(until - at, 72e5);
  const straight = asked("plan/yes", "other/yes", hold(["plan/yes"]));
  assert.deepEqual([straight.seen, straight.record.fallbackUsed, straight.record.model], [["other/yes"], true, "yes"]);
  assert.ok(straight.record.steps.some(s => /^yes is used up until .*, so yes does it$/.test(s.summary)));
  // If the other one fails, the first is still tried. One that answers is there again.
  const back = asked("plan/yes", "other/full", hold(["plan/yes"]));
  assert.deepEqual([back.seen, Object.keys(back.left()), back.record.status], [["other/full", "plan/yes"], ["other/full"], "ok"]);
  // Not where all are used up, it is over, or nobody may take over.
  assert.deepEqual(asked("plan/yes", "other/yes", hold(["plan/yes", "other/yes"])).seen, ["plan/yes"]);
  assert.deepEqual(asked("plan/yes", "other/yes", hold(["plan/yes"], { until: 5 })).seen, ["plan/yes"]);
  assert.deepEqual(asked("plan/yes", "key/yes", hold(["plan/yes"])).seen, ["plan/yes"]);
  // What is paid by use does not follow the plan that stepped in for it.
  assert.deepEqual(asked("key/yes", "plan/no", hold(["key/yes"])).seen, ["plan/no"]);
  assert.deepEqual(asked("key/yes", "plan/full", hold(["key/yes"])).seen, ["plan/full"]);
});

test("the words of a limit say when it ends", async () => {
  const { backIn } = await import(pathToFileURL(join(home, "spent.mjs")));
  assert.deepEqual(["It will reset in 2h.", "Resets in 1 day, 2 hours and 5m", "Try again in ~158 min", "retry-after 5", "resets 3pm", "retry after 30s"].map(backIn), [7200, 93900, 9480, undefined, undefined, 30]);
});

test("a helper of a chat gets the next model", async () => {
  const data = process.env.AI_ORCHESTRATOR_HOME = mkdtempSync(join(home, "data-"));
  try {
    const { default: addOn, learn, until } = await import(pathToFileURL(join(home, "spent.mjs"))), on = {};
    addOn({ on: (name, run) => (on[name] = run) });
    const spawn = (...patterns) => on.before_subagent_spawn({ patterns });
    assert.equal(spawn("a/one:high", "b/two:low"), undefined);
    on.retry_fallback_applied({ from: "a/one:high", to: "b/two:low", reason: "It will reset in 2h." });
    const { model, note } = spawn("a/one:high", "b/two:low");
    assert.deepEqual([model, /^one is used up until /.test(note), spawn("a/one:high"), spawn("b/two:low", "a/one:high"), spawn()], [["b/two:low"], true, undefined, undefined, undefined]);
    learn("b/two", true);
    assert.equal(spawn("a/one:high", "b/two:low"), undefined);
    // The plan's own figures know it better than a guess, and an answer better than both.
    const plan = Date.now() + 72e5;
    writeFileSync(join(data, "spent.json"), JSON.stringify({ "a/one": { until: plan, at: 0, plan: true } }));
    learn("a/one", true, "no time");
    assert.equal(until("a/one"), plan);
    learn("a/one", false);
    assert.equal(until("a/one"), 0);
    writeFileSync(join(data, "spent.json"), "{ broken");
    assert.equal(until("a/one"), 0);
  } finally {
    delete process.env.AI_ORCHESTRATOR_HOME;
  }
});
