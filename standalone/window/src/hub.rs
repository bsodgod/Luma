//! Luma's own backend: finds it, starts it, and the parts of its state the pages read.

use crate::apikeys::{self, Keys, One};
use crate::link::{CREATE_NO_WINDOW, Job, Link};
use crate::{disasm, keep, notes, settings, swarm, usage};
use futures::channel::mpsc;
use serde::{Deserialize, Deserializer};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsStr;
use std::io::{Read, Write as _};
use std::path::{Path, PathBuf};
use std::os::windows::process::CommandExt as _;
use std::process::{Child, Command, Output, Stdio};
use std::sync::{Arc, Mutex};
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant, SystemTime};

pub const SCRIPT: &str = "core/mcp-app/dist/hub-rpc.mjs";

fn var(name: &str) -> Option<PathBuf> {
    std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from)
}

/// How long it holds that a program gave no answer. All who wait for it at once share one try.
const FAILED: Duration = Duration::from_secs(5);

/// What a program said, for as long as a file has the same time.
struct Asked<T> {
    file: Option<SystemTime>,
    said: Result<T, String>,
    at: Instant,
}

/// What it said last, if that still holds, or else what it says now.
fn once<T>(known: &mut Option<Asked<T>>, file: Option<SystemTime>, ask: impl FnOnce() -> Result<T, String>) -> &Result<T, String> {
    let last = known.take().filter(|k| k.file == file && (k.said.is_ok() || k.at.elapsed() < FAILED));
    &known.insert(last.unwrap_or_else(|| Asked { file, said: ask(), at: Instant::now() })).said
}

fn on_path(name: &str) -> Option<PathBuf> {
    std::env::split_paths(&var("PATH")?).map(|folder| folder.join(name)).find(|p| p.is_file())
}

/// Where the window keeps its own few files.
pub fn home() -> PathBuf {
    var("LUMA_WINDOW_HOME").unwrap_or_else(|| user().join(".luma"))
}

pub fn omp() -> Option<PathBuf> {
    let places = [
        var("OMP_BIN"),
        var("LOCALAPPDATA").map(|p| p.join("omp\\omp.exe")),
        var("USERPROFILE").map(|p| p.join(".omp\\bin\\omp.exe")),
    ];
    places.into_iter().flatten().find(|p| p.is_file()).or_else(|| on_path("omp.exe"))
}

/// The folder of the person's IDA: the one IDA itself was set to, else the newest. The backend takes the oldest.
pub fn ida() -> Option<PathBuf> {
    let own = var("IDAUSR").and_then(|p| std::env::split_paths(&p).next()).or_else(|| Some(var("APPDATA")?.join("Hex-Rays\\IDA Pro")))?;
    let set = read(own.join("ida-config.json"))["Paths"]["ida-install-dir"].as_str().map(PathBuf::from);
    let found = std::fs::read_dir(var("ProgramFiles")?).into_iter().flatten().flatten().map(|entry| entry.path());
    let newest = found.filter(|p| is_ida(p)).max_by_key(|p| version(&p.to_string_lossy()));
    var("IDADIR").into_iter().chain(set).find(|p| is_ida(p)).or(newest)
}

fn is_ida(folder: &Path) -> bool {
    ["ida.exe", "ida64.exe"].iter().any(|name| folder.join(name).is_file())
}

/// The numbers of the last word: 9 and 5 in `IDA Professional 9.5`.
fn version(name: &str) -> Vec<u32> {
    name.rsplit(' ').next().unwrap_or_default().split('.').map_while(|n| n.parse().ok()).collect()
}

/// The Node that runs Luma's scripts: the first one that can. The error tells the person what to do.
pub fn node() -> Result<PathBuf, String> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    choose(nodes(var("AI_ORCHESTRATOR_NODE"), &path, var("ProgramFiles")).into_iter().filter(|p| p.is_file()), says)
}

/// Where a Node may be, the one the person named first.
fn nodes(own: Option<PathBuf>, path: &OsStr, programs: Option<PathBuf>) -> Vec<PathBuf> {
    // A folder without a drive would mean one of the project.
    let path = std::env::split_paths(path).filter(|folder| folder.is_absolute()).map(|folder| folder.join("node.exe"));
    own.into_iter().chain(path).chain(programs.map(|p| p.join("nodejs\\node.exe"))).collect()
}

fn choose(all: impl Iterator<Item = PathBuf>, version: impl Fn(&Path) -> Result<String, String>) -> Result<PathBuf, String> {
    let mut wrong = None;
    for node in all {
        let folder = node.parent().unwrap_or(&node).display().to_string();
        let why = match version(&node) {
            Ok(version) if fits(&version) => return Ok(node),
            Ok(version) => format!("Node.js {version} in {folder} is too old. Install version 24 as START.txt in the Luma folder says, or from nodejs.org, then press Start again."),
            Err(_) => format!("Node.js in {folder} does not answer. Press Start again."),
        };
        wrong.get_or_insert(why);
    }
    Err(wrong.unwrap_or_else(|| "Node.js is missing. Install version 24 as START.txt in the Luma folder says, or from nodejs.org, then press Start again.".into()))
}

/// Whether a Node of this version, such as "v24.1.0", has what the history needs: `node:sqlite` with its search, which 22.13 lacks.
fn fits(version: &str) -> bool {
    version.trim_start_matches('v').split('.').next().and_then(|n| n.parse::<u32>().ok()).is_some_and(|major| major >= 24)
}

/// The version a Node says it is.
fn says(node: &Path) -> Result<String, String> {
    static KNOWN: Mutex<BTreeMap<PathBuf, Option<Asked<String>>>> = Mutex::new(BTreeMap::new());
    let time = node.metadata().and_then(|m| m.modified()).ok();
    let mut known = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    let ask = || {
        let mut command = Command::new(node);
        command.arg("--version").creation_flags(CREATE_NO_WINDOW);
        let said = finish(command, Duration::from_secs(5)).map_err(|e| e.to_string())?;
        let version = String::from_utf8_lossy(&said.stdout).trim().to_string();
        if version.starts_with('v') { Ok(version) } else { Err("It is no Node.js.".into()) }
    };
    once(known.entry(node.into()).or_default(), time, ask).clone()
}

/// The folder that holds Luma's `core`: this program sits in it, or somewhere below it.
fn root() -> Option<PathBuf> {
    let own = std::env::current_exe().ok()?;
    var("LUMA_ROOT").into_iter().chain(own.ancestors().skip(1).map(Path::to_path_buf)).find(|p| p.join(SCRIPT).is_file())
}

/// What the backend and the chats need from Luma's `core`, and what the window calls it.
const BACKEND: [(&str, &str); 6] = [
    ("mcp-app/dist/hub-rpc.mjs", "mcp-app/dist/hub-rpc.mjs"),
    ("mcp-app/dist/server.mjs", "mcp-app/dist/server.mjs"),
    ("mcp-app/dist/omp-bridge.mjs", "mcp-app/dist/omp-bridge.luma.mjs"),
    ("skills/luma/scripts/run-swarm.mjs", "skills/luma/scripts/run-swarm.mjs"),
    ("skills/luma/scripts/run-worker.mjs", "skills/luma/scripts/run-worker.mjs"),
    ("omp-extension/luma.mjs", "omp-extension/luma.mjs"),
];

/// The script that runs an agent of "+ Run agent". It is the original's but for a few lines: the original starts OMP without
/// what protects the person in a chat, and has another model take over what one refused.
const WORKER: &str = "skills/luma/scripts/run-worker.mjs";

/// Its text with those lines, which `worker.json` has in pairs: the original's, and what takes its place. None if one of
/// them is not in it exactly once.
fn worker_of(original: &str) -> Option<String> {
    let pairs: Vec<(String, String)> = serde_json::from_str(include_str!("worker.json")).ok()?;
    pairs.iter().try_fold(original.to_string(), |text, (old, new)| (text.matches(old).count() == 1).then(|| text.replace(old, new)))
}

/// Where the script finds what an agent that may do this gets along.
pub fn worker(may: &str) -> PathBuf {
    home().join("core").join(WORKER).with_file_name(format!("{may}.json"))
}

/// What the window puts right in Luma's scripts: a text that stands there once, and what stands there instead.
#[derive(Deserialize)]
struct Repair {
    files: Vec<String>,
    old: String,
    new: String,
}

/// One of Luma's scripts with the repairs of the window. If one of them does not fit, another Luma came with it, whose
/// script is then used as it came.
fn repaired(name: &str, script: Vec<u8>) -> Vec<u8> {
    let repairs: Vec<Repair> = serde_json::from_str(include_str!("repairs.json")).unwrap_or_default();
    let repairs: Vec<_> = repairs.iter().filter(|r| r.files.iter().any(|f| f == name)).collect();
    let Some(text) = std::str::from_utf8(&script).ok().filter(|_| !repairs.is_empty()) else { return script };
    let mended = repairs.iter().try_fold(text.replace("\r\n", "\n"), |text, r| {
        (text.matches(&r.old).count() == 1).then(|| text.replace(&r.old, &r.new))
    });
    mended.map_or(script, String::into_bytes)
}

/// Writes a file unless it already says that.
pub fn put(to: &Path, new: &[u8]) -> std::io::Result<()> {
    if std::fs::read(to).is_ok_and(|old| old == new) {
        return Ok(());
    }
    std::fs::create_dir_all(to.parent().unwrap_or(to))?;
    keep::write(to, new)
}

/// The OMP package every chat gets: the agents Luma's routes make, its rules, and the Vault's tools.
/// The backend writes the agents and `config.yml` into it, by way of `omp-bridge.mjs`.
pub fn package() -> PathBuf {
    home().join("omp").join(".omp").join("agent")
}

/// The person's own folder on this computer.
pub fn user() -> PathBuf {
    var("USERPROFILE").unwrap_or_default()
}

/// The person's own OMP folder, with their settings, skills, commands and MCP servers.
pub fn agent() -> PathBuf {
    let root = user().join(var("PI_CONFIG_DIR").unwrap_or_else(|| ".omp".into()));
    match std::env::var_os("OMP_PROFILE").or_else(|| std::env::var_os("PI_PROFILE")).filter(|name| !name.is_empty() && name != "default") {
        Some(profile) => root.join("profiles").join(profile).join("agent"),
        None => var("PI_CODING_AGENT_DIR").unwrap_or_else(|| root.join("agent")),
    }
}

/// What the person switched off in OMP. None of it may come back when a chat switches off more, so without an answer
/// no chat starts.
pub fn switched_off(omp: &Path) -> Result<Vec<Value>, String> {
    Ok(setting(omp, "disabledProviders")?.as_array().cloned().unwrap_or_default())
}

/// When the person's settings of OMP were last changed.
pub fn settings_at() -> Option<SystemTime> {
    ["config.yml", "config.yaml"].iter().filter_map(|name| agent().join(name).metadata().ok()?.modified().ok()).max()
}

/// One of the person's own settings of OMP; null if they have not set it. OMP takes a moment to say it, so it is only
/// asked again after the settings changed.
pub fn setting(omp: &Path, name: &str) -> Result<Value, String> {
    static KNOWN: Mutex<Option<Asked<Value>>> = Mutex::new(None);
    let saved = settings_at();
    // OMP puts settings that it cannot read aside and goes on without them, and may have done so before it is asked here.
    if saved.is_none() && let Some(aside) = set_aside(&agent()) {
        let name = aside.rsplit_once(".broken-").map_or("", |(name, _)| name);
        return Err(format!("OMP could not read your settings, so it renamed them to {}. Correct that file and name it {name} again, or delete it to go on with OMP's standard settings.", agent().join(&aside).display()));
    }
    let mut known = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    once(&mut known, saved, || settings(omp)).as_ref().map(|all| all[name]["value"].clone()).map_err(String::clone)
}

fn settings(omp: &Path) -> Result<Value, String> {
    std::fs::create_dir_all(home()).map_err(|e| format!("{} cannot be made: {e}", home().display()))?;
    let mut command = Command::new(omp);
    // The whole list, with what is only switched off in one folder. Asked for this one value, OMP leaves that out.
    command.args(["config", "list", "--scope", "global", "--json"]).current_dir(home()).creation_flags(CREATE_NO_WINDOW);
    let said = finish(command, Duration::from_secs(10)).map_err(|e| format!("OMP did not say what is switched off in its settings: {e}"))?;
    if !said.status.success() {
        let why = String::from_utf8_lossy(&said.stderr);
        let why = why.lines().find(|l| l.starts_with("error:")).unwrap_or(why.trim());
        return Err(format!("OMP cannot read its settings. {}", why.trim_start_matches("error:").trim()));
    }
    json(&said.stdout).map_err(|e| format!("OMP's settings cannot be read: {e}"))
}

/// The newest settings file that OMP put aside. Their names end with the time.
fn set_aside(agent: &Path) -> Option<String> {
    let names = std::fs::read_dir(agent).ok()?.flatten().map(|file| file.file_name().to_string_lossy().into_owned());
    names.filter(|name| ["config.yml.broken-", "config.yaml.broken-"].iter().any(|start| name.starts_with(start))).max_by_key(|name| name.rsplit_once(".broken-").map(|(_, at)| at.to_string()))
}

/// Runs a program to its end, but no longer than this.
pub fn finish(mut command: Command, most: Duration) -> std::io::Result<Output> {
    wait(command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?, most)
}

/// The same for one that must not outlive Luma, and that starts nothing which has to stay.
pub fn finish_tied(mut command: Command, most: Duration) -> std::io::Result<Output> {
    let child = command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
    let _tied = Job::around(&child);
    wait(child, most)
}

/// The same for one that reads something short first.
pub fn finish_fed(mut command: Command, told: &[u8], most: Duration) -> std::io::Result<Output> {
    let mut child = command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
    let _tied = Job::around(&child);
    let (mut into, told) = (child.stdin.take().unwrap(), told.to_vec());
    // It may end without reading all of it, and its own answer says why.
    std::thread::spawn(move || into.write_all(&told));
    wait(child, most)
}

fn wait(mut child: Child, most: Duration) -> std::io::Result<Output> {
    let read = |mut from: Box<dyn Read + Send>| {
        let (send, all) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut bytes = vec![];
            let _ = from.read_to_end(&mut bytes);
            send.send(bytes)
        });
        all
    };
    let (out, err) = (read(Box::new(child.stdout.take().unwrap())), read(Box::new(child.stderr.take().unwrap())));
    let end = Instant::now() + most;
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if Instant::now() > end {
            let _ = child.kill();
            return Err(std::io::Error::other(format!("no answer in {} seconds", most.as_secs())));
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    let rest = |all: Receiver<Vec<u8>>| all.recv_timeout(Duration::from_secs(1)).unwrap_or_default();
    Ok(Output { status, stdout: rest(out), stderr: rest(err) })
}

/// Brings the window's own copy of the backend up to date and says where it is.
/// Unchanged it would write rules, a skill, agents and an MCP entry into OMP's folder. This copy leaves that folder alone.
fn stage(core: &Path) -> std::io::Result<PathBuf> {
    let own = home().join("core");
    put(&own.join("plugin.json"), br#"{ "name": "luma-window" }"#)?;
    // First, so that the backend never runs with the original in its place.
    put(&own.join("mcp-app/dist/omp-bridge.mjs"), include_bytes!("omp-bridge.mjs"))?;
    put(&own.join("mcp-app/dist/secrets.mjs"), include_bytes!("secrets.mjs"))?;
    put(&own.join("mcp-app/dist/vaultkit.mjs"), include_bytes!("vaultkit.mjs"))?;
    put(&own.join(WORKER).with_file_name("worker.mjs"), include_bytes!("worker.mjs"))?;
    for (from, to) in BACKEND {
        let script = std::fs::read(core.join(from))?;
        let text = if to == WORKER { worker_of(&String::from_utf8_lossy(&script)).map(String::into_bytes) } else { Some(repaired(from, script)) };
        match text {
            Some(text) => put(&own.join(to), &text)?,
            // Rather no such agent than one without protection. The backend then says that the script is missing.
            None => drop(std::fs::remove_file(own.join(to))),
        }
    }
    put(&package().join("rules/luma.md"), include_bytes!("rules.md"))?;
    Ok(own.join(BACKEND[0].1))
}

/// What a JSON file holds; null if there is none.
fn read(file: PathBuf) -> Value {
    std::fs::read(file).ok().and_then(|text| json(&text).ok()).unwrap_or_default()
}

/// What Windows answers when another program has the file, or a part of it, for itself.
const IN_USE: [i32; 2] = [32, 33];

/// The same for a file that nothing may go on without. One that cannot be read now, or only by half, is not the same as none.
/// The error says what to do about it.
fn read_whole(file: &Path) -> Result<Value, String> {
    let mut why = String::new();
    // Another program, such as a virus scanner, may hold it for a moment.
    for wait in [0, 100, 100] {
        std::thread::sleep(std::time::Duration::from_millis(wait));
        why = match std::fs::read(file) {
            Ok(text) => match json(&text) {
                Ok(all) if all.is_object() => return Ok(all),
                _ => "it is damaged. Put a good copy in its place, or move it away".into(),
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Value::Null),
            Err(error) if error.raw_os_error().is_some_and(|code| IN_USE.contains(&code)) => "another program is using it. Try again in a moment".into(),
            Err(error) => format!("{error}. Try again in a moment"),
        };
    }
    Err(format!("{}: {why}", file.display()))
}

/// Some editors put a mark in front of the text, which Luma's backend and OMP both skip.
pub fn json(text: &[u8]) -> serde_json::Result<Value> {
    serde_json::from_slice(text.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(text))
}

/// The MCP servers of the MCPs page that are on, the way OMP wants them. OMP starts the ones in its own file by itself.
/// They start in Luma's folder. In the project, OMP would take the project's own `npx.exe` for `npx`, and npx its packages.
fn servers(config: &Value, secrets: &Value, known: &Value) -> Map<String, Value> {
    let mut out = Map::new();
    for (id, mcp) in config["mcps"].as_object().into_iter().flatten() {
        if mcp["enabled"] != true || mcp["syncTargets"]["omp"] == false || known["mcpServers"].get(id).is_some() {
            continue;
        }
        let secret = |key: &str| secrets["tokens"][format!("mcp:{id}:{key}")].as_str().filter(|s| !s.is_empty());
        let one = if mcp["transport"] == "http" {
            let mut one = json!({ "url": mcp["url"] });
            // The backend does the same for a test and for Sync all, see `repairs.json`.
            if let Some(key) = secret("BEARER_TOKEN") {
                one["headers"] = json!({ "Authorization": format!("Bearer {key}") });
            }
            one
        } else {
            let mut env = mcp["env"].as_object().cloned().unwrap_or_default();
            env.extend(mcp["secretEnvKeys"].as_array().into_iter().flatten().filter_map(|key| Some((key.as_str()?.to_string(), secret(key.as_str()?)?.into()))));
            json!({ "command": mcp["command"], "args": mcp["args"], "env": env, "cwd": home() })
        };
        // One that still waits for a folder or a name would only fail.
        let args: Vec<_> = one["args"].as_array().into_iter().flatten().filter_map(|arg| arg.as_str().map(String::from)).collect();
        if (one["url"].is_string() || one["command"].is_string()) && crate::mcps::catalog::blank(&args).is_none() {
            out.insert(id.clone(), one);
        }
    }
    out
}

/// Where Luma keeps its settings, routes and runs.
pub fn data() -> PathBuf {
    var("AI_ORCHESTRATOR_HOME").unwrap_or_else(|| user().join(".ai-orchestrator"))
}

/// Whether Luma never ran for this person, so that nobody chose its routes.
pub fn untouched() -> bool {
    !data().join("config.json").exists()
}

/// Tells the chats that start from now on the person's rules, and which MCP servers there are: Luma's Vault, and those
/// of the MCPs page. The error is made for the person to read.
pub fn give_servers(node: &Path) -> Result<(), String> {
    give_to(&data(), &package(), node)
}

/// The same for the chats that are open: `guard.mjs` looks at the list before each message. Nothing happens if neither the
/// settings nor the keys were written since the last time. A new chat says what is wrong with them, so this one does not.
pub fn pass_on_servers() {
    static LAST: Mutex<Vec<Option<std::time::SystemTime>>> = Mutex::new(Vec::new());
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    let now: Vec<_> = [data().join("config.json"), data().join("secrets.json"), agent().join("mcp.json")].iter().map(|file| std::fs::metadata(file).and_then(|about| about.modified()).ok()).collect();
    if *last != now && node().and_then(|node| give_servers(&node)).is_ok() {
        *last = now;
    }
}

/// Has every chat that is open stop its MCP servers and start them again, with its next message.
pub fn restart_servers() -> std::io::Result<()> {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    put(&package().join("mcp-again"), now.as_millis().to_string().as_bytes())
}

fn give_to(data: &Path, package: &Path, node: &Path) -> Result<(), String> {
    // Both before anything is written. Without them a chat would start without the person's notes and servers, and not say so.
    let whole = |name: &str| read_whole(&data.join(name)).map_err(|why| format!("Your notes and MCP servers could not be read, so no chat starts without them. {why}."));
    let (config, secrets) = (whole("config.json")?, whole("secrets.json")?);
    lay_down(&config, &secrets, package, node).map_err(|e| format!("The list of MCP servers cannot be written: {e}"))
}

fn lay_down(config: &Value, secrets: &Value, package: &Path, node: &Path) -> std::io::Result<()> {
    let rules = package.join("rules");
    // OMP takes one rule of each name, and the person may have a `notes.md` too.
    let _ = std::fs::remove_file(rules.join("notes.md"));
    let (file, said) = (rules.join("luma-notes.md"), notes(config));
    if said.is_empty() {
        let _ = std::fs::remove_file(file);
    } else {
        put(&file, said.as_bytes())?;
    }
    let mut all = servers(config, secrets, &read(agent().join("mcp.json")));
    // This one starts in the project, because that is how it knows whose Vault to show.
    let mut vault = json!({ "command": node, "args": [home().join("core/mcp-app/dist/server.mjs"), "--vault-only"] });
    if let Some(own) = var("AI_ORCHESTRATOR_HOME") {
        vault["env"] = json!({ "AI_ORCHESTRATOR_HOME": own });
    }
    for (name, server) in crate::market::servers::given() {
        // One that the person added themselves keeps its name.
        all.entry(name).or_insert(server);
    }
    all.insert("luma".into(), vault);
    put(&package.join(".mcp.json"), json!({ "mcpServers": all }).to_string().as_bytes())
}

/// What a chat is told before a note that is for one kind of task.
pub fn only(scope: &str) -> String {
    if matches!(scope, "" | "global") { String::new() } else { format!("Only for this kind of task: {scope}.\n\n") }
}

/// The person's notes, as a rule every chat starts with: those for everything first, then those for one kind of task.
fn notes(config: &Value) -> String {
    let text = |note: &Value, key: &str| note[key].as_str().unwrap_or_default().trim().to_string();
    let mut out = String::new();
    for global in [true, false] {
        for note in config["notes"].as_array().into_iter().flatten().filter(|n| n["enabled"] != false) {
            let (title, content, scope) = (text(note, "title"), text(note, "content"), text(note, "scope"));
            let only = only(&scope);
            if content.is_empty() || only.is_empty() != global {
                continue;
            }
            let block = format!("\n\n### {}\n{only}{content}", if title.is_empty() { text(note, "id") } else { title });
            if out.encode_utf16().count() + block.encode_utf16().count() > 24_000 {
                break;
            }
            out += &block;
        }
    }
    if out.is_empty() { out } else { format!("---\ndescription: The person's own rules\nalwaysApply: true\n---\n\n# The person's notes\n\nAlways follow these rules of the person's.{out}\n") }
}

/// How many notes, Vaults and MCP servers of the person's own the settings hold.
fn kept(config: &Value) -> usize {
    let own = |id: &String, one: &Value| id != "general" && one["builtin"] != true;
    let all = |list: &Value| list.as_object().map_or(0, |all| all.iter().filter(|(id, one)| own(id, one)).count());
    config["notes"].as_array().map_or(0, Vec::len) + all(&config["vault"]["projects"]) + all(&config["mcps"])
}

/// Notes the settings that are good now. If most of what the last good ones held is gone, those are put beside them first,
/// and what to do about it is said. `file` is where they are read from.
fn note_good(good: &Path, file: &Path, text: &[u8]) -> Option<String> {
    let count = |text: &[u8]| json(text).map_or(0, |v| kept(&v));
    let old = std::fs::read(good).unwrap_or_default();
    let (then, now) = (count(&old), count(text));
    if then < 4 || now * 2 >= then {
        let _ = put(good, text);
        return None;
    }
    let mut copy = good.with_file_name("config.before-reset.json");
    if put(&copy, &old).is_ok() {
        let _ = put(good, text);
    } else {
        copy = good.into();
    }
    Some(format!("Luma's settings have far fewer notes, folders and MCP servers than at the last start: {now} now, {then} then. If you did not remove them, get those of then back: close Luma, and put {} in the place of {}.", copy.display(), file.display()))
}

/// Luma's backend begins anew when it cannot read one of its files, and writes over it. So it only starts with whole ones.
/// Says if most of the settings are gone.
fn whole(data: &Path, good: &Path) -> Result<Option<String>, String> {
    let mut lost = None;
    for name in ["config.json", "secrets.json"] {
        let file = data.join(name);
        let read = || std::fs::read(&file);
        let fine = |text: &[u8]| json(text).is_ok_and(|v| v.is_object());
        let mut text = read();
        // Another program may be writing it just now.
        for _ in 0..3 {
            if text.as_ref().is_ok_and(|t| fine(t)) || text.as_ref().is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
            text = read();
        }
        match text {
            Ok(text) if fine(&text) => {
                if name == "config.json" {
                    lost = note_good(good, &file, &text);
                    // The backend clears the short model names of versions before 0.2.1. What was there is kept once.
                    let old = good.with_file_name("config.before-0.2.1.json");
                    let route = |r: &Value| crate::share::short(&r["primary"]) || crate::share::short(&r["fallback"]);
                    if !old.exists() && json(&text).is_ok_and(|v| v["categories"].as_object().is_some_and(|c| c.values().any(route))) {
                        let _ = put(&old, &text);
                    }
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(format!("{} could not be read ({error}). Another program may be using it. Press Start again in a moment. Leave the file where it is.", file.display())),
            _ => {
                let copy = if name == "config.json" && good.exists() { format!(" The last good copy is {}.", good.display()) } else { String::new() };
                return Err(format!("{} is damaged, and Luma would start over with an empty one.{copy} Put a good copy in its place or move it away, then press Start again.", file.display()));
            }
        }
    }
    Ok(lost)
}

/// Starts Luma's core. The last part is what the person has to know of their settings, if there is anything.
pub fn start() -> Result<(Link, mpsc::UnboundedReceiver<Value>, Option<String>), String> {
    let root = root().ok_or("Luma's core folder is missing. Keep the program inside the Luma folder.")?;
    let node = node()?;
    let lost = whole(&data(), &home().join("config.last-good.json"))?;
    let mut command = Command::new(&node);
    let script = stage(&root.join("core")).map_err(|e| format!("Luma's core could not be copied to {}: {e}", home().display()))?;
    give_servers(&node)?;
    // Not the project: the backend runs OMP to list models, and OMP runs a project's extensions.
    command.arg(script).current_dir(home().join("core"));
    // The core does not look where OMP's own installer puts it. It is told also before OMP is there: then "Refresh catalog"
    // finds one that was installed meanwhile.
    if let Some(omp) = omp().or_else(|| Some(var("LOCALAPPDATA")?.join("omp\\omp.exe"))) {
        command.env("OMP_BIN", omp);
    }
    if let Some(ida) = ida() {
        command.env("IDADIR", ida);
    }
    // Agents it launched should outlive the window, so it is not tied to it.
    let (link, events) = Link::start(command, &home().join("backend.log"), false).map_err(|e| format!("Luma's core could not start: {e}"))?;
    Ok((link, events, lost))
}

/// Opens a console with OMP's sign-in to a provider, or with its list of them, and ends with it.
pub fn sign_in(provider: Option<&str>) -> Result<Child, String> {
    let omp = omp().ok_or("OMP is missing. Install it, then try again.")?;
    let provider = provider.unwrap_or_default();
    if !provider.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return Err(format!("{provider} is not a provider."));
    }
    let line = console(&omp, provider);
    let mut run = Command::new("cmd.exe");
    run.raw_arg(line).current_dir(home()).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).creation_flags(CREATE_NO_WINDOW);
    run.spawn().map_err(|e| format!("The sign-in could not be opened: {e}"))
}

/// The line that opens it. `start` gives it a keyboard and screen of its own, whatever this window's input and output are.
/// It stays open afterwards, so that what went wrong can be read.
fn console(omp: &Path, provider: &str) -> String {
    let (folder, name) = (omp.parent().unwrap_or(omp), omp.file_name().unwrap_or_default());
    // The folder stands only where `start` takes it. In the inner line, an "&" in its name would begin another command.
    format!("/d /s /c \"start \"Sign in\" /d \"{}\" /wait cmd.exe /d /s /c \"\".\\{}\" login {provider} & echo. & pause\"\"", folder.display(), name.to_string_lossy())
}

#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct State {
    pub version: String,
    pub snapshot: Snapshot,
}

#[derive(Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Snapshot {
    pub vault: Vault,
    pub omp: Omp,
    pub providers: BTreeMap<String, Provider>,
    pub categories: BTreeMap<String, Route>,
    pub mcps: BTreeMap<String, Mcp>,
    pub notes: Vec<notes::Note>,
    pub disassembler: disasm::Disassembler,
    /// Which API keys there are, and which of them may be used.
    #[serde(skip)]
    pub keys: Arc<Keys>,
    pub usage: usage::Used,
    pub runs_summary: swarm::Runs,
    pub settings: settings::Defaults,
}

#[derive(Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Vault {
    pub active_project: String,
    pub project: Named,
    pub root_path: String,
    pub path: String,
    pub note_count: u64,
    pub link_count: u64,
    pub tag_count: u64,
    pub tags: Vec<Tagged>,
    pub notes: Vec<Note>,
    /// Every project that has documents.
    pub projects: Vec<Shelf>,
}

#[derive(Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Named {
    pub name: String,
    pub workspace_path: String,
}

/// A project with documents of its own.
#[derive(Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Shelf {
    pub id: String,
    pub name: String,
    pub workspace_path: String,
    pub note_count: u64,
}

impl Vault {
    /// What the project is called, for people. Requests need `active_project`.
    pub fn called(&self) -> &str {
        if self.project.name.is_empty() { &self.active_project } else { &self.project.name }
    }

    /// The Vault with documents of the folder that had this one's name first. Before there was one for each, both wrote into
    /// that one. `vaultOf` in `omp-bridge.mjs` makes the second one's id from the first one's.
    pub fn namesake(&self) -> Option<&Shelf> {
        let name = |folder: &str| Path::new(folder).file_name().map(|n| n.to_string_lossy().to_lowercase());
        let own = name(&self.project.workspace_path)?;
        let first = |id: &str| self.active_project.starts_with(&format!("{}-", id.get(..39).unwrap_or(id)));
        self.projects.iter().find(|p| first(&p.id) && p.note_count > 0 && name(&p.workspace_path).as_ref() == Some(&own))
    }
}

#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Tagged {
    pub tag: String,
    pub count: u64,
}

/// A document in the list, without its text.
#[derive(Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Note {
    pub path: String,
    pub title: String,
    pub tags: Vec<String>,
    pub updated_at: String,
}

/// A whole document.
#[derive(Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Doc {
    pub path: String,
    pub title: String,
    pub tags: Vec<String>,
    pub frontmatter: Map<String, Value>,
    pub links: Vec<Linked>,
    pub backlinks: Vec<Backlink>,
    pub line_count: u64,
    pub word_count: u64,
    pub updated_at: String,
    pub content: String,
    pub truncated: bool,
}

#[derive(Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Linked {
    pub target: String,
    pub resolved_path: Option<String>,
}

#[derive(Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Backlink {
    pub source_path: String,
    pub source_title: String,
}

/// A document in which a search found something.
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Hit {
    pub path: String,
    pub title: String,
    pub snippets: Vec<Snippet>,
}

#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Snippet {
    pub text: String,
}

/// All documents, and what links them.
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Links {
    pub nodes: Vec<Spot>,
    pub edges: Vec<Tie>,
}

#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Spot {
    pub id: String,
    pub path: String,
    pub title: String,
    pub degree: u32,
    /// It is only named in a link when it does not exist.
    pub exists: bool,
}

#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Tie {
    pub source: String,
    pub target: String,
}

#[derive(Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Omp {
    pub installed: bool,
    pub binary: Option<String>,
    pub version: Option<String>,
    pub provider_count: u64,
    pub total_models: u64,
    /// OMP was asked for its models last and did not say.
    pub models_failed: bool,
    pub login_catalog: Vec<Login>,
    pub quotas: Vec<Quota>,
    pub quota_providers: Vec<QuotaProvider>,
    pub agy_cli_installed: bool,
}

/// A provider OMP can sign in to.
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Login {
    pub id: String,
    pub name: String,
    pub auth: String,
    pub desc: String,
}

/// How much of a plan's limit is used.
#[derive(Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Quota {
    pub provider: String,
    pub label: String,
    pub window_label: Option<String>,
    /// Whole percent: 1 is one percent.
    pub used_pct: f32,
    pub email: Option<String>,
    pub resets_in: String,
    /// When it starts over, as "2026-12-23T20:19:40.248Z"; `swarm::moment` reads it.
    pub resets_at: Option<String>,
    pub plan: Option<String>,
    /// Limit resets the account has saved up.
    pub reset_credits: u64,
    /// When it was read, in the same form.
    pub recorded_at: Option<String>,
}

/// A provider as the plan limits see it, also one that reports none.
#[derive(Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct QuotaProvider {
    pub provider: String,
    pub display_name: String,
    pub email: Option<String>,
    pub has_quotas: bool,
    pub status_label: String,
    pub status_detail: String,
}

#[derive(Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Provider {
    pub display_name: String,
    pub enabled: bool,
    pub profiles: Vec<Profile>,
}

#[derive(Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Profile {
    pub name: String,
    pub label: String,
    pub ready: bool,
    pub credential_type: String,
    /// How many sign-ins OMP keeps for it. None if it only comes from the environment or a file.
    pub account_count: usize,
    /// The account's email, or how it is linked.
    pub status_text: String,
    /// The model the person picked for this account, if they did.
    pub default_model: String,
    pub models: Vec<Model>,
}

#[derive(Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Model {
    pub id: String,
    pub name: Option<String>,
    pub context_window: u64,
    pub reasoning: bool,
    pub input: Vec<String>,
    pub pricing_status: Option<String>,
}

pub use crate::mcps::Mcp;

/// The backend writes null where a route has no model.
fn or_none<'de, D: Deserializer<'de>>(from: D) -> Result<Target, D::Error> {
    Option::deserialize(from).map(Option::unwrap_or_default)
}

#[derive(Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Route {
    pub label: String,
    pub description: String,
    pub group: Option<String>,
    #[serde(deserialize_with = "or_none")]
    pub primary: Target,
    pub fallback: Option<Target>,
    pub effort: Option<String>,
    pub system_hint: Option<String>,
    pub builtin: bool,
    pub resolved: Resolved,
}

#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Target {
    pub provider: Option<String>,
    pub profile: Option<String>,
    pub model: Option<String>,
}

#[derive(Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Resolved {
    pub provider: Option<String>,
    pub profile: Option<String>,
    pub model: Option<String>,
    pub attached_mcps: Vec<Attached>,
    /// What was tried, in order.
    pub chain: Vec<Step>,
}

#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Step {
    pub role: String,
    pub provider: String,
    pub profile: String,
    pub model: String,
    pub ready: bool,
    pub selected: bool,
}

#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Attached {
    pub id: String,
}

/// What a test prompt would be routed to.
#[derive(Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Tested {
    pub category: Option<String>,
    pub resolved: Resolved,
    pub attached_mcps: Vec<Attached>,
}

/// What stays away from a chat.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Left {
    /// Accounts that OMP gets nothing of.
    pub all: Vec<String>,
    /// Those that keep their plan. Only the API key behind it stays away.
    pub keys: Vec<String>,
    /// Whether those that OMP's own settings name come along all the same.
    pub named: bool,
}

impl Left {
    pub fn has(&self, provider: &str) -> bool {
        self.all.iter().chain(&self.keys).any(|id| id == provider)
    }
}

/// One usable login: a provider with one of its profiles.
#[derive(Clone, Default)]
pub struct Account {
    pub provider: String,
    pub profile: String,
    pub label: String,
    /// What the person picked, filled in when a route gets this account; empty if they did not.
    pub default_model: String,
    /// What a chat with this account starts with.
    pub first_model: String,
}

/// Accounts that are paid by use, each with the plans its maker sells as accounts of their own. Where one account can
/// hold both, such as Claude's, OMP itself takes the plan first.
pub const PLANS: [(&str, &[&str]); 11] = [
    ("coralbricks", &["coralbricks-subscription"]),
    ("fireworks", &["firepass", "fireworks-nexus"]),
    ("google", &["google-ai-ultra", "antigravity-cli"]),
    ("meta", &["muse-code"]),
    ("minimax", &["minimax-code"]),
    ("minimax-cn", &["minimax-code-cn"]),
    ("moonshot", &["kimi-code-global", "kimi-code"]),
    ("openai", &["openai-codex"]),
    ("opencode-zen", &["opencode-go"]),
    ("xai", &["xai-oauth"]),
    ("xiaomi", &["xiaomi-token-plan-sgp", "xiaomi-token-plan-ams", "xiaomi-token-plan-cn"]),
];

/// Whether this account is paid by use, by OMP's name for it.
pub fn by_use(provider: &str) -> bool {
    PLANS.iter().any(|(key, _)| *key == provider)
}

/// Whether this account belongs to a plan, by OMP's name for it.
pub fn plan(provider: &str) -> bool {
    provider == "anthropic" || PLANS.iter().any(|(_, plans)| plans.contains(&provider))
}

/// Models that run on this PC.
pub const HERE: [&str; 4] = ["ollama", "lm-studio", "llama.cpp", "vllm"];

/// Plans that OMP also lists for a key it finds, though that key belongs to the account paid by use.
pub const BORROWED: [(&str, &str); 2] = [("opencode-go", "OPENCODE_API_KEY"), ("xai-oauth", "XAI_API_KEY")];

/// Whether the key for that is in Luma's environment. OMP finds it in `.env` files too, which this does not see.
pub fn borrowed(plan: &str) -> bool {
    BORROWED.iter().any(|(id, key)| *id == plan && std::env::var_os(key).is_some_and(|key| !key.is_empty()))
}

fn costs(provider: &str, account: Option<&Profile>) -> bool {
    let known = account.is_some_and(|a| a.account_count > 0);
    match () {
        _ if by_use(provider) => true,
        _ if HERE.contains(&provider) => false,
        _ if PLANS.iter().any(|(_, plans)| plans.contains(&provider)) => !known && BORROWED.iter().any(|(id, _)| *id == provider),
        _ => !known || account.is_some_and(|a| a.credential_type == "api_key"),
    }
}

/// Whether both are accounts of one maker that sells a plan and an account paid by use.
pub fn same_maker(a: &str, b: &str) -> bool {
    a == b || PLANS.iter().any(|(key, plans)| [a, b].iter().all(|id| id == key || plans.contains(id)))
}

/// Puts each plan before its maker's account that is paid by use.
fn plans_first(s: &Snapshot, mut all: Vec<Account>) -> Vec<Account> {
    for (key, plans) in PLANS {
        let Some(at) = all.iter().position(|a| a.provider == key) else { continue };
        for plan in plans.iter().rev().filter(|plan| s.plan(plan).is_some()) {
            if let Some(from) = all.iter().position(|a| a.provider == *plan).filter(|from| *from > at) {
                all[at..=from].rotate_right(1);
            }
        }
    }
    all
}

/// What the person is told when OMP did not say which models there are.
pub const UNLISTED: &str = "OMP did not list your models. Check your internet connection, then press Refresh.";

impl Snapshot {
    /// Whether there are no models only because OMP did not say which there are.
    pub fn unlisted(&self) -> bool {
        self.omp.models_failed && self.omp.total_models == 0
    }

    pub fn models(&self, provider: &str, profile: &str) -> &[Model] {
        let Some(p) = self.providers.get(provider) else { return &[] };
        p.profiles.iter().find(|f| f.name == profile).or(p.profiles.first()).map_or(&[], |f| &f.models)
    }

    /// Whether it has nothing but an API key that the person does not allow.
    pub fn off(&self, provider: &str) -> bool {
        self.keys.get(if provider == "gemini" { "google" } else { provider }).is_some_and(One::shut)
    }

    /// The account of a provider, by Luma's name for it or OMP's, if it can be used.
    pub fn signed_in(&self, provider: &str) -> Option<&Profile> {
        let p = self.providers.get(if provider == "gemini" { "google" } else { provider }).filter(|p| p.enabled && !self.off(provider))?;
        p.profiles.iter().find(|f| f.ready)
    }

    /// The same for a plan, which a key that OMP found does not stand for.
    fn plan(&self, id: &str) -> Option<&Profile> {
        self.signed_in(id).filter(|_| !self.may_cost(id))
    }

    /// The plan that has this model too, if `provider` is its maker's account that is paid by use, and its name there.
    pub fn plan_for(&self, provider: &str, model: &str) -> Option<(&'static str, String)> {
        let key = if provider == "gemini" { "google" } else { provider };
        let (_, plans) = PLANS.iter().find(|(of, _)| *of == key)?;
        // Kimi's plan says "k3" for "kimi-k3".
        let short = model.strip_prefix("kimi-").filter(|_| key == "moonshot");
        let named = |f: &Profile| f.models.iter().find(|m| m.id == model || Some(m.id.as_str()) == short).map(|m| m.id.clone());
        plans.iter().find_map(|plan| Some((*plan, named(self.plan(plan)?)?)))
    }

    /// The same for a "provider/model", which stays as it is without such a plan.
    pub fn on_plan(&self, choice: &str) -> String {
        choice.split_once('/').and_then(|(provider, model)| self.plan_for(provider, model)).map_or_else(|| choice.into(), |(plan, model)| format!("{plan}/{model}"))
    }
}

impl Snapshot {
    /// What a chat starts with on an account without a default: a model that a route uses, Coding's before any other.
    fn first_model(&self, provider: &str, models: &[Model]) -> String {
        let routes = self.categories.get("coding").into_iter().chain(self.categories.values());
        // What a route uses its maker's other account for is as good.
        let used = routes.flat_map(|r| &r.resolved.chain).filter(|s| same_maker(&s.provider, provider)).find_map(|s| models.iter().find(|m| m.id == s.model));
        // Some makers also list models that only make pictures or sound. Those take no pictures themselves.
        used.or_else(|| models.iter().find(|m| m.input.iter().any(|i| i == "image"))).or(models.first()).map(|m| m.id.clone()).unwrap_or_default()
    }

    /// Whether this account is paid by use while a plan of its maker is there.
    pub fn beside_plan(&self, provider: &str) -> bool {
        PLANS.iter().any(|(key, plans)| *key == provider && plans.iter().any(|plan| self.plan(plan).is_some()))
    }

    /// Whether using it may cost money each time. What is not known counts as yes: OMP also finds keys by itself, in the
    /// environment or a file, and then the backend knows of no sign-in and says nothing about what it costs.
    pub fn may_cost(&self, provider: &str) -> bool {
        let provider = if provider == "gemini" { "google" } else { provider };
        // The backend names only one of a key and a sign-in that are both there.
        let known = apikeys::costs(&self.keys, provider).filter(|_| !by_use(provider));
        known.unwrap_or_else(|| costs(provider, self.signed_in(provider)))
    }

    /// The accounts that a chat on the account `own` does not get: all that may cost money, for whatever OMP does beside the
    /// answer could take any of them. With `named`, those that a route goes to or OMP's own settings name come along.
    pub fn left_out(&self, own: &str, named: bool) -> Left {
        let omps = |id: &str| match id { "gemini" => "google", "claude" => "anthropic", id => id }.to_string();
        let mut along = BTreeSet::from([omps(own)]);
        if named {
            along.extend(self.categories.values().flat_map(|r| &r.resolved.chain).map(|step| omps(&step.provider)));
        }
        let paid: BTreeSet<_> = self.accounts().into_iter().map(|a| a.provider).filter(|id| self.may_cost(id) && !along.contains(id)).collect();
        let (keys, all) = paid.into_iter().partition(|id| apikeys::beside(&self.keys, id));
        Left { all, keys, named }
    }

    /// Whether a "provider/model" can see pictures. One that says nothing about it counts as yes.
    pub fn sees(&self, choice: &str) -> bool {
        let known = |(provider, model): (&str, &str)| self.providers.get(provider)?.profiles.iter().flat_map(|f| &f.models).find(|m| m.id == model);
        choice.split_once('/').and_then(known).is_none_or(|m| m.input.is_empty() || m.input.iter().any(|i| i == "image"))
    }

    /// What a "provider/model" gets behind its name for that.
    pub fn mark(&self, choice: &str) -> &'static str {
        match choice.split_once('/').map_or(choice, |c| c.0) {
            "" => "",
            provider if self.may_cost(provider) => " (API key)",
            _ => "",
        }
    }

    /// From A to Z, but with a plan before its maker's account that is paid by use.
    pub fn accounts(&self) -> Vec<Account> {
        let account = |id: &str, p: &Provider, f: &Profile| {
            let name = [&f.label, &p.display_name].into_iter().find(|n| !n.is_empty()).map_or(id, |n| n);
            // OMP may have dropped the one that was picked.
            let default = f.models.iter().find(|m| m.id == f.default_model).map(|m| m.id.clone());
            Account {
                provider: id.into(),
                profile: f.name.clone(),
                label: format!("{name} ({})", f.models.len()),
                first_model: default.clone().unwrap_or_else(|| self.first_model(id, &f.models)),
                default_model: default.unwrap_or_default(),
            }
        };
        plans_first(self, self.providers.iter().filter(|(id, p)| p.enabled && !self.off(id)).flat_map(|(id, p)| p.profiles.iter().filter(|f| f.ready).map(move |f| account(id, p, f))).collect())
    }

    /// The accounts with those first that routes use, Coding's before any other. But what may cost money comes after all
    /// that does not, and the accounts that are only sold by use come last.
    pub fn accounts_by_use(&self) -> Vec<Account> {
        let used: Vec<_> = self.categories.get("coding").into_iter().chain(self.categories.values()).flat_map(|r| &r.resolved.chain).map(|s| s.provider.as_str()).collect();
        let mut all = self.accounts();
        all.sort_by_key(|a| used.iter().position(|p| *p == a.provider).unwrap_or(usize::MAX));
        // A plan takes the place that a route gave its maker's other account.
        let mut all = plans_first(self, all);
        all.sort_by_key(|a| (self.may_cost(&a.provider), by_use(&a.provider)));
        all
    }

    /// Whether a chat can use this model.
    pub fn has(&self, provider: &str, model: &str) -> bool {
        self.providers.get(provider).filter(|p| p.enabled && !self.off(provider)).is_some_and(|p| p.profiles.iter().any(|f| f.ready && f.models.iter().any(|m| m.id == model)))
    }

    /// Every model a chat can use, as "provider/model".
    pub fn choices(&self) -> Vec<String> {
        self.accounts().iter().flat_map(|a| self.models(&a.provider, &a.profile).iter().map(|m| format!("{}/{}", a.provider, m.id))).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::{Asked, BACKEND, HERE, Repair, Snapshot, Vault, WORKER, choose, console, fits, give_to, home, nodes, notes, once, read_whole, repaired, servers, set_aside, version, whole, worker_of};
    use serde_json::{Value, json};
    use std::os::windows::fs::OpenOptionsExt as _;
    use std::path::{Path, PathBuf};
    use std::time::{Duration, Instant, SystemTime};

    /// Fails when Luma's own scripts no longer read as they did when they were repaired. Then look at what they do now, and
    /// change or drop the repair in `repairs.json`.
    #[test]
    fn every_repair_still_fits_lumas_scripts() {
        let core = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../core");
        let repairs: Vec<Repair> = serde_json::from_str(include_str!("repairs.json")).unwrap();
        for file in repairs.iter().flat_map(|r| &r.files) {
            assert!(BACKEND.iter().any(|(from, _)| from == file), "{file} is not used by the window");
            let script = std::fs::read_to_string(core.join(file)).unwrap().replace("\r\n", "\n");
            for r in repairs.iter().filter(|r| r.files.contains(file)) {
                assert_eq!(script.matches(&r.old).count(), 1, "{file} has not one of: {}", r.old);
            }
            let mended = String::from_utf8(repaired(file, script.clone().into_bytes())).unwrap();
            assert!(repairs.iter().filter(|r| r.files.contains(file)).all(|r| mended.contains(&r.new)));
            assert_eq!(repaired(file, script.replace('\n', "\r\n").into_bytes()), mended.into_bytes());
        }
        // Another Luma's script is used as it came, and so is one that needs nothing.
        assert_eq!(repaired("omp-extension/luma.mjs", b"let a;\r\n".to_vec()), b"let a;\r\n");
        assert_eq!(repaired("other.mjs", b"let a;\r\n".to_vec()), b"let a;\r\n");
    }

    #[test]
    fn a_folder_with_a_namesake_is_known() {
        let vault = |active: &str, at: &str| -> Vault {
            let shelf = |id: &str, at: &str, docs: u64| json!({ "id": id, "name": id, "workspacePath": at, "noteCount": docs });
            serde_json::from_value(json!({ "activeProject": active, "project": { "name": active, "workspacePath": at }, "projects": [shelf("app", "D:\\one\\App", 3), shelf("app-1", "D:\\two\\app", 0), shelf("tool", "D:\\tool", 2), shelf("general", "", 4)] })).unwrap()
        };
        assert_eq!(vault("app-1", "D:\\two\\app").namesake().map(|s| s.id.as_str()), Some("app"));
        // The first one misses nothing, even when both have documents.
        let mut first = vault("app", "D:\\one\\App");
        first.projects[1].note_count = 5;
        assert!(first.namesake().is_none());
        assert!(vault("tool", "D:\\tool").namesake().is_none() && vault("general", "").namesake().is_none());
    }

    #[test]
    fn the_changes_fit_the_script_that_runs_an_agent() {
        let original = std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../core").join(WORKER)).unwrap();
        let ours = worker_of(&original).expect("run-worker.mjs changed: worker.json must fit it again, or no agent of \"+ Run agent\" starts");
        assert!(ours.contains("own.args") && ours.contains("own.env") && ours.contains("own.cwd") && ours.contains("=== \"refused\")"));
        assert!(worker_of(&original.replace("ev.message;", "ev.msg;")).is_none() && worker_of(&ours).is_none());
    }

    #[test]
    fn a_failure_is_not_asked_again_at_once() {
        let (mut known, mut asked) = (None, 0);
        let (first, later) = (Some(SystemTime::UNIX_EPOCH), Some(SystemTime::UNIX_EPOCH + Duration::from_secs(1)));
        let mut ask = |known: &mut Option<Asked<u32>>, file, says: Result<u32, String>| {
            let said = once(known, file, || { asked += 1; says }).clone();
            (said, asked)
        };
        let no = || Err("No answer".to_string());
        assert_eq!(ask(&mut known, first, no()), (no(), 1));
        assert_eq!(ask(&mut known, first, Ok(2)), (no(), 1));
        // The file was corrected.
        assert_eq!(ask(&mut known, later, no()), (no(), 2));
        // Five seconds are over.
        known.as_mut().unwrap().at = Instant::now() - Duration::from_secs(6);
        assert_eq!(ask(&mut known, later, Ok(3)), (Ok(3), 3));
        known.as_mut().unwrap().at = Instant::now() - Duration::from_secs(60);
        assert_eq!(ask(&mut known, later, no()), (Ok(3), 3));
    }

    #[test]
    fn the_first_node_that_fits_is_used() {
        assert_eq!(["v18.20.4", "v22.13.0", "v23.11.0", "v24.0.0", "v26.1.0"].map(fits), [false, false, false, true, true]);
        let path = std::env::join_paths(["C:\\old", ".\\here", "C:\\new"]).unwrap();
        let all = nodes(Some("C:\\own\\node.exe".into()), &path, Some("C:\\Programs".into()));
        assert_eq!(all, ["C:\\own\\node.exe", "C:\\old\\node.exe", "C:\\new\\node.exe", "C:\\Programs\\nodejs\\node.exe"].map(PathBuf::from));
        let version = |node: &Path| match node.to_str().unwrap() {
            "C:\\own\\node.exe" => Err("no answer".to_string()),
            "C:\\old\\node.exe" => Ok("v20.1.0".into()),
            _ => Ok("v24.0.0".to_string()),
        };
        assert_eq!(choose(all.clone().into_iter(), version), Ok("C:\\new\\node.exe".into()));
        // The one that would be used says why it is not.
        assert!(choose(all[..2].to_vec().into_iter(), version).unwrap_err().contains("in C:\\own does not answer"));
        assert!(choose(all[1..2].to_vec().into_iter(), version).unwrap_err().starts_with("Node.js v20.1.0 in C:\\old is too old."));
        assert!(choose(std::iter::empty(), version).unwrap_err().contains("is missing"));
    }

    #[test]
    fn a_sign_in_opens_from_a_folder_with_an_and_in_its_name() {
        let line = console(Path::new("C:\\a & b\\stand-in.exe"), "anthropic");
        assert_eq!(line, r#"/d /s /c "start "Sign in" /d "C:\a & b" /wait cmd.exe /d /s /c "".\stand-in.exe" login anthropic & echo. & pause"@"@"#.replace('@', ""));
    }

    #[test]
    fn a_file_in_use_is_neither_damaged_nor_gone() {
        let here = std::env::temp_dir().join(format!("luma-{}", uuid::Uuid::new_v4()));
        let (data, package) = (here.join("data"), here.join("package"));
        std::fs::create_dir_all(&data).unwrap();
        std::fs::create_dir_all(package.join("rules")).unwrap();
        let given = [package.join("rules/luma-notes.md"), package.join(".mcp.json")];
        given.iter().for_each(|file| std::fs::write(file, "as it was").unwrap());
        let kept = || given.iter().all(|file| std::fs::read_to_string(file).unwrap() == "as it was");
        let give = || give_to(&data, &package, std::path::Path::new("node.exe")).unwrap_err();
        let good = here.join("good.json");
        for name in ["config.json", "secrets.json"] {
            let file = data.join(name);
            assert_eq!(read_whole(&file), Ok(Value::Null));
            std::fs::write(&file, r#"{ "a": 1 }"#).unwrap();
            let held = std::fs::File::options().read(true).share_mode(0).open(&file).unwrap();
            let why = whole(&data, &good).unwrap_err();
            assert!(why.contains(name) && why.contains("may be using it") && why.contains("Leave the file where it is") && !why.contains("damaged"), "{why}");
            assert!(read_whole(&file).is_err_and(|why| why.contains(name) && why.ends_with("another program is using it. Try again in a moment")));
            let why = give();
            assert!(kept() && why.contains(name) && why.contains("no chat starts without them"), "{why}");
            drop(held);
            assert_eq!(read_whole(&file), Ok(json!({ "a": 1 })));
            // Half of it is there.
            std::fs::write(&file, r#"{ "a": "#).unwrap();
            let why = give();
            assert!(why.contains("it is damaged. Put a good copy in its place") && !why.contains("Try again") && kept(), "{why}");
            assert!(whole(&data, &good).unwrap_err().contains("is damaged"));
            std::fs::write(&file, "{}").unwrap();
        }
        std::fs::remove_dir_all(here).unwrap();
    }

    #[test]
    fn a_damaged_file_is_never_written_over() {
        let here = std::env::temp_dir().join(format!("luma-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&here).unwrap();
        let (config, good) = (here.join("config.json"), here.join("good.json"));
        assert!(whole(&here, &good).is_ok() && !good.exists());
        std::fs::write(&config, r#"{ "a": 1 }"#).unwrap();
        assert!(whole(&here, &good).is_ok() && good.exists());
        std::fs::write(&config, b"\xEF\xBB\xBF{ \"a\": 2 }").unwrap();
        assert!(whole(&here, &good).is_ok());
        std::fs::write(&config, r#"{ "a": "#).unwrap();
        let why = whole(&here, &good).unwrap_err();
        assert!(why.contains("config.json") && why.contains("good.json") && std::fs::read(&config).unwrap() == br#"{ "a": "#);
        let old = here.join("config.before-0.2.1.json");
        assert!(!old.exists());
        for (model, kept) in [("sonnet", "sonnet"), ("opus", "sonnet"), ("claude-opus-9", "sonnet")] {
            std::fs::write(&config, format!(r#"{{ "categories": {{ "a": {{ "primary": {{ "provider": "claude", "model": "{model}" }}, "fallback": null }} }} }}"#)).unwrap();
            assert!(whole(&here, &good).is_ok() && std::fs::read_to_string(&old).unwrap().contains(kept));
        }
        std::fs::remove_file(&config).unwrap();
        std::fs::write(here.join("secrets.json"), "").unwrap();
        assert!(whole(&here, &good).unwrap_err().contains("secrets.json"));
        std::fs::remove_dir_all(here).unwrap();
    }

    #[test]
    fn settings_that_are_suddenly_gone_are_kept_and_told() {
        let here = std::env::temp_dir().join(format!("luma-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&here).unwrap();
        let (good, copy) = (here.join("good.json"), here.join("config.before-reset.json"));
        let start = |notes: usize, folders: &[&str]| {
            let projects: serde_json::Map<_, _> = folders.iter().map(|id| (id.to_string(), json!({}))).collect();
            // What every Luma has does not count.
            let config = json!({ "notes": vec![json!({ "content": "x" }); notes], "vault": { "projects": projects }, "mcps": { "blender": { "builtin": true }, "mine": {} } });
            std::fs::write(here.join("config.json"), config.to_string()).unwrap();
            whole(&here, &good).unwrap()
        };
        assert_eq!(start(2, &["general", "a", "b"]), None);
        assert_eq!(start(1, &["general", "a", "b"]), None);
        assert_eq!(start(2, &["general", "a", "b"]), None);
        let was = std::fs::read(&good).unwrap();
        // A new look at a folder registers it at once, so something is always left.
        let said = start(0, &["general", "a"]).unwrap();
        assert!(said.contains("2 now, 5 then") && said.contains(&format!("put {} in the place of {}.", copy.display(), here.join("config.json").display())), "{said}");
        assert!(std::fs::read(&copy).unwrap() == was && std::fs::read(&good).unwrap() != was);
        // The next start says nothing more, and leaves that copy alone.
        assert_eq!(start(0, &["general", "a"]), None);
        assert!(std::fs::read(&copy).unwrap() == was);
        std::fs::remove_dir_all(here).unwrap();
    }

    #[test]
    fn models_that_omp_did_not_list_are_not_none() {
        let is = |failed: bool, models: u64| serde_json::from_value::<Snapshot>(json!({ "omp": { "installed": true, "modelsFailed": failed, "totalModels": models } })).unwrap().unlisted();
        // Those of before are still there after one that failed.
        assert_eq!([is(true, 0), is(true, 3), is(false, 0)], [true, false, false]);
        let s = serde_json::from_value(json!({ "omp": { "installed": true, "modelsFailed": true } })).unwrap();
        assert_eq!(crate::apikeys::none(&s), super::UNLISTED);
    }

    #[test]
    fn what_may_cost_money_is_known_in_one_place() {
        let account = |how: &str, count: usize| json!({ "enabled": true, "profiles": [{ "name": "omp", "ready": true, "credentialType": how, "accountCount": count, "models": [{ "id": "m" }] }] });
        // The backend says "oauth" and no account of what OMP only found, such as a key in Windows' environment.
        let (found, signed, typed) = (account("oauth", 0), account("oauth", 1), account("api_key", 1));
        let s: Snapshot = serde_json::from_value(json!({ "providers": {
            "anthropic": found, "deepseek": found, "openrouter": found, "mistral": typed, "openai": typed, "google": signed,
            "github-copilot": signed, "openai-codex": signed, "opencode-go": typed, "antigravity-cli": found, "muse-code": found,
            "ollama": found, "lm-studio": found, "llama.cpp": found, "vllm": found,
        } })).unwrap();
        for provider in ["anthropic", "deepseek", "openrouter", "mistral", "openai", "google", "gemini", "nobody"] {
            assert!(s.may_cost(provider), "{provider}");
        }
        for provider in ["github-copilot", "openai-codex", "opencode-go", "antigravity-cli", "muse-code"].iter().chain(&HERE) {
            assert!(!s.may_cost(provider), "{provider}");
        }
        // A plan that is only listed because OMP found the key of its maker's other account, wherever that lies.
        let s: Snapshot = serde_json::from_value(json!({ "providers": { "xai": found, "xai-oauth": found, "opencode-go": found } })).unwrap();
        assert!(s.may_cost("xai-oauth") && s.may_cost("opencode-go") && !s.beside_plan("xai") && s.on_plan("xai/m") == "xai/m");
        let s: Snapshot = serde_json::from_value(json!({ "providers": { "xai": found, "xai-oauth": signed } })).unwrap();
        assert!(!s.may_cost("xai-oauth") && s.beside_plan("xai") && s.on_plan("xai/m") == "xai-oauth/m");
        // One that is switched off is as good as not known.
        let s: Snapshot = serde_json::from_value(json!({ "providers": { "zai": { "enabled": false, "profiles": signed["profiles"] } } })).unwrap();
        assert!(s.may_cost("zai"));
    }

    #[test]
    fn a_chat_gets_no_account_that_costs_money_unless_somebody_named_it() {
        let account = |count: u32, kind: &str| json!({ "enabled": true, "profiles": [{ "ready": true, "accountCount": count, "credentialType": kind }] });
        let state = json!({
            "providers": { "anthropic": account(1, "oauth"), "openai": account(1, "api_key"), "deepseek": account(1, "api_key"), "groq": account(0, ""), "ollama": account(0, ""), "google": account(1, "api_key") },
            "categories": { "coding": { "resolved": { "chain": [{ "provider": "deepseek", "model": "d", "ready": true }, { "provider": "gemini", "model": "g" }] } } },
        });
        let mut s: Snapshot = serde_json::from_value(state).unwrap();
        let left = |s: &Snapshot, own: &str, named| s.left_out(own, named).all;
        // One that is only in the environment counts too, and one on this PC does not.
        assert_eq!(left(&s, "anthropic", true), ["groq", "openai"]);
        assert_eq!(left(&s, "anthropic", false), ["deepseek", "google", "groq", "openai"]);
        assert_eq!(left(&s, "openai", false), ["deepseek", "google", "groq"]);
        assert_eq!(left(&s, "gemini", false), ["deepseek", "groq", "openai"]);
        assert!(s.left_out("anthropic", true).keys.is_empty() && s.left_out("", true).has("openai") && !s.left_out("", true).has("anthropic"));
        // The plan goes along, and the key behind it that may be used does not.
        s.keys = std::sync::Arc::new(serde_json::from_value(json!({ "anthropic": { "may": true, "has": ["typed"], "plan": true }, "openai": { "may": true, "has": ["typed"] } })).unwrap());
        let other = s.left_out("openai", true);
        assert_eq!((other.all, other.keys), (vec!["groq".to_string()], vec!["anthropic".to_string()]));
        assert!(!s.left_out("anthropic", true).has("anthropic"));
    }

    #[test]
    fn a_model_without_eyes_is_known() {
        let models = json!([{ "id": "a", "input": ["text", "image"] }, { "id": "b", "input": ["text"] }, { "id": "c/d", "input": [] }]);
        let s: Snapshot = serde_json::from_value(json!({ "providers": { "x": { "enabled": true, "profiles": [{ "ready": true, "models": models }] } } })).unwrap();
        assert_eq!(["x/a", "x/b", "x/c/d", "x/gone", "y/b", ""].map(|m| s.sees(m)), [true, false, true, true, true, true]);
    }

    #[test]
    fn across_makers_plans_come_before_keys() {
        let account = |how: &str, count: usize| json!({ "enabled": true, "profiles": [{ "name": "omp", "ready": true, "credentialType": how, "accountCount": count, "models": [{ "id": "m" }] }] });
        let s: Snapshot = serde_json::from_value(json!({
            // Even a key that a route uses.
            "categories": { "coding": { "resolved": { "chain": [{ "role": "primary", "provider": "openai", "model": "m" }, { "role": "fallback", "provider": "groq", "model": "m" }] } } },
            "providers": { "deepseek": account("oauth", 0), "github-copilot": account("oauth", 1), "groq": account("api_key", 1), "kimi-code": account("oauth", 1), "ollama": account("oauth", 0), "openai": account("api_key", 1) },
        })).unwrap();
        assert_eq!(s.accounts_by_use().iter().map(|a| a.provider.as_str()).collect::<Vec<_>>(), ["github-copilot", "kimi-code", "ollama", "groq", "deepseek", "openai"]);
    }

    #[test]
    fn routes_and_accounts_can_be_without_a_model() {
        let model = |id: &str, sees: bool| json!({ "id": id, "input": if sees { vec!["text", "image"] } else { vec!["text"] } });
        let account = |default: &str, models: Value| json!({ "enabled": true, "profiles": [{ "name": "omp", "ready": true, "accountCount": 1, "defaultModel": default, "models": models }] });
        let step = |provider: &str, model: &str| json!({ "role": "primary", "provider": provider, "model": model });
        let snapshot: Snapshot = serde_json::from_value(json!({
            "categories": {
                "art": { "primary": { "provider": "claude", "model": "b" }, "resolved": { "chain": [step("anthropic", "b")] } },
                "coding": { "primary": { "provider": "claude", "model": "c" }, "resolved": { "chain": [step("anthropic", "gone"), step("anthropic", "c"), step("xai", "y")] } },
                "data": { "primary": null, "fallback": null, "resolved": { "provider": null, "model": null, "chain": [], "attachedMcps": [] } },
            },
            "providers": {
                "xai": account("y", json!([model("x", true), model("y", false)])),
                "muse-code": account("", json!([model("picture", false), model("spark", true)])),
                "groq": account("", json!([model("plain", false)])),
                "anthropic": account("gone", json!([model("a", true), model("b", true), model("c", true)])),
            },
        }))
        .unwrap();
        assert!(snapshot.categories["data"].primary.provider.is_none() && snapshot.categories["art"].primary.provider.is_some());
        let accounts = snapshot.accounts();
        let all: Vec<_> = accounts.iter().map(|a| [&a.provider, &a.default_model, &a.first_model].map(String::as_str)).collect();
        assert_eq!(all, [["anthropic", "", "c"], ["groq", "", "plain"], ["muse-code", "", "spark"], ["xai", "y", "y"]]);
        assert_eq!(snapshot.accounts_by_use().iter().map(|a| a.provider.as_str()).collect::<Vec<_>>(), ["anthropic", "groq", "muse-code", "xai"]);
        assert!(snapshot.choices().iter().filter_map(|c| c.split_once('/')).all(|(provider, model)| snapshot.has(provider, model)));
        assert!(!snapshot.has("anthropic", "gone") && !snapshot.has("openai", "a"));
    }

    #[test]
    fn a_plan_comes_before_its_makers_paid_account() {
        let account = |models: &[&str]| json!({ "enabled": true, "profiles": [{ "name": "omp", "ready": true, "accountCount": 1, "models": models.iter().map(|id| json!({ "id": id })).collect::<Vec<_>>() }] });
        let mut state = json!({
            "categories": { "coding": { "primary": { "provider": "openai", "model": "b" }, "resolved": { "chain": [{ "role": "primary", "provider": "openai", "model": "b", "ready": true }] } } },
            "providers": { "anthropic": account(&["o"]), "meta": account(&["s"]), "muse-code": account(&["s"]), "openai": account(&["a", "b", "img"]), "openai-codex": account(&["a", "b"]) },
        });
        let snapshot: Snapshot = serde_json::from_value(state.clone()).unwrap();
        let names = |all: Vec<super::Account>| all.into_iter().map(|a| format!("{}/{}", a.provider, a.first_model)).collect::<Vec<_>>();
        assert_eq!(names(snapshot.accounts()), ["anthropic/o", "muse-code/s", "meta/s", "openai-codex/b", "openai/b"]);
        assert_eq!(names(snapshot.accounts_by_use()), ["openai-codex/b", "anthropic/o", "muse-code/s", "openai/b", "meta/s"]);
        assert_eq!(["openai", "meta", "openai-codex", "anthropic", "xai"].map(|p| snapshot.beside_plan(p)), [true, true, false, false, false]);
        assert_eq!([("openai", "a"), ("openai", "img"), ("openai-codex", "a"), ("anthropic", "o"), ("meta", "s"), ("gemini", "a")].map(|(p, m)| snapshot.plan_for(p, m).map(|(plan, _)| plan)), [Some("openai-codex"), None, None, None, Some("muse-code"), None]);
        assert_eq!(["openai/a", "openai/img", "openai-codex/a", "", "none"].map(|c| snapshot.on_plan(c)), ["openai-codex/a", "openai/img", "openai-codex/a", "", "none"]);
        state["providers"] = json!({ "moonshot": account(&["kimi-k3", "kimi-k2.5"]), "kimi-code": account(&["k3", "k3.1-pro"]), "openai": account(&["a"]), "openai-codex": account(&["a"]) });
        state["providers"]["openai-codex"]["profiles"][0]["ready"] = json!(false);
        let snapshot: Snapshot = serde_json::from_value(state).unwrap();
        assert_eq!(["openai/a", "moonshot/kimi-k3", "moonshot/kimi-k2.5"].map(|c| snapshot.on_plan(c)), ["openai/a", "kimi-code/k3", "moonshot/kimi-k2.5"]);
    }

    #[test]
    fn settings_that_omp_put_aside_are_found() {
        let here = std::env::temp_dir().join(format!("luma-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&here).unwrap();
        for name in ["config.yml", "mcp.json.broken-9", "config.yml.bak"] {
            std::fs::write(here.join(name), "").unwrap();
        }
        assert_eq!(set_aside(&here), None);
        for name in ["config.yml.broken-1766500000000-9-a", "config.yaml.broken-1766600000000-1-b"] {
            std::fs::write(here.join(name), "").unwrap();
        }
        assert_eq!(set_aside(&here).as_deref(), Some("config.yaml.broken-1766600000000-1-b"));
        std::fs::remove_dir_all(here).unwrap();
    }

    #[test]
    fn the_newest_ida_is_the_one_with_the_highest_number() {
        let newest = [r"C:\P\IDA Professional 9.5", r"C:\P\IDA Professional 9.10", r"C:\P\IDA Free", r"C:\P\IDA Pro 8.3"].into_iter().max_by_key(|name| version(name));
        assert_eq!(newest, Some(r"C:\P\IDA Professional 9.10"));
    }

    #[test]
    fn chats_get_the_notes_that_are_on() {
        let note = |title: &str, scope: &str, enabled: bool, content: &str| json!({ "id": "n", "title": title, "scope": scope, "enabled": enabled, "content": content });
        let config = json!({ "notes": [note("Style", "global", true, "Use tabs."), note("Off", "global", false, "x"), note("Route", "coding", true, "Test it."), note("", "global", true, "Be brief."), note("Long", "global", true, &"z".repeat(24_000))] });
        let rule = notes(&config);
        assert!(rule.starts_with("---\n") && rule.contains("alwaysApply: true") && rule.contains("### Style\nUse tabs.") && rule.contains("### n\nBe brief."));
        assert!(rule.ends_with("\n\n### Route\nOnly for this kind of task: coding.\n\nTest it.\n"));
        assert!(!rule.contains("Off") && !rule.contains("Long"));
        assert_eq!(notes(&json!({})), "");
    }

    #[test]
    fn chats_get_the_servers_that_are_on() {
        let config = json!({ "mcps": {
            "web": { "enabled": true, "transport": "http", "url": "http://x/mcp" },
            "key": { "enabled": true, "transport": "http", "url": "http://k/mcp", "secretEnvKeys": ["BEARER_TOKEN"] },
            "git": { "enabled": true, "transport": "stdio", "command": "npx", "args": ["-y"], "env": { "A": "1" }, "secretEnvKeys": ["TOKEN", "OTHER"] },
            "off": { "enabled": false, "transport": "http", "url": "http://y" },
            "omps": { "enabled": true, "transport": "http", "url": "http://z" },
            "empty": { "enabled": true, "transport": "stdio" },
            "waits": { "enabled": true, "transport": "stdio", "command": "npx", "args": ["-y", "a@1", "<folder>"] },
        } });
        let found = servers(&config, &json!({ "tokens": { "mcp:git:TOKEN": "t", "mcp:web:OTHER": "no", "mcp:key:BEARER_TOKEN": "k" } }), &json!({ "mcpServers": { "omps": {} } }));
        assert_eq!(Value::Object(found), json!({ "web": { "url": "http://x/mcp" }, "key": { "url": "http://k/mcp", "headers": { "Authorization": "Bearer k" } }, "git": { "command": "npx", "args": ["-y"], "env": { "A": "1", "TOKEN": "t" }, "cwd": home() } }));
    }
}
