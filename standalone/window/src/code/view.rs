//! What the page Code looks like: the functions at the left, and beside them the code or the uses of something.

use super::names::{self, TINY};
use super::{Open, Place, Row, Text, UseRow, Uses, View, words};
use crate::{CloseDialog, Luma};
use crate::disasm::{bytes, for_ida};
use crate::look::*;
use crate::menu::Rows;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::Input;
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Disableable as _, IconName, Sizable as _};
use gpui_kit::prelude::*;
use gpui_kit::*;
use std::ops::Range;
use std::sync::Arc;

/// How high a line is: of the code, of the functions, and of the uses.
const LOW: f32 = 19.;
const NAME: f32 = 25.;
const USE: f32 = 30.;
/// A page has to be so wide for the questions to stand beside the code.
pub(super) const BESIDE: f32 = 900.;
/// On a page that is not so wide, the functions get this little beside them.
const WIDE: f32 = 1500.;
const NARROW: f32 = 220.;
/// How wide a letter of the code is.
const LETTER: f32 = 7.35;

/// The color of a part of the code.
fn color(kind: &str) -> u32 {
    match kind {
        "k" => 0xb9a6f5,
        "t" => 0x7fc8d8,
        "f" => 0xf2d58a,
        "s" => 0x9bd6a8,
        "n" => 0xf0a98a,
        "d" => 0x9db8f5,
        "c" => 0x85858f,
        "p" => 0x6c6c76,
        _ => 0xdfe2ee,
    }
}

/// 753595 as "753,595".
fn thousands(n: usize) -> String {
    let digits = n.to_string();
    let first = digits.len() % 3;
    digits.char_indices().fold(String::new(), |mut all, (i, c)| {
        if i > 0 && i % 3 == first {
            all.push(',');
        }
        all.push(c);
        all
    })
}

fn times(n: usize, one: &str) -> String {
    format!("{} {one}{}", thousands(n), if n == 1 { "" } else { "s" })
}

impl Luma {
    pub(super) fn code_actions(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let open = self.parts.code.open.as_ref()?;
        let path = open.file.display().to_string();
        let show = button("code-in-ida", "Open in IDA").ghost().on_click(cx.listener(move |this, _, window, cx| this.open_file(&path, window, cx)));
        let close = button("code-close", "Close").on_click(cx.listener(|this, _, window, cx| this.close_code(window, cx)));
        Some(row().gap(px(6.)).children((!Room::now().tight()).then_some(show)).child(close).into_any_element())
    }

    /// What a right click offers, for what the pointer was on.
    pub(super) fn code_menu(&self, rows: Rows) -> Rows {
        let Some(open) = self.parts.code.open.as_ref().filter(|o| o.ready()) else { return rows };
        let Some(ea) = open.pointed.or(open.here()) else { return rows };
        let name = open.called(ea);
        let short = names::short(&name, 40);
        let rows = rows
            .add(format!("Open {short}"), move |this, window, cx| this.jump(ea, window, cx))
            .add(format!("All uses of {short}"), move |this, window, cx| this.visit(Place::Uses(ea), window, cx))
            .copy("Copy its name", name)
            .copy("Copy its place", format!("{}{}", open.program(), open.offset(ea)))
            .copy("Copy its address", format!("0x{ea:X}"));
        let rows = if open.names.around(ea).is_some() {
            rows.add(format!("Ask about {short}"), move |this, window, cx| {
                if this.parts.code.open.as_ref().is_some_and(|o| o.here() != Some(ea)) {
                    this.jump(ea, window, cx);
                }
                this.show_talk(true, window, cx);
            })
        } else {
            rows
        };
        if matches!(open.view, View::Text(_)) { rows.line().add("Copy the whole function", |this, window, cx| this.copy_code(window, cx)) } else { rows }
    }

    pub(super) fn code_page(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(open) = &self.parts.code.open else { return scrolled("code-start", self.code_start(cx)) };
        if !open.ready() {
            return studio().child(waiting(open)).into_any_element();
        }
        let split = split().child(self.code_names(open, cx)).child(reader().child(self.code_bar(open, cx)).child(self.code_body(open, cx)));
        studio()
            .gap(px(8.))
            .on_action(cx.listener(|this, _: &CloseDialog, window, cx| this.code_escape(window, cx)))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| if this.parts.code.open.as_ref().is_some_and(|o| o.keys.is_focused(window)) {
                this.code_key(event, window, cx);
            }))
            .child(self.code_file(open))
            .child(split)
            .into_any_element()
    }

    /// The code, and beside it the questions about it. Where there is no room for both, those are in its place.
    fn code_body(&self, open: &Open, cx: &mut Context<Self>) -> Div {
        let body = div().flex().flex_1().min_h_0();
        let code = |cx: &mut Context<Self>| div().flex_1().min_w_0().h_full().child(self.code_view(open, cx));
        if !self.parts.code.talk.shown {
            return body.child(code(cx));
        }
        let page = Room::now().page;
        if page < BESIDE {
            return body.child(self.talk_view(open, cx).size_full());
        }
        body.child(code(cx)).child(self.talk_view(open, cx).h_full().w(px((page * 0.33).clamp(300., 480.))).border_l_1().border_color(rgb(LINE)))
    }

    /// Picks a program.
    fn code_start(&self, cx: &mut Context<Self>) -> Div {
        let code = &self.parts.code;
        let typed = code.path.read(cx).value().trim().trim_matches('"').to_string();
        let browse = button("code-browse", "Browse…").outline().icon(IconName::Folder).h(px(30.)).on_click(cx.listener(|this, _, window, cx| this.pick_code(window, cx)));
        let go = button("code-read", "Read").primary().h(px(30.)).disabled(typed.is_empty()).on_click(cx.listener(move |this, _, window, cx| this.open_code(&typed, window, cx)));
        let recent = self.saved.recent_binaries.iter().filter(|p| for_ida(p)).enumerate().map(|(i, path)| {
            let (pick, all): (String, SharedString) = (path.clone(), path.clone().into());
            chip(("code-recent", i), folder(path), false).tooltip(move |window, cx| Tooltip::new(all.clone()).build(window, cx)).on_click(cx.listener(move |this, _, window, cx| this.open_code(&pick, window, cx)))
        });
        let recent: Vec<_> = recent.collect();
        let recent = (!recent.is_empty()).then(|| chips().items_center().child(small().pr_1().child("Recent")).children(recent));
        let words = "Search its functions, read the pseudocode, and click from one function to the next. Your own IDA does the work without its window. It needs IDA Pro 9.0 or newer.";
        let safe = "Your file is not changed, and nothing is saved. A database shows what was saved in it last.";
        col()
            .children(code.failed.as_ref().map(|why| div().mb(px(12.)).px(px(14.)).py(px(10.)).rounded(px(8.)).border_1().border_color(rgb(EDGE)).bg(rgb(INSET)).text_color(rgb(WAIT)).child(why.clone())))
            .child(panel().px(px(16.)).py(px(14.)).gap(px(10.)).child(say(words)).child(row().gap_2().child(browse).child(div().flex_1().min_w_0().child(Input::new(&code.path).h(px(30.)).bg(rgb(INSET)).font_family(MONO))).child(go)).children(recent).child(small().child(safe)))
    }

    /// Which program it is.
    fn code_file(&self, open: &Open) -> Div {
        let name = open.file.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let more = format!("{} · {} · read only", bytes(open.size), times(open.names.len(), "function"));
        row().flex_none().gap(px(10.)).child(div().min_w_0().truncate().font_weight(FontWeight::SEMIBOLD).child(name)).child(small().flex_none().child(more))
    }

    /// The functions, under the field that searches them.
    fn code_names(&self, open: &Open, cx: &mut Context<Self>) -> Div {
        let room = Room::now();
        let find = Input::new(&self.parts.code.find).bg(rgb(INSET));
        let choose = |id: usize, label: SharedString, within: Option<Range<u64>>, cx: &mut Context<Self>| {
            let on = open.wanted.within == within;
            chip(("code-part", id), label, on).on_click(cx.listener(move |this, _, window, cx| {
                if let Some(open) = &mut this.parts.code.open {
                    open.wanted.within = within.clone();
                }
                this.search_code(window, cx);
            }))
        };
        let parts = (!open.parts.is_empty() && !room.stacked()).then(|| {
            let all = choose(0, "All".into(), None, cx);
            chips().px(px(10.)).pb(px(8.)).child(all).children(open.parts.iter().enumerate().map(|(i, (name, part))| choose(i + 1, name.clone(), Some(part.clone()), cx)).collect::<Vec<_>>())
        });
        let found = open.shown.len();
        let said = if open.wanted.words.is_empty() { times(found, "function") } else { format!("{} found", thousands(found)) };
        let list = uniform_list("code-names", found, cx.processor(|this, range: Range<usize>, _, cx| match &this.parts.code.open {
            Some(open) => range.filter_map(|i| Some(name_line(open, *open.shown.get(i)? as usize, cx))).collect::<Vec<_>>(),
            None => vec![],
        }));
        let tiny = open.wanted.tiny;
        let hidden = (open.hidden > 0 || tiny).then(|| {
            let words = if tiny { "Tiny functions are shown.".into() } else { format!("{} tiny ones hidden ({TINY} bytes or less, mostly jumps).", thousands(open.hidden)) };
            let turn = button("code-tiny", if tiny { "Hide them" } else { "Show them" }).ghost().on_click(cx.listener(|this, _, window, cx| {
                if let Some(open) = &mut this.parts.code.open {
                    open.wanted.tiny = !open.wanted.tiny;
                }
                this.search_code(window, cx);
            }));
            row().flex_none().gap_1().px(px(10.)).py(px(5.)).border_t_1().border_color(rgb(LINE)).child(small().flex_1().min_w_0().child(words)).child(turn)
        });
        let none = (found == 0).then(|| div().p(px(14.)).text_color(rgb(DIM)).child(if open.wanted.words.is_empty() { "No functions here." } else { "No function has this in its name. Press Enter to look for other names." }));
        let all = col().flex_none().bg(rgb(RAIL)).border_color(rgb(LINE)).child(div().flex_none().p(px(10.)).pb(px(8.)).child(find)).children(parts).child(small().flex_none().px(px(10.)).pb(px(5.)).child(said)).children(none).child(list.track_scroll(&open.list).flex_1().min_h_0().px(px(5.))).children(hidden);
        // The code needs the room more when the questions stand beside it, too.
        let beside = self.parts.code.talk.shown && room.page >= BESIDE && room.page < WIDE;
        if room.stacked() { all.w_full().h(px(190.)).max_h(relative(0.5)).border_b_1() } else { all.w(if beside { px(NARROW) } else { room.side(names_wide(room.page), 240., 200.) }).h_full().border_r_1() }
    }

    /// What is on screen, the way back, and what else there is of it.
    fn code_bar(&self, open: &Open, cx: &mut Context<Self>) -> Div {
        let arrow = |id: &'static str, icon: IconName, tip: &'static str, on: bool| Button::new(id).ghost().small().icon(icon).tooltip(tip).accessibility_label(tip).disabled(!on);
        let back = arrow("code-back", IconName::ArrowLeft, "Back (Esc)", open.at > 0).on_click(cx.listener(|this, _, window, cx| this.step(true, window, cx)));
        let on = arrow("code-on", IconName::ArrowRight, "Forward (Alt+Right)", open.at + 1 < open.past.len()).on_click(cx.listener(|this, _, window, cx| this.step(false, window, cx)));
        let bar = row().flex_none().h(px(42.)).px(px(10.)).gap(px(6.)).border_b_1().border_color(rgb(LINE)).child(back).child(on);
        let asks = self.parts.code.talk.shown;
        // On a narrow page they are in the place of the code, which this brings back.
        let (page, tight) = (Room::now().page, Room::now().tight());
        let covers = asks && page < BESIDE;
        let ask = button("code-ask", if covers { "Back to the code" } else if asks { "Hide questions" } else { "Ask" }).outline().tooltip("Ask a model about what is on screen (Q)").on_click(cx.listener(move |this, _, window, cx| this.show_talk(!asks, window, cx)));
        let (Some(place), Some(ea)) = (open.now(), open.here()) else { return bar.child(div().flex_1()).child(ask) };
        let own = open.names.around(ea);
        let start = own.filter(|_| matches!(place, Place::Code(_))).map_or(ea, |i| open.names.ea(i));
        let name = open.called(start);
        let size = own.filter(|i| open.names.ea(*i) == start).map(|i| format!(" · {} bytes", thousands(open.names.size(i) as usize))).unwrap_or_default();
        let tip: SharedString = name.clone().into();
        let words = col()
            .flex_1()
            .min_w_0()
            .child(div().id("code-name").truncate().font_family(MONO).text_size(px(12.5)).child(name).tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx)))
            .child(small().text_size(px(11.)).truncate().child(format!("{}{}{size}", open.program(), open.offset(start))));
        let bar = bar.child(words);
        if covers {
            return bar.child(ask);
        }
        let bar = match place {
            Place::Code(_) => {
                let uses = button("code-uses", "Uses").outline().tooltip("All places that use it (X)").on_click(cx.listener(move |this, _, window, cx| this.visit(Place::Uses(start), window, cx)));
                let can = open.about.as_ref().is_some_and(|a| a.decompiler);
                let how = |id: &'static str, label: &'static str, asm: bool, cx: &mut Context<Self>| part(id, label, open.asm == asm).on_click(cx.listener(move |this, _, window, cx| if this.parts.code.open.as_ref().is_some_and(|o| o.asm != asm) {
                    this.other_code(window, cx);
                }));
                bar.child(uses).children(can.then(|| segment().child(how("code-c", if tight { "C" } else { "Pseudocode" }, false, cx)).child(how("code-asm", if tight { "Asm" } else { "Assembly" }, true, cx))))
            }
            Place::Uses(_) if own.is_some() => bar.child(button("code-open", "Open it").outline().on_click(cx.listener(move |this, _, window, cx| this.visit(Place::Code(ea), window, cx)))),
            Place::Uses(_) => bar,
        };
        bar.child(ask)
    }

    fn code_view(&self, open: &Open, cx: &mut Context<Self>) -> AnyElement {
        let quiet = |text: String| div().size_full().flex().items_center().justify_center().p(px(24.)).text_center().text_color(rgb(DIM)).child(div().min_w_0().child(text)).into_any_element();
        let shown = match &open.view {
            View::Nothing => quiet("Pick a function at the left. In the code, click a name to go there, press X for its uses and Esc to go back.".into()),
            View::Failed(why) => quiet(why.clone()),
            View::Waits(since) => {
                // Most answers come at once, and words that flash by are no help.
                let long = since.elapsed().as_secs() >= 3;
                row().size_full().justify_center().gap_2().text_color(rgb(DIM)).child(Spinner::new().small()).children(long.then_some("IDA is still working on it. A very large function can take minutes.")).into_any_element()
            }
            View::Text(text) => self.code_text(open, text, cx),
            View::Uses(uses) => self.code_uses(open, uses, cx),
        };
        div().id("code-view").size_full().track_focus(&open.keys).test_support().child(shown).into_any_element()
    }

    fn code_text(&self, open: &Open, text: &Arc<Text>, cx: &mut Context<Self>) -> AnyElement {
        let list = uniform_list("code-text", open.rows.len(), cx.processor(|this, range: Range<usize>, _, cx| match &this.parts.code.open {
            Some(open @ Open { view: View::Text(text), .. }) => range.filter_map(|i| Some(code_line(text, *open.rows.get(i)?, cx))).collect::<Vec<_>>(),
            _ => vec![],
        }));
        let wide = (open.widest as f32 + 4.) * LETTER + 70.;
        let inside = div().h_full().w_full().min_w(px(wide)).child(list.track_scroll(&open.text).size_full());
        let text_area = div().id("code-wide").flex_1().min_h_0().w_full().overflow_x_scroll().restrict_scroll_to_axis().track_scroll(&open.sideways).py(px(6.)).child(inside);
        let why = (!text.why.is_empty()).then(|| div().flex_none().px(px(14.)).py(px(7.)).border_b_1().border_color(rgb(LINE)).text_size(px(12.)).text_color(rgb(WAIT)).child(format!("{} This is its assembly.", text.why)));
        let more = (text.more > 0).then(|| small().flex_none().px(px(14.)).py(px(7.)).border_t_1().border_color(rgb(LINE)).child(format!("{} more lines are not shown.", thousands(text.more))));
        col().size_full().children(why).child(text_area).children(more).into_any_element()
    }

    fn code_uses(&self, open: &Open, uses: &Arc<Uses>, cx: &mut Context<Self>) -> AnyElement {
        let inside = uses.groups.iter().filter(|g| g.ea != 0).count();
        let data = uses.total - uses.code;
        let said = match uses.total {
            0 => "IDA knows no place that uses it.".to_string(),
            n => format!("{} in {}{}", times(n, "use"), times(inside, "function"), if data > 0 { format!(", {} of them not as code", thousands(data)) } else { String::new() }),
        };
        let filter = (uses.groups.len() > 1).then(|| div().w(px(240.)).flex_none().child(Input::new(&self.parts.code.filter).bg(rgb(INSET))));
        let picks = (uses.groups.len() > 12).then(|| words(uses, 8)).unwrap_or_default().into_iter().enumerate().map(|(i, (word, n))| {
            let on = open.word.as_ref() == Some(&word);
            chip(("code-word-pick", i), format!("{word} {n}"), on).on_click(cx.listener(move |this, _, _, cx| {
                if let Some(open) = &mut this.parts.code.open {
                    open.word = if on { None } else { Some(word.clone()) };
                    open.uses.scroll_to_item_strict(0, ScrollStrategy::Top);
                }
                this.sort_uses(cx);
            }))
        });
        let picks: Vec<_> = picks.collect();
        let most = uses.groups.iter().map(|g| g.uses.len()).max().unwrap_or(1);
        let list = uniform_list("code-use-rows", open.use_rows.len(), cx.processor(move |this, range: Range<usize>, _, cx| match &this.parts.code.open {
            Some(open @ Open { view: View::Uses(uses), .. }) => range.filter_map(|i| Some(use_line(open, uses, *open.use_rows.get(i)?, most, cx))).collect::<Vec<_>>(),
            _ => vec![],
        }));
        col()
            .size_full()
            .child(row().flex_none().flex_wrap().justify_between().gap_2().px(px(14.)).py(px(9.)).child(div().text_color(rgb(SOFT)).child(said)).children(filter))
            .children((!picks.is_empty()).then(|| chips().flex_none().px(px(14.)).pb(px(9.)).children(picks)))
            .child(list.track_scroll(&open.uses).flex_1().min_h_0().w_full().border_t_1().border_color(rgb(LINE)))
            .into_any_element()
    }
}

/// The list of functions gets more room on a wide page, for names are long.
fn names_wide(page: f32) -> f32 {
    (page * 0.3).clamp(280., 420.)
}

/// How many letters of a name fit beside its offset.
fn letters(page: f32) -> usize {
    ((names_wide(page) - 95.) / 6.8) as usize
}

fn waiting(open: &Open) -> Div {
    let name = open.file.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let words = if super::seat::database(&open.file) { "A large database takes about half a minute." } else { "IDA takes the program apart first. That can take minutes for a large one, but only this once." };
    col()
        .size_full()
        .items_center()
        .justify_center()
        .gap(px(8.))
        .child(row().gap_2().child(Spinner::new().small()).child(format!("Opening {name}, {} s", open.since.elapsed().as_secs())))
        .child(small().child(words))
}

fn name_line(open: &Open, i: usize, cx: &mut Context<Luma>) -> AnyElement {
    let (ea, name, size) = (open.names.ea(i), open.names.name(i), open.names.size(i));
    let on = open.here().is_some_and(|here| here == ea);
    let place = open.offset(ea);
    let unnamed = name.starts_with("sub_") || name.starts_with("nullsub_");
    let tip: SharedString = format!("{name}\n{place}, {} bytes", thousands(size as usize)).into();
    row()
        .id(("code-fn", i))
        .test_support()
        .aria_label(name.to_string())
        .w_full()
        .h(px(NAME))
        .gap_2()
        .px(px(7.))
        .rounded(px(5.))
        .cursor_pointer()
        .font_family(MONO)
        .text_size(px(11.5))
        .text_color(rgb(if on { TEXT } else if unnamed { DIM } else { SOFT }))
        .when(on, |d| d.bg(rgb(HOVER)))
        .hover(|d| d.bg(rgb(HOVER)))
        .child(div().flex_1().min_w_0().truncate().child(names::short(name, letters(Room::now().page))))
        .child(div().flex_none().text_size(px(10.5)).text_color(rgb(DIM)).child(place.replacen("0x", "", 1)))
        .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
        .on_hover(cx.listener(move |this, over: &bool, _, _| point_at(this, ea, *over)))
        .on_click(cx.listener(move |this, _, window, cx| this.visit(Place::Code(ea), window, cx)))
        .into_any_element()
}

/// Remembers what the pointer is on, for the key X and the menu.
fn point_at(this: &mut Luma, ea: u64, over: bool) {
    if let Some(open) = &mut this.parts.code.open {
        if over {
            open.pointed = Some(ea);
        } else if open.pointed == Some(ea) && this.aim.is_none() {
            open.pointed = None;
        }
    }
}

fn code_line(text: &Text, line: Row, cx: &mut Context<Luma>) -> AnyElement {
    let base = row().w_full().h(px(LOW)).font_family(MONO).text_size(px(12.5)).whitespace_nowrap();
    let fold = |id: &'static str, words: String, act: fn(&mut Open)| {
        let turn = cx.listener(move |this: &mut Luma, _: &ClickEvent, _, cx| {
            if let Some(open) = &mut this.parts.code.open {
                act(open);
                open.fold();
            }
            cx.notify();
        });
        row().w_full().h(px(LOW)).pl(px(62.)).child(choice(div().id(id)).test_support().aria_label(words.clone()).px(px(7.)).rounded(px(4.)).bg(rgb(RAISED)).text_size(px(11.5)).text_color(rgb(DIM)).cursor_pointer().hover(|d| d.text_color(rgb(TEXT))).child(words).on_click(turn)).into_any_element()
    };
    let i = match line {
        Row::Notes => return fold("code-notes", format!("Notes, {}", times(text.notes, "line")), |open| open.notes = !open.notes),
        Row::Vars => return fold("code-vars", times(text.vars.1, "variable"), |open| open.vars = !open.vars),
        Row::Line(i) => i,
    };
    let words = text.lines[i].iter().enumerate().map(|(j, piece)| {
        let word = div().flex_none().text_color(rgb(color(&piece.1))).child(piece.0.clone());
        let ea = piece.2;
        if ea == 0 {
            return word.into_any_element();
        }
        word.id(("code-word", i << 12 | j.min(4095)))
            .test_support()
            .aria_label(piece.0.clone())
            .cursor_pointer()
            .hover(|d| d.underline())
            .on_hover(cx.listener(move |this, over: &bool, _, _| point_at(this, ea, *over)))
            .on_click(cx.listener(move |this, _, window, cx| this.jump(ea, window, cx)))
            .into_any_element()
    });
    let marked = text.at == Some(i);
    base.when(marked, |d| d.bg(rgb(HOVER))).child(div().flex_none().w(px(50.)).mr(px(12.)).text_right().text_color(rgb(0x5f5f69)).child((i + 1).to_string())).children(words).into_any_element()
}

fn use_line(open: &Open, uses: &Uses, line: UseRow, most: usize, cx: &mut Context<Luma>) -> AnyElement {
    let base = |id: usize| row().id(("code-use", id)).test_support().w_full().h(px(USE)).gap(px(8.)).px(px(14.)).border_b_1().border_color(rgb(RAISED)).cursor_pointer().hover(|d| d.bg(rgb(HOVER)));
    match line {
        UseRow::Group(g) => {
            let group = &uses.groups[g];
            let (ea, first, n) = (group.ea, group.uses.first().map_or(0, |u| u.0), group.uses.len());
            let name = if ea == 0 { if group.name.is_empty() { "in no function".into() } else { format!("{}, in no function", group.name) } } else { group.name.clone() };
            let unfolded = open.unfolded.contains(&g);
            let turn = Button::new(("code-unfold", g)).ghost().xsmall().icon(if unfolded { IconName::ChevronDown } else { IconName::ChevronRight }).accessibility_label("Its uses").on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                unfold(this, g, cx);
            }));
            let bar = (!Room::now().stacked()).then(|| div().flex_none().w(px(130.)).child(div().h(px(6.)).rounded_full().bg(rgb(0x8797cf)).w(px((130. * n as f32 / most.max(1) as f32).max(3.)))));
            base(g << 20)
                .aria_label(format!("{name}, {}", times(n, "use")))
                .child(turn)
                .child(div().flex_1().min_w_0().truncate().font_family(MONO).text_size(px(12.)).text_color(rgb(if ea == 0 { DIM } else { TEXT })).child(name))
                .child(div().flex_none().w(px(46.)).text_right().text_size(px(12.)).text_color(rgb(SOFT)).child(thousands(n)))
                .children(bar)
                .on_hover(cx.listener(move |this, over: &bool, _, _| if ea != 0 { point_at(this, ea, *over) }))
                // What is in no function has no code to show.
                .on_click(cx.listener(move |this, _, window, cx| if ea == 0 { unfold(this, g, cx) } else { this.visit(Place::Code(first), window, cx) }))
                .into_any_element()
        }
        UseRow::Use(g, u) => {
            let group = &uses.groups[g];
            let (at, code) = group.uses[u];
            let place = if group.ea == 0 { open.offset(at) } else if at >= group.ea { format!("+0x{:X}", at - group.ea) } else { open.offset(at) };
            let inside = group.ea != 0;
            base(g << 20 | (u + 1).min((1 << 20) - 1))
                .pl(px(50.))
                .aria_label(place.clone())
                .child(div().font_family(MONO).text_size(px(12.)).text_color(rgb(SOFT)).child(place))
                .child(small().child(if code { "" } else { "not as code" }))
                .on_click(cx.listener(move |this, _, window, cx| if inside { this.visit(Place::Code(at), window, cx) }))
                .into_any_element()
        }
    }
}

fn unfold(this: &mut Luma, group: usize, cx: &mut Context<Luma>) {
    if let Some(open) = &mut this.parts.code.open
        && !open.unfolded.remove(&group)
    {
        open.unfolded.insert(group);
    }
    this.sort_uses(cx);
}

#[cfg(test)]
mod tests {
    use super::{thousands, times};

    #[test]
    fn large_numbers_can_be_read() {
        assert_eq!([0, 12, 999, 1000, 753_595, 1_000_000].map(thousands), ["0", "12", "999", "1,000", "753,595", "1,000,000"]);
        assert_eq!([times(1, "use"), times(1408, "use")], ["1 use", "1,408 uses"]);
    }
}
