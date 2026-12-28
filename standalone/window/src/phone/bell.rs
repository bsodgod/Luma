//! Notices on the phone, also while its page is closed: what is worth one, which phones get it, and when it is over.
//! They go by Web Push, through the maker of the phone's browser. `push.mjs` locks them, so that only the phone can read
//! them, and sends them.

use super::{Back, UNKNOWN, gate};
use crate::board::{first_line, place, wait::needs_you};
use crate::chat::{Chat, mild};
use crate::features::{BARE, Event, Feature};
use crate::link::Link;
use crate::notice::{News, Notices, wanted};
use crate::squad::Phase;
use crate::{Page, Luma, desk, hub};
use futures::StreamExt as _;
use futures::channel::oneshot;
use gpui_kit::{Context, Window};
use serde::{Deserialize, Serialize};
use serde_json::{Value, from_value, json};
use std::process::Command;
use std::time::Duration;

/// What a phone asks of it comes through `far.rs`, because it has to know which phone that is.
pub const FEATURE: Feature = Feature { id: "notify", beat: Some(Luma::tidy_rings), news: Some(Luma::may_ring), ..BARE };

/// Something new may be seen or answered for so long before phones hear of it. Meanwhile their pages say whether
/// somebody looks at them.
const HOLD: Duration = Duration::from_secs(3);
/// Who did not touch the PC for so long may be somewhere else, whatever the window shows.
const GONE: Duration = Duration::from_secs(120);
/// How often it looks whether the person left a question without an answer.
const LATER: Duration = Duration::from_secs(20);
/// The seconds before each of the first tries to send one.
const TRIES: [u64; 4] = [0, 5, 30, 120];
/// Letters of what a part of Luma says in a notice. All of it has to fit into one message.
const SAID: usize = 200;
/// So many seconds after it happened nobody wants to hear of it any more: Luma stops trying, and the push service throws
/// it away if the phone is off or has no reception.
const KEPT: u64 = 12 * 60 * 60;

/// How one phone is told.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Bell {
    pub wants: Notices,
    /// The address its browser got from its maker's service. Empty once that is no longer good.
    to: String,
    /// What a message is locked with, so that only this browser can read it.
    p256dh: String,
    auth: String,
    /// The key of this PC that all of it was made for.
    key: String,
    /// Where the page was, such as "https://desk.cat-dog.ts.net". Only what opens there belongs to it.
    home: String,
}

/// Something new that the person may not know of yet.
#[derive(Clone, Debug, PartialEq)]
pub struct Ring {
    /// A later one of the same chat is another one.
    n: u64,
    title: String,
    news: News,
    /// What happened, in a line.
    say: String,
    /// Whose question it is, when a member of a swarm asks.
    chat: String,
}

/// How a try to send one ended.
#[derive(Debug, PartialEq)]
enum Sent {
    Good,
    /// The phone has to ask for notices again.
    Gone,
    /// The service does not have it, but may take it in a while.
    Later(String),
    /// The service may have it, though it did not say so. After a few tries the phone would ring over and over.
    Unsure(String),
    No(String),
}

/// Only a build for tests sends anywhere else.
fn test_service() -> Option<String> {
    std::env::var("LUMA_TEST_PUSH").ok().filter(|_| cfg!(feature = "driver"))
}

/// Whose push service this address is of. A phone could name any address in the person's own network, so only these count.
fn service(to: &str) -> Option<&'static str> {
    if test_service().is_some_and(|test| to.starts_with(&test)) {
        return Some("The test");
    }
    let (host, path) = to.strip_prefix("https://")?.split_once('/')?;
    let plain = to.len() <= 1024 && to.bytes().all(|b| b.is_ascii_graphic()) && host.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"-.".contains(&b));
    match host {
        _ if !plain || path.is_empty() => None,
        "fcm.googleapis.com" => Some("Google"),
        "updates.push.services.mozilla.com" => Some("Mozilla"),
        _ if host.ends_with(".push.apple.com") => Some("Apple"),
        _ if host.ends_with(".notify.windows.com") => Some("Microsoft"),
        _ => None,
    }
}

/// Whether these are so many letters of the kind that keys are written in.
fn letters(text: &str, count: usize) -> bool {
    text.len() == count && text.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
}

/// What the phone's browser gets. An iPhone shows it by itself, others give it to `sw.js`. Without `mutable`, an iPhone
/// would never let the page take it away again. Before iOS 26 it read the number inside.
fn words(title: &str, text: &str, at: &str, home: &str, waiting: usize) -> Value {
    json!({ "web_push": 8030, "mutable": true, "app_badge": waiting, "notification": { "title": title, "body": text, "navigate": format!("{home}/?open={at}"), "tag": at, "app_badge": waiting } })
}

/// A part of Luma's own words for a notice.
fn said(words: &str) -> String {
    let words = mild(words);
    words.char_indices().nth(SAID).map_or(words.clone(), |(at, _)| format!("{}…", words[..at].trim_end()))
}

/// How many seconds ago this one happened. The number of a notice is the time it was made.
fn age(n: u64) -> u64 {
    gate::now().saturating_sub(n)
}

/// How long until the next try, after so many, for one that is `age` seconds old. None once nobody would want it.
fn next_push(tries: usize, age: u64) -> Option<u64> {
    let wait = TRIES.get(tries).copied().unwrap_or(if age < 3600 { 120 } else { 600 });
    (age + wait < KEPT).then_some(wait)
}

/// Whether to try once more after this. `unsure` counts the tries that may have come.
fn once_more(sent: &Sent, unsure: &mut usize) -> bool {
    match sent {
        Sent::Later(_) => true,
        Sent::Unsure(_) => {
            *unsure += 1;
            *unsure < TRIES.len()
        }
        _ => false,
    }
}

fn sent(answer: Option<&Value>, by: &str) -> Sent {
    let Some(answer) = answer else { return Sent::Unsure("The program that sends notices ended. Details are in push.log.".into()) };
    if answer["ok"] != true {
        // Only what went wrong on the way there has a code.
        return match answer["code"].as_str() {
            Some("") | None => Sent::No(answer["error"].as_str().unwrap_or("It could not be sent.").into()),
            Some(code) if answer["given"] == true => Sent::Unsure(format!("{by} did not answer. ({code})")),
            Some(code) => Sent::Later(format!("The PC could not reach {by}. Is it on the internet? ({code})")),
        };
    }
    let (status, why) = (answer["status"].as_u64().unwrap_or_default(), answer["why"].as_str().unwrap_or_default());
    let exactly = format!("{status} {why}");
    let exactly = exactly.trim_end();
    match status {
        200..=299 => Sent::Good,
        404 | 410 => Sent::Gone,
        _ if matches!(why, "BadWebPushToken" | "VapidPkHashMismatch") => Sent::Gone,
        401 | 403 => Sent::No(format!("{by} did not accept the PC's signature. Is the clock of the PC right? ({exactly})")),
        429 | 503 => Sent::Later(format!("{by} is busy. ({status})")),
        500.. => Sent::Unsure(format!("{by} has trouble. ({status})")),
        _ => Sent::No(format!("{by} did not take it. ({exactly})")),
    }
}

impl Luma {
    /// Hears what happens, and picks what a person may want to know.
    fn may_ring(&mut self, event: &Event, window: &mut Window, cx: &mut Context<Self>) {
        let (id, news) = match *event {
            Event::Ended { chat, status: "done", .. } if self.ends_later(chat) => return,
            Event::SwarmEnded { swarm, well: true } if self.ends_later(swarm) => return,
            Event::Asks { chat } => (chat, News::Asks),
            Event::Ended { chat, status: "done", .. } => (chat, News::Done),
            Event::Ended { chat, status: "failed", .. } => (chat, News::Failed),
            Event::SwarmEnded { swarm, .. } => {
                let Some(s) = self.board.find(swarm) else { return };
                let news = match s.phase {
                    Phase::Done => News::Done,
                    Phase::Failed if !s.stopped() => News::Failed,
                    _ => return,
                };
                return self.ring(format!("team/{swarm}"), "", &first_line(&s.goal), news, window, cx);
            }
            _ => return,
        };
        let Some(known) = self.chats.iter().find(|c| c.known.id == id).map(|c| c.known.clone()) else { return };
        match place(&known.swarm) {
            // What an agent asks is a question of its swarm. All else it does is the swarm's affair.
            Some((squad, _)) if news == News::Asks => {
                let goal = self.board.find(squad).map(|s| first_line(&s.goal)).unwrap_or_default();
                self.ring(format!("team/{squad}"), id, &goal, news, window, cx);
            }
            // What a feature started is the feature's affair.
            _ if known.own() => self.ring(format!("chat/{id}"), id, &known.title, news, window, cx),
            _ => {}
        }
    }

    /// Tells the phones in a moment, unless it is seen or answered by then. `at` is the place it is about, as the page on
    /// the phone calls it: "chat/…", "team/…", or the name of a page such as "jobs".
    pub fn ring(&mut self, at: String, chat: &str, title: &str, news: News, window: &Window, cx: &mut Context<Self>) {
        self.ring_with(at, chat, title, news, news.text(), window, cx);
    }

    /// The same, where `words` say better what happened.
    #[allow(clippy::too_many_arguments)]
    pub fn ring_with(&mut self, at: String, chat: &str, title: &str, news: News, words: &str, window: &Window, cx: &mut Context<Self>) {
        // One is enough for all that is asked there at the same time.
        let told = news == News::Asks && self.phone.rings.get(&at).is_some_and(|r| r.news == news) && self.asks_at(&at) > 1;
        if self.phone.door.is_none() || told || self.hushed(at.split_once('/').map_or("", |a| a.1)) {
            return;
        }
        // Later than all from before Luma was started again, which a page may still know.
        self.phone.rung = gate::now().max(self.phone.rung + 1);
        let n = self.phone.rung;
        let title = if title.trim().is_empty() { "New chat".into() } else { title.chars().take(80).collect() };
        self.phone.rings.insert(at.clone(), Ring { n, title, news, say: said(words), chat: chat.into() });
        cx.spawn_in(window, async move |this, cx| {
            while this.update(cx, |this, _| this.phone.call()).is_ok() {
                cx.background_executor().timer(HOLD).await;
                if !matches!(this.update_in(cx, |this, window, cx| this.let_ring(&at, n, window, cx)), Ok(true)) {
                    return;
                }
                cx.background_executor().timer(LATER).await;
            }
        })
        .detach();
    }

    /// Looks at one that was held back for a moment. Says whether to do so again later.
    fn let_ring(&mut self, at: &str, n: u64, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.tidy_rings(window, cx);
        let Some(ring) = self.phone.rings.get(at).filter(|r| r.n == n).cloned() else { return false };
        let Some(door) = self.phone.door.clone() else { return false };
        let places = [at.to_string(), format!("chat/{}", ring.chat)];
        let front = door.look(|inside| inside.front(&places));
        if front && ring.news != News::Asks {
            self.phone.rings.remove(at);
            cx.notify();
            return false;
        }
        // They have the question in front of them, but may go away without an answer.
        if front || self.at_pc(at, &ring, window) {
            return true;
        }
        let who: Vec<_> = door.look(|inside| inside.gate.phones.iter().filter(|p| p.bell.as_ref().is_some_and(|b| wanted(ring.news, false, b.wants))).map(|p| p.id.clone()).collect());
        for phone in who {
            self.push(phone, at.to_string(), n, window, cx);
        }
        false
    }

    /// Whether what it is about is on the screen of the PC, with the person in front of it.
    fn at_pc(&self, at: &str, ring: &Ring, window: &Window) -> bool {
        let shown = match at.split_once('/') {
            Some(("team", id)) => window.is_window_active() && self.page == Page::Swarm && self.board.shown.as_deref() == Some(id) || self.looks_at(&ring.chat, window),
            None => window.is_window_active() && matches!(self.page, Page::More(id) if id == at),
            _ => self.looks_at(&ring.chat, window),
        };
        shown && desk::idle() < GONE
    }

    /// Whether it still is as the notice says.
    fn stands(&self, at: &str, ring: &Ring) -> bool {
        match at.split_once('/') {
            Some((_, id)) if self.later_aside(id) => false,
            _ if ring.news == News::Asks => self.asks_at(at) > 0,
            Some(("team", id)) => self.board.find(id).is_some_and(|s| !s.active()),
            // A page is news until somebody opens it.
            None => true,
            // Luma keeps only a few chats at hand. One that was put away is still news.
            _ => self.saved.chats.iter().any(|c| c.id == ring.chat) && !self.chats.iter().any(|c| c.known.id == ring.chat && c.running()),
        }
    }

    /// Forgets what is over: answered, gone on, or seen on the PC. Phones then take their notices away.
    pub fn tidy_rings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let over: Vec<_> = self.phone.rings.iter().filter(|(at, r)| !self.stands(at, r) || r.news != News::Asks && self.at_pc(at, r, window)).map(|(at, _)| at.clone()).collect();
        if !over.is_empty() {
            self.phone.rings.retain(|at, _| !over.contains(at));
            cx.notify();
        }
    }

    /// Somebody opened this on a phone.
    pub(super) fn seen_on_phone(&mut self, at: &str) {
        self.phone.rings.retain(|place, r| r.news == News::Asks || place != at);
    }

    /// For the pages: what they may offer, and which notices still stand.
    pub fn told_rings(&self) -> Vec<Value> {
        self.phone.rings.iter().map(|(at, r)| json!({ "at": at, "title": r.title, "say": r.say, "n": r.n, "asks": matches!(r.news, News::Asks | News::Back) })).collect()
    }

    fn bell(&self, phone: &str) -> Option<Bell> {
        self.phone.door.as_ref()?.look(|inside| inside.gate.phones.iter().find(|p| p.id == phone)?.bell.clone())
    }

    fn keep_bell(&mut self, phone: &str, bell: Option<Bell>, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(door) = &self.phone.door {
            door.look(|inside| inside.gate.phones.iter_mut().filter(|p| p.id == phone).for_each(|p| p.bell = bell.clone()));
        }
        self.phone.unsent.remove(phone);
        self.note_phones(true, window, cx);
        cx.notify();
    }

    /// Sends one to one phone, and tries again when that did not work.
    fn push(&self, phone: String, at: String, n: u64, window: &Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |this, cx| {
            let (mut tries, mut unsure) = (0, 0);
            while let Some(wait) = next_push(tries, age(n)) {
                tries += 1;
                cx.background_executor().timer(Duration::from_secs(wait)).await;
                let Ok(Some((bell, answer))) = this.update(cx, |this, cx| {
                    let ring = this.phone.rings.get(&at).filter(|r| r.n == n && this.stands(&at, r)).cloned()?;
                    // The person may want fewer by now.
                    let bell = this.bell(&phone).filter(|b| !b.to.is_empty() && wanted(ring.news, false, b.wants))?;
                    let said = words(&ring.title, &ring.say, &at, &bell.home, this.to_decide());
                    let answer = this.send_push(&bell, &said, &at, KEPT.saturating_sub(age(n)), cx);
                    Some((bell, answer))
                }) else { return };
                let answer = match answer {
                    Ok(answer) => sent(answer.await.ok().as_ref(), service(&bell.to).unwrap_or_default()),
                    Err(why) => Sent::No(why),
                };
                if !this.update_in(cx, |this, window, cx| this.note_sent(&phone, bell, answer, window, cx)).is_ok_and(|sent| once_more(&sent, &mut unsure)) {
                    return;
                }
            }
        })
        .detach();
    }

    /// Keeps what came of it, for the person to read in Settings and on the phone.
    fn note_sent(&mut self, phone: &str, bell: Bell, sent: Sent, window: &mut Window, cx: &mut Context<Self>) -> Sent {
        match &sent {
            Sent::Good => drop(self.phone.unsent.remove(phone)),
            // It may have asked again meanwhile, and that one is good.
            Sent::Gone if self.bell(phone).is_some_and(|now| now.to == bell.to) => self.keep_bell(phone, Some(Bell { wants: bell.wants, ..Default::default() }), window, cx),
            Sent::Gone => {}
            Sent::Later(why) | Sent::Unsure(why) | Sent::No(why) => drop(self.phone.unsent.insert(phone.into(), why.clone())),
        }
        cx.notify();
        sent
    }

    /// The push service keeps it for `kept` seconds.
    fn send_push(&mut self, bell: &Bell, words: &Value, at: &str, kept: u64, cx: &mut Context<Self>) -> Result<oneshot::Receiver<Value>, String> {
        // A newer one about the same takes the place of one that still waits at the service. It does not learn which chat it is.
        let topic = gate::hash(at.as_bytes()).map(|h| gate::hex(&h[..16]));
        let message = json!({ "op": "send", "to": bell.to, "p256dh": bell.p256dh, "auth": bell.auth, "words": words.to_string(), "topic": topic, "ttl": kept });
        Ok(self.sender(cx)?.call(message).1)
    }

    /// The program that sends. It starts when it is needed first, and ends with this window.
    fn sender(&mut self, cx: &mut Context<Self>) -> Result<&Link, String> {
        if self.phone.sender.is_none() {
            let node = hub::node().map_err(|_| "Node.js on the PC is missing, too old or does not answer, and it sends the notices.")?;
            let script = hub::home().join("push.mjs");
            hub::put(&script, include_bytes!("push.mjs")).map_err(|e| format!("The PC could not write what sends the notices: {e}"))?;
            let mut command = Command::new(node);
            command.arg(script).arg(hub::home().join("push.json")).args(test_service()).current_dir(hub::home());
            let (link, mut events) = Link::start(command, &hub::home().join("push.log"), true).map_err(|e| format!("The PC could not start what sends the notices: {e}"))?;
            self.phone.sender = Some(link);
            cx.spawn(async move |this, cx| {
                while events.next().await.is_some() {}
                let _ = this.update(cx, |this, _| this.phone.sender = None);
            })
            .detach();
        }
        self.phone.sender.as_ref().ok_or_else(String::new)
    }

    pub(super) fn notify_from_phone(&mut self, phone: &str, what: &str, with: &Value, back: Back, window: &mut Window, cx: &mut Context<Self>) {
        let text = |key: &str| with[key].as_str().unwrap_or_default().to_string();
        let bell = self.bell(phone);
        match what {
            "look" => {
                let open = with["open"] == true;
                let (wants, by) = bell.as_ref().map_or((Notices::Off, ""), |b| (b.wants, service(&b.to).unwrap_or_default()));
                if wants == Notices::Off && !open {
                    return back.give(Ok(json!({ "wants": wants })));
                }
                let (to, trouble) = (text("to"), self.phone.unsent.get(phone).cloned().unwrap_or_default());
                let asked = self.sender(cx).map(|link| link.call(json!({ "op": "key" })).1);
                cx.spawn(async move |this, cx| {
                    let key = match asked {
                        Ok(asked) => asked.await.map_err(|_| "What sends the notices ended. Details are in push.log on the PC.".to_string()).and_then(|a| a["key"].as_str().map(Into::into).ok_or_else(|| a["error"].as_str().unwrap_or_default().to_string())),
                        Err(why) => Err(why),
                    };
                    let (key, trouble) = key.map_or_else(|why| (String::new(), why), |key: String| (key, trouble));
                    let same = !key.is_empty() && bell.is_some_and(|b| !b.to.is_empty() && b.to == to && b.key == key);
                    let _ = this.update(cx, |this, _| this.phone.key = key.clone());
                    back.give(Ok(json!({ "wants": wants, "same": same, "key": key, "by": by, "trouble": trouble })));
                })
                .detach();
            }
            "on" => {
                let Some(wants) = from_value(with["wants"].clone()).ok().filter(|w| *w != Notices::Off) else { return back.no(UNKNOWN) };
                let (to, p256dh, auth, key) = (text("to"), text("p256dh"), text("auth"), self.phone.key.clone());
                if service(&to).is_none() || !letters(&p256dh, 87) || !letters(&auth, 22) {
                    return back.no("Luma does not know the service this browser gets its notices from. Safari, Chrome, Edge and Firefox work.");
                }
                let Some(home) = self.phone.road.address().filter(|_| !key.is_empty()) else { return back.no("The PC is not ready for this yet. Try again in a moment.") };
                self.keep_bell(phone, Some(Bell { wants, to, p256dh, auth, key, home }), window, cx);
                back.done(Ok(()));
            }
            "off" => {
                self.keep_bell(phone, None, window, cx);
                back.done(Ok(()));
            }
            "test" => {
                let Some(bell) = bell.filter(|b| !b.to.is_empty()) else { return back.no("Choose first when this phone should be told.") };
                let (phone, waiting) = (phone.to_string(), self.to_decide());
                let asked = self.send_push(&bell, &words("Luma", "This is what a notice looks like.", "test", &bell.home, waiting), "test", KEPT, cx);
                cx.spawn_in(window, async move |this, cx| {
                    let answer = match asked {
                        Ok(asked) => sent(asked.await.ok().as_ref(), service(&bell.to).unwrap_or_default()),
                        Err(why) => Sent::No(why),
                    };
                    let answer = this.update_in(cx, |this, window, cx| this.note_sent(&phone, bell, answer, window, cx));
                    back.done(match answer {
                        Ok(Sent::Good) => Ok(()),
                        Ok(Sent::Later(why) | Sent::Unsure(why) | Sent::No(why)) => Err(why),
                        Ok(Sent::Gone) => Err("This phone no longer takes them. Choose again when it should be told.".into()),
                        Err(_) => Err("Luma is closing.".into()),
                    });
                })
                .detach();
            }
            _ => back.no(UNKNOWN),
        }
    }

    /// What the window's Settings say about one phone.
    pub(super) fn bell_line(&self, phone: &gate::Phone) -> Option<(&'static str, Option<String>)> {
        let bell = phone.bell.as_ref()?;
        let line = match bell.wants {
            _ if bell.to.is_empty() => "Its notices stopped. They start again when Luma is opened on it.",
            Notices::Off => return None,
            Notices::Asks => "Gets a notice when it is needed",
            Notices::All => "Gets every notice",
        };
        Some((line, self.phone.unsent.get(&phone.id).cloned()))
    }

    /// How many questions wait there now: those of a chat, of all agents of a swarm, or on the page "Needs you" those of
    /// chats that stand in no list. On the page of lists, the lists that wait.
    fn asks_at(&self, at: &str) -> usize {
        let there = |c: &&Chat| match at.split_once('/') {
            Some(("team", id)) => place(&c.known.swarm).is_some_and(|(squad, _)| squad == id),
            Some((_, id)) => c.known.id == id,
            None => at == "work" && c.known.hidden,
        };
        let waits = at.strip_prefix("team/").and_then(|id| self.board.find(id)).is_some_and(needs_you);
        let lists = if at == "many" { self.many_asking() } else { 0 };
        self.chats.iter().filter(there).map(|c| c.asks().len()).sum::<usize>() + usize::from(waits) + usize::from(at.strip_prefix("chat/").is_some_and(|id| self.ahead_waits(id))) + lists
    }
}

#[cfg(test)]
mod tests {
    use super::{Bell, KEPT, SAID, Sent, TRIES, letters, next_push, once_more, said, sent, service, words};
    use crate::notice::Notices;
    use crate::phone::gate::Phone;
    use serde_json::{from_value, json, to_value};

    #[test]
    fn only_the_makers_of_browsers_get_anything() {
        let good = [("https://web.push.apple.com/QOPd", "Apple"), ("https://fcm.googleapis.com/fcm/send/a:b-c_d", "Google"), ("https://updates.push.services.mozilla.com/wpush/v2/x", "Mozilla"), ("https://wns2-par02p.notify.windows.com/w/?token=x", "Microsoft")];
        for (to, by) in good {
            assert_eq!(service(to), Some(by), "{to}");
        }
        for to in [
            "", "https://", "https://web.push.apple.com", "https://web.push.apple.com/", "http://web.push.apple.com/a", "https://web.push.apple.com:8443/a", "https://web.push.apple.com.evil.example/a", "https://xpush.apple.com/a", "https://evil.example/web.push.apple.com/a",
            "https://a@web.push.apple.com/a", "https://fcm.googleapis.com@127.0.0.1/a", "https://10.1.2.3/a", "https://localhost/a", "https://[::1]/a", "https://WEB.push.apple.com/a", "https://web.push.apple.com/a b", "https://web.push.apple.com/a\r\nX: y", "https:\\\\web.push.apple.com/a", "https://web.push.apple.com?a/b", "file:///c:/a",
        ] {
            assert_eq!(service(to), None, "{to}");
        }
        assert_eq!(service(&format!("https://web.push.apple.com/{}", "a".repeat(1024))), None);
        assert!(letters("BTBZMqHH6r4Tts7J_aSIgg", 22) && !letters("BTBZMqHH6r4Tts7J+aSIgg", 22) && !letters("BTBZ", 22));
    }

    #[test]
    fn a_notice_says_which_chat_and_no_more() {
        let notice = words("Fix the login", "It needs your answer.", "chat/1a-2b", "https://desk.cat-dog.ts.net", 2);
        assert_eq!(notice, json!({ "web_push": 8030, "mutable": true, "app_badge": 2, "notification": { "title": "Fix the login", "body": "It needs your answer.", "navigate": "https://desk.cat-dog.ts.net/?open=chat/1a-2b", "tag": "chat/1a-2b", "app_badge": 2 } }));
        // The longest title and words, in letters of four bytes, still fit in one message.
        assert!(words(&"\u{1F600}".repeat(80), &said(&"\u{1F600}".repeat(SAID * 2)), &format!("chat/{}", "a".repeat(36)), &format!("https://{}.ts.net:10000", "a".repeat(240)), 1000).to_string().len() < 3993);
    }

    #[test]
    fn a_notice_takes_the_words_of_whoever_rings() {
        assert_eq!(said("Checked: 1 met, 2 missing."), "Checked: 1 met, 2 missing.");
        assert_eq!(said(&"a".repeat(SAID)), "a".repeat(SAID));
        assert_eq!(said(&format!("{} b", "a".repeat(SAID - 1))), format!("{}…", "a".repeat(SAID - 1)));
        assert_eq!(said(&format!("{} is gone.", crate::hub::user().display())), "~ is gone.");
    }

    #[test]
    fn what_the_service_says_decides() {
        let said = |status: u64, why: &str| sent(Some(&json!({ "ok": true, "status": status, "why": why })), "Apple");
        assert_eq!([said(201, ""), said(404, ""), said(410, "Unregistered"), said(400, "BadWebPushToken"), said(403, "VapidPkHashMismatch")], [Sent::Good, Sent::Gone, Sent::Gone, Sent::Gone, Sent::Gone]);
        assert!(matches!([said(429, ""), said(503, "")], [Sent::Later(_), Sent::Later(_)]));
        assert!(matches!([said(403, "BadJwtToken"), said(413, ""), said(302, "")], [Sent::No(_), Sent::No(_), Sent::No(_)]));
        assert!(matches!(sent(Some(&json!({ "ok": false, "error": "x", "code": "ENOTFOUND" })), "Apple"), Sent::Later(why) if why.contains("internet")));
        assert_eq!(sent(Some(&json!({ "ok": false, "error": "x", "code": "" })), "Apple"), Sent::No("x".into()));
        // The service may have it: all of it went out before the line broke, or it failed over it.
        assert!(matches!(sent(Some(&json!({ "ok": false, "error": "x", "code": "ETIMEDOUT", "given": true })), "Apple"), Sent::Unsure(_)));
        assert!(matches!([said(500, ""), said(502, ""), said(504, ""), sent(None, "Apple")], [Sent::Unsure(_), Sent::Unsure(_), Sent::Unsure(_), Sent::Unsure(_)]));
    }

    #[test]
    fn a_notice_is_tried_for_as_long_as_anybody_wants_it() {
        assert_eq!([0, 1, 2, 3, 4, 20].map(|tries| next_push(tries, 200)), [0, 5, 30, 120, 120, 120].map(Some));
        // A service that is down for hours is not asked every two minutes.
        assert_eq!([next_push(30, 3599), next_push(30, 3600)], [Some(120), Some(600)]);
        assert_eq!([next_push(99, KEPT - 601), next_push(99, KEPT - 600), next_push(0, KEPT)], [Some(600), None, None]);
    }

    #[test]
    fn a_notice_that_may_have_come_is_sent_only_a_few_times() {
        let tries = |how: fn(String) -> Sent| {
            let mut unsure = 0;
            (0..50).take_while(|_| once_more(&how(String::new()), &mut unsure)).count() + 1
        };
        assert_eq!((tries(Sent::Unsure), tries(Sent::Later), tries(Sent::No)), (TRIES.len(), 51, 1));
        // Nothing got through before that, so those tries do not count.
        let mut unsure = 0;
        assert!((0..9).all(|_| once_more(&Sent::Later(String::new()), &mut unsure)) && once_more(&Sent::Unsure(String::new()), &mut unsure));
        assert!(!once_more(&Sent::Good, &mut unsure) && !once_more(&Sent::Gone, &mut unsure));
    }

    #[test]
    fn phones_from_before_are_still_known() {
        let old: Phone = from_value(json!({ "id": "a", "name": "iPhone", "key": "k", "seen": 5 })).unwrap();
        assert_eq!((old.seen, &old.bell), (5, &None));
        let new = Phone { bell: Some(Bell { wants: Notices::Asks, to: "https://web.push.apple.com/a".into(), ..Default::default() }), ..old };
        assert_eq!(from_value::<Phone>(to_value(&new).unwrap()).unwrap(), new);
    }
}
