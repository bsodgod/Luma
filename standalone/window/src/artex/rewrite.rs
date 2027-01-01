//! What Artex changes in the requests of the agents, or in the answers, on their way.

use super::paper::{Ask, Paper};
use super::site::Site;
use super::tune::{RULES, id, list, text};
use crate::Luma;
use crate::dialog::once;
use crate::look::*;
use gpui_kit::component::Disableable as _;
use gpui_kit::component::switch::Switch;
use gpui_kit::prelude::*;
use gpui_kit::*;
use serde_json::{Value, json};

/// What a rule can do, by Artex's words.
const DOES: [(&str, &str); 9] = [
    ("set_header", "Set a header"),
    ("delete_header", "Remove a header"),
    ("replace_header", "Replace in a header"),
    ("replace_body", "Replace in the body"),
    ("set_body", "Set the body"),
    ("replace_url", "Replace in the path"),
    ("set_path_query", "Set the path"),
    ("set_method", "Set the method"),
    ("set_status", "Set the status"),
];
const BOTH_WAYS: &[&str] = &["set_header", "delete_header", "replace_header", "replace_body", "set_body"];
const OF_HEADERS: &[&str] = &["set_header", "delete_header", "replace_header"];
const REPLACES: &[&str] = &["replace_header", "replace_body", "replace_url"];
const WITH_VALUE: &[&str] = &["set_header", "replace_header", "replace_body", "set_body", "replace_url", "set_path_query", "set_method", "set_status"];

/// What a rule does, in one line.
fn told(rule: &Value) -> String {
    let way = if text(rule, "phase") == "response" { "In answers" } else { "In requests" };
    let host = text(&rule["matchers"], "host");
    let does: Vec<_> = list(rule, "actions").iter().map(|a| {
        let name = DOES.iter().find(|d| d.0 == text(a, "type")).map_or(text(a, "type"), |d| d.1).to_lowercase();
        if text(a, "name").is_empty() { name } else { format!("{name} ({})", text(a, "name")) }
    }).collect();
    format!("{way}{}{}: {}", if host.is_empty() { "" } else { " at " }, host, does.join(", "))
}

/// What keeps a rule from working, if Artex says so.
fn wrong(rule: &Value) -> Option<String> {
    let load = text(rule, "load_error");
    let last = text(&rule["last_error"], "class");
    if !load.is_empty() { Some(format!("It does not work: {load}")) } else { (!last.is_empty()).then(|| format!("It went wrong lately: {last}")) }
}

/// The rule as Artex takes it. What the form does not ask about stays.
fn rule(old: &Value, v: &Value) -> Result<Value, String> {
    let mut all = old.clone();
    (all["name"], all["priority"]) = (v["name"].clone(), text(v, "priority").parse::<i64>().map_err(|_| "\"Place\" takes a whole number.")?.into());
    for key in ["host", "url_regex"] {
        all["matchers"][key] = v[key].clone();
    }
    all["matchers"]["methods"] = text(v, "methods").split([',', ' ']).filter(|m| !m.is_empty()).collect();
    let kind = text(v, "type");
    // One with more than one change was made elsewhere, and the form leaves those alone.
    if kind.is_empty() {
        return Ok(all);
    }
    let way = match kind {
        "set_status" => "response",
        _ if BOTH_WAYS.contains(&kind) => text(v, "phase"),
        _ => "request",
    };
    all["phase"] = way.into();
    if way == "request" && let Some(m) = all["matchers"].as_object_mut() {
        // These are about an answer.
        m.retain(|key, _| !["status", "resp_headers", "resp_body_regex"].contains(&key.as_str()));
    }
    let was = &old["actions"][0];
    let secret = v["sensitive"] == true;
    let mut does = json!({ "type": kind, "name": text(v, "header"), "regex": text(v, "regex"), "sensitive": secret });
    // Artex never gives a hidden value back, and keeps the one it has if none is sent.
    let hidden = was["value_set"] == true && text(was, "type") == kind;
    if WITH_VALUE.contains(&kind) && !(text(v, "value").is_empty() && hidden) {
        does["value"] = v["value"].clone();
    } else if hidden && !secret {
        return Err("Type the value again to no longer hide it.".into());
    }
    all["actions"] = json!([does]);
    Ok(all)
}

impl Site {
    pub(super) fn rewrites(&self) -> super::Told<Value> {
        self.ask("GET", "/api/traffic/rewrite-rules", None)
    }
}

impl Luma {
    pub(super) fn artex_rewrites(&self, v: &Value, cx: &mut Context<Self>) -> Div {
        let rows = list(v, "rules").iter().map(|rule| {
            let (key, it) = (id(rule), rule.clone());
            let (way, same) = (told(rule), key.clone());
            let busy = self.parts.artex.tune.working(&format!("rewrite-{key}"));
            let switch = Switch::new(SharedString::from(format!("artex-on-rewrite-{key}"))).accessibility_label(text(rule, "name").to_string()).checked(rule["enabled"] == true).disabled(busy).on_click(cx.listener(move |this, on: &bool, window, cx| {
                let (key, on) = (same.clone(), *on);
                this.artex_put(format!("rewrite-{key}"), move |site| site.told("POST", &format!("/api/traffic/rewrite-rules/{key}/toggle"), json!({ "enabled": on })), window, cx);
            }));
            let edit = button(SharedString::from(format!("artex-edit-rewrite-{key}")), "Edit").outline().on_click(once(cx, move |this, window, cx| this.artex_rewrite(Some(it.clone()), window, cx)));
            let about = col().min_w_0().child(pair(text(rule, "name").to_string(), way)).children(wrong(rule).map(|why| small().text_color(rgb(WAIT)).child(why)));
            line(SharedString::from(format!("artex-item-rewrite-{key}"))).child(cell(RULES[0]).child(about)).child(cell(RULES[2]).flex().items_center().justify_end().gap_3().child(switch).child(edit)).into_any_element()
        }).collect();
        let new = button("artex-rewrite-new", "New change").outline().on_click(once(cx, |this, window, cx| this.artex_rewrite(None, window, cx)));
        col()
            .child(heading("Change traffic", "Artex can change what the agents of every test send, and the answers they get. They go from the top, and each sees what the one before it made.", new))
            .child(table(&[RULES[0], RULES[2]], &["Change", ""], rows, "None. Requests go out as the agents wrote them."))
    }

    fn artex_rewrite(&mut self, old: Option<Value>, window: &mut Window, cx: &mut Context<Self>) {
        let old = old.unwrap_or_else(|| json!({ "enabled": false, "phase": "request", "priority": 100, "matchers": {}, "actions": [{ "type": "set_header" }], "note": "" }));
        let (key, name) = (id(&old), text(&old, "name").to_string());
        let (m, does) = (&old["matchers"], &old["actions"][0]);
        let methods = list(m, "methods").iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", ");
        let mut asks = vec![Ask::line("name", "Name", &name, window, cx).must()];
        if list(&old, "actions").len() == 1 {
            let hidden = does["value_set"] == true;
            let value = Ask::text("value", "Value", text(does, "value"), (1, 8), window, cx).code().when("type", WITH_VALUE);
            asks.extend([
                Ask::pick("type", "What it does", &DOES, text(does, "type")),
                Ask::pick("phase", "Where", &[("request", "In requests"), ("response", "In answers")], text(&old, "phase")).when("type", BOTH_WAYS),
                Ask::line("header", "Header", text(does, "name"), window, cx).must().code().when("type", OF_HEADERS),
                Ask::line("regex", "What to replace", text(does, "regex"), window, cx).must().code().about("A regular expression.").when("type", REPLACES),
                value.about(if hidden { "Artex has one that it keeps hidden. Type here to change it." } else { "When it replaces something, $1 puts in the first group of the expression." }),
                Ask::on("sensitive", "Hide the value", does["sensitive"] == true).about("For keys and passwords: Artex does not show it again.").when("type", WITH_VALUE),
            ]);
        }
        asks.extend([
            Ask::line("host", "Only at", text(m, "host"), window, cx).code().about("Such as shop.example.com or *.example.com. Empty: at every address the tests reach."),
            Ask::line("url_regex", "Only for paths like", text(m, "url_regex"), window, cx).code().about("A regular expression, such as ^/api/. Empty: every path."),
            Ask::line("methods", "Only for methods", &methods, window, cx).code().about("Such as GET, POST. Empty: every method."),
            Ask::line("priority", "Place", &old["priority"].as_i64().unwrap_or(100).to_string(), window, cx).about("Lower numbers go first, so the highest has the last word."),
        ]);
        let about = if list(&old, "actions").len() == 1 { "It counts for every test. It cannot send a request to another server. A new one is off until you switch it on." } else { "It does more than one thing. Those stay as they are." };
        let to = key.clone();
        let paper = Paper::new(if key.is_empty() { "New change" } else { "Change" }, about, if key.is_empty() { "Add" } else { "Save" }, asks, move |site, v| {
            let rule = rule(&old, v).map_err(super::Why::Said)?;
            if to.is_empty() { site.told("POST", "/api/traffic/rewrite-rules", rule) } else { site.told("PUT", &format!("/api/traffic/rewrite-rules/{to}"), rule) }
        });
        let paper = if key.is_empty() { paper } else { paper.extra("Remove…", "Remove", format!("Remove {name}?"), "Traffic is no longer changed by it.", move |site, _| site.gone(&format!("/api/traffic/rewrite-rules/{key}"))) };
        self.artex_write(paper, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::{rule, told, wrong};
    use serde_json::json;

    #[test]
    fn a_change_is_sent_whole() {
        let old = json!({ "phase": "response", "enabled": true, "matchers": { "status": ["404"], "body_regex": "x" }, "actions": [{ "type": "set_header", "name": "Authorization", "sensitive": true, "value_set": true }] });
        let form = |more: serde_json::Value| {
            let mut all = json!({ "name": "Key", "priority": "5", "host": "a.example.com", "url_regex": "", "methods": "GET, POST", "type": "set_header", "phase": "request", "header": "Authorization", "value": "", "sensitive": true });
            all.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            all
        };
        let made = rule(&old, &form(json!({}))).unwrap();
        // A hidden value that was not typed again is not sent, so Artex keeps it.
        assert_eq!(made["actions"], json!([{ "type": "set_header", "name": "Authorization", "regex": "", "sensitive": true }]));
        assert_eq!(made["matchers"], json!({ "body_regex": "x", "host": "a.example.com", "url_regex": "", "methods": ["GET", "POST"] }));
        assert_eq!((&made["phase"], &made["priority"], &made["enabled"]), (&json!("request"), &json!(5), &json!(true)));
        assert!(rule(&old, &form(json!({ "sensitive": false }))).is_err());
        assert_eq!(rule(&old, &form(json!({ "sensitive": false, "value": "b" }))).unwrap()["actions"][0]["value"], "b");
        assert_eq!(rule(&old, &form(json!({ "type": "set_status", "value": "200" }))).unwrap()["phase"], "response");
        assert!(rule(&old, &form(json!({ "priority": "first" }))).is_err());
        let many = json!({ "matchers": {}, "phase": "request", "actions": [{ "type": "set_method" }, { "type": "set_body" }] });
        assert_eq!(rule(&many, &json!({ "name": "Two", "priority": "1", "host": "", "url_regex": "", "methods": "" })).unwrap()["actions"], many["actions"]);
    }

    #[test]
    fn a_change_says_what_it_does() {
        let it = json!({ "phase": "request", "matchers": { "host": "a.example.com" }, "actions": [{ "type": "delete_header", "name": "Cookie" }], "last_error": { "class": "timeout" } });
        assert_eq!(told(&it), "In requests at a.example.com: remove a header (Cookie)");
        assert_eq!((wrong(&it), wrong(&json!({}))), (Some("It went wrong lately: timeout".into()), None));
    }
}
