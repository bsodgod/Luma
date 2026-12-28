//! The page Jobs: what is set, the list for the night in its order, and what ran.

use super::*;
use crate::board::first_line;
use crate::history::ago;
use crate::saved::Known;
use crate::{hub, sessions};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{IconName, Sizable as _};
use gpui_kit::prelude::*;

pub const ABOUT: &str = "Jobs run while Luma is open, also when it is hidden next to the clock. They do not wake the PC.";
/// How many runs are listed before the person asks for all.
const FEW: usize = 8;
/// What the history gives at once (jobs.mjs): the latest of all jobs, those of each whatever the others did, and so many
/// older ones.
const LISTED: usize = 100;
const OF_EACH: usize = 20;
const OLDER: usize = 50;

/// A job of the night list on its way to another place.
#[derive(Clone)]
struct Dragged {
    id: String,
    name: SharedString,
}

impl Render for Dragged {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        panel().flex_none().px(px(12.)).py(px(8.)).shadow_md().text_color(rgb(TEXT)).text_size(px(13.)).child(self.name.clone())
    }
}

impl State {
    fn color(self) -> u32 {
        match self {
            State::Done => GOOD,
            State::Failed | State::Refused => BAD,
            State::Working => SOFT,
            _ => DIM,
        }
    }
}

/// How long something took, such as "3 min".
fn long(ms: u64) -> String {
    match ms / MINUTE {
        0 => format!("{} s", (ms / SECOND).max(1)),
        m @ 1..60 => format!("{m} min"),
        m => format!("{} h {} min", m / 60, m % 60),
    }
}

impl Luma {
    pub(super) fn jobs_badge(&self) -> (String, Option<u32>) {
        let runs = &self.parts.jobs.runs;
        match runs.len() {
            0 => Default::default(),
            _ if runs.iter().any(|r| self.jobs_waits(r) == Some(true)) => ("asks you".into(), Some(WAIT)),
            n => (format!("{n} live"), Some(GOOD)),
        }
    }

    pub(super) fn jobs_actions(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let new = button("new-job", if Room::now().tight() { "+ New" } else { "+ New job" });
        Some(new.on_click(cx.listener(|this, _, window, cx| this.jobs_write(None, window, cx))).into_any_element())
    }

    /// How a job stands, in words, and the color that goes with it.
    pub(super) fn jobs_state(&self, job: &Job, now: u64) -> (String, u32) {
        let j = &self.parts.jobs;
        if let Some(run) = j.runs.iter().find(|r| r.line.job == job.id) {
            return match self.jobs_waits(run) {
                Some(true) => ("Waits for you".into(), WAIT),
                Some(false) => ("Waits for its plan".into(), DIM),
                None if run.stopped.is_some() => ("Stopping".into(), DIM),
                None => (format!("At work, {}", long(now.saturating_sub(run.line.started))), SOFT),
            };
        }
        match &job.past {
            _ if let Some(waits) = j.queue.iter().find(|w| w.job == job.id) => (
                match &waits.why {
                    Some(Hold::Plan { until: Some(_), .. }) => format!("Waits until {}", wait::clock(waits.after, now)),
                    Some(Hold::Plan { until: None, .. }) => "Waits for its plan".into(),
                    Some(Hold::Way { short, .. }) => (*short).into(),
                    None if self.jobs_full() => format!("Waits, {AT_ONCE} others are at work"),
                    None => "Starts in a moment".into(),
                },
                SOFT,
            ),
            past if !job.on && !past.off.is_empty() => (past.off.clone(), BAD),
            past if !job.on => (if past.done.is_some() { "Done. It leaves the list a day later." } else { "" }.into(), DIM),
            _ if let Some((_, Watching::Lost(why, _))) = j.watching.get(&job.id) => (why.clone(), BAD),
            past if matches!(job.when, When::Files { .. } | When::Version { .. }) && rules::worn_out(past.today, rules::today(now, &wall)) => (format!("Ran {} times, goes on tomorrow", rules::A_DAY), SOFT),
            past if past.rests.is_some_and(|until| now < until) => (self.jobs_later(job, now), SOFT),
            _ if let Some((_, Watching::Files { calm, .. })) = j.watching.get(&job.id) && calm.waits() => ("Changed, waits for 30 quiet seconds".into(), SOFT),
            past if past.later.is_some() => (self.jobs_later(job, now), SOFT),
            past if let Some(at) = past.held.filter(|at| *at > now) => (format!("Waits until {}", wait::clock(at, now)), DIM),
            past if past.night.is_some() && past.night == rules::night(now, &wall) => ("Had its turn tonight".into(), DIM),
            past => (past.next.map(|at| day_time(at, now)).unwrap_or_default(), DIM),
        }
    }

    /// When a job runs for what changed, if no run began for that.
    fn jobs_later(&self, job: &Job, now: u64) -> String {
        let what = if matches!(job.when, When::Version { .. }) { "the new version" } else { "what changed" };
        format!("Runs {} for {what}", rules::by_clock(&wait::clock(rules::morning(&job.past, &wall), now)))
    }

    /// What the night list says about itself.
    pub(super) fn jobs_night_line(&self, now: u64) -> String {
        let list = &self.parts.jobs.kept.now.night;
        if list.stopped() && rules::night(now, &wall) == Some(list.day) {
            "Three failed in a row, so the rest stays for the next night.".into()
        } else {
            "From 23:30 to 08:00, one after another.".into()
        }
    }

    /// Why no job starts now, if it is for want of the figures of the plans.
    fn jobs_wait(&self) -> Option<String> {
        if self.hub.is_none() || self.silent() {
            let how = if self.hub.is_none() { "is not running" } else { "does not answer" };
            return Some(format!("Jobs wait, because the limits of your plans are not known: Luma's core {how}. The line at the top says more."));
        }
        self.unread.as_ref().map(|why| format!("Jobs wait, because the limits of your plans cannot be read: {why}"))
    }

    pub(super) fn jobs_page(&self, cx: &mut Context<Self>) -> AnyElement {
        let (j, now) = (&self.parts.jobs, now());
        let narrow = Room::now().page < 620.;
        let about = Room::now().tight().then(|| say(ABOUT).pb(px(10.)));
        let waits = self.jobs_wait().filter(|_| !j.kept.now.jobs.is_empty()).map(|why| div().pb(px(12.)).text_size(px(12.5)).text_color(rgb(WAIT)).child(why));
        let page = col().w_full().max_w(px(760.)).children(about).children(waits);
        if j.kept.now.jobs.is_empty() && j.log.is_empty() {
            let start = press("first-job", "New job").on_click(cx.listener(|this, _, window, cx| this.jobs_write(None, window, cx)));
            let words = col().items_center().gap(px(12.)).child("Luma can ask a model at a set time, work through a list at night, or start when a file changes or a program ends.").child(start);
            return scrolled("jobs", page.child(div().px(px(18.)).py(px(28.)).text_center().text_color(rgb(DIM)).border_1().border_dashed().border_color(rgb(EDGE)).rounded(px(8.)).child(words)));
        }
        let of = |night: bool, cx: &mut Context<Self>| {
            let jobs: Vec<&Job> = j.kept.now.jobs.iter().filter(|job| job.at_night() == night).collect();
            let many = jobs.len();
            jobs.into_iter().enumerate().map(|(at, job)| self.jobs_row(job, (at, many), narrow, now, cx)).collect::<Vec<_>>()
        };
        let list = |rows: Vec<AnyElement>| col().when(!narrow, |d| d.mx(px(-9.))).gap(px(2.)).children(rows);
        let (timed, night) = (of(false, cx), of(true, cx));
        let first = !timed.is_empty();
        let timed = first.then(|| list(timed));
        let night = (!night.is_empty()).then(|| col().child(heading("Night list", self.jobs_night_line(now), div()).when(!first, |d| d.pt(px(4.)))).child(list(night)));
        scrolled("jobs", page.children(timed).children(night).child(self.jobs_past(narrow, now, cx)))
    }

    fn jobs_row(&self, job: &Job, (at, many): (usize, usize), narrow: bool, now: u64, cx: &mut Context<Self>) -> AnyElement {
        let (state, color) = self.jobs_state(job, now);
        let run = self.parts.jobs.runs.iter().find(|r| r.line.job == job.id);
        let light = match run {
            Some(run) if color == SOFT && !run.swarm => self.chats.iter().find(|c| c.known.id == run.line.chat).map_or(SOFT, |c| maker(&c.known.model)),
            None if color == DIM => EDGE,
            _ => color,
        };
        let id = job.id.clone();
        let when = rules::said(&job.when, rules::today(now, &wall));
        let mode = self.jobs_mode(job);
        let place = if job.chat.is_empty() { folder(&job.folder) } else { "in its chat".into() };
        let what = job.swarm.map(|_| "swarm".to_string());
        // What went wrong needs its room, so it takes the place of the rest. When it runs next is clear from its times.
        let (wrong, tells) = (color == BAD, narrow && !state.is_empty() && (color != DIM || !job.on || run.is_some()));
        let more: Vec<String> = if wrong { vec![state.clone()] } else {
            let when = if job.at_night() { if job.nightly { "Every night".into() } else { "Once".into() } } else { when };
            Some(when).into_iter().chain(tells.then(|| state.trim_end_matches('.').to_string())).chain([mode.name().to_string()]).chain(what).chain([place]).collect()
        };
        let about = more.join(" · ");
        let words = col().flex_1().min_w_0().child(div().truncate().font_weight(FontWeight::MEDIUM).when(!job.on, |d| d.text_color(rgb(SOFT))).child(job.name.clone()));
        let words = words.child(small().when(wrong, |d| d.text_color(rgb(BAD)).line_clamp(2)).when(!wrong, Styled::truncate).child(about.clone()));
        let right = (!narrow && !wrong && !state.is_empty()).then(|| small().flex_none().when(color == WAIT, |d| d.text_color(rgb(WAIT))).child(state.clone()));
        let (on, turn) = (job.on, id.clone());
        let switch = Switch::new(SharedString::from(format!("job-on-{id}"))).accessibility_label(format!("{} on or off", job.name)).checked(on).on_click(cx.listener(move |this, on: &bool, window, cx| {
            cx.stop_propagation();
            if let Err(why) = this.jobs_switch(&turn, *on, window, cx) {
                this.fail(why, window, cx);
            }
        }));
        let open = id.clone();
        let line = keyed(entry(SharedString::from(format!("job-{id}")), false))
            .aria_label(format!("{}, {}", job.name, [about, state].join(", ")))
            .child(row().gap(px(10.)).child(dot(light)).child(words).children(right).child(div().flex_none().child(switch)).child(self.jobs_row_menu(job, (at, many), cx)))
            .on_click(cx.listener(move |this, _, window, cx| this.jobs_write(Some(&open), window, cx)));
        if !job.at_night() || many < 2 {
            return line.into_any_element();
        }
        let (dragged, before) = (Dragged { id: id.clone(), name: job.name.clone().into() }, id);
        line.on_drag(dragged, |dragged, _, _, cx| cx.new(|_| dragged.clone()))
            .drag_over::<Dragged>(|style, _, _, _| style.bg(rgb(HOVER)))
            .on_drop(cx.listener(move |this, dragged: &Dragged, window, cx| this.jobs_move(&dragged.id, &before, window, cx)))
            .into_any_element()
    }

    fn jobs_row_menu(&self, job: &Job, (at, many): (usize, usize), cx: &mut Context<Self>) -> AnyElement {
        type Deed = (&'static str, fn(&mut Luma, &str, &mut Window, &mut Context<Luma>));
        let works = self.jobs_busy(&job.id);
        let run: Deed = if works {
            ("Stop", |this, id, window, cx| if let Err(why) = this.jobs_stop(id, window, cx) { this.fail(why, window, cx) })
        } else {
            ("Run now", |this, id, window, cx| if let Err(why) = this.jobs_run_now(id, window, cx) { this.fail(why, window, cx) })
        };
        let mut deeds: Vec<Deed> = vec![run, ("Edit", |this, id, window, cx| this.jobs_write(Some(id), window, cx))];
        if self.jobs_works(&job.id) {
            deeds.insert(0, ("Show", |this, id, window, cx| this.jobs_show_run(id, window, cx)));
        }
        if job.at_night() && at > 0 {
            deeds.push(("Move up", |this, id, window, cx| this.jobs_shift(id, false, window, cx)));
        }
        if job.at_night() && at + 1 < many {
            deeds.push(("Move down", |this, id, window, cx| this.jobs_shift(id, true, window, cx)));
        }
        deeds.push(("Its runs", |this, id, _, _| this.parts.jobs.only(Some(id.into()))));
        deeds.push(("Remove…", |this, id, _, cx| this.jobs_remove(id, cx)));
        let (view, id) = (cx.entity(), job.id.clone());
        let more = Button::new(SharedString::from(format!("job-more-{id}"))).ghost().xsmall().icon(IconName::Ellipsis).tooltip("More").accessibility_label(format!("More for {}", job.name));
        let menu = more.dropdown_menu(move |menu: PopupMenu, _: &mut Window, _: &mut Context<PopupMenu>| {
            deeds.iter().fold(menu, |menu, (name, act)| {
                let (view, id, act) = (view.clone(), id.clone(), *act);
                menu.item(PopupMenuItem::new(*name).on_click(move |_, window, cx| view.update(cx, |this, cx| {
                    act(this, &id, window, cx);
                    cx.notify();
                })))
            })
        });
        // A click on it is not one on the line.
        div().id("more").flex_none().on_click(|_, _, cx| cx.stop_propagation()).child(menu).into_any_element()
    }

    /// Opens what a job works in now.
    fn jobs_show_run(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let line = self.parts.jobs.runs.iter().find(|r| r.line.job == id).map(|r| r.line.clone());
        if let Some(line) = line.filter(|l| !l.chat.is_empty()) {
            self.jobs_open(&line, window, cx);
        }
    }

    /// Puts a job of the night list where another one is.
    fn jobs_move(&mut self, id: &str, to: &str, window: &mut Window, cx: &mut Context<Self>) {
        let jobs = &mut self.parts.jobs.kept.now.jobs;
        let at = |id: &str| jobs.iter().position(|j| j.id == id);
        let (Some(from), Some(to)) = (at(id), at(to)) else { return };
        let job = jobs.remove(from);
        jobs.insert(to, job);
        self.jobs_keep(window, cx);
    }

    fn jobs_shift(&mut self, id: &str, down: bool, window: &mut Window, cx: &mut Context<Self>) {
        let night: Vec<&Job> = self.parts.jobs.kept.now.jobs.iter().filter(|j| j.at_night()).collect();
        let Some(at) = night.iter().position(|j| j.id == id) else { return };
        let to = if down { at + 1 } else { at.wrapping_sub(1) };
        if let Some(to) = night.get(to).map(|j| j.id.clone()) {
            self.jobs_move(id, &to, window, cx);
        }
    }

    fn jobs_remove(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(job) = self.jobs_find(id) else { return };
        let stops = if self.jobs_works(id) { "It is at work and stops. " } else { "" };
        let text = format!("{stops}What it did stays under Runs, which keeps the latest 2,000.");
        let (title, id) = (format!("Remove {}?", first_line(&job.name)), id.to_string());
        self.confirm(title, text, "Remove", move |this, window, cx| {
            let _ = this.jobs_stop(&id, window, cx);
            let j = &mut this.parts.jobs;
            j.kept.now.jobs.retain(|job| job.id != id);
            j.watching.remove(&id);
            j.left.retain(|form| !form.about(&id));
            if j.only.as_ref() == Some(&id) {
                j.only(None);
            }
            this.jobs_keep(window, cx);
        }, cx);
    }

    /// What ran, the latest first.
    fn jobs_past(&self, narrow: bool, now: u64, cx: &mut Context<Self>) -> AnyElement {
        let j = &self.parts.jobs;
        if let Some(why) = &self.history.stopped {
            return col().child(heading("Runs", "", div())).child(say(why.clone())).into_any_element();
        }
        let of = shown(&j.log, &j.older, j.only.as_ref());
        let only = j.only.as_ref().map(|id| self.jobs_find(id).map_or("Runs".to_string(), |job| format!("Runs of {}", job.name)));
        let all = only.as_ref().map(|_| button("jobs-every", "Show all jobs").ghost().on_click(cx.listener(|this, _, _, cx| {
            this.parts.jobs.only(None);
            cx.notify();
        })));
        let head = heading(only.unwrap_or("Runs".into()), "", div().children(all));
        if of.is_empty() {
            return col().child(head).child(empty("What ran, and how it ended, shows up here.")).into_any_element();
        }
        let rows: Vec<_> = of.iter().take(if j.all { of.len() } else { FEW }).map(|r| self.jobs_past_row(r, now, cx)).collect();
        let more = (of.len() > FEW).then(|| button("jobs-all", if j.all { "Show fewer".to_string() } else { format!("Show all {}", of.len()) }).ghost().on_click(cx.listener(|this, _, _, cx| {
            this.parts.jobs.all = !this.parts.jobs.all;
            this.parts.jobs.fewer();
            cx.notify();
        })));
        let before = older_than(&j.log, j.upto, j.only.as_ref()).filter(|_| j.all && !j.first);
        let older = before.map(|before| button("jobs-older", "Show older ones").ghost().on_click(cx.listener(move |this, _, window, cx| this.jobs_older(before, window, cx))));
        col().child(head).child(col().when(!narrow, |d| d.mx(px(-9.))).gap(px(2.)).children(rows).child(row().gap(px(4.)).children(more).children(older))).into_any_element()
    }

    /// Gets the runs from before this one.
    fn jobs_older(&mut self, before: u64, window: &mut Window, cx: &mut Context<Self>) {
        let only = self.parts.jobs.only.clone();
        self.jobs_ask(json!({ "op": "job_older", "before": before, "job": only }), window, cx, move |this, runs, window, cx| {
            let Ok(runs) = serde_json::from_value::<Vec<Line>>(runs) else { return this.jobs_no_answer(window, cx) };
            let j = &mut this.parts.jobs;
            // The person may have chosen something else meanwhile.
            if !j.all || j.only != only {
                return;
            }
            match older_than(&j.log, j.upto, only.as_ref()) {
                Some(end) if end == before => {
                    (j.first, j.upto) = (runs.len() < OLDER, runs.last().map(|r| r.id).or(j.upto));
                    j.older.extend(runs);
                    cx.notify();
                }
                // Something ran meanwhile, and what left the list for it would be missing.
                Some(end) if end > before => this.jobs_older(end, window, cx),
                // A second click.
                _ => {}
            }
        });
    }

    /// How a run stands, or "" if its line says that already or it went well.
    pub(super) fn jobs_stands(&self, r: &Line) -> (&'static str, u32) {
        match self.parts.jobs.runs.iter().find(|run| run.line.id == r.id).map(|run| self.jobs_waits(run)) {
            Some(Some(true)) => ("Waits for you", WAIT),
            Some(Some(false)) => ("Waits for its plan", DIM),
            None if !r.line().is_empty() && matches!(r.state, State::Stopped | State::Skipped | State::Held | State::Missed) => ("", r.state.color()),
            _ => (if r.state == State::Done { "" } else { r.state.word() }, r.state.color()),
        }
    }

    fn jobs_past_row(&self, r: &Line, now: u64, cx: &mut Context<Self>) -> AnyElement {
        let (word, color) = self.jobs_stands(r);
        let took = r.ended.filter(|end| *end > r.started && !r.chat.is_empty()).map(|end| long(end.saturating_sub(r.started))).unwrap_or_default();
        let when = if now.saturating_sub(r.started) < 24 * rules::HOUR { ago(r.started) } else { day_time(r.started, now) };
        let about = [when, took, word.into(), r.line()].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" · ");
        let row = keyed(entry(SharedString::from(format!("run-{}", r.id)), false)).aria_label(format!("{}, {about}", r.name)).child(row().gap(px(10.)).child(dot(color)).child(div().flex_1().min_w_0().child(pair(r.name.clone(), about))));
        let line = r.clone();
        row.on_click(cx.listener(move |this, _, window, cx| this.jobs_open(&line, window, cx))).into_any_element()
    }

    /// Opens the chat or the swarm of a run.
    pub(super) fn jobs_open(&mut self, r: &Line, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(known) = self.saved.chats.iter().find(|c| c.id == r.chat).cloned() {
            self.open_anywhere(known, window, cx);
        } else if self.board.find(&r.chat).is_some() {
            self.open_work(&r.chat, window, cx);
        } else if r.chat.is_empty() {
            self.say(if r.why.is_empty() { "It did not start, so there is nothing to open.".to_string() } else { r.why.clone() }, window, cx);
        } else if r.chat.starts_with(MARK) {
            self.say("This one was removed from the list.", window, cx);
        } else {
            self.jobs_open_old(r.clone(), window, cx);
        }
        cx.notify();
    }

    fn jobs_no_answer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.fail(self.history.stopped.clone().map_or_else(|| "The history did not answer. Try again.".into(), |why| why.to_string()), window, cx);
    }

    /// Opens the chat of a run that the list of chats let go of long ago, if OMP still has it. The history knows where it was.
    fn jobs_open_old(&mut self, r: Line, window: &mut Window, cx: &mut Context<Self>) {
        let place_of = |this: &Self| (this.page, this.current.clone(), this.saved.project.clone(), this.dialog_open);
        let (here, id) = (place_of(self), r.chat.clone());
        let kept = cx.background_spawn(async move { sessions::kept(&hub::agent(), &id) });
        cx.spawn_in(window, async move |this, cx| {
            let kept = kept.await;
            let _ = this.update_in(cx, |this, window, cx| {
                if !kept {
                    return this.fail("Its conversation is not kept any more.".into(), window, cx);
                }
                this.jobs_ask(json!({ "op": "job_place", "chat": r.chat }), window, cx, move |this, place, window, cx| {
                    // Whoever went on to something else meanwhile stays there.
                    if place_of(this) == here {
                        this.jobs_open_at(r, &place, window, cx);
                    }
                });
            });
        })
        .detach();
    }

    fn jobs_open_at(&mut self, r: Line, place: &Value, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(project), Some(model)) = (place["project"].as_str(), place["model"].as_str()) else {
            return if place.is_null() { self.jobs_no_answer(window, cx) } else { self.fail("Luma does not know any more where this one ran.".into(), window, cx) };
        };
        let folders = self.saved.projects.iter().chain(self.saved.chats.iter().map(|c| &c.project));
        let project = self.jobs_find(&r.job).map_or_else(|| spelled(project, folders), |job| job.folder.clone());
        let snapshot = &self.state.snapshot;
        let model = of_account(model, &snapshot.choices(), |m| !snapshot.mark(m).is_empty());
        let known = Known { id: r.chat, title: r.name, project, model, mode: Mode::Read, origin: ID.into(), hidden: true, unpaid: true, ..Default::default() };
        self.open_anywhere(known, window, cx);
    }
}

/// The history keeps a folder in small letters. This is how Luma knows it, or else it would open a second time.
fn spelled<'a>(folder: &str, mut known: impl Iterator<Item = &'a String>) -> String {
    known.find(|k| k.to_lowercase() == folder).cloned().unwrap_or_else(|| folder.into())
}

/// The history keeps a model as its answer named it, without the account. This is one that has it, on a plan if it can be.
fn of_account(model: &str, choices: &[String], paid: impl Fn(&str) -> bool) -> String {
    let same = |c: &&String| *c == model || c.split_once('/').is_some_and(|(_, name)| name == model);
    choices.iter().filter(same).min_by_key(|c| (*c != model, paid(c))).cloned().unwrap_or_else(|| model.into())
}

/// The runs on the page, the latest first, all or those of one job.
fn shown<'a>(log: &'a [Line], older: &'a [Line], only: Option<&String>) -> Vec<&'a Line> {
    let mut all: Vec<_> = log.iter().chain(older).filter(|r| only.is_none_or(|only| r.job == *only)).collect();
    all.sort_by_key(|r| std::cmp::Reverse(r.id));
    all.dedup_by_key(|r| r.id);
    all
}

/// The run before which there may be older ones that are not on the page. `upto` is the last one that came as an older one.
fn older_than(log: &[Line], upto: Option<u64>, only: Option<&String>) -> Option<u64> {
    // Behind the latest of all stand those of jobs that run seldom. Others are missing between them.
    let full = if only.is_some() { OF_EACH } else { LISTED };
    let end = shown(log, &[], only).get(full - 1).map(|r| r.id)?;
    let end = if only.is_some() { shown(log, &[], only).last().map_or(end, |r| r.id) } else { end };
    Some(upto.map_or(end, |upto| upto.min(end)))
}

/// "Today 08:00", or another day.
fn day_time(at: u64, now: u64) -> String {
    let text = wait::clock(at, now);
    match text.strip_prefix("tomorrow") {
        Some(time) => format!("Tomorrow{time}"),
        None if text.len() == 5 => format!("Today {text}"),
        None => text,
    }
}

#[cfg(test)]
mod tests {
    use super::{Line, of_account, older_than, shown, spelled};
    use crate::jobs::State;

    fn line(id: u64, job: &str) -> Line {
        Line { id, job: job.into(), name: String::new(), planned: 0, started: 0, ended: None, why: String::new(), state: State::Done, chat: String::new(), tokens: 0, said: String::new() }
    }

    #[test]
    fn older_runs_go_on_where_the_list_ends() {
        // The latest 100 of all, and behind them the latest 20 of a job that runs seldom.
        let log: Vec<Line> = (101..=200).rev().map(|id| line(id, "often")).chain((1..=20).rev().map(|id| line(id, "seldom"))).collect();
        let seldom = "seldom".to_string();
        assert_eq!((older_than(&log, None, None), older_than(&log, None, Some(&seldom))), (Some(101), Some(1)));
        // What comes in between stands in between, and nothing twice.
        let older: Vec<Line> = (51..=100).rev().map(|id| line(id, "often")).chain([line(20, "seldom")]).collect();
        let all: Vec<u64> = shown(&log, &older, None).iter().map(|r| r.id).collect();
        assert_eq!((all.len(), all[100], all[150]), (170, 100, 20));
        // The next ones are those before the last that came, and not those before the ones that run seldom.
        assert_eq!([older_than(&log, Some(51), None), older_than(&log, Some(51), Some(&seldom))], [Some(51), Some(1)]);
        assert!(shown(&log, &older, Some(&seldom)).iter().all(|r| r.job == seldom));
        // All there is stands there already.
        assert_eq!((older_than(&log[..99], None, None), older_than(&log[..100], None, Some(&seldom))), (None, None));
    }

    #[test]
    fn an_old_run_opens_with_a_model_that_is_there() {
        let choices = ["key/one", "plan/one", "hub/maker/two"].map(String::from);
        let of = |model: &str| of_account(model, &choices, |m| m.starts_with("key/"));
        assert_eq!([of("one"), of("maker/two"), of("key/one")], ["plan/one", "hub/maker/two", "key/one"]);
        // Then the chat says that it is not there any more.
        assert_eq!(of("gone"), "gone");
    }

    #[test]
    fn an_old_run_opens_in_the_folder_as_luma_knows_it() {
        let known = ["C:\\Work".to_string(), "D:\\Über".into()];
        assert_eq!(spelled("c:\\work", known.iter()), "C:\\Work");
        assert_eq!(spelled("d:\\über", known.iter()), "D:\\Über");
        assert_eq!(spelled("c:\\other", known.iter()), "c:\\other");
    }
}
