//! A plan that waits for the person's yes, and what they can change in it before that.

use super::{Member, Pause, Phase, SIZES, Squad, State, Way, Why};
use serde_json::{Value, json};

/// The most agents a plan can have. The lead keeps to the number that was picked, the person may go beyond it.
pub const MOST: usize = SIZES[SIZES.len() - 1];
const REFUSED: &str = "The lead refused to plan it that way. This is the plan from before.";

/// An agent as the person wants it.
#[derive(Clone, Default)]
pub struct Wish {
    pub title: String,
    pub task: String,
    pub route: String,
    pub after: Vec<usize>,
}

/// A title in one short line.
pub(super) fn title(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(80).collect()
}

/// The same agents, each behind those it waits for, and otherwise in the order they had. `after` holds places in the
/// list, so it is counted anew. None if some of them wait for each other in a circle.
fn in_order(agents: &[Member]) -> Option<Vec<Member>> {
    let mut order: Vec<usize> = vec![];
    while order.len() < agents.len() {
        order.push((0..agents.len()).find(|i| !order.contains(i) && agents[*i].after.iter().all(|n| order.contains(n)))?);
    }
    let place = |n: &usize| order.iter().position(|o| o == n);
    let moved = |i: &usize| {
        let mut after: Vec<_> = agents[*i].after.iter().filter_map(place).collect();
        after.sort_unstable();
        after.dedup();
        Member { after, ..agents[*i].clone() }
    };
    Some(order.iter().map(moved).collect())
}

impl Squad {
    /// It has a plan, and no agent starts before the person says so.
    pub fn shows_plan(&self) -> bool {
        self.phase == Phase::Paused && self.pause.as_ref().is_some_and(|p| p.why == Why::Plan)
    }

    fn show_plan(&mut self) {
        self.draft += 1;
        (self.phase, self.pause) = (Phase::Paused, Some(Pause { why: Why::Plan, before: Phase::Working, ..Default::default() }));
    }

    /// The lead made a plan.
    pub(super) fn planned(&mut self, agents: Vec<Member>) {
        (self.agents, self.but, self.old_plan) = (agents, None, vec![]);
        if self.plan_first { self.show_plan() } else { self.turn(Phase::Working) }
    }

    /// The lead made none. That is the end, unless the person already had one that they wanted to be different.
    pub(super) fn no_plan(&mut self, why: String) {
        if self.old_plan.is_empty() {
            return self.fail(why);
        }
        // Nobody asks for that again, and the plan from before it did not refuse.
        let refused = std::mem::take(&mut self.lead.refused);
        self.leave_chat |= refused;
        self.keep_plan();
        self.error = Some(if refused { REFUSED.into() } else { format!("{} This is the plan from before.", why.trim_end()) });
    }

    /// The lead makes another plan than the one that the person has.
    pub fn plans_again(&self) -> bool {
        self.stage() == Phase::Planning && !self.old_plan.is_empty()
    }

    /// Gives up on another plan. The one from before is there again.
    pub fn keep_plan(&mut self) {
        self.agents = std::mem::take(&mut self.old_plan);
        (self.but, self.wrong, self.error) = (None, None, None);
        (self.lead.state, self.lead.error, self.lead.cut) = (State::Done, None, None);
        self.show_plan();
    }

    /// The lead is due to hear that its plan cannot be used.
    pub fn second_try(&self) -> bool {
        self.stage() == Phase::Planning && self.wrong.is_some() && self.lead.state == State::Waiting
    }

    /// The history found that the lead refused, in words that were no plan, or `whole` instead of joining the parts. Says
    /// whether that changes anything.
    pub(super) fn lead_refused(&mut self, whole: bool) -> bool {
        if self.second_try() {
            (self.lead.refused, self.lead.state) = (true, State::Failed);
            self.no_plan("The lead refused to plan this.".into());
        } else if self.shows_plan() && self.error.is_some() && !self.leave_chat {
            // It was the second try, and the plan from before is there already.
            (self.leave_chat, self.error) = (true, Some(REFUSED.into()));
        } else if self.phase == Phase::Failed && self.agents.is_empty() && !self.lead.refused {
            (self.lead.refused, self.error) = (true, Some("The lead refused to plan this.".into()));
        } else if self.phase == Phase::Done && whole && !self.lead.refused {
            self.lead.refused = true;
            self.fail("The lead refused to join the parts. What the agents did is still there.".into());
        } else {
            return false;
        }
        true
    }

    /// Gives each agent the model that its route has now, or none if it has none any more. Says whether one is new.
    pub fn fit(&mut self, ways: &[Way]) -> bool {
        let mut new = false;
        for a in &mut self.agents {
            let model = ways.iter().find(|w| w.id == a.route).map_or("", |w| &w.model);
            if a.model != model {
                (a.model, new) = (model.into(), true);
            }
        }
        self.draft += u32::from(new);
        new
    }

    /// Lets the agents begin, if the plan can still be done the way it is shown.
    pub fn start_plan(&mut self, ways: &[Way]) -> Result<(), String> {
        for a in &self.agents {
            match ways.iter().find(|w| w.id == a.route) {
                None => return Err(format!("\u{201c}{}\u{201d} has no model now. Pick another route for it.", a.title)),
                Some(w) if w.model != a.model => return Err("A route has another model now. Look at the plan once more.".into()),
                _ => {}
            }
        }
        self.agents.iter_mut().for_each(|a| a.lost.clear());
        self.error = None;
        self.resume();
        Ok(())
    }

    /// Has the lead plan once more. It gets two tries, as for the first plan.
    pub fn plan_again(&mut self, but: String) {
        self.resume();
        (self.phase, self.lead.state) = (Phase::Planning, State::Waiting);
        (self.old_plan, self.but) = (std::mem::take(&mut self.agents), Some(but));
        (self.wrong, self.error) = (None, None);
    }

    /// Puts an agent in the place of another, or as a new one behind all others. If it now waits for one that stands
    /// behind it, they change places.
    pub fn put_agent(&mut self, at: Option<usize>, wish: Wish, ways: &[Way]) -> Result<(), String> {
        let (name, task) = (title(&wish.title), wish.task.trim());
        if name.is_empty() {
            return Err("Give this agent a title.".into());
        }
        if task.is_empty() {
            return Err("Say what this agent should do.".into());
        }
        let way = ways.iter().find(|w| w.id == wish.route).ok_or("This route has no model now. Pick another one.")?;
        let agent = Member { title: name, task: task.into(), route: way.id.clone(), model: way.model.clone(), after: wish.after, ..Default::default() };
        let mut all = self.agents.clone();
        match at {
            None if all.len() >= MOST => return Err(format!("A swarm has at most {MOST} agents.")),
            None => all.push(agent),
            Some(i) => *all.get_mut(i).ok_or("This agent is not in the plan any more.")? = agent,
        }
        self.agents = in_order(&all).ok_or("These agents would wait for each other, so none of them could start.")?;
        self.size = self.size.max(self.agents.len());
        (self.error, self.draft) = (None, self.draft + 1);
        Ok(())
    }

    /// Takes an agent out. Those that were to wait for it no longer do. Gives back the plan as it was, or nothing if it
    /// was the only one.
    pub fn drop_agent(&mut self, i: usize) -> Option<Vec<Member>> {
        if self.agents.len() < 2 || i >= self.agents.len() {
            return None;
        }
        let before = self.agents.clone();
        let gone = self.agents.remove(i);
        for a in &mut self.agents {
            if a.after.contains(&i) {
                a.after.retain(|n| *n != i);
                a.lost.push(gone.title.clone());
            }
            a.after.iter_mut().filter(|n| **n > i).for_each(|n| *n -= 1);
        }
        (self.error, self.draft) = (None, self.draft + 1);
        Some(before)
    }

    /// Brings back the plan from before an agent was taken out.
    pub fn put_back(&mut self, plan: Vec<Member>) {
        (self.agents, self.draft) = (plan, self.draft + 1);
    }

    /// The agents by when they can start: first those that wait for nothing, then those that only wait for these.
    pub fn steps(&self) -> Vec<Vec<usize>> {
        let (mut steps, mut of): (Vec<Vec<usize>>, Vec<usize>) = (vec![], vec![]);
        for (i, a) in self.agents.iter().enumerate() {
            let step = a.after.iter().filter_map(|n| of.get(*n)).map(|s| s + 1).max().unwrap_or(0);
            of.push(step);
            if step == steps.len() {
                steps.push(vec![]);
            }
            steps[step].push(i);
        }
        steps
    }

    /// How many answers each account gives, the most first, with the models it uses for them: one for each agent, and the
    /// lead's when it joins the parts.
    pub fn answers(&self) -> Vec<(&str, usize, Vec<&str>)> {
        let mut all: Vec<(&str, usize, Vec<&str>)> = vec![];
        for model in self.agents.iter().chain([&self.lead]).map(|m| m.model.as_str()).filter(|m| !m.is_empty()) {
            let account = model.split('/').next().unwrap_or_default();
            let i = all.iter().position(|a| a.0 == account).unwrap_or_else(|| {
                all.push((account, 0, vec![]));
                all.len() - 1
            });
            all[i].1 += 1;
            if !all[i].2.contains(&model) {
                all[i].2.push(model);
            }
        }
        all.sort_by_key(|a| std::cmp::Reverse(a.1));
        all
    }

    /// The person may have changed the plan since the lead made it, so it goes along.
    pub(super) fn plan_again_prompt(&self, ways: &[Way]) -> String {
        let now: Vec<_> = self.old_plan.iter().map(|a| json!({ "title": a.title, "route": a.route, "task": a.task, "after": a.after })).collect();
        // In a new chat it does not stand above.
        let goal = if self.lead.chat.is_empty() { format!("<goal>\n{}\n</goal>\n\n", self.goal) } else { String::new() };
        format!("{goal}This is the plan as it stands now, with what the person changed in it by hand. Keep all that the change does not touch.\n\n{}\n\n{}", Value::from(now), self.plan_prompt(ways))
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Fault, Mode, Outcome, Phase, Squad, State, Way, Why};
    use super::{MOST, Wish, in_order};

    fn ways() -> Vec<Way> {
        let way = |id: &str, model: &str| Way { id: id.into(), name: id.into(), model: model.into(), ..Default::default() };
        vec![way("coding", "a/one"), way("testing", "b/two")]
    }

    fn said(state: State, reply: &str) -> Outcome {
        Outcome { state, reply: reply.into(), error: (state == State::Failed).then(|| "it broke.".into()), ..Default::default() }
    }

    const PLAN: &str = r#"[{"title": "Write", "route": "coding", "task": "a"}, {"title": "Read", "route": "coding", "task": "b"},
        {"title": "Test", "route": "testing", "task": "c", "after": [0]}, {"title": "Report", "route": "coding", "task": "d", "after": [1, 2]}]"#;

    /// One whose plan is shown to the person.
    fn shown() -> Squad {
        let mut s = Squad { goal: "a tool".into(), size: 4, plan_first: true, ..Default::default() };
        (s.lead.route, s.lead.model) = ("coding".into(), "a/one".into());
        s.due(8, &ways());
        s.ended(0, said(State::Done, PLAN), &ways());
        s
    }

    fn wish(title: &str, after: &[usize]) -> Wish {
        Wish { title: title.into(), task: "do it".into(), route: "coding".into(), after: after.into() }
    }

    /// The titles, each with those it waits for.
    fn told(s: &Squad) -> Vec<(&str, Vec<&str>)> {
        s.agents.iter().map(|a| (a.title.as_str(), a.after.iter().map(|n| s.agents[*n].title.as_str()).collect())).collect()
    }

    fn who(s: &mut Squad) -> Vec<usize> {
        s.due(8, &ways()).iter().map(|j| j.who).collect()
    }

    #[test]
    fn a_plan_that_is_shown_gives_no_work() {
        let mut s = shown();
        assert!(s.shows_plan() && s.agents.len() == 4 && who(&mut s).is_empty() && !s.active() && !s.over() && !s.at_work());
        // Closing changes nothing about it, and neither does a start.
        s.pause(Why::Closed);
        let mut s: Squad = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        s.pause(Why::Closed);
        assert!(s.shows_plan() && who(&mut s).is_empty());
        s.start_plan(&ways()).unwrap();
        assert_eq!((who(&mut s), s.phase), (vec![1, 2], Phase::Working));
    }

    #[test]
    fn without_the_wish_to_see_it_the_agents_start_at_once() {
        let mut s = Squad { size: 4, ..Default::default() };
        s.due(8, &ways());
        s.ended(0, said(State::Done, PLAN), &ways());
        assert!(!s.shows_plan() && s.phase == Phase::Working && who(&mut s) == [1, 2] && s.draft == 0);
        // And a swarm from before there was such a wish.
        let old: Squad = serde_json::from_str(r#"{ "id": "team-1", "phase": "planning", "size": 4, "lead": { "state": "running" } }"#).unwrap();
        assert!(!old.plan_first && old.old_plan.is_empty() && old.but.is_none());
    }

    #[test]
    fn a_plan_made_while_the_swarm_is_paused_is_shown_too() {
        let mut s = Squad { size: 4, plan_first: true, ..Default::default() };
        s.due(8, &ways());
        s.pause(Why::Asked);
        s.ended(0, said(State::Done, PLAN), &ways());
        assert!(s.shows_plan() && s.stage() == Phase::Working);
    }

    #[test]
    fn who_waited_for_one_that_is_gone_can_run() {
        let mut s = shown();
        let before = s.drop_agent(0).unwrap();
        assert_eq!(told(&s), [("Read", vec![]), ("Test", vec![]), ("Report", vec!["Read", "Test"])]);
        assert_eq!((s.agents[1].lost.clone(), s.agents[2].lost.len(), s.draft), (vec!["Write".to_string()], 0, 2));
        let mut other = s.clone();
        other.start_plan(&ways()).unwrap();
        assert!(who(&mut other) == [1, 2] && other.agents[1].lost.is_empty());
        s.put_back(before);
        assert_eq!(told(&s), told(&shown()));
        assert!(s.drop_agent(4).is_none());
        (0..3).for_each(|_| assert!(s.drop_agent(0).is_some()));
        assert!(s.drop_agent(0).is_none() && s.agents.len() == 1);
    }

    #[test]
    fn a_new_one_that_others_wait_for_moves_before_them() {
        let mut s = shown();
        s.put_agent(None, wish(" Look  around ", &[]), &ways()).unwrap();
        assert_eq!((told(&s)[4].clone(), s.size, s.agents[4].model.as_str()), (("Look around", vec![]), 5, "a/one"));
        s.put_agent(Some(0), wish("Write", &[4]), &ways()).unwrap();
        assert_eq!(told(&s), [("Read", vec![]), ("Look around", vec![]), ("Write", vec!["Look around"]), ("Test", vec!["Write"]), ("Report", vec!["Read", "Test"])]);
        // Later agents only wait for earlier ones, which the rest of the engine relies on.
        assert!(s.agents.iter().enumerate().all(|(i, a)| a.after.iter().all(|n| *n < i)));
        s.start_plan(&ways()).unwrap();
        assert_eq!(who(&mut s), [1, 2]);
    }

    #[test]
    fn a_circle_is_refused_and_so_is_half_an_agent() {
        let mut s = shown();
        let (was, draft) = (told(&shown()).len(), s.draft);
        // Write -> Test -> Report -> Write, one for itself, and one that is not there.
        for after in [vec![3], vec![0], vec![9]] {
            assert!(s.put_agent(Some(0), wish("Write", &after), &ways()).unwrap_err().contains("wait for each other"));
        }
        for odd in [wish(" ", &[]), Wish { task: "\n".into(), ..wish("x", &[]) }, Wish { route: "art".into(), ..wish("x", &[]) }] {
            assert!(s.put_agent(Some(0), odd, &ways()).is_err());
        }
        assert!(s.put_agent(Some(4), wish("x", &[]), &ways()).is_err());
        assert_eq!((told(&s), s.agents.len(), s.draft), (told(&shown()), was, draft));
        while s.agents.len() < MOST {
            s.put_agent(None, wish("more", &[]), &ways()).unwrap();
        }
        assert!(s.put_agent(None, wish("one too many", &[]), &ways()).is_err() && s.size == MOST);
    }

    #[test]
    fn a_plan_in_order_stays_as_it_is() {
        let s = shown();
        assert_eq!(in_order(&s.agents).unwrap(), s.agents);
        assert_eq!(s.steps(), [vec![0, 1], vec![2], vec![3]]);
        assert_eq!((s.held_by(0), s.held_by(1)), (vec![0, 2, 3], vec![1, 3]));
    }

    #[test]
    fn a_route_without_a_model_stops_the_start() {
        let mut s = shown();
        let left = &ways()[..1];
        assert!(s.start_plan(left).unwrap_err().starts_with("\u{201c}Test\u{201d} has no model now."));
        assert!(s.fit(left) && s.agents[2].model.is_empty() && !s.fit(left) && s.shows_plan());
        // Its route has another model now, which the person has not seen yet.
        let other = [Way { model: "c/three".into(), ..ways()[1].clone() }, ways()[0].clone()];
        assert!(s.start_plan(&other).unwrap_err().contains("another model") && s.shows_plan());
        assert!(s.fit(&other) && s.agents[2].model == "c/three" && s.start_plan(&other).is_ok());
    }

    #[test]
    fn the_lead_plans_again_with_what_the_person_said() {
        let mut s = shown();
        s.drop_agent(3);
        s.plan_again("/share, and no tests".into());
        assert!(s.phase == Phase::Planning && s.agents.is_empty() && s.active());
        let jobs = s.due(8, &ways());
        let job = &jobs[0];
        assert!(job.who == 0 && job.mode == Mode::Read && job.prompt.starts_with("Plan this again, with a change:\n\n/share, and no tests\n\n<swarm>\n"));
        assert!(job.prompt.contains(r#""title":"Test""#) && !job.prompt.contains("Report\"") && job.prompt.contains("testing (testing, b/two)"));
        // One that makes no sense gets a second try, as with the first plan.
        s.ended(0, said(State::Done, "hm"), &ways());
        assert!(s.due(8, &ways())[0].prompt.starts_with("That plan cannot be used"));
        s.ended(0, said(State::Done, r#"[{"title": "All", "route": "coding", "task": "t"}]"#), &ways());
        assert!(s.shows_plan() && told(&s) == [("All", vec![])] && s.but.is_none() && s.old_plan.is_empty());
    }

    #[test]
    fn without_a_better_plan_the_old_one_is_there_again() {
        let again = |out: Vec<Outcome>| {
            let mut s = shown();
            s.plan_again("fewer".into());
            for out in out {
                s.due(8, &ways());
                s.ended(0, out, &ways());
            }
            assert!(s.shows_plan() && told(&s) == told(&shown()) && s.lead.state == State::Done && !s.lead.refused && who(&mut s).is_empty());
            s.error.clone().unwrap()
        };
        assert_eq!(again(vec![said(State::Done, "hm"), said(State::Done, "hm")]), "The lead gave no usable plan: there is no JSON array at the end. This is the plan from before.");
        assert_eq!(again(vec![said(State::Failed, "")]), "The lead failed: it broke. This is the plan from before.");
        assert_eq!(again(vec![Outcome { fault: Fault::Refused, ..said(State::Failed, "") }]), "The lead refused to plan it that way. This is the plan from before.");
        // Stopping all of it is something else.
        let mut s = shown();
        s.plan_again("fewer".into());
        s.due(8, &ways());
        s.stop();
        s.ended(0, said(State::Cancelled, ""), &ways());
        assert_eq!(s.phase, Phase::Cancelled);
    }

    #[test]
    fn the_person_can_have_the_old_plan_back() {
        let back = |s: &Squad| s.shows_plan() && told(s) == told(&shown()) && (s.lead.state, &s.error, &s.but, s.old_plan.len()) == (State::Done, &None, &None, 0);
        let mut s = shown();
        assert!(!s.plans_again());
        s.plan_again("fewer".into());
        s.due(8, &ways());
        // While the lead is at it, it is stopped first.
        let mut stopped = s.clone();
        stopped.ended(0, said(State::Cancelled, ""), &ways());
        assert!(s.plans_again() && back(&stopped));
        // While it waits for a limit, nothing has to be stopped. What it refused before is still not read again.
        s.ended(0, Outcome { fault: Fault::Limit, ..said(State::Failed, "") }, &ways());
        assert!(s.due(8, &ways()).is_empty() && s.pause.as_ref().unwrap().why == Why::Limit && s.plans_again());
        s.leave_chat = true;
        s.keep_plan();
        assert!(back(&s) && s.leave_chat && !s.plans_again() && who(&mut s).is_empty());
        s.start_plan(&ways()).unwrap();
        assert_eq!(who(&mut s), [1, 2]);
    }

    #[test]
    fn a_lead_that_refuses_in_words_is_not_asked_again() {
        let no = |turn: u64| Outcome { turn: Some(turn), ..said(State::Done, "I can't help with that.") };
        let mut s = shown();
        s.lead.chat = "c".into();
        s.plan_again("something bad".into());
        s.due(8, &ways());
        s.ended(0, no(5), &ways());
        let mut later = s.clone();
        assert!(s.second_try() && !s.was_refused("c", 4, false) && !s.was_refused("x", 5, false) && s.was_refused("c", 5, false));
        assert!(s.shows_plan() && told(&s) == told(&shown()) && s.leave_chat && !s.lead.refused && s.error.as_ref().unwrap().starts_with("The lead refused to plan it that way."));
        assert!(!s.was_refused("c", 5, false) && who(&mut s).is_empty());
        // The first answer was only nonsense, and the second one refuses.
        later.due(8, &ways());
        later.ended(0, no(6), &ways());
        assert!(later.shows_plan() && !later.leave_chat && later.was_refused("c", 6, false) && later.leave_chat && later.error == s.error);
        // The very first plan has none from before.
        let mut first = Squad { size: 4, ..Default::default() };
        first.lead.chat = "c".into();
        first.due(8, &ways());
        first.ended(0, no(7), &ways());
        assert!(first.second_try() && first.was_refused("c", 7, false));
        assert!(first.phase == Phase::Failed && first.lead.refused && !first.can_again(0) && !first.can_follow() && who(&mut first).is_empty());
        // A plan with a word of refusal in it is a plan.
        let mut s = shown();
        (s.lead.chat, s.lead.turn) = ("c".into(), Some(8));
        assert!(!s.was_refused("c", 8, false) && !s.leave_chat);
    }

    #[test]
    fn a_change_that_was_cut_off_is_asked_for_again() {
        let cut_off = |cut: &dyn Fn(&mut Squad), why: Why| {
            let mut s = shown();
            s.plan_again("fewer".into());
            s.due(8, &ways());
            cut(&mut s);
            assert!(s.due(8, &ways()).is_empty() && s.pause.as_ref().unwrap().why == why && !s.shows_plan() && s.old_plan.len() == 4);
            let mut s: Squad = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
            s.resume();
            assert!(s.due(8, &ways())[0].prompt.starts_with("Plan this again, with a change:\n\nfewer"));
        };
        cut_off(&|s| s.pause(Why::Closed), Why::Closed);
        cut_off(&|s| s.ended(0, Outcome { fault: Fault::Limit, ..said(State::Failed, "") }, &ways()), Why::Limit);
    }

    #[test]
    fn what_the_lead_refused_stays_in_its_old_chat() {
        let mut s = shown();
        s.lead.chat = "one".into();
        s.plan_again("something bad".into());
        assert!(!s.due(8, &ways())[0].prompt.contains("<goal>"));
        s.ended(0, Outcome { fault: Fault::Refused, ..said(State::Failed, "") }, &ways());
        assert!(s.lead.chat == "one" && s.leave_chat);
        let mut other = s.clone();
        s.plan_again("fewer".into());
        let prompt = s.due(8, &ways()).remove(0).prompt;
        assert!(s.lead.chat.is_empty() && !s.leave_chat && prompt.contains("<goal>\na tool\n</goal>") && !prompt.contains("something bad"));
        // Or the parts are joined there.
        other.start_plan(&ways()).unwrap();
        for next in [vec![1, 2], vec![3], vec![4]] {
            assert_eq!(who(&mut other), next);
            next.into_iter().for_each(|who| other.ended(who, said(State::Done, "ok"), &ways()));
        }
        assert_eq!(who(&mut other), [0]);
        assert!(other.lead.chat.is_empty());
    }

    #[test]
    fn the_answers_are_counted_by_account() {
        let mut s = shown();
        assert_eq!(s.answers(), [("a", 4, vec!["a/one"]), ("b", 1, vec!["b/two"])]);
        s.agents[2].model.clear();
        assert_eq!(s.answers().len(), 1);
    }
}
