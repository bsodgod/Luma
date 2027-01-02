//! The instructions, as a phone gets them, and how it changes them.

use super::{Group, about, short};
use crate::Luma;
use crate::chat::mild;
use crate::phone::{Back, UNKNOWN};
use gpui_kit::{Context, Window};
use serde_json::{Value, json};
use std::hash::{DefaultHasher, Hash, Hasher};

const GONE: &str = "These instructions are no longer there.";
/// More than a model gets, for the PC says what is too long as well.
const LONGEST: usize = 64_000;

/// What tells whether a text is still the one that a phone has seen.
fn version(text: &str, models: &[String]) -> String {
    let mut sum = DefaultHasher::new();
    (text, models).hash(&mut sum);
    format!("{:016x}", sum.finish())
}

fn brief(id: usize, text: &str, models: &[String]) -> Value {
    let names: Vec<_> = models.iter().map(|m| short(m)).collect();
    json!({ "id": id.to_string(), "text": mild(text.trim()), "names": names, "note": about(text).map(|a| a.0), "at": version(text, models) })
}

/// What a phone wants to save: the text, the models, and the version it began with.
fn wanted(with: &Value) -> Result<(String, Vec<String>, &str), String> {
    let text = with["text"].as_str().ok_or(UNKNOWN)?;
    if text.encode_utf16().count() > LONGEST {
        return Err("This is too long.".into());
    }
    let models: Option<Vec<String>> = with["models"].as_array().ok_or(UNKNOWN)?.iter().map(|m| m.as_str().filter(|m| !m.is_empty() && m.len() < 300).map(Into::into)).collect();
    Ok((text.into(), models.filter(|m| m.len() <= 500).ok_or(UNKNOWN)?, with["at"].as_str().unwrap_or_default()))
}

impl Luma {
    pub(super) fn instruct_told(&self, _: &str) -> Value {
        let parts = &self.parts.instruct;
        let some: Vec<_> = parts.own.iter().zip(&parts.kept.now.some).map(|(field, one)| brief(field.id, &one.text, &one.models)).collect();
        json!({ "all": brief(0, &parts.kept.now.all, &[]), "some": some, "helpers": parts.kept.now.helpers })
    }

    pub(super) fn instruct_act(&mut self, what: &str, with: &Value, back: Back, window: &mut Window, cx: &mut Context<Self>) {
        back.give(self.instruct_by_phone(what, with, window, cx));
    }

    fn instruct_by_phone(&mut self, what: &str, with: &Value, window: &mut Window, cx: &mut Context<Self>) -> Result<Value, String> {
        let named = with["id"].as_str().unwrap_or_default();
        let id = named.parse::<usize>().ok();
        let now = match id {
            Some(0) => Some(Group { models: vec![], text: self.parts.instruct.kept.now.all.clone() }),
            Some(id) => self.instruct_at(id).map(|at| self.parts.instruct.kept.now.some[at].clone()),
            None => None,
        };
        match (what, id, now) {
            ("helpers", ..) => {
                self.parts.instruct.kept.now.helpers = with["on"].as_bool().ok_or(UNKNOWN)?;
                self.instruct_phone_kept(cx)
            }
            ("save", None, _) if named.is_empty() => {
                let (text, models, _) = wanted(with)?;
                if models.is_empty() {
                    return Err("Choose at least one model first.".into());
                }
                // The phone did not hear that it was saved and asks again.
                if self.parts.instruct.kept.now.some.iter().any(|one| one.text == text && one.models == models) {
                    return Ok(json!({}));
                }
                let id = self.instruct_new(models, window, cx);
                self.instruct_put(id, text, window, cx);
                self.instruct_phone_kept(cx)
            }
            (_, _, None) => Err(GONE.into()),
            ("read", Some(id), Some(now)) => Ok(json!({ "id": id.to_string(), "text": now.text, "models": now.models, "at": version(&now.text, &now.models) })),
            ("save", Some(id), Some(now)) => {
                let (text, models, at) = wanted(with)?;
                let same = text == now.text && (id == 0 || models == now.models);
                if at != version(&now.text, &now.models) && !same {
                    return Err("This was changed on the PC since you opened it. Open it again before you save, so that nothing is lost.".into());
                }
                if let Some(at) = self.instruct_at(id) {
                    self.parts.instruct.kept.now.some[at].models = models;
                }
                self.instruct_put(id, text, window, cx);
                self.instruct_phone_kept(cx)
            }
            ("remove", Some(id), Some(_)) if id > 0 => {
                self.instruct_drop(id, window, cx);
                self.instruct_phone_kept(cx)
            }
            _ => Err(UNKNOWN.into()),
        }
    }

    /// Puts a text into its box on the PC as well.
    fn instruct_put(&mut self, id: usize, text: String, window: &mut Window, cx: &mut Context<Self>) {
        let parts = &self.parts.instruct;
        let field = std::iter::once(&parts.all).chain(&parts.own).find(|f| f.id == id).map(|f| f.text.clone());
        if let Some(field) = field {
            field.update(cx, |field, cx| field.set_value(text.clone(), window, cx));
        }
        self.instruct_set(id, text, window, cx);
    }

    /// Whether it is on the disk, for the phone has to hear it if not.
    fn instruct_phone_kept(&mut self, cx: &mut Context<Self>) -> Result<Value, String> {
        cx.notify();
        self.parts.instruct.kept.save().map(|()| json!({}))
    }
}

#[cfg(test)]
mod tests {
    use super::{brief, version, wanted};
    use serde_json::json;

    #[test]
    fn a_phone_sees_which_version_it_has() {
        let models = ["a/one".to_string()];
        assert_ne!(version("x", &models), version("x", &[]));
        assert_ne!(version("x", &models), version("y", &models));
        let told = brief(3, " Be short.\nAlways.", &models);
        assert_eq!((&told["id"], &told["text"], &told["names"]), (&json!("3"), &json!("Be short.\nAlways."), &json!(["one"])));
        assert_eq!(told["at"], version(" Be short.\nAlways.", &models));
    }

    #[test]
    fn what_did_not_arrive_whole_is_not_saved() {
        let good = json!({ "text": "x", "models": ["a/one"], "at": "1" });
        assert_eq!(wanted(&good), Ok(("x".into(), vec!["a/one".into()], "1")));
        for bad in [json!({ "models": [] }), json!({ "text": "x" }), json!({ "text": "x", "models": [1] }), json!({ "text": "x", "models": [""] }), json!({ "text": "x".repeat(70_000), "models": [] })] {
            assert!(wanted(&bad).is_err());
        }
    }
}
