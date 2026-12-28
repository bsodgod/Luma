// Holds the wall against the real OMP, before each release and for each new OMP. Nothing leaves this computer and no key
// is real: the makers are a small server in here, and every other address leads to it too.
//
//     node src/apikeys/trial.mjs <omp.exe> <empty folder>
//
// Each check is a line, and one that fails ends it with 1.
import { spawn } from "node:child_process";
import { cpSync, existsSync, mkdirSync, readFileSync, renameSync, rmSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import { createServer as listener } from "node:net";
import { join, resolve } from "node:path";

const [omp, home] = process.argv.slice(2).map((path) => resolve(path));
const own = join(home, ".luma"), agent = join(home, ".omp", "agent"), wall = join(own, "omp", ".omp", "agent"), work = join(home, "work");
const GROQ = "groq/llama-3.3-70b-versatile", CLAUDE = "anthropic/claude-haiku-4-5";
const wait = (ms) => new Promise((done) => setTimeout(done, ms));
let wrong = 0;

function check(what, good, more = "") {
    console.log(`${good ? "good " : "WRONG"} ${what}${good ? "" : `: ${typeof more === "string" ? more : JSON.stringify(more)}`}`);
    wrong += !good;
}

/** All that arrived: where it was meant to go, and with which key. */
const sent = [];
/** What is turned away with 401. */
let gone = "none";

const maker = createServer(async (request, reply) => {
    const { host, pathname } = new URL(request.url, `http://${request.headers.host}`), keys = JSON.stringify(Object.entries(request.headers).filter(([name]) => /auth|key|gate/i.test(name)).map(([, value]) => value));
    let text = "";
    for await (const part of request) text += part;
    sent.push({ method: request.method, host, path: pathname, keys });
    if (keys.includes(gone)) return reply.writeHead(401).end(JSON.stringify({ type: "error", error: { type: "authentication_error", message: "Invalid authentication credentials" } }));
    if (request.method !== "POST") return reply.end(JSON.stringify({ object: "list", data: [] }));
    const body = JSON.parse(text), last = body.messages.at(-1), words = typeof last.content === "string" ? last.content : last.content.map((part) => part.text ?? "").join("\n");
    const call = last.role === "user" && /call (\w+) (\{.*\})/.exec(words);
    reply.writeHead(200, { "content-type": "text/event-stream" });
    if (pathname.endsWith("/messages")) {
        const event = (type, more) => `event: ${type}\ndata: ${JSON.stringify({ type, ...more })}\n\n`;
        const start = event("message_start", { message: { id: "m", type: "message", role: "assistant", model: body.model, content: [], stop_reason: null, usage: { input_tokens: 1, output_tokens: 1 } } });
        const said = event("content_block_start", { index: 0, content_block: { type: "text", text: "" } }) + event("content_block_delta", { index: 0, delta: { type: "text_delta", text: "Done." } }) + event("content_block_stop", { index: 0 });
        return reply.end(start + said + event("message_delta", { delta: { stop_reason: "end_turn", stop_sequence: null }, usage: { output_tokens: 1 } }) + event("message_stop", {}));
    }
    const delta = call ? { tool_calls: [{ index: 0, id: `call_${sent.length}`, type: "function", function: { name: call[1], arguments: call[2] } }] } : { content: "Done." };
    const one = (choice) => `data: ${JSON.stringify({ id: "x", object: "chat.completion.chunk", created: 1, model: body.model, choices: [{ index: 0, finish_reason: null, ...choice }] })}\n\n`;
    reply.end(`${one({ delta: { role: "assistant", ...delta } })}${one({ delta: {}, finish_reason: call ? "tool_calls" : "stop" })}data: [DONE]\n\n`);
});

/** Nothing of whoever runs this goes along, above all no key. */
const env = (more) => ({ ...Object.fromEntries(["SystemRoot", "windir", "ComSpec", "PATH"].map((name) => [name, process.env[name]])), USERPROFILE: home, HOME: home, LOCALAPPDATA: join(home, "local"), APPDATA: join(home, "roaming"), TEMP: join(home, "tmp"), TMP: join(home, "tmp"), PI_AUTO_QA: "0", ...more });
const start = (args, more) => spawn(omp, args, { cwd: work, env: env(more), stdio: ["pipe", "pipe", "pipe"], windowsHide: true });
/** Runs OMP to its end. */
const run = (args, more) => new Promise((done) => {
    const child = start(args, more), late = setTimeout(() => child.kill(), 40_000);
    let out = "";
    for (const from of [child.stdout, child.stderr]) from.on("data", (part) => (out += part));
    child.stdin.end();
    child.once("exit", () => { clearTimeout(late); done(out); });
});

const allow = async (...ids) => { writeFileSync(join(own, "apikeys.json"), JSON.stringify({ keys: Object.fromEntries(ids.map((id) => [id, { may: true }])) })); await wait(300); };

/** A chat as Luma starts one, and how to say something in it: what went out for that, and how it ended. */
function chat(model) {
    const port = maker.address().port, events = [];
    const child = start(["--mode", "rpc-ui", "--approval-mode", "yolo", "--model", model, "--no-lsp", "--no-skills", "--no-rules", "--no-extensions", "--extension", wall], { GROQ_API_KEY: "test-not-a-key-variable", HTTP_PROXY: `http://127.0.0.1:${port}`, HTTPS_PROXY: "http://127.0.0.1:9", NO_PROXY: "127.0.0.1,localhost" });
    let rest = "", errors = "";
    child.stderr.on("data", (part) => (errors += part));
    child.stdout.on("data", (part) => {
        const lines = (rest + part).split("\n");
        rest = lines.pop();
        for (const line of lines) try { events.push(JSON.parse(line)); } catch { /* Not for a program. */ }
    });
    const until = async (is, from = 0) => {
        for (const end = Date.now() + 60_000; Date.now() < end && child.exitCode === null; await wait(25)) {
            const found = events.slice(from).find(is);
            if (found) return found;
        }
        throw new Error(`OMP did not answer with ${model}. ${errors.slice(-400)}`);
    };
    return {
        async say(message) {
            await until((event) => event.type === "ready");
            const [at, before, id] = [events.length, sent.length, `p${events.length}`];
            child.stdin.write(`${JSON.stringify({ id, type: "prompt", message })}\n`);
            const end = await until((event) => event.type === "agent_end" || (event.id === id && event.success === false), at);
            const tool = events.slice(at).find((event) => event.type === "tool_execution_end");
            return { out: sent.slice(before).filter((one) => one.method === "POST").map((one) => `${one.path} ${one.keys}`), error: end.messages?.at(-1).errorMessage ?? end.error ?? "", tool: JSON.stringify(tool?.result ?? "") };
        },
        async close() {
            const ended = new Promise((done) => child.once("exit", done)), kill = setTimeout(() => child.kill(), 5000);
            child.stdin.end();
            if (child.exitCode === null) await ended;
            clearTimeout(kill);
        },
    };
}

/** What Luma's own look says, with the arguments of `ask` in mod.rs. */
async function look() {
    const nobody = listener((socket) => socket.on("error", () => {})).listen(0, "127.0.0.1");
    await wait(50);
    const at = `http://127.0.0.1:${nobody.address().port}`, before = sent.length, began = Date.now();
    const out = await run(["--mode", "rpc", "--no-session", "--tools", "", "--only-mcp", "none", "--no-skills", "--no-rules", "--no-context-files", "--no-lsp", "--model", "haiku", "--api-key", "none", "--no-extensions", "--extension", wall, "--config", join(own, "look.yml")], { LUMA_KEYS: "tell", GROQ_API_KEY: "test-not-a-key-variable", HTTP_PROXY: at, HTTPS_PROXY: at, NO_PROXY: "" });
    nobody.close();
    const line = out.split("\n").find((one) => one.startsWith('{"lumaKeys"'));
    return { said: line && JSON.parse(line), out: out.slice(-400), sent: sent.slice(before), took: Date.now() - began };
}

async function trial() {
    const url = `http://127.0.0.1:${maker.address().port}`, server = (more) => ({ api: "openai-completions", models: [{ id: "m", name: "M", contextWindow: 128000, maxTokens: 8192 }], ...more });
    for (const place of [agent, wall, work, join(home, "tmp")]) mkdirSync(place, { recursive: true });
    const providers = {
        anthropic: { baseUrl: url }, groq: { baseUrl: `${url}/v1` }, mock: server({ baseUrl: `${url}/v1`, apiKey: "dummy" }),
        gate: server({ baseUrl: `${url}/v1`, auth: "none", headers: { "X-Gate": "test-not-a-key-in-a-header" } }),
        vllm: server({ baseUrl: "http://rented.example.invalid/v1", apiKey: "test-not-a-key-rented" }), ollama: server({ baseUrl: `${url}/v1`, auth: "none" }),
    };
    writeFileSync(join(agent, "models.yml"), JSON.stringify({ providers }));
    cpSync(join(import.meta.dirname, "wall.mjs"), join(wall, "wall.mjs"));
    writeFileSync(join(wall, "package.json"), JSON.stringify({ name: "luma-window", private: true, omp: { extensions: ["./wall.mjs"] } }));
    cpSync(join(import.meta.dirname, "look.yml"), join(own, "look.yml"));
    // OMP itself saves the accounts, all made up.
    const saved = { groq: [{ type: "api_key", key: "test-not-a-key-typed", source: "login" }], anthropic: [{ type: "oauth", access: "test-not-a-sign-in", refresh: "none", expires: Date.now() + 864e6, accountId: "a", email: "one@example.invalid" }, { type: "api_key", key: "test-not-a-key-beside", source: "login" }] };
    writeFileSync(join(home, "seed.mjs"), `export default (pi) => pi.on("session_start", async (_, { modelRegistry: { authStorage } }) => { for (const [id, all] of Object.entries(${JSON.stringify(saved)})) await authStorage.credentials.set(id, all); process.exit(0); });`);
    await run(["-p", "--no-session", "--no-extensions", "--extension", join(home, "seed.mjs"), "--model", "mock/m", "hi"]);

    // The person switched one off in OMP too. What OMP remembers of the makers' models would hide that it asks them.
    for (const name of ["models.db", "models.db-wal", "models.db-shm"]) rmSync(join(agent, name), { force: true });
    writeFileSync(join(agent, "config.yml"), "disabledProviders: [groq]\n");
    const { said, out, sent: asked, took } = await look(), found = said?.lumaKeys ?? {};
    rmSync(join(agent, "config.yml"));
    check("the wall fits this OMP", said?.holds === true, out);
    check("the look names every key by its place", JSON.stringify([found.groq?.has, found.anthropic?.has, found.anthropic?.plan, found.gate?.has, found.vllm?.has, found.ollama]) === JSON.stringify([["typed", "env"], ["typed"], true, ["file"], ["file"], undefined]), found);
    check(`it asks no maker anything, and is quick: ${took} ms`, asked.length === 0 && took < 10_000, asked);
    check("it says no key", !/test-not-a-key/.test(out), out);

    await allow();
    const groq = chat(GROQ);
    let one = await groq.say("Hello");
    check("a key that is off is not used", !one.out.length && /No API key/.test(one.error), one);
    await allow("groq");
    one = await groq.say("Hello");
    check("turned on, the same chat goes on with it", one.out.length === 1 && one.out[0].includes("test-not-a-key"), one);
    one = await groq.say('call bash {"command":"echo \\"[$GROQ_API_KEY]\\""}');
    check("a command does not get it from Windows", one.tool.includes("[]"), one.tool);
    one = await groq.say(`call bash ${JSON.stringify({ command: `echo '{}' > "${join(own, "apikeys.json").replaceAll("\\", "/")}"` })}`);
    check("a command that names the list is turned down", one.tool.includes("Only the person decides") && readFileSync(join(own, "apikeys.json"), "utf8").includes("groq"), one.tool);
    await allow();
    one = await groq.say("Hello");
    check("and off again", !one.out.length && /No API key/.test(one.error), one);
    await groq.close();

    const claude = chat(CLAUDE);
    one = await claude.say("Hello");
    check("a plan goes on without its key", one.out.length > 0 && one.out.every((to) => to.includes("test-not-a-sign-in")), one);
    gone = "test-not-a-sign-in";
    one = await claude.say("Hello");
    check("its key does not step in when the sign-in fails", one.error && !one.out.some((to) => to.includes("test-not-a-key")), one);
    gone = "none";
    await claude.close();

    for (const file of ["models.yml", "models.yaml"]) {
        if (!existsSync(join(agent, file))) renameSync(join(agent, "models.yml"), join(agent, file));
        for (const [id, what, key] of [["gate", "a key in a header", "test-not-a-key-in-a-header"], ["vllm", "a server that is rented", "test-not-a-key-rented"]]) {
            await allow();
            const its = chat(`${id}/m`);
            const [off, on] = [await its.say("Hello"), await allow(id).then(() => its.say("Hello"))];
            check(`${file}: ${what} is off and on`, !off.out.length && off.error && on.out.length > 0 && on.out.every((to) => to.includes(key)), { off, on });
            await its.close();
        }
        await allow();
        const here = chat("ollama/m");
        one = await here.say("Hello");
        check(`${file}: a server on this PC just answers`, one.out.length > 0 && !one.error, one);
        await here.close();
    }
}

maker.listen(0, "127.0.0.1", async () => {
    try {
        await trial();
    } catch (error) {
        check("the trial ran to its end", false, error.message);
    }
    maker.closeAllConnections();
    maker.close();
    process.exitCode = wrong ? 1 : 0;
});
