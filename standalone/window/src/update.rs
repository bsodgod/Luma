//! Newer versions of Luma: the button "Relaunch to update" at the foot of the sidebar. Luma asks GitHub now and then whether
//! there is a newer release. A press loads it, and once Luma has ended, the new program takes the place of the old one and
//! starts. What the person has lies in their user folder and is not touched. Only a Luma that came out of a release does
//! this: one that somebody built is theirs to build again.

use crate::features::{BARE, Feature};
use crate::keep::Kept;
use crate::look::*;
use crate::phone::gate::{hash, hex};
use crate::{Luma, desk, doors, hub, link, settings};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::Disableable as _;
use gpui_kit::component::switch::Switch;
use gpui_kit::prelude::*;
use gpui_kit::*;
use serde::{Deserialize, Serialize};
use std::fs;
use std::os::windows::process::CommandExt as _;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

pub const FEATURE: Feature = Feature {
    id: "update",
    start: Some(Luma::update_start),
    beat: Some(Luma::update_beat),
    settings: &[(crate::settings::Part::About, Luma::update_setting)],
    deeds: &[("update-look", "Look for a newer Luma", "", |this, window, cx| this.update_ask(true, window, cx))],
    ..BARE
};

const OWN: &str = env!("CARGO_PKG_VERSION");
const NEWEST: &str = "https://api.github.com/repos/bsodgod/Luma/releases/latest";
/// All that is loaded lies below this.
const FILES: &str = "https://github.com/bsodgod/Luma/releases/download/";
const EVERY: Duration = Duration::from_secs(3600);
/// After GitHub could not be asked.
const AGAIN: Duration = Duration::from_secs(30 * 60);
/// In bytes. A release has about 20 MB.
const LARGEST: u64 = 300_000_000;
/// The folder beside the program in which the new one is made ready, and where the old one lies until the new one runs.
const PLACE: &str = ".update";

type Version = [u32; 3];

/// What the choice and the last update leave for the next start.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Memory {
    off: bool,
    /// The version that a person updated from, until the next start said that it worked.
    from: String,
    /// Why the last update did not work.
    wrong: String,
}

/// A release that is newer than this program.
#[derive(Clone, Debug, PartialEq)]
struct Newer {
    version: String,
    url: String,
    size: u64,
    /// The SHA-256 that GitHub took of the file when it was put there.
    sum: String,
}

#[derive(Default)]
enum Step {
    #[default]
    Waits,
    /// So many percent are here.
    Loads(u64),
    /// It lies ready, and only Luma's end is needed.
    Ready,
}

pub struct Update {
    kept: Kept<Memory>,
    /// The folder out of the zip in which this program lies.
    folder: Option<PathBuf>,
    newer: Option<Newer>,
    step: Step,
    /// When GitHub is asked next.
    next: Instant,
    asking: bool,
    /// What the last question led to, for the settings.
    told: String,
    /// What came of the last update, until the window can say it.
    came: Option<Result<String, String>>,
}

impl Update {
    pub fn new() -> Self {
        Self { kept: Kept::load("update"), folder: std::env::current_exe().ok().and_then(|own| packed(&own)), newer: None, step: Step::Waits, next: Instant::now(), asking: false, told: String::new(), came: None }
    }
}

/// The folder of a program that came out of a release. A folder with the source has no START.txt at that place.
fn packed(own: &Path) -> Option<PathBuf> {
    let folder = own.parent()?;
    let named = own.file_name().is_some_and(|name| name.eq_ignore_ascii_case("Luma.exe"));
    (named && whole(folder)).then(|| folder.into())
}

/// Whether all that Luma needs lies in a folder.
fn whole(folder: &Path) -> bool {
    ["Luma.exe", "START.txt", hub::SCRIPT].iter().all(|name| folder.join(name).is_file())
}

fn version(text: &str) -> Option<Version> {
    let parts: Vec<u32> = text.split('.').map(|n| n.parse().ok().filter(|_| n.bytes().all(|b| b.is_ascii_digit()))).collect::<Option<_>>()?;
    parts.try_into().ok()
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    size: u64,
    digest: Option<String>,
    browser_download_url: String,
}

/// The release in GitHub's answer if it is newer than `own` and can be checked. An answer that makes no sense is an error.
fn read(said: &[u8], own: &str, files: &str) -> Result<Option<Newer>, String> {
    let release: Release = serde_json::from_slice(said).map_err(|_| "GitHub's answer makes no sense.")?;
    let Some(name) = release.tag_name.strip_prefix("window-v") else { return Ok(None) };
    let (Some(new), Some(old)) = (version(name), version(own)) else { return Ok(None) };
    if new <= old || release.draft || release.prerelease {
        return Ok(None);
    }
    let file = format!("Luma-{name}.zip");
    let Some(asset) = release.assets.into_iter().find(|a| a.name == file) else { return Ok(None) };
    let sum = asset.digest.as_deref().and_then(|d| d.strip_prefix("sha256:")).filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()));
    let good = asset.browser_download_url == format!("{files}{}/{file}", release.tag_name) && (1..=LARGEST).contains(&asset.size);
    Ok(sum.filter(|_| good).map(|sum| Newer { version: name.into(), sum: sum.to_ascii_lowercase(), size: asset.size, url: asset.browser_download_url }))
}

/// A stand-in for GitHub, for tests alone.
fn stand_in() -> Option<String> {
    std::env::var("LUMA_TEST_UPDATES").ok().filter(|_| cfg!(feature = "driver"))
}

/// A program that Windows brings along, by its whole path, so that none of the same name is taken for it.
pub fn of_windows(name: &str) -> Command {
    let windows = std::env::var_os("SystemRoot").map_or_else(|| PathBuf::from(r"C:\Windows"), PathBuf::from);
    let mut command = Command::new(windows.join("System32").join(name));
    command.creation_flags(CREATE_NO_WINDOW);
    command
}

/// Windows' own curl. It reads no settings of the person's, and goes nowhere without encryption.
fn curl(most: u64) -> Command {
    let (mut command, only) = (of_windows("curl.exe"), if stand_in().is_some() { "=http" } else { "=https" });
    command.args(["-q", "-sS", "--fail", "--location", "--max-redirs", "5", "--proto", only, "--proto-redir", only, "--connect-timeout", "20", "--user-agent", "Luma", "--max-filesize"]).arg(most.to_string());
    command
}

fn ask() -> Result<Option<Newer>, String> {
    let (from, files) = stand_in().map_or((NEWEST.into(), FILES.into()), |at| (format!("{at}/latest"), format!("{at}/download/")));
    let mut command = curl(2_000_000);
    command.args(["--max-time", "30", "-H", "Accept: application/vnd.github+json", &from]);
    let said = hub::finish_tied(command, Duration::from_secs(40)).map_err(|e| format!("GitHub could not be asked: {e}"))?;
    if !said.status.success() {
        return Err("GitHub could not be reached. Try again later.".into());
    }
    read(&said.stdout, OWN, &files)
}

/// What the person is told of GitHub's answer. A program built from its source has no button.
fn found(newer: Option<&Newer>, packed: bool) -> String {
    match newer {
        None => format!("Luma {OWN} is the newest."),
        Some(n) if packed => format!("Luma {} is there. \"Relaunch to update\" stands at the foot of the sidebar.", n.version),
        Some(n) => format!("Luma {} is there. This one was built from its source, so it is renewed by building it again.", n.version),
    }
}

fn part(folder: &Path) -> PathBuf {
    folder.join(PLACE).join("luma.zip")
}

/// Loads it, checks it, and unpacks it beside the program. Nothing of the old one is touched yet.
fn prepare(folder: &Path, newer: &Newer) -> Result<(), String> {
    let place = folder.join(PLACE);
    clear(folder);
    let shut = |e: std::io::Error| format!("Luma cannot write into its own folder {}: {e}", folder.display());
    fs::create_dir(&place).map_err(shut)?;
    // Whether the old one can be moved is better known now than after Luma ended.
    let (own, aside) = (folder.join("START.txt"), folder.join("START.txt.moved"));
    fs::rename(&own, &aside).and_then(|()| fs::rename(&aside, &own)).map_err(shut)?;
    let done = (|| {
        let zip = part(folder);
        let mut command = curl(newer.size);
        command.args(["--speed-limit", "1000", "--speed-time", "60", "-o"]).arg(&zip).arg(&newer.url);
        let said = hub::finish_tied(command, Duration::from_secs(3600)).map_err(|e| format!("The new version could not be loaded: {e}"))?;
        if !said.status.success() {
            return Err(format!("The new version could not be loaded. {}", String::from_utf8_lossy(&said.stderr).lines().next().unwrap_or_default()));
        }
        let bytes = fs::read(&zip).map_err(|e| format!("The new version could not be read: {e}"))?;
        if bytes.len() as u64 != newer.size || hash(&bytes).is_none_or(|sum| hex(&sum) != newer.sum) {
            return Err("What was loaded is not what GitHub has, so it was thrown away. Try again later.".into());
        }
        let new = place.join("new");
        fs::create_dir(&new).map_err(shut)?;
        let mut command = of_windows("tar.exe");
        command.arg("-x").arg("-f").arg(&zip).arg("-C").arg(&new);
        let said = hub::finish_tied(command, Duration::from_secs(300)).map_err(|e| format!("The new version could not be unpacked: {e}"))?;
        if !said.status.success() || !whole(&new.join("Luma")) {
            return Err("The new version could not be unpacked whole. Is the disk full?".into());
        }
        let _ = fs::remove_file(zip);
        Ok(())
    })();
    if done.is_err() {
        clear(folder);
    }
    done
}

/// Takes away what an update left.
fn clear(folder: &Path) {
    let _ = fs::remove_dir_all(folder.join(PLACE));
}

/// A virus scanner may hold a new file for a moment.
fn rename(from: &Path, to: &Path) -> std::io::Result<()> {
    let mut last = fs::rename(from, to);
    for _ in 0..15 {
        if last.is_ok() {
            break;
        }
        std::thread::sleep(Duration::from_millis(200));
        last = fs::rename(from, to);
    }
    last
}

/// Puts all of the new one in the place of the old one, or leaves everything as it was. What else lies in the folder stays.
/// Gives what was moved, so that it can be taken back.
fn swap(folder: &Path) -> Result<Vec<(PathBuf, PathBuf)>, String> {
    let (new, old) = (folder.join(PLACE).join("new").join("Luma"), folder.join(PLACE).join("old"));
    let mut moved = vec![];
    let done = (|| {
        fs::create_dir_all(&old)?;
        for entry in fs::read_dir(&new)? {
            let name = entry?.file_name();
            let (here, aside) = (folder.join(&name), old.join(&name));
            if here.exists() {
                rename(&here, &aside)?;
                moved.push((here.clone(), aside));
            }
            rename(&new.join(&name), &here)?;
            moved.push((new.join(&name), here));
        }
        std::io::Result::Ok(())
    })();
    match done {
        Ok(()) => Ok(moved),
        Err(error) => {
            back(moved);
            Err(format!("The old version is still there, for its files could not be moved: {error}"))
        }
    }
}

/// Takes the steps of `swap` back, the last one first.
fn back(moved: Vec<(PathBuf, PathBuf)>) {
    for (from, to) in moved.into_iter().rev() {
        let _ = rename(&to, &from);
    }
}

/// The folder whose new version is to start once this one has ended.
static NEXT: Mutex<Option<PathBuf>> = Mutex::new(None);

/// The very last thing that Luma does. Without a press on the button it does nothing.
pub fn finish() {
    let Some(folder) = NEXT.lock().unwrap_or_else(|e| e.into_inner()).take() else { return };
    let mut memory = Kept::<Memory>::load("update");
    (memory.now.from, memory.now.wrong) = (OWN.into(), String::new());
    let program = folder.join("Luma.exe");
    let start = || doors::renewed(&program).map_err(|e| format!("The new version did not start, so the old one is back: {e}"));
    // What lies in `core` cannot be moved while it runs.
    link::end_all();
    let moved = swap(&folder);
    // Said before it starts, as the new one reads it.
    if let Err(why) = &moved {
        memory.now.wrong = why.clone();
    }
    let _ = memory.save();
    if let (Err(why), Ok(moved)) = (start(), moved) {
        back(moved);
        memory.now.wrong = why;
        let _ = memory.save();
        let _ = start();
    }
}

impl Luma {
    fn update_start(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let update = &mut self.parts.update;
        let Some(folder) = update.folder.clone() else { return };
        cx.background_spawn(async move { clear(&folder) }).detach();
        let (from, wrong) = (std::mem::take(&mut update.kept.now.from), std::mem::take(&mut update.kept.now.wrong));
        if from.is_empty() {
            return;
        }
        let _ = update.kept.save();
        // The window is not whole yet, and takes no message.
        update.came = if wrong.is_empty() { (from != OWN).then(|| Ok(format!("Luma is now {OWN}."))) } else { Some(Err(wrong)) };
    }

    fn update_beat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.parts.update.came.take() {
            Some(Ok(told)) => self.say(told, window, cx),
            Some(Err(why)) => self.fail(why, window, cx),
            None => {}
        }
        let update = &self.parts.update;
        if update.folder.is_some() && !update.kept.now.off && Instant::now() >= update.next && matches!(update.step, Step::Waits) {
            self.update_ask(false, window, cx);
        }
    }

    /// Asks GitHub. If the `person` wants to know, they are told what came of it.
    fn update_ask(&mut self, person: bool, window: &mut Window, cx: &mut Context<Self>) {
        let update = &mut self.parts.update;
        if update.asking || !matches!(update.step, Step::Waits) {
            return;
        }
        update.asking = true;
        cx.notify();
        let asked = cx.background_spawn(async { ask() });
        cx.spawn_in(window, async move |this, cx| {
            let came = asked.await;
            let _ = this.update_in(cx, |this, window, cx| {
                let update = &mut this.parts.update;
                (update.asking, update.next) = (false, Instant::now() + if came.is_ok() { EVERY } else { AGAIN });
                let told = came.map(|newer| {
                    let told = found(newer.as_ref(), update.folder.is_some());
                    // One that is being loaded by now stays the one it is. One built from its source cannot be exchanged.
                    if matches!(update.step, Step::Waits) && update.folder.is_some() {
                        update.newer = newer;
                    }
                    told
                });
                update.told = told.clone().unwrap_or_else(|why| why);
                match told {
                    _ if !person => {}
                    Ok(told) => this.say(told, window, cx),
                    Err(why) => this.fail(why, window, cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The button was pressed: loads the new version, and goes on to it.
    fn update_go(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let update = &mut self.parts.update;
        let (Some(folder), Some(newer)) = (update.folder.clone(), update.newer.clone()) else { return };
        match update.step {
            Step::Loads(_) => return,
            Step::Ready => return self.update_relaunch(window, cx),
            Step::Waits => update.step = Step::Loads(0),
        }
        cx.notify();
        let (zip, size) = (part(&folder), newer.size);
        let loaded = cx.background_spawn(async move { prepare(&folder, &newer) });
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(300)).await;
                let got = fs::metadata(&zip).map_or(0, |m| m.len() * 100 / size.max(1)).min(100);
                let goes = this.update(cx, |this, cx| {
                    let Step::Loads(shown) = &mut this.parts.update.step else { return false };
                    if got > *shown {
                        *shown = got;
                        cx.notify();
                    }
                    true
                });
                if !goes.unwrap_or(false) {
                    break;
                }
            }
        })
        .detach();
        cx.spawn_in(window, async move |this, cx| {
            let came = loaded.await;
            let _ = this.update_in(cx, |this, window, cx| {
                cx.notify();
                match came {
                    Ok(()) => {
                        this.parts.update.step = Step::Ready;
                        this.update_relaunch(window, cx);
                    }
                    Err(why) => {
                        this.parts.update.step = Step::Waits;
                        this.fail(why, window, cx);
                    }
                }
            });
        })
        .detach();
    }

    /// Ends Luma for the new version. If that would stop or lose something it asks first, and a no leaves the button there.
    fn update_relaunch(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.may_end(true, window, cx) {
            window.remove_window();
        } else {
            desk::come_back(window, cx);
        }
    }

    /// From here on the end of Luma leads to the new version.
    pub fn update_next(&self) {
        *NEXT.lock().unwrap_or_else(|e| e.into_inner()) = self.parts.update.folder.clone();
    }

    /// At the foot of the sidebar, as long as there is a newer version. Only its sign has room in a narrow one.
    pub fn update_button(&self, narrow: bool, cx: &mut Context<Self>) -> Option<AnyElement> {
        let update = &self.parts.update;
        let newer = update.newer.as_ref()?;
        let loads = if let Step::Loads(got) = update.step { Some(got) } else { None };
        let words = loads.map_or("Relaunch to update".into(), |got| if got < 100 { format!("Loading, {got} %") } else { "Unpacking…".into() });
        // A slim sidebar would cut the long one off.
        let shown = if loads.is_none() && Room::now().rail() < 180. { "Update".into() } else { words.clone() };
        let about = format!("Luma {} is there, and this is {OWN}. Your chats, sign-ins and settings stay.", newer.version);
        let one = Button::new("update").primary().icon(gpui_kit::component::IconName::RefreshCw).tooltip(about).accessibility_label(words).disabled(loads.is_some()).on_click(cx.listener(|this, _, window, cx| this.update_go(window, cx)));
        Some(if narrow { row().justify_center().py(px(8.)).child(one).into_any_element() } else { div().px(px(10.)).pt(px(8.)).child(one.label(shown).w_full()).into_any_element() })
    }

    fn update_setting(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let update = &self.parts.update;
        let now = match update.step {
            Step::Waits if update.asking => "Asking GitHub…".into(),
            Step::Waits if update.told.is_empty() => format!("This is Luma {OWN}."),
            Step::Waits => update.told.clone(),
            Step::Loads(_) => "The new version is being loaded.".into(),
            Step::Ready => "The new version is ready. \"Relaunch to update\" starts it.".into(),
        };
        let look = Button::new("update-now").label("Check now").disabled(update.asking || !matches!(update.step, Step::Waits)).on_click(cx.listener(|this, _, window, cx| this.update_ask(true, window, cx)));
        let look = settings::entry_line("Check for updates", now, look);
        if update.folder.is_none() {
            return Some(look.into_any_element());
        }
        let on = Switch::new("update-on").checked(!update.kept.now.off).on_click(cx.listener(|this, on: &bool, window, cx| {
            let update = &mut this.parts.update;
            update.kept.now.off = !*on;
            // What it knows already goes too, unless it is on its way.
            if !*on && matches!(update.step, Step::Waits) {
                update.newer = None;
            }
            update.next = Instant::now();
            if let Err(why) = update.kept.save() {
                this.fail(why, window, cx);
            }
            cx.notify();
        }));
        let on = settings::entry_more("Look for updates", "Nothing is installed before you say so.", "Luma asks GitHub at the start and every hour. If there is a newer one, \"Relaunch to update\" stands at the foot of the sidebar, and nothing is loaded before you press it.", on);
        Some(col().child(on).child(look).into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use super::{FILES, Newer, PLACE, back, packed, read, swap, version};
    use serde_json::json;
    use std::fs;
    use std::path::{Path, PathBuf};

    fn release(tag: &str, change: impl Fn(&mut serde_json::Value)) -> Vec<u8> {
        let name = format!("Luma-{}.zip", tag.trim_start_matches("window-v"));
        let mut all = json!({ "tag_name": tag, "draft": false, "prerelease": false, "assets": [
            { "name": format!("{name}.sha256.txt"), "size": 66, "digest": format!("sha256:{}", "0".repeat(64)), "browser_download_url": format!("{FILES}{tag}/{name}.sha256.txt") },
            { "name": name, "size": 20, "digest": format!("sha256:{}", "aB".repeat(32)), "browser_download_url": format!("{FILES}{tag}/{name}") },
        ] });
        change(&mut all);
        all.to_string().into_bytes()
    }

    #[test]
    fn only_a_newer_release_that_can_be_checked_is_offered() {
        let of = |tag: &str| read(&release(tag, |_| {}), "0.3.0", FILES).unwrap().map(|n| n.version);
        assert_eq!(["window-v0.3.1", "window-v0.10.0", "window-v1.0.0"].map(of), ["0.3.1", "0.10.0", "1.0.0"].map(|v| Some(v.to_string())));
        assert_eq!(["window-v0.3.0", "window-v0.2.9", "v0.4.0", "window-v0.4", "window-v0.4.0-beta", "window-v+1.0.0", "window-v../../x"].map(of), [const { None::<String> }; 7]);
        assert_eq!(read(&release("window-v0.4.0", |_| {}), "0.3.0", FILES), Ok(Some(Newer { version: "0.4.0".into(), url: format!("{FILES}window-v0.4.0/Luma-0.4.0.zip"), size: 20, sum: "ab".repeat(32) })));
        let changes: [fn(&mut serde_json::Value); 9] = [
            |r| r["draft"] = json!(true),
            |r| r["prerelease"] = json!(true),
            |r| r["assets"] = json!([]),
            |r| r["assets"][1]["digest"] = json!(null),
            |r| r["assets"][1]["digest"] = json!("sha256:abc"),
            |r| r["assets"][1]["digest"] = json!(format!("md5:{}", "a".repeat(64))),
            |r| r["assets"][1]["size"] = json!(0),
            |r| r["assets"][1]["size"] = json!(9_000_000_000u64),
            |r| r["assets"][1]["browser_download_url"] = json!("https://elsewhere.example/Luma-0.4.0.zip"),
        ];
        for (n, change) in changes.into_iter().enumerate() {
            assert_eq!(read(&release("window-v0.4.0", change), "0.3.0", FILES), Ok(None), "{n}");
        }
        assert!(read(b"<html>", "0.3.0", FILES).is_err() && read(b"{\"message\":\"rate limit\"}", "0.3.0", FILES).is_err());
        assert_eq!((version("0.3.0"), version("1.2"), version("1.2.3.4"), version("")), (Some([0, 3, 0]), None, None, None));
    }

    struct Folder(PathBuf);

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn put(folder: &Path, name: &str, text: &str) {
        let file = folder.join(name);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
    }

    /// A folder with an old version, and a new one that lies ready in it.
    fn made() -> Folder {
        let folder = Folder(std::env::temp_dir().join(format!("luma-update-{}", uuid::Uuid::new_v4())));
        let new = folder.0.join(PLACE).join("new").join("Luma");
        for (at, text) in [(&folder.0, "old"), (&new, "new")] {
            for name in ["Luma.exe", "START.txt", "core/mcp-app/dist/hub-rpc.mjs"] {
                put(at, name, text);
            }
        }
        put(&folder.0, "core/gone.mjs", "old");
        put(&folder.0, "mine.txt", "mine");
        put(&new, "more/new.txt", "new");
        folder
    }

    #[test]
    fn the_new_version_takes_the_place_of_the_old_one_and_can_be_taken_back() {
        let folder = made();
        let said = |name: &str| fs::read_to_string(folder.0.join(name)).unwrap_or_default();
        let all = || ["Luma.exe", "START.txt", "core/mcp-app/dist/hub-rpc.mjs", "core/gone.mjs", "more/new.txt", "mine.txt"].map(said);
        let moved = swap(&folder.0).unwrap();
        assert_eq!(all(), ["new", "new", "new", "", "new", "mine"]);
        back(moved);
        assert_eq!(all(), ["old", "old", "old", "old", "", "mine"]);
    }

    #[test]
    fn a_file_that_cannot_be_moved_leaves_the_old_version_whole() {
        use std::os::windows::fs::OpenOptionsExt as _;
        let folder = made();
        // Nobody else may touch it while it is open.
        let held = fs::OpenOptions::new().read(true).share_mode(1).open(folder.0.join("START.txt")).unwrap();
        assert!(swap(&folder.0).is_err());
        drop(held);
        let said = |name: &str| fs::read_to_string(folder.0.join(name)).unwrap_or_default();
        assert_eq!(["Luma.exe", "START.txt", "core/gone.mjs", "more/new.txt", "mine.txt"].map(said), ["old", "old", "old", "", "mine"]);
    }

    #[test]
    fn only_a_luma_out_of_a_release_renews_itself() {
        let folder = made();
        assert_eq!(packed(&folder.0.join("Luma.exe")), Some(folder.0.clone()));
        assert_eq!(packed(&folder.0.join("other.exe")), None);
        fs::remove_file(folder.0.join("START.txt")).unwrap();
        assert_eq!(packed(&folder.0.join("Luma.exe")), None);
        assert_eq!(packed(&std::env::current_exe().unwrap()), None);
    }
}
