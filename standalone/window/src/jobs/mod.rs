//! Jobs: what Luma does while nobody looks. A job runs at a set time, in the list for the night, or when a file changes,
//! a program ends or gets a new version. `rules.rs` decides when and whether, `watch.rs` sees changes, `told.rs` has the
//! words for models and phones, and `jobs.mjs` keeps what ran. The clock is Luma's own, so nothing runs while it is closed.

mod changes;
mod form;
mod page;
pub(crate) mod rules;
mod run;
mod told;
mod watch;

use crate::apikeys;
use crate::board::{now, wait};
use crate::chat::Chat;
use crate::chat::start::Start;
use crate::features::{BARE, Event, Feature, Phone, Sheet};
use crate::folders;
use crate::hub::Snapshot;
use crate::keep::Kept;
use crate::look::*;
use crate::menu::Rows;
use crate::notice::News;
use crate::omp::Mode;
use crate::squad::{MARK, Outcome};
use crate::{FRESH, Page, Luma, Reading, old};
use form::Form;
use gpui_kit::*;
use rules::{Calm, Hold, Job, MINUTE, Night, Open, PASSED, SECOND, Waits, When};
use run::End;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::path::Path;
pub use told::BEGINS;
use told::Cause;
pub use watch::{local, mapped};
use watch::{Folder, Program, Running, Search, Searches, Seen};
use windows_sys::Win32::Foundation::{FILETIME, SYSTEMTIME};

pub const ID: &str = "jobs";

pub const FEATURE: Feature = Feature {
    id: ID,
    page: Some(Sheet {
        name: "Jobs",
        title: "Jobs",
        about: page::ABOUT,
        icon: "calendar-clock",
        project: false,
        key: "",
        draw: Luma::jobs_page,
        actions: Some(Luma::jobs_actions),
        badge: Some(Luma::jobs_badge),
        menu: Some(|_, rows| rows.add("New job", |this, window, cx| this.jobs_write(None, window, cx))),
        opened: Some(|this, _, _| this.parts.jobs.only(None)),
    }),
    start: Some(Luma::jobs_begin),
    beat: Some(Luma::jobs_beat),
    news: Some(Luma::jobs_news),
    deeds: &[("new-job", "New job", "", |this, window, cx| this.jobs_write(None, window, cx))],
    chat_menu: Some(Luma::jobs_chat_menu),
    // What was typed before a click beside it is still there the next time.
    dialog: Some((Luma::jobs_form, |this| this.parts.jobs.left.extend(this.parts.jobs.form.take()))),
    phone: Some(Phone { told: Luma::told_jobs, act: Luma::jobs_from_phone }),
    pressed: Some(|this, tag, _, window, cx| {
        crate::desk::come_back(window, cx);
        this.drop_notice(tag, cx);
        if !this.dialog_open {
            this.go(Page::More(ID), window, cx);
        }
    }),
    shows: Some(|this, chat, window, cx| {
        let line = this.parts.jobs.runs.iter().map(|r| &r.line).chain(&this.parts.jobs.log).find(|r| r.chat == chat).cloned();
        match line {
            Some(line) => this.jobs_open(&line, window, cx),
            None => this.go(Page::More(ID), window, cx),
        }
    }),
    hushes: Some(|this, id| this.jobs_hushes(id)),
    loses: Some(|this, cx| this.jobs_lose(cx)),
    closes: Some(|this, _, _| this.parts.jobs.closing = true),
    ..BARE
};

/// So many jobs work at the same time, besides the one of the night list. The others wait for their turn.
const AT_ONCE: usize = 3;
/// How often a program's file is looked at. One that just changed may still be written, so it is looked at twice.
const VERSIONS: u64 = 10 * MINUTE;
const SETTLED: u64 = MINUTE;
/// After its own work a job does not hear changes for so long: Windows tells of the last ones a little later.
const DEAF: u64 = 5 * SECOND;
/// When something could not be started or watched for a passing reason.
const LATER: u64 = 10 * MINUTE;
const CLOSED: &str = "Luma was closed while it worked.";
const UNREAD: &str = "The list of chats could not be read. Quit Luma and start it again.";
const PARTLY: &str = "A part of it may have been refused.";

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Saved {
    /// Those of the night list in the order in which they run.
    jobs: Vec<Job>,
    night: Night,
}

/// How a run stands. The history knows them by these names, too.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    Working,
    Done,
    /// It went well, and there was nothing to tell.
    Quiet,
    Failed,
    Refused,
    Stopped,
    /// Its plan is used up.
    Held,
    /// Luma was closed, or the computer slept.
    Missed,
    Skipped,
}

/// A run as the history keeps it. Times are in milliseconds since 1970.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Line {
    id: u64,
    job: String,
    name: String,
    planned: u64,
    started: u64,
    ended: Option<u64>,
    why: String,
    state: State,
    chat: String,
    tokens: u64,
    /// The first line of its answer. Only the history fills it in.
    #[serde(default)]
    said: String,
}

impl Line {
    /// What the list says about it: why it ended so, or else what came of it.
    fn line(&self) -> String {
        let both = if self.state == State::Done && self.why != PARTLY { [&self.said, &self.why] } else { [&self.why, &self.said] };
        both.into_iter().find(|text| !text.is_empty()).cloned().unwrap_or_default()
    }
}

/// A job at work.
struct Run {
    line: Line,
    cause: Cause,
    /// The night whose list it is on. What becomes of it is told in the morning after.
    night: Option<i64>,
    swarm: bool,
    /// What it was sent. The person may change the job meanwhile.
    text: String,
    /// Nobody else tells the person about its chat.
    hush: bool,
    /// How long it was at work, without the time it waited for the person or for a plan.
    worked: u64,
    /// When it was stopped, if it was, and how it ends because of that.
    stopped: Option<(u64, End)>,
    /// Its answer ended this way, and the history looks at whether it was a refusal.
    over: bool,
    out: Option<Outcome>,
    /// What the history calls its last answer, and how that ended, while something goes on for it: chats that its chief
    /// started, or a check.
    rests: Option<(u64, Option<Outcome>)>,
    /// The person picked another model for its swarm, so they know what it costs.
    picked: bool,
}

/// What a job watches.
enum Watching {
    Files { folder: Box<Folder>, calm: Calm, searches: Searches, checked: u64 },
    Program(Running),
    /// The file's new stamp, once it was seen, and when to look again.
    Version { new: Option<String>, next: u64 },
    /// It cannot be watched now. When to try again.
    Lost(String, u64),
}

pub struct Jobs {
    kept: Kept<Saved>,
    runs: Vec<Run>,
    /// What waits for its turn.
    queue: Vec<Waits>,
    watching: HashMap<String, (When, Watching)>,
    /// Until when a job does not hear changes.
    deaf: HashMap<String, u64>,
    log: Vec<Line>,
    /// When the clock was looked at last, and when the state of the plans was asked for.
    looked: u64,
    /// When the figures of the plans were last asked for.
    fresh: u64,
    /// The number of the last run.
    last: u64,
    form: Option<Form>,
    left: Vec<Form>,
    /// The page lists all runs, not only the latest, or only those of one job.
    all: bool,
    only: Option<String>,
    /// Runs from before those in `log`, once the person asked for them, the last one that came so, and whether there are no
    /// more. Those of jobs that run seldom stand in `log` although others from their time are missing.
    older: Vec<Line>,
    upto: Option<u64>,
    first: bool,
    closing: bool,
    /// A message goes out that is a job's and not the person's.
    pub sends: bool,
}

impl Jobs {
    pub fn new(_window: &mut Window, _cx: &mut Context<Luma>) -> Self {
        let mut kept: Kept<Saved> = Kept::load(ID);
        kept.now.night.cut_off();
        kept.now.jobs.iter_mut().for_each(Job::allow_as_before);
        Self { kept, runs: vec![], queue: vec![], watching: HashMap::new(), deaf: HashMap::new(), log: vec![], looked: now(), fresh: 0, last: 0, form: None, left: vec![], all: false, only: None, older: vec![], upto: None, first: false, closing: false, sends: false }
    }

    fn job(&mut self, id: &str) -> Option<&mut Job> {
        self.kept.now.jobs.iter_mut().find(|j| j.id == id)
    }

    fn run(&mut self, number: u64) -> Option<&mut Run> {
        self.runs.iter_mut().find(|r| r.line.id == number)
    }

    /// Lists only the runs of this job, or of all.
    fn only(&mut self, job: Option<String>) {
        self.only = job;
        self.fewer();
    }

    /// Lets go of the older runs.
    fn fewer(&mut self) {
        (self.older, self.upto, self.first) = (vec![], None, false);
    }

    /// Whether a job of this night, or one that waits for its turn, goes on by itself once its plan is there again.
    pub fn held_tonight(&self) -> bool {
        let known = |w: &Waits| matches!(w.why, Some(Hold::Plan { until: Some(_), .. }));
        self.queue.iter().any(known) || rules::held_tonight(&self.kept.now.jobs, &self.kept.now.night, now(), &wall)
    }

    /// Whether one of its runs waits for its turn that the person did not start by hand.
    fn waits(&self, id: &str) -> bool {
        self.queue.iter().any(|w| w.job == id && w.cause != Cause::Hand)
    }

    /// Whether a run is on the list of a night that the person has not been told of yet.
    fn untold(&self, night: Option<i64>) -> bool {
        let list = &self.kept.now.night;
        night == Some(list.day) && !list.told
    }
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn FileTimeToSystemTime(time: *const FILETIME, parts: *mut SYSTEMTIME) -> i32;
    fn SystemTimeToTzSpecificLocalTime(zone: *const c_void, utc: *const SYSTEMTIME, local: *mut SYSTEMTIME) -> i32;
    fn SystemTimeToFileTime(parts: *const SYSTEMTIME, time: *mut FILETIME) -> i32;
}

/// What the clock of this computer shows at a moment (`rules::Wall`).
pub(crate) fn wall(at: u64) -> i64 {
    /// Seconds from 1601, where Windows begins to count, to 1970.
    const BEGIN: i64 = 11_644_473_600;
    let ticks = (at / 1000 + BEGIN as u64) * 10_000_000;
    let (utc, mut local) = (FILETIME { dwLowDateTime: ticks as u32, dwHighDateTime: (ticks >> 32) as u32 }, FILETIME::default());
    let [mut parts, mut here] = [SYSTEMTIME::default(); 2];
    // SAFETY: all of them are plain numbers, and no zone means this computer's.
    let ok = unsafe { FileTimeToSystemTime(&utc, &mut parts) != 0 && SystemTimeToTzSpecificLocalTime(std::ptr::null(), &parts, &mut here) != 0 && SystemTimeToFileTime(&here, &mut local) != 0 };
    let ticks = if ok { u64::from(local.dwHighDateTime) << 32 | u64::from(local.dwLowDateTime) } else { ticks };
    (ticks / 10_000_000) as i64 - BEGIN
}

/// Whether a "provider/model" may cost money each time.
fn paid(s: &Snapshot, model: &str) -> bool {
    s.may_cost(model.split_once('/').map_or(model, |m| m.0))
}

/// Why a job cannot wait for the end of this program.
fn not_running(program: &Program) -> String {
    format!("{} does not run any more. Pick another program.", program.name)
}

fn short(model: &str) -> &str {
    model.rsplit('/').next().unwrap_or(model)
}

/// How a run ends that waited in vain, or could not wait.
fn jobs_given_up(waits: &Waits, hold: &Hold, now: u64) -> End {
    let long = now.saturating_sub(waits.since);
    let mut text = if long < MINUTE { String::new() } else { format!("It waited for {} and did not start. ", rules::waited(long)) };
    text += hold.why();
    match hold {
        Hold::Plan { until, .. } => {
            if let Some(until) = until.filter(|_| waits.cause != Cause::Hand) {
                text += &format!(" It is free again {}, which is too late for this run.", rules::by_clock(&wait::clock(until, now)));
            }
            End::Held(text, *until)
        }
        Hold::Way { .. } => End::Busy(text),
    }
}

impl Luma {
    fn jobs_begin(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Nothing goes on by itself after a restart. The history has marked what was at work as stopped.
        self.jobs_ask(json!({ "op": "job_runs" }), window, cx, |this, runs, window, cx| this.jobs_listed(runs, window, cx));
    }

    /// Asks the history's file something. Without an answer it is null.
    fn jobs_ask(&self, ask: Value, window: &mut Window, cx: &mut Context<Self>, then: impl FnOnce(&mut Self, Value, &mut Window, &mut Context<Self>) + 'static) {
        let answer = self.history.ask(ask);
        cx.spawn_in(window, async move |this, cx| {
            let said = match answer {
                Some(answer) => answer.await.map(|mut a| a["data"].take()).unwrap_or_default(),
                None => Value::Null,
            };
            let _ = this.update_in(cx, |this, window, cx| then(this, said, window, cx));
        })
        .detach();
    }

    /// Takes over the list of runs, and lets go of hidden chats that are not in it any more.
    fn jobs_listed(&mut self, runs: Value, window: &mut Window, cx: &mut Context<Self>) {
        let Ok(log) = serde_json::from_value::<Vec<Line>>(runs) else { return };
        let (before, runs) = (self.saved.chats.len(), &self.parts.jobs.runs);
        self.saved.chats.retain(|c| !(c.hidden && c.origin == ID) || log.iter().any(|r| r.chat == c.id) || runs.iter().any(|r| r.line.chat == c.id));
        if self.saved.chats.len() < before {
            self.save(window, cx);
        }
        // The clock may have been ahead when the last one began.
        self.parts.jobs.last = self.parts.jobs.last.max(log.first().map_or(0, |r| r.id));
        let j = &mut self.parts.jobs;
        let before = std::mem::replace(&mut j.log, log);
        if j.first || !j.older.is_empty() {
            // What left the list for a newer one would be missing between it and the older ones.
            j.older.extend(before.into_iter().filter(|r| !j.log.iter().any(|new| new.id == r.id)));
        }
        cx.notify();
    }

    fn jobs_keep(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Err(why) = self.parts.jobs.kept.save() {
            self.fail(why, window, cx);
        }
        cx.notify();
    }

    /// A folder has another place or name now. The person picked it, so their jobs go on there. One with full access waits
    /// until they say yes to the new place, too.
    pub fn jobs_moved(&mut self, from: &str, to: &str, window: &mut Window, cx: &mut Context<Self>) {
        let moved: Vec<String> = self.parts.jobs.kept.now.jobs.iter_mut().filter_map(|job| job.moved(from, to).then(|| job.id.clone())).collect();
        if moved.is_empty() {
            return;
        }
        self.jobs_keep(window, cx);
        let (asks, goes): (Vec<&Job>, Vec<&Job>) = moved.iter().filter_map(|id| self.jobs_find(id)).partition(|job| self.jobs_mode(job) == Mode::Full);
        let [asks, goes] = [asks, goes].map(|jobs| jobs.iter().map(|job| &*job.name).collect::<Vec<_>>().join(", "));
        if !goes.is_empty() {
            self.say(format!("These jobs go on in the new place: {goes}."), window, cx);
        }
        if !asks.is_empty() {
            self.fail(format!("These jobs have full access: {asks}. Open and save each of them, or it does not run in the new place."), window, cx);
        }
    }

    fn jobs_find(&self, id: &str) -> Option<&Job> {
        self.parts.jobs.kept.now.jobs.iter().find(|j| j.id == id)
    }

    fn jobs_works(&self, id: &str) -> bool {
        self.parts.jobs.runs.iter().any(|r| r.line.job == id)
    }

    /// Whether it works or is about to.
    fn jobs_busy(&self, id: &str) -> bool {
        self.jobs_works(id) || self.parts.jobs.queue.iter().any(|w| w.job == id)
    }

    /// Whether a run that waits cannot even be looked at: the job works, or it is not known yet whether its folder is there,
    /// or what was said in its chat is still on its way.
    fn jobs_shut(&self, id: &str) -> bool {
        let shut = |job: &Job| folders::awaited(&job.folder) || self.jobs_chat_loads(job);
        self.jobs_works(id) || self.jobs_find(id).is_some_and(shut)
    }

    fn jobs_chat_loads(&self, job: &Job) -> bool {
        !job.chat.is_empty() && self.chats.iter().any(|c| c.known.id == job.chat && c.loading())
    }

    /// Nobody knows whether the chat of a job is still there, for the list of chats could not be read.
    fn jobs_chat_unknown(&self, job: &Job) -> bool {
        !job.chat.is_empty() && self.saved.lost.is_some() && !self.chats.iter().any(|c| c.known.id == job.chat) && !self.saved.chats.iter().any(|c| c.id == job.chat)
    }

    /// What is in the way of a job, although it could run at another time.
    fn jobs_in_the_way(&self, job: &Job) -> Option<Hold> {
        let way = |short: &'static str, why: String| Some(Hold::Way { short, why });
        if self.jobs_chat_unknown(job) {
            return way("Waits, the list of chats could not be read", UNREAD.into());
        }
        let chat = self.chats.iter().find(|c| !job.chat.is_empty() && c.known.id == job.chat);
        if chat.is_some_and(Chat::went_back) {
            return way("Waits, you went back in its chat", "You went back in its chat, so nothing was sent to it.".into());
        }
        // While its answer is checked it is at rest, but what is written to it would end the check.
        if chat.is_some_and(Chat::running) || !job.chat.is_empty() && self.works_for(&job.chat).is_some() {
            return way("Waits for its chat", "Its chat is at work.".into());
        }
        let away = folders::last(&job.folder) == Some(folders::Is::Away);
        away.then(|| Hold::Way { short: "Waits for its folder", why: folders::Is::Away.why(&folder(&job.folder)) })
    }

    /// Whether no more may start for now. The night list and what waits for somebody do not count.
    fn jobs_full(&self) -> bool {
        self.parts.jobs.runs.iter().filter(|r| r.night.is_none() && self.jobs_waits(r).is_none()).count() >= AT_ONCE
    }

    /// The name of a job that goes on in this chat.
    pub fn job_in(&self, chat: &str) -> Option<&str> {
        self.parts.jobs.kept.now.jobs.iter().find(|j| j.chat == chat).map(|j| &*j.name)
    }

    /// What it may do. A chat it goes on in has its own access.
    fn jobs_mode(&self, job: &Job) -> Mode {
        let known = self.saved.chats.iter().find(|c| !job.chat.is_empty() && c.id == job.chat);
        known.map_or(job.mode, |known| known.mode)
    }

    /// The models a job would use now, as "provider/model". A swarm can come to several.
    fn jobs_models(&self, job: &Job) -> Result<Vec<String>, String> {
        let s = &self.state.snapshot;
        let none = || apikeys::none(s).to_string();
        let chain = |id: &str| s.categories.get(id).into_iter().flat_map(|r| &r.resolved.chain).filter(|step| step.ready && s.has(&step.provider, &step.model)).map(|step| format!("{}/{}", step.provider, step.model));
        if job.swarm.is_some() {
            let all: Vec<_> = self.route_models().collect();
            return if all.is_empty() { Err(self.no_lead().into()) } else { Ok(all) };
        }
        let model = match (job.chat.as_str(), job.model.strip_prefix("route:")) {
            ("", Some(route)) => chain(route).next().ok_or_else(|| s.categories.get(route).and_then(|r| apikeys::lacking(s, r)).unwrap_or("The route of this job has no model now. Pick another one in the job.".into()))?,
            ("", None) if job.model.is_empty() => self.model_of(None).ok_or_else(none)?,
            // The account that is paid by use only if that is what the person wants, for its maker's plan may have it too.
            ("", None) if job.paid.contains(&job.model) => job.model.clone(),
            ("", None) => s.on_plan(&job.model),
            (chat, _) => match self.chats.iter().find(|c| c.known.id == chat) {
                Some(open) => self.model_of(Some(open)).ok_or(self.no_model())?,
                None => {
                    let known = self.saved.chats.iter().find(|c| c.id == chat).ok_or(if self.jobs_chat_unknown(job) { UNREAD } else { "Its chat was removed from the list." })?;
                    if known.keyed { known.model.clone() } else { s.on_plan(&known.model) }
                }
            },
        };
        // Helpers of a chat of the person's own can take what the routes name, also what is paid by use.
        let known = self.saved.chats.iter().find(|c| !job.chat.is_empty() && c.id == job.chat);
        let named = known.is_some_and(|known| known.takes_named() && known.may() != Mode::Read);
        let more: Vec<_> = self.route_models().filter(|m| named && *m != model && paid(s, m)).collect();
        if s.choices().contains(&model) { Ok([vec![model], more].concat()) } else { Err(self.apikeys_why(&model).unwrap_or_else(|| format!("{} is not there any more. Pick another model in the job.", short(&model)))) }
    }

    /// Those of these models that cost money each time.
    fn jobs_paid(&self, models: &[String]) -> Vec<String> {
        models.iter().filter(|m| paid(&self.state.snapshot, m)).cloned().collect()
    }

    /// The models that a job would use now, if it may.
    fn jobs_allowed(&self, job: &Job) -> Result<Vec<String>, End> {
        if self.saved.chats.iter().any(|c| c.id == job.chat && c.plans) {
            return Err(End::Barred("Plan first is on in its chat, so it would only make a plan. Turn that off there first.".into()));
        }
        let models = self.jobs_models(job).map_err(End::Failed)?;
        match rules::barred(job, self.jobs_mode(job), &self.jobs_paid(&models)) {
            Some(why) => Err(End::Barred(why)),
            None => Ok(models),
        }
    }

    /// Whether an agent of a job's swarm may be sent something with this model. The lead's plan or the accounts may have led
    /// to another one since the job began.
    pub fn jobs_let(&self, swarm: &str, model: &str) -> Result<(), String> {
        let run = self.parts.jobs.runs.iter().find(|r| r.line.chat == swarm && !r.picked);
        let job = run.and_then(|r| self.jobs_find(&r.line.job));
        job.and_then(|job| rules::unpaid(job, &self.jobs_paid(&[model.to_string()]))).map_or(Ok(()), Err)
    }

    /// The person picked another model for a swarm, and saw whether it is paid by use.
    pub fn jobs_picked(&mut self, swarm: &str) {
        self.parts.jobs.runs.iter_mut().filter(|r| r.line.chat == swarm).for_each(|r| r.picked = true);
    }

    /// Whether the plan of one of these models is used to this part: what to say, and when it starts over.
    fn jobs_used(&self, models: &[String], percent: u8) -> Option<(String, Option<u64>)> {
        let s = &self.state.snapshot;
        let (model, until) = models.iter().find_map(|m| Some((m, wait::full(&s.omp.quotas, m, f32::from(percent), now())?)))?;
        Some((format!("{} is used to {percent} % or more, which is as far as this job may go.", wait::seller(s, model)), until))
    }

    /// Looks at the clock, every two seconds. After sleep it finds what was missed.
    fn jobs_beat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.loaded || self.parts.jobs.closing {
            return;
        }
        let (now, last) = (now(), self.parts.jobs.looked);
        self.parts.jobs.looked = now;
        self.jobs_mind(last, now, window, cx);
        self.jobs_by_clock(now, window, cx);
        self.jobs_by_change(now, window, cx);
        self.jobs_by_queue(now, window, cx);
        // The last night is told of before the next one begins.
        self.jobs_morning(now, window, cx);
        self.jobs_by_night(now, window, cx);
    }

    /// Whether what the plans have left was read just now. If not, it has that done, and the next beat goes on. As long as
    /// that fails, nothing that minds the limits of a plan starts by itself.
    pub fn figures(&mut self, now: u64, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !old(self.seen, now, FRESH) {
            return true;
        }
        if self.reading == Reading::No && old(self.parts.jobs.fresh, now, FRESH) {
            self.parts.jobs.fresh = now;
            self.refresh(window, cx);
        }
        false
    }

    fn jobs_by_clock(&mut self, now: u64, window: &mut Window, cx: &mut Context<Self>) {
        let before = self.parts.jobs.kept.now.jobs.len();
        self.parts.jobs.kept.now.jobs.retain(|job| !rules::finished(job, now));
        if self.parts.jobs.kept.now.jobs.len() < before {
            self.jobs_keep(window, cx);
        }
        /// One whose time has come, or passed.
        struct Found {
            id: String,
            name: String,
            catch_up: bool,
            once: bool,
            due: rules::Due,
            cause: Cause,
            /// It was lined up in time, and still waited when Luma was closed.
            waited: bool,
        }
        let (mut due, mut gone, mut cut) = (vec![], vec![], false);
        let j = &mut self.parts.jobs;
        let busy: HashSet<&String> = j.runs.iter().map(|r| &r.line.job).chain(j.queue.iter().map(|w| &w.job)).collect();
        for job in j.kept.now.jobs.iter_mut() {
            if rules::comes_again(job, now, &wall) {
                (job.on, job.past.off, cut) = (true, String::new(), true);
            }
            // Lined up before the last start, and never begun. One for the end of a program is off by then.
            let queued = job.past.queued.take_if(|_| !busy.contains(&job.id));
            if !job.on && queued.is_none() {
                continue;
            }
            let (found, once) = (rules::due(&job.when, job.past.set, job.past.next, now, &wall), matches!(job.when, When::Once { .. }));
            let waited = found.is_none();
            let found = rules::due_with(&job.when, found, queued);
            // Also when nothing is due, for the clock or its zone may have been set meanwhile.
            job.past.next = rules::upcoming(&job.when, &job.past, now, &wall);
            if once && found.is_none() && job.past.next.is_none() && !busy.contains(&job.id) {
                // Its time came, and then the computer went off.
                (job.on, job.past.off, cut) = (false, CLOSED.into(), true);
            }
            let late = if let When::Ends { program } = &job.when { Cause::Ended(program.name.clone(), None) } else { Cause::Late };
            due.extend(found.map(|due| Found { id: job.id.clone(), name: job.name.clone(), catch_up: job.catch_up, once: !job.on || once, due, cause: late, waited }));
        }
        if due.is_empty() && !cut {
            return;
        }
        for Found { id, name, catch_up, once, due, cause, waited } in due {
            let late = due.late && !catch_up;
            let missed = due.missed + u32::from(late);
            if missed > 0 {
                let times = if missed == 1 { String::new() } else { format!(" {missed} times") };
                let why = if waited { "it still waited when Luma was closed" } else { "Luma was closed or the PC slept" };
                self.jobs_note(&id, due.planned, State::Missed, format!("Missed{times}: {why}."), window, cx);
                gone.push(name);
            }
            if !late {
                if let Some(job) = self.parts.jobs.job(&id) {
                    job.past.last = Some(due.planned);
                }
                self.jobs_line_up(Waits::new(&id, due.planned, if due.late { cause } else { Cause::Clock }, now), window, cx);
            } else if once && let Some(job) = self.parts.jobs.job(&id) {
                let why = if waited { "It still waited when Luma was closed, so it was missed." } else { PASSED };
                (job.on, job.past.off) = (false, why.into());
            }
        }
        if !gone.is_empty() {
            let title = if gone.len() == 1 { format!("{} was missed", gone[0]) } else { format!("{} jobs were missed", gone.len()) };
            self.jobs_say("missed", &title, "Luma was closed or the PC slept.", News::Failed, window, cx);
        }
        self.jobs_keep(window, cx);
    }

    /// Has a job run as soon as there is room. It never overlaps itself: what comes only once has its turn after the run that
    /// is at work, and of the others one is left out.
    fn jobs_line_up(&mut self, waits: Waits, window: &mut Window, cx: &mut Context<Self>) {
        let (id, works) = (waits.job.clone(), self.jobs_works(&waits.job));
        let once = self.jobs_find(&id).is_some_and(|job| matches!(job.when, When::Once { .. } | When::Ends { .. }));
        let left_out = if once { self.parts.jobs.waits(&id) } else { self.jobs_busy(&id) };
        if left_out {
            let held = self.parts.jobs.queue.iter().find(|w| w.job == id).and_then(|w| w.why.as_ref()).map(|hold| hold.why().to_string());
            let why = match held {
                _ if works => "Its last run was not over yet.".into(),
                Some(why) => format!("The one before it still waits. {why}"),
                None => "The one before it still waits for its turn.".into(),
            };
            return self.jobs_note(&id, waits.planned, State::Skipped, why, window, cx);
        }
        // It may have to wait for long, and Luma may be closed meanwhile.
        if let Some(job) = self.parts.jobs.job(&id) {
            job.past.queued = Some(waits.planned);
        }
        self.parts.jobs.queue.push(waits);
        self.jobs_keep(window, cx);
    }

    /// Starts what has its turn. What cannot begin yet stays where it is and lets the others past, until it is given up.
    fn jobs_by_queue(&mut self, now: u64, window: &mut Window, cx: &mut Context<Self>) {
        // Also what cannot even be looked at now, and what waited while the computer slept.
        while let Some(at) = self.parts.jobs.queue.iter().position(|w| self.jobs_find(&w.job).is_some_and(|job| w.too_long(&job.when, now))) {
            let waits = self.parts.jobs.queue.remove(at);
            let hold = waits.why.clone().unwrap_or_else(|| Hold::Way { short: "", why: self.jobs_kept(&waits.job) });
            let end = jobs_given_up(&waits, &hold, now);
            self.jobs_start(waits, Err(end), None, window, cx);
        }
        while !self.jobs_full() {
            let Some(at) = rules::first(&self.parts.jobs.queue, now, &|id| self.jobs_shut(id)) else { return };
            let waits = self.parts.jobs.queue[at].clone();
            let Some(job) = self.jobs_find(&waits.job).cloned() else {
                self.parts.jobs.queue.remove(at);
                continue;
            };
            // Asked first, or the plans would be read every minute for a job that only waits for its chat.
            let way = self.jobs_in_the_way(&job);
            if way.is_none() && !self.figures(now, window, cx) {
                return;
            }
            let ready = if way.is_none() { self.jobs_ready(&job) } else { Ok(()) };
            let plan = if let Err(End::Held(why, until)) = &ready { Some(Hold::Plan { why: why.clone(), until: *until }) } else { None };
            let hold = way.or(plan);
            let again = hold.as_ref().filter(|_| waits.cause != Cause::Hand).and_then(|hold| rules::wait_until(&job.when, hold, waits.since, now));
            if let Some(after) = again {
                let entry = &mut self.parts.jobs.queue[at];
                (entry.after, entry.why) = (after, hold);
                cx.notify();
                continue;
            }
            self.parts.jobs.queue.remove(at);
            let ready = match hold {
                Some(hold) => Err(jobs_given_up(&waits, &hold, now)),
                None => ready,
            };
            self.jobs_start(waits, ready, None, window, cx);
        }
    }

    /// What a run waited for that never could be looked at.
    fn jobs_kept(&self, id: &str) -> String {
        match () {
            _ if self.jobs_works(id) => "Its last run was not over yet.".into(),
            _ if self.jobs_shut(id) => "Its folder or its chat did not answer.".into(),
            _ if self.jobs_full() => format!("{AT_ONCE} other jobs were at work."),
            _ => "The limits of its plan were not known, or the PC slept.".into(),
        }
    }

    fn jobs_by_night(&mut self, now: u64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(day) = rules::night(now, &wall) else { return };
        let kept = &mut self.parts.jobs.kept.now;
        if kept.night.day != day && kept.jobs.iter().any(|j| j.on && j.at_night()) {
            kept.night = Night { day, ..Default::default() };
            self.jobs_keep(window, cx);
        }
        // One that cannot start makes room for the next, and each is tried once.
        loop {
            let works = self.parts.jobs.runs.iter().any(|r| r.night.is_some() && self.jobs_waits(r).is_none());
            let kept = &self.parts.jobs.kept.now;
            // One whose chat still opens has its turn a moment later, and one whose chat nobody knows of keeps it.
            let busy = |id: &str| self.jobs_busy(id) || self.jobs_find(id).is_some_and(|job| self.jobs_chat_loads(job) || self.jobs_chat_unknown(job));
            let Some(at) = rules::turn(&kept.jobs, &kept.night, works, &busy, now, &wall) else { return };
            if self.parts.jobs.closing || folders::awaited(&kept.jobs[at].folder) || !self.figures(now, window, cx) {
                return;
            }
            let kept = &mut self.parts.jobs.kept.now;
            rules::begins(&mut kept.jobs[at], day, &wall);
            (kept.night.at_work, kept.jobs[at].past.night) = (kept.night.at_work + 1, Some(day));
            let job = kept.jobs[at].clone();
            // Written down first. If the computer goes off meanwhile, the job does not begin again in the same night.
            self.jobs_keep(window, cx);
            let ready = self.jobs_ready(&job);
            self.jobs_start(Waits::new(&job.id, now, Cause::Night, now), ready, Some(day), window, cx);
        }
    }

    /// Tells what became of the night, once, when it is over.
    fn jobs_morning(&mut self, now: u64, window: &mut Window, cx: &mut Context<Self>) {
        if self.parts.jobs.kept.now.night.to_tell(now, &wall) {
            self.jobs_report(window, cx);
        }
        let kept = &self.parts.jobs.kept.now;
        if let Some(day) = rules::slept_through(&kept.jobs, &kept.night, now, &wall) {
            self.parts.jobs.kept.now.night = Night { day, told: true, ..Default::default() };
            self.jobs_note("", rules::night_begins(day, &wall), State::Missed, "Luma was closed or the PC slept. The list stays as it is for the next night.".into(), window, cx);
            self.jobs_say("night", "The night list did not run", "Luma was closed or the PC slept.", News::Failed, window, cx);
            self.jobs_keep(window, cx);
        }
    }

    fn jobs_report(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let runs: Vec<_> = self.parts.jobs.runs.iter().filter(|r| self.parts.jobs.untold(r.night)).map(|r| (r.line.chat.clone(), self.jobs_waits(r))).collect();
        let asker = self.parts.jobs.runs.iter().find(|r| self.parts.jobs.untold(r.night) && self.jobs_waits(r) == Some(true)).map(|r| self.jobs_asker(r));
        let that = |how: Option<bool>| runs.iter().filter(move |r| r.1 == how);
        let kept = &mut self.parts.jobs.kept.now;
        let (held, left) = rules::left(&kept.jobs, kept.night.day, &wall);
        let open = Open { works: that(None).count(), held: held + that(Some(false)).count(), left, waits: that(Some(true)).count() };
        kept.night.told = true;
        let list = kept.night.clone();
        self.jobs_keep(window, cx);
        // From here on each of those that still go on speaks for itself.
        for (chat, waits) in &runs {
            if *waits == Some(true) {
                self.jobs_reveal("", chat, window, cx);
            }
            self.jobs_hush(chat, !chat.starts_with(MARK));
        }
        let Some(report) = list.report(&open) else { return };
        let bad = list.failed + list.refused > 0 || left > 0;
        let news = if open.waits > 0 { News::Asks } else if bad { News::Failed } else { News::Done };
        let body = match () {
            _ if list.stopped() => "Three failed in a row, so the rest stays for the next night.",
            _ if left > 0 => "What did not start stays for the next night.",
            _ => "The page Jobs has the details.",
        };
        self.jobs_tell("night", &report, body, news, window, cx);
        // On a phone, a question can be answered where it was asked. All else stands on the page.
        let Some(chat) = asker else { return self.ring(ID.into(), "", &report, news, window, cx) };
        self.jobs_hush(&chat, false);
        self.jobs_ring(&chat, &report, news, window, cx);
        self.jobs_hush(&chat, !chat.starts_with(MARK));
    }

    /// Whether others are kept from telling the person about a chat or a swarm.
    fn jobs_hush(&mut self, chat: &str, on: bool) {
        self.parts.jobs.runs.iter_mut().filter(|r| r.line.chat == chat).for_each(|r| r.hush = on);
    }
}
