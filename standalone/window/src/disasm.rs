//! The disassemblers, and the files opened in them.

mod told;

use crate::dialog::{body, foot};
use crate::folders::{self, Is};
use crate::jobs::local;
use crate::look::*;
use crate::menu::{Aim, Rows, aimed};
use crate::swarm::Agent;
use crate::{Page, Luma, hub};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{Disableable as _, Icon, IconName, Selectable as _, Sizable as _};
use gpui_kit::prelude::*;
use gpui_kit::*;
use serde::Deserialize;
use serde_json::{Value, json};
use std::os::windows::process::CommandExt as _;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Files IDA can load.
const FOR_IDA: [&str; 9] = ["exe", "dll", "sys", "so", "dylib", "elf", "wasm", "i64", "idb"];
/// How many recent files are kept.
const RECENT: usize = 8;
const NO_MODEL: &str = "No model chosen";

#[derive(Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Disassembler {
    pub open_units: Vec<Unit>,
    pub resolved_backend: Option<String>,
    backend: Option<String>,
    max_open: u64,
    idle_close_sec: u64,
    backends: Vec<Backend>,
    workspace_binaries: Vec<Binary>,
}

/// A database OMP holds open.
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Unit {
    id: String,
    label: String,
    scope: String,
    status: String,
    pid: u64,
}

#[derive(Clone, Default, Deserialize)]
#[serde(default)]
struct Backend {
    id: String,
    name: String,
    status: String,
    version: String,
    detail: String,
    path: String,
}

#[derive(Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Binary {
    name: String,
    rel_path: String,
    full_path: String,
    ext: String,
    size_bytes: u64,
}

/// A folder as the file browser shows it.
#[derive(Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Listing {
    dir: String,
    parent_dir: String,
    breadcrumbs: Vec<Place>,
    places: Vec<Place>,
    drives: Vec<Place>,
    entries: Vec<Entry>,
    folder_count: usize,
    file_count: usize,
    binary_count: usize,
    error: String,
}

#[derive(Clone, Default, Deserialize)]
#[serde(default)]
struct Place {
    label: String,
    path: String,
}

#[derive(Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Entry {
    name: String,
    path: String,
    is_dir: bool,
    ext: String,
    is_binary: bool,
    size_bytes: u64,
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    /// Fills the path field.
    Fill,
    Open,
    Folder,
}

struct Browser {
    mode: Mode,
    listing: Option<Listing>,
    filter: Entity<InputState>,
    picked: Option<String>,
    binaries_only: bool,
    /// Counts the folders asked for, so that a late answer for another one is dropped.
    asked: usize,
    _typing: Subscription,
}

/// What this page remembers.
pub struct Disasm {
    path: Entity<InputState>,
    /// What all of this is about.
    at: At,
    /// Another folder to list, and what is in it.
    folder: Option<(String, Vec<Binary>)>,
    /// What is in the open folder, if the state has the list of another one.
    own: Option<Vec<Binary>>,
    /// The open folder is to be looked through once more if the page is open, for that is news to it.
    pub due: bool,
    looking: bool,
    browser: Option<Browser>,
    _typing: Subscription,
}

impl Disasm {
    pub fn new(window: &mut Window, cx: &mut Context<Luma>) -> Self {
        let path = cx.new(|cx| InputState::new(window, cx).placeholder("Click Browse… or paste a path to .exe / .dll / .i64 / .idb / .bndb"));
        let _typing = cx.subscribe_in(&path, window, |this, _, event: &InputEvent, window, cx| match event {
            InputEvent::Change => cx.notify(),
            InputEvent::PressEnter { .. } => this.open_typed(window, cx),
            _ => {}
        });
        Self { path, at: At::default(), folder: None, own: None, due: true, looking: false, browser: None, _typing }
    }

    /// Closes the dialog of this page.
    pub fn close_form(&mut self) {
        self.browser = None;
    }
}

/// The Vault, and the folder that is open.
type At = (String, Option<String>);

/// Which list the open folder has.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Whose {
    /// The one in the state, which is about the folder that the Vault belongs to.
    State,
    /// The Vault belongs to another folder, such as the one around this. So this one is looked through for itself.
    Own,
    /// A drive has no end, nor has the home folder or one around it, and one that is not on this PC may not answer for long.
    /// Luma does nothing else while it looks. That needs a click.
    Wide,
}

fn whose(open: Option<&str>, vault: &str, home: &Path, local: impl Fn(&Path) -> bool) -> Whose {
    let low = |path: &str| path.replace('/', "\\").trim_end_matches('\\').to_lowercase();
    match open {
        None => Whose::State,
        Some(open) if low(open) == low(vault) => Whose::State,
        Some(open) if Path::new(open).parent().is_none() || Path::new(&low(&home.to_string_lossy())).starts_with(low(open)) || !local(Path::new(open)) => Whose::Wide,
        Some(_) => Whose::Own,
    }
}

/// How many files of the project's folder and of one that was looked through are listed. The backend sends one more, so
/// it is known that there are more.
const OURS: usize = 20;
const THEIRS: usize = 40;

/// The title over the list, and how many of these files it shows.
fn listed(found: Option<usize>, most: usize) -> (String, usize) {
    match found {
        None => ("Binaries & databases".into(), 0),
        Some(n) if n > most => (format!("Binaries & databases (the first {most})"), most),
        Some(n) => (format!("Binaries & databases ({n})"), n),
    }
}

/// What the page says when there is nothing to list in a folder.
fn nothing(shown: &str, looked: bool, looking: bool) -> String {
    match (looked, looking) {
        (true, _) => format!("No executables or databases in {shown}. Click Browse… above or scan another folder."),
        (_, true) => format!("Looking through {shown}…"),
        _ => "Not looked through yet.".into(),
    }
}

/// A path's name, extension in capitals, and folder.
fn parts(path: &str) -> (&str, String, &str) {
    let (folder, name) = path.rfind(['\\', '/']).map_or(("", path), |at| (&path[..at], &path[at + 1..]));
    let ext = name.rsplit_once('.').map_or(String::new(), |(_, ext)| ext.to_uppercase());
    (name, ext, folder)
}

pub fn bytes(n: u64) -> String {
    match n {
        0..1024 => format!("{n} B"),
        1024..1_048_576 => format!("{:.0} KB", n as f64 / 1024.),
        1_048_576..1_073_741_824 => format!("{:.1} MB", n as f64 / 1_048_576.),
        _ => format!("{:.2} GB", n as f64 / 1_073_741_824.),
    }
}

/// The program that opens a file and what it is given: IDA if it can load it, else Explorer with the
/// file selected. Never the plain Windows open, which would run a program.
fn opener(ida: Option<&Path>, path: &str) -> (PathBuf, Option<String>) {
    let loads = FOR_IDA.iter().any(|known| parts(path).1.eq_ignore_ascii_case(known));
    match ida.filter(|_| loads) {
        Some(ida) => (ida.to_path_buf(), None),
        None => ("explorer.exe".into(), Some(format!("/select,\"{}\"", path.replace('/', "\\")))),
    }
}

/// Why a file cannot be opened, if so. One on another computer is only asked for once its folder has answered: if that
/// computer is off, the file itself would hold up the window for twenty seconds. That a file is on this PC is `local`.
fn missing(path: &Path, local: bool, look: impl FnOnce(&Path) -> Is, there: impl FnOnce(&Path) -> bool) -> Option<String> {
    let gone = || Some(format!("File not found: {}", path.display()));
    // A full path cannot be taken for a switch of the program it is given to.
    let Some(folder) = path.parent().filter(|_| path.is_absolute()) else { return gone() };
    match if local { Is::There } else { look(folder) } {
        Is::There if there(path) => None,
        Is::There => gone(),
        is => Some(is.why(&folder.display().to_string())),
    }
}

/// The same for a file that is to be opened now.
pub fn not_there(file: &Path) -> Option<String> {
    missing(file, local(file), |folder| folders::look(folder), Path::is_file)
}

/// Whether IDA takes a file with such a name.
pub fn for_ida(path: &str) -> bool {
    Path::new(path).extension().is_some_and(|e| FOR_IDA.iter().any(|own| e.eq_ignore_ascii_case(own)))
}

/// What an agent is asked to do with a file.
fn reverse(path: Option<&str>) -> Agent {
    let ask = |path: &str| format!("Analyze `{path}` using OMP's built-in disassembler (read analysis selectors). Map key functions, strings, imports, and entry flow, and save verified findings in the project Vault.");
    Agent {
        category: "reversing".into(),
        effort: "deep".into(),
        task: path.map(|p| format!("reverse-{}", parts(p).0)).unwrap_or_default(),
        prompt: path.map(ask).unwrap_or_default(),
        cut: None,
        opens: path.map(String::from),
    }
}

/// What becomes of a program that an agent looks into, before the person starts it. The guard asks about the same in a chat.
fn opened(engine: Option<&str>, path: &str, reads: bool) -> String {
    let Some(engine) = engine.filter(|_| !reads) else {
        return if reads { "With \"Only read\" the agent sees what the file says about itself, not its functions." } else { "No disassembler was found, so the agent sees what the file says about itself, not its functions." }.into();
    };
    // OMP takes the program that a database belongs to, whichever is chosen.
    let owner = [(".i64", "IDA"), (".idb", "IDA"), (".bndb", "Binary Ninja")].into_iter().find(|(end, _)| path.to_lowercase().ends_with(end));
    if let Some((_, owner)) = owner {
        return format!("{owner} opens this database itself, not a copy, and saves into it. Close it in {owner} first.");
    }
    format!("{engine} works on {} in the background and keeps a full copy of it and a database in OMP's folder. The program itself is not run.", parts(path).0)
}

/// "Static" is the backend's name for reading a file without any engine, which OMP calls "none".
fn engine_name(backend: &Backend) -> &str {
    if backend.id == "static" { "None (file info only)" } else { &backend.name }
}

/// A line of the page: a setting with a rule under it.
fn entry_line(title: &'static str, about: &'static str, control: impl IntoElement) -> Div {
    setting(title, about, control).py(px(11.)).px(px(4.)).border_b_1().border_color(rgb(LINE))
}

/// Not the second click of a double click, which was meant for what was here before.
fn first(click: &ClickEvent) -> bool {
    click.click_count() < 2
}

fn id(name: &str, i: usize) -> SharedString {
    format!("{name}-{i}").into()
}

impl Luma {
    /// Runs after the state was read again.
    pub fn sync_disasm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let at = self.disasm_at();
        if self.disasm.at != at {
            let d = &mut self.disasm;
            (d.at, d.folder, d.own, d.due, d.looking) = (at, None, None, true, false);
        }
        if self.page != Page::Disassembler || !std::mem::take(&mut self.disasm.due) {
            return;
        }
        if let (Whose::Own, Some(dir)) = (self.whose_programs(), self.project()) {
            self.disasm.looking = true;
            self.look_through(dir.display().to_string(), window, cx, |this, _, found, _, _| {
                this.disasm.looking = false;
                // Without an answer the page goes on saying that nobody looked yet, next to the button for it.
                if let Ok(found) = found {
                    this.disasm.own = Some(found);
                }
            });
        }
    }

    fn disasm_at(&self) -> At {
        (self.state.snapshot.vault.active_project.clone(), self.saved.project.clone())
    }

    fn whose_programs(&self) -> Whose {
        whose(self.project().and(self.saved.project.as_deref()), &self.state.snapshot.vault.project.workspace_path, &hub::user(), local)
    }

    /// Asks which programs a folder has. An answer that comes when another folder is open by now is dropped.
    fn look_through(&mut self, dir: String, window: &mut Window, cx: &mut Context<Self>, then: impl FnOnce(&mut Self, String, Result<Vec<Binary>, String>, &mut Window, &mut Context<Self>) + 'static) {
        let at = self.disasm_at();
        self.request(json!({ "op": "scan_disasm_dir", "args": { "dir": dir } }), window, cx, move |this, answer, window, cx| {
            if this.disasm_at() == at {
                let found = answer.and_then(|a| serde_json::from_value(a.data["binaries"].clone()).map_err(|e| e.to_string()));
                then(this, dir, found, window, cx);
            }
        });
    }

    /// The buttons at the right of the page's title.
    pub fn disasm_actions(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        Some(button("reverse", "+ Reverse with OMP").primary().on_click(cx.listener(|this, _, window, cx| this.reverse_typed(window, cx))).into_any_element())
    }

    /// The path in the field, without the quotes "Copy as path" puts around it.
    fn typed(&self, cx: &App) -> String {
        self.disasm.path.read(cx).value().trim().trim_matches('"').to_string()
    }

    fn set_path(&mut self, path: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.disasm.path.update(cx, |field, cx| field.set_value(path.to_string(), window, cx));
        cx.notify();
    }

    /// What the form of an agent says about the program it is to look into.
    pub fn opens_with(&self, path: &str, reads: bool) -> String {
        let all = &self.state.snapshot.disassembler;
        let engine = all.resolved_backend.as_ref().and_then(|id| all.backends.iter().find(|b| b.id == *id && b.id != "static"));
        opened(engine.map(|b| b.name.as_str()), path, reads)
    }

    fn reverse_typed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let path = self.typed(cx);
        self.run_agent(reverse(Some(path.as_str()).filter(|p| !p.is_empty())), window, cx);
    }

    fn analyze(&mut self, path: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.run_agent(reverse(Some(path)), window, cx);
    }

    /// The IDA that is installed.
    fn ida(&self) -> Option<PathBuf> {
        let folder = &self.state.snapshot.disassembler.backends.iter().find(|b| b.id == "ida" && !b.path.is_empty())?.path;
        ["ida.exe", "ida64.exe"].iter().map(|name| Path::new(folder).join(name)).find(|p| p.is_file())
    }

    /// What the button that opens this file says.
    fn open_label(&self, path: &str) -> &'static str {
        if opener(self.ida().as_deref(), path).1.is_none() { "Open in IDA" } else { "Show in Explorer" }
    }

    pub fn remember(&mut self, path: &str, window: &mut Window, cx: &mut Context<Self>) {
        // One file can be named with either stroke.
        let path = path.replace('/', "\\");
        self.saved.recent_binaries.retain(|p| !p.replace('/', "\\").eq_ignore_ascii_case(&path));
        self.saved.recent_binaries.insert(0, path);
        self.saved.recent_binaries.truncate(RECENT);
        self.save(window, cx);
    }

    pub fn open_file(&mut self, path: &str, window: &mut Window, cx: &mut Context<Self>) {
        let file = Path::new(path);
        if let Some(why) = not_there(file) {
            return self.fail(why, window, cx);
        }
        self.remember(path, window, cx);
        let (program, raw) = opener(self.ida().as_deref(), path);
        let mut run = Command::new(program);
        match &raw {
            Some(raw) => run.raw_arg(raw),
            None => run.arg(path),
        };
        match run.spawn() {
            Ok(_) => self.say(format!("{} {}", if raw.is_some() { "Showing" } else { "Opening" }, parts(path).0), window, cx),
            Err(error) => self.fail(format!("Could not open it: {error}"), window, cx),
        }
    }

    /// Opens what is in the field, or lets one be picked.
    fn open_typed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let path = self.typed(cx);
        if path.is_empty() { self.browse_disasm(Mode::Open, String::new(), window, cx) } else { self.open_file(&path, window, cx) }
    }

    fn browse_disasm(&mut self, mode: Mode, start: String, window: &mut Window, cx: &mut Context<Self>) {
        let filter = cx.new(|cx| InputState::new(window, cx).placeholder("Filter current folder…"));
        let _typing = cx.subscribe_in(&filter, window, |this, filter, event: &InputEvent, window, cx| match event {
            InputEvent::Change => cx.notify(),
            InputEvent::PressEnter { .. } => {
                let typed = filter.read(cx).value().trim().to_string();
                if typed.contains(['/', '\\', ':']) {
                    this.go_to(typed, window, cx);
                }
            }
            _ => {}
        });
        self.disasm.browser = Some(Browser { mode, listing: None, filter, picked: None, binaries_only: true, asked: 0, _typing });
        self.go_to(start, window, cx);
    }

    fn go_to(&mut self, dir: String, window: &mut Window, cx: &mut Context<Self>) {
        let project = self.project();
        let Some(browser) = &mut self.disasm.browser else { return };
        browser.asked += 1;
        (browser.listing, browser.picked) = (None, None);
        browser.filter.update(cx, |filter, cx| filter.set_value("", window, cx));
        let asked = browser.asked;
        cx.notify();
        self.request(json!({ "op": "browse_fs", "args": { "dir": dir, "projectDir": project } }), window, cx, move |this, answer, _, _| {
            let Some(browser) = this.disasm.browser.as_mut().filter(|b| b.asked == asked) else { return };
            let listing = answer.and_then(|a| serde_json::from_value(a.data).map_err(|e| e.to_string()));
            browser.listing = Some(listing.unwrap_or_else(|error| Listing { error, ..Default::default() }));
        });
    }

    /// Takes the file picked in the browser.
    fn take(&mut self, path: String, open: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.disasm.browser = None;
        self.set_path(&path, window, cx);
        if open { self.open_file(&path, window, cx) } else { self.remember(&path, window, cx) }
    }

    fn scan(&mut self, dir: String, window: &mut Window, cx: &mut Context<Self>) {
        self.disasm.browser = None;
        cx.notify();
        self.look_through(dir, window, cx, |this, dir, found, window, cx| match found {
            Ok(found) => {
                let said = match found.len() {
                    n if n > THEIRS => format!("This folder has more than {THEIRS} programs and databases. The databases come first."),
                    1 => "1 program or database found.".into(),
                    n => format!("{n} programs and databases found."),
                };
                this.say(said, window, cx);
                this.disasm.folder = Some((dir, found));
            }
            Err(why) => this.fail(why, window, cx),
        });
    }

    fn set_engine(&mut self, key: &'static str, value: Value, window: &mut Window, cx: &mut Context<Self>) {
        self.change("ai_hub_set_disasm_config", json!({ "key": key, "value": value }), window, cx, |_, _, _| {});
    }

    /// Stops a database, and says what came of it: the backend reports success even when nothing was stopped.
    fn stop_unit(&mut self, unit: String, window: &mut Window, cx: &mut Context<Self>) {
        self.tool("ai_hub_stop_disasm_unit", json!({ "id": unit }), window, cx, |this, answer, window, cx| {
            let result = &answer.data["result"];
            let line = result["message"].as_str().and_then(|m| m.lines().next()).unwrap_or("Stopped").to_string();
            if result["ok"] == false { this.fail(line, window, cx) } else { this.say(line, window, cx) }
            this.refresh(window, cx);
        });
    }

    pub fn disasm_page(&self, cx: &mut Context<Self>) -> AnyElement {
        if !self.loaded {
            return scrolled("disasm", empty(self.waiting("Loading Luma…")));
        }
        let d = &self.state.snapshot.disassembler;
        let page = col()
            .child(self.launcher(cx))
            .children((!d.open_units.is_empty()).then(|| self.units(cx)))
            .child(self.binaries(cx))
            .child(self.numbers())
            .child(self.engines(cx))
            .child(section("Open databases", small().child("Kept in OMP")))
            .child(entry_line("Databases open at the same time, per project", "More of them answer faster and need more memory.", self.pick_number("disassembler.maxOpen", d.max_open, &[(2, "2"), (4, "4"), (6, "6"), (8, "8")], cx)))
            .child(entry_line("Save and close a database after", "When nobody used it for this long, it is saved and closed.", self.pick_number("disassembler.idleCloseSec", d.idle_close_sec, &[(300, "5m"), (900, "15m"), (1800, "30m"), (0, "Never")], cx)));
        scrolled("disasm", page)
    }

    fn pick_number(&self, key: &'static str, now: u64, all: &[(u64, &'static str)], cx: &mut Context<Self>) -> Div {
        segment().children(all.iter().map(|&(value, label)| {
            part(SharedString::from(format!("{key}-{label}")), label, value == now).on_click(cx.listener(move |this, _, window, cx| this.set_engine(key, value.into(), window, cx)))
        }))
    }

    /// The engine in use, and the model that reads what it finds.
    fn in_use(&self) -> (String, String, String) {
        let d = &self.state.snapshot.disassembler;
        let resolved = d.resolved_backend.as_deref().unwrap_or("auto");
        let resolved = if resolved == "none" { "static" } else { resolved };
        let engine = d.backends.iter().find(|b| b.id == resolved).map_or(resolved.to_string(), |b| {
            if b.id == "static" || b.version.is_empty() { engine_name(b).to_string() } else { format!("{} {}", b.name, b.version) }
        });
        let route = self.state.snapshot.categories.get("reversing");
        let model = route.and_then(|r| r.resolved.model.clone().or_else(|| r.primary.model.clone())).filter(|m| !m.is_empty()).unwrap_or_else(|| NO_MODEL.into());
        let provider = route.and_then(|r| r.resolved.provider.clone().or_else(|| r.primary.provider.clone())).unwrap_or_else(|| "set in Routing".into());
        (engine, model, provider)
    }

    fn launcher(&self, cx: &mut Context<Self>) -> Div {
        let typed = self.typed(cx);
        let (engine, model, _) = self.in_use();
        let title = col()
            .min_w_0()
            .child(div().text_size(px(11.)).font_weight(FontWeight::SEMIBOLD).text_color(rgb(DIM)).child("Open or analyze a binary"))
            .child(small().child("Pick an executable or disassembler database (.exe, .dll, .i64, .idb, .bndb, .so, .elf, .wasm). The model can look at its functions in Full access, or after your yes in Ask."));
        let route = button("disasm-route", format!("{engine} · {model}")).ghost().on_click(cx.listener(|this, _, window, cx| this.go(Page::Routing, window, cx)));
        let browse = button("browse", "Browse…").outline().icon(IconName::Folder).h(px(30.)).on_click(cx.listener(|this, _, window, cx| {
            let start = this.typed(cx);
            this.browse_disasm(Mode::Fill, start, window, cx);
        }));
        let clear = (!typed.is_empty()).then(|| button("clear-path", "×").ghost().on_click(cx.listener(|this, _, window, cx| this.set_path("", window, cx))));
        let go = button("open-path", if typed.is_empty() { "Open…" } else { self.open_label(&typed) }).primary().h(px(30.)).on_click(cx.listener(|this, click: &ClickEvent, window, cx| if first(click) { this.open_typed(window, cx) }));
        let narrow = Room::now().stacked();
        let pick = row().when(narrow, |d| d.flex_wrap()).gap_2().child(browse).child(div().flex_1().min_w(px(160.)).child(Input::new(&self.disasm.path).bg(rgb(INSET)).font_family(MONO))).children(clear).child(go);
        let chosen = (!typed.is_empty()).then(|| {
            let (name, ext, folder) = parts(&typed);
            row().gap_2().child(tag(if ext.is_empty() { "FILE".into() } else { ext })).child(div().flex_none().max_w(relative(0.5)).truncate().font_weight(FontWeight::MEDIUM).child(name.to_string())).child(mono().flex_1().min_w_0().truncate().child(folder.to_string()))
        });
        let recent = self.saved.recent_binaries.iter().enumerate().map(|(i, path)| {
            let (name, ext, _) = parts(path);
            let (pick, gone) = (path.clone(), path.clone());
            let on = path.eq_ignore_ascii_case(&typed);
            row()
                .flex_none()
                .max_w(px(240.))
                .rounded(px(6.))
                .border_1()
                .border_color(rgb(if on { LIGHT } else { EDGE }))
                .when(on, |d| d.bg(rgb(HOVER)))
                .child(row().id(("recent-file", i)).test_support().aria_label(name.to_string()).gap_1().min_w_0().pl_2().py(px(3.)).cursor_pointer().child(div().min_w_0().truncate().text_size(px(11.5)).child(name.to_string())).child(mono().flex_none().text_size(px(10.)).child(ext)).on_click(cx.listener(move |this, _, window, cx| this.set_path(&pick, window, cx))))
                .child(div().id(("forget-file", i)).test_support().px_2().cursor_pointer().text_color(rgb(DIM)).hover(|d| d.text_color(rgb(BAD))).child("×").on_click(cx.listener(move |this, _, window, cx| {
                    this.saved.recent_binaries.retain(|p| *p != gone);
                    this.save(window, cx);
                    cx.notify();
                })))
        });
        let recent = (!self.saved.recent_binaries.is_empty()).then(|| chips().items_center().child(small().pr_1().child("Recent")).children(recent));
        panel().px(px(16.)).py(px(14.)).gap(px(10.)).mb(px(14.)).child(row().when(narrow, |d| d.flex_wrap()).justify_between().gap_2().child(title).child(route)).child(pick).children(chosen).children(recent)
    }

    fn units(&self, cx: &mut Context<Self>) -> Div {
        const COLUMNS: [Column; 4] = [(1.5, 180.), (0., 90.), (0., 80.), (0., 80.)];
        let units = &self.state.snapshot.disassembler.open_units;
        let rows = units.iter().enumerate().map(|(i, u)| {
            let stop = u.id.clone();
            let name = if u.label.is_empty() { &u.id } else { &u.label };
            aimed(line(("unit", i)), Aim::Unit(u.id.clone()), cx)
                .child(cell(COLUMNS[0]).child(pair(name.clone(), u.scope.clone())))
                .child(cell(COLUMNS[1]).child(mono().text_color(rgb(GOOD)).child(u.status.clone())))
                .child(cell(COLUMNS[2]).child(mono().child(if u.pid > 0 { u.pid.to_string() } else { "—".into() })))
                .child(cell(COLUMNS[3]).child(row().justify_end().child(button(id("stop-unit", i), "Stop").danger().on_click(cx.listener(move |this, _, window, cx| this.stop_unit(stop.clone(), window, cx))))))
                .into_any_element()
        });
        col().child(section(format!("Running disassembler units ({})", units.len()), div())).child(table(&COLUMNS, &["Unit", "Status", "PID", "Action"], rows.collect(), "").mb(px(14.)))
    }

    fn binaries(&self, cx: &mut Context<Self>) -> Div {
        const COLUMNS: [Column; 4] = [(1.5, 110.), (0., 58.), (0., 72.), (0., 200.)];
        // Without a column for the size, the buttons fit into a small window too.
        let narrow = Room::now().stacked();
        let v = &self.disasm;
        let own = || match self.whose_programs() {
            Whose::State => Some((&self.state.snapshot.disassembler.workspace_binaries, OURS)),
            // Another folder may have been opened just now.
            _ => v.own.as_ref().filter(|_| v.at == self.disasm_at()).map(|found| (found, THEIRS)),
        };
        let read = v.folder.as_ref().map(|(_, found)| (found, THEIRS)).or_else(own);
        let (title, n) = listed(read.map(|(all, _)| all.len()), read.map_or(0, |(_, most)| most));
        let found = read.map_or(&[][..], |(all, _)| &all[..n]);
        let shown = v.folder.as_ref().map(|(dir, _)| dir.clone()).or_else(|| self.project().map(|p| folder(&p.display().to_string()))).unwrap_or_else(|| "Active project".into());
        let scan = |id: &'static str, label: &'static str, cx: &mut Context<Self>| -> Button {
            button(id, label).icon(IconName::Folder).on_click(cx.listener(|this, _, window, cx| {
                let start = this.disasm.folder.as_ref().map(|f| f.0.clone()).unwrap_or_default();
                this.browse_disasm(Mode::Folder, start, window, cx);
            }))
        };
        let back = v.folder.is_some().then(|| {
            button("project-folder", "Project folder").ghost().on_click(cx.listener(|this, _, _, cx| {
                this.disasm.folder = None;
                cx.notify();
            }))
        });
        let more = row()
            .when(narrow, |d| d.flex_wrap().justify_end())
            .gap_2()
            .min_w_0()
            .child(mono().max_w(px(360.)).truncate().child(shown.clone()))
            .children((!found.is_empty() || v.folder.is_some()).then(|| scan("browse-folder", "Browse Folder…", cx).ghost()))
            .children(back);
        let title = section(title, more);
        if found.is_empty() {
            let text = nothing(&shown, read.is_some(), v.looking);
            let none = row().justify_between().gap_3().px(px(14.)).py(px(11.)).mb(px(14.)).rounded(px(8.)).border_1().border_dashed().border_color(rgb(EDGE)).child(small().min_w_0().child(text)).child(scan("scan-folder", "Scan Folder…", cx).outline());
            return col().child(title).child(none);
        }
        let rows = found.iter().enumerate().map(|(i, b)| {
            let (fill, open, analyze) = (b.full_path.clone(), b.full_path.clone(), b.full_path.clone());
            let name = col()
                .id(("binary", i))
                .test_support()
                .aria_label(b.name.clone())
                .cursor_pointer()
                .child(pair(b.name.clone(), if narrow { format!("{} · {}", bytes(b.size_bytes), b.rel_path) } else { b.rel_path.clone() }))
                .on_click(cx.listener(move |this, _, window, cx| this.set_path(&fill, window, cx)));
            let acts = row()
                .justify_end()
                .gap_1()
                .child(button(id("open-binary", i), self.open_label(&b.full_path)).outline().on_click(cx.listener(move |this, click: &ClickEvent, window, cx| if first(click) { this.open_file(&open, window, cx) })))
                .child(button(id("analyze", i), "Analyze").ghost().on_click(cx.listener(move |this, _, window, cx| this.analyze(&analyze, window, cx))));
            line(("binary-row", i))
                .child(cell(COLUMNS[0]).child(name))
                .child(cell(COLUMNS[1]).child(row().child(tag(if b.ext.is_empty() { "BIN".into() } else { b.ext.to_uppercase() }))))
                .children((!narrow).then(|| cell(COLUMNS[2]).child(mono().child(bytes(b.size_bytes)))))
                .child(cell(COLUMNS[3]).child(acts))
                .into_any_element()
        });
        let rows = rows.collect();
        let table = if narrow { table(&[COLUMNS[0], COLUMNS[1], COLUMNS[3]], &["File", "Type", "Actions"], rows, "") } else { table(&COLUMNS, &["File", "Type", "Size", "Actions"], rows, "") };
        col().child(title).child(table.mb(px(14.)))
    }

    fn numbers(&self) -> Div {
        let d = &self.state.snapshot.disassembler;
        let (engine, model, provider) = self.in_use();
        figures(vec![
            (engine, format!("Engine in use ({})", d.backend.as_deref().unwrap_or("auto")).into(), TEXT),
            (d.open_units.len().to_string(), "Open databases".into(), TEXT),
            (model.clone(), format!("Model for reversing ({provider})").into(), if model == NO_MODEL { SOFT } else { maker(&model) }),
        ])
        .mb(px(6.))
    }

    fn engines(&self, cx: &mut Context<Self>) -> Div {
        const COLUMNS: [Column; 4] = [(0.9, 130.), (0.9, 100.), (1.5, 60.), (0., 90.)];
        let d = &self.state.snapshot.disassembler;
        let active = d.backend.as_deref().unwrap_or("auto");
        let auto = active == "auto";
        let use_auto = button("use-auto", if auto { "Auto (active)" } else { "Use Auto" }).ghost().selected(auto).on_click(cx.listener(|this, _, window, cx| this.set_engine("disassembler.backend", "auto".into(), window, cx)));
        let rows = d.backends.iter().enumerate().map(|(i, b)| {
            let (state, color) = match b.status.as_str() {
                "ready" if b.id == "static" => ("Always there".to_string(), GOOD),
                "ready" if b.version.is_empty() => ("Ready".into(), GOOD),
                "ready" => (format!("Ready · {}", b.version), GOOD),
                "auto-provision" => ("Auto-provision".into(), WAIT),
                _ => ("Not found".into(), DIM),
            };
            // OMP's word for no engine at all.
            let value = if b.id == "static" { "none".to_string() } else { b.id.clone() };
            let detail = if b.id == "static" { "No engine: agents only learn what the file itself says".to_string() } else { b.detail.clone() };
            let select = if active == value {
                tag("Pinned").into_any_element()
            } else if auto && d.resolved_backend.as_deref() == Some(b.id.as_str()) {
                tag("Auto active").into_any_element()
            } else {
                button(id("pin", i), "Pin").ghost().on_click(cx.listener(move |this, _, window, cx| this.set_engine("disassembler.backend", value.clone().into(), window, cx))).into_any_element()
            };
            line(("engine", i))
                .child(cell(COLUMNS[0]).truncate().font_weight(FontWeight::MEDIUM).child(engine_name(b).to_string()))
                .child(cell(COLUMNS[1]).child(mono().truncate().text_color(rgb(color)).child(state)))
                .child(cell(COLUMNS[2]).child(mono().truncate().child(detail)))
                .child(cell(COLUMNS[3]).child(row().justify_end().child(select)))
                .into_any_element()
        });
        col().child(section("Engine", use_auto)).child(table(&COLUMNS, &["Engine", "Status", "Details", "Select"], rows.collect(), "Asking OMP…"))
    }

    pub fn disasm_form(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let browser = self.disasm.browser.as_ref()?;
        let (mode, picked, binaries_only) = (browser.mode, browser.picked.clone(), browser.binaries_only);
        let none = Listing::default();
        let listing = browser.listing.as_ref().unwrap_or(&none);
        let typed = browser.filter.read(cx).value().trim().to_lowercase();

        let here = |p: &Place| p.path.eq_ignore_ascii_case(&listing.dir);
        let places = chips().children(listing.places.iter().chain(&listing.drives).enumerate().map(|(i, p)| {
            let to = p.path.clone();
            chip(id("place", i), p.label.clone(), here(p)).on_click(cx.listener(move |this, _, window, cx| this.go_to(to.clone(), window, cx)))
        }));
        let parent = listing.parent_dir.clone();
        let up = button("up", "↑ Up").outline().disabled(parent.is_empty()).on_click(cx.listener(move |this, _, window, cx| this.go_to(parent.clone(), window, cx)));
        // A deep folder keeps its last names in sight.
        let skip = listing.breadcrumbs.len().saturating_sub(4);
        let crumbs = listing.breadcrumbs.iter().enumerate().skip(skip).map(|(i, c)| {
            let to = c.path.clone();
            let last = i + 1 == listing.breadcrumbs.len();
            let name = div().id(("crumb", i)).test_support().aria_label(c.label.clone()).min_w_0().max_w(px(170.)).truncate().cursor_pointer().text_color(rgb(if last { TEXT } else { DIM })).hover(|d| d.text_color(rgb(TEXT))).child(c.label.clone()).on_click(cx.listener(move |this, _, window, cx| this.go_to(to.clone(), window, cx)));
            row().min_w_0().gap_1().when(i > skip, |d| d.child(mono().child("›"))).child(name)
        });
        // The nearest of the folders left out. There the ones above it show.
        let above = skip.checked_sub(1).map(|i| {
            let to = listing.breadcrumbs[i].path.clone();
            let name = div().id("crumbs-above").test_support().aria_label("Folders above").cursor_pointer().text_color(rgb(DIM)).hover(|d| d.text_color(rgb(TEXT))).child("…").on_click(cx.listener(move |this, _, window, cx| this.go_to(to.clone(), window, cx)));
            row().flex_none().gap_1().child(name).child(mono().child("›"))
        });
        let nav = row().gap_2().child(up).child(row().min_w_0().gap_1().font_family(MONO).text_size(px(11.5)).children(above).children(crumbs));
        let kinds = (mode != Mode::Folder).then(|| {
            let kind = |id: &'static str, label: &'static str, only: bool, cx: &mut Context<Self>| {
                part(id, label, binaries_only == only).on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(browser) = &mut this.disasm.browser {
                        browser.binaries_only = only;
                    }
                    cx.notify();
                }))
            };
            segment().child(kind("only-binaries", "Binaries", true, cx)).child(kind("all-files", "All files", false, cx))
        });
        let tools = row().gap_2().child(div().flex_1().child(Input::new(&browser.filter).bg(rgb(INSET)).font_family(MONO))).children(kinds);

        let shown: Vec<_> = listing
            .entries
            .iter()
            .filter(|e| e.is_dir || mode != Mode::Folder && (!binaries_only || e.is_binary))
            .filter(|e| e.name.to_lowercase().contains(&typed))
            .collect();
        let nothing = if browser.listing.is_none() {
            Some("Loading folder…".to_string())
        } else if !listing.error.is_empty() {
            Some(listing.error.clone())
        } else if !shown.is_empty() {
            None
        } else if !typed.is_empty() {
            Some(format!("No matches for \"{typed}\" in this folder."))
        } else if mode == Mode::Folder {
            Some("No subfolders here — click Scan This Folder below to scan this directory.".into())
        } else if binaries_only {
            Some("No binaries or databases in this folder. Switch to All files or open a subfolder.".into())
        } else {
            Some("This folder is empty.".into())
        };
        let color = if listing.error.is_empty() { DIM } else { BAD };
        let nothing = nothing.map(|text| div().p_6().text_center().text_color(rgb(color)).child(text));
        let rows = shown.into_iter().enumerate().map(|(i, e)| {
            let to = e.path.clone();
            let on = picked.as_ref() == Some(&e.path);
            let icon = if e.is_dir { Icon::new(IconName::Folder).text_color(rgb(LIGHT)) } else { Icon::new(IconName::File).text_color(rgb(if e.is_binary { GOOD } else { DIM })) };
            let main = row().flex_1().min_w_0().gap_2().child(icon.small()).child(div().flex_1().min_w_0().truncate().child(e.name.clone()));
            let line = row().id(("file", i)).test_support().aria_label(e.name.clone()).flex_none().gap_2().min_h(px(34.)).px_2().rounded(px(6.)).cursor_pointer().when(on, |d| d.bg(rgb(HOVER))).hover(|d| d.bg(rgb(HOVER)));
            if e.is_dir {
                line.child(main.child(mono().child("›"))).on_click(cx.listener(move |this, click: &ClickEvent, window, cx| if first(click) { this.go_to(to.clone(), window, cx) })).into_any_element()
            } else {
                let take = e.path.clone();
                let quick = button(id("take", i), if mode == Mode::Open { "Open" } else { "Select" }).on_click(cx.listener(move |this, click: &ClickEvent, window, cx| {
                    cx.stop_propagation();
                    if first(click) {
                        this.take(take.clone(), mode == Mode::Open, window, cx);
                    }
                }));
                let ext = e.ext.to_uppercase();
                line.child(main)
                    .children((!ext.is_empty()).then(|| tag(ext).when(e.is_binary, |t| t.text_color(rgb(LIGHT)).border_color(rgb(EDGE)))))
                    .child(mono().flex_none().w(px(64.)).text_right().child(bytes(e.size_bytes)))
                    .child(if on { quick.primary() } else { quick.ghost() })
                    .on_click(cx.listener(move |this, click: &ClickEvent, _, cx| {
                        if let Some(browser) = this.disasm.browser.as_mut().filter(|_| first(click)) {
                            browser.picked = Some(to.clone());
                        }
                        cx.notify();
                    }))
                    .into_any_element()
            }
        });
        // A new folder starts at its top.
        let list = col().id(SharedString::from(format!("files-{}", browser.asked))).h(px(280.)).flex_none().overflow_y_scroll().p_1().rounded(px(8.)).border_1().border_color(rgb(LINE)).bg(rgb(INSET)).children(rows).children(nothing);
        // The backend sends the first 220 folders and 260 files.
        let cut = (listing.folder_count > 220 || listing.file_count > 260).then(|| {
            small().text_color(rgb(WAIT)).child(format!("Only {} of {} folders and {} of {} files are listed. Type a path in the filter and press Enter to go deeper.", listing.folder_count.min(220), listing.folder_count, listing.file_count.min(260), listing.file_count))
        });

        let left = if mode == Mode::Folder {
            format!("{} folder(s) · {} binary file(s) here", listing.folder_count, listing.binary_count)
        } else if let Some(path) = &picked {
            parts(path).0.to_string()
        } else if listing.binary_count > 0 {
            format!("{} binary file(s) in this folder", listing.binary_count)
        } else {
            "Click a folder to open or pick a file".into()
        };
        let open_picked = picked.clone().filter(|_| mode == Mode::Fill).map(|path| {
            button("open-picked", self.open_label(&path)).outline().on_click(cx.listener(move |this, _, window, cx| this.take(path.clone(), true, window, cx)))
        });
        let main = if mode == Mode::Folder {
            let dir = listing.dir.clone();
            button("scan-this", "Scan This Folder").disabled(dir.is_empty()).on_click(cx.listener(move |this, _, window, cx| this.scan(dir.clone(), window, cx)))
        } else {
            let label = match (mode, &picked) {
                (Mode::Open, Some(path)) => self.open_label(path),
                (Mode::Open, None) => "Open",
                _ => "Use File",
            };
            button("use-file", label).disabled(picked.is_none()).on_click(cx.listener(move |this, _, window, cx| {
                if let Some(path) = picked.clone() {
                    this.take(path, mode == Mode::Open, window, cx);
                }
            }))
        };
        let foot = foot().child(small().flex_1().min_w_0().truncate().child(left)).child(self.cancel("Cancel", cx)).children(open_picked).child(main.primary());
        let title = match mode {
            Mode::Folder => "Choose Folder to Scan",
            Mode::Open => "Open a Binary",
            Mode::Fill => "Choose Binary or Database",
        };
        let sub = if listing.dir.is_empty() { "Loading directory…".to_string() } else { listing.dir.clone() };
        let content = body("file-browser").child(places).child(nav).child(tools).child(list).children(cut);
        Some(self.modal(680., title, sub, content, foot, cx))
    }

    /// What a right click anywhere on the page offers.
    pub fn disasm_menu(&self, rows: Rows) -> Rows {
        rows.add("Reverse with OMP", |this, window, cx| this.reverse_typed(window, cx))
    }

    /// What a right click on one of them offers.
    pub fn unit_rows(&self, unit: String, rows: Rows) -> Rows {
        rows.danger("Stop unit", move |this, window, cx| this.stop_unit(unit.clone(), window, cx))
    }
}

#[cfg(test)]
mod tests {
    use super::{Is, OURS, Whose, bytes, listed, missing, nothing, opened, opener, parts, reverse, whose};
    use std::path::Path;

    #[test]
    fn a_list_says_when_there_is_more() {
        assert_eq!([Some(20), Some(21), None].map(|n| listed(n, OURS)), [("Binaries & databases (20)".into(), 20), ("Binaries & databases (the first 20)".into(), 20), ("Binaries & databases".into(), 0)]);
    }

    #[test]
    fn a_path_is_taken_apart() {
        assert_eq!(parts(r"C:\x y\app.Exe"), ("app.Exe", "EXE".to_string(), r"C:\x y"));
        assert_eq!(parts("noext"), ("noext", String::new(), ""));
    }

    #[test]
    fn ida_gets_what_it_can_load_and_the_rest_is_only_shown() {
        let ida = Path::new(r"C:\IDA\ida.exe");
        assert_eq!(opener(Some(ida), r"C:\a\app.exe"), (ida.to_path_buf(), None));
        assert_eq!(opener(Some(ida), r"C:\a\Db.I64"), (ida.to_path_buf(), None));
        let shown = Some("/select,\"C:\\a b\\app.exe\"".to_string());
        assert_eq!(opener(None, "C:/a b/app.exe"), ("explorer.exe".into(), shown));
        assert!(opener(Some(ida), r"C:\a\x.bndb").1.is_some());
        assert!(opener(Some(ida), r"C:\a\run.bat").1.is_some());
    }

    #[test]
    fn a_folder_has_its_own_list_unless_the_vault_belongs_to_it() {
        let home = Path::new(r"D:\people\x");
        let of = |open: &str, vault: &str| whose(Some(open), vault, home, |path| !path.to_string_lossy().starts_with(r"\\"));
        assert_eq!([of(r"D:\repo", r"d:/Repo/"), of(r"D:\repo\tools", r"D:\repo"), of(r"D:\repo", "")], [Whose::State, Whose::Own, Whose::Own]);
        assert_eq!([of(r"D:\", ""), of(r"D:\People\X", ""), of(r"d:/people", ""), of(r"\\nas\share\", ""), of(r"\\nas\share\repo", "")], [Whose::Wide; 5]);
        assert_eq!([of(r"D:\People\X\repo", ""), of(r"D:\Peo", "")], [Whose::Own; 2]);
        assert_eq!(whose(None, r"D:\repo", home, |_| unreachable!()), Whose::State);
        // That there are none is only said of a folder that was looked through.
        assert!(nothing("tools", true, true).starts_with("No executables or databases in tools."));
        assert_eq!([nothing("tools", false, true), nothing("D:", false, false)], ["Looking through tools…", "Not looked through yet."]);
    }

    #[test]
    fn a_file_far_away_is_asked_for_only_if_its_folder_answers() {
        let far = Path::new(r"\\nas\builds\demo.exe");
        let ask = |is: Is| missing(far, false, |folder| { assert_eq!(folder, Path::new(r"\\nas\builds\")); is }, |_| { assert_eq!(is, Is::There); true });
        assert_eq!(ask(Is::There), None);
        assert!(ask(Is::Away).unwrap().contains("does not answer") && ask(Is::Gone).unwrap().contains("is gone"));
        assert_eq!(missing(far, false, |_| Is::There, |_| false).unwrap(), r"File not found: \\nas\builds\demo.exe");
        // One on this PC needs no such look, and one that is no full path is never asked for.
        assert_eq!(missing(&std::env::current_exe().unwrap(), true, |_| unreachable!(), Path::is_file), None);
        assert!(missing(Path::new("/select"), true, |_| unreachable!(), |_| unreachable!()).unwrap().starts_with("File not found"));
    }

    #[test]
    fn sizes_and_agents_read_right() {
        assert_eq!((bytes(900), bytes(2048), bytes(5 << 20), bytes(3 << 30)), ("900 B".into(), "2 KB".into(), "5.0 MB".into(), "3.00 GB".into()));
        assert_eq!(reverse(Some(r"C:\a\demo.dll")).task, "reverse-demo.dll");
        assert!(reverse(None).prompt.is_empty() && reverse(None).opens.is_none());
        assert_eq!(reverse(Some(r"C:\a\demo.dll")).opens.as_deref(), Some(r"C:\a\demo.dll"));
        assert!(opened(Some("Ghidra"), r"C:\a\demo.dll", false).starts_with("Ghidra works on demo.dll in"));
        assert!(opened(Some("IDA"), r"C:\a\demo.I64", false).contains("Close it in IDA first"));
        assert!(opened(Some("IDA"), r"C:\a\demo.bndb", false).starts_with("Binary Ninja opens this database itself, not a copy"));
        assert!(opened(Some("IDA"), "a.dll", true).starts_with("With \"Only read\"") && opened(None, "a.dll", false).starts_with("No disassembler"));
    }
}
