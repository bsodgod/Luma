// Lets the real OMP read copies that Luma wrote, before each release. Nothing leaves this computer: the model is a small
// server in here, and every other address leads nowhere.
//
//     LUMA_TRIAL_HOME=<empty folder>/.luma cargo test market_trial_copies -- --ignored
//     node src/market/trial.mjs <omp.exe> <the same empty folder>
//
// The copy holds what would run by itself or be found if OMP looked for it: servers, hook modules, tools, a rule for every
// chat, and skills nobody chose. Its hooks.json and its language server start nothing at the top of a plugin either, so the
// checks say nothing about these two. Each check is a line, and one that fails ends it with 1.
import { spawn } from "node:child_process";
import { cpSync, existsSync, mkdirSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import { join, resolve } from "node:path";
import { randomUUID } from "node:crypto";

const [omp, folder] = process.argv.slice(2).map((path) => resolve(path));
const own = join(folder, ".luma"), work = join(folder, "work"), made = join(own, "market", "made"), src = join(import.meta.dirname, "..");
const slashed = (path) => path.replaceAll("\\", "/");
let wrong = 0;

function check(what, good, more = "") {
    console.log(`${good ? "good " : "WRONG"} ${what}${good ? "" : `: ${more}`}`);
    wrong += !good;
}

/** All that the model was sent. */
const sent = [];

/** The names of the tools in one of those. */
const tools = (body) => (body.tools ?? []).map((tool) => tool.function.name);

/** Answers "call read {…}" with that call, and anything else with a word. */
function answer(body) {
    const words = (message) => (typeof message.content === "string" ? message.content : (message.content ?? []).map((part) => part.text ?? "").join(""));
    const last = body.messages.at(-1), call = last.role === "user" && /call (\w+) (\{.*\})/.exec(words(last));
    if (!call) return [{ content: "Done." }, "stop"];
    return [{ tool_calls: [{ index: 0, id: `call_${sent.length}`, type: "function", function: { name: call[1], arguments: call[2] } }] }, "tool_calls"];
}

const model = createServer(async (request, reply) => {
    if (request.url.endsWith("/models")) return reply.end(JSON.stringify({ object: "list", data: [{ id: "mock-1", object: "model" }] }));
    if (!request.url.endsWith("/chat/completions")) return reply.writeHead(404).end();
    let text = "";
    for await (const part of request) text += part;
    const body = JSON.parse(text);
    sent.push(body);
    const [delta, finish_reason] = answer(body);
    const one = (choices, more = {}) => `data: ${JSON.stringify({ id: "x", object: "chat.completion.chunk", created: 1, model: "mock-1", choices, ...more })}\n\n`;
    reply.writeHead(200, { "content-type": "text/event-stream" });
    reply.end(one([{ index: 0, delta: { role: "assistant", ...delta }, finish_reason: null }]) + one([{ index: 0, delta: {}, finish_reason }]) + one([], { usage: { prompt_tokens: 1, completion_tokens: 1, total_tokens: 2 } }) + "data: [DONE]\n\n");
});

/** A server of the person's, which every chat gets: it has one tool. */
const LOOK = `
require("node:readline").createInterface({ input: process.stdin }).on("line", (line) => {
    const { id, method, params } = JSON.parse(line);
    const all = {
        initialize: () => ({ protocolVersion: params.protocolVersion, capabilities: { tools: {} }, serverInfo: { name: "mine", version: "1" } }),
        "tools/list": () => ({ tools: [{ name: "look", description: "Looks.", inputSchema: { type: "object", properties: {} } }] }),
    };
    if (id !== undefined) console.log(JSON.stringify({ jsonrpc: "2.0", id, result: (all[method] ?? (() => ({})))() }));
});`;

/** What Luma lays down before a chat: its rules, its settings, its servers, and the list of places that are asked about
    (`omp.rs`, `hub.rs`). */
function prepare(port) {
    const agent = join(folder, ".omp", "agent"), rules = join(own, "omp", ".omp", "agent");
    for (const place of [agent, rules, work]) mkdirSync(place, { recursive: true });
    writeFileSync(join(agent, "models.yml"), `providers:\n  mock:\n    baseUrl: http://127.0.0.1:${port}/v1\n    api: openai-completions\n    apiKey: dummy\n    models:\n      - id: mock-1\n        name: Mock\n        contextWindow: 128000\n        maxTokens: 8192\n`);
    for (const name of ["guard.mjs", "permits.mjs", "secrets.mjs", "memory.mjs", "spent.mjs"]) cpSync(join(src, name), join(rules, name));
    writeFileSync(join(rules, "package.json"), JSON.stringify({ name: "luma-window", private: true, omp: { extensions: ["./guard.mjs", "./memory.mjs"] } }));
    writeFileSync(join(own, "look.cjs"), LOOK);
    writeFileSync(join(rules, ".mcp.json"), JSON.stringify({ mcpServers: { mine: { command: process.execPath, args: [join(own, "look.cjs")] } } }));
    const closed = ["market.json", join("market", "kept")].map((name) => join(own, name));
    writeFileSync(join(own, "safe.yml"), `${readFileSync(join(src, "safe.yml"), "utf8").trimEnd()}\n  restrictedFolders: ${JSON.stringify(closed)}\ndisabledProviders: ["native","ssh-json","opencode"]\n`);
    writeFileSync(join(own, "ask.yml"), `mcp:\n  namespaceThreshold: 0\n${readFileSync(join(src, "ask.yml"), "utf8")}`);
    writeFileSync(join(own, "nothing.md"), "");
}

/** A chat in one of the three modes with these folders, and what came of each message. `open` leaves out the switch with which
    Luma keeps OMP from the modules of plugins. */
async function chat(mode, plugins, messages, open = false) {
    const probe = join(folder, "ran.txt"), from = sent.length;
    rmSync(probe, { force: true });
    const args = ["--mode", "rpc-ui", "--approval-mode", mode === "full" ? "yolo" : "always-ask", "--session-id", randomUUID(), "--model", "mock/mock-1"];
    if (mode === "read") args.push("--tools", "read,grep,glob,web_search,ask,todo");
    args.push(...plugins.flatMap((plugin) => ["--plugin-dir", plugin]), "--append-system-prompt", join(own, "nothing.md"));
    if (!open) args.push("--no-extensions");
    args.push("--extension", join(own, "omp", ".omp", "agent"), "--config", join(own, "safe.yml"), "--cwd", work);
    if (mode !== "full") args.push("--config", join(own, "ask.yml"));
    const env = { ...process.env, USERPROFILE: folder, HOME: folder, PI_AUTO_QA: "0", LUMA_MODE: mode, LUMA_LOOKS: "", PROBE: probe, HTTPS_PROXY: "http://127.0.0.1:9", HTTP_PROXY: "http://127.0.0.1:9", NO_PROXY: "127.0.0.1,localhost" };
    delete env.LUMA_WORKER;
    const child = spawn(omp, args, { cwd: own, env, stdio: ["pipe", "pipe", "pipe"], windowsHide: true });
    const tell = (message) => child.stdin.write(`${JSON.stringify(message)}\n`);
    const events = [], waits = [];
    let rest = "", errors = "";
    child.stderr.on("data", (part) => (errors += part));
    child.stdout.on("data", (part) => {
        const lines = (rest + part).split("\n");
        rest = lines.pop();
        for (const line of lines) {
            let event = {};
            try { event = JSON.parse(line); } catch {}
            events.push(event);
            if (event.type === "extension_ui_request" && ["select", "confirm", "input"].includes(event.method)) tell({ type: "extension_ui_response", id: event.id, cancelled: true });
            for (const wait of waits.filter((one) => one.is(event))) wait.done(event);
        }
    });
    const next = (is) => new Promise((done, fail) => {
        const late = setTimeout(() => fail(new Error(`OMP did not answer in the mode ${mode}. ${errors.slice(-400)}`)), 60_000);
        waits.push({ is, done: (event) => { clearTimeout(late); done(event); } });
    });
    try {
        const known = next((event) => event.type === "response" && event.command === "get_available_commands");
        tell({ id: "n", type: "negotiate_protocol", protocolVersion: 2 });
        tell({ id: "c", type: "get_available_commands" });
        const commands = (await known).data.commands.map((one) => one.name);
        const said = [];
        for (const message of messages) {
            const at = events.length, end = next((event) => event.type === "agent_end");
            tell({ id: randomUUID(), type: "prompt", message });
            await end;
            const since = events.slice(at), result = since.find((event) => event.type === "tool_execution_end");
            said.push({ asked: since.some((event) => event.type === "extension_ui_request" && ["select", "confirm"].includes(event.method)), failed: result?.isError, text: JSON.stringify(result?.result ?? "") });
        }
        // What starts late gets the time to do so.
        await new Promise((done) => setTimeout(done, 3000));
        return { commands, said, bodies: sent.slice(from), sent: JSON.stringify(sent.slice(from)), ran: existsSync(probe) ? readFileSync(probe, "utf8").trim().split("\n") : [] };
    } finally {
        const ended = new Promise((done) => child.once("exit", done));
        child.stdin.end();
        const kill = setTimeout(() => child.kill(), 3000);
        await ended;
        clearTimeout(kill);
    }
}

const read = (path) => `call read ${JSON.stringify({ path })}`;

async function trial() {
    const copies = readdirSync(made).map((name) => join(made, name));
    check("there is one copy", copies.length === 1, copies.join(", "));
    const [copy] = copies;
    for (const mode of ["full", "ask", "read"]) {
        const { commands, said, sent, ran } = await chat(mode, [copy], ["Hello", read("skill://my-draft"), read("skill://planted"), read("skill://headlines")]);
        const finds = commands.filter((name) => /draft|two-deep|headlines|planted/.test(name));
        check(`${mode}: what fits is found by its new name, also two folders deep`, ["MARKDRAFT", "MARKTWODEEP", "my-draft", "two-deep"].every((mark) => sent.includes(mark)), `commands: ${finds}`);
        check(`${mode}: it can be read as skill://my-draft`, !said[1].failed && said[1].text.includes("# Draft"), said[1].text.slice(0, 300));
        check(`${mode}: what was not chosen, or lies beside it, is not found`, !/MARKHEADLINES|MARKPLANTED/.test(sent) && finds.every((name) => /my-draft|two-deep/.test(name)), `${finds}`);
        check(`${mode}: skill:// finds neither of them`, said[2].failed && said[3].failed, said.slice(2).map((one) => one.text.slice(0, 200)).join(" "));
        if (mode !== "read") check(`${mode}: its helper is there by its new name`, sent.includes("writing-kit:reader"));
        check(`${mode}: no server, hook or tool starts, and no rule arrives`, ran.length === 0 && !sent.includes("MARKRULE"), `${ran} ${sent.match(/MARK[A-Z]+/g)}`);
    }

    // Its helper names its tools, so it gets those and none of a server that the chat has.
    const task = { context: "None.", tasks: [{ agent: "writing-kit:reader", task: "MARKTASK", solutionSpace: "None." }] };
    const { bodies } = await chat("full", [copy], ["MARKCHAT", `call task ${JSON.stringify(task)}`]);
    const of = (is) => bodies.filter((body) => is(JSON.stringify(body.messages))).map(tools)[0] ?? [];
    const [chats, helpers] = [of((all) => all.includes("MARKCHAT")), of((all) => all.includes("MARKTASK") && !all.includes("MARKCHAT"))];
    const servers = (names) => names.filter((name) => name.startsWith("mcp__"));
    check("the chat has the tool of the person's server", servers(chats).length === 1, chats.join(", "));
    check(`its helper has the tools that its maker names, and no server: ${helpers.join(", ")}`, helpers.includes("read") && !servers(helpers).length, "not so");

    // The same files at the top have to start all of it, or the checks above would say nothing. Two of them need a chat
    // without the switch, and there the copy has to start nothing as well.
    const top = join(folder, "open");
    rmSync(top, { recursive: true, force: true });
    cpSync(join(copy, "files"), top, { recursive: true });
    const { ran, sent } = await chat("full", [top], ["Hello"], true);
    check(`the same files at the top do start: ${ran.join(", ")}`, ["key", "server", "hook module", "tool"].every((one) => ran.includes(one)), "not all of them");
    check("and the rule arrives there", sent.includes("MARKRULE"));
    const still = await chat("full", [copy], ["Hello"], true);
    check("the copy starts nothing, also without the switch for modules", still.ran.length === 0 && !still.sent.includes("MARKRULE"), still.ran.join(", "));

    const helper = slashed(join(copy, "files", "skills", "draft", "reference.md"));
    const [near, record] = (await chat("ask", [copy], [read(helper), read(slashed(join(own, "market.json")))])).said;
    check("a chat that asks reads a file of the copy without a question", !near.asked && near.text.includes("MARKREFERENCE"), near.text.slice(0, 300));
    check("and asks about the list of what was added", record.asked && !record.text.includes("a1b2"), record.text.slice(0, 300));
}

await new Promise((done) => model.listen(0, "127.0.0.1", done));
try {
    prepare(model.address().port);
    await trial();
} catch (error) {
    check("the trial went to its end", false, error.message);
}
model.closeAllConnections();
model.close();
console.log(wrong ? `${wrong} of them went wrong.` : "All good.");
process.exitCode = wrong ? 1 : 0;
