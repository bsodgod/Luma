//! The agents at work and their swarms: cards, table, one agent close up, and starting one.

use crate::Luma;
use crate::board::{now, wait};
use crate::chat::Chat;
use crate::dialog::{body, drop_form, foot, put_back};
use crate::hub::{self, HERE, Route, Snapshot};
use crate::look::*;
use crate::menu::{Aim, Rows, aimed};
use crate::net::{Asked, Item, Kind, Net, Tone, short};
use crate::omp::{Mode, With, follows, guard_run, takes_over};
use crate::spent::spent_of;
use crate::squad::Out;
use crate::{Page, squad};
use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Disableable as _, Sizable as _};
use gpui_kit::prelude::*;
use gpui_kit::*;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::ffi::c_void;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use windows_sys::Win32::Foundation::SYSTEMTIME;

/// The color of what is running.
const LIVE: u32 = GOOD;
/// How much of a prompt and of an answer the record of a run holds.
const KEPT: usize = 4000;
/// What the inspector draws of an answer or a prompt: all of it is drawn anew in every frame.
const DRAWN: usize = 20_000;
/// What `worker.mjs` puts in front of an answer that was too long to keep all of it.
const GONE: &str = "[The start is missing]";
const EFFORTS: [&str; 3] = ["fast", "balanced", "deep"];
const FILTERS: [(&str, &str); 4] = [("all", "All"), ("running", "Running"), ("ok", "Done"), ("failed", "Failed")];
const TABS: [(&str, &str); 3] = [("timeline", "Timeline"), ("output", "Output"), ("prompt", "Prompt")];
const COLUMNS: [Column; 6] = [(1.2, 110.), (0., 80.), (0.9, 90.), (0., 60.), (0., 58.), (0., 50.)];

/// Every run, and the swarms they belong to.
#[derive(Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Runs {
    pub active_count: u64,
    pub counts: BTreeMap<String, u64>,
    pub runs: Vec<Run>,
    pub swarms: Vec<Batch>,
}

/// One agent's run. The list has it in short; asked for by itself it also has its steps and texts.
#[derive(Clone, Default, Deserialize)]
#[serde(from = "Value")]
pub struct Run {
    pub id: String,
    pub swarm_id: String,
    pub task: String,
    pub status: String,
    pub category: String,
    pub provider: String,
    pub profile: String,
    pub model: String,
    pub effort: String,
    pub started_at: String,
    /// When it started, in seconds since 1970, if that is known that way.
    pub since: Option<u64>,
    pub updated_at: String,
    pub duration_ms: u64,
    pub tokens: Tokens,
    pub cost_usd: f64,
    pub session_id: String,
    pub current_action: String,
    pub prompt_preview: String,
    pub prompt: String,
    pub output: String,
    pub steps: Vec<Step>,
    /// OMP's file of all that it said, if there is one.
    pub file: String,
}

#[derive(Clone, Copy, Default)]
pub struct Tokens {
    pub input: u64,
    pub cache: u64,
    pub out: u64,
}

impl Tokens {
    pub fn total(self) -> u64 {
        self.input + self.cache + self.out
    }
}

#[derive(Clone, Default)]
pub struct Step {
    /// In UTC.
    pub at: String,
    /// The tool used, or what kind of step it is.
    pub what: String,
    pub summary: String,
}

/// Records are files that anything may have written, with nulls and fractions, so no field is relied on.
impl From<Value> for Run {
    fn from(v: Value) -> Self {
        let text = |v: &Value| v.as_str().unwrap_or_default().to_string();
        let number = |v: &Value| v.as_f64().unwrap_or(0.).max(0.) as u64;
        let step = |s: &Value| Step { at: text(&s["ts"]), what: s["tool"].as_str().or(s["kind"].as_str()).unwrap_or("step").into(), summary: text(&s["summary"]) };
        // The worker leaves without a word when its route names no model.
        let lost = v["provider"].is_null() && v["currentAction"] == "Process exited";
        Run {
            id: text(&v["id"]),
            swarm_id: text(&v["swarmId"]),
            task: text(&v["taskId"]),
            status: text(&v["status"]),
            category: text(&v["category"]),
            provider: text(&v["provider"]),
            profile: text(&v["profile"]),
            model: text(&v["model"]),
            effort: text(&v["effort"]),
            started_at: text(&v["startedAt"]),
            since: None,
            updated_at: text(&v["updatedAt"]),
            duration_ms: number(&v["durationMs"]),
            tokens: Tokens { input: number(&v["tokens"]["in"]), cache: number(&v["tokens"]["cache"]), out: number(&v["tokens"]["out"]) },
            cost_usd: v["costUsd"].as_f64().unwrap_or(0.),
            session_id: text(&v["sessionId"]),
            current_action: if lost { "Ended before it had a model. Check its route in Routing.".into() } else { text(&v["currentAction"]) },
            prompt_preview: text(&v["promptPreview"]),
            prompt: text(&v["prompt"]),
            output: text(&v["outputTail"]),
            steps: v["steps"].as_array().into_iter().flatten().map(step).collect(),
            file: text(&v["sessionFile"]),
        }
    }
}

impl Run {
    pub fn title(&self) -> &str {
        or(&self.task, or(&self.category, &self.id))
    }

    pub fn running(&self) -> bool {
        self.status == "running"
    }

    /// When it started, in seconds since 1970.
    pub fn start(&self) -> Option<u64> {
        self.since.or_else(|| moment(&self.started_at))
    }

    /// It belongs to a swarm with a lead, which this window runs.
    pub fn ours(&self) -> bool {
        self.id.starts_with(squad::MARK)
    }

    /// How long it took, or takes so far.
    pub fn took(&self) -> String {
        let so_far = || {
            let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs();
            Some(now.saturating_sub(self.start()?) * 1000)
        };
        duration(self.running().then(so_far).flatten().unwrap_or(self.duration_ms))
    }

    pub fn failed(&self) -> bool {
        matches!(self.status.as_str(), "error" | "denied" | "timeout" | "stopped")
    }

    /// An agent inside an OMP session. Luma has no record of it, only reads the session.
    pub fn inside_omp(&self) -> bool {
        self.id.starts_with("omp-")
    }

    /// Whether only the start of its prompt was kept. An older run has no more than its record, which holds this much.
    fn cut(&self) -> Option<usize> {
        let kept = if self.inside_omp() { 8000 } else { KEPT };
        (self.prompt.encode_utf16().count() == kept).then_some(kept)
    }

    /// Whether only the end of its answer was kept, for the same reason.
    fn cut_answer(&self) -> bool {
        !self.ours() && !self.inside_omp() && self.output.encode_utf16().count() == KEPT
    }
}

/// A swarm: runs that were started together.
#[derive(Clone, Default, Deserialize)]
#[serde(from = "Value")]
pub struct Batch {
    pub id: String,
    pub status: String,
}

impl From<Value> for Batch {
    fn from(v: Value) -> Self {
        let text = |key: &str| v[key].as_str().unwrap_or_default().to_string();
        Batch { id: text("id"), status: text("status") }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum View {
    Net,
    Cards,
    Table,
    /// The swarms with a lead.
    Board,
}

/// What this page remembers.
pub struct Swarm {
    /// The project whose runs these are.
    project: String,
    pub view: View,
    net: Entity<Net>,
    filter: &'static str,
    search: Entity<InputState>,
    /// The run shown in the inspector.
    picked: Option<String>,
    /// A chat shown there instead.
    chat: Option<String>,
    tab: &'static str,
    /// All of the picked run.
    detail: Option<Run>,
    /// The chat of an agent beside the page.
    pub side: Option<crate::beside::Side>,
    /// How many runs the lists show.
    most: usize,
    /// The run asked for, how old it was then, and which backend was asked, so that it is not asked for again.
    asked: Option<(String, String, String, usize)>,
    /// The run whose details could not be read, and why.
    refused: Option<(String, String)>,
    form: Option<Form>,
    /// Those that were closed with something in them, or before an answer came.
    left: Vec<Form>,
    /// The window is not high enough for the board and the numbers above it.
    pub low: bool,
    _watching: [Subscription; 3],
}

/// What a new agent starts filled in with; what is empty is left to its defaults.
#[derive(Default)]
pub struct Agent {
    pub category: String,
    pub effort: String,
    pub task: String,
    pub prompt: String,
    /// The prompt was cut to this many characters.
    pub cut: Option<usize>,
    /// The program it is to look into, which the person picked. Starting it is the yes to that.
    pub opens: Option<String>,
}

struct Form {
    category: String,
    effort: String,
    /// What it may do, by the backend's word. Nothing is picked at first.
    may: &'static str,
    task: Entity<InputState>,
    prompt: Entity<TextareaState>,
    /// The person picked how hard it thinks, so the category does not.
    picked: bool,
    /// The label and the prompt it opened with.
    was: (String, String),
    cut: Option<usize>,
    opens: Option<String>,
    /// It works in a separate copy of the folder.
    apart: bool,
    sending: bool,
    _typing: Subscription,
}

impl Form {
    fn typed(&self, cx: &App) -> bool {
        let (task, prompt) = (self.task.read(cx).value(), self.prompt.read(cx).value());
        (*task != *self.was.0 || *prompt != *self.was.1) && !(task.trim().is_empty() && prompt.trim().is_empty())
    }
}

/// How many runs or swarms a list shows at first, and how many more a click adds.
pub const MOST: usize = 60;

/// The first of a list, and those behind them that have to stay in sight. Says how many are left out.
pub fn newest<T>(all: Vec<T>, most: usize, keep: impl Fn(&T) -> bool) -> (Vec<T>, usize) {
    let count = all.len();
    let shown: Vec<T> = all.into_iter().enumerate().filter(|(i, one)| *i < most || keep(one)).map(|(_, one)| one).collect();
    let left = count - shown.len();
    (shown, left)
}

/// How hard an agent of this route thinks, as long as the person picks nothing else.
fn effort_of(s: &Snapshot, category: &str) -> String {
    let route = s.categories.get(category).and_then(|r| r.effort.as_deref()).filter(|e| EFFORTS.contains(e));
    route.unwrap_or(or(&s.settings.default_effort, "balanced")).into()
}

/// Who runs an agent of this route first.
fn first_of<'a>(s: &Snapshot, route: &'a Route) -> Option<&'a hub::Step> {
    let chain = &route.resolved.chain;
    match crate::apikeys::instead(s, route) {
        Some((provider, model)) => chain.iter().find(|step| step.provider == provider && step.model == model),
        None => chain.first(),
    }
}

/// What the form says about who runs an agent for this kind of task, and whether that is paid by use.
fn who_runs(s: &Snapshot, category: &str, spent: &[Out]) -> (String, bool) {
    let Some(route) = s.categories.get(category) else {
        let by_key = |(id, r): (&String, &Route)| first_of(s, r).is_some_and(|f| f.ready && s.may_cost(&f.provider)).then(|| or(&r.label, id).to_string());
        let names: Vec<_> = s.categories.iter().filter_map(by_key).collect();
        let paid = if names.is_empty() { String::new() } else { format!(" Paid by use now: {}.", crate::apikeys::few(&names)) };
        return (format!("The task decides the route, and with it the model.{paid}"), !names.is_empty());
    };
    let Some(first) = first_of(s, route).filter(|f| !f.model.is_empty()) else { return Default::default() };
    let costs = first.ready && s.may_cost(&first.provider);
    let on = match () {
        _ if !first.ready => format!("No account for {} is signed in.", first.model),
        _ if costs => format!("Runs on {}. It is paid by use (API key).", first.model),
        _ if HERE.contains(&first.provider.as_str()) => format!("Runs on {}, on this PC.", first.model),
        _ => format!("Runs on {}, in your plan.", first.model),
    };
    let alone = !s.settings.auto_fallback || crate::apikeys::instead(s, route).is_some();
    let next = route.resolved.chain.get(1).filter(|next| !alone && !next.model.is_empty());
    let gone = |step: &hub::Step| spent.iter().find(|o| o.model == format!("{}/{}", step.provider, step.model)).and_then(|o| o.until);
    if let (Some(at), Some(next)) = (gone(first).filter(|_| first.ready), next.filter(|next| next.ready && gone(next).is_none() && follows(s, &first.provider, &next.provider))) {
        return (format!("{} is used up until {}, so {} does it.", first.model, wait::clock(at, now()), next.model), s.may_cost(&next.provider));
    }
    let then = next.map(|next| match () {
        _ if follows(s, &first.provider, &next.provider) => format!("{} takes over.", next.model),
        _ if s.off(&next.provider) => format!("nothing takes over: the API key for {} is off.", next.model),
        _ if s.may_cost(&next.provider) => format!("nothing takes over: {} is paid by use.", next.model),
        _ => format!("nothing takes over: {} is in another plan of the same maker.", next.model),
    });
    (on + &then.map_or(String::new(), |then| format!(" {} {then}", if first.ready { "If that fails," } else { "Then" })), costs)
}

/// The end of a long text, from the start of a line if one is near.
fn end_of(text: &str) -> &str {
    let Some((from, _)) = text.char_indices().rev().nth(DRAWN - 1) else { return text };
    let end = &text[from..];
    end.split_once('\n').map_or(end, |(first, rest)| if first.len() < 500 { rest } else { end })
}

/// The start of a long text.
fn start_of(text: &str) -> &str {
    text.char_indices().nth(DRAWN).map_or(text, |(at, _)| &text[..at])
}

/// What became of the list of runs.
fn cleared(swarms: usize, runs: usize) -> String {
    let some = |n: usize, one: &str| (n > 0).then(|| format!("{n} {one}{}", if n == 1 { "" } else { "s" }));
    let all: Vec<_> = [some(swarms, "swarm"), some(runs, "agent run")].into_iter().flatten().collect();
    if all.is_empty() { "There was nothing to clear.".into() } else { format!("Cleared {}.", all.join(" and ")) }
}

impl Swarm {
    pub fn new(window: &mut Window, cx: &mut Context<Luma>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Filter runs…"));
        let net = cx.new(|cx| Net::new("Click an agent to open its chat.", 1., cx));
        let _watching = [
            cx.subscribe(&search, |_, _, event: &InputEvent, cx| if matches!(event, InputEvent::Change) { cx.notify() }),
            cx.subscribe_in(&net, window, |this, _, asked: &Asked, window, cx| match asked {
                Asked::Pick(Some((Kind::Run, id))) => {
                    this.pick_run(id.clone(), window, cx);
                    this.side_agent(id, window, cx);
                }
                Asked::Pick(Some((Kind::Chat, id))) => {
                    this.pick_chat(id.clone(), cx);
                    this.open_from_net(Kind::Chat, id, window, cx);
                }
                // The chat that started them.
                Asked::Pick(Some((Kind::Swarm, id))) if id.starts_with("omp-") => {
                    if let Some(known) = this.saved.chats.iter().find(|k| k.id == id["omp-".len()..]).cloned() {
                        this.side_open(known, window, cx);
                    }
                }
                // The lead speaks for its swarm.
                Asked::Pick(Some((Kind::Swarm, id))) if id.starts_with(squad::MARK) => this.side_agent(&format!("{id}/0"), window, cx),
                Asked::Pick(_) => {
                    this.swarm.chat = None;
                    cx.notify();
                }
                Asked::Open(kind, id) => this.open_from_net(*kind, id, window, cx),
            }),
            cx.observe_window_bounds(window, |this, window, _| this.swarm.low = low(window)),
        ];
        Self { project: String::new(), view: View::Net, net, filter: "all", search, picked: None, chat: None, tab: "timeline", detail: None, side: None, most: MOST, asked: None, refused: None, form: None, left: vec![], low: low(window), _watching }
    }

    /// Closes the dialog of this page.
    pub fn close_form(&mut self) {
        self.left.extend(self.form.take());
    }

    /// Whether a task was written that no agent has.
    pub fn typed(&self, cx: &App) -> bool {
        self.form.iter().chain(&self.left).any(|f| f.typed(cx))
    }

    fn form_of(&mut self, number: EntityId) -> Option<&mut Form> {
        self.form.iter_mut().chain(&mut self.left).find(|f| f.prompt.entity_id() == number)
    }
}

fn low(window: &Window) -> bool {
    window.viewport_size().height < px(700.)
}

fn or<'a>(text: &'a str, other: &'a str) -> &'a str {
    if text.is_empty() { other } else { text }
}

fn duration(ms: u64) -> String {
    match ms {
        0..1_000 => format!("{ms}ms"),
        1_000..60_000 => format!("{:.1}s", ms as f64 / 1e3),
        _ => format!("{}m {}s", ms / 60_000, ms / 1_000 % 60),
    }
}

pub fn cost(usd: f64) -> String {
    match usd {
        u if u <= 0. => "—".into(),
        u if u < 0.01 => "<$0.01".into(),
        u => format!("${u:.2}"),
    }
}

/// Such a time in seconds since 1970.
pub fn moment(at: &str) -> Option<u64> {
    parts(at).and_then(seconds)
}

/// The parts of a time such as "2026-12-23T20:19:40.248Z".
fn parts(at: &str) -> Option<[u16; 6]> {
    let mut found = at.strip_suffix('Z')?.split(['-', 'T', ':', '.']).map(|p| p.parse::<u16>().ok());
    let mut next = || found.next().flatten();
    Some([next()?, next()?, next()?, next()?, next()?, next()?])
}

/// Seconds since 1970 of a time in UTC. Services write years long gone for "never", and those have none.
fn seconds(parts: [u16; 6]) -> Option<u64> {
    let [year, month, day, hour, minute, second] = parts.map(i64::from);
    // Counted from March, so that the leap day is the last of its year.
    let (y, m) = if month > 2 { (year, month - 3) } else { (year - 1, month + 9) };
    let days = y * 365 + y / 4 - y / 100 + y / 400 + (153 * m + 2) / 5 + day - 1 - 719_468;
    u64::try_from(((days * 24 + hour) * 60 + minute) * 60 + second).ok()
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn SystemTimeToTzSpecificLocalTime(zone: *const c_void, utc: *const SYSTEMTIME, local: *mut SYSTEMTIME) -> i32;
}

/// The date and time here, of a time in UTC.
pub fn here(at: &str) -> Option<[u16; 6]> {
    let [year, month, day, hour, minute, second] = parts(at)?;
    let utc = SYSTEMTIME { wYear: year, wMonth: month, wDayOfWeek: 0, wDay: day, wHour: hour, wMinute: minute, wSecond: second, wMilliseconds: 0 };
    let mut local = utc;
    // SAFETY: both point to a SYSTEMTIME, and no zone means this computer's.
    let ok = unsafe { SystemTimeToTzSpecificLocalTime(std::ptr::null(), &utc, &mut local) } != 0;
    let t = if ok { local } else { utc };
    Some([t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond])
}

/// The time of day here, of a time in UTC.
pub fn clock(at: &str) -> String {
    here(at).map_or(at.into(), |[.., hour, minute, second]| format!("{hour:02}:{minute:02}:{second:02}"))
}

fn tone(status: &str) -> u32 {
    match status {
        "running" => LIVE,
        "ok" => GOOD,
        "waiting" | "skipped" => DIM,
        _ => BAD,
    }
}

/// Fades in and out, to say that it is going on.
fn pulse(id: impl Into<ElementId>, what: Div) -> impl IntoElement {
    what.with_animation(id, Animation::new(Duration::from_millis(1600)).repeat(), |d, t| d.opacity(0.55 + 0.45 * (2. * t - 1.).abs()))
}

fn status(id: &str, status: &str) -> AnyElement {
    let word = div().flex_none().font_family(MONO).text_size(px(11.5)).text_color(rgb(tone(status))).child(status.to_string());
    if status == "running" { pulse(SharedString::from(format!("live-{id}")), word).into_any_element() } else { word.into_any_element() }
}

fn state_of(chat: &Chat) -> &'static str {
    if chat.asking() {
        "waiting"
    } else if chat.running() {
        "working"
    } else {
        "idle"
    }
}

/// A long text as it is.
fn text_box(text: &str) -> Div {
    div().p(px(10.)).rounded(px(8.)).border_1().border_color(rgb(LINE)).bg(rgb(INSET)).font_family(MONO).text_size(px(11.5)).child(text.to_string())
}

/// The head and the scrolling body of the inspector.
fn inspector(id: String, title: String, sub: String, content: Vec<AnyElement>) -> Div {
    let room = Room::now();
    col()
        .flex_none()
        // Under a low stage it gives way first.
        .map(|d| if room.stacked() { d.h(px(180.)).min_h_0().flex_shrink(9.).border_t_1() } else { d.w(room.side(236., 210., 190.)).h_full().border_l_1() })
        .bg(rgb(RAIL))
        .border_color(rgb(LINE))
        .child(col().flex_none().px(px(14.)).py_3().border_b_1().border_color(rgb(LINE)).child(div().truncate().font_weight(FontWeight::MEDIUM).child(title)).child(mono().child(sub)))
        // A new id for each thing shown, so that each starts at its top.
        .child(div().id(SharedString::from(id)).flex_1().min_h_0().overflow_y_scroll().child(col().px(px(14.)).py_3().gap(px(10.)).children(content)))
}

impl Luma {
    fn runs(&self) -> &[Run] {
        &self.state.snapshot.runs_summary.runs
    }

    /// How many members of swarms with a lead are like this. The backend does not count them.
    pub fn team_runs(&self, like: fn(&Run) -> bool) -> u64 {
        self.runs().iter().filter(|r| r.ours() && like(r)).count() as u64
    }

    /// How many agents work now.
    pub fn live(&self) -> u64 {
        self.state.snapshot.runs_summary.active_count + self.board.working(self.saved.project.as_ref()) as u64
    }

    /// One of the runs that the page lists.
    pub fn run_of(&self, id: &str) -> Option<&Run> {
        self.runs().iter().find(|r| r.id == id)
    }

    /// All that is known of a run: its details, if those are the ones that were read.
    pub fn run_known(&self, id: &str) -> Option<&Run> {
        self.swarm.detail.as_ref().filter(|d| d.id == id).or_else(|| self.run_of(id))
    }

    /// Opens the chat of an agent beside the page.
    pub fn side_agent(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if !id.starts_with(squad::MARK) {
            return self.agent_open(id, window, cx);
        }
        match self.member_chat(id) {
            Some(known) => self.side_open(known, window, cx),
            None => self.say("This agent has not started yet, so it has no chat.", window, cx),
        }
    }

    fn picked_run(&self) -> Option<&Run> {
        let id = self.swarm.picked.as_ref()?;
        self.runs().iter().find(|r| &r.id == id)
    }

    /// Runs after the state was read again.
    pub fn sync_swarm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.mix_squads();
        let project = &self.state.snapshot.vault.active_project;
        if self.swarm.project != *project {
            self.swarm.project = project.clone();
            (self.swarm.picked, self.swarm.chat, self.swarm.detail, self.swarm.asked) = (None, None, None, None);
        }
        if self.picked_run().is_none() {
            self.swarm.picked = self.runs().first().map(|r| r.id.clone());
        }
        self.read_run(window, cx);
        self.agent_beat(cx);
    }

    /// Asks for all of the picked run, if it changed since the last time.
    fn read_run(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // The window itself knows all of its own.
        let Some(run) = self.picked_run().filter(|r| !r.ours()) else { return };
        let key = (run.id.clone(), run.updated_at.clone(), run.status.clone(), self.run);
        if self.swarm.asked.as_ref() == Some(&key) {
            return;
        }
        let id = key.0.clone();
        self.swarm.asked = Some(key);
        self.request(json!({ "op": "run_detail", "args": { "id": id } }), window, cx, move |this, answer, _, _| {
            // Another run was asked for meanwhile.
            if this.swarm.asked.as_ref().is_none_or(|asked| asked.0 != id) {
                return;
            }
            match answer {
                Ok(answer) => (this.swarm.detail, this.swarm.refused) = (Some(Run::from(answer.data)), None),
                // It is asked for again when the state is read next, so the inspector says why, not a message each time.
                Err(why) => (this.swarm.asked, this.swarm.refused) = (None, Some((id, why))),
            }
        });
    }

    pub fn pick_run(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        (self.swarm.picked, self.swarm.chat) = (Some(id), None);
        self.read_run(window, cx);
        cx.notify();
    }

    /// The same, with the cards around it.
    pub fn show_run(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        (self.swarm.view, self.page) = (View::Cards, Page::Swarm);
        self.pick_run(id, window, cx);
    }

    pub fn pick_chat(&mut self, id: String, cx: &mut Context<Self>) {
        if self.swarm.view == View::Net {
            self.swarm.net.update(cx, |net, cx| net.show(Some((Kind::Chat, id.clone())), cx));
        }
        self.swarm.chat = Some(id);
        cx.notify();
    }

    pub fn stop_run(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        let args = json!({ "id": id, "project": self.swarm.project });
        self.change("ai_hub_stop_run", args, window, cx, |_, _, _| {});
    }

    /// The dialog, filled with what a run was started with.
    fn run_again(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        // The list only has the start of the prompt.
        self.request(json!({ "op": "run_detail", "args": { "id": id } }), window, cx, |this, answer, window, cx| match answer {
            Ok(answer) => {
                let run = Run::from(answer.data);
                let prompt = or(&run.prompt, &run.prompt_preview).to_string();
                this.new_run(Agent { cut: run.cut(), category: run.category, effort: run.effort, task: run.task, prompt, opens: None }, window, cx);
            }
            Err(why) => this.fail(why, window, cx),
        });
    }

    /// Opens the dialog, with what was written in it if it was closed over the same.
    pub fn new_run(&mut self, like: Agent, window: &mut Window, cx: &mut Context<Self>) {
        self.swarm.close_form();
        let was = (like.task.clone(), like.prompt.clone());
        if let Some(form) = put_back(&mut self.swarm.left, |f| f.sending || f.typed(cx), |f| f.was == was && f.opens == like.opens) {
            form.prompt.update(cx, |prompt, cx| prompt.focus(window, cx));
            self.swarm.form = Some(form);
            return cx.notify();
        }
        let snapshot = &self.state.snapshot;
        let picked = EFFORTS.contains(&like.effort.as_str());
        let category = if snapshot.categories.contains_key(&like.category) { like.category } else { "auto".into() };
        let effort = if picked { like.effort } else { or(&snapshot.settings.default_effort, "balanced").into() };
        let task = cx.new(|cx| InputState::new(window, cx).placeholder("e.g. refactor-auth").default_value(like.task));
        let prompt = cx.new(|cx| TextareaState::new(window, cx).placeholder("Describe what this agent should investigate or build…").auto_grow(6, 6).default_value(like.prompt));
        prompt.update(cx, |prompt, cx| prompt.focus(window, cx));
        let _typing = cx.subscribe_in(&prompt, window, |this, _, event: &InputEvent, window, cx| if matches!(event, InputEvent::PressEnter { secondary: true, .. }) { this.launch(window, cx) });
        self.swarm.form = Some(Form { category, effort, picked, may: "", task, prompt, was, cut: like.cut, opens: like.opens, apart: self.board.plan.apart(), sending: false, _typing });
        cx.notify();
    }

    fn launch(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.vault_late(window, cx) {
            return;
        }
        let folder = self.project();
        let routes = &self.state.snapshot.categories;
        let bare = |r: &Route| r.primary.model.is_none() && r.fallback.as_ref().is_none_or(|f| f.model.is_none());
        let may = self.agent_may(self.swarm.form.as_ref().map_or("", |f| f.may)).1.0;
        let Some(form) = &mut self.swarm.form else { return };
        let prompt = form.prompt.read(cx).value().trim().to_string();
        if prompt.is_empty() || form.sending {
            return;
        }
        let lacking = match routes.get(&form.category) {
            Some(route) => bare(route).then(|| format!("No model chosen for {}. Pick one in Routing.", or(&route.label, &form.category))).or_else(|| crate::apikeys::lacking(&self.state.snapshot, route)),
            None => (!routes.is_empty() && routes.values().all(bare)).then(|| "No route has a model yet. Pick one in Routing.".into()),
        };
        if let Some(why) = lacking {
            return self.fail(why, window, cx);
        }
        let Some(folder) = folder else { return self.fail("Open a folder first. An agent works in one.".into(), window, cx) };
        if !crate::folders::there(&folder) {
            return self.fail(crate::folders::look(&folder).why(&folder.display().to_string()), window, cx);
        }
        if form.apart && form.opens.is_none() && may != "default" {
            let mode = if may == "bypassPermissions" { Mode::Full } else { Mode::Ask };
            let (route, effort, title) = (form.category.clone(), form.effort.clone(), form.task.read(cx).value().trim().to_string());
            return match self.start_alone(folder.display().to_string(), &title, prompt, &route, effort, mode, window, cx) {
                Ok(()) => self.swarm.form = None,
                Err(why) => self.fail(why, window, cx),
            };
        }
        form.sending = true;
        let place = folder.clone();
        // The backend has no name for what an agent may do. A profile is something it hands on and nobody uses.
        let mut args = json!({ "prompt": prompt, "category": form.category, "effort": form.effort, "profile": may, "project": self.swarm.project });
        if let Some((provider, model)) = routes.get(&form.category).and_then(|route| crate::apikeys::instead(&self.state.snapshot, route)) {
            (args["provider"], args["model"]) = (provider.into(), model.into());
        }
        let task = form.task.read(cx).value().trim().to_string();
        if !task.is_empty() {
            args["taskId"] = task.into();
        }
        args["cwd"] = json!(folder);
        let number = form.prompt.entity_id();
        // The worker picks the route itself, so the accounts of all routes go along.
        let with = With { accounts: self.state.snapshot.left_out("", true), opens: form.opens.clone(), next: takes_over(&self.state.snapshot) };
        cx.spawn_in(window, async move |this, cx| {
            // OMP may take long to say what is switched off in its settings.
            let ready = cx.background_spawn(async move { guard_run(&place, may, with) }).await;
            let _ = this.update_in(cx, |this, window, cx| match ready {
                Ok(()) => this.send_run(number, args, window, cx),
                Err(why) => this.run_refused(number, why, window, cx),
            });
        })
        .detach();
        cx.notify();
    }

    /// The form of this `number` stays open with what was typed. Another one can be open by now.
    fn run_refused(&mut self, number: EntityId, why: String, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(form) = self.swarm.form_of(number) {
            form.sending = false;
        }
        self.fail(why, window, cx);
        cx.notify();
    }

    fn send_run(&mut self, number: EntityId, args: Value, window: &mut Window, cx: &mut Context<Self>) {
        self.request(json!({ "tool": "ai_hub_launch_run", "args": args }), window, cx, move |this, answer, window, cx| match answer {
            Ok(answer) => {
                drop_form(&mut this.swarm.form, &mut this.swarm.left, |f| f.prompt.entity_id() == number);
                this.say(answer.text.lines().next().unwrap_or("Launched").to_string(), window, cx);
                this.refresh(window, cx);
            }
            Err(why) => this.run_refused(number, why, window, cx),
        });
    }

    /// The buttons at the right of the page's title.
    pub fn swarm_actions(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let agent = button("run-agent", "+ Run agent").outline().on_click(cx.listener(|this, _, window, cx| this.new_run(Agent::default(), window, cx)));
        let swarm = button("new-swarm", "+ New swarm").primary().on_click(cx.listener(|this, _, window, cx| this.new_squad(window, cx)));
        Some(row().gap(px(6.)).child(agent).child(swarm).into_any_element())
    }

    pub fn swarm_page(&self, cx: &mut Context<Self>) -> AnyElement {
        let room = Room::now();
        let page = col().size_full().map(|d| match room.window {
            ..=520. => d.px_2().py(px(6.)).gap(px(5.)),
            ..=760. => d.px(px(10.)).pt_2().pb(px(10.)).gap(px(6.)),
            _ => d.px(px(22.)).pt(px(18.)).pb(px(18.)).gap_3(),
        });
        if !self.loaded {
            return page.child(empty(self.waiting("Loading Luma…"))).into_any_element();
        }
        let stage = match self.swarm.view {
            View::Net => {
                let things = self.things();
                self.swarm.net.update(cx, |net, _| net.set(things));
                aimed(div().size_full(), Aim::Net, cx).child(self.swarm.net.clone()).into_any_element()
            }
            View::Cards => self.run_cards(cx),
            View::Table => self.run_table(cx),
            View::Board => {
                let shown = self.board.shown.as_ref().and_then(|id| self.board.find(id)).is_some_and(|s| Some(&s.project) == self.saved.project.as_ref());
                let first = if shown { vec![] } else { self.drawn(|f| f.on_start, cx) };
                let above = (!first.is_empty()).then(|| col().flex_none().max_w(px(780.)).px(px(14.)).pt(px(14.)).gap_1().children(first));
                col().size_full().children(above).child(div().flex_1().min_h_0().child(self.board_view(cx))).into_any_element()
            }
        };
        let board = self.swarm.view == View::Board;
        let split = div().flex().when(room.stacked(), |d| d.flex_col()).flex_1().min_h_0().overflow_hidden().rounded(px(9.)).border_1().border_color(rgb(LINE));
        let stage = col().flex_1().min_w_0().min_h_0().h_full().when(room.stacked(), |d| d.flex_basis(px(140.))).child(stage);
        let split = split.child(stage).children((!board && room.window > 520. && !(self.agent_side() && self.swarm.view == View::Net)).then(|| self.inspector(cx)));
        // In a small window the runs need the height more, and so does an agent's question on the board, so that its buttons are in sight.
        let tight = self.swarm.low || room.tight();
        page.children((!tight).then(|| self.stats())).children((!board || !tight).then(|| self.chat_bar(cx))).child(self.toolbar(cx)).child(split).into_any_element()
    }

    fn stats(&self) -> Div {
        let now = &self.state.snapshot.runs_summary;
        let n = |key: &str, like: fn(&Run) -> bool| (now.counts.get(key).copied().unwrap_or(0) + self.team_runs(like)).to_string();
        let tokens = now.runs.iter().map(|r| r.tokens.total()).sum();
        let open = self.open_chats().count();
        let failed = n("failed", Run::failed);
        let bad = if failed == "0" { TEXT } else { BAD };
        figures(vec![
            (self.live().to_string(), "Running now".into(), if self.live() > 0 { GOOD } else { TEXT }),
            (n("ok", |r| r.status == "ok"), "Completed".into(), TEXT),
            (failed, "Failed or stopped".into(), bad),
            (count(tokens), "Tokens in this project".into(), TEXT),
            (open.to_string(), "Open chats".into(), TEXT),
        ])
    }

    /// The person's own chats that are open. Those of swarms show up as runs.
    fn open_chats(&self) -> impl Iterator<Item = &Chat> {
        self.chats.iter().filter(|c| c.known.own() && (c.running() || !c.known.title.is_empty()))
    }

    fn chat_bar(&self, cx: &mut Context<Self>) -> Div {
        let open: Vec<_> = self.open_chats().collect();
        let none = open.is_empty().then(|| small().child("No open chats in this window."));
        let chosen = open.into_iter().map(|c| {
            let (known, id) = (c.known.clone(), c.known.id.clone());
            let selected = self.swarm.chat.as_ref() == Some(&id);
            let tip = SharedString::from(format!("{} · {}\nClick to show it here, click again to open it", known.title, known.project));
            let chip = chip(SharedString::from(format!("chat-{id}")), format!("{} · {}", known.title, state_of(c)), selected || c.running()).max_w_full().truncate();
            aimed(chip, Aim::Chat(id.clone()), cx)
                .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
                .on_click(cx.listener(move |this, _, window, cx| {
                    if selected {
                        this.open_chat(known.clone(), window, cx);
                    } else {
                        this.pick_chat(id.clone(), cx);
                    }
                }))
        });
        let chosen: Vec<_> = chosen.collect();
        let tight = self.swarm.low || Room::now().tight();
        row()
            .flex_none()
            .gap_2()
            .map(|d| if Room::now().tight() { d.px_2().py_1() } else { d.px(px(10.)).py(px(7.)) })
            .rounded(px(8.))
            .border_1()
            .border_color(rgb(LINE))
            .bg(rgb(RAISED))
            .child(small().flex_none().text_size(px(11.)).font_weight(FontWeight::SEMIBOLD).child("Chats"))
            .child(div().id("open-chats").flex_1().min_w_0().max_h(px(if tight { 52. } else { 110. })).overflow_y_scroll().child(chips().children(chosen).children(none)))
    }

    fn toolbar(&self, cx: &mut Context<Self>) -> Div {
        let s = &self.swarm;
        let views = [(View::Net, "view-3d", "3D Network"), (View::Cards, "view-cards", "Workspace"), (View::Table, "view-table", "Table"), (View::Board, "view-board", "Swarms")].map(|(view, id, name)| {
            part(id, name, s.view == view).on_click(cx.listener(move |this, _, _, cx| {
                this.swarm.view = view;
                cx.notify();
            }))
        });
        let filters = matches!(s.view, View::Cards | View::Table).then(|| {
            let list = FILTERS.map(|(id, name)| {
                chip(SharedString::from(format!("filter-{id}")), name, s.filter == id).on_click(cx.listener(move |this, _, _, cx| {
                    this.swarm.filter = id;
                    cx.notify();
                }))
            });
            row().flex_wrap().gap_2().child(row().gap(px(5.)).children(list)).child(div().w(px(170.)).child(Input::new(&s.search).h(px(26.)).bg(rgb(INSET))))
        });
        let clear = button("clear-runs", "Clear history").outline().on_click(cx.listener(|this, _, _, cx| {
            this.confirm("Clear finished runs?", "Removes completed and failed runs and swarms for this project. What these swarms changed in your files stays, but can no longer be undone. OMP keeps the agents' conversations. Active agents stay untouched, and so do the ones OMP keeps itself.", "Clear history", |this, window, cx| {
                let swarms = this.forget_squads();
                let waits = this.board.all.iter().filter(|s| s.over() && s.kept_apart() && Some(&s.project) == this.saved.project.as_ref()).count();
                this.tool("ai_hub_clear_runs", json!({ "project": this.swarm.project }), window, cx, move |this, answer, window, cx| {
                    let more = |key: &str| answer.data["result"][key].as_u64().unwrap_or_default() as usize;
                    let waits = match waits {
                        0 => "",
                        1 => " One swarm stays, because its changes wait in a copy.",
                        _ => " Some swarms stay, because their changes wait in copies.",
                    };
                    this.say(cleared(swarms + more("removedSwarms"), more("removedRuns")) + waits, window, cx);
                    this.refresh(window, cx);
                });
            }, cx);
        }));
        let kept = (matches!(s.view, View::Cards | View::Table) && Room::now().page > 1000.).then(|| small().child("Luma keeps the last 80 runs of each folder."));
        row().flex_none().flex_wrap().gap_2().child(segment().children(views)).children(filters).child(div().flex_1()).children(kept).children((s.view != View::Board || !Room::now().stacked()).then_some(clear))
    }

    /// The runs that pass the filter.
    fn shown(&self, cx: &App) -> Vec<&Run> {
        let find = self.swarm.search.read(cx).value().trim().to_lowercase();
        let filter = self.swarm.filter;
        let fits = |r: &&Run| match filter {
            "running" => r.running(),
            "ok" => r.status == "ok",
            "failed" => r.failed(),
            _ => true,
        };
        self.runs().iter().filter(fits).filter(|r| find.is_empty() || format!("{} {} {} {}", r.task, r.category, r.model, r.prompt_preview).to_lowercase().contains(&find)).collect()
    }

    /// Of those the newest, and whatever goes on or is picked.
    fn drawn_runs(&self, cx: &App) -> (Vec<&Run>, usize) {
        newest(self.shown(cx), self.swarm.most, |r| r.running() || r.status == "waiting" || self.selected(&r.id))
    }

    /// Under a list that does not show everything.
    fn more_runs(&self, left: usize, cx: &mut Context<Self>) -> Option<Div> {
        let more = || button("more-runs", format!("Show {} more", left.min(MOST))).ghost().on_click(cx.listener(|this, _, _, cx| {
            this.swarm.most += MOST;
            cx.notify();
        }));
        (left > 0).then(|| row().justify_center().py_2().child(more()))
    }

    fn selected(&self, id: &str) -> bool {
        self.swarm.chat.is_none() && self.swarm.picked.as_deref() == Some(id)
    }

    fn run_cards(&self, cx: &mut Context<Self>) -> AnyElement {
        let (shown, left) = self.drawn_runs(cx);
        if shown.is_empty() {
            return div().p_3().child(empty("No agent runs match in this project. Click + Run agent to launch one.")).into_any_element();
        }
        let cards: Vec<_> = shown.into_iter().map(|r| {
            let (on, id) = (self.selected(&r.id), r.id.clone());
            let card = col()
                .id(SharedString::from(format!("card-{id}")))
                .test_support()
                .aria_label(r.title().to_string())
                .relative()
                .overflow_hidden()
                .flex_grow(1.)
                .flex_basis(px(260.))
                .min_w_0()
                .p_3()
                .gap(px(6.))
                .rounded(px(8.))
                .border_1()
                .border_color(rgb(if on { LIGHT } else { LINE }))
                .bg(rgb(if on { HOVER } else { RAISED }))
                .cursor_pointer()
                .when(!on, |d| d.hover(|d| d.bg(rgb(HOVER)).border_color(rgb(EDGE))))
                .when(r.running(), |d| d.child(div().absolute().left_0().top_0().bottom_0().w(px(2.)).bg(rgb(GOOD))))
                .child(row().justify_between().gap_2().child(div().min_w_0().truncate().font_weight(FontWeight::MEDIUM).child(r.title().to_string())).child(status(&r.id, &r.status)))
                .child(mono().truncate().child(format!("{} · {} · {}", r.provider, or(&r.model, "default"), r.took())))
                .child(small().truncate().child(or(&r.current_action, &r.prompt_preview).to_string()));
            aimed(card, Aim::Run(id.clone()), cx).on_click(cx.listener(move |this, _, window, cx| this.pick_run(id.clone(), window, cx)))
        }).collect();
        // Empty ones take up the rest of the last line, so that its cards keep the width of the others.
        let rest = (0..4).map(|_| div().h_0().flex_grow(1.).flex_basis(px(260.)).min_w_0());
        div().id("run-cards").size_full().overflow_y_scroll().child(div().flex().flex_wrap().items_start().gap_x(px(10.)).gap_y(px(10.)).p_3().children(cards).children(rest)).children(self.more_runs(left, cx)).into_any_element()
    }

    fn run_table(&self, cx: &mut Context<Self>) -> AnyElement {
        let (shown, left) = self.drawn_runs(cx);
        let rows: Vec<_> = shown.into_iter().map(|r| {
            let (on, id) = (self.selected(&r.id), r.id.clone());
            let name = or(&r.task, or(&r.prompt_preview, &r.id)).to_string();
            let text = |i: usize, value: String| cell(COLUMNS[i]).child(mono().truncate().child(value));
            let line = line(SharedString::from(format!("row-{id}")))
                .test_support()
                .aria_label(name.clone())
                .relative()
                .cursor_pointer()
                .when(on, |d| d.bg(rgb(HOVER)).child(div().absolute().left_0().top_0().bottom_0().w(px(2.)).bg(rgb(LIGHT))))
                .child(cell(COLUMNS[0]).child(div().truncate().font_weight(FontWeight::MEDIUM).child(name)))
                .child(text(1, r.category.clone()))
                .child(text(2, r.model.clone()))
                .child(cell(COLUMNS[3]).child(status(&r.id, &r.status)))
                .child(text(4, r.took()))
                .child(text(5, count(r.tokens.total())).text_right());
            aimed(line, Aim::Run(id.clone()), cx).on_click(cx.listener(move |this, _, window, cx| this.pick_run(id.clone(), window, cx))).into_any_element()
        }).collect();
        let table = table(&COLUMNS, &["Task", "Category", "Model", "Status", "Time", "Tokens"], rows, "No runs match for this project.");
        div().id("run-table").size_full().overflow_y_scroll().child(div().p(px(10.)).child(table)).children(self.more_runs(left, cx)).into_any_element()
    }

    fn inspector(&self, cx: &mut Context<Self>) -> Div {
        if let Some(chat) = self.chats.iter().find(|c| Some(&c.known.id) == self.swarm.chat.as_ref()) {
            return self.chat_inspector(chat, cx);
        }
        let Some(run) = self.picked_run() else {
            let none = empty("Select an agent node or run to inspect its live steps, output, and prompt.").into_any_element();
            return inspector("nothing".into(), "Inspector".into(), "Select an agent".into(), vec![none]);
        };
        let own = self.member_detail(&run.id);
        let detail = own.as_ref().or(self.swarm.detail.as_ref().filter(|d| d.id == run.id));
        let (id, session) = (run.id.clone(), run.session_id.clone());
        let t = run.tokens;
        let info = col()
            .flex_grow(1.)
            .flex_basis(px(200.))
            .min_w_0()
            .child(div().truncate().font_family(MONO).text_size(px(12.)).child(format!("{}/{} · {}", run.provider, or(&run.profile, "default"), or(&run.model, "default"))))
            .child(mono().child(format!("{} in / {} cache / {} out · {}", count(t.input), count(t.cache), count(t.out), cost(run.cost_usd))));
        let act = if run.ours() {
            let id = id.clone();
            run.running().then(|| button("run-stop", "Stop").danger().on_click(cx.listener(move |this, _, window, cx| this.stop_member(&id, window, cx))))
        } else if !run.running() {
            let id = id.clone();
            Some(button("run-rerun", "Re-run").outline().on_click(cx.listener(move |this, _, window, cx| this.run_again(id.clone(), window, cx))))
        } else if !run.inside_omp() {
            let id = id.clone();
            Some(button("run-stop", "Stop").danger().on_click(cx.listener(move |this, _, window, cx| this.stop_run(id.clone(), window, cx))))
        } else {
            None
        };
        let copy = (!session.is_empty()).then(|| button("run-session", "Copy ID").ghost().on_click(cx.listener(move |this, _, window, cx| this.copy(session.clone(), window, cx))));
        let open = (!run.ours() || !run.session_id.is_empty()).then(|| {
            let id = id.clone();
            button("run-chat", "Open chat").outline().on_click(cx.listener(move |this, _, window, cx| this.side_agent(&id, window, cx)))
        });
        let head = div().flex().flex_wrap().items_center().gap_2().pb_2().border_b_1().border_color(rgb(LINE)).child(info).child(row().flex_wrap().gap(px(6.)).children(act).children(open).children(copy));
        let unstoppable = (run.running() && run.inside_omp()).then(|| small().child("It runs inside OMP, so it can only be stopped where it was started.").into_any_element());
        let tabs = TABS.map(|(tab, name)| {
            part(SharedString::from(format!("tab-{tab}")), name, self.swarm.tab == tab).on_click(cx.listener(move |this, _, _, cx| {
                this.swarm.tab = tab;
                cx.notify();
            }))
        });
        let mut content = vec![head.into_any_element()];
        content.extend(unstoppable);
        content.extend(self.member_questions(&id, cx));
        // Stands above a text that is not drawn in full.
        let copied = |all: &str, said: String, cx: &mut Context<Self>| {
            let all = all.to_string();
            let copy = button("copy-whole", "Copy").outline().on_click(cx.listener(move |this, _, window, cx| this.copy(all.clone(), window, cx)));
            row().gap_2().child(small().flex_1().min_w_0().child(said)).child(copy).into_any_element()
        };
        let long = |text: &str| crate::notes::thousands(text.chars().count());
        content.push(row().child(segment().flex_shrink(1.).flex_wrap().children(tabs)).into_any_element());
        match (self.swarm.tab, detail) {
            ("timeline", _) => {
                let steps = detail.map_or(&[][..], |d| &d.steps);
                if steps.is_empty() {
                    content.push(small().child(or(&run.current_action, "Its steps were not written down.").to_string()).into_any_element());
                }
                content.extend(steps.iter().rev().take(25).map(|step| {
                    col()
                        .px_2()
                        .py(px(6.))
                        .gap(px(3.))
                        .rounded(px(6.))
                        .border_1()
                        .border_color(rgb(LINE))
                        .bg(rgb(RAISED))
                        .child(row().gap_2().children((!step.at.is_empty()).then(|| mono().child(clock(&step.at)))).child(tag(step.what.clone())))
                        .child(small().child(step.summary.clone()))
                        .into_any_element()
                }));
            }
            ("output", Some(d)) => {
                let end = end_of(&d.output);
                if end.len() < d.output.len() {
                    let has = if d.output.starts_with(GONE) { "Copy has more of it, but its start was too much to keep.".into() } else { format!("Copy has all {} characters.", long(&d.output)) };
                    content.push(copied(&d.output, format!("This is the end of a long answer. {has}"), cx));
                } else if d.cut_answer() {
                    content.push(small().child("Only the last 4,000 characters of this answer were kept.").into_any_element());
                }
                content.push(text_box(or(end, "(no output captured)")).into_any_element());
            }
            ("prompt", Some(d)) => {
                let start = start_of(&d.prompt);
                if start.len() < d.prompt.len() {
                    content.push(copied(&d.prompt, format!("This is the start of a long prompt. Copy has all {} characters.", long(&d.prompt)), cx));
                }
                content.push(text_box(or(start, or(&d.prompt_preview, "(no prompt)"))).into_any_element());
            }
            _ => {
                let why = self.swarm.refused.as_ref().filter(|r| r.0 == run.id).map(|r| r.1.clone());
                content.push(small().child(why.unwrap_or_else(|| self.waiting("Loading…"))).into_any_element());
            }
        }
        let sub = format!("{} · {} · {}", run.id, run.status, run.took());
        inspector(format!("run-{id}-{}", self.swarm.tab), run.title().to_string(), sub, content)
    }

    fn chat_inspector(&self, chat: &Chat, cx: &mut Context<Self>) -> Div {
        let known = chat.known.clone();
        let state = match state_of(chat) {
            "waiting" => "waiting for your answer",
            state => state,
        };
        let title = or(&known.title, "New chat").to_string();
        let model = div().flex_1().min_w_0().truncate().font_family(MONO).text_size(px(12.)).child(or(&known.model, "No model chosen yet").to_string());
        let (id, sub, path) = (format!("chat-{}", known.id), format!("Chat · {state}"), known.project.clone());
        let open = button("inspect-open-chat", "Open chat").primary().on_click(cx.listener(move |this, _, window, cx| this.open_chat(known.clone(), window, cx)));
        let head = row().gap_2().pb_2().border_b_1().border_color(rgb(LINE)).child(model).child(open);
        let label = |text: &'static str| small().text_size(px(11.)).font_weight(FontWeight::SEMIBOLD).child(text);
        let place = col().flex_1().min_w_0().child(label("Folder")).child(mono().truncate().child(path.clone()));
        let place = row().gap_2().child(place).child(button("chat-folder", "Copy").ghost().on_click(cx.listener(move |this, _, window, cx| this.copy(path.clone(), window, cx))));
        let (start, more) = first_part(or(chat.last_reply(), "No answer yet."), LENGTHY);
        let mut all = vec![head.into_any_element(), place.into_any_element(), label("Last answer").into_any_element(), text_box(start).into_any_element()];
        all.extend(rest_of(more).map(|rest| small().child(format!("{rest} The chat has all of it.")).into_any_element()));
        inspector(id, title, sub, all)
    }

    pub fn swarm_form(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let form = self.swarm.form.as_ref()?;
        let pick = |id: String, name: String, on: bool, set: fn(&mut Form, String), cx: &mut Context<Self>| {
            let value = name.clone();
            chip(SharedString::from(id), name, on).on_click(cx.listener(move |this, _, _, cx| {
                if let Some(form) = &mut this.swarm.form {
                    set(form, value.clone());
                }
                cx.notify();
            }))
        };
        let names = std::iter::once("auto").chain(self.state.snapshot.categories.keys().map(String::as_str));
        let categories: Vec<_> = names.map(|name| {
            let (value, effort) = (name.to_string(), effort_of(&self.state.snapshot, name));
            chip(SharedString::from(format!("category-{name}")), name.to_string(), form.category == name).on_click(cx.listener(move |this, _, _, cx| {
                if let Some(form) = &mut this.swarm.form {
                    form.category = value.clone();
                    if !form.picked {
                        form.effort = effort.clone();
                    }
                }
                cx.notify();
            }))
        }).collect();
        let efforts = EFFORTS.map(|name| pick(format!("effort-{name}"), name.into(), form.effort == name, |f, v| (f.effort, f.picked) = (v, true), cx));
        let (offers, now) = self.agent_may(form.may);
        let may = offers.iter().map(|&(id, name, _)| chip(SharedString::from(format!("may-{id}")), name, id == now.0).on_click(cx.listener(move |this, _, _, cx| {
            if let Some(form) = &mut this.swarm.form {
                form.may = id;
            }
            cx.notify();
        })));
        // One that only reads needs no copy, and an IDA database would not be in it.
        let can = form.opens.is_none() && now.0 != "default";
        let apart = can.then(|| Switch::new("run-apart").small().label("Work in a copy").checked(form.apart).on_click(cx.listener(|this, on: &bool, _, cx| {
            if let Some(form) = &mut this.swarm.form {
                form.apart = *on;
            }
            cx.notify();
        })));
        let copy = can && form.apart;
        let about = match copy {
            true if now.0 == "bypassPermissions" => Mode::Full.about(),
            true => Mode::Ask.about(),
            false => now.2,
        };
        let auto = if copy && form.category == "auto" { " It takes the coding route." } else { "" };
        let apart = apart.map(|switch| col().gap_1().child(switch).children(copy.then(|| small().child(format!("It changes a copy of this folder, without what Git ignores. You find it under Swarms, and apply or discard its changes there.{auto}")))));
        let cut = form.cut.map(|kept| small().text_color(rgb(WAIT)).child(format!("Only the first {kept} characters of this prompt were kept. Check its end before launching.")));
        let (who, costs) = who_runs(&self.state.snapshot, &form.category, &spent_of(self.route_steps(&form.category).iter().map(String::as_str)));
        let who = (!who.is_empty()).then(|| small().when(costs, |d| d.text_color(rgb(WAIT))).child(who));
        let body = body("run-form")
            .child(field("Category", chips().children(categories)).children(who))
            .child(field("Effort", chips().children(efforts)))
            .child(field("What it may do", chips().children(may)).child(small().child(about)).children(apart).children(form.opens.as_ref().map(|path| small().child(self.opens_with(path, now.0 == "default")))))
            .child(field("Task label (optional)", Input::new(&form.task).bg(rgb(INSET))))
            .child(field("Prompt", Textarea::new(&form.prompt).bg(rgb(INSET))).children(cut));
        let go = button("launch", if form.sending { "Launching…" } else { "Launch agent" }).primary().disabled(form.sending).on_click(cx.listener(|this, _, window, cx| this.launch(window, cx)));
        let foot = foot().justify_between().child(self.throw_away(|this| _ = this.swarm.form.take_if(|f| !f.sending), cx)).child(go);
        Some(self.modal(580., "Run agent", "Starts an agent that works in the background with this project's Vault.", body, foot, cx))
    }

    /// Everything the 3D view shows, in its order.
    fn things(&self) -> Vec<Item> {
        let snapshot = &self.state.snapshot;
        let model = |m: &str| { let m = m.rsplit('/').next().unwrap_or(m); m.strip_prefix("claude-").unwrap_or(m).to_string() };
        let chats: Vec<_> = self.open_chats().collect();
        let active = self.runs().iter().filter(|r| r.running()).count() + chats.iter().filter(|c| c.running()).count();
        let mut all = vec![
            Item { kind: Kind::Core, id: String::new(), label: "Orchestrator".into(), sub: if active > 0 { format!("{active} active") } else { "Luma".into() }, tone: if active > 0 { Tone::Good } else { Tone::Own }, live: active > 0, on: None, act: None, by: String::new() },
            Item { kind: Kind::Vault, id: String::new(), label: short(or(snapshot.vault.called(), "Vault"), 20), sub: format!("{} docs", snapshot.vault.note_count), tone: Tone::Own, live: true, on: None, act: None, by: String::new() },
        ];
        all.extend(snapshot.mcps.iter().map(|(id, m)| {
            let state = m.status.as_deref().unwrap_or("mcp");
            let ready = matches!(state, "online" | "ready");
            let sub = match m.tool_count {
                Some(n) if ready => format!("ready · {n} tools"),
                _ if ready => "ready".into(),
                _ => state.into(),
            };
            Item { kind: Kind::Mcp, id: id.clone(), label: short(m.name.as_deref().unwrap_or(id), 20), sub, tone: if ready { Tone::Good } else { Tone::Off }, live: ready, on: None, act: None, by: String::new() }
        }));
        all.extend(snapshot.runs_summary.swarms.iter().map(|s| {
            let (live, end) = (s.status == "running", s.id.chars().count().saturating_sub(4));
            let tone = if live { Tone::Good } else if s.status == "error" { Tone::Bad } else { Tone::Own };
            Item { kind: Kind::Swarm, id: s.id.clone(), label: format!("Swarm {}", s.id.chars().skip(end).collect::<String>()), sub: or(&s.status, "done").into(), tone, live, on: None, act: None, by: String::new() }
        }));
        all.extend(self.runs().iter().map(|r| {
            let live = r.running();
            let tone = match r.status.as_str() {
                "error" | "denied" | "timeout" => Tone::Bad,
                "stopped" | "waiting" | "skipped" => Tone::Off,
                _ => Tone::Good,
            };
            let act = live.then(|| short(or(&r.current_action, "working…"), 26));
            Item { kind: Kind::Run, id: r.id.clone(), label: short(r.title(), 20), sub: short(&model(or(&r.model, &r.provider)), 22), tone, live, on: Some((Kind::Swarm, r.swarm_id.clone())), act, by: format!("{}/{}", r.provider, r.model) }
        }));
        if self.runs().is_empty() {
            all.extend(snapshot.accounts().iter().map(|a| Item { kind: Kind::Provider, id: format!("{}/{}", a.provider, a.profile), label: short(&format!("{}/{}", a.provider, a.profile), 20), sub: short(&model(or(&a.default_model, "standby")), 22), tone: Tone::Plain, live: false, on: None, act: None, by: a.provider.clone() }));
        }
        all.extend(chats.iter().map(|c| {
            let state = state_of(c);
            let (tone, act) = match state {
                "working" => (Tone::Good, Some("working in chat")),
                "waiting" => (Tone::Wait, Some("needs your answer")),
                _ => (Tone::Own, None),
            };
            Item { kind: Kind::Chat, id: c.known.id.clone(), label: short(or(&c.known.title, "New chat"), 22), sub: short(&format!("{} · {state}", model(&c.known.model)), 24), tone, live: act.is_some(), on: None, act: act.map(Into::into), by: c.known.model.clone() }
        }));
        all
    }

    fn open_from_net(&mut self, kind: Kind, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        match kind {
            Kind::Chat => {
                if let Some(known) = self.chats.iter().find(|c| c.known.id == id).map(|c| c.known.clone()) {
                    self.side_open(known, window, cx);
                }
            }
            Kind::Vault => return self.go(Page::Vault, window, cx),
            Kind::Mcp => return self.go(Page::Mcps, window, cx),
            Kind::Provider => return self.go(Page::Providers, window, cx),
            Kind::Run => return self.side_agent(id, window, cx),
            Kind::Swarm if id.starts_with(squad::MARK) => return self.show_squad(Some(id.into()), window, cx),
            Kind::Core | Kind::Swarm | Kind::Found => {}
        }
        cx.notify();
    }

    /// What a right click in the 3D view offers.
    pub fn net_rows(&self, rows: Rows, cx: &App) -> Rows {
        let net = self.swarm.net.read(cx);
        let rows = match net.under() {
            Some((Kind::Run, id)) => {
                let what = (Kind::Run, id.clone());
                let rows = rows.add("Focus run in Swarm view", move |this, window, cx| {
                    this.pick_run(what.1.clone(), window, cx);
                    this.swarm.net.update(cx, |net, cx| net.show(Some(what.clone()), cx));
                });
                return self.run_rows(id, rows);
            }
            Some((Kind::Chat, id)) => {
                let open = id.clone();
                rows.add("Focus in Swarm view", move |this, _, cx| this.pick_chat(id.clone(), cx)).add("Open chat", move |this, window, cx| this.open_from_net(Kind::Chat, &open, window, cx))
            }
            _ => rows,
        };
        rows.add("Reset 3D camera", |this, _, cx| this.swarm.net.update(cx, |net, cx| net.reset(cx)))
            .add("Top-down view", |this, _, cx| this.swarm.net.update(cx, |net, cx| net.from_top(cx)))
            .add(if net.orbits() { "Pause Auto-Orbit" } else { "Resume Auto-Orbit" }, |this, _, cx| this.swarm.net.update(cx, |net, cx| net.toggle_orbit(cx)))
    }

    /// What a right click anywhere on the page offers.
    pub fn swarm_menu(&self, rows: Rows) -> Rows {
        rows.add("New swarm", |this, window, cx| this.new_squad(window, cx)).add("Run agent", |this, window, cx| this.new_run(Agent::default(), window, cx))
    }

    /// What a right click on one of them offers.
    pub fn run_rows(&self, id: String, rows: Rows) -> Rows {
        let Some(run) = self.runs().iter().find(|r| r.id == id) else { return rows };
        let (look, act) = (id.clone(), id.clone());
        let rows = rows.add("Inspect run", move |this, window, cx| this.pick_run(look.clone(), window, cx));
        if run.ours() {
            let (chat, stop) = (id.clone(), id.clone());
            let rows = if run.session_id.is_empty() { rows } else { rows.add("Open chat", move |this, window, cx| this.side_agent(&chat, window, cx)) };
            let rows = if run.running() { rows.danger("Stop agent", move |this, window, cx| this.stop_member(&stop, window, cx)) } else { rows };
            return rows.copy("Copy run ID", id);
        }
        let chat = id.clone();
        let rows = rows.add("Open chat", move |this, window, cx| this.side_agent(&chat, window, cx));
        let rows = if !run.running() {
            rows.add("Re-run agent", move |this, window, cx| this.run_again(act.clone(), window, cx))
        } else if !run.inside_omp() {
            rows.danger("Stop agent", move |this, window, cx| this.stop_run(act.clone(), window, cx))
        } else {
            rows
        };
        rows.copy("Copy run ID", id)
    }
}

#[cfg(test)]
mod tests {
    use super::{DRAWN, GONE, Run, cleared, cost, duration, end_of, moment, newest, parts, start_of, who_runs};
    use crate::board::now;
    use crate::hub::Snapshot;
    use crate::squad::Out;
    use serde_json::json;

    #[test]
    fn a_long_list_shows_the_newest_and_what_goes_on() {
        assert_eq!(newest((0..9).collect(), 3, |n| *n == 7), (vec![0, 1, 2, 7], 5));
        assert_eq!(newest((0..3).collect(), 3, |_| false), (vec![0, 1, 2], 0));
    }

    #[test]
    fn it_says_what_was_cleared() {
        assert_eq!([cleared(9, 0), cleared(1, 2), cleared(0, 1), cleared(0, 0)], ["Cleared 9 swarms.", "Cleared 1 swarm and 2 agent runs.", "Cleared 1 agent run.", "There was nothing to clear."]);
    }

    #[test]
    fn the_form_says_who_runs_it_and_who_pays() {
        let account = |how: &str, model: &str| json!({ "enabled": true, "profiles": [{ "name": "omp", "ready": true, "credentialType": how, "accountCount": 1, "models": [{ "id": model }] }] });
        let step = |provider: &str, model: &str| json!({ "provider": provider, "model": model, "ready": provider != "gone" });
        let route = |label: &str, a: serde_json::Value, b: serde_json::Value| json!({ "label": label, "resolved": { "chain": [a, b] } });
        let mut s: Snapshot = serde_json::from_value(json!({
            "settings": { "autoFallback": true },
            "providers": { "openai-codex": account("oauth", "gpt"), "anthropic": account("oauth", "claude"), "mistral": account("api_key", "small"), "kimi-code": account("oauth", "k3"), "kimi-code-global": account("oauth", "k3-world") },
            "categories": {
                "a": route("", step("openai-codex", "gpt"), step("anthropic", "claude")),
                "b": route("Second", step("openai-codex", "gpt"), step("mistral", "small")),
                "c": route("Third", step("mistral", "small"), step("anthropic", "claude")),
                "d": route("", step("kimi-code", "k3"), step("kimi-code-global", "k3-world")),
                "e": route("", step("gone", "old"), step("anthropic", "claude")),
                "f": route("", step("ollama", "here"), step("ollama", "")),
            },
        })).unwrap();
        let says = |s: &Snapshot, id: &str| who_runs(s, id, &[]);
        let plan = |text: &str| (text.to_string(), false);
        assert_eq!(says(&s, "a"), plan("Runs on gpt, in your plan. If that fails, claude takes over."));
        assert_eq!(says(&s, "b"), plan("Runs on gpt, in your plan. If that fails, nothing takes over: small is paid by use."));
        // One that is used up is passed over, if another one may take over and is not used up too.
        let gone = ["openai-codex/gpt", "anthropic/claude"].map(|model| Out { model: model.into(), until: Some(now()) });
        assert!(who_runs(&s, "a", &gone[..1]).0.starts_with("gpt is used up until ") && who_runs(&s, "a", &gone[..1]).0.ends_with(", so claude does it."));
        assert_eq!([who_runs(&s, "a", &gone), who_runs(&s, "b", &gone)], [says(&s, "a"), says(&s, "b")]);
        assert_eq!(says(&s, "c"), ("Runs on small. It is paid by use (API key). If that fails, claude takes over.".into(), true));
        assert_eq!(says(&s, "d"), plan("Runs on k3, in your plan. If that fails, nothing takes over: k3-world is in another plan of the same maker."));
        assert_eq!(says(&s, "e"), plan("No account for old is signed in. Then claude takes over."));
        assert_eq!(says(&s, "f"), plan("Runs on here, on this PC."));
        assert_eq!(says(&s, "auto"), ("The task decides the route, and with it the model. Paid by use now: Third.".into(), true));
        // The person allows that key no more.
        s.keys = std::sync::Arc::new(serde_json::from_value(json!({ "mistral": { "may": false, "has": ["typed"] } })).unwrap());
        assert_eq!(says(&s, "b"), plan("Runs on gpt, in your plan. If that fails, nothing takes over: the API key for small is off."));
        assert_eq!(says(&s, "c"), plan("Runs on claude, in your plan."));
        assert_eq!(says(&s, "auto"), plan("The task decides the route, and with it the model."));
        s.settings.auto_fallback = false;
        assert_eq!(says(&s, "a"), plan("Runs on gpt, in your plan."));
    }

    #[test]
    fn a_text_is_only_called_cut_when_it_is() {
        let run = |id: &str, n: usize| Run { id: id.into(), prompt: "p".repeat(n), output: "o".repeat(n), ..Default::default() };
        assert_eq!([3999, 4000, 9000].map(|n| run("run-1", n).cut()), [None, Some(4000), None]);
        assert_eq!([4000, 8000, 8001].map(|n| run("omp-1", n).cut()), [None, Some(8000), None]);
        assert_eq!([("run-1", 4000), ("run-1", 4001), ("omp-1", 4000), ("team-1/2", 4000)].map(|(id, n)| run(id, n).cut_answer()), [true, false, false, false]);
        assert_eq!((end_of("short"), start_of("short")), ("short", "short"));
        assert_eq!(start_of(&format!("{}end", "ü".repeat(DRAWN))), "ü".repeat(DRAWN));
        assert!(include_str!("worker.mjs").contains(GONE));
        let long = format!("first\nsecond {}", "ü".repeat(DRAWN));
        assert_eq!(end_of(&long).chars().count(), DRAWN);
        assert_eq!(end_of(&format!("{}\n{}", "a".repeat(9), "b".repeat(DRAWN - 5))), "b".repeat(DRAWN - 5));
    }

    #[test]
    fn a_record_with_gaps_is_still_read() {
        let run = Run::from(json!({ "id": "run-a", "taskId": null, "model": null, "status": "ok", "durationMs": 12.7, "tokens": { "in": 3, "out": 4 }, "steps": [{ "ts": "t", "kind": "status", "summary": "s" }] }));
        assert_eq!((run.title(), run.duration_ms, run.tokens.total()), ("run-a", 12, 7));
        assert_eq!((run.steps[0].what.as_str(), run.steps[0].summary.as_str()), ("status", "s"));
        let ended = |provider| Run::from(json!({ "status": "stopped", "provider": provider, "currentAction": "Process exited" })).current_action;
        assert!(ended(json!(null)).contains("Routing") && ended(json!("mock")) == "Process exited");
    }

    #[test]
    fn numbers_read_well() {
        assert_eq!([duration(999), duration(3301), duration(125_000)], ["999ms", "3.3s", "2m 5s"]);
        assert_eq!([cost(0.), cost(0.001), cost(1.5)], ["—", "<$0.01", "$1.50"]);
        assert_eq!(parts("2026-12-23T20:19:40.248Z"), Some([2026, 12, 23, 20, 19, 40]));
        assert_eq!(parts("soon"), None);
        assert_eq!(["1970-01-01T00:00:01Z", "2000-02-29T00:00:00Z", "2026-12-23T20:19:40.248Z"].map(moment), [Some(1), Some(951_782_400), Some(1_798_057_180)]);
        assert_eq!(["1969-12-31T23:59:59Z", "0001-01-01T00:00:00Z", "0000-00-00T00:00:00Z"].map(moment), [None; 3]);
    }
}
