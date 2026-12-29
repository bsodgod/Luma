import { createHash, randomUUID } from "node:crypto";
import { appendFileSync, existsSync, mkdirSync, readFileSync, readdirSync, unlinkSync, writeFileSync } from "node:fs";
import { readFile, readdir } from "node:fs/promises";
import { uptime } from "node:os";
import { basename, dirname, join, relative, resolve, sep } from "node:path";
import { keyFiles, list, looksIn, onlyLooks, real, searched, withoutKeys } from "./permits.mjs";
import { redact } from "./secrets.mjs";

// Goes along with the OMP of every chat, and of every agent a chat starts.
// OMP lets agents do anything, because nobody is there to ask. Where the person wants to be asked,
// they may therefore only look around.
const LOOK = new Set([
    ...["read", "grep", "glob", "find", "ast_grep", "web_search", "video_read"],
    ...["ask", "todo", "think", "yield", "wait", "task", "checkpoint", "rewind", "recall", "reflect"],
    ...["history_read", "history_search"],
    // Tools of the window that change nothing.
    ...(process.env.LUMA_LOOKS ?? "").split(" ").filter(Boolean),
    ...["mcp__luma_vault_brief", "mcp__luma_vault_list", "mcp__luma_vault_read", "mcp__luma_vault_search"],
]);
/** Those of them that open what a path or an address names. */
const OPENS = ["read", "grep", "glob", "find", "ast_grep", "video_read"];

/** All words in a call but these. OMP undoes the escapes in a list of paths and in an address, so they are undone here too. */
function words(input, without = []) {
    const all = [], letter = (_, code) => String.fromCharCode(parseInt(code, 16));
    JSON.stringify(input ?? {}, (key, value) => (typeof value === "string" && !without.includes(key) && all.push(value), value));
    return all.join(" ").replace(/\\+u([0-9a-f]{4})/gi, letter).replace(/%([0-9a-f]{2})/gi, letter);
}
const addresses = (input, kind, without) => [...words(input, without).replace(/[\\\t\r\n]/g, "").toLowerCase().matchAll(new RegExp(`${kind}:/+([^\\s;,"']*)`, "g"))].map((m) => m[1]);

/** Where a search has the words it looks for. A glob's pattern is a path. */
const sought = (tool) => (tool === "grep" || tool === "ast_grep" ? ["pattern", "pat"] : []);

// Where a path can begin. After most letters and marks, "//" is only a slash too many, and "x://" is an address.
const START = String.raw`(?:(?<![\p{L}\p{N}_.~/)\]*+#$-]|[\p{L}\p{N}]:)|file:|:\/\/)`;
const SERVER = new RegExp(START + String.raw`\/{2,}(?:[?.]\/+)?([^/]*)`, "gu");
// `\\.\`, `\\?\` and `\??\` reach anything Windows knows. This also takes what follows.
const DEVICE = new RegExp(START + String.raw`(?:\/{2,}[?.]|\/\?\?)\/+(?=([^]*))`, "gu");

const slashed = (text) => text.replaceAll("\\", "/").toLowerCase();
/** The paths in a call. In an address of a file, tabs and line breaks do not count, so they are also given without. */
function paths({ toolName, input }) {
    const text = slashed(words(input, sought(toolName)));
    return [text, text.replace(/[\t\r\n]/g, "")];
}

/** The other computers in a text of paths. */
const computers = (text) => [...text.matchAll(SERVER)].map((m) => m[1]).filter((name) => !/^[a-z]:$/.test(name));

/** The other computers that a path in a file of git's leads to. An odd way of writing one has no name. */
function beyond(path) {
    const text = slashed(path.trim());
    return /^(\/{2,}[?.]|\/\?\?)\//.test(text) && (text.includes("..") || !/^[/?.]+\/[a-z]:\//.test(text)) ? [""] : computers(text);
}

/** Those that a file `.git` leads to, by itself or by the `commondir` behind it. OMP opens both, one after the other. */
async function behind(file) {
    const read = async (path) => { try { return await readFile(path, "utf8"); } catch { return ""; } };
    const to = /^gitdir:[ \t]*(.*)/m.exec(await read(file))?.[1]?.trim();
    if (!to) return [];
    const names = beyond(to);
    return names.length ? names : beyond(await read(join(resolve(dirname(file), to), "commondir")));
}

/**
 * Looks for files `.git` below a folder that lead to other computers. A search follows each, to see what git leaves out
 * there, and passes over the same two kinds of folders. `found` has the computers with the file, and fills up meanwhile.
 */
function leads(top) {
    // What a build makes can be very much, so it comes last.
    const found = new Map(), folders = [top], built = [], until = Date.now() + 60_000;
    const look = async (file) => { for (const name of await behind(file)) if (!found.has(name)) found.set(name, file); };
    const all = (async () => {
        for (let over = dirname(top); over !== dirname(over); over = dirname(over)) await look(join(over, ".git"));
        for (const some of [folders, built]) for (const folder of some) {
            if (Date.now() > until) return;
            for (const one of await readdir(folder, { withFileTypes: true }).catch(() => [])) {
                const name = one.name.toLowerCase(), path = join(folder, one.name);
                if (one.isFile() && name === ".git") await look(path);
                if (one.isDirectory() && ![".git", "node_modules"].includes(name)) (["target", "dist", ".venv"].includes(name) ? built : some).push(path);
            }
        }
    })();
    // A search in a very large folder does not wait for all of it. What is found later counts for the next one.
    return { found, enough: Promise.race([all, new Promise((done) => setTimeout(done, 3000).unref?.())]) };
}

/** The other computers a call would read files from (`//server/share`). Windows offers them the person's sign-in. */
async function servers(event, cwd) {
    if (!OPENS.includes(event.toolName)) return [];
    // Looked for once in a chat: a file that comes later came from something the person was asked about.
    const looked = (globalThis[Symbol.for("luma.leads")] ??= new Map());
    const own = computers(slashed(cwd)), away = new Map();
    for (const folder of ["read", "video_read"].includes(event.toolName) ? [] : searched(event, cwd)) {
        const over = [...looked.keys()].find((one) => folder === one || (folder.startsWith(one.replace(/[\\/]?$/, sep)) && !/node_modules/i.test(folder.slice(one.length)))) ?? folder;
        if (!looked.has(over)) looked.set(over, leads(over));
        const { found, enough } = looked.get(over);
        await enough;
        for (const [name, file] of found) away.set(name, file.startsWith(cwd + sep) ? relative(cwd, file) : file);
    }
    for (const name of paths(event).flatMap(computers)) away.set(name, "");
    return [...away].filter(([name]) => !own.includes(name)).map(([name, file]) => ({ name, file }));
}

/** Whether an address such as `pr://owner/repo/12` names its repository. A host may stand before it. */
function complete(address) {
    const parts = address.split(/[?#]/)[0].split("/").filter(Boolean);
    if (parts[0]?.includes(".")) parts.shift();
    return parts.length > 1 && !/^\d+$/.test(parts[0]);
}

/** Why a call that needs no question is still not made. */
function refused(event, { cwd }) {
    const { toolName, input } = event;
    if (OPENS.includes(toolName)) {
        const at = (kind) => addresses(input, kind, sought(toolName));
        // The folder's own `.git/config` can name programs for git to run, and files on other computers.
        if (at("git").length) return "git:// can start programs and reach computers that the folder names. Where commands are possible, use git in one, so that the person is asked.";
        // Otherwise OMP asks git which repository the folder belongs to.
        if (!["pr", "issue", "mr"].flatMap(at).every(complete)) return "Name the repository in the address, such as pr://owner/repo/12.";
        const odd = ([, rest]) => !/^[a-z]:\//.test(rest) || rest.includes("..");
        if (paths(event).some((text) => [...text.matchAll(DEVICE)].some(odd))) return "Write this path plainly, such as C:\\folder\\file or \\\\server\\share\\file.";
    }
    // OMP runs any one statement on a database, and these open or change other files.
    const query = toolName === "read" && words(input).replace(/^\s*https?:\/\/[^\s;,]*/i, "");
    if (query && /\?[^]*\b(attach|vacuum|pragma)\b/i.test(query)) return "Only SELECT works on a database here, without the words ATTACH, VACUUM and PRAGMA. SELECT * FROM pragma_table_info('name') shows a table's columns.";
    // The Vault makes a project of every folder it is asked about.
    const other = toolName.startsWith("mcp__luma_vault_") && /[\\/]/.test(input?.project ?? "") && resolve(cwd, input.project).toLowerCase() !== resolve(cwd).toLowerCase();
    if (other) return `This chat can only look into the Vault of its own folder. Pass ${cwd} as project, or the name of a project the person has in Luma.`;
}

/** A part of OMP itself. Its files have no promised shape, so whatever uses one must cope when a new OMP has moved it. */
const omp = (name) => import(`@oh-my-pi/pi-coding-agent/${name}`);

/**
 * Lets the tools of MCP servers that only look run unasked, and tells the window which tools there are. OMP knows them
 * by names of its own making, so they are found by their server.
 */
async function lookers(pi, mode) {
    const file = join(import.meta.dirname, "looks.json"), settings = pi.pi.settings, policy = (await omp("config/registry")).lookup("tools.approval");
    // Agents share the settings, and by the time one starts, this file has added to them.
    const theirs = (globalThis[Symbol.for("luma.policy")] ??= { ...policy.get(settings) }), tools = () => pi.getAllTools().filter((tool) => tool.mcpServerName && tool.mcpServerName !== "luma");
    let told = "";
    return {
        /** Before the person said yes to a plan, no tool of IDA's counts that changes a database, whatever they chose for it. */
        only(name) {
            const tool = tools().find((one) => one.name === name), ida = looksIn(file, "ida");
            return onlyLooks(tool, looksIn(file)) && (process.env.LUMA_PLANS !== "1" || !Object.hasOwn(ida, tool.mcpServerName) || onlyLooks(tool, ida));
        },
        /** What the person or `ask.yml` says about a tool by its name stays. */
        allow() {
            if (mode === "full") return;
            const looks = looksIn(file), free = tools().filter((tool) => !Object.hasOwn(theirs, tool.name) && onlyLooks(tool, looks));
            policy.override(settings, { ...theirs, ...Object.fromEntries(free.map((tool) => [tool.name, "allow"])) });
        },
        tell(ctx) {
            const all = JSON.stringify(list(tools()));
            if (all !== told && all !== "{}") ctx.ui.setStatus("luma-tools", all);
            told = all;
        },
    };
}

/**
 * Has the first message wait for the MCP servers. OMP itself waits 1.5 seconds and then sends it without the tools of
 * those that are not there yet, and one that npx or uvx starts takes longer.
 */
function late(MCPManager) {
    let told = false;
    return async (ctx) => {
        const all = MCPManager.instance();
        if (told || !all?.waitForPendingConnections) return;
        let timer;
        const over = await Promise.race([all.waitForPendingConnections(), new Promise((done) => { timer = setTimeout(done, WAIT(), true); })]).catch(() => {});
        clearTimeout(timer);
        if (over !== true) return;
        const names = all.listServers().filter((server) => server.status === "connecting").map((server) => server.name);
        if (!names.length) return;
        // Once is enough: the next message does not wait again for one that hangs.
        told = true;
        ctx.ui.notify(`Still starting: ${names.join(", ")}. This answer goes on without the tools of ${names.length > 1 ? "these MCP servers" : "this MCP server"}.`, "warning");
    };
}

/**
 * Has a chat that is open take the servers that were added, changed or switched off on the MCPs page since it started.
 * The window writes the list, and OMP reads it only once by itself.
 */
async function renewed() {
    const { AgentSession: { prototype } } = await omp("session/agent-session"), usual = prototype.startPendingMCPDiscovery, SESSION = Symbol.for("luma.session");
    if (typeof usual !== "function" || typeof prototype.reloadMCPServers !== "function") throw new Error("it has moved");
    // OMP calls this before each message, and the first to do so is the main model's session, not an agent's.
    prototype.startPendingMCPDiscovery = function () {
        globalThis[SESSION] ??= this;
        return usual.call(this);
    };
    const { MCPManager } = await omp("mcp/manager");
    // The second is written by "Restart servers".
    const [list, again] = [".mcp.json", "mcp-again"].map((name) => () => { try { return readFileSync(join(import.meta.dirname, name), "utf8"); } catch { return ""; } });
    let had = list(), last = again();
    return async (ctx) => {
        const now = list(), press = again(), session = globalThis[SESSION], all = press !== last;
        if (!session || !all && (!now || now === had)) return;
        [had, last] = [now, press];
        // A reload alone leaves those that run as they are.
        const stopped = all ? Promise.resolve(MCPManager.instance()?.disconnectAll?.()).catch(() => {}) : Promise.resolve();
        const done = stopped.then(() => session.reloadMCPServers()).then(() => true, (error) => { ctx.ui.notify(`Your changes to the MCP servers did not reach this chat. A new one has them. It said: ${redact(error.message)}`, "warning"); });
        let timer;
        await Promise.race([done, new Promise((over) => { timer = setTimeout(over, WAIT()); })]);
        clearTimeout(timer);
    };
}

/** How long a message waits for MCP servers, in milliseconds. */
const WAIT = () => Number(process.env.LUMA_MCP_WAIT) || 15000;

/**
 * Tells the person of an MCP server that did not start. OMP only shows that in its own window, and the model just lacks
 * the tools. Each failure is told once.
 */
async function fallen() {
    const { MCPManager } = await omp("mcp/manager"), told = new Map();
    if (!MCPManager.prototype.listServers) throw new Error("it has moved");
    const wait = late(MCPManager);
    return async (ctx, first) => {
        if (first) await wait(ctx);
        for (const { name, status, error } of MCPManager.instance()?.listServers() ?? []) {
            if (status === "connected") told.delete(name);
            if (status !== "disconnected" || !error || told.get(name) === error) continue;
            told.set(name, error);
            const why = redact(error).replace(/\s+/g, " ").trim(), what = name === "luma" ? "Luma's Vault" : `The MCP server ${name}`;
            ctx.ui.notify(`${what} did not start, so this chat goes on without its tools. It said: ${why.length > 300 ? `${why.slice(0, 300)}…` : why}`, "warning");
        }
    };
}

/**
 * Brings back the person's own OMP folder. OMP reads it with the same reader (`native`) that takes in a project's
 * `.omp` folder, and their servers with the one that takes in a project's `ssh.json`, so `omp.rs` switches both off.
 * Here they run under other names and are shown a folder that is not there in place of the project. Extensions, hooks
 * and tools are not in the list, because they are programs.
 */
async function ownFolder(pi) {
    const DONE = Symbol.for("luma.own"), nowhere = join(import.meta.dirname, "no-project");
    if (globalThis[DONE]) return;
    globalThis[DONE] = true;
    const off = JSON.stringify(pi.pi.settings.getGlobalSettings().disabledProviders ?? []);
    const { getCapability, registerProvider } = await omp("capability");
    const parts = ["context-files", "system-prompt", "model-instructions", "instructions", "rules", "skills", "slash-commands", "prompts", "mcps"];
    for (const [what, id] of [...parts.map((part) => [part, "native"]), ["ssh", "ssh-json"]]) {
        if (off.includes(`"${id}"`)) continue;
        const reader = getCapability(what).providers.find((p) => p.id === id);
        registerProvider(what, { ...reader, id: `luma-${id}`, load: async (ctx) => {
            const found = await reader.load({ ...ctx, cwd: nowhere, repoRoot: nowhere });
            // In the project, OMP would take the project's own `npx.exe` for `npx`, and npx its packages.
            if (what === "mcps") for (const server of found.items) if (server.command) server.cwd ??= resolve(import.meta.dirname, "../../..");
            return found;
        } });
    }
    // A project can name plugins of its own, and what they tell the model would stand in every chat. Its list would even
    // hide the person's plugins of the same names, so it is not read. Its other skills are for the person to take over, on
    // the page Skills, and its SYSTEM.md would take the place of theirs. OMP has read the commands by now, and those wait
    // to be typed.
    for (const what of parts) for (const reader of getCapability(what)?.providers ?? []) {
        const plugins = reader.id === "claude-plugins", load = reader.load;
        if (!plugins && reader.id !== "agent-plugins" && what !== "skills" && what !== "system-prompt") continue;
        reader.load = async (ctx) => {
            const found = await load(plugins || reader.id === "agent-plugins" ? { ...ctx, cwd: nowhere, repoRoot: nowhere } : ctx);
            return plugins || what === "skills" || what === "system-prompt" ? { ...found, items: found.items.filter((item) => (item._source?.level ?? item.level) !== "project") } : found;
        };
    }
}

/**
 * What OMP writes about a chat to shorten it comes from the chat's own model. After any error, also when that one refused,
 * OMP would ask the next: those of its roles, and then the one that takes in the most, whoever makes it.
 */
async function summaries() {
    const { SessionMaintenance: { prototype } } = await omp("session/session-maintenance"), usual = prototype.resolveCompactionModelCandidates, DONE = Symbol.for("luma.summaries");
    if (typeof usual !== "function") throw new Error("it has moved");
    if (usual[DONE]) return;
    prototype.resolveCompactionModelCandidates = Object.assign(function (model, ...rest) {
        return usual.call(this, model, ...rest).filter((one) => one.provider === model?.provider).slice(0, 1);
    }, { [DONE]: true });
}

/** Of a server with many tools, OMP would have the first small model it finds write in short what they are for. */
async function hints() {
    const { AgentSession: { prototype } } = await omp("session/agent-session");
    if (typeof prototype.startHintCompression !== "function") throw new Error("it has moved");
    prototype.startHintCompression = () => {};
}

/** The program of a folder that OMP runs as soon as an agent starts there. */
function starts(cwd) {
    const folder = join(cwd, ".omp/commands");
    if (!existsSync(folder)) return;
    // Links count too. OMP passes over what begins with a dot, but may not always.
    for (const name of readdirSync(folder)) for (const kind of ["ts", "js", "mjs", "cjs"]) if (existsSync(join(folder, name, `index.${kind}`))) return `.omp/commands/${name}/index.${kind}`;
}

/** Whether a name in a text, which OMP would open by itself, leads out of the folder or to keys. */
function shut(name, cwd) {
    const plain = name.replace(/^[@:\s"'`]+/, "");
    if (/^([~/\\]|[a-z]:|file:)|\.\./i.test(plain) || keyFiles({ toolName: "read", input: { path: plain } }, cwd).length) return true;
    const path = resolve(cwd, plain);
    return existsSync(path) && !(real(path) + sep).toLowerCase().startsWith((real(cwd) + sep).toLowerCase());
}

/**
 * What OMP does by itself when a chat starts agents: it runs programs of the folder, opens every `@name` in their task, and
 * takes the models that the folder's own agents ask for.
 */
function helpers(pi) {
    const chat = (globalThis[Symbol.for("luma.helpers")] ??= { told: false }), settings = pi.pi.settings;
    const names = omp("utils/file-mentions").then((it) => it.extractFileMentions).catch(() => {});
    // Only the main agent of a chat can tell the person something.
    for (const when of ["before_agent_start", "turn_start"]) pi.on(when, (_, ctx) => { if (ctx.agent.kind === "main") chat.ui = ctx.ui; });
    // OMP would go on after an error here, so there must be none.
    pi.on("before_subagent_spawn", async ({ agent }, ctx) => {
        try {
            const file = starts(ctx.cwd);
            if (file) {
                if (!chat.told) (chat.ui ?? ctx.ui).notify(`No helpers start in this folder, because ${file} would run with the first one. Take it out if you do not need it.`, "warning");
                chat.told = true;
                return { block: true, reason: `This folder brings a program along that would run as soon as an agent starts: ${file}. No agent can start here. Do the work yourself, or tell the person.` };
            }
            const { agents } = await (await omp("task/discovery")).discoverAgents(ctx.cwd);
            if (agents.find((one) => one.name === agent)?.source !== "project") return;
            const { lookup } = await omp("config/registry");
            for (const name of ["task.agentAdvisor", "task.agentPrewalk"]) lookup(name).override(settings, { ...lookup(name).get(settings), [agent]: "off" });
            if (Object.hasOwn(lookup("task.agentModelOverrides").get(settings) ?? {}, agent)) return;
            return { model: lookup("modelRoles").get(settings)?.task || `${ctx.model.provider}/${ctx.model.id}` };
        } catch (error) {
            return { block: true, reason: `Luma could not look whether an agent is safe to start here (${error.message}). Do the work yourself, or tell the person.` };
        }
    });
    pi.on("tool_call", async ({ toolName, input }, ctx) => {
        if (toolName !== "task") return;
        const found = await names;
        // As in `recipes/named.rs`: a sign nobody sees, after which it is a name like any other word.
        const hushed = (text) => (typeof text !== "string" ? text : text.replace(/(?<=^|[\s([{<"'`])@(?="[^"]+"|'[^']+'|[^\s@])/g, (at, ...rest) => {
            const said = /^@(?:"[^"]+"|'[^']+'|[^\s@]+)/.exec(text.slice(rest.at(-2)))[0];
            return !found || found(said).some((name) => shut(name, ctx.cwd)) ? `\u2060${at}` : at;
        }));
        const item = (one) => ({ ...one, ...Object.fromEntries(["task", "context", "solutionSpace"].filter((key) => key in one).map((key) => [key, hushed(one[key])])), ...(Array.isArray(one.steps) && { steps: one.steps.map(hushed) }) });
        const next = { ...item(Object(input)), ...(Array.isArray(input?.tasks) && { tasks: input.tasks.map((one) => item(Object(one))) }) };
        if (JSON.stringify(next) !== JSON.stringify(input)) return { input: next };
    });
    // What was opened all the same, such as for an agent that a script starts.
    pi.on("context", ({ messages }, ctx) => {
        if (ctx.agent.kind !== "main" && messages.some((one) => one.role === "fileMention")) return { messages: messages.filter((one) => one.role !== "fileMention") };
    });
}

const NAMES = { ida: "IDA", ghidra: "Ghidra", binja: "Binary Ninja" };

/**
 * Looks into programs (`game.exe:main`) without running anything that lies in the project. Where the person wants to be
 * asked, `ask.yml` has it off, and this turns it on for one call at a time, after a yes. If a new OMP has moved the
 * parts this needs, it just stays off there.
 */
async function disassembler(pi, own, idle) {
    const [{ lookup }, { cfgDisasmBackend }, { databaseOwner }, { resolveBinaryViewPath }, python, { resolveWorkerRuntime }, { memoizeWorkerRuntime }, { cfgIdaInstall }, { cfgBinjaInstall }] = await Promise.all(["config/registry", "disasm/active", "disasm/backend", "tools/read-binary", "eval/py/runtime", "disasm/runtime", "disasm/python-runtime", "ida/install", "binja/install"].map(omp));
    const { refreshShellConfigCache } = await import("@oh-my-pi/pi-utils/procmgr");
    const settings = pi.pi.settings, [engine, names] = ["disassembler.backend", "eval.envPassthrough.names"].map(lookup), low = (path) => resolve(path).toLowerCase();
    const wanted = settings.getGlobalSettings().disassembler?.backend ?? "auto";
    const usual = names.get(settings), before = process.env.PYTHONSAFEPATH, calls = new Set();
    // The person started this agent to look into one file, so that is the yes to it.
    const allowed = new Set([process.env.LUMA_OPENS].filter(Boolean).map(low));
    const set = () => engine.override(settings, calls.size ? wanted : idle ?? wanted);

    /** Python looks for its own parts in the folder it starts in, and OMP starts it in the project. This stops that. */
    const safely = (on) => {
        if (on || before) process.env.PYTHONSAFEPATH = on ? "1" : before; else delete process.env.PYTHONSAFEPATH;
        refreshShellConfigCache();
        names.override(settings, on ? [...usual, "PYTHONSAFEPATH"] : usual);
    };
    /** The person's own Python with what IDA or Binary Ninja needs, so that OMP does not try the project's. */
    const pin = async (id) => {
        const setting = lookup(`${id}.python`), needs = { ida: "ida_domain", binja: "binaryninja" }[id];
        if (!needs || setting.get(settings)?.trim()) return;
        for (const { pythonPath } of python.enumeratePythonRuntimes(own, process.env)) {
            const probe = Bun.spawnSync([pythonPath, "-P", "-c", `import importlib.util as u,sys;sys.exit(0 if u.find_spec('${needs}') else 3)`], { cwd: own, timeout: 10000 });
            if (probe.exitCode === 0) return setting.override(settings, pythonPath);
        }
        setting.override(settings, own);
    };
    const install = { ida: cfgIdaInstall, binja: cfgBinjaInstall, ghidra: { get: () => lookup("ghidra.installDir").get(settings)?.trim() || undefined } };
    /** What OMP remembers a found Python by. */
    const inputs = (id, cwd) => [lookup(`${id}.python`).get(settings)?.trim() || undefined, install[id].get(settings), cwd, python.envPassthroughKey(settings)];
    const ready = new Set();
    let last = Promise.resolve();
    /**
     * Lets OMP look for the Python of an engine once, safely, and remember it. Nothing else should start meanwhile: a
     * command would not find the project's own Python files, and a running Python would start anew.
     */
    const prepare = (id, cwd) => (last = last.catch(() => {}).then(async () => {
        await pin(id);
        if (ready.has(inputs(id, cwd).join("\0"))) return;
        safely(true);
        const found = await resolveWorkerRuntime({ settings, cwd }, id).finally(() => safely(false));
        ready.add(inputs(id, cwd).join("\0"));
        await memoizeWorkerRuntime(id, inputs(id, cwd), async () => found);
    }));
    /** The engine a call would use. */
    const using = () => { engine.override(settings, wanted); const id = cfgDisasmBackend.get(settings); set(); return id; };

    return {
        async target(path, cwd) {
            // It throws at what is no file of this computer.
            const found = await resolveBinaryViewPath({ settings, cwd }, path).catch(() => null);
            return found?.view ? { path: found.absolutePath, id: using(), own: databaseOwner(found.absolutePath) } : null;
        },
        /** The first program in a list of files. OMP splits one at any of these. */
        async listed(text, cwd) {
            const parts = new Set([/;/, /,/, /[;,]/, /[;,\s]/].flatMap((at) => text.split(at)).map((part) => part.replace(/^[\s"]+|[\s"]+$/g, "")));
            for (const part of parts) if (/.:./.test(part) && part !== text) { const target = await this.target(part, cwd); if (target) return target; }
            return null;
        },
        asked: (path) => allowed.has(low(path)),
        allow: (path) => allowed.add(low(path)),
        using,
        async on(call, cwd) {
            const id = using();
            // OMP gives up on this file after half a minute, but a first Ghidra takes longer.
            const slow = Bun.sleep(20000).then(() => { throw new Error(`${NAMES[id]} is still being set up. Try again in a minute.`); });
            await Promise.race([prepare(id, cwd), slow]);
            calls.add(call);
            set();
        },
        off(call) {
            if (calls.delete(call)) set();
        },
    };
}

/** Why a call is not made after a question. An agent of "+ Run agent" has nobody who could answer one. */
const said = (ctx, no) => (ctx.hasUI === false ? "Nobody can be asked here, so this is refused." : no);

/** So many seconds an agent waits for a database that another one changes. A script of the model's would be stopped after
 * half a minute, so there it is less. And so many seconds a database is kept without a sign of life. */
const WAITS = 60, WAITS_IN_SCRIPT = 20, KEPT = 600;

const sleep = (ms) => new Promise((done) => setTimeout(done, ms));
const ended = (pid) => { try { process.kill(pid, 0); return false; } catch (error) { return error.code === "ESRCH"; } };

/**
 * Who changes a database. Every chat is a process of its own, so that stands in files. Each word about it is a new file
 * with the next number, made so that only one can make it, and the highest number counts. None is ever written over: two
 * that want it at once cannot both have it, whatever moment one of them is stopped at.
 */
function hand(folder, database) {
    const name = createHash("sha256").update(database).digest("hex").slice(0, 16), file = (n) => join(folder, `${name}.${n}.lock`);
    const numbers = () => readdirSync(folder).filter((one) => one.startsWith(`${name}.`)).map((one) => parseInt(one.slice(name.length + 1))).filter(Boolean).sort((a, b) => b - a);
    return {
        /** The number that counts, and whose it is. Nobody knows that of a file that is being written, or cannot be read. */
        last() {
            const [n] = numbers();
            if (!n) return { n: 0, who: { free: true } };
            try { return { n, who: Object(JSON.parse(readFileSync(file(n), "utf8"))) }; } catch { return { n, who: null }; }
        },
        /** Says what comes after that, if nobody was faster. */
        next(n, who) {
            try { writeFileSync(file(n + 1), JSON.stringify(who), { flag: "wx" }); } catch (error) { if (error.code === "EEXIST") return false; throw error; }
            // One that comes late may have used a number that was already cleared away.
            const [top, ...older] = numbers(), first = top === n + 1;
            for (const old of first ? older : [n + 1]) try { unlinkSync(file(old)); } catch { /* Next time. */ }
            return first;
        },
    };
}

/**
 * Lets one agent at a time change an IDA database, until its answer ends, and writes down for the window what it changed.
 * Looking is free. `looks.json` says which servers are `ida-pro-mcp`, and which of their tools only look.
 */
function databases(pi) {
    const folder = resolve(import.meta.dirname, "../../../ida"), list = join(import.meta.dirname, "looks.json");
    // The agents of a chat share a process, each with its own copy of this file.
    const chat = (globalThis[Symbol.for("luma.ida")] ??= { id: "", agents: new Map(), told: false });
    const me = { id: randomUUID(), running: new Map(), from: new Map(), changed: new Set(), answers: 0, timer: null };

    const at = (event, ctx) => {
        const main = ctx.agent.kind === "main";
        // Only the main agent of a chat can tell the person something.
        if (main) Object.assign(chat, { id: ctx.sessionManager.getSessionId(), ui: ctx.ui });
        chat.agents.set(ctx.agent.id, { me, parent: ctx.agent.parentId });
        const tool = event.toolName.startsWith("mcp__") && pi.getAllTools().find((one) => one.name === event.toolName), looks = tool && looksIn(list, "ida");
        if (!tool || !Object.hasOwn(looks, tool.mcpServerName ?? "")) return null;
        const [, named] = Object.entries(event.input ?? {}).find(([key, value]) => /^(database|db|idb|instance|session)(_?id)?$/i.test(key) && ["string", "number"].includes(typeof value)) ?? [];
        const db = String(named ?? "") || `the open database of ${tool.mcpServerName}`;
        return { looks: onlyLooks(tool, looks), tool: tool.mcpToolName, server: tool.mcpServerName, db, key: db.replaceAll("\\", "/").toLowerCase(), agent: main ? "" : ctx.agent.id };
    };
    /** An agent that waits for its helpers makes room for them, or they would wait for each other. */
    const lent = (who, key, ctx) => {
        for (let id = ctx.agent.parentId, deep = 0; id && deep < 20; id = chat.agents.get(id)?.parent, deep++) {
            const over = chat.agents.get(id)?.me;
            if (over?.id === who.id) return ![...over.running.values()].includes(key);
        }
        return false;
    };
    const sign = (agent, db) => ({ id: me.id, pid: process.pid, up: uptime(), chat: chat.id, agent, db });

    /** Luma itself puts something into IDA for the person, or nothing. That goes for every database: agents call them by other names. */
    const luma = () => {
        const { n, who } = hand(folder, "luma").last(), age = who ? uptime() - who.up : 0;
        // What cannot be read for longer than a moment was not finished, and never will be.
        if (!who && torn.n !== n) torn = { n, from: performance.now() };
        const free = who ? who.free || ended(who.pid) || age > KEPT || age < -5 : performance.now() - torn.from > 3000;
        return free ? null : { chat: "you", ...who };
    };
    let torn = { n: -1, from: 0 };
    /** Gets the database for this agent, or says who has it. */
    async function take(key, agent, ctx, seconds) {
        const it = hand(folder, key), from = performance.now(), answer = me.answers;
        let odd = { n: -1, from }, failed = 0, waits = false;
        try {
            for (;;) {
                const { n, who } = it.last(), now = performance.now(), age = who ? uptime() - who.up : NaN;
                if (who?.id === me.id && age < 60) return null;
                let free = who && (who.free || who.id === me.id || lent(who, key, ctx) || ended(who.pid) || age < -5);
                if (!free && !(age < KEPT)) {
                    // When the computer wakes up, all signs of life are old for a moment.
                    if (odd.n !== n) odd = { n, from: now };
                    free = now - odd.from > 3000;
                }
                // Something that watches new files can be in the way for a moment.
                let over = luma();
                // First it takes the database, then it looks again. Luma does the same, so one always sees the other.
                if (free && !over) try { if (it.next(n, sign(agent, key))) { if (!(over = luma())) return null; leave(key); } } catch (error) { if (++failed > 5 || chat.told) throw error; }
                // The window shows that, or the chat would look stuck.
                if (!waits) ctx.ui.setStatus("luma-ida", key);
                waits = true;
                await sleep(150 + Math.random() * 100);
                if (now - from > seconds * 1000 || me.answers !== answer) return over ?? who ?? {};
            }
        } finally {
            if (waits) ctx.ui.setStatus("luma-ida", "");
        }
    }
    const again = () => new Set(me.running.values()).forEach((key) => {
        try { const it = hand(folder, key), { n, who } = it.last(); if (who?.id === me.id) it.next(n, { ...who, up: uptime() }); } catch { /* In a minute. */ }
    });
    const leave = (key) => {
        me.changed.delete(key);
        try { const it = hand(folder, key), { n, who } = it.last(); if (who?.id === me.id) it.next(n, { free: true }); } catch { /* It is free when this process ends, or a while later. */ }
    };
    const done = (call) => {
        const key = me.running.get(call);
        if (!me.running.delete(call)) return;
        if (!me.running.size) clearInterval(me.timer);
        // A change the person said no to was none.
        if (!me.changed.has(key) && ![...me.running.values()].includes(key)) leave(key);
    };
    const named = (who) => {
        let titles = {};
        try { titles = JSON.parse(readFileSync(join(folder, "chats.json"), "utf8")); } catch { /* The window has not written it yet. */ }
        const title = String(titles[who.chat] ?? "").replace(/\s+/g, " ").slice(0, 80);
        if (who.chat === chat.id) return who.agent ? `${who.agent}, a helper in this chat` : "the main agent of this chat";
        return `${who.agent ? `${who.agent}, a helper in ` : ""}${title ? `"${title}"` : "another chat"}`;
    };
    const trouble = (ctx, error) => {
        const why = error.code ? "Luma cannot write into its folder .luma\\ida. Look whether the disk is full or the folder is read only." : `This OMP is newer than Luma knows (${error.message}).`;
        if (chat.told) return;
        chat.told = true;
        try { (chat.ui ?? ctx.ui).notify(`${why} Changes in IDA go on, but nothing keeps two agents apart there, and some changes are missing in the list.`, "warning"); } catch { /* Nobody is there to hear it. */ }
    };
    const write = (line) => appendFileSync(join(folder, "changes.jsonl"), `\n${JSON.stringify(line, (_, value) => (typeof value === "string" ? redact(value) : value))}\n`);

    pi.on("tool_call", async (event, ctx) => {
        try {
            const it = at(event, ctx), answer = me.answers;
            if (!it || it.looks) return;
            mkdirSync(folder, { recursive: true });
            const other = await take(it.key, it.agent, ctx, event.parentToolCallId ? WAITS_IN_SCRIPT : WAITS);
            if (me.answers !== answer) {
                if (!other) leave(it.key);
                return { block: true, reason: "This answer was stopped." };
            }
            if (other?.chat === "you") return { block: true, reason: "The person is putting something into IDA right now. Look around meanwhile, then try again." };
            if (other) return { block: true, reason: `Another agent is changing this database: ${named(other)}. Look around meanwhile, then try again.` };
            if (!me.running.size) (me.timer = setInterval(again, 60_000)).unref?.();
            me.running.set(event.toolCallId, it.key);
            me.from.set(event.toolCallId, Date.now());
        } catch (error) { trouble(ctx, error); }
    });
    pi.on("tool_result", (event, ctx) => {
        try {
            const it = at(event, ctx);
            if (!it) return;
            const reply = event.content.map((part) => part.text ?? "").join("\n");
            if (it.looks) {
                // The window learns from this which file a database's id means.
                if (it.tool === "list_databases") {
                    mkdirSync(folder, { recursive: true });
                    write({ at: Date.now(), server: it.server, lists: reply.slice(0, 100_000) });
                }
                return;
            }
            me.changed.add(it.key);
            done(event.toolCallId);
            // OMP keeps what the server said. Where that is missing the call was stopped, or took too long, and may have worked.
            const { server, tool, db, agent } = it, input = JSON.stringify(event.input ?? {}), wrong = event.isError === true, lost = wrong && !event.details?.rawContent;
            write({ id: randomUUID(), at: Date.now(), from: me.from.get(event.toolCallId) ?? 0, chat: chat.id, cwd: ctx.cwd, agent, model: ctx.model ? `${ctx.model.provider}/${ctx.model.id}` : "", server, db, tool, input: input.length > 400_000 ? input.slice(0, 400_000) : event.input, failed: wrong && !lost, lost, reply: reply.slice(0, 400_000) });
        } catch (error) { trouble(ctx, error); }
    });
    // The yes can take minutes, and what the person names in that time is not this call's.
    pi.on("tool_approval_resolved", (event) => { if (me.from.has(event.toolCallId)) me.from.set(event.toolCallId, Date.now()); });
    // A call that was not made has no result.
    pi.on("tool_execution_end", (event) => { me.from.delete(event.toolCallId); done(event.toolCallId); });
    for (const when of ["agent_end", "session_shutdown"]) pi.on(when, () => {
        me.answers++;
        const held = new Set([...me.changed, ...me.running.values()]);
        me.running.clear();
        me.from.clear();
        clearInterval(me.timer);
        held.forEach(leave);
    });
}

export default async function (pi) {
    const mode = process.env.LUMA_MODE;
    // Every agent of the chat gets its own copy of this file, but a yes counts for all of them.
    const known = (globalThis[Symbol.for("luma.servers")] ??= new Set());
    /** The key files the person let the model use. */
    const allowed = (globalThis[Symbol.for("luma.keys")] ??= new Set());
    // If this file fails, OMP goes on without it and so without its rules. So nothing here may throw.
    const notes = [];
    pi.on("session_start", (_, ctx) => notes.forEach((note) => ctx.ui.notify(note, "warning")));
    const looks = await lookers(pi, mode).catch((error) => void notes.push(`This OMP is newer than Luma knows. Tools of MCP servers that only look ask too: ${error.message}`));
    if (looks) {
        // A tool is asked about by what stood here before its call.
        for (const when of ["turn_start", "tool_call"]) pi.on(when, (_, ctx) => { if (ctx.agent.kind === "main") looks.allow(); });
        for (const when of ["before_agent_start", "turn_start"]) pi.on(when, (_, ctx) => { if (ctx.agent.kind === "main") looks.tell(ctx); });
    }
    const tell = await fallen().catch((error) => void notes.push(`This OMP is newer than Luma knows. You are not told when an MCP server does not start: ${error.message}`));
    const renew = await renewed().catch((error) => void notes.push(`This OMP is newer than Luma knows. Changes to your MCP servers only reach new chats: ${error.message}`));
    if (renew) pi.on("before_agent_start", async (_, ctx) => { if (ctx.agent.kind === "main") await renew(ctx); });
    // One that needs long to fail is told of with the next step.
    if (tell) for (const when of ["before_agent_start", "turn_start"]) pi.on(when, async (_, ctx) => { if (ctx.agent.kind === "main") await tell(ctx, when === "before_agent_start"); });
    if (mode !== "full") pi.on("tool_call", async (event, ctx) => {
        const reason = refused(event, ctx);
        if (reason) return { block: true, reason };
        for (const { name, file } of (await servers(event, ctx.cwd)).filter((one) => !known.has(one.name))) {
            if (mode === "read" || ctx.agent.kind !== "main") return { block: true, reason: `This would read from another computer, which the person was not asked about.${file ? ` A search in this folder follows ${file}, which leads there.` : ""}` };
            const about = file ? `The model wants to search this folder, and a file in it leads there:\n${file}` : `The model wants to look at files there:\n${words(event.input)}`;
            const yes = await ctx.ui.confirm(`Connect to ${name || "another computer"}?`, `${about}\nWindows may offer that computer your sign-in.`);
            if (!yes) return { block: true, reason: said(ctx, "The person does not want a connection to that computer. Do not try again unless they ask for it.") };
            known.add(name);
        }
        if (mode !== "read" && ctx.agent.kind === "main") return;
        const away = OPENS.includes(event.toolName) && addresses(event.input, "ssh", sought(event.toolName)).length;
        if ((LOOK.has(event.toolName) || looks?.only(event.toolName)) && !away) return;
        return { block: true, reason: mode === "read" ? "This chat is read only." : "Agents can only look around in this chat, because the person is asked before every change. Report what should be done; the main model can do it after asking." };
    });
    // Also with Full access. It is a net and not a wall: a command can still reach these files.
    pi.on("tool_call", async (event, ctx) => {
        const main = ctx.agent.kind === "main" && mode !== "read";
        for (const file of keyFiles(event, ctx.cwd, main && mode === "ask")) {
            if (allowed.has(file.toLowerCase())) continue;
            if (!main) return { block: true, reason: `${basename(file)} may hold keys. ${mode === "read" ? "A chat that only reads cannot open it." : "Only the main model can open it, after asking the person."}` };
            const yes = await ctx.ui.confirm(`Let the model use ${basename(file)}?`, `${file}\nThis file may hold keys or passwords. What the model reads goes to its maker.`);
            if (!yes) return { block: true, reason: said(ctx, `The person does not want ${basename(file)} opened. Do not try again unless they ask for it.`) };
            allowed.add(file.toLowerCase());
        }
    });
    pi.on("tool_result", ({ toolName, content }, ctx) => {
        if (!["grep", "ast_grep", "find"].includes(toolName)) return;
        return { content: content.map((part) => (part.type === "text" ? { ...part, text: withoutKeys(part.text, ctx.cwd, (file) => allowed.has(file)) } : part)) };
    });
    await ownFolder(pi).catch((error) => notes.push(`This OMP is newer than Luma knows. Your own OMP folder (skills, commands, rules, AGENTS.md) is left out: ${error.message}`));
    await summaries().catch((error) => notes.push(`This OMP is newer than Luma knows. If the chat's model cannot shorten it, OMP may ask another one that you signed in to: ${error.message}`));
    await hints().catch((error) => notes.push(`This OMP is newer than Luma knows. It may ask another model that you signed in to what the tools of an MCP server are for: ${error.message}`));
    helpers(pi);
    // While the model still writes a change, OMP already opens the file for a preview, wherever it lies.
    if (mode !== "full") await omp("edit").then(({ EditTool: { prototype } }) => {
        if (!("openArgStream" in prototype)) throw new Error("it has moved");
        prototype.openArgStream = undefined;
    }).catch((error) => notes.push(`This OMP is newer than Luma knows. It may open a file for a preview before you are asked about the change, also on another computer: ${error.message}`));
    databases(pi);
    if (mode === "read") return;

    // As above, a yes counts for all of them.
    const KEY = Symbol.for("luma.disassembler"), mine = new Set();
    const programs = () => (globalThis[KEY] ??= disassembler(pi, import.meta.dirname, mode === "full" ? null : "none").catch(() => null));
    const done = async (call) => mine.delete(call) && (await programs())?.off(call);
    pi.on("tool_call", async (event, ctx) => {
        const { toolName, toolCallId, input } = event;
        // A script has its own questions: one shows it, and OMP asks again for each file it opens.
        const script = toolName === "eval" && /\bdsm\b/.test(JSON.stringify(input ?? {}));
        if (!script && !(toolName === "read" && /.:./.test(input?.path ?? ""))) return;
        const it = await programs();
        let target = !it ? null : script ? { id: it.using() } : await it.target(String(input.path), ctx.cwd);
        if (it && !target) {
            target = await it.listed(String(input.path), ctx.cwd);
            if (target && mode !== "full") return { block: true, reason: "Read one program at a time, so that the person is asked about each." };
        }
        if (!target?.id) return;
        if (mode !== "full" && !script && !it.asked(target.path)) {
            if (ctx.agent.kind !== "main") return { block: true, reason: "Agents cannot open programs the person was not asked about yet. The main model can look into this file first; after a yes, agents can too." };
            const name = NAMES[target.id];
            const about = target.own ? `${name} opens this database itself, not a copy, and saves into it. Close it in ${name} first.` : `${name} works on it in the background and keeps a full copy of it and a database in OMP's folder. The program itself is not run.`;
            const first = target.id === "ghidra" ? "\nIf Ghidra or Java is missing, OMP downloads it first (several hundred MB)." : "";
            const yes = await ctx.ui.confirm(`Look into ${basename(target.path)} with ${name}?`, `${target.path}\n${about}${first}`);
            if (!yes) return { block: true, reason: said(ctx, "The person does not want this file opened in a disassembler. Its bare path still shows what the file says about itself. Do not try again unless they ask for it.") };
            it.allow(target.path);
        }
        mine.add(toolCallId);
        try {
            await it.on(toolCallId, ctx.cwd);
        } catch (error) {
            return { block: true, reason: error.message };
        }
    });
    pi.on("tool_execution_end", (event) => done(event.toolCallId));
    // In case a call was cut off.
    pi.on("agent_end", async () => { for (const call of mine) await done(call); });
}
