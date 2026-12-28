//! The Vault, as a phone gets it, and what it may do there.

use super::{FOLDERS, TEMPLATES, folder_name, path_of, top, without_head};
use crate::Luma;
use crate::hub::{Doc, Hit, Note};
use crate::phone::{Back, UNKNOWN};
use gpui_kit::{Context, Window};
use serde_json::{Value, json};
use std::collections::HashSet;

/// Documents in a list, as many as the backend gives at once.
const LISTED: usize = 1000;
/// Letters of a document that can be written on a phone.
const LONGEST: usize = 400_000;

/// Whether this can be the path of a document. The backend looks for itself that it stays in the Vault.
fn good(path: &str) -> bool {
    path.chars().count() <= 300
        && path.to_lowercase().ends_with(".md")
        && !path.contains(|c: char| c.is_control() || matches!(c, '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|'))
        && path.split('/').all(|part| !part.trim().is_empty() && !part.starts_with('.'))
}

fn docs(notes: &[Note]) -> Vec<Value> {
    notes.iter().take(LISTED).map(|n| json!({ "path": n.path, "title": n.title, "folder": top(&n.path), "folder_name": folder_name(top(&n.path)), "tags": n.tags, "at": n.updated_at })).collect()
}

/// Too much to be written on a phone, so that a part of it never takes the place of all.
fn long(doc: &Doc) -> bool {
    doc.truncated || doc.content.chars().nth(LONGEST).is_some()
}

fn read(doc: &Doc) -> Value {
    let whole = doc.content.char_indices().nth(LONGEST).map_or(doc.content.as_str(), |(at, _)| &doc.content[..at]);
    // One document can lead to another more than once.
    let (mut to, mut from) = (HashSet::new(), HashSet::new());
    let links: Vec<_> = doc.links.iter().filter(|l| to.insert(&l.target)).map(|l| json!({ "name": l.target, "path": l.resolved_path.as_deref().unwrap_or_default() })).collect();
    let back: Vec<_> = doc.backlinks.iter().filter(|l| from.insert(&l.source_path)).map(|l| json!({ "path": l.source_path, "title": l.source_title })).collect();
    json!({ "path": doc.path, "title": doc.title, "text": without_head(whole), "whole": whole, "tags": doc.tags, "words": doc.word_count, "at": doc.updated_at, "links": links, "back": back, "cut": long(doc) })
}

impl Luma {
    pub fn told_vault(&self) -> Value {
        let v = &self.state.snapshot.vault;
        let projects: Vec<_> = v.projects.iter().map(|p| json!({ "id": p.id, "name": p.name, "notes": p.note_count, "open": p.id == v.active_project })).collect();
        let tags: Vec<_> = v.tags.iter().take(60).map(|t| json!({ "tag": t.tag, "count": t.count })).collect();
        json!({
            "project": v.active_project, "projects": projects, "docs": docs(&v.notes), "tags": tags,
            "folders": FOLDERS.map(|id| json!({ "id": id, "name": folder_name(id) })), "templates": TEMPLATES.map(|(id, name)| json!({ "id": id, "name": name })),
        })
    }

    /// Asks the backend for a phone, which gets the refusal if there is one. The PC says nothing of it.
    pub fn ask_for_phone(&self, tool: &str, args: Value, back: Back, window: &Window, cx: &mut Context<Self>, then: impl FnOnce(&mut Self, Value, Back, &mut Window, &mut Context<Self>) + 'static) {
        self.request(json!({ "tool": tool, "args": args }), window, cx, move |this, answer, window, cx| match answer {
            Ok(answer) => then(this, answer.data, back, window, cx),
            Err(why) => back.no(why),
        });
    }

    pub fn vault_from_phone(&mut self, what: &str, with: &Value, back: Back, window: &mut Window, cx: &mut Context<Self>) {
        let text = |key: &str| with[key].as_str().unwrap_or_default().trim();
        let v = &self.state.snapshot.vault;
        // The backend would make a Vault for any other name.
        let known = |id: &str| !id.is_empty() && (id == v.active_project || v.projects.iter().any(|p| p.id == id));
        let Some(project) = Some(text("project")).filter(|id| known(id)).map(str::to_string) else { return back.no("This project is no longer in the Vault.") };
        let path = text("path").to_string();
        if matches!(what, "read" | "save" | "remove") && !good(&path) {
            return back.no("There is no such document.");
        }
        match what {
            "list" => self.ask_for_phone("vault_list", json!({ "project": project, "limit": LISTED }), back, window, cx, |_, mut data, back, _, _| {
                back.give(serde_json::from_value::<Vec<Note>>(data["notes"].take()).map(|all| json!({ "docs": docs(&all) })).map_err(|e| format!("The list could not be read: {e}")));
            }),
            "read" => self.ask_for_phone("vault_read", json!({ "project": project, "path": path }), back, window, cx, |_, data, back, _, _| {
                back.give(serde_json::from_value(data).map(|doc| read(&doc)).map_err(|e| format!("The document could not be read: {e}")));
            }),
            "search" => {
                let query = text("query");
                if !(2..=200).contains(&query.chars().count()) {
                    return back.no("Write two letters or more to search for.");
                }
                self.ask_for_phone("vault_search", json!({ "project": project, "query": query, "limit": 30 }), back, window, cx, |_, mut data, back, _, _| {
                    let one = |h: &Hit| json!({ "path": h.path, "title": h.title, "lines": h.snippets.iter().map(|s| &s.text).collect::<Vec<_>>() });
                    back.give(serde_json::from_value::<Vec<Hit>>(data["matches"].take()).map(|all| json!({ "found": all.iter().map(one).collect::<Vec<_>>() })).map_err(|e| format!("What was found could not be read: {e}")));
                });
            }
            "new" => {
                let (title, folder) = (text("title"), FOLDERS.into_iter().find(|f| with["folder"] == *f));
                let template = if text("template").is_empty() { Some("note") } else { TEMPLATES.iter().map(|(id, _)| *id).find(|id| *id == text("template")) };
                let (Some(folder), Some(template)) = (folder, template) else { return back.no("Choose a folder and a template from the lists.") };
                let Some(path) = path_of(folder, title) else { return back.no("Give it a title.") };
                if title.chars().count() > 120 || !good(&path) {
                    return back.no("This title cannot be the name of a file. Choose a shorter or plainer one.");
                }
                let args = json!({ "project": project, "path": path, "template": template, "title": title, "overwrite": false });
                self.request(json!({ "tool": "vault_write", "args": args }), window, cx, move |this, answer, window, cx| match answer {
                    Ok(answer) => {
                        back.give(Ok(json!({ "path": answer.data["path"].as_str().unwrap_or(&path) })));
                        this.refresh(window, cx);
                    }
                    Err(why) if why.starts_with("Note already exists") => back.no("There is a document with this name already. Choose another title."),
                    Err(why) => back.no(why),
                });
            }
            "save" => {
                let (Some(text), Some(at)) = (with["text"].as_str(), with["at"].as_str()) else { return back.no("This did not arrive whole.") };
                if text.trim().is_empty() {
                    return back.no("There is nothing left in it. Remove the document instead.");
                }
                if text.chars().nth(LONGEST).is_some() {
                    return back.no("This is too long to be saved from a phone.");
                }
                self.save_for_phone(project, path, format!("{}\n", text.trim_end_matches('\n')), at.into(), back, window, cx);
            }
            "remove" => {
                if self.vault.project == project && self.vault.doc.as_ref().is_some_and(|d| d.path == path) && self.vault.unsaved(cx) {
                    return back.no("Somebody is writing in this document on the PC and has not saved yet.");
                }
                self.ask_for_phone("vault_delete", json!({ "project": project, "path": path }), back, window, cx, |this, _, back, window, cx| {
                    back.done(Ok(()));
                    this.refresh(window, cx);
                });
            }
            _ => back.no(UNKNOWN),
        }
    }

    /// Saves a document only if it still is what the phone was shown. Text that is being written on the PC is safe: the PC
    /// asks before it replaces this version.
    fn save_for_phone(&self, project: String, path: String, text: String, at: String, back: Back, window: &Window, cx: &mut Context<Self>) {
        self.ask_for_phone("vault_read", json!({ "project": project, "path": path }), back, window, cx, move |this, data, back, window, cx| {
            let doc: Doc = match serde_json::from_value(data) {
                Ok(doc) => doc,
                Err(why) => return back.no(format!("The document could not be read: {why}")),
            };
            // Asked for a document that is gone, the backend may read another one of that name.
            // The same words again are what this phone saved before and did not hear about.
            if doc.path != path || doc.updated_at != at && doc.content.trim_end_matches('\n') != text.trim_end_matches('\n') {
                return back.no("This document was changed since you opened it. Open it again before you save, so that nothing is lost.");
            }
            if long(&doc) {
                return back.no("This document is too long to be changed on a phone.");
            }
            this.ask_for_phone("vault_write", json!({ "project": project, "path": path, "content": text, "overwrite": true }), back, window, cx, move |this, _, back, window, cx| {
                let ask = json!({ "tool": "vault_read", "args": { "project": project, "path": path, "metadataOnly": true } });
                this.request(ask, window, cx, |this, answer, window, cx| {
                    // It is saved in any case. Without the time the phone has to open it again before it can save once more.
                    back.give(Ok(json!({ "at": answer.ok().and_then(|a| a.data["updatedAt"].as_str().map(str::to_string)).unwrap_or_default() })));
                    this.refresh(window, cx);
                });
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::{LONGEST, good, read};
    use crate::hub::Doc;
    use serde_json::json;

    #[test]
    fn only_documents_have_a_path() {
        assert!(["a.md", "02-Notes/A b.MD", "02-Notes/deep/é.md"].iter().all(|p| good(p)));
        for odd in ["", ".md", "a", "a.txt", "../a.md", "a/../b.md", "/a.md", "a//b.md", ".git/a.md", "C:/a.md", r"a\b.md", "a\n.md", "a?.md", " /a.md"] {
            assert!(!good(odd), "{odd:?}");
        }
        assert!(!good(&format!("{}.md", "a".repeat(300))));
    }

    #[test]
    fn a_document_is_told_with_and_without_its_head() {
        let doc: Doc = serde_json::from_value(json!({
            "path": "a.md", "title": "A", "tags": ["x"], "wordCount": 2, "updatedAt": "t", "content": "---\ntitle: A\n---\n\nHi [[B]] [[B]] [[C]]", "truncated": false,
            "links": [{ "target": "B", "resolvedPath": "b.md" }, { "target": "B", "resolvedPath": "b.md" }, { "target": "C", "resolvedPath": null }],
            "backlinks": [{ "sourcePath": "b.md", "sourceTitle": "Bee", "line": 1 }, { "sourcePath": "b.md", "sourceTitle": "Bee", "line": 2 }],
        }))
        .unwrap();
        let told = read(&doc);
        assert_eq!((&told["text"], &told["cut"], &told["tags"]), (&json!("Hi [[B]] [[B]] [[C]]"), &json!(false), &json!(["x"])));
        assert_eq!((told["whole"].as_str(), told["at"].as_str()), (Some(doc.content.as_str()), Some("t")));
        assert_eq!(told["links"], json!([{ "name": "B", "path": "b.md" }, { "name": "C", "path": "" }]));
        assert_eq!(told["back"], json!([{ "path": "b.md", "title": "Bee" }]));
        let told = read(&Doc { content: "é".repeat(LONGEST + 1), ..Default::default() });
        assert!(told["cut"] == true && told["whole"].as_str().is_some_and(|t| t.chars().count() == LONGEST));
        assert_eq!(read(&Doc { content: "é".repeat(LONGEST), ..Default::default() })["cut"], false);
    }
}
