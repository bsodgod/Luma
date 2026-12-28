//! Applies what a swarm did in a separate copy to the folder itself. The person picks which files go there.

use super::{Copy, HIGH, Open, View, files, foot, wait};
use crate::chat::mild;
use crate::dialog::body;
use crate::look::*;
use crate::phone::Back;
use crate::undo::{self, Change, Fit, Shelf};
use crate::{Luma, hub, omp};
use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::Disableable as _;
use gpui_kit::prelude::*;
use gpui_kit::*;
use serde_json::json;
use std::sync::Arc;

pub struct Picks {
    /// The folder as the person sees it here.
    now: Arc<Copy>,
    files: Vec<(Change, Fit, bool)>,
}

/// Why nothing could be done, for the person.
fn no(why: String) -> String {
    if why.is_empty() { "Git, the folder or its copy is missing, so nothing was changed.".into() } else { why }
}

/// What becomes of a file in the folder.
fn becomes(change: &Change, fit: Fit) -> &'static str {
    match fit {
        Fit::Same if change.old.is_empty() => "will be added",
        Fit::Same if change.new.is_empty() => "will be deleted",
        Fit::Same => "will be changed",
        Fit::There => "is like that already",
        Fit::Joins => "was changed in the folder too, both go together",
        Fit::Clash if change.new.is_empty() => "was changed in the folder since. If ticked, it is deleted",
        Fit::Clash if change.old.is_empty() => "the folder has another one by now. If ticked, that is replaced",
        Fit::Clash => "was changed in the folder at the same place. If ticked, that is replaced",
        Fit::Uncovered => "stays, there is no copy of it as it is now",
    }
}

/// Whether it is ticked unless the person says otherwise.
fn goes(fit: Fit) -> bool {
    matches!(fit, Fit::Same | Fit::There | Fit::Joins)
}

fn look(shelf: &Shelf, copy: &str, changes: Vec<Change>) -> Result<Picks, String> {
    let (now, fits) = shelf.fits_in(&Shelf::open(&hub::home(), copy)?, &changes)?;
    Ok(Picks { now: now.into(), files: changes.into_iter().zip(fits).map(|(c, fit)| (c, fit, goes(fit))).collect() })
}

/// Applies these, and forgets them in the copy.
fn bring(shelf: &Shelf, copy: &str, id: &str, picked: &[Change], now: &Copy) -> Result<Vec<undo::Answer>, String> {
    let from = Shelf::open(&hub::home(), copy)?;
    shelf.bring(&from, id, picked, now)?;
    Ok(from.brought(id, picked))
}

impl Luma {
    /// Why nothing can be applied now.
    pub fn bring_waits(&self, copy: &str, into: &str) -> Option<&'static str> {
        self.at_work(copy).or_else(|| self.at_work(into))
    }

    /// Looks at how the changes fit into the folder, and lets the person pick which go there.
    pub fn pick_bring(&mut self, mut open: Open, window: &mut Window, cx: &mut Context<Self>) {
        let Some(into) = open.into.clone() else { return };
        if let Some(why) = self.bring_waits(&open.folder, &into) {
            return self.fail(why.into(), window, cx);
        }
        let (copy, changes) = (open.folder.clone(), open.files.clone());
        open.view = View::Bring { picks: None, busy: false };
        self.changes.open = Some(open);
        let looked = cx.background_spawn(undo::with(&into, move |shelf| look(shelf, &copy, changes)));
        cx.spawn_in(window, async move |this, cx| {
            let looked = looked.await;
            let _ = this.update_in(cx, |this, window, cx| {
                let Some(Open { view: View::Bring { picks: picks @ None, .. }, .. }) = &mut this.changes.open else { return };
                match looked {
                    Ok(found) => *picks = Some(found),
                    Err(why) => {
                        this.changes.open = None;
                        this.fail(no(why), window, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn bring(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Open { id, folder: copy, into: Some(into), view: View::Bring { picks: Some(picks), busy }, .. }) = &mut self.changes.open else { return };
        if *busy {
            return;
        }
        let (id, copy, into, now) = (id.clone(), copy.clone(), into.clone(), picks.now.clone());
        let picked: Vec<Change> = picks.files.iter().filter(|f| f.2).map(|f| f.0.clone()).collect();
        if let Some(why) = self.bring_waits(&copy, &into) {
            return self.fail(why.into(), window, cx);
        }
        if let Some(Open { view: View::Bring { busy, .. }, .. }) = &mut self.changes.open {
            *busy = true;
        }
        self.changes.busy = true;
        let (count, own) = (picked.len(), id.clone());
        let done = cx.background_spawn(undo::with(&into, move |shelf| bring(shelf, &copy, &own, &picked, &now)));
        cx.spawn_in(window, async move |this, cx| {
            let done = done.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.changes.busy = false;
                this.parts.ran.stale(&into);
                // The person may have closed it and opened another meanwhile.
                this.changes.open.take_if(|open| matches!(open.view, View::Bring { busy: true, .. }));
                match done {
                    Ok(left) => {
                        this.say(format!("Applied {}", files(count)), window, cx);
                        this.swarm_brought(&id, left, window, cx);
                    }
                    Err(why) => this.fail(no(why), window, cx),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// The same for a phone, with those files that the dialog here would have ticked. Says which ones wait on, and why.
    pub fn bring_away(&mut self, id: String, copy: String, into: String, changes: Vec<Change>, back: Back, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(why) = self.bring_waits(&copy, &into) {
            return back.no(why);
        }
        if self.changes.open.is_some() {
            return back.no("The PC shows a list of changed files right now. Close it there, then try again.");
        }
        self.changes.busy = true;
        let own = id.clone();
        let done = cx.background_spawn(undo::with(&into, move |shelf| {
            let picks = look(shelf, &copy, changes)?;
            let left: Vec<String> = picks.files.iter().filter(|f| !f.2).map(|(c, fit, _)| format!("{} ({})", omp::plain(&c.path), becomes(c, *fit).split(". If").next().unwrap_or_default())).collect();
            let picked: Vec<Change> = picks.files.into_iter().filter(|f| f.2).map(|f| f.0).collect();
            let rest = if picked.is_empty() { None } else { Some(bring(shelf, &copy, &own, &picked, &picks.now)?) };
            Ok((picked.len(), left, rest))
        }));
        cx.spawn_in(window, async move |this, cx| {
            let done = done.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.changes.busy = false;
                this.parts.ran.stale(&into);
                back.give(match done {
                    Ok((count, left, rest)) => {
                        if let Some(rest) = rest {
                            this.swarm_brought(&id, rest, window, cx);
                        }
                        Ok(json!({ "applied": count, "left": super::not_back(&left) }))
                    }
                    Err(why) => Err(mild(&no(why))),
                });
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn bring_form(&self, picks: Option<&Picks>, busy: bool, cx: &mut Context<Self>) -> AnyElement {
        let count = picks.map_or(0, |p| p.files.iter().filter(|f| f.2).count());
        let clash = picks.is_some_and(|p| p.files.iter().any(|f| f.1 == Fit::Clash));
        let list = match picks {
            None => wait("Looking at the files").into_any_element(),
            Some(_) if busy => wait("Applying the changes").into_any_element(),
            Some(picks) => uniform_list("bring-files", picks.files.len(), cx.processor(|this, range: std::ops::Range<usize>, _, cx| {
                let Some(Open { view: View::Bring { picks: Some(picks), .. }, .. }) = &this.changes.open else { return vec![] };
                range.filter_map(|i| Some((i, picks.files.get(i)?))).map(|(i, (c, fit, on))| {
                    let tick = cx.listener(move |this: &mut Self, on: &bool, _, cx| {
                        if let Some(Open { view: View::Bring { picks: Some(picks), .. }, .. }) = &mut this.changes.open && let Some(file) = picks.files.get_mut(i) {
                            file.2 = *on;
                        }
                        cx.notify();
                    });
                    let check = Checkbox::new(("bring-file", i)).checked(*on).disabled(matches!(fit, Fit::There | Fit::Uncovered)).accessibility_label(c.path.clone()).on_click(tick);
                    let what = small().flex_none().max_w(relative(0.6)).truncate().when(*fit == Fit::Clash, |d| d.text_color(rgb(WAIT))).child(becomes(c, *fit));
                    row().w_full().h(px(HIGH)).gap_2().px_2().child(check).child(mono().flex_1().min_w_0().truncate().text_size(px(12.)).text_color(rgb(TEXT)).child(omp::plain(&c.path))).child(what)
                }).collect::<Vec<_>>()
            }))
            .h(px(HIGH * picks.files.len().min(10) as f32))
            .min_h_0()
            .into_any_element(),
        };
        let clash = clash.then(|| small().text_color(rgb(WAIT)).child("Some files were changed in your folder too, at the same place. They stay as you have them unless you tick them."));
        let content = body("bring-body").child(list).children(clash).child(small().child("Either all ticked files are applied or none. What you leave out waits in the copy."));
        let yes = button("bring", if count == 0 { "Apply".into() } else { format!("Apply {}", files(count)) }).primary().disabled(count == 0 || busy).on_click(cx.listener(|this, _, window, cx| this.bring(window, cx)));
        let about = "The ticked files go from the copy into your folder. You can undo this afterwards.";
        self.modal(720., "Apply the changes to your folder?", about, content, foot().justify_end().child(self.cancel(if busy { "Close" } else { "Cancel" }, cx)).child(yes), cx)
    }
}
