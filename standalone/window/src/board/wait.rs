//! A swarm that waits: what for, how it goes on, and what becomes of a part that failed or that a model refused.
//! `squad.rs` decides, this shows it. Chats whose plan is used up ask here when it is back.

use super::{Board, first_line, place, plan};
use crate::chief::PLAN;
use super::draft::Sheet;
use crate::dialog::{body, foot};
use crate::features::{BARE, Event, Feature};
use crate::folders;
use crate::hub::{Quota, Snapshot, by_use, same_maker};
use crate::keep::Kept;
use crate::look::*;
use crate::notice::News;
use crate::providers::own_words;
use crate::settings::entry_more;
use crate::squad::{Cut, Member, Pause, Phase, Squad, State, Why, next_try};
use crate::swarm::{here, moment};
use crate::usage::is_about;
use crate::{Page, Luma};
use gpui_kit::component::{Disableable as _, WindowExt as _};
use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::component::input::{Textarea, TextareaState};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::notification::Notification;
use gpui_kit::prelude::*;
use gpui_kit::*;
use serde::{Deserialize, Serialize};

pub const FEATURE: Feature = Feature {
    id: "survive",
    beat: Some(|this, window, cx| {
        this.wake_squads(window, cx);
        this.wake_chats(window, cx);
    }),
    news: Some(|this, event, window, cx| {
        if let Event::Refused { chat, turn, whole, .. } = event {
            this.part_was_refused(chat, *turn, *whole, window, cx);
        }
    }),
    over_box: Some(Luma::interrupted_line),
    loses: Some(|this, _| {
        let swarm = this.board.all.iter().any(|s| s.pause.as_ref().is_some_and(|p| p.next.is_some() || s.by_itself));
        let what = if swarm { "A swarm" } else { "A chat" };
        (swarm || !this.board.wait.chats.is_empty()).then(|| format!("{what} is set to go on by itself later. It cannot while Luma is closed."))
    }),
    settings: &[(crate::settings::Part::Agents, Luma::keep_for_me)],
    dialog: Some((Luma::own_form, |this| this.board.wait.writing = None)),
    ..BARE
};

/// How much of each plan a swarm leaves alone, in percent.
const KEEP: [(u8, &str); 4] = [(0, "Nothing"), (10, "10 %"), (20, "20 %"), (40, "40 %")];
/// A window of a plan that is this full counts as used up.
pub const FULL: f32 = 99.;

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Keep {
    percent: u8,
}

/// What this remembers.
pub struct Wait {
    keep: Kept<Keep>,
    /// The chats that go on by themselves once their plan is back.
    pub chats: Vec<Again>,
    /// The swarms that waited when Luma started, until the person has seen to them.
    pub(super) found: Vec<String>,
    /// The part whose result the person writes: the swarm and who.
    writing: Option<(String, usize)>,
    words: Entity<TextareaState>,
    sheet: Sheet,
}

/// A chat that waits for its plan.
pub struct Again {
    pub chat: String,
    /// Whose plan that is. With another model the chat does not go on by itself.
    pub model: String,
    /// In milliseconds since 1970. None while it is trying.
    pub at: Option<u64>,
    /// How often it went on by itself.
    pub waits: u8,
}

impl Wait {
    pub fn new(all: &[Squad], window: &mut Window, cx: &mut Context<Luma>) -> Self {
        let found = all.iter().filter(|s| s.phase == Phase::Paused).map(|s| s.id.clone()).collect();
        let words = cx.new(|cx| TextareaState::new(window, cx).placeholder("What is there now, in which files, and what the others must know.").auto_grow(6, 14));
        Self { keep: Kept::load("swarm"), chats: vec![], found, writing: None, words, sheet: Sheet::default() }
    }

    pub(super) fn typed(&self, cx: &App, there: impl Fn(&str) -> bool) -> bool {
        self.sheet.typed(&self.words.read(cx).value(), there)
    }
}

/// Something that can be done about it. The window and a phone show the same ones.
pub struct Way {
    /// What a phone and the buttons call it.
    pub what: &'static str,
    pub name: String,
    pub main: bool,
    pub off: bool,
}

impl Way {
    fn new(what: &'static str, name: impl Into<String>, main: bool) -> Self {
        Self { what, name: name.into(), main, off: false }
    }
}

/// What a swarm that waits says, and what can be done about it.
pub struct Bar {
    pub text: String,
    pub note: String,
    pub ways: Vec<Way>,
}

/// Whether a swarm that waits needs the person to go on.
pub fn needs_you(s: &Squad) -> bool {
    s.pause.as_ref().is_some_and(|p| p.why != Why::Asked && p.next.is_none())
}

/// Whether an account may be paid by use (`Snapshot::may_cost`).
pub fn by_key(s: &Snapshot, provider: &str) -> bool {
    s.may_cost(provider)
}

/// Whether one account or its model may step in for another. Two plans of one maker may not: that would only get round its limit.
pub fn may_follow(from: &str, to: &str) -> bool {
    let (from, to) = (provider(from), provider(to));
    from == to || !same_maker(from, to) || by_use(from) || by_use(to)
}

fn provider(model: &str) -> &str {
    model.split('/').next().unwrap_or_default()
}

fn short(model: &str) -> &str {
    model.rsplit('/').next().unwrap_or(model)
}

/// What people call the one who sells it.
pub fn seller(s: &Snapshot, model: &str) -> String {
    let id = provider(model);
    let names = s.omp.quota_providers.iter().filter(|p| p.provider == id).map(|p| &p.display_name).chain(s.providers.get(id).map(|p| &p.display_name));
    own_words(id, names.into_iter().find(|n| !n.is_empty()).map_or(id, |n| n), "").0.to_string()
}

/// How much of a plan a swarm leaves alone: what the person keeps of it, and what a chief leaves them in any case.
fn kept_for(own: u8, by_chief: bool) -> u8 {
    own.max(if by_chief { 100 - PLAN as u8 } else { 0 })
}

/// Whether a model's plan is used to this part of it, in percent, on every account it has, and when the first of them
/// starts over. Not knowing counts as no. All times are in milliseconds since 1970.
pub fn full(quotas: &[Quota], model: &str, most: f32, now: u64) -> Option<Option<u64>> {
    let counts = |q: &&Quota| q.provider == provider(model) && is_about(q, Some(short(model)));
    let mut accounts: Vec<(&Option<String>, bool, Option<u64>)> = vec![];
    for q in quotas.iter().filter(counts) {
        let at = q.resets_at.as_deref().and_then(moment).map(|s| s * 1000);
        // The figures can be older than the window's new start.
        let over = q.used_pct >= most && at.is_none_or(|at| at > now);
        let i = accounts.iter().position(|a| a.0 == &q.email).unwrap_or_else(|| {
            accounts.push((&q.email, false, None));
            accounts.len() - 1
        });
        if over {
            // It is only back once each full window started over.
            (accounts[i].1, accounts[i].2) = (true, accounts[i].2.max(at));
        }
    }
    (!accounts.is_empty() && accounts.iter().all(|a| a.1)).then(|| accounts.iter().filter_map(|a| a.2).min())
}

/// In how many seconds a limit ends, by the words of who set it: "Your limit will reset in 2h 5m", "Try again in ~158 min".
pub fn back_in(text: &str) -> Option<u64> {
    let text = text.to_lowercase();
    let after = |word: &str| text.match_indices(word).map(|(at, _)| at + word.len()).collect::<Vec<_>>();
    let places = ["reset", "again", "retry", "available"].iter().flat_map(|w| after(w));
    places.filter_map(|at| {
        // The number stands right behind it.
        let rest = text[at..].trim_start_matches(|c: char| c.is_alphabetic());
        let rest = rest.trim_start().strip_prefix("in ").or_else(|| rest.trim_start().strip_prefix("after "))?;
        let mut all = 0.;
        let mut rest = rest.trim_start_matches(['~', ' ']).trim_start_matches("about ");
        loop {
            let digits = rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_digit() || c == '.').len();
            let Ok(n) = rest[..digits].trim_end_matches('.').parse::<f64>() else { break };
            rest = rest[digits..].trim_start();
            let unit = &rest[..rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_alphabetic()).len()];
            all += n * match unit {
                "d" | "day" | "days" => 86_400.,
                "h" | "hr" | "hrs" | "hour" | "hours" => 3_600.,
                "m" | "min" | "mins" | "minute" | "minutes" => 60.,
                "s" | "sec" | "secs" | "second" | "seconds" => 1.,
                _ => break,
            };
            rest = rest[unit.len()..].trim_start_matches([',', ' ']).trim_start_matches("and ");
        }
        (all >= 1. && all < 400. * 86_400.).then_some(all as u64)
    }).next()
}

/// A time in milliseconds since 1970 as `swarm::here` reads it.
pub fn written(ms: u64) -> String {
    let (days, rest) = (ms / 86_400_000, ms / 1000 % 86_400);
    // Counted from March, so that the leap day is the last of its year.
    let z = days + 719_468;
    let (era, of_era) = (z / 146_097, z % 146_097);
    let year = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
    let day = of_era - (365 * year + year / 4 - year / 100);
    let month = (5 * day + 2) / 153;
    let (d, m) = (day - (153 * month + 2) / 5 + 1, if month < 10 { month + 3 } else { month - 9 });
    format!("{:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z", era * 400 + year + u64::from(m <= 2), rest / 3600, rest / 60 % 60, rest % 60)
}

/// The time of day here, with the day if it is another one.
pub fn clock(at: u64, now: u64) -> String {
    let parts = |ms: u64| here(&written(ms)).unwrap_or_default();
    let ([year, month, day, hour, minute, _], [y, m, d, ..], next) = (parts(at), parts(now), parts(now + 86_400_000));
    let time = format!("{hour:02}:{minute:02}");
    match [year, month, day] {
        then if then == [y, m, d] => time,
        then if then == next[..3] => format!("tomorrow {time}"),
        _ => {
            let name = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"][(month as usize).clamp(1, 12) - 1];
            format!("{day} {name}, {time}")
        }
    }
}

/// How far it is, such as "9 of 14 done".
pub fn far(s: &Squad) -> String {
    match s.stage() {
        _ if s.agents.is_empty() => "no parts yet".into(),
        Phase::Finishing => "all parts ended".into(),
        _ => format!("{} of {} done", s.agents.iter().filter(|a| a.state == State::Done).count(), s.agents.len()),
    }
}

/// What a member that is held back waits for. Its own words come first in `member_run`.
pub fn held(s: &Squad, m: &Member) -> Option<&'static str> {
    match s.phase {
        _ if s.waits_for().iter().any(|o| o.model == m.model) => Some("Waits until its plan is back"),
        Phase::Working if m.cut == Some(Cut::Ended) => Some("OMP ended. It begins again"),
        Phase::Paused if s.shows_plan() => Some("Waits until you start it"),
        Phase::Paused if m.cut == Some(Cut::Closed) => Some("Was interrupted"),
        Phase::Paused => Some("Waits until the swarm goes on"),
        _ => None,
    }
}

pub fn list(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [first @ .., last] => format!("{} and {last}", first.join(", ")),
    }
}

impl Board {
    /// The newest swarm that waits since before the start, those of this folder first.
    fn interrupted(&self, project: Option<&String>) -> Option<&Squad> {
        let found = || self.all.iter().filter(|s| s.phase == Phase::Paused && self.wait.found.contains(&s.id));
        found().find(|s| Some(&s.project) == project).or_else(|| found().next())
    }

    /// Whether another swarm is at work in the folder of this one.
    fn beside(&self, s: &Squad) -> bool {
        self.all.iter().any(|o| o.id != s.id && o.at_work() && crate::undo::overlap(o.place(), s.place()))
    }
}

impl Luma {
    /// How much of each plan this swarm leaves alone, in percent.
    fn keeps(&self, s: &Squad) -> u8 {
        kept_for(self.board.wait.keep.now.percent, self.chief_started(&s.id))
    }

    /// The models of a swarm that have only the part left which the person keeps.
    pub fn kept_models(&self, s: &Squad) -> Vec<crate::squad::Out> {
        let keep = self.keeps(s);
        if keep == 0 {
            return vec![];
        }
        let ways = self.ready_ways();
        // Also those that could take over, or nobody would know that only the kept part is left of them.
        let next = ways.iter().filter(|w| s.members().any(|m| m.route == w.id)).flat_map(|w| [Some(w.model.as_str()), w.spare.as_deref(), w.other.as_ref().map(|o| o.0.as_str())]).flatten();
        let mut models: Vec<&str> = s.members().map(|m| m.model.as_str()).chain(next).collect();
        models.sort_unstable();
        models.dedup();
        let kept = |model: &str| full(&self.state.snapshot.omp.quotas, model, 100. - f32::from(keep), super::now()).map(|until| crate::squad::Out { model: model.into(), until });
        models.into_iter().filter_map(kept).collect()
    }

    /// When a model that is used up is back, if the plan's own figures say so.
    pub fn back_at(&self, model: &str) -> Option<u64> {
        full(&self.state.snapshot.omp.quotas, model, FULL, super::now()).flatten()
    }

    /// What it waits for.
    fn wait_text(&self, s: &Squad, p: &Pause) -> String {
        match p.why {
            Why::Closed => match p.before {
                Phase::Planning => "Interrupted while the lead was planning. Go on?".into(),
                Phase::Finishing => "Interrupted while the lead was joining the parts. Go on?".into(),
                _ => format!("Interrupted, {}. Go on?", far(s)),
            },
            Why::Asked => match s.working() {
                0 => format!("Paused, {}.", far(s)),
                left => format!("Paused, {}. {left} {} still at work and may finish.", far(s), if left == 1 { "is" } else { "are" }),
            },
            Why::Plan => plan::ready(s),
            Why::Refused => {
                let parts: Vec<_> = s.agents.iter().filter(|a| a.undecided()).map(|a| format!("\u{201c}{}\u{201d}", a.title)).collect();
                let (which, cards) = if parts.len() == 1 { (format!("{} was", parts[0]), "its card") } else { (format!("{} were", list(&parts)), "their cards") };
                format!("{which} refused. Say on {cards} how the swarm goes on.")
            }
            Why::Limit => {
                let mut names: Vec<String> = s.waits_for().iter().map(|o| seller(&self.state.snapshot, &o.model)).collect();
                names.sort();
                names.dedup();
                let (now, spares) = (super::now(), s.spares_a_plan());
                let until = p.until.filter(|at| *at > now);
                let (who, are) = (list(&names), if names.len() > 1 { "are" } else { "is" });
                let mut text = match (p.until, until) {
                    _ if spares => format!("What is left of {who} is the part you keep for yourself{}.", until.map_or(String::new(), |at| format!(", until {}", clock(at, now)))),
                    (_, Some(at)) => format!("{who} {are} used up until {}.", clock(at, now)),
                    (Some(_), None) => format!("{who} should be back now."),
                    (None, None) => format!("{who} {are} used up. When that ends is not known."),
                };
                if let Some(at) = p.next {
                    text += &format!(" The swarm goes on by itself at {}, if Luma is open and the PC is awake.", clock(at, now));
                } else if s.by_itself && p.until.is_none() {
                    text += " The swarm goes on by itself once that is known, if Luma is open.";
                }
                text
            }
        }
    }

    /// Whether a swarm waits for the person, and what for. Nothing for one that they paused or put off themselves.
    pub fn waits(&self, s: &Squad) -> Option<(bool, String)> {
        let p = s.pause.as_ref().filter(|_| s.phase == Phase::Paused)?;
        let put_off = p.why == Why::Asked || p.why == Why::Closed && !self.board.wait.found.contains(&s.id);
        (!put_off).then(|| (needs_you(s), self.wait_text(s, p)))
    }

    /// What a swarm that waits says. The window and a phone show the same.
    pub fn wait_bar(&self, s: &Squad) -> Option<Bar> {
        let p = s.pause.as_ref().filter(|_| s.phase == Phase::Paused)?;
        let stop = Way::new("stop", "End it", false);
        let mut go = Way::new("go", "Go on", true);
        let note = if !folders::there(s.place()) {
            go.off = true;
            "Its folder is gone."
        } else if self.board.beside(s) {
            "Another swarm is at work in this folder now."
        } else {
            ""
        };
        let text = self.wait_text(s, p);
        let mut bar = match p.why {
            Why::Closed => {
                let note = if note.is_empty() { "Luma was closed. Parts that were under way begin again, and look first at what is already there." } else { note };
                Bar { text, note: note.into(), ways: vec![go, stop] }
            }
            Why::Asked => Bar { text, note: note.into(), ways: vec![go, stop] },
            Why::Plan => {
                let note = plan::under(s, note, go.off);
                go.name = format!("Start {}", plan::agents(s.agents.len()));
                go.off |= !plan::missing(s).is_empty();
                Bar { text, note, ways: vec![go, Way::new("plan", "Plan again, but\u{2026}", false), stop] }
            }
            Why::Refused => Bar { text, note: note.into(), ways: vec![stop] },
            Why::Limit => {
                let (now, spares) = (super::now(), s.spares_a_plan());
                let until = p.until.filter(|at| *at > now);
                let itself = until.is_some() && p.next.is_none() && next_try(now, p.until, s.waits).is_some();
                go.main = !itself && p.next.is_none() && (until.is_none() || spares);
                go.name = if spares { "Use it anyway" } else { "Try now" }.into();
                let mut ways = vec![];
                if itself {
                    ways.push(Way::new("then", "Go on by itself then", true));
                }
                ways.push(go);
                let (others, off) = (s.others(&self.ready_ways()), !note.is_empty() && note.starts_with("Its folder"));
                if let Some((_, first, _)) = others.first() {
                    let paid = if others.iter().any(|o| o.2) { " (API key)" } else { "" };
                    let kept = if others.iter().any(|o| s.only_kept(&o.1)) { " (the part you keep)" } else { "" };
                    let which = if others.iter().all(|o| o.1 == *first) { short(first).to_string() } else { "the routes' other models".into() };
                    ways.push(Way { off, ..Way::new("other", format!("Use {which} now{kept}{paid}"), false) });
                }
                if p.next.is_some() || s.by_itself {
                    ways.push(Way::new("stay", "Do not go on by itself", false));
                }
                ways.push(stop);
                Bar { text, note: note.into(), ways }
            }
        };
        if s.plans_again() {
            bar.ways.insert(bar.ways.len() - 1, Way::new("old", "Keep the old plan", false));
        }
        Some(bar)
    }

    /// Does one of those.
    pub fn go_way(&mut self, id: &str, what: &str, window: &mut Window, cx: &mut Context<Self>) -> Result<(), String> {
        let ways = self.ready_ways();
        let s = self.board.all.iter_mut().find(|s| s.id == id).ok_or("This swarm is no longer in the list.")?;
        if matches!(what, "go" | "other") && !folders::there(s.place()) {
            return Err("Its folder is gone.".into());
        }
        match (what, s.phase) {
            ("stop", _) if !s.over() => {
                self.drop_notice(id, cx);
                self.end_squad(id, window, cx);
                return Ok(());
            }
            ("old", _) if s.plans_again() => {
                self.drop_notice(id, cx);
                self.stop_squad(id, window, cx);
                return Ok(());
            }
            ("pause", _) if s.active() => s.pause(Why::Asked),
            ("go", Phase::Paused) if s.shows_plan() => s.start_plan(&ways)?,
            ("go", Phase::Paused) => {
                if s.pause.as_ref().is_some_and(|p| p.why == Why::Limit) && s.spares_a_plan() {
                    s.free_kept();
                }
                s.resume();
            }
            ("other", Phase::Paused) => s.use_others(&ways),
            ("then", Phase::Paused) => {
                if !s.wait_by_itself(super::now()) {
                    return Err("It cannot wait by itself for this.".into());
                }
            }
            ("stay", Phase::Paused) => s.stay(),
            _ => return Err("The swarm has moved on meanwhile.".into()),
        }
        if what == "other" {
            self.jobs_picked(id);
        }
        self.drop_notice(id, cx);
        self.go_on(id, window, cx);
        Ok(())
    }

    /// What can be done about a part that failed or was refused.
    pub fn part_ways(&self, s: &Squad, who: usize) -> Vec<Way> {
        if s.can_settle(who) {
            // Once all is done there is nothing left to go on without it.
            let leave = (s.phase != Phase::Done || s.behind(who) > 0).then(|| Way::new("leave", "Leave it out", false));
            leave.into_iter().chain([Way::new("write", "Write this part yourself", false)]).collect()
        } else if s.can_again(who) {
            vec![Way::new("again", "Try again", false)]
        } else {
            vec![]
        }
    }

    /// The models a part can be tried with instead of the one it had, and whether each is paid by use. The routes use
    /// them, and none is another plan of the same maker.
    pub fn part_models(&self, now: &str) -> Vec<(String, bool)> {
        let s = &self.state.snapshot;
        let mut all: Vec<(String, bool)> = vec![];
        for step in s.categories.values().flat_map(|r| &r.resolved.chain).filter(|c| c.ready && s.has(&c.provider, &c.model)) {
            let model = format!("{}/{}", step.provider, step.model);
            if model != now && may_follow(now, &step.provider) && !all.iter().any(|a| a.0 == model) {
                all.push((model, by_key(s, &step.provider)));
            }
        }
        // What costs extra comes last.
        all.sort_by_key(|a| a.1);
        all
    }

    /// Does something about such a part. `with` is a model to try, or what the person wrote.
    pub fn part_way(&mut self, id: &str, who: usize, what: &str, with: Option<String>, window: &mut Window, cx: &mut Context<Self>) -> Result<(), String> {
        const LATE: &str = "The swarm has moved on meanwhile.";
        let had = self.board.find(id).and_then(|s| s.member(who)).map_or("", |m| &m.model);
        if what == "again" && with.as_ref().is_some_and(|with| !self.part_models(had).iter().any(|m| m.0 == *with)) {
            return Err("This model cannot be used for it any more.".into());
        }
        let ways = self.ready_ways();
        let s = self.board.all.iter_mut().find(|s| s.id == id).ok_or("This swarm is no longer in the list.")?;
        if !folders::there(s.place()) {
            return Err("Its folder is gone.".into());
        }
        let picked = what == "again" && with.is_some();
        let model = with.clone().filter(|_| what == "again").unwrap_or_else(|| s.member(who).map(|m| m.model.clone()).unwrap_or_default());
        let done = match what {
            "again" => s.again(who, with, &ways),
            "leave" => s.settle(who, None),
            "write" => match with.map(|t| t.trim().to_string()).filter(|t| !t.is_empty()) {
                Some(text) => s.settle(who, Some(text)),
                None => return Err("Write down what this part came to first.".into()),
            },
            _ => false,
        };
        if !done {
            return Err(LATE.into());
        }
        if what == "again" {
            self.spent_forget(&model);
        }
        if picked {
            self.jobs_picked(id);
        }
        self.go_on(id, window, cx);
        Ok(())
    }

    fn part_was_refused(&mut self, chat: &str, turn: u64, whole: bool, window: &mut Window, cx: &mut Context<Self>) {
        let place = self.chats.iter().find(|c| c.known.id == chat).and_then(|c| place(&c.known.swarm)).map(|(id, _)| id.to_string());
        if let Some(id) = place {
            self.part_judged(id, |s| s.was_refused(chat, turn, whole), window, cx);
        }
    }

    /// The person says that this answer was no refusal, although the history took its words for one. `of` is the place in
    /// a swarm, as the history knows its chats.
    pub fn part_not_refused(&mut self, of: &str, turn: u64, window: &mut Window, cx: &mut Context<Self>) {
        let chat = place(of).and_then(|(id, who)| Some((id.to_string(), self.board.find(id)?.member(who)?.chat.clone())));
        if let Some((id, chat)) = chat {
            self.part_judged(id, |s| s.not_refused(&chat, turn), window, cx);
        }
    }

    /// Takes in what became known about an answer. `found` does that, and says whether it changes anything.
    fn part_judged(&mut self, id: String, found: impl FnOnce(&mut Squad) -> bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(s) = self.board.all.iter_mut().find(|s| s.id == id) else { return };
        let (over, shown) = (s.over(), s.shows_plan());
        if !found(s) {
            return;
        }
        let shows = s.shows_plan() && !shown;
        if !over {
            self.go_on(&id, window, cx);
            if shows {
                self.tell_wait(&id, window, cx);
            }
            return;
        }
        // How it ended was told already.
        self.keep_squad(&id, window, cx);
        self.happened(Event::Swarm { swarm: &id }, window, cx);
        self.mix_squads();
        cx.notify();
    }

    /// Swarms that go on by themselves do so now, if their time has come. The clock decides, so sleep does not matter.
    fn wake_squads(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = super::now();
        let (mut due, mut set) = (vec![], vec![]);
        let waiting: Vec<(String, Vec<String>)> = self.board.all.iter().filter(|s| s.pause.as_ref().is_some_and(|p| p.why == Why::Limit)).map(|s| (s.id.clone(), s.waits_for().iter().map(|o| o.model.clone()).collect())).collect();
        for (id, models) in waiting {
            let known = models.iter().filter_map(|m| self.back_at(m)).min();
            let Some(s) = self.board.all.iter_mut().find(|s| s.id == id) else { continue };
            let Some(p) = &mut s.pause else { continue };
            if p.until.is_none() && known.is_some() {
                // The plan's figures often come a little later than its refusal to go on.
                p.until = known;
                cx.notify();
                if s.by_itself {
                    s.wait_by_itself(now);
                    set.push(id.clone());
                }
            }
            let Some(p) = &s.pause else { continue };
            if p.next.is_some_and(|at| at <= now) && !folders::awaited(s.place()) && folders::there(s.place()) {
                s.resume_by_itself();
                due.push(id);
            }
        }
        for id in set {
            self.keep_squad(&id, window, cx);
        }
        for id in due {
            self.go_on(&id, window, cx);
        }
    }

    /// Says that a swarm waits now, unless it is on screen or goes on by itself.
    pub(super) fn tell_wait(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(s) = self.board.find(id).filter(|s| needs_you(s)) else { return };
        let (goal, text): (String, _) = (first_line(&s.goal).chars().take(80).collect(), self.waits(s).map_or(String::new(), |w| w.1));
        self.tell_windows(id, &goal, News::Asks, window.is_window_active(), cx);
        self.ring(format!("team/{id}"), "", &goal, News::Asks, window, cx);
        // On the page "Needs you" it stands at the top already, and the notice would lie over it.
        if self.page != crate::work::PAGE && (self.page != Page::Swarm || self.board.shown.as_deref() != Some(id)) {
            window.push_notification(Notification::warning(format!("A swarm waits: {goal}\n{text}")), cx);
        }
    }

    /// One of the buttons for a swarm that waits.
    fn way_button(&self, id: &str, way: Way, cx: &mut Context<Self>) -> AnyElement {
        let (id, what) = (id.to_string(), way.what);
        let b = button(SharedString::from(format!("swarm-{what}")), way.name).disabled(way.off);
        if way.main { b.primary() } else { b.outline() }
            .on_click(cx.listener(move |this, click: &ClickEvent, window, cx| {
                cx.stop_propagation();
                // After the first click another button may stand in the same place.
                if click.click_count() > 1 {
                    return;
                }
                if what == "plan" {
                    return this.ask_plan_again(&id, window, cx);
                }
                if what == "stop" {
                    let id = id.clone();
                    return this.confirm("End this swarm?", "It cannot go on after that. What it did so far stays as it is.", "End it", move |this, window, cx| {
                        if let Err(why) = this.go_way(&id, "stop", window, cx) {
                            this.fail(why, window, cx);
                        }
                    }, cx);
                }
                match this.go_way(&id, what, window, cx) {
                    Ok(()) if this.page != Page::Swarm => this.show_squad(Some(id.clone()), window, cx),
                    Ok(()) => {}
                    Err(why) => this.fail(why, window, cx),
                }
            }))
            .into_any_element()
    }

    /// The bar on the board of a swarm that waits.
    pub(super) fn wait_view(&self, s: &Squad, cx: &mut Context<Self>) -> Option<Div> {
        let bar = self.wait_bar(s)?;
        let mut ways: Vec<_> = bar.ways.into_iter().map(|w| self.way_button(&s.id, w, cx)).collect();
        if let Some(add) = self.add_button(s, cx) {
            ways.insert(ways.len() - 1, add);
        }
        let words = col().gap(px(3.)).child(row().items_start().gap_2().child(div().pt(px(6.)).child(dot(if needs_you(s) { WAIT } else { EDGE }))).child(div().flex_1().min_w_0().font_weight(FontWeight::MEDIUM).child(bar.text)));
        let words = words.children((!bar.note.is_empty()).then(|| say(bar.note).pl(px(15.)))).children(self.plan_line(s).map(|d| d.pl(px(15.)).pt(px(3.))));
        let back = self.put_back_line(s, cx).map(|d| d.pl(px(15.)));
        Some(panel().max_w(super::WIDTH).p(px(14.)).child(col().gap(px(12.)).child(words).child(row().flex_wrap().gap_2().pl(px(15.)).children(ways)).children(back)))
    }

    /// Whether what is kept of a plan can be kept at all.
    pub(super) fn unknown_plans(&self, s: &Squad) -> Option<Div> {
        if self.keeps(s) == 0 || s.over() {
            return None;
        }
        let snapshot = &self.state.snapshot;
        let silent = |m: &&Member| !m.model.is_empty() && !by_key(snapshot, provider(&m.model)) && !snapshot.omp.quotas.iter().any(|q| q.provider == provider(&m.model));
        let mut names: Vec<String> = s.members().filter(silent).map(|m| seller(snapshot, &m.model)).collect();
        names.sort();
        names.dedup();
        (!names.is_empty()).then(|| say(format!("How much is left of {} is not known, so nothing is kept of it for you.", list(&names))))
    }

    /// The buttons for a part that failed or was refused, and for a lead that did.
    pub(super) fn part_buttons(&self, s: &Squad, who: usize, cx: &mut Context<Self>) -> Option<Div> {
        let ways = self.part_ways(s, who);
        let m = s.member(who).filter(|_| !ways.is_empty())?;
        let again = ways.iter().any(|w| w.what == "again");
        let buttons = ways.into_iter().map(|way| {
            let (id, what) = (s.id.clone(), way.what);
            button(SharedString::from(format!("{what}-{who}")), way.name).outline().on_click(cx.listener(move |this, click: &ClickEvent, window, cx| {
                // The card under it would open its chat.
                cx.stop_propagation();
                if click.click_count() > 1 {
                    return;
                }
                if what == "write" {
                    this.board.wait.writing = Some((id.clone(), who));
                    let w = &mut this.board.wait;
                    let text = w.sheet.open(&w.words.read(cx).value(), (id.clone(), Some(who), false), "");
                    return w.words.update(cx, |words, cx| {
                        words.set_value(text, window, cx);
                        words.focus(window, cx);
                    });
                }
                if let Err(why) = this.part_way(&id, who, what, None, window, cx) {
                    this.fail(why, window, cx);
                }
            })).into_any_element()
        });
        let mut buttons: Vec<_> = buttons.collect();
        let models = if again { self.part_models(&m.model) } else { vec![] };
        if !models.is_empty() {
            let (view, id) = (cx.entity(), s.id.clone());
            let menu = move |menu: PopupMenu, _: &mut Window, _: &mut Context<PopupMenu>| {
                models.iter().fold(menu.scrollable(true).max_h(px(320.)), |menu, (model, paid)| {
                    let (view, id, model) = (view.clone(), id.clone(), model.clone());
                    menu.item(PopupMenuItem::new(crate::cyber::with(format!("{}{}", short(&model), if *paid { " (API key)" } else { "" }), &model)).on_click(move |_, window, cx| view.update(cx, |this, cx| {
                        if let Err(why) = this.part_way(&id, who, "again", Some(model.clone()), window, cx) {
                            this.fail(why, window, cx);
                        }
                    })))
                })
            };
            buttons.push(button(SharedString::from(format!("again-with-{who}")), "Try again with…").ghost().dropdown_caret(true).dropdown_menu(menu).into_any_element());
        }
        Some(row().flex_wrap().gap(px(6.)).pt(px(3.)).children(buttons))
    }

    /// Above the message box after a start, until the person has said what becomes of the swarm.
    fn interrupted_line(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let here = self.saved.project.as_ref();
        // Its board says the same, if it stands beside the chat.
        let s = self.board.interrupted(here).filter(|s| self.page != Page::Swarm || self.board.shown.as_ref() != Some(&s.id))?;
        // The chat of an agent is only about its own swarm.
        if self.chat().and_then(|c| place(&c.known.swarm)).is_some_and(|(id, _)| id != s.id) {
            return None;
        }
        let bar = self.wait_bar(s)?;
        let (id, open, later) = (s.id.clone(), s.id.clone(), s.id.clone());
        let closed = s.pause.as_ref().is_some_and(|p| p.why == Why::Closed);
        let show = move |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
            // What else it may wait for is said on its board.
            this.board.wait.found.retain(|id| *id != open || closed);
            this.open_work(&open, window, cx);
        };
        let see = show.clone();
        let (elsewhere, gone, beside) = (Some(&s.project) != here, !folders::there(s.place()), self.board.beside(s));
        let text = match () {
            _ if gone => format!("Interrupted, and its folder {} is gone.", folder(&s.project)),
            _ if elsewhere => format!("In the folder {}. {}", folder(&s.project), bar.text),
            _ if beside && closed => format!("Interrupted. {}", bar.note),
            _ => bar.text,
        };
        let words = div().id("interrupted").test_support().aria_label("Open the interrupted swarm").flex_1().min_w(px(180.)).cursor_pointer().child(div().truncate().child(first_line(&s.goal))).child(small().child(text)).on_click(cx.listener(move |this, _, window, cx| show(this, window, cx)));
        // What goes on is worth seeing, so its board opens with it (`way_button`).
        let way = bar.ways.into_iter().find(|w| if gone { w.what == "stop" } else { w.what == "go" && closed && !elsewhere && !beside });
        let way = way.map(|w| self.way_button(&id, w, cx)).unwrap_or_else(|| button("see-swarm", "Open").outline().on_click(cx.listener(move |this, _, window, cx| see(this, window, cx))).into_any_element());
        let not_now = button("not-now", "Not now").ghost().tooltip("It stays on the Swarm page and can go on any time.").on_click(cx.listener(move |this, _, _, cx| {
            this.board.wait.found.retain(|id| *id != later);
            cx.notify();
        }));
        Some(row().w_full().flex_wrap().gap_x_3().gap_y_1().py(px(5.)).child(dot(WAIT)).child(words).child(row().flex_none().gap_2().child(way).child(not_now)).into_any_element())
    }

    fn keep_for_me(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let now = self.board.wait.keep.now.percent;
        let choice = segment().children(KEEP.map(|(percent, name)| {
            keyed(part(SharedString::from(format!("keep-{percent}")), name, now == percent)).on_click(cx.listener(move |this, _, window, cx| {
                this.board.wait.keep.now.percent = percent;
                if let Err(why) = this.board.wait.keep.save() {
                    this.fail(why, window, cx);
                }
                cx.notify();
            }))
        }));
        Some(entry_more("Save some of my plan", "A swarm leaves this much for you.", "It counts for each plan. Once only that much is left, the swarm waits and asks.", choice).into_any_element())
    }

    /// Where the person writes the result of a part that was refused.
    fn own_form(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (id, who) = self.board.wait.writing.clone()?;
        let m = self.board.find(&id)?.member(who)?;
        let task = small().max_h(px(120.)).overflow_hidden().child(m.task.clone());
        let content = body("own-part").child(task).child(field("What came of it", Textarea::new(&self.board.wait.words).bg(rgb(INSET)))).child(say("The agents that wait for this part and the lead get it as its result, with a note that it is from you."));
        let save = button("own-save", "Use this").primary().on_click(cx.listener(move |this, _, window, cx| {
            let text = this.board.wait.words.read(cx).value().to_string();
            match this.part_way(&id, who, "write", Some(text), window, cx) {
                Ok(()) => {
                    this.board.wait.writing = None;
                    this.board.wait.sheet.done();
                }
                Err(why) => this.fail(why, window, cx),
            }
            cx.notify();
        }));
        Some(self.modal(560., m.title.clone(), "The model refused this part, so no other one gets it.", content, foot().justify_end().child(self.throw_away(|this| this.board.wait.sheet.done(), cx)).child(save), cx))
    }
}

#[cfg(test)]
mod tests {
    use super::{back_in, clock, full, kept_for, may_follow, written};
    use crate::hub::Quota;
    use crate::swarm::moment;

    #[test]
    fn a_limit_says_when_it_ends() {
        for (text, seconds) in [
            ("429 You've hit your usage limit. Your limit will reset in 3 hours. (type=x)", 10_800),
            ("Try again in ~158 min.", 9_480),
            ("resets in 2h 5m", 7_500),
            ("Limit reached; retry after 90 seconds", 90),
            ("Your quota will be available again in 1 day and 2 hours", 93_600),
        ] {
            assert_eq!(back_in(text), Some(seconds), "{text}");
        }
        for text in ["Weekly usage limit reached for this plan.", "resets in 1 month", "try again later", "reset in 0 s", "will reset in", "again in 3"] {
            assert_eq!(back_in(text), None, "{text}");
        }
    }

    #[test]
    fn a_time_is_written_the_way_it_is_read() {
        for ms in [0, 951_782_400_000, 1_709_164_800_000, 1_798_183_082_000, 4_107_542_399_000] {
            assert_eq!(moment(&written(ms)), Some(ms / 1000), "{}", written(ms));
        }
        let now = 1_798_183_082_000;
        assert!(clock(now, now).len() == 5 && clock(now + 86_400_000, now).starts_with("tomorrow ") && clock(now + 6 * 86_400_000, now).contains("Dec, "));
    }

    #[test]
    fn a_plan_is_full_when_all_its_accounts_are() {
        let q = |label: &str, email: &str, used_pct: f32, at: &str| Quota { provider: "anthropic".into(), label: label.into(), email: Some(email.into()), used_pct, resets_at: Some(at.into()), ..Default::default() };
        let (early, late) = ("2026-12-25T10:00:00Z", "2026-12-27T10:00:00Z");
        let at = |text: &str| moment(text).map(|s| s * 1000);
        let now = at("2026-12-25T09:00:00Z").unwrap();
        let full = |quotas: &[Quota], model: &str, most: f32| full(quotas, model, most, now);
        let one = [q("Claude 5 Hour", "a", 100., early), q("Claude 7 Day", "a", 99.5, late), q("Claude Extra Usage", "a", 100., late)];
        assert_eq!(full(&one, "anthropic/opus", 99.), Some(at(late)));
        assert_eq!(full(&one[..1], "anthropic/opus", 99.), Some(at(early)));
        let two = [q("Claude 5 Hour", "a", 100., early), q("Claude 5 Hour", "b", 60., late)];
        assert_eq!((full(&two, "anthropic/opus", 99.), full(&two, "anthropic/opus", 60.)), (None, Some(at(early))));
        // A window for one model says nothing about the others.
        let only = [q("Claude 5 Hour", "a", 10., early), q("Claude 7 Day (Opus)", "a", 100., late)];
        assert_eq!((full(&only, "anthropic/claude-opus-5", 99.), full(&only, "anthropic/claude-haiku-5", 99.)), (Some(at(late)), None));
        assert_eq!((full(&one, "xai/grok", 0.), full(&one[2..], "anthropic/opus", 99.)), (None, None));
        // Figures from before a window started over say nothing any more.
        assert_eq!((super::full(&one[..1], "anthropic/opus", 99., now + 3_600_000), super::full(&one, "anthropic/opus", 99., now + 3_600_000)), (None, Some(at(late))));
    }

    #[test]
    fn plans_that_count_in_credits_are_full_too() {
        let q = |provider: &str, label: &str, window: &str| Quota { provider: provider.into(), label: label.into(), window_label: Some(window.into()), used_pct: 85., ..Default::default() };
        for (plan, label) in [("xai-oauth", "SuperGrok Weekly Credits"), ("xai-oauth", "Grok Build (Weekly)"), ("umans", "Requests (rolling 5h)"), ("github-copilot", "AI Credits"), ("zai", "ZAI 5 Hour Credit Quota"), ("kiro", "Kiro Pro credits"), ("cursor", "Personal Usage")] {
            let model = format!("{plan}/some-model");
            assert_eq!((full(&[q(plan, label, "")], &model, 80., 0), full(&[q(plan, label, "")], &model, 90., 0)), (Some(None), None), "{label}");
        }
        // What was bought or given on top of a plan does not make it full.
        for (label, window) in [("On-Demand", ""), ("Credit balance", ""), ("Overage credits", ""), ("Welcome credits", "Bonus"), ("Prepaid credit", "")] {
            assert_eq!(full(&[q("kiro", label, window)], "kiro/some-model", 80., 0), None, "{label}");
        }
    }

    #[test]
    fn a_swarm_of_a_chief_leaves_the_person_a_fifth() {
        assert_eq!([kept_for(0, false), kept_for(0, true), kept_for(10, true), kept_for(40, true)], [0, 20, 20, 40]);
    }

    #[test]
    fn no_second_plan_of_one_maker_steps_in() {
        assert!(!may_follow("kimi-code", "kimi-code-global") && may_follow("openai-codex", "openai") && may_follow("openai-codex", "anthropic") && may_follow("anthropic", "anthropic"));
    }
}
