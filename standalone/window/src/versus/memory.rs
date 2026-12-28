//! How many more models have room in this computer's memory. Each one that answers is a program of its own.

use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};

/// What such a program takes, as measured with OMP 19 while it answers.
pub const SIZE: u64 = 400 << 20;
/// What is left alone, for Windows and what else is open.
const KEEP: u64 = 1 << 30;

fn fit(free: u64) -> usize {
    (free.saturating_sub(KEEP) / SIZE) as usize
}

/// How much memory nobody uses.
pub fn free() -> Option<u64> {
    // SAFETY: the struct is plain numbers, and the call only reads its length and fills in the rest.
    unsafe {
        let mut now: MEMORYSTATUSEX = std::mem::zeroed();
        now.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
        (GlobalMemoryStatusEx(&mut now) != 0).then_some(now.ullAvailPhys)
    }
}

pub fn room() -> Option<usize> {
    free().map(fit)
}

/// What the form says about it for this many models, and whether that is too many.
pub fn hint(wanted: usize, room: usize) -> (String, bool) {
    let about = "Each model runs as a program of its own, of about 400 MB.";
    match room {
        0 => (format!("{about} This computer's memory is full, so it will get slow."), true),
        n if n < wanted => (format!("{about} There is room for only {n} more now, so it can get slow."), true),
        n => (format!("{about} There is room for {n} more."), false),
    }
}

#[cfg(test)]
mod tests {
    use super::{SIZE, fit, hint, room};

    #[test]
    fn too_many_models_are_said() {
        assert_eq!([fit(0), fit(1 << 30), fit((1 << 30) + 3 * SIZE + 5)], [0, 0, 3]);
        assert!(hint(3, 2).1 && hint(1, 0).1 && !hint(3, 3).1);
        assert!(room().is_some());
    }
}
