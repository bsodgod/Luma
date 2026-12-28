//! Swarms and single agents, as a phone gets them, and what it may do with them.
//!
//! A phone starts no single agents: those run with nobody to ask.

use super::wait::{Way, needs_you};
use super::{AWAY, and_also, now, phase, place, plan};
use crate::{Luma, folders};
use crate::chat::{Chat, mild};
use crate::look::{count, folder, maker};
use crate::omp::Mode;
use crate::phone::{Back, NOT_ALL, UNKNOWN, fingerprint};
use crate::squad::{Phase, SIZES, Squad, State, Wish};
use crate::swarm::{Run, cost};
use gpui_kit::{Context, Window};
use serde_json::{Value, json};

/// Swarms in the list. One at work is always in it.
const LISTED: usize = 60;
/// Letters of a goal.
const LONGEST: usize = 20_000;
/// A phone that did not hear that its swarm began asks again. For this long, in milliseconds, that is not a second swarm.
const TWICE: u64 = 60_000;

/// Nothing for an agent whose route has no model now.
fn color(model: &str) -> String {
    if model.is_empty() { String::new() } else { format!("#{:06x}", maker(model)) }
}

/// What a phone calls a folder. Its path would tell the person's name.
fn folder_id(path: &str) -> Option<String> {
    fingerprint(path).map(|all| all[..16].into())
}

/// The part after the account.
fn short(model: &str) -> &str {
    model.split_once('/').map_or(model, |(_, name)| name)
}

/// The start of a text.
fn cut(text: &str, most: usize) -> String {
    text.char_indices().nth(most).map_or_else(|| text.into(), |(at, _)| format!("{}…", &text[..at]))
}

/// The end of a text.
fn tail(text: &str, most: usize) -> String {
    text.char_indices().rev().nth(most).map_or_else(|| text.into(), |(at, c)| format!("…{}", &text[at + c.len_utf8()..]))
}

/// The buttons for something that waits or failed. The phone says back what stands in "do".
fn ways(all: Vec<Way>) -> Vec<Value> {
    all.into_iter().map(|w| json!({ "do": w.what, "name": w.name, "main": w.main, "off": w.off })).collect()
}

fn tokens(all: u64) -> String {
    if all == 0 { String::new() } else { count(all) }
}

/// What the agents may do, by the phone's word for it.
fn mode(word: &Value, all: bool) -> Result<Mode, String> {
    match serde_json::from_value(word.clone()) {
        Ok(Mode::Full) if !all => Err(NOT_ALL.into()),
        Ok(mode) => Ok(mode),
        Err(_) => Err("Choose what the agents may do.".into()),
    }
}

/// All of a single agent's run.
fn whole(run: &Run) -> Value {
    let model = format!("{}/{}", run.provider, run.model);
    let took = if run.running() || run.duration_ms > 0 { run.took() } else { String::new() };
    let steps: Vec<_> = run.steps[run.steps.len().saturating_sub(200)..].iter().map(|s| json!({ "what": s.what, "text": mild(&cut(&s.summary, 500)) })).collect();
    json!({
        "title": run.title(), "state": run.status, "model": run.model, "color": color(&model), "prompt": cut(if run.prompt.is_empty() { &run.prompt_preview } else { &run.prompt }, 10_000),
        "output": tail(&run.output, 60_000), "steps": steps, "took": took, "tokens": tokens(run.tokens.total()), "cost": if run.cost_usd > 0. { cost(run.cost_usd) } else { String::new() },
    })
}

impl Luma {
    /// The folders Luma knows, the latest first.
    fn swarm_folders(&self) -> Vec<&String> {
        let mut all = vec![];
        for path in self.saved.projects.iter().chain(self.saved.chats.iter().map(|c| &c.project)) {
            if !path.is_empty() && !all.contains(&path) {
                all.push(path);
            }
        }
        all
    }

    fn told_squad(&self, s: &Squad) -> Value {
        let like = |states: &[State]| s.agents.iter().filter(|a| states.contains(&a.state)).count();
        let asks = self.chats.iter().filter(|c| c.asking() && place(&c.known.swarm).is_some_and(|(id, _)| id == s.id)).count();
        let agents: Vec<_> = s.members().enumerate().map(|(who, m)| json!({ "state": s.state(who), "color": color(&m.model) })).collect();
        json!({
            "id": s.id, "goal": cut(&s.goal, 300), "folder": folder(&s.project), "folder_id": folder_id(&s.project), "state": s.phase, "line": phase(s), "active": s.active(), "waits": needs_you(s), "paused": s.phase == Phase::Paused, "at": s.at,
            // How many it takes is only known once there is a plan.
            "size": if s.agents.is_empty() { s.size } else { s.agents.len() },
            "done": like(&[State::Done]), "working": like(&[State::Running]), "failed": like(&[State::Failed, State::Skipped]), "mode_name": s.mode.name(), "asks": asks, "agents": agents,
        })
    }

    /// What a new swarm can be started with.
    fn told_squad_start(&self) -> Value {
        let (ways, folders, all) = (self.ready_ways(), self.swarm_folders(), self.phone_gives_all());
        let lead = self.lead_way(&ways);
        let why = match lead {
            _ if folders.is_empty() => "Luma has no folder yet. Open one on the PC first.",
            None if !self.loaded => self.no_start(false, true),
            None if !self.state.snapshot.omp.installed => "OMP is missing on the PC. Install it there first.",
            None => self.no_lead(),
            Some(_) => "",
        };
        let modes = Mode::ALL.into_iter().filter(|m| all || *m != Mode::Full).map(|m| json!({ "id": m, "name": m.name(), "about": m.about() }));
        let leads = ways.iter().map(|w| json!({ "id": w.id, "name": w.name, "model": short(&w.model), "color": color(&w.model), "paid": w.paid, "ask": self.key_instead(Some(&w.id), true) }));
        let ask = ways.first().and_then(|w| self.key_instead(Some(&w.id), false));
        let first = self.saved.project.as_ref().filter(|p| folders.contains(p)).or(folders.first().copied());
        json!({
            "sizes": SIZES, "size": self.board.size, "plan_first": self.board.plan.sizes(), "apart": self.board.plan.apart(), "modes": modes.collect::<Vec<_>>(), "mode": if self.board.mode == Mode::Full && !all { Mode::Ask } else { self.board.mode },
            "leads": leads.collect::<Vec<_>>(), "lead": lead.map(|w| w.id), "folders": folders.iter().map(|p| json!({ "id": folder_id(p), "name": folder(p), "busy": self.board.at_work(p) })).collect::<Vec<_>>(), "ask": ask,
            "folder": first.and_then(|p| folder_id(p)), "many": self.watch_many(), "why": why,
        })
    }

    pub fn told_board(&self) -> Value {
        let teams: Vec<_> = self.board.all.iter().enumerate().filter(|(i, s)| *i < LISTED || !s.over()).map(|(_, s)| self.told_squad(s)).collect();
        let run = |r: &Run| {
            let line = if r.current_action.is_empty() { &r.prompt_preview } else { &r.current_action };
            json!({
                "id": r.id, "title": cut(r.title(), 120), "state": r.status, "line": cut(line, 200), "color": color(&format!("{}/{}", r.provider, r.model)),
                "at": r.start().map(|at| at * 1000), "stop": r.running() && !r.inside_omp(),
            })
        };
        let runs: Vec<_> = self.state.snapshot.runs_summary.runs.iter().filter(|r| !r.ours()).map(run).collect();
        json!({ "teams": teams, "runs": runs, "start": self.told_squad_start() })
    }

    /// Where a swarm stands, and the skills that the person picked for it.
    fn team_line(&self, s: &Squad) -> String {
        let now = if let Some(what) = self.board.readying(s) { what.into() } else if self.board.waits_for_folder(s) { AWAY.into() } else { phase(s) };
        self.skill_words(s).map_or(now.clone(), |with| mild(&format!("{now}, {with}")))
    }

    pub fn told_team(&self, id: &str) -> Value {
        let Some(s) = self.board.find(id) else { return json!({ "gone": true }) };
        let agents: Vec<_> = (0..=s.agents.len()).filter_map(|who| self.told_member(s, who)).collect();
        let bar = self.wait_bar(s).map(|b| json!({ "text": b.text, "note": b.note, "asks": needs_you(s), "ways": ways(b.ways) }));
        json!({
            "id": s.id, "goal": cut(&s.goal, LONGEST), "earlier": s.earlier.is_some(), "folder": folder(&s.project), "folder_id": folder_id(&s.project), "state": s.phase, "line": self.team_line(s), "active": s.active(), "over": s.over(), "follow": s.can_follow(), "old_plan": s.plans_again(), "at": s.at, "bar": bar,
            "plan": s.shows_plan().then(|| self.told_plan(s)), "mode_name": s.mode.name(), "error": s.error.as_deref().map(mild), "stopped": s.stopped(), "story": match s.summary() {
                "" => String::new(),
                said if s.phase == Phase::Done => cut(said, 60_000),
                said => format!("From before the last round:\n\n{}", cut(said, 60_000)),
            }, "agents": agents,
            "watch": self.watch_told(s), "ran": self.ran_told_swarm(s),
        })
    }

    /// What a plan would take, and what its agents can be moved to.
    fn told_plan(&self, s: &Squad) -> Value {
        let answers = self.plan_shares(s).into_iter().map(|a| {
            let left = a.left.map_or_else(|| if a.paid == "API key" { a.paid } else { "limits not known" }.into(), |l| l.text());
            json!({ "name": a.name, "n": a.answers, "left": left, "color": color(&a.model) })
        });
        let routes = self.ready_ways().into_iter().map(|w| json!({ "id": w.id, "name": w.name, "model": short(&w.model), "color": color(&w.model), "paid": w.paid }));
        json!({ "draft": s.draft, "answers": answers.collect::<Vec<_>>(), "routes": routes.collect::<Vec<_>>() })
    }

    fn told_member(&self, s: &Squad, who: usize) -> Option<Value> {
        let (m, state, run) = (s.member(who)?, s.state(who)?, self.member_run(s, who)?);
        let chat = self.chats.iter().find(|c| !m.chat.is_empty() && c.known.id == m.chat);
        let live = chat.filter(|c| c.running()).and_then(Chat::outcome).map(|o| o.reply).filter(|r| !r.is_empty());
        // What a part that failed can be tried with.
        let with = if who > 0 && s.can_again(who) { self.part_models(&m.model) } else { vec![] };
        let with: Vec<_> = with.into_iter().map(|(model, paid)| json!({ "id": model, "name": short(&model), "color": color(&model), "paid": paid })).collect();
        let doing = if matches!(state, State::Waiting | State::Running) { run.current_action.as_str() } else { "" };
        let planned = who > 0 && s.shows_plan();
        // The line at the top of a small phone has no room for all of them.
        let task = if who == 0 { self.skill_words(s).map_or(String::new(), |with| mild(&format!("{}.", with.replacen('w', "W", 1)))) } else { m.task.clone() };
        Some(json!({
            // What can be changed there has to be all there.
            "who": who, "title": m.title, "task": if planned { task } else { cut(&task, 1500) }, "route": planned.then_some(&m.route), "after": if planned { plan::after(s, m) } else { vec![] }, "lost": m.lost, "state": state, "model": short(&m.model), "color": color(&m.model), "chat": m.chat,
            "reply": tail(live.as_deref().unwrap_or(&m.reply).trim(), 1200), "error": if m.refused { Some(run.current_action.clone()) } else { m.error.as_deref().map(mild) }, "doing": mild(doing),
            "ways": ways(self.part_ways(s, who)), "with": with, "behind": s.held_up(who), "undecided": m.undecided() && !s.over(), "own": m.own, "declined": (m.state == State::Done && m.declined && !m.own).then(|| m.in_part()), "took": (m.started > 0).then_some(run.duration_ms / 1000),
            "tokens": tokens(run.tokens.total()), "asks": chat.is_some_and(Chat::asking), "watch": self.watch_told_member(s, who),
        }))
    }

    pub fn team_from_phone(&mut self, what: &str, with: &Value, back: Back, window: &mut Window, cx: &mut Context<Self>) {
        if what == "start" {
            return back.give(self.squad_from_phone(with, window, cx).map(|id| json!({ "id": id })));
        }
        let id = with["id"].as_str().unwrap_or_default();
        let Some(s) = self.board.find(id) else { return back.no("This swarm is no longer in the list.") };
        let who = with["who"].as_u64().and_then(|n| usize::try_from(n).ok()).filter(|n| *n <= s.agents.len());
        let one = who.map(|who| format!("{id}/{who}")).unwrap_or_default();
        let works = who.and_then(|who| s.member(who)).is_some_and(|m| m.state == State::Running);
        // What sets agents to work with full access needs the same yes from the PC as a new swarm with it.
        let full = s.mode == Mode::Full || s.members().any(|m| m.mode == Some(Mode::Full));
        if full && !self.phone_gives_all() && matches!(what, "go" | "then" | "other" | "again" | "leave" | "write" | "plan" | "change") {
            return back.no(NOT_ALL);
        }
        // A plan is started or changed only as the phone showed it.
        if s.shows_plan() && matches!(what, "go" | "plan" | "change") && with["draft"] != s.draft {
            return back.no("The plan has changed meanwhile. Look at it again.");
        }
        // What it would use may have changed since the phone drew the button, also to something that costs extra.
        if what == "other" && !self.wait_bar(s).is_some_and(|b| b.ways.iter().any(|w| w.what == "other" && with["name"] == w.name.as_str())) {
            return back.no("The other model has changed meanwhile. Look at the button again.");
        }
        match (what, !s.over()) {
            ("stop" | "stop_one", false) => return back.no("This swarm is over already."),
            ("stop", true) => self.end_squad(id, window, cx),
            ("stop_one", true) if works => self.stop_member(&one, window, cx),
            ("stop_one", true) => return back.no("This agent is not at work now."),
            ("remove", true) => return back.no("This swarm is not over yet. Stop it first."),
            ("remove", false) if s.kept_apart() => return back.no("Its changes wait in a copy. Apply or discard them first."),
            ("remove", false) => self.drop_squads(|s| s.id == id),
            ("plan", true) => {
                let but = with["text"].as_str().unwrap_or_default();
                if but.chars().count() > LONGEST {
                    return back.no("This is too long from a phone.");
                }
                return back.done(self.plan_again(id, but, window, cx));
            }
            ("change", true) => {
                let Some(m) = who.filter(|who| *who > 0).and_then(|who| s.member(who)) else { return back.no(UNKNOWN) };
                let text = |key: &str, now: &str| with[key].as_str().unwrap_or(now).to_string();
                let wish = Wish { title: m.title.clone(), task: text("task", &m.task), route: text("route", &m.route), after: m.after.clone() };
                if wish.task.chars().count() > LONGEST {
                    return back.no("This is too long from a phone.");
                }
                return back.done(self.put_in_plan(id, who.map(|who| who - 1), wish, window, cx));
            }
            ("go" | "then" | "stay" | "other" | "pause" | "old", _) => return back.done(self.go_way(id, what, window, cx)),
            ("again" | "leave" | "write", _) => {
                let Some(who) = who else { return back.no(UNKNOWN) };
                let with = with[if what == "write" { "text" } else { "model" }].as_str().map(String::from);
                if what == "write" && with.as_ref().is_some_and(|t| t.chars().count() > LONGEST) {
                    return back.no("This is too long from a phone.");
                }
                return back.done(self.part_way(id, who, what, with, window, cx));
            }
            ("open", _) => {
                let Some(known) = self.member_chat(&one) else { return back.no("This agent has not begun, so it has no chat yet.") };
                let chat = known.id.clone();
                if self.chat_mut(&chat).is_none() {
                    self.open_kept(known, window, cx);
                }
                return back.give(Ok(json!({ "chat": chat })));
            }
            _ => return back.no(UNKNOWN),
        }
        back.done(Ok(()));
    }

    /// Starts a swarm with what the phone chose. The form on the PC stays as it is.
    fn squad_from_phone(&mut self, with: &Value, window: &mut Window, cx: &mut Context<Self>) -> Result<String, String> {
        let text = |key: &str| with[key].as_str().unwrap_or_default().trim();
        let project = self.swarm_folders().into_iter().find(|p| folder_id(p).is_some_and(|id| id == text("folder"))).cloned().ok_or("Luma does not know this folder any more. Open it on the PC first.")?;
        if folders::look(&project) != folders::Is::There {
            return Err("This folder is gone from the PC.".into());
        }
        let mode = mode(&with["mode"], self.phone_gives_all())?;
        let size = SIZES.into_iter().find(|n| with["size"] == *n).ok_or("Choose how many agents there may be.")?;
        let ways = self.ready_ways();
        let lead = if text("lead").is_empty() { self.lead_way(&ways) } else { ways.into_iter().find(|w| w.id == text("lead")) };
        let lead = lead.ok_or("This lead has no model now. Choose another one.")?;
        let from = match text("from") {
            "" => None,
            id => Some(self.board.find(id).filter(|s| s.can_follow() && s.project == project).ok_or("There is no going on from this swarm.")?.id.clone()),
        };
        let (goal, skill) = self.goal_skill(text("goal"))?;
        if goal.chars().count() > LONGEST {
            return Err("This is too long for a goal from a phone.".into());
        }
        let skills = and_also(from.as_deref().and_then(|id| self.board.find(id)).map(|s| self.skills_there(&s.with, s.at)).unwrap_or_default(), skill);
        let same = |s: &&Squad| !s.over() && now().saturating_sub(s.at) < TWICE && s.project == project && (s.mode, s.size, &s.lead.route) == (mode, size, &lead.id) && s.earlier.is_some() == from.is_some() && s.apart.is_some() == (with["apart"] == true && mode != Mode::Read) && (s.goal == goal || goal.is_empty()) && s.with == skills;
        if let Some(s) = self.board.all.iter().find(same) {
            return Ok(s.id.clone());
        }
        let first = with["plan_first"] == true;
        // Its page asks. One that was opened before the plan was signed out did not.
        if with["key"] != true && self.key_instead(Some(&lead.id), first).is_some() {
            return Err("This swarm would use an API key, which costs extra. Open the form again to say yes.".into());
        }
        let id = self.add_squad(project, goal, skills, mode, size, first, lead, from.as_deref())?;
        if with["apart"] == true {
            self.put_apart(&id);
        }
        self.go_on(&id, window, cx);
        match self.board.find(&id) {
            Some(s) if s.phase == Phase::Failed => Err(s.error.clone().unwrap_or_else(|| "The swarm could not start.".into())),
            _ => Ok(id),
        }
    }

    pub fn run_from_phone(&mut self, what: &str, with: &Value, back: Back, window: &mut Window, cx: &mut Context<Self>) {
        let runs = &self.state.snapshot.runs_summary.runs;
        let Some(run) = runs.iter().find(|r| with["id"] == r.id.as_str() && !r.ours()) else { return back.no("This agent is no longer in the list.") };
        match what {
            "look" => self.request(json!({ "op": "run_detail", "args": { "id": run.id } }), window, cx, |_, answer, _, _| back.give(answer.map(|a| whole(&Run::from(a.data))))),
            "stop" if !run.running() => back.no("This agent is not at work any more."),
            "stop" if run.inside_omp() => back.no("It runs inside OMP, so it can only be stopped where it was started."),
            "stop" => {
                let args = json!({ "id": run.id, "project": self.state.snapshot.vault.active_project });
                self.request(json!({ "tool": "ai_hub_stop_run", "args": args }), window, cx, |this, answer, window, cx| {
                    back.done(answer.map(|_| ()));
                    this.refresh(window, cx);
                });
            }
            _ => back.no(UNKNOWN),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{NOT_ALL, cut, folder_id, mode, tail, whole};
    use crate::omp::Mode;
    use crate::swarm::Run;
    use serde_json::json;

    #[test]
    fn long_texts_keep_their_start_or_their_end() {
        assert_eq!((cut("äöü", 3), cut("äöü", 2)), ("äöü".into(), "äö…".into()));
        assert_eq!((tail("äöü", 3), tail("äöü", 2)), ("äöü".into(), "…öü".into()));
        assert_eq!((cut("", 1), tail("", 1)), (String::new(), String::new()));
    }

    #[test]
    fn full_access_needs_a_yes_from_the_pc() {
        assert_eq!((mode(&json!("read"), false), mode(&json!("ask"), false), mode(&json!("full"), true)), (Ok(Mode::Read), Ok(Mode::Ask), Ok(Mode::Full)));
        assert!(mode(&json!("full"), false).is_err_and(|why| why == NOT_ALL));
        assert!([json!("Full"), json!(null), json!(2), json!({ "full": null })].iter().all(|odd| mode(odd, false).is_err()));
    }

    #[test]
    fn a_folder_goes_without_its_path() {
        let id = folder_id(r"C:\Users\ann\work").unwrap();
        assert!(id.len() == 16 && id.bytes().all(|b| b.is_ascii_hexdigit()) && Some(id) != folder_id(r"C:\Users\ann\work2"));
    }

    #[test]
    fn a_run_is_told_with_its_steps() {
        let run = Run::from(json!({
            "id": "run-1", "taskId": "tidy", "status": "ok", "provider": "anthropic", "model": "claude-x", "durationMs": 61_500, "tokens": { "in": 1000, "out": 500 }, "costUsd": 0.12,
            "promptPreview": "Tidy", "outputTail": "Done.", "steps": [{ "tool": "read", "summary": "a.rs", "args": { "secret": 1 } }],
        }));
        let told = whole(&run);
        assert_eq!((&told["title"], &told["took"], &told["tokens"], &told["cost"], &told["prompt"]), (&json!("tidy"), &json!("1m 1s"), &json!("1.5k"), &json!("$0.12"), &json!("Tidy")));
        assert_eq!(told["steps"], json!([{ "what": "read", "text": "a.rs" }]));
        let bare = whole(&Run::from(json!({ "id": "run-2", "status": "waiting" })));
        assert_eq!((&bare["took"], &bare["tokens"], &bare["cost"], &bare["title"]), (&json!(""), &json!(""), &json!(""), &json!("run-2")));
    }
}
