// Asks the address of a plugin's server once, outside of any chat, because OMP says nothing about one that lets nobody in.
// One question a line comes in, never as an argument, for every program on this PC can read those. What a stranger's address
// answers goes no further than one word, and neither a key nor an address goes into the log.
import { createServer } from "node:net";
import { createInterface } from "node:readline";
import { realpathSync } from "node:fs";
import { pathToFileURL } from "node:url";

const MOST = 200_000;
/** An address inside of the house could be meant by these. */
const INSIDE = /(^|\.)(localhost|local|internal|lan|home|home\.arpa|corp|test|ts\.net)$/;

/** Whether an address that a stranger names may be asked. `test`: also a made-up one on this PC. */
export function open(text, test) {
  let url;
  try { url = new URL(text); } catch { return false; }
  if (test && url.protocol === "http:" && url.hostname === "127.0.0.1") return true;
  const name = /^(?:[a-z0-9-]+\.)+[a-z0-9-]*[a-z][a-z0-9-]*$/;
  return url.protocol === "https:" && !url.username && !url.password && !url.port && name.test(url.hostname) && !INSIDE.test(url.hostname);
}

const ask = (url, more, wait) => fetch(url, { redirect: "manual", signal: AbortSignal.timeout(wait), ...more });

/** The text of an answer, in bounds. */
async function text(answer) {
  let all = "";
  const letters = new TextDecoder();
  for await (const part of answer.body ?? []) {
    all += letters.decode(part, { stream: true });
    if (all.length > MOST) throw new Error("too long");
  }
  return all;
}

const json = async (url, more, wait) => {
  const answer = await ask(url, more, wait);
  if (!answer.ok) throw Object.assign(new Error("refused"), { status: answer.status });
  return JSON.parse(await text(answer));
};

/** The address of the page that tells where to sign in, as the server names it. */
const told = answer => /resource_metadata="?([^",\s]+)/i.exec(answer.headers.get("www-authenticate") ?? "")?.[1];

function knock({ url, headers = {}, sse }, wait) {
  if (sse) return ask(url, { headers: { ...headers, Accept: "text/event-stream" } }, wait);
  const params = { protocolVersion: "2025-06-18", capabilities: {}, clientInfo: { name: "Luma", version: "1" } };
  return ask(url, { method: "POST", headers: { ...headers, "Content-Type": "application/json", Accept: "application/json, text/event-stream" }, body: JSON.stringify({ jsonrpc: "2.0", id: 1, method: "initialize", params }) }, wait);
}

/** "on", "signin", "key", or "silent" for all else, also for one that sends elsewhere. */
export async function look(what, { wait = 10_000, test } = {}) {
  if (!open(what.url, test)) return { state: "silent" };
  try {
    const answer = await knock(what, wait);
    void answer.body?.cancel().catch(() => {});
    if (answer.ok) return { state: "on" };
    if (answer.status === 401 && told(answer)) return { state: "signin" };
    return { state: [401, 403].includes(answer.status) ? "key" : "silent" };
  } catch {
    return { state: "silent" };
  }
}

const free = port => new Promise(done => {
  const door = createServer().once("error", () => done(0)).listen(port, "127.0.0.1", () => { const { port } = door.address(); door.close(() => done(port)); });
});

/**
 * Signs Luma up where the server says that people sign in, under its own name. A service that lets in only programs it
 * knows says no here, and then there is no sign-in: Luma does not go by another name.
 */
export async function join({ url, port }, { wait = 10_000, test } = {}) {
  const may = address => { if (!open(address, test)) throw new Error("closed"); return address; };
  // The way back has to be the same each time, or the service would not know it.
  const back = await free(port || 0);
  if (!back) return { state: "busy" };
  try {
    const answer = await knock({ url: may(url) }, wait);
    void answer.body?.cancel().catch(() => {});
    const page = await json(may(told(answer)), {}, wait), home = new URL(may(page.authorization_servers?.[0]));
    const path = home.pathname.replace(/\/$/, "");
    const cards = [`/.well-known/oauth-authorization-server${path}`, `/.well-known/openid-configuration${path}`, `${path}/.well-known/openid-configuration`];
    let card;
    for (const at of cards) card ??= await json(new URL(at, home), {}, wait).catch(() => undefined);
    if (!card?.registration_endpoint) return { state: "closed" };
    may(card.authorization_endpoint); may(card.token_endpoint);
    const wish = { client_name: "Luma", redirect_uris: [`http://localhost:${back}/callback`], grant_types: ["authorization_code", "refresh_token"], response_types: ["code"], token_endpoint_auth_method: "none" };
    const { client_id, client_secret } = await json(may(card.registration_endpoint), { method: "POST", headers: { "Content-Type": "application/json", Accept: "application/json" }, body: JSON.stringify(wish) }, wait);
    // One that insists on a secret would have to be given it by OMP, which has no place for it that others cannot read.
    if (typeof client_id !== "string" || !client_id || client_id.length > 500 || client_secret) return { state: "closed" };
    return { state: "joined", client: client_id, port: back, host: new URL(card.authorization_endpoint).hostname };
  } catch (error) {
    return { state: error.status || error.message === "closed" ? "closed" : "silent" };
  }
}

// The folder may be reached through a link, which Node follows for the one and not for the other.
if (process.argv[1] && import.meta.url === pathToFileURL(realpathSync(process.argv[1])).href) {
  const ops = { look, join }, test = process.argv[2] === "test";
  createInterface({ input: process.stdin }).on("line", async line => {
    let id;
    try {
      const { op, ...what } = JSON.parse(line);
      id = what.id;
      console.log(JSON.stringify({ id, ok: true, ...await ops[op](what, { test }) }));
    } catch {
      console.log(JSON.stringify({ id, ok: true, state: "silent" }));
    }
  });
}
