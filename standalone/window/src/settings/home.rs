//! The page that leads to the parts of Settings: the everyday ones first, what may be left alone last, and a search
//! over all of them.

use super::{AGENTS, AWAKE, MAY, NOTICES, say};
use crate::look::*;
use crate::{Luma, Page};
use gpui_kit::component::input::Input;
use gpui_kit::component::{Icon, IconName};
use gpui_kit::prelude::*;
use gpui_kit::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Part {
    General,
    Instruct,
    Permissions,
    Voice,
    Shortcuts,
    About,
    Phone,
    Keys,
    Computer,
    Doors,
    Agents,
    Artex,
    Storage,
    Share,
}

struct Place {
    part: Part,
    name: &'static str,
    /// What it is for, in so few words that they fit beside another one.
    about: &'static str,
    icon: &'static str,
}

const fn place(part: Part, name: &'static str, about: &'static str, icon: &'static str) -> Place {
    Place { part, name, about, icon }
}

/// The parts, under what they have in common.
const GROUPS: [(&str, &str, &[Place]); 3] = [
    ("Everyday", "", &[
        place(Part::General, "General", "Notifications, sleep and text size", "settings-2"),
        place(Part::Instruct, "Instructions", "What every model should always know", "message-square"),
        place(Part::Permissions, "Permissions", "What models may do without asking you", "shield-check"),
        place(Part::Voice, "Voice", "Talk instead of typing. It stays on this PC", "mic"),
        place(Part::Shortcuts, "Shortcuts", "Keys for everything. Click one to change it", "keyboard"),
        place(Part::About, "Updates and about", "Which version this is, and if there is a newer one", "info"),
    ]),
    ("Connections", "", &[
        place(Part::Phone, "Phone", "Read, write and answer from your phone", "smartphone"),
        place(Part::Keys, "API keys", "Keys that cost money per use. Off until you allow them", "key-round"),
        place(Part::Computer, "Computer use", "Models can use your apps, in chats where you turn it on", "mouse-pointer-click"),
        place(Part::Doors, "Other programs", "Ask Luma from Explorer, IDA, Claude Code or Codex", "app-window"),
    ]),
    ("Advanced", "Works well as it is. Nothing here has to be set.", &[
        place(Part::Agents, "Agents and swarms", "How many work at once, and for how long", "bot"),
        place(Part::Artex, "Artex", "How security tests work", "crosshair"),
        place(Part::Storage, "Storage", "What Luma keeps on this PC, and how much it takes", "hard-drive"),
        place(Part::Share, "Import and share", "Bring in old chats, or hand your setup to a friend", "share-2"),
    ]),
];

/// The settings that features and other files draw, for the search: where each is, its title there, and other words
/// that people look for it with. A test holds this against the files.
const FOUND: &[(Part, &str, &str)] = &[
    (Part::General, "Keep running in the background", "tray close window quit exit minimize"),
    (Part::General, "Text size", "font zoom scale bigger larger small"),
    (Part::General, "Show the question in the notification", "notice toast"),
    (Part::General, "Suggest skills", "offer plugin"),
    (Part::Instruct, "For every model", "system prompt default custom language personality"),
    (Part::Instruct, "For some models", "system prompt per model"),
    (Part::Instruct, "Helpers and swarms too", "subagents"),
    (Part::Instruct, "Rules for some tasks only", "notes"),
    (Part::Permissions, "Your chats", "read only ask full access mode"),
    (Part::Permissions, "Check new skills and plugins", "safety malware judge"),
    (Part::Permissions, "Tools that only look", "mcp allow unasked"),
    (Part::Permissions, "Files with keys", "env ssh secrets passwords"),
    (Part::Permissions, "Approved for good", "always allow commands unasked"),
    (Part::Voice, "Speech model", "talking dictation microphone whisper"),
    (Part::Voice, "Your language", "talking dictation speech"),
    (Part::Voice, "Microphone does not work?", "talking blocked privacy"),
    (Part::Shortcuts, "Ask from anywhere", "hotkey global quick box"),
    (Part::Shortcuts, "Never take pictures of", "screenshot privacy"),
    (Part::About, "Luma", "version license"),
    (Part::About, "OMP", "version engine"),
    (Part::About, "New models", "catalog refresh missing"),
    (Part::About, "Look for updates", "upgrade newer automatic"),
    (Part::About, "Check for updates", "upgrade newer version"),
    (Part::Phone, "Use Luma from your phone", "mobile iphone android remote tailscale"),
    (Part::Phone, "Notifications on the phone", "notices push bell"),
    (Part::Phone, "Start Luma with Windows", "autostart boot startup login"),
    (Part::Phone, "Full access from a phone", "mobile permissions"),
    (Part::Keys, "Your plans go on either way", "billing money cost pay"),
    (Part::Keys, "Other providers", "openai anthropic gemini openrouter"),
    (Part::Computer, "Where it works", "desktop invisible account control"),
    (Part::Computer, "Its account", "windows user"),
    (Part::Computer, "Ask about each app", "permission control"),
    (Part::Computer, "Borrow my mouse", "keyboard cursor control"),
    (Part::Computer, "Apps", "block allow control"),
    (Part::Doors, "Explorer", "right click context menu files folders"),
    (Part::Doors, "IDA", "plugin disassembler"),
    (Part::Doors, "Put names into IDA", "plugin rename"),
    (Part::Doors, "Claude Code and Codex", "mcp terminal"),
    (Part::Doors, "Models paid by use", "api money"),
    (Part::Doors, "Search your messages", "history"),
    (Part::Agents, "Save some of my plan", "limit quota keep usage"),
    (Part::Agents, "Notes between agents", "share talk"),
    (Part::Artex, "Artex is off", "security test pentest"),
    (Part::Artex, "Artex asks me first", "security test approve"),
    (Part::Artex, "Model", "security test"),
    (Part::Artex, "Workers at once", "security test"),
    (Part::Artex, "Tests at once", "security"),
    (Part::Artex, "Pace", "security test speed requests"),
    (Part::Artex, "Search the web", "security test"),
    (Part::Artex, "Keep traffic", "security test requests"),
    (Part::Artex, "If you do not answer", "security test"),
    (Part::Artex, "A model decides the rest", "security test rules"),
    (Part::Artex, "Send notices", "security test slack telegram"),
    (Part::Storage, "Vault", "folder path documents"),
    (Part::Storage, "Old templates", "vault clean"),
    (Part::Storage, "Copies for Undo", "disk space size backup"),
    (Part::Storage, "History", "disk space size messages"),
    (Part::Storage, "Damaged history", "disk space size"),
    (Part::Storage, "Conversations", "disk space size sessions"),
    (Part::Storage, "Programs taken apart", "disk space size ida ghidra"),
    (Part::Share, "Old chats from other programs", "import claude code codex deepseek bring"),
    (Part::Share, "Notes from a folder", "import obsidian markdown vault"),
    (Part::Share, "Share your setup", "export configuration json backup"),
    (Part::Share, "Take in a setup", "import configuration json restore"),
    (Part::Share, "Share your recipes", "export"),
    (Part::Share, "Take in recipes", "import"),
];

impl Part {
    fn place(self) -> &'static Place {
        GROUPS.iter().flat_map(|g| g.2).find(|p| p.part == self).unwrap_or(&GROUPS[0].2[0])
    }

    pub fn name(self) -> &'static str {
        self.place().name
    }
}

/// What fits these words: parts first, then single settings with the part they are in.
fn search(words: &str) -> Vec<(Part, &'static str)> {
    let words: Vec<_> = words.to_lowercase().split_whitespace().map(str::to_string).collect();
    if words.is_empty() {
        return vec![];
    }
    let parts = GROUPS.iter().flat_map(|g| g.2).map(|p| (p.part, p.name, p.about));
    let agents = AGENTS.iter().map(|i| (Part::Agents, i.title, i.about));
    let own = [(Part::General, NOTICES.title, "notices alerts sound"), (Part::General, AWAKE.title, "sleep standby power"), (Part::Permissions, MAY.title, "access everything commands")];
    let all: Vec<_> = parts.chain(own).chain(agents).chain(FOUND.iter().copied()).collect();
    let fits = |text: &str| words.iter().all(|w| text.contains(w.as_str()));
    let (title, rest): (Vec<_>, Vec<_>) = all.into_iter().filter(|(part, title, also)| fits(&format!("{title} {also} {}", part.name()).to_lowercase())).partition(|(_, title, _)| fits(&title.to_lowercase()));
    title.into_iter().chain(rest).map(|(part, title, _)| (part, title)).collect()
}

impl super::Settings {
    /// Whether one of the parts is on screen.
    pub fn inside(&self) -> bool {
        self.part.is_some()
    }

    /// The name over the page, and its line.
    pub fn title(&self) -> (Option<&'static str>, Option<String>) {
        self.part.map_or((Some("Settings"), None), |part| (Some(part.name()), Some(format!("{}.", part.place().about))))
    }
}

impl Luma {
    /// Enter in the search opens what stands first.
    pub(super) fn open_found(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let words = self.settings.find.read(cx).value().to_string();
        if let Some((part, _)) = search(&words).first() {
            self.open_settings(*part, window, cx);
        }
    }

    pub(super) fn settings_home(&self, cx: &mut Context<Self>) -> AnyElement {
        let room = Room::now();
        let words = self.settings.find.read(cx).value().to_string();
        let find = Input::new(&self.settings.find).prefix(Icon::new(IconName::Search).text_color(rgb(DIM))).cleanable(true).bg(rgb(INSET));
        let page = if words.trim().is_empty() { col().children(GROUPS.iter().map(|g| self.settings_group(g, cx))) } else { self.settings_found(&words, cx) };
        let edge = px(if room.tight() { 10. } else { 22. });
        div().id("settings-home").size_full().overflow_y_scroll().px(edge).pt(px(8.)).pb(px(40.)).child(col().w_full().max_w(px(860.)).child(find).child(page)).into_any_element()
    }

    fn settings_group(&self, (name, about, places): &(&'static str, &'static str, &'static [Place]), cx: &mut Context<Self>) -> Div {
        let head = row().flex_wrap().items_baseline().gap_x(px(10.)).pt(px(24.)).pb(px(6.)).child(div().font_family(SIGN).text_size(px(15.)).child(*name)).children((!about.is_empty()).then(|| say(*about)));
        let columns = if Room::now().page >= 640. { 2 } else { 1 };
        let places = places.iter().map(|p| self.settings_place(p, cx)).collect::<Vec<_>>();
        col().child(head).child(div().grid().grid_cols(columns).gap(px(8.)).children(places))
    }

    fn settings_place(&self, p: &'static Place, cx: &mut Context<Self>) -> AnyElement {
        let (part, name) = (p.part, p.name);
        // Something that came in from another program asks the person.
        let live = self.badge(super::DOORS).1.filter(|_| part == Part::Doors);
        let now = (part == Part::Phone && self.saved.phone.on).then(|| small().child("On"));
        let icon = div().flex_none().size(px(32.)).rounded(px(8.)).bg(rgb(HOVER)).flex().items_center().justify_center().child(Icon::empty().path(format!("icons/{}.svg", p.icon)).size(px(16.)).text_color(rgb(LIGHT)));
        let words = col().flex_1().min_w_0().child(div().truncate().font_weight(FontWeight::MEDIUM).child(name)).child(say(p.about));
        keyed(row().id(SharedString::from(format!("settings-{name}"))))
            .test_support()
            .aria_label(name)
            .min_w_0()
            .gap(px(12.))
            .px(px(12.))
            .py(px(10.))
            .rounded(px(10.))
            .bg(rgb(RAISED))
            .cursor_pointer()
            .hover(|d| d.bg(rgb(HOVER)))
            .child(icon)
            .child(words)
            .children(live.map(dot))
            .children(now)
            .on_click(cx.listener(move |this, _, window, cx| this.open_settings(part, window, cx)))
            .into_any_element()
    }

    fn settings_found(&self, words: &str, cx: &mut Context<Self>) -> Div {
        let found = search(words);
        if found.is_empty() {
            return col().pt(px(16.)).child(empty("No setting like this. Accounts are on the page Providers, and models for each job on Routing."));
        }
        let lines = found.into_iter().enumerate().map(|(i, (part, title))| {
            let place = if title == part.name() { part.place().about } else { part.name() };
            keyed(row().id(("settings-found", i)))
                .test_support()
                .aria_label(title)
                .gap(px(12.))
                .px(px(10.))
                .py(px(8.))
                .rounded(px(8.))
                .cursor_pointer()
                .hover(|d| d.bg(rgb(HOVER)))
                .child(Icon::empty().path(format!("icons/{}.svg", part.place().icon)).size(px(15.)).text_color(rgb(DIM)))
                .child(div().flex_1().min_w_0().truncate().child(title))
                .child(small().flex_none().child(place))
                .on_click(cx.listener(move |this, _, window, cx| this.open_settings(part, window, cx)))
        });
        col().pt(px(12.)).children(lines.collect::<Vec<_>>())
    }

    /// Whether the page is open at this part.
    pub fn settings_at(&self, part: Part) -> bool {
        self.page == Page::Settings && self.settings.on(part)
    }
}

#[cfg(test)]
mod tests {
    use super::{FOUND, GROUPS, Part, search};
    use std::path::Path;

    #[test]
    fn people_find_a_setting_by_their_own_words() {
        let first = |words: &str| search(words).first().map(|f| f.0);
        assert_eq!(["system prompt", "autostart", "font", "sleep", "dictation", "iphone", "disk space", "upgrade"].map(first), [Part::Instruct, Part::Phone, Part::General, Part::General, Part::Voice, Part::Phone, Part::Storage, Part::About].map(Some));
        assert_eq!(search("phone")[0], (Part::Phone, "Phone"));
        assert!(search("  ").is_empty() && search("qqq").is_empty());
    }

    #[test]
    fn every_part_has_one_place_and_an_icon() {
        let all: Vec<_> = GROUPS.iter().flat_map(|g| g.2).collect();
        assert_eq!(all.len(), Part::Share as usize + 1);
        for p in &all {
            assert_eq!(all.iter().filter(|o| o.part == p.part || o.name == p.name).count(), 1, "{}", p.name);
            assert!(crate::has_icon(p.icon), "{}", p.icon);
        }
    }

    /// Every line that is a setting, wherever it is drawn, can be found.
    #[test]
    fn the_search_knows_every_setting() {
        fn read(dir: &Path, all: &mut String) {
            for one in std::fs::read_dir(dir).unwrap().flatten().map(|e| e.path()) {
                if one.is_dir() {
                    read(&one, all);
                // The disassembler has lines by that name which are its own.
                } else if one.extension().is_some_and(|e| e == "rs") && !one.ends_with("disasm.rs") && !one.ends_with("settings/home.rs") {
                    all.push_str(&std::fs::read_to_string(&one).unwrap());
                }
            }
        }
        let mut code = String::new();
        read(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut code);
        for begin in ["entry_line(", "entry_more("] {
            let titles = code.split(begin).skip(1).filter_map(|rest| rest.trim_start().strip_prefix('"')?.split('"').next());
            for title in titles.filter(|t| !t.is_empty() && *t != ",") {
                assert!(FOUND.iter().any(|f| f.1 == title), "“{title}” is missing in FOUND");
            }
        }
    }
}
