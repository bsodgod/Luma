//! Fast mode: the same model answers sooner and costs more. GPT and some Claude models have it.

use super::Chat;
use crate::Luma;
use crate::look::*;
use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::prelude::*;
use gpui_kit::*;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// The Claude models that have it, as Anthropic names them (code.claude.com/docs/en/fast-mode). OMP says yes for each Claude.
const CLAUDE: [&str; 3] = ["claude-fable-5-2", "claude-opus-5-5", "claude-opus-5"];
pub(super) const NOT_THERE: &str = "This model has no fast mode.";

/// What the person picked. It holds for this account only, so that another one costs nothing more by itself.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Pick {
    provider: String,
    on: bool,
}

/// What OMP said last of the model that it has.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Heard {
    model: String,
    can: bool,
    on: bool,
}

impl Heard {
    pub fn read(state: &Value) -> Self {
        let word = |key: &str| state["model"][key].as_str().unwrap_or_default();
        Self { model: format!("{}/{}", word("provider"), word("id")), can: state["fastModeSupported"] == true, on: state["fastModeEnabled"] == true }
    }
}

fn provider(model: &str) -> &str {
    model.split('/').next().unwrap_or_default()
}

pub(super) fn pick(model: &str, on: bool) -> Pick {
    Pick { provider: provider(model).into(), on }
}

/// Whether a model has it. OMP only knows of the one that it has now.
fn can(model: &str, heard: &Heard) -> bool {
    let (account, name) = model.split_once('/').unwrap_or_default();
    match account {
        // "claude-opus-5-20260101" is the same as "claude-opus-5", but "claude-opus-5-6" is not.
        "anthropic" => CLAUDE.iter().any(|c| name.strip_prefix(c).is_some_and(|rest| rest.is_empty() || rest.strip_prefix('-').is_some_and(|day| day.len() == 8 && day.bytes().all(|b| b.is_ascii_digit())))),
        "openai" | "openai-codex" if heard.model == model => heard.can,
        "openai" | "openai-codex" => name.starts_with("gpt-") && !["mini", "nano", "image", "spark"].iter().any(|small| name.contains(small)),
        _ => false,
    }
}

/// Whether it is on for a model, or none if the model has none.
fn now(model: &str, heard: &Heard, picked: Option<&Pick>) -> Option<bool> {
    let own = picked.filter(|p| p.provider == provider(model)).map(|p| p.on);
    can(model, heard).then(|| own.unwrap_or(heard.model == model && heard.on))
}

/// What OMP has to be told before it asks this model. A model without it gets no wish for it from one before it.
fn wish(model: &str, heard: &Heard, picked: Option<&Pick>) -> Option<bool> {
    let picked = picked.filter(|p| p.provider == provider(model))?;
    Some(picked.on && can(model, heard))
}

/// What it costs.
pub(super) fn about(model: &str) -> &'static str {
    if provider(model) == "anthropic" { "Claude answers faster, but your plan does not cover it. Anthropic takes it from paid usage credits, at a higher price. Helpers of this chat that use the same account are fast too." } else { "GPT answers faster and uses up more of your plan, or costs more with an API key. Helpers of this chat that use the same account are fast too." }
}

/// Whether the person should say yes to the price first.
pub(super) fn asks(model: &str) -> bool {
    provider(model) == "anthropic"
}

impl Luma {
    /// Whether a chat's model answers fast. None if it cannot.
    pub(super) fn fast(&self, chat: &Chat) -> Option<bool> {
        now(&self.model_of(Some(chat)).filter(|_| !self.in_swarm(chat))?, &chat.heard, chat.known.fast.as_ref())
    }

    /// The same for a chat that does not exist yet, on a phone.
    pub(super) fn fast_new(model: &str) -> Value {
        can(model, &Heard::default()).then(|| json!({ "on": false, "about": about(model), "asks": asks(model) })).unwrap_or_default()
    }

    pub(super) fn fast_told(&self, chat: &Chat) -> Value {
        let model = self.model_of(Some(chat)).unwrap_or_default();
        self.fast(chat).map(|on| json!({ "on": on, "about": about(&model), "asks": asks(&model) })).unwrap_or_default()
    }

    pub(super) fn set_fast(&mut self, id: &str, on: bool, window: &mut Window, cx: &mut Context<Self>) -> Result<(), String> {
        let chat = self.chats.iter().find(|c| c.known.id == id).ok_or(super::GONE)?;
        self.fast(chat).ok_or(NOT_THERE)?;
        let model = self.model_of(Some(chat)).ok_or(NOT_THERE)?;
        let chat = self.chat_mut(id).ok_or(super::GONE)?;
        chat.known.fast = Some(pick(&model, on));
        // While it answers, its next step is fast already. Another model gets its wish with the next message.
        let same = chat.model == model;
        if same {
            self.tell_fast(id, cx);
        }
        self.note(id, window, cx);
        cx.notify();
        Ok(())
    }

    /// Has OMP ask the model as the person picked it. If it cannot, the answer is told to be a usual one.
    pub(super) fn tell_fast(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(chat) = self.chat_mut(id) else { return };
        let Some((on, link)) = wish(&chat.model, &chat.heard, chat.known.fast.as_ref()).zip(chat.link.as_ref()) else { return };
        let (answer, id, model) = (link.call(json!({ "type": "set_fast_mode", "enabled": on })).1, id.to_string(), chat.model.clone());
        cx.spawn(async move |this, cx| {
            let Ok(answer) = answer.await else { return };
            let _ = this.update(cx, |this, cx| {
                let Some(chat) = this.chat_mut(&id).filter(|c| c.model == model) else { return };
                if answer["success"] == true {
                    chat.heard = Heard { model, can: true, on: answer["data"]["enabled"] == true };
                } else if on {
                    chat.heard = Heard { model, can: false, on: false };
                    if let Some(m) = chat.messages.last_mut().filter(|m| m.end == super::End::Running) {
                        m.notes.push("Fast mode is not there for this model, so it answers at its usual speed.".into());
                    }
                    this.remeasure_last(&id, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn fast_button(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let chat = self.chat()?;
        let (on, model) = (self.fast(chat)?, self.model_of(Some(chat))?);
        let press = cx.listener(move |this, _, window, cx| {
            let set = move |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
                let id = this.current.clone();
                if let Err(why) = this.set_fast(&id, !on, window, cx) {
                    this.fail(why, window, cx);
                }
            };
            if !on && asks(&model) { this.confirm("Turn on fast mode?", about(&model), "Turn on", set, cx) } else { set(this, window, cx) }
        });
        let (color, state) = if on { (LIGHT, "Fast mode is on.") } else { (DIM, "Fast mode is off.") };
        let hint = format!("{state} {}", about(&self.model_of(Some(chat))?));
        Some(button("fast", if on { "Fast: on" } else { "Fast" }).ghost().text_color(rgb(color)).tooltip(hint).on_click(press))
    }
}

#[cfg(test)]
mod tests {
    use super::{Heard, can, now, pick, wish};
    use serde_json::json;

    #[test]
    fn only_models_that_have_it_offer_it() {
        let none = Heard::default();
        for yes in ["openai-codex/gpt-5.6-sol", "openai/gpt-6.3", "anthropic/claude-opus-5-5", "anthropic/claude-opus-5", "anthropic/claude-opus-5-20260101", "anthropic/claude-fable-5-2"] {
            assert!(can(yes, &none), "{yes}");
        }
        for no in ["anthropic/claude-opus-5-6", "anthropic/claude-opus-4-8", "anthropic/claude-haiku-5-5", "openai-codex/gpt-5.6-mini", "openrouter/openai/gpt-6.3", "google/gemini-3", "mock/mock-1", ""] {
            assert!(!can(no, &none), "{no}");
        }
        // OMP knows better, but says yes for every Claude.
        let heard = |id: &str, provider: &str, can: bool| Heard::read(&json!({ "model": { "provider": provider, "id": id }, "fastModeSupported": can, "fastModeEnabled": false }));
        assert!(!can("openai-codex/gpt-5.6-sol", &heard("gpt-5.6-sol", "openai-codex", false)) && can("openai-codex/gpt-6.3", &heard("gpt-5.6-sol", "openai-codex", false)));
        assert!(!can("anthropic/claude-haiku-5-5", &heard("claude-haiku-5-5", "anthropic", true)));
    }

    #[test]
    fn another_account_never_gets_dearer_by_itself() {
        let (gpt, opus, haiku) = ("openai-codex/gpt-6.3", "anthropic/claude-opus-5-5", "anthropic/claude-haiku-5-5");
        let (none, picked) = (Heard::default(), pick(gpt, true));
        assert_eq!([now(gpt, &none, Some(&picked)), now(opus, &none, Some(&picked)), now(haiku, &none, Some(&picked))], [Some(true), Some(false), None]);
        assert_eq!([wish(gpt, &none, Some(&picked)), wish(opus, &none, Some(&picked)), wish(gpt, &none, None)], [Some(true), None, None]);
        // Of the same account, one without it is asked as usual.
        assert_eq!(wish(haiku, &none, Some(&pick(opus, true))), Some(false));
        // Who set it in OMP itself sees that here, and can switch it off.
        let own = Heard { model: gpt.into(), can: true, on: true };
        assert_eq!([now(gpt, &own, None), now(gpt, &own, Some(&pick(gpt, false)))], [Some(true), Some(false)]);
    }
}
