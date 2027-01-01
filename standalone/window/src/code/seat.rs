//! Where IDA works while a program is read: a folder of Luma's own. What IDA unpacks never lies beside the person's file,
//! and that file is never written.

use crate::hub;
use std::collections::HashSet;
use std::ffi::OsStr;
use std::hash::{DefaultHasher, Hash as _, Hasher as _};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{LazyLock, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime};

/// The script that has IDA.
const SCRIPT: &str = include_str!("ida.py");
/// How long what IDA found out about a program is kept.
const KEPT: Duration = Duration::from_secs(14 * 86_400);
/// What a disk should have left afterwards.
const SPARE: u64 = 3 << 30;

/// A file that is ready for IDA, and the list that the script is to write. Its folder is in use as long as this is there.
#[derive(Debug)]
pub struct Seat {
    pub file: PathBuf,
    pub names: PathBuf,
    folder: PathBuf,
}

impl Drop for Seat {
    fn drop(&mut self) {
        used().remove(&self.folder);
    }
}

/// The folders in which an IDA is at work. IDA lets its files be deleted while it opens them, and is wrong about the
/// program then, so nothing is removed there. Whoever makes or removes a folder holds this meanwhile.
fn used() -> MutexGuard<'static, HashSet<PathBuf>> {
    static USED: LazyLock<Mutex<HashSet<PathBuf>>> = LazyLock::new(Default::default);
    USED.lock().unwrap_or_else(|e| e.into_inner())
}

fn own() -> PathBuf {
    hub::home().join("code")
}

pub fn database(file: &Path) -> bool {
    file.extension().is_some_and(|e| e.eq_ignore_ascii_case("i64") || e.eq_ignore_ascii_case("idb"))
}

/// The name of a program's folder. A file that changed since is another one.
fn called(file: &Path, size: u64, time: Option<SystemTime>) -> String {
    let mut sum = DefaultHasher::new();
    (file.to_string_lossy().to_lowercase(), size, time).hash(&mut sum);
    format!("exe-{:016x}", sum.finish())
}

/// A name for the folder of a database. Each opening has another, for the IDA before may still be closing.
fn once() -> String {
    static COUNT: AtomicU32 = AtomicU32::new(0);
    format!("db-{}-{}", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed))
}

/// How much room IDA needs for it: a database is unpacked, and one that lies on another disk is copied first.
fn needs(size: u64, database: bool, linked: bool) -> u64 {
    let own = if database { size + size / 2 } else { size * 12 };
    own + if linked { 0 } else { size }
}

/// Gives a file its place. A database gets a second name there, which takes no room. A program is copied, for IDA saves
/// what it finds out beside it, and that is quicker the next time.
pub fn take(file: &Path) -> Result<Seat, String> {
    take_in(&own(), file)
}

fn take_in(own: &Path, file: &Path) -> Result<Seat, String> {
    let meta = file.metadata().map_err(|e| format!("{} could not be read: {e}", file.display()))?;
    let name = file.file_name().ok_or("That is no file.")?;
    if database(file) {
        return place(&own.join(once()), file, name, true);
    }
    let kept = own.join(called(file, meta.len(), meta.modified().ok()));
    let mut saved = name.to_os_string();
    saved.push(".i64");
    let found = kept.join(&saved);
    if found.is_file() {
        // It is used, so it stays for longer.
        let _ = std::fs::File::options().write(true).open(&found).and_then(|f| f.set_modified(SystemTime::now()));
        return place(&own.join(once()), &found, &saved, true);
    }
    place(&kept, file, name, false)
}

/// Makes the folder with a second name of the file in it, or with a copy.
fn place(folder: &Path, file: &Path, name: &OsStr, link: bool) -> Result<Seat, String> {
    let mut used = used();
    if used.contains(folder) {
        return Err("IDA is still at work on this file. Try it again in a moment.".into());
    }
    // Something may be left of a time when the PC went off.
    let _ = std::fs::remove_dir_all(folder);
    let to = folder.join(name);
    // A copy must never go onto what may be the file itself.
    if to.exists() {
        return Err(format!("{} is still in use. Try it again in a moment.", to.display()));
    }
    std::fs::create_dir_all(folder).map_err(|e| format!("{} could not be made: {e}", folder.display()))?;
    let size = file.metadata().map_or(0, |m| m.len());
    let linked = link && std::fs::hard_link(file, &to).is_ok();
    let done = || {
        let (left, needs) = (crate::undo::spare(folder).unwrap_or(u64::MAX), needs(size, link, linked));
        if left < needs.saturating_add(SPARE) {
            let gb = |n: u64| n.div_ceil(1 << 30);
            return Err(format!("There is not enough room on this disk. IDA needs about {} GB for a while, and {} GB are free.", gb(needs + SPARE), gb(left)));
        }
        if !linked {
            std::fs::copy(file, &to).map_err(|e| format!("{} could not be copied: {e}", file.display()))?;
            // A copy of a file that may not be written is one, too.
            if let Ok(mut may) = to.metadata().map(|m| m.permissions()) {
                #[allow(clippy::permissions_set_readonly_false)]
                may.set_readonly(false);
                let _ = std::fs::set_permissions(&to, may);
            }
        }
        Ok(())
    };
    if let Err(why) = done() {
        let _ = std::fs::remove_dir_all(folder);
        return Err(why);
    }
    used.insert(folder.into());
    Ok(Seat { names: folder.join("names.tsv"), file: to, folder: folder.into() })
}

/// Removes what no open program needs: every unpacked database, and programs that nobody looked at for long.
pub fn sweep() {
    sweep_in(&own(), KEPT);
}

/// Removes what this Luma's IDA unpacked, once that was ended for good. Windows holds its files for a moment longer.
pub fn leave() {
    let used = std::mem::take(&mut *used());
    let till = Instant::now() + Duration::from_secs(2);
    while !used.iter().fold(true, |all, folder| empty(folder) && all) && Instant::now() < till {
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Takes what IDA unpacked out of a folder, and the folder of a database altogether. Says whether nothing of it is left.
fn empty(folder: &Path) -> bool {
    if folder.file_name().is_some_and(|name| name.to_string_lossy().starts_with("db-")) {
        let _ = std::fs::remove_dir_all(folder);
        return !folder.exists();
    }
    let files = std::fs::read_dir(folder).into_iter().flatten().flatten().map(|e| e.path());
    files.filter(|f| unpacked(f)).fold(true, |all, file| std::fs::remove_file(file).is_ok() && all)
}

fn unpacked(file: &Path) -> bool {
    file.extension().is_some_and(|e| ["id0", "id1", "id2", "nam", "til"].iter().any(|own| e.eq_ignore_ascii_case(own)))
}

fn sweep_in(own: &Path, kept: Duration) {
    let used = used();
    for folder in std::fs::read_dir(own).into_iter().flatten().flatten().map(|e| e.path()).filter(|f| !used.contains(f)) {
        let name = folder.file_name().unwrap_or_default().to_string_lossy().into_owned();
        // An IDA that ended with Luma, or with the PC, leaves its unpacked files. Nothing is in them that was not there before.
        for file in std::fs::read_dir(&folder).into_iter().flatten().flatten().map(|e| e.path()) {
            if unpacked(&file) {
                let _ = std::fs::remove_file(file);
            }
        }
        let used = std::fs::read_dir(&folder).into_iter().flatten().flatten().filter(|e| e.path().extension().is_some_and(|e| e == "i64")).filter_map(|e| e.metadata().ok()?.modified().ok()).max();
        let fresh = used.is_some_and(|at| at.elapsed().is_ok_and(|age| age < kept));
        if name.starts_with("db-") || (name.starts_with("exe-") && !fresh) {
            let _ = std::fs::remove_dir_all(folder);
        }
    }
}

/// The Python that IDA itself was set to use.
fn python() -> Option<PathBuf> {
    let set = registered().and_then(|dll| Some(dll.parent()?.join("python.exe")));
    // The ones of the Microsoft Store and of other programs lack what IDA links to.
    let path = std::env::var_os("PATH")?;
    let others = std::env::split_paths(&path).filter(|p| p.join("python3.dll").is_file()).map(|p| p.join("python.exe"));
    set.into_iter().chain(others).find(|p| p.is_file())
}

fn registered() -> Option<PathBuf> {
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_SZ, RegGetValueW};
    let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (key, name, mut text) = (wide(r"Software\Hex-Rays\IDA"), wide("Python3TargetDLL"), vec![0u16; 1024]);
    let mut size = (text.len() * 2) as u32;
    // SAFETY: the names end with a zero, and the buffer is as long as said.
    let error = unsafe { RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), text.as_mut_ptr().cast(), &raw mut size) };
    (error == 0).then(|| String::from_utf16_lossy(&text[..(size as usize / 2).saturating_sub(1)]).into())
}

/// The line that starts IDA without its window.
pub fn command(seat: &Seat) -> Result<Command, String> {
    let ida = hub::ida().ok_or("IDA was not found. This page needs IDA Pro 9.0 or newer.")?;
    let library = ida.join(r"idalib\python");
    if !library.is_dir() {
        return Err(format!("The IDA in {} cannot run without its window. This page needs IDA Pro 9.0 or newer.", ida.display()));
    }
    let python = python().ok_or("Python was not found. Pick one for IDA with idapyswitch.exe, which is in IDA's folder.")?;
    let script = own().join("ida.py");
    hub::put(&script, SCRIPT.as_bytes()).map_err(|e| format!("{} could not be written: {e}", script.display()))?;
    let mut command = Command::new(python);
    command.arg("-u").arg(script).arg(&seat.file).arg(&seat.names).current_dir(own());
    command.env("IDADIR", ida).env("PYTHONPATH", library).env("PYTHONDONTWRITEBYTECODE", "1").env("PYTHONIOENCODING", "utf-8").env_remove("PYTHONHOME");
    Ok(command)
}

pub fn log() -> PathBuf {
    hub::home().join("code.log")
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let folder = std::env::temp_dir().join(format!("luma-code-{}-{name}", std::process::id()));
            let _ = std::fs::remove_dir_all(&folder);
            std::fs::create_dir_all(&folder).unwrap();
            Self(folder)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn the_persons_database_stays_when_the_place_goes() {
        let folder = Folder::new("db");
        let (own, file) = (folder.0.join("own"), folder.0.join("Demo.exe.i64"));
        std::fs::write(&file, "names and comments").unwrap();
        let seat = take_in(&own, &file).unwrap();
        assert!(seat.file.starts_with(&own) && seat.file.ends_with("Demo.exe.i64"));
        let unpacked = seat.file.with_extension("id0");
        std::fs::write(&unpacked, "unpacked").unwrap();
        // Another opening has a place of its own, and nothing goes while IDA is at work.
        assert_ne!(take_in(&own, &file).unwrap().file, seat.file);
        sweep_in(&own, KEPT);
        assert!(seat.file.exists() && unpacked.exists());
        let was = seat.file.clone();
        drop(seat);
        sweep_in(&own, KEPT);
        assert!(!was.exists());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "names and comments");
    }

    #[test]
    fn a_program_is_copied_and_what_ida_found_out_is_used_again() {
        let folder = Folder::new("exe");
        let (own, file) = (folder.0.join("own"), folder.0.join("demo.exe"));
        std::fs::write(&file, "MZ").unwrap();
        let seat = take_in(&own, &file).unwrap();
        std::fs::write(&seat.file, "changed").unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "MZ");
        // Before IDA has saved what it found out, a second one would be in the way.
        assert!(take_in(&own, &file).is_err());
        let saved = seat.file.with_file_name("demo.exe.i64");
        let unpacked = seat.file.with_extension("nam");
        std::fs::write(&saved, "found out").unwrap();
        std::fs::write(&unpacked, "").unwrap();
        drop(seat);
        sweep_in(&own, KEPT);
        assert!(!unpacked.exists());
        let again = take_in(&own, &file).unwrap();
        assert!(again.file != saved && std::fs::read_to_string(&again.file).unwrap() == "found out");
        drop(again);
        sweep_in(&own, Duration::ZERO);
        assert!(!saved.exists() && file.exists());
        // Another version of it begins anew.
        std::fs::write(&file, "MZ, longer").unwrap();
        assert_ne!(take_in(&own, &file).unwrap().file.parent(), saved.parent());
    }

    #[test]
    fn at_the_end_only_what_was_unpacked_goes() {
        let folder = Folder::new("end");
        let (own, file, program) = (folder.0.join("own"), folder.0.join("a.i64"), folder.0.join("b.exe"));
        std::fs::write(&file, "names").unwrap();
        std::fs::write(&program, "MZ").unwrap();
        let (one, two) = (take_in(&own, &file).unwrap(), take_in(&own, &program).unwrap());
        for (seat, end) in [(&one, "id0"), (&two, "id1"), (&two, "exe.i64")] {
            std::fs::write(seat.file.with_extension(end), "").unwrap();
        }
        assert!(empty(&one.folder) && empty(&two.folder));
        assert!(!one.folder.exists() && file.exists());
        assert!(!two.file.with_extension("id1").exists() && two.file.with_extension("exe.i64").exists() && two.file.exists());
    }

    #[test]
    fn a_copy_needs_more_room_than_a_second_name() {
        assert_eq!((needs(100, true, true), needs(100, true, false), needs(100, false, false)), (150, 250, 1300));
    }
}
