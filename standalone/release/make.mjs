// Makes the zip of Luma for Windows: node standalone/release/make.mjs --words "a,b" [--again] [--trial]
//   --words  more words that must not be in it, such as the names of other projects
//   --again  packs what the last run built from this same commit, without building
//   --trial  goes on when something is wrong, and says so in the name of the zip
// Needs Node 24, Rust with the Build Tools, and Git. It works in standalone/window/target/pack and changes nothing else.

import { spawn, spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { cpSync, existsSync, mkdirSync, readFileSync, readdirSync, renameSync, rmSync, statSync, writeFileSync } from "node:fs";
import { homedir, hostname, userInfo } from "node:os";
import { basename, dirname, join, relative } from "node:path";
import { fileURLToPath } from "node:url";

const HERE = dirname(fileURLToPath(import.meta.url)), ROOT = join(HERE, "..", ".."), WINDOW = join(ROOT, "standalone", "window");
const TARGET = "x86_64-pc-windows-msvc", SYSTEM = join(process.env.SystemRoot, "System32");
const flag = name => process.argv.includes(name), after = name => flag(name) ? process.argv[process.argv.indexOf(name) + 1] ?? "" : "";
const WORK = join(WINDOW, "target", "pack"), PACK = join(WORK, "Luma"), BUILT = join(WORK, "built-from.txt"), UNCHECKED = join(WORK, "unchecked.zip");

let wrong = 0;
const say = text => console.log(text);
/** Something that must not be in a release. */
const no = text => {
  console.error(`WRONG: ${text}`);
  wrong++;
  if (!flag("--trial")) process.exit(1);
};
const run = (program, args, more = {}) => {
  const done = spawnSync(program, args, { cwd: WINDOW, encoding: "utf8", maxBuffer: 1 << 28, ...more });
  if (done.status !== 0) {
    console.error(`${program} ${args[0]} did not work. ${done.error ?? done.stderr ?? ""}`);
    process.exit(1);
  }
  return (done.stdout ?? "").trim();
};
const git = (...args) => run("git", args, { cwd: ROOT }), head = () => git("rev-parse", "HEAD");
const text = file => readFileSync(file, "utf8").replaceAll("\r\n", "\n");
/** The files of a folder, with those of its folders. */
const files = folder => readdirSync(folder, { recursive: true }).map(name => join(folder, name)).filter(file => statSync(file).isFile());

const version = /^version = "(.+)"/m.exec(text(join(WINDOW, "Cargo.toml")))[1];

function build() {
  // The flags are for the program alone, not for what helps to build it, because the target is named. Of two places the last that fits counts.
  const flags = [`--remap-path-prefix=${homedir()}=~`, `--remap-path-prefix=${ROOT}=luma`, "-Ctarget-feature=+crt-static"].join("\x1f");
  const c = "/DNDEBUG", from = head();
  const env = { ...process.env, CARGO_TARGET_DIR: WORK, CARGO_ENCODED_RUSTFLAGS: flags, [`CFLAGS_${TARGET.replaceAll("-", "_")}`]: c, [`CXXFLAGS_${TARGET.replaceAll("-", "_")}`]: c };
  rmSync(BUILT, { force: true });
  run("cargo", ["build", "--release", "--locked", "--target", TARGET], { env, stdio: "inherit" });
  if (head() !== from || git("status", "--porcelain")) no("The folder changed while it was built, so nobody knows what is in the programs. Build in a folder where nobody works.");
  writeFileSync(BUILT, from);
}

/** The license texts of every library that is linked into the window. */
function licenses() {
  const meta = JSON.parse(run("cargo", ["metadata", "--format-version", "1", "--locked", "--offline", "--filter-platform", TARGET]));
  const packages = new Map(meta.packages.map(p => [p.id, p])), nodes = new Map(meta.resolve.nodes.map(n => [n.id, n]));
  const linked = new Set(), next = [meta.resolve.root];
  while (next.length) {
    const id = next.pop();
    if (linked.has(id)) continue;
    linked.add(id);
    next.push(...nodes.get(id).deps.filter(d => d.dep_kinds.some(k => k.kind === null)).map(d => d.pkg));
  }
  linked.delete(meta.resolve.root);
  const named = f => /^(licen[cs]e|copying|notice|copyright|unlicense)/i.test(basename(f)) && !f.endsWith(".rs");
  const texts = new Map(), bare = [], source = [];
  let apache = "";
  for (const p of [...linked].map(id => packages.get(id)).sort((a, b) => a.name.localeCompare(b.name))) {
    const who = `${p.name} ${p.version}`, license = p.license ?? "";
    // With a choice, one without GPL has to be among them.
    if (!license || license.split(/ OR |\//).every(one => /GPL|SSPL|BUSL/.test(one))) no(`${who} has the license "${license}".`);
    // These ask that people are told where the source is.
    if (/MPL|EPL|CDDL/.test(license)) source.push(`${who} (${license}): ${p.repository ?? `https://crates.io/crates/${p.name}/${p.version}`}`);
    const folder = dirname(p.manifest_path), src = join(folder, "src");
    let found = readdirSync(folder).filter(f => named(f) && statSync(join(folder, f)).isFile()).map(f => join(folder, f));
    apache ||= found.filter(f => /apache/i.test(basename(f))).map(text).find(t => t.includes("END OF TERMS AND CONDITIONS")) ?? "";
    // Of a choice, MIT is taken: its text has the names in it.
    if (/\bMIT\b/.test(license) && !license.includes(" AND ") && found.some(f => /mit/i.test(basename(f)))) found = found.filter(f => !/apache|unlicense|zlib|bsd/i.test(basename(f)));
    // One without a text of its own, or with only that of its pictures.
    if (!found.some(f => !/lucide/i.test(basename(f)))) bare.push(`${who} (${license}), by ${p.authors.map(a => a.replace(/ *<.*>/, "")).join(", ") || `the authors of ${p.repository}`}`);
    // What somebody else wrote and the library took in.
    if (existsSync(src)) found.push(...files(src).filter(named));
    for (const f of found) {
      const said = text(f).trim(), key = said.replace(/\s+/g, " ");
      texts.set(key, { said, of: [...new Set([...(texts.get(key)?.of ?? []), who])] });
    }
  }
  if (!apache) no("No text of the Apache license was found.");
  const line = "=".repeat(80), part = (title, said) => `${line}\n${title}\n${line}\n\n${said}\n\n`;
  const mit = text(join(ROOT, "LICENSE")).split("\n\n").slice(2).join("\n\n").trim();
  const all = [...texts.values()].map(t => part(t.of.join(", "), t.said));
  if (source.length) all.unshift(part("Where the source of these is, as their licenses ask", source.join("\n")));
  all.push(part("Libraries without a text of their own. The words of their licenses follow.", bare.join("\n")), part("MIT License", mit), part("Apache License 2.0", apache.trim()));
  say(`${linked.size} libraries, ${texts.size} license texts, ${bare.length} libraries without one, ${source.length} with the place of its source`);
  return part("What is in Luma.exe, beside Luma itself", "Rust's own library is in rust-library.html, and what is in the folder core is in core.txt.") + all.join("");
}

/** Lays everything out as it will be in the zip. Says which commit it is. */
function pack() {
  const from = existsSync(BUILT) ? text(BUILT).trim() : "";
  if (from !== head()) no(`The programs were built from ${from || "nobody knows what"}, and this is ${head()}. Leave out --again.`);
  rmSync(PACK, { recursive: true, force: true });
  mkdirSync(join(PACK, "licenses"), { recursive: true });
  cpSync(join(WORK, TARGET, "release", "Luma.exe"), join(PACK, "Luma.exe"));
  for (const name of git("ls-files", "core").split("\n")) cpSync(join(ROOT, name), join(PACK, name));
  const windows = said => said.replaceAll("\r\n", "\n").replaceAll("\n", "\r\n");
  const made = `made on ${new Date().toISOString().slice(0, 10)} from ${from.slice(0, 10)}`;
  writeFileSync(join(PACK, "START.txt"), windows(text(join(HERE, "START.txt")).replaceAll("{version}", version).replace("{made}", made)));
  writeFileSync(join(PACK, "LICENSE.txt"), windows(text(join(ROOT, "LICENSE"))));
  writeFileSync(join(PACK, "licenses", "libraries.txt"), windows(licenses()));
  writeFileSync(join(PACK, "licenses", "core.txt"), windows(text(join(HERE, "core-licenses.txt"))));
  cpSync(join(run("rustc", ["--print", "sysroot"]), "share", "doc", "rust", "COPYRIGHT-library.html"), join(PACK, "licenses", "rust-library.html"));
  return from;
}

/** Looks for what tells of this PC and its person. The words come from the PC, so that none of them stands here. */
function look() {
  // The name that stands in the license is meant to be seen.
  const name = git("config", "--default", "", "user.name"), named = name && text(join(ROOT, "LICENSE")).includes(name);
  const own = [userInfo().username, homedir(), hostname(), named ? "" : name, git("config", "--default", "", "user.email")];
  // Where this folder is below the person's, for the build may have put a "~" in the place of theirs.
  const below = relative(homedir(), ROOT);
  own.push(...["\\", "\\\\", "/"].map(stroke => below.replaceAll("\\", stroke)));
  for (const url of git("remote", "-v").split("\n").map(l => l.split(/\s+/)[1] ?? "")) {
    const [, host, owner] = /^(?:\w+:\/\/)?(?:[^@/]+@)?([^:/]+)(?::\d+)?[:/]([^/]+)\//.exec(url) ?? [];
    // The original is on GitHub, and its author is named.
    if (host && host !== "github.com") own.push(host, owner);
  }
  const clean = words => [...new Set(words.map(w => w.trim().toLowerCase()).filter(w => w.length > 2))];
  const more = clean(after("--words").split(",")), mine = clean(own), all = clean([...mine, ...more]);
  const shapes = [/\b192\.168\.\d{1,3}\.\d{1,3}\b/g, /\b172\.(?:1[6-9]|2\d|3[01])\.\d{1,3}\.\d{1,3}\b/g, /[a-z]:[\\/]+users[\\/]+[^\\/"'`\s<>|]+/g, /[\w.+-]+@(?!example\.)[\w-]+\.(?:com|net|org|io|dev)\b/g];
  for (const file of files(PACK)) {
    const bytes = readFileSync(file).toString("latin1").toLowerCase(), name = file.slice(PACK.length + 1);
    // Somebody else's license may well have a word in it that is also the name of a project.
    const theirs = name.startsWith("licenses");
    for (const word of theirs ? mine : all) {
      const times = [word, Buffer.from(word, "utf16le").toString("latin1")].map(w => bytes.split(w).length - 1).reduce((a, b) => a + b);
      if (times) no(`${name} has "${word}" in it, ${times} times.`);
    }
    // Names and addresses of the authors belong into the license texts.
    if (!theirs) for (const shape of shapes) {
      // Docker has this address on every PC.
      const found = [...new Set(bytes.match(shape) ?? [])].filter(f => !/^172\.17\.0\.1$/.test(f));
      if (found.length) (shape === shapes[0] || shape === shapes[1] ? no : say)(`${name} has ${found.slice(0, 6).join(", ")} in it.`);
    }
    if (name.endsWith(".exe")) {
      const needs = [...new Set(bytes.match(/\b(?:vcruntime|msvcp|concrt|ucrtbased)[\w-]*\.dll/g) ?? [])];
      if (needs.length) no(`${name} needs ${needs.join(", ")}, which Windows does not bring.`);
      if (bytes.includes("gpui_kit_driver")) no(`${name} lets a script click in it. That is the build for tests.`);
    }
  }
  say(`Looked in ${files(PACK).length} files for ${mine.length} words of this PC and ${more.length} of --words`);
  if (!more.length) no("Nobody looked for the names of other projects. Name them with --words.");
}

/** Starts the program out of the zip as a PC would that has only Windows and Node, in a home of its own. */
async function start(zip) {
  const before = wrong, at = join(WORK, "try"), home = join(at, "home"), own = join(home, ".luma");
  rmSync(at, { recursive: true, force: true });
  for (const folder of ["work", ".luma", "AppData\\Local\\Temp", "AppData\\Roaming", "Program Files"]) mkdirSync(join(home, folder), { recursive: true });
  run(join(SYSTEM, "tar.exe"), ["-x", "-f", zip, "-C", at]);
  writeFileSync(join(own, "window.json"), JSON.stringify({ project: join(home, "work"), projects: [join(home, "work")], notices: "off" }));
  const env = Object.fromEntries(["SystemRoot", "windir", "SystemDrive", "ComSpec", "PATHEXT", "OS", "NUMBER_OF_PROCESSORS", "PROCESSOR_ARCHITECTURE", "COMPUTERNAME", "USERNAME", "ProgramData"].map(k => [k, process.env[k] ?? ""]));
  Object.assign(env, { USERPROFILE: home, HOME: home, LOCALAPPDATA: join(home, "AppData\\Local"), APPDATA: join(home, "AppData\\Roaming"), TEMP: join(home, "AppData\\Local\\Temp"), TMP: join(home, "AppData\\Local\\Temp"), ProgramFiles: join(home, "Program Files") });
  // Nothing goes out.
  Object.assign(env, { Path: [SYSTEM, process.env.SystemRoot, dirname(process.execPath)].join(";"), HTTPS_PROXY: "http://127.0.0.1:9", HTTP_PROXY: "http://127.0.0.1:9", NO_PROXY: "127.0.0.1,localhost" });
  // Next to the clock, without a window in the way.
  const luma = spawn(join(at, "Luma", "Luma.exe"), ["--quiet"], { env, cwd: at, stdio: "ignore" });
  const read = name => existsSync(join(own, name)) ? text(join(own, name)) : "";
  const signs = { "the core answers": () => read("backend.log").includes("RPC ready"), "the history is open": () => existsSync(join(own, "history.db")) && !read("history.log").includes("Error"), "the agents' script is there": () => existsSync(join(own, "core\\skills\\luma\\scripts\\run-worker.mjs")) };
  const missing = () => Object.keys(signs).filter(name => !signs[name]());
  const end = Date.now() + 30000;
  while (Date.now() < end && luma.exitCode === null && missing().length) await new Promise(done => setTimeout(done, 200));
  // What stops soon after the start is no start.
  await new Promise(done => setTimeout(done, 3000));
  const ended = luma.exitCode, left = missing();
  // This one and what it started, before anything is said, for that may end the script.
  if (ended === null) spawnSync(join(SYSTEM, "taskkill.exe"), ["/PID", String(luma.pid), "/T", "/F"]);
  else no(`Luma ended by itself with ${ended}.`);
  for (const name of left) no(`After the start this is not so: ${name}. See ${own}.`);
  if (wrong === before) say(`It started out of the zip with Node ${process.version}, and its core and history answered`);
}

// No zip of an earlier run may be taken for one of this run.
for (const old of existsSync(WORK) ? readdirSync(WORK) : []) if (/\.zip(\.sha256\.txt)?$/.test(old)) rmSync(join(WORK, old));
process.on("exit", () => rmSync(UNCHECKED, { force: true }));
if (!process.version.startsWith("v24.")) no(`This is Node ${process.version}. The guide has people install 24, so it is tried with 24.`);
if (git("status", "--porcelain")) no("There are changes that are not committed.");
if (!flag("--again")) build();
const from = pack();
look();
run(join(SYSTEM, "tar.exe"), ["-a", "-c", "-f", UNCHECKED, "-C", WORK, "Luma"]);
await start(UNCHECKED);
const zip = join(WORK, `Luma-${version}${flag("--trial") ? "-TRIAL" : ""}.zip`);
renameSync(UNCHECKED, zip);
const sum = createHash("sha256").update(readFileSync(zip)).digest("hex").toUpperCase();
writeFileSync(`${zip}.sha256.txt`, `${sum}\r\n`);
say(`${wrong ? `NOT FOR A RELEASE, ${wrong} things are wrong\n` : ""}${zip}\n${(statSync(zip).size / 1e6).toFixed(1)} MB, SHA-256 ${sum}`);
if (!wrong) say(`Its tag: git tag -a window-v${version} ${from} -m "Luma for Windows ${version}"`);
process.exitCode = wrong ? 1 : 0;
