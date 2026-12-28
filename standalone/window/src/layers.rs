//! Who has the keyboard while something lies over the page, and who gets it back afterwards.

use crate::{Page, Luma};
use gpui_kit::component::FocusTrapElement as _;
use gpui_kit::prelude::*;
use gpui_kit::*;

/// What lies over the page, from below to above. `close_dialogs` closes the upper ones first.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Layer {
    /// A form of a page or of a feature.
    Form,
    /// The question whether a phone may come in.
    Phone,
    Palette,
    /// "Are you sure?"
    Sure,
}

impl Layer {
    const ALL: [Self; 4] = [Self::Form, Self::Phone, Self::Palette, Self::Sure];

    fn name(self) -> &'static str {
        match self {
            Self::Form => "layer-form",
            Self::Phone => "layer-phone",
            Self::Palette => "layer-palette",
            Self::Sure => "layer-sure",
        }
    }
}

/// What had the keyboard on the page before something lay over it.
struct Before {
    handle: FocusHandle,
    /// One writes in it.
    field: bool,
    page: Page,
}

pub struct Layers {
    handles: [FocusHandle; 4],
    /// Which of them were there at the last look.
    open: [bool; 4],
    /// There was a picture of the window. Before it nothing can be asked about what has the keyboard.
    drawn: bool,
    before: Option<Before>,
    /// What had the keyboard in each of them last.
    last: [Option<FocusHandle>; 4],
}

/// Where the keyboard goes when a layer came or went.
#[derive(Clone, Copy, Debug, PartialEq)]
enum To {
    /// Where it is, it was put on purpose.
    Stay,
    /// The upper layer itself, and none of its buttons: an Enter that is still on its way must not answer it.
    Card,
    /// What had it in that layer before another one covered it.
    Under,
    /// What had it on the page.
    Before,
    /// The message box.
    Box,
    Root,
}

/// What `keys_to` goes by.
#[derive(Clone, Copy, Debug, Default)]
struct Now {
    /// Something lies over the page.
    covered: bool,
    /// What has the keyboard lies in the upper layer, or without one on the page.
    placed: bool,
    /// What had it in the upper layer is still there.
    under: bool,
    /// What had it on the page is still there, and the page is the same.
    before: bool,
    /// That is a field one writes in.
    field: bool,
    chat: bool,
}

fn keys_to(now: Now) -> To {
    match now {
        Now { placed: true, .. } => To::Stay,
        Now { covered: true, under: true, .. } => To::Under,
        Now { covered: true, .. } => To::Card,
        // On the page with the chat what one types goes into the box, unless one wrote elsewhere.
        Now { before: true, field, chat, .. } if field || !chat => To::Before,
        Now { chat: true, .. } => To::Box,
        _ => To::Root,
    }
}

/// Whether a menu or a list with a search is open. Not to be asked before the window was drawn once. A closed one can have the keyboard too, but holds no field.
pub fn list_open(window: &Window) -> bool {
    let all = window.context_stack();
    let has = |name: &str| all.iter().any(|c| c.contains(name));
    has("PopupMenu") || has("Combobox") && has("Input")
}

impl Layers {
    pub fn new(cx: &mut App) -> Self {
        Self { handles: std::array::from_fn(|_| cx.focus_handle()), open: [false; 4], drawn: false, before: None, last: Default::default() }
    }

    /// The upper one that is open.
    fn top(&self) -> Option<usize> {
        self.open.iter().rposition(|open| *open)
    }

    /// What gets the keyboard when what had it is gone.
    pub fn floor(&self) -> Option<&FocusHandle> {
        self.top().map(|at| &self.handles[at])
    }
}

impl Luma {
    /// Puts each layer that has something in it into a frame that Tab does not leave.
    pub(crate) fn layered(&self, layers: [Vec<AnyElement>; 4]) -> ([bool; 4], Vec<AnyElement>) {
        let open = layers.each_ref().map(|all| !all.is_empty());
        let frames = layers.into_iter().zip(Layer::ALL).filter(|(all, _)| !all.is_empty()).map(|(all, layer)| div().absolute().inset_0().children(all).focus_trap(layer.name(), &self.layers.handles[layer as usize]).into_any_element());
        (open, frames.collect())
    }

    /// Runs at each drawing: remembers who has the keyboard, and hands it on when something came or went.
    pub(crate) fn settle_layers(&mut self, open: [bool; 4], window: &mut Window, cx: &mut Context<Self>) {
        let (focused, page) = (window.focused(cx), self.page);
        let layers = &mut self.layers;
        if std::mem::replace(&mut layers.open, open) != open {
            // Which of them holds what is only known once they are drawn.
            return cx.defer_in(window, |this, window, cx| this.hand_keys(window, cx));
        }
        if !layers.drawn {
            return cx.defer_in(window, |this, _, _| this.layers.drawn = true);
        }
        match layers.top() {
            Some(at) => {
                if let Some(handle) = focused.filter(|f| layers.handles[at].contains(f, window)) {
                    layers.last[at] = Some(handle);
                }
            }
            // A menu goes when it is used, so it is no place to come back to.
            None if !list_open(window) => {
                let field = window.context_stack().iter().any(|c| c.contains("Input"));
                layers.before = focused.map(|handle| Before { handle, field, page });
            }
            None => {}
        }
    }

    fn hand_keys(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let layers = &mut self.layers;
        let top = layers.top();
        for at in 0..layers.open.len() {
            if !layers.open[at] {
                layers.last[at] = None;
            }
        }
        let focused = window.focused(cx);
        let area = top.map_or(&self.focus, |at| &layers.handles[at]);
        let last = top.and_then(|at| layers.last[at].clone());
        let before = layers.before.as_ref().filter(|b| b.page == self.page && b.handle != self.focus && self.focus.contains(&b.handle, window));
        let now = Now {
            covered: top.is_some(),
            placed: focused.is_some_and(|f| f != self.focus && area.contains(&f, window)),
            under: last.as_ref().is_some_and(|last| area.contains(last, window)),
            before: before.is_some(),
            field: before.is_some_and(|b| b.field),
            chat: self.page == Page::Chat,
        };
        let to = match keys_to(now) {
            To::Stay => return,
            To::Card => Some(area.clone()),
            To::Under => last,
            To::Before => before.map(|b| b.handle.clone()),
            To::Box => return self.input.update(cx, |input, cx| input.focus(window, cx)),
            To::Root => Some(self.focus.clone()),
        };
        if let Some(to) = to {
            window.focus(&to, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Layer, Now, To, keys_to};

    #[test]
    fn what_lies_over_the_page_has_the_keyboard_and_gives_it_back() {
        let over = Now { covered: true, before: true, field: true, chat: true, ..Default::default() };
        // A question over the box that was written in, and a form that put the cursor into its own field.
        assert_eq!((keys_to(over), keys_to(Now { placed: true, ..over })), (To::Card, To::Stay));
        // The question over a form is gone.
        assert_eq!(keys_to(Now { under: true, ..over }), To::Under);
        let free = Now { covered: false, ..over };
        // Back into the field, or elsewhere if what was done went there.
        assert_eq!((keys_to(free), keys_to(Now { placed: true, ..free })), (To::Before, To::Stay));
        // On the chat a button does not get it back, or what is typed next would be lost.
        assert_eq!((keys_to(Now { field: false, ..free }), keys_to(Now { field: false, chat: false, ..free })), (To::Box, To::Before));
        assert_eq!((keys_to(Now { before: false, ..free }), keys_to(Now { before: false, chat: false, ..free })), (To::Box, To::Root));
    }

    #[test]
    fn each_layer_has_its_own_place() {
        assert_eq!(Layer::ALL.map(|layer| layer as usize), [0, 1, 2, 3]);
    }
}
