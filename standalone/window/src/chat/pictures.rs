//! Pictures that go along with a message.

use super::quote::{self, Quote};
use crate::Luma;
use crate::look::*;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Icon, IconName, Sizable as _};
use gpui_kit::prelude::*;
use gpui_kit::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;

const MOST: usize = 8;
const LARGEST: u64 = 20 << 20;
/// Models see no more than about this many points on the longer side.
const SIDE: u32 = 2000;
/// A larger one is sent as a JPEG, so that OMP gets it in one piece.
const ROOM: usize = 700 << 10;

/// A message as the person wrote it.
#[derive(Clone, Default)]
pub struct Words {
    pub text: String,
    /// What it answers. Only while it is being written: `packed` puts them into the text.
    pub quotes: Vec<Quote>,
    pub pictures: Vec<Arc<Image>>,
    /// A part of Luma or a model wrote it, so nothing in it names a file or asks OMP for more than to read it.
    pub foreign: bool,
    /// What `@ida` in it means: where the cursor stood in IDA when the person sent it.
    pub ida: Option<SharedString>,
}

impl Words {
    pub fn is_empty(&self) -> bool {
        self.text.trim().is_empty() && self.quotes.is_empty() && self.pictures.is_empty()
    }

    /// It has quotes, and nothing is said to them.
    pub fn mute(&self) -> bool {
        !self.quotes.is_empty() && self.text.is_empty() && self.pictures.is_empty() && self.quotes.iter().all(|q| q.reply.is_empty())
    }

    /// As it is sent, with the quotes in its text.
    pub fn packed(self) -> Self {
        Self { text: quote::pack(&self.quotes, &self.text), quotes: vec![], ..self }
    }

    /// A message that was sent or waits, back as it was in the box, with what is in there `now` after it.
    pub fn above(&self, mut now: Self) -> Self {
        let (mut quotes, mut text) = quote::unpack(&self.text);
        // Before other quotes, what was said to the last one has to stay with it.
        if let Some(last) = quotes.last_mut().filter(|_| !now.quotes.is_empty()) {
            last.reply = std::mem::take(&mut text);
        }
        now.quotes.splice(0..0, quotes);
        now.pictures.splice(0..0, self.pictures.iter().cloned());
        now.text = [text, now.text].into_iter().filter(|t| !t.trim().is_empty()).collect::<Vec<_>>().join("\n\n");
        now
    }

    /// What is saved of it.
    pub fn about(&self) -> String {
        if self.text.is_empty() { "[picture]".into() } else { self.text.clone() }
    }

    /// It in a line.
    pub fn line(&self) -> String {
        let words = crate::recipes::shown(first_part(&self.text, LENGTHY).0);
        let quotes = quote::split(&words).iter().filter(|p| matches!(p, quote::Part::Quote(_))).count();
        let text = quote::own(&words).split_whitespace().collect::<Vec<_>>().join(" ");
        let text = match quotes {
            0 => text,
            1 => format!("{text} [quote]"),
            n => format!("{text} [{n} quotes]"),
        };
        match self.pictures.len() {
            0 => text,
            1 => format!("{text} [picture]").trim_start().into(),
            n => format!("{text} [{n} pictures]").trim_start().into(),
        }
    }

}

impl From<&super::Message> for Words {
    fn from(m: &super::Message) -> Self {
        Self { text: m.prompt.to_string(), pictures: m.pictures.clone(), ..Default::default() }
    }
}

/// Pictures in OMP's words.
pub fn parts(pictures: &[Arc<Image>]) -> Vec<Value> {
    pictures.iter().map(|p| json!({ "type": "image", "data": crate::link::encode(&p.bytes), "mimeType": p.format.mime_type() })).collect()
}

/// The pictures of a message OMP kept.
pub fn kept(message: &Value) -> Vec<Arc<Image>> {
    let read = |p: &Value| Some(Arc::new(Image::from_bytes(ImageFormat::from_mime_type(p["mimeType"].as_str()?)?, crate::link::decode(p["data"].as_str()?)?)));
    message["content"].as_array().into_iter().flatten().filter(|p| p["type"] == "image").filter_map(read).collect()
}

fn format(path: &Path) -> Option<ImageFormat> {
    match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "png" => Some(ImageFormat::Png),
        "jpg" | "jpeg" => Some(ImageFormat::Jpeg),
        "webp" => Some(ImageFormat::Webp),
        "gif" => Some(ImageFormat::Gif),
        "bmp" => Some(ImageFormat::Bmp),
        _ => None,
    }
}

/// The picture in a size and a format that every model takes.
pub fn fit(picture: Image) -> Result<Image, String> {
    let sound = matches!(picture.format, ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::Webp | ImageFormat::Gif);
    let full = image::load_from_memory(&picture.bytes).map_err(|_| "This picture cannot be read.".to_string())?;
    if sound && picture.bytes.len() <= ROOM && full.width().max(full.height()) <= SIDE {
        return Ok(picture);
    }
    packed(full)
}

/// The same for one that no file has yet.
pub fn packed(full: image::DynamicImage) -> Result<Image, String> {
    let small = if full.width().max(full.height()) > SIDE { full.resize(SIDE, SIDE, image::imageops::FilterType::Triangle) } else { full };
    let write = |format: image::ImageFormat| {
        let mut out = std::io::Cursor::new(vec![]);
        let done = if format == image::ImageFormat::Jpeg { small.to_rgb8().write_to(&mut out, format) } else { small.write_to(&mut out, format) };
        done.map(|()| out.into_inner()).map_err(|_| "This picture cannot be made smaller.".to_string())
    };
    // Sharp edges, as in a screenshot, stay sharp in a PNG.
    let png = write(image::ImageFormat::Png)?;
    if png.len() <= ROOM { Ok(Image::from_bytes(ImageFormat::Png, png)) } else { Ok(Image::from_bytes(ImageFormat::Jpeg, write(image::ImageFormat::Jpeg)?)) }
}

/// The format of a picture by its first bytes, and how long its longer side is. A small file can hold a huge picture.
fn measured(bytes: &[u8]) -> Option<(ImageFormat, u32)> {
    let format = match image::guess_format(bytes).ok()? {
        image::ImageFormat::Png => ImageFormat::Png,
        image::ImageFormat::Jpeg => ImageFormat::Jpeg,
        image::ImageFormat::WebP => ImageFormat::Webp,
        image::ImageFormat::Gif => ImageFormat::Gif,
        image::ImageFormat::Bmp => ImageFormat::Bmp,
        _ => return None,
    };
    let (wide, high) = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().ok()?.into_dimensions().ok()?;
    Some((format, wide.max(high)))
}

/// A picture as it is, to look at. None: it is no picture, or too large.
pub fn to_see(bytes: &[u8]) -> Option<Arc<Image>> {
    measured(bytes).filter(|(_, side)| *side <= 2 * SIDE).map(|(format, _)| Arc::new(Image::from_bytes(format, bytes.to_vec())))
}

/// A picture from a phone, in a size and a format that every model takes. What it is shows in its first bytes.
pub fn sent_picture(bytes: &[u8]) -> Result<Image, String> {
    let (format, side) = measured(bytes).ok_or("This is not a picture Luma can read.")?;
    // The page sends none that is larger than this.
    if side > 2 * SIDE {
        return Err("This picture is too large to send from a phone.".into());
    }
    fit(Image::from_bytes(format, bytes.to_vec()))
}

/// Small views of pictures.
pub(super) fn thumbs(pictures: &[Arc<Image>], high: f32) -> impl Iterator<Item = Div> {
    pictures.iter().map(move |p| div().flex_none().rounded(px(6.)).overflow_hidden().border_1().border_color(rgb(EDGE)).child(img(p.clone()).h(px(high)).max_w(px(high * 2.2)).object_fit(ObjectFit::Cover)))
}

impl Luma {
    /// Adds a picture to the message being written.
    fn add_picture(&mut self, read: impl FnOnce() -> Result<Image, String> + Send + 'static, window: &mut Window, cx: &mut Context<Self>) {
        let id = self.current.clone();
        let Some(chat) = self.chat_mut(&id) else { return };
        chat.adding += 1;
        cx.notify();
        let picture = cx.background_spawn(async move { read().and_then(fit) });
        cx.spawn_in(window, async move |this, cx| {
            let picture = picture.await;
            let _ = this.update_in(cx, |this, window, cx| {
                let Some(chat) = this.chat_mut(&id) else { return };
                let wrong = match picture {
                    Ok(_) if chat.draft.pictures.len() >= MOST => Some(format!("A message takes up to {MOST} pictures.")),
                    Ok(picture) => {
                        chat.draft.pictures.push(Arc::new(picture));
                        None
                    }
                    Err(why) => Some(why),
                };
                let good = wrong.is_none();
                if let Some(why) = wrong {
                    this.fail(why, window, cx);
                }
                this.picture_came(&id, good, window, cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// Takes files into the message: a picture as itself, anything else by its path.
    pub fn add_files(&mut self, files: &[PathBuf], window: &mut Window, cx: &mut Context<Self>) {
        for file in files.iter().take(MOST * 2) {
            if let Some(format) = format(file) {
                let file = file.clone();
                self.add_picture(move || {
                    let name = file.file_name().unwrap_or_default().to_string_lossy().to_string();
                    let size = std::fs::metadata(&file).map_err(|_| format!("{name} cannot be opened."))?.len();
                    if size > LARGEST {
                        return Err(format!("{name} is larger than 20 MB."));
                    }
                    Ok(Image::from_bytes(format, std::fs::read(&file).map_err(|_| format!("{name} cannot be opened."))?))
                }, window, cx);
                continue;
            }
            let project = self.chat().map(|c| PathBuf::from(&c.known.project)).unwrap_or_default();
            let path = file.strip_prefix(&project).unwrap_or(file).display().to_string();
            let path = if path.contains(' ') { format!("\"{path}\"") } else { path };
            self.input.update(cx, |input, cx| {
                let gap = if input.value().get(..input.cursor()).is_none_or(|t| t.is_empty() || t.ends_with(char::is_whitespace)) { "" } else { " " };
                input.insert(format!("{gap}{path} "), window, cx);
            });
        }
        if let Some(more) = files.len().checked_sub(MOST * 2).filter(|n| *n > 0) {
            self.fail(format!("Only the first {} files were added. {more} {} left out.", MOST * 2, if more == 1 { "was" } else { "were" }), window, cx);
        }
        self.input.update(cx, |input, cx| input.focus(window, cx));
        cx.notify();
    }

    /// Whether the clipboard held something other than text for the message.
    pub(super) fn paste(&mut self, item: &ClipboardItem, window: &mut Window, cx: &mut Context<Self>) -> bool {
        // Tables and pages come with a picture of themselves, and the text is what was meant.
        if item.text().is_some_and(|t| !t.trim().is_empty()) {
            return false;
        }
        let mut found = false;
        for entry in item.entries() {
            match entry {
                ClipboardEntry::Image(picture) => {
                    let picture = picture.clone();
                    self.add_picture(move || Ok(picture), window, cx);
                }
                ClipboardEntry::ExternalPaths(files) => self.add_files(files.paths(), window, cx),
                ClipboardEntry::String(_) => continue,
            }
            found = true;
        }
        found
    }

    pub(super) fn pick_files(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: true, prompt: None });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(files))) = picked.await else { return };
            let _ = this.update_in(cx, |this, window, cx| this.add_files(&files, window, cx));
        })
        .detach();
    }

    /// The pictures of the message being written, each with a way to take it out.
    pub(super) fn drafted_pictures(&self, cx: &mut Context<Self>) -> Option<Div> {
        let chat = self.chat()?;
        let pictures = &chat.draft.pictures;
        let adding = (chat.adding > 0).then(|| {
            let what = if chat.adding == 1 { "Adding a picture\u{2026}".into() } else { format!("Adding {} pictures\u{2026}", chat.adding) };
            small().child(if chat.send_after.is_some() { format!("{what} Your message goes out as soon as that is done.") } else { what })
        });
        let out = |i: usize| {
            Button::new(("picture-out", i)).small().ghost().bg(rgb(RAISED)).icon(Icon::new(IconName::Close).xsmall()).tooltip("Take it out").on_click(cx.listener(move |this, _, _, cx| {
                let id = this.current.clone();
                if let Some(chat) = this.chat_mut(&id).filter(|c| i < c.draft.pictures.len()) {
                    chat.draft.pictures.remove(i);
                }
                cx.notify();
            }))
        };
        (!pictures.is_empty() || adding.is_some()).then(|| row().flex_wrap().gap_2().px_2().pt_1().pb_2().children(thumbs(pictures, 64.).enumerate().map(|(i, thumb)| div().relative().child(thumb).child(div().absolute().top(px(3.)).right(px(3.)).child(out(i))))).children(adding))
    }
}

#[cfg(test)]
mod tests {
    use super::{Words, fit, format, kept, parts, sent_picture};
    use gpui_kit::{Image, ImageFormat};
    use serde_json::json;
    use std::path::Path;
    use std::sync::Arc;

    fn plain(wide: u32, high: u32) -> Image {
        let mut out = std::io::Cursor::new(vec![]);
        image::RgbImage::new(wide, high).write_to(&mut out, image::ImageFormat::Png).unwrap();
        Image::from_bytes(ImageFormat::Png, out.into_inner())
    }

    #[test]
    fn a_phone_sends_nothing_huge() {
        assert!(sent_picture(&plain(4001, 1).bytes).is_err_and(|why| why.contains("too large")) && sent_picture(&plain(4000, 1).bytes).is_ok());
        assert!(sent_picture(b"GIF89a").is_err() && sent_picture(b"").is_err());
    }

    #[test]
    fn a_picture_comes_back_from_omp() {
        let words = Words { pictures: vec![Arc::new(plain(3, 2))], ..Default::default() };
        let back = kept(&json!({ "content": parts(&words.pictures) }));
        assert!(back.len() == 1 && back[0].bytes == words.pictures[0].bytes);
        assert_eq!((words.about().as_str(), words.line().as_str(), words.is_empty()), ("[picture]", "[picture]", false));
        // What was made harmless for an agent reads as it was written.
        let quiet = crate::recipes::safe("", "look at ^a/b", "", "", std::path::Path::new(""));
        assert!(quiet != "look at ^a/b" && Words { text: quiet, ..Words::default() }.line() == "look at ^a/b");
    }

    #[test]
    fn large_pictures_are_made_smaller() {
        let small = fit(plain(4000, 1000)).unwrap();
        let read = image::load_from_memory(&small.bytes).unwrap();
        assert_eq!((read.width(), read.height()), (2000, 500));
        assert!(fit(Image::from_bytes(ImageFormat::Png, b"no picture".to_vec())).is_err());
        assert!(format(Path::new("a/B.PNG")).is_some() && format(Path::new("a.txt")).is_none());
    }
}
