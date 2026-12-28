//! When a job runs, and whether it may. Nothing here looks at the clock or at Windows itself, so that all of it can be
//! tested with a made-up time.

use crate::folders;
use super::short;
use super::told::Cause;
use super::watch::{NAMED, Program};
use crate::omp::Mode;
use serde::{Deserialize, Serialize};

pub const SECOND: u64 = 1_000;
pub const MINUTE: u64 = 60 * SECOND;
pub const HOUR: u64 = 60 * MINUTE;
const DAY: i64 = 86_400;
/// A run that is later than this was missed: Luma was closed, or the computer slept.
const LATE: u64 = 10 * MINUTE;
/// The night list begins at this minute of the evening, and takes nothing more on from this minute of the morning.
const EVENING: u32 = 23 * 60 + 30;
const MORNING: u32 = 8 * 60;
/// So many failures one after the other end the night list, and on so many days they switch a job off.
const IN_A_ROW: u32 = 3;
const DAYS: usize = 3;
/// So long a folder has to be quiet, and so often its job runs in a day.
const QUIET: u64 = 30 * SECOND;
pub const A_DAY: u32 = 6;
/// What a job may take between two looks at the clock. The rest of it the computer slept.
const BEAT: u64 = 10 * SECOND;
/// When it is tried again what could not begin: a little after its plan is back, and if nobody knows when that is.
const BACK: u64 = 2 * MINUTE;
const UNKNOWN: u64 = HOUR;
/// Why a job is off or did not run.
pub const BY_YOU: &str = "You stopped it.";
pub const PASSED: &str = "Its time passed while Luma was closed or the PC slept.";

/// What the clock on the wall shows at a moment, both counted from 1970: the moment in milliseconds, the clock in seconds.
pub type Wall<'a> = &'a dyn Fn(u64) -> i64;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum When {
    /// Days are counted from 1970, and minutes from midnight.
    Once { day: i64, minute: u32 },
    Daily { minute: u32 },
    Weekdays { minute: u32 },
    /// The days of the week, Monday first.
    Weekly { days: [bool; 7], minute: u32 },
    Every { hours: u32 },
    Night,
    Files { path: String, pattern: String },
    Ends { program: Program },
    Version { path: String },
}

impl Default for When {
    fn default() -> Self {
        Self::Daily { minute: MORNING }
    }
}

/// What the person set up.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Job {
    pub id: String,
    pub name: String,
    pub text: String,
    /// Whose skill the text began with when the person saved it (`Luma::market_whose`). An older Luma did not write it down.
    pub skill: Option<Vec<String>>,
    /// How many agents work on it, if it is for a swarm.
    pub swarm: Option<usize>,
    pub folder: String,
    /// The chat it goes on in, or "" for a new one each time.
    pub chat: String,
    /// "provider/model", "route:" and the id of one, or "" for what new chats start with.
    pub model: String,
    /// The models that are paid by use and may be used for this job, as "provider/model".
    pub paid: Vec<String>,
    /// How an older Luma wrote down that such models are fine, without saying which.
    #[serde(skip_serializing)]
    pub pays: bool,
    pub mode: Mode,
    /// What the person gave full access to, as `sealed` put it then.
    pub trusted: String,
    pub when: When,
    /// The longest it may work, in minutes, and how full its plan may get, in percent.
    pub minutes: u32,
    pub percent: u8,
    /// A run that was missed is made up for.
    pub catch_up: bool,
    /// Nothing is said when the answer is that nothing is new.
    pub only_new: bool,
    /// It stays on the night list after it went well.
    pub nightly: bool,
    pub on: bool,
    pub past: Past,
}

impl Default for Job {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            text: String::new(),
            skill: None,
            swarm: None,
            folder: String::new(),
            chat: String::new(),
            model: String::new(),
            paid: vec![],
            pays: false,
            mode: Mode::Read,
            trusted: String::new(),
            when: When::default(),
            minutes: 60,
            percent: 80,
            catch_up: false,
            only_new: false,
            nightly: false,
            on: true,
            past: Past::default(),
        }
    }
}

impl Job {
    /// All that a yes to full access is about. It holds for nothing else.
    pub fn sealed(&self) -> String {
        [&self.text, &self.folder, &self.chat, &self.model, &self.swarm.map_or(String::new(), |n| n.to_string())].map(String::as_str).join("\n\0")
    }

    /// Its folder has another place or name, or one above it. What it watches there moves along. Says whether it had to. A
    /// yes to full access was for the old place, so it does not go along.
    pub fn moved(&mut self, from: &str, to: &str) -> bool {
        let watched = match &mut self.when {
            When::Files { path, .. } | When::Version { path } => Some(path),
            _ => None,
        };
        let mut found = false;
        for path in watched.into_iter().chain([&mut self.folder]) {
            if let Some(now) = folders::moved(path, from, to) {
                (*path, found) = (now, true);
            }
        }
        found
    }

    /// Takes over an old yes to models that are paid by use if it can only have meant the one that the job names. For all
    /// others the person is asked once more.
    pub fn allow_as_before(&mut self) {
        let named = self.swarm.is_none() && self.chat.is_empty() && self.model.contains('/') && !self.model.starts_with("route:");
        if std::mem::take(&mut self.pays) && named {
            self.paid = vec![self.model.clone()];
        }
    }

    pub fn at_night(&self) -> bool {
        self.when == When::Night
    }
}

/// Whether the text of a job leads to the skill of somebody else now. One that leads to none any more is told by itself.
pub fn other_skill(meant: Option<&Vec<String>>, now: &[String]) -> bool {
    !now.is_empty() && meant.is_some_and(|meant| !now.iter().any(|one| meant.contains(one)))
}

/// What happened to a job, as far as the rules need it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Past {
    /// When it was set. "Every 3 hours" counts from here. All moments are in milliseconds since 1970.
    pub set: u64,
    pub next: Option<u64>,
    /// The latest time by the clock for which it was lined up. It does not come again if the clock is set back.
    pub last: Option<u64>,
    /// The days on which it failed since it last went well.
    pub failed: Vec<i64>,
    /// The last day a change made it run, and how often.
    pub today: (i64, u32),
    /// The files that changed and that no run has begun for: it waits for its turn, ran often enough that day, or could not
    /// begin. In the morning it runs for them.
    pub later: Option<Vec<String>>,
    /// A run for what changed did not begin. Nothing else that changes before this moment sets it off.
    pub rests: Option<u64>,
    /// When it was planned, while it waits for its turn. What still stands here after a restart never began.
    pub queued: Option<u64>,
    /// The night whose list it was on last.
    pub night: Option<i64>,
    /// Its plan is used up until then, and how often it waited for that.
    pub held: Option<u64>,
    pub waits: u8,
    /// A run of it began and was not done.
    pub cut: bool,
    /// The text that a model refused.
    pub refused: String,
    /// Why it was switched off, if the person did not do it.
    pub off: String,
    /// When it went well, if it was to run only once.
    pub done: Option<u64>,
    /// How the program's file looked last.
    pub stamp: String,
    /// The chat of its last run that is in the list, as long as the person has not written there.
    pub shown: String,
}

impl Past {
    /// It begins anew: what was missed until now is not made up for, and old failures do not count. What a model refused
    /// stays refused, and what a run did before it was cut off is still there.
    pub fn anew(&self, now: u64) -> Self {
        Self { set: now, refused: self.refused.clone(), shown: self.shown.clone(), today: self.today, cut: self.cut, ..Default::default() }
    }
}

/// What keeps a job from starting for now.
#[derive(Clone, Debug, PartialEq)]
pub enum Hold {
    /// Its plan is used up, and until when if that is known.
    Plan { why: String, until: Option<u64> },
    /// Something is in its way. `short` stands in its row on the page.
    Way { short: &'static str, why: String },
}

impl Hold {
    pub fn why(&self) -> &str {
        match self {
            Self::Plan { why, .. } | Self::Way { why, .. } => why,
        }
    }
}

/// A run that waits for its turn.
#[derive(Clone, Debug)]
pub struct Waits {
    pub job: String,
    /// When it was to run, and since when it waits. One that is made up for was planned long before.
    pub planned: u64,
    pub since: u64,
    pub cause: Cause,
    /// It is not looked at again before this moment, and what kept it from starting the last time.
    pub after: u64,
    pub why: Option<Hold>,
}

impl Waits {
    pub fn new(job: &str, planned: u64, cause: Cause, now: u64) -> Self {
        Self { job: job.into(), planned, since: now, cause, after: 0, why: None }
    }

    /// Whether it waits for longer than it may, whatever keeps it from starting.
    pub fn too_long(&self, when: &When, now: u64) -> bool {
        // Whoever starts a job by hand wants it now, and not tomorrow.
        now > self.since.saturating_add(if self.cause == Cause::Hand { HOUR } else { patience(when) })
    }
}

/// The first in the queue that can be looked at now. One that is held or `blocked` lets the others past.
pub fn first(queue: &[Waits], now: u64, blocked: &dyn Fn(&str) -> bool) -> Option<usize> {
    queue.iter().position(|w| w.after <= now && !blocked(&w.job))
}

/// Whether what sets a job off comes only once, so that it is worth to wait for long.
fn comes_once(when: &When) -> bool {
    matches!(when, When::Once { .. } | When::Ends { .. } | When::Files { .. } | When::Version { .. })
}

/// So long a run waits for what keeps it from starting.
pub fn patience(when: &When) -> u64 {
    if comes_once(when) { 24 * HOUR } else { HOUR }
}

/// When to look again at a run that cannot start now, which waits `since` then. None says that it is given up. One that
/// comes again anyway does not wait for its plan.
pub fn wait_until(when: &When, hold: &Hold, since: u64, now: u64) -> Option<u64> {
    let at = match hold {
        Hold::Plan { until: Some(until), .. } if comes_once(when) => now.max(*until).saturating_add(BACK),
        Hold::Plan { until: None, .. } if comes_once(when) => now + UNKNOWN,
        Hold::Plan { .. } => return None,
        Hold::Way { .. } => now + MINUTE,
    };
    Some(at).filter(|at| *at <= since + patience(when))
}

/// A time of `wait::clock` within a sentence: "at 14:05", "tomorrow 14:05" or "on 28 Dec, 14:05".
pub fn by_clock(time: &str) -> String {
    match time {
        _ if time.len() == 5 => format!("at {time}"),
        _ if time.starts_with("tomorrow") => time.into(),
        _ => format!("on {time}"),
    }
}

/// So long a run waited, such as "24 hours".
pub fn waited(ms: u64) -> String {
    match ms / MINUTE {
        minutes @ ..55 => format!("{} minute{}", minutes.max(1), if minutes < 2 { "" } else { "s" }),
        55..90 => "an hour".into(),
        minutes => format!("{} hours", (minutes + 30) / 60),
    }
}

/// A run for what changed did not begin, so it does not count on this day. What changed has its turn in the morning after
/// it, with all that changes until then.
pub fn never_began(past: &mut Past, day: i64, wall: Wall) {
    past.today = (day, if past.today.0 == day { past.today.1.saturating_sub(1) } else { 0 });
    past.rests = Some(night_ends(day, wall));
}

/// What a run was for is used up: it began, or the person did not want it.
pub fn used_up(past: &mut Past, cause: &Cause) {
    past.rests = None;
    match cause {
        Cause::Files(_) => past.later = None,
        Cause::Version(_, stamp) => past.stamp = stamp.clone(),
        _ => {}
    }
}

/// The person stopped a run that did not begin yet, so what it was for is not made up for.
pub fn let_go(job: &mut Job, cause: &Cause, day: i64, wall: Wall) {
    match cause {
        Cause::Files(_) | Cause::Version(..) => {
            never_began(&mut job.past, day, wall);
            used_up(&mut job.past, cause);
        }
        _ if matches!(job.when, When::Once { .. } | When::Ends { .. }) => (job.on, job.past.off) = (false, BY_YOU.into()),
        _ => {}
    }
}

fn day_of(at: u64, wall: Wall) -> i64 {
    wall(at).div_euclid(DAY)
}

pub fn today(now: u64, wall: Wall) -> i64 {
    day_of(now, wall)
}

/// 0 is Monday.
pub fn weekday(day: i64) -> usize {
    (day + 3).rem_euclid(7) as usize
}

/// When the clock on the wall shows this minute of this day. An hour that summer time leaves out goes by the clock from
/// before, and of one that comes twice it is the first.
pub fn moment(day: i64, minute: u32, wall: Wall) -> u64 {
    let shown = day * DAY + i64::from(minute) * 60;
    let ahead = |at: i64| wall(at.max(0) as u64 * SECOND) - at.max(0);
    let (before, after) = (shown - ahead(shown - DAY), shown - ahead(shown + DAY));
    let fits = |at: i64| at >= 0 && wall(at as u64 * SECOND) == shown;
    let at = if fits(before) || !fits(after) { before } else { after };
    at.max(0) as u64 * SECOND
}

/// The first time after this moment that the clock sets a job off.
pub fn next(when: &When, set: u64, after: u64, wall: Wall) -> Option<u64> {
    let today = day_of(after, wall);
    let on = |minute: u32, fits: &dyn Fn(usize) -> bool| (today - 1..=today + 8).filter(|day| fits(weekday(*day))).map(|day| moment(day, minute, wall)).find(|at| *at > after);
    match when {
        When::Once { day, minute } => Some(moment(*day, *minute, wall)).filter(|at| *at > after),
        When::Daily { minute } => on(*minute, &|_| true),
        When::Weekdays { minute } => on(*minute, &|day| day < 5),
        When::Weekly { days, minute } => on(*minute, &|day| days[day]),
        When::Every { hours } => {
            let step = u64::from((*hours).max(1)) * HOUR;
            Some(set + (after.saturating_sub(set) / step + 1) * step)
        }
        When::Night | When::Files { .. } | When::Ends { .. } | When::Version { .. } => None,
    }
}

/// The same, but no time comes twice if the clock was set back since. One that was far ahead does not count.
pub fn upcoming(when: &When, past: &Past, now: u64, wall: Wall) -> Option<u64> {
    let last = past.last.filter(|last| *last <= now + 24 * HOUR);
    next(when, past.set, now.max(last.unwrap_or_default()), wall)
}

/// Whether the time of a job was given up while the clock was ahead, and is still to come.
pub fn comes_again(job: &Job, now: u64, wall: Wall) -> bool {
    !job.on && job.past.off == PASSED && upcoming(&job.when, &job.past, now, wall).is_some()
}

/// A run whose time has come.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Due {
    pub planned: u64,
    /// It is too late for it.
    pub late: bool,
    /// How many before it nobody ran.
    pub missed: u32,
}

/// Whether the time of a job has come. `planned` is when it was to run next.
pub fn due(when: &When, set: u64, planned: Option<u64>, now: u64, wall: Wall) -> Option<Due> {
    let mut last = planned.filter(|at| *at <= now)?;
    let mut missed = 0;
    while let Some(at) = next(when, set, last, wall).filter(|at| *at <= now && missed < 999) {
        (last, missed) = (at, missed + 1);
    }
    Some(Due { planned: last, late: now - last > LATE, missed })
}

/// The same for a job that was lined up when Luma was closed. That run was missed, too, unless what it was for is found
/// again: files that changed are written down, and a new version is still new.
pub fn due_with(when: &When, found: Option<Due>, queued: Option<u64>) -> Option<Due> {
    match (found, queued.filter(|_| !matches!(when, When::Files { .. } | When::Version { .. }))) {
        (Some(due), Some(_)) => Some(Due { missed: due.missed + 1, ..due }),
        (None, Some(planned)) => Some(Due { planned, late: true, missed: 0 }),
        (found, None) => found,
    }
}

/// The night it is now, by the day on which it began.
pub fn night(now: u64, wall: Wall) -> Option<i64> {
    let (day, minute) = (day_of(now, wall), (wall(now).rem_euclid(DAY) / 60) as u32);
    match minute {
        EVENING.. => Some(day),
        ..MORNING => Some(day - 1),
        _ => None,
    }
}

pub fn night_begins(day: i64, wall: Wall) -> u64 {
    moment(day, EVENING, wall)
}

pub fn night_ends(day: i64, wall: Wall) -> u64 {
    moment(day + 1, MORNING, wall)
}

/// What a night left open: how many of its jobs are still at work, wait for their plans, never had their turn, and wait
/// for the person.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Open {
    pub works: usize,
    pub held: usize,
    pub left: usize,
    pub waits: usize,
}

/// What became of the list in the last night.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Night {
    /// 0 if there was none yet.
    pub day: i64,
    pub done: u32,
    pub failed: u32,
    pub refused: u32,
    /// Their plans are used up, and nobody knows until when.
    pub held: u32,
    /// Failures since one went well.
    pub in_a_row: u32,
    /// How many of it are at work.
    pub at_work: u32,
    pub told: bool,
}

impl Night {
    pub fn stopped(&self) -> bool {
        self.in_a_row >= IN_A_ROW
    }

    pub fn went(&mut self, well: bool) {
        if well {
            (self.done, self.in_a_row) = (self.done + 1, 0);
        } else {
            (self.failed, self.in_a_row) = (self.failed + 1, self.in_a_row + 1);
        }
    }

    /// Whether it is over and the person has not heard what became of it.
    pub fn to_tell(&self, now: u64, wall: Wall) -> bool {
        self.day > 0 && !self.told && now >= night_ends(self.day, wall)
    }

    /// Luma starts, so what was at work before was cut off.
    pub fn cut_off(&mut self) {
        self.failed += std::mem::take(&mut self.at_work);
    }

    /// What the one notice in the morning says, if there is anything to say.
    pub fn report(&self, open: &Open) -> Option<String> {
        let one = |n: usize, one: &'static str, more: &'static str| (n as u32, if n == 1 { one } else { more });
        let told = [
            (self.done, "done"),
            (self.failed, "failed"),
            (self.refused, "refused"),
            (open.works as u32, "still at work"),
            one(open.held + self.held as usize, "waits for its plan", "wait for their plans"),
            (open.left as u32, "not started"),
            one(open.waits, "waits for you", "wait for you"),
        ];
        let told: Vec<_> = told.iter().filter(|(n, _)| *n > 0).map(|(n, word)| format!("{n} {word}")).collect();
        (!told.is_empty()).then(|| format!("Night: {}", told.join(", ")))
    }
}

/// Whose turn it is on the night list. `works` says that one of them is still at it; one that only waits for the person
/// does not hold up the others, and neither does one that is `busy` because the person started it.
pub fn turn(jobs: &[Job], list: &Night, works: bool, busy: &dyn Fn(&str) -> bool, now: u64, wall: Wall) -> Option<usize> {
    let day = night(now, wall)?;
    if works || list.day == day && list.stopped() {
        return None;
    }
    jobs.iter().position(|j| j.on && j.at_night() && j.past.night != Some(day) && j.past.held.is_none_or(|at| at <= now) && !busy(&j.id))
}

/// A job of the night list has its turn. In a new night it may wait for its plan as often as in the last one, and one for
/// every night does new work.
pub fn begins(job: &mut Job, day: i64, wall: Wall) {
    if job.past.held.is_none_or(|at| at < night_begins(day, wall)) {
        job.past.waits = 0;
        job.past.cut &= !job.nightly;
    }
}

/// Whether a job of this night is held back until its plan is there again, and the night is not over by then.
pub fn held_tonight(jobs: &[Job], list: &Night, now: u64, wall: Wall) -> bool {
    let Some(day) = night(now, wall).filter(|day| list.day != *day || !list.stopped()) else { return false };
    // For a moment longer than its time, until it is at work.
    let waits = |at: u64| now < at + MINUTE && at < night_ends(day, wall);
    jobs.iter().any(|j| j.on && j.at_night() && j.past.held.is_some_and(waits))
}

/// Of the jobs that were on the list when a night began and got nowhere in it: how many wait for their plans, and how
/// many never had their turn.
pub fn left(jobs: &[Job], day: i64, wall: Wall) -> (usize, usize) {
    let begins = night_begins(day, wall);
    let (held, left): (Vec<&Job>, Vec<&Job>) = jobs.iter().filter(|j| j.on && j.at_night() && j.past.night != Some(day)).partition(|j| j.past.held.is_some() && j.past.waits > 0);
    (held.len(), left.iter().filter(|j| j.past.set < begins).count())
}

/// The last night that is over, if nobody was there to run its list though one of these jobs could have run.
pub fn slept_through(jobs: &[Job], list: &Night, now: u64, wall: Wall) -> Option<i64> {
    let day = today(now, wall) - if now >= night_ends(today(now, wall) - 1, wall) { 1 } else { 2 };
    let (begins, ends) = (night_begins(day, wall), night_ends(day, wall));
    let could = |j: &Job| j.on && j.at_night() && j.past.set < begins && j.past.night.is_none_or(|n| n < day) && j.past.held.is_none_or(|at| at < ends);
    (list.day < day && jobs.iter().any(could)).then_some(day)
}

/// Whether nothing of a run goes on without the person: its chat asks, or that rests and so does all that its chief
/// `started`, for each of those asks.
pub fn all_ask(asks: bool, works: bool, started: &[bool]) -> bool {
    asks || !works && !started.is_empty() && started.iter().all(|asks| *asks)
}

/// Whether a job has done what it was for and can leave the list. For a day it can be seen there, and switched on again.
pub fn finished(job: &Job, now: u64) -> bool {
    !job.on && job.past.done.is_some_and(|at| now.saturating_sub(at) > 24 * HOUR)
}

/// Notes a day on which a job failed. Says whether that was one too many.
pub fn failed_again(days: &mut Vec<i64>, day: i64) -> bool {
    if !days.contains(&day) {
        days.push(day);
    }
    days.len() >= DAYS
}

/// How much of the time since the last look a job was at work.
pub fn worked(last: u64, now: u64) -> u64 {
    now.saturating_sub(last).min(BEAT)
}

/// What changed in a folder until it is quiet again.
#[derive(Default)]
pub struct Calm {
    last: Option<u64>,
    names: Vec<String>,
    many: bool,
}

impl Calm {
    /// These files changed, or too many to name if there are none.
    pub fn heard(&mut self, names: Vec<String>, now: u64) {
        self.last = Some(now);
        self.many |= names.is_empty();
        self.names.extend(names);
        self.names.sort();
        self.names.dedup();
        if self.many || self.names.len() > NAMED {
            (self.names, self.many) = (vec![], true);
        }
    }

    /// Once it has been quiet for long enough: what changed before.
    pub fn quiet(&mut self, now: u64) -> Option<Vec<String>> {
        self.last.take_if(|last| now.saturating_sub(*last) >= QUIET)?;
        Some(std::mem::take(self).names)
    }

    /// What a look at the folder comes to. While the job works nothing begins, and if it `writes` itself, what changes then
    /// may be its own, which does not set it off again.
    pub fn look(&mut self, changed: Option<Vec<String>>, works: bool, writes: bool, now: u64) -> Option<Vec<String>> {
        if works && writes {
            *self = Self::default();
            return None;
        }
        if let Some(names) = changed {
            self.heard(names, now);
        }
        if works { None } else { self.quiet(now) }
    }

    pub fn waits(&self) -> bool {
        self.last.is_some()
    }

    /// What changed so far, quiet or not.
    pub fn take(&mut self) -> Option<Vec<String>> {
        self.last?;
        Some(std::mem::take(self).names)
    }
}

/// What comes of a change.
#[derive(Debug, PartialEq)]
pub enum Turn {
    Now,
    /// It ran as often as it may on this day. That is said once.
    Enough,
    /// In the morning, with what changed before.
    Later,
}

/// Something changed that a job waits for.
pub fn changed(past: &mut Past, now: u64, wall: Wall) -> Turn {
    past.rests = past.rests.filter(|until| now < *until);
    if past.rests.is_some() {
        return Turn::Later;
    }
    let day = today(now, wall);
    let count = if past.today.0 == day { past.today.1.saturating_add(1) } else { 1 };
    past.today = (day, count);
    match count {
        ..=A_DAY => Turn::Now,
        count if count == A_DAY + 1 => Turn::Enough,
        _ => Turn::Later,
    }
}

/// Whether it ran as often as it may on this day.
pub fn worn_out(count: (i64, u32), day: i64) -> bool {
    count.0 == day && count.1 >= A_DAY
}

/// Adds files that changed to those that wait for the morning.
pub fn put_off(later: &mut Option<Vec<String>>, names: Vec<String>) {
    let mut all = Calm::default();
    later.take().into_iter().chain([names]).for_each(|names| all.heard(names, 0));
    *later = Some(all.names);
}

/// When a job has its turn for what no run began for, once nobody is woken by it.
pub fn morning(past: &Past, wall: Wall) -> u64 {
    past.rests.unwrap_or_else(|| night_ends(past.today.0, wall))
}

/// The files that wait since an earlier day, if it is time for them.
pub fn put_off_until_now(past: &Past, now: u64, wall: Wall) -> Option<Vec<String>> {
    past.later.clone().filter(|_| now >= morning(past, wall))
}

/// Which of these models, that cost money each time, the person did not allow for a job.
pub fn unpaid(job: &Job, paid: &[String]) -> Option<String> {
    let model = paid.iter().find(|model| !job.paid.contains(model))?;
    Some(format!("{} is paid by use. Allow that in the job, or pick another model.", short(model)))
}

/// Why a job may not run until the person has seen to it. `mode` is what it would work with, and `paid` are those of its
/// models that cost money each time.
pub fn barred(job: &Job, mode: Mode, paid: &[String]) -> Option<String> {
    match () {
        _ if mode == Mode::Full && job.trusted != job.sealed() => Some("It has full access, and you have not said yes to it as it is now. Open it and save it again.".into()),
        _ if !job.text.is_empty() && job.past.refused == job.text => Some("A model refused this text. Luma does not send it again.".into()),
        _ => unpaid(job, paid),
    }
}

/// Whether a phone may start this job. `full` says that the person lets phones give full access.
pub fn from_phone(mode: Mode, full: bool) -> Result<(), &'static str> {
    if mode == Mode::Full && !full { Err("This job runs any command without asking. Run it on the PC, or allow full access from a phone there, under Settings.") } else { Ok(()) }
}

/// Whether an answer says that there is nothing to tell, and nothing else.
pub fn nothing_new(answer: &str) -> bool {
    let words: Vec<_> = answer.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    matches!(words[..], [a, b] if a.eq_ignore_ascii_case("nothing") && b.eq_ignore_ascii_case("new"))
}

/// The minute of the day in what somebody typed: "8", "8:05", "08.05" or "0805".
pub fn minute(text: &str) -> Option<u32> {
    let text = text.trim();
    let (hours, minutes) = match text.split_once([':', '.']) {
        Some(parts) => parts,
        None if text.is_ascii() && (3..=4).contains(&text.len()) => text.split_at(text.len() - 2),
        None => (text, "0"),
    };
    let number = |t: &str| Some(t).filter(|t| (1..=2).contains(&t.len()) && t.bytes().all(|b| b.is_ascii_digit()))?.parse::<u32>().ok();
    let (hours, minutes) = (number(hours)?, number(minutes)?);
    (hours < 24 && minutes < 60).then_some(hours * 60 + minutes)
}

pub fn time(minute: u32) -> String {
    format!("{:02}:{:02}", minute / 60, minute % 60)
}

/// The day of the month and the month, of days since 1970.
fn date(day: i64) -> (i64, usize) {
    // Counted from March, so that the leap day is the last of its year.
    let z = (day + 719_468).rem_euclid(146_097);
    let year = (z - z / 1460 + z / 36_524 - z / 146_096) / 365;
    let of_year = z - (365 * year + year / 4 - year / 100);
    let month = (5 * of_year + 2) / 153;
    (of_year - (153 * month + 2) / 5 + 1, if month < 10 { month as usize + 2 } else { month as usize - 10 })
}

pub const WEEK: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/// "Sun 27 Dec", or what people call it when it is near.
pub fn day_name(day: i64, today: i64) -> String {
    let (of, month) = date(day);
    match day - today {
        0 => "Today".into(),
        1 => "Tomorrow".into(),
        _ => format!("{} {of} {}", WEEK[weekday(day)], MONTHS[month]),
    }
}

/// When a job runs, in words.
pub fn said(when: &When, today: i64) -> String {
    let name = |path: &str| crate::look::folder(path);
    match when {
        When::Once { day, minute } => format!("{}, {}", day_name(*day, today), time(*minute)),
        When::Daily { minute } => format!("Every day, {}", time(*minute)),
        When::Weekdays { minute } => format!("Monday to Friday, {}", time(*minute)),
        When::Weekly { days, minute } => {
            let days: Vec<_> = WEEK.iter().zip(days).filter(|(_, on)| **on).map(|(name, _)| *name).collect();
            format!("{}, {}", days.join(", "), time(*minute))
        }
        When::Every { hours: 1 } => "Every hour".into(),
        When::Every { hours } => format!("Every {hours} hours"),
        When::Night => "At night".into(),
        When::Files { path, pattern } if pattern.trim().is_empty() => format!("When {} changes", name(path)),
        When::Files { path, pattern } => format!("When {} changes in {}", pattern.trim(), name(path)),
        When::Ends { program } => format!("When {} ends", program.name),
        When::Version { path } => format!("When {} gets a new version", name(path)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A place an hour ahead of UTC, and two hours in summer: from 29 March 2026 to 25 October 2026, both at 01:00 UTC.
    fn wall(at: u64) -> i64 {
        let (at, spring, autumn) = ((at / 1000) as i64, 1_774_746_000, 1_792_890_000);
        at + if (spring..autumn).contains(&at) { 7200 } else { 3600 }
    }

    const MARCH_28: i64 = 20_540;
    const OCTOBER_24: i64 = 20_750;

    fn at(day: i64, hour: u32, minute: u32) -> u64 {
        moment(day, hour * 60 + minute, &wall)
    }

    /// What the clock shows at a moment: the day after `day`, and the time.
    fn shows(moment: u64, day: i64) -> (i64, String) {
        (wall(moment).div_euclid(DAY) - day, time((wall(moment).rem_euclid(DAY) / 60) as u32))
    }

    /// The next few times of a job.
    fn times(when: When, set: u64, mut from: u64, day: i64, count: usize) -> Vec<(i64, String)> {
        (0..count).map_while(|_| next(&when, set, from, &wall).inspect(|at| from = *at)).map(|at| shows(at, day)).collect()
    }

    fn told(all: &[(i64, &str)]) -> Vec<(i64, String)> {
        all.iter().map(|(day, time)| (*day, time.to_string())).collect()
    }

    #[test]
    fn days_and_dates_are_right() {
        assert_eq!([day_name(MARCH_28, 0), day_name(OCTOBER_24, 0), day_name(0, -5), day_name(11_016, 0)], ["Sat 28 Mar", "Sat 24 Oct", "Thu 1 Jan", "Tue 29 Feb"]);
        assert_eq!([day_name(5, 5), day_name(6, 5)], ["Today", "Tomorrow"]);
    }

    #[test]
    fn each_kind_comes_when_it_is_said_to() {
        // Saturday, noon.
        let noon = at(OCTOBER_24 - 14, 12, 0);
        let day = OCTOBER_24 - 14;
        assert_eq!(times(When::Once { day: day + 2, minute: 65 }, 0, noon, day, 3), told(&[(2, "01:05")]));
        assert_eq!(times(When::Once { day, minute: 65 }, 0, noon, day, 3), told(&[]));
        assert_eq!(times(When::Daily { minute: 720 }, 0, noon, day, 2), told(&[(1, "12:00"), (2, "12:00")]));
        assert_eq!(times(When::Daily { minute: 721 }, 0, noon, day, 2), told(&[(0, "12:01"), (1, "12:01")]));
        assert_eq!(times(When::Weekdays { minute: 480 }, 0, noon, day, 6), told(&[(2, "08:00"), (3, "08:00"), (4, "08:00"), (5, "08:00"), (6, "08:00"), (9, "08:00")]));
        let saturday_and_sunday = [false, false, false, false, false, true, true];
        assert_eq!(times(When::Weekly { days: saturday_and_sunday, minute: 480 }, 0, noon, day, 3), told(&[(1, "08:00"), (7, "08:00"), (8, "08:00")]));
        assert_eq!(times(When::Weekly { days: [false; 7], minute: 480 }, 0, noon, day, 3), told(&[]));
        assert_eq!(times(When::Every { hours: 5 }, noon, noon, day, 3), told(&[(0, "17:00"), (0, "22:00"), (1, "03:00")]));
        for by_itself in [When::Night, When::Files { path: "a".into(), pattern: String::new() }, When::Version { path: "a".into() }] {
            assert_eq!(next(&by_itself, 0, noon, &wall), None);
        }
    }

    #[test]
    fn what_is_done_leaves_the_list_a_day_later() {
        let job = |on, done| Job { on, past: Past { done, ..Default::default() }, ..Default::default() };
        assert!(finished(&job(false, Some(5)), 25 * HOUR) && !finished(&job(false, Some(5 * HOUR)), 25 * HOUR));
        assert!(!finished(&job(true, Some(5)), 25 * HOUR) && !finished(&job(false, None), 25 * HOUR));
    }

    #[test]
    fn midnight_belongs_to_the_day_that_begins() {
        let day = OCTOBER_24 - 14;
        let late = at(day, 23, 59);
        assert_eq!(times(When::Daily { minute: 0 }, 0, late, day, 2), told(&[(1, "00:00"), (2, "00:00")]));
        assert_eq!(times(When::Daily { minute: 1439 }, 0, late, day, 1), told(&[(1, "23:59")]));
        assert_eq!(due(&When::Daily { minute: 0 }, 0, Some(late + MINUTE), late + MINUTE, &wall), Some(Due { planned: late + MINUTE, late: false, missed: 0 }));
    }

    #[test]
    fn an_hour_that_summer_time_leaves_out_runs_once() {
        let daily = When::Daily { minute: 150 };
        // There is no 02:30 on the 29th. It is half an hour after the clock jumped from 02:00 to 03:00.
        assert_eq!(times(daily.clone(), 0, at(MARCH_28, 0, 0), MARCH_28, 4), told(&[(0, "02:30"), (1, "03:30"), (2, "02:30"), (3, "02:30")]));
        let gaps: Vec<_> = [at(MARCH_28, 2, 30), at(MARCH_28 + 1, 2, 30), at(MARCH_28 + 2, 2, 30)].windows(2).map(|w| (w[1] - w[0]) / HOUR).collect();
        assert_eq!(gaps, [24, 23]);
        // Every few hours goes by the time that passes.
        assert_eq!(times(When::Every { hours: 2 }, at(MARCH_28 + 1, 0, 0), at(MARCH_28 + 1, 0, 0), MARCH_28 + 1, 2), told(&[(0, "03:00"), (0, "05:00")]));
    }

    #[test]
    fn an_hour_that_comes_twice_runs_once() {
        let daily = When::Daily { minute: 150 };
        assert_eq!(times(daily.clone(), 0, at(OCTOBER_24, 0, 0), OCTOBER_24, 3), told(&[(0, "02:30"), (1, "02:30"), (2, "02:30")]));
        let first = at(OCTOBER_24 + 1, 2, 30);
        // An hour later the clock shows the same again, and nothing is due.
        assert_eq!(wall(first), wall(first + HOUR));
        let then = next(&daily, 0, first, &wall);
        assert_eq!(due(&daily, 0, then, first + HOUR, &wall), None);
        assert_eq!(then.map(|at| (at - first) / HOUR), Some(25));
    }

    #[test]
    fn what_was_missed_is_known() {
        let daily = When::Daily { minute: 480 };
        let planned = at(OCTOBER_24 - 14, 8, 0);
        let look = |now| due(&daily, 0, Some(planned), now, &wall);
        assert_eq!(look(planned - 1), None);
        assert_eq!(look(planned), Some(Due { planned, late: false, missed: 0 }));
        assert_eq!(look(planned + 10 * MINUTE), Some(Due { planned, late: false, missed: 0 }));
        assert_eq!(look(planned + 11 * MINUTE), Some(Due { planned, late: true, missed: 0 }));
        // Closed for three days, and open again just in time.
        let later = at(OCTOBER_24 - 11, 8, 0);
        assert_eq!(look(later), Some(Due { planned: later, late: false, missed: 3 }));
        assert_eq!(look(later - HOUR), Some(Due { planned: at(OCTOBER_24 - 12, 8, 0), late: true, missed: 2 }));
        // One that never comes again.
        let once = When::Once { day: OCTOBER_24 - 14, minute: 480 };
        assert_eq!(due(&once, 0, Some(planned), planned + 48 * HOUR, &wall), Some(Due { planned, late: true, missed: 0 }));
        // Years do not keep anybody waiting.
        assert_eq!(due(&When::Every { hours: 1 }, 0, Some(HOUR), 10_000 * HOUR, &wall).map(|d| (d.late, d.missed)), Some((true, 999)));
    }

    #[test]
    fn five_hours_of_sleep_leave_one_run_and_take_no_time() {
        let hourly = When::Every { hours: 1 };
        let set = at(OCTOBER_24 - 14, 1, 0);
        let (asleep, awake) = (set + 30 * MINUTE, set + 5 * HOUR + 30 * MINUTE);
        let planned = next(&hourly, set, asleep, &wall);
        assert_eq!(due(&hourly, set, planned, awake, &wall), Some(Due { planned: set + 5 * HOUR, late: true, missed: 4 }));
        assert_eq!(due(&hourly, set, planned, set + 5 * HOUR + MINUTE, &wall), Some(Due { planned: set + 5 * HOUR, late: false, missed: 4 }));
        assert_eq!(next(&hourly, set, awake, &wall), Some(set + 6 * HOUR));
        // A job that was at work meanwhile keeps the minutes it had left.
        assert_eq!([worked(asleep, awake), worked(asleep, asleep + 2 * SECOND), worked(awake, asleep)], [10 * SECOND, 2 * SECOND, 0]);
    }

    fn at_night(id: &str) -> Job {
        Job { id: id.into(), when: When::Night, ..Default::default() }
    }

    #[test]
    fn the_night_is_one_night() {
        let day = OCTOBER_24 - 14;
        let is = |d, h, m| night(at(d, h, m), &wall);
        assert_eq!([is(day, 23, 29), is(day, 23, 30), is(day + 1, 0, 0), is(day + 1, 7, 59), is(day + 1, 8, 0)], [None, Some(day), Some(day), Some(day), None]);
        assert_eq!((night_ends(day, &wall) - night_begins(day, &wall)) / MINUTE, 510);
        // The one in which the clock is set back is an hour longer.
        assert_eq!((night_ends(OCTOBER_24, &wall) - night_begins(OCTOBER_24, &wall)) / MINUTE, 570);
    }

    #[test]
    fn the_list_goes_one_after_another() {
        let day = OCTOBER_24 - 14;
        let mut jobs = vec![Job { when: When::Daily { minute: 0 }, ..Default::default() }, at_night("a"), Job { on: false, ..at_night("off") }, at_night("b"), at_night("c")];
        let mut list = Night { day, ..Default::default() };
        let now = at(day + 1, 1, 0);
        let turn = |jobs: &[Job], list: &Night, works, now| turn(jobs, list, works, &|_| false, now, &wall);
        assert_eq!(turn(&jobs, &list, false, now), Some(1));
        assert_eq!(turn(&jobs, &list, true, now), None);
        assert_eq!(turn(&jobs, &list, false, at(day + 1, 9, 0)), None);
        // The person started the first one, so it is not started once more and does not hold up the others.
        assert_eq!(super::turn(&jobs, &list, false, &|id| id == "a", now, &wall), Some(3));
        jobs[1].past.night = Some(day);
        assert_eq!(turn(&jobs, &list, false, now), Some(3));
        // The plan of the next one is used up for an hour, so the one after it comes first.
        jobs[3].past.held = Some(now + HOUR);
        assert_eq!(turn(&jobs, &list, false, now), Some(4));
        jobs[4].past.night = Some(day);
        assert_eq!([turn(&jobs, &list, false, now), turn(&jobs, &list, false, now + HOUR)], [None, Some(3)]);
        // Three failures in a row end the night, but not the next one.
        list.went(false);
        list.went(false);
        list.went(true);
        list.went(false);
        assert!(!list.stopped());
        list.went(false);
        list.went(false);
        assert_eq!(turn(&jobs, &list, false, now + HOUR), None);
        assert_eq!(turn(&jobs, &list, false, now + 24 * HOUR), Some(1));
    }

    #[test]
    fn a_job_that_waits_for_its_plan_keeps_the_night_open() {
        let day = OCTOBER_24 - 14;
        let held = |at| Job { past: Past { held: Some(at), ..Default::default() }, ..at_night("a") };
        let (now, three, nine) = (at(day + 1, 1, 0), at(day + 1, 3, 0), at(day + 1, 9, 0));
        let tonight = |job: Job, in_a_row, now| held_tonight(&[job], &Night { day, in_a_row, ..Default::default() }, now, &wall);
        assert!(tonight(held(three), 0, now) && !tonight(held(nine), 0, now));
        // The list has stopped, but that was another night.
        assert!(!tonight(held(three), IN_A_ROW, now) && held_tonight(&[held(three)], &Night { day: day - 1, in_a_row: IN_A_ROW, ..Default::default() }, now, &wall));
        assert!(!tonight(held(at(day, 13, 0)), 0, at(day, 12, 0)) && !tonight(held(three), 0, three + 5 * MINUTE));
        assert!(!tonight(Job { on: false, ..held(three) }, 0, now) && !tonight(Job { when: When::Daily { minute: 0 }, ..held(three) }, 0, now) && !tonight(at_night("a"), 0, now));
    }

    #[test]
    fn the_morning_tells_of_all_that_was_on_the_list() {
        let said = |list: Night, open| list.report(&open);
        assert_eq!(said(Night { done: 1, failed: 5, ..Default::default() }, Open { waits: 1, ..Default::default() }).unwrap(), "Night: 1 done, 5 failed, 1 waits for you");
        assert_eq!(said(Night { done: 5, refused: 1, ..Default::default() }, Open { held: 1, waits: 2, ..Default::default() }).unwrap(), "Night: 5 done, 1 refused, 1 waits for its plan, 2 wait for you");
        assert_eq!(said(Night { held: 2, ..Default::default() }, Open { works: 1, left: 3, ..Default::default() }).unwrap(), "Night: 1 still at work, 2 wait for their plans, 3 not started");
        assert_eq!(said(Night::default(), Open::default()), None);
        // The computer went off while one was at work.
        let mut list = Night { done: 1, at_work: 1, ..Default::default() };
        list.cut_off();
        list.cut_off();
        assert_eq!(said(list, Open::default()).unwrap(), "Night: 1 done, 1 failed");
        let day = OCTOBER_24 - 14;
        let job = |past: Past| Job { past: Past { set: at(day, 12, 0), ..past }, ..at_night("a") };
        let jobs = [
            job(Past { night: Some(day), ..Default::default() }),
            job(Past::default()),
            job(Past { held: Some(at(day + 3, 0, 0)), waits: 1, ..Default::default() }),
            // Its chat was busy until the end.
            job(Past { held: Some(at(day + 1, 8, 5)), ..Default::default() }),
            Job { on: false, ..job(Past::default()) },
            // It came on the list when the night was over.
            Job { past: Past { set: at(day + 1, 8, 1), ..Default::default() }, ..at_night("b") },
        ];
        assert_eq!(left(&jobs, day, &wall), (1, 2));
    }

    #[test]
    fn a_night_with_luma_closed_is_known() {
        let day = OCTOBER_24 - 14;
        let jobs = [Job { past: Past { set: at(day, 12, 0), ..Default::default() }, ..at_night("a") }];
        let list = Night { day: day - 3, ..Default::default() };
        // It is told once when it is over. Before the first one there is nothing to tell.
        let to_tell = |list: Night, d, h| list.to_tell(at(d, h, 0), &wall);
        assert_eq!([to_tell(list.clone(), day - 2, 7), to_tell(list.clone(), day - 2, 8), to_tell(Night { told: true, ..list.clone() }, day, 9), to_tell(Night::default(), day, 9)], [false, true, false, false]);
        let slept = |jobs: &[Job], list: &Night, d, h| slept_through(jobs, list, at(d, h, 0), &wall);
        // It was set after the night before, and this one is not over yet.
        assert_eq!([slept(&jobs, &list, day, 20), slept(&jobs, &list, day + 1, 2), slept(&jobs, &list, day + 1, 7)], [None; 3]);
        assert_eq!([slept(&jobs, &list, day + 1, 8), slept(&jobs, &list, day + 2, 7), slept(&jobs, &list, day + 2, 9)], [Some(day), Some(day), Some(day + 1)]);
        assert_eq!(slept(&jobs, &Night { day, ..Default::default() }, day + 1, 8), None);
        assert_eq!(slept(&[], &list, day + 1, 8), None);
        // One that waited for its plan could not have run, whether somebody was there or not.
        let held = [Job { past: Past { held: Some(at(day + 3, 1, 0)), waits: 1, ..jobs[0].past.clone() }, ..jobs[0].clone() }];
        assert_eq!([slept(&held, &list, day + 1, 8), slept(&held, &list, day + 3, 7), slept(&held, &list, day + 3, 8)], [None, None, Some(day + 2)]);
    }

    #[test]
    fn three_days_of_failures_are_too_many() {
        let mut days = vec![];
        assert_eq!([4, 4, 4, 5, 5].map(|day| failed_again(&mut days, day)), [false; 5]);
        assert!(failed_again(&mut days, 9));
    }

    #[test]
    fn a_folder_has_to_be_quiet_first() {
        let mut calm = Calm::default();
        let said = [(0, ""), (2, "b"), (4, ""), (30, "a"), (59, ""), (60, ""), (62, "")].map(|(at, changed)| {
            if !changed.is_empty() {
                calm.heard(vec![changed.into()], at * SECOND);
            }
            calm.quiet(at * SECOND)
        });
        assert_eq!(said, [None, None, None, None, None, Some(vec!["a".to_string(), "b".into()]), None]);
        assert!(!calm.waits());
    }

    #[test]
    fn a_folder_that_never_rests_does_not_fill_the_memory() {
        let mut calm = Calm::default();
        (0..500).for_each(|n| calm.heard(vec![format!("{n}.tmp"), "same.txt".into()], n * SECOND));
        assert!(calm.waits() && calm.names.is_empty() && calm.quiet(510 * SECOND).is_none());
        assert_eq!(calm.quiet(600 * SECOND), Some(vec![]));
        calm.heard(vec!["one.txt".into()], 700 * SECOND);
        assert_eq!(calm.quiet(800 * SECOND), Some(vec!["one.txt".into()]));
    }

    #[test]
    fn a_change_runs_it_six_times_a_day() {
        let (mut past, day) = (Past::default(), OCTOBER_24 - 14);
        let turns: Vec<_> = (0..9).map(|n| changed(&mut past, at(day, 9 + n, 0), &wall)).collect();
        assert_eq!(turns.iter().filter(|turn| **turn == Turn::Now).count(), 6);
        assert_eq!(turns[6..], [Turn::Enough, Turn::Later, Turn::Later]);
        assert_eq!((changed(&mut past, at(day + 1, 9, 0), &wall), past.today), (Turn::Now, (day + 1, 1)));
    }

    #[test]
    fn a_run_for_a_change_that_did_not_begin_leaves_the_rest_of_the_day_alone() {
        let day = OCTOBER_24 - 14;
        let mut past = Past { today: (day, 3), later: Some(vec!["a".into()]), stamp: "old".into(), ..Default::default() };
        never_began(&mut past, day, &wall);
        assert_eq!((past.today, past.stamp.as_str(), morning(&past, &wall)), ((day, 2), "old", at(day + 1, 8, 0)));
        // What else changes goes with it in the morning, and nobody hears of it before that.
        assert_eq!([12, 18, 23].map(|hour| changed(&mut past, at(day, hour, 0), &wall)), [Turn::Later, Turn::Later, Turn::Later]);
        assert_eq!((put_off_until_now(&past, at(day + 1, 7, 59), &wall), put_off_until_now(&past, at(day + 1, 8, 0), &wall)), (None, past.later.clone()));
        assert_eq!((changed(&mut past, at(day + 1, 8, 0), &wall), past.today, past.rests), (Turn::Now, (day + 1, 1), None));
        // It was lined up before midnight and given up after it.
        never_began(&mut past, day + 2, &wall);
        assert_eq!((past.today, past.rests), ((day + 2, 0), Some(at(day + 3, 8, 0))));
        // By hand it begins before that. The files are still there for the morning.
        used_up(&mut past, &Cause::Hand);
        assert!(past.rests.is_none() && past.later.is_some());
    }

    #[test]
    fn a_change_while_a_job_works_is_kept_unless_it_may_be_its_own() {
        let run = |writes: bool| {
            let mut calm = Calm::default();
            let mut look = |at: u64, changed: &str, works: bool| calm.look((!changed.is_empty()).then(|| vec![changed.to_string()]), works, writes, at * SECOND);
            assert_eq!([look(0, "a", false), look(29, "", false)], [None, None]);
            assert_eq!(look(30, "", false), Some(vec!["a".to_string()]));
            // It works for longer than a folder has to be quiet.
            assert_eq!([look(32, "b", true), look(90, "", true)], [None, None]);
            look(92, "", false)
        };
        assert_eq!((run(false), run(true)), (Some(vec!["b".to_string()]), None));
    }

    #[test]
    fn what_changes_after_the_last_run_of_a_day_has_its_turn_in_the_morning() {
        let day = OCTOBER_24 - 14;
        let mut past = Past { today: (day, A_DAY - 1), ..Default::default() };
        assert!(!worn_out(past.today, day) && changed(&mut past, at(day, 12, 0), &wall) == Turn::Now && worn_out(past.today, day) && !worn_out(past.today, day + 1));
        assert_eq!(put_off_until_now(&past, at(day + 1, 9, 0), &wall), None);
        put_off(&mut past.later, vec!["b".into()]);
        put_off(&mut past.later, vec!["a".into(), "b".into()]);
        assert_eq!([put_off_until_now(&past, at(day, 23, 0), &wall), put_off_until_now(&past, at(day + 1, 7, 59), &wall)], [None, None]);
        assert_eq!(put_off_until_now(&past, at(day + 1, 8, 0), &wall), Some(vec!["a".into(), "b".into()]));
        // Once there were too many to name, there are.
        put_off(&mut past.later, vec![]);
        put_off(&mut past.later, vec!["c".into()]);
        assert_eq!(past.later, Some(vec![]));
        // It is still known after a restart, and a file from before knows nothing of it.
        let back = |text: &str| serde_json::from_str::<Past>(text).unwrap();
        assert_eq!((back(&serde_json::to_string(&past).unwrap()), back("{\"set\":5}").later), (past, None));
    }

    fn when(kind: usize) -> When {
        let ends = When::Ends { program: Program::default() };
        [When::Once { day: 1, minute: 2 }, ends, When::Files { path: "c:\\a".into(), pattern: String::new() }, When::Version { path: "c:\\a.exe".into() }, When::Daily { minute: 5 }, When::Weekdays { minute: 5 }, When::Weekly { days: [true; 7], minute: 5 }, When::Every { hours: 3 }][kind].clone()
    }

    fn plan(until: Option<u64>) -> Hold {
        Hold::Plan { why: "The plan is used up.".into(), until }
    }

    fn way() -> Hold {
        Hold::Way { short: "Waits for its chat", why: "Its chat is at work.".into() }
    }

    #[test]
    fn what_comes_only_once_waits_for_long() {
        let (since, now) = (HOUR, 5 * HOUR);
        for kind in 0..4 {
            let at = |hold: &Hold, now: u64| wait_until(&when(kind), hold, since, now);
            // Its plan is back later, was back already, and nobody knows when.
            assert_eq!([at(&plan(Some(9 * HOUR)), now), at(&plan(Some(2 * HOUR)), now), at(&plan(None), now)], [Some(9 * HOUR + BACK), Some(now + BACK), Some(6 * HOUR)]);
            assert_eq!(at(&way(), now), Some(now + MINUTE));
            // Not for longer than a day.
            assert_eq!([at(&plan(Some(since + 24 * HOUR - BACK)), now), at(&plan(Some(since + 24 * HOUR)), now)], [Some(since + 24 * HOUR), None]);
            assert_eq!([at(&way(), since + 24 * HOUR - MINUTE), at(&way(), since + 24 * HOUR), at(&plan(None), since + 24 * HOUR)], [Some(since + 24 * HOUR), None, None]);
            // A time from nowhere is no time to wait for.
            assert_eq!(at(&plan(Some(u64::MAX)), now), None);
        }
    }

    #[test]
    fn whatever_a_run_waits_for_it_does_not_wait_for_ever() {
        let entry = |cause| Waits::new("a", HOUR, cause, 5 * HOUR);
        let last = |waits: Waits, when: When| (0..=60).find(|n| waits.too_long(&when, (5 + n) * HOUR + 1));
        // Nothing says why it waits, such as while others are at work.
        assert_eq!([last(entry(Cause::Files(vec![])), when(2)), last(entry(Cause::Clock), when(0)), last(entry(Cause::Clock), when(4))], [Some(24), Some(24), Some(1)]);
        // Whoever pressed "Run now" does not find it at work a day later.
        assert_eq!([last(entry(Cause::Hand), when(2)), last(entry(Cause::Hand), When::Night)], [Some(1); 2]);
    }

    #[test]
    fn times_stand_well_in_a_sentence() {
        assert_eq!(["14:05", "tomorrow 14:05", "28 Dec, 14:05"].map(by_clock), ["at 14:05", "tomorrow 14:05", "on 28 Dec, 14:05"]);
    }

    #[test]
    fn what_comes_again_waits_for_an_hour_and_never_for_its_plan() {
        let since = 5 * HOUR;
        for kind in 4..8 {
            let at = |hold: &Hold, now: u64| wait_until(&when(kind), hold, since, now);
            assert_eq!([at(&plan(Some(since + MINUTE)), since), at(&plan(None), since)], [None, None]);
            assert_eq!([at(&way(), since), at(&way(), since + 59 * MINUTE), at(&way(), since + HOUR)], [Some(since + MINUTE), Some(since + HOUR), None]);
        }
        assert_eq!([waited(20 * SECOND), waited(12 * MINUTE), waited(59 * MINUTE), waited(24 * HOUR - MINUTE)], ["1 minute", "12 minutes", "an hour", "24 hours"]);
    }

    #[test]
    fn what_cannot_start_yet_lets_the_others_past() {
        let entry = |job: &str, after| Waits { after, ..Waits::new(job, 0, Cause::Clock, 0) };
        let queue = [entry("held", 9), entry("works", 0), entry("next", 0)];
        assert_eq!(first(&queue, 5, &|id| id == "works"), Some(2));
        assert_eq!(first(&queue, 5, &|id| id != "held"), None);
        // Its turn comes back once it may be looked at again.
        assert_eq!((first(&queue, 9, &|_| false), first(&[], 9, &|_| false)), (Some(0), None));
    }

    #[test]
    fn what_a_run_was_for_is_used_up_once_it_begins_or_is_stopped() {
        let past = Past { today: (7, 3), later: Some(vec!["a".into()]), stamp: "old".into(), rests: Some(5), ..Default::default() };
        let (files, version) = (Cause::Files(vec!["a".into()]), Cause::Version("a.exe".into(), "new".into()));
        let begun = |cause: &Cause| {
            let mut past = past.clone();
            used_up(&mut past, cause);
            (past.later, past.stamp, past.rests, past.today)
        };
        assert_eq!(begun(&files), (None, "old".into(), None, (7, 3)));
        assert_eq!(begun(&version), (past.later.clone(), "new".into(), None, (7, 3)));
        assert_eq!(begun(&Cause::Clock), (past.later.clone(), "old".into(), None, (7, 3)));
        // One that is stopped before it began does not count, and one that comes only once is over.
        let stopped = |kind, cause: &Cause| {
            let mut job = Job { when: when(kind), past: past.clone(), ..Default::default() };
            let_go(&mut job, cause, 7, &wall);
            (job.on, job.past)
        };
        assert_eq!(stopped(2, &files), (true, Past { today: (7, 2), later: None, rests: None, ..past.clone() }));
        assert_eq!(stopped(3, &version), (true, Past { today: (7, 2), stamp: "new".into(), rests: None, ..past.clone() }));
        let over = (false, Past { off: BY_YOU.into(), ..past.clone() });
        assert_eq!([stopped(0, &Cause::Clock), stopped(1, &Cause::Ended("a".into(), None)), stopped(4, &Cause::Clock)], [over.clone(), over, (true, past.clone())]);
    }

    #[test]
    fn a_new_night_gives_a_job_its_waits_back() {
        let day = OCTOBER_24 - 14;
        let mut job = Job { nightly: true, past: Past { cut: true, ..Default::default() }, ..at_night("a") };
        // The plan is used up twice in the first night.
        begins(&mut job, day, &wall);
        assert_eq!((job.past.waits, job.past.cut), (0, false));
        (job.past.held, job.past.waits, job.past.cut) = (Some(at(day + 1, 2, 2)), 1, true);
        begins(&mut job, day, &wall);
        assert_eq!((job.past.waits, job.past.cut), (1, true));
        (job.past.held, job.past.waits) = (Some(at(day + 1, 6, 2)), 2);
        begins(&mut job, day + 1, &wall);
        assert_eq!((job.past.waits, job.past.cut), (0, false));
        // One that is on the list only once goes on where it was cut off.
        let mut once = Job { past: Past { cut: true, waits: 2, ..Default::default() }, ..at_night("b") };
        begins(&mut once, day, &wall);
        assert_eq!((once.past.waits, once.past.cut), (0, true));
    }

    #[test]
    fn a_clock_that_is_set_back_runs_nothing_twice() {
        let day = OCTOBER_24 - 14;
        let (daily, eight) = (When::Daily { minute: 480 }, at(day, 8, 0));
        let next = |last, now| upcoming(&daily, &Past { last, ..Default::default() }, now, &wall);
        assert_eq!(next(Some(eight), eight - HOUR), Some(at(day + 1, 8, 0)));
        assert_eq!(next(Some(eight), eight + HOUR), Some(at(day + 1, 8, 0)));
        // The clock was days ahead, or it never ran.
        assert_eq!([next(Some(eight + 48 * HOUR), eight - HOUR), next(None, eight - HOUR)], [Some(eight); 2]);
        let once = |off: &str| Job { on: false, when: When::Once { day, minute: 480 }, past: Past { off: off.into(), ..Default::default() }, ..Default::default() };
        assert!(comes_again(&once(PASSED), eight - HOUR, &wall) && !comes_again(&once(PASSED), eight + HOUR, &wall));
        // The person, a model that refused, or a failure switched these off.
        assert!(!comes_again(&once(""), eight - HOUR, &wall) && !comes_again(&once(BY_YOU), eight - HOUR, &wall) && !comes_again(&once("A model refused this."), eight - HOUR, &wall));
    }

    #[test]
    fn a_job_with_another_time_keeps_what_was_refused() {
        let past = Past { set: 1, failed: vec![3], queued: Some(4), off: "Why".into(), later: Some(vec![]), today: (5, 6), cut: true, last: Some(7), refused: "a".into(), shown: "b".into(), ..Default::default() };
        assert_eq!(past.anew(9), Past { set: 9, today: (5, 6), cut: true, refused: "a".into(), shown: "b".into(), ..Default::default() });
    }

    #[test]
    fn a_chief_waits_for_the_person_if_all_it_started_does() {
        assert!(all_ask(true, true, &[]) && all_ask(false, false, &[true, true]));
        // It goes on itself, or one of them does.
        assert!(!all_ask(false, true, &[true]) && !all_ask(false, false, &[true, false]) && !all_ask(false, false, &[]));
    }

    #[test]
    fn a_job_that_never_got_its_turn_was_missed() {
        let due = Due { planned: 90, late: true, missed: 1 };
        let with = |found, queued| due_with(&when(4), found, queued);
        assert_eq!(with(None, Some(5)), Some(Due { planned: 5, late: true, missed: 0 }));
        assert_eq!(with(Some(due), Some(5)), Some(Due { missed: 2, ..due }));
        assert_eq!((with(Some(due), None), with(None, None)), (Some(due), None));
        // Files and versions are found again.
        assert_eq!([due_with(&when(2), None, Some(5)), due_with(&when(3), None, Some(5))], [None, None]);
    }

    #[test]
    fn full_access_holds_for_the_words_it_was_given_to() {
        let job = Job { text: "Tidy up".into(), folder: "c:\\a".into(), mode: Mode::Full, ..Default::default() };
        assert!(barred(&job, Mode::Full, &[]).is_some() && barred(&job, Mode::Read, &[]).is_none());
        let job = Job { trusted: job.sealed(), ..job };
        assert_eq!(barred(&job, Mode::Full, &[]), None);
        let others = [Job { text: "Tidy up!".into(), ..job.clone() }, Job { folder: "c:\\b".into(), ..job.clone() }, Job { chat: "x".into(), ..job.clone() }, Job { model: "a/b".into(), ..job.clone() }, Job { swarm: Some(4), ..job.clone() }];
        assert!(others.iter().all(|j| barred(j, Mode::Full, &[]).is_some()));
        // Its name and its time are no reason to ask again.
        assert_eq!(barred(&Job { name: "x".into(), when: When::Night, ..job }, Mode::Full, &[]), None);
        assert!(from_phone(Mode::Full, false).is_err() && from_phone(Mode::Full, true).is_ok() && from_phone(Mode::Ask, false).is_ok());
    }

    #[test]
    fn nothing_costs_money_or_asks_a_refused_thing_again_by_itself() {
        let job = Job { text: "a".into(), ..Default::default() };
        let (y, z) = ("x/y".to_string(), "x/z".to_string());
        let paid = |job: &Job, models: &[&String]| barred(job, Mode::Read, &models.iter().map(|m| m.to_string()).collect::<Vec<_>>());
        assert!(paid(&job, &[&y]).unwrap().starts_with("y is paid by use"));
        // A yes is for the models it was given to. Another one of a route or a swarm is asked for by its name.
        let allowed = Job { paid: vec![y.clone()], ..job.clone() };
        assert_eq!(paid(&allowed, &[&y]), None);
        assert!(paid(&allowed, &[&z]).unwrap().starts_with("z is") && paid(&allowed, &[&y, &z]).unwrap().starts_with("z is"));
        // The same for each message of its swarm, whatever the person changed in the job since it began.
        assert_eq!((unpaid(&Job { mode: Mode::Full, ..allowed.clone() }, &[y.clone()]), unpaid(&allowed, &[z.clone()]).is_some()), (None, true));
        let refused = Job { past: Past { refused: "a".into(), ..Default::default() }, paid: vec![y], ..job };
        assert!(barred(&refused, Mode::Read, &[]).is_some());
        // Another model does not get it either.
        assert!(barred(&Job { model: z, ..refused.clone() }, Mode::Read, &[]).is_some());
        assert_eq!(barred(&Job { text: "b".into(), ..refused }, Mode::Read, &[]), None);
    }

    #[test]
    fn a_job_goes_where_its_folder_went() {
        let mut job = Job { folder: "D:\\work".into(), text: "Look".into(), when: When::Files { path: "D:\\work\\in".into(), pattern: "*.txt".into() }, ..Default::default() };
        job.trusted = job.sealed();
        assert!(!job.moved("D:\\wor", "E:\\other") && job.folder == "D:\\work");
        assert!(job.moved("D:\\work", "E:\\other"));
        assert_eq!((job.folder.as_str(), &job.when), ("E:\\other", &When::Files { path: "E:\\other\\in".into(), pattern: "*.txt".into() }));
        // The yes to full access was for the old place. What only reads or asks goes on.
        assert!(barred(&job, Mode::Full, &[]).is_some() && barred(&job, Mode::Read, &[]).is_none());
        let mut other = Job { folder: "D:\\work\\part".into(), ..Default::default() };
        assert!(other.moved("D:\\work", "E:\\other") && other.folder == "E:\\other\\part");
    }

    #[test]
    fn an_old_yes_to_pay_holds_for_the_model_it_was_given_to() {
        let read = |text: &str| {
            let mut job: Job = serde_json::from_str(text).unwrap();
            job.allow_as_before();
            // It is written down in the new way only.
            assert!(!job.pays && !serde_json::to_string(&job).unwrap().contains("pays"));
            job.paid
        };
        assert_eq!(read(r#"{"pays":true,"model":"x/y"}"#), ["x/y"]);
        // Nobody knows which one was meant here.
        for unknown in [r#"{"pays":true}"#, r#"{"pays":true,"model":"route:a/b"}"#, r#"{"pays":true,"model":"x/y","swarm":4}"#, r#"{"pays":true,"model":"x/y","chat":"c"}"#, r#"{"model":"x/y"}"#] {
            assert!(read(unknown).is_empty(), "{unknown}");
        }
        assert_eq!(read(r#"{"paid":["x/z"],"model":"x/y"}"#), ["x/z"]);
    }

    #[test]
    fn only_the_two_words_mean_that_nothing_is_new() {
        assert!(["NOTHING NEW", " **Nothing new.**\n", "nothing new"].iter().all(|t| nothing_new(t)));
        assert!(!["", "NOTHING", "Nothing new, but the build is red.", "NOTHING NEW NEW"].iter().any(|t| nothing_new(t)));
    }

    #[test]
    fn times_are_read_as_people_write_them() {
        assert_eq!(["8", " 08:05", "8.5", "0805", "805", "23:59", "0"].map(minute), [Some(480), Some(485), Some(485), Some(485), Some(485), Some(1439), Some(0)]);
        assert_eq!(["", "24", "8:60", "8:", "a", "+8", "8:05:00", "123456", "é1"].map(minute), [None; 9]);
        assert_eq!(time(485), "08:05");
    }

    #[test]
    fn it_says_when() {
        let days = [true, false, true, false, false, false, false];
        assert_eq!(said(&When::Weekly { days, minute: 480 }, 0), "Mon, Wed, 08:00");
        assert_eq!([said(&When::Every { hours: 1 }, 0), said(&When::Every { hours: 4 }, 0)], ["Every hour", "Every 4 hours"]);
        assert_eq!(said(&When::Files { path: "c:\\work\\app".into(), pattern: " *.log ".into() }, 0), "When *.log changes in app");
        assert_eq!(said(&When::Version { path: "c:\\work\\app.exe".into() }, 0), "When app.exe gets a new version");
    }

    #[test]
    fn a_job_does_not_take_somebody_elses_skill() {
        let of = |id: &str, from: &str| vec![id.to_string(), from.to_string()];
        let meant = of("a1", "kit/desk");
        // It was added again, or its repository has another name now.
        assert!([of("a1", "kit/desk"), of("b2", "kit/desk"), of("a1", "new/desk"), vec![]].iter().all(|now| !other_skill(Some(&meant), now)));
        assert!(other_skill(Some(&meant), &of("c3", "ben/draft")));
        // There was none when it was saved, or an older Luma saved it.
        assert!(other_skill(Some(&vec![]), &meant) && !other_skill(None, &meant));
    }

    #[test]
    fn a_job_comes_back_from_its_file() {
        let job = Job { id: "a".into(), when: When::Weekly { days: [true; 7], minute: 5 }, swarm: Some(4), ..Default::default() };
        let text = serde_json::to_string(&job).unwrap();
        assert_eq!(serde_json::from_str::<Job>(&text).unwrap(), job);
        // One from an older Luma lacks what came later, and still only reads.
        let old: Job = serde_json::from_str(r#"{"id":"a","when":{"kind":"night"}}"#).unwrap();
        assert_eq!((old.mode, old.minutes, old.percent, old.paid), (Mode::Read, 60, 80, vec![]));
    }
}
