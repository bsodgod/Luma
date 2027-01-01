//! What the tests found, and the report of a test.

use super::live::{Side, Tab};
use super::site::{Again, Finding, number};
use super::{ID, Open, data, for_chat, words};
use crate::dialog::{body, foot, once, wrong};
use crate::look::*;
use crate::{Luma, Page};
use gpui_kit::component::Disableable as _;
use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::Sizable as _;
use gpui_kit::prelude::*;
use gpui_kit::*;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::time::{Duration, Instant};

const COLUMNS: [Column; 3] = [(0., 64.), (1., 170.), (0., 104.)];
/// How often what is on screen is read again, while something is under way and else.
const SOON: Duration = Duration::from_secs(5);
const LATER: Duration = Duration::from_secs(30);
/// So much of a report goes into a message.
const FITS: usize = 60_000;

/// What the person can say about a finding, as Artex calls it.
const MARKS: [(&str, &str); 5] = [("pending", "To check"), ("confirmed", "Confirmed"), ("fixed", "Fixed"), ("false_positive", "Not a flaw"), ("risk_accepted", "I accept the risk")];

pub struct Book {
    pub find: Entity<InputState>,
    picked: Option<String>,
    /// Those that were opened, with all of their text, and how they did in later tests.
    whole: HashMap<String, (Finding, Vec<Again>)>,
    /// Older ones than the page has at first.
    older: Vec<Finding>,
    /// The findings that something is being done with.
    busy: HashSet<String>,
    /// What was asked for last, and when.
    asked: Option<(String, Instant)>,
    /// The report, and whose it is.
    report: Option<(String, String)>,
    wrong: Option<String>,
    _heard: Subscription,
}

/// What Artex should look into.
pub struct Deeper {
    id: String,
    name: String,
    words: Entity<TextareaState>,
    pub busy: bool,
    wrong: Option<String>,
}

impl Book {
    pub fn new(window: &mut Window, cx: &mut Context<Luma>) -> Self {
        let find = cx.new(|cx| InputState::new(window, cx).placeholder("Search findings…"));
        let _heard = cx.subscribe(&find, |_, _, event: &InputEvent, cx| if matches!(event, InputEvent::Change) { cx.notify() });
        Self { find, picked: None, whole: HashMap::new(), older: vec![], busy: HashSet::new(), asked: None, report: None, wrong: None, _heard }
    }

    pub fn leave(&mut self) {
        (self.picked, self.asked, self.report, self.wrong) = (None, None, None, None);
        self.whole.clear();
        self.older.clear();
        self.busy.clear();
    }
}

/// The worst first, and those that are none last.
fn worst(f: &Finding) -> (bool, usize) {
    (!f.counts(), ["critical", "high", "medium", "low"].iter().position(|s| *s == f.severity).unwrap_or(4))
}

/// A name for the file of a report.
fn file_name(title: &str) -> String {
    let words: String = title.chars().map(|c| if c.is_alphanumeric() { c.to_ascii_lowercase() } else { ' ' }).collect();
    let name = words.split_whitespace().take(8).collect::<Vec<_>>().join("-");
    format!("security-report{}{}.md", if name.is_empty() { "" } else { "-" }, name.chars().take(60).collect::<String>())
}

impl Luma {
    /// The findings on screen, the worst first.
    fn artex_shown(&self, cx: &App) -> Vec<&Finding> {
        let a = &self.parts.artex;
        let mut all: Vec<&Finding> = match a.live.side {
            Side::Findings => {
                let first = a.seen.iter().flat_map(|s| &s.findings.items);
                let there: HashSet<&str> = first.clone().map(|f| f.key()).collect();
                first.chain(a.book.older.iter().filter(|f| !there.contains(f.key()))).collect()
            }
            _ => a.live.watch.findings.iter().collect(),
        };
        let find = a.book.find.read(cx).value().trim().to_lowercase();
        all.retain(|f| find.is_empty() || format!("{} {} {} {}", f.title(), f.at(), f.summary, f.severity).to_lowercase().contains(&find));
        all.sort_by_key(|f| worst(f));
        all
    }

    fn artex_beheld<'a>(&self, all: &[&'a Finding]) -> Option<&'a Finding> {
        let picked = self.parts.artex.book.picked.as_deref();
        all.iter().find(|f| Some(f.key()) == picked).or(all.first()).copied()
    }

    /// Shows a finding beside the others.
    pub(super) fn artex_read(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        let a = &mut self.parts.artex;
        if a.live.side != Side::Findings {
            (a.live.side, a.live.tab) = (Side::Test, Tab::Found);
        }
        a.book.picked = Some(id);
        self.artex_study(window, cx);
        cx.notify();
    }

    pub(super) fn artex_tab(&mut self, tab: Tab, window: &mut Window, cx: &mut Context<Self>) {
        self.parts.artex.live.tab = tab;
        self.artex_study(window, cx);
        self.artex_trace(window, cx);
        cx.notify();
    }

    /// Reads what is on screen of the findings and the report, when it is time.
    pub(super) fn artex_study(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let a = &self.parts.artex;
        let Some(site) = a.site.clone().filter(|_| self.page == Page::More(ID)) else { return };
        let report = a.live.side == Side::Test && a.live.tab == Tab::Report;
        let found = a.live.side == Side::Findings || (a.live.side == Side::Test && a.live.tab == Tab::Found);
        let test = a.live.test.clone().filter(|id| number(id));
        let (what, tests) = if report {
            (test.clone(), a.seen.iter().flat_map(|s| &s.tasks).any(|t| Some(&t.id) == test.as_ref() && t.running()))
        } else if found {
            let id = self.artex_beheld(&self.artex_shown(cx)).map(|f| f.key().to_string()).filter(|id| number(id));
            let tests = id.as_ref().and_then(|id| a.book.whole.get(id)).is_some_and(|w| w.1.iter().any(Again::runs));
            (id, tests)
        } else {
            return;
        };
        let Some(id) = what else { return };
        let key = format!("{}{id}", if report { "report " } else { "" });
        let wait = if tests { SOON } else { LATER };
        if a.book.asked.as_ref().is_some_and(|(was, at)| *was == key && at.elapsed() < wait) {
            return;
        }
        let book = &mut self.parts.artex.book;
        if book.asked.as_ref().is_none_or(|(was, _)| *was != key) {
            book.wrong = None;
        }
        book.asked = Some((key, Instant::now()));
        if report {
            let asked = id.clone();
            return self.artex_ask(move || site.report(&asked), window, cx, move |this, text, _, _| {
                let book = &mut this.parts.artex.book;
                match text {
                    Ok(text) => (book.report, book.wrong) = (Some((id, text)), None),
                    Err(why) => book.wrong = Some(why.words()),
                }
            });
        }
        let asked = id.clone();
        self.artex_ask(move || Ok((site.finding(&asked)?, site.agains(&asked)?)), window, cx, move |this, whole, _, _| {
            let book = &mut this.parts.artex.book;
            match whole {
                Ok(whole) => {
                    book.whole.insert(id, whole);
                    book.wrong = None;
                }
                Err(why) => book.wrong = Some(why.words()),
            }
        });
    }

    /// Does something with a finding and reads it again.
    fn artex_with(&mut self, id: String, act: impl FnOnce(&super::Site, &str) -> super::Told<()> + Send + 'static, done: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        let a = &mut self.parts.artex;
        let Some(site) = a.site.clone().filter(|_| number(&id)) else { return };
        if !a.book.busy.insert(id.clone()) {
            return;
        }
        let what = id.clone();
        self.artex_ask(move || act(&site, &what), window, cx, move |this, said, window, cx| {
            let a = &mut this.parts.artex;
            a.book.busy.remove(&id);
            a.book.asked = None;
            a.live.hurry();
            match said {
                Ok(()) => this.say(done, window, cx),
                Err(why) => this.fail(why.words(), window, cx),
            }
            this.artex_look(window, cx);
            this.artex_study(window, cx);
        });
    }

    fn artex_mark(&mut self, id: String, mark: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        self.artex_with(id, move |site, id| site.mark(id, mark), "Saved.", window, cx);
    }

    /// Has Artex check whether the flaw is still there.
    fn artex_retest(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        if self.artex_can() {
            self.artex_with(id, |site, id| site.again(id), "Artex tests it again.", window, cx);
        }
    }

    fn artex_deeper(&mut self, id: String, name: String, window: &mut Window, cx: &mut Context<Self>) {
        if !self.artex_can() {
            return;
        }
        let words = cx.new(|cx| TextareaState::new(window, cx).default_value("Find out how far this reaches, and what else has the same flaw. Change and delete nothing.").auto_grow(3, 8));
        words.update(cx, |field, cx| field.focus(window, cx));
        self.parts.artex.open = Some(Open::Deeper(Deeper { id, name, words, busy: false, wrong: None }));
        cx.notify();
    }

    fn artex_deepen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let can = self.artex_can();
        let a = &mut self.parts.artex;
        let (Some(site), Some(Open::Deeper(form))) = (a.site.clone().filter(|_| can), &mut a.open) else { return };
        let text = form.words.read(cx).value().trim().to_string();
        if form.busy {
            return;
        }
        if text.is_empty() {
            form.wrong = Some("Write what it should look into.".into());
            return cx.notify();
        }
        (form.busy, form.wrong) = (true, None);
        let id = form.id.clone();
        self.artex_ask(move || site.deepen(&id, &text), window, cx, |this, said, window, cx| {
            let a = &mut this.parts.artex;
            match said {
                Ok(test) => {
                    a.open = None;
                    a.live.tab = Tab::Live;
                    this.say("A worker looks into it.", window, cx);
                    // The test goes on for it, so that is what to see now.
                    if this.parts.artex.seen.iter().flat_map(|s| &s.tasks).any(|t| t.id == test) {
                        this.artex_turn(test, window, cx);
                    }
                }
                Err(why) => {
                    if let Some(Open::Deeper(form)) = &mut a.open {
                        (form.busy, form.wrong) = (false, Some(why.words()));
                    }
                }
            }
            this.artex_look(window, cx);
        });
    }

    fn artex_older_found(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(site) = self.parts.artex.site.clone() else { return };
        let page = 2 + self.parts.artex.book.older.len() / 100;
        self.artex_ask(move || site.found(page), window, cx, move |this, more, window, cx| match more {
            Ok(more) => {
                let older = &mut this.parts.artex.book.older;
                // Two quick clicks ask for the same.
                older.truncate((page - 2) * 100);
                older.extend(more.items);
            }
            Err(why) => this.fail(why.words(), window, cx),
        });
    }

    /// The report on screen and the name of its test.
    fn artex_paper(&self) -> Option<(&str, &str)> {
        let a = &self.parts.artex;
        let (id, text) = a.book.report.as_ref().filter(|(id, _)| Some(id) == a.live.test.as_ref())?;
        Some((a.seen.as_ref()?.tasks.iter().find(|t| t.id == *id)?.title(), text))
    }

    fn artex_save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((name, text)) = self.artex_paper().map(|(name, text)| (file_name(name), text.to_string())) else { return };
        let folder = self.saved.project.clone().unwrap_or_default();
        let picked = cx.prompt_for_new_path(Path::new(&folder), Some(&name));
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(path))) = picked.await else { return };
            let to = path.clone();
            let saved = cx.background_spawn(async move { std::fs::write(&to, text) }).await;
            let _ = this.update_in(cx, |this, window, cx| match saved {
                Ok(()) => {
                    this.say("Saved. Read the report through before you share it.", window, cx);
                    cx.reveal_path(&path);
                }
                Err(why) => this.fail(format!("The report could not be saved: {why}"), window, cx),
            });
        })
        .detach();
    }

    /// Puts a text into the message box of a new chat. The person sends it, or not.
    fn artex_to_chat(&mut self, text: String, window: &mut Window, cx: &mut Context<Self>) {
        self.new_chat(window, cx);
        self.input.update(cx, |input, cx| {
            // What was being written stays.
            let before = input.value().trim_end().to_string();
            input.set_value(if before.is_empty() { text } else { format!("{before}\n\n{text}") }, window, cx);
            input.focus(window, cx);
        });
    }

    fn artex_fix_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((_, text)) = self.artex_paper() else { return };
        let (text, more) = first_part(text, FITS);
        let cut = if more > 0 { "\n\nThe report is longer than this. Save it as a file to have all of it." } else { "" };
        let text = data("Artex wrote this report of a security test of something of mine. Find the causes in this project and suggest fixes, the worst first.", "report", &format!("{text}{cut}"));
        self.artex_to_chat(text, window, cx);
    }

    /// The findings of a test or of all, and beside them the one that is open.
    pub(super) fn artex_found(&self, none: &'static str, cx: &mut Context<Self>) -> AnyElement {
        let a = &self.parts.artex;
        let all = self.artex_shown(cx);
        let open = self.artex_beheld(&all);
        let searched = !a.book.find.read(cx).value().trim().is_empty();
        let rows: Vec<_> = all.iter().map(|f| self.artex_row(f, open.is_some_and(|o| o.key() == f.key()), cx)).collect();
        let left = a.seen.as_ref().filter(|_| a.live.side == Side::Findings).map_or(0, |s| s.findings.total.saturating_sub(s.findings.items.len() + a.book.older.len()));
        let more = (left > 0).then(|| row().gap_2().pt_2().child(small().child(format!("{left} older ones are not in this list."))).child(button("artex-older", "Load more").outline().on_click(once(cx, |this, window, cx| this.artex_older_found(window, cx)))));
        let find = (!all.is_empty() || searched).then(|| div().pb_2().child(Input::new(&a.book.find).bg(rgb(INSET))));
        let list = col().children(find).child(numbers(&COLUMNS, &["Severity", "Finding", "State"], &[], rows, if searched { "No finding has these words." } else { none })).children(more);
        let under = Room::now().page < 860.;
        let list = div().id("artex-found").min_h_0().min_w_0().overflow_y_scroll().p_3().child(list);
        let list = if open.is_none() { list.size_full() } else if under { list.h(relative(0.36)).flex_none().w_full() } else { list.flex_1().h_full() };
        let side = open.map(|f| self.artex_beside(f, cx).map(|d| if under { d.flex_1().min_h_0().w_full().border_t_1() } else { d.w(relative(0.46)).flex_none().h_full().border_l_1() }));
        div().flex().size_full().when(under, |d| d.flex_col()).child(list).children(side).into_any_element()
    }

    fn artex_row(&self, f: &Finding, on: bool, cx: &mut Context<Self>) -> AnyElement {
        let id = f.key().to_string();
        let title = f.title().to_string();
        let at = f.at();
        let more = if at.is_empty() { f.summary.lines().next().unwrap_or_default().to_string() } else { at };
        keyed(line(SharedString::from(format!("artex-found-{id}"))))
            .test_support()
            .role(Role::Button)
            .aria_label(title.clone())
            .cursor_pointer()
            .when(on, |d| d.bg(rgb(HOVER)))
            .child(cell(COLUMNS[0]).text_color(rgb(super::view::grade(&f.severity))).child(super::capital(&f.severity)))
            .child(cell(COLUMNS[1]).child(pair(title, more)))
            .child(cell(COLUMNS[2]).child(f.state()))
            .on_click(cx.listener(move |this, _, window, cx| this.artex_read(id.clone(), window, cx)))
            .into_any_element()
    }

    /// All about one finding.
    fn artex_beside(&self, f: &Finding, cx: &mut Context<Self>) -> Div {
        let a = &self.parts.artex;
        let id = f.key().to_string();
        let whole = a.book.whole.get(&id);
        let (title, severity, state) = (f.title().to_string(), super::capital(&f.severity), f.state());
        let (full, agains) = whole.map_or((f, &[][..]), |(f, agains)| (f, agains));
        let busy = a.book.busy.contains(&id);
        let runs = agains.iter().any(Again::runs);
        let may = self.artex_can() && number(&id) && !busy;
        let at = full.at();
        let part = |name: &'static str, text: &str| (!text.trim().is_empty()).then(|| col().gap(px(5.)).child(small().child(name)).child(words::drawn(&format!("artex-{name}-{id}"), text)));
        let proof = (!full.evidence.trim().is_empty()).then(|| {
            let (text, more) = first_part(full.evidence.trim(), FITS / 4);
            col().gap(px(5.)).child(small().child("Proof")).child(words::drawn(&format!("artex-proof-{id}"), &format!("``````\n{text}\n``````"))).children(rest_of(more).map(|t| small().child(t)))
        });
        let later = agains.iter().take(3).map(|t| {
            let (word, color) = t.said();
            col().gap(px(4.)).child(small().child("Tested again")).child(div().text_size(px(12.5)).font_weight(FontWeight::MEDIUM).text_color(rgb(color)).child(word)).children((!t.summary.is_empty()).then(|| words::drawn(&format!("artex-again-{}", t.id), &t.summary)))
        });
        let later: Vec<_> = later.collect();
        let wait = (whole.is_none() && number(&id)).then(|| match &a.book.wrong {
            Some(why) => small().text_color(rgb(WAIT)).child(why.clone()),
            None => row().gap_2().child(Spinner::new().small()).child(small().child("Reading the report…")),
        });
        let text = col().p(px(14.)).gap_3().children(later).children(part("What it is", &full.summary)).children(proof).children(part("Report", &full.report)).children(wait);

        let chat = full.clone();
        let chat = button("artex-chat", "Fix in a chat").primary().disabled(whole.is_none()).on_click(once(cx, move |this, window, cx| this.artex_to_chat(for_chat(&chat), window, cx)));
        let it = id.clone();
        let again = button("artex-retest", if runs { "Testing…" } else { "Test again" }).outline().disabled(!may || runs).tooltip("Artex checks whether it is still there. It uses the model.").on_click(once(cx, move |this, window, cx| this.artex_retest(it.clone(), window, cx)));
        let (it, name) = (id.clone(), title.clone());
        let deeper = button("artex-deeper", "Dig deeper…").outline().disabled(!may).on_click(once(cx, move |this, window, cx| this.artex_deeper(it.clone(), name.clone(), window, cx)));
        let (view, now) = (cx.entity(), f.mark().to_string());
        let mark = button("artex-mark", "Mark as").ghost().dropdown_caret(true).disabled(busy || !number(&id)).dropdown_menu(move |menu: PopupMenu, _: &mut Window, _: &mut Context<PopupMenu>| {
            MARKS.iter().fold(menu, |menu, (mark, name)| {
                let (view, id) = (view.clone(), id.clone());
                menu.item(PopupMenuItem::new(*name).checked(*mark == now).on_click(move |_, window, cx| view.update(cx, |this, cx| this.artex_mark(id.clone(), mark, window, cx))))
            })
        });
        let head = col().flex_none().px(px(14.)).py_3().gap(px(3.)).border_b_1().border_color(rgb(LINE));
        let head = head.child(row().gap_2().child(div().text_size(px(12.)).font_weight(FontWeight::SEMIBOLD).text_color(rgb(super::view::grade(&f.severity))).child(severity)).child(small().flex_1().child(state)).child(mark)).child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).child(title.clone())).children((!at.is_empty()).then(|| mono().child(at)));
        let foot = row().flex_none().flex_wrap().gap_2().p(px(10.)).border_t_1().border_color(rgb(LINE)).child(chat).child(again).child(deeper);
        // A new id for each, so that each starts at its top.
        let text = div().id(SharedString::from(format!("artex-beside-{}", f.key()))).flex_1().min_h_0().overflow_y_scroll().child(text);
        col().min_w_0().overflow_hidden().bg(rgb(RAIL)).border_color(rgb(LINE)).child(head).child(text).child(foot)
    }

    /// The report of the test on screen.
    pub(super) fn artex_report(&self, runs: bool, cx: &mut Context<Self>) -> AnyElement {
        let paper = self.artex_paper().map(|(_, text)| text);
        let save = button("artex-save", "Save as a file…").outline().disabled(paper.is_none()).on_click(once(cx, |this, window, cx| this.artex_save(window, cx)));
        let fix = button("artex-fix", "Fix all in a chat").primary().disabled(paper.is_none()).on_click(once(cx, |this, window, cx| this.artex_fix_all(window, cx)));
        let about = if runs { "Artex writes it from its findings. It grows while the test runs." } else { "Artex writes it from its findings. Those that you mark as not a flaw are left out." };
        let bar = row().flex_none().flex_wrap().gap_2().px_4().py(px(10.)).border_b_1().border_color(rgb(LINE)).child(small().flex_1().min_w(px(160.)).child(about)).child(save).child(fix);
        let wrong = self.parts.artex.book.wrong.clone().map(|why| small().px_4().pt_2().text_color(rgb(WAIT)).child(why));
        let text = match paper {
            Some(text) => words::drawn("artex-report", text),
            None if wrong.is_some() => div(),
            None => row().gap_2().child(Spinner::new().small()).child(small().child("Asking Artex…")),
        };
        let id = SharedString::from(format!("artex-paper-{}", self.parts.artex.live.test.as_deref().unwrap_or_default()));
        col().size_full().child(bar).children(wrong).child(div().id(id).flex_1().min_h_0().overflow_y_scroll().child(div().max_w(px(760.)).px_4().pt_2().pb_5().child(text))).into_any_element()
    }

    pub(super) fn artex_deeper_form(&self, form: &Deeper, cx: &mut Context<Self>) -> AnyElement {
        let body = body("artex-deeper-form")
            .child(field("What should it look into?", Textarea::new(&form.words).disabled(form.busy).bg(rgb(INSET))))
            .child(small().child("The test that found it goes on with one more worker, within the same addresses. It uses the model."));
        let go = button("artex-deepen", if form.busy { "Starting…" } else { "Start" }).primary().disabled(form.busy).on_click(once(cx, |this, window, cx| this.artex_deepen(window, cx)));
        let foot = foot().flex_wrap().justify_end().children(wrong(form.wrong.clone())).child(self.cancel("Cancel", cx)).child(go);
        self.modal(520., "Dig deeper", form.name.clone(), body, foot, cx)
    }
}

#[cfg(test)]
mod tests {
    use super::{Finding, file_name, worst};
    use serde_json::json;

    #[test]
    fn the_worst_stands_first_and_what_is_none_last() {
        let f = |id: &str, severity: &str, status: &str| serde_json::from_value::<Finding>(json!({ "finding_id": id, "severity": severity, "status": status })).unwrap();
        let mut all = [f("1", "low", "pending"), f("2", "critical", "false_positive"), f("3", "high", "fixed"), f("4", "info", "pending"), f("5", "critical", "confirmed")];
        all.sort_by_key(worst);
        assert_eq!(all.iter().map(|f| f.key()).collect::<Vec<_>>(), ["5", "3", "1", "4", "2"]);
    }

    #[test]
    fn a_report_gets_a_name_that_every_disk_takes() {
        assert_eq!(file_name("Is the shop: \"safe\"?"), "security-report-is-the-shop-safe.md");
        assert_eq!(file_name("../.."), "security-report.md");
    }
}
