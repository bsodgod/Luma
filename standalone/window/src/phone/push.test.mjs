// What the sender of notices says when the way to the service breaks: node --test src/phone/push.test.mjs
import assert from "node:assert/strict";
import { createECDH, generateKeyPairSync, randomBytes } from "node:crypto";
import { createServer } from "node:http";
import { test } from "node:test";
import { send } from "./push.mjs";

const phone = createECDH("prime256v1"); phone.generateKeys();
const mine = { secret: generateKeyPairSync("ec", { namedCurve: "P-256" }).privateKey, open: "x" };
/** A service on this PC that does this with a notice once all of it is there. Gives what came of the try. */
async function sent(does) {
  const server = createServer((asked, answer) => asked.resume().on("end", () => does(answer)));
  await new Promise(done => server.listen(0, "127.0.0.1", done));
  const at = `http://127.0.0.1:${server.address().port}/`, say = () => send(mine, { to: at + "a", p256dh: phone.getPublicKey("base64url"), auth: randomBytes(16).toString("base64url"), words: "{}" }, at);
  const first = await say().catch(error => error);
  await new Promise(done => { server.close(done); server.closeAllConnections(); });
  return [first, await say().catch(error => error)];
}

test("a fault says whether the service may have the notice", async () => {
  const [cut, away] = await sent(answer => answer.destroy());
  assert.deepEqual([cut.code, cut.given], ["ECONNRESET", true]);
  // Nobody listens there any more.
  assert.deepEqual([away.code, away.given], ["ECONNREFUSED", false]);
  const [half] = await sent(answer => { answer.writeHead(201, { "Content-Length": 9 }); answer.write("{"); setTimeout(() => answer.destroy(), 20); });
  assert.equal(half.given, true);
});

test("an answer comes as it is", async () => {
  const [good] = await sent(answer => answer.writeHead(429).end(`{"reason":"TooMany"}`));
  assert.deepEqual(good, { status: 429, why: "TooMany" });
});
