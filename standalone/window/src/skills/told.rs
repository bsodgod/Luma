//! What a phone sees of the skills, and the one thing it can do with them. It has a page of its own, `page/skills.js`,
//! where what was added stands too (`market/told.rs`).

use super::list::{From, Skill, When};
use super::{Inside, Paper, Luma, files, least, now, start_of, weight};
use crate::chat::mild;
use crate::phone::Back;
use gpui_kit::*;
use serde_json::{Value, json};

/// The loosest that a phone may set a skill to. One that is new and not from Luma only gets stricter there.
fn loosest(least: When, now: When, new: bool) -> When {
    if new { least.max(now) } else { least }
}

impl Luma {
    fn from_phone(&self, skill: &Skill) -> When {
        let s = &self.parts.skills;
        loosest(least(&s.kept.now, skill), now(&s.kept.now, skill), s.seen.now.new_since(&skill.file).is_some())
    }

    fn brief_skill(&self, skill: &Skill) -> Value {
        let wishes = &self.parts.skills.kept.now;
        let least = self.from_phone(skill);
        let can: Vec<_> = When::ALL.into_iter().filter(|w| *w >= least).map(|w| json!({ "id": w.id(), "name": w.name() })).collect();
        json!({ "name": skill.name, "line": mild(&skill.line), "from": skill.from.name(), "when": now(wishes, skill).id(), "can": can, "broken": skill.least == When::Off, "problem": mild(&skill.problem), "size": skill.size })
    }

    /// Whether it is known by now which skills the person has.
    pub fn skills_known(&self) -> bool {
        self.parts.skills.read
    }

    pub(super) fn told_skills(&self, _: &str) -> Value {
        let s = &self.parts.skills;
        json!({ "read": s.read, "wrong": s.wrong.as_deref().map(mild), "list": s.own().map(|skill| self.brief_skill(skill)).collect::<Vec<_>>(), "here": s.shelf.all.iter().filter(|skill| skill.from == From::Here).count(), "added": self.market_told("")["list"] })
    }

    pub(super) fn skills_from_phone(&mut self, what: &str, with: &Value, back: Back, window: &mut Window, cx: &mut Context<Self>) {
        let name = with["name"].as_str().unwrap_or_default();
        let Some(skill) = self.parts.skills.named(name).cloned() else { return back.give(Err("This skill is gone.".into())) };
        match (what, When::ALL.into_iter().find(|w| with["when"] == w.id())) {
            ("set", Some(when)) if when < self.from_phone(&skill) => back.give(Err("This is done on the PC.".into())),
            ("set", Some(when)) => {
                let done = self.set_skill(name, when, window, cx);
                back.give(done.map(|_| self.brief_skill(&skill)));
            }
            ("one", _) => {
                let mut one = self.brief_skill(&skill);
                cx.background_spawn(async move {
                    back.give(files::text(&skill.file).map(|text| {
                        let inside = Inside::seen(&skill.file);
                        let body = Paper::read(&text).body;
                        let start = start_of(&body);
                        one["cut"] = start.is_some().into();
                        one["body"] = mild(start.unwrap_or(&body)).into();
                        one["programs"] = inside.programs().into();
                        one["more"] = inside.over.into();
                        one["files"] = inside.files.iter().map(|f| json!([f.name(), weight(f.size)])).collect();
                        one
                    }).map_err(|why| mild(&why)));
                })
                .detach();
            }
            _ => back.give(Err("This cannot be done from a phone.".into())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{When, loosest};

    #[test]
    fn a_phone_makes_nothing_looser_that_is_new_here() {
        assert_eq!([loosest(When::Fits, When::Off, true), loosest(When::Fits, When::Off, false)], [When::Off, When::Fits]);
        assert_eq!([loosest(When::Fits, When::Fits, true), loosest(When::Asked, When::Fits, true)], [When::Fits, When::Asked]);
    }
}
