//! What a phone sees of the findings, and what it can do with them. It has a page of its own, `page/findings.js`.

use super::{Brief, Finding, Found, KINDS, Luma, logged, state, who};
use crate::chat::mild;
use crate::look::folder;
use crate::phone::Back;
use gpui_kit::*;
use serde_json::{Value, json};

/// So many go to a phone at once.
const SENT: usize = 60;

fn brief(b: &Brief) -> Value {
    json!({ "id": b.id, "name": mild(&b.name), "kind": b.kind, "place": if b.place.is_empty() { &b.program } else { &b.place }, "claim": mild(&b.claim), "state": if b.doubt { "doubt" } else { &b.status }, "old": b.old })
}

fn whole(f: &Finding) -> Value {
    json!({
        "id": f.id, "name": mild(&f.name), "kind": f.kind, "claim": mild(&f.claim), "proof": mild(&f.proof), "program": mild(&f.program), "build": mild(&f.build), "place": if f.seen.is_empty() { &f.place } else { "" }, "seen": f.seen, "rva": f.rva,
        "status": f.status, "state": if f.doubt.is_empty() { &f.status } else { "doubt" }, "says": state(&f.status, &f.judge), "why": mild(&f.why), "yours": f.judge == "you", "doubt": mild(&f.doubt), "doubter": who(&f.doubter), "by": who(&f.by), "at": f.ts,
        "old": f.old, "newest": f.newest, "from": f.from, "log": f.log.iter().map(|l| mild(&logged(l, l.new != f.why && l.new != f.doubt))).collect::<Vec<_>>(),
    })
}

impl Luma {
    /// Only how many there are. The page asks for the rest itself, for it searches.
    pub(super) fn told_findings(&self, _: &str) -> Value {
        let n = self.parts.findings.found.total;
        json!({ "folder": self.saved.project.as_deref().map(folder), "total": n, "kinds": KINDS, "changed": self.parts.findings.changed })
    }

    pub(super) fn findings_from_phone(&mut self, what: &str, with: &Value, back: Back, window: &mut Window, cx: &mut Context<Self>) {
        let id = with["finding"].as_u64().unwrap_or(0);
        let word = |key: &str| with[key].as_str().unwrap_or_default().chars().take(1000).collect::<String>();
        let ask = match what {
            "list" => json!({ "op": "findings", "query": word("query"), "status": word("status"), "most": SENT }),
            "one" => json!({ "op": "finding", "finding": id }),
            "mark" if ["checked", "wrong", "guess"].contains(&word("status").as_str()) => json!({ "op": "finding_judge", "finding": id, "status": word("status"), "why": with["why"].as_str().unwrap_or_default() }),
            _ => return back.give(Err("This cannot be done from a phone.".into())),
        };
        let what = what.to_string();
        self.ask_findings(ask, window, cx, move |this, said, _, _| {
            this.parts.findings.stale |= what == "mark";
            back.give(said.and_then(|v| match what.as_str() {
                "list" => serde_json::from_value::<Found>(v).map(|f| json!({ "list": f.list.iter().map(brief).collect::<Vec<_>>(), "found": f.found, "total": f.total, "counts": { "": f.counts.all, "guess": f.counts.guess, "checked": f.counts.checked, "wrong": f.counts.wrong, "doubt": f.counts.doubt } })),
                _ => serde_json::from_value::<Finding>(v).map(|f| whole(&f)),
            }.map_err(|_| "This finding is gone.".into())));
        });
    }
}
