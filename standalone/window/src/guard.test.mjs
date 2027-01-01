// node --test src/guard.test.mjs
import assert from "node:assert/strict";
import { cpSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { after, test } from "node:test";
import { pathToFileURL } from "node:url";

// The guard runs from a folder of its own, next to stand-ins for the parts of OMP that it uses.
const home = mkdtempSync(join(tmpdir(), "luma-guard-")), work = join(home, "work"), omp = join(home, "node_modules/@oh-my-pi/pi-coding-agent");
after(() => rmSync(home, { recursive: true, force: true }));
const put = (path, text) => { mkdirSync(join(path, ".."), { recursive: true }); writeFileSync(path, text); };
for (const file of ["guard.mjs", "permits.mjs", "secrets.mjs"]) cpSync(join(import.meta.dirname, file), join(home, file));
put(join(omp, "package.json"), JSON.stringify({ name: "@oh-my-pi/pi-coding-agent", type: "module", exports: { "./*": "./*.js" } }));
put(join(omp, "config/registry.js"), "export const lookup = (name) => ({ get: (settings) => settings[name], override: (settings, value) => { settings[name] = value; } });");
put(join(omp, "task/discovery.js"), `export const discoverAgents = async (cwd) => ({ agents: Object.entries({ mine: "user", scout: "bundled", theirs: "project", routed: "project" }).map(([name, source]) => ({ name, source })) });`);
put(join(omp, "utils/file-mentions.js"), String.raw`export const extractFileMentions = (text) => [...text.matchAll(/@(?:"([^"]+)"|'([^']+)'|([^\s@]+))/g)].map((m) => m[1] ?? m[2] ?? m[3].replace(/[)\]}>.,;:!?"'\x60]+$/, ""));`);
put(join(omp, "session/session-maintenance.js"), "export class SessionMaintenance { resolveCompactionModelCandidates(model, all, filter) { return [model, ...all].filter((one) => !filter || filter(one)); } }");
put(join(omp, "session/agent-session.js"), "export class AgentSession { startHintCompression() { this.asked = true; } startPendingMCPDiscovery() {} reloadMCPServers() { return globalThis.reload(); } }");
put(join(omp, "mcp/manager.js"), "export class MCPManager { static instance() { return globalThis.mcps && new MCPManager(); } listServers() { return globalThis.mcps; } disconnectAll() { globalThis.stopped = (globalThis.stopped ?? 0) + 1; } waitForPendingConnections() { return globalThis.mcpsReady?.() ?? Promise.resolve(); } }");
put(join(omp, "capability.js"), "const all = globalThis.readers = {}; export const getCapability = (what) => all[what] ??= { providers: [] }; export const registerProvider = (what, reader) => getCapability(what).providers.push(reader);");
// A disassembler that finds a program in what ends with .exe, wherever it lies.
put(join(omp, "disasm/active.js"), "export const cfgDisasmBackend = { get: () => 'ghidra' };");
put(join(omp, "disasm/backend.js"), "export const databaseOwner = () => null;");
put(join(omp, "tools/read-binary.js"), "import { resolve } from 'node:path'; export const resolveBinaryViewPath = async ({ cwd }, path) => { const [, file, view] = /^(.*\\.exe):(.+)$/i.exec(path) ?? []; return file && { absolutePath: resolve(cwd, file), view }; };");
put(join(omp, "eval/py/runtime.js"), "export const enumeratePythonRuntimes = () => [], envPassthroughKey = () => '';");
put(join(omp, "disasm/runtime.js"), "export const resolveWorkerRuntime = async () => ({});");
put(join(omp, "disasm/python-runtime.js"), "export const memoizeWorkerRuntime = async () => {};");
for (const [name, what] of [["ida", "Ida"], ["binja", "Binja"]]) put(join(omp, name, "install.js"), `export const cfg${what}Install = { get: () => undefined };`);
put(join(omp, "../pi-utils/package.json"), JSON.stringify({ name: "@oh-my-pi/pi-utils", type: "module", exports: { "./*": "./*.js" } }));
put(join(omp, "../pi-utils/procmgr.js"), "export const refreshShellConfigCache = () => {};");
globalThis.Bun ??= { sleep: () => new Promise(() => {}) };
put(join(work, ".env"), "TOKEN=made-up");
const looks = (all) => writeFileSync(join(home, "looks.json"), JSON.stringify({ looks: all }));
looks({ ida: ["decompile"] });

const tool = (server, name) => ({ name: `mcp__${server}_${name}`, mcpServerName: server, mcpToolName: name });
const TOOLS = [{ name: "read" }, tool("ida", "decompile"), tool("ida", "rename"), tool("other", "decompile"), tool("luma", "vault_read")];

/** A chat with this access, or an agent of it, that says what becomes of a call. */
async function chat(mode, { agent = false, says = () => false, policy = {}, of, cwd = work, hasUI = true } = {}) {
  process.env.LUMA_MODE = mode;
  if (!of) for (const key of ["keys", "servers", "own", "policy", "leads", "helpers"]) delete globalThis[Symbol.for(`luma.${key}`)];
  const hooks = {}, asked = [], told = [], notes = of?.notes ?? [], settings = of?.settings ?? { "tools.approval": policy, getGlobalSettings: () => ({}) };
  const { default: guard } = await import(`${pathToFileURL(join(home, "guard.mjs"))}?${mode}${agent}`);
  await guard({ on: (when, what) => (hooks[when] ??= []).push(what), getAllTools: () => TOOLS, pi: { settings } });
  const ctx = { cwd, hasUI, model: { provider: "own", id: "chat" }, agent: { kind: agent ? "sub" : "main" }, ui: { notify: (text) => notes.push(text), setStatus: (key, text) => told.push(JSON.parse(text)), confirm: async (title) => (asked.push(title), says(title)) } };
  const all = async (when, event) => { for (const hook of hooks[when] ?? []) { const said = await hook(event, ctx); if (said) return said; } };
  return { asked, told, notes, settings, all, call: async (toolName, input = {}) => ((await all("tool_call", { toolName, input, toolCallId: "1" }))?.block ? "blocked" : "goes on") };
}

test("in a chat that only reads, a look runs and nothing else", async () => {
  const { call, asked } = await chat("read");
  assert.deepEqual([await call("mcp__ida_decompile"), await call("mcp__ida_rename"), await call("mcp__other_decompile"), await call("bash", { command: "ls" })], ["goes on", "blocked", "blocked", "blocked"]);
  assert.deepEqual([await call("read", { path: "a.txt" }), await call("read", { path: ".env" }), asked.length], ["goes on", "blocked", 0]);
});

test("before a yes to a plan IDA's database stays as it is, also if the person called that tool harmless", async () => {
  writeFileSync(join(home, "looks.json"), JSON.stringify({ looks: { ida: ["decompile", "rename"], other: ["decompile"] }, ida: { ida: ["decompile"] } }));
  const { call } = await chat("read"), names = ["mcp__ida_decompile", "mcp__ida_rename", "mcp__other_decompile"], said = async () => { const all = []; for (const name of names) all.push(await call(name)); return all; };
  assert.deepEqual(await said(), ["goes on", "goes on", "goes on"]);
  process.env.LUMA_PLANS = "1";
  assert.deepEqual(await said(), ["goes on", "blocked", "goes on"]);
  delete process.env.LUMA_PLANS; looks({ ida: ["decompile"] });
});

test("an agent looks too, but opens no key file, also with full access", async () => {
  const ask = await chat("ask", { agent: true }), full = await chat("full", { agent: true });
  assert.deepEqual([await ask.call("mcp__ida_decompile"), await ask.call("mcp__ida_rename"), await ask.call("read", { path: ".env" })], ["goes on", "blocked", "blocked"]);
  assert.deepEqual([await full.call("mcp__ida_rename"), await full.call("read", { path: ".ENV:1-2" }), full.asked.length], ["goes on", "blocked", 0]);
});

test("the person is asked once about a key file, also with full access", async () => {
  for (const mode of ["ask", "full"]) {
    const no = await chat(mode), yes = await chat(mode, { says: () => true });
    assert.deepEqual([await no.call("read", { path: ".env" }), await yes.call("read", { path: ".env" }), await yes.call("grep", { path: ".env", pattern: "x" })], ["blocked", "goes on", "goes on"]);
    assert.deepEqual([no.asked, yes.asked], [["Let the model use .env?"], ["Let the model use .env?"]]);
  }
});

test("only the chosen tools are let through, and what stood there before stays", async () => {
  const { settings, all } = await chat("ask", { policy: { bash: "prompt", mcp__other_decompile: "deny" } });
  const now = async () => (await all("tool_call", { toolName: "read", input: { path: "a" } }), settings["tools.approval"]);
  assert.deepEqual(await now(), { bash: "prompt", mcp__other_decompile: "deny", mcp__ida_decompile: "allow" });
  looks({ ida: ["rename"], other: ["decompile"] });
  assert.deepEqual(await now(), { bash: "prompt", mcp__other_decompile: "deny", mcp__ida_rename: "allow" });
  writeFileSync(join(home, "looks.json"), "{");
  assert.deepEqual(await now(), { bash: "prompt", mcp__other_decompile: "deny" });
  looks({ ida: ["decompile"] });
});

test("an agent does not bring back what the person took away", async () => {
  const main = await chat("ask", { policy: { bash: "prompt" } }), look = { toolName: "read", input: { path: "a" } };
  await main.all("tool_call", look);
  const agent = await chat("ask", { agent: true, of: main });
  looks({});
  await main.all("tool_call", look);
  await agent.all("tool_call", look);
  assert.deepEqual(main.settings["tools.approval"], { bash: "prompt" });
  // Also not one whose copy of this file is the next to speak for the chat.
  looks({ ida: ["decompile"] });
  await main.all("tool_call", look);
  const next = await chat("ask", { of: main });
  looks({});
  await next.all("tool_call", look);
  assert.deepEqual(main.settings["tools.approval"], { bash: "prompt" });
  looks({ ida: ["decompile"] });
});

test("a search shows nothing out of key files", async () => {
  const { all } = await chat("full");
  const said = await all("tool_result", { toolName: "grep", content: [{ type: "text", text: "# .env\n*1|TOKEN=made-up" }] });
  assert.ok(!said.content[0].text.includes("TOKEN"));
  assert.equal(await all("tool_result", { toolName: "bash", content: [{ type: "text", text: "# .env\n*1|a" }] }), undefined);
});

/** What becomes of the start of a helper. */
const spawn = (chat, agent = "scout") => chat.all("before_subagent_spawn", { type: "before_subagent_spawn", agent });

test("no helper starts where a program of the folder would run with it", async () => {
  for (const [file, starts] of [["x/index.ts", false], ["x/index.mjs", false], [".x/index.js", false], ["x.md", true], ["x/README.md", true]]) for (const mode of ["read", "ask", "full"]) {
    const cwd = mkdtempSync(join(home, "folder-")), all = await chat(mode, { cwd });
    assert.equal(await spawn(all), undefined);
    put(join(cwd, ".omp/commands", file), "");
    const said = [await spawn(all), await spawn(all)];
    assert.deepEqual(said.map((one) => !one?.block), [starts, starts], file);
    // The person hears it once.
    assert.equal(all.notes.filter((note) => note.includes(`.omp/commands/${file}`)).length, starts ? 0 : 1);
    if (!starts) assert.ok(said[0].reason.includes(`.omp/commands/${file}`));
  }
  // An error is no yes.
  assert.equal((await spawn(await chat("full", { cwd: null }))).block, true);
});

test("an agent of the folder does not choose its model", async () => {
  const all = await chat("ask");
  Object.assign(all.settings, { "task.agentModelOverrides": { routed: "a/x" }, "task.agentAdvisor": { mine: "on" } });
  assert.deepEqual([await spawn(all, "mine"), await spawn(all, "scout"), all.settings["task.agentPrewalk"]], [undefined, undefined, undefined]);
  assert.deepEqual([await spawn(all, "theirs"), await spawn(all, "routed")], [{ model: "own/chat" }, undefined]);
  assert.deepEqual([all.settings["task.agentAdvisor"], all.settings["task.agentPrewalk"]], [{ mine: "on", theirs: "off", routed: "off" }, { theirs: "off", routed: "off" }]);
  all.settings.modelRoles = { task: "b/y" };
  assert.deepEqual(await spawn(all, "theirs"), { model: "b/y" });
});

test("a task does not make OMP open what lies elsewhere or may hold keys", async () => {
  put(join(work, "src/a.rs"), "");
  const all = await chat("full"), of = async (input) => (await all.all("tool_call", { toolName: "task", toolCallId: "1", input }))?.input;
  const shut = ["@~/.ssh/a", "@//nas/b", "@\\\\nas\\b", "@../.env", "@.env", '@"C:/x y"', "@file:///c:/x", "@/c/x"], open = ["@src/a.rs", "@Override", "@app.route('/')", "me@example.com", "@", "@.env.example"];
  assert.deepEqual(await of({ task: [...shut, ...open].join(" ") }), { task: [...shut.map((one) => `\u2060${one}`), ...open].join(" ") });
  assert.equal(await of({ task: open.join(" "), agent: "scout" }), undefined);
  assert.deepEqual(await of({ context: "(@~/a)", tasks: [{ name: "@~/a", task: "@~/a", solutionSpace: "@~/a" }, { task: "b" }] }), { context: "(\u2060@~/a)", tasks: [{ name: "@~/a", task: "\u2060@~/a", solutionSpace: "\u2060@~/a" }, { task: "b" }] });
});

test("a helper does not get a file that OMP opened by itself", async () => {
  const messages = [{ role: "user" }, { role: "fileMention" }];
  const [main, helper] = [await chat("ask"), await chat("ask", { agent: true })];
  assert.deepEqual([await main.all("context", { messages }), await helper.all("context", { messages }), await helper.all("context", { messages: [messages[0]] })], [undefined, { messages: [{ role: "user" }] }, undefined]);
});

test("only the chat's own model shortens it", async () => {
  await chat("ask");
  await chat("ask");
  const { SessionMaintenance } = await import(pathToFileURL(join(omp, "session/session-maintenance.js")).href), at = new SessionMaintenance();
  const [own, small, other] = [{ provider: "a", id: "x" }, { provider: "a", id: "s" }, { provider: "b", id: "y" }];
  assert.deepEqual(at.resolveCompactionModelCandidates(own, [other, small]), [own]);
  // One that the own model cannot do is not passed on to another maker.
  assert.deepEqual(at.resolveCompactionModelCandidates(own, [other], (one) => one !== own), []);
});

test("a search is asked about if a file .git leads to another computer", async () => {
  const cwd = mkdtempSync(join(home, "folder-"));
  put(join(cwd, "a/b/.git"), "gitdir: //nas/x\n");
  put(join(cwd, "c/.git"), "gitdir: ../.git/modules/c\n");
  put(join(cwd, "node_modules/x/.git"), "gitdir: //other/x\n");
  const search = { pattern: "x", path: "." }, ask = await chat("ask", { cwd, says: () => true }), no = await chat("read", { cwd });
  assert.deepEqual([await no.call("grep", search), await no.call("read", { path: "a.txt" })], ["blocked", "goes on"]);
  assert.deepEqual([await ask.call("read", { path: "a.txt" }), await ask.call("grep", search), await ask.call("glob", { path: "**" }), ask.asked], ["goes on", "goes on", "goes on", ["Connect to nas?"]]);
});

test("such a file is found wherever a search goes", async () => {
  const other = mkdtempSync(join(home, "folder-"));
  const asks = async (files, input = { path: "." }, toolName = "grep") => {
    const cwd = mkdtempSync(join(home, "folder-"));
    for (const [name, text] of Object.entries(files)) put(join(cwd, name), text);
    const one = await chat("ask", { cwd, says: () => true });
    await one.call(toolName, input);
    return one.asked;
  };
  // Behind the folder that it names stands another file, which OMP opens too.
  assert.deepEqual(await asks({ "a/.git": "gitdir: ../b\n", "b/commondir": "//nas/x\n" }), ["Connect to nas?"]);
  assert.deepEqual(await asks({ "a/.git": "gitdir: ../b\n", "b/commondir": "..\n" }), []);
  for (const folder of ["dist", "target/doc", ".venv"]) assert.deepEqual(await asks({ [`${folder}/.git`]: "gitdir: //nas/x" }), ["Connect to nas?"], folder);
  assert.deepEqual(await asks({ "a/.git": "gitdir: //./C:/../UNC/nas/x" }), ["Connect to another computer?"]);
  // A search in another folder, by a pattern too, and what that folder lies in.
  put(join(other, ".git"), "gitdir: //far/x");
  put(join(other, "deep/a.txt"), "");
  for (const path of [other, join(other, "deep"), `${other}/**/*.txt`, `src;${other}`]) assert.deepEqual(await asks({}, { path }), ["Connect to far?"], path);
  assert.deepEqual(await asks({}, { pattern: `${other}/*` }, "glob"), ["Connect to far?"]);
  assert.deepEqual(await asks({ "node_modules/x/.git": "gitdir: //nas/x" }, { path: "node_modules/x" }), ["Connect to nas?"]);
});

test("no other model is asked what tools are for", async () => {
  const { notes } = await chat("full");
  const { AgentSession } = await import(pathToFileURL(join(omp, "session/agent-session.js")).href), at = new AgentSession();
  at.startHintCompression();
  assert.deepEqual([at.asked, notes.some((note) => note.includes("what the tools"))], [undefined, false]);
});

test("what a project says about itself does not take the place of the person's own", async () => {
  const seen = [], reader = (id, items) => ({ id, load: async (ctx) => (seen.push([id, ctx.cwd === work]), { items, warnings: [] }) }), item = (name, level) => ({ name, level });
  await import(pathToFileURL(join(omp, "capability.js")).href);
  const both = [item("theirs", "project"), item("mine", "user")];
  const parts = ["context-files", "system-prompt", "model-instructions", "instructions", "rules", "skills", "slash-commands", "prompts", "mcps", "ssh"];
  for (const part of parts) globalThis.readers[part] = { providers: [reader("native", []), reader("ssh-json", []), reader("agents", both), reader("claude-plugins", both), reader("agent-plugins", both)] };
  await chat("ask");
  const load = async (part, id) => (await globalThis.readers[part].providers.find((one) => one.id === id).load({ cwd: work, repoRoot: work })).items.map((one) => one.name);
  assert.deepEqual([await load("system-prompt", "agents"), await load("skills", "agents"), await load("context-files", "agents")], [["mine"], ["mine"], ["theirs", "mine"]]);
  assert.deepEqual([await load("rules", "claude-plugins"), await load("mcps", "agent-plugins")], [["mine"], ["theirs", "mine"]]);
  assert.deepEqual(seen.map(([id, there]) => `${id} ${there}`), ["agents true", "agents true", "agents true", "claude-plugins false", "agent-plugins false"]);
});

test("an agent of its own opens the one program it was started for", async () => {
  const opens = async (path, { hasUI = false, says, given = join(work, "Demo.exe") } = {}) => {
    process.env.LUMA_OPENS = given;
    delete globalThis[Symbol.for("luma.disassembler")];
    const one = await chat("ask", { says, hasUI });
    Object.assign(one.settings, { "eval.envPassthrough.names": [] });
    const said = await one.all("tool_call", { toolName: "read", input: { path }, toolCallId: "1" });
    delete process.env.LUMA_OPENS;
    return [said?.block ? said.reason : "goes on", one.asked.length];
  };
  assert.deepEqual([await opens("demo.exe:main"), await opens(`${join(work, "DEMO.EXE")}:main`)], [["goes on", 0], ["goes on", 0]]);
  // Nobody is there to say no, so it does not say that somebody did.
  assert.deepEqual(await opens("other.exe:main"), ["Nobody can be asked here, so this is refused.", 1]);
  assert.match((await opens("other.exe:main", { hasUI: true }))[0], /^The person does not want this file/);
  assert.deepEqual(await opens("demo.exe:main", { hasUI: true, given: "", says: () => true }), ["goes on", 1]);
});

test("the window hears once which tools there are", async () => {
  const { all, told } = await chat("ask");
  await all("turn_start", {});
  await all("turn_start", {});
  assert.deepEqual([told.length, Object.keys(told[0])], [1, ["ida", "other"]]);
});

test("the first message waits for the MCP servers, and not for ever", async () => {
  process.env.LUMA_MCP_WAIT = "300";
  after(() => { delete process.env.LUMA_MCP_WAIT; delete globalThis.mcps; delete globalThis.mcpsReady; });
  const server = (status) => [{ name: "slow", status }];
  // One that needs a moment is there when the message goes out, and nothing is said.
  const { all, notes } = await chat("ask");
  globalThis.mcps = server("connecting");
  globalThis.mcpsReady = () => new Promise((done) => setTimeout(() => { globalThis.mcps = server("connected"); done(); }, 60));
  await all("before_agent_start", {});
  assert.deepEqual([globalThis.mcps[0].status, notes], ["connected", []]);
  // One that hangs is waited for once.
  let asked = 0;
  globalThis.mcps = server("connecting");
  globalThis.mcpsReady = () => { asked += 1; return new Promise(() => {}); };
  await all("before_agent_start", {});
  await all("before_agent_start", {});
  assert.deepEqual([asked, notes], [1, ["Still starting: slow. This answer goes on without the tools of this MCP server."]]);
  delete globalThis.mcpsReady;
});

test("an open chat takes the servers that changed, once", async () => {
  const { AgentSession } = await import(pathToFileURL(join(omp, "session/agent-session.js")).href), file = join(home, ".mcp.json"), SESSION = Symbol.for("luma.session");
  after(() => { delete globalThis.reload; delete globalThis[SESSION]; delete globalThis.stopped; for (const one of [file, join(home, "mcp-again")]) rmSync(one, { force: true }); });
  writeFileSync(file, "one");
  let times = 0;
  globalThis.reload = async () => { times += 1; };
  const { all, notes } = await chat("ask"), agent = await chat("ask", { agent: true }), say = async (who) => { new AgentSession().startPendingMCPDiscovery(); await who.all("before_agent_start", {}); };
  await say({ all });
  assert.equal(times, 0);
  writeFileSync(file, "two");
  await say(agent);
  assert.equal(times, 0);
  await say({ all });
  await say({ all });
  assert.deepEqual([times, notes, globalThis.stopped], [1, [], undefined]);
  // "Restart servers" stops them all first, also if the list is the same.
  globalThis.mcps = [];
  writeFileSync(join(home, "mcp-again"), "1");
  await say({ all });
  await say({ all });
  assert.deepEqual([times, globalThis.stopped], [2, 1]);
  delete globalThis.mcps;
  globalThis.reload = async () => { throw new Error("gone"); };
  writeFileSync(file, "three");
  await say({ all });
  assert.match(notes[0], /^Your changes to the MCP servers did not reach this chat\..* gone$/);
});

test("the person hears once that an MCP server did not start", async () => {
  after(() => delete globalThis.mcps);
  const { all, notes } = await chat("ask"), down = (name, error, status = "disconnected") => ({ name, status, error }), key = `sk-${"a1B2".repeat(12)}`;
  // Before OMP has any, while one still starts, and when one was only stopped because nobody used it.
  await all("before_agent_start", {});
  globalThis.mcps = [down("slow", undefined, "connecting"), down("idle"), down("good", undefined, "connected")];
  await all("before_agent_start", {});
  assert.deepEqual(notes, []);
  globalThis.mcps = [down("bad", `Error:\n  no module, key ${key}`), down("good", undefined, "connected")];
  await all("before_agent_start", {});
  await all("turn_start", {});
  assert.equal(notes.length, 1);
  assert.match(notes[0], /^The MCP server bad did not start, so this chat goes on without its tools\. It said: Error: no module, key /);
  assert.ok(!notes[0].includes(key));
  // Once it ran again, a new failure is news.
  globalThis.mcps = [down("bad", undefined, "connected")];
  await all("turn_start", {});
  globalThis.mcps = [down("bad", "x".repeat(900))];
  await all("turn_start", {});
  assert.ok(notes.length === 2 && notes[1].length < 420);
  // An agent does not say it again.
  const agent = await chat("ask", { agent: true });
  await agent.all("before_agent_start", {});
  assert.deepEqual(agent.notes, []);
});
