//! The open disassemblers, as a phone gets them.

use super::Unit;
use crate::Luma;
use crate::look::folder;
use crate::phone::{Back, UNKNOWN, fingerprint};
use gpui_kit::{Context, Window};
use serde_json::{Value, json};

/// What a phone calls a database. OMP's own names for them can hold a path, which would tell the person's name.
fn key(unit: &Unit) -> Option<String> {
    fingerprint(&unit.id).map(|all| all[..16].into())
}

impl Luma {
    pub fn told_units(&self) -> Value {
        let one = |u: &Unit| json!({ "id": key(u), "name": folder(if u.label.is_empty() { "Database" } else { &u.label }), "state": u.status });
        json!({ "engine": self.in_use().0, "units": self.state.snapshot.disassembler.open_units.iter().map(one).collect::<Vec<_>>() })
    }

    pub fn unit_from_phone(&mut self, what: &str, with: &Value, back: Back, window: &mut Window, cx: &mut Context<Self>) {
        if what != "stop" {
            return back.no(UNKNOWN);
        }
        let unit = self.state.snapshot.disassembler.open_units.iter().find(|u| key(u).is_some_and(|key| with["id"] == key));
        let Some(id) = unit.map(|u| u.id.clone()) else { return back.no("This database is not open any more.") };
        self.request(json!({ "tool": "ai_hub_stop_disasm_unit", "args": { "id": id } }), window, cx, |this, answer, window, cx| {
            // It is no error of the backend's when OMP stopped nothing.
            back.done(answer.and_then(|a| match a.data["result"]["ok"] == false {
                true => Err(a.data["result"]["message"].as_str().and_then(|m| m.lines().next()).unwrap_or("It could not be stopped.").into()),
                false => Ok(()),
            }));
            this.refresh(window, cx);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::{Unit, key};

    #[test]
    fn a_database_goes_without_its_path() {
        let unit = |id: &str| Unit { id: id.into(), ..Default::default() };
        let name = key(&unit(r"disasm:C:\Users\ann\a.exe")).unwrap();
        assert!(name.len() == 16 && name.bytes().all(|b| b.is_ascii_hexdigit()) && Some(name) != key(&unit(r"disasm:C:\Users\ann\b.exe")));
    }
}
