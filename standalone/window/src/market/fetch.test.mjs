import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { createServer } from "node:http";
import { after, before, beforeEach, test } from "node:test";
import { fileURLToPath } from "node:url";
import { commit, listed, start, sum } from "./fake-store.mjs";
import { loader } from "./fetch.mjs";

let store, here;
before(async () => { store = await start(); here = `http://127.0.0.1:${store.port}`; });
after(() => store.close());
// Each test has its own loader, so none sees the pause of another. Setting a state begins the count of the store anew.
beforeEach(() => store.set("ok"));

/** A loader with its answers by the id of the wish. */
function open(at = here) {
  const steps = [], waiting = new Map(), seen = new Map();
  const { take, get } = loader(line => {
    if (line.step) return steps.push([line.at, line.of]);
    seen.set(line.id, line);
    waiting.get(line.id)?.(line);
  }, at);
  let next = 0;
  const ask = (op, args, last) => {
    const id = `w${++next}`, answer = new Promise(done => waiting.set(id, done));
    take({ id, op, ...args, ...(last && { last }) });
    return Object.assign(answer, { id });
  };
  return { ask, take, get, steps, seen };
}
const ask = (op, args) => open().ask(op, args);
/** What the store was asked while this ran. */
const asked = async act => { const before = store.asked.length; await act(); return store.asked.slice(before); };
const files = (repo, folder, n = 1) => Object.entries(listed(repo, folder, n)).map(([path, [sha, size]]) => [`${folder}/${path}`, sha, size]);
const KNOWN = "sample-known/skills";

/** Another server than the store, for as long as this runs. */
async function serving(answer, act) {
  const server = createServer(answer);
  await new Promise(done => server.listen(0, "127.0.0.1", done));
  try { return await act(`http://127.0.0.1:${server.address().port}`); } finally { server.closeAllConnections(); server.close(); }
}

/** A server that answers each request after a moment, and says how many were there at once, by host. */
async function slowly(act) {
  const most = {}, now = {}, order = [];
  await serving((request, response) => {
    const host = request.url.split("/")[1];
    order.push(request.url);
    now[host] = (now[host] ?? 0) + 1;
    most[host] = Math.max(most[host] ?? 0, now[host]);
    setTimeout(() => { now[host]--; response.end(JSON.stringify({ sha: commit("a/b"), tree: [], truncated: false, skills: [] })); }, 40);
  }, at => act(open(at)));
  return { most, order };
}

test("a search gives the rows in the order of skills.sh", async () => {
  let found;
  const sent = await asked(async () => { found = await ask("search", { words: "minutes" }); });
  assert.deepEqual(sent, ["GET /skills.sh/api/search?q=minutes&limit=50"]);
  assert.equal(found.ok, true);
  assert.deepEqual(found.rows[0], { repo: KNOWN, skill: "minutes", name: "minutes", installs: 5120, twin: false });
  // One of nine has a source that is no repository. Copies are told, not left out.
  assert.deepEqual([found.rows.length, found.rows.filter(r => r.twin).length], [8, 1]);
  assert.deepEqual((await asked(() => ask("search", { words: "a&b=c #ü" }))), ["GET /skills.sh/api/search?q=a%26b%3Dc%20%23%C3%BC&limit=50"]);
});

test("a search takes no more rows than it asked for", async () => {
  const skills = Array.from({ length: 30_000 }, (_, i) => ({ source: "a/b", skillId: `s${i}`, name: `s${i}`, installs: 1 }));
  const { rows } = await serving((_, response) => response.end(JSON.stringify({ skills })), at => open(at).ask("search", { words: "ab" }));
  assert.deepEqual([rows.length, rows.at(-1).skill], [50, "s49"]);
});

test("a repository says its number, its name, its age and its license", async () => {
  assert.deepEqual(await ask("repo", { repo: "Sample-Known/Skills" }), { id: "w1", ok: true, number: 4711, full: KNOWN, born: 1756720800, license: "MIT" });
  assert.equal((await ask("repo", { repo: "sample-other/clips" })).license, "NOASSERTION");
  assert.equal((await ask("repo", { repo: "sample-new/letters" })).license, null);
});

test("a list of files has all but the folders", async () => {
  const { ok, commit: sha, cut, moved, entries } = await ask("tree", { repo: KNOWN, commit: "HEAD" });
  assert.deepEqual([ok, sha, cut, moved], [true, commit(KNOWN), false, false]);
  assert.deepEqual(entries.filter(e => e[0].startsWith("skills/minutes/")), files(KNOWN, "skills/minutes").map(([path, sha, size]) => [path, "100644", sha, size]));
  assert(!entries.some(([, mode]) => mode === "040000"));
  const names = (await ask("tree", { repo: "sample-bad/names", commit: commit("sample-bad/names") })).entries;
  assert.deepEqual(names.find(e => e[0] === "module/inside"), ["module/inside", "160000", commit("sample-other/notes"), 0]);
  assert.equal(names.find(e => e[0] === "link/here.md")[1], "120000");
  assert.equal((await ask("tree", { repo: "sample-big/cut", commit: "HEAD" })).cut, true);
  assert.equal((await ask("tree", { repo: "sample-big/huge", commit: "main" })).entries.length > 12_000, true);
});

test("only the version that is given out now is the maker's own", async () => {
  const own = async (repo, n) => (await ask("own", { repo, commit: commit(repo, n) })).own;
  assert.equal(await own(KNOWN, 1), true);
  // One from the history, one that never came into the main branch, and one of a copy.
  assert.deepEqual([await own("sample-fork/parent", 2), await own("sample-fork/parent", 1), await own("sample-fork/parent", "split"), await own("sample-fork/parent", "foreign")], [true, false, false, false]);
});

test("files come whole, in order and with their steps", async () => {
  const at = open(), want = files(KNOWN, "skills/table-page");
  const answer = await at.ask("files", { repo: KNOWN, commit: commit(KNOWN), files: want });
  assert.deepEqual(answer.files.map(f => f[0]), want.map(f => f[0]));
  for (const [i, [, text]] of answer.files.entries()) assert.equal(sum(Buffer.from(text, "base64")), want[i][1]);
  assert.deepEqual(at.steps, want.map((_, i) => [i + 1, want.length]));
  // Without a size, as for a list. Without a sum too, because the window checks that one itself.
  const list = await ask("files", { repo: KNOWN, commit: commit(KNOWN), files: [["README.md", "", null]] });
  assert.match(Buffer.from(list.files[0][1], "base64").toString(), /^# Skills/);
});

test("names keep their letters on the way", async () => {
  const paths = ["%41.md", "a b.md", "c#d?.md", "grün/ü.md", "e+f&g.md", "h;i=j@k.md"];
  const { order } = await slowly(async at => {
    const { files } = await at.ask("files", { repo: "a/b", commit: commit("a/b"), files: paths.map(path => [path, "", null]) });
    assert.equal(files.length, paths.length);
  });
  const base = `/raw.githubusercontent.com/a/b/${commit("a/b")}/`;
  assert.deepEqual(order.map(url => decodeURIComponent(url.slice(base.length))).sort(), [...paths].sort());
});

test("no path leads out of its place", async () => {
  const sent = await asked(async () => {
    for (const path of ["up/../x.md", "./x.md", "a//b.md", "..", ""]) {
      const answer = await ask("files", { repo: "sample-bad/names", commit: commit("sample-bad/names"), files: [[path, "", null]] });
      assert.deepEqual([answer.ok, answer.why, answer.file], [false, "gone", path]);
    }
    for (const repo of ["../x", "a/..", "a/.", "a/b/c", "a b/c", "", undefined, "a/b?x"]) assert.equal((await ask("repo", { repo })).why, "gone", repo);
    for (const version of ["a/b", "..", "", "x:y", "a?b", undefined]) assert.equal((await ask("tree", { repo: KNOWN, commit: version })).why, "gone", version);
    for (const version of ["HEAD", "main", "abc"]) assert.equal((await ask("files", { repo: KNOWN, commit: version, files: [["LICENSE", "", null]] })).why, "gone", version);
  });
  assert.deepEqual(sent, []);
});

test("what differs from its sum is not given out", async () => {
  const [[path, sha, size]] = files(KNOWN, "skills/minutes");
  const load = file => ask("files", { repo: KNOWN, commit: commit(KNOWN), files: [file] });
  assert.equal((await load([path, sha, size])).ok, true);
  // Longer than said, shorter than said, and another sum.
  for (const file of [[path, sha, size - 1], [path, sha, size + 1], [path, commit("x"), size], [path, commit("x"), null]]) {
    assert.deepEqual(await load(file), { id: "w1", ok: false, why: "differs", site: "github", file: path });
  }
  store.set("wrong");
  assert.equal((await load([path, sha, size])).why, "differs");
  // A file that the others are good without is only missing.
  assert.deepEqual((await load([path, sha, size, true])).files, [[path, null]]);
  store.set("strange");
  assert.equal((await load([path, sha, size])).why, "differs");
});

test("an empty file is a file", async () => {
  const { files } = await serving((_, response) => response.end(), at => open(at).ask("files", { repo: "a/b", commit: commit("a/b"), files: [["empty.md", "e69de29bb2d1d6434b8b29ae775ad8c2e48c5391", 0]] }));
  assert.deepEqual(files, [["empty.md", ""]]);
});

test("what is too long is cut off", async () => {
  const at = open(), get = most => at.get("raw.githubusercontent.com", `/sample-big/huge/${commit("sample-big/huge")}/heavy/book.txt`, { signal: new AbortController().signal }, most, "large");
  await assert.rejects(get(1000), { why: "large" });
  assert.equal((await get(2_000_000)).body.length, listed("sample-big/huge", "heavy")["book.txt"][1]);
});

test("a renamed repository is followed, and nothing else is", async () => {
  let list;
  const sent = await asked(async () => { list = await ask("tree", { repo: "sample-moved/old", commit: "HEAD" }); });
  assert.deepEqual([list.moved, list.commit], [true, commit("sample-moved/new")]);
  assert.deepEqual(sent, ["GET /api.github.com/repos/sample-moved/old/git/trees/HEAD?recursive=1", "GET /api.github.com/repositories/8501/git/trees/HEAD?recursive=1"]);
  assert.deepEqual((({ full, number }) => [full, number])(await ask("repo", { repo: "sample-moved/old" })), ["sample-moved/new", 8501]);
  assert.deepEqual((({ why, site }) => [why, site])(await ask("tree", { repo: "sample-moved/away", commit: "HEAD" })), ["elsewhere", "github"]);
  // Not twice, not to another place of the same server, and not from the other two.
  const led = async (host, op, args, to) => {
    let n = 0;
    const { why } = await serving((request, response) => { n++; response.writeHead(302, { location: to(request.headers.host) }).end(); }, at => open(at).ask(op, args));
    return [why, n];
  };
  const inside = here => `http://${here}/api.github.com/repositories/1`;
  assert.deepEqual(await led("api", "repo", { repo: "a/b" }, inside), ["elsewhere", 2]);
  assert.deepEqual(await led("api", "repo", { repo: "a/b" }, here => `http://${here}/api.github.com/user/keys`), ["elsewhere", 1]);
  assert.deepEqual(await led("api", "repo", { repo: "a/b" }, () => "https://api.github.com/repositories/1"), ["elsewhere", 1]);
  assert.deepEqual(await led("skills", "search", { words: "ab" }, inside), ["elsewhere", 1]);
  assert.deepEqual(await led("raw", "files", { repo: "a/b", commit: commit("a/b"), files: [["a.md", "", null]] }, inside), ["elsewhere", 1]);
});

test("no other server can be asked", async () => {
  const { get } = open(), wish = { signal: new AbortController().signal };
  for (const host of ["elsewhere.example", "skills.sh.elsewhere.example", "127.0.0.1", ""]) await assert.rejects(async () => get(host, "/", wish, 10), TypeError);
});

test("what is gone, strange or offline is told apart", async () => {
  const [file] = files(KNOWN, "skills/minutes"), of = async (op, args) => { const { ok, why, site } = await ask(op, args); return ok ? "ok" : `${why} ${site}`; };
  const all = async () => [await of("search", { words: "minutes" }), await of("tree", { repo: KNOWN, commit: "HEAD" }), await of("repo", { repo: KNOWN }), await of("files", { repo: KNOWN, commit: commit(KNOWN), files: [file] })];
  assert.deepEqual([await of("tree", { repo: "sample-gone/x", commit: "HEAD" }), await of("tree", { repo: "sample-gone/empty", commit: "HEAD" })], ["gone github", "gone github"]);
  assert.equal(await of("tree", { repo: KNOWN, commit: "no-such-branch" }), "gone github");
  store.set("gone");
  assert.deepEqual(await all(), ["strange skills", "gone github", "gone github", "gone github"]);
  assert.equal((await ask("own", { repo: KNOWN, commit: commit(KNOWN) })).own, false);
  store.set("strange");
  assert.deepEqual(await all(), ["strange skills", "strange github", "strange github", "differs github"]);
  assert.equal(await of("own", { repo: KNOWN, commit: commit(KNOWN) }), "strange github");
  store.set("offline");
  assert.deepEqual(await all(), ["offline skills", "offline github", "offline github", "offline github"]);
  assert.equal(await of("own", { repo: KNOWN, commit: commit(KNOWN) }), "offline github");
  // Nothing was tried twice.
  assert.equal((await asked(() => ask("repo", { repo: KNOWN }))).length, 1);
});

test("nothing is sent while a server wants a pause", async () => {
  const at = open(), now = Math.floor(Date.now() / 1000);
  store.set("limit");
  const first = await at.ask("tree", { repo: KNOWN, commit: "HEAD" });
  assert.deepEqual([first.ok, first.why, first.site], [false, "busy", "github"]);
  assert(Math.abs(first.pause.github - now - 1200) < 4, JSON.stringify(first.pause));
  const search = await at.ask("search", { words: "minutes" });
  assert.deepEqual([search.why, search.site], ["busy", "skills"]);
  assert(Math.abs(search.pause.skills - now - 60) < 4 && search.pause.github === first.pause.github);
  store.set("ok");
  const sent = await asked(async () => {
    for (const [op, args] of [["repo", { repo: KNOWN }], ["own", { repo: KNOWN, commit: commit(KNOWN) }], ["search", { words: "minutes" }]]) assert.equal((await at.ask(op, args)).why, "busy");
  });
  assert.deepEqual(sent, []);
  // The files have no part in it.
  assert.equal((await at.ask("files", { repo: KNOWN, commit: commit(KNOWN), files: files(KNOWN, "skills/minutes") })).ok, true);
});

test("the last request that is free is told too", async () => {
  const at = open();
  for (let i = 0; i < 59; i++) assert.equal((await at.ask("repo", { repo: KNOWN })).pause, undefined);
  const last = await at.ask("repo", { repo: KNOWN });
  assert.deepEqual([last.ok, last.number, last.pause.github > Date.now() / 1000 + 3000], [true, 4711, true]);
  assert.deepEqual(await asked(async () => assert.equal((await at.ask("repo", { repo: KNOWN })).why, "busy")), []);
});

/** Why there is no answer from a server that says this, and for how many seconds it wants quiet. */
async function refused(status, headers = {}, body = "{}", op = "repo", args = { repo: "a/b" }) {
  const answer = await serving((_, response) => response.writeHead(status, headers).end(body), at => open(at).ask(op, args));
  return [answer.why ?? answer.own, answer.pause && Math.round((answer.pause.github - Date.now() / 1000) / 10) * 10];
}

test("a pause goes by the clock of the server", async () => {
  const pause = refused;
  const date = "Thu, 01 Jan 2032 10:00:00 GMT", there = Date.parse(date) / 1000;
  assert.deepEqual(await pause(403, { date, "x-ratelimit-remaining": "0", "x-ratelimit-reset": String(there + 600) }), ["busy", 600]);
  assert.deepEqual(await pause(403, { date, "retry-after": "120", "x-ratelimit-remaining": "31", "x-ratelimit-reset": String(there + 600) }), ["busy", 120]);
  assert.deepEqual(await pause(429, {}), ["busy", 60]);
  // Nobody has to wait for a year.
  assert.deepEqual(await pause(429, { "retry-after": "31536000" }), ["busy", 4200]);
  assert.deepEqual(await pause(403, { "x-ratelimit-remaining": "31" }), ["strange", undefined]);
  // Its second limit, which may stand only in the words.
  const second = JSON.stringify({ message: "You have exceeded a secondary rate limit. Please wait a few minutes before you try again." });
  assert.deepEqual(await pause(403, { "x-ratelimit-remaining": "57" }, second), ["busy", 60]);
  assert.deepEqual(await pause(403, {}, second, "own", { repo: "a/b", commit: commit("a/b") }), ["busy", 60]);
});

test("a pause ends in time, also after the clock of the PC was put right", async t => {
  const real = Date.now;
  let n = 0;
  t.after(() => { Date.now = real; });
  await serving((_, response) => { n++; response.writeHead(429, { "retry-after": "600" }).end(); }, async there => {
    const at = open(there), left = async () => { const { why, pause } = await at.ask("repo", { repo: "a/b" }); return [why, Math.round((pause.github - Date.now() / 1000) / 10)]; };
    Date.now = () => real() + 3 * 86_400_000;
    assert.deepEqual(await left(), ["busy", 60]);
    Date.now = real;
    assert.deepEqual([await left(), n], [["busy", 60], 1]);
  });
});

test("only GitHub's own words mean that something is gone", async () => {
  for (const status of [404, 409, 410, 422, 451]) assert.deepEqual(await refused(status), ["gone", undefined], String(status));
  assert.deepEqual(await refused(403, {}, JSON.stringify({ message: "Repository access blocked", block: { reason: "tos" } })), ["gone", undefined]);
  // A filter on the way, or a day on which GitHub is not well.
  for (const [status, body] of [[403, "<html>Blocked by your company</html>"], [403, "{\"message\": \"No\"}"], [400], [401], [408], [418], [500], [503]]) {
    assert.deepEqual(await refused(status, {}, body), ["strange", undefined], `${status} ${body}`);
    assert.deepEqual(await refused(status, {}, body, "own", { repo: "a/b", commit: commit("a/b") }), ["strange", undefined], `${status} ${body}`);
  }
});

test("a Node that is too old, and a mistake of its own, are not called a lost connection", async t => {
  const any = AbortSignal.any;
  t.after(() => { AbortSignal.any = any; });
  AbortSignal.any = undefined;
  assert.deepEqual((({ ok, why }) => [ok, why])(await ask("search", { words: "minutes" })), [false, "old"]);
  AbortSignal.any = () => { throw new TypeError("a mistake"); };
  t.mock.method(console, "error", () => {});
  assert.deepEqual((({ why, site }) => [why, site])(await ask("search", { words: "minutes" })), ["strange", "skills"]);
  assert.deepEqual(console.error.mock.calls.map(call => call.arguments), [["search", "a mistake"]]);
});

test("one at a time to GitHub's lists and to skills.sh, and eight files", async () => {
  const { most, order } = await slowly(async at => {
    const all = [1, 2, 3].map(n => at.ask("tree", { repo: `a/last${n}`, commit: "HEAD" }, true));
    all.push(...[1, 2].map(n => at.ask("tree", { repo: `a/first${n}`, commit: "HEAD" })), ...["ab", "cd"].map(words => at.ask("search", { words })));
    all.push(at.ask("files", { repo: "a/b", commit: commit("a/b"), files: Array.from({ length: 30 }, (_, i) => [`${i}.md`, "", null]) }));
    assert((await Promise.all(all)).every(answer => answer.ok));
  });
  assert.deepEqual(most, { "api.github.com": 1, "skills.sh": 1, "raw.githubusercontent.com": 8 });
  // The first was on its way already. The others that can wait let both pass that came later.
  assert.deepEqual(order.map(url => url.match(/a\/(last\d|first\d)/)?.[1]).filter(Boolean), ["last1", "first1", "first2", "last2", "last3"]);
});

test("a wish that is stopped gets no answer, and the next goes on", async () => {
  const at = open();
  store.set("slow");
  const slow = at.ask("repo", { repo: KNOWN }), behind = at.ask("repo", { repo: "sample-other/notes" }), third = at.ask("search", { words: "minutes" });
  await new Promise(done => setTimeout(done, 200));
  at.take({ op: "stop", what: slow.id });
  at.take({ op: "stop", what: third.id });
  at.take({ op: "stop", what: "w99" });
  store.set("ok");
  assert.equal((await behind).number, 5201);
  await new Promise(done => setTimeout(done, 100));
  assert.deepEqual([...at.seen.keys()], [behind.id]);
});

test("a hundred files can be stopped, and one that is wrong ends the others", async () => {
  const many = files("sample-big/huge", "many"), base = { repo: "sample-big/huge", commit: commit("sample-big/huge") };
  store.set("slow");
  const at = open();
  const sent = await asked(async () => {
    const wish = at.ask("files", { ...base, files: many });
    await new Promise(done => setTimeout(done, 200));
    at.take({ op: "stop", what: wish.id });
    await new Promise(done => setTimeout(done, 200));
  });
  assert.deepEqual([sent.length, at.seen.size, at.steps.length], [8, 0, 0]);
  store.set("ok");
  const wrong = await asked(async () => {
    const answer = await at.ask("files", { ...base, files: many.map(([path, sha, size], i) => [path, i ? sha : commit("x"), size]) });
    assert.deepEqual([answer.why, answer.file], ["differs", many[0][0]]);
  });
  assert(wrong.length < 60, String(wrong.length));
});

/** The program itself, with these lines as all that it gets. */
const run = (args, input) => new Promise(done => {
  const node = spawn(process.execPath, [fileURLToPath(new URL("fetch.mjs", import.meta.url)), ...args]);
  let out = "", log = "";
  node.stdout.on("data", more => out += more);
  node.stderr.on("data", more => log += more);
  node.on("close", code => done({ code, log, out, lines: out.split("\n").filter(Boolean).map(line => JSON.parse(line)) }));
  node.stdin.on("error", () => {}).end(input);
});

test("half an emoji in a name spoils no line", async () => {
  const body = '{"skills":[{"source":"a/b","skillId":"minutes","name":"minutes \\ud83d","installs":1}]}';
  const { out, lines } = await serving((_, response) => response.end(body), at => run([at], '{"id":"a","op":"search","words":"minutes"}\n'));
  assert.deepEqual([lines[0].rows[0].name, out.includes("\\ud83d")], ["minutes \ufffd", false]);
});

test("the program answers line by line, finishes, and only knows a store on this PC", async () => {
  const all = files("sample-big/huge", "huge").slice(0, 900);
  const wishes = [{ id: "a", op: "search", words: "minutes" }, { id: "b", op: "files", repo: "sample-big/huge", commit: commit("sample-big/huge"), files: all }];
  const { code, log, lines } = await run([here], wishes.map(wish => JSON.stringify(wish) + "\n").join(""));
  assert.deepEqual([code, log, lines.filter(l => l.id).map(l => [l.id, l.ok]).sort(), lines.filter(l => l.step === "b").length], [0, "", [["a", true], ["b", true]], 900]);
  assert.equal(lines.some(l => l.step && ("ok" in l || "id" in l)), false);
  for (const wrong of ["https://elsewhere.example", "http://127.0.0.1.elsewhere.example", "http://127.0.0.1:80@elsewhere.example"]) assert.equal((await run([wrong], "")).code, 1);
});
