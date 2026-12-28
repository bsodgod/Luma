//! Which models the person's accounts were approved for security work on: OpenAI's Daybreak and Claude's Cyber Verification
//! Program. It only says what was granted, so that they see it where they pick a model. No model is ever picked by it.
//!
//! OMP knows Daybreak by account and model, and asks for it by itself. Claude tells only its own programs, so the person
//! says on the Providers page what they have.

use crate::features::{BARE, Feature};
use crate::hub;
use crate::keep::Kept;
use crate::link::Link;
use crate::look::*;
use crate::{Luma, omp};
use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::prelude::*;
use gpui_kit::*;
use futures::channel::mpsc;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::path::Path;
use std::process::Command;
use std::sync::RwLock;
use std::time::Duration;

pub static FEATURE: Feature = Feature { id: "cyber", start: Some(Luma::cyber_start), beat: Some(Luma::cyber_beat), ..BARE };

/// The lists of models are drawn from many places, some of them without the window's state.
static NOW: RwLock<Option<Known>> = RwLock::new(None);

const CODEX: &str = "openai-codex";
/// The switch in OMP's settings. It is on unless the person turned it off.
const SWITCH: &str = "providers.openai-codex.daybreak";
const PATIENCE: Duration = Duration::from_secs(40);

#[derive(Clone, Copy, Default, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Tier {
    #[default]
    None,
    Defense,
    Red,
    Special,
}

impl Tier {
    const ALL: [Tier; 4] = [Tier::None, Tier::Defense, Tier::Red, Tier::Special];

    /// As Claude's own programs call it.
    fn name(self) -> &'static str {
        match self {
            Tier::None => "None",
            Tier::Defense => "CVP: Defense Access",
            Tier::Red => "CVP: Red Team Access",
            Tier::Special => "CVP: Specialized Access",
        }
    }
}

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Known {
    /// What Anthropic approved the person's plan for, as they say.
    claude: Tier,
    /// The models that each ChatGPT account here has Daybreak Blue on, and those that only some have it on.
    daybreak: BTreeSet<String>,
    some: BTreeSet<String>,
    /// Claude is paid by use here. That account is another one than the plan, with an approval of its own.
    #[serde(skip)]
    by_key: bool,
}

/// The parts of a version, without the day that some names end with.
fn version(parts: &[&str]) -> (u32, u32) {
    let mut numbers = parts.iter().filter(|p| p.len() < 3).map_while(|p| p.parse().ok());
    (numbers.next().unwrap_or(0), numbers.next().unwrap_or(0))
}

/// Whether the program covers this model of Claude: Mythos, Opus and Sonnet, from these versions on. Fable and Haiku have
/// no such access.
fn covered(model: &str) -> bool {
    let parts: Vec<_> = model.split('-').collect();
    let ["claude", family, rest @ ..] = parts.as_slice() else { return false };
    let from = match *family {
        "mythos" => (5, 1),
        "opus" => (4, 6),
        "sonnet" => (5, 0),
        _ => return false,
    };
    version(rest) >= from
}

impl Known {
    fn of(&self, model: &str) -> Option<&'static str> {
        match model.split_once('/')? {
            (CODEX, name) if self.daybreak.contains(name) => Some("Daybreak Blue"),
            (CODEX, name) if self.some.contains(name) => Some("Daybreak Blue on some accounts"),
            ("anthropic" | "claude", name) if self.claude != Tier::None && !self.by_key && covered(name) => Some(self.claude.name()),
            _ => None,
        }
    }
}

/// What a model, as "provider/model", was approved for.
pub fn access(model: &str) -> Option<&'static str> {
    NOW.read().unwrap_or_else(|e| e.into_inner()).as_ref()?.of(model)
}

/// The same in one word, for where there is little room.
pub fn word(model: &str) -> Option<&'static str> {
    access(model).map(|all| if all.starts_with("CVP") { "CVP" } else { "Daybreak" })
}

/// A name with that word behind it, or as it is.
pub fn with(name: String, model: &str) -> String {
    match word(model) {
        Some(word) => format!("{name} ({word})"),
        None => name,
    }
}

pub fn badge(model: &str) -> Option<Div> {
    // Next to each other in a list, they would touch.
    access(model).map(|all| tag(all).py(px(0.)))
}

/// A line of a list that a model is picked from.
pub fn offered(model: &str, name: impl IntoElement) -> Div {
    made(model, name).children(badge(model))
}

/// What OMP says of its models: those that every account of ChatGPT has Daybreak Blue on, and those that only some have.
fn read(models: &Value) -> (BTreeSet<String>, BTreeSet<String>) {
    let (mut all, mut some) = (BTreeSet::new(), BTreeSet::new());
    for m in models.as_array().into_iter().flatten().filter(|m| m["provider"] == CODEX) {
        let (Some(id), Some(accounts)) = (m["id"].as_str(), m["accountAccess"].as_object()) else { continue };
        let has = |a: &&Value| a["cyberPrograms"].as_array().is_some_and(|p| p.iter().any(|p| p == "daybreak_blue"));
        match accounts.values().filter(has).count() {
            0 => {}
            n if n == accounts.len() => drop(all.insert(id.to_string())),
            _ => drop(some.insert(id.to_string())),
        }
    }
    (all, some)
}

/// An OMP that is only asked for its models. No model gets anything. What it tells beside the answer has to be kept until
/// then, or the link reads no further.
fn asks(omp: &Path) -> Result<(Link, mpsc::UnboundedReceiver<Value>), String> {
    let mut command = Command::new(omp);
    command.args(["--mode", "rpc-ui", "--no-session"]).args(omp::NOTHING).current_dir(hub::home());
    Link::start(command, &omp::log("cyber"), true).map_err(|e| e.to_string())
}

pub struct Cyber {
    kept: Kept<Known>,
    /// OMP is asked once each time Luma runs, and when the person has the models read again.
    asked: bool,
    /// The person turned Daybreak off in OMP.
    off: bool,
}

impl Cyber {
    pub fn new() -> Self {
        Self { kept: Kept::load("cyber"), asked: false, off: false }
    }
}

impl Luma {
    fn cyber_start(&mut self, _: &mut Window, _: &mut Context<Self>) {
        *NOW.write().unwrap_or_else(|e| e.into_inner()) = Some(self.parts.cyber.kept.now.clone());
    }

    fn cyber_beat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.loaded {
            return;
        }
        let by_key = self.state.snapshot.may_cost("anthropic");
        if self.parts.cyber.kept.now.by_key != by_key {
            self.parts.cyber.kept.now.by_key = by_key;
            self.cyber_start(window, cx);
            cx.notify();
        }
        if !self.parts.cyber.asked {
            self.cyber_ask(window, cx);
        }
    }

    /// Asks OMP what the ChatGPT accounts here have. If it does not say, what was known stays.
    pub fn cyber_ask(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.state.snapshot.signed_in(CODEX).is_none() {
            return;
        }
        let Some(omp) = hub::omp() else { return };
        self.parts.cyber.asked = true;
        cx.spawn_in(window, async move |this, cx| {
            let late = cx.background_executor().timer(PATIENCE);
            let found = cx.background_spawn(async move {
                let on = hub::setting(&omp, SWITCH)?.as_bool().unwrap_or(true);
                Ok::<_, String>((on, asks(&omp)?))
            });
            let Ok((on, (link, _told))) = found.await else { return };
            let (_, answer) = link.call(json!({ "type": "get_available_models" }));
            let answer = match futures::future::select(answer, late).await {
                futures::future::Either::Left((Ok(answer), _)) => answer,
                _ => return,
            };
            link.end();
            if !answer["data"]["models"].is_array() {
                return;
            }
            let _ = this.update_in(cx, |this, window, cx| {
                this.parts.cyber.off = !on;
                let (all, some) = if on { read(&answer["data"]["models"]) } else { Default::default() };
                this.cyber_keep(|now| (now.daybreak, now.some) = (all, some), window, cx);
            });
        })
        .detach();
    }

    fn cyber_keep(&mut self, set: impl FnOnce(&mut Known), window: &mut Window, cx: &mut Context<Self>) {
        set(&mut self.parts.cyber.kept.now);
        self.cyber_start(window, cx);
        if let Err(why) = self.parts.cyber.kept.save() {
            self.fail(why, window, cx);
        }
        cx.notify();
    }

    /// On the card of an account: what it was approved for.
    pub fn cyber_line(&self, provider: &str, cx: &mut Context<Self>) -> Option<AnyElement> {
        let c = &self.parts.cyber;
        let line = |what: AnyElement| Some(row().gap_2().pb(px(12.)).child(small().flex_none().child("Cyber access")).child(what).into_any_element());
        match provider {
            CODEX => {
                let models = self.state.snapshot.models(CODEX, "").iter();
                let n = models.clone().filter(|m| access(&format!("{CODEX}/{}", m.id)).is_some()).count();
                let words = if c.off { "Daybreak is off in OMP's settings".into() } else { format!("Daybreak Blue on {n} of {} models", models.len()) };
                if n == 0 && !c.off {
                    return None;
                }
                let tip = "OMP asks for it by itself on these models. OpenAI may use what is said there to improve its models.";
                line(div().id("cyber-daybreak").min_w_0().child(tag(words).truncate()).tooltip(move |window, cx| gpui_kit::component::tooltip::Tooltip::new(tip).build(window, cx)).into_any_element())
            }
            "anthropic" if !c.kept.now.by_key => {
                let (view, now) = (cx.entity(), c.kept.now.claude);
                let list = move |menu: PopupMenu, _: &mut Window, _: &mut Context<PopupMenu>| {
                    Tier::ALL.into_iter().fold(menu, |menu, tier| {
                        let view = view.clone();
                        menu.item(PopupMenuItem::new(tier.name()).checked(tier == now).on_click(move |_, window, cx| view.update(cx, |this, cx| this.cyber_keep(|now| now.claude = tier, window, cx))))
                    })
                };
                let tip = "Claude tells only its own apps what you were approved for, so say it here. It changes what Luma shows, not what Claude allows.";
                line(button("cyber-claude", now.name()).ghost().dropdown_caret(true).tooltip(tip).dropdown_menu(list).into_any_element())
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Known, Tier, covered, read};
    use serde_json::json;

    #[test]
    fn the_program_covers_what_claude_shows_it_on() {
        for has in ["claude-opus-5-6", "claude-opus-5-5", "claude-opus-5", "claude-opus-4-8", "claude-opus-4-7", "claude-opus-4-6", "claude-sonnet-5-6", "claude-sonnet-5-5", "claude-sonnet-5", "claude-mythos-5-2", "claude-mythos-5-1", "claude-opus-6"] {
            assert!(covered(has), "{has}");
        }
        for not in ["claude-fable-5-2", "claude-fable-5", "claude-haiku-5-5", "claude-haiku-4-5-20251001", "claude-opus-4-5", "claude-opus-4-5-20251101", "claude-sonnet-4-6", "claude-mythos-5", "gpt-6-sol", "claude", ""] {
            assert!(!covered(not), "{not}");
        }
    }

    #[test]
    fn daybreak_is_what_the_accounts_have() {
        let model = |id: &str, access: serde_json::Value| json!({ "provider": "openai-codex", "id": id, "accountAccess": access });
        let blue = json!({ "cyberPrograms": ["standard", "daybreak_blue"] });
        let plain = json!({ "cyberPrograms": ["standard"] });
        let (daybreak, some) = read(&json!([
            model("a", json!({ "1": blue, "2": blue })),
            model("b", json!({ "1": blue, "2": plain })),
            model("c", json!({ "1": plain, "2": {} })),
            model("d", json!(null)),
            { "provider": "other", "id": "e", "accountAccess": { "1": blue } },
        ]));
        let known = Known { claude: Tier::Defense, daybreak, some, by_key: false };
        assert_eq!(["a", "b", "c", "d", "e"].map(|m| known.of(&format!("openai-codex/{m}"))), [Some("Daybreak Blue"), Some("Daybreak Blue on some accounts"), None, None, None]);
        // The same model on an account that is paid by use is another account's.
        assert_eq!(known.of("openai/a"), None);
        assert_eq!(known.of("anthropic/claude-opus-5-6"), Some("CVP: Defense Access"));
        assert_eq!(Known { by_key: true, ..known.clone() }.of("anthropic/claude-opus-5-6"), None);
        assert_eq!(Known { claude: Tier::None, ..known }.of("anthropic/claude-opus-5-6"), None);
    }
}
