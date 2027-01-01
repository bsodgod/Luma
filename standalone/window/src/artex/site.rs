//! Talks to a running Artex. It is a program of its own, on this PC or another, and Luma has nothing of it but its address.

use crate::{hub, update};
use serde::{Deserialize, Deserializer, de::DeserializeOwned};
use serde_json::{Value, json};
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// In bytes. A list of findings with their evidence may be long.
const LARGEST: u64 = 20_000_000;
const PATIENCE: Duration = Duration::from_secs(40);
/// The same for a file that the person saves.
const LARGEST_FILE: u64 = 1_000_000_000;
const PATIENCE_FILE: Duration = Duration::from_secs(600);

#[derive(Clone, Debug, PartialEq)]
pub enum Why {
    /// It wants the person to sign in again.
    SignIn,
    Said(String),
}

impl Why {
    pub fn words(self) -> String {
        match self {
            Why::SignIn => "Artex no longer takes this sign-in. Sign in again.".into(),
            Why::Said(text) => text,
        }
    }
}

pub type Told<T> = Result<T, Why>;

/// Where it is, and what shows who asks.
#[derive(Clone)]
pub struct Site {
    pub address: String,
    pub token: String,
}

/// Whether nobody outside of a home or an office can be at this name.
fn near(host: &str) -> bool {
    match host.trim_matches(['[', ']']).parse::<IpAddr>() {
        // Those of 100.64 are Tailscale's, which encrypts by itself.
        Ok(IpAddr::V4(ip)) => ip.is_loopback() || ip.is_private() || (ip.octets()[0] == 100 && ip.octets()[1] & 0xc0 == 64),
        Ok(IpAddr::V6(ip)) => ip.is_loopback() || ip.segments()[0] & 0xfe00 == 0xfc00,
        Err(_) => host == "localhost" || host.ends_with(".localhost") || host.ends_with(".local") || !host.contains('.'),
    }
}

/// The address as it is used, or what is wrong with it.
pub fn address(typed: &str) -> Result<String, String> {
    let typed = typed.trim().trim_end_matches('/').to_ascii_lowercase();
    let whole = if typed.contains("://") { typed } else { format!("http://{typed}") };
    let wrong = || "Write the address as your browser shows it, such as http://127.0.0.1:8787.".to_string();
    let (kind, rest) = whole.split_once("://").ok_or_else(wrong)?;
    let (host, port) = match rest.strip_prefix('[') {
        Some(six) => six.split_once(']').map(|(ip, port)| (&rest[..ip.len() + 2], port)).ok_or_else(wrong)?,
        None => rest.find(':').map_or((rest, ""), |at| rest.split_at(at)),
    };
    let named = match host.strip_prefix('[') {
        Some(six) => matches!(six.trim_end_matches(']').parse(), Ok(IpAddr::V6(_))),
        None => !host.is_empty() && host.bytes().all(|b| b.is_ascii_alphanumeric() || b".-".contains(&b)),
    };
    let numbered = port.is_empty() || port.strip_prefix(':').and_then(|p| p.parse::<u16>().ok()).is_some_and(|p| p > 0);
    if !named || !numbered || !["http", "https"].contains(&kind) {
        return Err(wrong());
    }
    if kind == "http" && !near(host) {
        return Err("This address is on the internet, and http would show your password to others on the way. Use https.".into());
    }
    Ok(whole)
}

/// A text in quotes as curl's settings have it.
fn quoted(text: &str) -> String {
    let text = text.replace('\\', "\\\\").replace('"', "\\\"");
    format!("\"{}\"", text.chars().filter(|c| !c.is_control()).collect::<String>())
}

/// What its answer comes to.
pub(super) fn read(code: u32, body: &str, signed: bool) -> Told<Value> {
    let said = serde_json::from_str::<Value>(body);
    let error = || said.as_ref().ok().and_then(|v| v["error"].as_str()).unwrap_or_default().chars().take(400).collect::<String>();
    match code {
        200..300 => said.map_err(|_| Why::Said("What answers there is not Artex.".into())),
        401 if signed => Err(Why::SignIn),
        // It would get the sign-in of another place.
        300..=399 => Err(Why::Said("This address leads on to another one. Use that one.".into())),
        404 if error().is_empty() => Err(Why::Said("What answers there is not Artex, or a version that Luma does not know.".into())),
        _ if error().is_empty() => Err(Why::Said(format!("Artex answered with error {code}."))),
        _ => Err(Why::Said(format!("Artex says: {}", error()))),
    }
}

impl Site {
    /// Asks once. This waits, so it belongs in the background.
    pub fn ask(&self, method: &str, path: &str, body: Option<&Value>) -> Told<Value> {
        let (code, said) = self.raw(method, path, body)?;
        read(code, &said, !self.token.is_empty())
    }

    /// The number of the answer, and what stands in it.
    pub(super) fn raw(&self, method: &str, path: &str, body: Option<&Value>) -> Told<(u32, String)> {
        let text = self.curl(method, path, body, LARGEST, PATIENCE, &["-w", "\n%{http_code}"])?;
        let (body, code) = text.rsplit_once('\n').unwrap_or(("", &text));
        Ok((code.trim().parse().unwrap_or(0), body.to_string()))
    }

    /// Saves what stands at `path` as a file, and says whether that is all of it.
    pub(super) fn fetch(&self, path: &str, to: &Path) -> Told<bool> {
        let fail = |e: std::io::Error| Why::Said(format!("The file could not be written: {e}"));
        // What stood there before is replaced only once all of the new one is there.
        let mut part = to.as_os_str().to_owned();
        part.push(".part");
        let part = PathBuf::from(part);
        let said = self.curl("GET", path, None, LARGEST_FILE, PATIENCE_FILE, &["-w", "%{http_code} %header{x-artex-har-truncated}", "-o", &part.to_string_lossy()]);
        let done = said.and_then(|said| {
            let (code, cut) = said.trim().split_once(' ').unwrap_or((said.trim(), ""));
            let code = code.parse().unwrap_or(0);
            if code != 200 {
                let text = std::fs::read(&part).unwrap_or_default();
                read(code, &String::from_utf8_lossy(&text[..text.len().min(4_000)]), true)?;
                return Err(Why::Said(format!("Artex answered with {code}.")));
            }
            // An empty file is none to curl.
            if !part.exists() {
                std::fs::write(&part, "").map_err(fail)?;
            }
            std::fs::rename(&part, to).map_err(fail)?;
            // Windows then knows that it came from elsewhere. Not every disk can keep that.
            let mut mark = to.as_os_str().to_owned();
            mark.push(":Zone.Identifier");
            let _ = std::fs::write(mark, "[ZoneTransfer]\r\nZoneId=3\r\n");
            Ok(cut.trim() != "true")
        });
        let _ = std::fs::remove_file(&part);
        done
    }

    fn curl(&self, method: &str, path: &str, body: Option<&Value>, largest: u64, patience: Duration, more: &[&str]) -> Told<String> {
        let mut command = update::of_windows("curl.exe");
        command.args(["-q", "-sS", "--globoff", "--noproxy", "*", "--proto", "=http,https", "--connect-timeout", "8", "--max-time"]).arg((patience.as_secs() - 10).to_string()).arg("--max-filesize").arg(largest.to_string());
        command.args(["--user-agent", "Luma", "-X", method]).args(more).args(["-K", "-"]).arg(format!("{}{path}", self.address));
        // Other programs can read how a program was called, so what is secret goes in by another way.
        let mut told = String::from("header = \"Accept: application/json\"\n");
        if !self.token.is_empty() {
            told += &format!("header = {}\n", quoted(&format!("Authorization: Bearer {}", self.token)));
        }
        if let Some(body) = body {
            told += &format!("header = \"Content-Type: application/json\"\ndata-raw = {}\n", quoted(&body.to_string()));
        }
        let said = hub::finish_fed(command, told.as_bytes(), patience).map_err(|e| Why::Said(format!("Artex could not be asked: {e}")))?;
        if !said.status.success() {
            return Err(Why::Said(match said.status.code() {
                Some(28) => "Artex did not answer in time.".into(),
                Some(63) => "Artex's answer is too long for Luma.".into(),
                Some(35 | 51 | 58 | 60) => "The certificate of this address is not one that Windows trusts.".into(),
                _ => format!("Nothing answers at {}. Is Artex running?", self.address),
            }));
        }
        Ok(String::from_utf8_lossy(&said.stdout).into_owned())
    }

    pub(super) fn get<T: DeserializeOwned>(&self, path: &str) -> Told<T> {
        serde_json::from_value(self.ask("GET", path, None)?).map_err(|_| Why::Said("Luma does not understand this version of Artex.".into()))
    }

    /// Signs in. The password goes nowhere else, and is forgotten.
    pub fn sign_in(address: String, name: &str, password: &str) -> Told<Self> {
        let site = Self { address, token: String::new() };
        let said = site.ask("POST", "/api/auth/login", Some(&json!({ "username": name, "password": password })))?;
        let token = said["token"].as_str().filter(|t| !t.is_empty()).ok_or_else(|| Why::Said("What answers there is not Artex.".into()))?;
        Ok(Self { token: token.into(), ..site })
    }

    /// All that the page shows.
    pub fn look(&self) -> Told<Seen> {
        std::thread::scope(|s| {
            let about = s.spawn(|| self.get::<About>("/api/health"));
            let tasks = s.spawn(|| self.get::<Tasks>("/api/tasks?goal=excerpt"));
            let findings = s.spawn(|| self.found(1));
            let places = s.spawn(|| self.get::<Option<Vec<Place>>>("/api/companies"));
            let model = s.spawn(|| self.get::<Model>("/api/llm"));
            let waits = s.spawn(|| self.get::<Waits>("/api/intercept/pending"));
            let lost = |_| Why::Said("Luma could not read Artex's answer.".into());
            Ok(Seen {
                tasks: tasks.join().map_err(lost)??.tasks,
                about: about.join().map_err(lost)??,
                findings: findings.join().map_err(lost)??,
                places: places.join().map_err(lost)??.unwrap_or_default(),
                model: model.join().map_err(lost)??,
                waits: waits.join().map_err(lost)??.pending,
            })
        })
    }

    /// The models that a key can use, or what is wrong with it.
    pub fn models(&self, maker: &Maker) -> Told<Vec<String>> {
        let said = self.ask("POST", "/api/llm/models", Some(&json!({ "provider": maker.format, "base_url": maker.address, "api_key": maker.key })))?;
        fine(&said)?;
        Ok(said["models"].as_array().into_iter().flatten().filter_map(|m| m.as_str().map(str::to_string)).collect())
    }

    /// Gives Artex the model that it works with, and has it say a word. The key is kept by Artex, encrypted.
    pub fn use_model(&self, maker: &Maker, model: &str) -> Told<()> {
        const NAME: &str = "Luma";
        let all = self.ask("GET", "/api/llm/profiles", None)?;
        let old = all["profiles"].as_array().into_iter().flatten().find(|p| p["name"] == NAME).and_then(|p| id(&p["id"]));
        // It is tried first, so that one that does not work changes nothing.
        let mut told = json!({ "name": NAME, "format": maker.format, "provider": maker.format, "model": model, "base_url": maker.address, "api_key": maker.key });
        fine(&self.ask("POST", "/api/llm/test", Some(&told))?)?;
        if let Some(old) = old {
            told["id"] = old.into();
        }
        let saved = self.ask("POST", "/api/llm/profiles", Some(&told))?;
        let id = id(&saved["id"]).ok_or_else(|| Why::Said("Artex did not keep the model.".into()))?;
        self.ask("POST", "/api/llm/profiles/active", Some(&json!({ "id": id }))).map(drop)
    }

    /// Adds places that may be tested.
    pub fn allow(&self, name: &str, spots: &[String]) -> Told<()> {
        self.ask("POST", "/api/companies", Some(&json!({ "name": name, "scope": spots }))).map(drop)
    }

    pub fn forbid(&self, place: u64) -> Told<()> {
        self.ask("DELETE", &format!("/api/companies/{place}"), None).map(drop)
    }

    pub fn finding(&self, id: &str) -> Told<Finding> {
        self.get(&format!("/api/exploration/findings/{id}"))
    }

    /// A hundred findings of all tests.
    pub fn found(&self, page: usize) -> Told<Findings> {
        self.get(&format!("/api/exploration/findings?page={page}&limit=100"))
    }

    pub fn mark(&self, id: &str, mark: &str) -> Told<()> {
        self.ask("PATCH", &format!("/api/exploration/findings/{id}"), Some(&json!({ "status": mark }))).map(drop)
    }

    /// Has Artex check a finding once more, in a closed-off container of its own.
    pub fn again(&self, id: &str) -> Told<()> {
        self.ask("POST", &format!("/api/exploration/findings/{id}/retests"), Some(&json!({ "notes": "" }))).map(drop)
    }

    /// Such checks of a finding, the newest first.
    pub fn agains(&self, id: &str) -> Told<Vec<Again>> {
        #[derive(Default, Deserialize)]
        #[serde(default)]
        struct All {
            #[serde(deserialize_with = "some")]
            retests: Vec<Again>,
        }
        self.get::<All>(&format!("/api/exploration/findings/{id}/retests")).map(|a| a.retests)
    }

    /// Sets a worker on a finding, and gives the test that goes on for it.
    pub fn deepen(&self, id: &str, words: &str) -> Told<String> {
        Ok(self::id(&self.ask("POST", &format!("/api/exploration/findings/{id}/deepen"), Some(&json!({ "description": words })))?["task_id"]).map(|id| id.to_string()).unwrap_or_default())
    }

    /// The report of a test, as Markdown.
    pub fn report(&self, task: &str) -> Told<String> {
        match self.raw("GET", &format!("/api/report?task={task}"), None)? {
            (200, text) => Ok(text),
            (code, text) => read(code, &text, true).map(|_| String::new()),
        }
    }

    /// What goes on in a test. Of its steps only those after `since` come, or the latest.
    pub fn watch(&self, task: &str, since: u64) -> Told<Watched> {
        std::thread::scope(|s| {
            let aims = s.spawn(|| self.get::<Option<Vec<Aim>>>(&format!("/api/exploration/intents?task={task}&limit=500")));
            let findings = s.spawn(|| self.get::<Option<Vec<Finding>>>(&format!("/api/exploration/findings?task={task}")));
            let from = if since > 0 { format!("since={since}") } else { "latest=1".into() };
            let steps = s.spawn(move || self.get::<Steps>(&format!("/api/exploration/activity?task={task}&{from}&limit=300")));
            let lost = |_| Why::Said("Luma could not read Artex's answer.".into());
            let steps = steps.join().map_err(lost)??;
            Ok(Watched { cursor: steps.cursor.max(since), steps: steps.items, aims: aims.join().map_err(lost)??.unwrap_or_default(), findings: findings.join().map_err(lost)??.unwrap_or_default() })
        })
    }

    /// The latest steps of one agent, which may be older than those of all.
    pub fn steps_of(&self, task: &str, agent: &str) -> Told<Vec<Step>> {
        let agent = if number(agent) { format!("intent:{agent}") } else { agent.to_string() };
        self.get::<Steps>(&format!("/api/exploration/activity/history?task={task}&session={agent}&limit=100")).map(|s| s.items)
    }

    /// A step with all of its words.
    pub fn step(&self, task: &str, seq: u64) -> Told<String> {
        #[derive(Default, Deserialize)]
        #[serde(default)]
        struct Whole {
            detail: String,
        }
        self.get::<Whole>(&format!("/api/exploration/activity/{seq}?task={task}")).map(|w| w.detail)
    }

    /// Tells the test something. Its answer comes among the steps.
    pub fn tell(&self, task: &str, text: &str) -> Told<()> {
        self.ask("POST", &format!("/api/chat?task={task}"), Some(&json!({ "message": text }))).map(drop)
    }

    pub fn control(&self, task: &str, action: &str) -> Told<()> {
        self.ask("POST", &format!("/api/tasks/{task}/control"), Some(&json!({ "action": action }))).map(drop)
    }

    /// The person's answer to a question. `place` lets the test go to the address in question for as long as it runs.
    pub fn decide(&self, id: u64, yes: bool, place: bool) -> Told<()> {
        let told = json!({ "decision": if yes { "allowed" } else { "denied" }, "allow_egress": yes && place });
        self.ask("POST", &format!("/api/intercept/pending/{id}/decide"), Some(&told)).map(drop)
    }

    /// Whether a test that is there asks the person, or Artex says yes for them. It stays within what was allowed either way.
    pub fn asking(&self, task: &str, asks: bool) -> Told<()> {
        let task: Task = serde_json::from_value(self.ask("PATCH", &format!("/api/tasks/{task}"), Some(&json!({ "turbo": !asks, "target_gate": true })))?).unwrap_or_default();
        if task.is(asks) { Ok(()) } else { Err(Why::Said("Artex did not take that over.".into())) }
    }

    /// Starts a test. One that runs in another way than the person wants is stopped again.
    pub fn start(&self, new: &New) -> Told<Task> {
        let task: Task = serde_json::from_value(self.ask("POST", "/api/tasks", Some(&new.told()))?).map_err(|_| Why::Said("Luma does not understand this version of Artex. Look there whether the test runs.".into()))?;
        if task.is(new.asks) && number(&task.id) {
            return Ok(task);
        }
        let stopped = number(&task.id) && self.control(&task.id, "pause").is_ok();
        Err(Why::Said(format!("Artex did not take over how the test should run. {}", if stopped { "So Luma paused the test." } else { "Luma could not pause the test, so stop it in Artex." })))
    }
}

/// A text as a part of an address.
pub fn escaped(text: &str) -> String {
    text.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

/// Artex says some things as an answer that went well.
fn fine(said: &Value) -> Told<()> {
    if said["ok"] == true { Ok(()) } else { Err(Why::Said(format!("Artex says: {}", said["error"].as_str().unwrap_or("That did not work.").chars().take(300).collect::<String>()))) }
}

/// Artex writes the same IDs now as a number and now as a text.
fn id(value: &Value) -> Option<u64> {
    value.as_u64().or_else(|| value.as_str()?.parse().ok())
}

/// Who runs a model, and the key for it.
pub struct Maker {
    pub format: &'static str,
    /// Empty for the usual one.
    pub address: String,
    pub key: String,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Model {
    pub configured: bool,
    pub model: String,
}

/// An address that may be tested, as Artex takes it. Artex takes anything else for a word that has to stand somewhere in an
/// address, and that would allow more than the person means.
pub fn spot(typed: &str) -> Option<String> {
    let typed = typed.trim().to_ascii_lowercase();
    if let Some((ip, size)) = typed.split_once('/').filter(|(ip, _)| ip.parse::<IpAddr>().is_ok()) {
        let (ip, size): (IpAddr, u8) = (ip.parse().ok()?, size.parse().ok()?);
        // Larger ones are hardly anyone's own.
        let least = if ip.is_ipv4() { 16 } else { 48 };
        return (size >= least && size <= if ip.is_ipv4() { 32 } else { 128 }).then(|| format!("{ip}/{size}"));
    }
    let host = typed.split_once("://").map_or(typed.as_str(), |(_, rest)| rest).split(['/', '?', '#']).next()?;
    if let Ok(ip) = host.parse::<IpAddr>() {
        return Some(ip.to_string());
    }
    let host = host.rsplit_once(':').filter(|(_, port)| port.parse::<u16>().is_ok()).map_or(host, |(host, _)| host);
    if let Ok(ip) = host.parse::<IpAddr>() {
        return Some(ip.to_string());
    }
    let part = |p: &str| !p.is_empty() && p.len() < 64 && !p.starts_with('-') && !p.ends_with('-') && p.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
    let parts: Vec<&str> = host.split('.').collect();
    let end = parts.last().is_some_and(|p| p.len() > 1 && p.bytes().any(|b| b.is_ascii_alphabetic()));
    (parts.len() > 1 && end && parts.iter().all(|p| part(p))).then(|| host.to_string())
}

/// Whether an ID is one of Artex's, for it becomes a part of an address.
pub fn number(id: &str) -> bool {
    !id.is_empty() && id.len() < 20 && id.bytes().all(|b| b.is_ascii_digit())
}

/// A test that the person wants.
pub struct New {
    pub goal: String,
    pub about: String,
    pub place: u64,
    /// Its addresses.
    pub scope: Vec<String>,
    /// The person answers what Artex asks. Else it says yes to itself.
    pub asks: bool,
    /// It ends after so many hours, or 0 for no limit.
    pub hours: u64,
}

impl New {
    /// It stays within what was allowed, whoever says yes.
    fn told(&self) -> Value {
        // Artex wants to know what the target is and when it is done, and takes no short goal.
        let goal = format!("{}\n\nTarget, and nothing else: {}. It is done when this is shown with proof, or ruled out with a list of what was tried.", self.goal, self.scope.join(", "));
        let name: String = self.goal.lines().next().unwrap_or_default().chars().take(80).collect();
        json!({ "name": name, "goal": goal, "description": if self.about.is_empty() { &self.goal } else { &self.about }, "company_ids": [self.place], "timeout_seconds": self.hours * 3_600, "target_gate": true, "turbo": !self.asks })
    }
}

pub(super) fn some<'de, D: Deserializer<'de>, T: Deserialize<'de> + Default>(from: D) -> Result<T, D::Error> {
    Ok(Option::deserialize(from)?.unwrap_or_default())
}

pub struct Seen {
    pub about: About,
    pub tasks: Vec<Task>,
    pub findings: Findings,
    pub places: Vec<Place>,
    pub model: Model,
    /// What waits for the person's answer.
    pub waits: Vec<Question>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct About {
    pub version: String,
    isolation: Isolation,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Isolation {
    mode: String,
}

impl About {
    /// What it runs cannot reach its own keys. Without that, a page under test could take over the computer that Artex is on.
    pub fn apart(&self) -> bool {
        self.isolation.mode == "isolated"
    }
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Tasks {
    #[serde(deserialize_with = "some")]
    tasks: Vec<Task>,
}

#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Task {
    pub id: String,
    name: String,
    goal: String,
    pub status: String,
    pub goals_total: u64,
    pub goals_met: u64,
    pub findings: Counts,
    target_gate: bool,
    /// Artex says yes to its own questions. An older one does not tell.
    turbo: Option<bool>,
    /// In seconds since 1970, or 0.
    created_unix: u64,
    completed_unix: u64,
    #[serde(deserialize_with = "some")]
    company_ids: Vec<u64>,
    tokens: Tokens,
}

#[derive(Clone, Default, Deserialize)]
#[serde(default)]
struct Tokens {
    input_tokens: u64,
    output_tokens: u64,
    cache_read_tokens: u64,
    cache_write_tokens: u64,
}

#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Counts {
    critical: u64,
    high: u64,
    medium: u64,
    low: u64,
}

impl Counts {
    pub fn all(&self) -> u64 {
        self.critical + self.high + self.medium + self.low
    }

    /// "1 critical, 2 high"
    pub fn words(&self) -> String {
        let all = [(self.critical, "critical"), (self.high, "high"), (self.medium, "medium"), (self.low, "low")];
        let all: Vec<_> = all.iter().filter(|c| c.0 > 0).map(|(n, name)| format!("{n} {name}")).collect();
        if all.is_empty() { "None".into() } else { all.join(", ") }
    }
}

impl Task {
    pub fn title(&self) -> &str {
        [self.name.trim(), self.goal.trim()].into_iter().find(|t| !t.is_empty()).unwrap_or("Without a name")
    }

    /// The place that it tests.
    pub fn place<'a>(&self, all: &'a [Place]) -> Option<&'a Place> {
        all.iter().find(|p| self.company_ids.contains(&p.id))
    }

    pub fn tokens(&self) -> u64 {
        let t = &self.tokens;
        t.input_tokens + t.output_tokens + t.cache_read_tokens + t.cache_write_tokens
    }

    /// For how many seconds it goes on, or went on. Pauses count too.
    pub fn lasts(&self, now: u64) -> Option<u64> {
        let end = if self.completed_unix > 0 { self.completed_unix } else { now };
        (self.created_unix > 0).then(|| end.saturating_sub(self.created_unix))
    }

    /// It asks the person before it goes to a new place.
    pub fn asks(&self) -> bool {
        self.target_gate && self.turbo == Some(false)
    }

    /// It runs as the person wants: within what was allowed, and with or without questions.
    fn is(&self, asks: bool) -> bool {
        self.target_gate && self.turbo == Some(!asks)
    }

    pub fn over(&self) -> bool {
        ["done", "failed", "timeout"].contains(&self.status.as_str())
    }

    pub fn running(&self) -> bool {
        ["running", "queued"].contains(&self.status.as_str())
    }

    pub fn state(&self) -> String {
        match self.status.as_str() {
            "created" => "Not started".into(),
            "timeout" => "Out of time".into(),
            other => crate::artex::capital(other),
        }
    }
}

/// What Artex calls a company: the places that may be tested.
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Place {
    pub id: u64,
    pub name: String,
    #[serde(deserialize_with = "some")]
    scope: Vec<Rule>,
}

#[derive(Clone, Default, Deserialize)]
#[serde(default)]
struct Rule {
    raw: String,
    domain: String,
    net: String,
}

impl Place {
    /// The places themselves, as Artex took them, which can be more than somebody typed.
    pub fn scope(&self) -> Vec<String> {
        self.scope.iter().filter_map(|r| [&r.domain, &r.net, &r.raw].into_iter().map(|t| t.trim().to_string()).find(|t| !t.is_empty())).collect()
    }
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Waits {
    #[serde(deserialize_with = "some")]
    pending: Vec<Question>,
}

/// Something that a test may not do before the person says yes.
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Question {
    pub id: u64,
    task_id: Option<String>,
    agent_name: String,
    tool_name: String,
    tool_input: Value,
    reason: String,
    risk: Risk,
}

#[derive(Clone, Default, Deserialize)]
#[serde(default)]
struct Risk {
    level: String,
    #[serde(deserialize_with = "some")]
    reasons: Vec<String>,
}

impl Question {
    /// All that it would do, with nothing left out.
    pub fn what(&self) -> String {
        let mut rest = self.tool_input.clone();
        let command = rest.as_object_mut().and_then(|all| all.remove("command")).and_then(|c| c.as_str().map(str::to_string));
        let Some(command) = command else { return pretty(&self.tool_input) };
        if rest.as_object().is_some_and(|all| all.is_empty()) { command } else { format!("{command}\n\n{}", pretty(&rest)) }
    }

    /// The same in a line.
    pub fn line(&self) -> String {
        let command = self.tool_input["command"].as_str().and_then(|c| c.lines().next());
        command.map_or_else(|| self.tool_input.to_string(), str::to_string)
    }

    pub fn tool(&self) -> &str {
        if self.tool_name.is_empty() { "A tool" } else { &self.tool_name }
    }

    pub fn risk(&self) -> &str {
        &self.risk.level
    }

    /// Why it is asked.
    pub fn why(&self) -> String {
        std::iter::once(&self.reason).chain(&self.risk.reasons).map(|r| r.trim()).filter(|r| !r.is_empty()).collect::<Vec<_>>().join("\n")
    }

    /// Which agent of the test asks, as `Step::who` names it. Artex writes "work#2 · #31" for the one that has aim 31.
    pub fn who(&self) -> &str {
        let aim = self.agent_name.rsplit_once('#').filter(|(before, _)| before.contains('·')).map(|(_, id)| id).filter(|id| number(id));
        aim.unwrap_or(if self.agent_name == "mainagent" { MAIN } else { PLAN })
    }

    pub fn task(&self) -> Option<&str> {
        self.task_id.as_deref()
    }

    pub fn of(&self, task: &Task) -> bool {
        self.task_id.as_deref() == Some(&task.id)
    }
}

/// The one that plans a test, the one that talks with the person, and Artex itself, in the words of its API. A worker has the
/// number of its aim.
pub const PLAN: &str = "plan";
pub const MAIN: &str = "main";
pub const SYSTEM: &str = "system";

pub struct Watched {
    pub aims: Vec<Aim>,
    pub findings: Vec<Finding>,
    pub steps: Vec<Step>,
    /// The number of the last step.
    pub cursor: u64,
}

/// What a worker is to find out. Each has a worker of its own.
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Aim {
    pub id: String,
    payload: String,
    pub state: String,
}

impl Aim {
    pub fn words(&self) -> String {
        let said = serde_json::from_str::<Value>(&self.payload).ok();
        said.as_ref().and_then(|v| v["summary"].as_str()).unwrap_or(&self.payload).trim().to_string()
    }
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Steps {
    #[serde(deserialize_with = "some")]
    items: Vec<Step>,
    cursor: u64,
}

/// Something that an agent of a test did or said.
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Step {
    pub seq: u64,
    intent_id: String,
    worker: String,
    pub ts: String,
    pub kind: String,
    pub tool: String,
    pub tool_use_id: String,
    pub is_error: bool,
    pub summary: String,
}

impl Step {
    /// The agent: `PLAN`, `MAIN`, `SYSTEM`, or the number of a worker's aim.
    pub fn who(&self) -> &str {
        match self.worker.as_str() {
            "mainagent" => MAIN,
            _ if !self.intent_id.is_empty() => &self.intent_id,
            "planner" => PLAN,
            _ => SYSTEM,
        }
    }
}

fn pretty(value: &Value) -> String {
    serde_json::to_string_pretty(value).unwrap_or_default()
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Findings {
    #[serde(deserialize_with = "some")]
    pub items: Vec<Finding>,
    pub total: usize,
}

#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Finding {
    id: String,
    finding_id: String,
    name: String,
    vulnclass: String,
    pub severity: String,
    status: String,
    verification_status: String,
    pub summary: String,
    pub evidence: String,
    pub report: String,
    /// The aim of the worker that found it.
    pub intent_id: String,
    #[serde(deserialize_with = "some")]
    assets: Vec<Asset>,
}

/// A later check of a finding.
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Again {
    pub id: u64,
    status: String,
    verdict: String,
    pub summary: String,
    error: String,
}

impl Again {
    pub fn runs(&self) -> bool {
        ["pending", "running"].contains(&self.status.as_str())
    }

    /// What came of it, and its color.
    pub fn said(&self) -> (String, u32) {
        use crate::look::{BAD, GOOD, SOFT, WAIT};
        match (self.status.as_str(), self.verdict.as_str()) {
            ("pending" | "running", _) => ("Artex is at it…".into(), SOFT),
            ("completed", "reproduced") => ("It is still there.".into(), BAD),
            ("completed", "fixed") => ("It is fixed.".into(), GOOD),
            ("completed", _) => ("Artex could not tell.".into(), WAIT),
            ("stopped", _) => ("It was stopped.".into(), WAIT),
            _ => (format!("It did not work: {}", if self.error.is_empty() { "Artex gives no reason" } else { &self.error }), WAIT),
        }
    }
}

#[derive(Clone, Default, Deserialize)]
#[serde(default)]
struct Asset {
    label: String,
}

impl Finding {
    /// Whether it is this box of the map.
    pub fn is_node(&self, id: &str) -> bool {
        self.id == id
    }

    pub fn key(&self) -> &str {
        if self.finding_id.is_empty() { &self.id } else { &self.finding_id }
    }

    pub fn title(&self) -> &str {
        [&self.name, &self.vulnclass].into_iter().map(|t| t.trim()).find(|t| !t.is_empty()).unwrap_or("Without a name")
    }

    pub fn at(&self) -> String {
        self.assets.iter().map(|a| a.label.trim()).filter(|a| !a.is_empty()).collect::<Vec<_>>().join(", ")
    }

    pub fn mark(&self) -> &str {
        &self.status
    }

    /// Whether it is a flaw, as far as the person said.
    pub fn counts(&self) -> bool {
        !["false_positive", "duplicate", "ignored"].contains(&self.status.as_str())
    }

    /// Where it stands, and whether Artex has proof of it.
    pub fn state(&self) -> String {
        let state = match self.status.as_str() {
            "pending" => "To check".into(),
            "in_progress" => "Being fixed".into(),
            "resolved" => "Fixed".into(),
            "false_positive" => "Not a flaw".into(),
            "risk_accepted" => "Accepted".into(),
            other => crate::artex::capital(other),
        };
        if self.verification_status == "verified" && ["pending", "in_progress", "confirmed"].contains(&self.status.as_str()) { format!("{state}, proven") } else { state }
    }

    /// Everything about it, for the person to read and for a chat.
    pub fn whole(&self) -> String {
        let parts = [("", &self.summary), ("Evidence", &self.evidence), ("Report", &self.report)];
        parts.iter().filter(|p| !p.1.trim().is_empty()).map(|(head, text)| if head.is_empty() { text.trim().to_string() } else { format!("{head}\n{}", text.trim()) }).collect::<Vec<_>>().join("\n\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read as _, Write as _};

    #[test]
    fn a_file_is_saved_whole_or_not_at_all() {
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let site = Site { address: format!("http://{}", server.local_addr().unwrap()), token: "a".into() };
        std::thread::spawn(move || {
            let answers: [(&str, &[u8]); 5] = [
                ("200 OK\r\nContent-Length: 4", b"\x00\xff\r\n"),
                ("200 OK\r\nX-ARTEX-HAR-Truncated: true\r\nContent-Length: 2", b"{}"),
                ("404 Not Found\r\nContent-Length: 31", br#"{"error":"file does not exist"}"#),
                ("200 OK\r\nContent-Length: 90", b"cut"),
                ("200 OK\r\nContent-Length: 0", b""),
            ];
            for (head, body) in answers {
                let mut to = server.accept().unwrap().0;
                let _ = to.read(&mut [0; 4096]);
                to.write_all(&[format!("HTTP/1.1 {head}\r\nConnection: close\r\n\r\n").as_bytes(), body].concat()).unwrap();
            }
        });
        let folder = std::env::temp_dir().join(format!("luma-artex-fetch-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let to = folder.join("a file.bin");
        let get = || site.fetch("/x", &to).map_err(|why| why.words());
        assert_eq!((get(), std::fs::read(&to).unwrap()), (Ok(true), b"\x00\xff\r\n".to_vec()));
        assert_eq!((get(), std::fs::read(&to).unwrap()), (Ok(false), b"{}".to_vec()));
        // What stood there stays when it goes wrong.
        assert!(get().unwrap_err().contains("does not exist"));
        assert!(get().is_err());
        assert_eq!(std::fs::read(&to).unwrap(), b"{}");
        assert_eq!((get(), std::fs::read(&to).unwrap()), (Ok(true), vec![]));
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 1);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_password_goes_only_where_nobody_listens() {
        assert_eq!(address(" 127.0.0.1:8787/ "), Ok("http://127.0.0.1:8787".into()));
        for good in ["http://localhost:8787", "http://192.168.1.5:8787", "http://nas:8787", "http://box.local", "http://[::1]:8787", "http://100.100.1.2:8787", "https://artex.example.com"] {
            assert_eq!(address(good), Ok(good.into()), "{good}");
        }
        for bad in ["http://artex.example.com", "http://8.8.8.8:8787", "http://[2001:db8::1]", "http://100.1.1.1"] {
            assert!(address(bad).unwrap_err().contains("https"), "{bad}");
        }
        for bad in ["", "ftp://nas", "http://me:pass@nas", "http://nas:0", "http://nas:99999", "http://nas/x", "http://nas?x", "http://nas -o x", "http://nas#x", "http://[nas]", "http://[::1", "http://127.0.0.1@example.com"] {
            assert!(address(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn nothing_breaks_out_of_the_settings_of_curl() {
        assert_eq!(quoted("a\"b\\c\nurl = x"), "\"a\\\"b\\\\curl = x\"");
    }

    #[test]
    fn a_model_that_does_not_work_is_refused_in_the_words_of_artex() {
        assert!(fine(&json!({ "ok": true, "reply": "OK" })).is_ok());
        let why = fine(&json!({ "ok": false, "error": "HTTP 401: invalid x-api-key" })).unwrap_err().words();
        assert!(why.contains("invalid x-api-key"), "{why}");
        assert!(fine(&json!({ "ok": false })).is_err() && fine(&json!(null)).is_err());
    }

    #[test]
    fn a_test_stays_where_it_may_be_and_asks() {
        let new = |asks| New { goal: "Find a way in".into(), about: String::new(), place: 3, scope: vec!["a.example.com".into()], asks, hours: 1 }.told();
        let told = new(true);
        // Who says yes changes nothing about where it may go.
        assert_eq!((&new(false)["turbo"], &new(false)["target_gate"]), (&json!(true), &json!(true)));
        let goal = told["goal"].as_str().unwrap();
        assert!(goal.starts_with("Find a way in\n") && goal.contains("a.example.com") && goal.len() > 80);
        assert_eq!((&told["name"], &told["company_ids"], &told["target_gate"], &told["turbo"]), (&json!("Find a way in"), &json!([3]), &json!(true), &json!(false)));
        let task = |v: Value| serde_json::from_value::<Task>(v).unwrap();
        assert!(task(json!({ "target_gate": true, "turbo": false })).asks());
        // What it does not say does not count as a yes.
        assert!(!task(json!({ "target_gate": true })).asks() && !task(json!({ "turbo": false })).asks() && !task(json!({ "target_gate": true, "turbo": true })).asks());
    }

    #[test]
    fn a_question_shows_all_that_would_be_done() {
        let ask = |input: Value| serde_json::from_value::<Question>(json!({ "id": 4, "task_id": "2", "tool_input": input, "reason": "New place", "risk": { "level": "high", "reasons": ["Deletes"] } })).unwrap();
        assert_eq!(ask(json!({ "command": "ls" })).what(), "ls");
        let both = ask(json!({ "command": "ls", "cwd": "/etc" })).what();
        assert!(both.starts_with("ls\n") && both.contains("/etc"));
        assert!(ask(json!({ "url": "http://x" })).what().contains("http://x"));
        assert_eq!(ask(json!({})).why(), "New place\nDeletes");
    }

    #[test]
    fn only_addresses_are_allowed_and_no_loose_words() {
        for (typed, meant) in [(" Shop.example.com ", "shop.example.com"), ("https://a.example.com:8443/x?y#z", "a.example.com"), ("10.1.2.3", "10.1.2.3"), ("http://10.1.2.3:80/", "10.1.2.3"), ("10.1.0.0/24", "10.1.0.0/24")] {
            assert_eq!(spot(typed).as_deref(), Some(meant), "{typed}");
        }
        for bad in ["", "shop", "com", ".com", "a b.com", "*.com", "0.0.0.0/0", "10.0.0.0/8", "10.0.0.0/99", "::/0", "a..com", "-a.com", "1.2.3.4.5", "me@a.com"] {
            assert_eq!(spot(bad), None, "{bad}");
        }
    }

    #[test]
    fn answers_mean_what_they_say() {
        let error = json!({ "error": "Incorrect username or password" }).to_string();
        assert_eq!(read(401, &error, true).unwrap_err(), Why::SignIn);
        assert_eq!(read(401, &error, false).unwrap_err().words(), "Artex says: Incorrect username or password");
        assert!(read(200, "<html>", true).is_err() && read(302, "", true).is_err() && read(404, "<html>", false).is_err());
        assert_eq!(read(200, "[]", true), Ok(json!([])));
    }

    #[test]
    fn steps_and_questions_belong_to_their_agent() {
        let step = |v: Value| serde_json::from_value::<Step>(v).unwrap();
        for (said, who) in [(json!({ "worker": "work#2", "intent_id": "31" }), "31"), (json!({ "worker": "planner" }), PLAN), (json!({ "worker": "mainagent" }), MAIN), (json!({ "worker": "engine" }), SYSTEM)] {
            assert_eq!(step(said).who(), who);
        }
        for (name, who) in [("work#2 · #31", "31"), ("planner", PLAN), ("mainagent", MAIN), ("work#2", PLAN), ("work#2 · #x", PLAN)] {
            assert_eq!(serde_json::from_value::<Question>(json!({ "agent_name": name })).unwrap().who(), who, "{name}");
        }
        let aim = |payload: &str| Aim { payload: payload.into(), ..Aim::default() }.words();
        assert_eq!((aim("{\"summary\":\" Read orders \"}"), aim("Just words")), ("Read orders".into(), "Just words".into()));
    }

    #[test]
    fn gaps_in_an_answer_do_no_harm() {
        let place: Place = serde_json::from_value(json!({ "id": 1, "name": "Mine", "scope": null, "logo": null })).unwrap();
        assert!(place.scope().is_empty());
        let finding: Finding = serde_json::from_value(json!({ "id": "4", "finding_id": "9", "vulnclass": "xss", "severity": "high", "status": "false_positive", "summary": "S", "evidence": "E" })).unwrap();
        assert_eq!((finding.key(), finding.title(), finding.state().as_str(), finding.whole().as_str()), ("9", "xss", "Not a flaw", "S\n\nEvidence\nE"));
        assert!(!serde_json::from_value::<About>(json!({ "ok": true })).unwrap().apart());
        assert!(number("12") && !number("") && !number("1/../2"));
    }
}
