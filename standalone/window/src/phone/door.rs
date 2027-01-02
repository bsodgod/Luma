//! The door for phones: a small web server that only this PC can reach. Tailscale brings the phones to it.
//!
//! Every program on this PC can reach it too, so being here never counts as being let in.

use super::gate::{self, Gate, Wait};
use super::{Told, View};
use crate::form::Given;
use crate::notice::Notices;
use futures::channel::mpsc;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::{Ipv4Addr, Shutdown, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc as back;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

const PAGE: &str = include_str!("page/page.html");
// Those of features come last in the one, and before the start in the other. All scripts share their names.
#[rustfmt::skip]
const LOOKS: &str = concat!(
    include_str!("page/looks.css"),
    include_str!("page/quote.css"),
    include_str!("page/usage.css"),
    include_str!("page/work.css"),
    include_str!("page/ahead.css"),
    include_str!("page/idalog.css"),
    include_str!("page/done.css"),
    include_str!("page/plan.css"),
    include_str!("page/many.css"),
    include_str!("page/recipes.css"),
    include_str!("page/shelf.css"),
    include_str!("page/swarmwatch.css"),
    include_str!("page/resume.css"),
);
#[rustfmt::skip]
const SCRIPT: &str = concat!(
    include_str!("page/base.js"),
    include_str!("page/move.js"),
    include_str!("page/text.js"),
    include_str!("page/chats.js"),
    include_str!("page/pages.js"),
    include_str!("page/quote.js"),
    include_str!("page/notify.js"),
    include_str!("page/usage.js"),
    include_str!("page/bringin.js"),
    include_str!("page/findings.js"),
    include_str!("page/helpers.js"),
    include_str!("page/jobs.js"),
    include_str!("page/work.js"),
    include_str!("page/knew.js"),
    include_str!("page/ahead.js"),
    include_str!("page/idalog.js"),
    include_str!("page/skills.js"),
    include_str!("page/market.js"),
    include_str!("page/changed.js"),
    include_str!("page/ran.js"),
    include_str!("page/done.js"),
    include_str!("page/plan.js"),
    include_str!("page/many.js"),
    include_str!("page/recipes.js"),
    include_str!("page/instruct.js"),
    include_str!("page/shelf.js"),
    include_str!("page/swarmwatch.js"),
    include_str!("page/resume.js"),
    include_str!("page/trail.js"),
    include_str!("page/start.js"),
);
/// For the home screen of an iPhone, and for the others.
const ICON: &[u8] = include_bytes!("icon.png");
const LARGE: &[u8] = include_bytes!("icon-512.png");
/// Runs on the phone without the page, and only there: it shows notices where the browser does not.
const WORKER: &str = include_str!("page/sw.js");
/// How the page behaves once it is on a phone's home screen.
const MANIFEST: &str = r##"{"name":"Luma","short_name":"Luma","id":"/","start_url":"/","scope":"/","display":"standalone","background_color":"#141415","theme_color":"#141415","icons":[{"src":"/icon-512.png","sizes":"512x512","type":"image/png"}]}"##;
const COOKIE: &str = "__Host-luma";
const HEAD: usize = 16 << 10;
const BODY: usize = 64 << 10;
/// The same from a phone that was let in, for a long document and for a picture.
const TEXT: usize = 2 << 20;
const PICTURE: usize = 8 << 20;
/// How long a whole request may take to arrive.
const PATIENCE: Duration = Duration::from_secs(8);
/// The same for more than a few words, which take a while where the reception is bad.
const UPLOAD: Duration = Duration::from_secs(60);
/// Requests at the same time. More are hung up on.
const BUSY: usize = 24;
/// Pages one phone may have open.
const PAGES: usize = 3;
/// So long it holds that somebody looks at a page: a little longer than one is waited for.
const HERE: Duration = Duration::from_secs(5);
/// A page that hears nothing for longer takes it that the PC is gone.
const BEAT: Duration = Duration::from_secs(10);

/// How much a phone that is in may send there.
fn most(path: &str) -> usize {
    match path {
        "/api/picture" => PICTURE,
        "/api/do" | "/api/send" => TEXT,
        _ => BODY,
    }
}

/// What a phone wants done. The window does it, by the same rules as for the person in front of it.
#[derive(Debug, PartialEq)]
pub enum Act {
    /// A page was opened, or somebody knocked or came in. With the place that somebody looks at now: "chat/…" or "team/…".
    Look(Option<String>),
    Open,
    /// The words, the page's own name for them, so that a second try is not a second message, and the pictures.
    Say(String, String, Vec<String>),
    /// With the place of the answer that is meant.
    Stop(usize),
    /// The key says which question, word for word.
    Answer(String, Reply),
    /// A picture for a message that is still being written, as the letters it came in.
    Picture(String),
    /// Anything else, by its name under "do".
    Do(Value),
}

#[derive(Debug, PartialEq)]
pub enum Reply {
    /// The place of the answer in the list.
    Choice(usize),
    Skip,
    Given(Vec<Given>),
}

pub struct Wish {
    pub phone: String,
    pub chat: String,
    pub act: Act,
    pub back: Back,
}

/// The way back to the phone. What is asked for may take a while, so whoever has the answer in the end gives it.
pub struct Back(back::Sender<Result<Value, String>>);

impl Back {
    /// The phone gets what was asked for, or why it did not work, without the name of the person's folder.
    pub fn give(self, said: Result<Value, String>) {
        let _ = self.0.send(said.map_err(|why| crate::chat::mild(&why)));
    }

    pub fn done(self, done: Result<(), String>) {
        self.give(done.map(|()| json!({})));
    }

    pub fn no(self, why: impl Into<String>) {
        self.give(Err(why.into()));
    }
}

/// A page that is open on a phone.
struct Page {
    phone: String,
    chat: Option<String>,
    /// What it shows besides the chats, such as "usage".
    shows: Option<String>,
    /// The page's own name for itself.
    tab: String,
    line: TcpStream,
    /// It has to make room for a newer one.
    full: bool,
    /// It fills in by itself what the person said, where that is left out. One from an older Luma does not.
    fills: bool,
    /// When somebody was last known to look at it.
    here: Option<Instant>,
}

impl Page {
    /// What it shows, as a notice about it would call it.
    fn place(&self) -> Option<String> {
        self.chat.as_ref().map(|c| format!("chat/{c}")).or_else(|| self.shows.clone())
    }
}

#[derive(Default)]
pub struct Inside {
    pub gate: Gate,
    pub view: View,
    /// The name and port phones come by, once there are any.
    pub outside: Option<(String, u16)>,
    pages: BTreeMap<u64, Page>,
    next: u64,
}

pub struct Door {
    pub port: u16,
    inside: Mutex<Inside>,
    news: Condvar,
    open: AtomicBool,
    /// Nobody else can have the port.
    held: AtomicBool,
    busy: AtomicUsize,
    wishes: mpsc::UnboundedSender<Wish>,
}

impl Door {
    /// Opens at `port`, or at another one when that is taken.
    pub fn open(port: u16, gate: Gate, wishes: mpsc::UnboundedSender<Wish>) -> std::io::Result<Arc<Self>> {
        let bind = |port| TcpListener::bind((Ipv4Addr::LOCALHOST, port));
        let listener = bind(port).or_else(|_| bind(0))?;
        let inside = Mutex::new(Inside { gate, ..Default::default() });
        let door = Arc::new(Self { port: listener.local_addr()?.port(), inside, news: Condvar::new(), open: AtomicBool::new(true), held: AtomicBool::new(true), busy: AtomicUsize::new(0), wishes });
        let here = door.clone();
        std::thread::Builder::new().name("phone".into()).spawn(move || here.wait(&listener))?;
        Ok(door)
    }

    pub fn is_open(&self) -> bool {
        self.open.load(Ordering::SeqCst)
    }

    /// Hangs up on everybody, and answers nobody from now on. The port stays taken: while Tailscale still leads there,
    /// another program in its place would be shown the keys of the phones.
    pub fn close(&self) {
        self.open.store(false, Ordering::SeqCst);
        self.change(|inside| {
            inside.gate.shut();
            inside.pages.values().for_each(|p| drop(p.line.shutdown(Shutdown::Both)));
            inside.pages.clear();
        });
    }

    /// Gives the port back, once nothing leads there any more.
    pub fn let_go(&self) {
        if self.held.swap(false, Ordering::SeqCst) {
            // Whoever waits for the next one only looks up when there is one.
            let _ = TcpStream::connect((Ipv4Addr::LOCALHOST, self.port));
        }
    }

    pub fn look<T>(&self, look: impl FnOnce(&mut Inside) -> T) -> T {
        look(&mut self.inside.lock().unwrap())
    }

    /// The same, and the open pages hear of it.
    pub fn change<T>(&self, change: impl FnOnce(&mut Inside) -> T) -> T {
        let out = self.look(change);
        self.news.notify_all();
        out
    }

    /// Puts a phone out, in the middle of a word if need be.
    pub fn put_out(&self, phone: &str) {
        self.change(|inside| {
            inside.gate.phones.retain(|p| p.id != phone);
            inside.tidy();
        });
    }

    fn wait(self: Arc<Self>, listener: &TcpListener) {
        while self.held.load(Ordering::SeqCst) {
            let Ok((line, from)) = listener.accept() else {
                std::thread::sleep(Duration::from_millis(50));
                continue;
            };
            // Only this thread adds to it, so nobody comes in between.
            if !self.is_open() || !from.ip().is_loopback() || self.busy.load(Ordering::SeqCst) >= BUSY {
                continue;
            }
            self.busy.fetch_add(1, Ordering::SeqCst);
            let door = self.clone();
            let made = std::thread::Builder::new().spawn(move || {
                let page = door.serve(&line);
                door.busy.fetch_sub(1, Ordering::SeqCst);
                if let Some(number) = page {
                    door.tell(number, line);
                }
            });
            if made.is_err() {
                self.busy.fetch_sub(1, Ordering::SeqCst);
            }
        }
    }

    /// Answers one request. Gives the number of the page when it wants to hear more.
    fn serve(&self, line: &TcpStream) -> Option<u64> {
        let _ = line.set_write_timeout(Some(PATIENCE));
        let _ = line.set_nodelay(true);
        // Only a phone that is in may send much.
        let room = |r: &Request| {
            let outside = self.look(|inside| inside.outside.clone());
            let long = most(&r.path);
            let let_in = || r.check(self.port, outside.as_ref()).is_ok() && r.token().is_some_and(|token| self.look(|inside| inside.gate.who(token, gate::now())).is_some());
            if long > BODY && let_in() { (long, UPLOAD) } else { (BODY, PATIENCE) }
        };
        let answer = match read(line, room) {
            Ok(request) => match self.answer(&request, line) {
                Out::Answer(answer) => answer,
                Out::Page(number) => return Some(number),
            },
            Err(status) => Answer::plain(status),
        };
        let mut out = line;
        let _ = out.write_all(&answer.bytes());
        // Hung up on in the middle of what it sends, the other side would not see the answer.
        let _ = line.shutdown(Shutdown::Write);
        let (end, mut rest) = (Instant::now() + Duration::from_secs(1), [0; 4096]);
        while let left = end.saturating_duration_since(Instant::now()) && !left.is_zero() && line.set_read_timeout(Some(left.min(Duration::from_millis(300)))).is_ok() && out.read(&mut rest).is_ok_and(|n| n > 0) {}
        None
    }

    fn answer(&self, r: &Request, line: &TcpStream) -> Out {
        let outside = self.look(|inside| inside.outside.clone());
        if let Err(status) = r.check(self.port, outside.as_ref()) {
            return Answer::plain(status).into();
        }
        let phone = r.token().and_then(|token| self.look(|inside| inside.gate.who(token, gate::now())));
        let body = &r.body;
        let word = |key: &str| body[key].as_str().unwrap_or_default().to_string();
        match (r.path.as_str(), phone) {
            ("/", phone) => Answer::page(r.token().filter(|_| phone.is_some())).into(),
            // A phone asks for these by itself, and may not say who it is.
            ("/icon.png", _) => Answer { kind: "image/png", body: ICON.to_vec(), ..Answer::plain(200) }.into(),
            ("/icon-512.png", _) => Answer { kind: "image/png", body: LARGE.to_vec(), ..Answer::plain(200) }.into(),
            // It may show the icon in a notice and keep this page, and ask nobody else for anything.
            ("/sw.js", _) => Answer { kind: "text/javascript; charset=utf-8", rules: "default-src 'none'; connect-src 'self'; img-src 'self'; frame-ancestors 'none'".into(), body: WORKER.into(), ..Answer::plain(200) }.into(),
            ("/manifest.json", _) => Answer { kind: "application/manifest+json", body: MANIFEST.into(), ..Answer::plain(200) }.into(),
            ("/api/pair", _) => {
                let knock = self.look(|inside| inside.gate.knock(&word("code"), &word("name"), Instant::now()));
                self.wish(String::new(), String::new(), Act::Look(None));
                let Some((ticket, number)) = knock else { return Answer::no(403, "This code is wrong, used or older than 5 minutes. Make a new one on the PC.").into() };
                Answer::json(200, &json!({ "ticket": ticket, "number": number })).into()
            }
            ("/api/wait", _) => match self.change(|inside| inside.ask(&word("ticket"))) {
                Wait::Gone => Answer::no(403, "This took too long. Make a new code on the PC.").into(),
                Wait::No => Answer::no(403, "The PC said no.").into(),
                Wait::Waiting => Answer::json(200, &json!({ "in": false })).into(),
                Wait::In(token) => {
                    self.wish(String::new(), String::new(), Act::Look(None));
                    Answer { cookie: Some(token), ..Answer::json(200, &json!({ "in": true })) }.into()
                }
            },
            // From here on only those who were let in.
            (path, None) if r.known() => Answer::no(401, if path == "/api/me" { "" } else { "This phone has to be let in first." }).into(),
            ("/api/me", Some(phone)) => {
                let wants = self.look(|inside| inside.gate.phones.iter().find(|p| p.id == phone).and_then(|p| p.bell.as_ref()).map_or(Notices::Off, |b| b.wants));
                Answer::json(200, &json!({ "in": true, "wants": wants })).into()
            }
            ("/api/here", Some(phone)) => {
                let at = self.look(|inside| {
                    let mine = inside.pages.values_mut().find(|p| p.phone == phone && p.tab == word("tab"))?;
                    mine.here = Some(Instant::now());
                    mine.place()
                });
                self.wish(phone, String::new(), Act::Look(at));
                Answer::json(200, &json!({})).into()
            }
            ("/api/events", Some(phone)) => {
                let part = |key: &str| r.query.split('&').find_map(|p| p.strip_prefix(key)?.strip_prefix('=')).filter(|c| !c.is_empty()).map(str::to_string);
                let chat = part("chat");
                match self.enter(phone.clone(), (chat.clone(), part("page")), part("tab").unwrap_or_default(), line) {
                    Some(number) => {
                        // Somebody just went there with it.
                        let looks = self.look(|inside| {
                            let mine = inside.pages.get_mut(&number)?;
                            mine.fills = part("fills").is_some();
                            mine.here = part("seen").map(|_| Instant::now());
                            mine.here.and_then(|_| mine.place())
                        });
                        self.wish(phone, chat.unwrap_or_default(), Act::Look(looks));
                        Out::Page(number)
                    }
                    None => Answer::plain(503).into(),
                }
            }
            (_, Some(phone)) if r.known() => match act(&r.path, body) {
                Some(act) => self.wish_and_wait(phone, word("chat"), act).into(),
                None => Answer::plain(400).into(),
            },
            _ => Answer::plain(404).into(),
        }
    }

    fn wish(&self, phone: String, chat: String, act: Act) -> back::Receiver<Result<Value, String>> {
        let (back, answer) = back::channel();
        let _ = self.wishes.unbounded_send(Wish { phone, chat, act, back: Back(back) });
        answer
    }

    fn wish_and_wait(&self, phone: String, chat: String, act: Act) -> Answer {
        // Some of it goes through OMP, which takes its time.
        match self.wish(phone, chat, act).recv_timeout(Duration::from_secs(30)) {
            Ok(Ok(said)) => Answer::json(200, &said),
            Ok(Err(why)) => Answer::no(409, &why),
            Err(_) => Answer::no(503, "Luma on the PC did not answer. Look whether it was done before you try again."),
        }
    }

    /// Writes down a page, and lets the oldest one of that phone go when it has too many.
    fn enter(&self, phone: String, (chat, shows): (Option<String>, Option<String>), tab: String, line: &TcpStream) -> Option<u64> {
        let line = line.try_clone().ok()?;
        self.change(|inside| {
            // It may have been put out since its cookie was looked at.
            if !self.is_open() || !inside.gate.phones.iter().any(|p| p.id == phone) {
                return None;
            }
            // A page that went to another chat has hung up already, but only the next word to it would show that.
            inside.pages.retain(|_, p| {
                let same = p.phone == phone && p.tab == tab && !tab.is_empty();
                if same {
                    let _ = p.line.shutdown(Shutdown::Both);
                }
                !same
            });
            let own: Vec<u64> = inside.pages.iter().filter(|(_, p)| p.phone == phone && !p.full).map(|(n, _)| *n).collect();
            for old in own.iter().take((own.len() + 1).saturating_sub(PAGES)) {
                if let Some(page) = inside.pages.get_mut(old) {
                    page.full = true;
                }
            }
            inside.next += 1;
            inside.pages.insert(inside.next, Page { phone, chat, shows, tab, line, full: false, fills: false, here: None });
            Some(inside.next)
        })
    }

    /// Tells a page what is new for as long as it listens.
    fn tell(&self, number: u64, mut line: TcpStream) {
        let head = format!("HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n{SAFE}Connection: close\r\n\r\n");
        let mut seen = Seen { fills: self.look(|inside| inside.pages.get(&number).is_some_and(|p| p.fills)), ..Default::default() };
        let mut good = line.write_all(head.as_bytes()).is_ok();
        while good {
            let mut inside = self.inside.lock().unwrap();
            let end = Instant::now() + BEAT;
            let news = loop {
                let Some(page) = inside.pages.get(&number) else { return };
                if page.full {
                    inside.pages.remove(&number);
                    drop(inside);
                    let _ = line.write_all(b"event: full\ndata: 0\n\n");
                    return;
                }
                let news = seen.news(&inside.view, page.chat.as_deref(), page.shows.as_deref());
                let left = end.saturating_duration_since(Instant::now());
                if news.is_some() || left.is_zero() {
                    break news;
                }
                inside = self.news.wait_timeout(inside, left).unwrap().0;
            };
            drop(inside);
            let text = news.map_or_else(|| "event: beat\ndata: 0\n\n".into(), |n| seen.write(n));
            good = line.write_all(text.as_bytes()).is_ok();
        }
        self.look(|inside| inside.pages.remove(&number));
    }
}

impl Inside {
    /// Hangs up on phones that are no longer let in. Those with an open page count as here.
    pub fn tidy(&mut self) {
        let now = gate::now();
        self.gate.phones.iter_mut().filter(|p| self.pages.values().any(|page| page.phone == p.id)).for_each(|p| p.seen = now);
        self.gate.forget_old(now);
        self.pages.retain(|_, page| {
            let stays = self.gate.phones.iter().any(|p| p.id == page.phone);
            if !stays {
                let _ = page.line.shutdown(Shutdown::Both);
            }
            stays
        });
    }

    fn ask(&mut self, ticket: &str) -> Wait {
        self.tidy();
        let said = self.gate.ask(ticket, Instant::now());
        // A new phone may have taken the place of another.
        self.tidy();
        said
    }

    /// The chats that pages show now.
    pub fn watched(&self) -> Vec<String> {
        let mut all: Vec<_> = self.pages.values().filter_map(|p| p.chat.clone()).collect();
        all.sort();
        all.dedup();
        all
    }

    /// What else they show, by name.
    pub fn shown(&self) -> Vec<String> {
        let mut all: Vec<_> = self.pages.values().filter_map(|p| p.shows.clone()).collect();
        all.sort();
        all.dedup();
        all
    }

    /// Whether somebody looks at one of these places on a phone now. Its pages were asked a moment ago.
    pub fn front(&self, places: &[String]) -> bool {
        self.pages.values().any(|p| p.here.is_some_and(|at| at.elapsed() < HERE) && p.place().is_some_and(|at| places.contains(&at)))
    }

    pub fn here(&self, phone: &str) -> bool {
        self.pages.values().any(|p| p.phone == phone)
    }
}

/// What a page was told already.
#[derive(Default)]
struct Seen {
    list: Arc<Value>,
    page: Arc<Value>,
    head: Arc<Value>,
    told: Vec<Arc<Told>>,
    called: Option<u64>,
    /// It keeps what the person said, so that this goes there once and not with every word of the answer.
    fills: bool,
}

/// What is there now, as far as it is new.
struct News {
    list: Option<Arc<Value>>,
    page: Option<Arc<Value>>,
    chat: Option<(Arc<Value>, Vec<Arc<Told>>)>,
    /// It should say whether somebody looks at it.
    called: Option<u64>,
}

impl Seen {
    fn news(&self, view: &View, chat: Option<&str>, page: Option<&str>) -> Option<News> {
        let list = (!Arc::ptr_eq(&view.list, &self.list)).then(|| view.list.clone());
        let page = page.and_then(|name| view.pages.get(name)).filter(|page| !Arc::ptr_eq(page, &self.page)).cloned();
        let same = |told: &[Arc<Told>]| told.len() == self.told.len() && told.iter().zip(&self.told).all(|(a, b)| Arc::ptr_eq(a, b));
        let chat = chat.and_then(|id| view.chats.get(id)).filter(|(head, told)| !Arc::ptr_eq(head, &self.head) || !same(told)).cloned();
        let called = (self.called != Some(view.called)).then_some(view.called);
        (list.is_some() || page.is_some() || chat.is_some() || called.is_some()).then_some(News { list, page, chat, called })
    }

    /// Puts it in words, only the new ones of an answer that grows.
    fn write(&mut self, news: News) -> String {
        let mut out = String::new();
        let mut event = |name: &str, data: &Value| out += &format!("event: {name}\ndata: {data}\n\n");
        if let Some(called) = news.called {
            // A page that has just come knows of nothing it could have missed.
            if self.called.replace(called).is_some() {
                event("there", &Value::Null);
            }
        }
        if let Some(list) = news.list {
            event("list", &list);
            self.list = list;
        }
        if let Some(page) = news.page {
            event("page", &page);
            self.page = page;
        }
        if let Some((head, told)) = news.chat {
            let mut now = (*head).clone();
            now["count"] = told.len().into();
            event("chat", &now);
            for (i, one) in told.iter().enumerate() {
                let old = self.told.get(i);
                if old.is_some_and(|old| Arc::ptr_eq(old, one)) {
                    continue;
                }
                let mut data = serde_json::to_value(&**one).unwrap_or_default();
                data["i"] = i.into();
                if self.fills && old.is_some_and(|old| old.me == one.me) && let Some(data) = data.as_object_mut() {
                    data.remove("me");
                }
                if let Some(more) = old.filter(|old| !old.reply.is_empty()).and_then(|old| one.reply.strip_prefix(old.reply.as_str())) {
                    (data["reply"], data["more"]) = (more.into(), true.into());
                }
                event("say", &data);
            }
            event("end", &Value::Null);
            (self.head, self.told) = (head, told);
        }
        out
    }
}

/// What a request asks for, if it can be read.
fn act(path: &str, body: &Value) -> Option<Act> {
    Some(match path {
        "/api/open" => Act::Open,
        "/api/stop" => Act::Stop(body["i"].as_u64()? as usize),
        "/api/send" => {
            let pictures = match &body["pictures"] {
                Value::Null => vec![],
                all => all.as_array()?.iter().map(|p| p.as_str().map(Into::into)).collect::<Option<_>>()?,
            };
            Act::Say(body["text"].as_str()?.to_string(), body["key"].as_str().filter(|k| (8..=64).contains(&k.len()))?.to_string(), pictures)
        }
        "/api/picture" => Act::Picture(body["data"].as_str()?.to_string()),
        "/api/do" => Act::Do(body["do"].is_string().then(|| body.clone())?),
        "/api/answer" => {
            let reply = match (&body["choice"], &body["given"]) {
                (Value::Number(n), Value::Null) => Reply::Choice(n.as_u64()? as usize),
                (Value::Null, Value::Array(given)) => Reply::Given(given.iter().map(self::given).collect::<Option<_>>()?),
                (Value::Null, Value::Null) if body["skip"] == true => Reply::Skip,
                _ => return None,
            };
            Act::Answer(body["key"].as_str()?.to_string(), reply)
        }
        _ => return None,
    })
}

fn given(value: &Value) -> Option<Given> {
    if let Some(on) = value["on"].as_array() {
        return Some(Given::Choice(on.iter().map(Value::as_bool).collect::<Option<_>>()?, value["typed"].as_str().unwrap_or_default().into()));
    }
    match (&value["text"], value.get("side")) {
        (Value::String(text), None) => Some(Given::Text(text.clone())),
        (Value::Null, Some(side)) => Some(Given::Card(side.as_bool())),
        _ => None,
    }
}

#[derive(Debug, Default, PartialEq)]
struct Request {
    post: bool,
    path: String,
    query: String,
    host: String,
    origin: Option<String>,
    kind: String,
    cookies: Vec<String>,
    /// It came from the open internet.
    public: bool,
    long: Option<usize>,
    body: Value,
}

impl Request {
    /// Reads all but the body. Anything unusual is refused, not guessed at.
    fn parse(head: &[u8]) -> Result<Self, u16> {
        let head = std::str::from_utf8(head).map_err(|_| 400u16)?;
        let mut lines = head.split("\r\n");
        let mut first = lines.next().unwrap_or_default().split(' ');
        let (method, target, version) = (first.next().ok_or(400u16)?, first.next().ok_or(400u16)?, first.next().ok_or(400u16)?);
        if first.next().is_some() || !matches!(version, "HTTP/1.1" | "HTTP/1.0") || !target.starts_with('/') || !target.bytes().all(|b| b.is_ascii_graphic()) {
            return Err(400);
        }
        let post = match method { "GET" => false, "POST" => true, _ => return Err(405) };
        let (path, query) = target.split_once('?').unwrap_or((target, ""));
        let mut out = Self { post, path: path.into(), query: query.into(), ..Default::default() };
        let mut seen = vec![];
        for line in lines {
            let (name, value) = line.split_once(':').ok_or(400u16)?;
            if name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_!#$%&'*+.^`|~".contains(&b)) || value.bytes().any(|b| b < b' ' && b != b'\t' || b == 0x7f) {
                return Err(400);
            }
            let (name, value) = (name.to_ascii_lowercase(), value.trim());
            match name.as_str() {
                "host" => out.host = value.to_ascii_lowercase(),
                "origin" => out.origin = Some(value.to_ascii_lowercase()),
                "content-type" => out.kind = value.to_ascii_lowercase(),
                "content-length" => out.long = Some(Some(value).filter(|v| !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit())).and_then(|v| v.parse().ok()).ok_or(400u16)?),
                "cookie" => {
                    out.cookies.extend(value.split(';').map(|c| c.trim().to_string()));
                    continue;
                }
                "tailscale-funnel-request" => out.public = true,
                "transfer-encoding" | "upgrade" => return Err(501),
                "expect" => return Err(417),
                _ => continue,
            }
            // With two of them, two programs could each believe another one.
            if seen.contains(&name) {
                return Err(400);
            }
            seen.push(name);
        }
        Ok(out)
    }

    /// The cookie, if there is exactly one.
    fn token(&self) -> Option<&str> {
        let mut all = self.cookies.iter().filter_map(|c| c.strip_prefix(COOKIE)?.strip_prefix('='));
        all.next().filter(|_| all.next().is_none())
    }

    /// Whether this path leads anywhere for those who are in.
    fn known(&self) -> bool {
        matches!(self.path.as_str(), "/api/me" | "/api/here" | "/api/events" | "/api/open" | "/api/send" | "/api/stop" | "/api/answer" | "/api/picture" | "/api/do")
    }

    /// Whether it comes from this window's own page, at an address this window goes by. Another web site can make a
    /// browser ask for things here, or give itself a name that leads here.
    fn check(&self, port: u16, outside: Option<&(String, u16)>) -> Result<(), u16> {
        if self.public {
            return Err(403);
        }
        let own = |scheme: &str, name: &str, port: u16, usual: u16| {
            let place = if port == usual { name.to_string() } else { format!("{name}:{port}") };
            (self.host == place).then(|| format!("{scheme}://{place}"))
        };
        let origin = outside.and_then(|(name, port)| own("https", name, *port, 443)).or_else(|| own("http", "127.0.0.1", port, 80)).or_else(|| own("http", "localhost", port, 80)).ok_or(421u16)?;
        if self.origin.as_ref().map_or(self.post, |o| *o != origin) {
            return Err(403);
        }
        // All that changes something is a POST, and all that only shows something is not.
        let shows = matches!(self.path.as_str(), "/" | "/icon.png" | "/icon-512.png" | "/manifest.json" | "/sw.js" | "/api/me" | "/api/events");
        if shows == self.post && (shows || self.path.starts_with("/api/")) {
            return Err(405);
        }
        if self.post && self.kind.split(';').next().map(str::trim) != Some("application/json") {
            return Err(415);
        }
        Ok(())
    }
}

/// Reads one request, within limits of size and time. `room` says how much may follow this head, and how long that may take.
fn read(mut line: impl Line, room: impl FnOnce(&Request) -> (usize, Duration)) -> Result<Request, u16> {
    let end = std::cell::Cell::new(Instant::now() + PATIENCE);
    let mut all = vec![];
    let mut more = |all: &mut Vec<u8>| -> Result<(), u16> {
        let left = end.get().saturating_duration_since(Instant::now());
        if left.is_zero() || line.patience(left).is_err() {
            return Err(408);
        }
        let mut part = [0; 16384];
        match line.read(&mut part) {
            Ok(0) => Err(400),
            Ok(n) => {
                all.extend(&part[..n]);
                Ok(())
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => Ok(()),
            Err(_) => Err(408),
        }
    };
    let head = loop {
        if let Some(at) = all.windows(4).position(|w| w == b"\r\n\r\n") {
            break at;
        }
        if all.len() > HEAD {
            return Err(431);
        }
        more(&mut all)?;
    };
    if head > HEAD {
        return Err(431);
    }
    let mut request = Request::parse(&all[..head])?;
    let long = match (request.post, request.long) {
        (true, None) => return Err(411),
        (false, Some(1..)) => return Err(400),
        (_, long) => long.unwrap_or(0),
    };
    // Asking who it is takes a moment, and only much is worth it.
    let (most, time) = if long > BODY || most(&request.path) > BODY { room(&request) } else { (BODY, PATIENCE) };
    if long > most {
        return Err(413);
    }
    end.set(end.get() + time - PATIENCE);
    let whole = head + 4 + long;
    while all.len() < whole {
        more(&mut all)?;
    }
    if request.post {
        request.body = serde_json::from_slice(&all[head + 4..whole]).ok().filter(Value::is_object).ok_or(400u16)?;
    }
    Ok(request)
}

/// Something to read from that can lose patience.
trait Line: Read {
    fn patience(&mut self, left: Duration) -> std::io::Result<()>;
}

impl Line for &TcpStream {
    fn patience(&mut self, left: Duration) -> std::io::Result<()> {
        self.set_read_timeout(Some(left))
    }
}

/// Goes with every answer. There is no word that would let another web site read it.
const SAFE: &str = "Cache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\nCross-Origin-Resource-Policy: same-origin\r\nCross-Origin-Opener-Policy: same-origin\r\n";

struct Answer {
    status: u16,
    kind: &'static str,
    /// What the phone shows from now on.
    cookie: Option<String>,
    rules: String,
    body: Vec<u8>,
}

enum Out {
    Answer(Answer),
    Page(u64),
}

impl From<Answer> for Out {
    fn from(answer: Answer) -> Self {
        Out::Answer(answer)
    }
}

impl Answer {
    fn json(status: u16, body: &Value) -> Self {
        Self { status, kind: "application/json", cookie: None, rules: "default-src 'none'; frame-ancestors 'none'".into(), body: body.to_string().into() }
    }

    fn no(status: u16, why: &str) -> Self {
        Self::json(status, &json!({ "error": why }))
    }

    fn plain(status: u16) -> Self {
        Self::no(status, reason(status))
    }

    /// The page. Only the script and the style with this answer's own number run.
    fn page(cookie: Option<&str>) -> Self {
        let Some(once) = gate::random::<16>().map(|r| gate::hex(&r)) else { return Self::plain(503) };
        let rules = format!("default-src 'none'; script-src 'nonce-{once}'; style-src 'nonce-{once}'; connect-src 'self'; img-src 'self' data: blob:; manifest-src 'self'; worker-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'");
        Self { status: 200, kind: "text/html; charset=utf-8", cookie: cookie.map(Into::into), rules, body: PAGE.replace("{looks}", LOOKS).replace("{script}", SCRIPT).replace("{version}", env!("CARGO_PKG_VERSION")).replace("{once}", &once).into() }
    }

    fn bytes(&self) -> Vec<u8> {
        let cookie = self.cookie.as_ref().map_or(String::new(), |c| format!("Set-Cookie: {COOKIE}={c}; Max-Age={}; Path=/; Secure; HttpOnly; SameSite=Strict\r\n", gate::AWAY));
        let mut out = format!("HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\n{SAFE}Content-Security-Policy: {}\r\n{cookie}Connection: close\r\n\r\n", self.status, reason(self.status), self.kind, self.body.len(), self.rules).into_bytes();
        out.extend(&self.body);
        out
    }
}

fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        408 => "Request Timeout",
        409 => "Conflict",
        411 => "Length Required",
        413 => "Content Too Large",
        415 => "Unsupported Media Type",
        417 => "Expectation Failed",
        421 => "Misdirected Request",
        431 => "Request Header Fields Too Large",
        501 => "Not Implemented",
        _ => "Service Unavailable",
    }
}

#[cfg(test)]
mod tests {
    use super::{Act, BODY, Door, HEAD, Line, PATIENCE, PICTURE, Reply, Request, Seen, TEXT, UPLOAD, View, act, most};
    use crate::form::Given;
    use crate::phone::Told;
    use crate::phone::gate::{self, Gate};
    use futures::channel::mpsc;
    use serde_json::{Value, json};
    use std::io::{Read, Write};
    use std::net::{Ipv4Addr, TcpListener, TcpStream};
    use std::sync::Arc;
    use std::time::Duration;

    impl Line for &[u8] {
        fn patience(&mut self, _: Duration) -> std::io::Result<()> {
            Ok(())
        }
    }

    fn read(line: impl Line) -> Result<Request, u16> {
        super::read(line, |_| (BODY, PATIENCE))
    }

    /// Gives one byte each time.
    struct Drops<'a>(&'a [u8]);

    impl Read for Drops<'_> {
        fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
            let n = self.0.len().min(1);
            self.0.read(&mut out[..n])
        }
    }

    impl Line for Drops<'_> {
        fn patience(&mut self, _: Duration) -> std::io::Result<()> {
            Ok(())
        }
    }

    fn get(headers: &str) -> Result<Request, u16> {
        read(format!("GET / HTTP/1.1\r\n{headers}\r\n").as_bytes())
    }

    fn post(path: &str, headers: &str, body: &str) -> Result<Request, u16> {
        read(format!("POST {path} HTTP/1.1\r\nContent-Length: {}\r\n{headers}\r\n{body}", body.len()).as_bytes())
    }

    #[test]
    fn reads_a_request_in_any_pieces() {
        let text = "POST /api/send?x=1 HTTP/1.1\r\nHost: Desk.Cat-Dog.ts.net\r\nORIGIN: https://desk.cat-dog.ts.net\r\nContent-Type: application/json\r\ncookie: a=b; __Host-luma=t0\r\nContent-Length: 9\r\n\r\n{\"a\":\"é\"} and more";
        let long = text.replace("Length: 9", "Length: 10");
        for request in [read(long.as_bytes()).unwrap(), read(Drops(long.as_bytes())).unwrap()] {
            assert!(request.post && request.path == "/api/send" && request.query == "x=1" && request.host == "desk.cat-dog.ts.net");
            assert_eq!((request.token(), &request.body), (Some("t0"), &json!({ "a": "é" })));
        }
        // Cut in the middle of a letter.
        assert_eq!(read(text.as_bytes()), Err(400));
    }

    #[test]
    fn refuses_what_is_odd() {
        for (head, status) in [
            ("", 400),
            ("GET /\r\n\r\n", 400),
            ("GET / HTTP/2\r\n\r\n", 400),
            ("GET http://x/ HTTP/1.1\r\n\r\n", 400),
            ("GET / x HTTP/1.1\r\n\r\n", 400),
            ("PUT / HTTP/1.1\r\n\r\n", 405),
            ("OPTIONS /api/send HTTP/1.1\r\n\r\n", 405),
            ("GET / HTTP/1.1\r\nHost : a\r\n\r\n", 400),
            ("GET / HTTP/1.1\r\nHost: a\r\nhost: b\r\n\r\n", 400),
            ("GET / HTTP/1.1\r\nHost: a\nX: b\r\n\r\n", 400),
            ("GET / HTTP/1.1\r\nHost: a\r\n X: b\r\n\r\n", 400),
            ("GET / HTTP/1.1\r\nContent-Length: 5\r\n\r\nhello", 400),
            ("POST / HTTP/1.1\r\n\r\n", 411),
            ("POST / HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n", 501),
            ("POST / HTTP/1.1\r\nContent-Length: +5\r\n\r\nhello", 400),
            ("POST / HTTP/1.1\r\nContent-Length: 5\r\nContent-Length: 6\r\n\r\nhello", 400),
            ("POST / HTTP/1.1\r\nContent-Length: 99999999999999999999999\r\n\r\n", 400),
            ("POST / HTTP/1.1\r\nContent-Length: 5\r\n\r\nhel", 400),
            ("POST / HTTP/1.1\r\nContent-Length: 2\r\n\r\n[]", 400),
        ] {
            assert_eq!(read(head.as_bytes()), Err(status), "{head:?}");
        }
        assert_eq!(read(format!("POST / HTTP/1.1\r\nContent-Length: {}\r\n\r\n", BODY + 1).as_bytes()), Err(413));
        assert_eq!(get(&format!("X: {}\r\n", "a".repeat(HEAD))), Err(431));
        assert_eq!(read("a".repeat(HEAD * 2).as_bytes()), Err(431));
    }

    #[test]
    fn a_long_message_fits() {
        assert_eq!(["/api/picture", "/api/do", "/api/send", "/api/answer", "/api/pair", "/"].map(most), [PICTURE, TEXT, TEXT, BODY, BODY, BODY]);
        // The longest one the page sends, in letters of four bytes.
        assert!(20_000 * 4 > BODY && 20_000 * 4 < TEXT);
    }

    #[test]
    fn only_who_is_in_sends_much() {
        let long = |path: &str| format!("POST {path} HTTP/1.1\r\nHost: a\r\nContent-Length: {}\r\n\r\n{{\"a\":\"{}\"}}", BODY + 108, "x".repeat(BODY + 100));
        let asked = std::cell::RefCell::new(vec![]);
        let read = |path: &str, most: usize| super::read(long(path).as_bytes(), |r| { asked.borrow_mut().push(r.path.clone()); (most, UPLOAD) }).map(|r| r.body["a"].as_str().map_or(0, str::len));
        assert_eq!((read("/api/do", BODY * 2), read("/api/do", BODY), read("/api/send", BODY)), (Ok(BODY + 100), Err(413), Err(413)));
        assert_eq!(asked.borrow().len(), 3);
    }

    #[test]
    fn two_cookies_of_the_name_are_none() {
        assert_eq!(get("Cookie: __Host-luma=a\r\n").unwrap().token(), Some("a"));
        assert_eq!(get("Cookie: __Host-luma=a; __Host-luma=b\r\n").unwrap().token(), None);
        assert_eq!(get("Cookie: __Host-luma=a\r\nCookie: x=1\r\n").unwrap().token(), Some("a"));
        assert_eq!(get("Cookie: luma=a; __Host-lumax=b\r\n").unwrap().token(), None);
    }

    #[test]
    fn only_answers_to_its_own_names() {
        let outside = ("desk.cat-dog.ts.net".to_string(), 443);
        let status = |host: &str| get(&format!("Host: {host}\r\n")).unwrap().check(5000, Some(&outside));
        for host in ["desk.cat-dog.ts.net", "127.0.0.1:5000", "localhost:5000", "LOCALHOST:5000"] {
            assert_eq!(status(host), Ok(()), "{host}");
        }
        for host in ["", "127.0.0.1", "127.0.0.1:5001", "evil.example:5000", "desk.cat-dog.ts.net:5000", "desk.cat-dog.ts.net.evil.example", "[::1]:5000", "0.0.0.0:5000"] {
            assert_eq!(status(host), Err(421), "{host}");
        }
        assert_eq!(get("").unwrap().check(5000, None), Err(421));
        assert_eq!(get("Host: desk.cat-dog.ts.net\r\n").unwrap().check(5000, None), Err(421));
        assert_eq!(get("Host: desk.cat-dog.ts.net\r\nTailscale-Funnel-Request: ?1\r\n").unwrap().check(5000, Some(&outside)), Err(403));
        assert_eq!(get("Host: desk.cat-dog.ts.net:8443\r\n").unwrap().check(5000, Some(&(outside.0.clone(), 8443))), Ok(()));
    }

    #[test]
    fn a_change_must_come_from_the_page_itself() {
        let outside = ("desk.cat-dog.ts.net".to_string(), 443);
        let status = |path: &str, headers: &str| post(path, headers, "{}").unwrap().check(5000, Some(&outside));
        let (host, json) = ("Host: desk.cat-dog.ts.net\r\n", "Content-Type: application/json; charset=utf-8\r\n");
        assert_eq!(status("/api/send", &format!("{host}{json}Origin: https://desk.cat-dog.ts.net\r\n")), Ok(()));
        assert_eq!(status("/api/send", &format!("Host: 127.0.0.1:5000\r\n{json}Origin: http://127.0.0.1:5000\r\n")), Ok(()));
        for origin in ["", "Origin: null\r\n", "Origin: https://evil.example\r\n", "Origin: http://desk.cat-dog.ts.net\r\n", "Origin: https://desk.cat-dog.ts.net:8443\r\n", "Origin: http://127.0.0.1:5000\r\n"] {
            assert_eq!(status("/api/send", &format!("{host}{json}{origin}")), Err(403), "{origin}");
        }
        for kind in ["", "Content-Type: text/plain\r\n", "Content-Type: application/x-www-form-urlencoded\r\n", "Content-Type: text/plain; application/json\r\n"] {
            assert_eq!(status("/api/send", &format!("{host}{kind}Origin: https://desk.cat-dog.ts.net\r\n")), Err(415), "{kind}");
        }
        // Nothing changes by a GET, and what only shows something is no POST.
        for path in ["/api/send", "/api/open", "/api/stop", "/api/answer", "/api/pair", "/api/wait", "/api/do", "/api/picture", "/api/here"] {
            assert_eq!(read(format!("GET {path} HTTP/1.1\r\n{host}\r\n").as_bytes()).unwrap().check(5000, Some(&outside)), Err(405), "{path}");
        }
        assert_eq!(status("/api/events", &format!("{host}{json}Origin: https://desk.cat-dog.ts.net\r\n")), Err(405));
        assert_eq!(get(&format!("{host}Origin: https://evil.example\r\n")).unwrap().check(5000, Some(&outside)), Err(403));
    }

    #[test]
    fn an_answer_says_one_thing() {
        let read = |body: Value| act("/api/answer", &body);
        assert_eq!(read(json!({ "key": "k", "choice": 1 })), Some(Act::Answer("k".into(), Reply::Choice(1))));
        assert_eq!(read(json!({ "key": "k", "skip": true })), Some(Act::Answer("k".into(), Reply::Skip)));
        let given = vec![Given::Choice(vec![true, false], "x".into()), Given::Text("a".into()), Given::Card(None), Given::Card(Some(true))];
        assert_eq!(read(json!({ "key": "k", "given": [{ "on": [true, false], "typed": "x" }, { "text": "a" }, { "side": null }, { "side": true }] })), Some(Act::Answer("k".into(), Reply::Given(given))));
        for odd in [json!({ "key": "k" }), json!({ "choice": 1 }), json!({ "key": "k", "choice": -1 }), json!({ "key": "k", "choice": 1, "given": [] }), json!({ "key": "k", "given": [1] }), json!({ "key": "k", "choice": "Approve" })] {
            assert_eq!(read(odd.clone()), None, "{odd}");
        }
        assert_eq!(act("/api/mode", &json!({})), None);
        assert_eq!(act("/api/send", &json!({ "text": "hi", "key": "12345678" })), Some(Act::Say("hi".into(), "12345678".into(), vec![])));
        assert_eq!(act("/api/send", &json!({ "text": "", "key": "12345678", "pictures": ["a"] })), Some(Act::Say(String::new(), "12345678".into(), vec!["a".into()])));
        assert_eq!([act("/api/send", &json!({ "text": "hi" })), act("/api/send", &json!({ "text": "", "key": "12345678", "pictures": [1] })), act("/api/stop", &json!({})), act("/api/do", &json!({ "do": 1 }))], [None, None, None, None]);
    }

    #[test]
    fn the_port_stays_taken_until_nothing_leads_there() {
        let taken = |port| TcpListener::bind((Ipv4Addr::LOCALHOST, port)).is_err();
        let door = Door::open(0, Gate::default(), mpsc::unbounded().0).unwrap();
        door.close();
        let mut line = TcpStream::connect((Ipv4Addr::LOCALHOST, door.port)).unwrap();
        let _ = line.write_all(b"GET / HTTP/1.1\r\nHost: localhost\r\n\r\n");
        assert_eq!(line.read_to_end(&mut vec![]).unwrap_or(0), 0);
        assert!(taken(door.port));
        door.let_go();
        assert!((0..100).any(|_| { std::thread::sleep(Duration::from_millis(20)); !taken(door.port) }));
    }

    #[test]
    fn who_is_no_longer_let_in_hears_no_more() {
        let phone = |id: &str, seen| gate::Phone { id: id.into(), name: id.into(), seen, ..Default::default() };
        let door = Door::open(0, Gate::knowing(vec![phone("a", gate::now()), phone("b", gate::now())]), mpsc::unbounded().0).unwrap();
        let lines: Vec<_> = (0..5).map(|_| TcpStream::connect((Ipv4Addr::LOCALHOST, door.port)).unwrap()).collect();
        let pages: Vec<_> = lines.iter().zip(["a", "a", "a", "a", "b"]).map(|(line, who)| door.enter(who.into(), (None, None), String::new(), line).unwrap()).collect();
        // The fourth page of a phone makes the first one go, and says so.
        assert!(door.look(|i| i.pages[&pages[0]].full && !i.pages[&pages[1]].full && !i.pages[&pages[4]].full));
        assert!(door.enter("c".into(), (None, None), String::new(), &lines[0]).is_none());
        door.look(|i| i.gate.phones[1].seen = 0);
        door.put_out("a");
        // One that is connected is not away, however long ago it asked for something.
        assert_eq!(door.look(|i| (i.pages.len(), i.gate.phones.len(), i.here("b"))), (1, 1, true));
        door.close();
        door.let_go();
    }

    #[test]
    fn only_a_page_that_answers_is_looked_at() {
        let door = Door::open(0, Gate::knowing(vec![gate::Phone { id: "a".into(), seen: gate::now(), ..Default::default() }]), mpsc::unbounded().0).unwrap();
        let line = TcpStream::connect((Ipv4Addr::LOCALHOST, door.port)).unwrap();
        door.enter("a".into(), (Some("1".into()), None), "tab".into(), &line).unwrap();
        let front = |place: &str| door.look(|i| i.front(&[place.to_string()]));
        // A phone that sleeps keeps its line.
        assert!(!front("chat/1"));
        door.look(|i| i.pages.values_mut().for_each(|p| p.here = Some(std::time::Instant::now())));
        assert_eq!([front("chat/1"), front("chat/2"), front("team/1")], [true, false, false]);
        door.close();
        door.let_go();
    }

    #[test]
    fn a_page_is_asked_whether_somebody_looks() {
        let (mut view, mut seen) = (View::default(), Seen::default());
        let first = seen.news(&view, None, None).unwrap();
        assert!(!seen.write(first).contains("there"));
        assert!(seen.news(&view, None, None).is_none());
        view.called += 1;
        let news = seen.news(&view, None, None).unwrap();
        assert_eq!(seen.write(news), "event: there\ndata: null\n\n");
        assert!(seen.news(&view, None, None).is_none());
    }

    #[test]
    fn a_page_hears_each_word_once() {
        let told = |reply: &str| Arc::new(Told { reply: reply.into(), ..Default::default() });
        let mut view = View::default();
        let mut seen = Seen::default();
        view.list = Arc::new(json!([1]));
        view.chats.insert("a".into(), (Arc::new(json!({ "title": "A" })), vec![told("one"), told("two\nline")]));
        let news = seen.news(&view, Some("a"), Some("usage")).unwrap();
        let text = seen.write(news);
        assert!(text.contains("event: list\ndata: [1]\n\n") && text.contains("\"count\":2") && text.contains(r#""reply":"two\nline""#));
        assert!(seen.news(&view, Some("a"), Some("usage")).is_none());
        view.chats.get_mut("a").unwrap().1[1] = told("two\nline three");
        let news = seen.news(&view, Some("a"), Some("usage")).unwrap();
        let text = seen.write(news);
        assert!(text.contains(r#""reply":" three""#) && text.contains(r#""more":true"#) && !text.contains("one") && !text.contains("list"));
        assert!(text.contains(r#""me":""#));
        // Another chat's news are not for this page.
        view.chats.insert("b".into(), Default::default());
        view.pages.insert("notes".into(), Arc::new(json!({})));
        assert!(seen.news(&view, Some("a"), Some("usage")).is_none());
        view.pages.insert("usage".into(), Arc::new(json!({ "used": 5 })));
        let news = seen.news(&view, Some("a"), Some("usage")).unwrap();
        assert_eq!(seen.write(news), "event: page\ndata: {\"used\":5}\n\n");
    }

    #[test]
    fn a_page_that_fills_in_hears_the_persons_words_once() {
        let told = |me: &str, reply: &str, steps: &str| Arc::new(Told { me: me.into(), reply: reply.into(), steps: steps.into(), ..Default::default() });
        let (mut view, mut seen) = (View::default(), Seen { fills: true, ..Default::default() });
        let mut write = |one: Arc<Told>| {
            view.chats.insert("a".into(), (Arc::default(), vec![one]));
            let news = seen.news(&view, Some("a"), None).unwrap();
            seen.write(news)
        };
        assert!(write(told("a long log", "", "")).contains(r#""me":"a long log""#));
        for (reply, steps) in [("one", ""), ("one two", ""), ("one two", "Read a file")] {
            assert!(!write(told("a long log", reply, steps)).contains(r#""me""#), "{reply} {steps}");
        }
        // The chat went back, and another message stands in its place.
        assert!(write(told("another", "", "")).contains(r#""me":"another""#));
    }
}
