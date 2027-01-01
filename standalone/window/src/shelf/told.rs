//! What a phone sees of the shelf: small pictures, tables and names of files. It gets no folder of the PC.

use super::{Item, Kind, STEP_PHONE, copies};
use crate::Luma;
use crate::chat::{Chat, Message, mild};
use crate::chat::pictures::packed;
use crate::link::encode;
use crate::look::{folder, maker};
use crate::phone::Back;
use gpui_kit::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// A larger picture is made smaller for the phone.
const LARGEST: u64 = 2 << 20;
/// Rows of a table right under an answer.
const ROWS: usize = 6;
const PICKS: [&str; 5] = ["", "pictures", "tables", "files", "starred"];

/// One thing in a list. Its place on the PC stays there.
fn told(item: &Item) -> Value {
    let clean = |cells: &Vec<String>| cells.iter().map(|c| mild(c)).collect::<Vec<_>>();
    json!({
        "id": item.id, "kind": item.kind, "name": mild(&item.name), "folder": folder(&item.project), "at": item.ts, "star": item.star, "size": item.size,
        "model": item.model.rsplit('/').next(), "color": format!("#{:06x}", maker(&item.model)), "columns": clean(&item.columns), "rows": item.rows.iter().map(clean).collect::<Vec<_>>(), "total": item.total,
    })
}

/// The same under its answer. A long table shows its first rows there.
fn under(item: &Item) -> Value {
    let mut said = told(item);
    if let Some(rows) = said["rows"].as_array_mut() {
        rows.truncate(ROWS);
    }
    said["total"] = item.total.max(item.rows.len()).into();
    said["hash"] = item.hash.as_str().into();
    said
}

/// A picture as an address that a page can show by itself.
fn data(path: &Path) -> Option<String> {
    let bytes = std::fs::read(path).ok()?;
    let kind = image::guess_format(&bytes).ok().filter(|k| matches!(k, image::ImageFormat::Png | image::ImageFormat::Jpeg | image::ImageFormat::WebP | image::ImageFormat::Gif))?;
    Some(format!("data:{};base64,{}", kind.to_mime_type(), encode(&bytes)))
}

/// The copy of a picture. One that is too large, or of a kind that a browser does not know, is made to fit, and without
/// that there is its small view.
fn picture(hash: &str, small: bool) -> Option<String> {
    let whole = copies::copy(hash).filter(|_| !small);
    let fits = |p: &PathBuf| std::fs::metadata(p).is_ok_and(|m| m.len() <= LARGEST);
    let as_it_is = whole.as_ref().filter(|p| fits(p)).and_then(|p| data(p));
    as_it_is.or_else(|| smaller(whole.as_ref()?)).or_else(|| data(&copies::small(hash)?))
}

fn smaller(path: &Path) -> Option<String> {
    let made = packed(image::ImageReader::open(path).ok()?.with_guessed_format().ok()?.decode().ok()?).ok()?;
    Some(format!("data:{};base64,{}", made.format.mime_type(), encode(&made.bytes)))
}

impl Luma {
    /// Only what changes when something new is there. The page asks for the list then.
    pub(super) fn shelf_told(&self, _: &str) -> Value {
        let l = &self.parts.shelf.listed;
        json!({ "total": l.total, "last": l.items.iter().map(|i| i.id).max() })
    }

    /// What is under an answer here, without the files: those are only named in its words.
    pub fn shelf_made(&self, chat: &Chat, m: &Message) -> Vec<Value> {
        self.shelf_items(chat, m).filter(|i| i.kind != Kind::File).map(|i| under(i)).collect()
    }

    pub(super) fn shelf_from_phone(&mut self, what: &str, with: &Value, back: Back, _: &mut Window, cx: &mut Context<Self>) {
        let id = with["id"].as_u64().unwrap_or_default();
        match what {
            "list" => {
                let pick = PICKS.into_iter().find(|p| with["pick"] == *p).unwrap_or_default();
                let query: String = with["query"].as_str().unwrap_or_default().chars().take(200).collect();
                self.shelf_phone(json!({ "op": "shelf_list", "pick": pick, "query": query, "most": STEP_PHONE }), back, cx, |found| {
                    let items: Vec<Item> = serde_json::from_value(found["items"].clone()).ok()?;
                    Some(json!({ "items": items.iter().map(told).collect::<Vec<_>>(), "found": found["found"], "total": found["total"] }))
                });
            }
            // Only what has a number on the shelf, so a phone cannot ask for any other file.
            "one" | "picture" => {
                let (small, picked) = (with["small"] == true, what == "picture");
                self.shelf_phone(json!({ "op": "shelf_read", "item": id }), back, cx, move |found| {
                    let item: Item = serde_json::from_value(found).ok()?;
                    if picked { Some(json!({ "data": picture(&item.hash, small).filter(|_| item.kind == Kind::Picture)? })) } else { Some(told(&item)) }
                });
            }
            // One under an answer, which may have no number yet.
            "made" => {
                let (small, hash) = (with["small"] == true, with["hash"].as_str().unwrap_or_default().to_string());
                let at = with["at"].as_u64().and_then(|at| usize::try_from(at).ok()).unwrap_or(usize::MAX);
                let chat = self.chats.iter().find(|c| with["chat"] == c.known.id.as_str());
                let there = chat.and_then(|c| Some(self.shelf_items(c, c.messages.get(at)?).any(|i| i.kind == Kind::Picture && i.hash == hash))).unwrap_or_default();
                if !there {
                    return back.no("This picture is not in the chat any more.");
                }
                cx.background_spawn(async move { back.give(picture(&hash, small).map(|data| json!({ "data": data })).ok_or_else(|| "The copy of this picture is gone.".into())) }).detach();
            }
            "star" => {
                self.shelf_mark(id, with["on"] == true, cx);
                back.done(Ok(()));
            }
            _ => back.no("This is done on the PC."),
        }
    }

    /// Asks the history for a phone, and makes of the answer what the phone gets.
    fn shelf_phone(&self, ask: Value, back: Back, cx: &mut Context<Self>, make: impl FnOnce(Value) -> Option<Value> + Send + 'static) {
        let Some(answer) = self.history.ask(ask) else { return back.no("The shelf is kept with the history, and that is not running.") };
        cx.background_spawn(async move {
            let made = answer.await.ok().and_then(|mut a| make(a["data"].take()));
            back.give(made.ok_or_else(|| "This is no longer on the shelf.".into()));
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::{picture, smaller, told, under};
    use super::super::{Item, Kind};

    #[test]
    fn a_phone_gets_no_place_on_the_pc() {
        let home = crate::hub::user().join("work").display().to_string();
        let item = Item { id: 4, project: home.clone(), path: "docs\\plan.md".into(), name: "plan.md".into(), chat: "c1".into(), kind: Kind::File, model: "anthropic/claude-x".into(), ..Default::default() };
        let said = told(&item);
        assert_eq!((said["name"].as_str(), said["folder"].as_str(), said["kind"].as_str()), (Some("plan.md"), Some("work"), Some("file")));
        assert!(!said.to_string().contains("docs"));
        // A title is a model's own, and may have it.
        assert_eq!(told(&Item { name: format!("{home}\\a.md"), ..Default::default() })["name"], "~\\work\\a.md");
        let table = Item { columns: vec!["File".into()], rows: vec![vec![format!("{home}\\b.md")]], ..Default::default() };
        assert_eq!(told(&table)["rows"][0][0], "~\\work\\b.md");
    }

    #[test]
    fn under_an_answer_are_the_first_rows() {
        let table = Item { kind: Kind::Table, columns: vec!["N".into()], rows: (0..20).map(|n| vec![n.to_string()]).collect(), ..Default::default() };
        let said = under(&table);
        assert_eq!((said["rows"].as_array().unwrap().len(), said["total"].as_u64()), (6, Some(20)));
        assert_eq!(under(&Item { kind: Kind::Picture, hash: "ab.png".into(), ..Default::default() })["hash"], "ab.png");
    }

    #[test]
    fn a_picture_that_is_too_large_is_made_to_fit() {
        let path = std::env::temp_dir().join(format!("luma-told-{}.bmp", std::process::id()));
        image::RgbImage::new(3000, 1500).save(&path).unwrap();
        let said = smaller(&path);
        std::fs::remove_file(&path).unwrap();
        let bytes = crate::link::decode(said.unwrap().split_once("base64,").unwrap().1).unwrap();
        assert_eq!(image::load_from_memory(&bytes).unwrap().width(), 2000);
    }

    #[test]
    fn a_phone_cannot_ask_for_another_file() {
        for hash in ["..\\..\\config.json", "C:\\Windows\\win.ini", "", "x.png"] {
            assert_eq!(picture(hash, false), None);
        }
    }
}
