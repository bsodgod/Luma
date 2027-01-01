//! What a test works on: the sign-ins that its agents may use, and what they found there.

use super::paper::{Ask, Paper};
use super::site::{number, some};
use super::{Open, Site, Told};
use crate::Luma;
use crate::dialog::once;
use crate::look::*;
use gpui_kit::prelude::*;
use gpui_kit::*;
use serde::Deserialize;
use serde_json::Value;

/// So many things of a target are asked for.
const MANY: usize = 200;
const SIGNS: [Column; 3] = [(1., 130.), (1., 130.), (0., 84.)];
const THINGS: [Column; 3] = [(0., 90.), (1.4, 200.), (1., 130.)];

/// A sign-in that the agents use. Artex never gives its password back.
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Sign {
    id: Value,
    domain: String,
    username: String,
    source: String,
    note: String,
}

/// Something that the agents found: a server, a page, a program.
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Thing {
    #[serde(rename = "type")]
    kind: String,
    domain: String,
    ip: String,
    port: Option<u32>,
    url: String,
    method: String,
    app_name: String,
    service_name: String,
    page_title: String,
    status_code: Option<u32>,
    #[serde(deserialize_with = "some")]
    technologies: Vec<Value>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Things {
    total: u64,
    #[serde(deserialize_with = "some")]
    assets: Vec<Thing>,
}

pub struct Target {
    goals: Vec<super::after::Goal>,
    signs: Vec<Sign>,
    things: Things,
}

impl Sign {
    fn id(&self) -> String {
        self.id.as_str().map_or_else(|| self.id.to_string(), str::to_string)
    }
}

impl Thing {
    fn at(&self) -> String {
        let host = [&self.domain, &self.ip, &self.app_name].into_iter().find(|t| !t.is_empty()).cloned().unwrap_or_default();
        match self.port {
            _ if !self.url.is_empty() => format!("{} {}", self.method, self.url).trim().into(),
            Some(port) if port > 0 => format!("{host}:{port}"),
            _ => host,
        }
    }

    fn more(&self) -> String {
        let uses = self.technologies.iter().filter_map(|t| t.as_str().or_else(|| t["name"].as_str())).collect::<Vec<_>>().join(", ");
        let code = self.status_code.filter(|c| *c > 0).map(|c| c.to_string()).unwrap_or_default();
        [self.page_title.clone(), self.service_name.clone(), uses, code].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(", ")
    }
}

impl Site {
    pub fn target(&self, task: &str) -> Told<Target> {
        let signs = self.get::<Option<Vec<Sign>>>(&format!("/api/tasks/{task}/credentials"))?.unwrap_or_default();
        Ok(Target { goals: self.goals(task)?, signs, things: self.get(&format!("/api/assets?task_id={task}&limit={MANY}"))? })
    }
}

impl Luma {
    pub(super) fn artex_target(&self, t: &Target, cx: &mut Context<Self>) -> AnyElement {
        let signs = t.signs.iter().map(|s| {
            let (id, name) = (s.id(), format!("{} at {}", s.username, s.domain));
            let gone = button(SharedString::from(format!("artex-sign-gone-{id}")), "Remove").outline().on_click(once(cx, move |this, _, cx| this.artex_unsign(id.clone(), &name, cx)));
            let about = if s.source == "agent" { "Made by an agent".to_string() } else { s.note.clone() };
            line(SharedString::from(format!("artex-sign-{}", s.id())))
                .child(cell(SIGNS[0]).child(div().truncate().child(s.domain.clone())))
                .child(cell(SIGNS[1]).child(pair(s.username.clone(), about)))
                .child(cell(SIGNS[2]).flex().justify_end().child(gone))
                .into_any_element()
        }).collect();
        let things = t.things.assets.iter().enumerate().map(|(i, thing)| {
            line(("artex-thing", i))
                .child(cell(THINGS[0]).text_color(rgb(DIM)).child(if thing.kind == "ip" { "IP".into() } else { super::capital(&thing.kind) }))
                .child(cell(THINGS[1]).child(div().font_family(MONO).text_size(px(12.)).child(thing.at())))
                .child(cell(THINGS[2]).text_color(rgb(SOFT)).child(thing.more()))
                .into_any_element()
        }).collect();
        let add = button("artex-sign-new", "Add").outline().on_click(once(cx, |this, window, cx| this.artex_sign(window, cx)));
        let more = (t.things.total > t.things.assets.len() as u64).then(|| small().pt_2().child(format!("{} of {}.", t.things.assets.len(), t.things.total)));
        let page = col()
            .p_4()
            .child(self.artex_goals(&t.goals, cx))
            .child(section("Sign-ins for the agents", add))
            .child(numbers(&SIGNS, &["Where", "Name", ""], &[2], signs, "None. Agents see what a visitor sees."))
            .child(small().pt_2().child("Use accounts made for testing, not your own."))
            .child(section("What was found there", div()))
            .child(numbers(&THINGS, &["Kind", "What", "More"], &[], things, "Nothing yet."))
            .children(more);
        div().id("artex-target").size_full().overflow_y_scroll().child(page).into_any_element()
    }

    fn artex_sign(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(task) = self.parts.artex.live.test.clone().filter(|id| number(id)) else { return };
        let asks = vec![
            Ask::line("domain", "Where it works", "", window, cx).must().about("Such as shop.example.com."),
            Ask::line("username", "Name", "", window, cx).must(),
            Ask::secret("password", "Password", false, window, cx).about("It goes only to Artex, and the agents of this test can use it. Empty: an agent may make up one for a new account."),
            Ask::line("note", "What it is", "", window, cx).about("Such as: a normal customer."),
        ];
        self.parts.artex.open = Some(Open::Paper(Paper::new("A sign-in for the agents", "Use an account made for testing, not your own.", "Add", asks, move |site, v| site.ask("POST", &format!("/api/tasks/{task}/credentials"), Some(v)).map(drop))));
        cx.notify();
    }

    fn artex_unsign(&mut self, id: String, name: &str, cx: &mut Context<Self>) {
        let Some(task) = self.parts.artex.live.test.clone().filter(|task| number(task) && number(&id)) else { return };
        self.confirm(format!("Remove {name}?"), "Agents of this test can no longer sign in with it. The account itself stays.", "Remove", move |this, window, cx| {
            let Some(site) = this.parts.artex.site.clone() else { return };
            let path = format!("/api/tasks/{task}/credentials/{id}");
            this.artex_ask(move || site.ask("DELETE", &path, None), window, cx, |this, done, window, cx| {
                if let Err(why) = done {
                    this.fail(why.words(), window, cx);
                }
                this.artex_anew(window, cx);
            });
        }, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::Thing;
    use serde_json::json;

    #[test]
    fn a_thing_says_where_it_is() {
        let of = |v| serde_json::from_value::<Thing>(v).unwrap();
        let page = of(json!({ "type": "endpoint", "url": "https://a/b", "method": "GET", "status_code": 200, "page_title": "B", "technologies": ["nginx", { "name": "Node" }] }));
        assert_eq!((page.at(), page.more()), ("GET https://a/b".into(), "B, nginx, Node, 200".into()));
        let service = of(json!({ "type": "service", "ip": "10.0.0.5", "port": 443, "domain": "", "technologies": null }));
        assert_eq!((service.at(), service.more()), ("10.0.0.5:443".into(), String::new()));
    }
}
