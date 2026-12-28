//! Pictures that came with an answer, as Luma keeps them: one copy of each under its check sum, and a small view of it.

use crate::phone::gate::{hash, hex};
use crate::undo::spare;
use crate::{hub, keep, link};
use image::{DynamicImage, GenericImageView as _, ImageFormat, ImageReader};
use serde_json::{Value, json};
use std::fs::Metadata;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

pub const LARGEST: u64 = 20 << 20;
/// With less room than this on the disk nothing new is kept.
const SPARE: u64 = 3 << 30;
/// A small file can hold a huge picture, which would fill the memory.
const SIDE: u32 = 16_000;
const POINTS: u64 = 80_000_000;
/// The longer side of the small view.
const SMALL: u32 = 480;
/// A copy that is younger may belong to an answer that is not saved yet.
const YOUNG: Duration = Duration::from_secs(24 * 60 * 60);

fn folder() -> PathBuf {
    hub::home().join("shelf")
}

/// Where the copy with this name lies, and its small view. A name is a check sum and an ending, and nothing else is one.
pub fn copy(name: &str) -> Option<PathBuf> {
    let (sum, kind) = name.split_once('.')?;
    let sound = sum.len() == 64 && sum.bytes().all(|b| b.is_ascii_hexdigit()) && matches!(kind, "png" | "jpg" | "webp" | "gif" | "bmp");
    sound.then(|| folder().join(name))
}

pub fn small(name: &str) -> Option<PathBuf> {
    copy(name).map(|path| path.with_extension("small"))
}

/// The pictures in the result of a tool, as they came.
pub fn sent(result: &Value) -> impl Iterator<Item = &str> {
    result["content"].as_array().into_iter().flatten().filter(|p| p["type"] == "image").filter_map(|p| p["data"].as_str())
}

pub fn from_text(data: &str) -> Result<Vec<u8>, String> {
    // Four letters are three bytes.
    if data.len() as u64 / 4 * 3 > LARGEST {
        return Err("It is larger than 20 MB.".into());
    }
    link::decode(data).ok_or("It did not arrive whole.".into())
}

pub fn from_file(path: &Path) -> Result<Vec<u8>, String> {
    let cannot = |_| "It cannot be opened.".to_string();
    if std::fs::metadata(path).map_err(cannot)?.len() > LARGEST {
        return Err("It is larger than 20 MB.".into());
    }
    std::fs::read(path).map_err(cannot)
}

/// Reads a picture whatever its name says, for that may come from a model. Gives the ending that fits what it is.
fn open(bytes: &[u8]) -> Result<(DynamicImage, &'static str), String> {
    let odd = "It is no picture Luma can read.";
    let kind = match image::guess_format(bytes).map_err(|_| odd)? {
        ImageFormat::Png => "png",
        ImageFormat::Jpeg => "jpg",
        ImageFormat::WebP => "webp",
        ImageFormat::Gif => "gif",
        ImageFormat::Bmp => "bmp",
        _ => return Err(odd.into()),
    };
    let read = || ImageReader::new(Cursor::new(bytes)).with_guessed_format().ok();
    let (wide, high) = read().and_then(|r| r.into_dimensions().ok()).ok_or(odd)?;
    if wide.max(high) > SIDE || u64::from(wide) * u64::from(high) > POINTS {
        return Err("It has too many points to be shown.".into());
    }
    Ok((read().and_then(|r| r.decode().ok()).ok_or(odd)?, kind))
}

/// How many points a kept picture is wide and high. Only its first bytes are read.
pub fn points(name: &str) -> Option<(u32, u32)> {
    ImageReader::open(copy(name)?).ok()?.with_guessed_format().ok()?.into_dimensions().ok().filter(|(wide, high)| *wide > 0 && *high > 0)
}

fn small_view(full: &DynamicImage) -> Result<Vec<u8>, String> {
    let (wide, high) = full.dimensions();
    let small = if wide.max(high) > SMALL { full.thumbnail(SMALL, SMALL) } else { full.clone() };
    let mut out = Cursor::new(vec![]);
    let done = if full.color().has_alpha() { small.write_to(&mut out, ImageFormat::Png) } else { small.to_rgb8().write_to(&mut out, ImageFormat::Jpeg) };
    done.map(|()| out.into_inner()).map_err(|_| "It cannot be made smaller.".into())
}

/// Keeps a picture, and gives back the name of its copy.
pub fn keep(bytes: &[u8]) -> Result<String, String> {
    keep_in(&folder(), bytes, SPARE)
}

fn keep_in(folder: &Path, bytes: &[u8], least: u64) -> Result<String, String> {
    let (full, kind) = open(bytes)?;
    let name = format!("{}.{kind}", hex(&hash(bytes).ok_or("Windows gave it no check sum.")?));
    std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    let path = folder.join(&name);
    if path.exists() && path.with_extension("small").exists() {
        // It is wanted again, so it is not old.
        let _ = std::fs::File::options().append(true).open(&path).and_then(|f| f.set_modified(SystemTime::now()));
        return Ok(name);
    }
    if spare(folder).is_some_and(|left| left < least) {
        return Err("The disk is nearly full.".into());
    }
    keep::write(&path.with_extension("small"), &small_view(&full)?).and_then(|()| keep::write(&path, bytes)).map_err(|e| e.to_string())?;
    Ok(name)
}

/// The copies that are there and not brand new, for `shelf_tidy`.
pub fn old() -> Vec<Value> {
    old_in(&folder(), YOUNG)
}

fn old_in(folder: &Path, young: Duration) -> Vec<Value> {
    let read = |entry: std::io::Result<std::fs::DirEntry>| {
        let entry = entry.ok()?;
        let (name, meta) = (entry.file_name().into_string().ok().filter(|name| copy(name).is_some())?, entry.metadata().ok()?);
        let small = std::fs::metadata(entry.path().with_extension("small")).map_or(0, |m| m.len());
        rested(&meta, young).then(|| json!({ "name": name, "size": meta.len() + small }))
    };
    std::fs::read_dir(folder).into_iter().flatten().filter_map(read).collect()
}

/// Nobody has wanted this copy for so long.
fn rested(meta: &Metadata, since: Duration) -> bool {
    meta.modified().is_ok_and(|t| t.elapsed().is_ok_and(|e| e >= since))
}

/// Lets go of copies that nothing on the shelf needs. One that an answer wanted again a moment ago stays.
pub fn drop_all(names: &[String]) {
    for path in names.iter().filter_map(|name| copy(name)).filter(|path| std::fs::metadata(path).is_ok_and(|m| rested(&m, YOUNG))) {
        let _ = std::fs::remove_file(path.with_extension("small"));
        let _ = std::fs::remove_file(path);
    }
}

#[cfg(test)]
mod tests {
    use super::super::paths::tests::Folder;
    use super::{copy, from_text, keep_in, old_in, open, sent};
    use crate::link::encode;
    use image::ImageFormat;
    use serde_json::json;
    use std::io::Cursor;
    use std::time::Duration;

    fn picture(wide: u32, high: u32, format: ImageFormat) -> Vec<u8> {
        let mut out = Cursor::new(vec![]);
        image::RgbImage::new(wide, high).write_to(&mut out, format).unwrap();
        out.into_inner()
    }

    #[test]
    fn pictures_are_read_from_what_a_tool_gave() {
        // As OMP gives the result of `read` and of `generate_image`.
        let png = encode(&picture(3, 2, ImageFormat::Png));
        let result = json!({ "content": [
            { "type": "text", "text": "Read image file [image/png]" },
            { "type": "image", "data": png, "mimeType": "image/webp" },
            { "type": "image", "mimeType": "image/png" },
            { "type": "image", "data": "bm8gcGljdHVyZQ==", "mimeType": "image/png" },
        ], "details": { "fileSize": 8795 } });
        let all: Vec<_> = sent(&result).map(|data| from_text(data).and_then(|bytes| open(&bytes).map(|(_, kind)| kind))).collect();
        assert_eq!(all, [Ok("png"), Err("It is no picture Luma can read.".into())]);
        assert_eq!((sent(&json!({})).count(), sent(&json!({ "content": "text" })).count()), (0, 0));
        assert!(from_text("a b").is_err() && from_text(&"A".repeat(29 << 20)).unwrap_err().contains("20 MB"));
    }

    #[test]
    fn a_huge_picture_in_a_small_file_is_not_opened() {
        assert!(open(&picture(16_001, 1, ImageFormat::Png)).unwrap_err().contains("too many points"));
        assert!(open(b"GIF89a").is_err() && open(b"<svg/>").is_err());
        assert_eq!(open(&picture(2, 2, ImageFormat::Jpeg)).unwrap().1, "jpg");
    }

    #[test]
    fn a_picture_is_kept_once_with_a_small_view() {
        let f = Folder::new("copies");
        let bytes = picture(1000, 500, ImageFormat::Png);
        let name = keep_in(&f.0, &bytes, 0).unwrap();
        assert_eq!(keep_in(&f.0, &bytes, 0).unwrap(), name);
        assert_eq!(std::fs::read(f.0.join(&name)).unwrap(), bytes);
        let small = image::load_from_memory(&std::fs::read(f.0.join(&name).with_extension("small")).unwrap()).unwrap();
        assert_eq!((small.width(), small.height()), (480, 240));
        // One for which there is no room is not kept.
        assert!(keep_in(&f.0, &picture(9, 9, ImageFormat::Png), u64::MAX).unwrap_err().contains("full"));
        // A copy is let go only when it is not brand new, and never anything else that lies there.
        std::fs::write(f.0.join("notes.txt"), "mine").unwrap();
        assert!(old_in(&f.0, Duration::from_secs(60)).is_empty());
        let old = old_in(&f.0, Duration::ZERO);
        assert!(old.len() == 1 && old[0]["name"] == name);
    }

    #[test]
    fn only_a_check_sum_is_the_name_of_a_copy() {
        let sum = "a1".repeat(32);
        assert!(copy(&format!("{sum}.png")).is_some());
        for name in [format!("{sum}.exe"), format!("{sum}"), format!("..\\{}.png", &sum[3..]), "x.png".into(), format!("{sum}.png\\..\\x"), String::new()] {
            assert!(copy(&name).is_none(), "{name}");
        }
    }
}
