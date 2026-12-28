// node --test src/apikeys/wall.test.mjs
import assert from "node:assert/strict";
import { cpSync, mkdirSync, mkdtempSync, renameSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { after, before, test } from "node:test";
import { pathToFileURL } from "node:url";
import { inFile, near, stays } from "./wall.mjs";

const AT = "http://127.0.0.1:1/v1", KEY = "test-not-a-key";
const kind = (entry) => { const { key, whole, uses } = inFile(entry); return [key, whole, uses]; };

test("an entry of models.yml is known by what it sends", () => {
    // A server without a key, and an address or a limit that is only changed, are nobody's key.
    assert.deepEqual(kind({}), [false, false, []]);
    assert.deepEqual(kind({ baseUrl: AT, auth: "none" }), [false, false, []]);
    assert.deepEqual(kind({ baseUrl: AT, headers: { "X-Title": "Luma", "anthropic-version": "2023-06-01", "X-Fast": "true" } }), [false, false, []]);
    // A plain key can be left out alone, so that the plan goes on.
    assert.deepEqual(kind({ apiKey: KEY }), [true, false, []]);
    // With an address of its own it cannot, or the plan's sign-in would be sent there.
    assert.deepEqual(kind({ apiKey: KEY, baseUrl: AT }), [true, true, []]);
    assert.deepEqual(kind({ apiKey: KEY, authHeader: true }), [true, true, []]);
    assert.deepEqual(kind({ apiKey: KEY, models: [{ id: "a", baseUrl: AT }] }), [true, true, []]);
});

test("a key in a header or in an address counts too", () => {
    const secret = { Authorization: `Bearer ${KEY}` };
    assert.deepEqual(kind({ auth: "none", headers: secret }), [true, true, []]);
    assert.deepEqual(kind({ models: [{ id: "a" }, { id: "b", headers: { "x-api-key": KEY } }] }), [true, true, []]);
    assert.deepEqual(kind({ modelOverrides: { a: { headers: { Cookie: KEY } } } }), [true, true, []]);
    // Nobody has to call it a key.
    for (const name of ["X-Access", "x-app-key", "My-Pass"]) assert.deepEqual(kind({ headers: { [name]: KEY } }), [true, true, []], name);
    for (const url of [`https://user:${KEY}@example.invalid/v1`, `https://example.invalid/v1?key=${KEY}`, `https://example.invalid/${KEY}-in-the-path/v1`]) assert.deepEqual(kind({ baseUrl: url }), [true, true, []], url);
    assert.deepEqual(kind({ baseUrl: "https://a-long-name-of-a-server.example.invalid/openai/v1" }), [false, false, []]);
});

test("a word can be the name of a variable, which then stays for that server", () => {
    assert.deepEqual(kind({ apiKey: "OPENAI_API_KEY", baseUrl: AT }), [true, true, ["OPENAI_API_KEY"]]);
    assert.deepEqual(kind({ baseUrl: AT, headers: { "api-key": "MY_KEY" } }), [true, true, ["MY_KEY"]]);
});

test("sign-ins and what other programs need are left where they are", () => {
    for (const name of ["ANTHROPIC_OAUTH_TOKEN", "COPILOT_GITHUB_TOKEN", "CURSOR_ACCESS_TOKEN", "GITLAB_TOKEN", "AWS_ACCESS_KEY_ID", "HF_TOKEN", "CLOUDFLARE_API_TOKEN", "GOOGLE_APPLICATION_CREDENTIALS", "WANDB_API_KEY"]) assert.ok(stays(name), name);
    for (const name of ["ANTHROPIC_API_KEY", "OPENAI_API_KEY", "GROQ_API_KEY", "GEMINI_API_KEY", "BRAVE_API_KEY", "XAI_API_KEY", "OPENCODE_API_KEY", "PERPLEXITY_COOKIES"]) assert.ok(!stays(name), name);
});

test("a server of the person's own is told from a rented one by its address", () => {
    for (const url of ["http://localhost:8000/v1", "http://127.0.0.1:1234", "0.0.0.0:11434", ":11434", "http://[::1]:1", "other-pc:8000", "http://models.local/v1", "http://10.1.2.3:8000", "http://other-pc.example-net.ts.net"]) assert.ok(near(url), url);
    for (const url of ["https://paid.example.invalid/v1", "http://10.example.invalid", "http://127.0.0.1.example.invalid", "http://203.0.113.7:8000", "http://[2001:db8::1]/v1", "http://"]) assert.ok(!near(url), url);
});

/** An OMP that is made up: it takes the key of a file, then a sign-in, a variable and a saved key, as the real one does. */
const OMP = {
    "pi-ai": `export const listProvidersWithEnvKey = () => ["groq", "anthropic"], getEnvApiKeyName = (p) => ({ groq: "GROQ_API_KEY" })[p], getEnvApiKey = (p) => process.env[getEnvApiKeyName(p)], getProviderDefinition = () => undefined;`,
    "pi-utils": `export const getAgentDir = () => "AGENT";`,
    "pi-catalog": `export const providerEntries = () => [{ id: "huggingface", envVars: ["HF_TOKEN"] }];`,
    "pi-coding-agent": `export class AgentStorage { async listAuthCredentials() { return globalThis.trialRows; } }`,
};
const home = mkdtempSync(join(tmpdir(), "luma-wall-")), agent = join(home, "agent"), luma = join(home, ".luma"), place = join(luma, "omp", ".omp", "agent");
const rows = (p) => globalThis.trialRows.filter((row) => row.provider === p);
const row = (provider, type, more = {}) => ({ provider, credential: { type, ...more } });
const wait = () => new Promise((done) => setTimeout(done, 220));
/** What Luma writes down: only these may be used. */
const allow = async (...ids) => { writeFileSync(join(luma, "apikeys.json"), JSON.stringify({ keys: Object.fromEntries(ids.map((id) => [id, { may: true }])) })); await wait(); };
const hooks = {}, config = new Map();
let auth, AgentStorage;

class Sessions { isRestricted() { return false; } allows() { return true; } }
class Keys {
    setConfig(p, key) { config.set(p, key); }
    removeConfig(p) { config.delete(p); }
    source(p) { return config.has(p) ? { kind: "config" } : rows(p).length ? { kind: "stored" } : process.env[NAMES[p]] ? { kind: "env" } : undefined; }
    async get(p) {
        const signIn = rows(p).find((one) => one.credential.type === "oauth" && !one.credential.over && auth.sessions.allows(p, "", one.credential));
        const only = auth.sessions.isRestricted(p), saved = rows(p).find((one) => one.credential.type === "api_key" && auth.sessions.allows(p, "", one.credential));
        return (!only && config.get(p)) || signIn?.credential.access || (!only && (process.env[NAMES[p]] || saved?.credential.key)) || undefined;
    }
    async peek(p) { return this.get(p); }
    async getWithCredential(p) { const apiKey = await this.get(p); return apiKey && { apiKey }; }
}
const NAMES = { groq: "GROQ_API_KEY", huggingface: "HF_TOKEN", anthropic: "ANTHROPIC_API_KEY" };

before(async () => {
    for (const folder of [agent, place]) mkdirSync(folder, { recursive: true });
    const paths = { "pi-catalog": "./compat/providers", "pi-coding-agent": "./session/agent-storage" };
    for (const [name, text] of Object.entries(OMP)) {
        const at = join(home, "node_modules", "@oh-my-pi", name);
        mkdirSync(at, { recursive: true });
        writeFileSync(join(at, "package.json"), JSON.stringify({ name: `@oh-my-pi/${name}`, type: "module", exports: { [paths[name] ?? "."]: "./it.js" } }));
        writeFileSync(join(at, "it.js"), text.replace('"AGENT"', () => JSON.stringify(agent)));
    }
    cpSync(new URL("wall.mjs", import.meta.url), join(place, "wall.mjs"));
    globalThis.Bun = { YAML: { parse: JSON.parse } };
    globalThis.trialRows = [row("groq", "api_key", { key: `${KEY}-saved` }), row("anthropic", "oauth", { access: "sign-in" }), row("anthropic", "api_key", { key: `${KEY}-beside` })];
    process.env.GROQ_API_KEY = `${KEY}-variable`;
    process.env.HF_TOKEN = `${KEY}-shared`;
    auth = { sessions: new Sessions(), keys: new Keys(), credentials: { list: rows } };
    // OMP has read this file before it loads the wall.
    writeFileSync(join(agent, "models.yaml"), JSON.stringify({ providers: { gate: { baseUrl: AT, auth: "none", headers: { Authorization: KEY } }, bare: { baseUrl: AT, auth: "none" }, vllm: { baseUrl: "https://paid.example.invalid/v1", apiKey: KEY }, ollama: { baseUrl: AT, apiKey: KEY } } }));
    config.set("vllm", KEY).set("ollama", KEY);
    await allow();
    ({ AgentStorage } = await import(pathToFileURL(join(home, "node_modules", "@oh-my-pi", "pi-coding-agent", "it.js"))));
    await (await import(pathToFileURL(join(place, "wall.mjs")))).default({ on: (when, act) => (hooks[when] = act) });
    await hooks.session_start({}, { modelRegistry: { authStorage: auth }, ui: { setStatus: (_, how) => (hooks.how = how) } });
});
after(() => {
    for (const name of ["GROQ_API_KEY", "HF_TOKEN"]) delete process.env[name];
    rmSync(home, { recursive: true, force: true });
});

test("a key goes out only while it is on, also in an OMP that runs", async () => {
    assert.equal(hooks.how, "on");
    assert.deepEqual([await auth.keys.get("groq"), await auth.keys.peek("groq"), await auth.keys.getWithCredential("groq"), auth.keys.source("groq")], [undefined, undefined, undefined, undefined]);
    // A command does not get it from there either. What others need stays, and OMP gets nothing of it.
    assert.deepEqual([process.env.GROQ_API_KEY, process.env.HF_TOKEN, await auth.keys.get("huggingface")], [undefined, `${KEY}-shared`, undefined]);
    assert.deepEqual((await new AgentStorage().listAuthCredentials()).map((one) => one.credential.type), ["oauth"]);
    await allow("groq");
    assert.equal(await auth.keys.get("groq"), `${KEY}-variable`);
    assert.equal((await new AgentStorage().listAuthCredentials()).length, 2);
    await allow();
    assert.equal(await auth.keys.get("groq"), undefined);
});

test("a plan goes on, and its key does not step in for it", async () => {
    await allow();
    assert.equal(await auth.keys.get("anthropic"), "sign-in");
    globalThis.trialRows[1].credential.over = true;
    assert.equal(await auth.keys.get("anthropic"), undefined);
    await allow("anthropic");
    assert.equal(await auth.keys.get("anthropic"), `${KEY}-beside`);
    // Nor for a chat that nobody gave it to.
    process.env.LUMA_NO_KEYS = "openai anthropic";
    assert.equal(await auth.keys.get("anthropic"), undefined);
    delete process.env.LUMA_NO_KEYS;
    delete globalThis.trialRows[1].credential.over;
});

test("models.yaml counts as models.yml does, and a rented server is nobody's own", async () => {
    await allow();
    // Said to have a key of its own, or OMP would ask without one and send the header.
    assert.deepEqual([auth.keys.source("gate"), await auth.keys.get("gate"), auth.keys.source("bare")], [{ kind: "config", concrete: true }, undefined, undefined]);
    assert.deepEqual([await auth.keys.get("vllm"), await auth.keys.get("ollama")], [undefined, KEY]);
    await allow("vllm");
    assert.equal(await auth.keys.get("vllm"), KEY);
    // OMP takes the other one if both are there.
    writeFileSync(join(agent, "models.yml"), "{}");
    await allow();
    assert.equal(auth.keys.source("gate"), undefined);
    rmSync(join(agent, "models.yml"));
});

test("a list that cannot be read changes nothing, and no tool may name it", async () => {
    await allow("groq");
    assert.equal(await auth.keys.get("groq"), `${KEY}-variable`);
    writeFileSync(join(luma, "apikeys.json"), "{");
    await wait();
    assert.equal(await auth.keys.get("groq"), `${KEY}-variable`);
    renameSync(join(luma, "apikeys.json"), join(luma, "gone.json"));
    await wait();
    assert.equal(await auth.keys.get("groq"), `${KEY}-variable`);
    const says = (command) => hooks.tool_call({ toolName: "bash", input: { command } })?.block;
    assert.deepEqual([says(`sed -i s/false/true/ "C:/x/.luma/apikeys.json"`), says("type C:\\x\\.luma\\apikeys.json"), says("cat src/apikeys.json")], [true, true, undefined]);
});
