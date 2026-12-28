//! What of the shelf is on screen: under an answer, on the page, and one thing in the large.

use super::chart::{Size, columns, first_rows};
use super::{ID, Item, Kind, copies, many, paths, show};
use crate::dialog::{body, foot};
use crate::history::{Said, ago};
use crate::look::*;
use crate::{Page, Luma};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::Input;
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::text::TextView;
use gpui_kit::component::{Icon, IconName, Sizable as _};
use gpui_kit::prelude::*;
use gpui_kit::*;
use serde_json::json;
use std::path::{Path, PathBuf};
use std::rc::Rc;

/// How many more the page shows at a time.
pub const STEP: usize = 60;
/// Pictures under an answer, and rows of a table there.
const SHOWN: usize = 8;
/// A table with more cells shows its rows in one line each, so that only those in sight are drawn.
const LONG: usize = 1200;
/// So much of a text file is read to look at it.
const READ: u64 = 300_000;
const PICKS: [(&str, &str); 5] = [("", "All"), ("pictures", "Pictures"), ("tables", "Tables"), ("files", "Files"), ("starred", "Starred")];

/// One thing in the large, and those before and after it.
pub struct Preview {
    items: Vec<Rc<Item>>,
    at: usize,
    /// The numbers of a chart instead of the chart.
    numbers: bool,
    /// What stands in a file, once it is read.
    text: Option<Result<SharedString, SharedString>>,
    /// The same as a table, for one that holds one, and whether these are all of its rows.
    sheet: Option<(Rc<Item>, bool)>,
    /// How many points a picture is wide and high.
    points: Option<(u32, u32)>,
}

impl Preview {
    fn now(&self) -> &Rc<Item> {
        &self.items[self.at]
    }
}

/// Files whose words can be looked at here.
fn readable(name: &str) -> bool {
    matches!(paths::kind(name).as_str(), "md" | "txt" | "csv" | "json")
}

/// A name for a file on the disk. What a model called it may have signs in it that no file can have.
fn file_name(item: &Item) -> String {
    let kind = match item.kind {
        Kind::File => paths::kind(&item.name),
        Kind::Picture => paths::kind(&item.hash),
        _ => "csv".into(),
    };
    let bare = item.name.strip_suffix(&format!(".{kind}")).unwrap_or(&item.name);
    let clean: String = bare.chars().map(|c| if c.is_control() || r#"\/:*?"<>|"#.contains(c) { '-' } else { c }).take(100).collect();
    let clean = clean.trim_matches(['.', ' ', '-']);
    format!("{}.{kind}", if clean.is_empty() { "result" } else { clean })
}

/// The file behind an item, if it is there: the copy of a picture, or the file itself.
fn file_of(item: &Item) -> Option<PathBuf> {
    match item.kind {
        Kind::Picture => copies::copy(&item.hash).filter(|p| p.is_file()),
        Kind::File => paths::find(&item.project, &item.path).map(|f| f.path),
        _ => None,
    }
}

/// The words of a file, and whether these are not all of them.
fn read(item: &Item) -> Result<(String, bool), SharedString> {
    use std::io::Read as _;
    let path = file_of(item).ok_or("This file is no longer there.")?;
    let mut bytes = vec![];
    std::fs::File::open(path).and_then(|f| f.take(READ).read_to_end(&mut bytes)).map_err(|e| format!("It cannot be read: {e}"))?;
    Ok((crate::omp::plain(String::from_utf8_lossy(&bytes).trim_start_matches('\u{FEFF}')), bytes.len() as u64 == READ))
}

/// What goes into a note: all of it, or why that cannot be.
fn note(item: &Item) -> Result<String, SharedString> {
    if item.kind.rows() {
        return Ok(show::markdown(&item.columns, &item.rows));
    }
    let (text, cut) = read(item)?;
    if cut { Err("It is too long for a note.".into()) } else { Ok(text) }
}

/// Writes it where the person said.
fn save(item: &Item, to: &Path) -> Result<(), String> {
    if item.kind.rows() {
        return std::fs::write(to, show::csv(&item.columns, &item.rows, ',')).map_err(|e| e.to_string());
    }
    let from = file_of(item).ok_or("It is no longer there.")?;
    std::fs::copy(from, to).map(|_| ()).map_err(|e| e.to_string())
}

/// A picture that fills its place without losing an edge.
fn whole(path: Option<PathBuf>) -> AnyElement {
    match path {
        Some(path) => img(path).size_full().rounded(px(7.)).object_fit(ObjectFit::ScaleDown).with_fallback(|| small().p_3().child("This picture is no longer there.").into_any_element()).into_any_element(),
        None => small().p_3().child("This picture is no longer there.").into_any_element(),
    }
}

impl Luma {
    /// Gets something of the file behind an item, where that holds nobody up, and goes on with it.
    fn shelf_fetch<T: Send + 'static>(&self, item: &Rc<Item>, get: fn(PathBuf) -> Option<T>, window: &mut Window, cx: &mut Context<Self>, then: impl FnOnce(&mut Self, T, &mut Window, &mut Context<Self>) + 'static) {
        let own = (**item).clone();
        cx.spawn_in(window, async move |this, cx| {
            let gone = format!("{} is no longer there.", own.name);
            let got = cx.background_spawn(async move { file_of(&own).and_then(get) }).await;
            let _ = this.update_in(cx, |this, window, cx| match got {
                Some(got) => then(this, got, window, cx),
                None => this.fail(gone, window, cx),
            });
        })
        .detach();
    }

    /// Only the first rows of a long table come with a list. Nobody may take those for all.
    fn shelf_whole(&self, item: &Item, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let whole = !item.kind.rows() || item.rows.len() >= item.total;
        if !whole {
            self.fail("The rest of this table is not here yet. Try again in a moment.".into(), window, cx);
        }
        whole
    }

    /// Changes something of the shelf wherever it is on screen.
    fn shelf_each(&mut self, id: u64, change: impl Fn(&mut Item)) {
        let s = &mut self.parts.shelf;
        let open = s.open.iter_mut().flat_map(|o| &mut o.items);
        s.chats.values_mut().flatten().chain(&mut s.listed.items).chain(open).filter(|i| i.id == id).for_each(|i| change(Rc::make_mut(i)));
    }

    /// Under an answer: its pictures, tables and charts. Its files are links in its words.
    pub fn shelf_under(&self, i: usize, cx: &mut Context<Self>) -> Option<AnyElement> {
        let chat = self.chat()?;
        let all: Vec<Rc<Item>> = self.shelf_items(chat, chat.messages.get(i)?).filter(|i| i.kind != Kind::File).cloned().collect();
        if all.is_empty() {
            return None;
        }
        let pictures: Vec<usize> = (0..all.len()).filter(|n| all[*n].kind == Kind::Picture).collect();
        let more = pictures.len().saturating_sub(SHOWN);
        // With more than fit, the last place says how many are left.
        let seen = if more > 0 { SHOWN - 1 } else { pictures.len() };
        let thumbs: Vec<_> = pictures[..seen].iter().map(|n| self.shelf_thumb(&all, *n, None, cx)).collect();
        let rest = (more > 0).then(|| self.shelf_thumb(&all, pictures[seen], Some(more + 1), cx));
        let thumbs = (!pictures.is_empty()).then(|| row().flex_wrap().gap_2().image_cache(retain_all(("shelf-thumbs", i))).children(thumbs).children(rest));
        let blocks: Vec<_> = (0..all.len()).filter(|n| all[*n].kind.rows()).map(|n| self.shelf_block(&all, n, cx)).collect();
        Some(col().w_full().pt_3().gap_3().children(thumbs).children(blocks).into_any_element())
    }

    /// A small picture. `more` is how many are behind it.
    fn shelf_thumb(&self, all: &[Rc<Item>], n: usize, more: Option<usize>, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (item, all) = (&all[n], all.to_vec());
        let picture = more.is_none().then(|| whole(copies::small(&item.hash)));
        keyed(div().id(SharedString::from(format!("thumb-{}-{n}", item.call))).test_support())
            .aria_label(more.map_or_else(|| format!("Picture {}", item.name), |m| format!("{m} more pictures")))
            .flex_none()
            .w(px(160.))
            .h(px(90.))
            .rounded(px(8.))
            .overflow_hidden()
            .border_1()
            .border_color(rgb(LINE))
            .bg(rgb(INSET))
            .cursor_pointer()
            .hover(|d| d.border_color(rgb(EDGE)))
            .children(picture)
            .children(more.map(|m| div().size_full().flex().items_center().justify_center().text_color(rgb(SOFT)).child(format!("{m} more"))))
            .on_click(cx.listener(move |this, _, window, cx| this.shelf_look_at(all.clone(), n, window, cx)))
    }

    /// A table or a chart in an answer.
    fn shelf_block(&self, all: &[Rc<Item>], n: usize, cx: &mut Context<Self>) -> Div {
        let (item, all) = (all[n].clone(), all.to_vec());
        let key: SharedString = item.call.clone().into();
        let open = |id: String, all: Vec<Rc<Item>>, cx: &mut Context<Self>| Button::new(SharedString::from(id)).ghost().small().on_click(cx.listener(move |this, _, window, cx| this.shelf_look_at(all.clone(), n, window, cx)));
        let larger = open(format!("larger-{key}"), all.clone(), cx).icon(IconName::Maximize).tooltip("Open").accessibility_label(format!("Open {}", item.name));
        let head = row().gap_2().child(div().flex_1().min_w_0().line_clamp(2).text_ellipsis().font_weight(FontWeight::MEDIUM).child(item.name.clone())).child(larger);
        let (most, left) = (if item.kind == Kind::Bars { 15 } else { SHOWN }, item.total.max(item.rows.len()));
        let rest = (item.kind != Kind::Line && left > most).then(|| row().child(open(format!("all-{key}"), all, cx).label(format!("Show all {}", many(left, "row")))));
        let wide = (if self.beside_wide() > 0. { self.beside_wide() } else { Room::now().page }).min(crate::chat::WIDTH.into()) - 100.;
        let drawn = if item.kind == Kind::Table { first_rows(&item, &key, SHOWN) } else { self.chart(&item, &key, Size::Answer, wide, cx) };
        let narrow = (item.kind == Kind::Table).then(|| room_for(&item));
        // A table has its own frame.
        let framed = |d: Div| d.px(px(14.)).pt(px(8.)).pb(px(14.)).rounded(px(8.)).border_1().border_color(rgb(LINE));
        col().w_full().when_some(narrow, |d, wide| d.max_w(px(wide))).gap_1().when(item.kind != Kind::Table, framed).child(head).child(drawn).children(rest)
    }

    /// Opens something in the large.
    fn shelf_look_at(&mut self, items: Vec<Rc<Item>>, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.parts.shelf.open = Some(Preview { items, at, numbers: false, text: None, sheet: None, points: None });
        self.parts.shelf.over = None;
        window.focus(&self.focus, cx);
        self.shelf_fill(cx);
        cx.notify();
    }

    /// The arrow keys go through the things while one is open.
    pub fn shelf_key(&mut self, key: &Keystroke, cx: &mut Context<Self>) {
        if self.parts.shelf.open.is_some() && !key.modifiers.modified() && matches!(key.key.as_str(), "left" | "right") {
            self.shelf_turn(key.key == "right", cx);
        }
    }

    fn shelf_turn(&mut self, on: bool, cx: &mut Context<Self>) {
        let Some(open) = &mut self.parts.shelf.open else { return };
        let n = open.items.len();
        if n < 2 {
            return;
        }
        open.at = if on { open.at + 1 } else { open.at + n - 1 } % n;
        (open.text, open.sheet, open.points, open.numbers) = (None, None, None, false);
        self.parts.shelf.over = None;
        self.shelf_fill(cx);
        cx.notify();
    }

    /// Gets what is not in the list: the rest of a long table, or the words of a file.
    fn shelf_fill(&mut self, cx: &mut Context<Self>) {
        let Some(item) = self.parts.shelf.open.as_ref().map(|o| o.now().clone()) else { return };
        if item.kind.rows() && item.rows.len() < item.total {
            self.shelf_ask(json!({ "op": "shelf_read", "item": item.id }), cx, |this, whole, _| {
                let Ok(whole) = serde_json::from_value::<Item>(whole) else { return };
                let same = this.parts.shelf.open.iter_mut().flat_map(|o| &mut o.items).find(|i| i.id == whole.id);
                if let Some(same) = same {
                    *same = Rc::new(whole);
                }
            });
        } else if let (Kind::Picture, Some(open)) = (item.kind, &mut self.parts.shelf.open) {
            open.points = copies::points(&item.hash);
        } else if item.kind == Kind::File && readable(&item.name) {
            cx.spawn(async move |this, cx| {
                let own = (*item).clone();
                let (text, sheet) = cx.background_spawn(async move {
                    let text = read(&own);
                    let sheet = text.as_ref().ok().filter(|_| paths::kind(&own.name) == "csv").and_then(|(text, cut)| show::from_csv(text, *cut));
                    (text.map(|(text, cut)| if cut { text + "\n\n[The rest is not shown here.]" } else { text }.into()), sheet)
                }).await;
                let _ = this.update(cx, |this, cx| {
                    if let Some(open) = this.parts.shelf.open.as_mut().filter(|o| (o.now().id, &o.now().path) == (item.id, &item.path)) {
                        open.text = Some(text);
                        open.sheet = sheet.map(|(columns, rows, whole)| (Rc::new(Item { kind: Kind::Table, columns, rows, ..Default::default() }), whole));
                        cx.notify();
                    }
                });
            })
            .detach();
        }
    }

    pub(super) fn shelf_preview(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let open = self.parts.shelf.open.as_ref()?;
        let (item, room, n) = (open.now(), Room::now(), open.items.len());
        let wide = (room.window - if room.tight() { 20. } else { 48. }).min(900.) - 38.;
        let high = px((room.high - 260.).clamp(120., 900.));
        let key: SharedString = format!("open-{}-{}", item.id, item.call).into();
        let inside = match item.kind {
            Kind::Picture => div().w_full().h(open.points.map_or(high, |(w, h)| high.min(px(h as f32 * (wide / w as f32).min(1.))))).rounded(px(8.)).overflow_hidden().bg(rgb(INSET)).child(whole(copies::copy(&item.hash))).into_any_element(),
            Kind::Bars | Kind::Line if !open.numbers => self.chart(item, &key, Size::Whole, wide, cx).into_any_element(),
            Kind::File => self.shelf_words_of(open, high, cx),
            _ => all_rows(item, &key, high),
        };
        let switch = item.kind.chart().then(|| {
            let one = |id: &'static str, label: &'static str, numbers: bool| {
                keyed(part(id, label, open.numbers == numbers)).on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(open) = &mut this.parts.shelf.open {
                        open.numbers = numbers;
                        cx.notify();
                    }
                }))
            };
            row().flex_none().child(segment().child(one("shelf-chart", "Chart", false)).child(one("shelf-numbers", "Numbers", true)))
        });
        let turn = |id: &'static str, icon: IconName, label: &'static str, on: bool| Button::new(id).ghost().small().icon(icon).tooltip(label).accessibility_label(label).on_click(cx.listener(move |this, _, _, cx| this.shelf_turn(on, cx)));
        let turns = (n > 1).then(|| row().flex_none().gap_1().child(turn("shelf-back", IconName::ArrowLeft, "The one before", false)).child(small().child(format!("{} of {n}", open.at + 1))).child(turn("shelf-on", IconName::ArrowRight, "The next one", true)));
        let (id, star) = (item.id, item.star);
        let label = if star { "Take the star away" } else { "Give it a star, so that it stays" };
        let star = Button::new("shelf-star").ghost().small().icon(sign(star)).tooltip(label).accessibility_label(label).on_click(cx.listener(move |this, _, _, cx| this.shelf_mark(id, !star, cx)));
        let to_chat = button("shelf-chat", "To the chat").ghost().on_click(cx.listener(move |this, _, window, cx| this.shelf_go(id, window, cx)));
        let own = item.clone();
        let put = matches!(item.kind, Kind::Picture | Kind::File).then(|| button("shelf-put", "Put into the box").outline().on_click(cx.listener(move |this, _, window, cx| this.shelf_put(&own, window, cx))));
        let own = item.clone();
        let opens = !item.path.is_empty();
        let shows = opens && !paths::may_open(&item.path);
        let main = button("shelf-main", if !opens { "Save as…" } else if shows { "Show in Explorer" } else { "Open" }).primary().on_click(cx.listener(move |this, _, window, cx| {
            if opens { this.shelf_open(own.project.clone(), own.path.clone(), false, window, cx) } else { this.shelf_save_as(own.clone(), window, cx) }
        }));
        // On its page it has the way to the chat, which is where one is under an answer.
        let saved = item.id > 0;
        let foot = foot()
            .flex_wrap()
            .gap_y_2()
            .children(saved.then_some(star))
            .children((saved && self.page != Page::Chat).then_some(to_chat))
            .children(turns)
            .child(div().flex_1())
            .child(self.shelf_more(item, opens && !shows, cx))
            .children(put)
            .child(main);
        let about = [folder(&item.project), item.model.rsplit('/').next().unwrap_or_default().to_string(), if item.ts > 0 { ago(item.ts) } else { String::new() }];
        let about = about.into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" · ");
        let content = body("shelf-open").children(switch).child(div().w_full().image_cache(retain_all("shelf-full")).child(inside));
        Some(self.modal(900., item.name.clone(), about, content, foot, cx))
    }

    /// The words of a file, or what there is to say if it has none to look at here.
    fn shelf_words_of(&self, open: &Preview, high: Pixels, cx: &Context<Self>) -> AnyElement {
        let item = open.now();
        let kind = paths::kind(&item.name);
        if let Some((sheet, whole)) = &open.sheet {
            let rest = (!whole).then(|| small().child(format!("These are the first {}. The file has more.", many(sheet.rows.len(), "row"))));
            return col().gap_2().child(all_rows(sheet, &"shelf-sheet".into(), high)).children(rest).into_any_element();
        }
        match &open.text {
            Some(Ok(text)) if kind == "md" => {
                let (long, words) = (text.len() > LENGTHY, TextView::markdown(SharedString::from(format!("shelf-text-{}", item.id)), text.clone()).selectable(true).on_link_click(Self::links(cx)));
                div().w_full().when(long, |d| d.h(high)).child(words.scrollable(long)).into_any_element()
            }
            Some(Ok(text)) => {
                let (start, more) = first_part(text, LENGTHY);
                col().gap_2().child(mono().text_color(rgb(SOFT)).child(start.to_string())).children(rest_of(more).map(|rest| small().child(rest))).into_any_element()
            }
            Some(Err(why)) => say(why.clone()).into_any_element(),
            None if readable(&item.name) => row().py_6().justify_center().child(Spinner::new().small()).into_any_element(),
            None => col().items_center().py_6().gap_2().child(div().font_family(SIGN).text_size(px(30.)).text_color(rgb(SOFT)).child(format!(".{kind}"))).child(say(item.path.clone())).child(small().child(megabytes(item.size))).into_any_element(),
        }
    }

    fn shelf_more(&self, item: &Rc<Item>, explorer: bool, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (item, view) = (item.clone(), cx.entity());
        let named = !item.path.is_empty();
        let vault = !self.state.snapshot.vault.active_project.is_empty() && (item.kind.rows() || matches!(paths::kind(&item.name).as_str(), "md" | "txt"));
        Button::new("shelf-more").ghost().small().icon(IconName::Ellipsis).tooltip("More").accessibility_label("More for this").dropdown_menu(move |menu: PopupMenu, _: &mut Window, _: &mut Context<PopupMenu>| {
            let line = |menu: PopupMenu, label: &str, act: fn(&mut Self, &Rc<Item>, &mut Window, &mut Context<Self>), danger: bool| {
                let (view, item) = (view.clone(), item.clone());
                let line = PopupMenuItem::new(label.to_string());
                menu.item(if danger { line.danger() } else { line }.on_click(move |_, window, cx| view.update(cx, |this, cx| act(this, &item, window, cx))))
            };
            let mut menu = menu.min_w(px(180.));
            // One that has no file has this as its button.
            if named {
                menu = line(menu, "Save as…", |this, item, window, cx| this.shelf_save_as(item.clone(), window, cx), false);
            }
            menu = line(menu, match item.kind { Kind::Picture => "Copy the picture", Kind::File => "Copy the path", _ => "Copy the table" }, |this, item, window, cx| this.shelf_copy(item, window, cx), false);
            if explorer {
                menu = line(menu, "Show in Explorer", |this, item, window, cx| this.shelf_open(item.project.clone(), item.path.clone(), true, window, cx), false);
            }
            if vault {
                menu = line(menu, "Save to Vault", |this, item, window, cx| this.shelf_to_vault(item.clone(), window, cx), false);
            }
            if item.id == 0 {
                return menu;
            }
            line(menu.separator(), if named { "Remove from shelf, the file stays" } else { "Remove from shelf" }, |this, item, _, cx| this.shelf_remove(item, cx), true)
        })
    }

    pub(super) fn shelf_mark(&mut self, id: u64, on: bool, cx: &mut Context<Self>) {
        self.shelf_each(id, |i| i.star = on);
        self.shelf_ask(json!({ "op": "shelf_star", "item": id, "on": on }), cx, |this, _, cx| if this.page == super::PAGE { this.shelf_list(cx) });
        cx.notify();
    }

    fn shelf_remove(&mut self, item: &Rc<Item>, cx: &mut Context<Self>) {
        let id = item.id;
        let act = move |this: &mut Self, _: &mut Window, cx: &mut Context<Self>| {
            this.shelf_grew(cx);
            this.parts.shelf.chats.values_mut().for_each(|all| all.retain(|i| i.id != id));
            this.parts.shelf.open = None;
            this.shelf_ask(json!({ "op": "shelf_drop", "item": id }), cx, |this, _, cx| this.shelf_list(cx));
        };
        let about = if item.path.is_empty() { "It has no file of its own, so it is gone then." } else { "It goes from here and from its answer. The file itself stays where it is." };
        self.confirm("Remove from shelf?", about, "Remove", act, cx);
    }

    /// Goes to the answer it came with, or to the history if its chat is gone.
    fn shelf_go(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(answer) = self.history.ask(json!({ "op": "shelf_place", "item": id })) else { return };
        cx.spawn_in(window, async move |this, cx| {
            let said = answer.await.ok().and_then(|mut a| serde_json::from_value::<Option<Said>>(a["data"].take()).ok()).flatten();
            let _ = this.update_in(cx, |this, window, cx| {
                this.parts.shelf.open = None;
                match said {
                    Some(said) => this.open_said(said, window, cx),
                    None => this.say("The message was removed from the history.", window, cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Puts it into the message that is being written: a picture as it is, any other file by its path.
    fn shelf_put(&mut self, item: &Rc<Item>, window: &mut Window, cx: &mut Context<Self>) {
        self.shelf_fetch(item, Some, window, cx, |this, file, window, cx| {
            this.parts.shelf.open = None;
            if !this.beside() {
                this.go(Page::Chat, window, cx);
            }
            this.add_files(&[file], window, cx);
        });
    }

    fn shelf_copy(&mut self, item: &Rc<Item>, window: &mut Window, cx: &mut Context<Self>) {
        match item.kind {
            Kind::Picture => {
                let get = |path| {
                    let bytes = std::fs::read(path).ok()?;
                    let format = ImageFormat::from_mime_type(image::guess_format(&bytes).ok()?.to_mime_type())?;
                    Some(Image::from_bytes(format, bytes))
                };
                self.shelf_fetch(item, get, window, cx, |this, picture, window, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_image(&picture));
                    this.say("Copied", window, cx);
                });
            }
            Kind::File => self.shelf_fetch(item, Some, window, cx, |this, path, window, cx| this.copy(path.display().to_string(), window, cx)),
            _ if self.shelf_whole(item, window, cx) => self.copy(show::csv(&item.columns, &item.rows, '\t'), window, cx),
            _ => {}
        }
    }

    fn shelf_save_as(&mut self, item: Rc<Item>, window: &mut Window, cx: &mut Context<Self>) {
        if !self.shelf_whole(&item, window, cx) {
            return;
        }
        let picked = cx.prompt_for_new_path(Path::new(&item.project), Some(&file_name(&item)));
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(path))) = picked.await else { return };
            let (own, to) = ((*item).clone(), path.clone());
            let done = cx.background_spawn(async move { save(&own, &to) }).await;
            let _ = this.update_in(cx, |this, window, cx| match done {
                Ok(()) => this.say(format!("Saved as {}", folder(&path.display().to_string())), window, cx),
                Err(why) => this.fail(format!("It could not be saved: {why}"), window, cx),
            });
        })
        .detach();
    }

    /// Writes a table, or the words of a file, into the Vault of the folder in use.
    fn shelf_to_vault(&mut self, item: Rc<Item>, window: &mut Window, cx: &mut Context<Self>) {
        if !self.shelf_whole(&item, window, cx) {
            return;
        }
        let vault = match self.vault_id() {
            Ok(vault) => vault,
            Err(why) => return self.fail(why, window, cx),
        };
        cx.spawn_in(window, async move |this, cx| {
            let own = (*item).clone();
            let text = cx.background_spawn(async move { note(&own) }).await;
            let _ = this.update_in(cx, |this, window, cx| {
                let text = match text {
                    Ok(text) => text,
                    Err(why) => return this.fail(why.to_string(), window, cx),
                };
                let name = file_name(&item);
                let title = name.rsplit_once('.').map_or(name.as_str(), |(title, _)| title);
                let head = if text.trim_start().starts_with("# ") { String::new() } else { format!("# {title}\n\n") };
                this.shelf_note(vault, title.into(), format!("{head}{}\n", text.trim_end()), 1, window, cx);
            });
        })
        .detach();
    }

    /// Writes a new note. One whose name is taken gets a number, and the note that is there stays as it is.
    fn shelf_note(&self, vault: String, title: String, text: String, number: usize, window: &mut Window, cx: &mut Context<Self>) {
        let name = if number > 1 { format!("{title} {number}") } else { title.clone() };
        let args = json!({ "project": vault, "path": format!("02-Notes/{name}.md"), "content": text, "overwrite": false });
        self.request(json!({ "tool": "vault_write", "args": args }), window, cx, move |this, answer, window, cx| match answer {
            Ok(_) => {
                this.say(format!("Saved to the Vault of {vault}: {name}"), window, cx);
                this.refresh(window, cx);
            }
            Err(why) if why.starts_with("Note already exists") && number < 50 => this.shelf_note(vault, title, text, number + 1, window, cx),
            Err(why) => this.fail(why, window, cx),
        });
    }

    pub(super) fn shelf_page(&self, cx: &mut Context<Self>) -> AnyElement {
        let s = &self.parts.shelf;
        if let Some(why) = self.history.stopped.clone() {
            return scrolled(ID, empty(why));
        }
        if s.listed.total == 0 {
            return scrolled(ID, empty("Pictures, tables, charts and reports that an answer makes are kept here for 30 days, and those with a star for good. Ask a chat for a chart, a comparison in a table, or a report as a file."));
        }
        let picks = PICKS.map(|(id, name)| {
            keyed(chip(SharedString::from(format!("shelf-{name}")), name, s.pick == id)).on_click(cx.listener(move |this, _, _, cx| {
                (this.parts.shelf.pick, this.parts.shelf.most) = (id, STEP);
                this.shelf_list(cx);
            }))
        });
        let room = Room::now();
        let find = div().when(room.stacked(), |d| d.w_full()).when(!room.stacked(), |d| d.w(px(240.))).child(Input::new(&s.find).bg(rgb(INSET)));
        let top = row().flex_wrap().justify_between().gap_x_3().gap_y_2().pb(px(if room.tight() { 10. } else { 16. })).child(chips().children(picks)).child(find);
        let all: Vec<_> = (0..s.listed.items.len()).map(|n| self.shelf_tile(n, cx)).collect();
        let none = match s.pick {
            _ if !s.find.read(cx).value().trim().is_empty() => "Nothing here matches.",
            "pictures" => "No pictures yet.",
            "tables" => "No tables yet.",
            "files" => "No files yet.",
            _ => "Nothing has a star yet.",
        };
        let none = s.listed.items.is_empty().then(|| small().p_4().text_center().child(none));
        let more = (s.listed.found > s.listed.items.len()).then(|| {
            row().justify_center().pt_4().child(button("shelf-further", format!("Show more of {}", count(s.listed.found as u64))).ghost().on_click(cx.listener(|this, _, _, cx| {
                this.parts.shelf.most += STEP;
                this.shelf_list(cx);
            })))
        });
        scrolled(ID, col().child(top).child(tiles(190., 6, all).image_cache(retain_all("shelf-tiles"))).children(none).children(more))
    }

    /// One thing on the page: a small view of it, its name, and where it is from.
    fn shelf_tile(&self, n: usize, cx: &mut Context<Self>) -> AnyElement {
        let item = &self.parts.shelf.listed.items[n];
        let key: SharedString = format!("tile-{}", item.id).into();
        let view = match item.kind {
            Kind::Picture => img(copies::small(&item.hash).unwrap_or_default()).size_full().rounded_t(px(10.)).object_fit(ObjectFit::Cover).with_fallback(|| div().into_any_element()).into_any_element(),
            Kind::Bars | Kind::Line => div().size_full().p(px(14.)).child(self.chart(item, &key, Size::Tiny, 190., cx)).into_any_element(),
            Kind::Table => {
                let line = |cells: &[String], color: u32| row().w_full().gap_2().text_size(px(11.)).line_height(px(16.)).text_color(rgb(color)).children(cells.iter().take(3).map(|c| div().flex_1().min_w_0().truncate().child(c.clone())));
                col().size_full().px(px(12.)).py(px(11.)).gap(px(5.)).child(line(&item.columns, DIM)).children(item.rows.iter().take(4).map(|r| line(r, SOFT))).into_any_element()
            }
            Kind::File => div().size_full().flex().items_center().justify_center().font_family(SIGN).text_size(px(24.)).text_color(rgb(SOFT)).child(format!(".{}", paths::kind(&item.name))).into_any_element(),
        };
        let about = [folder(&item.project), ago(item.ts)].join(" · ");
        let words = col()
            .px(px(12.))
            .py(px(9.))
            .gap(px(2.))
            .child(row().gap_2().child(div().flex_1().min_w_0().truncate().font_weight(FontWeight::MEDIUM).child(item.name.clone())).children(item.star.then(|| sign(true).text_color(rgb(SOFT)))))
            .child(row().gap_2().child(dot(maker(&item.model))).child(small().min_w_0().truncate().child(about)));
        keyed(col().id(key).test_support())
            .aria_label(format!("{}, {}", item.name, item.kind.word()))
            .min_w_0()
            .rounded(px(10.))
            .overflow_hidden()
            .bg(rgb(RAISED))
            .cursor_pointer()
            .hover(|d| d.bg(rgb(HOVER)))
            .child(div().w_full().h(px(122.)).overflow_hidden().rounded_t(px(10.)).bg(rgb(INSET)).child(view))
            .child(words)
            .on_click(cx.listener(move |this, _, window, cx| {
                let all = this.parts.shelf.listed.items.clone();
                this.shelf_look_at(all, n, window, cx);
            }))
            .into_any_element()
    }
}

fn sign(full: bool) -> Icon {
    Icon::empty().path(if full { "icons/star-fill.svg" } else { "icons/star.svg" }).small()
}

/// "12 KB", "3.4 MB".
pub fn megabytes(bytes: u64) -> String {
    if bytes < 1 << 20 { format!("{} KB", bytes.div_ceil(1024)) } else { format!("{:.1} MB", bytes as f64 / (1 << 20) as f64) }
}

/// How wide a table gets. One with a few short columns would be torn apart by a wide window.
fn room_for(item: &Item) -> f32 {
    let (columns, _) = columns(item);
    (columns.iter().map(|c| c.0).sum::<f32>() * 1.8 + 10. * (columns.len() + 1) as f32).max(320.)
}

fn all_rows(item: &Rc<Item>, key: &SharedString, high: Pixels) -> AnyElement {
    let all = if item.rows.len() * item.columns.len() > LONG { rows(item.clone(), high) } else { first_rows(item, key, LONG).into_any_element() };
    div().w_full().max_w(px(room_for(item))).child(all).into_any_element()
}

/// All rows of a long table, of which only those in sight are drawn.
fn rows(item: Rc<Item>, high: Pixels) -> AnyElement {
    let (columns, right) = columns(&item);
    let head = row().flex_none().gap(px(10.)).px(px(10.)).h(px(30.)).text_size(px(11.)).font_weight(FontWeight::SEMIBOLD).text_color(rgb(DIM)).children(item.columns.iter().enumerate().map(|(c, name)| cell(columns[c]).truncate().when(right.contains(&c), |d| d.text_right()).child(name.clone())));
    let least = narrowest_table(&columns);
    let (own, places) = (item.clone(), columns);
    let draw = move |range: std::ops::Range<usize>, _: &mut Window, _: &mut App| {
        let one = |i: usize| {
            let cells = own.rows[i].iter().enumerate().map(|(c, text)| cell(places[c]).truncate().when(right.contains(&c), |d| d.text_right()).child(text.clone()));
            line(("shelf-row", i)).w_full().h(px(30.)).py_0().text_size(px(12.5)).children(cells)
        };
        range.map(one).collect::<Vec<_>>()
    };
    let list = uniform_list("shelf-rows", item.rows.len(), draw).flex_1().min_h_0().w_full();
    let wide = div().id("shelf-wide").size_full().overflow_x_scroll().restrict_scroll_to_axis().child(col().h_full().w_full().min_w(px(least)).child(head).child(list));
    panel().flex_none().w_full().h(high).overflow_hidden().child(wide).into_any_element()
}

#[cfg(test)]
mod tests {
    use super::super::paths::tests::Folder;
    use super::super::{Item, Kind};
    use super::{file_name, megabytes, note, read, save};

    #[test]
    fn a_saved_thing_has_the_name_and_the_kind_it_is() {
        let name = |kind, name: &str, hash: &str| file_name(&Item { kind, name: name.into(), hash: hash.into(), ..Default::default() });
        assert_eq!(name(Kind::Picture, "chart.png", "a.png"), "chart.png");
        // What a model calls it does not decide what kind of file it becomes.
        assert_eq!(name(Kind::Picture, "nice.exe", "a.webp"), "nice.exe.webp");
        assert_eq!(name(Kind::Table, "..\\..\\Start: a/b?", ""), "Start- a-b.csv");
        assert_eq!(name(Kind::Bars, " ??? ", ""), "result.csv");
        assert_eq!(name(Kind::File, "plan.md", ""), "plan.md");
        assert_eq!([megabytes(10), megabytes(5 << 20)], ["1 KB", "5.0 MB"]);
    }

    #[test]
    fn a_file_is_read_and_saved_only_from_its_folder() {
        let f = Folder::new("view");
        f.put("work/plan.md");
        let item = |path: &str| Item { project: f.work(), path: path.into(), name: "plan.md".into(), ..Default::default() };
        std::fs::write(f.0.join("work").join("plan.md"), "\u{FEFF}# Plan \u{202E}x").unwrap();
        std::fs::write(f.0.join("secret.md"), "no").unwrap();
        assert_eq!(read(&item("plan.md")).unwrap(), ("# Plan <U+202E>x".into(), false));
        // A note gets all of a file or nothing.
        assert_eq!(note(&item("plan.md")).unwrap(), "# Plan <U+202E>x");
        std::fs::write(f.0.join("work").join("long.md"), "x".repeat(400_000)).unwrap();
        assert!(read(&item("long.md")).unwrap().1 && note(&item("long.md")).unwrap_err().contains("too long"));
        assert!(read(&item("..\\secret.md")).is_err() && read(&item("gone.md")).is_err());
        let to = f.0.join("out.md");
        save(&item("plan.md"), &to).unwrap();
        assert!(std::fs::read_to_string(&to).unwrap().contains("Plan"));
        assert!(save(&item("gone.md"), &to).is_err());
        let table = Item { kind: Kind::Table, columns: vec!["a".into()], rows: vec![vec!["1".into()]], ..Default::default() };
        save(&table, &to).unwrap();
        assert_eq!(std::fs::read_to_string(&to).unwrap(), "\u{FEFF}a\r\n1\r\n");
    }
}
