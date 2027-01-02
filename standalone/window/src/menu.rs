//! What a right click offers.

use crate::features::ALL;
use crate::look::folder;
use crate::{Page, Luma};
use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};
use gpui_kit::prelude::*;
use gpui_kit::*;

/// What the pointer was on.
#[derive(Clone, PartialEq)]
pub enum Aim {
    Route(String),
    /// A provider, and its profile.
    Account(String, String),
    /// A document in the Vault, by its path.
    Doc(String),
    /// A message in the history.
    Turn(String),
    Graph,
    /// The network of agents, next to everything in it.
    Net,
    Run(String),
    /// A chat in the sidebar.
    Chat(String),
    /// An answer in the chat on screen, by its place.
    Answer(usize),
    Note(String),
    Mcp(String),
    Unit(String),
    /// Highlighted words of the chat, where the pointer was, and what else is there.
    Words(String, Point<Pixels>, Option<Box<Aim>>),
}

/// Remembers what a row is, for the menu a right click on it opens.
pub fn aimed<E: InteractiveElement>(row: E, aim: Aim, cx: &mut Context<Luma>) -> E {
    row.on_mouse_down(MouseButton::Right, cx.listener(move |this, _, _, _| this.aim = Some(aim.clone())))
}

pub struct Rows {
    menu: PopupMenu,
    view: Entity<Luma>,
}

impl Rows {
    pub fn add(self, label: impl Into<SharedString>, act: impl Fn(&mut Luma, &mut Window, &mut Context<Luma>) + 'static) -> Self {
        self.item(PopupMenuItem::new(label), act)
    }

    pub fn danger(self, label: impl Into<SharedString>, act: impl Fn(&mut Luma, &mut Window, &mut Context<Luma>) + 'static) -> Self {
        self.item(PopupMenuItem::new(label).danger(), act)
    }

    pub fn copy(self, label: impl Into<SharedString>, text: String) -> Self {
        self.add(label, move |this, window, cx| this.copy(text.clone(), window, cx))
    }

    fn item(mut self, item: PopupMenuItem, act: impl Fn(&mut Luma, &mut Window, &mut Context<Luma>) + 'static) -> Self {
        let view = self.view.clone();
        self.menu = self.menu.item(item.on_click(move |_, window, cx| view.update(cx, |this, cx| act(this, window, cx))));
        self
    }

    pub fn line(mut self) -> Self {
        self.menu = self.menu.separator();
        self
    }
}

impl Luma {
    /// What features offer for an answer.
    pub fn answer_menu(view: &Entity<Self>, at: usize, menu: PopupMenu, cx: &App) -> PopupMenu {
        view.read(cx).aim_rows(Aim::Answer(at), Rows { menu: menu.min_w(px(180.)), view: view.clone() }, cx).menu
    }

    /// The menu of a row alone, away from the pages.
    pub fn row_menu(view: &Entity<Self>, menu: PopupMenu, cx: &mut App) -> PopupMenu {
        let aim = view.update(cx, |this, _| this.aim.take());
        let rows = Rows { menu: menu.min_w(px(180.)), view: view.clone() };
        match aim {
            Some(aim) => view.read(cx).aim_rows(aim, rows, cx).menu,
            None => rows.menu,
        }
    }

    /// The menu for where the pointer is.
    pub fn menu(view: &Entity<Self>, menu: PopupMenu, cx: &mut App) -> PopupMenu {
        let aim = view.update(cx, |this, _| this.aim.take());
        let rows = Rows { menu: menu.min_w(px(210.)), view: view.clone() };
        let this = view.read(cx);
        let rows = match aim {
            Some(aim) => this.aim_rows(aim, rows, cx).line(),
            // The chat itself, once it is in the list.
            None if this.page == Page::Chat && this.saved.chats.iter().any(|c| c.id == this.current) => this.chat_rows(this.current.clone(), rows).line(),
            None => rows,
        };
        let rows = match this.page {
            Page::Routing => rows.add("New route", |this, window, cx| this.edit_route(None, window, cx)).add(if this.routing.testing { "Hide route tester" } else { "Test prompt routing" }, |this, _, cx| this.toggle_tester(cx)).line(),
            Page::Providers => this.settings_menu(rows).add("Refresh catalog", |this, window, cx| this.read_catalog(window, cx)).line(),
            Page::Vault => this.vault_rows(rows).line(),
            Page::Chat => rows.add("New chat", |this, window, cx| this.new_chat(window, cx)).line(),
            Page::Swarm => this.swarm_menu(rows).line(),
            Page::Notes => this.notes_menu(rows).line(),
            Page::Mcps => this.mcps_menu(rows).line(),
            Page::Usage => this.usage_menu(this.settings_menu(rows)).line(),
            Page::More(id) => match crate::features::sheet(id).and_then(|p| p.menu) {
                Some(more) => more(this, rows).line(),
                None => rows,
            },
            Page::Settings if this.settings.on(crate::settings::Part::Share) => this.share_menu(this.settings_menu(rows)).line(),
            Page::Settings => this.settings_menu(rows).line(),
            Page::Disassembler => this.disasm_menu(rows).line(),
        };
        let rows = rows.add("Refresh", |this, window, cx| this.refresh_asked(window, cx));
        let rows = match this.project() {
            Some(p) => rows.copy(format!("Copy path of {}", folder(&p.display().to_string())), p.display().to_string()),
            None => rows,
        };
        rows.line().add("Restart Luma's core", |this, window, cx| this.start(window, cx)).menu
    }

    fn aim_rows(&self, aim: Aim, rows: Rows, cx: &App) -> Rows {
        match aim {
            Aim::Route(id) => rows.add(format!("Edit route · {id}"), move |this, window, cx| this.edit_route(Some(id.clone()), window, cx)),
            Aim::Doc(path) => self.doc_rows(path, rows),
            Aim::Turn(id) => self.turn_rows(id, rows),
            Aim::Run(id) => self.run_rows(id, rows),
            Aim::Chat(id) => self.chat_rows(id, rows),
            Aim::Answer(at) => ALL.iter().filter_map(|f| f.answer_menu).fold(rows, |rows, more| more(self, at, rows)),
            Aim::Note(id) => self.note_rows(id, rows),
            Aim::Mcp(id) => self.mcp_rows(id, rows),
            Aim::Unit(id) => self.unit_rows(id, rows),
            Aim::Words(words, at, under) => {
                let rows = self.quote_menu(words, at, rows);
                under.into_iter().fold(rows, |rows, aim| self.aim_rows(*aim, rows.line(), cx))
            }
            Aim::Graph => self.graph_rows(rows, cx),
            Aim::Net => self.net_rows(rows, cx),
            Aim::Account(provider, profile) => rows.add("Models", move |this, window, cx| this.show_models(&provider, &profile, window, cx)),
        }
    }
}
