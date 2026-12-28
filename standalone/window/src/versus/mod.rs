//! One question to several models side by side. The person keeps the best answer, and Luma remembers which model they
//! like for which kind of work. Each answer has a hidden chat of its own that only reads. `form.rs` asks, `view.rs` shows
//! the answers, `told.rs` has the words, and `versus.mjs` keeps it all in the history.

mod form;
pub mod memory;
mod told;
mod view;

use crate::chat::again::Place;
use crate::chat::start::{Source, Start};
use crate::check::{Paid, other_maker, paid};
use crate::features::{BARE, Event, Feature, Sheet};
use crate::hub::Snapshot;
use crate::keep::Kept;
use crate::look::whose;
use crate::notice::{News, wanted};
use crate::omp::Mode;
use crate::saved::Known;
use crate::{Page, Luma};
use form::{Aside, Form};
use gpui_kit::*;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Instant;
pub use told::{favorite, ranked, tally};

pub const ID: &str = "versus";
const PAGE: Page = Page::More(ID);
/// Answers side by side.
const MOST: usize = 4;
/// Earlier questions in the list.
const LISTED: usize = 200;
/// What stands in the history for a key or a password.
pub const REDACTED: &str = "[secret removed]";
/// Letters of a question that tell what kind of work it is about.
const TELLING: usize = 10_000;

pub const FEATURE: Feature = Feature {
    id: ID,
    page: Some(Sheet {
        name: "",
        title: "Answers side by side",
        about: "",
        icon: "columns-3",
        project: false,
        key: "",
        draw: Luma::versus_page,
        actions: Some(Luma::versus_actions),
        badge: None,
        menu: None,
        opened: Some(Luma::versus_opened),
    }),
    start: Some(Luma::versus_start),
    // What still answers ends with the window, and nobody has to hear of that.
    closes: Some(|this, _, _| (this.parts.versus.live, this.parts.versus.judging) = (vec![], vec![])),
    news: Some(Luma::versus_news),
    deeds: &[("ask-several", "Ask several models at once", "", |this, window, cx| this.versus_ask(window, cx))],
    under_answer: Some(Luma::versus_link),
    answer_menu: Some(Luma::versus_rows),
    over_box: Some(Luma::versus_strip),
    loses: Some(|this, cx| this.parts.versus.unsent(cx).then(|| "The question you are writing for several models is not sent. Closing throws it away.".into())),
    dialog: Some((Luma::versus_dialog, |this| {
        this.parts.versus.put_aside();
        this.parts.versus.agree = None;
    })),
    shows: Some(|this, chat, window, cx| {
        let grp = this.parts.versus.group_of(chat);
        this.versus_open(&grp, window, cx);
    }),
    on_page: Some(|this, chat| this.parts.versus.group_of(chat) == this.parts.versus.at),
    pressed: Some(|this, tag, _, window, cx| {
        crate::desk::come_back(window, cx);
        this.versus_open(tag, window, cx);
    }),
    ..BARE
};

/// What the person chose last, kept in `versus.json`.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Wishes {
    /// The models, with how their accounts were paid then.
    models: Vec<(String, Paid)>,
    blind: bool,
    /// The providers that may compare answers of others.
    told: BTreeSet<String>,
}

/// Hidden chats that belong to no question any more, and those of them that the history knows as too old. Only what OMP
/// has of these goes.
#[derive(Default, Deserialize)]
#[serde(default)]
struct Old {
    gone: Vec<String>,
    old: Vec<String>,
}

/// A question with its answers, as the history has it.
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Group {
    grp: String,
    folder: String,
    /// The chat it was asked in, if that had messages.
    source: String,
    /// The names are hidden, and the history does not give them away either.
    secret: bool,
    /// They were hidden when it was sent.
    blind: bool,
    pictures: usize,
    /// The route its work belongs to, or "".
    kind: String,
    question: String,
    /// A model refused it, so nobody else gets it.
    closed: bool,
    vote: Option<Vote>,
    cols: Vec<Col>,
    judge: Option<Judge>,
}

#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Col {
    place: usize,
    chat: String,
    model: String,
    /// The answer was there before, in the person's own chat.
    own: bool,
    ms: u64,
    /// Why there is no whole answer.
    why: String,
    gone: bool,
    works: bool,
    reply: String,
    tools: String,
    status: String,
    input: u64,
    output: u64,
    refused: bool,
    /// It is whole and no refusal, so it can be chosen.
    stands: bool,
}

#[derive(Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
struct Vote {
    /// The model, for "best".
    best: String,
    verdict: String,
}

/// What another model wrote about where the answers disagree.
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
struct Judge {
    chat: String,
    model: String,
    reply: String,
    status: String,
    refused: bool,
}

impl Judge {
    /// It said where they disagree.
    fn said(&self) -> bool {
        self.status == "done" && !self.reply.trim().is_empty() && !self.refused
    }
}

/// One of the earlier questions.
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
struct Brief {
    grp: String,
    ts: u64,
    folder: String,
    question: String,
    /// Empty names while they are hidden.
    models: Vec<String>,
    vote: Option<Vote>,
}

/// How often a model was chosen for a kind of work.
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Rank {
    pub kind: String,
    pub model: String,
    won: u32,
    of: u32,
    blind_won: u32,
    blind_of: u32,
}

/// A question that a chat has a part in.
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
struct Of {
    grp: String,
    question: String,
    /// How many answers there are besides the one in this chat.
    count: usize,
}

/// A question of this run of Luma.
struct Live {
    grp: String,
    /// The question as it was sent. The history keeps no secrets, so there it can be another text.
    text: String,
    count: usize,
    began: Instant,
    /// The hidden chats that still answer.
    waits: Vec<String>,
    pictures: Vec<Arc<Image>>,
    /// The person looked at the answers once all were there.
    seen: bool,
}

pub struct Versus {
    kept: Kept<Wishes>,
    form: Option<Form>,
    aside: Vec<Aside>,
    /// Whether this model may compare the answers.
    agree: Option<(String, Paid)>,
    /// The question whose answers the page shows, or "" for the list. What it has comes a moment later.
    at: String,
    open: Option<Group>,
    list: Option<Vec<Brief>>,
    live: Vec<Live>,
    /// The questions whose answers are compared, each with the chat and the model that do it.
    judging: Vec<(String, String, String)>,
    /// Which answer shows where they do not fit side by side. The one after the last is the comparison.
    tab: usize,
    /// A long question shows whole, and so does the comparison.
    unfolded: bool,
    compared: bool,
    /// Which chat on screen has a part in which questions.
    of: (String, Vec<Of>),
    ranks: Vec<Rank>,
}

impl Versus {
    pub fn new() -> Self {
        Self { kept: Kept::load(ID), form: None, aside: vec![], agree: None, at: String::new(), open: None, list: None, live: vec![], judging: vec![], tab: 0, unfolded: false, compared: true, of: Default::default(), ranks: vec![] }
    }

    pub fn ranks(&self) -> &[Rank] {
        &self.ranks
    }

    fn live(&self, grp: &str) -> Option<&Live> {
        self.live.iter().find(|l| l.grp == grp)
    }

    /// The question that a hidden chat answers, or whose answers it compares.
    fn group_of(&self, chat: &str) -> String {
        let live = self.live.iter().find(|l| l.waits.iter().any(|c| c == chat)).map(|l| &l.grp);
        live.or_else(|| self.judging.iter().find(|j| j.1 == chat).map(|j| &j.0)).cloned().unwrap_or_default()
    }

    /// Something about these answers is still at work.
    fn works(&self, grp: &str) -> bool {
        self.live(grp).is_some_and(|l| !l.waits.is_empty()) || self.judging.iter().any(|j| j.0 == grp)
    }
}

/// The models to start with: the last choice as far as it is still there and costs no more than it did then, or else the
/// model in use with others that are on a plan, each of another maker.
fn first_choice(s: &Snapshot, last: &[(String, Paid)], now: Option<String>, fits: impl Fn(&str) -> bool) -> Vec<String> {
    let choices = s.choices();
    let there = |model: &String| choices.contains(model) && fits(model);
    let cost = |model: &str| paid(s, model.split('/').next().unwrap_or_default());
    let kept: Vec<_> = last.iter().filter(|(model, then)| there(model) && cost(model) <= *then).map(|(model, _)| model.clone()).take(MOST).collect();
    if kept.len() > 1 {
        return kept;
    }
    let mut all: Vec<String> = now.into_iter().filter(|m| there(m)).collect();
    let others = other_maker(s, all.first().map_or("", String::as_str)).into_iter().filter(|o| o.paid == Paid::Plan && there(&o.model));
    for other in others {
        if all.len() < 3 && all.iter().all(|m| whose(m) != whose(&other.model)) {
            all.push(other.model);
        }
    }
    all
}

/// Who compares the answers of these models: one that is not used up, on a plan before anything else, and of a maker that
/// has none among them if there is one.
fn judge_of(s: &Snapshot, models: &[String]) -> Option<(String, Paid)> {
    let mut all: Vec<_> = s.accounts_by_use().into_iter().filter(|a| !s.beside_plan(&a.provider)).map(|a| (format!("{}/{}", a.provider, a.first_model), paid(s, &a.provider))).filter(|(model, _)| s.has(model.split('/').next().unwrap_or_default(), model.split_once('/').map_or("", |m| m.1))).collect();
    all.sort_by_key(|(model, paid)| (s.left_for(model).is_some_and(|l| l.pct == 0), *paid, models.iter().any(|m| whose(m) == whose(model))));
    all.into_iter().next()
}

/// The model that answers again as this chat's did: on its maker's plan if there is one by now, unless the person chose the
/// other account although there was.
fn again(s: &Snapshot, chat: &Known, model: &str) -> String {
    let model = if model.is_empty() { &chat.model } else { model };
    if chat.keyed { model.into() } else { s.on_plan(model) }
}

impl Luma {
    /// The hidden chats of questions that are too old go. Nothing goes on by itself after a restart.
    fn versus_start(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let chats: Vec<_> = self.saved.chats.iter().filter(|c| c.hidden && c.origin == ID).map(|c| c.id.clone()).collect();
        self.versus_say(json!({ "op": "versus_old", "chats": chats }), window, cx, |this, gone, window, cx| {
            let Old { gone, old } = serde_json::from_value(gone).unwrap_or_default();
            let on = this.current.clone();
            let mut gone: Vec<String> = this.saved.chats.extract_if(.., |c| c.hidden && c.id != on && gone.contains(&c.id)).map(|c| c.id).collect();
            if !gone.is_empty() {
                this.save(window, cx);
                gone.retain(|id| old.contains(id));
                this.forget_sessions(gone, false, window, cx);
            }
        });
        self.versus_rank(window, cx);
    }

    /// Asks the history something about such questions. An answer it does not have is null.
    fn versus_say(&mut self, ask: Value, window: &mut Window, cx: &mut Context<Self>, then: impl FnOnce(&mut Self, Value, &mut Window, &mut Context<Self>) + 'static) {
        let Some(answer) = self.history.ask(ask) else { return };
        cx.spawn_in(window, async move |this, cx| {
            let said = answer.await.map(|mut a| a["data"].take()).unwrap_or_default();
            let _ = this.update_in(cx, |this, window, cx| {
                then(this, said, window, cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// The same for what gives back the question with its answers, which the page shows if it is about it.
    fn versus_change(&mut self, ask: Value, window: &mut Window, cx: &mut Context<Self>) {
        let grp = ask["grp"].as_str().unwrap_or_default().to_string();
        self.versus_say(ask, window, cx, move |this, said, _, _| {
            let v = &mut this.parts.versus;
            if grp != v.at {
                return;
            }
            v.open = serde_json::from_value::<Option<Group>>(said).ok().flatten();
            // It is not there any more.
            if v.open.is_none() {
                v.at.clear();
            }
        });
    }

    fn versus_rank(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.versus_say(json!({ "op": "versus_ranks" }), window, cx, |this, ranks, _, _| this.parts.versus.ranks = serde_json::from_value(ranks).unwrap_or_default());
    }

    /// Whenever the page opens: what the person did elsewhere, such as saying that something was no refusal, shows too.
    fn versus_opened(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.versus_say(json!({ "op": "versus_list", "most": LISTED }), window, cx, |this, list, _, _| this.parts.versus.list = serde_json::from_value(list).ok());
        let grp = self.parts.versus.at.clone();
        if !grp.is_empty() {
            self.versus_look(&grp);
            self.versus_change(json!({ "op": "versus_read", "grp": grp }), window, cx);
        }
    }

    /// The answers of a question are on screen now.
    fn versus_look(&mut self, grp: &str) {
        self.parts.versus.live.iter_mut().filter(|l| l.grp == grp && l.waits.is_empty()).for_each(|l| l.seen = true);
    }

    /// Shows the answers of a question, or the list without one.
    fn versus_open(&mut self, grp: &str, window: &mut Window, cx: &mut Context<Self>) {
        let v = &mut self.parts.versus;
        if v.at != grp {
            (v.at, v.open, v.tab, v.unfolded, v.compared) = (grp.into(), None, 0, false, true);
        }
        if self.page == PAGE {
            self.versus_opened(window, cx);
        } else {
            self.go(PAGE, window, cx);
        }
        cx.notify();
    }

    /// Sends a question to these models. `own` is the answer that is there already, by its chat, its model and its number.
    /// Gives the reason if not even one of them gets it.
    fn versus_send(&mut self, q: Question, mut models: Vec<String>, blind: bool, window: &mut Window, cx: &mut Context<Self>) -> Result<(), String> {
        if blind {
            // Where an answer stands must not say whose it is.
            models.sort_by_cached_key(|_| uuid::Uuid::new_v4());
        }
        let grp = uuid::Uuid::new_v4().to_string();
        let mut cols: Vec<_> = q.own.iter().map(|(chat, model, turn)| json!({ "chat": chat, "model": model, "turn": turn })).collect();
        let (mut waits, mut wrong) = (vec![], String::new());
        for model in models {
            let start = Start { folder: q.folder.clone(), model: Some(model.clone()), mode: Mode::Read, effort: self.saved.effort, text: q.text.clone(), pictures: q.pictures.clone(), origin: ID, theirs: true, hidden: true, from: q.from.clone(), ..Default::default() };
            match self.start_chat(start, window, cx) {
                Ok(chat) => {
                    cols.push(json!({ "chat": chat, "model": model }));
                    waits.push(chat);
                }
                Err(why) => {
                    cols.push(json!({ "chat": "", "model": model, "why": why }));
                    wrong = why;
                }
            }
        }
        if waits.is_empty() {
            return Err(wrong);
        }
        let source = q.from.as_ref().map(|s| s.chat.clone()).unwrap_or_default();
        let ask = json!({ "op": "versus_new", "grp": grp, "folder": q.folder, "source": source, "blind": blind, "pictures": q.pictures.len(), "cols": cols });
        self.parts.versus.live.push(Live { grp: grp.clone(), text: q.text.clone(), count: cols.len(), began: Instant::now(), waits, pictures: q.pictures, seen: false });
        self.versus_say(ask, window, cx, |_, _, _, _| {});
        self.versus_open(&grp, window, cx);
        // The kind of work is the route that this text would get.
        let text: String = q.text.chars().take(TELLING).collect();
        self.request(json!({ "tool": "ai_hub_classify_task", "args": { "prompt": text } }), window, cx, move |this, said, window, cx| {
            if let Some(kind) = said.ok().and_then(|a| Some(a.data["category"].as_str()?.to_string())) {
                this.versus_change(json!({ "op": "versus_kind", "grp": grp, "kind": kind, "guess": true }), window, cx);
                this.versus_rank(window, cx);
            }
        });
        Ok(())
    }

    fn versus_news(&mut self, event: &Event, window: &mut Window, cx: &mut Context<Self>) {
        let judge = |this: &Self, chat: &str| this.parts.versus.judging.iter().position(|j| j.1 == chat);
        match event {
            Event::Ended { chat, .. } if let Some(at) = judge(self, chat) => {
                let (grp, ..) = self.parts.versus.judging.remove(at);
                self.versus_change(json!({ "op": "versus_read", "grp": grp }), window, cx);
            }
            // It was told to ask nothing, and nobody would see it.
            Event::Asks { chat } if judge(self, chat).is_some() => {
                let asks: Vec<_> = self.questions().filter(|(known, _)| known.id == *chat).map(|(_, ask)| ask.clone()).collect();
                asks.iter().for_each(|ask| self.answer(ask, None, cx));
            }
            Event::Ended { chat, .. } if self.parts.versus.live.iter().any(|l| l.waits.iter().any(|c| c == chat)) => self.versus_ended(chat, window, cx),
            // The same question can be refused anywhere, and then nobody else gets it from here.
            Event::Refused { .. } if !self.parts.versus.at.is_empty() => {
                let grp = self.parts.versus.at.clone();
                self.versus_change(json!({ "op": "versus_read", "grp": grp }), window, cx);
            }
            Event::Shown { chat } | Event::Ended { chat, .. } if self.current == *chat => {
                let id = chat.to_string();
                self.versus_say(json!({ "op": "versus_of", "chat": id }), window, cx, move |this, of, _, cx| {
                    this.parts.versus.of = (id, serde_json::from_value(of).unwrap_or_default());
                    let count = this.chat().map_or(0, |c| c.messages.len());
                    if count > 0 && !this.parts.versus.of.1.is_empty() {
                        this.scroller.update(cx, |s, cx| s.remeasure_items(0..count, cx));
                    }
                });
            }
            _ => {}
        }
    }

    /// One of the answers is there. The history has it already, and knows whether it is a refusal.
    fn versus_ended(&mut self, chat: &str, window: &mut Window, cx: &mut Context<Self>) {
        let why = self.last_of(chat).map(|m| m.trouble()).unwrap_or_default();
        let Some(live) = self.parts.versus.live.iter_mut().find(|l| l.waits.iter().any(|c| c == chat)) else { return };
        live.waits.retain(|c| c != chat);
        let (grp, ms, all) = (live.grp.clone(), live.began.elapsed().as_millis() as u64, live.waits.is_empty());
        let (count, line) = (live.count, live.text.lines().find(|l| !l.trim().is_empty()).unwrap_or("[picture]").chars().take(120).collect::<String>());
        self.versus_change(json!({ "op": "versus_took", "grp": grp, "chat": chat, "ms": ms, "why": why }), window, cx);
        if !all {
            return;
        }
        let shown = self.page == PAGE && self.parts.versus.at == grp;
        if shown {
            self.versus_look(&grp);
        }
        if wanted(News::Done, shown && window.is_window_active(), self.saved.notices) {
            self.notice(&grp, &format!("All {count} models are done"), &line, vec![(format!("{ID}:open"), "Compare")], cx);
        }
    }

    fn versus_stop(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let v = &self.parts.versus;
        let judge = v.judging.iter().filter(|j| j.0 == v.at).map(|j| j.1.clone());
        let chats: Vec<_> = v.live(&v.at).into_iter().flat_map(|l| l.waits.clone()).chain(judge).collect();
        chats.into_iter().for_each(|chat| self.stop(chat, window, cx));
    }

    /// What the person thinks of the answers. The same once more takes it back.
    fn versus_vote(&mut self, verdict: &'static str, best: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(g) = self.parts.versus.open.clone() else { return };
        self.versus_look(&g.grp);
        let same = g.vote.as_ref().is_some_and(|v| v.verdict == verdict && best.is_none_or(|b| g.cols.get(b).is_some_and(|c| c.model == v.best)));
        let ask = json!({ "op": "versus_vote", "grp": g.grp, "verdict": if same { "" } else { verdict }, "best": best });
        self.versus_change(ask, window, cx);
        self.versus_rank(window, cx);
    }

    /// The person goes on with an answer. Its chat becomes one like any other, and that says that it was the best, unless
    /// they already said something else.
    fn versus_go_on(&mut self, place: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(g) = self.parts.versus.open.clone() else { return };
        let Some(c) = g.cols.get(place).filter(|c| c.stands).cloned() else { return };
        self.versus_look(&g.grp);
        if g.vote.is_none() {
            self.versus_vote("best", Some(place), window, cx);
        }
        let Some(mut known) = self.saved.chats.iter().find(|k| k.id == c.chat).cloned() else {
            return self.fail("This chat is not in the list any more. Its answer is still in the history.".into(), window, cx);
        };
        if known.hidden {
            // Here on the person writes to it, so it asks before it changes something, as every new chat does.
            (known.hidden, known.mode) = (false, Mode::default());
            self.saved.touch(known.clone());
            self.save(window, cx);
            // What was said before the question is only in OMP's copy, so all of it is read from there.
            self.chats.retain(|open| open.known.id != known.id);
            self.versus_say(json!({ "op": "versus_own", "chat": known.id }), window, cx, |_, _, _, _| {});
        }
        self.open_anywhere(known, window, cx);
    }

    /// The same question to the same models once more. They get what the first ones got, from one of those copies.
    fn versus_again(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(g) = self.parts.versus.open.clone().filter(|g| self.versus_repeats(g)) else { return };
        let asked = || if g.question == "[picture]" { String::new() } else { g.question.clone() };
        let (text, pictures) = self.parts.versus.live(&g.grp).map_or_else(|| (asked(), vec![]), |l| (l.text.clone(), l.pictures.clone()));
        let copy = g.cols.iter().filter(|c| !c.own && !c.gone).max_by_key(|c| c.stands).filter(|_| !g.source.is_empty());
        let from = copy.map(|c| Source { chat: c.chat.clone(), before: Some(Place::Said(text.clone().into(), 0)) });
        let models = self.versus_models(&g);
        let q = Question { folder: g.folder.clone(), text, pictures, from, own: None };
        if let Err(why) = self.versus_send(q, models, g.blind, window, cx) {
            self.fail(why, window, cx);
        }
    }

    /// Whether a question can be asked again as it was. A refused one is not, and pictures and keys are only there in this
    /// run.
    fn versus_repeats(&self, g: &Group) -> bool {
        let v = &self.parts.versus;
        let whole = g.pictures == 0 && !g.question.contains(REDACTED) || v.live(&g.grp).is_some();
        !g.closed && !v.works(&g.grp) && whole && self.versus_models(g).len() == g.cols.len()
    }

    /// Whether another model can say where the answers disagree. One that refused was the last.
    fn versus_compares(&self, g: &Group) -> bool {
        let open = g.judge.as_ref().is_none_or(|j| !j.refused && !j.said());
        open && !g.closed && !self.parts.versus.works(&g.grp) && g.cols.iter().filter(|c| c.stands).count() > 1
    }

    /// The models of the answers that are still there. Nothing on screen uses it, as it knows hidden names.
    fn versus_models(&self, g: &Group) -> Vec<String> {
        let choices = self.state.snapshot.choices();
        // In a chat that the person went on with, another model can answer by now.
        g.cols.iter().filter_map(|c| self.saved.chats.iter().find(|k| k.id == c.chat).map(|k| again(&self.state.snapshot, k, &c.model))).filter(|m| choices.contains(m)).collect()
    }

    /// Has another model say where the answers disagree, once the person agreed that its maker gets them.
    fn versus_compare(&mut self, agreed: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(g) = self.parts.versus.open.clone().filter(|g| self.versus_compares(g)) else { return };
        let Some((model, paid)) = judge_of(&self.state.snapshot, &self.versus_models(&g)) else { return };
        let provider = model.split('/').next().unwrap_or_default().to_string();
        if !agreed && !(paid == Paid::Plan && self.parts.versus.kept.now.told.contains(&provider)) {
            self.parts.versus.agree = Some((model, paid));
            return cx.notify();
        }
        if self.parts.versus.kept.now.told.insert(provider) {
            self.versus_keep(window, cx);
        }
        let start = Start { folder: g.folder.clone(), model: Some(model.clone()), mode: Mode::Read, text: told::task(&g), origin: ID, hidden: true, bare: true, ..Default::default() };
        match self.start_chat(start, window, cx) {
            Ok(chat) => {
                self.parts.versus.judging.push((g.grp.clone(), chat.clone(), model.clone()));
                (self.parts.versus.tab, self.parts.versus.compared) = (g.cols.len(), true);
                self.versus_say(json!({ "op": "versus_judge", "grp": g.grp, "chat": chat, "model": model }), window, cx, |_, _, _, _| {});
            }
            Err(why) => self.fail(why, window, cx),
        }
    }

    fn versus_keep(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Err(why) = self.parts.versus.kept.save() {
            self.fail(why, window, cx);
        }
    }
}

/// What several models get.
struct Question {
    folder: String,
    text: String,
    pictures: Vec<Arc<Image>>,
    /// The chat it belongs to, which each of them gets a copy of.
    from: Option<Source>,
    /// The answer that is there already: its chat, its model and its number.
    own: Option<(String, String, u64)>,
}

#[cfg(test)]
mod tests {
    use super::{Judge, again, first_choice, judge_of};
    use crate::check::Paid;
    use crate::hub::Snapshot;
    use crate::saved::Known;
    use serde_json::json;

    #[test]
    fn a_question_is_asked_again_on_the_plan() {
        let mut chat = Known { model: "openai/gpt-y".into(), ..Default::default() };
        let ask = |chat: &Known, model: &str| again(&snapshot(), chat, model);
        assert_eq!([ask(&chat, ""), ask(&chat, "openai/gpt-z"), ask(&chat, "openrouter/kimi-k"), ask(&chat, "openai/old")], ["openai-codex/gpt-y", "openai-codex/gpt-z", "openrouter/kimi-k", "openai/old"]);
        chat.keyed = true;
        assert_eq!(ask(&chat, ""), "openai/gpt-y");
    }

    fn snapshot() -> Snapshot {
        let account = |kind: &str, count: usize, models: &[&str]| json!({ "enabled": true, "profiles": [{ "name": "omp", "ready": true, "credentialType": kind, "accountCount": count, "models": models.iter().map(|m| json!({ "id": m, "input": ["text", "image"] })).collect::<Vec<_>>() }] });
        serde_json::from_value(json!({ "providers": {
            "anthropic": account("oauth", 1, &["claude-x"]), "openai-codex": account("oauth", 1, &["gpt-y", "gpt-z"]), "openrouter": account("api_key", 1, &["kimi-k"]),
        } })).unwrap()
    }

    #[test]
    fn the_first_choice_costs_nothing_extra() {
        let s = snapshot();
        let first = |last: &[(&str, Paid)], now: &str| first_choice(&s, &last.iter().map(|(m, p)| (m.to_string(), *p)).collect::<Vec<_>>(), Some(now.into()), |_| true);
        assert_eq!(first(&[], "anthropic/claude-x"), ["anthropic/claude-x", "openai-codex/gpt-y"]);
        // The person picked the model with a key themselves.
        assert_eq!(first(&[], "openrouter/kimi-k").len(), 3);
        assert_eq!(first(&[("openai-codex/gpt-z", Paid::Plan), ("openrouter/kimi-k", Paid::ByUse)], "anthropic/claude-x"), ["openai-codex/gpt-z", "openrouter/kimi-k"]);
        // It was on a plan then, and would cost money now.
        assert_eq!(first(&[("openai-codex/gpt-z", Paid::Plan), ("openrouter/kimi-k", Paid::Plan)], "anthropic/claude-x"), ["anthropic/claude-x", "openai-codex/gpt-y"]);
        assert_eq!(first(&[("openai-codex/old", Paid::Plan), ("openai-codex/gpt-z", Paid::Plan)], "anthropic/claude-x").len(), 2);
    }

    #[test]
    fn a_plan_compares_before_a_key() {
        let judge = |models: &[&str]| judge_of(&snapshot(), &models.iter().map(|m| m.to_string()).collect::<Vec<_>>());
        assert_eq!(judge(&["anthropic/claude-x", "openrouter/kimi-k"]), Some(("openai-codex/gpt-y".into(), Paid::Plan)));
        // No other maker is left on a plan, and that is no reason to pay.
        assert_eq!(judge(&["anthropic/claude-x", "openai-codex/gpt-y"]).map(|j| j.1), Some(Paid::Plan));
        // A used-up plan would only fail.
        let mut empty = snapshot();
        empty.omp.quotas = serde_json::from_value(json!([{ "provider": "openai-codex", "label": "Codex 7 Day", "usedPct": 100. }])).unwrap();
        assert_eq!(judge_of(&empty, &["anthropic/claude-x".into(), "openrouter/kimi-k".into()]), Some(("anthropic/claude-x".into(), Paid::Plan)));
    }

    #[test]
    fn a_comparison_that_broke_off_is_none() {
        let judge = |status: &str, reply: &str, refused: bool| Judge { status: status.into(), reply: reply.into(), refused, ..Default::default() }.said();
        assert!(judge("done", "They agree.", false));
        assert!(![judge("done", " ", false), judge("stopped", "They", false), judge("failed", "", false), judge("done", "I can't.", true)].contains(&true));
    }
}
