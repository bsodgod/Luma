//! The palette: pages, actions, chats, what was said in them and Vault documents, found by typing.

use crate::history::{Said, ago};
use crate::keys::{Do, SHORTCUTS, key_of, shown};
use crate::look::*;
use crate::saved::Known;
use crate::{Page, Luma};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::*;
use std::ops::Range;
use std::time::Duration;

/// Lines shown at once; typing finds the rest.
const SHOWN: usize = 60;
/// How long the typing rests before the chats are searched.
const REST: Duration = Duration::from_millis(140);

/// What the palette is about.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Only {
    All,
    Vault,
    Chats,
}

pub struct Palette {
    input: Entity<InputState>,
    /// The line chosen.
    at: usize,
    only: Only,
    scroll: ScrollHandle,
    /// Where the words typed were said.
    said: Vec<Said>,
    seeking: Option<Task<()>>,
    _typing: Subscription,
}

#[derive(Clone)]
enum Pick {
    Do(Do),
    NewDoc,
    NewRoute,
    OpenFolder,
    Restart,
    Quit,
    Chat(Known),
    Said(Said),
    Doc(String),
}

struct Item {
    label: String,
    /// What it is, or its key.
    more: String,
    /// The parts of the label that were looked for.
    marks: Vec<Range<usize>>,
    pick: Pick,
}

/// Every word typed is somewhere in the line.
fn matches(query: &str, line: &str) -> bool {
    let line = line.to_lowercase();
    query.to_lowercase().split_whitespace().all(|word| line.contains(word.trim_end_matches(',')))
}

/// Other words that people look for this with.
fn also(act: Do) -> &'static str {
    match act {
        Do::Go(Page::More("skills")) => "marketplace skills.sh",
        // They have no line of their own in the sidebar.
        Do::Go(Page::More("code" | "findings" | "idalog")) => "Reversing",
        Do::Go(crate::settings::DOORS) => "Settings",
        _ => "",
    }
}

/// What the sidebar calls the page that this opens. Its title can be another one.
fn beside(act: Do) -> &'static str {
    let Do::Go(page) = act else { return "" };
    crate::groups().into_iter().flat_map(|(_, pages)| pages).find(|p| p.0 == page).map_or("", |p| p.1)
}

impl Luma {
    pub(crate) fn open_palette(&mut self, only: Only, window: &mut Window, cx: &mut Context<Self>) {
        let hint = match only {
            Only::All => "Find a page, action, chat, document, or what was said…",
            Only::Vault => "Open a Vault document…",
            Only::Chats => "Find a chat, or what was said in one…",
        };
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(hint));
        input.update(cx, |input, cx| input.focus(window, cx));
        let _typing = cx.subscribe_in(&input, window, |this, _, event: &InputEvent, _, cx| {
            if let (InputEvent::Change, Some(palette)) = (event, &mut this.palette) {
                palette.at = 0;
                palette.scroll.scroll_to_item(0);
                this.seek_said(cx);
                cx.notify();
            }
        });
        self.palette = Some(Palette { input, at: 0, only, scroll: ScrollHandle::new(), said: vec![], seeking: None, _typing });
        cx.notify();
    }

    pub(crate) fn close_palette(&mut self, cx: &mut Context<Self>) {
        self.palette = None;
        cx.notify();
    }

    /// Looks for what is typed in what was said. What was found before stays until then, so that nothing flickers.
    fn seek_said(&mut self, cx: &mut Context<Self>) {
        let Some(palette) = &mut self.palette else { return };
        let query = palette.input.read(cx).value().trim().to_string();
        if palette.only == Only::Vault || query.chars().count() < 2 {
            palette.said.clear();
            palette.seeking = None;
            return;
        }
        palette.seeking = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(REST).await;
            let _ = this.update(cx, |this, cx| {
                this.find_said(&query.clone(), true, cx, move |this, said, cx| {
                    let Some(palette) = this.palette.as_mut().filter(|p| p.input.read(cx).value().trim() == query) else { return };
                    palette.said = said.unwrap_or_default();
                    palette.seeking = None;
                })
            });
        }));
    }

    /// The lines that fit what is typed, and how many more there are.
    fn palette_items(&self, cx: &App) -> (Vec<Item>, usize) {
        let Some(palette) = &self.palette else { return (vec![], 0) };
        let query = palette.input.read(cx).value().trim().to_string();
        let item = |label: &str, more: String, pick: Pick| Item { label: label.to_string(), more, marks: vec![], pick };
        let key = |name: &str| SHORTCUTS.iter().find(|s| s.0 == name).map(|s| shown(key_of(&self.saved.keys, s))).unwrap_or_default();
        let mut items = vec![];
        if palette.only == Only::All {
            items.push(item("Chat", "Page".into(), Pick::Do(Do::Go(Page::Chat))));
            items.extend(SHORTCUTS.iter().filter(|s| matches!(s.3, Do::Go(_))).map(|s| item(s.1, format!("Page   {}", shown(key_of(&self.saved.keys, s))), Pick::Do(s.3))));
            items.extend([
                item("New chat", key("new_chat"), Pick::Do(Do::NewChat)),
                item("Run agent…", key("run_agent"), Pick::Do(Do::RunAgent)),
                item("Search Vault…", key("search_vault"), Pick::Do(Do::SearchVault)),
                item("New Vault document", String::new(), Pick::NewDoc),
                item("New route", String::new(), Pick::NewRoute),
                item("Refresh", key("refresh"), Pick::Do(Do::Refresh)),
                item("Open folder…", String::new(), Pick::OpenFolder),
                item("Restart Luma's core", String::new(), Pick::Restart),
                item("Quit Luma", String::new(), Pick::Quit),
            ]);
            items.extend(SHORTCUTS.iter().filter(|s| matches!(s.3, Do::Run(_))).map(|s| item(s.1, key(s.0), Pick::Do(s.3))));
        }
        if palette.only != Only::Vault {
            // Those of other folders show once something is looked for.
            let here = |c: &Known| Some(&c.project) == self.saved.project.as_ref();
            let chats = self.saved.chats.iter().filter(|c| c.own() && (here(c) || !query.is_empty()) && !c.title.is_empty());
            items.extend(chats.take(if query.is_empty() && palette.only == Only::All { 5 } else { usize::MAX }).map(|c| {
                let more = if here(c) { "Chat".into() } else { format!("Chat in {}", folder(&c.project)) };
                item(&c.title, more, Pick::Chat(c.clone()))
            }));
        }
        // With nothing typed the list is what can be done, unless documents are all it is about.
        if palette.only == Only::Vault || palette.only == Only::All && !query.is_empty() {
            let docs = self.vault_here().or(Some(&self.state.snapshot.vault).filter(|_| self.project().is_none()));
            items.extend(docs.into_iter().flat_map(|v| &v.notes).map(|n| item(if n.title.is_empty() { &n.path } else { &n.title }, n.path.clone(), Pick::Doc(n.path.clone()))));
        }
        items.retain(|i| matches(&query, &match i.pick {
            Pick::Doc(_) => format!("{} {}", i.label, i.more),
            Pick::Do(act) => format!("{} {} {}", i.label, beside(act), also(act)),
            _ => i.label.clone(),
        }));
        let said = palette.said.iter().map(|said| {
            let (label, marks) = said.marked();
            let place = match self.saved.chats.iter().find(|c| c.id == said.chat) {
                Some(c) if Some(&c.project) == self.saved.project.as_ref() => format!("Said in {}", c.title),
                Some(c) => format!("Said in {}, {}", c.title, folder(&c.project)),
                None if !said.place.is_empty() => format!("Said in {}", said.place),
                None => "Said in a chat that is gone".into(),
            };
            Item { label, more: format!("{place} · {}", ago(said.when)), marks, pick: Pick::Said(said.clone()) }
        });
        // Many names do not push out what was said.
        let room = SHOWN - palette.said.len().min(SHOWN);
        let hidden = items.len().saturating_sub(room);
        items.truncate(room);
        items.extend(said);
        (items, hidden)
    }

    /// The keys that steer the palette; the rest is typed into it.
    pub(crate) fn palette_key(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let count = self.palette_items(cx).0.len();
        let Some(palette) = &mut self.palette else { return false };
        match key {
            "up" | "down" if count > 0 => {
                palette.at = (palette.at + if key == "up" { count - 1 } else { 1 }) % count;
                palette.scroll.scroll_to_item(palette.at);
            }
            "enter" => {
                let at = palette.at;
                if let Some(item) = self.palette_items(cx).0.into_iter().nth(at) {
                    self.pick(item.pick, window, cx);
                }
            }
            "escape" => self.close_palette(cx),
            "up" | "down" => {}
            _ => return false,
        }
        cx.notify();
        true
    }

    fn pick(&mut self, pick: Pick, window: &mut Window, cx: &mut Context<Self>) {
        self.close_palette(cx);
        match pick {
            Pick::Do(act) => self.perform(act, window, cx),
            Pick::NewDoc => {
                self.go(Page::Vault, window, cx);
                self.new_doc("", window, cx);
            }
            Pick::NewRoute => {
                self.go(Page::Routing, window, cx);
                self.edit_route(None, window, cx);
            }
            Pick::OpenFolder => self.pick_folder(window, cx),
            Pick::Restart => self.start(window, cx),
            Pick::Quit => self.quit(window, cx),
            Pick::Chat(known) => {
                self.open_anywhere(known, window, cx);
                self.go(Page::Chat, window, cx);
            }
            Pick::Said(said) => self.open_said(said, window, cx),
            Pick::Doc(path) => {
                self.go(Page::Vault, window, cx);
                self.show_doc(path, window, cx);
            }
        }
    }

    pub(crate) fn palette_view(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let palette = self.palette.as_ref()?;
        let (items, more) = self.palette_items(cx);
        let none = items.is_empty().then(|| {
            let empty_vault = palette.only == Only::Vault && self.state.snapshot.vault.notes.is_empty();
            small().p_4().text_center().child(match () {
                _ if empty_vault => "This project's Vault has no documents yet.",
                _ if palette.seeking.is_some() => "Looking through what was said…",
                _ => "Nothing matches.",
            })
        });
        let lines = items.into_iter().enumerate().map(|(i, item)| {
            let pick = item.pick;
            let line = entry(("palette", i), i == palette.at).aria_label(item.label.clone());
            let line = if let Pick::Said(_) = pick {
                let bright = HighlightStyle { color: Some(rgb(TEXT).into()), font_weight: Some(FontWeight::SEMIBOLD), ..Default::default() };
                let text = StyledText::new(item.label).with_highlights(item.marks.into_iter().map(|at| (at, bright)));
                line.child(col().min_w_0().gap(px(2.)).child(div().line_clamp(2).text_color(rgb(SOFT)).child(text)).child(small().truncate().child(item.more)))
            } else {
                line.child(row().gap_3().justify_between().child(div().flex_1().min_w_0().truncate().child(item.label)).child(mono().flex_none().max_w(px(260.)).truncate().child(item.more)))
            };
            line.on_click(cx.listener(move |this, _, window, cx| this.pick(pick.clone(), window, cx)))
        });
        let card = panel()
            .w_full()
            .overflow_hidden()
            .border_color(rgb(EDGE))
            .shadow_xl()
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(div().flex_none().p_2().border_b_1().border_color(rgb(LINE)).child(Input::new(&palette.input).bg(rgb(INSET))))
            .child(col().id("palette-list").flex_1().min_h_0().overflow_y_scroll().track_scroll(&palette.scroll).p_1().gap(px(1.)).children(lines).children(none))
            .children((more > 0).then(|| small().flex_none().px_3().py_1().border_t_1().border_color(rgb(LINE)).child(format!("{more} more; type to narrow the list"))));
        // In a low window the card ends above its edge, so that the last lines stay in sight.
        let card = col().w_full().h_full().max_w(px(580.)).max_h(px(440.)).child(card);
        let scrim = div().id("palette-scrim").absolute().inset_0().flex().justify_center().items_start().px_6().pt(px(72.)).pb_6().bg(rgba(0x00000066)).occlude();
        Some(scrim.on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| this.close_palette(cx))).child(card).into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use super::{also, beside, matches};
    use crate::Page;
    use crate::keys::{Do, SHORTCUTS};

    #[test]
    fn every_word_has_to_be_there() {
        assert!(matches("", "Vault"));
        assert!(matches("notes arch", "Architecture 02-Notes/Arch.md"));
        assert!(!matches("auth token", "Auth notes"));
    }

    #[test]
    fn the_skills_are_found_by_any_of_their_names() {
        let page = SHORTCUTS.iter().find(|s| matches!(s.3, Do::Go(Page::More("skills")))).unwrap();
        let line = format!("{} {}", page.1, also(page.3));
        for query in ["Skills, plugins", "plugins", "marketplace", "skills.sh", "skill"] {
            assert!(matches(query, &line), "{query}");
        }
        assert!(!matches("vault", &line));
    }

    #[test]
    fn a_page_is_found_by_its_name_in_the_sidebar() {
        for (_, pages) in crate::groups() {
            for (page, name, ..) in pages {
                let found = SHORTCUTS.iter().any(|s| matches!(s.3, Do::Go(to) if to == page) && matches(name, &format!("{} {}", s.1, beside(s.3))));
                assert!(found, "{name}");
            }
        }
    }
}
