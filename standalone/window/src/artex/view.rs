//! What the page Artex looks like.

use super::live::{Line, Side, Tab, lines, stands};
use super::site::{MAIN, PLAN, Question, SYSTEM, Seen, Task};
use super::run::{MAKERS, ModelForm, PlaceForm, plans};
use super::site::Place;
use super::{ABOUT, Form, Open};
use crate::Luma;
use crate::dialog::{body, foot, once, wrong};
use crate::look::*;
use crate::net::{Kind, short};
use crate::phone::gate::now;
use crate::settings::Part;
use gpui_kit::base::SelectableText;
use gpui_kit::component::Disableable as _;
use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, Textarea};
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::Sizable as _;
use gpui_kit::prelude::*;
use gpui_kit::*;

const ASKED: [Column; 3] = [(1., 150.), (2., 220.), (0., 80.)];
const PLACES: [Column; 3] = [(0.8, 130.), (2., 220.), (0., 84.)];
/// So many models are offered at once.
const MODELS: usize = 24;
/// So many places of a scope are named.
const FEW: usize = 6;

pub(super) fn grade(severity: &str) -> u32 {
    match severity {
        "critical" | "high" => BAD,
        "medium" => WAIT,
        _ => SOFT,
    }
}

fn color(task: &Task) -> u32 {
    match task.status.as_str() {
        "running" => GOOD,
        "failed" | "timeout" => BAD,
        "paused" | "queued" => WAIT,
        _ => DIM,
    }
}

/// "12 min", "3 h" or "2 days"
fn lasted(seconds: u64) -> String {
    match seconds {
        0..3_600 => format!("{} min", (seconds / 60).max(1)),
        3_600..172_800 => format!("{} h", seconds / 3_600),
        _ => format!("{} days", seconds / 86_400),
    }
}

/// The addresses that may be tested.
pub(super) fn places(rows: Vec<AnyElement>) -> Div {
    table(&PLACES, &["Name", "Addresses", ""], rows, "Nothing yet. Add what is yours before the first test.")
}

/// So many steps are drawn at once, and so many letters of each.
const STEPS: usize = 120;
const LETTERS: usize = 700;

fn warn(text: impl Into<SharedString>, more: impl IntoElement) -> Div {
    let words = div().flex_1().min_w(px(180.)).text_size(px(12.5)).child(text.into());
    panel().flex_none().mb(px(12.)).px_3().py(px(9.)).child(row().flex_wrap().gap_x_3().gap_y_1().child(dot(WAIT)).child(words).child(more))
}

/// A step of an agent, which is named where more than one is shown.
fn step(l: Line, who: Option<String>, cx: &mut Context<Luma>) -> AnyElement {
    let cut = |text: &str| { let (start, more) = first_part(text, LETTERS); start.to_string() + if more > 0 { "…" } else { "" } };
    let time = crate::swarm::clock(&l.at);
    let head = row().flex_wrap().gap_x_2().gap_y_1().child(mono().child(time)).children(who.map(|w| div().text_size(px(12.)).font_weight(FontWeight::SEMIBOLD).child(w))).child(tag(l.tag.clone()));
    let text = (!l.text.is_empty()).then(|| div().text_size(px(12.)).text_color(rgb(if l.bad { BAD } else { SOFT })).child(cut(&l.text)));
    let more = l.more.as_ref().map(|(text, bad)| (if !text.is_empty() { text.as_str() } else if *bad { "It went wrong. Click for more." } else { "Click for what came back." }, *bad));
    let more = more.map(|(text, bad)| div().pl_2().border_l_2().border_color(rgb(EDGE)).font_family(MONO).text_size(px(11.)).text_color(rgb(if bad { BAD } else { DIM })).child(cut(text)));
    col()
        .id(("artex-step", l.seq))
        .cursor_pointer()
        .hover(|d| d.border_color(rgb(EDGE))).px_2().py(px(6.)).gap(px(3.)).rounded(px(6.)).border_1().border_color(rgb(LINE)).bg(rgb(RAISED)).children([head].into_iter().chain(text).chain(more))
        .on_click(cx.listener(move |this, _, window, cx| this.artex_step(l.clone(), window, cx)))
        .into_any_element()
}

impl Luma {
    pub(super) fn artex_actions(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let a = &self.parts.artex;
        a.site.as_ref()?;
        let can = self.artex_can();
        let setup = button("artex-setup", "Settings").outline().disabled(a.seen.is_none()).on_click(cx.listener(|this, _, window, cx| this.open_settings(Part::Artex, window, cx)));
        let new = button("artex-new", "New test").primary().disabled(!can).on_click(once(cx, |this, window, cx| this.artex_new(window, cx)));
        Some(row().gap_2().child(setup).child(new).into_any_element())
    }

    pub(super) fn artex_page(&self, cx: &mut Context<Self>) -> AnyElement {
        let a = &self.parts.artex;
        let page = match (&a.site, &a.seen) {
            _ if a.work.is_some() => col().max_w(px(520.)).child(row().gap_2().child(Spinner::new().small()).child(say(a.step().filter(|s| !s.is_empty()).unwrap_or("One moment…")))),
            (None, _) if a.elsewhere && !a.own() => self.artex_door(cx),
            (None, _) => self.artex_begins(cx),
            (_, None) => col().children(a.wrong.clone().map(|why| warn(why, div()))).child(if a.wrong.is_none() { empty("Asking Artex…") } else { empty("Luma asks again every few seconds.") }).child(self.artex_foot(cx)),
            (_, Some(seen)) => return self.artex_all(seen, cx),
        };
        scrolled("artex", page)
    }

    /// What stands there while Luma's own Artex is off or not there.
    fn artex_begins(&self, cx: &mut Context<Self>) -> Div {
        let a = &self.parts.artex;
        let page = col().max_w(px(560.)).gap(px(14.));
        let go = |label: &'static str, cx: &mut Context<Self>| press("artex-run", label).primary().on_click(cx.listener(|this, _, window, cx| this.artex_run(window, cx)));
        if a.own() {
            let remove = press("artex-remove", "Remove…").outline().on_click(cx.listener(|this, _, _, cx| this.artex_remove(cx)));
            return page.child(say("Artex is off. It takes about half a minute to start, and runs until you stop it or close Luma.")).children(wrong(a.wrong.clone())).child(row().gap_2().child(go("Start Artex", cx)).child(remove));
        }
        let about = press("artex-about", "About Artex").outline().on_click(cx.listener(|this, _, window, cx| this.open_link(ABOUT, window, cx)));
        let other = button("artex-other", "I have one elsewhere").ghost().on_click(cx.listener(|this, _, _, cx| {
            (this.parts.artex.elsewhere, this.parts.artex.wrong) = (true, None);
            cx.notify();
        }));
        let again = a.restarts().then(|| warn("Windows has its Linux part now. Restart your PC, then set up Artex here.", div()));
        page.child(say("Artex is a free program whose AI agents look for weak spots in your websites and servers. Luma sets it up and runs it for you. Its model can be one of your plans, or one with an API key."))
            .child(say("It runs in a small Linux of its own that cannot see your files. It loads about 2.3 GB, takes about 9 GB on your disk, and is gone again with one click."))
            .children(again)
            .children(wrong(a.wrong.clone()))
            .child(row().flex_wrap().gap_2().child(go("Set up Artex", cx)).child(about).child(other))
    }

    /// Signing in to one that Luma did not set up.
    fn artex_door(&self, cx: &mut Context<Self>) -> Div {
        let a = &self.parts.artex;
        let input = |state| Input::new(state).disabled(a.signing).bg(rgb(INSET));
        let go = press("artex-sign-in", if a.signing { "Signing in…" } else { "Sign in" }).primary().disabled(a.signing).on_click(cx.listener(|this, _, window, cx| this.artex_sign_in(window, cx)));
        let how = press("artex-back", "Back").outline().disabled(a.signing).on_click(cx.listener(|this, _, _, cx| {
            (this.parts.artex.elsewhere, this.parts.artex.wrong) = (false, None);
            cx.notify();
        }));
        col()
            .max_w(px(520.))
            .gap(px(14.))
            .child(say("Sign in to an Artex that runs on another PC or server."))
            .child(say("Test only what is yours, or what you have written permission for."))
            .child(field("Address", input(&a.address).font_family(MONO)))
            .child(field("Name", input(&a.name)))
            .child(field("Password", input(&a.password)).child(small().child("Luma does not keep it. Artex asks for it again after a week.")))
            .children(wrong(a.wrong.clone()))
            .child(row().flex_wrap().gap_2().child(go).child(how))
    }

    pub(super) fn artex_foot(&self, cx: &mut Context<Self>) -> Div {
        let a = &self.parts.artex;
        let version = a.seen.as_ref().map(|s| s.about.version.trim_start_matches('v')).filter(|v| !v.is_empty());
        let at = a.site.as_ref().map(|s| s.address.as_str()).unwrap_or_default();
        let words = version.map_or_else(|| at.to_string(), |v| format!("Artex {v} at {at}"));
        let open = button("artex-open", "Open its own page").ghost().tooltip("All of Artex in your browser. Luma has what you need here.").on_click(cx.listener(|this, _, window, cx| this.artex_open(window, cx)));
        let foot = row().flex_wrap().gap_3().pt(px(18.)).child(small().child(words)).child(open);
        if !a.own() {
            return foot.child(button("artex-sign-out", "Sign out").ghost().on_click(cx.listener(|this, _, window, cx| this.artex_sign_out(window, cx))));
        }
        foot.child(button("artex-stop", "Stop Artex").ghost().on_click(cx.listener(|this, _, window, cx| this.artex_stop(window, cx))))
            .child(button("artex-word", "Copy password").ghost().tooltip("Artex's own page asks for it. The name is artex.").on_click(cx.listener(|this, _, window, cx| this.artex_word(window, cx))))
            .child(button("artex-remove", "Remove…").ghost().on_click(cx.listener(|this, _, _, cx| this.artex_remove(cx))))
    }

    fn artex_all(&self, seen: &Seen, cx: &mut Context<Self>) -> AnyElement {
        let a = &self.parts.artex;
        let old = a.wrong.clone().map(|why| warn(format!("{why} What stands here is from before."), div()));
        let bare = (!seen.about.apart()).then(|| warn("This Artex does not keep what it runs away from its own keys, so a page under test could take over its computer. Luma starts no test there. Set it up with Docker as its guide says.", div()));
        // Those of a test stand with it.
        let waits: Vec<_> = seen.waits.iter().filter(|q| !seen.tasks.iter().any(|t| q.of(t))).map(|q| self.artex_question(q, seen, cx)).collect();
        let waits = (!waits.is_empty()).then(|| div().flex_none().pb_3().child(table(&ASKED, &["Waits for you", "Wants to", "Risk"], waits, "")));
        let beside = match a.live.side {
            Side::Findings => {
                let head = section("Findings of all tests", div()).px_4().pt_4();
                col().size_full().child(head).child(div().flex_1().min_h_0().border_t_1().border_color(rgb(LINE)).child(self.artex_found("Nothing found yet.", cx))).into_any_element()
            }
            Side::Away => self.artex_away(cx),
            Side::Test => match seen.tasks.iter().find(|t| Some(&t.id) == a.live.test.as_ref()) {
                Some(task) => self.artex_test(task, seen, cx),
                None => div().p_5().child(empty(if seen.places.is_empty() { "No test yet. Add what may be tested under Settings, then start one with New test." } else { "No test yet. Start one with New test." })).into_any_element(),
            },
        };
        studio()
            .children(old)
            .children(bare)
            .children((!seen.model.configured).then(|| warn("Artex needs a model before the first test.", button("artex-model-first", "Pick a model").primary().on_click(cx.listener(|this, _, window, cx| this.artex_model(window, cx))))))
            .children(a.refused().map(|model| {
                let more = row().gap_2().child(button("artex-again", "Allow it again").ghost().on_click(cx.listener(|this, _, window, cx| this.artex_again(window, cx)))).child(button("artex-model-refused", "Pick another model").outline().on_click(cx.listener(|this, _, window, cx| this.artex_model(window, cx))));
                warn(format!("{model} refused, so Luma cut Artex off from it. See More > Refusals. A provider can block an account that asks again and again."), more)
            }))
            .children((a.refused().is_none() && a.plans.as_ref().is_some_and(|p| p.heard().empty)).then(|| {
                let text = format!("{} gave an empty answer. It may have refused. Pick another model before you test again: a provider can block an account that asks again and again.", seen.model.model);
                warn(text, button("artex-model-empty", "Pick a model").outline().on_click(cx.listener(|this, _, window, cx| this.artex_model(window, cx))))
            }))
            .children(waits)
            .child(split().child(self.artex_list(seen, cx)).child(reader().child(beside)))
            .into_any_element()
    }

    /// All tests, as a list.
    fn artex_list(&self, seen: &Seen, cx: &mut Context<Self>) -> Div {
        let live = &self.parts.artex.live;
        let find = live.find.read(cx).value().trim().to_lowercase();
        let fits = |t: &&Task| find.is_empty() || format!("{} {}", t.title(), t.place(&seen.places).map_or("", |p| &p.name)).to_lowercase().contains(&find);
        let (mut runs, mut rests, mut ended) = (vec![], vec![], vec![]);
        for t in seen.tasks.iter().filter(fits) {
            let group = if t.running() { &mut runs } else if t.over() { &mut ended } else { &mut rests };
            group.push(t);
        }
        let none = (runs.len() + rests.len() + ended.len() == 0).then(|| small().p_2().child(if find.is_empty() { "No test yet." } else { "No test has these words." }));
        let groups = [("Running", runs), ("Not running", rests), ("Ended", ended)].into_iter().filter(|g| !g.1.is_empty()).map(|(name, tests)| {
            let tests: Vec<_> = tests.into_iter().map(|t| self.artex_entry(t, seen, cx)).collect();
            col().gap(px(1.)).child(small().px(px(9.)).pt_3().pb_1().child(name)).children(tests)
        });
        let groups: Vec<_> = groups.collect();
        let all = keyed(entry("artex-findings", live.side == Side::Findings)).role(Role::Button).aria_label("All findings").child(row().gap_2().child(div().flex_1().child("All findings")).child(small().child(seen.findings.total.to_string())));
        let all = all.on_click(cx.listener(|this, _, window, cx| {
            this.parts.artex.live.side = Side::Findings;
            this.artex_study(window, cx);
            cx.notify();
        }));
        let room = Room::now();
        aside(&live.find)
            .when(!room.stacked(), |d| d.w(room.side(238., 180., 165.)))
            .child(div().id("artex-tests").flex_1().min_h_0().overflow_y_scroll().child(col().px_2().pb_2().children(none).children(groups)))
            .child(div().flex_none().p_2().border_t_1().border_color(rgb(LINE)).child(all).child(self.artex_away_line(cx)))
    }

    fn artex_entry(&self, t: &Task, seen: &Seen, cx: &mut Context<Self>) -> AnyElement {
        let live = &self.parts.artex.live;
        let (on, id) = (live.side == Side::Test && live.test.as_ref() == Some(&t.id), t.id.clone());
        let asks = seen.waits.iter().any(|q| q.of(t));
        let (state, shade) = match t.status.as_str() {
            _ if asks => ("Needs you".to_string(), WAIT),
            "running" => (t.lasts(now()).map_or_else(|| t.state(), lasted), DIM),
            "done" if t.findings.all() == 0 => ("Nothing found".into(), DIM),
            "done" => (t.findings.words(), SOFT),
            "failed" | "timeout" => (t.state(), BAD),
            _ => (t.state(), DIM),
        };
        let head = row().gap_2().child(dot(if asks { WAIT } else { color(t) })).child(div().flex_1().min_w_0().truncate().when(on, |d| d.font_weight(FontWeight::SEMIBOLD)).child(t.title().to_string()));
        let place = t.place(&seen.places).map_or_else(String::new, |p| p.name.clone());
        let more = row().gap_2().pl(px(15.)).child(small().flex_1().min_w_0().truncate().child(place)).child(small().flex_none().text_color(rgb(shade)).child(state.clone()));
        keyed(entry(SharedString::from(format!("artex-test-{id}")), on))
            .role(Role::Button)
            .aria_label(format!("{}, {state}", t.title()))
            .child(col().gap(px(2.)).child(head).child(more))
            .on_click(cx.listener(move |this, _, window, cx| this.artex_turn(id.clone(), window, cx)))
            .into_any_element()
    }

    /// One test: what goes on in it, or what it found.
    fn artex_test(&self, t: &Task, seen: &Seen, cx: &mut Context<Self>) -> AnyElement {
        let live = &self.parts.artex.live;
        let id = t.id.clone();
        let (label, action) = if t.status == "paused" { ("Go on", "resume") } else { ("Pause", "pause") };
        // None goes on where none may start.
        let can = t.running() || (t.status == "paused" && self.artex_can());
        let control = button(SharedString::from(format!("artex-{action}-{id}")), label).outline().disabled(self.parts.artex.busy.contains(&id));
        let control = control.on_click(cx.listener(move |this, _, window, cx| this.artex_control(id.clone(), action, window, cx)));
        let place = t.place(&seen.places).map(|p| p.name.clone());
        let goals = (t.goals_total > 0).then(|| format!("{} of {} goals reached", t.goals_met, t.goals_total));
        let state = match t.lasts(now()).map(lasted) {
            Some(time) if t.running() => format!("{} for {time}", t.state()),
            Some(time) if t.over() => format!("{} after {time}", t.state()),
            _ => t.state(),
        };
        // Those were started elsewhere.
        let alone = (!t.asks()).then(|| "Does not ask you first".to_string());
        let about = [place, Some(state), goals, alone].into_iter().flatten().collect::<Vec<_>>().join(". ");
        let head = row().flex_none().gap_3().px_4().pt_3().child(col().flex_1().min_w_0().child(div().truncate().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).child(t.title().to_string())).child(small().truncate().child(about))).child(self.artex_more(t, cx)).children(can.then_some(control));
        let tab = |id: &'static str, name: String, tab: Tab, cx: &mut Context<Self>| part(id, name, live.tab == tab).on_click(cx.listener(move |this, _, window, cx| this.artex_tab(tab, window, cx)));
        let many = if live.watch.there { live.watch.findings.len() as u64 } else { t.findings.all() };
        let tabs = segment().flex_wrap().flex_shrink(1.).min_w_0().child(tab("artex-tab-live", "Live".into(), Tab::Live, cx)).child(tab("artex-tab-found", if many > 0 { format!("Findings {many}") } else { "Findings".into() }, Tab::Found, cx)).child(tab("artex-tab-map", "Map".into(), Tab::Map, cx)).child(tab("artex-tab-target", "Target".into(), Tab::Target, cx)).child(tab("artex-tab-traffic", "Traffic".into(), Tab::Traffic, cx)).child(tab("artex-tab-files", "Files".into(), Tab::Files, cx)).child(tab("artex-tab-past", "Approvals".into(), Tab::Past, cx)).child(tab("artex-tab-report", "Report".into(), Tab::Report, cx)).child(tab("artex-tab-log", "Log".into(), Tab::Log, cx));
        let view = |id: &'static str, name: &'static str, feed: bool, cx: &mut Context<Self>| {
            part(id, name, live.feed == feed).on_click(cx.listener(move |this, _, _, cx| {
                this.parts.artex.live.feed = feed;
                cx.notify();
            }))
        };
        let views = (live.tab == Tab::Live).then(|| segment().child(view("artex-view-3d", "3D Network", false, cx)).child(view("artex-view-feed", "Feed", true, cx)));
        let workers = live.watch.aims.iter().filter(|a| a.state != "deleted").count();
        let sums = [(workers > 0).then(|| format!("{workers} worker{}", if workers == 1 { "" } else { "s" })), (t.tokens() > 0).then(|| format!("{} tokens", count(t.tokens())))];
        let sums = small().flex_none().child(sums.into_iter().flatten().collect::<Vec<_>>().join(", "));
        let bar = row().flex_none().flex_wrap().gap_2().px_4().py(px(10.)).child(tabs).children(views).child(div().flex_1()).child(sums);
        let wrong = live.watch.wrong.clone().map(|why| small().flex_none().px_4().pb_2().text_color(rgb(WAIT)).child(why));
        let page = col().size_full().child(head).child(bar).children(wrong);
        let beside = match live.tab {
            Tab::Live => None,
            Tab::Found => Some(self.artex_found(if live.watch.there { "Nothing found yet." } else { "Asking Artex…" }, cx)),
            Tab::Report => Some(self.artex_report(t.running(), cx)),
            Tab::Map => Some(self.artex_map(cx)),
            Tab::Target => Some(self.artex_aim(cx)),
            Tab::Traffic => Some(self.artex_traffic(cx)),
            Tab::Log => Some(self.artex_log(cx)),
            Tab::Files => Some(self.artex_files(cx)),
            Tab::Past => Some(self.artex_past(cx)),
        };
        if let Some(beside) = beside {
            return page.child(div().flex_1().min_h_0().mx_4().mb_4().overflow_hidden().rounded(px(9.)).border_1().border_color(rgb(LINE)).child(beside)).into_any_element();
        }
        let stage = if !live.watch.there {
            col().p_4().child(small().child("Asking Artex…")).into_any_element()
        } else if live.feed {
            self.artex_feed(t, seen, cx)
        } else {
            let items = live.items(t, seen);
            live.net.update(cx, |net, _| net.set(items));
            // Beside the picture is no room for the panel on a narrow page, so it goes under it.
            let under = Room::now().page < 860.;
            div().flex().size_full().when(under, |d| d.flex_col()).child(div().flex_1().min_w_0().min_h_0().child(live.net.clone())).child(self.artex_panel(t, seen, under, cx)).into_any_element()
        };
        let stage = div().flex_1().min_h_0().mx_4().overflow_hidden().rounded(px(9.)).border_1().border_color(rgb(LINE)).child(stage);
        let may = self.artex_can();
        let send = button("artex-send", if live.sending { "Sending…" } else { "Send" }).primary().disabled(!may || live.sending).on_click(cx.listener(|this, _, window, cx| this.artex_say(window, cx)));
        let say = row().flex_none().gap_2().px_4().py_3().child(div().flex_1().min_w_0().child(Input::new(&live.words).disabled(!may).bg(rgb(INSET)))).child(send);
        page.child(stage).child(say).into_any_element()
    }

    /// What was picked in the picture.
    fn artex_panel(&self, t: &Task, seen: &Seen, under: bool, cx: &mut Context<Self>) -> Div {
        let live = &self.parts.artex.live;
        let (kind, id) = live.about(seen);
        let steps = |who: &str, cx: &mut Context<Self>| {
            let all = lines(&live.watch.steps, Some(who), 40);
            let none = all.is_empty().then(|| small().child("Nothing yet.").into_any_element());
            let asks: Vec<_> = live.asks(seen).into_iter().filter(|q| q.who() == who).map(|q| self.artex_card(q, cx)).collect();
            asks.into_iter().chain(all.into_iter().map(|l| step(l, None, cx))).chain(none).collect::<Vec<_>>()
        };
        let (title, sub, content) = match kind {
            Kind::Run => {
                let aim = live.watch.aims.iter().find(|a| a.id == id);
                let asks = live.asks(seen).iter().any(|q| q.who() == id);
                let word = if asks { "Needs you" } else { aim.map_or("", |a| stands(&a.state, t.running()).0) };
                let goal = aim.map(|a| a.words()).filter(|w| !w.is_empty()).map(|w| div().text_size(px(12.5)).text_color(rgb(SOFT)).child(first_part(&w, LETTERS).0.to_string()).into_any_element());
                (live.watch.name(&id), word.to_string(), goal.into_iter().chain(steps(&id, cx)).collect())
            }
            Kind::Found => match live.watch.findings.iter().find(|f| f.key() == id) {
                Some(f) => {
                    let by = (!f.intent_id.is_empty()).then(|| format!(", found by {}", live.watch.name(&f.intent_id)));
                    let sub = format!("{}{}", super::capital(&f.severity), by.unwrap_or_default());
                    let at = f.at();
                    let key = f.key().to_string();
                    let open = button("artex-panel-open", "Read all of it").primary().on_click(cx.listener(move |this, _, window, cx| this.artex_read(key.clone(), window, cx)));
                    let text = div().text_size(px(12.5)).text_color(rgb(SOFT)).child(first_part(&f.summary, LETTERS).0.to_string());
                    let all = [(!at.is_empty()).then(|| mono().child(at).into_any_element()), Some(text.into_any_element()), Some(small().child(f.state()).into_any_element()), Some(row().child(open).into_any_element())];
                    (f.title().to_string(), sub, all.into_iter().flatten().collect())
                }
                None => Default::default(),
            },
            Kind::Vault => {
                let place = t.place(&seen.places);
                let scope = place.map(|p| p.scope()).unwrap_or_default();
                let more = scope.len().saturating_sub(MODELS);
                let all = scope.into_iter().take(MODELS).map(|s| mono().child(s).into_any_element());
                let rest = (more > 0).then(|| small().child(format!("And {more} more.")).into_any_element());
                (place.map_or_else(String::new, |p| p.name.clone()), "The test stays within these addresses".into(), all.chain(rest).collect())
            }
            Kind::Chat => (live.watch.name(MAIN), "What you told this test, and its answers".into(), steps(MAIN, cx)),
            _ => (live.watch.name(PLAN), "Decides what to try next".to_string(), steps(PLAN, cx)),
        };
        let content: Vec<AnyElement> = content;
        col()
            .flex_none()
            .map(|d| if under { d.h(px(200.)).w_full().border_t_1() } else { d.w(Room::now().side(250., 220., 200.)).h_full().border_l_1() })
            .bg(rgb(RAIL))
            .border_color(rgb(LINE))
            .child(col().flex_none().px(px(14.)).py_3().border_b_1().border_color(rgb(LINE)).child(div().font_weight(FontWeight::SEMIBOLD).child(title)).child(small().child(sub)))
            // A new id for each thing shown, so that each starts at its top.
            .child(div().id(SharedString::from(format!("artex-panel-{kind:?}-{id}"))).flex_1().min_h_0().overflow_y_scroll().child(col().px(px(12.)).py_3().gap_2().children(content)))
    }

    /// Everything that happens, as a text.
    fn artex_feed(&self, t: &Task, seen: &Seen, cx: &mut Context<Self>) -> AnyElement {
        let live = &self.parts.artex.live;
        let asks = live.asks(seen);
        let pick = |who: Option<String>, name: String, cx: &mut Context<Self>| {
            let id = SharedString::from(format!("artex-only-{}", who.as_deref().unwrap_or("all")));
            chip(id, name, live.only == who).on_click(cx.listener(move |this, _, window, cx| this.artex_only(who.clone(), window, cx)))
        };
        let there: std::collections::HashSet<&str> = live.watch.steps.values().map(|s| s.who()).collect();
        let workers = live.watch.aims.iter().filter(|a| a.state != "deleted").map(|a| a.id.as_str());
        let whos = [PLAN, MAIN, SYSTEM].into_iter().filter(|w| there.contains(w)).chain(workers);
        let whos = whos.map(|w| {
            let waits = asks.iter().any(|q| q.who() == w);
            pick(Some(w.to_string()), live.watch.name(w) + if waits { ", needs you" } else { "" }, cx).into_any_element()
        });
        let whos: Vec<_> = whos.collect();
        let only = live.only.as_deref();
        let cards: Vec<_> = asks.iter().filter(|q| only.is_none_or(|w| q.who() == w)).map(|q| self.artex_card(q, cx)).collect();
        let all = lines(&live.watch.steps, only, STEPS);
        let none = all.is_empty().then(|| small().child(if t.running() { "Nothing yet. The first steps come in a moment." } else { "Nothing was done here." }));
        let all: Vec<_> = all.into_iter().map(|l| { let who = live.watch.name(&l.who); step(l, Some(who), cx) }).collect();
        let everyone = pick(None, "Everyone".into(), cx);
        col()
            .size_full()
            .bg(rgb(INSET))
            .child(div().id("artex-whos").flex_none().max_h(px(78.)).overflow_y_scroll().p(px(10.)).border_b_1().border_color(rgb(LINE)).child(chips().child(everyone).children(whos)))
            .child(div().id(SharedString::from(format!("artex-feed-{}-{}", t.id, only.unwrap_or("all")))).flex_1().min_h_0().overflow_y_scroll().child(col().p_3().gap_2().children(cards).children(none).children(all)))
            .into_any_element()
    }

    /// A question with its buttons. One that does not fit here is answered in its dialog, for the person must see all of it.
    fn artex_card(&self, q: &Question, cx: &mut Context<Self>) -> AnyElement {
        let (id, what, why) = (q.id, q.what(), q.why());
        let fits = what.len() <= 400 && what.lines().count() <= 8 && why.len() <= 300;
        let busy = self.parts.artex.live.deciding.contains(&id);
        let risk = (!q.risk().is_empty()).then(|| div().text_size(px(11.5)).text_color(rgb(grade(q.risk()))).child(format!("{} risk", super::capital(q.risk()))));
        let more = button(SharedString::from(format!("artex-look-{id}")), if fits { "More…" } else { "Look and answer" }).ghost().disabled(busy).on_click(cx.listener(move |this, _, window, cx| this.artex_ask_about(id, window, cx)));
        let answer = |name: &str, label: &'static str, yes: bool, cx: &mut Context<Self>| button(SharedString::from(format!("artex-{name}-{id}")), label).map(|b| if yes { b.primary() } else { b.outline() }).disabled(busy).on_click(once(cx, move |this, window, cx| this.artex_settle(id, yes, window, cx)));
        let buttons = row().flex_wrap().gap(px(6.));
        let buttons = if fits { buttons.child(answer("card-yes", "Allow once", true, cx)).child(answer("card-no", "Don't allow", false, cx)).child(more) } else { buttons.child(more) };
        col()
            .p(px(10.))
            .gap(px(7.))
            .rounded(px(8.))
            .border_1()
            .border_color(rgba(WAIT << 8 | 0x70))
            .bg(rgba(WAIT << 8 | 0x12))
            .child(div().font_weight(FontWeight::SEMIBOLD).child(format!("Wants to use {}", q.tool())))
            .children(risk)
            .children((fits && !why.is_empty()).then(|| div().text_size(px(12.)).text_color(rgb(SOFT)).child(why)))
            .child(div().p_2().bg(rgb(INSET)).rounded(px(6.)).font_family(MONO).text_size(px(11.5)).child(if fits { what } else { short(&q.line(), 120) }))
            .child(buttons)
            .into_any_element()
    }

    /// What all tests found, also those that are gone.
    pub(super) fn artex_spot(&self, p: &Place, cx: &mut Context<Self>) -> AnyElement {
        let (id, name, scope) = (p.id, p.name.clone(), p.scope());
        let gone = button(SharedString::from(format!("artex-forbid-{id}")), "Remove").outline().on_click(cx.listener(move |this, _, _, cx| this.artex_forbid(id, &name, cx)));
        line(SharedString::from(format!("artex-spot-{id}")))
            .child(cell(PLACES[0]).child(p.name.clone()))
            .child(cell(PLACES[1]).child(if scope.is_empty() { "None".to_string() } else { scope.join(", ") }))
            .child(cell(PLACES[2]).flex().justify_end().child(gone))
            .into_any_element()
    }

    fn artex_model_form(&self, form: &ModelForm, cx: &mut Context<Self>) -> AnyElement {
        let input = |state| Input::new(state).disabled(form.busy).bg(rgb(INSET));
        // Only the Artex that Luma runs can reach Luma.
        let mine = if self.parts.artex.own() { plans(&self.state.snapshot) } else { vec![] };
        let from = |id: String, name: String, on: bool, plan: Option<String>, maker: usize, cx: &mut Context<Self>| {
            chip(SharedString::from(id), name, on).on_click(cx.listener(move |this, _, window, cx| {
                if let Some(Open::Model(form)) = this.parts.artex.open.as_mut().filter(|o| matches!(o, Open::Model(f) if !f.busy)) {
                    (form.plan, form.maker, form.wrong) = (plan.clone(), maker, None);
                    form.all.clear();
                    form.model.update(cx, |field, cx| field.set_value("", window, cx));
                }
                cx.notify();
            }))
        };
        let of_plan = mine.iter().map(|p| from(format!("artex-plan-{}", p.id), p.name.clone(), form.plan.as_ref() == Some(&p.id), Some(p.id.clone()), 0, cx));
        let of_plan: Vec<_> = of_plan.collect();
        let by_key = MAKERS.iter().enumerate().map(|(i, (name, _, _))| from(format!("artex-maker-{i}"), name.to_string(), form.plan.is_none() && form.maker == i, None, i, cx));
        let by_key: Vec<_> = by_key.collect();
        let typed = form.model.read(cx).value().trim().to_lowercase();
        let plan = form.plan.is_some();
        let all = form.plan.as_ref().map_or_else(|| form.all.clone(), |id| mine.into_iter().find(|p| p.id == *id).map_or_else(Vec::new, |p| p.models));
        let fits = all.iter().filter(|m| all.contains(&typed) || m.to_lowercase().contains(&typed)).take(MODELS);
        let models = fits.map(|model| {
            let (model, field) = (model.clone(), form.model.clone());
            chip(SharedString::from(format!("artex-pick-{model}")), crate::cyber::with(model.clone(), &form.plan.as_ref().map_or_else(|| model.clone(), |plan| format!("{plan}/{model}"))), model.to_lowercase() == typed).on_click(cx.listener(move |_, _, window, cx| field.update(cx, |field, cx| field.set_value(model.clone(), window, cx))))
        });
        let models: Vec<_> = models.collect();
        let load = button("artex-models", "Show its models").outline().disabled(form.busy).on_click(once(cx, |this, window, cx| this.artex_take(false, window, cx)));
        let body = body("artex-model-form")
            .children((!of_plan.is_empty()).then(|| field("Your plans", chips().children(of_plan))))
            .child(field("API key from", chips().children(by_key)))
            .children((!plan && MAKERS[form.maker].2).then(|| field("Address of its API", input(&form.address).font_family(MONO)).child(small().child("Anything that works like OpenAI's API, such as OpenRouter."))))
            .children((!plan).then(|| field("API key", input(&form.key)).child(small().child("It goes only to Artex on its PC, which keeps it encrypted."))))
            .child(field("Model", row().gap_2().child(div().flex_1().child(input(&form.model).font_family(MONO))).children((!plan).then_some(load))))
            .children((!models.is_empty()).then(|| chips().children(models)));
        let go = button("artex-use", if form.busy { "Trying it…" } else { "Use this model" }).primary().disabled(form.busy).on_click(once(cx, |this, window, cx| this.artex_take(true, window, cx)));
        let foot = foot().flex_wrap().justify_end().children(wrong(form.wrong.clone())).child(self.cancel("Cancel", cx)).child(go);
        let about = if plan { "Security tests can take many calls, and use up the limits of your plan. Your sign-in stays in Luma." } else { "Security tests can take many calls. Set a limit at your provider if you want to be sure of the cost." };
        self.modal(560., "The model for Artex", about, body, foot, cx)
    }

    fn artex_place_form(&self, form: &PlaceForm, cx: &mut Context<Self>) -> AnyElement {
        let may = Checkbox::new("artex-mine").label("These are mine, or I have written permission to test them.").checked(form.may).disabled(form.busy).on_click(cx.listener(|this, on: &bool, _, cx| {
            if let Some(Open::Place(form)) = &mut this.parts.artex.open {
                form.may = *on;
            }
            cx.notify();
        }));
        let body = body("artex-place-form")
            .child(field("Name", Input::new(&form.name).disabled(form.busy).bg(rgb(INSET))))
            .child(field("Addresses, one on each line", Textarea::new(&form.spots).disabled(form.busy).bg(rgb(INSET))).child(small().child("Websites, IP addresses, or ranges such as 203.0.113.0/24.")))
            .child(may);
        let go = button("artex-allow", if form.busy { "Adding…" } else { "Add" }).primary().disabled(form.busy).on_click(once(cx, |this, window, cx| this.artex_allow(window, cx)));
        let foot = foot().flex_wrap().justify_end().children(wrong(form.wrong.clone())).child(self.cancel("Cancel", cx)).child(go);
        self.modal(520., "What may be tested", "Tests stay within these addresses.", body, foot, cx)
    }

    fn artex_question(&self, q: &Question, seen: &Seen, cx: &mut Context<Self>) -> AnyElement {
        let (test, id) = (seen.tasks.iter().find(|t| q.of(t)).map_or("A test", |t| t.title()).to_string(), q.id);
        keyed(line(SharedString::from(format!("artex-asks-{id}"))))
            .test_support()
            .role(Role::Button)
            .aria_label(format!("{test} asks: {}", q.tool()))
            .cursor_pointer()
            .child(cell(ASKED[0]).child(div().truncate().child(test)))
            .child(cell(ASKED[1]).child(pair(q.tool().to_string(), q.line())))
            .child(cell(ASKED[2]).text_color(rgb(grade(q.risk()))).child(super::capital(q.risk())))
            .on_click(cx.listener(move |this, _, window, cx| this.artex_ask_about(id, window, cx)))
            .into_any_element()
    }

    /// Shows all of a question.
    fn artex_ask_about(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        let a = &mut self.parts.artex;
        let asked = a.seen.iter().flat_map(|s| &s.waits).find(|q| q.id == id).cloned();
        a.open = asked.map(|q| Open::Question(Box::new(q), false, None));
        self.artex_ask_always(id, window, cx);
        cx.notify();
    }

    /// Who says yes. It stands on the page and in Settings.
    pub(super) fn artex_setting(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let a = &self.parts.artex;
        let switch = Switch::new("artex-asks").accessibility_label("Artex asks me first").checked(a.kept.now.asks).disabled(a.changing);
        let switch = switch.on_click(cx.listener(|this, on: &bool, window, cx| this.artex_asks(*on, window, cx)));
        let about = "On: you answer before a test takes a risky step. Off: Artex says yes by itself, and tests run through without you. Either way they stay within the addresses that you allowed. Counts for running tests too.";
        Some(crate::settings::entry_line("Artex asks me first", about, switch).into_any_element())
    }

    pub(super) fn artex_dialog(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        Some(match self.parts.artex.open.as_ref()? {
            Open::Test(form) => self.artex_form(form, cx),
            Open::Model(form) => self.artex_model_form(form, cx),
            Open::Place(form) => self.artex_place_form(form, cx),
            Open::Question(question, busy, why) => self.artex_answer(question, *busy, why.clone(), cx),
            Open::Step(line, all) => self.artex_whole(line, all.as_ref(), cx),
            Open::Deeper(form) => self.artex_deeper_form(form, cx),
            Open::Paper(paper) => self.artex_paper_form(paper, cx),
            Open::Text(word, text) => self.artex_text_form(word, text, cx),
            Open::File(e, all) => self.artex_file_form(e, all.as_ref(), cx),
            Open::Sent(e, all) => self.artex_sent_form(e, all.as_ref(), cx),
        })
    }

    fn artex_form(&self, form: &Form, cx: &mut Context<Self>) -> AnyElement {
        let all = self.parts.artex.seen.as_ref().map(|s| s.places.as_slice()).unwrap_or_default();
        let change = |cx: &mut Context<Self>, set: fn(&mut Form, u64)| {
            let view = cx.weak_entity();
            move |to: u64, cx: &mut App| {
                let _ = view.update(cx, |this, cx| {
                    if let Some(Open::Test(form)) = this.parts.artex.open.as_mut().filter(|o| matches!(o, Open::Test(f) if !f.saving)) {
                        set(form, to);
                    }
                    cx.notify();
                });
            }
        };
        let can: Vec<_> = all.iter().filter(|p| !p.scope().is_empty()).collect();
        let pick = can.iter().map(|p| {
            // The yes was for the other place.
            let (id, pick) = (p.id, change(cx, |form, to| (form.place, form.may) = (Some(to), false)));
            chip(SharedString::from(format!("artex-place-{id}")), p.name.clone(), form.place == Some(id)).on_click(move |_, _, cx| pick(id, cx))
        });
        let pick: Vec<_> = pick.collect();
        let scope = can.iter().find(|p| Some(p.id) == form.place).map(|p| p.scope());
        let scope = scope.map(|s| {
            let more = s.len().saturating_sub(FEW);
            mono().child(s.iter().take(FEW).cloned().collect::<Vec<_>>().join(", ") + &if more > 0 { format!(" and {more} more") } else { String::new() })
        });
        let none = can.is_empty().then(|| say("Nothing may be tested yet. Close this, press Settings on this page, and add your addresses."));
        let asks = if self.parts.artex.kept.now.asks { "Before a risky step it asks you, here in Luma." } else { "It takes risky steps without asking you, as you set it." };
        let may = change(cx, |form, to| form.may = to == 1);
        let may = Checkbox::new("artex-may").label("This is mine, or I have written permission to test it.").checked(form.may).disabled(form.saving).on_click(move |on: &bool, _, cx| may(u64::from(*on), cx));
        let limit = [(0, "None"), (1, "1 h"), (3, "3 h"), (8, "8 h")].map(|(hours, name)| {
            let pick = change(cx, |form, to| form.hours = to);
            chip(("artex-hours", hours as usize), name, form.hours == hours).on_click(move |_, _, cx| pick(hours, cx))
        });
        let text = |state| Textarea::new(state).disabled(form.saving).bg(rgb(INSET));
        let body = body("artex-form")
            .child(field("What should it find out?", text(&form.goal)))
            .child(field("What may be tested", col().gap_2().child(chips().children(pick)).children(scope).children(none)))
            .child(field("What Artex should know (optional)", text(&form.about)))
            .child(field("Time limit", chips().children(limit)))
            .child(may)
            .child(small().child(format!("{} {asks}", if self.parts.artex.kept.now.plan { "It uses up the limits of your plan." } else { "It uses the model that is set up in Artex, which may cost money there." })));
        let go = button("artex-begin", if form.saving { "Starting…" } else { "Start test" }).primary().disabled(form.saving || can.is_empty()).on_click(once(cx, |this, window, cx| this.artex_begin(window, cx)));
        let foot = foot().flex_wrap().justify_end().children(wrong(form.wrong.clone())).child(self.cancel("Cancel", cx)).child(go);
        self.modal(560., "New test", "", body, foot, cx)
    }

    fn artex_answer(&self, q: &Question, busy: bool, why: Option<String>, cx: &mut Context<Self>) -> AnyElement {
        // All of it, or the person would say yes to something they did not see.
        let what = div().p_3().bg(rgb(INSET)).rounded(px(6.)).font_family(MONO).text_size(px(12.)).child(SelectableText::new("artex-what", q.what()));
        let reason = q.why();
        let (id, always) = (q.id, self.parts.artex.trail.always(q.id));
        let body = body("artex-question").child(what).children((!reason.is_empty()).then(|| div().text_size(px(12.5)).text_color(rgb(SOFT)).child(reason))).child(small().child("“Allow the address too” lets this test connect to the address in question until it ends."))
            .children(always.map(|what| small().child(format!("“Always allow” makes a rule: each test may run what begins with “{what}” without asking. Your rules that refuse still count. You can remove it in Settings > Artex."))));
        let answer = |id: &'static str, label: &'static str, yes: bool, place: bool, cx: &mut Context<Self>| button(id, label).outline().disabled(busy).on_click(once(cx, move |this, window, cx| this.artex_decide(yes, place, window, cx)));
        let foot = foot()
            .flex_wrap()
            .justify_end()
            .children(wrong(why))
            .child(answer("artex-no", "Refuse", false, false, cx))
            .children(always.map(|_| button("artex-always", "Always allow").outline().disabled(busy).on_click(once(cx, move |this, window, cx| this.artex_always(id, window, cx)))))
            .child(answer("artex-place", "Allow the address too", true, true, cx))
            .child(answer("artex-yes", "Allow once", true, false, cx).primary());
        self.modal(640., format!("Artex wants to use {}", q.tool()), if q.risk().is_empty() { String::new() } else { format!("{} risk", super::capital(q.risk())) }, body, foot, cx)
    }

    fn artex_whole(&self, l: &Line, all: Option<&[String; 2]>, cx: &mut Context<Self>) -> AnyElement {
        let came = l.more.as_ref().map(|(text, bad)| (text.clone(), *bad));
        // Without all of it, what the list has is still something.
        let pick = |at: usize, short: &str| all.map(|a| a[at].clone()).filter(|t| !t.is_empty()).unwrap_or_else(|| short.to_string());
        let part = |id: &'static str, name: &'static str, text: String, bad: bool| {
            let (text, more) = first_part(&text, LENGTHY);
            let words = div().p_3().bg(rgb(INSET)).rounded(px(6.)).font_family(MONO).text_size(px(12.)).text_color(rgb(if bad { BAD } else { SOFT })).child(SelectableText::new(id, text.to_string()));
            col().gap_2().child(small().child(name)).child(words).children(rest_of(more).map(|t| small().child(t)))
        };
        let given = part("artex-given", if came.is_some() { "What it did" } else { "What it said" }, pick(0, &l.text), l.bad);
        let came = came.map(|(short, bad)| {
            let text = pick(1, &short);
            part("artex-came", "What came back", if text.is_empty() && all.is_some() { "Nothing.".into() } else { text }, bad)
        });
        let wait = all.is_none().then(|| row().gap_2().child(Spinner::new().small()).child(small().child("Reading the rest…")));
        let body = body("artex-whole").child(given).children(came).children(wait);
        let foot = foot().justify_end().child(self.cancel("Close", cx));
        self.modal(680., self.parts.artex.live.watch.name(&l.who), format!("{}, {}", l.tag, crate::swarm::clock(&l.at)), body, foot, cx)
    }
}
