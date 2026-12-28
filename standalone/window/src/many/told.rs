//! What a phone sees of the lists, and what it can do with them. It has a page of its own, `page/many.js`.

use super::rules::{List, Phase, State};
use super::view::{far, state};
use super::now;
use crate::Luma;
use crate::chat::mild;
use crate::look::{folder, maker};
use crate::phone::Back;
use gpui_kit::*;
use serde_json::{Value, json};

/// So many rows go to a phone.
const ROWS: usize = 50;

/// So much of a text goes to a phone. The sign at its end also tells `mild` that a folder may be cut in two there.
fn short(text: &str) -> String {
    match text.char_indices().nth(200) {
        Some((end, _)) => mild(&format!("{}…", &text[..end])),
        None => mild(text),
    }
}

/// The rows a phone shows: the last ones that are through, by their place in the list.
fn latest(list: &List) -> Vec<Value> {
    let some = list.rows.iter().enumerate().rev().filter(|(_, r)| !matches!(r.state, State::Waits | State::Works)).take(ROWS);
    some.map(|(i, r)| {
        json!({ "n": i + 1, "item": short(r.label()), "state": state(r.state).0, "cells": r.cells.iter().map(|c| short(c)).collect::<Vec<_>>(), "note": short(&r.note) })
    }).collect()
}

impl Luma {
    /// The lists in memory, and one of them by its number with its latest rows.
    pub(super) fn told_many(&self, which: &str) -> Value {
        let one = |l: &List| {
            let bar = self.many_bar(l);
            // What needs the form is done at the PC, and questions have a page of their own.
            let ways: Vec<_> = bar.iter().flat_map(|b| &b.ways).filter(|w| !["change", "answer"].contains(&w.what)).map(|w| json!({ "what": w.what, "name": w.name, "main": w.main })).collect();
            let n = l.counts();
            let wrong: Vec<_> = [(n.failed, "failed"), (n.refused, "refused"), (n.missing, "missing")].iter().filter(|w| w.0 > 0).map(|w| format!("{} {}", w.0, w.1)).collect();
            json!({ "id": l.id, "title": mild(&l.title), "folder": folder(&l.folder), "far": far(l, now()), "over": n.over(), "all": n.all, "works": l.works(), "pauses": l.stand.phase == Phase::Works, "stops": !l.agents.is_empty(), "color": format!("#{:06x}", maker(&l.spec.model)),
                "wrong": wrong.join(", "),
                "text": bar.as_ref().map(|b| mild(&b.text)), "note": bar.as_ref().map(|b| mild(&b.note)), "needs": bar.as_ref().is_some_and(|b| b.needs), "ways": ways })
        };
        let lists = &self.parts.many.lists;
        if let Some(list) = which.parse().ok().and_then(|id| self.parts.many.list(id)) {
            let mut told = one(list);
            told["columns"] = list.spec.columns.iter().map(|c| mild(&c.name)).collect();
            told["rows"] = latest(list).into();
            return told;
        }
        json!({ "lists": lists.iter().rev().map(one).collect::<Vec<_>>() })
    }

    pub(super) fn many_from_phone(&mut self, what: &str, with: &Value, back: Back, window: &mut Window, cx: &mut Context<Self>) {
        if !["run", "four", "go", "pause", "stop", "alone", "stay", "past", "other", "again"].contains(&what) {
            return back.give(Err("This cannot be done from a phone.".into()));
        }
        let id = with["list"].as_u64().unwrap_or(0);
        // The other model may be a different one by now than what the phone showed.
        if what == "other" && !self.parts.many.list(id).and_then(|l| self.many_bar(l)).is_some_and(|b| b.ways.iter().any(|w| w.what == what && with["name"] == w.name.as_str())) {
            return back.give(Err("The list has moved on meanwhile.".into()));
        }
        let done = self.many_way(id, what, window, cx);
        back.give(done.map(|()| Value::Null));
    }
}

#[cfg(test)]
mod tests {
    use super::{ROWS, latest, short};
    use crate::hub;
    use crate::many::rules::{List, Row, Spec, Stand, State};

    #[test]
    fn a_phone_gets_the_latest_rows_only() {
        let mut rows = vec![Row { given: vec!["a".into()], state: State::Done, cells: vec!["x".repeat(5000)], ..Default::default() }; 80];
        rows.push(Row { given: vec!["later".into()], ..Default::default() });
        let told = latest(&List::new(1, "D:/x".into(), "T".into(), Spec::default(), rows, Stand::default()));
        assert_eq!((told.len(), told[0]["n"].as_u64(), told[0]["cells"][0].as_str().unwrap().chars().count()), (ROWS, Some(80), 201));
    }

    #[test]
    fn a_text_that_is_cut_in_the_persons_folder_does_not_tell_it() {
        let home = hub::user().display().to_string();
        let before = "x".repeat(201 - home.chars().count());
        assert_eq!(short(&format!("{before}{home}")), format!("{before}~…"));
        assert_eq!((short(&home), short("öö")), ("~".into(), "öö".into()));
    }
}
