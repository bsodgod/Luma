//! Luma on the person's phone: the switch in Settings, letting a phone in, and what goes back and forth.
//! `gate` knows who may come in, `door` talks to the phones, `tail` brings them here, and `far` hands what a phone asks for
//! to the part of Luma it is about.
//!
//! What needs the person at the PC stays there: signing in and keys, letting a phone in, folders Luma does not know yet,
//! programs for MCP servers, and full access unless the person allowed that here.

pub mod bell;
mod door;
mod far;
pub mod gate;
mod qr;
mod tail;

pub use door::{Back, Reply};
pub use far::{NOT_ALL, UNKNOWN};

use crate::Luma;
use crate::dialog::{body, foot};
use crate::link::Link;
use crate::look::*;
use crate::saved::Saved;
use crate::settings::{entry_line, entry_more};
use door::{Act, Door, Wish};
use futures::StreamExt as _;
use futures::channel::mpsc;
use gate::{FRESH, Gate};
use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::component::switch::Switch;
use gpui_kit::prelude::*;
use gpui_kit::*;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tail::{Road, Route};

/// Words arrive faster than a phone can use them.
const PACE: Duration = Duration::from_millis(120);
/// How often the last visits are written down.
const NOTED: u64 = 10 * 60;

/// What is remembered between runs.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Kept {
    pub on: bool,
    /// A phone may give a chat or a swarm full access.
    full: bool,
    /// Where the door is, so that Tailscale finds it again.
    port: u16,
    /// The port phones come by in Tailscale, so that their address stays the same.
    outside: u16,
    phones: Vec<gate::Phone>,
    /// What an older Luma put into Tailscale and nobody has taken out yet.
    routes: Vec<Route>,
}

/// A message and its answer, as a phone gets them.
#[derive(Debug, Default, PartialEq, Serialize)]
pub struct Told {
    pub me: String,
    pub pictures: usize,
    pub model: String,
    pub color: String,
    pub reply: String,
    /// What it did, in a line, and how many steps there are to look at.
    pub steps: String,
    pub did: usize,
    /// What it changed in the folder.
    pub files: Option<Value>,
    /// What it ran.
    pub ran: Option<Value>,
    /// How many things it knew from before.
    pub knew: usize,
    /// The helpers that it started, each with its latest words.
    pub crew: Vec<Value>,
    /// Which skills it went by, in words.
    pub skills: String,
    /// Pictures, tables and charts that came with it.
    pub made: Vec<Value>,
    /// What it used, in a line.
    pub used: String,
    pub notes: Vec<String>,
    pub ask: Option<Value>,
    /// Questions after this one.
    pub rest: usize,
    pub error: String,
    /// The same in plain words.
    pub why: &'static str,
    pub end: &'static str,
    pub live: bool,
}

/// What phones can see now. What did not change stays the same thing, so that nobody gets it twice.
#[derive(Default)]
pub struct View {
    list: Arc<Value>,
    /// By name.
    pages: HashMap<String, Arc<Value>>,
    chats: HashMap<String, (Arc<Value>, Vec<Arc<Told>>)>,
    /// How often the pages were asked whether somebody looks at them.
    called: u64,
}

impl View {
    /// Says whether anything is new.
    fn update(&mut self, list: Value, pages: Vec<(String, Value)>, chats: Vec<(String, (Value, Vec<Told>))>) -> bool {
        let mut new = *self.list != list;
        if new {
            self.list = Arc::new(list);
        }
        let mut before = std::mem::take(&mut self.pages);
        for (name, page) in pages {
            let page = before.remove(&name).filter(|old| **old == page).unwrap_or_else(|| {
                new = true;
                Arc::new(page)
            });
            self.pages.insert(name, page);
        }
        let mut before = std::mem::take(&mut self.chats);
        for (id, (head, told)) in chats {
            let (old_head, old) = before.remove(&id).unwrap_or_else(|| {
                new = true;
                Default::default()
            });
            new |= *old_head != head || old.len() != told.len();
            let head = if *old_head == head { old_head } else { Arc::new(head) };
            let mut old = old.into_iter();
            let told = told.into_iter().map(|one| match old.next().filter(|old| **old == one) {
                Some(same) => same,
                None => {
                    new = true;
                    Arc::new(one)
                }
            });
            let told = told.collect();
            self.chats.insert(id, (head, told));
        }
        new
    }
}

/// The words of something as one long number.
pub fn fingerprint(text: &str) -> Option<String> {
    gate::hash(text.as_bytes()).map(|h| gate::hex(&h))
}

/// A picture a phone sent for a message that is still being written there.
struct Sent {
    id: String,
    phone: String,
    picture: Arc<Image>,
    at: Instant,
}

/// A code that waits on the screen for a phone.
struct Pairing {
    code: String,
    square: Option<qr::Code>,
}

#[derive(Default)]
pub struct Phone {
    door: Option<Arc<Door>>,
    road: Road,
    pairing: Option<Pairing>,
    /// The phones hear of the next change in a moment.
    due: bool,
    noted: u64,
    /// The last messages that phones sent, by the names the pages gave them.
    sent: VecDeque<(String, Instant, Value)>,
    pictures: Vec<Sent>,
    /// When the state was last read for a phone.
    read: Option<Instant>,
    /// Doors that are closed while Tailscale still leads to them.
    closed: Vec<Arc<Door>>,
    /// Windows starts Luma when the person signs in.
    begins: bool,
    /// What the person may not know of yet, by its place on the phone, and the number of the last one.
    rings: BTreeMap<String, bell::Ring>,
    rung: u64,
    /// What sends notices, and the key it signs them with.
    sender: Option<Link>,
    key: String,
    /// Why the last notice did not reach a phone, by the phone.
    unsent: HashMap<String, String>,
}

impl Phone {
    /// Closing the question is a no. Says whether there was one.
    pub fn close_form(&mut self) -> bool {
        let Some((_, number)) = self.knock() else { return false };
        self.say(number, false);
        true
    }

    /// Phones can come in.
    pub fn is_open(&self) -> bool {
        self.door.is_some()
    }

    /// The chats that phones show now.
    pub fn watched(&self) -> Vec<String> {
        self.door.as_ref().map(|door| door.look(|inside| inside.watched())).unwrap_or_default()
    }

    /// The chats that phones show now, and by their names the other pages.
    pub fn on_screen(&self) -> Vec<String> {
        self.door.as_ref().map(|door| door.look(|inside| [inside.watched(), inside.shown()].concat())).unwrap_or_default()
    }

    /// Whether a phone has Luma open now. Then what it shows is kept up to date: its list of chats has models and limits too.
    pub fn looks(&self) -> bool {
        self.door.as_ref().is_some_and(|door| door.look(|inside| inside.gate.phones.iter().any(|p| inside.here(&p.id))))
    }

    /// The pictures that go by these names. They stay until the message is on its way.
    fn pictures(&self, phone: &str, ids: &[String]) -> Result<Vec<Arc<Image>>, String> {
        let find = |id: &String| self.pictures.iter().find(|p| p.phone == phone && p.id == *id).map(|p| p.picture.clone());
        ids.iter().map(find).collect::<Option<_>>().ok_or("The PC no longer has one of the pictures. Take it out and add it again.".into())
    }

    /// The phone that asks to come in, and the number on its screen.
    fn knock(&self) -> Option<(String, u16)> {
        self.door.as_ref()?.look(|inside| inside.gate.waiting(Instant::now()).map(|(name, number)| (name.to_string(), number)))
    }

    /// Asks the open pages whether somebody looks at them.
    fn call(&self) {
        if let Some(door) = &self.door {
            door.change(|inside| inside.view.called += 1);
        }
    }

    fn say(&self, number: u16, yes: bool) {
        if let Some(door) = &self.door {
            door.look(|inside| inside.gate.say(number, yes));
        }
    }
}

/// The open door, for the moment the window is gone.
static OPEN: Mutex<Option<(Arc<Door>, Vec<Route>)>> = Mutex::new(None);

/// Runs when Luma ends, or Windows shuts down: takes this window's way out of Tailscale.
pub fn leave() {
    let Some((door, routes)) = OPEN.lock().ok().and_then(|mut open| open.take()) else { return };
    door.close();
    let (done, left) = channel();
    let (asked, here) = (routes.clone(), door.port);
    std::thread::spawn(move || done.send(tail::close(asked, here)));
    // Luma cannot start again before this ends. What takes too long ends with the window.
    let left = left.recv_timeout(Duration::from_secs(4)).unwrap_or(routes);
    let phones = door.look(|inside| inside.gate.phones.clone());
    let mut saved = Saved::load();
    if saved.phone.routes != left || saved.phone.phones != phones {
        (saved.phone.routes, saved.phone.phones) = (left, phones);
        let _ = saved.save();
    }
}

/// How long ago, in words.
fn ago(seconds: u64) -> String {
    let words = |n: u64, what: &str| format!("Last here {n} {what}{} ago", if n == 1 { "" } else { "s" });
    match seconds {
        0..60 => "Last here just now".into(),
        60..3600 => words(seconds / 60, "minute"),
        3600..86400 => words(seconds / 3600, "hour"),
        _ => words(seconds / 86400, "day"),
    }
}

/// The square for the camera, dark on white with the white edge it needs.
fn square(code: qr::Code) -> impl IntoElement {
    let count = code.wide + 8;
    let one = (190 / count).max(3) as f32;
    let size = one * count as f32;
    let paint = move |at: Bounds<Pixels>, _: (), window: &mut Window, _: &mut App| {
        window.paint_quad(fill(at, rgb(0xffffff)).corner_radii(px(6.)));
        // On whole dots of the screen, or thin light lines run through it.
        let scale = window.scale_factor();
        let edge = |from: Pixels, i: usize| px(((f32::from(from) + (i + 4) as f32 * one) * scale).round() / scale);
        for y in 0..code.wide {
            let mut x = 0;
            while x < code.wide {
                let long = (x..code.wide).take_while(|x| code.at(*x, y)).count();
                if long > 0 {
                    window.paint_quad(fill(Bounds::from_corners(point(edge(at.origin.x, x), edge(at.origin.y, y)), point(edge(at.origin.x, x + long), edge(at.origin.y, y + 1))), rgb(0x000000)));
                }
                x += long.max(1);
            }
        }
    };
    div().flex_none().size(px(size)).child(canvas(|_, _, _| {}, paint).size_full())
}

impl Luma {
    pub fn start_phone(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.observe_self(|this, cx| {
            if this.phone.door.is_none() || std::mem::replace(&mut this.phone.due, true) {
                return;
            }
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(PACE).await;
                let _ = this.update(cx, |this, _| {
                    this.phone.due = false;
                    this.show_phones();
                });
            })
            .detach();
        })
        .detach();
        self.look_at_start();
        // What goes wrong here is shown in the window, which is not there yet.
        cx.defer_in(window, Self::open_if_on);
    }

    /// The person can switch it off in Windows too, at any time.
    pub fn look_at_start(&mut self) {
        self.phone.begins = crate::desk::begins_with_windows();
    }

    fn open_if_on(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // The address outlived the last window, so another program may have sat behind it and seen the keys.
        if !self.saved.phone.routes.is_empty() && !self.saved.phone.phones.is_empty() {
            self.saved.phone.phones.clear();
            self.save(window, cx);
            self.fail("The Luma before this one ended before it could take its address for your phone out of Tailscale. To be safe, your phones were forgotten. Let them in again under Settings. This does not happen with this version.".into(), window, cx);
        }
        if self.saved.phone.on {
            self.open_door(window, cx);
        } else if !self.saved.phone.routes.is_empty() {
            self.clear_road(None, window, cx);
        }
    }

    /// Tells the phones what is new.
    fn show_phones(&self) {
        let Some(door) = &self.phone.door else { return };
        let (watched, shown) = door.look(|inside| (inside.watched(), inside.shown()));
        let pages = shown.into_iter().map(|name| { let told = self.told_page(&name); (name, told) }).collect();
        let (list, chats) = (self.told_list(), watched.into_iter().map(|id| { let told = self.told_chat(&id); (id, told) }).collect());
        if door.look(|inside| inside.view.update(list, pages, chats)) {
            door.change(|_| {});
        }
    }

    fn open_door(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (wishes, mut heard) = mpsc::unbounded();
        let door = match Door::open(self.saved.phone.port, Gate::knowing(self.saved.phone.phones.clone()), wishes) {
            Ok(door) => door,
            Err(error) => {
                self.saved.phone.on = false;
                return self.fail(format!("Luma could not get ready for your phone: {error}"), window, cx);
            }
        };
        (self.saved.phone.port, self.phone.road) = (door.port, Road::Looking);
        self.phone.door = Some(door.clone());
        self.stay_awake(cx);
        self.show_phones();
        cx.spawn_in(window, async move |this, cx| {
            while let Some(wish) = heard.next().await {
                let _ = this.update_in(cx, |this, window, cx| this.grant(wish, window, cx));
            }
        })
        .detach();
        self.keep_road(door, window, cx);
    }

    /// Looks after the way through Tailscale, for as long as this door is open.
    fn keep_road(&self, door: Arc<Door>, window: &mut Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |this, cx| {
            loop {
                let Ok((mine, last)) = this.update(cx, |this, _| (this.saved.phone.routes.clone(), this.saved.phone.outside)) else { return };
                if !door.is_open() {
                    return;
                }
                if let Ok(mut open) = OPEN.lock() {
                    *open = Some((door.clone(), mine.clone()));
                }
                let there = door.clone();
                let (road, routes) = cx.background_spawn(async move { tail::lead(there.port, mine, last, || there.is_open()) }).await;
                let wait = match road {
                    Road::Open { .. } | Road::NotAllowed(_) | Road::Full | Road::Failed(_) => 30,
                    // The person is busy with it.
                    _ => 5,
                };
                let gone = this.update_in(cx, |this, window, cx| {
                    if !door.is_open() {
                        // It was switched off meanwhile, and that did not know of these yet.
                        this.saved.phone.routes = routes;
                        this.clear_road(Some(door.clone()), window, cx);
                        return;
                    }
                    if let Ok(mut open) = OPEN.lock() {
                        *open = Some((door.clone(), routes.clone()));
                    }
                    door.look(|inside| inside.outside = if let Road::Open { name, port } = &road { Some((name.clone(), *port)) } else { None });
                    if this.phone.road != road {
                        // The code on the screen leads to the old address. Who used it already is not turned down for that.
                        this.phone.pairing = None;
                        door.look(|inside| inside.gate.drop_code());
                        this.phone.road = road;
                    }
                    this.phone.closed.retain(|old| {
                        let led = routes.iter().any(|r| r.here == old.port);
                        if !led {
                            old.let_go();
                        }
                        led
                    });
                    let outside = if let Road::Open { port, .. } = &this.phone.road { *port } else { this.saved.phone.outside };
                    let moved = this.saved.phone.routes != routes || this.saved.phone.outside != outside;
                    (this.saved.phone.routes, this.saved.phone.outside) = (routes, outside);
                    this.note_phones(moved, window, cx);
                    cx.notify();
                });
                if gone.is_err() {
                    return;
                }
                for _ in 0..wait {
                    cx.background_executor().timer(Duration::from_secs(1)).await;
                    if tail::lost() {
                        break;
                    }
                }
            }
        })
        .detach();
    }

    /// Takes what is left of this window's out of Tailscale, and then gives up the port of the closed door.
    fn clear_road(&mut self, door: Option<Arc<Door>>, window: &mut Window, cx: &mut Context<Self>) {
        let (mine, here) = (self.saved.phone.routes.clone(), door.as_ref().map_or(self.saved.phone.port, |d| d.port));
        cx.spawn_in(window, async move |this, cx| {
            let asked = mine.clone();
            let left = cx.background_spawn(async move { tail::close(asked, here) }).await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.saved.phone.routes.retain(|r| left.contains(r) || !mine.contains(r));
                this.save(window, cx);
                if left.is_empty() {
                    if let (Some(door), Ok(mut open)) = (&door, OPEN.lock()) {
                        open.take_if(|(old, _)| Arc::ptr_eq(old, door));
                    }
                    this.phone.closed.drain(..).chain(door).for_each(|d| d.let_go());
                } else {
                    this.phone.closed.extend(door);
                    this.fail("Tailscale did not let go of Luma's address. Nothing answers there. Luma tries again when it starts next.".into(), window, cx);
                }
            });
        })
        .detach();
    }

    /// Writes down who may come in, when that changed or some time went by.
    fn note_phones(&mut self, now: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(door) = &self.phone.door else { return };
        let phones = door.look(|inside| {
            inside.tidy();
            inside.gate.phones.clone()
        });
        let same = phones.iter().map(|p| &p.id).eq(self.saved.phone.phones.iter().map(|p| &p.id));
        if now || !same || gate::now().saturating_sub(self.phone.noted) >= NOTED && phones != self.saved.phone.phones {
            self.phone.noted = gate::now();
            self.saved.phone.phones = phones;
            self.save(window, cx);
        }
    }

    fn switch_phone(&mut self, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.saved.phone.on = on;
        if on {
            self.open_door(window, cx);
        } else if let Some(door) = self.phone.door.take() {
            self.drop_code();
            self.saved.phone.phones = door.look(|inside| inside.gate.phones.clone());
            door.close();
            self.phone.rings.clear();
            self.clear_road(Some(door), window, cx);
            self.stay_awake(cx);
        }
        self.save(window, cx);
        cx.notify();
    }

    fn drop_code(&mut self) {
        self.phone.pairing = None;
        if let Some(door) = &self.phone.door {
            door.look(|inside| inside.gate.shut());
        }
    }

    fn new_code(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(door), Some(address)) = (&self.phone.door, self.phone.road.address()) else { return };
        let Some(code) = door.look(|inside| inside.gate.new_code(Instant::now())) else {
            return self.fail("Windows gave no random numbers, so there is no code.".into(), window, cx);
        };
        // After the #, a browser keeps it to itself.
        let square = qr::Code::new(&format!("{address}/#{code}"));
        self.phone.pairing = Some(Pairing { code, square });
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(FRESH).await;
            let _ = this.update(cx, |_, cx| cx.notify());
        })
        .detach();
        cx.notify();
    }

    /// Does what a phone asked for, if it still may.
    fn grant(&mut self, wish: Wish, window: &mut Window, cx: &mut Context<Self>) {
        if wish.phone.is_empty() {
            // Somebody knocked or came in.
            let known: Vec<_> = self.saved.phone.phones.iter().map(|p| p.id.clone()).collect();
            self.note_phones(false, window, cx);
            if let Some(new) = self.saved.phone.phones.iter().find(|p| !known.contains(&p.id)) {
                self.say(format!("{} can use Luma now.", new.name), window, cx);
            }
            return cx.notify();
        }
        let Some(door) = &self.phone.door else { return };
        // It may have been put out while this was on its way.
        if !door.look(|inside| inside.gate.phones.iter().any(|p| p.id == wish.phone)) {
            return;
        }
        let Wish { phone, chat, act, back } = wish;
        let done = match act {
            Act::Look(at) => {
                if let Some(at) = at {
                    self.seen_on_phone(&at);
                }
                self.read_for_phone(window, cx);
                self.read_again(&chat, window, cx);
                Ok(())
            }
            Act::Open => self.open_unseen(&chat, window, cx),
            Act::Say(text, key, ids) => self.once(&phone, &key, &ids, |this, pictures| this.send_from_phone(&chat, &text, pictures, window, cx).map(|()| json!({}))).map(drop),
            Act::Stop(at) => self.stop_from_phone(&chat, at, window, cx),
            Act::Answer(key, reply) => self.chief_lets_phone(&chat, &key, &reply).and_then(|()| self.answer_from_phone(&chat, &key, &reply, cx)),
            Act::Picture(data) => return self.keep_picture(phone, data, back, cx),
            Act::Do(with) => return self.grant_more(&phone, &chat, &with, back, window, cx),
        };
        self.show_phones();
        back.done(done);
    }

    /// Does something with a message's words once. When the phone did not hear that it arrived, it asks again by the same
    /// name, and gets the same answer. The pictures are given up only when it worked.
    fn once(&mut self, phone: &str, key: &str, ids: &[String], act: impl FnOnce(&mut Self, Vec<Arc<Image>>) -> Result<Value, String>) -> Result<Value, String> {
        let key = format!("{phone} {key}");
        self.phone.sent.retain(|(_, at, _)| at.elapsed() < Duration::from_secs(600));
        if let Some((_, _, said)) = self.phone.sent.iter().find(|(old, _, _)| *old == key) {
            return Ok(said.clone());
        }
        let said = act(self, self.phone.pictures(phone, ids)?)?;
        self.phone.pictures.retain(|p| p.phone != phone || !ids.contains(&p.id));
        self.phone.sent.push_back((key, Instant::now(), said.clone()));
        self.phone.sent.drain(..self.phone.sent.len().saturating_sub(100));
        Ok(said)
    }

    /// Reads a picture that a phone sent, and tells it the name to send it by.
    fn keep_picture(&mut self, phone: String, data: String, back: Back, cx: &mut Context<Self>) {
        let read = cx.background_spawn(async move { crate::chat::sent_picture(&crate::link::decode(&data).ok_or("This picture did not arrive whole.")?) });
        cx.spawn(async move |this, cx| {
            let read = read.await;
            let _ = this.update(cx, |this, _| {
                back.give(read.and_then(|picture| {
                    let id = gate::random::<8>().map(|r| gate::hex(&r)).ok_or("Windows gave no random numbers.")?;
                    let all = &mut this.phone.pictures;
                    all.retain(|p| p.at.elapsed() < Duration::from_secs(1800));
                    all.push(Sent { id: id.clone(), phone: phone.clone(), picture: Arc::new(picture), at: Instant::now() });
                    // Those of a message that was never sent.
                    while all.iter().filter(|p| p.phone == phone).count() > 16 {
                        let first = all.iter().position(|p| p.phone == phone).unwrap_or_default();
                        all.remove(first);
                    }
                    Ok(json!({ "id": id }))
                }));
            });
        })
        .detach();
    }

    /// Nobody may be at the window, and then its state is seldom read.
    fn read_for_phone(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.phone.looks() && self.phone.read.is_none_or(|at| at.elapsed() > Duration::from_secs(5)) {
            self.phone.read = Some(Instant::now());
            self.refresh(window, cx);
        }
    }

    /// Whether a phone may give full access.
    pub fn phone_gives_all(&self) -> bool {
        self.saved.phone.full
    }

    fn put_out(&mut self, phone: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(door) = &self.phone.door {
            door.put_out(phone);
        }
        self.saved.phone.phones.retain(|p| p.id != phone);
        self.save(window, cx);
        cx.notify();
    }

    /// The question about a phone that wants in.
    pub fn phone_form(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (name, number) = self.phone.knock()?;
        // One that has Luma open now was not away.
        let room = self.phone.door.as_ref()?.look(|inside| {
            inside.tidy();
            inside.gate.makes_room().map(|p| (p.name.clone(), ago(gate::now().saturating_sub(p.seen)).to_lowercase()))
        });
        let answer = |id: &'static str, label: &'static str, yes: bool| {
            button(id, label).on_click(cx.listener(move |this, click: &ClickEvent, _, cx| {
                // The second half of a double click was meant for what was here before.
                if click.click_count() < 2 {
                    this.phone.say(number, yes);
                    this.phone.pairing = None;
                    cx.notify();
                }
            }))
        };
        let text = body("phone-text")
            .child(div().text_color(rgb(SOFT)).child("Say yes only if it is yours and shows this number:"))
            .child(div().font_family(SIGN).text_size(px(30.)).child(number.to_string()))
            .child(small().child("It can then use Luma much like you do here: read and write in chats and the Vault, start chats and swarms, answer what the models ask, and change routes and settings. It can also approve commands, so it can do nearly anything on this PC that you can. Say yes only to a phone you trust like a key to this PC. It cannot sign in to an account or type keys. You can remove it in Settings at any time."))
            .children(room.map(|(name, last)| small().child(format!("Ten phones are in already. {name} was away the longest ({last}) and has to be let in again after this."))));
        let foot = foot().justify_end().child(answer("phone-no", "No", false).outline()).child(answer("phone-yes", "Allow", true).primary());
        Some(self.modal(480., format!("A phone wants in: {name}. Allow?"), "", text, foot, cx))
    }

    /// Its part of the Settings page.
    pub fn phone_part(&self, cx: &mut Context<Self>) -> Div {
        let on = self.phone.door.is_some();
        let full = Switch::new("phone-full").checked(self.saved.phone.full).on_click(cx.listener(|this, on: &bool, window, cx| {
            this.saved.phone.full = *on;
            this.save(window, cx);
            cx.notify();
        }));
        let begins = Switch::new("phone-begins").checked(self.phone.begins).on_click(cx.listener(|this, on: &bool, window, cx| {
            match crate::desk::begin_with_windows(*on) {
                Ok(()) => this.phone.begins = *on,
                Err(error) => this.fail(format!("Windows did not take that: {error}"), window, cx),
            }
            cx.notify();
        }));
        let switch = Switch::new("phone-on").checked(on).on_click(cx.listener(|this, on: &bool, window, cx| this.switch_phone(*on, window, cx)));
        let (runs, place) = if self.saved.tray { ("Luma has to run on this PC, but its window can be closed.", "next to the clock") } else { ("Luma has to stay open on this PC.", "in the taskbar") };
        let begin = format!("It starts out of sight, {place}.");
        let part = col().child(entry_more("Use Luma from your phone", runs, "While this is on, the PC does not go to sleep by itself, but a laptop on battery still may. So may the screen.", switch).border_t_0());
        if !on {
            // What starts with Windows has to be seen for as long as it does.
            return part.children(self.phone.begins.then(|| entry_line("Start Luma with Windows", begin, begins)));
        }
        let now = gate::now();
        let (phones, here, code) = self.phone.door.as_ref().map(|d| d.look(|i| (i.gate.phones.clone(), i.gate.phones.iter().map(|p| i.here(&p.id)).collect::<Vec<_>>(), i.gate.has_code(Instant::now())))).unwrap_or_default();
        let (about, help) = self.phone.road.about();
        let address = self.phone.road.address();
        let color = if address.is_some() { GOOD } else { DIM };
        let help = help.map(|(label, url)| button("phone-help", label).outline().on_click(cx.listener(move |this, _, window, cx| this.open_link(&url, window, cx))));
        let state = row().items_start().gap_2().child(div().pt(px(7.)).child(dot(color))).child(div().flex_1().min_w_0().child(about));
        let state = labeled(state, div().children(help)).py(px(14.)).border_t_1().border_color(rgb(LINE));
        let pairing = self.phone.pairing.as_ref().filter(|_| code);
        let words = |a: String, pairing: &Pairing| {
            let step = |n: &str, text: &'static str| row().items_start().gap_2().child(div().flex_none().w(px(12.)).text_color(rgb(DIM)).child(n.to_string())).child(div().flex_1().min_w_0().child(text));
            let code = pairing.code.as_bytes().chunks(4).map(String::from_utf8_lossy).collect::<Vec<_>>().join("-");
            col()
                .flex_1()
                .min_w(px(230.))
                .gap_2()
                .child(step("1", "On the phone, install Tailscale and sign in with the same account."))
                .child(step("2", "Point the phone's camera at the square."))
                .child(step("3", "Say yes here."))
                .child(say("Or open this address on the phone and type the code:").pt_1())
                .child(div().font_family(MONO).text_size(px(12.)).child(a))
                .child(div().id("phone-code").test_support().font_family(MONO).text_size(px(17.)).child(code))
                .child(say("It works once, for 5 minutes."))
        };
        let invite = address.map(|a| match pairing {
            Some(p) => tile().mb(px(14.)).child(div().flex().flex_wrap().gap(px(18.)).children(p.square.clone().map(square)).child(words(a, p))).child(row().justify_end().pt_2().child(button("phone-cancel", "Cancel").outline().on_click(cx.listener(|this, _, _, cx| {
                this.drop_code();
                cx.notify();
            })))),
            None => labeled(col().gap(px(2.)).child(div().font_weight(FontWeight::MEDIUM).child("Address")).child(div().font_family(MONO).text_size(px(12.)).text_color(rgb(SOFT)).child(a)), button("phone-pair", "Let a phone in").primary().on_click(cx.listener(|this, _, window, cx| this.new_code(window, cx)))).py(px(14.)).border_t_1().border_color(rgb(LINE)),
        });
        let rows = phones.iter().zip(here).map(|(p, here)| {
            let id = p.id.clone();
            let seen = if here { "Here now".into() } else { ago(now.saturating_sub(p.seen)) };
            let (told, wrong) = self.bell_line(p).map_or((None, None), |(line, wrong)| (Some(say(line)), wrong.map(|why| small().text_color(rgb(BAD)).child(format!("The last one did not get out. {why}")))));
            let remove = button(SharedString::from(format!("phone-out-{}", p.id)), "Remove").ghost().on_click(cx.listener(move |this, _, window, cx| this.put_out(&id, window, cx)));
            row().gap_3().py(px(10.)).border_t_1().border_color(rgb(LINE)).child(div().flex_1().min_w_0().child(div().truncate().font_weight(FontWeight::MEDIUM).child(p.name.clone())).child(say(seen)).children(told).children(wrong)).child(remove)
        });
        part.child(state)
            .children(invite)
            .children(rows)
            .children((!phones.is_empty()).then(|| entry_more("Notifications on the phone", "Turn them on there, under More, Notify me.", "The maker of the phone's browser carries them: Apple for an iPhone, Google for Chrome. They are encrypted. It sees that this PC sent one and when, but not what it says.", div())))
            .child(entry_more("Start Luma with Windows", begin, "After a restart your phone reaches Luma again once you have signed in to Windows.", begins))
            .child(entry_more("Full access from a phone", "Lets a phone start models that do everything without asking.", "They then change files and run any command. Off, a phone only chooses Read only and Ask. In Ask it can still approve single commands.", full))
    }
}

#[cfg(test)]
mod tests {
    use super::{Kept, Told, View, ago};
    use serde_json::{from_value, json};
    use std::sync::Arc;

    #[test]
    fn is_off_until_it_is_switched_on() {
        let kept: Kept = from_value(json!({})).unwrap();
        assert!(!kept.on && kept.phones.is_empty() && kept.routes.is_empty());
    }

    #[test]
    fn only_what_changed_is_new() {
        let told = |reply: &str| Told { reply: reply.into(), ..Default::default() };
        let chat = |replies: &[&str]| vec![("a".to_string(), (json!({ "title": "A" }), replies.iter().map(|r| told(r)).collect()))];
        let mut view = View::default();
        assert!(view.update(json!([1]), vec![], chat(&["one", "two"])));
        let first = view.chats["a"].1[0].clone();
        assert!(!view.update(json!([1]), vec![], chat(&["one", "two"])));
        assert!(view.update(json!([1]), vec![], chat(&["one", "two more"])));
        assert!(Arc::ptr_eq(&first, &view.chats["a"].1[0]));
        assert!(view.update(json!([1]), vec![], chat(&["one"])) && view.chats["a"].1.len() == 1);
        // A chat nobody looks at is not kept.
        view.update(json!([1]), vec![], vec![]);
        assert!(view.chats.is_empty());
        let page = |used: u64| vec![("usage".to_string(), json!({ "used": used }))];
        assert!(view.update(json!([1]), page(1), vec![]) && !view.update(json!([1]), page(1), vec![]) && view.update(json!([1]), page(2), vec![]));
        assert!(!view.update(json!([1]), vec![], vec![]) && view.pages.is_empty());
    }

    #[test]
    fn says_when_a_phone_was_here() {
        assert_eq!([ago(5), ago(60), ago(7300), ago(3 * 86400)], ["Last here just now", "Last here 1 minute ago", "Last here 2 hours ago", "Last here 3 days ago"]);
    }
}
