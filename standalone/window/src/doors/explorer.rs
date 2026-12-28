//! "Ask Luma" in the menu that Explorer shows for a file or a folder. It is a few lines in the person's own part of the
//! registry, which are there only while the switch is on.

use super::say::EXPLORER;
use std::io;
use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegDeleteTreeW, RegGetValueW, RegSetKeyValueW};

/// Tests must not change what Explorer shows.
const ROOT: &str = if cfg!(any(test, feature = "driver")) { "Software\\Classes\\LumaTest" } else { "Software\\Classes" };
/// What a click is on, and how Explorer calls it: a file, a folder, and the empty place in one that is open.
const PLACES: [(&str, &str); 3] = [("*", "%1"), ("Directory", "%1"), ("Directory\\Background", "%V")];

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

fn key(place: &str) -> String {
    format!("{ROOT}\\{place}\\shell\\Luma")
}

fn done(error: u32) -> io::Result<()> {
    if error == 0 { Ok(()) } else { Err(io::Error::from_raw_os_error(error as i32)) }
}

fn put(key: &str, name: &str, value: &str) -> io::Result<()> {
    let (key, name, value) = (wide(key), wide(name), wide(value));
    // SAFETY: the texts end with a zero, and the value is as long as said.
    done(unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), REG_SZ, value.as_ptr().cast(), (value.len() * 2) as u32) })
}

fn get(key: &str) -> Option<String> {
    let (key, mut value) = (wide(key), vec![0u16; 2048]);
    let mut size = (value.len() * 2) as u32;
    // SAFETY: the key ends with a zero, and the room is as large as said.
    let error = unsafe { RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), std::ptr::null(), RRF_RT_REG_SZ, std::ptr::null_mut(), value.as_mut_ptr().cast(), &mut size) };
    (error == 0).then(|| String::from_utf16_lossy(&value[..(size as usize / 2).saturating_sub(1)]))
}

/// What a click starts: this very program.
fn command(what: &str) -> io::Result<String> {
    Ok(format!("\"{}\" open --from {EXPLORER} -- \"{what}\"", std::env::current_exe()?.display()))
}

/// Entries for a Luma elsewhere are not this one's.
pub fn is_on() -> bool {
    PLACES.iter().all(|(place, what)| get(&format!("{}\\command", key(place))).is_some_and(|line| command(what).is_ok_and(|own| own.eq_ignore_ascii_case(&line))))
}

pub fn switch(on: bool) -> io::Result<()> {
    for (place, what) in PLACES {
        let key = key(place);
        if on {
            put(&key, "", "Ask Luma")?;
            put(&key, "Icon", &std::env::current_exe()?.display().to_string())?;
            put(&format!("{key}\\command"), "", &command(what)?)?;
        } else {
            let key = wide(&key);
            // SAFETY: the key ends with a zero, and is always one of Luma's own.
            let error = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, key.as_ptr()) };
            // 2: it was not there.
            done(if error == 2 { 0 } else { error })?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_entries_come_and_go() {
        assert!(PLACES.iter().all(|(place, _)| key(place).starts_with("Software\\Classes\\LumaTest\\")));
        switch(true).unwrap();
        assert!(is_on());
        assert_eq!(get(&key("*")).as_deref(), Some("Ask Luma"));
        let line = get(&format!("{}\\command", key("Directory\\Background"))).unwrap();
        assert!(line.starts_with('"') && line.ends_with("open --from Explorer -- \"%V\""), "{line}");
        // One place less is not on.
        put(&format!("{}\\command", key("Directory")), "", "\"C:\\other\\Luma.exe\" open \"%1\"").unwrap();
        assert!(!is_on());
        switch(false).unwrap();
        assert!(!is_on() && get(&key("*")).is_none());
        switch(false).unwrap();
        let root = wide(ROOT);
        assert!(ROOT.ends_with("LumaTest"));
        // SAFETY: the key ends with a zero, and only tests write there.
        unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, root.as_ptr()) };
    }
}
