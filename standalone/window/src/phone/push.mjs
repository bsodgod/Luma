// Sends notices to phones by Web Push (RFC 8030, 8291, 8292), through the service of the maker of the phone's browser.
// Talks to the window in JSON lines, as history.mjs does: {"id","op",...} gives {"id","ok",...}. Uses no packages.
import { createCipheriv, createECDH, createPrivateKey, createPublicKey, generateKeyPairSync, hkdfSync, randomBytes, sign } from "node:crypto";
import { mkdirSync, readFileSync, realpathSync, renameSync, writeFileSync } from "node:fs";
import { request as plainly } from "node:http";
import { request } from "node:https";
import { dirname } from "node:path";
import { createInterface } from "node:readline";
import { pathToFileURL } from "node:url";

/** The push services want an address for complaints. Luma has none to give, and names nobody. */
const SUB = "mailto:nobody@example.com";
const HOSTS = /^(?:[a-z0-9-]+\.)+push\.apple\.com$|^fcm\.googleapis\.com$|^updates\.push\.services\.mozilla\.com$|^[a-z0-9-]+\.notify\.windows\.com$/;
/** A message is cut into blocks of this size, and the services take no more than one. */
const RECORD = 4096;
const HOURS = 3600;

const from = text => Buffer.from(text, "base64url");
const hkdf = (salt, key, info, size) => Buffer.from(hkdfSync("sha256", key, salt, info, size));

/** The key pair that says it is the same PC as before. Made once: every phone's permission holds for this one only. */
export function keys(file) {
  let jwk;
  try { jwk = JSON.parse(readFileSync(file, "utf8")).key; }
  // A file that is there but cannot be read is not replaced, or all phones would be lost for a moment's trouble.
  catch (error) { if (error.code !== "ENOENT") throw new Error(`${file} cannot be read: ${error.message}`); }
  if (!jwk) {
    jwk = generateKeyPairSync("ec", { namedCurve: "P-256" }).privateKey.export({ format: "jwk" });
    mkdirSync(dirname(file), { recursive: true });
    writeFileSync(`${file}.part`, JSON.stringify({ key: jwk }), { mode: 0o600 });
    renameSync(`${file}.part`, file);
  }
  const secret = createPrivateKey({ key: jwk, format: "jwk" });
  const { x, y } = createPublicKey(secret).export({ format: "jwk" });
  return { secret, open: Buffer.concat([Buffer.from([4]), from(x), from(y)]).toString("base64url") };
}

/** A pass for one push service, good for 12 hours and used for 11: Apple wants no new one within the hour. */
export function pass(mine, origin, now = Date.now(), passes = mine.passes ??= new Map()) {
  const at = Math.floor(now / 1000), old = passes.get(origin);
  if (old && at >= old.from && at < old.from + 11 * HOURS) return old.text;
  const part = value => Buffer.from(JSON.stringify(value)).toString("base64url");
  const head = `${part({ typ: "JWT", alg: "ES256" })}.${part({ aud: origin, exp: at + 12 * HOURS, sub: SUB })}`;
  const text = `vapid t=${head}.${sign("sha256", Buffer.from(head), { key: mine.secret, dsaEncoding: "ieee-p1363" }).toString("base64url")}, k=${mine.open}`;
  passes.set(origin, { text, from: at });
  return text;
}

/** Locks the words so that only this phone's browser can read them (RFC 8291). The last two are only given by a test. */
export function lock(words, p256dh, auth, salt = randomBytes(16), once = null) {
  const theirs = from(p256dh), ours = createECDH("prime256v1"), plain = Buffer.from(words);
  if (theirs.length !== 65 || theirs[0] !== 4 || from(auth).length !== 16) throw new Error("These are not the keys of a browser.");
  if (plain.length > RECORD - 86 - 17) throw new Error("This is too long for a notice.");
  if (once) ours.setPrivateKey(once); else ours.generateKeys();
  const mine = ours.getPublicKey();
  const key = hkdf(from(auth), ours.computeSecret(theirs), Buffer.concat([Buffer.from("WebPush: info\0"), theirs, mine]), 32);
  const cipher = createCipheriv("aes-128-gcm", hkdf(salt, key, "Content-Encoding: aes128gcm\0", 16), hkdf(salt, key, "Content-Encoding: nonce\0", 12));
  const size = Buffer.alloc(5);
  size.writeUInt32BE(RECORD); size[4] = mine.length;
  return Buffer.concat([salt, size, mine, cipher.update(Buffer.concat([plain, Buffer.from([2])])), cipher.final(), cipher.getAuthTag()]);
}

/** Whether a notice may go there at all: a phone could name any address of the person's own network. */
export function known(endpoint) {
  try {
    const url = new URL(endpoint);
    return url.protocol === "https:" && !url.port && !url.username && !url.password && HOSTS.test(url.hostname) && endpoint.length <= 1024;
  } catch { return false; }
}

/** One try. Says what the service said; the window decides whether to try again. A fault that comes once all of it had gone out has
 * `given`, for the service may have it. Only a build for tests names a `test`. */
export function send(mine, { to, p256dh, auth, words, topic, ttl = 86400, urgency = "high" }, test) {
  const own = !!test && to.startsWith(test);
  if (!own && !known(to)) throw new Error("This is not the address of a push service that Luma knows.");
  const url = new URL(to), body = lock(words, p256dh, auth);
  const headers = { TTL: String(ttl), Urgency: urgency, "Content-Encoding": "aes128gcm", "Content-Type": "application/octet-stream", "Content-Length": body.length, Authorization: pass(mine, url.origin) };
  if (topic) headers.Topic = topic;
  return new Promise((done, failed) => {
    let given = false;
    const fail = error => failed(Object.assign(error, { given }));
    // It follows no redirect by itself, and none is wanted.
    const going = (own ? plainly : request)(url, { method: "POST", headers, timeout: 15_000, rejectUnauthorized: true }, answer => {
      let said = "";
      answer.setEncoding("utf8").on("data", more => { if (said.length < 2000) said += more; }).on("error", fail).on("end", () => {
        const status = answer.statusCode;
        let why = "";
        try { why = JSON.parse(said).reason ?? ""; } catch {}
        done({ status, why: String(why).slice(0, 80) });
      });
    });
    going.on("timeout", () => going.destroy(Object.assign(new Error("The push service did not answer."), { code: "ETIMEDOUT" }))).on("finish", () => { given = true; }).on("error", fail).end(body);
  });
}

// The folder may be reached through a link, which Node follows for the one and not for the other.
if (process.argv[1] && import.meta.url === pathToFileURL(realpathSync(process.argv[1])).href) {
  let own;
  const mine = () => own ??= keys(process.argv[2]);
  const ops = { key: () => ({ key: mine().open }), send: args => send(mine(), args, process.argv[3]) };
  createInterface({ input: process.stdin }).on("line", async line => {
    let id;
    try {
      const { op, ...args } = JSON.parse(line);
      id = args.id;
      console.log(JSON.stringify({ id, ok: true, ...await ops[op](args) }));
    } catch (error) {
      // Neither the words nor the address belong in the log.
      console.error(error.code ?? "", error.message);
      console.log(JSON.stringify({ id, ok: false, error: error.message, code: error.code ?? "", given: error.given }));
    }
  });
}
