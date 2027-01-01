//! The window's shortcuts: what they are, how a key press finds one, and the list that changes them.

use crate::features;
use crate::look::*;
use crate::palette::Only;
use crate::settings::{Part, opening};
use crate::swarm::Agent;
use crate::{Page, Luma};
use gpui_kit::prelude::*;
use gpui_kit::*;
use std::collections::BTreeMap;
use std::sync::LazyLock;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::VkKeyScanW;

#[derive(Clone, Copy)]
pub(crate) enum Do {
    Go(Page),
    Refresh,
    NewChat,
    Palette,
    RunAgent,
    SearchVault,
    Talk,
    /// What a feature brings.
    Run(features::Act),
}

/// Name in `window.json`, title, key out of the box, and what it does.
type Shortcut = (&'static str, &'static str, &'static str, Do);

const OWN: [Shortcut; 16] = [
    ("swarm", "Agents and swarms", "ctrl-1", Do::Go(Page::Swarm)),
    ("vault", "Vault", "ctrl-2", Do::Go(Page::Vault)),
    ("providers", "Providers", "ctrl-3", Do::Go(Page::Providers)),
    ("routing", "Routing", "ctrl-4", Do::Go(Page::Routing)),
    ("disassembler", "Disassembler", "ctrl-5", Do::Go(Page::Disassembler)),
    ("mcps", "MCP servers", "ctrl-6", Do::Go(Page::Mcps)),
    ("notes", "Notes for every chat", "ctrl-7", Do::Go(Page::Notes)),
    ("usage", "Usage and limits", "ctrl-8", Do::Go(Page::Usage)),
    ("settings", "Settings", "ctrl-9", Do::Go(Page::Settings)),
    ("share", "Share and about", "ctrl-0", Do::Run(|this, window, cx| this.open_settings(Part::Share, window, cx))),
    ("refresh", "Refresh", "ctrl-r", Do::Refresh),
    ("new_chat", "New chat", "ctrl-n", Do::NewChat),
    ("palette", "Find anything", "ctrl-k", Do::Palette),
    ("run_agent", "Run agent…", "alt-shift-q", Do::RunAgent),
    ("search_vault", "Search Vault…", "alt-shift-s", Do::SearchVault),
    ("talk", "Talk instead of typing", "ctrl-shift-d", Do::Talk),
];

/// The window's own, and those of the features.
pub(crate) static SHORTCUTS: LazyLock<Vec<Shortcut>> = LazyLock::new(|| OWN.into_iter().chain(features::shortcuts()).collect());

/// What the keyboard is doing for this window.
pub struct Keys {
    /// The shortcut waiting for its new key.
    recording: Option<&'static str>,
    /// The focus of each line of the list. A button in a line goes away with its click, and the focus goes back to the line.
    lines: Vec<FocusHandle>,
    _heard: Subscription,
}

impl Keys {
    pub fn new(window: &mut Window, cx: &mut Context<Luma>) -> Self {
        let (view, own) = (cx.weak_entity(), window.window_handle());
        // Before anything else sees the key, so that a text field does not act on a shortcut too.
        let _heard = cx.intercept_keystrokes(move |event, window, cx| {
            if window.window_handle() == own && view.update(cx, |this, cx| this.key_pressed(&event.keystroke, window, cx)).unwrap_or(false) {
                cx.stop_propagation();
            }
        });
        let lines = SHORTCUTS.iter().map(|_| cx.focus_handle().tab_index(0).tab_stop(true)).collect();
        Self { recording: None, lines, _heard }
    }

    /// Leaving the list gives up waiting for a key.
    pub fn stop_recording(&mut self) {
        self.recording = None;
    }
}

/// The key a shortcut has now; empty when it has none.
pub fn key_of<'a>(changed: &'a BTreeMap<String, String>, (id, _, default, _): &Shortcut) -> &'a str {
    changed.get(*id).map_or(*default, String::as_str)
}

/// Which other shortcut already has this key.
fn holder(changed: &BTreeMap<String, String>, chord: &str, but: &str) -> Option<&'static str> {
    SHORTCUTS.iter().find(|s| s.0 != but && key_of(changed, s) == chord).map(|s| s.1)
}

/// Why a key cannot be a shortcut.
fn refusal(key: &Keystroke) -> Option<&'static str> {
    let (m, name) = (key.modifiers, key.key.as_str());
    let function = name.strip_prefix('f').and_then(|n| n.parse::<u8>().ok()).is_some();
    if m.platform || m.function || m.alt && name == "f4" {
        Some("Windows keeps that one for itself.")
    } else if !function && name.chars().count() != 1 {
        Some("Windows and text fields need that key.")
    } else if !function && !m.control && !m.alt {
        Some("A shortcut needs Ctrl or Alt, so that typing is not taken.")
    } else if m.control && !m.alt && matches!(name, "a" | "c" | "v" | "x" | "y" | "z") {
        Some("Text fields need Ctrl with A, C, V, X, Y and Z.")
    } else if m.control && m.alt && !m.shift && !function {
        Some("Ctrl+Alt types characters on many keyboards. Add Shift, or leave one of them out.")
    } else {
        None
    }
}

/// The digit on the key that Windows found for a character. On a French keyboard the digits need Shift, and "&" is on the 1.
fn digit_of(scan: i16) -> Option<char> {
    // The upper half says what has to be held for the character.
    u8::try_from(scan).ok().map(char::from).filter(char::is_ascii_digit)
}

/// "ctrl-&" as "ctrl-1", if that is the same key on this keyboard.
fn as_digit(key: &Keystroke, scan: impl Fn(u16) -> i16) -> Option<String> {
    let m = key.modifiers;
    if !(m.control || m.alt) || m.shift || m.platform || m.function {
        return None;
    }
    let mut units = key.key.encode_utf16();
    let (Some(unit), None) = (units.next(), units.next()) else { return None };
    let digit = digit_of(scan(unit))?;
    Some(format!("{}{}{digit}", if m.control { "ctrl-" } else { "" }, if m.alt { "alt-" } else { "" }))
}

/// "ctrl-shift-k" as "Ctrl+Shift+K", and "ctrl-tab" as "Ctrl+Tab".
pub fn shown(chord: &str) -> String {
    let (mut rest, mut out) = (chord, String::new());
    for (part, name) in [("ctrl-", "Ctrl+"), ("alt-", "Alt+"), ("shift-", "Shift+")] {
        if let Some(after) = rest.strip_prefix(part) {
            (rest, out) = (after, out + name);
        }
    }
    let mut name = rest.chars();
    out.extend(name.next().into_iter().flat_map(char::to_uppercase));
    out + name.as_str()
}

impl Luma {
    /// True when the key was a shortcut, or was taken for one being recorded.
    fn key_pressed(&mut self, key: &Keystroke, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let chord = key.unparse(cx.platform_info().os);
        // Whoever went elsewhere, into a field for example, does not mean the shortcut any more.
        let there = |id| SHORTCUTS.iter().zip(&self.keys.lines).any(|(s, line)| s.0 == id && line.contains_focused(window, cx));
        if self.keys.recording.is_some_and(|id| !there(id)) {
            self.keys.recording = None;
            cx.notify();
        }
        if let Some(id) = self.keys.recording {
            if chord == "escape" {
                self.keys.recording = None;
            } else if matches!(chord.as_str(), "tab" | "shift-tab" | "enter" | "space") {
                // None of them can be a shortcut, and they lead to the buttons under the line.
                return false;
            } else if let Some(why) = refusal(key) {
                self.fail(why.into(), window, cx);
            } else if let Some(other) = holder(&self.saved.keys, &chord, id) {
                self.fail(format!("{} already belongs to {other}. Choose No key there first.", shown(&chord)), window, cx);
            } else {
                self.keys.recording = None;
                self.bind(id, Some(chord), window, cx);
            }
            cx.notify();
            return true;
        }
        if self.hop_key(key, &chord, window, cx) {
            return true;
        }
        if self.voice_key(key, &chord, window, cx) {
            return true;
        }
        let find = |chord: &str| SHORTCUTS.iter().find(|s| key_of(&self.saved.keys, s) == chord).map(|s| s.3);
        let found = find(&chord).or_else(|| find(&as_digit(key, |unit| unsafe { VkKeyScanW(unit) })?));
        // A question over it is answered first.
        if self.palette.is_some() && self.confirm.is_none() {
            // Its own shortcuts close it again.
            if matches!(found, Some(Do::Palette | Do::SearchVault)) {
                self.close_palette(cx);
                return true;
            }
            return self.palette_key(&chord, window, cx);
        }
        let Some(act) = found else { return self.leaf(&chord, window, cx) };
        // A dialog is finished first; going elsewhere under it would lose what is in it.
        if self.dialog_open {
            return false;
        }
        self.perform(act, window, cx);
        true
    }

    pub(crate) fn perform(&mut self, act: Do, window: &mut Window, cx: &mut Context<Self>) {
        match act {
            Do::Go(page) => self.go(page, window, cx),
            Do::Refresh => self.refresh_asked(window, cx),
            Do::NewChat => self.new_chat(window, cx),
            Do::Palette => self.open_palette(Only::All, window, cx),
            Do::RunAgent => self.run_agent(Agent::default(), window, cx),
            Do::SearchVault => self.open_palette(Only::Vault, window, cx),
            Do::Run(act) => act(self, window, cx),
            Do::Talk => {
                if !self.beside() {
                    self.go(Page::Chat, window, cx);
                }
                self.talk(window, cx);
            }
        }
        cx.notify();
    }

    pub(crate) fn go(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        // It is a part of the settings, whoever asks for it.
        if page == crate::settings::DOORS {
            return self.open_settings(Part::Doors, window, cx);
        }
        // What others wrote there meanwhile, such as an agent's notes.
        if self.page != page && matches!(page, Page::Swarm | Page::Vault | Page::Usage | Page::Disassembler) {
            self.disasm.due = true;
            self.refresh(window, cx);
        }
        if page != Page::Swarm {
            self.side_close(window, cx);
        }
        self.page = page;
        if crate::seat(page) == Page::Disassembler {
            self.reversing = page;
        }
        if page == Page::Settings {
            self.look_at_start();
            self.part_opened(window, cx);
        }
        if let Page::More(id) = page
            && let Some(opened) = features::sheet(id).and_then(|p| p.opened)
        {
            opened(self, window, cx);
        }
        // What was typed into must not stay focused once it is out of sight.
        if page == Page::Chat {
            self.input.update(cx, |input, cx| input.focus(window, cx));
        } else {
            window.focus(&self.focus, cx);
        }
        cx.notify();
    }

    /// Starts an agent by hand, on the page that shows it.
    pub(crate) fn run_agent(&mut self, asked: Agent, window: &mut Window, cx: &mut Context<Self>) {
        self.go(Page::Swarm, window, cx);
        self.new_run(asked, window, cx);
    }

    /// Gives a shortcut a key, none (an empty one), or its own back.
    fn bind(&mut self, id: &str, chord: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(shortcut) = SHORTCUTS.iter().find(|s| s.0 == id) else { return };
        match chord {
            Some(chord) if chord != shortcut.2 => self.saved.keys.insert(id.into(), chord),
            _ => {
                if let Some(other) = holder(&self.saved.keys, shortcut.2, id) {
                    return self.fail(format!("{} already belongs to {other}. Choose No key there first.", shown(shortcut.2)), window, cx);
                }
                self.saved.keys.remove(id)
            }
        };
        self.save(window, cx);
        cx.notify();
    }

    /// The part of the settings page with all shortcuts: the pages, and what else can be done.
    pub fn shortcuts_part(&self, cx: &mut Context<Self>) -> Div {
        let mut list = |title: &'static str, pages: bool| {
            let rows = SHORTCUTS.iter().zip(&self.keys.lines).filter(|(s, _)| matches!(s.3, Do::Go(_)) == pages).map(|(s, focus)| self.shortcut(s, focus, cx));
            col().min_w_0().gap(px(1.)).child(div().px(px(10.)).pb(px(6.)).font_weight(FontWeight::MEDIUM).text_color(rgb(DIM)).child(title)).children(rows)
        };
        let lists = [list("Go to a page", true), list("Do something", false)];
        let columns = if Room::now().page >= 860. { 2 } else { 1 };
        col()
            .child(opening("Shortcuts", "They work anywhere in this window. Click one to change it."))
            .child(div().grid().grid_cols(columns).gap_x(px(28.)).gap_y(px(22.)).mx(px(-10.)).children(lists))
    }

    /// A shortcut. All of it is the button that changes its key.
    fn shortcut(&self, shortcut: &Shortcut, focus: &FocusHandle, cx: &mut Context<Self>) -> AnyElement {
        let &(id, title, own, _) = shortcut;
        let (key, custom, recording) = (key_of(&self.saved.keys, shortcut), self.saved.keys.contains_key(id), self.keys.recording == Some(id));
        let now = if key.is_empty() { say("No key") } else { tag(shown(key)).text_size(px(12.)).text_color(rgb(if custom { LIGHT } else { SOFT })).when(custom, |d| d.border_color(rgb(DIM))) };
        let line = row().gap_3().min_h(px(24.)).child(div().flex_1().min_w_0().truncate().child(title)).child(now);
        let set = |name: &str, label: String, to: Option<&'static str>, cx: &mut Context<Self>| {
            let line = focus.clone();
            button(SharedString::from(format!("{name}-{id}")), label).outline().on_click(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                this.keys.recording = None;
                window.focus(&line, cx);
                this.bind(id, to.map(str::to_string), window, cx);
            }))
        };
        let more = recording.then(|| {
            let none = (!key.is_empty()).then(|| set("unbind", "No key".into(), Some(""), cx));
            let back = custom.then(|| set("reset", format!("Back to {}", shown(own)), None, cx));
            col().gap_2().pt(px(4.)).pb(px(4.)).child(say("Press the new keys, or Esc to leave it.").text_color(rgb(WAIT))).child(row().flex_wrap().gap_2().children(none).children(back))
        });
        keyed(col().id(SharedString::from(format!("rebind-{id}"))))
            .track_focus(focus)
            .test_support()
            .aria_label(format!("Change the keys of {title}"))
            .px(px(10.))
            .py(px(5.))
            .rounded(px(8.))
            .cursor_pointer()
            .when(recording, |d| d.bg(rgb(HOVER)))
            .hover(|d| d.bg(rgb(HOVER)))
            .child(line)
            .children(more)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.keys.recording = (!recording).then_some(id);
                cx.notify();
            }))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{as_digit, digit_of, holder, refusal, shown};
    use gpui_kit::Keystroke;
    use std::collections::BTreeMap;

    fn refused(key: &'static str) -> bool {
        refusal(&Keystroke::parse(key).unwrap()).is_some()
    }

    #[test]
    fn keys_that_typing_and_windows_need_are_refused() {
        for key in ["a", "shift-k", "ctrl-c", "ctrl-shift-z", "alt-f4", "ctrl-enter", "ctrl-left", "win-k", "ctrl-alt-q", "escape"] {
            assert!(refused(key), "{key}");
        }
        for key in ["ctrl-k", "alt-shift-q", "f5", "ctrl-,", "ctrl-alt-shift-a"] {
            assert!(!refused(key), "{key}");
        }
    }

    #[test]
    fn one_key_has_one_owner() {
        let mut changed = BTreeMap::new();
        assert_eq!(holder(&changed, "ctrl-1", "vault"), Some("Agents and swarms"));
        assert_eq!(holder(&changed, "ctrl-1", "swarm"), None);
        changed.insert("swarm".to_string(), String::new());
        assert_eq!(holder(&changed, "ctrl-1", "vault"), None);
    }

    #[test]
    fn a_digit_is_found_where_it_needs_shift() {
        assert_eq!([0x31, 0x39, 0x131, 0x41, -1].map(digit_of), [Some('1'), Some('9'), None, None, None]);
        // "&" is on the 1 there, and "a" on a key of its own.
        let french = |unit| if unit == u16::from(b'&') { 0x31 } else { 0x41 };
        let read = |key: &'static str| as_digit(&Keystroke::parse(key).unwrap(), french);
        assert_eq!(["ctrl-&", "alt-&", "ctrl-a", "ctrl-shift-&", "&", "ctrl-enter"].map(read), [Some("ctrl-1".into()), Some("alt-1".into()), None, None, None, None]);
    }

    #[test]
    fn keys_read_well() {
        assert_eq!(shown("alt-shift-q"), "Alt+Shift+Q");
        assert_eq!(shown("ctrl--"), "Ctrl+-");
        assert_eq!(shown("ctrl-tab"), "Ctrl+Tab");
        assert_eq!(shown("f5"), "F5");
    }
}
