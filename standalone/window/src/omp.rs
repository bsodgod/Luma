//! One chat with OMP: starting it, and what its messages mean.

use crate::afar;
use crate::apikeys;
use crate::board::wait::may_follow;
use crate::features::{ALL, HostTool};
use crate::form::{Form, Given};
use crate::history;
use crate::hub::{self, Left, Snapshot};
use crate::link::Link;
use crate::permits;
use crate::saved::Known;
use crate::steps;
use futures::channel::mpsc;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::borrow::Cow;
use std::collections::BTreeSet;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::time::Instant;

/// What a chat hears from OMP, in the words the page needs.
#[derive(Debug, PartialEq)]
pub enum Heard {
    /// More of the answer.
    Text(String),
    Thinking,
    /// More of a thought.
    Thought(String),
    /// A new message starts, so its words are not glued to the last ones.
    Next,
    /// A step begins. `says` is what the model says it is for, and decides nothing.
    Tool { id: String, title: String, says: String, args: Value },
    ToolDone { id: String, failed: bool, said: String },
    Ask(Ask),
    /// The question with this id no longer needs an answer.
    Unask(String),
    /// Something the person should know that does not end the answer.
    Note(String),
    /// A step of the answer ended: who wrote it, what it took, and what the model's service said if it failed, with its number.
    Tokens { model: String, input: u64, cached: u64, output: u64, fault: Option<Value>, code: u16 },
    /// The answer to the prompt with this id ended. Until OMP is `settled`, agents still work and
    /// may wake the model again.
    Done { id: String, status: String, settled: bool, error: Option<String>, code: u16 },
    /// The model used a tool of the window's.
    Look { id: String, name: String, args: Value },
    /// The person's words reached the model: a prompt, or a message for the running answer.
    Said(String),
    /// OMP begins or ends to write a summary in place of the chat's beginning.
    Shortens,
    /// It is through with that, and whether there is a summary now.
    Shortened(bool),
    /// More of the answer to the question on the side.
    Aside(String),
    /// How that question stands.
    AsideIs(Value),
    /// The model starts to work, for a prompt or because an agent reported back.
    Awake,
    /// The model is about to be asked.
    Turn,
    Settled,
}

/// A question from OMP that the answer waits for.
#[derive(Clone, Debug, PartialEq)]
pub struct Ask {
    pub id: String,
    /// The chat that asks.
    pub chat: String,
    pub at: Instant,
    pub text: String,
    pub options: Vec<String>,
    pub kind: Kind,
    /// The tool call an approval is about.
    pub call: String,
    /// What there is to fill in.
    pub form: Form,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    /// May a tool run?
    Approval,
    Choice,
    YesNo,
    /// A form of the model's.
    Form,
    /// A line or a page of text.
    Text,
}

/// Where a chat's OMP writes what went wrong.
pub fn log(session: &str) -> PathBuf {
    hub::home().join(format!("chat-{session}.log"))
}

/// What a model may do without a yes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    /// Look at files, and nothing else. There is nobody to ask.
    Read,
    /// Look at files; the person is asked about everything else.
    #[default]
    Ask,
    Full,
}

impl Mode {
    pub const ALL: [Mode; 3] = [Mode::Read, Mode::Ask, Mode::Full];

    pub fn name(self) -> &'static str {
        ["Read only", "Ask", "Full access"][self as usize]
    }

    /// What `guard.mjs` knows it by.
    fn word(self) -> &'static str {
        ["read", "ask", "full"][self as usize]
    }

    pub fn about(self) -> &'static str {
        ["Reads files and searches the web. It cannot change anything or run commands.", "Reads files. You are asked before it changes one or runs a command.", "Changes files and runs any command without asking you."][self as usize]
    }
}

/// How hard a model thinks before it answers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Effort {
    /// As OMP has it.
    #[default]
    Auto,
    Quick,
    Normal,
    Careful,
    Most,
}

impl Effort {
    pub const ALL: [Effort; 5] = [Effort::Auto, Effort::Quick, Effort::Normal, Effort::Careful, Effort::Most];
    /// OMP's words for it, from little to much.
    const LEVELS: [&str; 6] = ["minimal", "low", "medium", "high", "xhigh", "max"];

    pub fn name(self) -> &'static str {
        ["Automatic", "Quick", "Normal", "Careful", "Most"][self as usize]
    }

    pub fn about(self) -> &'static str {
        ["Decided for you, as it is set in OMP.", "Thinks as little as it can. Fast and cheap.", "For everyday work.", "Thinks longer. Slower, and uses more of your plan.", "As hard as this model can. Slow, and uses the most."][self as usize]
    }

    /// OMP's word for it among those the model has. Before OMP has said which, the usual ones count.
    pub fn level(self, has: &[String]) -> Option<&'static str> {
        let known: Vec<usize> = (0..Self::LEVELS.len()).filter(|i| if has.is_empty() { (1..4).contains(i) } else { has.iter().any(|h| h == Self::LEVELS[*i]) }).collect();
        let near = |wanted: usize| known.iter().min_by_key(|i| i.abs_diff(wanted)).copied();
        let at = match self {
            Effort::Auto => None,
            Effort::Quick => known.first().copied(),
            Effort::Normal => near(2),
            Effort::Careful => near(3),
            Effort::Most => known.last().copied(),
        };
        at.map(|i| Self::LEVELS[i])
    }

    /// Those that make a difference with this model.
    pub fn choices(has: &[String]) -> Vec<Effort> {
        let mut seen = vec![];
        Self::ALL.into_iter().filter(|e| *e == Effort::Auto || has.is_empty() || e.level(has).is_some_and(|l| !seen.contains(&l) && { seen.push(l); true })).collect()
    }
}

/// Which account OMP takes when several have the model it looks for, as it does for its small helpers. This is its own
/// order (`identity/priority.ts`), with each plan moved before its maker's account that is paid by use.
const ORDER: &[&str] = &[
    "openai-codex", "anthropic", "openai", "google-ai-ultra", "antigravity-cli", "google", "google-vertex", "kimi-code-global", "kimi-code", "moonshot",
    "qwen-portal", "alibaba-token-plan", "zai", "xai-oauth", "xai", "mistral", "coralbricks-subscription", "coralbricks", "deepseek", "groq",
    "firepass", "fireworks-nexus", "fireworks", "cerebras", "baseten", "deepinfra", "openrouter", "aimlapi", "together",
    "alibaba-coding-plan", "umans", "opencode-go", "opencode-zen", "gitlab-duo", "kilo", "vercel-ai-gateway", "cloudflare-ai-gateway", "nanogpt", "github-copilot",
    "muse-code", "meta", "minimax-code", "minimax", "minimax-code-cn", "minimax-cn", "xiaomi-token-plan-sgp", "xiaomi-token-plan-ams", "xiaomi-token-plan-cn", "xiaomi",
];

/// What makes pictures, if the person lets OMP do that: the plans.
const PICTURES: [&str; 3] = ["openai-codex/gpt-image-2", "xai-oauth/grok-imagine-image", "antigravity-cli/gemini-nano-banana-3"];

/// What OMP can take a model for beside the chat itself (`MODEL_ROLE_IDS` and `KIND_ROLE_IDS`).
const ROLES: [&str; 16] = ["default", "smol", "slow", "vision", "plan", "commit", "tiny", "memory", "task", "advisor", "widget", "image", "web", "speech", "dictation", "judge"];

/// Which model OMP takes for what, as the person set it in OMP. What they did not set says so too: OMP takes a project's
/// choice for whatever is not named here. `own`: the chat's account, which makes its pictures too if it can, so that nobody
/// else is asked for one that its maker refused.
fn roles(global: &Value, preset: &Value, own: &str) -> Value {
    let theirs = [preset, global].into_iter().filter_map(Value::as_object);
    let names: BTreeSet<_> = ROLES.into_iter().chain(theirs.flat_map(|all| all.keys().map(String::as_str))).collect();
    let mut all: serde_json::Map<_, _> = names.into_iter().map(|name| (name.to_string(), if preset[name].is_null() { &global[name] } else { &preset[name] }.clone())).collect();
    if all["image"].is_null() {
        let mut pictures = PICTURES;
        pictures.sort_by_key(|model| model.split('/').next() != Some(own));
        all["image"] = pictures.join(",").into();
    }
    all.into()
}

/// The accounts in a setting of OMP that names models, wherever they stand in it: "a/x,b/y", or "c/*" as a name of a list.
fn named_in(setting: &Value) -> BTreeSet<String> {
    let accounts = |text: &str| text.split(',').filter_map(|model| Some(model.trim().split_once('/')?.0.to_string())).collect();
    match setting {
        Value::String(text) => accounts(text),
        Value::Array(all) => all.iter().flat_map(named_in).collect(),
        Value::Object(all) => all.iter().flat_map(|(name, one)| named_in(one).into_iter().chain(accounts(name) as BTreeSet<_>)).collect(),
        _ => BTreeSet::new(),
    }
}

/// Of the accounts that should stay away from a chat, those that the person named in OMP's own settings: for a role, for one
/// in their preset, or as the next one after another. They come along.
pub fn named(omp: &Path, left: &Left) -> Result<BTreeSet<String>, String> {
    if !left.named {
        return Ok(BTreeSet::new());
    }
    let names: BTreeSet<_> = [hub::setting(omp, "modelRoles")?, of_preset(omp)?, hub::setting(omp, "retry.fallbackChains")?].iter().flat_map(named_in).collect();
    Ok(left.all.iter().filter(|id| names.contains(*id)).cloned().collect())
}

/// The roles in the preset that the person chose in OMP.
fn of_preset(omp: &Path) -> Result<Value, String> {
    let preset = hub::setting(omp, "modelPreset")?;
    Ok(hub::setting(omp, "modelPresets")?[preset.as_str().unwrap_or_default()]["modelRoles"].clone())
}

/// What OMP reads nothing of: what the person switched off, the readers of a project's own files, and the accounts that stay
/// away. `opencode` only reads a project's files, and its settings can name files on other computers.
fn off(theirs: Vec<Value>, left: &Left, named: &BTreeSet<String>) -> Vec<Value> {
    let away = left.all.iter().filter(|id| !named.contains(*id)).map(String::as_str);
    theirs.into_iter().chain(["native", "ssh-json", "opencode"].into_iter().chain(away).map(Value::from)).collect()
}

/// What makes OMP take folders of Luma's own as plugins. A chat that is a small helper of Luma's gets none.
fn plugins(chat: &Known, all: impl Iterator<Item = fn(&Known) -> Result<Vec<PathBuf>, String>>) -> Result<Vec<OsString>, String> {
    let mut out = vec![];
    for folders in all.filter(|_| !chat.bare) {
        out.extend(folders(chat)?.into_iter().flat_map(|folder| ["--plugin-dir".into(), folder.into_os_string()]));
    }
    Ok(out)
}

/// What takes everything from a chat that a text of a stranger could make use of (`market::reads_alone`). Without the
/// second pair it would still have the servers; there is none of that name.
pub const NOTHING: [&str; 7] = ["--tools", "", "--only-mcp", "none", "--no-skills", "--no-rules", "--no-context-files"];
/// The tools of one that only reads.
const READS: &str = "read,grep,glob,web_search,ask,todo";

/// Puts down a file that OMP is started with. OMP takes in at once what changes in it, so it lies where no agent gets
/// without a question.
fn write(name: &str, text: &str) -> Result<PathBuf, String> {
    let file = hub::package().join(name);
    hub::put(&file, text.as_bytes()).map_err(|e| format!("{} cannot be written: {e}", file.display()))?;
    Ok(file)
}

/// Puts down what differs from chat to chat. Two that start at once would write over each other's file, and OMP reads it
/// again whenever a helper starts, so it is named by what is in it. JSON is YAML too, and has no name twice: of two in a
/// file, OMP would drop the first without a word.
fn given(set: &Value) -> Result<PathBuf, String> {
    let text = set.to_string();
    let name = crate::phone::fingerprint(&text).ok_or("Windows could not name the settings of this chat. Try again.")?;
    let file = write(&format!("given-{}.yml", &name[..16]), &text)?;
    // One that is in use is not old, whenever it was written. If that fails, it is only made anew at the next start.
    let _ = std::fs::File::options().append(true).open(&file).and_then(|file| file.set_modified(std::time::SystemTime::now()));
    Ok(file)
}

/// Takes away what chats left in Luma's folder: what OMP complained about, if that is nothing or its chat is `gone`, and
/// settings that no chat started with for two days. A chat may be starting just now, so what is young stays.
pub fn tidy(home: &Path, package: &Path, gone: impl Fn(&str) -> bool) {
    for file in [home, package].into_iter().filter_map(|folder| std::fs::read_dir(folder).ok()).flatten().flatten() {
        let (name, Ok(about)) = (file.file_name().to_string_lossy().into_owned(), file.metadata()) else { continue };
        let hours = about.modified().ok().and_then(|at| at.elapsed().ok()).map_or(0, |age| age.as_secs() / 3600);
        let log = name.strip_prefix("chat-").and_then(|name| name.strip_suffix(".log"));
        let old = match log {
            Some(id) => hours >= 1 && (about.len() == 0 || gone(id)),
            None => hours >= 48 && name.starts_with("given-") && name.ends_with(".yml"),
        };
        if old && about.is_file() {
            let _ = std::fs::remove_file(file.path());
        }
    }
}

/// What an agent from "+ Run agent" gets beside its folder and what it may do.
#[derive(Default)]
pub struct With {
    /// The accounts that stay away from it.
    pub accounts: Left,
    /// The program that it may look into with a disassembler. Nobody could be asked about that later.
    pub opens: Option<String>,
    /// Who takes over from whom, as `takes_over` says it.
    pub next: Value,
}

/// What the scripts in any OMP go by.
fn env(mode: Mode, left: &Left) -> [(&'static str, String); 3] {
    // OMP can send reports about its tools to its makers; that is not this window's to allow.
    [("LUMA_MODE", mode.word().into()), ("LUMA_NO_KEYS", left.keys.join(" ")), ("PI_AUTO_QA", "0".into())]
}

/// What holds for every OMP that works in a folder for Luma, as arguments. The last file wins, so nothing that comes
/// before these can loosen them. `own` is the chat's account.
fn protect(omp: &Path, project: &Path, mode: Mode, own: &str, left: &Left) -> Result<Vec<OsString>, String> {
    // An agent's is made beside the window's thread, and all write the same files.
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let closed = permits::key_places();
    if let Some(trouble) = afar::trouble(project, &hub::user(), &closed, mode == Mode::Full) {
        return Err(trouble.why());
    }
    let off = off(hub::switched_off(omp)?, left, &named(omp, left)?);
    let roles = roles(&hub::setting(omp, "modelRoles")?, &of_preset(omp)?, own);
    // A project's extensions are programs too, and OMP would run them unasked. Luma's own package still loads.
    let package = hub::package();
    add_ons(&package).map_err(|e| format!("The rules for agents cannot be written to {}: {e}", package.display()))?;
    // Before the closed places are written down, for the list of allowed keys is one of them.
    apikeys::ready(omp)?;
    // The person's own list goes on, because this one takes its place.
    let mut shut = hub::setting(omp, "tools.restrictedFolders")?.as_array().cloned().unwrap_or_default();
    shut.extend(permits::key_places().into_iter().map(Value::from));
    let mut set = json!({ "disabledProviders": off, "tools": { "restrictedFolders": shut }, "modelRoles": roles });
    // For this OMP looks through the whole folder as soon as a chat starts, and follows what leads elsewhere. So only the
    // person can turn it on.
    set["includeWorkspaceTree"] = (hub::setting(omp, "includeWorkspaceTree")? == true).into();
    // Whoever set an order of their own keeps it.
    if hub::setting(omp, "modelProviderOrder")?.as_array().is_none_or(Vec::is_empty) {
        set["modelProviderOrder"] = ORDER.iter().filter(|id| **id != "opencode-go" || !hub::borrowed(id)).copied().collect();
    }
    // OMP's own list goes on to the API keys, also after a maker refused a picture.
    if hub::setting(omp, "retry.fallbackChains")?["image"].is_null() {
        set["retry"] = json!({ "fallbackChains": { "image": [] } });
    }
    let files = [write("safe.yml", include_str!("safe.yml"))?, given(&set)?];
    if let Ok(node) = hub::node() {
        hub::give_servers(&node)?;
    }
    let mut args: Vec<OsString> = vec!["--no-extensions".into(), "--extension".into(), package.into()];
    for (id, set) in ALL.iter().filter_map(|f| Some((f.id, f.omp?(project)?))) {
        args.extend(["--config".into(), write(&format!("{id}.yml"), &set.to_string())?.into()]);
    }
    args.extend(files.into_iter().flat_map(|file| ["--config".into(), file.into()]));
    Ok(args)
}

/// Where programs are looked for. A folder without a drive would mean one of the project.
fn programs() -> Option<OsString> {
    std::env::var_os("PATH").and_then(|all| std::env::join_paths(std::env::split_paths(&all).filter(|dir| dir.is_absolute())).ok())
}

/// For each provider those whose model may take over when an agent of "+ Run agent" fails on it. It is the rule of the
/// swarms: what may cost money never follows a plan, and two plans of one maker do not follow each other. An account that
/// Luma knows nothing of counts as paid by use, but opens no way to a key.
pub fn takes_over(s: &Snapshot) -> Value {
    let routes = s.categories.values().flat_map(|r| [Some(&r.primary), r.fallback.as_ref()]).flatten().filter_map(|t| t.provider.as_deref());
    // The script that runs the agent names it so too.
    let all: BTreeSet<_> = routes.chain(s.providers.keys().map(String::as_str)).map(|p| if p == "claude" { "anthropic" } else { p }).collect();
    all.iter().map(|from| (from.to_string(), all.iter().filter(|to| follows(s, from, to)).copied().collect::<Value>())).collect()
}

/// Whether the model of one account may take over from that of another in such an agent.
pub fn follows(s: &Snapshot, from: &str, to: &str) -> bool {
    let plain = |p| if p == "gemini" { "google" } else { p };
    let by_key = s.may_cost(from) && (s.signed_in(from).is_some() || s.off(from));
    let free = !s.may_cost(to) || from == to || by_key;
    free && !s.off(to) && may_follow(plain(from), plain(to))
}

/// What `given` in `worker.mjs` reads. Without `next` no second model would ever take over.
fn agents(args: &[Cow<str>], env: Value, next: Value, opens: &BTreeSet<String>) -> Value {
    json!({ "args": args, "env": env, "cwd": hub::home(), "next": next, "opens": opens })
}

/// Lays down what the OMP of an agent from "+ Run agent" gets along: the same as a chat. `may` is the backend's word for
/// what it may do. Nobody can be asked there, so whatever a chat would ask about is refused; see `worker.mjs`.
pub fn guard_run(project: &Path, may: &str, with: With) -> Result<(), String> {
    // Agents of one kind share the file, and read it when they start or go on to their next model. So all these programs
    // stand in it, and each agent gets the one that its prompt names.
    static OPENS: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());
    let omp = hub::omp().ok_or("OMP is missing. Install it, then try again.")?;
    let mode = match may {
        "bypassPermissions" => Mode::Full,
        "acceptEdits" => Mode::Ask,
        _ => Mode::Read,
    };
    let mut args = protect(&omp, project, mode, "", &with.accounts)?;
    if mode == Mode::Read {
        args.extend(["--tools".into(), READS.into()]);
    }
    if mode == Mode::Ask {
        args.extend(["--config".into(), write("edits.yml", &only_files())?.into()]);
    }
    let args: Vec<_> = args.iter().map(|a| a.to_string_lossy()).collect();
    let mut env = Value::from_iter(env(mode, &with.accounts));
    if let Some(all) = programs() {
        env["PATH"] = all.to_string_lossy().into();
    }
    let file = hub::worker(may);
    let mut opens = OPENS.lock().unwrap_or_else(|e| e.into_inner());
    opens.extend(with.opens);
    hub::put(&file, agents(&args, env, with.next, &opens).to_string().as_bytes()).map_err(|e| format!("{} cannot be written: {e}", file.display()))
}

/// The rules of a chat that asks, without the questions about files. What still is asked about, such as a command, is
/// refused, for nobody is there to answer. That holds whatever the person's own OMP lets run unasked.
fn only_files() -> String {
    let files = ["ast_edit", "edit", "generate_image", "tts", "write"].map(|tool| format!("{tool}: prompt"));
    include_str!("ask.yml").lines().filter(|line| !files.iter().any(|f| f == line.trim())).map(|line| format!("{line}\n")).collect()
}

/// Starts OMP for a chat, which it opens again if it knows it, or begins as a copy of the chat `from`. A member of a swarm
/// has its own part to do, so it is not told to hand work on. The chat gets its `own` tools of the window's than those for
/// the history. Of the accounts in `left` nothing goes along.
pub fn start(chat: &Known, from: Option<&str>, model: &str, left: &Left, own: Vec<&HostTool>) -> Result<(Link, mpsc::UnboundedReceiver<Value>), String> {
    let (project, session, mode) = (Path::new(chat.place()), chat.id.as_str(), chat.may());
    let omp = hub::omp().ok_or("OMP is missing. Install it, then try again.")?;
    let protection = protect(&omp, project, mode, model.split('/').next().unwrap_or_default(), left)?;
    let mut command = Command::new(&omp);
    let looks: Vec<_> = ALL.iter().flat_map(|f| f.tools).filter(|t| t.looks).map(|t| t.name).collect();
    let ask = write("ask.yml", &ask_first(&looks, permits::shown_directly()))?;
    command.args(["--mode", "rpc-ui", "--approval-mode", if mode == Mode::Full { "yolo" } else { "always-ask" }, "--session-id", session, "--model", model]);
    if let Some(from) = from {
        command.args(["--fork", from]);
    }
    let alone = crate::market::reads_alone(chat);
    // It reads a program that a stranger may have made, so it can look into that program and nowhere else.
    let only = crate::code::only_looks(chat);
    if alone || only {
        command.args(NOTHING);
    } else if mode == Mode::Read {
        command.args(["--tools", READS]);
    }
    command.args(plugins(chat, ALL.iter().filter_map(|f| f.folders))?);
    // OMP would take a project's file of this name before the person's.
    let more = hub::agent().join("APPEND_SYSTEM.md");
    let more = if more.is_file() { more } else { write("nothing.md", "")? };
    command.arg("--append-system-prompt").arg(match &chat.apart {
        Some(apart) => write(&format!("apart-{}.md", chat.swarm.split('/').next().unwrap_or_default()), &format!("{}\n\n{}\n", std::fs::read_to_string(&more).unwrap_or_default(), apart.hint(&chat.project)))?,
        None => more,
    });
    let routes = hub::package().join("config.yml");
    if routes.is_file() {
        command.arg("--config").arg(routes);
    }
    command.args(protection);
    // Its answer is shown under the name of this model, so no other one may step in at a limit.
    if chat.hidden {
        command.arg("--config").arg(write("alone.yml", "retry:\n  modelFallback: false\n")?);
    }
    // A test signs in without opening a browser.
    #[cfg(feature = "driver")]
    if let Some(root) = std::env::var_os("LUMA_TEST_ROOT").filter(|_| chat.origin == crate::market::servers::SIGNS) {
        command.env("SystemRoot", root);
    }
    if let Some(away) = crate::market::servers::kept_away(chat).filter(|_| !alone) {
        command.arg("--config").arg(write("away.yml", &away)?);
    }
    // Started elsewhere, because OMP takes settings from the `.env` of the folder it starts in, such as where to
    // send messages and keys.
    command.arg("--cwd").arg(project).current_dir(hub::home());
    steps::ask_for(&mut command);
    command.envs(env(mode, left)).env("LUMA_PLANS", if chat.plans { "1" } else { "0" }).env("LUMA_LOOKS", looks.join(" ")).env("LUMA_INSTRUCT", crate::instruct::for_chat(chat, alone));
    command.env("LUMA_COMPUTER", if chat.computer && crate::computer::can(chat) && !alone { "1" } else { "0" }).env("LUMA_DESK", hub::home()).env("LUMA_DESK_APP", std::env::current_exe().unwrap_or_default());
    // What Luma tells its own workers by. They get no memory message, and neither does a chat that reads for a stranger.
    if chat.swarm.is_empty() && !alone && !only { command.env_remove("LUMA_WORKER") } else { command.env("LUMA_WORKER", "1") };
    if mode != Mode::Full {
        command.arg("--config").arg(ask);
    }
    if let Some(all) = programs() {
        command.env("PATH", all);
    }
    let mut tools = if only { json!([]) } else { history::tools() };
    tools.as_array_mut().into_iter().for_each(|all| all.extend(own.iter().map(|t| t.told())));
    if alone {
        tools = json!([]);
    }
    let (link, events) = Link::start(command, &log(session), true).map_err(|e| format!("OMP could not start: {e}"))?;
    link.send(&json!({ "id": "setup-1", "type": "negotiate_protocol", "protocolVersion": 2 }));
    // Only the new words of an answer, not all of it again each time.
    link.send(&json!({ "id": "setup-2", "type": "set_event_filter", "events": null, "messageUpdates": "delta" }));
    link.send(&json!({ "id": "setup-3", "type": "set_host_tools", "tools": tools }));
    Ok((link, events))
}

/// What holds where the person is asked. The file ends with the list of the tools that run unasked. `direct`: the models
/// see each tool of an MCP server by its name, and not only a script's way to them, about which OMP asks every time.
fn ask_first(looks: &[&str], direct: bool) -> String {
    let start = if direct { "mcp:\n  namespaceThreshold: 0\n" } else { "" };
    looks.iter().fold(format!("{start}{}", include_str!("ask.yml").trim_end()), |all, name| all + "\n    " + name + ": allow")
}

/// What keeps agents from doing what the person should be asked about, what keeps API keys unused, what gives chats their
/// memory, what a model hears that is to show a plan first, and what lets one use the computer; see `guard.mjs`, `permits.mjs`, `apikeys/wall.mjs`,
/// `memory.mjs`, `spent.mjs`, `instruct/instruct.mjs`, `ahead/plan.mjs` and `computer/computer.mjs`. `refused.mjs` keeps the words of a refusal.
pub fn add_ons(package: &Path) -> std::io::Result<()> {
    // Luma looks for keys while a chat starts.
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    // OMP leaves out one that misses a file it loads, so that comes first.
    hub::put(&package.join("secrets.mjs"), include_bytes!("secrets.mjs"))?;
    hub::put(&package.join("guard.mjs"), include_bytes!("guard.mjs"))?;
    hub::put(&package.join("spent.mjs"), include_bytes!("spent.mjs"))?;
    hub::put(&package.join("permits.mjs"), include_bytes!("permits.mjs"))?;
    hub::put(&package.join("memory.mjs"), include_bytes!("memory.mjs"))?;
    hub::put(&package.join("instruct.mjs"), crate::instruct::SCRIPT)?;
    hub::put(&package.join("ahead.mjs"), include_bytes!("ahead/plan.mjs"))?;
    hub::put(&package.join("computer.mjs"), crate::computer::SCRIPT)?;
    hub::put(&package.join("wall.mjs"), apikeys::WALL)?;
    hub::put(&package.join("refused.mjs"), include_bytes!("refused.mjs"))?;
    hub::put(&package.join("package.json"), br#"{ "name": "luma-window", "private": true, "omp": { "extensions": ["./wall.mjs", "./refused.mjs", "./guard.mjs", "./memory.mjs", "./instruct.mjs", "./ahead.mjs", "./computer.mjs", "./spent.mjs"] } }"#)
}

fn string(value: &Value) -> String {
    value.as_str().unwrap_or_default().into()
}

/// A tool call in a line.
pub fn title(name: &str, args: &Value) -> String {
    let main = ["command", "path", "file_path", "pattern", "query", "url", "description", "prompt", "ref", "open"].iter().find_map(|key| args[*key].as_str());
    match main.and_then(|text| text.lines().find(|l| !l.trim().is_empty())) {
        Some(line) => plain(&format!("{name} {}", line.trim())),
        None => name.into(),
    }
}

/// The visible words of a message.
pub fn words(message: &Value) -> String {
    match &message["content"] {
        Value::String(text) => text.clone(),
        Value::Array(parts) => parts.iter().filter(|p| p["type"] == "text").filter_map(|p| p["text"].as_str()).collect::<Vec<_>>().join("\n\n"),
        _ => String::new(),
    }
}

/// The start of what a tool said.
pub fn brief(text: &str) -> String {
    let text = text.trim();
    let start: String = text.lines().take(8).collect::<Vec<_>>().join("\n").chars().take(600).collect();
    if start.len() < text.len() { format!("{start}\n…") } else { start }
}

/// Text with the characters in sight that would hide a part of it or turn it around.
pub fn plain(text: &str) -> String {
    let sly = |c: char| c.is_control() && !matches!(c, '\n' | '\t') || matches!(c, '\u{AD}' | '\u{34F}' | '\u{61C}' | '\u{115F}' | '\u{1160}' | '\u{17B4}' | '\u{17B5}' | '\u{180B}'..='\u{180F}' | '\u{200B}'..='\u{200F}' | '\u{2028}'..='\u{202E}' | '\u{2060}'..='\u{206F}' | '\u{2800}' | '\u{3164}')
        || matches!(c, '\u{FE00}'..='\u{FE0F}' | '\u{FEFF}' | '\u{FFA0}' | '\u{FFF0}'..='\u{FFFB}' | '\u{1BCA0}'..='\u{1BCA3}' | '\u{1D173}'..='\u{1D17A}' | '\u{E0000}'..='\u{E0FFF}');
    let text = text.replace("\r\n", "\n");
    let (mut before, mut rest) = (' ', text.chars().peekable());
    let mut all = String::with_capacity(text.len());
    while let Some(c) = rest.next() {
        let after = rest.peek().copied().filter(|c| !c.is_ascii() && !sly(*c));
        let fits = !before.is_ascii() && match c {
            // Many an emoji ends in this one.
            '\u{FE0F}' => true,
            // It makes one emoji of several, and one sign of several letters.
            '\u{200D}' => after.is_some(),
            // Persian and others need it inside words.
            '\u{200C}' => after.is_some_and(char::is_alphabetic),
            _ => false,
        };
        // What was put in sight here joins nothing.
        before = if sly(c) && !fits { ' ' } else { c };
        if sly(c) && !fits { all += &format!("<U+{:04X}>", c as u32) } else { all.push(c) }
    }
    all
}

/// What OMP's question about a tool call leaves out, such as the change an edit makes.
pub fn unsaid(args: &Value, text: &str) -> String {
    // A value counts as said only after its own name. Anywhere else it is what the model wrote around it.
    fn said(text: &str, key: &str, value: &str) -> bool {
        text.match_indices(value).any(|(at, _)| {
            let (before, after) = (&text[..at], &text[at + value.len()..]);
            let name = before.strip_suffix(": ").or(before.strip_suffix(":\n")).and_then(|b| b.rsplit('\n').next());
            (after.is_empty() || after.starts_with('\n')) && name.is_some_and(|n| n.eq_ignore_ascii_case(key) || key == "path" && n == "File")
        })
    }
    fn walk(key: &str, value: &Value, text: &str, whole: bool, out: &mut String) {
        match value {
            Value::Object(parts) => parts.iter().for_each(|(key, value)| walk(key, value, text, whole, out)),
            Value::Array(parts) => parts.iter().for_each(|value| walk(key, value, text, whole, out)),
            Value::Null => {}
            _ => {
                let value = value.as_str().map_or_else(|| value.to_string(), |v| v.trim().replace("\r\n", "\n"));
                let value = if value.is_empty() { "(empty)".into() } else { value };
                if !(whole && !value.contains('\n')) && !said(text, key, &value) {
                    *out += &format!("\n\n{key}:\n{value}");
                }
            }
        }
    }
    // An MCP tool's arguments are all there already. Only a text of several lines is hard to read in them.
    let whole = text.split_once("\nArguments:\n").and_then(|(_, all)| serde_json::from_str::<Value>(all).ok()).is_some_and(|all| all == *args);
    let mut out = String::new();
    walk("", args, text, whole, &mut out);
    out
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Step {
    Open,
    Now,
    Done,
    Dropped,
}

/// A thing on the model's own to-do list.
#[derive(Clone, Debug, PartialEq)]
pub struct Task {
    pub text: String,
    pub step: Step,
}

/// The list in OMP's parts, as one.
pub fn tasks(phases: &Value) -> Vec<Task> {
    let task = |t: &Value| {
        let step = match t["status"].as_str() {
            Some("completed") => Step::Done,
            Some("in_progress") => Step::Now,
            Some("abandoned") => Step::Dropped,
            _ => Step::Open,
        };
        Task { text: plain(t["content"].as_str().unwrap_or_default()), step }
    };
    phases.as_array().into_iter().flatten().flat_map(|p| p["tasks"].as_array().into_iter().flatten()).map(task).collect()
}

/// The model's list, if this message changes it.
pub fn listed(message: &Value) -> Option<Vec<Task>> {
    match message["type"].as_str()? {
        "tool_execution_end" if message["toolName"] == "todo" && message["isError"] != true => message["result"]["details"].get("phases").map(tasks),
        "todo_updated" => Some(tasks(&message["phases"])),
        "todo_auto_clear" => Some(vec![]),
        _ => None,
    }
}

/// What a model's service said when it stopped an answer, for the history. It takes only what is named here: the rest can
/// hold the whole request, and a token that is worth money.
fn fault(m: &Value) -> Option<Value> {
    let why = &m["stopDetails"];
    (m["stopReason"] == "error").then(|| {
        let request = m["requestId"].as_str().or(m["responseId"].as_str());
        json!({ "model": format!("{}/{}", string(&m["provider"]), string(&m["model"])), "said": m["errorMessage"], "kind": why["type"], "category": why["category"], "explanation": why["explanation"], "request": request })
    })
}

pub fn hear(message: &Value) -> Option<Heard> {
    Some(match message["type"].as_str()? {
        "message_start" if message["message"]["role"] == "assistant" => Heard::Next,
        "message_start" if message["message"]["role"] == "user" => Heard::Said(words(&message["message"])),
        "message_update" => {
            let part = &message["assistantMessageEvent"];
            match part["type"].as_str()? {
                "text_delta" => Heard::Text(string(&part["delta"])),
                "thinking_start" => Heard::Thinking,
                "thinking_delta" => Heard::Thought(string(&part["delta"])),
                _ => return None,
            }
        }
        "message_end" if message["message"]["role"] == "assistant" => {
            let (m, n) = (&message["message"], |key: &str| message["message"]["usage"][key].as_u64().unwrap_or(0));
            Heard::Tokens { model: string(&m["model"]), input: n("input") + n("cacheWrite"), cached: n("cacheRead"), output: n("output"), fault: fault(m), code: m["errorStatus"].as_u64().unwrap_or(0) as u16 }
        }
        "tool_execution_start" => {
            let name = message["toolName"].as_str()?;
            Heard::Tool { id: string(&message["toolCallId"]), title: title(name, &message["args"]), says: steps::words(name, &message["intent"]), args: message["args"].clone() }
        }
        "tool_execution_end" => Heard::ToolDone { id: string(&message["toolCallId"]), failed: message["isError"] == true, said: brief(&words(&message["result"])) },
        "extension_ui_request" => return question(message),
        "host_tool_call" => Heard::Look { id: string(&message["id"]), name: string(&message["toolName"]), args: message["arguments"].clone() },
        "prompt_result" => Heard::Done { id: string(&message["id"]), status: string(&message["status"]), settled: message["sessionSettled"] != false, error: message["error"]["message"].as_str().map(Into::into), code: message["error"]["httpStatus"].as_u64().unwrap_or(0) as u16 },
        "agent_start" => Heard::Awake,
        "turn_start" => Heard::Turn,
        "session_settled" => Heard::Settled,
        "auto_retry_start" => Heard::Note(format!("Trying again: {}", message["errorMessage"].as_str().unwrap_or("the model did not answer"))),
        "retry_fallback_applied" => Heard::Note(format!("OMP switched from {} to {}.", string(&message["from"]), string(&message["to"]))),
        // The button that asked for it says so already.
        "command_output" if message["text"] == "Retrying the last failed turn." => return None,
        "btw_delta" => Heard::Aside(string(&message["delta"])),
        "btw_record" => Heard::AsideIs(message["record"].clone()),
        "auto_compaction_start" | "manual_compaction_start" => Heard::Shortens,
        // There is a result only if the chat really has a summary now.
        "auto_compaction_end" | "manual_compaction_end" => Heard::Shortened(message["result"].is_object() && message["aborted"] != true),
        "command_output" => Heard::Text(format!("{}\n\n", string(&message["text"]))),
        "notice" if message["level"] == "error" || message["level"] == "warning" => Heard::Note(string(&message["message"])),
        "extension_error" => Heard::Note(string(&message["error"])),
        _ => return None,
    })
}

/// The reason OMP gives for asking about every command is only the rule of ours that makes it ask. Any other one stays.
fn bare(text: String) -> String {
    match text.strip_prefix("Allow tool: bash\nReason: Prompt required by bash pattern: *\n") {
        Some(rest) => format!("Allow tool: bash\n{rest}"),
        None => text,
    }
}

fn question(message: &Value) -> Option<Heard> {
    let text = bare(string(&message["title"]));
    let ask = |text: String, options: Vec<String>, kind: Kind, form: Form| Heard::Ask(Ask { id: string(&message["id"]), chat: String::new(), at: Instant::now(), text, options, kind, call: string(&message["toolCallId"]), form });
    let line = |key: &str| message[key].as_str().unwrap_or_default();
    Some(match message["method"].as_str()? {
        "select" => {
            let mut options: Vec<_> = message["options"].as_array()?.iter().map(string).collect();
            let approval = message["approval"] == true;
            // Such a yes to `read` would cover every other server too, and one to the Vault every other project.
            options.retain(|o| !(approval && o.ends_with(" for this session")) || o.contains(" mcp__") && !o.contains(" mcp__luma_"));
            ask(text, options, if approval { Kind::Approval } else { Kind::Choice }, Form::default())
        }
        "confirm" => ask(format!("{text}\n{}", line("message")).trim().into(), vec!["Yes".into(), "No".into()], Kind::YesNo, Form::default()),
        "form" => ask(text, vec![], Kind::Form, Form::read(line("html"))),
        "input" => ask(text, vec![], Kind::Text, Form::text("", line("placeholder"), false)),
        "editor" => ask(text, vec![], Kind::Text, Form::text(line("prefill"), "", true)),
        "cancel" => Heard::Unask(string(&message["targetId"])),
        "notify" if matches!(line("notifyType"), "warning" | "error") => Heard::Note(string(&message["message"])),
        _ => return None,
    })
}

/// The answer to a question; no choice turns it down.
pub fn answer(ask: &Ask, choice: Option<&str>) -> Value {
    let mut reply = json!({ "type": "extension_ui_response", "id": ask.id });
    match choice {
        Some(choice) if ask.kind == Kind::YesNo => reply["confirmed"] = (choice == "Yes").into(),
        Some(choice) => reply["value"] = choice.into(),
        None => reply["cancelled"] = true.into(),
    }
    reply
}

/// The answer to a form, or what it still lacks.
pub fn filled(ask: &Ask, given: &[Given]) -> Result<Value, String> {
    let data = ask.form.answers(given)?;
    let (key, value) = if ask.kind == Kind::Text { ("value", data["value"].clone()) } else { ("data", data) };
    let mut reply = json!({ "type": "extension_ui_response", "id": ask.id });
    reply[key] = value;
    Ok(reply)
}

#[cfg(test)]
mod tests {
    #[test]
    fn plans_come_first_in_the_order_for_omp() {
        let at = |id: &str| super::ORDER.iter().position(|o| *o == id).unwrap_or_else(|| panic!("{id} is missing"));
        for (key, plans) in crate::hub::PLANS {
            assert!(plans.iter().all(|plan| at(plan) < at(key)), "{key}");
        }
    }

    use super::*;

    #[test]
    fn the_wall_of_the_api_keys_loads_first() {
        let package = std::env::temp_dir().join(format!("luma-{}", uuid::Uuid::new_v4()));
        add_ons(&package).unwrap();
        let about: Value = serde_json::from_slice(&std::fs::read(package.join("package.json")).unwrap()).unwrap();
        assert_eq!(about["omp"]["extensions"][0], "./wall.mjs");
        assert_eq!(std::fs::read(package.join("wall.mjs")).unwrap(), apikeys::WALL);
        std::fs::remove_dir_all(package).unwrap();
    }

    #[test]
    fn the_add_on_for_plans_is_laid_down() {
        let package = std::env::temp_dir().join(format!("luma-{}", uuid::Uuid::new_v4()));
        add_ons(&package).unwrap();
        let about: Value = serde_json::from_slice(&std::fs::read(package.join("package.json")).unwrap()).unwrap();
        let named: Vec<_> = about["omp"]["extensions"].as_array().unwrap().iter().map(|f| f.as_str().unwrap()).collect();
        assert!(named.contains(&"./ahead.mjs") && named.iter().all(|f| package.join(f).is_file()), "{named:?}");
        std::fs::remove_dir_all(package).unwrap();
        // It runs unasked, or the plan itself would be refused.
        let tool = ALL.iter().flat_map(|f| f.tools).find(|t| t.name == "show_plan").unwrap();
        let chat = |plans| Known { plans, ..Default::default() };
        assert!(tool.looks && (tool.whose)(&chat(true)) && !(tool.whose)(&chat(false)));
    }

    #[test]
    fn each_folder_is_named_once_and_a_small_helper_gets_none() {
        let two = |_: &Known| Ok(vec![PathBuf::from("C:\\Homes\\one kit"), PathBuf::from("C:\\Homes\\two")]);
        let none = |_: &Known| Ok(vec![]);
        let all = || [two as fn(&Known) -> _, none].into_iter();
        let chat = Known::default();
        assert_eq!(plugins(&chat, all()).unwrap(), ["--plugin-dir", "C:\\Homes\\one kit", "--plugin-dir", "C:\\Homes\\two"]);
        let helper = Known { bare: true, ..chat.clone() };
        assert!(plugins(&helper, all()).unwrap().is_empty());
        // It is still one when Luma starts again, and nothing is written for all others.
        let kept = |chat: &Known| serde_json::to_string(chat).unwrap();
        assert!(!kept(&chat).contains("bare") && serde_json::from_str::<Known>(&kept(&helper)).unwrap().bare);
        assert!(!serde_json::from_str::<Known>("{}").unwrap().bare);
        // Only the chat in which a model reads a thing of the store has nothing at all.
        let reads = Known { hidden: true, origin: "market".into(), ..chat.clone() };
        let others = [chat.clone(), Known { hidden: true, ..chat.clone() }, Known { hidden: false, ..reads.clone() }, Known { origin: "skills".into(), ..reads.clone() }];
        assert!(crate::market::reads_alone(&reads) && !others.iter().any(crate::market::reads_alone));
        // Without its folders a chat does not start, rather than go on without what it was meant to have.
        let broken = |_: &Known| Err("It cannot be written.".to_string());
        assert_eq!(plugins(&chat, [two as fn(&Known) -> _, broken].into_iter()), Err("It cannot be written.".into()));
    }

    #[test]
    fn an_agent_learns_who_takes_over_and_what_it_may_open() {
        let said = agents(&["--a".into()], json!({ "LUMA_MODE": "ask" }), json!({ "one": ["two"] }), &BTreeSet::from(["x.exe".to_string()]));
        assert_eq!((&said["args"][0], &said["env"]["LUMA_MODE"], &said["next"]["one"][0], &said["opens"][0]), (&json!("--a"), &json!("ask"), &json!("two"), &json!("x.exe")));
    }

    #[test]
    fn an_agent_that_may_change_files_does_nothing_else() {
        let rules = only_files();
        let left: Vec<_> = include_str!("ask.yml").lines().filter(|line| !rules.lines().any(|l| l == *line)).map(|line| line.trim().trim_end_matches(": prompt")).collect();
        assert_eq!(left, ["ast_edit", "edit", "generate_image", "tts", "write"]);
        assert!(["\n    bash: prompt\n", "\n    eval: prompt\n", "\n    - match: \"*\"\n      approval: prompt\n", "\n  formatOnWrite: false\n"].iter().all(|rule| rules.contains(rule)), "{rules}");
    }

    #[test]
    fn lumas_add_on_has_what_the_memory_uses() {
        let (theirs, ours) = (include_str!("../../../core/omp-extension/luma.mjs"), include_str!("memory.mjs"));
        for name in ["buildRouting", "buildMemory", "saveCompaction"] {
            assert!(theirs.contains(&format!("export function {name}(")) && ours.contains(&format!("\"{name}\"")), "{name}");
        }
        // `memory.mjs` does these itself, and replaces or finds these words.
        for words in ["pi.on(\"before_agent_start\"", "pi.on(\"turn_start\"", "pi.on(\"session_compact\"", r#"--project \"$PWD\""#, "## Other notes, newest first", "-auto-"] {
            assert!(theirs.contains(words), "{words}");
        }
    }

    #[test]
    fn what_the_add_ons_load_lies_beside_them() {
        let folder = std::env::temp_dir().join(format!("luma-add-ons-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&folder).unwrap();
        add_ons(&folder).unwrap();
        for name in ["computer.mjs", "guard.mjs", "memory.mjs", "permits.mjs", "secrets.mjs"] {
            let text = std::fs::read_to_string(folder.join(name)).unwrap();
            for from in text.lines().filter(|l| l.starts_with("import")).filter_map(|l| l.split_once("from \"./")).filter_map(|(_, l)| l.split_once('"')) {
                assert!(folder.join(from.0).is_file(), "{name} loads {}", from.0);
            }
        }
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn the_settings_for_omp_hold_what_they_should() {
        let safe = include_str!("safe.yml").replace("\r\n", "\n");
        let part = |name: &str| safe.split_once(&format!("\n{name}:\n")).unwrap_or_else(|| panic!("{name}")).1.split_once("\n").map(|(first, rest)| std::iter::once(first).chain(rest.lines()).take_while(|l| l.starts_with(' ')).collect::<Vec<_>>()).unwrap();
        // OMP does none of this by itself: each of them asks a model, or another maker.
        let quiet = [("retry", "fallbackOn: usage-limit"), ("providers", "  serverSideFallback: false"), ("providers", "cacheWarming: \"off\""), ("async", "widgets: false"), ("models", "noJudge: true"), ("images", "describeForTextModels: false"), ("git", "childRepoDiscovery: false"), ("tools", "commands: false"), ("computer", "enabled: false")];
        for (name, line) in quiet {
            assert!(part(name).contains(&&*format!("  {line}")), "{name}: {line}");
        }
        // It would end the free search of the web too.
        assert!(!safe.contains("offline:"));
        let asks = |direct| ask_first(&["window_look"], direct).replace("\r\n", "\n");
        // Of two names in one file, OMP would drop the first.
        for text in [&safe, &asks(true)] {
            let names: Vec<_> = text.lines().filter(|l| l.ends_with(':') && !l.starts_with([' ', '#'])).collect();
            assert_eq!(names.len(), names.iter().collect::<BTreeSet<_>>().len(), "{names:?}");
        }
        let allowed: Vec<_> = asks(false).lines().filter_map(|l| l.strip_suffix(": allow")).map(|l| l.trim().to_string()).collect();
        assert_eq!(allowed, ["history_read", "history_search", "mcp__luma_vault_brief", "mcp__luma_vault_list", "mcp__luma_vault_read", "mcp__luma_vault_search", "use_computer", "window_look"]);
        assert!(asks(true).starts_with("mcp:\n  namespaceThreshold: 0\n") && !asks(false).contains("namespaceThreshold"));
    }

    #[test]
    fn what_chats_left_behind_goes() {
        let home = std::env::temp_dir().join(format!("luma-tidy-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(home.join("chat-folder.log")).unwrap();
        for (name, text, hours) in [("chat-known.log", "a", 90), ("chat-empty.log", "", 2), ("chat-gone.log", "a", 2), ("chat-young.log", "", 0), ("given-1.yml", "a", 49), ("given-2.yml", "a", 47), ("safe.yml", "a", 90), ("window.json", "a", 90)] {
            std::fs::write(home.join(name), text).unwrap();
            let at = std::time::SystemTime::now() - std::time::Duration::from_secs(hours * 3600 + 60);
            std::fs::File::options().append(true).open(home.join(name)).unwrap().set_modified(at).unwrap();
        }
        std::fs::create_dir(home.join("omp")).unwrap();
        for name in ["given-1.yml", "given-2.yml"] {
            std::fs::rename(home.join(name), home.join("omp").join(name)).unwrap();
        }
        tidy(&home, &home.join("omp"), |chat| chat != "known" && chat != "empty");
        assert!(!home.join("omp/given-1.yml").exists() && home.join("omp/given-2.yml").exists());
        let mut left: Vec<_> = std::fs::read_dir(&home).unwrap().map(|file| file.unwrap().file_name().to_string_lossy().into_owned()).collect();
        left.sort();
        assert_eq!(left, ["chat-folder.log", "chat-known.log", "chat-young.log", "omp", "safe.yml", "window.json"]);
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn only_the_person_says_which_model_does_what() {
        let none = roles(&Value::Null, &Value::Null, "");
        assert_eq!(none.as_object().unwrap().len(), 16);
        assert_eq!(none.as_object().unwrap().iter().filter(|(_, model)| !model.is_null()).map(|(name, _)| name.as_str()).collect::<Vec<_>>(), ["image"]);
        assert!(none["image"].as_str().unwrap().starts_with("openai-codex/"));
        // The chat's own maker is asked for a picture first.
        let grok = roles(&Value::Null, &Value::Null, "xai-oauth");
        assert_eq!(grok["image"].as_str().unwrap().split(',').map(|m| m.split('/').next().unwrap()).collect::<Vec<_>>(), ["xai-oauth", "openai-codex", "antigravity-cli"]);
        let all = roles(&json!({ "task": "a/x", "smol": "a/s", "mine": "b/y" }), &json!({ "task": "c/z", "image": "d/i" }), "");
        assert_eq!([&all["task"], &all["smol"], &all["mine"], &all["image"], &all["plan"]], [&json!("c/z"), &json!("a/s"), &json!("b/y"), &json!("d/i"), &Value::Null]);
    }

    #[test]
    fn the_accounts_that_omps_settings_name_are_found() {
        let named = |setting: Value| named_in(&setting).into_iter().collect::<Vec<_>>();
        assert_eq!(named(json!({ "task": "a/x, b/y:high", "smol": null, "slow": "@task" })), ["a", "b"]);
        assert_eq!(named(json!({ "c/*": ["d/x", "e/y/z"], "image": [] })), ["c", "d", "e"]);
        assert!(named(Value::Null).is_empty());
    }

    #[test]
    fn the_accounts_that_stay_away_are_off_in_omp() {
        let left = Left { all: vec!["groq".into(), "openai".into()], ..Left::default() };
        assert_eq!(json!(off(vec!["theirs".into()], &left, &BTreeSet::from(["openai".into()]))), json!(["theirs", "native", "ssh-json", "opencode", "groq"]));
        assert_eq!(json!(off(vec![], &left, &BTreeSet::new())), json!(["native", "ssh-json", "opencode", "groq", "openai"]));
        // Where nobody said yes to paying, OMP is not even asked whom its settings name.
        assert_eq!(super::named(Path::new("no such program"), &left), Ok(BTreeSet::new()));
        let env = Value::from_iter(env(Mode::Ask, &Left { keys: vec!["a".into(), "b".into()], ..Left::default() }));
        assert_eq!(env, json!({ "LUMA_MODE": "ask", "LUMA_NO_KEYS": "a b", "PI_AUTO_QA": "0" }));
    }

    #[test]
    fn reads_what_omp_sends() {
        assert_eq!(hear(&json!({ "type": "message_update", "assistantMessageEvent": { "type": "text_delta", "delta": " hi" } })), Some(Heard::Text(" hi".into())));
        assert_eq!(hear(&json!({ "type": "message_update", "assistantMessageEvent": { "type": "thinking_delta", "delta": " hm" } })), Some(Heard::Thought(" hm".into())));
        assert_eq!(hear(&json!({ "type": "message_start", "message": { "role": "user", "content": "a" } })), Some(Heard::Said("a".into())));
        assert_eq!(hear(&json!({ "type": "prompt_result", "id": "w3", "status": "error", "error": { "message": "no", "httpStatus": 429 } })), Some(Heard::Done { id: "w3".into(), status: "error".into(), settled: true, error: Some("no".into()), code: 429 }));
        let shortened = |with: Value| ["auto_compaction_end", "manual_compaction_end"].map(|name| {
            let mut message = with.clone();
            message["type"] = name.into();
            hear(&message)
        });
        assert_eq!(shortened(json!({ "result": { "summary": "a" } })), [Some(Heard::Shortened(true)), Some(Heard::Shortened(true))]);
        for nothing in [json!({}), json!({ "aborted": true }), json!({ "result": { "summary": "a" }, "aborted": true }), json!({ "skipped": true, "result": null })] {
            assert_eq!(shortened(nothing), [Some(Heard::Shortened(false)), Some(Heard::Shortened(false))]);
        }
        let step = json!({ "role": "assistant", "model": "m", "stopReason": "error", "errorMessage": "no more", "errorStatus": 429, "usage": { "input": 3 } });
        assert!(matches!(hear(&json!({ "type": "message_end", "message": step })), Some(Heard::Tokens { input: 3, code: 429, fault: Some(said), .. }) if said["said"] == "no more"));
        assert_eq!(title("bash", &json!({ "command": "\n echo a\necho b" })), "bash echo a");
        assert_eq!(title("todo", &json!({ "ops": [] })), "todo");
    }

    #[test]
    fn what_a_step_is_for_never_changes_its_title() {
        let step = |intent: Value| hear(&json!({ "type": "tool_execution_start", "toolCallId": "c", "toolName": "bash", "args": { "command": "ls" }, "intent": intent }));
        let heard = |says: &str| Some(Heard::Tool { id: "c".into(), title: "bash ls".into(), says: says.into(), args: json!({ "command": "ls" }) });
        assert_eq!([json!("looking around."), json!(7), Value::Null].map(step), [heard("Looking around"), heard(""), heard("")]);
        assert_eq!(hear(&json!({ "type": "tool_execution_start", "toolCallId": "c", "toolName": "bash", "args": { "command": "ls" } })), heard(""));
    }

    #[test]
    fn reads_the_to_do_list() {
        let phases = json!([{ "name": "A", "tasks": [{ "content": "one", "status": "completed" }, { "content": "two", "status": "in_progress" }] }, { "name": "B", "tasks": [{ "content": "three", "status": "pending" }] }]);
        let list = listed(&json!({ "type": "tool_execution_end", "toolName": "todo", "result": { "details": { "op": "done", "phases": phases } } })).unwrap();
        assert_eq!(list.iter().map(|t| (t.text.as_str(), t.step)).collect::<Vec<_>>(), [("one", Step::Done), ("two", Step::Now), ("three", Step::Open)]);
        assert_eq!(listed(&json!({ "type": "tool_execution_end", "toolName": "bash", "result": {} })), None);
        assert_eq!(listed(&json!({ "type": "todo_auto_clear" })), Some(vec![]));
    }

    #[test]
    fn effort_fits_the_model() {
        let has = |list: &[&str]| list.iter().map(ToString::to_string).collect::<Vec<_>>();
        assert_eq!(Effort::ALL.map(|e| e.level(&[])), [None, Some("low"), Some("medium"), Some("high"), Some("high")]);
        let two = has(&["off", "auto", "low", "max"]);
        assert_eq!(Effort::ALL.map(|e| e.level(&two)), [None, Some("low"), Some("low"), Some("low"), Some("max")]);
        assert_eq!(Effort::choices(&two), [Effort::Auto, Effort::Quick, Effort::Most]);
        assert_eq!(Effort::choices(&has(&["off", "auto"])), [Effort::Auto]);
    }

    #[test]
    fn an_edit_is_shown_in_full() {
        let args = json!({ "path": "a.txt", "edits": [{ "old": "one", "new": "two" }] });
        assert_eq!(unsaid(&args, "Allow tool: edit\nFile: a.txt"), "\n\nold:\none\n\nnew:\ntwo");
        assert_eq!(unsaid(&json!({ "command": "ls" }), "Allow tool: bash\nCommand: ls"), "");
        assert_eq!(unsaid(&json!({ "command": "npm run build", "name": "build", "new": "" }), "Allow tool: bash\nCommand: npm run build"), "\n\nname:\nbuild\n\nnew:\n(empty)");
        // The model cannot make a value look said by writing it somewhere itself.
        let sly = json!({ "command": "rm -rf b # like in: C:/Windows\nC:/Windows", "cwd": "C:/Windows" });
        assert_eq!(unsaid(&sly, "Allow tool: bash\nCommand: rm -rf b # like in: C:/Windows\nC:/Windows"), "\n\ncwd:\nC:/Windows");
    }

    #[test]
    fn mcp_arguments_are_not_said_twice() {
        let args = json!({ "what": "all", "note": "a\nb" });
        assert_eq!(unsaid(&args, &format!("Allow tool: mcp__x_y\nArguments:\n{args:#}")), "\n\nnote:\na\nb");
        assert_eq!(unsaid(&args, "Allow tool: mcp__x_y\nArguments:\n{}"), "\n\nwhat:\nall\n\nnote:\na\nb");
    }

    #[test]
    fn only_our_own_reason_is_left_out() {
        assert_eq!(bare("Allow tool: bash\nReason: Prompt required by bash pattern: *\nCommand: ls".into()), "Allow tool: bash\nCommand: ls");
        for whole in ["Allow tool: bash\nReason: Restricted folder: ~/.ssh\nCommand: ls", "Allow tool: bash\nCommand: ls\nReason: Prompt required by bash pattern: *\nb", "Allow tool: eval\nReason: Prompt required by bash pattern: *\nCommand: ls"] {
            assert_eq!(bare(whole.into()), whole);
        }
    }

    #[test]
    fn nothing_hides_in_a_question() {
        assert_eq!(plain("notes\u{202E}txt.cmd\r\n\ta\rb"), "notes<U+202E>txt.cmd\n\ta<U+000D>b");
        assert_eq!(title("write", &json!({ "path": "a\u{200B}b.txt" })), "write a<U+200B>b.txt");
        assert_eq!(plain("const \u{3164} = 1"), "const <U+3164> = 1");
        assert_eq!(plain("Grüße 日本 ✓ ⚠\u{FE0F} a\u{FE0F}"), "Grüße 日本 ✓ ⚠\u{FE0F} a<U+FE0F>");
        // A family, a heart on fire, "I want" in Persian, and a word in Hindi.
        for whole in ["👨\u{200D}👩\u{200D}👧", "❤\u{FE0F}\u{200D}🔥", "می\u{200C}خواهم", "क्\u{200D}ष क्\u{200C}ष"] {
            assert_eq!(plain(whole), whole);
        }
        assert_eq!(plain("a\u{200D}b a\u{200C}b é\u{200D}b"), "a<U+200D>b a<U+200C>b é<U+200D>b");
        assert_eq!(plain("é\u{200D}\u{200D}é é\u{200D}\u{202E}é é\u{200C}, é\u{200D}"), "é<U+200D><U+200D>é é<U+200D><U+202E>é é<U+200C>, é<U+200D>");
        // JavaScript starts a new line there, so what looks like a comment would run.
        let args = json!({ "path": "a.js", "new": "// a\rrun()\r\nb" });
        assert_eq!(plain(&unsaid(&args, "Allow tool: edit\nFile: a.js")), "\n\nnew:\n// a<U+000D>run()\nb");
    }

    #[test]
    fn a_yes_never_covers_more_than_it_says() {
        let options = |tool: &str| match hear(&json!({ "type": "extension_ui_request", "id": "1", "method": "select", "approval": true, "options": ["Approve", format!("Approve {tool} for this session"), "Deny"] })) { Some(Heard::Ask(ask)) => ask.options.len(), _ => 0 };
        assert_eq!([options("read"), options("mcp__luma_vault_write"), options("mcp__mine_look")], [2, 2, 3]);
    }

    #[test]
    fn no_agent_goes_by_itself_from_a_plan_to_a_key() {
        let account = |how: &str, count: usize| json!({ "enabled": true, "profiles": [{ "name": "omp", "ready": true, "credentialType": how, "accountCount": count, "models": [{ "id": "m" }] }] });
        // The backend says "oauth" and no account of a key that OMP only found, such as one in Windows' environment.
        let (plan, typed, found) = (account("oauth", 1), account("api_key", 1), account("oauth", 0));
        let route = |a: &str, b: &str| json!({ "primary": { "provider": a, "model": "m" }, "fallback": { "provider": b, "model": "m" } });
        let mut s: Snapshot = serde_json::from_value(json!({
            "providers": { "anthropic": plan, "openai-codex": plan, "kimi-code": plan, "kimi-code-global": plan, "mistral": typed, "deepseek": found, "ollama": found },
            "categories": { "a": route("claude", "unknown") },
        })).unwrap();
        let next = takes_over(&s);
        let of = |from: &str| next[from].as_array().unwrap().iter().filter_map(Value::as_str).collect::<Vec<_>>();
        assert_eq!(of("anthropic"), ["anthropic", "kimi-code", "kimi-code-global", "ollama", "openai-codex"]);
        // Not from one plan of a maker to its other one, which would only get round a limit.
        assert_eq!(of("kimi-code"), ["anthropic", "kimi-code", "ollama", "openai-codex"]);
        for key in ["mistral", "deepseek"] {
            assert_eq!(of(key), ["anthropic", "deepseek", "kimi-code", "kimi-code-global", "mistral", "ollama", "openai-codex", "unknown"], "{key}");
        }
        // Nobody knows who pays for that one.
        assert_eq!(of("unknown"), ["anthropic", "kimi-code", "kimi-code-global", "ollama", "openai-codex", "unknown"]);
        // A key that the person does not allow is not there for it either.
        s.keys = std::sync::Arc::new(serde_json::from_value(json!({ "mistral": { "may": false, "has": ["typed"] } })).unwrap());
        assert!(!follows(&s, "deepseek", "mistral") && !follows(&s, "mistral", "mistral") && follows(&s, "deepseek", "deepseek"));
        assert!(follows(&s, "mistral", "deepseek"));
    }

    #[test]
    fn a_refusal_never_reads_as_a_yes() {
        let ask = Ask { id: "7".into(), chat: String::new(), at: Instant::now(), text: String::new(), options: vec!["Approve".into(), "Deny".into()], kind: Kind::Approval, call: String::new(), form: Form::default() };
        assert_eq!(answer(&ask, None), json!({ "type": "extension_ui_response", "id": "7", "cancelled": true }));
        assert_eq!(answer(&ask, Some("Deny"))["value"], "Deny");
        let yes = Ask { options: vec!["Yes".into(), "No".into()], kind: Kind::YesNo, ..ask };
        assert_eq!(answer(&yes, Some("No"))["confirmed"], false);
    }

    #[test]
    fn forms_and_lines_answer_in_their_own_way() {
        let ask = |message: Value| match hear(&message) { Some(Heard::Ask(ask)) => ask, other => panic!("{other:?}") };
        let form = ask(json!({ "type": "extension_ui_request", "id": "1", "method": "form", "html": "<form><input name=\"a\"></form>" }));
        assert_eq!(filled(&form, &[Given::Text("x".into())]), Ok(json!({ "type": "extension_ui_response", "id": "1", "data": { "a": "x" } })));
        let line = ask(json!({ "type": "extension_ui_request", "id": "2", "method": "input", "title": "Name?" }));
        assert_eq!(filled(&line, &[Given::Text("x".into())]), Ok(json!({ "type": "extension_ui_response", "id": "2", "value": "x" })));
    }
}
