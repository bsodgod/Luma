//! A small box over whatever the person works in: a key opens it, one asks, and goes on working. The keys are in `keys`,
//! the box in `view` and its place in `place`, and the picture of the window one was in comes from `shot`.
//! Nothing of this works before it is switched on.

mod keys;
mod place;
mod shot;
mod view;

use crate::Luma;
use crate::features::{BARE, Feature};
use crate::keep::Kept;
use crate::keys::{SHORTCUTS, key_of};
use crate::look::*;
use crate::settings::{entry_line, entry_more};
use crate::share::is_key;
use futures::StreamExt as _;
use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::component::input::{InputEvent, Textarea, TextareaState};
use gpui_kit::component::switch::Switch;
use gpui_kit::prelude::*;
use gpui_kit::*;
use keys::{BOX, Held, Hotkeys, Press, SHOT};
use serde::{Deserialize, Serialize};
pub use view::PICTURED;
use view::Small;

pub const FEATURE: Feature = Feature {
    id: "quick",
    start: Some(|this, window, cx| if this.parts.quick.kept.now.on { this.take_keys(window, cx) }),
    beat: Some(Luma::quick_beat),
    closes: Some(Luma::keep_quick_draft),
    loses: Some(|this, cx| this.quick_text(cx).is_some_and(|text| secret(&text)).then(|| "The text in the small box looks like it has a key in it, so Luma does not write it down.".into())),
    deeds: &[("small-box", "Ask in the small box", "", Luma::open_small_box)],
    settings: &[(crate::settings::Part::Shortcuts, |this, cx| Some(this.quick_settings(cx).into_any_element()))],
    ..BARE
};

#[derive(Serialize, Deserialize)]
#[serde(default)]
struct Saved {
    on: bool,
    box_key: String,
    shot_key: String,
    /// What is never in a picture, one a line.
    never: String,
    /// The folder of new chats, if it is not the one that is open in Luma.
    folder: Option<String>,
    /// What was typed and not sent.
    draft: String,
}

impl Default for Saved {
    fn default() -> Self {
        Self { on: false, box_key: keys::DEFAULT[BOX].into(), shot_key: keys::DEFAULT[SHOT].into(), never: shot::NEVER.into(), folder: None, draft: String::new() }
    }
}

impl Saved {
    fn key(&self, which: usize) -> &str {
        if which == BOX { &self.box_key } else { &self.shot_key }
    }

    fn set_key(&mut self, which: usize, chord: String) {
        *(if which == BOX { &mut self.box_key } else { &mut self.shot_key }) = chord;
    }
}

pub struct Quick {
    kept: Kept<Saved>,
    /// The thread that asks for the keys. It stays when they are switched off, and has none then.
    keys: Option<Hotkeys>,
    held: [Held; 2],
    /// Which of the keys is being changed. Until then Windows has them back, or they would open the box.
    recording: Option<usize>,
    /// The line of that key has the focus meanwhile.
    line: FocusHandle,
    never: Entity<TextareaState>,
    open: Option<(AnyWindowHandle, Entity<Small>)>,
    /// The chat or swarm whose answer stands in the box right now.
    pub shows: Option<String>,
    /// The box is being made. A key pressed again by then would make a second one.
    opening: bool,
    _heard: [Subscription; 2],
}

impl Quick {
    pub fn new(window: &mut Window, cx: &mut Context<Luma>) -> Self {
        let kept = Kept::<Saved>::load("quick");
        let never = cx.new(|cx| TextareaState::new(window, cx).placeholder("KeePass.exe").auto_grow(4, 9).default_value(kept.now.never.clone()));
        let typed = cx.subscribe_in(&never, window, |this, never, event: &InputEvent, window, cx| {
            if matches!(event, InputEvent::Change) {
                this.parts.quick.kept.now.never = never.read(cx).value().to_string();
                this.save_quick(window, cx);
            }
        });
        let (view, own) = (cx.weak_entity(), window.window_handle());
        // This comes before the window's own shortcuts, for it is asked first.
        let pressed = cx.intercept_keystrokes(move |event, window, cx| {
            if window.window_handle() == own && view.update(cx, |this, cx| this.quick_key_pressed(&event.keystroke, window, cx)).unwrap_or(false) {
                cx.stop_propagation();
            }
        });
        Self { kept, keys: None, held: [Held::None; 2], recording: None, line: cx.focus_handle(), never, open: None, shows: None, opening: false, _heard: [typed, pressed] }
    }
}

/// The name of a key as it stands on a keyboard.
fn shown(chord: &str) -> String {
    crate::keys::shown(chord).replace("SPACE", "Space")
}

/// Whether there is something in it that looks like a key or a token. It is not written down then. A quote or a dash can
/// stand before it.
pub fn secret(text: &str) -> bool {
    // How one begins, and how much follows at least.
    const KEYS: [(&str, usize); 17] = [
        ("sk-", 10), ("LLM_", 10), ("ghp_", 10), ("gho_", 10), ("ghu_", 10), ("ghs_", 10), ("ghr_", 10), ("github_pat_", 10), ("glpat-", 10),
        ("xoxa-", 10), ("xoxb-", 10), ("xoxp-", 10), ("xoxr-", 10), ("AKIA", 16), ("AIza", 16), ("AQ.", 30), ("xapp-", 20),
    ];
    // Names in code begin like these too, so only letters and digits count.
    const PLAIN: [(&str, usize); 6] = [("xai-", 40), ("gsk_", 40), ("hf_", 30), ("npm_", 36), ("sk_live_", 20), ("rk_live_", 20)];
    let begins = |at: usize| !text[..at].ends_with(|c: char| c.is_ascii_alphanumeric() || c == '_');
    let after = |(start, least): &(&str, usize), more: &str| text.match_indices(start).any(|(at, _)| begins(at) && text[at + start.len()..].chars().take_while(|c| c.is_ascii_alphanumeric() || more.contains(*c)).count() >= *least);
    let dotted = |c: char| !(c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'));
    text.contains("PRIVATE KEY-----") || KEYS.iter().any(|k| after(k, "-_")) || PLAIN.iter().any(|k| after(k, "")) || text.split(dotted).any(|w| is_key(w.trim_matches('.'))) || names_one(text)
}

/// Whether something stands where a token or a password belongs, such as after "Bearer" or in an address.
fn names_one(text: &str) -> bool {
    let mut before = "";
    text.split_whitespace().any(|part| {
        let bearer = std::mem::replace(&mut before, part).to_ascii_lowercase().ends_with("bearer");
        let long = |value: &str| value.trim_start_matches(['"', '\'']).chars().take_while(|c| !matches!(c, '"' | '\'' | '`')).count() >= 6;
        let value = ["--password=", "--passwd=", "--token=", "--api-key=", "--secret="].iter().any(|flag| part.split_once(flag).is_some_and(|(_, v)| long(v)));
        let named = |rest: &str| rest.split('/').next()?.rsplit_once('@')?.0.split_once(':').filter(|(_, password)| !password.is_empty()).map(|_| ());
        bearer && part.len() >= 20 || value || part.match_indices("://").any(|(at, _)| named(&part[at + 3..]).is_some())
    })
}

/// Opens the box, or closes it if it has the keyboard. Runs outside of Luma's own turn, since the box looks into Luma.
fn pressed(luma: &WeakEntity<Luma>, own: AnyWindowHandle, press: Press, cx: &mut App) {
    let Some((open, opening)) = luma.upgrade().map(|p| (p.read(cx).parts.quick.open.clone(), p.read(cx).parts.quick.opening)) else { return };
    if opening {
        return;
    }
    if let Some((handle, small)) = open
        && handle.update(cx, |_, window, cx| small.update(cx, |small, cx| small.pressed(&press, window, cx))).is_ok()
    {
        return;
    }
    let _ = luma.update(cx, |this, _| this.parts.quick.opening = true);
    let made = view::open(luma.clone(), own, cx);
    let luma = luma.clone();
    cx.spawn(async move |cx| {
        let made = made.await;
        let _ = luma.update(cx, |this, _| (this.parts.quick.opening, this.parts.quick.open) = (false, made.as_ref().ok().cloned()));
        let Ok((handle, small)) = made else { return };
        let _ = handle.update(cx, |_, window, cx| small.update(cx, |small, cx| small.pressed(&press, window, cx)));
    })
    .detach();
}

impl Luma {
    /// The same box from inside of Luma, also while the keys are off.
    fn open_small_box(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (luma, own) = (cx.weak_entity(), window.window_handle());
        cx.defer(move |cx| pressed(&luma, own, Press { which: BOX, front: 0, mouse: place::mouse() }, cx));
    }

    /// Asks Windows for the keys, on a thread of their own.
    fn take_keys(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.parts.quick.keys.is_none() {
            let Some((keys, mut heard)) = Hotkeys::start() else { return self.fail("Windows could not start what listens to the keys. Start Luma again.".into(), window, cx) };
            self.parts.quick.keys = Some(keys);
            let own = window.window_handle();
            cx.spawn(async move |this, cx| {
                while let Some(press) = heard.next().await {
                    cx.update(|cx| pressed(&this, own, press, cx));
                }
            })
            .detach();
        }
        self.hold_keys(cx);
    }

    /// Tells the thread which keys it is to have now.
    fn hold_keys(&mut self, cx: &mut Context<Self>) {
        let quick = &self.parts.quick;
        let Some(keys) = &quick.keys else { return };
        let ours = quick.kept.now.on && quick.recording.is_none();
        let held = keys.hold([BOX, SHOT].map(|i| keys::read(quick.kept.now.key(i)).ok().filter(|_| ours)));
        cx.spawn(async move |this, cx| {
            let Ok(held) = held.await else { return };
            let _ = this.update(cx, |this, cx| {
                this.parts.quick.held = held;
                cx.notify();
            });
        })
        .detach();
    }

    fn switch_quick(&mut self, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.parts.quick.kept.now.on = on;
        self.save_quick(window, cx);
        self.parts.quick.recording = None;
        if on { self.take_keys(window, cx) } else { self.hold_keys(cx) }
        cx.notify();
    }

    fn save_quick(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Err(why) = self.parts.quick.kept.save() {
            self.fail(why, window, cx);
        }
    }

    /// What is typed in the box now.
    pub fn quick_text(&self, cx: &App) -> Option<String> {
        self.parts.quick.open.as_ref().map(|(_, small)| small.read(cx).text(cx))
    }

    fn keep_quick_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = self.quick_text(cx) {
            self.keep_draft(text, window, cx);
        }
    }

    pub fn keep_draft(&mut self, text: String, window: &mut Window, cx: &mut Context<Self>) {
        let text = if secret(&text) { String::new() } else { text };
        if self.parts.quick.kept.now.draft != text {
            self.parts.quick.kept.now.draft = text;
            self.save_quick(window, cx);
        }
    }

    /// Waiting for a new key ends when the person does something else, or no key would open the box, and the next one
    /// typed into a field would be taken for it.
    fn quick_beat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !window.is_window_active() || !self.parts.quick.line.contains_focused(window, cx) {
            self.stop_changing_key(cx);
        }
    }

    fn stop_changing_key(&mut self, cx: &mut Context<Self>) {
        if self.parts.quick.recording.take().is_some() {
            self.hold_keys(cx);
            cx.notify();
        }
    }

    /// True when a key was meant to be the new one for the box.
    fn quick_key_pressed(&mut self, key: &Keystroke, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(which) = self.parts.quick.recording else { return false };
        if !self.parts.quick.line.contains_focused(window, cx) {
            self.stop_changing_key(cx);
            return false;
        }
        let chord = key.unparse(cx.platform_info().os);
        if matches!(chord.as_str(), "tab" | "shift-tab" | "enter" | "space") {
            return false;
        }
        if chord != "escape" {
            if let Err(why) = self.new_quick_key(which, &chord) {
                self.fail(why, window, cx);
                return true;
            }
            self.save_quick(window, cx);
        }
        self.stop_changing_key(cx);
        true
    }

    /// Takes the key, or says why not.
    fn new_quick_key(&mut self, which: usize, chord: &str) -> Result<(), String> {
        let key = keys::read(chord)?;
        if let Some(letter) = keys::types(key) {
            return Err(format!("On your keyboard {} types “{letter}”. You could not type that any more.", shown(chord)));
        }
        if let Some(other) = SHORTCUTS.iter().find(|s| key_of(&self.saved.keys, s) == chord) {
            return Err(format!("In Luma {} already belongs to {}.", shown(chord), other.1));
        }
        let now = &mut self.parts.quick.kept.now;
        if now.key(1 - which) == chord {
            return Err(format!("{} already belongs to “{}”.", shown(chord), keys::NAMES[1 - which]));
        }
        now.set_key(which, chord.into());
        Ok(())
    }

    fn quick_settings(&self, cx: &mut Context<Self>) -> Div {
        let quick = &self.parts.quick;
        let on = quick.kept.now.on;
        let switch = Switch::new("quick-on").checked(on).on_click(cx.listener(|this, on: &bool, window, cx| this.switch_quick(*on, window, cx)));
        let page = col()
            .child(heading("In other programs", "A small box opens over what you work in.", div()))
            .child(entry_more("Ask from anywhere", "Press a key, ask, and go on with your work.", "While this is on, other programs do not get these keys. Luma hears of no other key.", switch));
        if !on {
            return page;
        }
        let list = col().gap(px(10.)).py(px(14.)).border_t_1().border_color(rgb(LINE)).child(
            col().gap(px(2.)).child(div().font_weight(FontWeight::MEDIUM).child("Never take pictures of")).child(say("One a line: a program such as KeePass.exe, or words from the title of a window.")),
        );
        page.child(self.quick_key_line(BOX, cx)).child(self.quick_key_line(SHOT, cx)).child(list.child(Textarea::new(&quick.never).aria_label("Never take pictures of").bg(rgb(INSET)).font_family(MONO).text_size(px(12.))))
    }

    /// One of the two keys, with how it is and the button that changes it.
    fn quick_key_line(&self, which: usize, cx: &mut Context<Self>) -> Div {
        let quick = &self.parts.quick;
        let (chord, recording) = (quick.kept.now.key(which), quick.recording == Some(which));
        let about = ["Type or talk, then Enter. Esc closes the box and keeps your text.", "With a picture of the window you were in. You see it before anything is sent."][which];
        let trouble = match quick.held[which] {
            _ if quick.recording.is_some() => None,
            Held::Taken => Some("Another program has this key. Choose another one, or close that program.".to_string()),
            Held::Failed(code) => Some(format!("Windows did not give Luma this key (error {code}). Choose another one.")),
            Held::None | Held::Ours => keys::read(chord).ok().and_then(keys::types).map(|letter| format!("On your keyboard this key types “{letter}”. While this is on you cannot type that.")),
        };
        let change = button(["quick-box-key", "quick-shot-key"][which], if recording { "Press the new keys…".into() } else { shown(chord) }).outline().accessibility_label(format!("{}: {}", keys::NAMES[which], shown(chord)));
        let change = change.on_click(cx.listener(move |this, _, window, cx| {
            this.parts.quick.recording = (!recording).then_some(which);
            window.focus(&this.parts.quick.line, cx);
            this.hold_keys(cx);
            cx.notify();
        }));
        let again = matches!(quick.held[which], Held::Taken | Held::Failed(_)).then(|| button(("quick-again", which), "Try again").ghost().on_click(cx.listener(|this, _, _, cx| this.hold_keys(cx))));
        let own = keys::DEFAULT[which];
        let back = (recording && chord != own).then(|| {
            button(("quick-own", which), format!("Back to {}", shown(own))).ghost().on_click(cx.listener(move |this, _, window, cx| {
                match this.new_quick_key(which, own) {
                    Ok(()) => this.save_quick(window, cx),
                    Err(why) => this.fail(why, window, cx),
                }
                this.stop_changing_key(cx);
            }))
        });
        let line = entry_line(keys::NAMES[which], about, row().flex_wrap().justify_end().gap_2().children(again.filter(|_| !recording)).children(back).child(change));
        let trouble = trouble.map(|text| say(text).text_color(rgb(WAIT)).pb(px(12.)).mt(px(-8.)));
        col().when(recording, |d| d.track_focus(&quick.line)).child(line).children(trouble)
    }
}

#[cfg(test)]
mod tests {
    use super::{Saved, secret};

    #[test]
    fn it_is_off_until_somebody_switches_it_on() {
        let saved: Saved = serde_json::from_str("{}").unwrap();
        assert!(!saved.on && saved.never.contains("KeePass.exe") && saved.key(0) != saved.key(1));
    }

    #[test]
    fn a_text_with_a_key_in_it_is_not_written_down() {
        for text in [["my key is sk-", "abcdefghijklmnopqrst"].concat(), ["ghp_", "0123456789012345678901234567890123"].concat(), ["AKIA", "0123456789ABCDEF"].concat(), ["-----BEGIN RSA PRIV", "ATE KEY-----"].concat(), format!("Use hf_{}.", "aB3".repeat(12)), format!("AQ.{}", "aB3_".repeat(9)), format!("Authorization: Bearer {}", "aB3".repeat(9)), "postgres://me:hunter2@db/x".into(), "x --password=hunter22".into(), "Run \"--token=4f9a8b7c6d5e4f3a\"".into(), "`--password=Winter2026!`".into(), "['--api-key=\"0123456789ab\"']".into(), "a=http://x,ftp://me:hunter2@db".into(), ["x-sk-", "abcdefghijklmnopqrst"].concat()] {
            assert!(secret(&text), "{text}");
        }
        for text in ["", "What is a risk-averse person?", "Look at task-manager-of-the-team", "sk-1", "--token=`cat x`", "Is --password=\"\" allowed?", "Why does hf_hub_download_with_retries_and_more wait?", "The bearer of it", "http://host:8080/a@b"] {
            assert!(!secret(text), "{text}");
        }
    }
}
