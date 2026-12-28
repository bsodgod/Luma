// What a chat gets of the Vault, and what the Vault gets of a chat: node --test src/memory.test.mjs
import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, readFileSync, readdirSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { after, test } from "node:test";

const home = mkdtempSync(join(realpathSync.native(tmpdir()), "luma-memory-")), KEY = `ghp_${"aB3dE5gH7jK9".repeat(3)}`;
// Before Luma's add-on is loaded: it takes its home from there.
Object.assign(process.env, { USERPROFILE: home, HOME: home, AI_ORCHESTRATOR_HOME: join(home, ".ai-orchestrator"), LUMA_MODE: "ask" });
delete process.env.LUMA_WORKER;
after(() => rmSync(home, { recursive: true, force: true }));

/** OMP as far as the add-on needs it. Gives what it does when something happens. */
async function loaded() {
  const { default: memory } = await import("./memory.mjs"), heard = new Map(), any = () => any;
  const pi = new Proxy({ on: (name, run) => heard.set(name, [...(heard.get(name) ?? []), run]) }, { get: (api, key) => api[key] ?? new Proxy(any, { get: () => any }) });
  await memory(pi);
  return async (name, event, ctx) => {
    const said = [];
    for (const run of heard.get(name) ?? []) said.push(await run(event, ctx));
    return said.filter(Boolean);
  };
}
const texts = folder => readdirSync(folder, { recursive: true, withFileTypes: true }).filter(f => f.isFile()).map(f => readFileSync(join(f.parentPath, f.name), "utf8"));

test("a key in a note or in a summary goes to no model, and the note stays as it is", async () => {
  const work = join(home, "work"), happens = await loaded();
  mkdirSync(join(work, ".git"), { recursive: true });
  const ctx = { cwd: work, agent: { kind: "main" }, ui: { notify() {} }, sessionManager: { getSessionId: () => "one", getBranch: () => [] } };
  await happens("session_compact", { compactionEntry: { summary: `We signed in with ${KEY} and it worked.` } }, ctx);
  const vault = join(home, ".ai-orchestrator"), kept = texts(vault).filter(text => text.includes("We signed in"));
  assert.equal(kept.length, 1);
  assert.ok(kept[0].includes("[secret removed] and it worked") && !kept[0].includes(KEY));
  // Without a summary nothing is written.
  const before = texts(vault).length;
  await happens("session_compact", { compactionEntry: {} }, ctx);
  assert.equal(texts(vault).length, before);

  // A note that somebody wrote a key into.
  const [note] = readdirSync(vault, { recursive: true, withFileTypes: true }).filter(f => f.isFile() && f.name.endsWith("-auto-one.md")).map(f => join(f.parentPath, f.name));
  const text = readFileSync(note, "utf8").replace("[secret removed]", KEY);
  writeFileSync(note, text);
  ctx.sessionManager.getSessionId = () => "two";
  const [{ message }] = await happens("before_agent_start", {}, ctx);
  assert.match(message.content, /We signed in with \[secret removed\] and it worked/);
  assert.ok(!message.content.includes(KEY));
  assert.equal(readFileSync(note, "utf8"), text);
});

/** A chat as OMP keeps it. `cleared` holds what is left of entries in what the model gets, and `old` is an OMP that does not tell. */
function chat(work, all = [], cleared = new Map(), old = false) {
  const entry = message => ({ type: "custom_message", id: `m${all.length}`, ...message });
  const ctx = {
    cwd: work, agent: { kind: "main" }, ui: { notify() {} },
    sessionManager: { getSessionId: () => "three", getBranch: () => all, ...(old ? {} : { getModelBranch: () => all.map(e => cleared.has(e.id) ? { ...e, content: cleared.get(e.id) } : e) }) },
  };
  return {
    ctx, all, cleared,
    /** The person writes. True if the memory came along, which OMP then keeps. */
    async writes(happens) {
      const [told] = await happens("before_agent_start", {}, ctx);
      if (told) all.push(entry(told.message));
      all.push({ type: "message", id: `m${all.length}`, message: { role: "user", content: "a" } });
      return !!told;
    },
    /** What a request gets that comes without the person. */
    async asks(happens) {
      const messages = ctx.sessionManager.getModelBranch?.() ?? all, [given] = await happens("context", { messages }, ctx);
      return (given?.messages ?? messages).filter(m => m.customType === "luma-context").map(m => m.content);
    },
  };
}

test("a memory that OMP cleared out comes again, once", async () => {
  const work = join(home, "cleared"), happens = await loaded(), one = chat(work), STUB = "[shaken ~900 tokens]";
  mkdirSync(join(work, ".git"), { recursive: true });
  assert.deepEqual([await one.writes(happens), await one.writes(happens)], [true, false]);
  const whole = one.all[0].content;
  assert.deepEqual(await one.asks(happens), [whole]);
  // Something else was cleared out. The memory was too small for that.
  one.cleared.set("m1", "gone");
  assert.equal(await one.writes(happens), false);
  one.cleared.set("m0", STUB);
  assert.deepEqual([await one.writes(happens), await one.writes(happens)], [true, false]);
  assert.deepEqual(await one.asks(happens), [STUB, whole]);
  // The new one can be cleared out too.
  one.all.filter(e => e.customType).forEach(e => one.cleared.set(e.id, STUB));
  assert.deepEqual([await one.writes(happens), await one.writes(happens)], [true, false]);
});

test("an agent that reports back after that finds the memory too", async () => {
  const work = join(home, "agents"), happens = await loaded(), one = chat(work), STUB = "[shaken ~900 tokens]";
  mkdirSync(join(work, ".git"), { recursive: true });
  await one.writes(happens);
  const whole = one.all[0].content;
  one.cleared.set("m0", STUB);
  assert.deepEqual((await one.asks(happens)).sort(), [whole, STUB].sort());
  // From then on each request gets it, so the next message does not bring it once more.
  assert.equal(await one.writes(happens), false);
  assert.deepEqual((await one.asks(happens)).sort(), [whole, STUB].sort());
});

test("a summary takes the memory away as before, and an OMP that does not tell changes nothing", async () => {
  const work = join(home, "before"), happens = await loaded(), one = chat(work);
  mkdirSync(join(work, ".git"), { recursive: true });
  await one.writes(happens);
  one.all.push({ type: "compaction", id: "c", firstKeptEntryId: "m1", summary: "a" });
  assert.deepEqual([await one.writes(happens), await one.writes(happens)], [true, false]);
  const other = chat(work, [], new Map([["m0", "gone"]]), true), again = await loaded();
  assert.deepEqual([await other.writes(again), await other.writes(again)], [true, false]);
});
