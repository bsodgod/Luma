//! The notes for models, as a phone gets them, and what it may do with them.

use super::{Note, SCOPES, fit, size};
use crate::Luma;
use crate::phone::{Back, UNKNOWN};
use gpui_kit::{Context, Window};
use serde_json::{Value, json};

const GONE: &str = "This note is no longer there.";

fn scope_name(scope: &str) -> &str {
    SCOPES.iter().find(|(id, _)| *id == scope).map_or(scope, |(_, name)| name)
}

impl Luma {
    pub fn told_notes(&self) -> Value {
        let one = |n: &Note| json!({ "id": n.id, "title": n.title, "scope": n.scope, "scope_name": scope_name(&n.scope), "on": self.enabled(n), "at": n.updated_at, "size": size(n.content.len()) });
        json!({ "notes": self.state.snapshot.notes.iter().map(one).collect::<Vec<_>>(), "scopes": SCOPES.map(|(id, name)| json!({ "id": id, "name": name })) })
    }

    pub fn note_from_phone(&mut self, what: &str, with: &Value, back: Back, window: &mut Window, cx: &mut Context<Self>) {
        let note = self.state.snapshot.notes.iter().find(|n| with["id"] == n.id.as_str());
        // The notes here have no versions, so what is saved last would win.
        let writing = note.is_some_and(|n| self.notes.unsaved(cx) && self.notes.draft.as_ref().is_some_and(|d| d.id.as_ref() == Some(&n.id)));
        if writing && matches!(what, "save" | "remove") {
            return back.no("Somebody is writing in this note on the PC and has not saved yet.");
        }
        match (what, note) {
            ("save", _) => {
                let args = match self.note_to_save(with, note) {
                    Ok(args) => args,
                    Err(why) => return back.no(why),
                };
                // The phone did not hear that it was saved and asks again.
                let same = |n: &&Note| args["title"] == n.title.as_str() && args["content"] == n.content.as_str() && args["scope"] == n.scope.as_str();
                if let Some(n) = self.state.snapshot.notes.iter().find(same).filter(|_| note.is_none()) {
                    return back.give(Ok(json!({ "id": n.id })));
                }
                self.ask_for_phone("ai_hub_upsert_note", args, back, window, cx, |this, mut data, back, window, cx| {
                    let id = data["result"]["id"].as_str().unwrap_or_default().to_string();
                    this.take_notes(&mut data);
                    this.renew_draft(&id, window, cx);
                    back.give(Ok(json!({ "id": id })));
                    this.refresh(window, cx);
                });
            }
            (_, None) => back.no(GONE),
            ("read", Some(n)) => back.give(Ok(json!({ "id": n.id, "title": n.title, "text": n.content, "scope": n.scope, "on": self.enabled(n), "at": n.updated_at }))),
            ("switch", Some(n)) => {
                let (id, Some(on)) = (n.id.clone(), with["on"].as_bool()) else { return back.no("This did not arrive whole.") };
                self.ask_for_phone("ai_hub_set_note_enabled", json!({ "id": id, "enabled": on }), back, window, cx, move |this, mut data, back, window, cx| {
                    this.notes.switched.remove(&id);
                    this.take_notes(&mut data);
                    back.give(Ok(json!({ "at": this.state.snapshot.notes.iter().find(|n| n.id == id).map(|n| n.updated_at.as_str()) })));
                    this.refresh(window, cx);
                });
            }
            ("remove", Some(n)) => {
                let id = n.id.clone();
                self.ask_for_phone("ai_hub_delete_note", json!({ "id": id }), back, window, cx, move |this, mut data, back, window, cx| {
                    this.let_go_of_note(&id);
                    this.take_notes(&mut data);
                    back.done(Ok(()));
                    this.refresh(window, cx);
                });
            }
            _ => back.no(UNKNOWN),
        }
    }

    /// What the backend is told to save, if a phone may save this. `old` is the note it is about.
    fn note_to_save(&self, with: &Value, old: Option<&Note>) -> Result<Value, String> {
        let text = |key: &str| with[key].as_str().unwrap_or_default();
        if old.is_none() && !text("id").is_empty() {
            return Err(GONE.into());
        }
        let (title, content) = fit(text("title"), text("text"))?;
        // One that was made elsewhere can have a scope that is not in the list.
        let scope = SCOPES.iter().map(|(id, _)| *id).chain(old.map(|n| n.scope.as_str())).find(|id| *id == text("scope")).ok_or("Choose who gets this note.")?;
        // The same words again are what this phone saved before and did not hear about.
        if old.is_some_and(|n| with["at"] != n.updated_at.as_str() && !(n.title == title && n.content == content && n.scope == scope)) {
            return Err("This note was changed since you opened it. Open it again before you save, so that nothing is lost.".into());
        }
        // Left out, the backend would turn a note that is off back on.
        let on = with["on"].as_bool().unwrap_or_else(|| old.is_none_or(|n| self.enabled(n)));
        let mut args = json!({ "title": title, "content": content, "scope": scope, "enabled": on });
        if let Some(n) = old {
            args["id"] = n.id.as_str().into();
        }
        Ok(args)
    }

    /// The backend answers a change with all notes, so nobody is shown the old ones until the state is read again.
    fn take_notes(&mut self, data: &mut Value) {
        if let Ok(notes) = serde_json::from_value(data["notes"].take()) {
            self.state.snapshot.notes = notes;
        }
    }

    /// Puts the new text into the editor on the PC, if it is open there and nothing was written in it. Saving the old text
    /// later would undo what the phone did.
    fn renew_draft(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.notes.unsaved(cx) {
            return;
        }
        let Some(note) = self.state.snapshot.notes.iter().find(|n| n.id == id).cloned() else { return };
        let Some(draft) = self.notes.draft.as_mut().filter(|d| d.id.as_deref() == Some(id)) else { return };
        draft.title.update(cx, |title, cx| title.set_value(note.title, window, cx));
        draft.text.update(cx, |text, cx| text.set_value(note.content, window, cx));
        draft.scope = note.scope;
        draft.was = draft.now(cx);
    }
}
