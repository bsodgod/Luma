//! What a phone sees of the changes in IDA. It has a page of its own, `page/idalog.js`.

use super::{Change, Found, Luma, SORTS, agent, before, mark, title, unsure};
use crate::chat::mild;
use crate::hub;
use crate::look::folder;
use crate::omp::plain;
use crate::phone::Back;
use gpui_kit::*;
use serde_json::{Value, json};

/// So many go to a phone at once.
const SENT: usize = 60;

/// So many places that a script changed go with it.
const LINES: usize = 50;

/// Without the name of the person's account. IDA answers in JSON, where each stroke of a path stands twice.
fn safe(text: &str) -> String {
    let twice = hub::user().display().to_string().replace('\\', "\\\\");
    mild(&plain(&if twice.is_empty() { text.into() } else { text.replace(&twice, "~") }))
}

impl Luma {
    fn phone_change(&self, c: &Change) -> Value {
        json!({ "id": c.id, "title": safe(&title(c)), "ea": safe(&c.ea), "file": self.parts.idalog.file(&c.db, &c.file), "failed": c.ok == Some(0), "mark": mark(c), "at": c.ts, "chat": mild(&self.idalog_chat(&c.chat)) })
    }

    fn phone_change_whole(&self, c: &Change) -> Value {
        let mut all = self.phone_change(c);
        let chat = self.saved.chats.iter().any(|k| k.id == c.chat).then_some(&c.chat);
        let more = json!({
            "tool": plain(&c.tool), "kind": plain(&c.kind), "offset": c.offset, "new": safe(&before::set_to(c, before::NARROW)), "before": before::stood(c, before::NARROW).map(|text| safe(&text)), "hints": before::hints(c), "why": safe(&c.why), "unsure": unsure(c).map(|text| safe(&text)), "agent": agent(&c.who, &c.model), "open": chat,
            "was": before::lines(c).into_iter().take(LINES).map(|(at, kind, what)| json!([format!("{at} {kind}"), safe(&what)])).collect::<Vec<_>>(), "more": c.was.len().saturating_sub(LINES) + c.more,
            "code": safe(&c.code), "reply": safe(&c.reply), "others": c.others.iter().map(|o| self.phone_change(o)).collect::<Vec<_>>(),
        });
        if let (Value::Object(all), Value::Object(more)) = (&mut all, more) {
            all.extend(more);
        }
        all
    }

    /// Only how many there are, and who is at it now. The page asks for the rest itself, for it searches.
    pub(super) fn told_idalog(&self, _: &str) -> Value {
        let l = &self.parts.idalog;
        let now = l.holds.iter().map(|h| mild(&self.idalog_changes(h))).collect::<Vec<_>>();
        json!({ "folder": self.saved.project.as_deref().map(folder), "total": l.found.total, "now": now })
    }

    pub(super) fn idalog_from_phone(&mut self, what: &str, with: &Value, back: Back, window: &mut Window, cx: &mut Context<Self>) {
        let word = |key: &str| with[key].as_str().unwrap_or_default().chars().take(1000).collect::<String>();
        let mut ask = match what {
            "list" => json!({ "op": "ida_changes", "query": word("query"), "sort": word("sort"), "most": SENT }),
            "one" => json!({ "op": "ida_change", "change": with["change"].as_u64().unwrap_or(0) }),
            _ => return back.give(Err("This cannot be done from a phone.".into())),
        };
        let Some(project) = self.saved.project.clone() else { return back.give(Err("No folder is open on the PC.".into())) };
        ask["cwd"] = project.into();
        let one = what == "one";
        self.ask_idalog(ask, window, cx, move |this, said, _, _| {
            back.give(said.and_then(|v| if one {
                serde_json::from_value::<Change>(v).map(|c| this.phone_change_whole(&c)).map_err(|_| "This change is not in the list any more.".into())
            } else {
                let found: Found = serde_json::from_value(v).map_err(|_| "The list could not be read.".to_string())?;
                let sorts = SORTS.iter().filter_map(|(id, name)| Some(json!([id, name, found.counts.get(*id).copied().filter(|n| *n > 0 || id.is_empty())?])));
                Ok(json!({ "list": found.list.iter().map(|c| this.phone_change(c)).collect::<Vec<_>>(), "found": found.found, "sorts": sorts.collect::<Vec<_>>() }))
            }));
        });
    }
}

#[cfg(test)]
mod tests {
    use super::safe;
    use crate::hub;
    use serde_json::json;

    #[test]
    fn a_phone_does_not_learn_the_name_of_the_account() {
        let home = hub::user().display().to_string();
        let answer = json!({ "path": format!("{home}\\demos\\a.i64") }).to_string();
        assert_eq!(safe(&answer), r#"{"path":"~\\demos\\a.i64"}"#);
        assert_eq!([safe(&format!("{home}\\a")), safe(&format!("{}/a", home.replace('\\', "/"))), safe("a\\b")], ["~\\a", "~/a", "a\\b"]);
    }
}
