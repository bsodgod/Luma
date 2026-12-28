import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { createServer } from "node:net";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { start } from "./fake-mcp.mjs";
import { join, look, open } from "./server.mjs";

const TEST = { test: true, wait: 300 };

test("only an address on the open internet is asked", () => {
  for (const good of ["https://mcp.docs.example/mcp", "https://a-b.example/x?y=1", "https://x1.y2.example:443/"]) assert.ok(open(good), good);
  const bad = ["http://mcp.docs.example", "https://10.0.0.1/", "https://2130706433/", "https://0x7f.1/", "https://[::1]/", "https://localhost/", "https://a.localhost/", "https://nas.local/", "https://x.ts.net/", "https://router/",
    "https://me:pw@docs.example/", "https://docs.example:8443/", "file:///c:/x", "no", undefined, "http://127.0.0.1:1/"];
  for (const one of bad) assert.ok(!open(one), one);
  assert.ok(open("http://127.0.0.1:1/", true) && !open("http://127.0.0.2:1/", true));
});

test("an address gives one of four words", async t => {
  const maker = await start(); t.after(maker.close);
  const at = (name, more) => look({ url: `http://127.0.0.1:${maker.port}/mcp/${name}`, ...more }, TEST);
  assert.deepEqual(await Promise.all(["plain", "login", "key", "bearer", "away", "slow"].map(name => at(name).then(a => a.state))), ["on", "signin", "key", "key", "silent", "silent"]);
  assert.equal((await at("key", { headers: { "X-Key": "right" } })).state, "on");
  assert.equal((await at("key", { headers: { "X-Key": "wrong" } })).state, "key");
  assert.equal((await look({ url: "http://127.0.0.1:1/mcp" }, TEST)).state, "silent");
  // One that sends elsewhere is not followed there.
  assert.equal(maker.asked.filter(a => a.path === "/mcp/plain").length, 1);
  assert.deepEqual([(await at("plain", { sse: true })).state, maker.asked.at(-1).method], ["silent", "GET"]);
});

test("Luma signs up under its own name, or not at all", async t => {
  const maker = await start(); t.after(maker.close);
  const url = name => `http://127.0.0.1:${maker.port}/mcp/${name}`;
  const { port, ...joined } = await join({ url: url("login") }, TEST);
  assert.deepEqual(joined, { state: "joined", client: "client-Luma", host: "127.0.0.1" });
  const wish = JSON.parse(maker.asked.find(a => a.path === "/register").body);
  assert.deepEqual([wish.client_name, wish.redirect_uris], ["Luma", [`http://localhost:${port}/callback`]]);
  assert.equal((await join({ url: url("closed") }, TEST)).state, "closed");
  // It asked once, and no other name came after the no.
  assert.equal(maker.asked.filter(a => a.path === "/refuses").length, 1);
  assert.equal((await join({ url: url("plain") }, TEST)).state, "closed");
  const taken = createServer(); await new Promise(done => taken.listen(0, "127.0.0.1", done)); t.after(() => taken.close());
  assert.equal((await join({ url: url("login"), port: taken.address().port }, TEST)).state, "busy");
});

test("a key goes in by the input and into no log", async t => {
  const maker = await start(); t.after(maker.close);
  const run = spawn(process.execPath, [fileURLToPath(new URL("server.mjs", import.meta.url)), "test"]);
  let out = "", log = ""; run.stdout.on("data", d => { out += d; }); run.stderr.on("data", d => { log += d; });
  run.stdin.end(`${JSON.stringify({ id: "w1", op: "look", url: `http://127.0.0.1:${maker.port}/mcp/key`, headers: { "X-Key": "very-secret" } })}\nno\n`);
  await new Promise(done => run.on("close", done));
  assert.ok(out.includes('{"id":"w1","ok":true,"state":"key"}') && !(out + log).includes("very-secret"));
});
