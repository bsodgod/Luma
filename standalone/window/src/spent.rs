//! Which models take nothing more for now, so that a new agent begins with the one that takes over, and does not have to
//! fail first. All of Luma tells each other by way of one file; `spent.mjs` is the side of the chats and of "+ Run agent".
//! A running swarm keeps its own list (`Squad::out`), and gets what is known here.

use crate::Luma;
use crate::board::{now, wait};
use crate::features::{BARE, Feature};
use crate::hub;
use crate::squad::{Fault, Out, Squad, State, Way};
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::collections::BTreeMap;
use std::path::PathBuf;

pub const FEATURE: Feature = Feature { id: "spent", beat: Some(|this, _, _| this.spent_plans()), ..BARE };

/// How long one is left alone that did not say when it is back, in milliseconds.
const SOON: u64 = 15 * 60_000;
/// Longer than any plan's limit. Such a time was misread.
const LONGEST: u64 = 35 * 86_400_000;

/// The times are in milliseconds since 1970: when it is back, and when it said so.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Full {
    until: u64,
    at: u64,
    /// The plan's own figures say so.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    plan: bool,
}

/// By "provider/model".
type All = BTreeMap<String, Full>;

/// What the plans' figures said last.
#[derive(Default)]
pub struct Spent {
    plans: Vec<String>,
}

fn file() -> PathBuf {
    hub::data().join("spent.json")
}

fn read() -> All {
    std::fs::read(file()).ok().and_then(|text| serde_json::from_slice(&text).ok()).unwrap_or_default()
}

fn write(all: &All) {
    // Without the file the next one tries it too, as before.
    let _ = serde_json::to_vec(all).map(|text| crate::keep::write(&file(), &text));
}

/// OMP and the scripts call Claude's plan by another name than some routes.
fn key(model: &str) -> Cow<'_, str> {
    model.strip_prefix("claude/").map_or(model.into(), |m| format!("anthropic/{m}").into())
}

/// Takes in what became of an answer: until when its model is used up, if that is why it failed. Says whether that is new.
fn learn(all: &mut All, model: &str, fault: Option<Option<u64>>, now: u64) -> bool {
    let before = all.clone();
    all.retain(|_, f| f.until > now);
    match fault {
        _ if !model.contains('/') => {}
        Some(until) => {
            all.insert(key(model).into(), Full { until: until.filter(|at| *at > now).unwrap_or(now + SOON), at: now, plan: false });
        }
        // It answers, so it is there again.
        None => {
            all.remove(&*key(model));
        }
    }
    *all != before
}

/// Takes in what the plans' figures say now, and lets go of what they said before.
fn learn_plans(all: &mut All, plans: &[(String, u64)], now: u64) {
    all.retain(|_, f| !f.plan);
    for (model, until) in plans {
        let f = all.entry(key(model).into()).or_insert(Full { until: 0, at: now, plan: true });
        f.until = f.until.max(*until);
    }
}

/// Those of these models that take nothing more, and until when.
fn those<'a>(all: &All, models: impl IntoIterator<Item = &'a str>, now: u64) -> Vec<Out> {
    let one = |model: &str| all.get(&*key(model)).filter(|f| f.until > now && f.until < now + LONGEST).map(|f| Out { model: model.into(), until: Some(f.until) });
    models.into_iter().filter_map(one).collect()
}

pub fn spent_of<'a>(models: impl IntoIterator<Item = &'a str>) -> Vec<Out> {
    those(&read(), models, now())
}

/// The same for all that a swarm of these ways can use.
pub fn of_ways(ways: &[Way]) -> Vec<Out> {
    spent_of(ways.iter().flat_map(|w| [Some(w.model.as_str()), w.spare.as_deref()]).flatten())
}

impl Luma {
    /// An answer has ended. `fault` is what it ended with, and None if it is there.
    pub fn spent_heard(&mut self, model: &str, fault: Option<Fault>, back: Option<u64>) {
        let fault = match fault {
            Some(Fault::Limit) => Some(back.or_else(|| self.back_at(model))),
            None => None,
            // That says nothing about its limit.
            Some(_) => return,
        };
        let mut all = read();
        if learn(&mut all, model, fault, now()) {
            write(&all);
        }
    }

    /// The person wants it tried all the same.
    pub fn spent_forget(&mut self, model: &str) {
        self.spent_heard(model, None, None);
    }

    /// Tells what the plans' figures say, whenever that is something new.
    fn spent_plans(&mut self) {
        let (quotas, now) = (&self.state.snapshot.omp.quotas, now());
        let full = |model: String| wait::full(quotas, &model, wait::FULL, now).flatten().map(|at| (model, at));
        let plans: Vec<_> = self.route_steps("").into_iter().filter_map(full).collect();
        let said: Vec<_> = plans.iter().map(|(model, at)| format!("{model} {at}")).collect();
        if said != self.parts.spent.plans {
            let mut all = read();
            learn_plans(&mut all, &plans, now);
            write(&all);
            self.parts.spent.plans = said;
        }
    }

    /// The models that a route names, or all of them.
    pub fn route_steps(&self, category: &str) -> Vec<String> {
        let all = self.state.snapshot.categories.iter().filter(|(id, _)| category.is_empty() || *id == category);
        all.flat_map(|(_, r)| &r.resolved.chain).map(|step| format!("{}/{}", step.provider, step.model)).collect()
    }
}

impl Squad {
    /// Notes the models that are known to be used up for those members that somebody else can take over from. The others try
    /// theirs, for a limit can be over sooner than was said.
    pub fn knows_spent(&mut self, spent: &[Out], ways: &[Way]) {
        if !self.active() {
            return;
        }
        let gone = |model: &str| spent.iter().find(|o| o.model == model);
        for m in std::iter::once(&self.lead).chain(&self.agents).filter(|m| m.state == State::Waiting && !m.spare) {
            let next = ways.iter().find(|w| w.id == m.route).and_then(|w| w.spare.as_deref()).filter(|next| *next != m.model && gone(next).is_none());
            if let Some(out) = gone(&m.model).filter(|out| next.is_some() && !self.out.iter().any(|o| o.model == out.model)) {
                self.out.push(out.clone());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{All, Full, LONGEST, SOON, learn, learn_plans, those};
    use crate::squad::Out;

    #[test]
    fn a_used_up_model_is_known_until_it_is_back_or_answers() {
        let mut all = All::new();
        let until = |all: &All, model: &str, now| those(all, [model], now).first().and_then(|o| o.until);
        assert!(learn(&mut all, "claude/one", Some(Some(500)), 100) && learn(&mut all, "b/two", Some(None), 100));
        assert_eq!(those(&all, ["claude/one", "b/two", "c/three"], 100), [("claude/one", 500), ("b/two", 100 + SOON)].map(|(model, at)| Out { model: model.into(), until: Some(at) }));
        assert_eq!([until(&all, "anthropic/one", 499), until(&all, "anthropic/one", 500)], [Some(500), None]);
        // A time that is over counts as none. Its name alone is no model of an account.
        assert!(learn(&mut all, "a/one", Some(Some(50)), 100) && until(&all, "a/one", 100) == Some(100 + SOON) && !learn(&mut all, "one", Some(None), 100));
        assert!(learn(&mut all, "a/one", None, 200) && !all.contains_key("a/one") && !learn(&mut all, "a/one", None, 200));
        // Old ones go, and one that makes no sense does not count.
        assert!(learn(&mut all, "a/one", None, 200 + SOON) && all.is_empty());
        all.insert("a/one".into(), Full { until: 10 + LONGEST, ..Default::default() });
        assert_eq!(until(&all, "a/one", 5), None);
    }

    #[test]
    fn a_plan_that_has_room_again_is_let_go() {
        let mut all = All::new();
        learn(&mut all, "a/one", Some(Some(900)), 100);
        learn_plans(&mut all, &[("a/one".into(), 700), ("b/two".into(), 800)], 100);
        assert_eq!((all["a/one"].until, all["a/one"].plan, all["b/two"].until, all["b/two"].plan), (900, false, 800, true));
        // What a model said itself stays.
        learn_plans(&mut all, &[], 100);
        assert_eq!(all.keys().collect::<Vec<_>>(), ["a/one"]);
        // The scripts read this form.
        let text = serde_json::to_value(&all).unwrap();
        assert_eq!(text, serde_json::json!({ "a/one": { "until": 900, "at": 100 } }));
    }
}
