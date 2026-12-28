// Loads lists and files from skills.sh and GitHub. Talks to the window in JSON lines, as history.mjs does: {"id","op",...}
// gives {"id","ok",...}, and a line {"step","at","of"} says how far it is. Uses no packages, writes nothing down, signs in
// nowhere, and tries nothing again by itself.
import { realpathSync } from "node:fs";
import { createHash } from "node:crypto";
import { createInterface } from "node:readline";
import { pathToFileURL } from "node:url";

const SKILLS = "skills.sh", API = "api.github.com", RAW = "raw.githubusercontent.com";
const REPO = /^[A-Za-z0-9-]{1,39}\/(?!\.{1,2}$)[A-Za-z0-9._-]{1,100}$/;
const COMMIT = /^[0-9a-f]{40}$/;
/** A version by its number, HEAD, or a branch or tag without a slash. */
const VERSION = /^(?!\.{1,2}$)[^\s/\\:?#]{1,200}$/;
const MB = 1 << 20;
/** In seconds: how long a body may take, and the longest pause that is believed. GitHub counts by the hour. */
const BODY = 60, LONGEST = 70 * 60;
/** So many rows of a search are asked for, and no more are taken. */
const ROWS = 50;
/** What GitHub answers for: not there or private, empty, no such version, taken down. */
const GONE = [404, 409, 410, 422, 451];

/** In seconds. The first can be set by anybody while this runs; the second only goes on, so pauses are counted by it. */
const now = () => Math.floor(Date.now() / 1000), runs = () => performance.now() / 1000;
/** What GitHub says along with a no. The page of a filter on the way says nothing here. */
const told = body => { try { return Object(JSON.parse(body)); } catch { return {}; } };
/** The sum that Git gives a file. */
const sum = bytes => createHash("sha1").update(`blob ${bytes.length}\0`).update(bytes).digest("hex");

/** Why there is no answer, in the words that the window knows. */
class Trouble extends Error {
  constructor(why, more) {
    super(why);
    Object.assign(this, { why, more });
  }
}

/** Lets so many requests out at a time. One that can wait stands behind all others. */
class Door {
  #free;
  #line = [];
  constructor(places) { this.#free = places; }
  async enter(last) {
    if (this.#free > 0) return void this.#free--;
    const behind = last ? -1 : this.#line.findIndex(other => other.last);
    await new Promise(go => this.#line.splice(behind < 0 ? this.#line.length : behind, 0, { go, last }));
  }
  leave() {
    const next = this.#line.shift();
    if (next) next.go(); else this.#free++;
  }
}

/** Takes wishes and says the answers. Only a build for tests names a `store`, the address of a made-up skills.sh and GitHub. */
export function loader(say, store) {
  // No other server can be asked. `begin` is how many seconds an answer may take to begin: a search takes up to eight.
  const hosts = {
    [SKILLS]: { name: "skills", begin: 20, door: new Door(1), until: 0 },
    [API]: { name: "github", begin: 15, door: new Door(1), until: 0 },
    [RAW]: { name: "files", begin: 15, door: new Door(8), until: 0 },
  };
  const root = host => store ? `${store}/${host}` : `https://${host}`;

  /** Remembers a pause that the server wants. The times come from its own clock, because that of the PC may be wrong. GitHub
   *  has a second limit, for too much at once, and it may name that only in its `words`. */
  function heed(host, { status, headers }, words = "") {
    const left = headers.get("x-ratelimit-remaining"), wait = Number(headers.get("retry-after")) || 0;
    const refused = status === 429 || (status === 403 && (left === "0" || headers.has("retry-after") || /rate limit|abuse/i.test(words)));
    if (!refused && left !== "0") return false;
    const reset = Number(headers.get("x-ratelimit-reset")) - (Date.parse(headers.get("date")) / 1000 || now());
    const seconds = left === "0" && reset > 0 ? Math.max(reset, wait) : wait || 60;
    hosts[host].until = runs() + Math.min(seconds, LONGEST);
    return refused;
  }

  /** The path that a renamed repository has now. No other redirect is followed. */
  function renamed(host, to) {
    const path = host === API && to?.startsWith(root(API)) ? to.slice(root(API).length) : "";
    return /^\/repositories\/\d+(?:[/?]|$)/.test(path) ? path : undefined;
  }

  /** The body of an answer, of at most so many bytes. `large` says what it means if there are more. */
  async function get(host, path, wish, most, large = "strange") {
    const { begin, door } = hosts[host], trouble = why => new Trouble(why, { site: site(host) });
    const read = async ({ body }, most, large) => {
      const parts = [];
      let size = 0;
      for await (const part of body ?? []) {
        if ((size += part.length) > most) throw trouble(large);
        parts.push(part);
      }
      return Buffer.concat(parts);
    };
    await door.enter(wish.last);
    let timer;
    try {
      for (let moved = false; ;) {
        wish.signal.throwIfAborted();
        if (hosts[host].until > runs()) throw trouble("busy");
        const clock = new AbortController(), late = seconds => { clearTimeout(timer); timer = setTimeout(() => clock.abort(), seconds * 1000); };
        late(begin);
        const answer = await fetch(root(host) + path, { redirect: "manual", headers: { "User-Agent": "Luma" }, signal: AbortSignal.any([wish.signal, clock.signal]) });
        late(BODY);
        const { status } = answer, said = status === 403 ? told(await read(answer, MB, "strange")) : {};
        if (heed(host, answer, said.message)) throw trouble("busy");
        if (status === 200) return { body: await read(answer, most, large), moved };
        if (status !== 403) await answer.body?.cancel();
        if (status >= 300 && status < 400) {
          const to = renamed(host, answer.headers.get("location"));
          if (!to || moved) throw trouble("elsewhere");
          [path, moved] = [to, true];
          continue;
        }
        // Any other number may come from a filter on the way, and then the thing is still there.
        throw trouble(host !== SKILLS && (GONE.includes(status) || said.block) ? "gone" : "strange");
      }
    } catch (error) {
      // What the network does wrong has a cause. A mistake in here has none, and must not pass for it.
      throw error instanceof Trouble || !(error.cause || error.name === "AbortError") ? error : trouble("offline");
    } finally {
      clearTimeout(timer);
      door.leave();
    }
  }

  async function json(host, path, wish, most, large) {
    const { body, moved } = await get(host, path, wish, most, large);
    try { return { ...JSON.parse(body), moved }; } catch { throw strange(host); }
  }
  const site = host => host === SKILLS ? "skills" : "github";
  const strange = host => new Trouble("strange", { site: site(host) });
  const fits = (rule, text) => {
    if (typeof text !== "string" || !rule.test(text)) throw new Trouble("gone", { site: "github" });
    return text;
  };
  /** A path as a part of an address. An address folds dots away and would ask for another file, so none leaves with them. */
  const written = path => path.split("/").map(part => encodeURIComponent(fits(/^(?!\.{0,2}$)/, part))).join("/");

  const ops = {
    async search({ words }, wish) {
      const { skills } = await json(SKILLS, `/api/search?q=${encodeURIComponent(words)}&limit=${ROWS}`, wish, 2 * MB);
      if (!Array.isArray(skills)) throw strange(SKILLS);
      const good = skills.slice(0, ROWS).filter(s => REPO.test(s?.source) && s.skillId && typeof s.skillId === "string");
      return { rows: good.map(s => ({ repo: s.source, skill: s.skillId, name: typeof s.name === "string" ? s.name : s.skillId, installs: Number(s.installs) || 0, twin: s.isDuplicate === true })) };
    },

    async repo({ repo }, wish) {
      const { id, full_name: full, created_at: made, license } = await json(API, `/repos/${fits(REPO, repo)}`, wish, MB), born = Date.parse(made) / 1000;
      if (!Number.isSafeInteger(id) || !REPO.test(full) || !(born > 0)) throw strange(API);
      return { number: id, full, born: Math.floor(born), license: typeof license?.spdx_id === "string" ? license.spdx_id : null };
    },

    async tree({ repo, commit }, wish) {
      const { sha, tree, truncated, moved } = await json(API, `/repos/${fits(REPO, repo)}/git/trees/${encodeURIComponent(fits(VERSION, commit))}?recursive=1`, wish, 12 * MB, "large");
      const good = e => typeof e?.path === "string" && typeof e.mode === "string" && COMMIT.test(e.sha);
      if (!COMMIT.test(sha) || !Array.isArray(tree) || !tree.every(good)) throw strange(API);
      return { commit: sha, cut: truncated === true, moved, entries: tree.filter(e => e.type !== "tree").map(e => [e.path, e.mode, e.sha, Number(e.size) || 0]) };
    },

    /** Whether it is the version that the maker gives out now. One that only lies in the history may be from inside an accepted
     *  pull request, also with a text that was put right before it was accepted. Asked this way round, the answer is short. */
    async own({ repo, commit }, wish) {
      try {
        const { status } = await json(API, `/repos/${fits(REPO, repo)}/compare/HEAD...${fits(COMMIT, commit)}`, wish, 2 * MB, "large");
        if (typeof status !== "string") throw strange(API);
        return { own: status === "identical" };
      } catch (error) {
        if (error.why === "gone" || error.why === "large") return { own: false };
        throw error;
      }
    },

    /** Each file with its sum, its size if that is known, and whether the others are good without it. */
    async files({ repo, commit, files }, wish) {
      const base = `/${fits(REPO, repo)}/${fits(COMMIT, commit)}/`;
      let at = 0;
      const load = async ([path, sha, size, spare]) => {
        try {
          const known = size !== null, { body } = await get(RAW, base + written(path), wish, known ? size : 2 * MB, known ? "differs" : "large");
          if ((known && body.length !== size) || (sha && sum(body) !== sha)) throw new Trouble("differs");
          return [path, body.toString("base64")];
        } catch (error) {
          if (spare && !wish.signal.aborted) return [path, null];
          throw new Trouble(error.why, { ...error.more, file: path });
        } finally {
          if (!wish.signal.aborted) say({ step: wish.id, at: ++at, of: files.length });
        }
      };
      return { files: await Promise.all(files.map(load)) };
    },
  };

  const going = new Map();
  /** One wish. One that is stopped gets no answer. */
  async function take({ id, op, last = false, ...args }) {
    if (op === "stop") return going.get(args.what)?.();
    const ends = new AbortController();
    let stopped = false, answer;
    going.set(id, () => { stopped = true; ends.abort(); });
    try {
      // These came with Node 20.
      if (!AbortSignal.any || !"".toWellFormed) throw new Trouble("old");
      answer = { ok: true, ...await ops[op](args, { id, last, signal: ends.signal }) };
    } catch (error) {
      // Neither the words nor the address belong in the log.
      if (!(error instanceof Trouble)) console.error(op, error.message);
      answer = { ok: false, why: error.why ?? "strange", site: site(op === "search" ? SKILLS : API), ...error.more };
    }
    // The first file that is wrong ends the others.
    ends.abort();
    going.delete(id);
    if (stopped) return;
    const pause = Object.values(hosts).filter(host => host.until > runs()).map(host => [host.name, now() + Math.ceil(host.until - runs())]);
    say({ id, ...answer, ...(pause.length && { pause: Object.fromEntries(pause) }) });
  }
  return { take, get };
}

if (process.argv[1] && import.meta.url === pathToFileURL(realpathSync(process.argv[1])).href) {
  const store = process.argv[2];
  if (store && !/^http:\/\/127\.0\.0\.1:\d+$/.test(store)) throw new Error("The made-up store has to be on this PC.");
  // Half an emoji in a name would make the whole line one that the window cannot read.
  const { take } = loader(line => console.log(JSON.stringify(line, (_, value) => typeof value === "string" ? value.toWellFormed() : value)), store);
  createInterface({ input: process.stdin }).on("line", line => take(JSON.parse(line)));
}
