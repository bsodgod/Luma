// node --test src/omp-bridge.test.mjs
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, renameSync, rmSync, statSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import { homedir, tmpdir } from "node:os";
import path, { basename, dirname, join, resolve } from "node:path";
import { createInterface } from "node:readline";
import { DatabaseSync } from "node:sqlite";
import { after, before, test } from "node:test";
import { fileURLToPath, pathToFileURL } from "node:url";
import { place } from "./memory.mjs";

const src = dirname(fileURLToPath(import.meta.url)), core = join(src, "../../../core"), repairs = JSON.parse(readFileSync(join(src, "repairs.json"), "utf8"));
const home = mkdtempSync(join(tmpdir(), "luma-bridge-")), own = join(home, "core"), at = (...parts) => join(home, ...parts);
let bridge, memory;

/** Lays Luma's scripts as `stage` in hub.rs does. */
function lay(from, to = from) {
  let text = readFileSync(join(core, from), "utf8").replaceAll("\r\n", "\n");
  for (const r of repairs.filter(r => r.files.includes(from))) {
    assert.equal(text.split(r.old).length, 2, `${from} no longer has: ${r.old}`);
    text = text.replace(r.old, () => r.new);
  }
  mkdirSync(dirname(join(own, to)), { recursive: true });
  writeFileSync(join(own, to), text);
}

before(async () => {
  for (const name of ["mcp-app/dist/hub-rpc.mjs", "mcp-app/dist/server.mjs", "omp-extension/luma.mjs", "skills/luma/scripts/run-swarm.mjs", "skills/luma/scripts/run-worker.mjs"]) lay(name);
  lay("mcp-app/dist/omp-bridge.mjs", "mcp-app/dist/omp-bridge.luma.mjs");
  for (const name of ["omp-bridge.mjs", "secrets.mjs", "vaultkit.mjs"]) cpSync(join(src, name), join(own, "mcp-app/dist", name));
  writeFileSync(join(own, "plugin.json"), "{}");
  bridge = await import(pathToFileURL(join(own, "mcp-app/dist/omp-bridge.mjs")));
  memory = await import(pathToFileURL(join(own, "omp-extension/luma.mjs")));
});
after(() => rmSync(home, { recursive: true, force: true, maxRetries: 5 }));

/** Luma's own backend with a home of its own, without OMP and without any program that could tell it more. */
async function backend(run, more) {
  const env = { SystemRoot: process.env.SystemRoot, TEMP: home, TMP: home, PATH: "", USERPROFILE: at("user"), HOME: at("user"), LOCALAPPDATA: at("user"), APPDATA: at("user"), PI_CODING_AGENT_DIR: at("agent"), AI_ORCHESTRATOR_HOME: at("data"), ...more };
  mkdirSync(at("user"), { recursive: true });
  const child = spawn(process.execPath, [join(own, "mcp-app/dist/hub-rpc.mjs")], { cwd: own, env, stdio: ["pipe", "pipe", "pipe"] }), asked = new Map();
  let log = "", up;
  child.stderr.on("data", text => log += text);
  createInterface({ input: child.stdout }).on("line", line => {
    const said = JSON.parse(line);
    if (said.ready) up(true);
    asked.get(said.id)?.(said);
  });
  let id = 0;
  const ask = (op, args) => new Promise(done => {
    asked.set(++id, done);
    child.stdin.write(`${JSON.stringify({ id, op, args })}\n`);
  });
  ask.ready = new Promise(done => { up = done; child.once("exit", () => done(false)); });
  ask.err = () => log;
  try {
    return await run(ask);
  } finally {
    const gone = new Promise(done => child.once("exit", done));
    child.stdin.end();
    await gone;
  }
}

test("two folders of one name have a Vault each", async () => {
  const [a, b, moved] = [at("client-a", "app"), at("client-b", "app"), at("elsewhere", "tool")];
  for (const folder of [a, b, moved]) mkdirSync(folder, { recursive: true });
  await backend(async ask => {
    const vault = async project => (await ask("state", { project, includeGraph: false })).data.snapshot.vault;
    assert.deepEqual([(await vault(a)).activeProject, (await vault(a)).project.name], ["app", "app"]);
    const wrote = await ask("tool", { name: "vault_write", arguments: { project: a, path: "02-Notes/of-a.md", content: "# Only for a" } });
    assert.ok(wrote.ok, wrote.error);
    const second = await vault(b);
    assert.match(second.activeProject, /^app-[0-9a-f]{8}$/);
    assert.deepEqual([second.noteCount, second.project.name, resolve(second.project.workspacePath)], [0, "app (client-b)", resolve(b)]);
    assert.ok(second.projects.some(p => p.id === "app" && p.noteCount === 1));
    // Both stay what they are, and a chat finds the same ones.
    assert.deepEqual([(await vault(a)).activeProject, (await vault(b)).activeProject], ["app", second.activeProject]);
    const config = JSON.parse(readFileSync(at("data", "config.json"), "utf8"));
    assert.deepEqual([memory.resolveVault(config, a).id, memory.resolveVault(config, b).id], ["app", second.activeProject]);
    delete config.vault.projects[second.activeProject];
    assert.equal(memory.resolveVault(config, b).id, second.activeProject);
    // The first one is moved and takes its Vault along. Another folder in its old place starts with an empty one.
    renameSync(a, at("client-a", "app-old"));
    mkdirSync(at("client-c"));
    renameSync(at("client-a", "app-old"), at("client-c", "app"));
    assert.deepEqual([(await vault(at("client-c", "app"))).activeProject, (await vault(at("client-c", "app"))).noteCount], ["app", 1]);
    mkdirSync(a);
    const third = await vault(a);
    assert.match(third.activeProject, /^app-[0-9a-f]{8}$/);
    assert.deepEqual([third.activeProject === second.activeProject, third.noteCount, (await vault(at("client-c", "app"))).activeProject], [false, 0, "app"]);
  });
});

test("a folder that was moved keeps its Vault", () => {
  const here = at("elsewhere", "tool"), of = (workspacePath, folder = here) => bridge.vaultOf({ tool: { workspacePath } }, folder);
  mkdirSync(here, { recursive: true });
  const plain = { id: "tool", name: "tool" };
  assert.deepEqual([of(at("before", "tool")), of(""), bridge.vaultOf({}, here), bridge.vaultOf(undefined, here)], [plain, plain, plain, plain]);
  // The same folder, however it is written, and one inside of it.
  assert.deepEqual([of(`${here.toUpperCase().replaceAll("\\", "/")}/`), of(at("elsewhere"), here)], [plain, plain]);
  // One that cannot be asked now is not taken to be gone.
  const away = of("\\\\nas\\share\\tool");
  assert.match(away.id, /^tool-[0-9a-f]{8}$/);
  assert.equal(away.name, "tool (elsewhere)");
  // The id is the same every time, and never longer than Luma allows.
  assert.equal(of("\\\\nas\\share\\tool").id, away.id);
  const long = at("elsewhere", "x".repeat(60)), slug = "x".repeat(48);
  assert.match(bridge.vaultOf({ [slug]: { workspacePath: home + "-other\\" + basename(long) } }, long).id, /^x{48}$/);
  assert.match(bridge.vaultOf({ [slug]: { workspacePath: "\\\\nas\\" + basename(long) } }, long).id, /^x{39}-[0-9a-f]{8}$/);
});

/** OMP's own tables, as far as the backend reads them. */
function agent(accounts, reports) {
  mkdirSync(at("agent"), { recursive: true });
  rmSync(at("agent", "agent.db"), { force: true });
  const db = new DatabaseSync(at("agent", "agent.db"));
  db.exec("CREATE TABLE auth_credentials(id INTEGER PRIMARY KEY, provider TEXT, credential_type TEXT, identity_key TEXT, disabled_cause TEXT, created_at INTEGER, updated_at INTEGER); CREATE TABLE cache(key TEXT PRIMARY KEY, value TEXT, expires_at INTEGER); CREATE TABLE usage_history(provider TEXT, email TEXT, limit_id TEXT, label TEXT, window_label TEXT, used_fraction REAL, status TEXT, resets_at INTEGER, recorded_at INTEGER)");
  for (const key of accounts) db.prepare("INSERT INTO auth_credentials(provider, credential_type, identity_key) VALUES('maker', ?, ?)").run(key ? "oauth" : "api_key", key);
  for (const [email, used, fetchedAt] of reports) {
    const report = { provider: "maker", fetchedAt, metadata: { email }, limits: [{ id: "5h", label: "5 hours", amount: { usedFraction: used } }] };
    db.prepare("INSERT INTO cache VALUES(?, ?, 0)").run(`usage_cache:${email}:${fetchedAt}`, JSON.stringify({ value: report }));
    db.prepare("INSERT INTO usage_history VALUES('maker', ?, '5h', '5 hours', '', ?, 'ok', 0, ?)").run(email, used, fetchedAt - 1);
  }
  db.close();
}

test("the limits are those of the accounts that are signed in", async () => {
  const [one, two] = ["one@example.com", "two@example.com"], now = Date.now();
  const limits = () => backend(async ask => (await ask("state", { includeGraph: false })).data.snapshot.omp.quotas.map(q => `${q.email} ${q.usedPct}`).sort());
  const both = [[one, 1, now - 9e4], [two, 0.05, now - 5e3]];
  agent([`email:${one}`, `email:${two}`], both);
  assert.deepEqual(await limits(), [`${one} 100`, `${two} 5`]);
  // The first one signed out, and OMP still keeps what it knew of it.
  agent([`email:Two@example.com`], both);
  assert.deepEqual(await limits(), [`${two} 5`]);
  // An API key beside the sign-in is no account of the plan.
  agent([`email:${two}`, null], both);
  assert.deepEqual(await limits(), [`${two} 5`]);
  // Of one account the newest counts. Without an email nobody can tell whose it is, so nothing is dropped.
  agent([`email:${one}`], [[one, 0.5, now - 9e4], [one, 0.1, now - 5e3]]);
  assert.deepEqual(await limits(), [`${one} 10`]);
  agent(["account:1234"], [[one, 0.5, now - 9e4]]);
  assert.deepEqual(await limits(), [`${one} 50`]);
});

const look = async (ask, project, more) => (await ask("state", { project, includeGraph: false, ...more })).data.snapshot;
const tool = (ask, name, args) => ask("tool", { name, arguments: args });

test("settings and keys that cannot be read are never written over", async () => {
  const project = at("projects", "one"), config = at("data", "config.json"), secrets = at("data", "secrets.json");
  mkdirSync(project, { recursive: true });
  await backend(async ask => {
    await look(ask, project);
    const note = title => tool(ask, "ai_hub_upsert_note", { title, content: "Keep me" });
    assert.ok((await note("Mine")).ok);
    const good = readFileSync(config, "utf8"), half = good.slice(0, 200), notes = JSON.parse(good).notes.length;
    writeFileSync(config, half);
    assert.match((await note("Two")).error, /config\.json cannot be read just now, so nothing was changed\. Try again in a moment\./);
    assert.deepEqual([readFileSync(config, "utf8") === half, (await ask("state", { project })).ok, (await ask("ping")).ok], [true, false, true]);
    writeFileSync(config, good);
    assert.deepEqual([(await note("Two")).ok, JSON.parse(readFileSync(config, "utf8")).notes.length], [true, notes + 1]);
    await tool(ask, "ai_hub_upsert_mcp", { id: "mine", transport: "http", url: "http://127.0.0.1:1/mcp", secretEnvKeys: ["A_THING"] });
    writeFileSync(secrets, "{ broken");
    const set = await tool(ask, "ai_hub_set_mcp_secret", { id: "mine", key: "A_THING", value: "x" });
    assert.deepEqual([set.ok, readFileSync(secrets, "utf8")], [false, "{ broken"]);
    rmSync(secrets);
  });
  // It starts with them as well, and leaves them as they are.
  const good = readFileSync(config, "utf8");
  writeFileSync(config, "{ ");
  await backend(async ask => assert.equal(await ask.ready, true));
  assert.equal(readFileSync(config, "utf8"), "{ ");
  writeFileSync(config, good);
});

test("a file that another program holds is tried again", () => {
  const [tmp, file] = [at("a.tmp"), at("a.json")], held = () => { throw Object.assign(new Error("EPERM"), { code: "EPERM" }); };
  let tries = 0;
  writeFileSync(tmp, "new"), writeFileSync(file, "old");
  bridge.swap(tmp, file, (from, to) => tries++ ? renameSync(from, to) : held());
  assert.deepEqual([tries, readFileSync(file, "utf8")], [2, "new"]);
  writeFileSync(tmp, "newer");
  assert.throws(() => bridge.swap(tmp, file, held), /^Error: Another program is using a\.json, so it was not changed\. Try again in a moment\.$/);
  assert.deepEqual([existsSync(tmp), readFileSync(file, "utf8")], [false, "new"]);
});

test("IDA's own server can be connected", async () => {
  const config = at("data", "config.json"), read = () => JSON.parse(readFileSync(config, "utf8"));
  await backend(async ask => {
    const add = id => tool(ask, "ai_hub_upsert_mcp", { id, name: "IDA", transport: "http", url: "http://127.0.0.1:1/mcp" });
    assert.deepEqual([(await add("ida-pro-mcp")).ok, (await add("hub")).ok, !!read().mcps["ida-pro-mcp"]], [true, false, true]);
    // Settings of before 5.2 keep it too.
    const old = read();
    delete old.v5_2_migrated;
    writeFileSync(config, JSON.stringify(old));
    await ask("state", {});
    assert.deepEqual([read().v5_2_migrated, !!read().mcps["ida-pro-mcp"]], [true, true]);
  });
});

test("a document keeps its letters, whatever wrote it", async () => {
  const project = at("projects", "letters"), from = at("from");
  for (const folder of [project, from]) mkdirSync(folder, { recursive: true });
  await backend(async ask => {
    const dir = (await look(ask, project)).vault.path, file = name => join(dir, ...name.split("/"));
    mkdirSync(file("02-Notes"), { recursive: true });
    const put = (name, text) => writeFileSync(file(`02-Notes/${name}.md`), text), says = name => readFileSync(file(`02-Notes/${name}.md`), "utf8");
    put("Old", "Text"), put("other", "Good: \u00F6\n");
    put("ansi", Buffer.from("Gr\xf6\xdfe [[Old]]\r\nund \xfcber\x80 \x84so\x93\n", "latin1"));
    put("mixed", Buffer.concat([Buffer.from("Gr\u00F6\u00DFe [[Old]]\n", "utf8"), Buffer.from("alt: \xfc\n", "latin1")]));
    put("marked16", Buffer.from("\uFEFFGr\u00F6\u00DFe [[Old]]\n", "utf16le"));
    put("bare16", Buffer.from("Gr\u00F6\u00DFe [[Old]]\n", "utf16le"));
    put("marked8", "\uFEFF# Gr\u00F6\u00DFe\n[[Old]]\n");
    assert.ok((await tool(ask, "vault_rename", { project, from: "02-Notes/Old.md", to: "02-Notes/New name.md" })).ok);
    assert.deepEqual(["ansi", "mixed", "marked16", "bare16", "marked8", "other"].map(says), [
      "Gr\u00F6\u00DFe [[New name]]\r\nund \u00FCber\u20AC \u201Eso\u201C\n", "Gr\u00F6\u00DFe [[New name]]\nalt: \u00FC\n", "Gr\u00F6\u00DFe [[New name]]\n",
      "Gr\u00F6\u00DFe [[New name]]\n", "\uFEFF# Gr\u00F6\u00DFe\n[[New name]]\n", "Good: \u00F6\n",
    ]);
    put("add", Buffer.from("\xfcber\n", "latin1"));
    await tool(ask, "vault_append", { project, path: "02-Notes/add.md", content: "mehr" });
    assert.equal(says("add"), "\u00FCber\nmehr\n");
    writeFileSync(join(from, "alt.md"), Buffer.from("\xfc\n", "latin1"));
    writeFileSync(join(from, "neu.md"), "\uFEFF\u00FC\r\n");
    assert.ok((await tool(ask, "vault_update_settings", { project, importFrom: from })).ok);
    assert.equal(readFileSync(file("alt.md"), "utf8"), "\u00FC\n");
    assert.ok(readFileSync(file("neu.md")).equals(readFileSync(join(from, "neu.md"))));
    // The Vault is not copied into itself, however its folder is written.
    const own = await tool(ask, "vault_update_settings", { project, importFrom: dir.toUpperCase() });
    const above = await tool(ask, "vault_update_settings", { project, importFrom: dirname(dir).toUpperCase() });
    assert.deepEqual([own.ok, above.ok, existsSync(join(dir, basename(dir))), existsSync(file("02-Notes/02-Notes"))], [false, true, false, false]);
  });
});

test("the name of a document and the links to it fit", async () => {
  const project = at("projects", "names");
  mkdirSync(project, { recursive: true });
  await backend(async ask => {
    const dir = (await look(ask, project)).vault.path, file = name => join(dir, "02-Notes", name), put = (name, text) => writeFileSync(file(name), text);
    mkdirSync(file(""), { recursive: true });
    const move = (from, to, more) => tool(ask, "vault_rename", { project, from: `02-Notes/${from}`, to: `02-Notes/${to}`, ...more });
    put("Old.md", "Text");
    for (const name of ["C# notes.md", "a [b].md"]) assert.match((await move("Old.md", name)).error, /Links cannot point to a name with # \^ \[ \] or \|\. Choose another name\./);
    assert.ok(existsSync(file("Old.md")));
    // One that has such a name already can be moved.
    put("C# old.md", "Text");
    assert.ok((await move("C# old.md", "C# new.md")).ok);
    put("Auth.md", "---\ntitle: 04-Decisions/Auth\n---\nx"), put("TCP-IP.md", "# TCP/IP\n"), put("links.md", "[[TCP/IP]] [[04-Decisions/Auth]] [[no/thing]]");
    const links = (await tool(ask, "vault_read", { project, path: "02-Notes/links.md" })).data.links.map(l => l.resolvedPath ?? null);
    assert.deepEqual(links, ["02-Notes/TCP-IP.md", "02-Notes/Auth.md", null]);
    // The title goes along if it is the old name, and only then.
    put("Plan.md", "---\ntitle: Plan\n---\n\n# Plan\n\nText"), put("Plan- one.md", "# Plan: one\n"), put("Kept.md", "# Kept\n");
    assert.ok((await move("Plan.md", "Route.md")).ok);
    assert.ok((await move("Plan- one.md", "Plan- two.md")).ok);
    assert.ok((await move("Kept.md", "Moved.md", { updateLinks: false })).ok);
    assert.deepEqual(["Route.md", "Plan- two.md", "Moved.md"].map(name => readFileSync(file(name), "utf8")), ["---\ntitle: Route\n---\n\n# Route\n\nText", "# Plan: one\n", "# Kept\n"]);
  });
});

test("only a title that is the old name changes", () => {
  const now = text => bridge.retitle(text, "Old", "New");
  assert.equal(now("---\r\ntitle: \"Old\"\r\ntags: Old\r\n---\r\n# Old #\r\n# Old\r\n"), "---\r\ntitle: New\r\ntags: Old\r\n---\r\n# New\r\n# Old\r\n");
  for (const same of ["```\n# Old\n```\n", "## Old\n", "# Older\n", "---\ntitle: Old\n", "Old\n"]) assert.equal(now(same), same);
});

test("a folder without Latin letters is not the home folder", async () => {
  const [one, two, plain] = [at("projects", "\u043F\u0440\u043E\u0435\u043A\u0442"), at("projects", "\u0434\u0430\u043D\u043D\u044B\u0435"), at("projects", "general")];
  for (const folder of [one, two, plain]) mkdirSync(folder, { recursive: true });
  await backend(async ask => {
    const vault = async folder => { const v = (await look(ask, folder)).vault; return [v.activeProject, v.project.name]; };
    const [a, b, c, home] = [await vault(one), await vault(two), await vault(plain), await vault(at("user"))];
    assert.match(a[0], /^general-[0-9a-f]{8}$/);
    assert.deepEqual([a[1], b[1], home[0], new Set([a[0], b[0], c[0], home[0]]).size], [basename(one), basename(two), "general", 4]);
    assert.deepEqual(await vault(one), a);
    const config = JSON.parse(readFileSync(at("data", "config.json"), "utf8"));
    assert.equal(memory.resolveVault(config, one).id, a[0]);
    // A chat's memory looks into the same Vaults as the page.
    assert.deepEqual([homedir(), plain].map(folder => memory.resolveVault(config, place(folder)).id), ["general", c[0]]);
  });
  assert.equal(bridge.vaultOf({}, "Q:\\").id, "general");
});

test("a database is found among many files, and first", async () => {
  const project = at("projects", "game");
  mkdirSync(join(project, "bin"), { recursive: true });
  for (let i = 0; i < 45; i++) writeFileSync(join(project, "bin", `a${i}.dll`), "");
  writeFileSync(join(project, "game.exe.i64"), "");
  await backend(async ask => {
    const own = (await look(ask, project)).disassembler.workspaceBinaries, scanned = (await ask("scan_disasm_dir", { dir: project })).data.binaries;
    // One more than the window shows, so that it can say that there are more.
    assert.deepEqual([own[0].name, own.length, scanned[0].name, scanned.length], ["game.exe.i64", 21, "game.exe.i64", 41]);
  });
  // Everything else waits for the walk, so it soon ends once the list is full. Here each look at the clock takes a second.
  const walk = /function scanWorkspaceBinaries[\s\S]*?\n}/.exec(readFileSync(join(own, "mcp-app/dist/hub-rpc.mjs"), "utf8"))[0];
  const looks = [], slow = { readdirSync: (dir, how) => { looks.push(dir); return readdirSync(dir, how); }, existsSync, statSync };
  for (let i = 0; i < 9; i++) mkdirSync(join(project, `deep${i}`));
  let clock = 0;
  const found = new Function("fs3", "path3", "SKIP_DIRS2", "BIN_EXTS", "Date", `${walk}; return scanWorkspaceBinaries;`)(slow, path, new Set(), new Set([".dll", ".i64"]), { now: () => clock += 1e3 });
  assert.deepEqual([found(project, 20).length, looks.length], [20, 2]);
  assert.deepEqual([found(project, 60)[0].name, looks.length], ["game.exe.i64", 13]);
});

test("OMP is asked for its models once, and again when the person wants it", async () => {
  const project = at("projects", "one");
  // Node is no OMP, so each try fails and says so.
  await backend(async ask => {
    const tries = () => ask.err().split("omp models --json failed").length - 1;
    for (let i = 0; i < 4; i++) await look(ask, project);
    assert.deepEqual([tries(), (await look(ask, project)).omp.modelsFailed], [1, true]);
    await look(ask, project, { fresh: true });
    assert.equal(tries(), 2);
  }, { OMP_BIN: process.execPath });
  const now = Date.now();
  assert.ok(Math.abs(bridge.askedAt(now) - now) < 1e3 && bridge.askedAt(now - 6e3) - now > 25e4);
});

test("a list of models that OMP did not give is not told as a new one", async () => {
  // Node again, which here first gives one model and then none.
  const gone = at("gone.txt"), script = at("omp.cjs"), model = { provider: "mock", id: "one" };
  writeFileSync(script, `if (/models$/.test(process.argv[1])) { if (require("fs").existsSync(${JSON.stringify(gone)})) process.exit(1); console.log(JSON.stringify({ models: [${JSON.stringify(model)}] })); process.exit(0); }`);
  await backend(async ask => {
    const refreshed = () => tool(ask, "ai_hub_omp_refresh_models", {});
    assert.match((await refreshed()).text, /^OMP catalog refreshed: 1 models/);
    writeFileSync(gone, "");
    assert.match((await refreshed()).error, /OMP did not list your models\. Check your internet connection, then try again\./);
    // Those of before are still there.
    const { omp } = await look(ask, at("projects", "one"));
    assert.deepEqual([omp.modelsFailed, omp.totalModels], [true, 1]);
    rmSync(gone);
    assert.match((await refreshed()).text, /^OMP catalog refreshed: 1 models/);
    assert.equal((await look(ask, at("projects", "one"))).omp.modelsFailed, false);
  }, { OMP_BIN: process.execPath, NODE_OPTIONS: `--require "${script.replaceAll("\\", "/")}"` });
});

test("the list shows Luma's own runs, and one of them whole", async () => {
  const project = at("projects", "runs"), runs = at("data", "runs");
  for (const folder of [project, runs]) mkdirSync(folder, { recursive: true });
  await backend(async ask => {
    const id = (await look(ask, project)).vault.activeProject;
    for (let i = 0; i < 100; i++) {
      const when = new Date(i * 1e3).toISOString();
      writeFileSync(join(runs, `run-${i}.json`), JSON.stringify({ id: `run-${i}`, status: "ok", project: i < 90 ? id : "other", startedAt: when, endedAt: when, prompt: "p", outputTail: "o" }));
    }
    writeFileSync(join(runs, "run-1.answer.txt"), "whole answer"), writeFileSync(join(runs, "run-1.prompt.txt"), "whole prompt");
    const { runsSummary } = await look(ask, project);
    assert.deepEqual([runsSummary.runs.length, runsSummary.counts.all], [80, 90]);
    const one = (await ask("run_detail", { id: "run-1" })).data, two = (await ask("run_detail", { id: "run-2" })).data;
    assert.deepEqual([one.outputTail, one.prompt, two.outputTail, two.prompt], ["whole answer", "whole prompt", "o", "p"]);
    await tool(ask, "ai_hub_clear_runs", { project });
    assert.deepEqual(readdirSync(runs).filter(f => /^run-1\.|^run-95\./.test(f)), ["run-95.json"]);
  });
  const many = [...Array(60).fill({ id: "omp-x" }), ...Array(90).fill({ id: "run-x" })], shown = bridge.newestRuns(many, 80);
  assert.deepEqual([shown.length, shown.filter(r => r.id === "run-x").length], [120, 80]);
});

test("a helper's step is what it really was, whatever the model says of it", async () => {
  const project = at("projects", "helped"), chat = at("user", ".omp", "agent", "sessions", "helped", "2026-01-01_0a0a0a0a"), when = new Date().toISOString();
  for (const folder of [project, chat]) mkdirSync(folder, { recursive: true });
  const step = (toolName, args) => ({ type: "custom", customType: "tool_execution_start", timestamp: when, data: { toolCallId: "c", toolName, startedAt: when, args, intent: "Reading the notes" } });
  const lines = [{ type: "session", id: "h1", cwd: project, timestamp: when, forkTrigger: "task" }, step("bash", { command: "rm -rf build" }), step("todo")];
  writeFileSync(join(chat, "ReadNotes.jsonl"), lines.map(line => JSON.stringify(line)).join("\n"));
  await backend(async ask => {
    const run = (await ask("run_detail", { id: "omp-h1", project })).data;
    assert.deepEqual([run.steps.map(s => [s.tool, s.summary]), run.currentAction], [[["bash", 'bash: {"command":"rm -rf build"}'], ["todo", "Tool: todo"]], "Tool: todo"]);
  });
});

test("a helper has ended as soon as OMP wrote its result", async () => {
  const project = at("projects", "ended"), chat = at("user", ".omp", "agent", "sessions", "ended", "2026-01-02_0b0b0b0b");
  for (const folder of [project, chat]) mkdirSync(folder, { recursive: true });
  const now = Date.now(), when = new Date(now - 5000).toISOString();
  const said = (stopReason, more) => ({ type: "message", timestamp: when, message: { role: "assistant", content: [{ type: "text", text: "All fine." }], stopReason, ...more } });
  const lay = (id, ...lines) => writeFileSync(join(chat, `${id}.jsonl`), [{ type: "session", id, cwd: project, timestamp: when, forkTrigger: "task" }, ...lines].map(line => JSON.stringify(line)).join("\n"));
  for (const id of ["works", "done"]) lay(id, said("stop"));
  lay("failed", said("error", { errorMessage: "400 no\nraw-http-request=C:\\x" }), { type: "custom", customType: "session_exit", timestamp: when, data: { kind: "normal", reason: "dispose", recordedAt: when } });
  lay("again", { ...said("toolUse"), timestamp: new Date(now + 60000).toISOString() });
  await backend(async ask => {
    const how = async id => { const run = (await ask("run_detail", { id: `omp-${id}`, project })).data; return [run.status, run.errorReason, !!run.endedAt]; };
    assert.deepEqual([await how("works"), await how("done")], [["running", null, false], ["running", null, false]]);
    // The result comes later than the last word, and nothing else about the file changes.
    for (const id of ["done", "again"]) writeFileSync(join(chat, `${id}.md`), "All fine.");
    assert.deepEqual([await how("works"), await how("done"), await how("again")], [["running", null, false], ["ok", null, true], ["running", null, false]]);
    assert.deepEqual(await how("failed"), ["error", "400 no", true]);
  });
});

/** The Vault's tools as a chat gets them. */
async function vault(calls) {
  const env = { SystemRoot: process.env.SystemRoot, TEMP: home, TMP: home, PATH: "", USERPROFILE: at("user"), HOME: at("user"), LOCALAPPDATA: at("user"), APPDATA: at("user"), PI_CODING_AGENT_DIR: at("agent"), AI_ORCHESTRATOR_HOME: at("data") };
  const project = at("projects", "chat");
  mkdirSync(project, { recursive: true });
  const child = spawn(process.execPath, [join(own, "mcp-app/dist/server.mjs"), "--vault-only"], { cwd: project, env, stdio: ["pipe", "pipe", "ignore"] }), asked = new Map();
  createInterface({ input: child.stdout }).on("line", line => { const said = JSON.parse(line); asked.get(said.id)?.(said); });
  let id = 0;
  const send = (method, params, wait = true) => new Promise(done => {
    if (wait) asked.set(++id, done);
    child.stdin.write(`${JSON.stringify({ jsonrpc: "2.0", ...(wait && { id }), method, params })}\n`);
    if (!wait) done();
  });
  try {
    await send("initialize", { protocolVersion: "2024-11-05", capabilities: {}, clientInfo: { name: "test", version: "1" } });
    await send("notifications/initialized", undefined, false);
    return await calls(async (name, args) => { const { result, error } = await send("tools/call", { name, arguments: args }); return result?.content?.map(c => c.text).join("\n") ?? error.message; });
  } finally {
    const gone = new Promise(done => child.once("exit", done));
    child.stdin.end();
    await gone;
  }
}

test("a chat's tools live on when the settings cannot be read", async () => {
  const config = at("data", "config.json"), good = readFileSync(config, "utf8");
  await vault(async call => {
    writeFileSync(config, "{ damaged");
    assert.match(await call("vault_write", { path: "02-Notes/a.md", content: "x" }), /config\.json cannot be read just now/);
    assert.equal(readFileSync(config, "utf8"), "{ damaged");
    writeFileSync(config, good);
    await call("vault_write", { path: "02-Notes/a.md", content: "All is well" });
    assert.match(await call("vault_read", { path: "02-Notes/a.md" }), /All is well/);
  });
});

test("a chat sees no key in the Vault, and neither puts one in nor takes one out", async () => {
  // Put together here, so that no file of Luma's holds something that looks like a password.
  const flag = "--password=", [mine, theirs] = ["postgres", "the-new-one"].map(word => flag + word), blank = `${flag}[secret removed]`;
  const edge = word => `-----${word} PRIVATE KEY-----`, block = `${edge("BEGIN")}\r\n${"Q".repeat(64)}\r\n${edge("END")}`;
  await vault(async call => {
    const path = "02-Notes/keys.md";
    await call("vault_write", { path, content: "x" });
    // The person puts theirs in with the window or an editor. Here it is also a word of the text, and the lines end as in Windows.
    const file = join(at("data"), readdirSync(at("data"), { recursive: true }).find(name => basename(name) === "keys.md"));
    const text = `# Start postgres\r\n\r\nrun ${mine} now\r\n\r\n${block}\r\n\r\nend\r\n`, is = () => readFileSync(file, "utf8");
    writeFileSync(file, text);
    const read = await call("vault_read", { path }), found = await call("vault_search", { query: "run" });
    assert.ok(read.includes(`run ${blank} now\n\n[secret removed]\n\nend`) && read.includes("# Start postgres"), read);
    assert.ok(found.includes(`run ${blank} now`) && !found.includes(mine), found);
    // It writes back what it saw, moves it, deletes it, or takes the line out: nothing is lost, and it hears why.
    const kept = /Nothing was changed\. The document holds a key or a password, which you see as \[secret removed\]/;
    assert.match(await call("vault_write", { path, content: read.split("\n").slice(1).join("\n") }), kept);
    assert.match(await call("vault_delete", { path }), kept);
    assert.match(await call("vault_patch", { path, oldText: `run ${blank} now`, newText: "" }), /oldText not found/);
    assert.equal(is(), text);
    // New ones stay out, and that is said too.
    const out = /Nothing was changed\. This holds a key or a password, and chats put none into the Vault/;
    assert.match(await call("vault_append", { path, content: `again ${theirs}` }), out);
    assert.match(await call("vault_patch", { path, oldText: "end", newText: `end ${theirs}` }), out);
    assert.match(await call("vault_write", { path: "02-Notes/new.md", content: `run ${theirs}` }), out);
    assert.deepEqual([is(), existsSync(join(dirname(file), "new.md"))], [text, false]);
    // What stands around them can change, and the document can move.
    assert.match(await call("vault_patch", { path, oldText: "end", newText: "the end" }), /^Patched/);
    assert.match(await call("vault_append", { path, content: "more" }), /^Appended/);
    assert.match(await call("vault_rename", { from: path, to: "02-Notes/moved.md" }), /^Moved/);
    assert.equal(readFileSync(join(dirname(file), "moved.md"), "utf8"), text.replace("end\r\n", "the end\r\nmore\r\n"));
  });
});

test("two chats and the window write at once, and nothing is lost", async () => {
  const project = at("projects", "chat"), many = 25;
  await backend(async ask => {
    await vault(one => vault(async two => {
      await one("vault_write", { path: "02-Notes/log.md", content: "# Log\n" });
      const jobs = [];
      for (let i = 0; i < many; i++) {
        for (const [who, call] of [["one", one], ["two", two]]) jobs.push(call("vault_append", { path: "02-Notes/log.md", content: `${who}-${i}.` }));
        jobs.push(tool(ask, "vault_append", { project, path: "02-Notes/log.md", content: `page-${i}.` }).then(done => assert.ok(done.ok, done.error)));
      }
      for (const said of await Promise.all(jobs)) if (said) assert.match(said, /^Appended/);
      const text = await one("vault_read", { path: "02-Notes/log.md" });
      for (const who of ["one", "two", "page"]) for (let i = 0; i < many; i++) assert.equal(text.split(`${who}-${i}.`).length, 2, `${who}-${i}`);
    }));
    // The settings too: chats register their folders there, while the window saves a note.
    const folders = Array.from({ length: 8 }, (_, i) => at("projects", `many${i}`));
    for (const folder of folders) mkdirSync(folder, { recursive: true });
    await vault(one => vault(async two => {
      await Promise.all([
        ...folders.map((folder, i) => (i % 2 ? one : two)("vault_write", { project: folder, path: "02-Notes/a.md", content: "x" })),
        ...folders.map((_, i) => tool(ask, "ai_hub_upsert_note", { title: `Many ${i}`, content: "x" })),
      ]);
    }));
    const config = JSON.parse(readFileSync(at("data", "config.json"), "utf8"));
    assert.deepEqual([folders.filter((_, i) => config.vault.projects[`many${i}`]).length, config.notes.filter(n => /^Many \d$/.test(n.title)).length], [8, 8]);
  });
});

test("one that writes for long is waited for, and then said", () => {
  const before = process.env.AI_ORCHESTRATOR_HOME;
  process.env.AI_ORCHESTRATOR_HOME = at("data");
  const db = new DatabaseSync(at("data", "writing.lock"));
  try {
    db.exec("BEGIN IMMEDIATE");
    let ran = 0;
    assert.throws(() => bridge.locked(() => ran++, 100), /^Error: Another chat is writing just now, so nothing was changed\. Try again in a moment\.$/);
    assert.equal(ran, 0);
    db.close();
    // One inside of another does not wait for itself, and an error lets go.
    assert.throws(() => bridge.locked(() => bridge.locked(() => { throw new Error("mine"); }), 100), /^Error: mine$/);
    assert.equal(bridge.locked(() => 5, 100), 5);
  } finally {
    if (db.isOpen) db.close();
    if (before === undefined) delete process.env.AI_ORCHESTRATOR_HOME; else process.env.AI_ORCHESTRATOR_HOME = before;
  }
});

test("a chat does not write a whole document over what another one put into it", async () => {
  const path = "01-Active.md", late = /Nothing was changed\. Someone else changed 01-Active\.md since this chat last read it\./;
  await vault(one => vault(async two => {
    await one("vault_write", { path, content: "# Now\n\nfirst\n" });
    // The other one never read it, and it is newer than that chat.
    assert.match(await two("vault_write", { path, content: "mine" }), late);
    await two("vault_read", { path, lineLimit: 1 });
    assert.match(await two("vault_write", { path, content: "mine" }), late);
    await two("vault_read", { path });
    assert.match(await two("vault_write", { path, content: "# Now\n\nfirst\nsecond\n" }), /^Updated/);
    // It may write again, for it knows its own. The first one may not, and adding to it does not make it know the rest.
    assert.match(await two("vault_write", { path, content: "# Now\n\nfirst\nsecond\nthird\n" }), /^Updated/);
    assert.match(await one("vault_append", { path, content: "fourth" }), /^Appended/);
    assert.match(await one("vault_write", { path, content: "first" }), late);
    assert.match(await one("vault_read", { path }), /first\nsecond\nthird\nfourth/);
    assert.match(await one("vault_write", { path, content: "all" }), /^Updated/);
  }));
  // A chat that begins later got the newest with its memory.
  await vault(async call => assert.match(await call("vault_write", { path, content: "later" }), /^Updated/));
});

test("documents that name each other's files belong together, and follow a move", async () => {
  const project = at("projects", "linked");
  mkdirSync(project, { recursive: true });
  await backend(async ask => {
    const dir = (await look(ask, project)).vault.path, file = name => join(dir, ...name.split("/")), says = name => readFileSync(file(name), "utf8");
    const put = (name, text) => { mkdirSync(dirname(file(name)), { recursive: true }); writeFileSync(file(name), text); };
    put("02-Notes/Goal.md", "# Goal\n"), put("02-Notes/two words.md", "# Two\n"), put("02-Notes/README.md", "# Read\n"), put("04-Decisions/plan.md", "# Plan\n");
    put("02-Notes/links.md", "[a](Goal.md#top \"x\") and [b](<two words.md>), ![c](../04-Decisions/plan.md)\r\n[same](two%20words.md)\r\n");
    put("02-Notes/names.md", "See `02-Notes/Goal.md` and plan.md, but not README.md.\n");
    put("02-Notes/none.md", "```\n[a](Goal.md)\n```\nhttps://example.com/Goal.md C:\\x\\Goal.md /tmp/Goal.md `[a](Goal.md)` other/Goal.md Goal.md5 xGoal.md [out](https://example.com/plan.md) [no](gone.md)\n");
    const links = async name => (await tool(ask, "vault_read", { project, path: name })).data.links.map(l => l.resolvedPath);
    assert.deepEqual(await links("02-Notes/links.md"), ["02-Notes/Goal.md", "02-Notes/two words.md", "04-Decisions/plan.md"]);
    assert.deepEqual((await links("02-Notes/names.md")).sort(), ["02-Notes/Goal.md", "04-Decisions/plan.md"]);
    // `code` around a name is how models write names. A link in it is an example, and yet it names the file.
    assert.deepEqual(await links("02-Notes/none.md"), ["02-Notes/Goal.md"]);
    const { graph } = { graph: (await tool(ask, "vault_graph", { project })).data };
    assert.ok(graph.edges.some(e => e.source === "02-Notes/names.md" && e.target === "04-Decisions/plan.md") && graph.nodes.every(n => n.exists));
    const move = (from, to) => tool(ask, "vault_rename", { project, from, to }).then(done => assert.ok(done.ok, done.error));
    await move("02-Notes/Goal.md", "04-Decisions/New (goal).md");
    assert.equal(says("02-Notes/links.md"), "[a](../04-Decisions/New%20%28goal%29.md#top \"x\") and [b](<two words.md>), ![c](../04-Decisions/plan.md)\r\n[same](two%20words.md)\r\n");
    assert.equal(says("02-Notes/names.md"), "See `04-Decisions/New (goal).md` and plan.md, but not README.md.\n");
    // One that moves itself still leads to the same ones.
    await move("02-Notes/links.md", "links.md");
    assert.equal(says("links.md"), "[a](04-Decisions/New%20%28goal%29.md#top \"x\") and [b](<02-Notes/two words.md>), ![c](04-Decisions/plan.md)\r\n[same](02-Notes/two%20words.md)\r\n");
    assert.deepEqual(await links("links.md"), ["04-Decisions/New (goal).md", "02-Notes/two words.md", "04-Decisions/plan.md"]);
  });
});

test("a chat hears which documents its new one may belong to", async () => {
  await vault(async call => {
    const write = (path, content) => call("vault_write", { path, content });
    await write("02-Notes/inventory-offsets.md", "# Inventory offsets\n\nItemTable and bucket_index at 0x1400123a0.\n");
    await write("02-Notes/weather.md", "# Weather\n\nRain.\n");
    const said = await write("02-Notes/inventory-use.md", "# How the inventory is used\n\nbucket_index comes from ItemTable.\n");
    assert.match(said, /^Created 02-Notes\/inventory-use\.md .*\nIt links to no other document\. These may be about the same: \[\[02-Notes\/inventory-offsets\]\]\. Link those that are/);
    assert.ok(!said.includes("weather"));
    // Not again once it has a link, and not for a session.
    assert.ok(!(await write("02-Notes/inventory-use.md", "# How the inventory is used\n\nbucket_index, see [[inventory-offsets]].\n")).includes("links to no"));
    assert.ok(!(await write("03-Sessions/2026-01-01-x.md", "# Inventory\n\nbucket_index ItemTable\n")).includes("links to no"));
  });
});

test("the memory lists other notes with what they are called", () => {
  const cfg = { vault: { rootPath: at("listed") } }, cwd = at("projects", "titles"), dir = join(at("listed"), "titles");
  const put = (name, text) => { mkdirSync(dirname(join(dir, name)), { recursive: true }); writeFileSync(join(dir, name), text); };
  mkdirSync(cwd, { recursive: true });
  put("02-Notes/a.md", "---\ntags: [x]\ntitle: \"How saving works\"\n---\n# Other\n"), put("02-Notes/b.md", "\uFEFF# Second   one\r\n"), put("02-Notes/same-name.md", "# Same name\n");
  put("02-Notes/none.md", "text"), put("02-Notes/long.md", `# ${"x".repeat(200)}\n`), put("02-Notes/wide.md", Buffer.from("# W\u00FC\n", "latin1"));
  put("03-Sessions/2026-01-02-auto-x.md", "# Session summary 2026-01-02\n"), put("03-Sessions/2026-01-01-auto-y.md", "# Session summary 2026-01-01\n");
  const list = () => memory.buildMemory(cfg, cwd).split("## Other notes, newest first per folder\n")[1].split("\n");
  const said = list();
  for (const line of ["- 02-Notes/a.md: How saving works", "- 02-Notes/b.md: Second one", "- 02-Notes/same-name.md", "- 02-Notes/none.md", `- 02-Notes/long.md: ${"x".repeat(89)}\u2026`, "- 02-Notes/wide.md"]) assert.ok(said.includes(line), line);
  assert.equal(said.filter(line => /^- 03-Sessions\/[^:]*$/.test(line)).length, 1);
  // No kind pushes the others out, and what is left out is said.
  for (let i = 0; i < 100; i++) put(`04-Decisions/d${i}.md`, `# Decision about ${i}\n`), put(`02-Notes/n${i}.md`, `# Note about ${i}\n`);
  const full = list(), of = folder => full.filter(line => line.startsWith(`- ${folder}`)).length;
  assert.deepEqual([of("04-Decisions"), of("02-Notes"), of("03-Sessions"), full.at(-1)], [39, 40, 1, "127 more: find them with vault_search."]);
});

test("what another program saves meanwhile is not lost", async () => {
  const project = at("projects", "shared"), many = 40;
  mkdirSync(project, { recursive: true });
  await backend(async ask => {
    const file = join((await look(ask, project)).vault.path, "02-Notes", "both.md");
    mkdirSync(dirname(file), { recursive: true }), writeFileSync(file, "# Both\n");
    // It writes into the file, as many editors do, without Luma's lock. If Luma put a new file there in that very moment, it
    // writes again: what counts is what it had saved.
    const other = spawn(process.execPath, ["-e", `const fs = require("node:fs"), file = process.argv[1]; let n = 0;
      const step = () => { const had = fs.readFileSync(file, "utf8"); if (had) try { fs.writeFileSync(file, had + "other-" + n + ".\\n"); if (!fs.readFileSync(file, "utf8").includes("other-" + n + ".")) throw 0; if (++n === ${many}) return; } catch {} setTimeout(step, 7); }; step();`, file]);
    const ended = new Promise(done => other.on("exit", done));
    for (let i = 0; i < many; i++) {
      const done = await tool(ask, "vault_append", { project, path: "02-Notes/both.md", content: `mine-${i}.` });
      assert.ok(done.ok, done.error);
    }
    assert.equal(await ended, 0);
    const text = readFileSync(file, "utf8"), lost = Array.from({ length: many }, (_, i) => `other-${i}.`).filter(word => !text.includes(word));
    assert.deepEqual(lost, []);
  });
});

test("Sync all takes nothing out that another program puts into OMP's list of servers", async () => {
  const folder = at("user", ".omp", "agent"), file = join(folder, "mcp.json"), many = 40, all = () => JSON.parse(readFileSync(file, "utf8")).mcpServers;
  mkdirSync(folder, { recursive: true });
  await backend(async ask => {
    const sync = () => tool(ask, "ai_hub_sync_mcps", {});
    await tool(ask, "ai_hub_upsert_mcp", { id: "demo", transport: "stdio", command: "demo.exe", enabled: true });
    // Without a file it makes one, and one that is damaged stays as it is.
    assert.ok((await sync()).ok);
    assert.equal(all().demo.command, "demo.exe");
    writeFileSync(file, "{ broken");
    await sync();
    assert.equal(readFileSync(file, "utf8"), "{ broken");
    writeFileSync(file, JSON.stringify({ mcpServers: { mine: { command: "mine.exe" } } }));
    const other = spawn(process.execPath, ["-e", `const fs = require("node:fs"), file = process.argv[1]; let n = 0;
      const step = () => { try { const had = JSON.parse(fs.readFileSync(file, "utf8")); had.mcpServers["other-" + n] = { command: "x" }; fs.writeFileSync(file, JSON.stringify(had));
        if (!fs.readFileSync(file, "utf8").includes('"other-' + n + '"')) throw 0; if (++n === ${many}) return; } catch {} setTimeout(step, 7); }; step();`, file]);
    let runs = true;
    const ended = new Promise(done => other.on("exit", code => (runs = false, done(code))));
    while (runs) await sync();
    assert.equal(await ended, 0);
    const has = all();
    assert.deepEqual(["mine", ...Array.from({ length: many }, (_, i) => `other-${i}`)].filter(name => !has[name]), []);
    assert.ok((await sync()).ok && all().demo);
  });
  rmSync(folder, { recursive: true });
});

test("a server on the web gets its key, in a test and by Sync all, and only that one", async () => {
  const folder = at("user", ".omp", "agent"), seen = [];
  const web = createServer((req, res) => {
    seen.push(req.headers.authorization);
    let body = "";
    req.on("data", text => body += text).on("end", () => {
      const { id, method } = JSON.parse(body);
      if (req.url === "/key" && req.headers.authorization !== "Bearer abc") return res.writeHead(401).end();
      res.writeHead(id ? 200 : 202, { "content-type": "application/json" }).end(id ? JSON.stringify({ jsonrpc: "2.0", id, result: method === "initialize" ? { serverInfo: { name: "w" } } : { tools: [{ name: "one" }] } }) : "");
    });
  });
  await new Promise(done => web.listen(0, "127.0.0.1", done));
  const url = `http://127.0.0.1:${web.address().port}`;
  try {
    await backend(async ask => {
      await tool(ask, "ai_hub_upsert_mcp", { id: "keyed", transport: "http", url: `${url}/key`, secretEnvKeys: ["BEARER_TOKEN"], enabled: true });
      await tool(ask, "ai_hub_upsert_mcp", { id: "open", transport: "http", url: `${url}/open`, enabled: true });
      const tried = async id => (await tool(ask, "ai_hub_test_mcp", { id })).data.result;
      assert.equal((await tried("keyed")).status, "unknown");
      await tool(ask, "ai_hub_set_mcp_secret", { id: "keyed", key: "BEARER_TOKEN", value: "abc" });
      const had = await tried("keyed");
      assert.deepEqual([had.status, had.toolCount], ["online", 1]);
      seen.length = 0;
      assert.equal((await tried("open")).status, "online");
      assert.ok(seen.length && seen.every(key => key === undefined));
      assert.ok((await tool(ask, "ai_hub_sync_mcps", { ids: ["keyed", "open"] })).ok);
      const { keyed, open } = JSON.parse(readFileSync(join(folder, "mcp.json"), "utf8")).mcpServers;
      assert.deepEqual([keyed.headers, open.headers], [{ Authorization: "Bearer abc" }, undefined]);
    });
  } finally {
    web.close();
    rmSync(folder, { recursive: true, force: true });
  }
});

test("a change begins again if the document is another one by then, and gives up in the end", () => {
  const file = at("turn.md"), save = (text) => (writeFileSync(`${file}.tmp`, text), bridge.swap(`${file}.tmp`, file));
  writeFileSync(file, "a");
  let tries = 0;
  bridge.settled(() => {
    const had = bridge.textOf(file);
    // The look for keys reads it once more, and that is not what the change began with.
    if (!tries++) writeFileSync(file, "b"), bridge.textOf(file);
    save(`${had}+mine`);
  });
  assert.deepEqual([readFileSync(file, "utf8"), tries], ["b+mine", 2]);
  assert.throws(() => bridge.settled(() => { bridge.textOf(file), writeFileSync(file, String(tries++)), save("mine"); }), /^Error: Another program keeps changing this document, so nothing was changed\./);
  assert.ok(!existsSync(`${file}.tmp`) && readFileSync(file, "utf8") !== "mine");
  // Elsewhere it is not looked at.
  save("plain");
  assert.equal(readFileSync(file, "utf8"), "plain");
});
