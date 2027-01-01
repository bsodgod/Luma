//! The light of a chat: whether it works, waits for the person, or has ended, in the sidebar and beside its name.

use crate::chat::{Chat, End};
use crate::look::*;
use crate::notice::News;
use crate::Luma;
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Icon, IconName, Sizable as _};
use gpui_kit::prelude::*;
use gpui_kit::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Light {
    /// In the color of who made the model, or of what Luma does for it.
    Works(u32),
    Asks,
    /// Whether the person has not seen that yet.
    Done(bool),
    Failed(bool),
    Stopped,
    /// It was set aside until now.
    Back,
    /// Nothing ran in it since Luma started.
    Rests,
}

/// What is known of a chat, the strongest first.
fn light(asks: bool, works: Option<u32>, news: Option<u32>, end: Option<End>) -> Light {
    match (works, news) {
        _ if asks => Light::Asks,
        (Some(WAIT), _) => Light::Asks,
        (Some(color), _) => Light::Works(color),
        (_, Some(WAIT)) => Light::Asks,
        (_, Some(GOOD)) => Light::Done(true),
        (_, Some(BAD)) => Light::Failed(true),
        (_, Some(_)) => Light::Back,
        _ => match end {
            Some(End::Done) => Light::Done(false),
            Some(End::Failed | End::CutOff | End::Unsaved) => Light::Failed(false),
            Some(End::Stopped) => Light::Stopped,
            Some(End::Running) | None => Light::Rests,
        },
    }
}

impl Light {
    pub fn word(self) -> &'static str {
        match self {
            Self::Works(_) => "Working",
            Self::Asks => "Needs you",
            Self::Done(_) => "Finished",
            Self::Failed(_) => "Failed",
            Self::Stopped => "Stopped",
            Self::Back => "Back again",
            Self::Rests => "",
        }
    }

    fn about(self) -> &'static str {
        match self {
            Self::Works(_) => "Working",
            Self::Asks => "Needs your answer",
            Self::Done(true) => "Finished, and you have not looked yet",
            Self::Done(false) => "Finished",
            Self::Failed(true) => "Failed, and you have not looked yet",
            Self::Failed(false) => "The last answer failed",
            Self::Stopped => "Stopped",
            Self::Back => "You set this aside until now",
            Self::Rests => "Nothing is running here",
        }
    }

    pub fn color(self) -> u32 {
        match self {
            Self::Works(color) => color,
            Self::Asks => WAIT,
            Self::Done(_) => GOOD,
            Self::Failed(_) => BAD,
            Self::Back => LIGHT,
            Self::Stopped | Self::Rests => DIM,
        }
    }

    /// A wheel while it works, a full dot for what is new, and a ring for what was seen. `of` is the chat.
    pub fn draw(self, place: &'static str, of: &str, cx: &App) -> AnyElement {
        let color = rgb(self.color());
        let ring = || div().size(px(7.)).rounded_full().border_1().border_color(color);
        let sign = match self {
            // Nobody sees it turn behind another window, and each turn draws the whole window anew.
            Self::Works(_) if cx.active_window().is_some() => Spinner::new().color(color.into()).with_size(px(12.)).into_any_element(),
            Self::Works(_) => Icon::new(IconName::Loader).size(px(12.)).text_color(color).into_any_element(),
            Self::Asks | Self::Back | Self::Done(true) | Self::Failed(true) => dot(self.color()).into_any_element(),
            Self::Done(false) | Self::Failed(false) | Self::Stopped => ring().into_any_element(),
            Self::Rests => ring().opacity(0.45).into_any_element(),
        };
        let about = self.about();
        div().id(SharedString::from(format!("light-{place}-{of}"))).test_support().role(Role::Image).aria_label(about).flex().flex_none().size(px(14.)).items_center().justify_center().child(sign).tooltip(move |window, cx| Tooltip::new(about).build(window, cx)).into_any_element()
    }
}

impl Luma {
    pub fn light_of(&self, id: &str) -> Light {
        let open = self.chats.iter().find(|c| c.known.id == id);
        let asks = open.is_some_and(Chat::asking);
        let works = open.filter(|c| c.running() || c.shortening()).map(|c| maker(&c.known.model));
        // A plan that is there waits for the person, but not while the model writes on it.
        let waits = works.is_none() && self.ahead_waits(id);
        let news = open.map_or_else(|| self.ended_color(id), |c| c.news.map(News::color));
        let end = open.and_then(|c| c.messages.last()).map(|m| m.end);
        light(asks || waits, works.or_else(|| self.works_for(id)), news, end)
    }
}

#[cfg(test)]
mod tests {
    use super::{End, Light, light};
    use crate::look::{BAD, GOOD, LIGHT, WAIT};

    #[test]
    fn a_light_says_the_most_important_thing() {
        // A question stops the work, and both come before what was.
        assert_eq!(light(true, Some(1), Some(GOOD), Some(End::Running)), Light::Asks);
        assert_eq!((light(false, Some(1), Some(BAD), Some(End::Failed)), light(false, Some(WAIT), None, None)), (Light::Works(1), Light::Asks));
        assert_eq!([GOOD, BAD, WAIT, LIGHT].map(|news| light(false, None, Some(news), Some(End::Done))), [Light::Done(true), Light::Failed(true), Light::Asks, Light::Back]);
    }

    #[test]
    fn what_was_seen_still_says_how_it_ended() {
        let seen = |end| light(false, None, None, end);
        assert_eq!([End::Done, End::Failed, End::CutOff, End::Unsaved, End::Stopped].map(|e| seen(Some(e))), [Light::Done(false), Light::Failed(false), Light::Failed(false), Light::Failed(false), Light::Stopped]);
        assert_eq!(seen(None), Light::Rests);
    }

    #[test]
    fn working_and_finished_never_say_the_same() {
        let all = [Light::Works(GOOD), Light::Asks, Light::Done(true), Light::Done(false), Light::Failed(true), Light::Failed(false), Light::Stopped, Light::Back, Light::Rests];
        let said: std::collections::HashSet<_> = all.iter().map(|l| l.about()).collect();
        assert_eq!(said.len(), all.len());
    }
}
