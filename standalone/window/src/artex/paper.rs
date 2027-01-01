//! One form for all that Artex keeps: a rule, an agent, a skill and the like differ only in what they ask.

use super::{Open, Site, Told};
use crate::Luma;
use crate::dialog::{body, foot, once, wrong};
use crate::look::*;
use gpui_kit::component::Disableable as _;
use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::component::input::{Input, InputState, Textarea, TextareaState};
use gpui_kit::component::switch::Switch;
use gpui_kit::prelude::*;
use gpui_kit::*;
use serde_json::{Map, Value};
use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

pub enum Kind {
    Line(Entity<InputState>),
    Text(Entity<TextareaState>),
    /// One of these, each by Artex's word and the person's.
    Pick(Vec<(String, String)>, String),
    Many(Vec<(String, String)>, BTreeSet<String>),
    On(bool),
}

/// One thing that a form asks.
pub struct Ask {
    key: &'static str,
    name: &'static str,
    about: &'static str,
    must: bool,
    code: bool,
    /// It is asked only while that other one has one of these values.
    when: Option<(&'static str, &'static [&'static str])>,
    kind: Kind,
}

impl Ask {
    fn new(key: &'static str, name: &'static str, kind: Kind) -> Self {
        Self { key, name, about: "", must: false, code: false, when: None, kind }
    }

    pub fn line(key: &'static str, name: &'static str, now: &str, window: &mut Window, cx: &mut Context<Luma>) -> Self {
        let now = now.to_string();
        Self::new(key, name, Kind::Line(cx.new(|cx| InputState::new(window, cx).default_value(now))))
    }

    /// A key or a password. What Artex has already does not come back, so the field says that it has one.
    pub fn secret(key: &'static str, name: &'static str, has: bool, window: &mut Window, cx: &mut Context<Luma>) -> Self {
        let hint = if has { "Artex has one. Type here to change it." } else { "" };
        Self::new(key, name, Kind::Line(cx.new(|cx| InputState::new(window, cx).masked(true).placeholder(hint))))
    }

    pub fn text(key: &'static str, name: &'static str, now: &str, lines: (usize, usize), window: &mut Window, cx: &mut Context<Luma>) -> Self {
        let now = now.to_string();
        Self::new(key, name, Kind::Text(cx.new(|cx| TextareaState::new(window, cx).auto_grow(lines.0, lines.1).default_value(now))))
    }

    pub fn pick(key: &'static str, name: &'static str, all: &[(&str, &str)], now: &str) -> Self {
        let all: Vec<_> = all.iter().map(|(word, name)| (word.to_string(), name.to_string())).collect();
        let now = all.iter().find(|a| a.0 == now).or(all.first()).map(|a| a.0.clone()).unwrap_or_default();
        Self::new(key, name, Kind::Pick(all, now))
    }

    pub fn many(key: &'static str, name: &'static str, all: Vec<(String, String)>, now: BTreeSet<String>) -> Self {
        Self::new(key, name, Kind::Many(all, now))
    }

    pub fn on(key: &'static str, name: &'static str, now: bool) -> Self {
        Self::new(key, name, Kind::On(now))
    }

    pub fn about(self, about: &'static str) -> Self {
        Self { about, ..self }
    }

    pub fn must(self) -> Self {
        Self { must: true, ..self }
    }

    pub fn code(self) -> Self {
        Self { code: true, ..self }
    }

    pub fn when(self, key: &'static str, one: &'static [&'static str]) -> Self {
        Self { when: Some((key, one)), ..self }
    }

    fn value(&self, cx: &App) -> Value {
        match &self.kind {
            // A password may begin or end with a space.
            Kind::Line(field) if self.key == "password" => field.read(cx).value().to_string().into(),
            Kind::Line(field) => field.read(cx).value().trim().into(),
            Kind::Text(field) => field.read(cx).value().trim().into(),
            Kind::Pick(_, now) => now.clone().into(),
            Kind::Many(_, now) => now.iter().cloned().collect(),
            Kind::On(now) => (*now).into(),
        }
    }
}

/// What the answers of a form, or the button beside them, do at Artex.
pub type Act = Arc<dyn Fn(&Site, &Value) -> Told<()> + Send + Sync>;

/// A button beside the others, which asks first.
pub struct Extra {
    pub label: &'static str,
    pub title: String,
    pub text: &'static str,
    pub yes: &'static str,
    pub act: Act,
}

pub struct Paper {
    pub title: String,
    pub about: &'static str,
    pub go: &'static str,
    pub asks: Vec<Ask>,
    pub save: Act,
    pub extra: Option<Extra>,
    pub busy: bool,
    pub wrong: Option<String>,
    /// What came of it, with a title, if that is to be shown once the form closes.
    pub came: Came,
}

pub type Came = Arc<Mutex<Option<(String, String)>>>;

impl Paper {
    pub fn new(title: impl Into<String>, about: &'static str, go: &'static str, asks: Vec<Ask>, save: impl Fn(&Site, &Value) -> Told<()> + Send + Sync + 'static) -> Self {
        Self { title: title.into(), about, go, asks, save: Arc::new(save), extra: None, busy: false, wrong: None, came: Came::default() }
    }

    pub fn came(self, came: Came) -> Self {
        Self { came, ..self }
    }

    pub fn extra(mut self, label: &'static str, yes: &'static str, title: String, text: &'static str, act: impl Fn(&Site, &Value) -> Told<()> + Send + Sync + 'static) -> Self {
        self.extra = Some(Extra { label, title, text, yes, act: Arc::new(act) });
        self
    }

    fn shown(&self, ask: &Ask) -> bool {
        ask.when.is_none_or(|(key, one)| self.asks.iter().any(|a| a.key == key && matches!(&a.kind, Kind::Pick(_, now) if one.contains(&now.as_str()))))
    }

    /// The answers by their keys, or what is missing.
    fn answers(&self, cx: &App) -> Result<Value, String> {
        let mut all = Map::new();
        for ask in self.asks.iter().filter(|a| self.shown(a)) {
            let value = ask.value(cx);
            if ask.must && value.as_str().is_some_and(str::is_empty) {
                return Err(format!("\"{}\" is missing.", ask.name));
            }
            all.insert(ask.key.into(), value);
        }
        Ok(Value::Object(all))
    }
}

impl Luma {
    fn artex_answer_to(&mut self, key: &'static str, change: impl FnOnce(&mut Kind), cx: &mut Context<Self>) {
        if let Some(Open::Paper(paper)) = self.parts.artex.open.as_mut().filter(|o| matches!(o, Open::Paper(p) if !p.busy)) {
            paper.wrong = None;
            if let Some(ask) = paper.asks.iter_mut().find(|a| a.key == key) {
                change(&mut ask.kind);
            }
        }
        cx.notify();
    }

    fn artex_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Open::Paper(paper)) = self.parts.artex.open.as_mut().filter(|o| matches!(o, Open::Paper(p) if !p.busy)) else { return };
        match paper.answers(cx) {
            Ok(answers) => {
                let act = paper.save.clone();
                self.artex_act(act, answers, window, cx);
            }
            Err(why) => {
                paper.wrong = Some(why);
                cx.notify();
            }
        }
    }

    /// Does it at Artex. The form closes when that went well.
    fn artex_act(&mut self, act: Act, answers: Value, window: &mut Window, cx: &mut Context<Self>) {
        let Some(site) = self.parts.artex.site.clone() else { return };
        if let Some(Open::Paper(paper)) = &mut self.parts.artex.open {
            (paper.busy, paper.wrong) = (true, None);
        }
        self.artex_ask(move || act(&site, &answers), window, cx, |this, done, window, cx| {
            match (done, &mut this.parts.artex.open) {
                (Ok(()), open) => {
                    if let Some(Open::Paper(paper)) = open {
                        let came = paper.came.lock().unwrap().take();
                        *open = came.map(|(title, text)| Open::Text(title, text));
                    }
                }
                (Err(why), Some(Open::Paper(paper))) => (paper.busy, paper.wrong) = (false, Some(why.words())),
                (Err(why), _) => this.fail(why.words(), window, cx),
            }
            this.artex_look(window, cx);
            this.artex_anew(window, cx);
        });
    }

    pub(super) fn artex_paper_form(&self, paper: &Paper, cx: &mut Context<Self>) -> AnyElement {
        let busy = paper.busy;
        let asks = paper.asks.iter().filter(|a| paper.shown(a)).map(|ask| {
            let key = ask.key;
            let what = match &ask.kind {
                Kind::Line(state) => Input::new(state).disabled(busy).bg(rgb(INSET)).when(ask.code, |d| d.font_family(MONO)).into_any_element(),
                Kind::Text(state) => Textarea::new(state).disabled(busy).bg(rgb(INSET)).when(ask.code, |d| d.font_family(MONO).text_size(px(12.))).into_any_element(),
                Kind::Pick(all, now) => {
                    let one = |(word, name): &(String, String)| {
                        let word = word.clone();
                        chip(SharedString::from(format!("paper-{key}-{word}")), name.clone(), word == *now).on_click(cx.listener(move |this, _, _, cx| {
                            let word = word.clone();
                            this.artex_answer_to(key, |kind| if let Kind::Pick(_, now) = kind { *now = word }, cx);
                        }))
                    };
                    chips().children(all.iter().map(one).collect::<Vec<_>>()).into_any_element()
                }
                Kind::Many(all, now) => {
                    let one = |(word, name): &(String, String)| {
                        let (word, on) = (word.clone(), now.contains(word));
                        chip(SharedString::from(format!("paper-{key}-{word}")), name.clone(), on).on_click(cx.listener(move |this, _, _, cx| {
                            let word = word.clone();
                            this.artex_answer_to(key, |kind| if let Kind::Many(_, now) = kind { if !now.remove(&word) { now.insert(word); } }, cx);
                        }))
                    };
                    let none = all.is_empty().then(|| small().child("There is none yet."));
                    chips().children(none).children(all.iter().map(one).collect::<Vec<_>>()).into_any_element()
                }
                Kind::On(now) => {
                    let switch = Switch::new(SharedString::from(format!("paper-{key}"))).accessibility_label(ask.name).checked(*now).disabled(busy);
                    let switch = switch.on_click(cx.listener(move |this, on: &bool, _, cx| {
                        let on = *on;
                        this.artex_answer_to(key, |kind| *kind = Kind::On(on), cx);
                    }));
                    return setting(ask.name, ask.about, switch).into_any_element();
                }
            };
            field(ask.name, what).children((!ask.about.is_empty()).then(|| small().child(ask.about))).into_any_element()
        });
        let asks: Vec<_> = asks.collect();
        let extra = paper.extra.as_ref().map(|extra| {
            let (title, text, yes, act) = (extra.title.clone(), extra.text, extra.yes, extra.act.clone());
            button("paper-extra", extra.label).ghost().disabled(busy).on_click(once(cx, move |this, _, cx| {
                let act = act.clone();
                this.confirm(title.clone(), text, yes, move |this, window, cx| this.artex_act(act.clone(), Value::Null, window, cx), cx);
            }))
        });
        let go = button("paper-go", if busy { "One moment…" } else { paper.go }).primary().disabled(busy).on_click(once(cx, |this, window, cx| this.artex_file(window, cx)));
        let foot = foot().flex_wrap().children(wrong(paper.wrong.clone())).children(extra).child(div().flex_1()).child(self.cancel("Cancel", cx)).child(go);
        self.modal(600., paper.title.clone(), paper.about, body("artex-paper").children(asks), foot, cx)
    }
}
