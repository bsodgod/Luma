import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { after, before, test } from "node:test";
import { STATES, commit, listed, start, sum } from "./fake-store.mjs";

const API = "/api.github.com/repos", RAW = "/raw.githubusercontent.com";
let store, here;
before(async () => { store = await start(); here = `http://127.0.0.1:${store.port}`; });
after(() => store.close());

/** Asks as a program without a name of its own does, and follows nothing. */
const ask = (path, more = {}) => fetch(here + path, { redirect: "manual", headers: { "user-agent": "Test" }, ...more });
const json = async path => (await ask(path)).json();
const tree = (repo, ref = "HEAD") => json(`${API}/${repo}/git/trees/${ref}?recursive=1`);
const bytes = async path => Buffer.from(await (await ask(path)).arrayBuffer());
/** A state for one test. The counter begins anew. */
const as = async (state, act) => { store.set(state); try { await act(); } finally { store.set("ok"); } };

test("a search answers as skills.sh does", async () => {
  const answer = await ask("/skills.sh/api/search?q=minutes&limit=20"), found = await answer.json();
  assert.match(answer.headers.get("content-type"), /^application\/json/);
  assert.deepEqual(Object.keys(found), ["query", "searchType", "searchVersion", "skills", "count", "duration_ms", "timings_ms"]);
  assert.deepEqual([found.query, found.searchType, found.searchVersion, found.count, found.skills.length], ["minutes", "fuzzy", "algolia", 9, 9]);
  assert.deepEqual(found.skills[0], { id: "sample-known/skills/minutes", source: "sample-known/skills", skillId: "minutes", name: "minutes", installs: 5120 });
  const of = source => found.skills.filter(s => s.source === source);
  assert.equal(of("sample-copy/skills")[0].isDuplicate, true);
  assert.equal(found.skills.filter(s => s.isDuplicate).length, 1);
  // The copy that nobody marked has the name and the number of the first one.
  assert.deepEqual([of("sample-twin/skills")[0].name, of("sample-twin/skills")[0].installs], ["minutes", 5120]);
  assert.equal(found.skills.filter(s => !s.source.includes("/")).length, 1);
  assert.equal(of("sample-blocked/kit").length, 1);
  assert.equal(found.skills.filter(s => /^sample-(one|two|three|four)\//.test(s.source)).length, 4);
});

test("a search has limits, an owner and two ways", async () => {
  const short = await ask("/skills.sh/api/search?q=m");
  assert.deepEqual([short.status, await short.json()], [400, { error: "Query must be at least 2 characters" }]);
  assert.equal((await json("/skills.sh/api/search?q=minutes&limit=3")).skills.length, 3);
  assert.deepEqual((await json("/skills.sh/api/search?q=minutes&owner=sample-one")).skills.map(s => s.name), ["minutes-maker"]);
  const several = await json("/skills.sh/api/search?q=notes%20of%20a%20meeting");
  assert.equal(several.searchType, "semantic");
  assert(several.skills.some(s => s.name === "minutes"));
  assert.deepEqual((await json("/skills.sh/api/search?q=nothinglikeit")).skills, []);
});

test("a list of files has Git's own sums", async () => {
  const list = await tree("sample-known/skills");
  assert.deepEqual(Object.keys(list), ["sha", "url", "tree", "truncated"]);
  assert.deepEqual([list.sha, list.truncated], [commit("sample-known/skills"), false]);
  const at = path => list.tree.find(e => e.path === path);
  assert.deepEqual(Object.keys(at("skills/minutes/SKILL.md")), ["path", "mode", "type", "sha", "size", "url"]);
  assert.deepEqual(Object.keys(at("skills")), ["path", "mode", "type", "sha", "url"]);
  assert.equal(at("skills").mode, "040000");
  for (const file of list.tree.filter(e => e.type === "blob")) {
    const body = await bytes(`${RAW}/sample-known/skills/${list.sha}/${file.path}`);
    assert.deepEqual([body.length, sum(body)], [file.size, file.sha], file.path);
  }
  // The sum of a folder is made of what lies in it, as Git makes it.
  const hash = createHash("sha1"), body = Buffer.concat([Buffer.from("100644 SKILL.md\0"), Buffer.from(at("skills/minutes/SKILL.md").sha, "hex")]);
  assert.equal(at("skills/minutes").sha, hash.update(`tree ${body.length}\0`).update(body).digest("hex"));
  assert.deepEqual(list.tree.filter(e => e.path.startsWith("skills/flow-chart")).map(e => e.path), ["skills/flow-chart", "skills/flow-chart/SKILL.md", "skills/flow-chart/more", "skills/flow-chart/more/skill.md", "skills/flow-chart/scripts", "skills/flow-chart/scripts/add.py"]);
});

test("a folder can be asked for by its sum and by its place", async () => {
  const root = await tree("sample-big/cut");
  assert.equal(root.truncated, true);
  const wanted = root.tree.find(e => e.path === "skills/wanted");
  assert(!root.tree.some(e => e.path.startsWith("skills/wanted/") || e.path.startsWith("skills/yonder")));
  for (const ref of [wanted.sha, `${root.sha}:skills/wanted`, `${root.sha}:skills%2Fwanted`]) {
    const folder = await tree("sample-big/cut", ref);
    assert.deepEqual([folder.sha, folder.truncated, folder.tree.map(e => e.path)], [wanted.sha, false, ["SKILL.md", "more.md"]]);
  }
  // Without the word at the end only the first level comes.
  const flat = await json(`${API}/sample-known/skills/git/trees/main`);
  assert.deepEqual(flat.tree.map(e => e.path), ["LICENSE", "README.md", "skills"]);
});

test("a repository tells its number, its age and its license", async () => {
  const of = async repo => { const { id, full_name, created_at, default_branch, license } = await json(`${API}/${repo}`); return [id, full_name, created_at, default_branch, license?.spdx_id]; };
  assert.deepEqual(await of("sample-known/skills"), [4711, "sample-known/skills", "2025-09-01T10:00:00Z", "main", "MIT"]);
  // Letters of any size lead there, and the answer has the right ones.
  assert.deepEqual((await of("Sample-Known/Skills"))[1], "sample-known/skills");
  assert.equal((await of("sample-other/clips"))[4], "NOASSERTION");
  const fresh = await of("sample-new/letters");
  assert.deepEqual([Math.round((Date.now() - Date.parse(fresh[2])) / 86_400_000), fresh[4]], [12, undefined]);
  assert.match(fresh[2], /^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\dZ$/);
});

test("two versions are compared as GitHub does it", async () => {
  const at = async (repo, name) => { const all = await json(`${API}/${repo}/compare/HEAD...${commit(repo, name)}`); return [all.status, all.ahead_by, all.behind_by, all.commits?.length]; };
  assert.deepEqual(await at("sample-known/skills", 1), ["identical", 0, 0, 0]);
  assert.deepEqual(await at("sample-fork/parent", 2), ["identical", 0, 0, 0]);
  assert.deepEqual(await at("sample-fork/parent", 1), ["behind", 0, 1, 0]);
  assert.deepEqual(await at("sample-fork/parent", "split"), ["diverged", 1, 1, 1]);
  // One from a copy is given out, but nothing connects it with this repository.
  assert.equal((await ask(`${API}/sample-fork/parent/compare/HEAD...${commit("sample-fork/parent", "foreign")}`)).status, 404);
  const foreign = await tree("sample-fork/parent", commit("sample-fork/parent", "foreign"));
  assert.match((await bytes(`${RAW}/sample-fork/parent/${foreign.sha}/skills/parts/SKILL.md`)).toString(), /never saw/);
  await as("newer", async () => {
    assert.deepEqual(await at("sample-known/skills", 1), ["behind", 0, 1, 0]);
    assert.equal((await tree("sample-known/skills")).sha, commit("sample-known/skills", 2));
  });
});

test("a renamed repository leads on, and one leads away", async () => {
  const moved = await ask(`${API}/sample-moved/old/git/trees/HEAD?recursive=1`);
  assert.deepEqual([moved.status, moved.headers.get("location")], [301, `${here}/api.github.com/repositories/8501/git/trees/HEAD?recursive=1`]);
  const list = await (await fetch(moved.headers.get("location"), { headers: { "user-agent": "Test" } })).json();
  assert.equal(list.sha, commit("sample-moved/new"));
  assert.deepEqual([(await json("/api.github.com/repositories/8501")).full_name, (await json("/api.github.com/repositories/8501")).id], ["sample-moved/new", 8501]);
  assert.match((await bytes(`${RAW}/sample-moved/old/${list.sha}/skills/moved/SKILL.md`)).toString(), /another name/);
  assert.match((await ask(`${API}/sample-moved/away`)).headers.get("location"), /^https:\/\/elsewhere\.example\//);
});

test("what is not there is told in the words of each server", async () => {
  const gone = await ask(`${API}/sample-gone/x/git/trees/HEAD?recursive=1`);
  assert.deepEqual([gone.status, (await gone.json()).message], [404, "Not Found"]);
  const empty = await ask(`${API}/sample-gone/empty/git/trees/HEAD?recursive=1`);
  assert.deepEqual([empty.status, (await empty.json()).message], [409, "Git Repository is empty."]);
  const file = await ask(`${RAW}/sample-known/skills/${commit("sample-known/skills")}/none.md`);
  assert.deepEqual([file.status, await file.text()], [404, "404: Not Found"]);
  assert.equal((await ask("/elsewhere.example/a")).status, 404);
  assert.equal((await ask("/skills.sh/api/search?q=minutes", { method: "POST" })).status, 405);
});

test("bad names and links are in the list as they are", async () => {
  const { tree: all } = await tree("sample-bad/names"), at = path => all.find(e => e.path === path);
  for (const path of ["device/CON.md", "dot/a.", "twins/A.md", "twins/a.md", "up/../x.md"]) assert.equal(at(path)?.type, "blob", path);
  assert.deepEqual([at("link/here.md").mode, at("link/here.md").type], ["120000", "blob"]);
  assert.deepEqual([at("module/inside").mode, at("module/inside").type, at("module/inside").size, at("module/inside").url], ["160000", "commit", undefined, undefined]);
  assert.equal((await bytes(`${RAW}/sample-bad/names/main/link/here.md`)).toString(), "../device/SKILL.md");
});

test("the sizes that are too much are", async () => {
  const { tree: all } = await tree("sample-big/huge"), n = folder => all.filter(e => e.type === "blob" && e.path.startsWith(`${folder}/`)).length;
  assert.deepEqual([n("huge"), n("many")], [12000, 201]);
  assert(all.find(e => e.path === "heavy/book.txt").size > 1_000_000);
});

test("the lists have the shapes of the real ones", async () => {
  const table = (await bytes(`${RAW}/sample-community/collection/HEAD/docs/README.skills.md`)).toString().split("\n");
  assert(table.includes("| Name | Description | Bundled Assets |"));
  const rows = table.filter(l => l.startsWith("| ["));
  assert.equal(rows.length, 120);
  assert(rows.every(l => /^\| \[([a-z-]+)\]\(\.\.\/skills\/\1\/SKILL\.md\)<br \/>`gh skills install [^`]+ \1` \| .+ \| .+ \|$/.test(l)));
  const there = Object.keys(listed("sample-community/collection", "skills"));
  assert.deepEqual(there.filter(p => p.endsWith("SKILL.md")), ["minutes/SKILL.md", "posts/SKILL.md", "risk-list/SKILL.md"]);
  for (const [repo, own] of [["sample-known/plugins", 5], ["sample-known/official", 2]]) {
    const { plugins } = await json(`${RAW}/${repo}/HEAD/.claude-plugin/marketplace.json`), paths = Object.keys(listed(repo));
    const local = plugins.filter(p => typeof p.source === "string");
    assert.equal(local.length, own);
    assert(local.every(p => paths.some(path => path.startsWith(p.source.slice(2) + "/"))));
    for (const { source } of plugins.filter(p => p.source.sha)) {
      const list = await tree(source.url.match(/^https:\/\/github\.com\/(.+)\.git$/)[1], source.sha);
      assert(list.tree.some(e => e.path === `${source.path ? source.path + "/" : ""}.claude-plugin/plugin.json`));
    }
  }
});

test("the picks and the samples of the window fit the store", async () => {
  const read = name => JSON.parse(readFileSync(new URL(name, import.meta.url), "utf8"));
  const picks = read("picks.sample.json");
  for (const pick of picks.skills) {
    assert.equal(pick.commit, commit(pick.repo));
    assert.deepEqual(Object.fromEntries(pick.files.map(([path, sha, size]) => [path, [sha, size]])), listed(pick.repo, pick.path));
  }
  for (const list of picks.lists) assert.equal(sum(await bytes(`${RAW}/${list.repo}/${list.commit}/${list.path}`)), list.sha);
  for (const pick of picks.plugins) assert(Object.keys(listed(picks.lists.find(l => l.id === pick.list).repo, pick.path)).length);
  for (const [name, one] of Object.entries(read("sample.json"))) {
    assert.deepEqual(one.commits, [commit(one.repo, 1), commit(one.repo, 2)], name);
    assert.equal((await json(`${API}/${one.repo}`)).id, one.repo_id);
    assert.deepEqual(Object.keys(listed(one.repo, one.path)).sort(), Object.keys(one.files).sort());
  }
  for (const { from, commit: sha } of read("record.sample.json").packs) assert((await tree(from.repo, sha)).tree.some(e => e.path === from.path), from.repo);
});

test("the limit counts down and then it is over", async () => {
  await as("ok", async () => {
    const left = [];
    for (let i = 0; i < 62; i++) {
      const answer = await ask(`${API}/sample-known/skills`);
      left.push([answer.status, Number(answer.headers.get("x-ratelimit-remaining"))]);
      await answer.arrayBuffer();
    }
    assert.deepEqual([left[0], left[59], left[60], left[61]], [[200, 59], [200, 0], [403, 0], [403, 0]]);
    // Files are not counted.
    assert.equal((await ask(`${RAW}/sample-known/skills/HEAD/LICENSE`)).status, 200);
  });
  const nameless = await new Promise(async done => (await import("node:http")).get(here + API + "/sample-known/skills", answer => done(answer.statusCode)));
  assert.equal(nameless, 403);
});

test("each state is as it is said", async () => {
  await as("limit", async () => {
    const answer = await ask(`${API}/sample-known/skills`), reset = Number(answer.headers.get("x-ratelimit-reset"));
    assert.deepEqual([answer.status, answer.headers.get("x-ratelimit-remaining")], [403, "0"]);
    assert(Math.abs(reset - Date.now() / 1000 - 1200) < 3);
    assert.match((await answer.json()).message, /^API rate limit exceeded for /);
    const search = await ask("/skills.sh/api/search?q=minutes");
    assert.deepEqual([search.status, search.headers.get("retry-after")], [429, "60"]);
    assert.equal((await ask(`${RAW}/sample-known/skills/HEAD/LICENSE`)).status, 200);
  });
  await as("offline", () => assert.rejects(ask(`${API}/sample-known/skills`)));
  await as("strange", async () => {
    const answer = await ask("/skills.sh/api/search?q=minutes");
    assert.deepEqual([answer.status, (await answer.text()).slice(0, 15)], [200, "<!DOCTYPE html>"]);
  });
  await as("wrong", async () => {
    const [sha, size] = listed("sample-known/skills", "skills/minutes")["SKILL.md"], body = await bytes(`${RAW}/sample-known/skills/HEAD/skills/minutes/SKILL.md`);
    assert.equal(body.length, size);
    assert.notEqual(sum(body), sha);
  });
  await as("gone", async () => {
    for (const path of [`${API}/sample-known/skills`, `${RAW}/sample-known/skills/HEAD/LICENSE`, "/skills.sh/api/search?q=minutes"]) assert.equal((await ask(path)).status, 404, path);
  });
  await as("taken", async () => {
    const { id, full_name, created_at } = await json(`${API}/sample-known/skills`);
    assert.deepEqual([id, full_name, Math.round((Date.now() - Date.parse(created_at)) / 86_400_000)], [1_004_711, "sample-known/skills", 5]);
    assert.equal((await tree("sample-known/skills")).sha, commit("sample-known/skills", 2));
  });
  await as("slow", async () => {
    const begun = Date.now();
    await assert.rejects(ask(`${API}/sample-known/skills`, { signal: AbortSignal.timeout(300) }));
    assert(Date.now() - begun < 2000);
  });
});

test("the state and what was asked can be seen from outside", async () => {
  assert.deepEqual(await json("/state"), { state: "ok" });
  assert.deepEqual(await json("/state/limit"), { state: "limit" });
  assert.deepEqual(await json("/state/ok"), { state: "ok" });
  assert.deepEqual((await json("/state/none")).states, STATES);
  const before = (await json("/asked")).length;
  await ask("/skills.sh/api/search?q=letter");
  assert.deepEqual((await json("/asked")).slice(before), ["GET /skills.sh/api/search?q=letter"]);
  assert.equal(store.asked.at(-1), "GET /skills.sh/api/search?q=letter");
  await assert.rejects(start(0, "none"));
});
