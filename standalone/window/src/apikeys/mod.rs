//! Which API keys may be used. The person decides it for each provider, in Settings. `wall.mjs` runs inside every OMP that
//! Luma starts and holds to that at each request; it also tells Luma by name which keys there are. What is seen of all
//! this is in `view.rs`.

mod view;

use crate::features::{BARE, Feature};
use crate::hub::{self, BORROWED, PLANS, Snapshot, same_maker};
use crate::keep::Kept;
use crate::link::CREATE_NO_WINDOW;
use crate::{Luma, omp};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::hash::{DefaultHasher, Hash as _, Hasher as _};
use std::net::TcpListener;
use std::os::windows::process::CommandExt as _;
use std::path::Path;
use std::process::Command;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant, UNIX_EPOCH};

pub use view::{few, instead, lacking, none, told};

pub const FEATURE: Feature = Feature {
    id: "apikeys",
    start: Some(Luma::apikeys_look),
    beat: Some(Luma::apikeys_beat),
    deeds: &[("apikeys", "API keys", "", Luma::apikeys_open)],
    over_box: Some(Luma::apikeys_strip),
    ..BARE
};

pub const WALL: &[u8] = include_bytes!("wall.mjs");
/// How long OMP gets to say which keys there are. It takes about one second.
const PATIENCE: Duration = Duration::from_secs(10);
/// After a failure the window looks again by itself, this much later.
const AGAIN: Duration = Duration::from_secs(15);
/// Until then, and while it does, whoever wants to start a chat hears of that failure. A chat's start holds up the window.
const FAILED: Duration = Duration::from_secs(40);
/// What was seen longer ago than this is looked at again when the part opens.
const FRESH: Duration = Duration::from_secs(60);

/// Providers whose key comes with a plan, beside those in `PLANS`.
const PLAN_KEYS: [&str; 12] = ["alibaba-coding-plan", "alibaba-token-plan", "cline-pass", "cursor", "github-copilot", "gitlab-duo", "kiro", "ollama-cloud", "qwen-portal", "umans", "zai", "zhipu-coding-plan"];

/// What is known of one provider's key, and whether it may be used.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct One {
    may: bool,
    /// The person chose that, so nothing else changes it.
    by_you: bool,
    /// The person knows that it is off.
    told: bool,
    /// Luma turned it off by itself, though it was in use.
    stopped: bool,
    /// Where it is: "typed" or "stored" in OMP, in its "file" models.yml, in Windows ("env") or in a file ("dotenv").
    has: Vec<String>,
    /// The variable it is in.
    name: String,
    /// What OMP calls the provider.
    label: String,
    /// There is a sign-in to a plan too.
    plan: bool,
    /// Without its key, all of the provider has to stay away: models.yml has an address or headers of its own for it.
    whole: bool,
}

pub type Keys = BTreeMap<String, One>;

impl One {
    fn there(&self) -> bool {
        !self.has.is_empty()
    }

    fn is_in(&self, place: &str) -> bool {
        self.has.iter().any(|h| h == place)
    }

    /// Whether nothing is left of the provider while its key is off.
    pub fn shut(&self) -> bool {
        !self.may && (self.whole || self.there() && !self.plan)
    }

    /// Whether a request may be paid with this key, which is there. OMP takes one in models.yml before the plan, and any
    /// other as soon as the plan's sign-in gives nothing.
    fn costs(&self, id: &str) -> bool {
        match () {
            _ if plans_own(id, self) => false,
            _ if self.plan => self.may,
            _ => true,
        }
    }
}

/// The same for a provider by name. Unknown without a key and a plan.
pub fn costs(keys: &Keys, id: &str) -> Option<bool> {
    keys.get(id).filter(|one| one.there() || one.plan).map(|one| one.costs(id))
}

/// Whether a plan is left of the provider when its key stays away.
pub fn beside(keys: &Keys, id: &str) -> bool {
    keys.get(id).is_some_and(|one| one.plan && !one.whole)
}

/// Whether what a person types in as this provider's key belongs to a plan.
fn of_plan(id: &str) -> bool {
    PLAN_KEYS.contains(&id) || PLANS.iter().any(|(_, plans)| plans.contains(&id))
}

/// The account that a plan has its key from, if it only reads the same variable.
fn lender(id: &str, one: &One) -> Option<&'static str> {
    let shared = one.there() && one.has.iter().all(|h| h == "env" || h == "dotenv") && BORROWED.contains(&(id, one.name.as_str()));
    PLANS.iter().find(|(_, plans)| shared && plans.contains(&id)).map(|(key, _)| *key)
}

/// Whether this is the key of a plan itself: not one of another account, and not for an address of the person's own.
fn plans_own(id: &str, one: &One) -> bool {
    of_plan(id) && one.there() && !one.whole && lender(id, one).is_none()
}

/// Whether the maker of this provider has a plan of the person's.
fn has_plan(id: &str, all: &Keys) -> bool {
    let plan = |(other, one): (&String, &One)| same_maker(id, other) && (one.plan || other != id && plans_own(other, one));
    all.iter().any(plan)
}

/// Whether a key may be used that nobody has decided about.
fn first(id: &str, one: &One, plan: bool, damaged: bool) -> bool {
    match () {
        _ if damaged => false,
        // The person wrote it there for this. Mostly it is for a server of their own.
        _ if one.is_in("file") => !plan,
        _ if plans_own(id, one) => true,
        _ if plan => false,
        // One that is only in Windows or in a file is mostly there for other programs.
        _ => one.is_in("typed") || one.is_in("stored"),
    }
}

/// The list after OMP was asked which keys there are, and the providers that have none.
fn merged(old: &Keys, seen: &Keys, damaged: bool) -> (Keys, Keys) {
    let (mut keys, mut rest) = (Keys::new(), Keys::new());
    for (id, new) in seen {
        let mut one = new.clone();
        let plan = has_plan(id, seen);
        let start = first(id, new, plan, damaged);
        match old.get(id) {
            Some(was) if was.by_you => (one.may, one.by_you, one.told) = (was.may, true, true),
            Some(was) if was.there() => {
                // Beside a plan that is new it would be used unseen as soon as the sign-in fails.
                let stays = was.may && (was.plan || !new.plan);
                let added = ["typed", "file"].iter().any(|place| new.is_in(place) && !was.is_in(place));
                (one.may, one.told) = (stays || added && !plan && start, was.told && !was.may);
                one.stopped = !one.may && (was.may || was.stopped);
            }
            _ => (one.may, one.told) = (start, false),
        }
        if one.there() || one.by_you { &mut keys } else { &mut rest }.insert(id.clone(), one);
    }
    // What the person decided holds also for a key that comes back.
    for (id, was) in old.iter().filter(|(id, was)| was.by_you && !seen.contains_key(*id)) {
        keys.insert(id.clone(), One { may: was.may, by_you: true, told: true, label: was.label.clone(), ..Default::default() });
    }
    share(&mut keys);
    (keys, rest)
}

/// Two providers that read the same variable have one switch.
fn share(keys: &mut Keys) {
    let pairs: Vec<_> = keys.iter().filter_map(|(id, one)| Some((id.clone(), keys.get(lender(id, one)?)?.clone()))).collect();
    for (id, from) in pairs {
        if let Some(one) = keys.get_mut(&id) {
            (one.may, one.by_you, one.told, one.stopped) = (from.may, from.by_you, from.told, from.stopped);
        }
    }
}

/// What is written down. The wall reads `keys` too.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct List {
    /// The omp.exe and the wall that this was seen with.
    omp: String,
    /// Whether the wall fits that OMP. Else it leaves out all of a provider whose key is off.
    holds: bool,
    /// The list before this one made no sense, so nobody knows what the person chose.
    damaged: bool,
    keys: Keys,
}

struct Store {
    kept: Kept<List>,
    /// The providers without a key.
    rest: Keys,
    /// When OMP was last asked, and why that failed if it did.
    at: Option<Instant>,
    wrong: Option<String>,
    /// Counts the changes, so that the window sees them.
    turn: u64,
}

/// What OMP says.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Said {
    luma_keys: Keys,
    holds: bool,
}

/// It lies here and not in the window, because a chat starts on any thread.
static STORE: Mutex<Option<Store>> = Mutex::new(None);

fn lock<T>(mutex: &'static Mutex<T>) -> MutexGuard<'static, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

fn with<T>(act: impl FnOnce(&mut Store) -> T) -> T {
    act(lock(&STORE).get_or_insert_with(|| Store::from(Kept::load("apikeys"))))
}

impl Store {
    fn from(kept: Kept<List>) -> Self {
        let mut s = Self { kept, rest: Keys::new(), at: None, wrong: None, turn: 1 };
        s.stuck();
        // The person heard of all that was turned off then.
        s.kept.now.damaged &= s.kept.now.keys.values().any(|one| !one.may && !one.told) || s.kept.now.omp.is_empty();
        s
    }

    /// Whether the list still cannot be read. That it was damaged is written down at once, or the next start would find
    /// no list and take it for the first one.
    fn stuck(&mut self) -> bool {
        let stuck = self.kept.stuck();
        if self.kept.aside.take().is_some() {
            self.kept.now.damaged = true;
            let _ = self.kept.save();
        }
        stuck
    }

    /// The person's choice is what was written here last. Whatever else changed the file, such as a command that a chat
    /// ran, decides nothing. Says whether something did.
    fn put_back(&mut self) -> bool {
        self.kept.now != List::default() && self.kept.differs() && self.kept.save().is_ok()
    }

    fn knows(&self, mark: &str) -> bool {
        self.kept.now.omp == mark
    }

    /// The list stays as it was if it cannot be saved, for the wall only knows what is in the file.
    fn put(&mut self, new: List) -> Result<(), String> {
        // While another program holds the file, nobody knows what the person chose.
        if self.stuck() {
            return Err("Another program is using the list of allowed keys. Try again in a moment.".into());
        }
        let old = std::mem::replace(&mut self.kept.now, new);
        self.turn += 1;
        self.kept.save().inspect_err(|_| self.kept.now = old)
    }

    fn take(&mut self, omp: String, said: Said) -> Result<(), String> {
        // What stands there now decides, also if it could not be read until now.
        let lost = self.stuck() || self.kept.now.damaged && self.kept.now.omp.is_empty();
        let (keys, rest) = merged(&self.kept.now.keys, &said.luma_keys, lost);
        self.rest = rest;
        self.put(List { omp, holds: said.holds, damaged: self.kept.now.damaged, keys })
    }

    fn choose(&mut self, id: &str, may: bool) -> Result<(), String> {
        let mut new = self.kept.now.clone();
        let one = new.keys.entry(id.into()).or_insert_with(|| self.rest.get(id).cloned().unwrap_or_default());
        (one.may, one.by_you, one.told, one.stopped) = (may, true, true, false);
        new.damaged &= !may;
        share(&mut new.keys);
        self.put(new)
    }

    /// The person pressed a button of the strip that tells about new keys.
    fn heard(&mut self) -> Result<(), String> {
        let mut new = self.kept.now.clone();
        new.keys.values_mut().for_each(|one| one.told |= !one.may);
        self.put(new)
    }

    fn one(&self, id: &str) -> One {
        let mut one = self.kept.now.keys.get(id).or_else(|| self.rest.get(id)).cloned().unwrap_or_default();
        one.whole |= one.there() && !self.kept.now.holds;
        one
    }
}

/// Tells one omp.exe with this wall from every other.
fn mark(omp: &Path) -> Result<String, String> {
    let about = omp.metadata().map_err(|e| format!("OMP cannot be read: {e}."))?;
    let time = about.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis());
    let mut sum = DefaultHasher::new();
    WALL.hash(&mut sum);
    Ok(format!("{}-{time}-{:x}", about.len(), sum.finish()))
}

/// Has OMP say which keys there are. What it prints is shown to no one, for it is about keys.
fn ask(omp: &Path) -> Result<Said, String> {
    let (place, package) = (hub::home().join("empty"), hub::package());
    let config = hub::home().join("look.yml");
    let files = std::fs::create_dir_all(&place).and_then(|_| omp::add_ons(&package)).and_then(|_| hub::put(&config, include_bytes!("look.yml")));
    files.map_err(|e| format!("The files for that cannot be written: {e}."))?;
    // OMP would ask the makers for their models meanwhile, with their keys, also those that are switched off in OMP. All it
    // sends goes here instead, where nobody answers.
    let nobody = TcpListener::bind("127.0.0.1:0").and_then(|l| Ok((format!("http://{}", l.local_addr()?), l))).map_err(|e| format!("Windows gave no port for that: {e}."))?;
    let mut command = Command::new(omp);
    // OMP ends before it loads anything if it has no model. This one needs no key that works, for nothing is sent.
    command.args(["--mode", "rpc", "--no-session", "--tools", "", "--only-mcp", "none", "--no-skills", "--no-rules", "--no-context-files", "--no-lsp", "--model", "haiku", "--api-key", "none", "--no-extensions", "--extension"]);
    command.arg(package).arg("--config").arg(config).env("LUMA_KEYS", "tell").env("PI_AUTO_QA", "0").current_dir(place).creation_flags(CREATE_NO_WINDOW);
    command.envs(["HTTP_PROXY", "HTTPS_PROXY"].map(|name| (name, &nobody.0))).env("NO_PROXY", "");
    let out = hub::finish(command, PATIENCE).map_err(|e| format!("OMP did not answer: {e}."))?.stdout;
    answer(&String::from_utf8_lossy(&out), |name| std::env::var_os(name).is_some()).ok_or("OMP did not say which keys there are.".into())
}

/// Reads that. `here` says whether a variable comes from Windows, and not from a file that only OMP reads.
fn answer(out: &str, here: impl Fn(&str) -> bool) -> Option<Said> {
    let mut said: Said = serde_json::from_str(out.lines().find(|l| l.starts_with("{\"lumaKeys\""))?).ok()?;
    for one in said.luma_keys.values_mut() {
        if !one.name.is_empty() && !here(&one.name) {
            one.has.iter_mut().filter(|h| *h == "env").for_each(|h| *h = "dotenv".into());
        }
        one.label.truncate(one.label.find(" (").unwrap_or(one.label.len()));
    }
    Some(said)
}

/// One look at a time. Whoever waited for it has the answer of the one before.
static LOOKING: Mutex<()> = Mutex::new(());

fn look(omp: &Path, _one: &MutexGuard<()>) -> Result<(), String> {
    let done = mark(omp).and_then(|mark| Ok((mark, ask(omp)?))).and_then(|(mark, said)| with(|s| s.take(mark, said)));
    with(|s| (s.at, s.wrong, s.turn) = (Some(Instant::now()), done.clone().err(), s.turn + 1));
    done
}

/// Whether OMP may start at all: only if this omp.exe is known to load the wall. OMP leaves out what it cannot load and goes
/// on without it, so this has to be seen once for each.
pub fn ready(omp: &Path) -> Result<(), String> {
    let fine = || mark(omp).is_ok_and(|mark| with(|s| !s.stuck() && s.knows(&mark)));
    let just = || with(|s| s.wrong.clone().filter(|_| s.at.is_some_and(|at| at.elapsed() < FAILED)));
    let sure = || {
        if fine() {
            return Ok(());
        }
        if let Some(why) = just() {
            return Err(why);
        }
        let one = lock(&LOOKING);
        if fine() {
            return Ok(());
        }
        just().map_or_else(|| look(omp, &one), Err)
    };
    sure().map_err(|why| format!("Luma could not make sure that this OMP respects your API key settings, so nothing was started. {why} Luma tries that again by itself."))
}

/// The ends of the sentences below, by which their buttons know them.
const OFF: &str = "API key is off, so this model cannot answer.";
const BOTH: &str = "API key is off.";
const FAILS: &str = "plan does not work";
const NEITHER: &str = "There is no sign-in and no API key for";
const NOW: &str = "It is on now.";

/// Why a provider gives no answer.
fn why(id: &str, one: &One) -> String {
    let name = view::name(id, one);
    match () {
        _ if one.shut() => format!("{} {OFF}", view::whose(&name)),
        _ if one.plan && one.there() && !one.may => format!("The sign-in of your {name} {FAILS}, and {} {BOTH}", view::whose(&name)),
        _ if one.plan => format!("The sign-in of your {name} {FAILS}."),
        // An answer from before the person allowed it.
        _ if one.there() => format!("{} API key was off or missing when this was asked. {NOW}", view::whose(&name)),
        _ => format!("{NEITHER} {name}."),
    }
}

/// The provider that OMP has no key for, if that is what it says.
fn without_key(error: &str) -> Option<&str> {
    let rest = ["No API key found for ", "No API key for provider: "].iter().find_map(|start| Some(error.split_once(start)?.1))?;
    Some(rest.split_whitespace().next()?.trim_end_matches('.'))
}

/// The same in words that say what to do. Everything else stays as it is.
pub fn plain(error: &str) -> String {
    without_key(error).map_or_else(|| error.into(), |id| why(id, &with(|s| s.one(id))))
}

/// What such a sentence means, if it is one.
pub fn meaning(error: &str) -> Option<&'static str> {
    match () {
        _ if key_is_off(error) || wants_sign_in(error) => Some("No account may answer for this model."),
        _ if error.ends_with(NOW) => Some("There was no API key for this answer."),
        _ => None,
    }
}

pub fn key_is_off(error: &str) -> bool {
    error.ends_with(OFF) || error.ends_with(BOTH)
}

/// Whether this provider has a key that could be turned on.
pub fn waits(s: &Snapshot, id: &str) -> bool {
    s.keys.get(id).is_some_and(|one| one.there() && !one.may)
}

pub fn wants_sign_in(error: &str) -> bool {
    error.contains(FAILS) || error.starts_with(NEITHER)
}

/// Leaves out of the routes what may not be used. The accounts ask `Snapshot::off` themselves.
fn wall(s: &mut Snapshot, all: &All) {
    let mut keys = (*all.keys).clone();
    if !all.holds {
        keys.values_mut().filter(|one| !one.may).for_each(|one| one.whole = true);
    }
    // A sign-in can be in a variable, of which the backend knows nothing.
    for (id, one) in all.rest.iter().filter(|(_, one)| one.plan) {
        keys.entry(id.clone()).or_insert_with(|| one.clone());
    }
    s.keys = Arc::new(keys);
    let keys = s.keys.clone();
    let shut = |provider: &str| keys.get(provider).is_some_and(One::shut);
    for r in s.categories.values_mut().map(|route| &mut route.resolved) {
        r.chain.iter_mut().filter(|step| shut(&step.provider)).for_each(|step| (step.ready, step.selected) = (false, false));
        if r.provider.as_deref().is_some_and(shut) && let Some(next) = r.chain.iter_mut().find(|step| step.ready) {
            next.selected = true;
            (r.provider, r.profile, r.model) = (Some(next.provider.clone()), Some(next.profile.clone()), Some(next.model.clone()));
        }
    }
}

/// All that is known now.
#[derive(Default)]
struct All {
    keys: Arc<Keys>,
    rest: Keys,
    holds: bool,
    /// The list made no sense, so every key is off.
    damaged: bool,
    wrong: Option<String>,
}

/// What the window remembers.
pub struct Apikeys {
    now: All,
    /// Those that were off when the part opened. They stand first, and a line stays under the pointer that turned it on.
    first: Vec<String>,
    /// The change that this is from.
    turn: u64,
    looking: bool,
    /// Accounts with a key of which OMP said nothing when it was asked last, such as those of servers on this PC.
    unsaid: Vec<String>,
    find: Entity<InputState>,
    _typing: Subscription,
}

impl Apikeys {
    pub fn new(window: &mut Window, cx: &mut Context<Luma>) -> Self {
        let find = cx.new(|cx| InputState::new(window, cx).placeholder("Find a provider…"));
        let _typing = cx.subscribe(&find, |_, _, event: &InputEvent, cx| if matches!(event, InputEvent::Change) { cx.notify() });
        Self { now: All::default(), first: vec![], turn: 0, looking: false, unsaid: vec![], find, _typing }
    }
}

impl Luma {
    /// Holds a state that just arrived against the list.
    pub fn apikeys_wall(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (now, turn, at) = with(|s| {
            let List { keys, holds, .. } = &s.kept.now;
            // Before the first look nobody knows that it does not hold.
            let all = All { keys: Arc::new(keys.clone()), rest: s.rest.clone(), holds: *holds || s.knows(""), damaged: s.kept.now.damaged, wrong: s.wrong.clone() };
            (all, s.turn, s.at)
        });
        wall(&mut self.state.snapshot, &now);
        (self.parts.apikeys.now, self.parts.apikeys.turn) = (now, turn);
        // A key that was typed into OMP elsewhere is off until Luma has seen it.
        if self.apikeys_unsaid().iter().any(|id| !self.parts.apikeys.unsaid.contains(id)) && at.is_some_and(|at| at.elapsed() > FRESH) {
            self.apikeys_look(window, cx);
        }
    }

    /// Accounts with a key that is not in the list.
    fn apikeys_unsaid(&self) -> Vec<String> {
        let (keys, all) = (&self.parts.apikeys.now.keys, &self.state.snapshot.providers);
        let unsaid = |(id, p): &(&String, &hub::Provider)| p.enabled && keys.get(*id).is_none_or(|one| !one.there()) && p.profiles.iter().any(|f| f.ready && f.account_count > 0 && f.credential_type == "api_key");
        all.iter().filter(unsaid).map(|(id, _)| id.clone()).collect()
    }

    fn apikeys_beat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if with(Store::put_back) {
            self.fail("Something other than you changed the list of allowed API keys. Luma put back what you chose.".into(), window, cx);
        }
        // A chat that started may have looked meanwhile.
        if self.parts.apikeys.turn != with(|s| s.turn) {
            self.apikeys_changed(window, cx);
        }
        // OMP was updated, or did not answer. Looking now saves the next chat from waiting for it.
        let due = |omp: &Path| mark(omp).is_ok_and(|mark| with(|s| !s.knows(&mark) && s.at.is_none_or(|at| at.elapsed() > AGAIN)));
        if !self.parts.apikeys.looking && hub::omp().is_some_and(|omp| due(&omp)) {
            self.apikeys_look(window, cx);
        }
    }

    /// The list changed.
    fn apikeys_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.apikeys_wall(window, cx);
        self.sync_picker(window, cx);
        // Accounts that are back are only in a new state.
        self.refresh(window, cx);
        cx.notify();
    }

    /// Asks OMP which keys there are.
    fn apikeys_look(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.parts.apikeys.looking {
            return;
        }
        let Some(omp) = hub::omp() else {
            with(|s| (s.wrong, s.at, s.turn) = (Some("OMP is not installed.".into()), Some(Instant::now()), s.turn + 1));
            return self.apikeys_wall(window, cx);
        };
        self.parts.apikeys.looking = true;
        let done = cx.background_spawn(async move { look(&omp, &lock(&LOOKING)) });
        cx.spawn_in(window, async move |this, cx| {
            let _ = done.await;
            let _ = this.update_in(cx, |this, window, cx| {
                let before = this.parts.apikeys.now.keys.clone();
                this.parts.apikeys.looking = false;
                this.apikeys_changed(window, cx);
                this.parts.apikeys.unsaid = this.apikeys_unsaid();
                // What is new and off stands first too. The other lines stay where they are.
                let part = &mut this.parts.apikeys;
                part.first.extend(part.now.keys.iter().filter(|(id, one)| !one.may && !before.contains_key(*id)).map(|(id, _)| id.clone()));
            });
        })
        .detach();
        cx.notify();
    }

    /// The part of Settings opens.
    pub fn apikeys_opened(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let part = &mut self.parts.apikeys;
        part.first = part.now.keys.iter().filter(|(_, one)| !one.may).map(|(id, _)| id.clone()).collect();
        if with(|s| s.at.is_none_or(|at| at.elapsed() > FRESH)) {
            self.apikeys_look(window, cx);
        }
    }

    /// Somebody signed in or out. An OMP that runs does not see that, so those without work start anew with the next message.
    pub fn apikeys_signed_in(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.apikeys_look(window, cx);
        let free: Vec<_> = self.chats.iter().filter(|c| self.quiet(c)).map(|c| c.known.id.clone()).collect();
        for chat in self.chats.iter_mut().filter(|c| free.contains(&c.known.id)) {
            chat.rest();
        }
    }

    fn apikeys_set(&mut self, id: &str, may: bool, window: &mut Window, cx: &mut Context<Self>) -> Result<(), String> {
        with(|s| s.choose(id, may))?;
        self.apikeys_changed(window, cx);
        Ok(())
    }

    /// A phone can take a key away, but not allow one. The error names no folder.
    pub fn apikeys_from_phone(&mut self, id: &str, may: bool, window: &mut Window, cx: &mut Context<Self>) -> Result<(), String> {
        only_off(may)?;
        self.apikeys_set(id, false, window, cx).map_err(|_| "The PC could not save this. Try again in a moment.".into())
    }

    /// Whether there is a key that could be allowed.
    pub fn apikeys_could(&self) -> bool {
        could(&self.state.snapshot)
    }
}

fn only_off(may: bool) -> Result<(), String> {
    if may { Err(view::ONLY_HERE.into()) } else { Ok(()) }
}

fn could(s: &Snapshot) -> bool {
    s.keys.values().any(One::shut)
}

#[cfg(test)]
mod tests;
