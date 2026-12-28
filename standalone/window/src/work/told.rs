//! The page on a phone.

use super::{Group, Row};
use crate::Luma;
use crate::chat::mild;
use crate::features;
use crate::look::{folder, maker};
use crate::phone::{Back, UNKNOWN};
use gpui_kit::{Context, Window};
use serde_json::{Value, json};

impl Luma {
    pub(super) fn told_work(&self) -> Value {
        let rows = self.rows();
        let line = |r: &Row| {
            let asks = self.asks_of(r);
            let ask = asks.first().map(|(known, ask)| json!({ "chat": known.id, "who": if r.swarm { mild(&known.title) } else { String::new() }, "ask": self.asked_with(ask), "rest": asks.len() - 1 }));
            json!({
                "id": r.id, "title": mild(&r.title), "folder": folder(&r.project), "color": format!("#{:06x}", maker(&r.model)), "swarm": r.swarm, "hidden": !r.of.is_empty(), "page": r.own.then_some(&r.of), "kind": features::sheet(&r.of).filter(|_| r.own).map(|s| s.name), "own": r.own.then(|| r.id.split_once('-').map(|(_, id)| id)),
                "at": r.at, "line": mild(&r.line), "asks": ask, "later": r.of.is_empty() && !r.own,
            })
        };
        let groups = Group::ALL.map(|(group, name)| json!({ "name": name, "over": group.over(), "all": group.ended(), "aside": group == Group::Aside, "rows": rows.iter().filter(|r| r.group == group).map(line).collect::<Vec<_>>() }));
        json!({ "groups": groups })
    }

    pub(super) fn work_from_phone(&mut self, what: &str, with: &Value, back: Back, window: &mut Window, cx: &mut Context<Self>) {
        let id = with["id"].as_str().unwrap_or_default();
        match what {
            "choices" => return back.give(self.later_told(id)),
            "later" => {
                let said = self.later_from_phone(id, with["pick"].as_str().unwrap_or_default(), window, cx);
                return back.give(said);
            }
            _ => {}
        }
        // Only what stood on the phone, for more may have ended since. One that is not there any more was seen already.
        let Some(ids) = with["ids"].as_array().filter(|_| what == "seen") else { return back.no(UNKNOWN) };
        for row in self.rows().iter().filter(|r| r.group.ended() && ids.iter().any(|id| *id == r.id.as_str())) {
            self.seen_work(&row.id, window, cx);
        }
        back.done(Ok(()));
    }
}
