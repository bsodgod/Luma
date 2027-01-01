//! What the agents of a test wrote down. Some of it may come from the tested site, so Luma shows it as text and runs none of it.

use super::site::{escaped, some};
use super::trail::size;
use super::{Open, Site, Told};
use crate::Luma;
use crate::dialog::{body, foot, once};
use crate::look::*;
use gpui_kit::base::SelectableText;
use gpui_kit::component::Disableable as _;
use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::component::Sizable as _;
use gpui_kit::component::spinner::Spinner;
use gpui_kit::prelude::*;
use gpui_kit::*;
use serde::Deserialize;
use std::path::Path;

const FILES: [Column; 3] = [(1., 200.), (0., 92.), (0., 76.)];

#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Entry {
    name: String,
    path: String,
    dir: bool,
    size: u64,
    /// In thousandths of a second since 1970.
    mtime: i64,
}

/// What stands in a file, if Artex gives it as a text.
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Content {
    binary: bool,
    too_large: bool,
    content: String,
}

impl Site {
    /// What is in a folder of Artex. One that nobody wrote into yet is not there.
    pub(super) fn folder(&self, path: &str) -> Told<Vec<Entry>> {
        #[derive(Default, Deserialize)]
        #[serde(default)]
        struct All {
            #[serde(deserialize_with = "some")]
            entries: Vec<Entry>,
        }
        match self.raw("GET", &format!("/api/workspace/list?path={}", escaped(path)), None)? {
            (404, text) if text.contains("does not exist") => Ok(vec![]),
            (code, text) => super::site::read(code, &text, true).map(|v| serde_json::from_value::<All>(v).unwrap_or_default().entries),
        }
    }
}

impl Luma {
    pub(super) fn artex_files(&self, cx: &mut Context<Self>) -> AnyElement {
        let a = &self.parts.artex;
        let (root, sub) = a.trail.folder(a.live.test.as_deref().unwrap_or_default());
        let go = |id: SharedString, name: String, to: String, on: bool, cx: &mut Context<Self>| {
            button(id, name).ghost().disabled(on).on_click(cx.listener(move |this, _, window, cx| this.artex_enter_folder(to.clone(), window, cx)))
        };
        // Each folder on the way leads back to itself.
        let parts: Vec<&str> = sub.split('/').filter(|p| !p.is_empty()).collect();
        let first = go("artex-folder-top".into(), "Files".into(), String::new(), parts.is_empty(), cx);
        let way: Vec<_> = (0..parts.len()).map(|i| {
            let step = go(SharedString::from(format!("artex-folder-{i}")), parts[i].to_string(), parts[..=i].join("/"), i + 1 == parts.len(), cx);
            row().child(small().child("/")).child(step)
        }).collect();
        let bar = row().flex_none().flex_wrap().px_2().py(px(6.)).border_b_1().border_color(rgb(LINE)).child(first).children(way);
        let Some(all) = a.trail.files(&root, &sub) else { return col().size_full().child(bar).child(self.artex_wait()).into_any_element() };
        let rows = all.iter().enumerate().map(|(i, e)| {
            let (one, root) = (e.clone(), root.clone());
            keyed(line(("artex-file", i)))
                .test_support()
                .role(Role::Button)
                .aria_label(e.name.clone())
                .cursor_pointer()
                .child(cell(FILES[0]).child(div().truncate().font_family(MONO).text_size(px(12.)).child(if e.dir { format!("{}/", e.name) } else { e.name.clone() })))
                .child(cell(FILES[1]).text_color(rgb(DIM)).child(super::trail::time(e.mtime / 1000).map(|t| super::trail::day(&t)).unwrap_or_default()))
                .child(cell(FILES[2]).text_right().text_color(rgb(DIM)).child(if e.dir { String::new() } else { size(e.size) }))
                .on_click(cx.listener(move |this, _, window, cx| match one.path.strip_prefix(&root).filter(|_| one.dir) {
                    Some(sub) => this.artex_enter_folder(sub.trim_matches('/').to_string(), window, cx),
                    None if !one.dir => this.artex_file_open(one.clone(), window, cx),
                    None => {}
                }))
                .into_any_element()
        }).collect();
        let none = if sub.is_empty() { "No file yet. What the agents save comes here." } else { "This folder is empty." };
        let list = col().p_3().children(self.artex_trail_wrong()).child(numbers(&FILES, &["Name", "Changed", "Size"], &[2], rows, none));
        col().size_full().child(bar).child(div().id("artex-files").flex_1().min_h_0().overflow_y_scroll().child(list)).into_any_element()
    }

    fn artex_enter_folder(&mut self, sub: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(test) = self.parts.artex.live.test.clone() else { return };
        self.parts.artex.trail.enter(test, sub);
        self.artex_trace(window, cx);
        cx.notify();
    }

    fn artex_file_open(&mut self, e: Entry, window: &mut Window, cx: &mut Context<Self>) {
        let Some(site) = self.parts.artex.site.clone() else { return };
        let path = e.path.clone();
        self.parts.artex.open = Some(Open::File(e, None));
        let asked = path.clone();
        self.artex_ask(move || site.get::<Content>(&format!("/api/workspace/read?path={}", escaped(&asked))), window, cx, move |this, came, window, cx| {
            let Some(Open::File(_, all)) = this.parts.artex.open.as_mut().filter(|o| matches!(o, Open::File(e, _) if e.path == path)) else { return };
            match came {
                Ok(content) => *all = Some(content),
                Err(why) => {
                    this.parts.artex.open = None;
                    this.fail(why.words(), window, cx);
                }
            }
        });
    }

    pub(super) fn artex_file_form(&self, e: &Entry, all: Option<&Content>, cx: &mut Context<Self>) -> AnyElement {
        let text = match all {
            None => row().gap_2().child(Spinner::new().small()).child(small().child("Reading it…")).into_any_element(),
            Some(c) if c.too_large => say("It is too large to show here. Save it to read it.").into_any_element(),
            Some(c) if c.binary => say("It is no text. Save it to look at it.").into_any_element(),
            Some(c) => {
                let (text, more) = first_part(&c.content, LENGTHY);
                let words = div().p_3().bg(rgb(INSET)).rounded(px(6.)).font_family(MONO).text_size(px(12.)).text_color(rgb(SOFT)).child(SelectableText::new("artex-file-text", if text.is_empty() { "It is empty.".to_string() } else { text.to_string() }));
                col().gap_2().child(words).children(rest_of(more).map(|t| small().child(t))).into_any_element()
            }
        };
        let (path, name) = (e.path.clone(), e.name.clone());
        let save = button("artex-file-save", "Save as a file…").outline().on_click(once(cx, move |this, window, cx| this.artex_fetch_to(format!("/api/workspace/download?path={}", escaped(&path)), name.clone(), "Saved. Some of it may come from the tested site, so open it with care.", window, cx)));
        self.modal(720., e.name.clone(), size(e.size), body("artex-file-form").child(text), foot().justify_end().child(save).child(self.cancel("Close", cx)), cx)
    }

    /// Asks where to, and saves there what Artex has at `from`.
    pub(super) fn artex_fetch_to(&mut self, from: String, name: String, said: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(site) = self.parts.artex.site.clone() else { return };
        let folder = self.saved.project.clone().unwrap_or_default();
        // A name of Artex is one of Linux, which may have what Windows does not take.
        let name: String = name.chars().map(|c| if c.is_control() || "<>:\"/\\|?*".contains(c) { '_' } else { c }).collect();
        let picked = cx.prompt_for_new_path(Path::new(&folder), Some(&name));
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(path))) = picked.await else { return };
            let to = path.clone();
            let _ = this.update_in(cx, |this, window, cx| {
                this.artex_ask(move || site.fetch(&from, &to), window, cx, move |this, done, window, cx| match done {
                    Ok(whole) => {
                        this.say(if whole { said } else { "Saved, but only the newest 1000 requests. Search for some to save older ones." }, window, cx);
                        cx.reveal_path(&path);
                    }
                    Err(why) => this.fail(format!("It was not saved. {}", why.words()), window, cx),
                });
            });
        })
        .detach();
    }
}
