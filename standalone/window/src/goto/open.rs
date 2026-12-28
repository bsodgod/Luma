//! The windows of IDA that are open, and which of them a place belongs to. The plugin in each IDA (`doors/ida_luma.py`)
//! keeps a small file with where its cursor stands, and looks for another one that says where to go. Nothing here starts IDA.

use super::spots::{At, Place, Prog, hex, same_file};
use crate::keep;
use crate::omp::plain;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use windows_sys::Win32::Foundation::{HWND, LPARAM};
use windows_sys::Win32::UI::WindowsAndMessaging::{EnumWindows, GW_OWNER, GetWindow, GetWindowTextLengthW, GetWindowThreadProcessId, IsIconic, IsWindowVisible, SW_RESTORE, SetForegroundWindow, ShowWindowAsync};
use windows_sys::core::BOOL;

/// How long IDA may take to see where it should go. While it works on something it does not look.
pub const PATIENCE: Duration = Duration::from_secs(3);
/// How long somebody may hold the file with the request, so that it cannot be taken back.
const HELD: Duration = Duration::from_secs(1);
/// How long it may take to say whether it went. It may have to decompile the function first.
pub const ANSWER: Duration = Duration::from_secs(10);
/// So many answers of the person's are remembered.
const PICKS: usize = 100;
/// What the file of an IDA may be long at most.
const LONGEST: u64 = 64 << 10;

/// The files of one of the two plugins: the ending of the one that it holds as long as IDA runs, and those of the others that
/// can be left behind.
pub struct Files {
    pub held: &'static str,
    pub others: &'static [&'static str],
}

const SHOWS: Files = Files { held: "json", others: &["go", "go.part"] };

/// The folder with the files, which the plugin makes.
pub fn folder() -> PathBuf {
    crate::hub::home().join("ida-windows")
}

/// A program that is open in IDA.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Here {
    pub pid: u32,
    pub program: String,
    /// The whole path.
    pub database: String,
    /// The first 12 letters of the program's SHA-256, or "".
    pub sum: String,
    pub base: u64,
    pub min: u64,
    pub end: u64,
    /// Where the cursor stands. The largest number there is means nowhere.
    pub ea: u64,
    /// The function it stands in, or "", and where that starts.
    pub name: String,
    pub start: u64,
    /// The line there, as IDA shows it.
    pub line: String,
    /// The last request it took, and whether it could go there.
    pub went: String,
    pub ok: bool,
    /// When the database was saved last, in milliseconds. Only the plugin that writes into it tells that.
    pub saved: u64,
    /// The version of that plugin, or 0.
    pub v: u64,
    /// Its file made no sense at the last look, so this is from the one before.
    pub old: bool,
    /// Another build was seen at the same path, so the path alone does not tell which one is meant.
    pub anew: bool,
}

impl Here {
    /// What the plugin wrote. Another program could have written it too, so no more than plain lines come out of it.
    fn read(pid: u32, text: &[u8]) -> Option<Self> {
        let said: Value = serde_json::from_slice(text).ok()?;
        let word = |name: &str, most: usize| plain(&said[name].as_str().unwrap_or_default().split_whitespace().collect::<Vec<_>>().join(" ")).chars().take(most).collect::<String>();
        let number = |name: &str| said[name].as_str().and_then(hex);
        let here = Self {
            pid,
            program: word("program", 200),
            database: said["database"].as_str().filter(|path| *path == plain(path)).unwrap_or_default().into(),
            sum: word("sum", 12).to_lowercase(),
            base: number("base")?,
            min: number("min")?,
            end: number("end")?,
            ea: number("ea").unwrap_or(u64::MAX),
            name: word("name", 200),
            start: number("start").unwrap_or(0),
            line: word("line", 200),
            went: word("went", 100),
            ok: said["ok"] == true,
            saved: said["saved"].as_u64().unwrap_or(0),
            v: said["v"].as_u64().unwrap_or(0),
            ..Default::default()
        };
        (!here.database.is_empty()).then_some(here)
    }

    pub fn prog(&self) -> Prog {
        Prog { program: self.program.clone(), sum: self.sum.clone(), database: self.database.clone(), base: self.base, end: self.end }
    }

    /// Where a place would be here. A number can be from a database of this program that begins somewhere else, and only for
    /// those in `chat` that is known. In another program it stays the number that it is.
    fn ea_of(&self, place: &Place, chat: &[Prog]) -> Option<u64> {
        let from = |base: u64, ea: u64| ea.checked_sub(base)?.checked_add(self.base);
        match place.at {
            At::Rva(rva) => self.base.checked_add(rva),
            At::Ea { ea, base: 0 } => chat.iter().find(|p| p.holds(ea) && (self.fits(p) || p.program.eq_ignore_ascii_case(&self.program))).map_or(Some(ea), |p| from(p.base, ea)),
            At::Ea { ea, base } => from(base, ea),
        }
    }

    /// The same if it is in it.
    fn has(&self, place: &Place, chat: &[Prog]) -> Option<u64> {
        self.ea_of(place, chat).filter(|ea| (self.min..self.end).contains(ea))
    }

    /// Whether a place is from this very program. The checksum decides, whatever the files are called. A name never does.
    pub(super) fn fits(&self, wanted: &Prog) -> bool {
        if wanted.sum.is_empty() || self.sum.is_empty() { !self.anew && same_file(&wanted.database, &self.database) } else { wanted.sum == self.sum }
    }

    /// Whether it surely is another program or another build. What is known of neither does not count.
    fn differs(&self, from: &Prog) -> bool {
        if from.sum.is_empty() || self.sum.is_empty() { !from.program.is_empty() && !from.program.eq_ignore_ascii_case(&self.program) && !same_file(&from.database, &self.database) } else { from.sum != self.sum }
    }
}

/// What the person answered to the question which program something is from.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Pick {
    pub about: String,
    pub sum: String,
    pub database: String,
}

impl Pick {
    fn prog(&self) -> Prog {
        Prog { sum: self.sum.clone(), database: self.database.clone(), ..Default::default() }
    }
}

/// How it is known that a window is the right one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum By {
    Itself,
    /// The person said so before. `other`: the place surely is from another program or build.
    Answer { other: bool },
    /// Something is called so there, but what it was clicked in is about another program or build.
    Name,
}

/// Why the person has to say it. The text is what is wanted, such as "game.exe 1.0.3 3f2a9c01b7de".
#[derive(Clone, Debug, PartialEq)]
pub enum Why {
    /// Nothing says which program.
    Program,
    /// Its name is known, but not which one of that name.
    Build(String),
    /// It is known and not open.
    Closed(String),
    /// It could be from more than one.
    Several,
}

#[derive(Debug, PartialEq)]
pub enum Choice {
    /// To this address in the open one at this place.
    Go { at: usize, ea: u64, by: By },
    Ask(Why),
    Outside { at: usize, ea: u64 },
    Nothing,
}

/// The programs that a place may be from.
fn wanted(place: &Place, chat: &[Prog]) -> Vec<Prog> {
    let own = place.prog();
    let some = |of: &dyn Fn(&Prog) -> bool| chat.iter().filter(|p| of(p)).cloned().collect::<Vec<_>>();
    let all = match place.at {
        _ if !own.sum.is_empty() || !own.database.is_empty() => vec![],
        // "game.exe+0x10" in a chat that knows which one that is.
        _ if !own.program.is_empty() => some(&|p| place.loose() && p.program.eq_ignore_ascii_case(&own.program)),
        // A number, which has no more than the chat it stands in. Where the addresses of some programs lie is not known.
        At::Ea { ea, .. } => some(&|p| p.end == 0 || p.holds(ea)),
        At::Rva(_) => vec![],
    };
    match all.is_empty() {
        false => all,
        true if own == Prog::default() => chat.to_vec(),
        true => vec![own],
    }
}

fn alone(all: &[Prog]) -> bool {
    all.windows(2).all(|two| two[0].same(&two[1]))
}

/// The open one with this program. Of two it is the one with the same database, and else the one that was used last.
fn window(open: &[Here], prog: &Prog) -> Option<usize> {
    let fits = || (0..open.len()).filter(|at| open[*at].fits(prog));
    fits().find(|at| same_file(&open[*at].database, &prog.database)).or_else(|| fits().next())
}

/// Whether an answer that is about this window counts for a place. One for the numbers of a chat also tells
/// which "game.exe" that chat means.
fn counts(pick: &Pick, place: &Place, here: &Here) -> bool {
    let named = || here.program.eq_ignore_ascii_case(&place.program) && place.about.strip_suffix(&*place.program.to_lowercase()).is_some_and(|rest| rest.trim_end() == pick.about);
    pick.about == place.about || place.loose() && !place.program.is_empty() && named()
}

/// Finds the window for a place. A name can stand at several, one for each build it is known in. `chat`: the programs that
/// the text with it is about.
pub fn choose(place: &[Place], chat: &[Prog], picks: &[Pick], open: &[Here]) -> Choice {
    if open.is_empty() {
        return Choice::Nothing;
    }
    let all: Vec<(usize, Prog)> = place.iter().enumerate().flat_map(|(i, p)| wanted(p, chat).into_iter().map(move |w| (i, w))).collect();
    let outside = |i: usize, at: usize| Choice::Outside { at, ea: open[at].ea_of(&place[i], chat).unwrap_or_else(|| place[i].number()) };
    let mut fits: Vec<(usize, usize, &Prog)> = all.iter().filter_map(|(i, w)| Some((*i, window(open, w)?, w))).collect();
    // A number means something else in each program. What a name means in each is known, so only the open ones count there.
    let (named, one) = (place.len() > 1, |fits: &[(usize, usize, &Prog)]| alone(&fits.iter().map(|f| open[f.1].prog()).collect::<Vec<_>>()));
    let several = if named { !one(&fits) } else { !alone(&all.iter().map(|w| w.1.clone()).collect::<Vec<_>>()) };
    if named && several {
        fits.retain(|f| chat.iter().any(|c| c.same(f.2)));
    }
    if let Some((i, at, _)) = fits.first().copied().filter(|_| !several || named && one(&fits)) {
        let by = if !chat.is_empty() && chat.iter().all(|p| open[at].differs(p)) { By::Name } else { By::Itself };
        return open[at].has(&place[i], chat).map_or_else(|| outside(i, at), |ea| Choice::Go { at, ea, by });
    }
    let picked = || picks.iter().rev().filter_map(|k| {
        let at = window(open, &k.prog())?;
        Some((place.iter().position(|p| counts(k, p, &open[at]))?, at))
    });
    if let Some((i, at, ea)) = picked().find_map(|(i, at)| Some((i, at, open[at].has(&place[i], chat)?))) {
        let mut own = all.iter().filter(|(of, _)| *of == i).map(|(_, w)| w).peekable();
        return Choice::Go { at, ea, by: By::Answer { other: own.peek().is_some() && own.all(|w| open[at].differs(w)) } };
    }
    // An answer from before is none for what is not in that one, as long as it is in another.
    if let Some((i, at)) = picked().next().filter(|_| open.iter().all(|h| within(place, chat, h).is_none())) {
        return outside(i, at);
    }
    Choice::Ask(match all.first() {
        None => Why::Program,
        _ if several => Why::Several,
        Some((i, one)) => {
            let build = if place[*i].build.is_empty() { &one.sum } else { &place[*i].build };
            let name = format!("{} {build}", if one.program.is_empty() { &one.database } else { &one.program }).trim_end().to_string();
            let path = one.database.contains(['/', '\\']) && !open.iter().any(|h| h.anew && same_file(&h.database, &one.database));
            if one.sum.is_empty() && !path { Why::Build(name) } else { Why::Closed(name) }
        }
    })
}

/// The same in the one that the person picked: which of the places it is, and its address there.
pub fn within(place: &[Place], chat: &[Prog], here: &Here) -> Option<(usize, u64)> {
    let all: Vec<_> = place.iter().enumerate().filter_map(|(i, p)| Some((i, here.has(p, chat)?))).collect();
    let own = all.iter().find(|(i, _)| wanted(&place[*i], chat).iter().any(|w| here.fits(w)));
    own.or(all.first()).copied()
}

/// Remembers that the person picked this one for a place. An answer from before stays only if it is about others: what is not
/// in that program, for a text can be about two.
pub fn answered(picks: &mut Vec<Pick>, place: &Place, chat: &[Prog], here: &Here, open: &[Here]) {
    let other = |k: &Pick| window(open, &k.prog()).is_some_and(|at| open[at].has(place, chat).is_none());
    picks.retain(|k| k.about != place.about || other(k));
    picks.push(Pick { about: place.about.clone(), sum: here.sum.clone(), database: here.database.clone() });
    picks.drain(..picks.len().saturating_sub(PICKS));
}

/// Those that run. As long as an IDA does, it holds its file so that nobody can remove it.
pub fn alive(dir: &Path, of: &Files, before: &[Here]) -> Vec<Here> {
    let files = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|f| f.path());
    let mut all: Vec<_> = files.filter_map(|file| Some((file.file_name()?.to_str()?.strip_suffix(of.held)?.strip_suffix('.')?.parse::<u32>().ok()?, file))).collect();
    all.sort_unstable();
    let read = |(pid, file): (u32, PathBuf)| {
        if std::fs::remove_file(&file).is_ok() {
            for left in of.others {
                let _ = std::fs::remove_file(file.with_extension(left));
            }
            return None;
        }
        let short = std::fs::metadata(&file).is_ok_and(|m| m.len() <= LONGEST);
        // It may be written at this moment. What it said before holds till the next look then, and no longer.
        let now = std::fs::read(&file).ok().filter(|_| short).and_then(|text| Here::read(pid, &text));
        now.or_else(|| before.iter().find(|h| h.pid == pid && !h.old).map(|h| Here { old: true, ..h.clone() }))
    };
    all.into_iter().filter_map(read).collect()
}

/// Where a test of the window writes what would come to the front. Every file that is held counts as a window then.
fn trial() -> Option<PathBuf> {
    std::env::var_os("LUMA_TEST_IDA").filter(|_| cfg!(feature = "driver")).map(PathBuf::from)
}

/// The main window of each program, the one that was used last first.
fn windows() -> Vec<(u32, HWND)> {
    unsafe extern "system" fn each(window: HWND, found: LPARAM) -> BOOL {
        let mut pid = 0;
        // SAFETY: `found` is the list below, which waits for this to end.
        unsafe {
            GetWindowThreadProcessId(window, &mut pid);
            if IsWindowVisible(window) != 0 && GetWindowTextLengthW(window) > 0 && GetWindow(window, GW_OWNER).is_null() {
                let all = &mut *(found as *mut Vec<(u32, HWND)>);
                if all.iter().all(|w| w.0 != pid) {
                    all.push((pid, window));
                }
            }
        }
        1
    }
    let mut found = vec![];
    // SAFETY: it calls `each` for every window, from the upper one down, before it comes back.
    unsafe { EnumWindows(Some(each), &raw mut found as LPARAM) };
    found
}

/// The programs that are open in a window of IDA, the one that was used last first. `before` is what was read last.
pub fn read(dir: &Path, before: &[Here]) -> Vec<Here> {
    read_of(dir, &SHOWS, before)
}

/// The same by the files of the other plugin.
pub fn read_of(dir: &Path, of: &Files, before: &[Here]) -> Vec<Here> {
    let mut all = alive(dir, of, before);
    if !all.is_empty() && trial().is_none() {
        let windows = windows();
        let place = |h: &Here| windows.iter().position(|w| w.0 == h.pid);
        all.retain(|h| place(h).is_some());
        all.sort_by_key(place);
    }
    all
}

/// Brings its window before the others.
fn front(pid: u32) {
    if let Some(log) = trial() {
        let _ = std::fs::OpenOptions::new().create(true).append(true).open(log).and_then(|mut f| std::io::Write::write_all(&mut f, format!("front {pid}\n").as_bytes()));
        return;
    }
    let Some((_, window)) = windows().into_iter().find(|w| w.0 == pid) else { return };
    // SAFETY: a window that is gone by now is no harm to either. The first only asks, for an IDA that works would hold us up.
    unsafe {
        if IsIconic(window) != 0 {
            ShowWindowAsync(window, SW_RESTORE);
        }
        SetForegroundWindow(window);
    }
}

/// Why IDA did not go there.
#[derive(Debug, PartialEq)]
pub enum Not {
    /// It did not look. The request is taken back, so it will not go there later either.
    Busy,
    Refused,
    /// It is not open any more.
    Gone,
}

/// Has IDA go to an address. It comes to the front once it took the request, which is then known by the number that this
/// gives. This waits, so it belongs in the background.
pub fn go(dir: &Path, here: &Here, ea: u64, patience: Duration) -> Result<String, Not> {
    let (number, file) = (uuid::Uuid::new_v4().simple().to_string(), dir.join(format!("{}.go", here.pid)));
    // Should it stay behind, because this window ends or somebody holds the file, IDA leaves it alone after that time.
    let until = (SystemTime::now() + patience + HELD).duration_since(UNIX_EPOCH).unwrap_or_default().as_secs_f64();
    let ask = json!({ "n": number, "ea": format!("0x{ea:X}"), "base": format!("0x{:X}", here.base), "database": here.database, "until": until });
    keep::write(&file, ask.to_string().as_bytes()).map_err(|_| Not::Gone)?;
    let began = Instant::now();
    while file.exists() {
        // The plugin may be reading it at this moment, and then it takes it.
        if began.elapsed() >= patience && (std::fs::remove_file(&file).is_ok() || began.elapsed() >= patience + HELD) {
            return Err(Not::Busy);
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    front(here.pid);
    Ok(number)
}

/// Waits for what IDA says to that. One that says nothing is still at it, and will show it when it is done.
pub fn came(dir: &Path, here: &Here, number: &str, patience: Duration) -> Result<(), Not> {
    let (file, until) = (dir.join(format!("{}.json", here.pid)), Instant::now() + patience);
    while Instant::now() < until {
        let text = std::fs::read(&file).map_err(|_| Not::Gone)?;
        if let Some(now) = Here::read(here.pid, &text).filter(|now| now.went == number) {
            return if now.ok { Ok(()) } else { Err(Not::Refused) };
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::spots::tests::game;
    use super::*;
    use std::fs::File;
    use std::io::{Seek as _, Write as _};
    use std::os::windows::fs::OpenOptionsExt as _;

    fn here(program: &str, sum: &str, database: &str) -> Here {
        Here { pid: 1, program: program.into(), sum: sum.into(), database: database.into(), base: 0x140000000, min: 0x140001000, end: 0x148000000, ..Default::default() }
    }

    fn number(ea: u64, base: u64) -> Vec<Place> {
        vec![Place { said: format!("0x{ea:X}"), at: At::Ea { ea, base }, ..Place::from("chat:one".into()) }]
    }

    const ONE: &str = "3f2a9c01b7de";
    const TWO: &str = "9be1c07a52d3";

    #[test]
    fn the_same_program_is_found_whatever_its_file_is_called() {
        let (place, renamed) = (number(0x1401A2B30, 0x140000000), here("other.exe", ONE, "E:\\b\\other.i64"));
        assert_eq!(choose(&place, &[game()], &[], &[renamed]), Choice::Go { at: 0, ea: 0x1401A2B30, by: By::Itself });
        // The same name with another checksum, and a name alone.
        assert_eq!(choose(&place, &[game()], &[], &[here("game.exe", TWO, "D:\\work\\game.exe.i64")]), Choice::Ask(Why::Closed(format!("game.exe {ONE}"))));
        let bare = Prog { sum: String::new(), database: "game.exe.i64".into(), ..game() };
        assert_eq!(choose(&place, &[bare], &[], &[here("game.exe", ONE, "D:\\work\\game.exe.i64")]), Choice::Ask(Why::Build("game.exe".into())));
        // The same database, or the program beside it.
        for file in ["d:/WORK/game.exe.i64", "D:\\work\\game.exe", "D:\\work\\game.exe.idb"] {
            let same = Prog { sum: String::new(), database: file.into(), ..game() };
            assert_eq!(choose(&place, &[same], &[], &[here("game.exe", ONE, "D:\\work\\game.exe.i64")]), Choice::Go { at: 0, ea: 0x1401A2B30, by: By::Itself }, "{file}");
        }
    }

    #[test]
    fn of_two_windows_the_one_used_last_counts() {
        let place = number(0x1401A2B30, 0x140000000);
        let open = [here("a.exe", TWO, "D:\\a.i64"), here("game.exe", ONE, "E:\\copy.i64"), here("game.exe", ONE, "D:\\work\\game.exe.i64")];
        assert_eq!(choose(&place, &[Prog { database: String::new(), ..game() }], &[], &open), Choice::Go { at: 1, ea: 0x1401A2B30, by: By::Itself });
        assert_eq!(choose(&place, &[game()], &[], &open), Choice::Go { at: 2, ea: 0x1401A2B30, by: By::Itself });
    }

    #[test]
    fn an_answer_is_remembered_while_that_one_is_open() {
        let (place, open) = (number(0x1401A2B30, 0x140000000), [here("game.exe", TWO, "D:\\new.i64"), here("small.bin", "", "D:\\small.i64")]);
        assert_eq!(choose(&place, &[], &[], &open), Choice::Ask(Why::Program));
        let pick = |about: &str, sum: &str, database: &str| Pick { about: about.into(), sum: sum.into(), database: database.into() };
        assert_eq!(choose(&place, &[], &[pick("chat:one", TWO, "D:\\new.i64")], &open), Choice::Go { at: 0, ea: 0x1401A2B30, by: By::Answer { other: false } });
        assert_eq!(choose(&place, &[game()], &[pick("chat:one", TWO, "D:\\new.i64")], &open), Choice::Go { at: 0, ea: 0x1401A2B30, by: By::Answer { other: true } });
        assert_eq!(choose(&place, &[], &[pick("chat:one", TWO, "D:\\new.i64"), pick("chat:one", "", "D:\\small.i64")], &open), Choice::Go { at: 1, ea: 0x1401A2B30, by: By::Answer { other: false } });
        for other in [pick("chat:two", TWO, ""), pick("chat:one", ONE, "D:\\old.i64")] {
            assert_eq!(choose(&place, &[], &[other], &open), Choice::Ask(Why::Program));
        }
    }

    #[test]
    fn a_chat_about_two_programs_asks() {
        let (place, other) = (number(0x1401A2B30, 0x140000000), Prog { sum: TWO.into(), database: "D:\\new.i64".into(), ..game() });
        let open = [here("game.exe", ONE, "D:\\work\\game.exe.i64")];
        assert_eq!(choose(&place, &[game(), other.clone()], &[], &open), Choice::Ask(Why::Several));
        assert_eq!(choose(&place, &[game(), Prog { database: "E:\\x.i64".into(), ..game() }], &[], &open), Choice::Go { at: 0, ea: 0x1401A2B30, by: By::Itself });
        assert_eq!(choose(&place, &[game()], &[], &[]), Choice::Nothing);
        // A name means something in each of its builds, so the one that is open is right.
        let names: Vec<_> = [("1.0.3", ONE, "0x2000"), ("1.0.4", TWO, "0x3000")].iter().map(|(v, sum, rva)| Place::finding("A", "game.exe", &format!("{v} {sum}"), rva, "").unwrap()).collect();
        assert_eq!(choose(&names, &[], &[], &open), Choice::Go { at: 0, ea: 0x140002000, by: By::Itself });
        let both = [here("game.exe", TWO, "D:\\new.i64"), open[0].clone()];
        assert_eq!(choose(&names, &[], &[], &both), Choice::Ask(Why::Several));
        let pick = |build: &str, sum: &str| Pick { about: format!("build:game.exe {build} {sum}"), sum: sum.into(), database: String::new() };
        let picked = |at, ea| Choice::Go { at, ea, by: By::Answer { other: false } };
        assert_eq!(choose(&names, &[], &[pick("1.0.3", ONE), pick("1.0.4", TWO)], &both), picked(0, 0x140003000));
        assert_eq!(choose(&names, &[], &[pick("1.0.4", TWO), pick("1.0.3", ONE)], &both), picked(1, 0x140002000));
        assert_eq!([within(&names, &[], &both[0]), within(&names, &[], &here("x", "", "D:\\x.i64")), within(&names, &[], &Here::default())], [Some((1, 0x140003000)), Some((0, 0x140002000)), None]);
        assert_eq!(choose(&names, &[other], &[], &both), Choice::Go { at: 0, ea: 0x140003000, by: By::Itself });
        // A finding and a name that was set in IDA can say the same.
        let twice = [names[0].clone(), Place::change("A", "0x140002000", None, "D:\\work\\game.exe.i64").unwrap()];
        assert_eq!(choose(&twice, &[], &[], &open), Choice::Go { at: 0, ea: 0x140002000, by: By::Itself });
        assert_eq!(choose(&names, &[], &[], &[here("game.exe", "aaaabbbbcccc", "D:\\x.i64")]), Choice::Ask(Why::Closed(format!("game.exe 1.0.3 {ONE}"))));
    }

    #[test]
    fn a_finding_goes_by_its_own_program() {
        let (open, chat) = ([here("game.exe", TWO, "D:\\new.i64")], [Prog { sum: TWO.into(), ..game() }]);
        let at = |build: &str| choose(&[Place::finding("A", "game.exe", build, "0x2000", "").unwrap()], &chat, &[], &open);
        assert_eq!([at(&format!("1.0.3 {TWO}")), at("1.0.3"), at("")], [Choice::Go { at: 0, ea: 0x140002000, by: By::Itself }, Choice::Ask(Why::Build("game.exe 1.0.3".into())), Choice::Ask(Why::Build("game.exe".into()))]);
        // The same in a chat is about the program that this chat has by that name.
        let said = Place { program: "GAME.exe".into(), at: At::Rva(0x2000), ..Place::from("chat:one".into()) };
        assert_eq!(choose(&[said], &chat, &[], &open), Choice::Go { at: 0, ea: 0x140002000, by: By::Itself });
    }

    #[test]
    fn a_database_that_was_moved_still_fits() {
        let open = [Here { base: 0x10000, min: 0x11000, end: 0x8010000, ..here("game.exe", ONE, "D:\\work\\game.exe.i64") }];
        for base in [0, 0x140000000] {
            assert_eq!(choose(&number(0x1401A2B30, base), &[game()], &[], &open), Choice::Go { at: 0, ea: 0x1B2B30, by: By::Itself });
        }
        // It has moved since.
        assert_eq!(choose(&number(0x1B2B30, 0), &[game()], &[], &open), Choice::Go { at: 0, ea: 0x1B2B30, by: By::Itself });
    }

    #[test]
    fn a_number_belongs_to_the_program_it_lies_in() {
        let tool = Prog { program: "tool.exe".into(), sum: TWO.into(), database: "D:\\tool.i64".into(), base: 0x400000, end: 0x500000 };
        let small = Here { base: 0x400000, min: 0x401000, end: 0x500000, ..here("tool.exe", TWO, "D:\\tool.i64") };
        let (chat, both) = ([game(), tool.clone()], [here("game.exe", ONE, "D:\\work\\game.exe.i64"), small.clone()]);
        let goes = |at, ea| Choice::Go { at, ea, by: By::Itself };
        assert_eq!([choose(&number(0x1401A2B30, 0), &chat, &[], &both), choose(&number(0x412340, 0), &chat, &[], &both)], [goes(0, 0x1401A2B30), goes(1, 0x412340)]);
        assert_eq!(choose(&number(0x412340, 0), &chat, &[], &both[..1]), Choice::Ask(Why::Closed(format!("tool.exe {TWO}"))));
        // Nobody knows yet where the addresses of this one lie, so it can be that one too.
        assert_eq!(choose(&number(0x1401A2B30, 0), &[game(), Prog { base: 0, end: 0, ..tool }], &[], &both), Choice::Ask(Why::Several));
        // In another program the number is what it is, and not so far from its start.
        let pick = Pick { about: "chat:one".into(), sum: TWO.into(), database: "D:\\tool.i64".into() };
        let large = Here { end: 0x150000000, ..small };
        assert_eq!(choose(&number(0x1401A2B30, 0), &[game()], &[pick], std::slice::from_ref(&large)), Choice::Go { at: 0, ea: 0x1401A2B30, by: By::Answer { other: true } });
        assert_eq!(within(&number(0x1401A2B30, 0), &[game()], &large), Some((0, 0x1401A2B30)));
    }

    #[test]
    fn a_name_from_another_build_is_said() {
        let name = |build: &str| Place::finding("A", "game.exe", &format!("1.0.3 {build}"), "0x2000", "").unwrap();
        let open = [here("game.exe", TWO, "D:\\new.i64")];
        let by = |names: &[Place], chat: &[Prog]| match choose(names, chat, &[], &open) {
            Choice::Go { by, .. } => Some(by),
            _ => None,
        };
        assert_eq!([by(&[name(ONE), name(TWO)], &[game()]), by(&[name(TWO)], &[game()]), by(&[name(TWO)], &[Prog { sum: TWO.into(), ..game() }]), by(&[name(TWO)], &[])], [Some(By::Name), Some(By::Name), Some(By::Itself), Some(By::Itself)]);
        // One of its programs is that one, or may be.
        assert_eq!([by(&[name(TWO)], &[game(), Prog { sum: TWO.into(), ..game() }]), by(&[name(TWO)], &[Prog::named("game.exe.i64", None)])], [Some(By::Itself); 2]);
        assert_eq!(by(&[name(TWO)], &[Prog::named("D:\\tool.exe.i64", None)]), Some(By::Name));
    }

    #[test]
    fn a_path_alone_does_not_tell_after_the_program_was_renewed() {
        let (place, one) = (vec![Place::change("A", "0x140002000", None, "D:\\work\\game.exe.i64").unwrap()], here("game.exe", TWO, "D:\\work\\game.exe.i64"));
        assert_eq!(choose(&place, &[], &[], std::slice::from_ref(&one)), Choice::Go { at: 0, ea: 0x140002000, by: By::Itself });
        assert_eq!(choose(&place, &[], &[], &[Here { anew: true, ..one }]), Choice::Ask(Why::Build("game.exe".into())));
    }

    #[test]
    fn an_answer_for_a_chat_tells_which_program_of_a_name_it_means() {
        let far = |program: &str| vec![Place { program: program.into(), at: At::Rva(0x2000), ..Place::from(format!("chat:one {program}")) }];
        let open = [here("Game.exe", ONE, "D:\\work\\game.exe.i64")];
        let pick = |about: &str| [Pick { about: about.into(), sum: ONE.into(), database: String::new() }];
        let goes = Choice::Go { at: 0, ea: 0x140002000, by: By::Answer { other: false } };
        assert_eq!([choose(&far("game.exe"), &[], &pick("chat:one"), &open), choose(&far("game.exe"), &[], &pick("chat:one game.exe"), &open)], [goes, Choice::Go { at: 0, ea: 0x140002000, by: By::Answer { other: false } }]);
        // It says nothing of another program, or for another chat.
        assert_eq!([choose(&far("tool.exe"), &[], &pick("chat:one"), &open), choose(&far("game.exe"), &[], &pick("chat:o"), &open)], [Choice::Ask(Why::Build("tool.exe".into())), Choice::Ask(Why::Build("game.exe".into()))]);
        assert_eq!(choose(&number(0x140002000, 0), &[], &pick("chat:one game.exe"), &open), Choice::Ask(Why::Program));
    }

    #[test]
    fn an_answer_counts_for_what_is_in_that_program() {
        let small = Here { base: 0x400000, min: 0x401000, end: 0x500000, ..here("tool.exe", TWO, "D:\\tool.i64") };
        let (large, mut picks) = (here("game.exe", ONE, "D:\\work\\game.exe.i64"), vec![]);
        let (both, one, two) = ([large.clone(), small.clone()], number(0x1401A2B30, 0), number(0x412340, 0));
        answered(&mut picks, &one[0], &[], &large, &both);
        // That one does not have it, but the other one.
        assert_eq!([choose(&two, &[], &picks, &both), choose(&two, &[], &picks, &both[..1])], [Choice::Ask(Why::Program), Choice::Outside { at: 0, ea: 0x412340 }]);
        answered(&mut picks, &two[0], &[], &small, &both);
        let goes = |at, ea| Choice::Go { at, ea, by: By::Answer { other: false } };
        assert_eq!([choose(&one, &[], &picks, &both), choose(&two, &[], &picks, &both)], [goes(0, 0x1401A2B30), goes(1, 0x412340)]);
        // The person thinks better of it.
        let copy = here("game.exe", "aaaabbbbcccc", "E:\\copy.i64");
        let all = [both.to_vec(), vec![copy.clone()]].concat();
        answered(&mut picks, &one[0], &[], &copy, &all);
        assert_eq!((picks.len(), choose(&one, &[], &picks, &all), choose(&two, &[], &picks, &all)), (2, goes(2, 0x1401A2B30), goes(1, 0x412340)));
        (0..300).for_each(|i| answered(&mut picks, &Place::from(format!("chat:{i}")), &[], &copy, &all));
        assert_eq!(picks.len(), PICKS);
    }

    #[test]
    fn outside_is_said() {
        let open = [here("game.exe", ONE, "D:\\work\\game.exe.i64")];
        for ea in [0x150000000, 0x140000010, 0x20] {
            assert_eq!(choose(&number(ea, 0), &[game()], &[], &open), Choice::Outside { at: 0, ea });
        }
        assert_eq!(choose(&number(0x20, 0x140000000), &[game()], &[], &open), Choice::Outside { at: 0, ea: 0x20 });
    }

    struct Dir(PathBuf);

    impl Dir {
        fn new() -> Self {
            let dir = std::env::temp_dir().join(format!("luma-goto-{}", uuid::Uuid::new_v4().simple()));
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }

        /// A file as Python opens it: others may read and write, but not remove it.
        fn held(&self, pid: u32) -> File {
            File::options().create(true).truncate(true).write(true).share_mode(3).open(self.0.join(format!("{pid}.json"))).unwrap()
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// No program has this number, so no window of anybody's comes to the front.
    const PID: u32 = u32::MAX - 4;

    fn state(went: &str, ok: bool) -> String {
        json!({ "program": "game.exe", "database": "D:\\work\\game.exe.i64", "sum": ONE, "base": "0x140000000", "min": "0x140001000", "end": "0x148000000", "ea": "0x140001234", "name": "check", "start": "0x140001230", "line": "mov  eax,\n1", "went": went, "ok": ok }).to_string()
    }

    fn write(file: &mut File, text: &str) {
        file.rewind().unwrap();
        file.write_all(format!("{text:<600}").as_bytes()).unwrap();
    }

    #[test]
    fn what_is_held_open_lives() {
        let dir = Dir::new();
        let mut file = dir.held(PID);
        write(&mut file, &state("", false));
        for name in ["12.json", "12.go", "12.go.part", "notes.json", "x.txt"] {
            std::fs::write(dir.0.join(name), "{}").unwrap();
        }
        let all = alive(&dir.0, &SHOWS, &[]);
        assert_eq!((all.len(), all[0].pid, all[0].ea, &*all[0].line), (1, PID, 0x140001234, "mov eax, 1"));
        let mut left: Vec<_> = std::fs::read_dir(&dir.0).unwrap().map(|f| f.unwrap().file_name().into_string().unwrap()).collect();
        left.sort();
        assert_eq!(left, [&*format!("{PID}.json"), "notes.json", "x.txt"]);
        // Half a line, without and with a good one before it. That counts for once: after that nobody knows where IDA is.
        write(&mut file, "{ \"program\": ");
        let old = alive(&dir.0, &SHOWS, &all);
        assert_eq!((alive(&dir.0, &SHOWS, &[]), old.len(), old[0].ea, alive(&dir.0, &SHOWS, &old)), (vec![], 1, all[0].ea, vec![]));
        drop(file);
        assert_eq!(alive(&dir.0, &SHOWS, &[]), []);
        assert!(!dir.0.join(format!("{PID}.json")).exists());
    }

    /// Plays the plugin: takes the request, unless it only holds it open, and answers.
    fn plugin(dir: &Path, mut file: File, ok: bool) -> std::thread::JoinHandle<Value> {
        let request = dir.join(format!("{PID}.go"));
        std::thread::spawn(move || loop {
            if let Ok(text) = std::fs::read(&request) {
                std::fs::remove_file(&request).unwrap();
                let ask: Value = serde_json::from_slice(&text).unwrap();
                write(&mut file, &state(ask["n"].as_str().unwrap(), ok));
                std::thread::sleep(Duration::from_millis(300));
                return ask;
            }
            std::thread::sleep(Duration::from_millis(5));
        })
    }

    #[test]
    fn ida_goes_where_it_is_told() {
        for (ok, end) in [(true, Ok(())), (false, Err(Not::Refused))] {
            let (dir, there) = (Dir::new(), Here { pid: PID, ..here("game.exe", ONE, "D:\\work\\game.exe.i64") });
            let mut file = dir.held(PID);
            write(&mut file, &state("", false));
            let ida = plugin(&dir.0, file, ok);
            let number = go(&dir.0, &there, 0x1401A2B30, PATIENCE).unwrap();
            assert_eq!(came(&dir.0, &there, &number, PATIENCE), end);
            let asked = ida.join().unwrap();
            assert_eq!([&asked["ea"], &asked["base"], &asked["database"]], ["0x1401A2B30", "0x140000000", "D:\\work\\game.exe.i64"]);
            let left = asked["until"].as_f64().unwrap() - SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs_f64();
            assert!((0.0..4.1).contains(&left), "{left}");
        }
    }

    #[test]
    fn a_busy_one_does_not_go_there_later() {
        let (dir, there) = (Dir::new(), Here { pid: PID, ..Default::default() });
        let file = dir.0.join(format!("{PID}.go"));
        assert_eq!(go(&dir.0, &there, 1, Duration::from_millis(100)), Err(Not::Busy));
        assert!(!file.exists());
        // Somebody reads it at that moment. The plugin takes it then, and a virus scanner does not.
        for takes in [true, false] {
            let reader = std::thread::spawn({
                let file = file.clone();
                move || loop {
                    if let Ok(held) = File::options().read(true).share_mode(3).open(&file) {
                        std::thread::sleep(Duration::from_millis(400));
                        drop(held);
                        if takes {
                            std::fs::remove_file(&file).unwrap();
                        }
                        return;
                    }
                }
            });
            let went = go(&dir.0, &there, 1, Duration::from_millis(if takes { 5000 } else { 100 }));
            assert_eq!((went.is_ok(), file.exists()), (takes, false));
            reader.join().unwrap();
        }
        // The folder, or the IDA, is gone.
        assert_eq!(go(&dir.0.join("none"), &there, 1, Duration::ZERO), Err(Not::Gone));
        assert_eq!(came(&dir.0, &there, "x", Duration::from_millis(50)), Err(Not::Gone));
    }
}
