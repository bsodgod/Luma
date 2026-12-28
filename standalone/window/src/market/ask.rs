//! A question that names what is odd, line by line.

use super::plain::seen;
use super::{Odd, Verdict, Word, lines};
use crate::Luma;
use crate::dialog::{body, foot, once};
use crate::look::*;
use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::prelude::*;
use gpui_kit::*;
use std::rc::Rc;

pub struct Ask {
    pub title: String,
    /// Quiet words before all else, or "".
    pub text: String,
    /// What the person should know, a line each.
    pub amber: Vec<String>,
    pub said: Option<Said>,
    /// What happens after the yes, or "".
    pub after: String,
    pub yes: &'static str,
    pub act: Rc<dyn Fn(&mut Luma, &mut Window, &mut Context<Luma>)>,
}

/// What the model said that read it first. If its word is "bad", Cancel is the white button.
pub struct Said {
    pub verdict: Verdict,
    /// Shows a place by its file and line, as in `Odd`. The question is gone by then.
    pub show: Rc<dyn Fn(&mut Luma, &str, usize, &mut Window, &mut Context<Luma>)>,
}

impl Luma {
    /// Asks. Whatever was asked before goes without an answer.
    pub fn market_ask(&mut self, ask: Ask, cx: &mut Context<Self>) {
        self.parts.market.ask = Some(ask);
        cx.notify();
    }

    pub(super) fn market_question(&self, ask: &Ask, cx: &mut Context<Self>) -> AnyElement {
        let quiet = |words: &str| (!words.is_empty()).then(|| div().flex_none().text_color(rgb(SOFT)).child(words.to_string()));
        let amber = ask.amber.iter().map(|line| div().flex().flex_none().items_start().gap(px(9.)).child(dot(WAIT).mt(px(7.))).child(div().flex_1().min_w_0().child(line.clone())));
        let act = ask.act.clone();
        let yes = button("market-yes", ask.yes).on_click(once(cx, move |this, window, cx| {
            this.parts.market.ask = None;
            act(this, window, cx);
            cx.notify();
        }));
        let no = button("close-dialog", "Cancel").on_click(once(cx, |this, _, cx| this.close_dialogs(cx)));
        let lines = body("market-ask").children(quiet(&ask.text)).children(amber).children(ask.said.as_ref().map(|said| said.drawn(cx))).children(quiet(&ask.after));
        let foot = foot().justify_end();
        let foot = if ask.said.as_ref().is_some_and(|s| s.verdict.word == Word::Bad) { foot.child(yes.outline()).child(no.primary()) } else { foot.child(no.outline()).child(yes.primary()) };
        self.modal(440., ask.title.clone(), "", lines, foot, cx)
    }
}

impl Said {
    /// All words are the model's, so none of them can hide something.
    fn drawn(&self, cx: &mut Context<Luma>) -> Div {
        let Verdict { model, name, does, points, .. } = &self.verdict;
        let points: Vec<_> = points.iter().map(|point| {
            let (show, file, line) = (self.show.clone(), point.file.clone(), point.line.unwrap_or_default());
            let place = match (file.as_str(), line) {
                ("", _) => String::new(),
                (file, 0) => format!(" ({file})"),
                (file, line) => format!(" ({file}, line {line})"),
            };
            let odd = Odd { stop: false, words: seen(&(point.what.clone() + &place)), file: file.clone(), line };
            lines::odd_line(&odd, move |this, window, cx| {
                this.parts.market.ask = None;
                show(this, &file, line, window, cx);
                cx.notify();
            }, cx)
        }).collect();
        col().flex_none().gap_1().child(made(model, div().font_weight(FontWeight::MEDIUM).child(format!("{} says", seen(name))))).child(div().text_color(rgb(SOFT)).child(seen(does))).children(points)
    }
}
