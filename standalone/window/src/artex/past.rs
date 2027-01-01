//! What a test asked to do before, and who said yes or no to that.

use super::site::{Question, some};
use super::{Open, Site, Told};
use crate::Luma;
use crate::look::*;
use gpui_kit::prelude::*;
use gpui_kit::*;
use serde::Deserialize;

const ASKED: [Column; 3] = [(0., 66.), (1., 220.), (0.5, 150.)];
/// Artex gives a hundred at once, of all tests. So many hundreds are looked through for those of one.
const PAGES: usize = 4;

#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Past {
    #[serde(flatten)]
    asked: Question,
    status: String,
    decided_by: String,
    rule_name: String,
    created_at: String,
}

impl Past {
    pub fn yes(&self) -> bool {
        self.status == "allowed"
    }

    fn said(&self) -> (String, u32) {
        let word = if self.yes() { "allowed" } else { "refused" };
        match (self.status.as_str(), self.decided_by.as_str()) {
            ("pending", _) => ("Waits for you".into(), WAIT),
            ("timeout", _) => ("Refused, nobody answered".into(), WAIT),
            (_, by) => {
                let who = match by {
                    "human" => "You".to_string(),
                    "rule" if !self.rule_name.is_empty() => format!("The rule {}", self.rule_name),
                    "rule" => "A rule".into(),
                    "model" => "The model".into(),
                    _ => "Artex".into(),
                };
                (format!("{who} {word}"), if self.yes() { SOFT } else { BAD })
            }
        }
    }
}

impl Site {
    /// What a test asked, the newest first.
    pub(super) fn past(&self, task: &str) -> Told<Vec<Past>> {
        #[derive(Default, Deserialize)]
        #[serde(default)]
        struct All {
            #[serde(deserialize_with = "some")]
            items: Vec<Past>,
        }
        let mut all = vec![];
        for page in 1..=PAGES {
            let items = self.get::<All>(&format!("/api/intercept/history?page={page}&size=100"))?.items;
            let last = items.len() < 100;
            all.extend(items.into_iter().filter(|p| p.asked.task() == Some(task)));
            if last {
                break;
            }
        }
        Ok(all)
    }

    /// The commands that "Always allow" would let through from then on. None where Artex knows no safe rule for it.
    pub(super) fn always(&self, id: u64) -> Told<Option<String>> {
        #[derive(Default, Deserialize)]
        #[serde(default)]
        struct Whole {
            always_allow_prefix: String,
            decision_source: String,
        }
        let whole = self.get::<Whole>(&format!("/api/intercept/history/{id}"))?;
        // An address, or a rule that asks, is asked about again whatever else is allowed.
        Ok(Some(whole.always_allow_prefix).filter(|p| !p.is_empty() && !["target", "rule"].contains(&whole.decision_source.as_str())))
    }
}

impl Luma {
    pub(super) fn artex_past(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = &self.parts.artex.trail;
        let pick = |id: &'static str, name: &'static str, which: Option<bool>, cx: &mut Context<Self>| {
            chip(id, name, t.answer == which).on_click(cx.listener(move |this, _, _, cx| {
                this.parts.artex.trail.answer = which;
                cx.notify();
            }))
        };
        let picks = chips().child(pick("artex-p-all", "All", None, cx)).child(pick("artex-p-yes", "Allowed", Some(true), cx)).child(pick("artex-p-no", "Refused", Some(false), cx));
        let bar = row().flex_none().p_3().border_b_1().border_color(rgb(LINE)).child(picks);
        let Some(all) = t.past(self.parts.artex.live.test.as_deref().unwrap_or_default()) else { return col().size_full().child(bar).child(self.artex_wait()).into_any_element() };
        let fits = |p: &&Past| t.answer.is_none_or(|yes| p.status != "pending" && p.yes() == yes);
        let rows = all.iter().filter(fits).map(|p| {
            let (answer, color) = p.said();
            let (title, text) = (format!("{}: {answer}", p.asked.tool()), [p.asked.what(), p.asked.why()].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join("\n\n"));
            keyed(line(SharedString::from(format!("artex-past-{}", p.asked.id))))
                .test_support()
                .role(Role::Button)
                .aria_label(title.clone())
                .cursor_pointer()
                .child(cell(ASKED[0]).font_family(MONO).text_size(px(11.)).text_color(rgb(DIM)).child(crate::swarm::clock(&p.created_at)))
                .child(cell(ASKED[1]).child(pair(p.asked.tool().to_string(), p.asked.line())))
                .child(cell(ASKED[2]).text_color(rgb(color)).child(answer))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.parts.artex.open = Some(Open::Text(title.clone(), text.clone()));
                    cx.notify();
                }))
                .into_any_element()
        }).collect();
        let none = if t.answer.is_none() { "This test asked nothing yet." } else { "None." };
        let list = col().p_3().children(self.artex_trail_wrong()).child(numbers(&ASKED, &["Time", "Wanted to use", "Answer"], &[], rows, none));
        col().size_full().child(bar).child(div().id("artex-past").flex_1().min_h_0().overflow_y_scroll().child(list)).into_any_element()
    }

    /// Lets this through, and all that begins the same from then on.
    pub(super) fn artex_always(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        let a = &mut self.parts.artex;
        let (Some(site), Some(Open::Question(_, busy, wrong))) = (a.site.clone(), a.open.as_mut().filter(|o| matches!(o, Open::Question(q, false, _) if q.id == id))) else { return };
        (*busy, *wrong) = (true, None);
        // Artex only makes the rule by that, and the question still waits.
        let act = move || site.ask("POST", &format!("/api/intercept/pending/{id}/always-allow"), None).and_then(|_| site.decide(id, true, false));
        self.artex_ask(act, window, cx, |this, done, window, cx| {
            match done {
                Ok(()) => {
                    this.parts.artex.open = None;
                    this.say("Allowed from now on. The rule is in Settings > Artex.", window, cx);
                }
                Err(why) => {
                    if let Some(Open::Question(_, busy, wrong)) = &mut this.parts.artex.open {
                        (*busy, *wrong) = (false, Some(why.words()));
                    }
                }
            }
            this.artex_look(window, cx);
            this.artex_anew(window, cx);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::Past;
    use serde_json::{from_value, json};

    #[test]
    fn it_says_who_answered() {
        let of = |status: &str, by: &str, rule: &str| from_value::<Past>(json!({ "id": 4, "task_id": "3", "tool_name": "Bash", "tool_input": { "command": "ls" }, "status": status, "decided_by": by, "rule_name": rule, "rule_id": null, "decided_at": null })).unwrap();
        assert_eq!(of("allowed", "human", "").said().0, "You allowed");
        assert_eq!(of("denied", "rule", "No payments").said().0, "The rule No payments refused");
        assert_eq!(of("allowed", "turbo", "").said().0, "Artex allowed");
        assert_eq!(of("timeout", "system", "").said().0, "Refused, nobody answered");
        assert_eq!((of("denied", "", "").asked.task(), of("denied", "", "").asked.line()), (Some("3"), "ls".into()));
    }
}
