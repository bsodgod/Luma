//! Signing in to the server of a plugin. Luma signs up with the service under its own name; where that is refused there is no
//! sign-in. The rest is done by an OMP of its own, which opens the browser and keeps what comes of it.

use super::super::plugin::called;
use super::{Busy, Held, Last, ask, plain_line, rules};
use crate::Luma;
use crate::hub;
use crate::link::Link;
use crate::market::Ask;
use crate::omp::{self, Mode};
use crate::saved::Known;
use futures::StreamExt as _;
use gpui_kit::*;
use serde_json::{Value, json};
use std::rc::Rc;
use std::time::Duration;

/// The chat that signs in, by who started it. It gets the servers of plugins although it is bare.
pub const SIGNS: &str = "signin";
/// OMP itself stops waiting after five minutes.
const LONGEST: Duration = Duration::from_secs(320);

#[derive(Debug, PartialEq)]
enum Heard {
    /// The page that OMP opened.
    Page(String),
    Done,
    /// It did not work, and why.
    No(&'static str),
}

/// What OMP says while it signs in. It has no other sign for it than its words.
fn hear(frame: &Value) -> Option<Heard> {
    let text = frame["text"].as_str().filter(|_| frame["type"] == "command_output")?;
    Some(match () {
        _ if text.contains("✓ Reauthorized") => Heard::Done,
        _ if text.contains("Reauthorization cancelled") => Heard::No("Nobody signed in for 5 minutes."),
        _ if text.contains("Could not discover OAuth") => Heard::No("It offers no sign-in. It may want a key."),
        _ if text.contains("timed out") || text.contains("timeout after") => Heard::No("Nobody signed in for 5 minutes."),
        _ if text.contains("Failed to reauthorize") => Heard::No("The sign-in did not work."),
        _ => Heard::Page(text.lines().map(str::trim).find(|line| line.starts_with("https://") || line.starts_with("http://"))?.into()),
    })
}

/// Whether two hosts belong together: the same last two parts.
fn akin(one: &str, other: &str) -> bool {
    let end = |host: &str| host.rsplit('.').take(2).map(String::from).collect::<Vec<_>>();
    end(one) == end(other)
}

impl Luma {
    /// An OMP that nobody writes to. Its model is never asked anything.
    fn signer(&self) -> Result<(Link, futures::channel::mpsc::UnboundedReceiver<Value>), String> {
        let model = self.model().ok_or("Sign in to a provider first. OMP does not start without a model.")?;
        let known = Known { id: uuid::Uuid::new_v4().to_string(), project: hub::home().to_string_lossy().into_owned(), mode: Mode::Ask, origin: SIGNS.into(), hidden: true, bare: true, ..Default::default() };
        let left = self.state.snapshot.left_out(model.split('/').next().unwrap_or_default(), false);
        omp::start(&known, None, &model, &left, vec![])
    }

    pub(super) fn server_sign_in(&mut self, key: &str, cx: &mut Context<Self>) {
        let Some((pack, server, _)) = self.server_there(key) else { return };
        let ask = Ask {
            title: format!("Sign in to {}?", plain_line(&server.id, 60)),
            text: format!("Luma signs up with {} under its own name. Then your browser opens a page that asks whether Luma may use your account there. Sign in only to a service you use.", rules::host(&self.held(key).url).unwrap_or_default()),
            amber: vec![],
            said: None,
            after: format!("Chats can then do there what your account can. {} brought this server along.", called(pack)),
            yes: "Open the browser",
            act: Rc::new({
                let key = key.to_string();
                move |this, window, cx| this.sign_up(&key, window, cx)
            }),
        };
        self.market_ask(ask, cx);
    }

    /// Has the service give Luma a name, or takes the one it gave before.
    fn sign_up(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        let held = self.held(key);
        let (link, answer) = match ask(json!({ "op": "join", "url": held.url, "port": held.port })) {
            Ok(asked) => asked,
            Err(why) => return self.fail(why, window, cx),
        };
        let of = key.to_string();
        let task = cx.spawn_in(window, async move |this, cx| {
            let answer = answer.await.unwrap_or_default();
            let _ = this.update_in(cx, |this, window, cx| {
                this.parts.market.servers.busy = None;
                this.signed_up(&of, &answer, window, cx);
            });
        });
        self.parts.market.servers.busy = Some(Busy { key: key.into(), page: None, _link: Some(link), _task: task });
        cx.notify();
    }

    fn signed_up(&mut self, key: &str, answer: &Value, window: &mut Window, cx: &mut Context<Self>) {
        let mut held = self.held(key);
        let port = answer["port"].as_u64().and_then(|port| u16::try_from(port).ok()).unwrap_or_default();
        let (client, page) = (answer["client"].as_str().unwrap_or_default(), answer["host"].as_str().unwrap_or_default());
        cx.notify();
        match answer["state"].as_str() {
            Some("joined") if !client.is_empty() && port > 0 => {}
            Some("busy") => return self.fail(format!("Another program uses port {}, and the browser has to come back there. Try again later.", held.port), window, cx),
            Some("closed") => {
                (held.on, held.last) = (false, Last::Closed);
                self.keep_held(key, held, window, cx);
                return;
            }
            _ => return self.fail("Its sign-in page did not answer. Try again later.".into(), window, cx),
        }
        (held.client, held.port, held.signed) = (client.into(), port, false);
        let own = rules::host(&held.url).unwrap_or_default();
        if !self.keep_held(key, held, window, cx) {
            return;
        }
        if akin(&own, page) {
            return self.sign_begin(key, window, cx);
        }
        let ask = Ask {
            title: "Go on to another address?".into(),
            text: format!("The server is at {own}."),
            amber: vec![format!("Its sign-in page belongs to {}.", plain_line(page, 200))],
            said: None,
            after: "Many services sign in at another address of theirs. Go on only if you know it.".into(),
            yes: "Open the browser",
            act: Rc::new({
                let key = key.to_string();
                move |this, window, cx| this.sign_begin(&key, window, cx)
            }),
        };
        self.market_ask(ask, cx);
    }

    /// Lets OMP open the browser, and waits for it.
    fn sign_begin(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        let held = Held { last: Last::Signing, ..self.held(key) };
        let name = held.name.clone();
        // OMP reads the list of servers when it starts, so it has to stand there before.
        if !self.keep_held(key, held, window, cx) {
            return;
        }
        let (link, mut events) = match self.signer() {
            Ok(started) => started,
            Err(why) => {
                self.sign_end(key, Err(""), window, cx);
                return self.fail(why, window, cx);
            }
        };
        let of = key.to_string();
        let task = cx.spawn_in(window, async move |this, cx| {
            let clock = cx.background_executor().timer(LONGEST);
            let waits = async {
                while let Some(frame) = events.next().await {
                    if frame["type"] == "ready" {
                        let _ = this.update(cx, |this, _| {
                            if let Some(link) = this.parts.market.servers.busy.as_ref().and_then(|b| b._link.as_ref()) {
                                link.send(&json!({ "id": "signin", "type": "prompt", "message": format!("/mcp reauth {name}") }));
                            }
                        });
                    }
                    match hear(&frame) {
                        Some(Heard::Page(page)) => drop(this.update(cx, |this, cx| {
                            if let Some(busy) = &mut this.parts.market.servers.busy {
                                busy.page.get_or_insert(page);
                            }
                            cx.notify();
                        })),
                        Some(Heard::Done) => return Ok(()),
                        Some(Heard::No(why)) => return Err(why),
                        None => {}
                    }
                }
                Err("OMP ended before you were signed in.")
            };
            let done = match futures::future::select(Box::pin(waits), Box::pin(clock)).await {
                futures::future::Either::Left((done, _)) => done,
                _ => Err("Nobody signed in for 5 minutes."),
            };
            let _ = this.update_in(cx, |this, window, cx| {
                this.parts.market.servers.busy = None;
                this.sign_end(&of, done, window, cx);
            });
        });
        self.parts.market.servers.busy = Some(Busy { key: key.into(), page: None, _link: Some(link), _task: task });
        cx.notify();
    }

    fn sign_end(&mut self, key: &str, done: Result<(), &'static str>, window: &mut Window, cx: &mut Context<Self>) {
        let mut held = self.held(key);
        if held.name.is_empty() {
            return;
        }
        (held.on, held.signed, held.last) = if done.is_ok() { (true, true, Last::On) } else { (false, false, Last::Signin) };
        if !self.keep_held(key, held, window, cx) {
            return;
        }
        match done {
            Ok(()) => self.say("Signed in. It counts in chats you start from now on.", window, cx),
            Err("") => {}
            Err(why) => self.fail(why.into(), window, cx),
        }
    }

    pub(super) fn server_sign_out(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        let held = self.held(key);
        let (url, shared) = (held.url.clone(), self.held_all().any(|(other, one)| other != key && one.signed && one.url == held.url));
        if !self.keep_held(key, Held { on: false, signed: false, last: Last::Signin, ..held }, window, cx) {
            return;
        }
        if shared {
            // OMP keeps one sign-in for each address.
            return self.say("It is off here. Another plugin uses the same sign-in, so that stays.", window, cx);
        }
        self.leave_service(&url, window, cx);
    }

    /// Has OMP forget the sign-in for an address, unless another server still uses it.
    pub(super) fn leave_service(&mut self, url: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.held_all().any(|(_, held)| held.signed && held.url == url) {
            return;
        }
        const FAILED: &str = "OMP could not be told to forget the sign-in. You can end it on the page of the service too.";
        let Ok((link, mut events)) = self.signer() else { return self.fail(FAILED.into(), window, cx) };
        let provider = format!("mcp_oauth:profile:default:{url}");
        cx.spawn_in(window, async move |this, cx| {
            let gone = async {
                while events.next().await?["type"] != "ready" {}
                let (_, found) = link.call(json!({ "type": "get_logout_accounts", "providerId": provider }));
                let found = found.await.ok().filter(|f| f["success"] == true)?;
                for account in found["data"]["accounts"].as_array()? {
                    let (_, left) = link.call(json!({ "type": "logout", "providerId": provider, "credentialId": account["credentialId"] }));
                    left.await.ok().filter(|l| l["success"] == true)?;
                }
                Some(())
            };
            let clock = cx.background_executor().timer(Duration::from_secs(40));
            let gone = matches!(futures::future::select(Box::pin(gone), Box::pin(clock)).await, futures::future::Either::Left((Some(()), _)));
            let _ = this.update_in(cx, |this, window, cx| if gone { this.say("Signed out.", window, cx) } else { this.fail(FAILED.into(), window, cx) });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::{Heard, akin, hear};
    use serde_json::json;

    #[test]
    fn what_omp_says_while_it_signs_in() {
        let said = |text: &str| hear(&json!({ "type": "command_output", "text": text }));
        assert_eq!(said("Reauthorizing \"kit-login\"… opening your browser (5 minute timeout)."), None);
        assert_eq!(said("━━━ OAuth Authorization Required ━━━\nOpening your browser to authorize. If it did not open:\nhttps://docs.example/authorize?a=1"), Some(Heard::Page("https://docs.example/authorize?a=1".into())));
        assert_eq!([said("Waiting for you to finish in the browser…"), said("Finishing sign-in…")], [None, None]);
        assert_eq!(said("✓ Reauthorized \"kit-login\" (user config). Server reconnected."), Some(Heard::Done));
        assert_eq!(said("Reauthorization cancelled for \"kit-login\"."), Some(Heard::No("Nobody signed in for 5 minutes.")));
        assert_eq!(said("Failed to reauthorize server \"plain\": Could not discover OAuth endpoints from server response."), Some(Heard::No("It offers no sign-in. It may want a key.")));
        assert_eq!(said("Failed to reauthorize server \"x\": see https://evil.example"), Some(Heard::No("The sign-in did not work.")));
        // Only OMP itself, not what a model writes.
        assert_eq!(hear(&json!({ "type": "message_update", "text": "✓ Reauthorized" })), None);
    }

    #[test]
    fn hosts_that_belong_together() {
        assert!(akin("mcp.docs.example", "auth.docs.example") && akin("docs.example", "docs.example"));
        assert!(!akin("mcp.docs.example", "docs.example.evil.net") && !akin("a.example", "b.example"));
    }
}
