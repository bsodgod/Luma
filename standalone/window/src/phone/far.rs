//! What a phone may ask for besides plain messages, and which part of Luma answers. Each part keeps its own rules, for
//! what a phone sends may be anything.

use super::door::Back;
use crate::features::ALL;
use crate::{Luma, Reading};
use gpui_kit::{Context, Window};
use serde_json::{Value, json};

/// These ask Luma's core, and without it nobody would answer. Or they start what minds how much of a plan is used, which
/// only the core reads: a phone has no line that says that such a thing waits for it.
fn needs_hub(part: &str, what: &str) -> bool {
    match part {
        "vault" | "note" | "route" | "account" | "mcp" | "setting" | "unit" | "run" => true,
        "jobs" => what == "run",
        "many" => !matches!(what, "pause" | "stop" | "alone" | "stay"),
        _ => false,
    }
}

/// These pages show what Luma's core knows. Until that was read, everything on them would seem to be empty.
fn shows_hub(page: &str) -> bool {
    matches!(page, "vault" | "notes" | "usage" | "routing" | "providers" | "mcps" | "settings" | "disasm")
}

/// Where it can be started again is not on the page that this stands on.
const NO_CORE: &str = "Luma's core is not running. Press Start again on the page Chats";

impl Luma {
    /// A page as a phone shows it. It is made again whenever something changes, so nothing here takes long.
    pub(super) fn told_page(&self, name: &str) -> Value {
        let (page, more) = name.split_once('/').unwrap_or((name, ""));
        if !self.loaded && shows_hub(page) {
            let why = if self.hub.is_none() && self.stopped.is_some() { format!("Nothing to show yet. {NO_CORE}.") } else { self.waiting("Loading…") };
            return json!({ "wait": why });
        }
        match (page, more) {
            ("swarm", "") => self.told_board(),
            ("team", id) => self.told_team(id),
            ("vault", "") => self.told_vault(),
            ("notes", "") => self.told_notes(),
            ("usage", "") => self.told_usage(),
            ("routing", "") => self.told_routes(),
            ("providers", "") => self.told_accounts(),
            ("mcps", "") => self.told_mcps(),
            ("settings", "") => self.told_settings(),
            ("disasm", "") => self.told_units(),
            (id, more) => ALL.iter().find(|f| f.id == id).and_then(|f| f.phone.as_ref()).map_or_else(|| json!({ "gone": true }), |p| (p.told)(self, more)),
        }
    }

    pub(super) fn grant_more(&mut self, phone: &str, chat: &str, with: &Value, back: Back, window: &mut Window, cx: &mut Context<Self>) {
        let (part, what) = with["do"].as_str().and_then(|what| what.split_once('.')).unwrap_or_default();
        if self.hub.is_none() && needs_hub(part, what) {
            return if self.stopped.is_some() { back.no(format!("{NO_CORE}, then try once more.")) } else { back.no("Luma is still starting. Try again in a moment.") };
        }
        match part {
            "chat" if what == "new" => {
                let ids: Vec<String> = with["pictures"].as_array().into_iter().flatten().filter_map(|p| p.as_str().map(Into::into)).collect();
                let Some(key) = with["key"].as_str().filter(|k| (8..=64).contains(&k.len())) else { return back.no("This did not arrive whole.") };
                back.give(self.once(phone, key, &ids, |this, pictures| this.new_from_phone(with, pictures, window, cx).map(|id| json!({ "id": id }))));
            }
            "chat" => self.chat_from_phone(what, chat, with, back, window, cx),
            "team" => self.team_from_phone(what, with, back, window, cx),
            "notify" => self.notify_from_phone(phone, what, with, back, window, cx),
            "run" => self.run_from_phone(what, with, back, window, cx),
            "vault" => self.vault_from_phone(what, with, back, window, cx),
            "note" => self.note_from_phone(what, with, back, window, cx),
            "route" => self.route_from_phone(what, with, back, window, cx),
            "account" => self.account_from_phone(what, with, back, window, cx),
            "mcp" => self.mcp_from_phone(what, with, back, window, cx),
            "setting" => self.setting_from_phone(what, with, back, window, cx),
            "unit" => self.unit_from_phone(what, with, back, window, cx),
            "luma" => match what {
                // After Luma's core ended by itself.
                "start" if self.hub.is_none() => {
                    self.start(window, cx);
                    self.start_history(window, cx);
                    back.done(self.hub.as_ref().map(|_| ()).ok_or_else(|| self.stopped.as_ref().map_or_else(String::new, ToString::to_string)));
                }
                "start" => back.done(Ok(())),
                "refresh" => {
                    if self.reading == Reading::No {
                        self.refresh(window, cx);
                    }
                    back.done(Ok(()));
                }
                _ => back.no(UNKNOWN),
            },
            id => match ALL.iter().find(|f| f.id == id).and_then(|f| f.phone.as_ref()) {
                Some(p) => (p.act)(self, what, with, back, window, cx),
                None => back.no(UNKNOWN),
            },
        }
        cx.notify();
    }
}

/// With full access a model runs any command unasked.
pub const NOT_ALL: &str = "Full access is off for phones. Allow it on the PC under Settings, Phone.";
/// The page on the phone is from another version than this window.
pub const UNKNOWN: &str = "This Luma does not know that. Close the page on the phone and open it again.";

#[cfg(test)]
mod tests {
    use super::{needs_hub, shows_hub};
    use crate::features::ALL;

    #[test]
    fn only_what_asks_the_core_needs_it() {
        assert!(["vault", "note", "route", "account", "mcp", "setting", "unit", "run"].into_iter().all(|part| needs_hub(part, "stop")));
        assert!(!["chat", "team", "findings", "shelf", "done", "helpers", "skills", "idalog", "notify", "luma"].into_iter().any(|part| needs_hub(part, "run")));
        // Everything at work can be stopped. What starts by the figures of the plans cannot, for those would be old.
        assert!(["stop", "on"].into_iter().all(|what| !needs_hub("jobs", what)) && ["pause", "stop", "alone", "stay"].into_iter().all(|what| !needs_hub("many", what)));
        assert!(needs_hub("jobs", "run") && ["run", "four", "go", "past", "other", "again"].into_iter().all(|what| needs_hub("many", what)));
    }

    #[test]
    fn a_page_with_a_stop_on_it_never_waits_for_the_core() {
        assert!(["vault", "notes", "usage", "routing", "providers", "mcps", "settings", "disasm"].into_iter().all(shows_hub));
        assert!(!["swarm", "team"].into_iter().chain(ALL.iter().map(|f| f.id).filter(|id| *id != "usage")).any(shows_hub));
    }
}
