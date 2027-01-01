//! The list a model is picked from: every model of every account, by account, with a search box. Each account says what is
//! left of its plan.

use crate::{Page, Luma, cyber};
use crate::hub::{Account, Model, Snapshot};
use crate::layers::list_open;
use crate::look::*;
use crate::usage::{Left, sign};
use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::component::combobox::{Combobox, ComboboxEvent, ComboboxState};
use gpui_kit::component::searchable_list::{SearchableGroup, SearchableListDelegate, SearchableListItem, SearchableVec};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Icon, IconName, IndexPath, Sizable as _};
use gpui_kit::prelude::*;
use gpui_kit::*;

#[derive(Clone)]
pub struct Entry {
    /// "provider/model".
    value: String,
    id: SharedString,
    name: SharedString,
    /// Whose it is, by its place in the list.
    of: usize,
    /// What is left of a limit that only this model has.
    left: Option<Left>,
}

impl SearchableListItem for Entry {
    type Value = String;

    fn title(&self) -> SharedString {
        self.id.clone()
    }

    fn value(&self) -> &String {
        &self.value
    }

    fn matches(&self, query: &str) -> bool {
        // "claude haiku" finds claude-haiku-5-5, and "cvp" or "daybreak" all that have it.
        let text = format!("{} {} {}", self.value, self.name, cyber::access(&self.value).unwrap_or_default()).to_lowercase();
        query.to_lowercase().split_whitespace().all(|word| text.contains(word))
    }

    fn render(&self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let named = !self.name.is_empty() && self.name != self.id;
        let badge = cyber::badge(&self.value);
        row().w_full().gap_2().child(dot(maker(&self.value))).child(div().flex_1().min_w_0().truncate().child(self.id.clone())).when(named && self.left.is_none() && badge.is_none(), |d| d.child(small().flex_none().max_w(px(170.)).truncate().child(self.name.clone()))).children(badge).children(self.left.as_ref().map(|left| sign(Some(left), "")))
    }
}

/// An account above its models.
#[derive(Clone, PartialEq)]
struct Head {
    label: SharedString,
    left: Option<Left>,
    paid: &'static str,
}

/// The list as the kit has it, with heads that say more than a name.
pub struct Groups {
    heads: Vec<Head>,
    all: SearchableVec<SearchableGroup<Entry>>,
}

impl SearchableListDelegate for Groups {
    type Item = Entry;

    fn sections_count(&self, cx: &App) -> usize {
        self.all.sections_count(cx)
    }

    fn items_count(&self, section: usize) -> usize {
        self.all.items_count(section)
    }

    fn item(&self, at: IndexPath) -> Option<&Entry> {
        self.all.item(at)
    }

    fn position<V>(&self, value: &V) -> Option<IndexPath>
    where
        Entry: SearchableListItem<Value = V>,
        V: PartialEq,
    {
        self.all.position(value)
    }

    fn perform_search(&mut self, query: &str, window: &mut Window, cx: &mut App) -> Task<()> {
        self.all.perform_search(query, window, cx)
    }

    fn render_section_header(&self, section: usize, _: &mut Window, _: &mut App) -> Option<AnyElement> {
        // The search leaves out accounts, so the place in the list says nothing.
        let head = self.heads.get(self.item(IndexPath::default().section(section))?.of)?;
        let name = div().min_w_0().truncate().text_size(px(13.)).text_color(rgb(DIM)).child(head.label.clone());
        Some(row().justify_between().gap_3().px_2().pt(px(6.)).pb(px(2.)).child(name).child(sign(head.left.as_ref(), head.paid)).into_any_element())
    }
}

pub struct Picker {
    state: Entity<ComboboxState<Groups>>,
    /// What the list was last made of.
    listed: (Vec<String>, Vec<Head>),
    view: WeakEntity<Luma>,
    _picked: Subscription,
}

fn heads(snapshot: &Snapshot) -> Vec<Head> {
    snapshot.accounts().into_iter().map(|a| Head { left: snapshot.left(&a.provider), paid: snapshot.paid(&a.provider), label: a.label.into() }).collect()
}

fn groups(snapshot: &Snapshot, heads: Vec<Head>) -> Groups {
    let entry = |of: usize, provider: &str, m: &Model| {
        let value = format!("{provider}/{}", m.id);
        // What the whole account has left stands above.
        let left = snapshot.left_for(&value).filter(|left| heads[of].left.as_ref().is_none_or(|whole| left.pct < whole.pct));
        Entry { value, id: m.id.clone().into(), name: m.name.clone().unwrap_or_default().into(), of, left }
    };
    let group = |(of, a): (usize, &Account)| SearchableGroup::new(a.label.clone()).items(snapshot.models(&a.provider, &a.profile).iter().map(|m| entry(of, &a.provider, m)));
    let all = SearchableVec::new(snapshot.accounts().iter().enumerate().map(group).collect::<Vec<_>>());
    Groups { heads, all }
}

impl Picker {
    pub fn new(window: &mut Window, cx: &mut Context<Luma>) -> Self {
        let state = cx.new(|cx| ComboboxState::new(groups(&Snapshot::default(), vec![]), vec![], window, cx).searchable(true));
        let _picked = cx.subscribe_in(&state, window, |this, list, event: &ComboboxEvent<Groups>, window, cx| match event {
            ComboboxEvent::Change(values) => {
                if let Some(value) = values.first() {
                    this.choose_model(value.clone(), window, cx);
                    cx.notify();
                }
            }
            // The list gives the keyboard to its own button, and what one types next is meant for the box.
            ComboboxEvent::Confirm(_) => {
                let list = list.clone();
                cx.defer_in(window, move |this, window, cx| {
                    if this.page == Page::Chat && !this.covered() && list.focus_handle(cx).contains_focused(window, cx) {
                        this.input.update(cx, |input, cx| input.focus(window, cx));
                    }
                });
            }
        });
        Self { state, listed: Default::default(), view: cx.weak_entity(), _picked }
    }
}

/// Whether the list has to be made anew, and whether its mark has to be set. Both throw away what is typed in it, so they
/// wait while somebody looks for something. What was typed is still there after it closed.
fn syncs(new: bool, differs: bool, typed: bool, open: bool) -> (bool, bool) {
    if typed && open { (false, false) } else { (new, new || differs || typed) }
}

impl Luma {
    /// Lists the models there are now, and marks the one in use.
    pub fn sync_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let s = &self.state.snapshot;
        let now = (s.choices(), heads(s));
        let model = self.model();
        let list = self.picker.state.read(cx);
        let typed = !list.query(cx).is_empty();
        let (list, marks) = syncs(now != self.picker.listed, list.selected_value() != model, typed, typed && list_open(window));
        let new = list.then(|| groups(s, now.1.clone()));
        if new.is_some() {
            self.picker.listed = now;
        }
        self.picker.state.update(cx, |state, cx| {
            if let Some(groups) = new {
                state.set_items(groups, window, cx);
            }
            if marks {
                state.set_selected_values(model.as_slice(), window, cx);
            }
        });
    }

    pub fn picker(&self) -> Option<impl IntoElement + use<>> {
        let model = self.model().unwrap_or_default();
        if model.is_empty() && self.state.snapshot.choices().is_empty() {
            return None;
        }
        // The name alone would not tell that this costs extra.
        let name = format!("{}{}", model.rsplit('/').next().unwrap_or(&model), self.state.snapshot.mark(&model));
        let left = self.state.snapshot.left_for(&model).filter(Left::is_low);
        // A chat whose model is gone gets another one here.
        let (color, name) = if model.is_empty() { (None, "Pick a model".into()) } else { (Some(maker(&model)), name) };
        let access = cyber::word(&model);
        let view = self.picker.view.clone();
        let whole = model.clone();
        Some(div().flex_none().child(Combobox::new(&self.picker.state).appearance(false).render_trigger(move |list, _, _| {
            let caret = Icon::new(IconName::ChevronDown).xsmall().text_color(rgb(DIM));
            row().id("model").test_support().aria_label("Model").gap_1().h(px(24.)).px_2().rounded(px(6.)).text_size(px(12.)).cursor_pointer().hover(|d| d.bg(rgb(HOVER))).children(color.map(dot)).child(name.clone()).children(access.map(tag)).children(left.as_ref().map(|left| {
                let tip = format!("{}: {}", left.window, left.text());
                // It would cover the open list, which says the same.
                small().id("model-left").text_color(rgb(left.color())).child(left.short()).when(!list.is_open(), |d| d.tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx)))
            })).child(caret)
        }).footer(move |_, _| {
            let (view, whole) = (view.clone(), whole.clone());
            let told = view.clone();
            let tell = (!whole.is_empty()).then(|| button("model-instructions", "Instructions…").ghost().accessibility_label("Instructions for this model").on_click(move |_, window, cx| {
                window.dispatch_action(Box::new(gpui_kit::base::actions::Cancel), cx);
                let (view, whole) = (told.clone(), whole.clone());
                window.on_next_frame(move |window, cx| {
                    let _ = view.update(cx, |this, cx| this.instruct_for(whole, window, cx));
                });
            }));
            row().px_2().py(px(5.)).child(button("ask-several", "Ask several…").ghost().accessibility_label("Ask several models at once").on_click(move |_, window, cx| {
                // The list closes first, and gives the keyboard back to the button it hangs on.
                window.dispatch_action(Box::new(gpui_kit::base::actions::Cancel), cx);
                let view = view.clone();
                window.on_next_frame(move |window, cx| {
                    let _ = view.update(cx, |this, cx| this.versus_ask(window, cx));
                });
            })).children(tell)
        }).search_placeholder("Search models…").menu_width(px(420.)).menu_max_h(px(400.)).empty(|_, _| small().p_4().child("No model matches."))))
    }
}

#[cfg(test)]
mod tests {
    use super::syncs;

    #[test]
    fn what_is_typed_into_the_list_stays_while_it_is_open() {
        // New, another mark, something typed, open.
        assert_eq!(syncs(true, true, true, true), (false, false));
        assert_eq!((syncs(false, false, false, true), syncs(false, true, false, true), syncs(true, false, false, false)), ((false, false), (false, true), (true, true)));
        // Closed with something in it: the next time it shows all.
        assert_eq!(syncs(false, false, true, false), (false, true));
    }
}
