//! What an answer waits for: may a tool run, or what does the person want?

use crate::Luma;
use crate::form::{Field, Given, Kind as Asked, Part};
use crate::look::*;
use crate::omp::{Ask, Kind};
use gpui_kit::component::Icon;
use gpui_kit::component::IconName;
use gpui_kit::component::Sizable as _;
use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::component::input::{Input, InputState, Textarea, TextareaState};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::prelude::*;
use gpui_kit::*;

/// What stands in a field now.
enum Held {
    Choice(Vec<bool>, Option<Entity<InputState>>),
    Line(Entity<InputState>),
    Page(Entity<TextareaState>),
    Card(Option<bool>),
}

/// A form while it is filled in.
pub struct Sheet {
    held: Vec<Held>,
    /// What it still lacks.
    lacks: Option<String>,
}

impl Sheet {
    pub fn new(ask: &Ask, window: &mut Window, cx: &mut Context<Luma>) -> Self {
        let mut hold = |field: &Field| match &field.kind {
            Asked::Choice { options, other, .. } => Held::Choice(options.iter().map(|o| o.on).collect(), other.then(|| cx.new(|cx| InputState::new(window, cx).placeholder("Something else…")))),
            Asked::Text { value, hint, long: true, .. } => Held::Page(cx.new(|cx| TextareaState::new(window, cx).placeholder(hint.clone()).auto_grow(4, 4).default_value(value.clone()))),
            Asked::Text { value, hint, secret, .. } => Held::Line(cx.new(|cx| InputState::new(window, cx).placeholder(hint.clone()).masked(*secret).default_value(value.clone()))),
            Asked::Card { .. } => Held::Card(None),
        };
        Self { held: ask.form.fields.iter().map(&mut hold).collect(), lacks: None }
    }

    fn given(&self, cx: &App) -> Vec<Given> {
        let given = |held: &Held| match held {
            Held::Choice(on, typed) => Given::Choice(on.clone(), typed.as_ref().map_or(String::new(), |t| t.read(cx).value().to_string())),
            Held::Line(text) => Given::Text(text.read(cx).value().to_string()),
            Held::Page(text) => Given::Text(text.read(cx).value().to_string()),
            Held::Card(side) => Given::Card(*side),
        };
        self.held.iter().map(given).collect()
    }
}

/// A line to pick, with a mark that shows whether it is picked.
fn option(id: SharedString, label: &str, many: bool, on: bool) -> impl StatefulInteractiveElement + Styled + IntoElement {
    let mark = div()
        .flex_none()
        .mt(px(2.))
        .size(px(14.))
        .flex()
        .items_center()
        .justify_center()
        .border_1()
        .border_color(rgb(if on { LIGHT } else { DIM }))
        .when(many, |d| d.rounded(px(4.)))
        .when(!many, |d| d.rounded_full())
        .when(on && many, |d| d.bg(rgb(LIGHT)).child(Icon::new(IconName::Check).xsmall().text_color(rgb(DARK))))
        .when(on && !many, |d| d.child(div().size(px(6.)).rounded_full().bg(rgb(LIGHT))));
    choice(div().id(id))
        .test_support()
        .aria_label(label.to_string())
        .flex()
        .items_start()
        .gap_2()
        .px_2()
        .py(px(5.))
        .rounded(px(6.))
        .cursor_pointer()
        .hover(|d| d.bg(rgb(HOVER)))
        .child(mark)
        .child(div().flex_1().min_w_0().child(label.to_string()))
}

impl Luma {
    /// Changes a field of the form with this question's id.
    fn fill(&mut self, ask: &str, i: usize, change: impl FnOnce(&mut Held), cx: &mut Context<Self>) {
        if let Some(sheet) = self.sheets.get_mut(ask) {
            sheet.lacks = None;
            if let Some(held) = sheet.held.get_mut(i) {
                change(held);
            }
            cx.notify();
        }
    }

    fn submit(&mut self, ask: &Ask, cx: &mut Context<Self>) {
        let Some(sheet) = self.sheets.get_mut(&ask.id) else { return };
        match crate::omp::filled(ask, &sheet.given(cx)) {
            Ok(reply) => self.reply(ask, &reply, cx),
            Err(lacks) => {
                sheet.lacks = Some(lacks);
                self.remeasure_last(&ask.chat, cx);
                cx.notify();
            }
        }
    }

    fn asked(&self, ask: &Ask, i: usize, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (field, held) = (&ask.form.fields[i], self.sheets.get(&ask.id)?.held.get(i)?);
        let id = |j: usize| SharedString::from(format!("{}-{i}-{j}", ask.id));
        let label = |d: Div| d.when(!field.label.is_empty(), |d| d.child(div().font_weight(FontWeight::MEDIUM).child(field.label.clone())));
        let base = label(col().gap(px(5.)));
        Some(match (&field.kind, held) {
            (Asked::Choice { many, options, .. }, Held::Choice(on, other)) => {
                let many = *many;
                let lines = options.iter().enumerate().map(|(j, o)| {
                    let key = ask.id.clone();
                    let line = option(id(j), &o.label, many, on[j]);
                    if o.off_limits {
                        return line.tab_stop(false).opacity(0.5).into_any_element();
                    }
                    line.on_click(cx.listener(move |this, _, _, cx| {
                        let turn = |held: &mut Held| {
                            if let Held::Choice(on, _) = held {
                                let now = !on[j];
                                if !many {
                                    on.fill(false);
                                }
                                on[j] = now || (!many && on.len() > 1);
                            }
                        };
                        this.fill(&key, i, turn, cx)
                    }))
                    .into_any_element()
                });
                base.child(col().children(lines)).children(other.as_ref().map(|o| div().pl(px(30.)).child(Input::new(o).bg(rgb(INSET))))).into_any_element()
            }
            (_, Held::Line(text)) => base.child(Input::new(text).bg(rgb(INSET))).into_any_element(),
            (_, Held::Page(text)) => base.child(Textarea::new(text).bg(rgb(INSET))).into_any_element(),
            (Asked::Card { yes, no }, Held::Card(side)) => {
                let pick = |j: usize, name: &str, means: bool| {
                    let key = ask.id.clone();
                    chip(id(j), name.to_string(), *side == Some(means)).on_click(cx.listener(move |this, _, _, cx| {
                        this.fill(&key, i, |held| if let Held::Card(side) = held { *side = (*side != Some(means)).then_some(means) }, cx)
                    }))
                };
                base.child(chips().child(pick(0, yes, true)).child(pick(1, no, false))).into_any_element()
            }
            _ => return None,
        })
    }

    /// The first of several questions, so that a new one never moves the one being read.
    pub fn first_ask(&self, asks: &[Ask], wide: f32, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let more = asks.len().saturating_sub(1);
        let rest = (more > 0).then(|| small().child(format!("{more} more {} after this one", if more == 1 { "waits" } else { "wait" })).into_any_element());
        asks.first().map(|ask| self.ask_card(ask, wide, cx)).into_iter().chain(rest).collect()
    }

    /// A question in a place that is `wide`.
    pub fn ask_card(&self, ask: &Ask, wide: f32, cx: &mut Context<Self>) -> AnyElement {
        let fills = matches!(ask.kind, Kind::Form | Kind::Text);
        let key = |i: usize| SharedString::from(format!("answer-{}-{i}", ask.id));
        let (more, mut about) = self.permit_buttons(ask, cx);
        about.extend(crate::features::about_ask(self, ask));
        let choose = |i: usize, label: &str, choice: Option<String>| {
            let ask = ask.clone();
            let button = button(key(i), label.to_string());
            let button = if i == 0 && choice.is_some() { button.primary() } else { button.outline() };
            button.on_click(cx.listener(move |this, click: &ClickEvent, _, cx| {
                // The second half of a double click lands on the question that comes next.
                if click.click_count() < 2 {
                    this.answer(&ask, choice.as_deref(), cx);
                }
            }))
        };
        // OMP calls a chat a session. Such a yes covers all that the tool can be given.
        let named = |o: &str| if ask.kind == Kind::Approval && o.ends_with(" for this session") { "Approve this tool in this chat".into() } else { o.to_string() };
        let mut buttons: Vec<_> = ask.options.iter().enumerate().map(|(i, o)| choose(i, &named(o), Some(o.clone()))).collect();
        // They come last. One that appears while the person reaches for No must not take its place.
        buttons.extend(more);
        if fills {
            let ask = ask.clone();
            buttons.push(button(key(0), "Send answer").primary().on_click(cx.listener(move |this, _, _, cx| this.submit(&ask, cx))));
        }
        match ask.kind {
            // Turning a form down also ends the whole answer.
            Kind::Form => buttons.push(choose(1, "Stop instead", None)),
            Kind::Text | Kind::Choice => buttons.push(choose(ask.options.len() + 1, "Skip", None)),
            Kind::Approval | Kind::YesNo => {}
        }
        let parts = ask.form.parts.iter().filter_map(|part| match part {
            Part::Title(text) => Some(div().font_weight(FontWeight::MEDIUM).child(text.clone()).into_any_element()),
            Part::Text(text) => Some(div().text_color(rgb(SOFT)).child(text.clone()).into_any_element()),
            Part::Code(text) => Some(div().p_2().rounded(px(6.)).bg(rgb(INSET)).font_family(MONO).text_size(px(12.)).child(text.clone()).into_any_element()),
            Part::Field(i) => self.asked(ask, *i, cx),
        });
        let parts: Vec<_> = parts.collect();
        let words = (!ask.text.is_empty()).then(|| {
            let id = SharedString::from(format!("ask-{}", ask.id));
            if fills {
                return div().child(ask.text.clone()).into_any_element();
            }
            // Nothing may be cut off unseen, so a long text says that it goes on.
            let most = ((Room::now().high - 240.) * 0.45).clamp(48., 260.);
            let mut wrap = cx.text_system().line_wrapper(font(MONO), px(12.));
            let rows = |line: &str, wrap: &mut LineWrapper| wrap.wrap_line(&[LineFragment::text(line)], px((wide - 70.).max(70.)), IndentAdjustment::NoIndent).count() + 1;
            let lines: usize = ask.text.lines().map(|line| rows(line, &mut wrap)).sum();
            let text = div().id(id).max_h(px(most)).overflow_y_scrollbar().p_2().rounded(px(6.)).bg(rgb(INSET)).font_family(MONO).text_size(px(12.)).child(ask.text.clone());
            col().gap_1().child(text).when(lines as f32 * 19. + 16. > most, |d| d.child(small().text_color(rgb(WAIT)).child(format!("About {lines} lines. Scroll to see all of it.")))).into_any_element()
        });
        let allow = ask.kind == Kind::Approval || ask.text.starts_with("Allow tool: ");
        // It is only a claim: what runs stands below it, whole.
        let says = self.claim(ask).map(|claim| {
            let mark = "The model says:";
            let quiet = HighlightStyle { color: Some(rgb(SOFT).into()), ..Default::default() };
            div().text_size(px(13.)).child(StyledText::new(format!("{mark} {claim}")).with_highlights([(0..mark.len(), quiet)]))
        });
        let lacks = self.sheets.get(&ask.id).and_then(|s| s.lacks.clone());
        panel()
            .my_2()
            .p_3()
            .gap_2()
            .border_color(rgb(WAIT))
            .child(div().font_weight(FontWeight::MEDIUM).when(fills, |d| d.text_color(rgb(WAIT)).text_size(px(11.5))).child(if allow { "Allow this?" } else { "The model asks" }))
            .children(says)
            .children(words)
            .children(parts)
            .children(lacks.map(|l| div().text_color(rgb(BAD)).child(l)))
            .children(about.into_iter().map(|line| small().child(line)))
            .child(div().flex().flex_wrap().gap_2().children(buttons))
            .into_any_element()
    }
}
