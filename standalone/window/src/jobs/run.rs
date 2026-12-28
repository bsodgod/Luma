//! One run of a job from its start to its end: what may keep it from starting, its limits, and who hears of it.

use super::rules::BY_YOU;
use super::told::task;
use super::*;
use crate::board::place;
use crate::features::losses;
use crate::notice::wanted;
use crate::squad::{Fault, MARK, Outcome, Phase, State as Part, Why, next_try};

/// So long a model gets to wind down before its program is ended.
const WIND_DOWN: u64 = 30 * rules::SECOND;

/// How a run ended.
#[derive(Clone)]
pub(super) enum End {
    /// With something to add, or "".
    Done(String),
    Quiet,
    Failed(String),
    Refused,
    /// The person ended it, so it is no failure and needs no notice.
    Stopped(String),
    /// It reached a limit of its own.
    Cut(String),
    /// The plan is used up, and when it starts over if that is known.
    Held(String, Option<u64>),
    /// It cannot run until the person has seen to it.
    Barred(String),
    /// Something else is in its way for now.
    Busy(String),
}

/// How things stand for a job that is to start, but for its models.
struct Stands {
    way: Option<Hold>,
    /// Its folder is.
    there: bool,
    /// Whose skill its text leads to now.
    whose: Vec<String>,
}

fn may_start(job: &Job, now: Stands) -> Result<(), End> {
    match now.way {
        Some(hold) => Err(End::Busy(hold.why().into())),
        None if !now.there => Err(End::Failed(format!("The folder {} is not there.", folder(&job.folder)))),
        None if rules::other_skill(job.skill.as_ref(), &now.whose) => Err(End::Failed("The name it begins with leads to another skill now. Open the job and save it again if you mean this one.".into())),
        None => Ok(()),
    }
}

impl End {
    /// How the history names it.
    fn state(&self) -> State {
        match self {
            End::Done(_) => State::Done,
            End::Quiet => State::Quiet,
            End::Failed(_) => State::Failed,
            End::Refused => State::Refused,
            End::Stopped(_) | End::Cut(_) => State::Stopped,
            End::Held(..) => State::Held,
            End::Barred(_) | End::Busy(_) => State::Skipped,
        }
    }

    /// What there is to say about it, or "".
    pub(super) fn why(&self) -> String {
        match self {
            End::Quiet | End::Refused => String::new(),
            End::Done(why) | End::Failed(why) | End::Stopped(why) | End::Cut(why) | End::Held(why, _) | End::Barred(why) | End::Busy(why) => why.clone(),
        }
    }
}

/// Whether the job tells how its swarm ended. For the swarm itself somebody only stopped it, and of other ends it tells
/// itself.
fn tells(end: &End) -> bool {
    matches!(end, End::Cut(_) | End::Held(..))
}

impl Luma {
    /// Starts a job that is `ready`, or writes down why that cannot be. `night` is the one whose list it is on.
    pub(super) fn jobs_start(&mut self, waits: Waits, ready: Result<(), End>, night: Option<i64>, window: &mut Window, cx: &mut Context<Self>) {
        let Waits { job: id, planned, mut cause, .. } = waits;
        self.jobs_unqueued(&id, window, cx);
        let Some(job) = self.jobs_find(&id).cloned() else { return };
        if let Cause::Files(names) = &mut cause {
            // With those that changed while it waited.
            *names = job.past.later.clone().unwrap_or_default();
        }
        let (now, j) = (now(), &mut self.parts.jobs);
        j.last = now.max(j.last + 1);
        let number = j.last;
        let line = Line { id: number, job: job.id.clone(), name: job.name.clone(), planned, started: now, ended: None, why: cause.said(), state: State::Working, chat: String::new(), tokens: 0, said: String::new() };
        let swarm = job.swarm.is_some();
        j.runs.push(Run { line, cause, night, swarm, text: job.text.clone(), hush: night.is_some() || !swarm, worked: 0, stopped: None, over: false, out: None, rests: None, picked: false });
        if let Err(end) = ready {
            return self.jobs_end(number, end, 0, window, cx);
        }
        if !job.only_new || swarm || !job.chat.is_empty() {
            return self.jobs_launch(number, "", window, cx);
        }
        self.jobs_ask(json!({ "op": "job_last", "job": id }), window, cx, move |this, last, window, cx| this.jobs_launch(number, last.as_str().unwrap_or_default(), window, cx));
    }

    /// It does not wait for its turn any more, unless another run of it does.
    fn jobs_unqueued(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if !self.parts.jobs.waits(id) && self.parts.jobs.job(id).is_some_and(|job| job.past.queued.take().is_some()) {
            self.jobs_keep(window, cx);
        }
    }

    /// Whether a job can start now.
    pub(super) fn jobs_ready(&self, job: &Job) -> Result<(), End> {
        may_start(job, Stands {
            way: self.jobs_in_the_way(job),
            there: folders::there(&job.folder),
            whose: self.market_whose(&job.text),
        })?;
        let models = self.jobs_allowed(job)?;
        // In a chat, those behind its own model are only what its helpers could take.
        match self.jobs_used(if job.chat.is_empty() { &models } else { &models[..1] }, job.percent) {
            Some((why, until)) => Err(End::Held(why, until)),
            None => Ok(()),
        }
    }

    fn jobs_launch(&mut self, number: u64, last: &str, window: &mut Window, cx: &mut Context<Self>) {
        // It may have been stopped or taken away while the history looked for its last answer.
        if self.parts.jobs.closing {
            return;
        }
        let Some(run) = self.parts.jobs.run(number).filter(|r| r.stopped.is_none()) else { return };
        let (id, cause) = (run.line.job.clone(), run.cause.clone());
        let Some(job) = self.jobs_find(&id).cloned() else { return self.jobs_end(number, End::Stopped("The job was removed.".into()), 0, window, cx) };
        if let Some(run) = self.parts.jobs.run(number) {
            run.text = job.text.clone();
        }
        // The accounts may have changed while the history looked, and a yes is only for the models it was given to.
        let models = match self.jobs_allowed(&job) {
            Ok(models) => models,
            Err(end) => return self.jobs_end(number, end, 0, window, cx),
        };
        let text = task(&job, &cause, last);
        self.parts.jobs.sends = true;
        let started = match job.swarm {
            Some(size) => self.start_swarm_said(&job.folder, text, vec![], job.mode, size, false, None, window, cx),
            None if job.chat.is_empty() => {
                let start = Start { folder: job.folder.clone(), model: models.into_iter().next(), mode: job.mode, text, title: job.name.clone(), origin: ID, theirs: true, hidden: true, unpaid: true, ..Default::default() };
                self.start_chat(start, window, cx)
            }
            None => self.send_words(&job.chat, text, false, window, cx).map(|()| job.chat.clone()),
        };
        self.parts.jobs.sends = false;
        match started {
            Ok(chat) => {
                if let Some(job) = self.parts.jobs.job(&id) {
                    rules::used_up(&mut job.past, &cause);
                    // Until it is done. Should Luma or the computer go off, the next run knows of it.
                    job.past.cut |= job.chat.is_empty();
                    self.jobs_keep(window, cx);
                }
                let Some(run) = self.parts.jobs.run(number) else { return };
                run.line.chat = chat;
                let line = run.line.clone();
                self.jobs_put(line, window, cx);
            }
            Err(why) => self.jobs_end(number, End::Failed(why), 0, window, cx),
        }
    }

    /// Whether a run waits, and if so whether it is for the person. Otherwise it is for a plan.
    pub(super) fn jobs_waits(&self, run: &Run) -> Option<bool> {
        let id = &run.line.chat;
        if !run.swarm {
            let chat = self.chats.iter().find(|c| c.known.id == *id);
            let started: Vec<_> = self.chief_at_work(id, run.line.started).iter().map(|(id, _)| self.chief_asks_person(id)).collect();
            return rules::all_ask(chat.is_some_and(Chat::asking), chat.is_some_and(Chat::running), &started).then_some(true);
        }
        if self.chats.iter().any(|c| c.asking() && place(&c.known.swarm).is_some_and(|(swarm, _)| swarm == id)) {
            return Some(true);
        }
        let s = self.board.find(id).filter(|s| s.phase == Phase::Paused)?;
        Some(s.pause.as_ref().is_none_or(|p| p.next.is_none()))
    }

    /// The chat or swarm in which a run that waits for the person asks: its own, or one that its chief started.
    pub(super) fn jobs_asker(&self, run: &Run) -> String {
        let own = self.chats.iter().any(|c| c.known.id == run.line.chat && c.asking());
        let started = || self.chief_at_work(&run.line.chat, run.line.started).into_iter().map(|w| w.0).find(|id| self.chief_asks_person(id));
        Some(()).filter(|()| !own).and_then(|()| started()).unwrap_or_else(|| run.line.chat.clone())
    }

    /// Whether others keep still about a chat or a swarm, for the job it belongs to tells of it. At night that goes for what
    /// a chief started, too.
    pub(super) fn jobs_hushes(&self, id: &str) -> bool {
        let j = &self.parts.jobs;
        j.runs.iter().any(|r| r.hush && r.line.chat == id || j.untold(r.night) && self.chief_at_work(&r.line.chat, r.line.started).iter().any(|w| w.0 == id))
    }

    /// Whether something still goes on for a run's chat although its answer ended: what its chief started in this run, the
    /// results of that, or a check.
    fn jobs_goes_on(&self, run: &Run) -> bool {
        let chat = &run.line.chat;
        run.stopped.is_none() && !run.swarm && (!self.chief_at_work(chat, run.line.started).is_empty() || self.chief_expects(chat) && self.chief_gets_results(chat) || self.works_for(chat).is_some())
    }

    /// Looks after what is at work: how long it takes, and how much of its plan is used.
    pub(super) fn jobs_mind(&mut self, last: u64, now: u64, window: &mut Window, cx: &mut Context<Self>) {
        let numbers: Vec<_> = self.parts.jobs.runs.iter().filter(|r| !r.line.chat.is_empty() && !r.over).map(|r| r.line.id).collect();
        for number in numbers {
            let Some(run) = self.parts.jobs.runs.iter().find(|r| r.line.id == number) else { continue };
            let (id, waits, swarm, stopped) = (run.line.chat.clone(), self.jobs_waits(run), run.swarm, run.stopped.as_ref().map(|s| s.0));
            let (works, models, plan) = if run.swarm {
                let s = self.board.find(&id);
                let models = s.into_iter().flat_map(|s| s.members()).filter(|m| m.state == Part::Running).map(|m| m.model.clone()).collect();
                (s.is_some_and(|s| !s.over()), models, s.and_then(|s| s.pause.as_ref()).is_some_and(|p| p.why == Why::Limit && p.next.is_none()))
            } else {
                let chat = self.chats.iter().find(|c| c.known.id == id);
                let others = self.chief_at_work(&id, run.line.started).into_iter().flat_map(|w| w.1);
                (chat.is_some_and(Chat::running) || self.jobs_goes_on(run), chat.map(|c| c.known.model.clone()).into_iter().chain(others).collect::<Vec<_>>(), false)
            };
            // The history still looks whether the last answer was a refusal, and then the swarm says that it is over.
            if !works && swarm && self.board.judges(&id) {
                continue;
            }
            if !works {
                match self.parts.jobs.run(number).and_then(|r| r.rests.take()) {
                    Some((turn, out)) => self.jobs_over(number, out, json!({ "op": "job_over", "turn": turn }), window, cx),
                    // It ended without a word, such as when its message could not be sent.
                    None => self.jobs_judge(number, Value::Null, window, cx),
                }
                continue;
            }
            if let Some(at) = stopped {
                if !swarm && now.saturating_sub(at) > WIND_DOWN {
                    self.cut(&id, window, cx);
                }
                continue;
            }
            // Nobody is there to say that it should go on once its plan is back.
            if plan && self.go_way(&id, "then", window, cx).is_ok() {
                continue;
            }
            let Some((minutes, percent)) = self.parts.jobs.runs.iter().find(|r| r.line.id == number).and_then(|r| self.jobs_find(&r.line.job)).map(|j| (j.minutes, j.percent)) else {
                self.jobs_halt(number, End::Stopped("The job was removed.".into()), window, cx);
                continue;
            };
            if waits.is_some() {
                continue;
            }
            let Some(run) = self.parts.jobs.run(number) else { continue };
            run.worked += rules::worked(last, now);
            if run.worked >= u64::from(minutes) * MINUTE {
                self.jobs_halt(number, End::Cut(format!("It was stopped after {minutes} minutes.")), window, cx);
            } else if let Some((why, until)) = self.jobs_used(&models, percent) {
                self.jobs_halt(number, End::Held(why, until), window, cx);
            }
        }
    }

    /// Stops a run. It is over once its chat or its swarm is.
    fn jobs_halt(&mut self, number: u64, end: End, window: &mut Window, cx: &mut Context<Self>) {
        let Some(run) = self.parts.jobs.run(number) else { return };
        run.stopped = Some((now(), end.clone()));
        let (chat, swarm, since) = (run.line.chat.clone(), run.swarm, run.line.started);
        if !chat.is_empty() && !swarm {
            // A check would send back what is missing, and a chief's chats would work on without an end. A chief that rests
            // is not woken for what they come to either.
            self.done_stop(&chat, window, cx);
            self.chief_rests(&chat);
            for (id, _) in self.chief_at_work(&chat, since) {
                self.chief_stop(&id, window, cx);
            }
        }
        match () {
            _ if chat.is_empty() => self.jobs_end(number, end, 0, window, cx),
            _ if swarm => self.stop_squad(&chat, window, cx),
            _ => self.stop(chat, window, cx),
        }
    }

    pub(super) fn jobs_news(&mut self, event: &Event, window: &mut Window, cx: &mut Context<Self>) {
        let of = |this: &Self, id: &str| this.parts.jobs.runs.iter().find(|r| r.line.chat == id && !r.over).map(|r| (r.line.id, r.night));
        match event {
            Event::Ended { chat, turn, .. } => if let Some((number, _)) = of(self, chat) {
                // Before the next message in it takes its place.
                let out = self.chats.iter().find(|c| c.known.id == *chat).and_then(Chat::outcome);
                if self.parts.jobs.runs.iter().any(|r| r.line.id == number && self.jobs_goes_on(r)) {
                    if let Some(run) = self.parts.jobs.run(number) {
                        run.rests = Some((*turn, out));
                    }
                    return;
                }
                self.jobs_over(number, out, json!({ "op": "job_over", "turn": turn }), window, cx);
            },
            Event::SwarmEnded { swarm, .. } => if let Some((number, _)) = of(self, swarm) {
                self.jobs_over(number, None, json!({ "op": "job_swarm_over", "swarm": swarm }), window, cx);
            },
            // At night nobody is woken up for a question. It waits on "Needs you", and the list goes on with the next job.
            Event::Asks { chat } => if of(self, chat).is_some_and(|(_, night)| !self.parts.jobs.untold(night)) {
                let title = self.jobs_reveal("", chat, window, cx);
                self.jobs_speak(chat, &title, News::Asks, window, cx);
            },
            // The person writes while it only waits for others. What comes now is theirs, and the job is over.
            Event::Sent { chat } if !self.parts.jobs.sends && !self.parts.done.own && let Some((number, _)) = of(self, chat) => {
                if let Some((turn, out)) = self.parts.jobs.run(number).and_then(|r| r.rests.take()) {
                    self.jobs_over(number, out, json!({ "op": "job_over", "turn": turn }), window, cx);
                }
            }
            // What the person writes to is theirs from then on, however old it is.
            Event::Sent { chat } if !self.parts.jobs.sends && of(self, chat).is_none() => {
                self.parts.jobs.kept.now.jobs.iter_mut().filter(|j| j.past.shown == *chat).for_each(|j| j.past.shown.clear());
                if self.saved.chats.iter().any(|c| c.id == *chat && c.hidden && c.origin == ID) {
                    self.alter(chat, |k| k.hidden = false, window, cx);
                }
            }
            _ => {}
        }
    }

    /// The person had a chat go on where it failed. What a job of the night list wanted there is done by that, and would only
    /// come a second time.
    pub fn jobs_went_on(&mut self, chat: &str, words: &str, window: &mut Window, cx: &mut Context<Self>) {
        let mut found = false;
        for job in self.parts.jobs.kept.now.jobs.iter_mut().filter(|j| j.on && j.when == When::Night && !j.nightly) {
            if job.past.shown == chat || job.chat == chat && !job.text.trim().is_empty() && words.contains(job.text.trim()) {
                (job.on, job.past.held, job.past.off, found) = (false, None, "It went on in its chat.".into(), true);
            }
        }
        if found {
            self.jobs_keep(window, cx);
        }
    }

    /// The history knows whether it was a refusal, and answers in turn: the answer itself is on its way there already.
    fn jobs_over(&mut self, number: u64, out: Option<Outcome>, ask: Value, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(run) = self.parts.jobs.run(number) {
            (run.over, run.out) = (true, out);
        }
        self.jobs_ask(ask, window, cx, move |this, over, window, cx| this.jobs_judge(number, over, window, cx));
    }

    /// Finds out how a run ended.
    fn jobs_judge(&mut self, number: u64, over: Value, window: &mut Window, cx: &mut Context<Self>) {
        let out = self.parts.jobs.run(number).and_then(|r| r.out.take());
        let Some(run) = self.parts.jobs.runs.iter().find(|r| r.line.id == number) else { return };
        let only_new = self.jobs_find(&run.line.job).is_some_and(|j| j.only_new);
        let partly = || if over["partly"] == true { PARTLY.to_string() } else { String::new() };
        let failed = |why: Option<String>| End::Failed(crate::chat::mild(&why.unwrap_or_else(|| "It could not finish.".into())));
        let end = if let Some((_, end)) = run.stopped.clone() {
            end
        } else if run.swarm {
            match self.board.find(&run.line.chat) {
                Some(s) if s.lead.refused || s.phase == Phase::Failed && over["refused"] == true => End::Refused,
                Some(s) if s.phase == Phase::Done => End::Done(partly()),
                Some(s) if s.phase == Phase::Failed && !s.stopped() => failed(s.error.clone()),
                _ => End::Stopped("The swarm was ended.".into()),
            }
        } else {
            let chat = self.chats.iter().find(|c| c.known.id == run.line.chat);
            match out.or_else(|| chat.and_then(Chat::outcome)) {
                Some(out) if over["refused"] == true || out.fault == Fault::Refused => End::Refused,
                Some(out) if out.fault == Fault::Limit => {
                    let model = chat.map_or("", |c| &c.known.model);
                    End::Held(format!("{} is used up.", wait::seller(&self.state.snapshot, model)), out.until)
                }
                Some(out) if out.state == Part::Done => if only_new && rules::nothing_new(&out.reply) { End::Quiet } else { End::Done(partly()) },
                Some(out) if out.state == Part::Cancelled => End::Stopped(BY_YOU.into()),
                // What the failure means, without the service's own words. Those are in the chat.
                Some(_) => failed(self.told_chat(&run.line.chat).1.last().map(|m| if m.why.is_empty() { m.end } else { m.why }.to_string()).filter(|why| !why.is_empty())),
                None if chat.is_none() => End::Stopped("Its chat was removed.".into()),
                None => failed(None),
            }
        };
        self.jobs_end(number, end, over["tokens"].as_u64().unwrap_or_default(), window, cx);
    }

    /// Writes down how a run ended, and what that means for the job.
    fn jobs_end(&mut self, number: u64, end: End, tokens: u64, window: &mut Window, cx: &mut Context<Self>) {
        let j = &mut self.parts.jobs;
        // The next start finds what was at work, and says that Luma was closed.
        let Some(at) = j.runs.iter().position(|r| r.line.id == number).filter(|_| !j.closing) else { return };
        let Run { mut line, night, swarm, text, cause, .. } = j.runs.remove(at);
        let (now, id, chat, untold) = (now(), line.job.clone(), line.chat.clone(), j.untold(night));
        let today = rules::today(now, &wall);
        // One that never began changed nothing itself.
        if !chat.is_empty() {
            j.deaf.insert(id.clone(), now + DEAF);
        }
        let (state, mut why) = (end.state(), end.why());
        let (well, by_hand) = (matches!(end, End::Done(_) | End::Quiet), matches!(end, End::Stopped(_)));
        let mut again = false;
        let Saved { jobs, night: list } = &mut j.kept.now;
        if let Some(job) = jobs.iter_mut().find(|j| j.id == id) {
            let past = &mut job.past;
            // Whether that was all it was set for. The person may have changed it meanwhile.
            let once = cause != Cause::Hand && match job.when {
                When::Once { .. } => past.next.is_none(),
                When::Ends { .. } => !job.on,
                _ => false,
            };
            past.held = None;
            past.cut &= !well && !matches!(end, End::Refused);
            match &end {
                End::Done(_) | End::Quiet => (past.failed, past.waits, past.off) = (vec![], 0, String::new()),
                // The same words would only be refused again, and no other model gets them.
                End::Refused if text != job.text => past.refused = text.clone(),
                End::Refused => (past.refused, job.on, past.off) = (text.clone(), false, "A model refused this. Luma does not ask again by itself.".into()),
                End::Barred(why) => (job.on, past.off) = (false, why.clone()),
                _ if once => past.off = why.clone(),
                End::Held(_, until) if night.is_some() => {
                    let at = next_try(now, *until, past.waits);
                    if at.is_some() {
                        (past.held, past.waits, past.night) = (at, past.waits + 1, None);
                        again = true;
                    }
                }
                End::Busy(_) if night.is_some() => {
                    (past.held, past.night) = (Some(now + LATER), None);
                    again = true;
                }
                _ => {}
            }
            if matches!(end, End::Failed(_) | End::Cut(_)) && rules::failed_again(&mut past.failed, today) {
                (job.on, past.off) = (false, format!("It failed on 3 different days. {why}"));
            }
            if well && (once || night.is_some() && !job.nightly && text == job.text) {
                past.done = Some(now);
            }
            job.on &= !once && past.done.is_none();
            // What it was for is only used up by a run that began.
            let later = match cause {
                Cause::Files(_) => " For what changed it runs tomorrow.",
                Cause::Version(..) => " For the new version it runs tomorrow.",
                _ => "",
            };
            if chat.is_empty() && by_hand && cause != Cause::Hand {
                rules::let_go(job, &cause, today, &wall);
            } else if chat.is_empty() && !later.is_empty() {
                rules::never_began(&mut job.past, today, &wall);
                why += if job.on { later } else { "" };
            }
        }
        if untold {
            list.at_work = list.at_work.saturating_sub(1);
            match &end {
                End::Refused => list.refused += 1,
                End::Held(..) if !again => list.held += 1,
                End::Held(..) | End::Busy(_) | End::Stopped(_) => {}
                _ => list.went(well),
            }
        }
        if !why.is_empty() {
            line.why = why.clone();
        }
        (line.state, line.ended, line.tokens) = (state, Some(now), tokens);
        let name = line.name.clone();
        // A chat that is busy is looked at every few minutes, which is nothing to write down.
        if !matches!(end, End::Busy(_)) || !again {
            self.jobs_put(line, window, cx);
        }
        self.jobs_keep(window, cx);
        let news = match state {
            State::Quiet => None,
            State::Done => Some(News::Done),
            _ if by_hand => None,
            _ => Some(News::Failed),
        };
        if let Some(news) = news {
            if !chat.is_empty() && !swarm {
                self.jobs_reveal(&id, &chat, window, cx);
                self.note_shown(&chat, news == News::Failed, &why, window, cx);
            }
            match () {
                // The morning tells of all of them together.
                _ if untold => if let Some(chat) = self.chats.iter_mut().find(|c| c.known.id == chat && c.known.own()) {
                    chat.news = Some(news);
                },
                _ if chat.is_empty() => self.jobs_say(&id, &name, &why, news, window, cx),
                _ if !swarm => self.jobs_speak(&chat, &name, news, window, cx),
                _ if tells(&end) => {
                    self.jobs_tell(&id, &name, &why, news, window, cx);
                    self.jobs_ring(&chat, &name, news, window, cx);
                    self.note_cut(&chat, &why, window, cx);
                }
                _ => {}
            }
        }
        // The next one begins without a pause, in which the computer could go to sleep. After one that could not even start,
        // the list goes on by itself.
        if night.is_some() && !chat.is_empty() {
            self.jobs_by_night(now, window, cx);
        }
    }

    /// Notes something about a job that did not run.
    pub(super) fn jobs_note(&mut self, id: &str, planned: u64, state: State, why: String, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.jobs_find(id).map_or("Night list".to_string(), |j| j.name.clone());
        let (now, j) = (now(), &mut self.parts.jobs);
        j.last = now.max(j.last + 1);
        self.jobs_put(Line { id: self.parts.jobs.last, job: id.into(), name, planned, started: now, ended: Some(now), why, state, chat: String::new(), tokens: 0, said: String::new() }, window, cx);
    }

    fn jobs_put(&mut self, line: Line, window: &mut Window, cx: &mut Context<Self>) {
        self.jobs_ask(json!({ "op": "job_put", "run": line }), window, cx, |this, runs, window, cx| this.jobs_listed(runs, window, cx));
        cx.notify();
    }

    /// Puts the chat of a run into the list of chats, and gives its name. Of each job only the latest stays there, unless
    /// the person wrote in it, also what is not sent yet, kept it at the top or has it open. The others are found in the list
    /// of runs.
    pub(super) fn jobs_reveal(&mut self, job: &str, chat: &str, window: &mut Window, cx: &mut Context<Self>) -> String {
        let Some(known) = self.saved.chats.iter().find(|c| c.id == chat).cloned() else { return String::new() };
        let job = if job.is_empty() { self.parts.jobs.runs.iter().find(|r| r.line.chat == chat).map(|r| r.line.job.clone()).unwrap_or_default() } else { job.into() };
        if known.hidden && known.origin == ID {
            self.alter(chat, |k| k.hidden = false, window, cx);
            let before = self.parts.jobs.job(&job).map(|j| std::mem::replace(&mut j.past.shown, chat.into())).unwrap_or_default();
            let seen = self.current == before || self.phone.watched().contains(&before) || self.chats.iter().any(|c| c.known.id == before && self.wrote(c, cx));
            if self.saved.chats.iter().any(|c| c.id == before && c.origin == ID && !c.pinned) && !seen {
                self.alter(&before, |k| k.hidden = true, window, cx);
            }
            self.jobs_keep(window, cx);
        }
        known.title
    }

    /// Tells of a chat the way all chats are told of, which nobody else did for this one.
    fn jobs_speak(&mut self, chat: &str, title: &str, news: News, window: &mut Window, cx: &mut Context<Self>) {
        self.jobs_hush(chat, false);
        self.chat_news(chat, news, window, cx);
        self.jobs_ring(chat, title, news, window, cx);
        self.jobs_hush(chat, true);
    }

    /// Rings the phones about a chat or a swarm.
    pub(super) fn jobs_ring(&mut self, id: &str, title: &str, news: News, window: &mut Window, cx: &mut Context<Self>) {
        let (at, chat) = if id.starts_with(MARK) { (format!("team/{id}"), "") } else { (format!("chat/{id}"), id) };
        self.ring(at, chat, title, news, window, cx);
    }

    /// Tells the person about jobs that have no chat to open, also on their phones.
    pub(super) fn jobs_say(&mut self, about: &str, title: &str, body: &str, news: News, window: &mut Window, cx: &mut Context<Self>) {
        self.jobs_tell(about, title, body, news, window, cx);
        self.ring(ID.into(), "", title, news, window, cx);
    }

    /// A notice of Windows about jobs that have no chat to open. Its button opens the page. A newer one takes the place of
    /// the last about the same.
    pub(super) fn jobs_tell(&self, about: &str, title: &str, body: &str, news: News, window: &Window, cx: &App) {
        let seen = window.is_window_active() && self.page == Page::More(ID);
        if wanted(news, seen, self.saved.notices) {
            self.notice(&format!("{ID}-{about}"), title, &crate::chat::mild(body), vec![(format!("{ID}:look"), "Show")], cx);
        }
    }

    /// The person wants it now, also if it is switched off.
    pub(super) fn jobs_run_now(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) -> Result<(), String> {
        if self.jobs_works(id) {
            return Err("This job is at work already.".into());
        }
        let job = self.jobs_find(id).ok_or("This job is not there any more.")?;
        if let Some(hold) = self.jobs_in_the_way(job) {
            return Err(hold.why().into());
        }
        self.jobs_allowed(job).map_err(|end| end.why())?;
        match self.parts.jobs.queue.iter_mut().find(|w| w.job == id) {
            // It has waited already, and is looked at once more now.
            Some(waits) => waits.after = 0,
            None => self.parts.jobs.queue.push(Waits::new(id, now(), Cause::Hand, now())),
        }
        self.jobs_by_queue(now(), window, cx);
        cx.notify();
        // One that was lined up before goes on waiting for its plan.
        match self.parts.jobs.queue.iter().find(|w| w.job == id).and_then(|w| w.why.as_ref()) {
            Some(hold) => Err(hold.why().into()),
            None => Ok(()),
        }
    }

    pub(super) fn jobs_stop(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) -> Result<(), String> {
        let waited: Vec<_> = self.parts.jobs.queue.extract_if(.., |w| w.job == id).collect();
        self.jobs_unqueued(id, window, cx);
        if let Some(waits) = waited.iter().find(|w| w.cause != Cause::Hand) {
            self.parts.jobs.job(id).into_iter().for_each(|job| rules::let_go(job, &waits.cause, rules::today(now(), &wall), &wall));
            self.jobs_unheard(id);
            self.jobs_keep(window, cx);
        }
        let run = self.parts.jobs.runs.iter().find(|r| r.line.job == id).map(|r| (r.line.id, r.stopped.is_some()));
        match run {
            Some((number, false)) => self.jobs_halt(number, End::Stopped(BY_YOU.into()), window, cx),
            // It is stopping.
            Some(_) => {}
            None if waited.is_empty() => return Err("This job is not at work any more.".into()),
            None => {}
        }
        cx.notify();
        Ok(())
    }

    /// Switches a job on or off. What is at work goes on.
    pub(super) fn jobs_switch(&mut self, id: &str, on: bool, window: &mut Window, cx: &mut Context<Self>) -> Result<(), String> {
        let job = self.jobs_find(id).ok_or("This job is not there any more.")?;
        if on {
            self.jobs_allowed(job).map_err(|end| end.why())?;
            if matches!(job.when, When::Once { .. }) && rules::next(&job.when, 0, now(), &wall).is_none() {
                return Err("Its time has passed. Set a new one first.".into());
            }
            if let When::Ends { program } = &job.when && Running::new(program).is_none() {
                return Err(not_running(program));
            }
        }
        if !on {
            self.parts.jobs.queue.retain(|w| w.job != id || w.cause == Cause::Hand);
        }
        if let Some(job) = self.parts.jobs.job(id) {
            (job.on, job.past) = (on, job.past.anew(now()));
        }
        self.parts.jobs.watching.remove(id);
        self.jobs_keep(window, cx);
        Ok(())
    }

    /// What is lost if Luma ends now.
    pub(super) fn jobs_lose(&self, cx: &App) -> Option<String> {
        let j = &self.parts.jobs;
        let writes = j.form.iter().chain(&j.left).any(|form| form.typed(cx)).then(|| "The job you are writing is not saved. Closing throws it away.".to_string());
        let works = (!j.runs.is_empty()).then(|| "A job is at work. Closing stops it.".to_string());
        let waits = (!j.queue.is_empty()).then(|| "A job still waits for its turn. It does not run while Luma is closed.".to_string());
        let soon = if works.is_some() || waits.is_some() { None } else { self.jobs_soon() };
        losses([writes, works, waits, soon])
    }

    /// Which job would run soon if Luma stayed open.
    fn jobs_soon(&self) -> Option<String> {
        /// So far ahead a job counts as one the person relies on.
        const SOON: u64 = 12 * rules::HOUR;
        let now = now();
        let on = || self.parts.jobs.kept.now.jobs.iter().filter(|j| j.on);
        let next = on().filter_map(|j| Some((j.past.next.filter(|at| *at < now + SOON)?, &j.name))).min();
        match next {
            Some((at, name)) => Some(format!("The job {name} is set for {}. It does not run while Luma is closed.", wait::clock(at, now))),
            None => on().any(|j| j.at_night()).then(|| "Jobs are on the list for the night. They do not run while Luma is closed.".into()),
        }
    }

    /// What the menu of a chat offers.
    pub(super) fn jobs_chat_menu(&self, id: &str, rows: Rows) -> Rows {
        if !self.saved.chats.iter().any(|c| c.id == id && c.own()) {
            return rows;
        }
        let id = id.to_string();
        rows.add("Tonight…", move |this, window, cx| this.jobs_tonight(&id, window, cx))
    }
}

#[cfg(test)]
mod tests {
    use super::{End, Hold, Job, Stands, may_start, tells};

    #[test]
    fn a_job_starts_only_as_it_was_meant() {
        let job = Job { skill: Some(vec!["a1".into(), "kit/desk".into()]), ..Default::default() };
        let whose = |id: &str, from: &str| vec![id.to_string(), from.to_string()];
        let now = |way: Option<Hold>, there: bool, whose: Vec<String>| may_start(&job, Stands { way, there, whose });
        assert!(now(None, true, whose("a1", "kit/desk")).is_ok() && now(None, true, vec![]).is_ok());
        assert!(matches!(now(None, true, whose("c3", "ben/draft")), Err(End::Failed(why)) if why.starts_with("The name it begins with leads to another skill now.")));
        assert!(matches!(now(None, false, vec![]), Err(End::Failed(why)) if why.ends_with("is not there.")));
        assert!(matches!(now(Some(Hold::Way { short: "Waits", why: "Its chat is at work.".into() }), true, whose("c3", "ben/draft")), Err(End::Busy(why)) if why == "Its chat is at work."));
    }

    #[test]
    fn a_swarm_that_its_job_stopped_is_told_of() {
        assert!(tells(&End::Cut("It worked for an hour.".into())) && tells(&End::Held("The plan is used up.".into(), None)));
        for end in [End::Done(String::new()), End::Failed("No.".into()), End::Refused, End::Stopped("You stopped it.".into())] {
            assert!(!tells(&end));
        }
    }
}
