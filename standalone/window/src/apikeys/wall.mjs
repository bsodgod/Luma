// Which API keys OMP may use: only those that are on in Luma's settings, whatever a route, a project or OMP itself would
// take. A plan's sign-in goes on. With LUMA_KEYS=tell it only says which keys there are, by name, and ends.
import { existsSync, readFileSync, writeSync } from "node:fs";
import { join } from "node:path";
import { isMainThread } from "node:worker_threads";

const FILE = join(import.meta.dirname, "../../../apikeys.json"), DONE = Symbol.for("luma.apikeys");
const omp = (name) => import(`@oh-my-pi/pi-coding-agent/${name}`);
/** These run on this PC, unless models.yml or one of these variables sends them elsewhere. */
const HERE = { ollama: ["OLLAMA_BASE_URL", "OLLAMA_HOST"], "lm-studio": ["LM_STUDIO_BASE_URL"], "llama.cpp": ["LLAMA_CPP_BASE_URL"], vllm: [], local: [], apple: [] };
/** This PC, and others at home or in a network of the person's own. Nobody takes money there. */
const NEAR = /^([^.:]+|.+\.(local|lan|internal|home\.arpa|ts\.net)|(0|10|127)(\.\d+){3}|192\.168(\.\d+){2}|172\.(1[6-9]|2\d|3[01])(\.\d+){2}|100\.(6[4-9]|[7-9]\d|1[01]\d|12[0-7])(\.\d+){2}|\[(::1?|f[cde].*)\])$/i;
/** Variables that OMP reads for a provider without telling so. */
const MORE = {
    anthropic: ["ANTHROPIC_API_KEY", "ANTHROPIC_OAUTH_TOKEN", "ANTHROPIC_FOUNDRY_API_KEY", "ANTHROPIC_SEARCH_API_KEY"],
    perplexity: ["PERPLEXITY_COOKIES"],
    "kimi-code": ["KIMI_SEARCH_API_KEY", "MOONSHOT_SEARCH_API_KEY"],
    "google-vertex": ["GOOGLE_CLOUD_API_KEY"],
    "amazon-bedrock": ["AWS_BEARER_TOKEN_BEDROCK", "AWS_ACCESS_KEY_ID", "AWS_PROFILE"],
};
/** They hold the sign-in of a plan, not a key. */
const TOKEN = /_OAUTH_TOKEN$|^(COPILOT_GITHUB_TOKEN|CURSOR_ACCESS_TOKEN|GITLAB_TOKEN)$/;
/** Git, aws and others need these too, so they stay. OMP still gets nothing from them for a key that is off. */
const NEEDED = /^(AWS_|HF_TOKEN$|HUGGINGFACE_HUB_TOKEN$|CLOUDFLARE_|GOOGLE_APPLICATION_|WANDB_|SCW_|SNOWFLAKE_)/;
/** Whether a variable is left where it is, whatever the person chose. */
export const stays = (name) => TOKEN.test(name) || NEEDED.test(name);
/** Headers that hold a key, and those that only say what program asks and in which form. Any other may hold one. */
const SECRET = /auth|key|token|secret|cookie/i;
const TALK = /^(accept|content-|user-agent$|(http-)?referer$|origin$|x-(title|app|client))|(version|beta|region|organization|project)$/i;

let known = null, own = {}, when = -1e9, models = "", yaml = () => ({});
/** What Luma wrote down. If it cannot be read, what was known holds; if nothing was, every key is off. */
function list() {
    if (performance.now() - when > 200) {
        when = performance.now();
        try {
            const { keys } = JSON.parse(readFileSync(FILE, "utf8"));
            if (keys && typeof keys === "object") known = keys;
        } catch { /* As above. */ }
        own = entries();
    }
    return known ?? {};
}
/** Whether the key of a provider is on, but not for this chat, which only gets the plan beside it. */
const beside = (p) => (process.env.LUMA_NO_KEYS ?? "").split(" ").includes(p);
const open = (p) => (list()[p]?.may === true && !beside(p)) || here(p);

/** Whether the server at this address is the person's own. */
export function near(url) {
    // OMP takes ":11434" and "0.0.0.0" too, as the server itself does.
    const whole = String(url).trim().replace(/^(?!\w+:\/\/)/, "http://").replace("//:", "//localhost:");
    return URL.canParse(whole) && NEAR.test(new URL(whole).hostname);
}
const here = (p) => Object.hasOwn(HERE, p) && [...(own[p]?.at ?? []), ...HERE[p].map((name) => process.env[name])].filter(Boolean).every(near);

/** Every provider with the variables its key can be in. */
async function variables(ai) {
    const { providerEntries } = await import("@oh-my-pi/pi-catalog/compat/providers"), all = new Map();
    const add = (p, names) => all.set(p, new Set([...(all.get(p) ?? []), ...names.filter(Boolean)]));
    for (const p of ai.listProvidersWithEnvKey()) add(p, [ai.getEnvApiKeyName(p)]);
    for (const { id, envVars } of Object.values(providerEntries())) add(id, envVars ?? []);
    for (const [p, names] of Object.entries(MORE)) add(p, names);
    return all;
}

const kept = new Map();
/** Takes the variables of keys that are off out of OMP's reach, and puts back those that are on again. */
function sweep(names) {
    list();
    const stay = new Set(Object.entries(own).filter(([p]) => open(p)).flatMap(([, one]) => one.uses));
    for (const [p, all] of names) if (open(p)) all.forEach((n) => stay.add(n));
    for (const all of names.values()) for (const n of all) {
        if (stays(n)) continue;
        if (!stay.has(n) && process.env[n] !== undefined) {
            kept.set(n, process.env[n]);
            delete process.env[n];
        } else if (stay.has(n) && kept.has(n)) {
            process.env[n] ??= kept.get(n);
            kept.delete(n);
        }
    }
}

/** Without the wall OMP must not work at all. */
function stop() {
    writeSync(2, "Luma could not close off the API keys that are not allowed, so it stopped OMP.\n");
    process.exit(1);
}

export default async function (pi) {
    if (globalThis[DONE]) return;
    globalThis[DONE] = true;
    try {
        const ai = await import("@oh-my-pi/pi-ai"), { getAgentDir } = await import("@oh-my-pi/pi-utils");
        [models, yaml] = [join(getAgentDir(), "models"), Bun.YAML.parse];
        const names = await variables(ai);
        // Before the next line, so that Luma's look fails wherever the wall itself would.
        const { AgentStorage: { prototype: store } } = await omp("session/agent-storage"), rows = store.listAuthCredentials;
        if (process.env.LUMA_KEYS === "tell") return void pi.on("session_start", (_, ctx) => tell(ctx.modelRegistry, ai, names));
        sweep(names);
        pi.on("tool_call", ({ input }) => {
            // A search in a helper's thread reads variables by itself, and OMP may have set one meanwhile.
            sweep(names);
            // The window puts back what a command changes by another way.
            if (/\.luma[\\/]+apikeys\.json/i.test(JSON.stringify(input ?? ""))) return { block: true, reason: "Only the person decides which API keys may be used, in Luma's settings. Leave that list alone." };
        });
        store.listAuthCredentials = async function (...asked) {
            return (await rows.apply(this, asked)).filter((row) => row.credential.type !== "api_key" || open(row.provider));
        };
        // OMP gives helpers a thread of their own when there are many. Their accounts are the main thread's, behind the wall already.
        if (isMainThread) pi.on("session_start", (_, ctx) => close(pi, ctx, names).catch(stop));
    } catch {
        // While it loads a file, OMP lets nothing end it, and would go on without the wall.
        pi.on("session_start", stop);
    }
}

const CLASSES = (auth) => [
    [Object.getPrototypeOf(auth.sessions), ["isRestricted", "allows"]],
    [Object.getPrototypeOf(auth.keys), ["source", "peek", "get", "getWithCredential", "setConfig", "removeConfig"]],
];
/** Whether OMP still has all that the wall stands on. */
const holds = (auth) => CLASSES(auth).every(([from, all]) => all.every((name) => typeof from[name] === "function"));

async function close(pi, ctx, names) {
    const auth = ctx.modelRegistry.authStorage;
    if (!holds(auth)) {
        // Better no plan than a key: every provider whose key is off goes, by OMP's own switch.
        const off = (await omp("config/registry")).lookup("disabledProviders"), settings = pi.pi.settings;
        const shut = Object.keys({ ...list(), ...own }).filter((p) => !open(p) && (list()[p] || own[p].key));
        off.override(settings, [...(off.get(settings) ?? []), ...shut]);
        return ctx.ui.setStatus("luma-apikeys", "whole");
    }
    const [[pins], [keys]] = CLASSES(auth);
    if (!Object.hasOwn(pins, DONE)) {
        pins[DONE] = true;
        wall(auth, pins, keys, names);
    }
    ctx.ui.setStatus("luma-apikeys", "on");
}

function wall(auth, pins, keys, names) {
    const { isRestricted, allows } = pins, { source, peek, get, getWithCredential, setConfig, removeConfig } = keys;
    /** The keys of `models.yml` that are off, by provider. */
    const taken = new Map();
    const whole = (p) => (list(), own[p]?.whole === true);
    const shut = (p) => {
        sweep(names);
        const key = own[p]?.from;
        if (!open(p)) {
            // It would go before the plan. Together with an address of its own it stays, so that no plan's sign-in is sent there.
            if (key && !whole(p)) taken.set(p, key), removeConfig.call(auth.keys, p);
            return true;
        }
        if (taken.delete(p) && key) setConfig.call(auth.keys, p, key);
        return false;
    };
    const signIns = (p) => (whole(p) ? [] : auth.credentials.list(p).map((row) => row.credential).filter((one) => one.type === "oauth"));
    const tokens = (p) => [...(names.get(p) ?? [])].filter((n) => TOKEN.test(n)).map((n) => process.env[n]?.trim());
    const token = (p) => (whole(p) ? undefined : tokens(p).find(Boolean));
    // OMP's own idea of an account that may use nothing but its sign-in.
    pins.isRestricted = function (p, ...more) { return shut(p) || isRestricted.call(this, p, ...more); };
    pins.allows = function (p, s, credential) { return (credential.type === "oauth" || !shut(p)) && allows.call(this, p, s, credential); };
    keys.source = function (p, ...more) {
        if (!shut(p)) return source.call(this, p, ...more);
        if (signIns(p).length) return { kind: "oauth", concrete: true };
        if (token(p)) return { kind: "env", concrete: true };
        // Without an account OMP would send what stands in the headers of a provider that needs no key.
        return whole(p) ? { kind: "config", concrete: true } : undefined;
    };
    keys.peek = async function (p, ...more) {
        if (!shut(p) || signIns(p).some((c) => c.expires > Date.now() || more[0]?.includeExpired)) return peek.call(this, p, ...more);
        return token(p);
    };
    keys.get = async function (p, ...more) { return !shut(p) || signIns(p).length ? get.call(this, p, ...more) : token(p); };
    keys.getWithCredential = async function (p, ...more) {
        if (!shut(p) || signIns(p).length) return getWithCredential.call(this, p, ...more);
        return token(p) && { apiKey: token(p) };
    };
}

/** Says which providers have which kind of key. Never a key, not a part of one either. */
async function tell(registry, ai, names) {
    const auth = registry.authStorage, out = {};
    list();
    for (const p of new Set([...Object.keys(auth.credentials.all()), ...names.keys(), ...Object.keys(own)])) {
        if (here(p)) continue;
        const rows = auth.credentials.list(p).map((row) => row.credential);
        const set = [...(names.get(p) ?? [])].filter((n) => process.env[n]?.trim());
        const has = [], one = { has, plan: rows.some((c) => c.type === "oauth") || set.some((n) => TOKEN.test(n)) };
        if (rows.some((c) => c.type === "api_key" && c.source === "login")) has.push("typed");
        else if (rows.some((c) => c.type === "api_key")) has.push("stored");
        if (own[p]?.key) has.push("file");
        if (own[p]?.whole) one.whole = true;
        const name = set.find((n) => !TOKEN.test(n));
        if (name || (!one.plan && ai.getEnvApiKey(p))) has.push("env");
        if (name) one.name = name;
        const label = ai.getProviderDefinition(p)?.name;
        if (label) one.label = label;
        out[p] = one;
    }
    writeSync(1, `\n${JSON.stringify({ lumaKeys: out, holds: holds(auth) })}\n`);
    process.exit(0);
}

/** What each entry of models.yml brings along, or of models.yaml, which OMP takes if there is no other. */
function entries() {
    try {
        const file = [`${models}.yml`, `${models}.yaml`].find(existsSync);
        const all = (file && yaml(readFileSync(file, "utf8"))?.providers) ?? {};
        return Object.fromEntries(Object.entries(all).map(([p, entry]) => [p, inFile(entry ?? {})]));
    } catch { return own; }
}

/** `whole`: the key can only be left out together with the provider. `at`: the addresses it sends to. */
export function inFile(entry) {
    const parts = [entry, ...(entry.models ?? []), ...Object.values(entry.modelOverrides ?? {})];
    const headers = parts.flatMap((part) => Object.entries(part?.headers ?? {}));
    const secret = headers.filter(([name, value]) => SECRET.test(name) || !TALK.test(name) && !/^\w{0,5}$/.test(value)).map(([, value]) => String(value));
    const at = parts.map((part) => part?.baseUrl).filter(Boolean).map(String);
    // Some have it in the address: as a name, as a question, or as a long part of the path.
    const key = !!entry.apiKey || secret.length > 0 || at.some((url) => /[?@]|\/[^/.]{20,}(\/|$)/.test(url));
    // OMP takes a word for the name of a variable, if there is one.
    const uses = key ? [entry.apiKey, ...secret].filter((word) => /^\w+$/.test(word ?? "")) : [];
    const whole = key && (at.length > 0 || secret.length > 0 || !!entry.authHeader || entry.auth === "none");
    return { key, uses, from: entry.apiKey, whole, at };
}
