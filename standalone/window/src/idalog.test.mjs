// node --test src/idalog.test.mjs
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { cpSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { describe, after, test } from "node:test";
import { hold } from "./hand/hand.mjs";

// Each chat is a real process with the guard in it, in a folder like the window's, next to a stand-in for OMP's settings.
const homes = mkdtempSync(join(tmpdir(), "luma-idalog-")), chats = new Set();
after(async () => {
  await Promise.all([...chats].map((chat) => chat.kill()));
  rmSync(homes, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 });
});

const LOOKS = { looks: { ida: ["decompile", "rename"] }, ida: { ida: ["decompile", "list_databases", "read_database_resource"] } };
const CHAT = `
import os from "node:os";
import { syncBuiltinESMExports } from "node:module";
import { createInterface } from "node:readline";
const [mode, id, set] = process.argv.slice(2);
let { fast = 1, awake = 0, clock = 0 } = JSON.parse(set);
// A minute's wait is too long for a test, and some computers' clocks are off.
const now = performance.now.bind(performance), up = os.uptime, date = Date.now;
performance.now = () => now() * fast; os.uptime = () => up() + awake; Date.now = () => date() + clock; syncBuiltinESMExports();
process.env.LUMA_MODE = mode;
const tool = (server, name) => ({ name: "mcp__" + server + "_" + name, mcpServerName: server, mcpToolName: name });
const tools = [{ name: "bash" }, ...["decompile", "list_databases", "read_database_resource", "rename", "py_eval"].map((name) => tool("ida", name)), tool("other", "rename")], settings = { "tools.approval": {} }, agents = {};
const say = (it) => process.stdout.write(JSON.stringify(it) + "\\n");
async function agent(name) {
  const hooks = {}, main = name === "Main", { default: guard } = await import("./guard.mjs");
  await guard({ on: (when, what) => (hooks[when] ??= []).push(what), getAllTools: () => tools, pi: { settings } });
  const ctx = { cwd: process.cwd(), agent: { kind: main ? "main" : "sub", id: name, parentId: main ? undefined : "Main" }, model: { provider: "mock", id: "mock-1" }, sessionManager: { getSessionId: () => (main ? id : name) }, ui: { notify: (text) => main && say({ told: text }), setStatus: (key, text) => main && key === "luma-ida" && say({ shown: text }), confirm: async () => false } };
  return async (when, event) => { for (const hook of hooks[when] ?? []) { const said = await hook({ type: when, ...event }, ctx); if (said?.block) return said; } };
}
createInterface({ input: process.stdin }).on("line", async (line) => {
  const { n, name = "Main", when, ...event } = JSON.parse(line);
  if (when === "pass") return say({ n, said: void (awake += event.seconds) ?? null });
  const all = await (agents[name] ??= agent(name));
  say({ n, said: (await all(when, event)) ?? null });
});`;

function home(name) {
  const folder = join(homes, name), agent = join(folder, "omp/.omp/agent"), registry = join(agent, "node_modules/@oh-my-pi/pi-coding-agent/config");
  mkdirSync(registry, { recursive: true });
  for (const file of ["guard.mjs", "permits.mjs", "secrets.mjs"]) cpSync(join(import.meta.dirname, file), join(agent, file));
  writeFileSync(join(registry, "../package.json"), JSON.stringify({ name: "@oh-my-pi/pi-coding-agent", type: "module", exports: { "./config/registry": "./config/registry.js" } }));
  writeFileSync(join(registry, "registry.js"), "export const lookup = (name) => ({ get: (settings) => settings[name], override: (settings, value) => { settings[name] = value; } });");
  writeFileSync(join(agent, "looks.json"), JSON.stringify(LOOKS));
  writeFileSync(join(agent, "chat.mjs"), CHAT);
  return folder;
}

let calls = 0;
/** A chat in that home. `call` begins a change and says why it may not be made, or nothing. `end` ends the answer. */
function chat(folder, id, { mode = "full", ...set } = {}) {
  const child = spawn(process.execPath, [join(folder, "omp/.omp/agent/chat.mjs"), mode, id, JSON.stringify(set)], { cwd: folder, stdio: ["pipe", "pipe", "inherit"] }), waiting = new Map(), told = [], shown = [];
  let rest = "", n = 0;
  child.stdout.setEncoding("utf8").on("data", (text) => {
    const lines = (rest + text).split("\n");
    rest = lines.pop();
    for (const it of lines.map((line) => JSON.parse(line))) if (it.told) told.push(it.told); else if ("shown" in it) shown.push(it.shown); else waiting.get(it.n)?.(it.said?.reason ?? null);
  });
  const gone = () => child.exitCode !== null || child.signalCode !== null;
  child.on("exit", () => waiting.forEach((done) => done("killed")));
  child.stdin.on("error", () => {});
  const send = (when, event = {}) => new Promise((done) => { if (gone()) return done("killed"); waiting.set(++n, done); child.stdin.write(`${JSON.stringify({ n, when, ...event })}\n`); });
  const chat = {
    told, shown,
    call: (toolName, input = { database: "game" }, more = {}) => { const toolCallId = more.toolCallId ?? `c${++calls}`; return Object.assign(send("tool_call", { toolName, input, ...more, toolCallId }), { toolCallId }); },
    result: (toolName, input, more = {}) => send("tool_result", { toolName, input, content: [{ type: "text", text: "[]" }], isError: false, ...more }),
    notMade: (toolCallId, more = {}) => send("tool_execution_end", { toolCallId, ...more }),
    approved: (toolCallId) => send("tool_approval_resolved", { toolCallId, approved: true }),
    end: (more) => send("agent_end", more),
    /** So much time goes by on its computer. */
    pass: (seconds) => send("pass", { seconds }),
    kill: () => new Promise((done) => { if (gone()) return done(); child.once("exit", done); child.kill("SIGKILL"); }),
  };
  chats.add(chat);
  return chat;
}
const RENAME = "mcp__ida_rename", pause = (ms) => new Promise((done) => setTimeout(done, ms));
/** What came of it within that time, or "waits". */
const soon = (it, ms = 1200) => Promise.race([it, pause(ms).then(() => "waits")]);

// Each has its own folder, and most of their time is waiting.
describe("one agent at a time", { concurrency: 4 }, () => {
test("one agent changes a database at a time, whatever its access, and looking is free", async () => {
  const folder = home("one"), a = chat(folder, "A", { mode: "ask" }), b = chat(folder, "B");
  assert.equal(await a.call(RENAME), null);
  assert.deepEqual([await b.call("mcp__ida_decompile"), await b.call("mcp__other_rename"), await b.call("bash", { command: "ls" }), await b.call(RENAME, { database: "other" })], [null, null, null, null]);
  const waits = b.call("mcp__ida_py_eval", { database: "GAME", code: "1" });
  assert.equal(await soon(waits), "waits");
  await a.result(RENAME, { database: "game" });
  // The rest of its answer belongs together.
  assert.equal(await soon(waits, 600), "waits");
  assert.equal(await a.call(RENAME), null);
  assert.deepEqual([a.shown, b.shown], [[], ["game"]]);
  await a.end();
  assert.equal(await soon(waits), null);
  assert.deepEqual(b.shown, ["game", ""]);
  assert.equal(await soon(a.call(RENAME), 600), "waits");
});

test("a call that names no database is about the open one of its server", async () => {
  const folder = home("open"), a = chat(folder, "A"), b = chat(folder, "B", { fast: 30 });
  assert.equal(await a.call(RENAME, { batch: {} }), null);
  assert.match(await b.call(RENAME, { database: "" }), /another chat/);
  assert.equal(b.shown[0], "the open database of ida");
});

test("who waits for too long is told who it is", async () => {
  const folder = home("told"), a = chat(folder, "A"), b = chat(folder, "B", { fast: 30 }), c = chat(folder, "C", { fast: 30 });
  await a.call(RENAME);
  assert.equal(await b.call(RENAME), "Another agent is changing this database: another chat. Look around meanwhile, then try again.");
  writeFileSync(join(folder, "ida/chats.json"), JSON.stringify({ A: "Name the\nfunctions" }));
  assert.match(await b.call(RENAME), /: "Name the functions"\. Look/);
  // A script would be stopped after half a minute.
  const from = Date.now();
  assert.match(await c.call(RENAME, undefined, { parentToolCallId: "eval" }), /Name the functions/);
  assert.ok(Date.now() - from < 1600);
});

test("what one that was killed held is free at once", async () => {
  const folder = home("killed"), a = chat(folder, "A"), b = chat(folder, "B"), c = chat(folder, "C");
  await a.call(RENAME);
  const [one, two] = [b.call(RENAME), c.call(RENAME)];
  assert.equal(await soon(one, 500), "waits");
  await a.kill();
  assert.deepEqual([await soon(one, 2000), await soon(two, 2000)].sort(), [null, "waits"].sort());
});

test("never two at once, while chats are killed at any moment", { timeout: 60_000 }, async () => {
  const folder = home("many"), began = Date.now(), now = new Set();
  let made = 0, most = 0, killed = 0;
  // A busy computer gets less done in that time, and then it goes on until there was enough to see.
  const more = () => Date.now() - began < 8000 || ((made <= 20 || killed <= 20) && Date.now() - began < 45_000);
  const work = async (who) => {
    while (more()) {
      const it = chat(folder, who), dies = pause(Math.random() * 1500).then(() => { it.dead = true; now.delete(it); return it.kill(); });
      for (let why; (why = await it.call(RENAME)) !== "killed";) {
        assert.equal(why, null);
        // Its yes may still be on the way here when it is killed. Then it changes nothing any more.
        if (!it.dead) now.add(it);
        most = Math.max(most, now.size);
        await pause(Math.random() * 20);
        await it.result(RENAME, { database: "game" });
        now.delete(it);
        made++;
        await it.end();
      }
      await dies;
      killed++;
    }
  };
  await Promise.all(["A", "B", "C", "D", "E", "F"].map(work));
  assert.equal(most, 1);
  assert.ok(made > 20 && killed > 20, `${made} made, ${killed} killed`);
  assert.ok(readdirSync(join(folder, "ida")).filter((file) => file.endsWith(".lock")).length < 6);
});

test("one without a sign of life for ten minutes is passed over, and clocks do not matter", async () => {
  const folder = home("old"), year = 31_536_000_000, a = chat(folder, "A", { clock: 5 * year }), b = chat(folder, "B", { clock: -5 * year });
  await a.call(RENAME);
  await a.result(RENAME, { database: "game" });
  await Promise.all([a.pass(500), b.pass(500)]);
  const waits = b.call(RENAME);
  assert.equal(await soon(waits), "waits");
  await Promise.all([a.pass(200), b.pass(200)]);
  // Not at once: when a computer wakes up, everything looks old.
  assert.equal(await soon(waits, 2000), "waits");
  assert.equal(await soon(waits, 3000), null);
  assert.equal(await soon(a.call(RENAME)), "waits");
});

test("what stood there before the computer was started again is free", async () => {
  const folder = home("again"), a = chat(folder, "A", { awake: 1000 }), b = chat(folder, "B");
  await a.call(RENAME);
  assert.equal(await soon(b.call(RENAME)), null);
});

test("a file that makes no sense or cannot be read holds nobody up for long", async () => {
  const folder = home("broken"), a = chat(folder, "A"), ida = join(folder, "ida");
  await a.call(RENAME);
  const [name] = readdirSync(ida).filter((file) => file.endsWith(".lock"));
  await a.kill();
  let n = 1;
  for (const text of ["", "{", "null", "7", "[]", '{"pid":"x"}', "a folder"]) {
    const file = join(ida, name.replace(".1.", `.${++n}.`));
    if (text === "a folder") mkdirSync(file); else writeFileSync(file, text);
    const b = chat(folder, `B${n}`, { fast: 10 });
    assert.equal(await soon(b.call(RENAME), 3000), null, text);
    await b.end();
    n += 2;
  }
});

test("where nothing can be written, changes go on and the person hears it once", async () => {
  const folder = home("closed");
  writeFileSync(join(folder, "ida"), "This is no folder.");
  const a = chat(folder, "A");
  for (let i = 0; i < 3; i++) {
    assert.equal(await soon(a.call(RENAME), 3000), null);
    await a.result(RENAME, { database: "game" });
  }
  await a.end();
  assert.ok(a.told.length === 1 && a.told[0].includes(".luma\\ida") && a.told[0].includes("go on"));
  // Nobody sees what a helper says.
  const b = chat(folder, "B");
  await b.call("task", {});
  for (let i = 0; i < 2; i++) assert.equal(await soon(b.call(RENAME, undefined, { name: "One" }), 3000), null);
  assert.equal(b.told.length, 1);
});

test("helpers of a chat take turns too, and their main agent makes room for them", async () => {
  const folder = home("helpers"), a = chat(folder, "A", { fast: 30 }), one = { name: "One" }, two = { name: "Two" };
  await a.call("bash", {});
  const running = a.call(RENAME);
  await running;
  // While the change of the main agent runs, they wait.
  assert.match(await a.call(RENAME, undefined, one), /: the main agent of this chat\./);
  await a.result(RENAME, { database: "game" }, { toolCallId: running.toolCallId });
  assert.equal(await a.call(RENAME, undefined, one), null);
  assert.match(await a.call(RENAME, undefined, two), /: One, a helper in this chat\./);
  assert.match(await a.call(RENAME), /: One, a helper in this chat\./);
  await a.end(one);
  assert.equal(await a.call(RENAME, undefined, two), null);
  assert.match(await chat(folder, "B", { fast: 30 }).call(RENAME), /: Two, a helper in another chat\./);
});

test("a change that was not made, and an answer that was stopped, hold nothing", async () => {
  const folder = home("no"), a = chat(folder, "A"), b = chat(folder, "B"), asked = a.call(RENAME);
  await asked;
  const waits = b.call(RENAME);
  assert.equal(await soon(waits, 500), "waits");
  await a.notMade(asked.toolCallId);
  assert.equal(await soon(waits), null);
  const stopped = a.call(RENAME);
  await pause(300);
  await a.end();
  await b.end();
  assert.equal(await soon(stopped), "This answer was stopped.");
  assert.equal(await soon(b.call(RENAME)), null);
});

const lines = (folder) => readFileSync(join(folder, "ida/changes.jsonl"), "utf8").split("\n").filter(Boolean).map((line) => JSON.parse(line));

test("each change is written down for the window, without keys", async () => {
  const folder = home("log"), a = chat(folder, "A"), key = `ghp_${"a1".repeat(18)}`, batch = { func: [{ addr: "0x10", name: "Start" }] };
  await a.call("mcp__ida_decompile");
  await a.result("mcp__ida_decompile", {});
  await a.result("mcp__ida_read_database_resource", {}, { content: [{ type: "text", text: '{"id":"x","name":"y"}' }] });
  await a.result("mcp__ida_list_databases", {}, { content: [{ type: "text", text: '[{"id":"game"}]' }] });
  await a.call(RENAME, { database: "game", batch });
  await a.result(RENAME, { database: "game", batch }, { content: [{ type: "text", text: "{}" }] });
  await a.result("mcp__ida_py_eval", { database: "game", code: `token = "${key}"` }, { name: "One", isError: true, details: { rawContent: [] }, content: [{ type: "text", text: `no ${key}` }] });
  // The person stopped it, but IDA may have done it by then.
  await a.result(RENAME, { database: "game", batch }, { isError: true, content: [{ type: "text", text: "Operation aborted" }] });
  const [list, rename, script, stopped, ...more] = lines(folder);
  assert.deepEqual([list.server, list.lists, more], ["ida", '[{"id":"game"}]', []]);
  assert.deepEqual({ ...rename, id: 0, at: 0, from: 0, cwd: 0 }, { id: 0, at: 0, from: 0, chat: "A", cwd: 0, agent: "", model: "mock/mock-1", server: "ida", db: "game", tool: "rename", input: { database: "game", batch }, failed: false, lost: false, reply: "{}" });
  assert.deepEqual([script.lost, stopped.failed, stopped.lost], [false, false, true]);
  assert.ok(script.agent === "One" && script.failed && !JSON.stringify(script).includes(key) && script.input.code.includes("[secret removed]"));
});

test("a change begins with the yes of the person, not with the question", async () => {
  const folder = home("began"), a = chat(folder, "A"), input = { database: "game" }, made = async (wait, ...yes) => {
    const call = a.call(RENAME);
    await call;
    const asked = Date.now();
    await pause(wait);
    for (const toolCallId of yes) await a.approved(toolCallId ?? call.toolCallId);
    await a.result(RENAME, input, { toolCallId: call.toolCallId });
    await a.notMade(call.toolCallId);
    const { from, at } = lines(folder).at(-1);
    assert.ok(from <= at);
    return from - asked;
  };
  assert.ok(await made(0) < 200);
  assert.ok(await made(600, null) >= 590);
  // One for another call, and one that nobody knows.
  assert.ok(await made(600, "bash-1") < 200);
  // Without its beginning a change is one whose time is not known.
  await a.result(RENAME, input, { toolCallId: "gone" });
  assert.equal(lines(folder).at(-1).from, 0);
});

test("lines of many chats do not mix", async () => {
  const folder = home("lines"), all = Array.from({ length: 4 }, (_, i) => chat(folder, `${i}`)), text = "x".repeat(60_000);
  mkdirSync(join(folder, "ida"));
  await Promise.all(all.flatMap((one) => Array.from({ length: 25 }, () => one.result(RENAME, { database: "game", text }))));
  assert.equal(lines(folder).filter((line) => line.input.text === text).length, 100);
});

test("the signs of keys stand in one file only", () => {
  for (const file of ["guard.mjs", "history.mjs", "memory.mjs"]) assert.match(readFileSync(join(import.meta.dirname, file), "utf8"), /^import \{ (?:covered, )?redact \} from "\.\/secrets\.mjs";\r?$/m, file);
});

test("agents wait while Luma writes, whatever they call the database, and go on after it", async () => {
  const folder = home("luma"), a = chat(folder, "A"), b = chat(folder, "B", { fast: 30 }), it = hold(join(folder, "ida"));
  assert.equal(it.take("D:/a/game.exe.i64"), null);
  assert.deepEqual([await a.call("mcp__ida_decompile"), await b.call(RENAME)], [null, "The person is putting something into IDA right now. Look around meanwhile, then try again."]);
  const waits = a.call(RENAME, { database: "gui-1" });
  assert.equal(await soon(waits, 600), "waits");
  it.again("D:/a/game.exe.i64");
  assert.equal(await soon(waits, 600), "waits");
  it.free();
  assert.equal(await soon(waits), null);
  // Now it is the agent's turn, until its answer ends.
  await a.result(RENAME, { database: "gui-1" });
  assert.equal(it.take("D:/a/game.exe.i64").db, "gui-1");
  assert.equal(it.take("D:/a/game.exe.i64", (db) => db === "gui-1"), null);
  it.free();
  await a.end();
  assert.equal(it.take("D:/a/game.exe.i64"), null);
  it.free();
});

test("what a Luma that was ended held is free at once", async () => {
  const folder = home("luma-ended"), a = chat(folder, "A");
  mkdirSync(join(folder, "ida"), { recursive: true });
  const child = spawn(process.execPath, ["-e", `import(${JSON.stringify(new URL("./hand/hand.mjs", import.meta.url).href)}).then(({ hold }) => { hold(${JSON.stringify(join(folder, "ida"))}).take("x"); console.log("has it"); setInterval(() => {}, 1000); })`], { stdio: ["ignore", "pipe", "inherit"] });
  await new Promise((done) => child.stdout.once("data", done));
  const waits = a.call(RENAME);
  assert.equal(await soon(waits, 500), "waits");
  await new Promise((done) => { child.once("exit", done); child.kill("SIGKILL"); });
  assert.equal(await soon(waits, 2000), null);
});

test("a hold of Luma's that was never finished does not keep agents away for good", async () => {
  const folder = home("luma-torn"), a = chat(folder, "A"), it = hold(join(folder, "ida"));
  it.take("D:/a/game.exe.i64");
  const [file] = readdirSync(join(folder, "ida")).filter((one) => one.endsWith(".lock"));
  writeFileSync(join(folder, "ida", file), "");
  const waits = a.call(RENAME);
  assert.equal(await soon(waits, 1500), "waits");
  assert.equal(await soon(waits, 4000), null);
});

test("Luma and agents never write at the same time", { timeout: 60_000 }, async () => {
  const folder = home("luma-many"), it = hold(join(folder, "ida")), until = Date.now() + 8000, all = ["A", "B", "C"].map((id) => chat(folder, id));
  const now = new Set(); let mine = false, made = 0, own = 0, wrong = 0;
  await Promise.all([...all.map(async (one, i) => {
    while (Date.now() < until) {
      const why = await one.call(RENAME, { database: `gui-${i}` });
      if (why) continue;
      now.add(one); made++;
      if (mine) wrong++;
      await pause(Math.random() * 60);
      now.delete(one);
      await one.end();
      await pause(Math.random() * 60);
    }
  }), (async () => {
    while (Date.now() < until) {
      if (!it.take("D:/a/game.exe.i64")) {
        mine = true; own++;
        if (now.size) wrong++;
        await pause(Math.random() * 40);
        if (now.size) wrong++;
        mine = false;
        it.free();
      }
      await pause(Math.random() * 120);
    }
  })()]);
  assert.equal(wrong, 0);
  assert.ok(made > 20 && own > 3, `${made} ${own}`);
});
});
