//! The dialog that says which tools of a server only look, and so run unasked.

use super::Open;
use crate::Luma;
use crate::dialog::{body, foot};
use crate::look::*;
use crate::permits::{Tool, always_asks};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::Disableable as _;
use gpui_kit::prelude::*;
use gpui_kit::*;

pub(super) struct Tools {
    server: String,
    find: Entity<InputState>,
}

/// "2 tools"
fn many(n: usize) -> String {
    format!("{n} tool{}", if n == 1 { "" } else { "s" })
}

impl Luma {
    pub fn open_tools(&mut self, server: String, window: &mut Window, cx: &mut Context<Self>) {
        let find = cx.new(|cx| InputState::new(window, cx).placeholder("Search tools…"));
        find.update(cx, |find, cx| find.focus(window, cx));
        self.mcps.open = Some(Open::Tools(Tools { server, find }));
        cx.notify();
    }

    /// Those that chats have although they are not on this page. OMP also finds the ones of other programs.
    pub(super) fn servers_elsewhere_view(&self, cx: &mut Context<Self>) -> Option<Div> {
        let rows: Vec<_> = self.servers_elsewhere().into_iter().map(|id| {
            let (all, looks, open) = (self.tools_of(id).len(), self.lookers_of(id).len(), id.to_string());
            let act = button(SharedString::from(format!("tools-{id}")), "Tools").outline().accessibility_label(format!("Tools of {id}")).on_click(cx.listener(move |this, _, window, cx| this.open_tools(open.clone(), window, cx)));
            line(SharedString::from(format!("elsewhere-{id}")))
                .child(div().flex_1().min_w_0().child(pair(id.to_string(), format!("{}, {looks} only look", many(all)))))
                .child(act)
                .into_any_element()
        }).collect();
        let list = |rows: Vec<AnyElement>| panel().overflow_hidden().children(rows);
        (!rows.is_empty()).then(|| col().child(section("Also in your chats", small().child("From the settings of OMP or another program"))).child(list(rows)))
    }

    pub(super) fn mcp_tools(&self, tools: &Tools, cx: &mut Context<Self>) -> AnyElement {
        let (server, all, looks) = (&tools.server, self.tools_of(&tools.server), self.lookers_of(&tools.server));
        let title = format!("Tools of {}", self.state.snapshot.mcps.get(server).and_then(|m| m.name.as_deref()).filter(|n| !n.is_empty()).unwrap_or(server));
        let guest = self.is_guest(server);
        let about = if guest { "It came with a plugin, so all of them ask first." } else { "Those that only look run unasked, also in chats that only read and for agents. All others ask first." };
        if all.is_empty() {
            let (id, probing) = (server.clone(), self.tries_mcp(server));
            if guest {
                let none = small().py_4().text_center().child("Luma learns its tools when a chat first uses it.");
                return self.modal(620., title, about, body("tools-body").child(none), foot().justify_end().child(self.cancel("Close", cx)), cx);
            }
            let ask = button("ask-tools", if probing { "Asking…" } else { "Ask the server" }).outline().disabled(probing).on_click(cx.listener(move |this, _, window, cx| this.probe_mcp(id.clone(), window, cx)));
            let none = col().items_center().gap_3().py_4().child(small().child("Luma does not know its tools yet.")).child(ask);
            return self.modal(620., title, about, body("tools-body").child(none), foot().justify_end().child(self.cancel("Close", cx)), cx);
        }
        let sought = tools.find.read(cx).value().trim().to_lowercase();
        let found: Vec<_> = all.iter().filter(|t| t.name.to_lowercase().contains(&sought) || t.about.to_lowercase().contains(&sought)).collect();
        let none = found.is_empty().then(|| small().py_4().text_center().child("None match."));
        let rows: Vec<_> = found.into_iter().map(|t| self.tool_row(server, t, looks.contains(&t.name), cx)).collect();
        // A server's word about itself fills in the choice, but it is the person who makes it.
        let known = self.brought_of(server);
        let says: Vec<_> = all.iter().filter(|t| (t.says || known.contains(&t.name)) && !always_asks(&t.name) && !looks.contains(&t.name)).map(|t| t.name.clone()).collect();
        let set = |id: &'static str, label: String, names: Vec<String>, look: bool, cx: &mut Context<Self>| {
            let server = server.clone();
            button(id, label).outline().on_click(cx.listener(move |this, _, window, cx| this.choose_tools(&server, &names, look, window, cx)))
        };
        let trust = (!says.is_empty() && !guest).then(|| {
            let who = match says.iter().all(|t| known.contains(t)) {
                true if self.far_away(server) => "Their names say",
                true => "Luma knows",
                false => "The server says",
            };
            let words = div().child(small().child(format!("{who} that {} more only {}.", says.len(), if says.len() == 1 { "looks" } else { "look" })));
            labeled(words, set("trust-says", "Let them run".into(), says.clone(), true, cx)).pb_1()
        });
        let far = (self.far_away(server) && !known.is_empty() && looks.is_empty()).then(|| small().pb_1().child("This server is on another computer, so its tools ask until you choose \"Only looks\"."));
        let size: usize = all.iter().map(|t| t.size).sum();
        let cost = if size > 0 && !looks.is_empty() { format!(" · about {} tokens in each request", count(size as u64 / 4)) } else { String::new() };
        let state = small().flex_1().min_w_0().child(format!("{} of {} only look{cost}", looks.len(), all.len()));
        let ask_all = (!looks.is_empty()).then(|| set("ask-all", "All ask first".into(), looks.clone(), false, cx));
        let find = div().flex_none().px(px(18.)).pt_3().child(Input::new(&tools.find).bg(rgb(INSET)));
        let list = body("tools-body").gap_0().py_2().children(far).children(trust).children(none).children(rows);
        let content = col().flex_1().min_h_0().child(find).child(list);
        self.modal(620., title, about, content, foot().flex_wrap().child(state).children(ask_all).child(self.cancel("Close", cx)), cx)
    }

    fn tool_row(&self, server: &str, tool: &Tool, looks: bool, cx: &mut Context<Self>) -> AnyElement {
        let words = col().gap(px(1.)).min_w_0().child(div().truncate().font_family(MONO).text_size(px(12.)).child(crate::omp::plain(&tool.name))).children((!tool.about.is_empty()).then(|| small().line_clamp(2).text_ellipsis().child(tool.about.clone())));
        let choose = |look: bool, label: &'static str, cx: &mut Context<Self>| {
            let (server, name) = (server.to_string(), tool.name.clone());
            keyed(part(SharedString::from(format!("{}-{look}", tool.name)), label, looks == look)).aria_label(format!("{}: {label}", tool.name)).on_click(cx.listener(move |this, _, window, cx| this.choose_tools(&server, std::slice::from_ref(&name), look, window, cx)))
        };
        // It may run code, delete or reach out, so there is nothing to choose.
        let choice = if self.is_guest(server) { small().px_2().child("Asks first").into_any_element() } else if always_asks(&tool.name) { small().px_2().child("Always asks").into_any_element() } else { segment().child(choose(true, "Only looks", cx)).child(choose(false, "Asks first", cx)).into_any_element() };
        labeled(words, choice).py(px(8.)).border_t_1().border_color(rgb(LINE)).into_any_element()
    }
}
