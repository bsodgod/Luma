//! The way from the phone to this window: the person's own Tailscale network. Only `tailscale serve`, which stays
//! inside it. `tailscale funnel` would open the door to everybody.
//!
//! It runs beside this window for as long as phones may come in. Tailscale forgets the address the moment it ends, and it
//! ends with this window, however that ends. So the address never leads to a port that another program may have by then.

use crate::link::{CREATE_NO_WINDOW, Job};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::io::Read as _;
use std::os::windows::process::CommandExt as _;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// The ports Tailscale's own guides use for this, the plain address first.
const PORTS: [u16; 3] = [443, 8443, 10000];

/// An address in Tailscale: its port there, and the one it leads to here.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Route {
    pub outside: u16,
    pub here: u16,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Road {
    #[default]
    Looking,
    Missing,
    Silent,
    SignedOut,
    Off,
    /// The network's owner has to let this PC in.
    Unapproved,
    NoCertificates,
    /// `serve` is not allowed in this network yet; Tailscale may say where to allow it.
    NotAllowed(Option<String>),
    /// Others use all the ports.
    Full,
    Failed(String),
    Open { name: String, port: u16 },
}

impl Road {
    pub fn address(&self) -> Option<String> {
        match self {
            Road::Open { name, port: 443 } => Some(format!("https://{name}")),
            Road::Open { name, port } => Some(format!("https://{name}:{port}")),
            _ => None,
        }
    }

    /// How it is, and the page that helps: its button and its address.
    pub fn about(&self) -> (String, Option<(&'static str, String)>) {
        let names = || Some(("Open that page", "https://login.tailscale.com/admin/dns".to_string()));
        match self {
            Road::Looking => ("Looking for Tailscale…".into(), None),
            Road::Missing => ("Tailscale is not on this PC. It is the private network between your phone and your PC. Install it on both and sign in with the same account.".into(), Some(("Get Tailscale", "https://tailscale.com/download".into()))),
            Road::Silent => ("Tailscale is on this PC but does not answer. Start it from the Start menu.".into(), None),
            Road::SignedOut => ("Tailscale is not signed in on this PC. Open it from the Start menu and sign in.".into(), None),
            Road::Off => ("Tailscale is switched off on this PC. Connect it from its icon next to the clock.".into(), None),
            Road::Unapproved => ("Your Tailscale network has to approve this PC first. Its owner does that on Tailscale's admin page.".into(), None),
            Road::NoCertificates => ("Certificates are not switched on in your Tailscale network. On its DNS page, switch on MagicDNS and HTTPS Certificates.".into(), names()),
            Road::NotAllowed(url) => ("Your Tailscale network does not allow this yet. Tailscale has a page where you can allow it.".into(), url.clone().map(|url| ("Open that page", url)).or_else(names)),
            Road::Full => ("Other programs already use all three addresses Luma could take in Tailscale (ports 443, 8443 and 10000). Free one of them.".into(), None),
            Road::Failed(why) => (format!("Tailscale refused: {why}"), None),
            Road::Open { .. } => ("On. Only devices in your Tailscale network can reach it, and only phones you let in can use it.".into(), None),
        }
    }
}

/// Tailscale's program. A folder named without a drive could be anybody's.
fn program() -> Option<PathBuf> {
    let own = std::env::var_os("ProgramFiles").map(|p| PathBuf::from(p).join("Tailscale"));
    let path = std::env::var_os("PATH").unwrap_or_default();
    own.into_iter().chain(std::env::split_paths(&path)).filter(|p| p.is_absolute()).map(|p| p.join("tailscale.exe")).find(|p| p.is_file())
}

fn command(args: &[&str]) -> Option<Command> {
    let program = program()?;
    let mut command = Command::new(&program);
    command.args(args).current_dir(program.parent()?).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).creation_flags(CREATE_NO_WINDOW);
    Some(command)
}

/// Runs it, and gives what it said and whether it went well. There is an end to it.
fn run(args: &[&str]) -> Option<(bool, String)> {
    let mut child = command(args)?.spawn().ok()?;
    let read = |pipe: Option<Box<dyn std::io::Read + Send>>| {
        std::thread::spawn(move || {
            let mut text = vec![];
            let _ = pipe.map(|pipe| pipe.take(4 << 20).read_to_end(&mut text));
            String::from_utf8_lossy(&text).into_owned()
        })
    };
    let (out, err) = (read(child.stdout.take().map(|p| Box::new(p) as _)), read(child.stderr.take().map(|p| Box::new(p) as _)));
    let end = Instant::now() + Duration::from_secs(8);
    let good = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status.success(),
            Ok(None) if Instant::now() < end => std::thread::sleep(Duration::from_millis(25)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                break false;
            }
        }
    };
    let (out, err) = (out.join().unwrap_or_default(), err.join().unwrap_or_default());
    Some((good, if good { out } else { format!("{out}\n{err}") }))
}

/// The name of this PC in the network, or what is missing.
fn name(status: &Value) -> Result<String, Road> {
    match status["BackendState"].as_str() {
        Some("Running") => {}
        Some("NeedsLogin" | "NoState") => return Err(Road::SignedOut),
        Some("NeedsMachineAuth") => return Err(Road::Unapproved),
        Some("Stopped") => return Err(Road::Off),
        Some("Starting") => return Err(Road::Looking),
        _ => return Err(Road::Silent),
    }
    let own = &status["Self"];
    let name = own["DNSName"].as_str().unwrap_or_default().trim_end_matches('.').to_ascii_lowercase();
    let good = name.contains('.') && name.len() <= 253 && name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.'));
    let listed = |list: &Value, what: &str| list.as_array().is_some_and(|all| all.iter().any(|x| x == what));
    let certificates = own["CapMap"].get("https").is_some() || listed(&own["Capabilities"], "https") || listed(&status["CertDomains"], &name);
    if good && certificates { Ok(name) } else { Err(Road::NoCertificates) }
}

/// What Tailscale keeps under a port by itself: ours from an older Luma, somebody else's, or nothing.
#[derive(Debug, PartialEq)]
enum Held {
    Free,
    Ours(Route),
    /// Ours, but no longer only ours or no longer private.
    Spoiled(Route),
    Theirs,
}

/// `mine` are the routes an older Luma put in.
fn held(serve: &Value, name: &str, port: u16, mine: &[Route]) -> Held {
    let ends = |key: &str| key.rsplit(':').next() == Some(port.to_string().as_str());
    let has = |list: &Value| list.as_object().is_some_and(|all| all.keys().any(|key| ends(key)));
    let uses = |serve: &Value| has(&serve["TCP"]) || has(&serve["Web"]) || has(&serve["AllowFunnel"]);
    let handlers = &serve["Web"][format!("{name}:{port}")]["Handlers"];
    let target = handlers["/"]["Proxy"].as_str().unwrap_or_default().trim_end_matches('/');
    let ours = mine.iter().find(|r| r.outside == port && target == format!("http://127.0.0.1:{}", r.here));
    let others = serve["Foreground"].as_object().is_some_and(|all| all.values().any(uses));
    let public = serve["AllowFunnel"].as_object().is_some_and(|all| all.iter().any(|(key, on)| ends(key) && on != false));
    match ours {
        // What shares an address also shares what the phone shows there.
        Some(r) if public || others || handlers.as_object().is_some_and(|h| h.len() > 1) => Held::Spoiled(*r),
        Some(r) => Held::Ours(*r),
        None if uses(serve) || others => Held::Theirs,
        None => Held::Free,
    }
}

/// Whether an address leads here and nowhere else, and only from inside the network.
fn leads(serve: &Value, name: &str, route: Route) -> bool {
    let (port, place) = (route.outside.to_string(), format!("{name}:{}", route.outside));
    let ends = |key: &String| key.rsplit(':').next() == Some(port.as_str());
    let has = |serve: &Value| ["TCP", "Web", "AllowFunnel"].iter().any(|k| serve[*k].as_object().is_some_and(|all| all.keys().any(ends)));
    let Some(running) = serve["Foreground"].as_object() else { return false };
    let mut with = running.values().filter(|one| has(one));
    let (Some(one), None) = (with.next(), with.next()) else { return false };
    let handlers = one["Web"][&place]["Handlers"].as_object();
    let here = handlers.is_some_and(|h| h.len() == 1 && h.get("/").is_some_and(|to| to["Proxy"].as_str().map(|p| p.trim_end_matches('/')) == Some(format!("http://127.0.0.1:{}", route.here).as_str())));
    here && !has(serve) && one["AllowFunnel"].as_object().is_none_or(|all| !all.keys().any(ends))
}

fn status() -> Result<(String, Value), Road> {
    if program().is_none() {
        return Err(Road::Missing);
    }
    // The other devices are none of our business.
    let (_, said) = run(&["status", "--json", "--peers=false"]).ok_or(Road::Silent)?;
    let name = name(&serde_json::from_str(&said).map_err(|_| Road::Silent)?)?;
    let (good, said) = run(&["serve", "status", "--json"]).ok_or(Road::Silent)?;
    match serde_json::from_str(&said) {
        Ok(serve) if good => Ok((name, serve)),
        _ => Err(Road::Failed(first(&said))),
    }
}

fn first(said: &str) -> String {
    said.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("it gave no reason").chars().take(200).collect()
}

/// The page Tailscale names when something has to be allowed first.
fn page(said: &str) -> Option<String> {
    said.split_whitespace().find(|w| w.starts_with("https://login.tailscale.com/") && w.bytes().all(|b| b.is_ascii_graphic())).map(Into::into)
}

/// Tailscale at work for an address. Dropping it ends that.
struct Led {
    route: Route,
    child: Child,
    /// Ends it when this window is gone without a word.
    _job: Job,
    said: Arc<Mutex<String>>,
}

impl Led {
    fn start(route: Route) -> Option<std::io::Result<Self>> {
        let mut command = command(&["serve", &format!("--https={}", route.outside), "--set-path=/", &format!("http://127.0.0.1:{}", route.here)])?;
        Some((|| {
            let mut child = command.spawn()?;
            let job = Job::around(&child).inspect_err(|_| drop(child.kill()))?;
            let said = Arc::new(Mutex::new(String::new()));
            // It waits for ever when something has to be allowed first, so its words are read as they come.
            let read = |mut pipe: Box<dyn std::io::Read + Send>| {
                let said = said.clone();
                std::thread::spawn(move || {
                    let mut part = [0; 1024];
                    while let Ok(n) = pipe.read(&mut part) && n > 0 {
                        let mut said = said.lock().unwrap();
                        if said.len() < 1 << 16 {
                            *said += &String::from_utf8_lossy(&part[..n]);
                        }
                    }
                })
            };
            child.stdout.take().map(|p| read(Box::new(p)));
            child.stderr.take().map(|p| read(Box::new(p)));
            Ok(Self { route, child, _job: job, said })
        })())
    }

    fn lives(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }
}

impl Drop for Led {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// One at a time: a new address must not overtake the end of the old one.
static TURN: Mutex<Option<Led>> = Mutex::new(None);

/// Whether the address ended by itself, as when Tailscale was updated.
pub fn lost() -> bool {
    TURN.try_lock().is_ok_and(|mut turn| turn.as_mut().is_some_and(|led| !led.lives()))
}

/// Ends the address, and waits until Tailscale knows. Says whether it does.
fn end(led: Led) -> bool {
    let route = led.route;
    drop(led);
    (0..10).any(|i| {
        std::thread::sleep(Duration::from_millis(if i == 0 { 0 } else { 100 }));
        // With Tailscale off or gone, nothing leads anywhere.
        !status().is_ok_and(|(name, serve)| leads(&serve, &name, route))
    })
}

fn take(route: Route) -> bool {
    // With the path, so that Tailscale touches nothing else on that port.
    run(&["serve", &format!("--https={}", route.outside), "--set-path=/", "off"]).is_some_and(|(good, _)| good)
}

/// The routes an older Luma wrote down, and those it put in just before it ended.
fn all(mut mine: Vec<Route>, here: u16) -> Vec<Route> {
    PORTS.map(|outside| Route { outside, here }).into_iter().for_each(|r| if !mine.contains(&r) { mine.push(r) });
    mine
}

/// Takes out what an older Luma left, and gives back what could not be.
fn clear(mine: Vec<Route>, here: u16, name: &str, serve: &Value) -> Vec<Route> {
    all(mine, here).into_iter().filter(|r| !matches!(held(serve, name, r.outside, &[*r]), Held::Free | Held::Theirs) && !take(*r)).collect()
}

/// Ends the address, now that nobody is at the port `here`. Gives back what still leads there.
pub fn close(mine: Vec<Route>, here: u16) -> Vec<Route> {
    let mut turn = TURN.lock().unwrap();
    // The one that runs may already belong to a newer door.
    let stays = turn.take_if(|led| led.route.here == here).and_then(|led| { let route = led.route; (!end(led)).then_some(route) });
    let Ok((name, serve)) = status() else { return mine };
    clear(mine, here, &name, &serve).into_iter().chain(stays).collect()
}

/// Makes sure that the phone can reach the port `here`, by the port it knows from last time if that is free. `open` says
/// whether the door still is. Gives how it is, and what an older Luma left that could not be taken out.
pub fn lead(here: u16, mine: Vec<Route>, last: u16, open: impl Fn() -> bool) -> (Road, Vec<Route>) {
    let mut turn = TURN.lock().unwrap();
    let (name, serve) = match status() {
        Ok(known) => known,
        Err(road) => {
            // An address that ended is not lost again and again.
            drop(turn.take_if(|led| !led.lives()));
            return (road, mine);
        }
    };
    let left = clear(mine, here, &name, &serve);
    if let Some(mut led) = turn.take() {
        if led.route.here == here && led.lives() && leads(&serve, &name, led.route) {
            let port = led.route.outside;
            *turn = Some(led);
            return (Road::Open { name, port }, left);
        }
        end(led);
    }
    let free = |port: u16| status().is_ok_and(|(name, serve)| held(&serve, &name, port, &[]) == Held::Free);
    // The phone knows the old address, so what may only be on its way out gets a moment.
    let known = PORTS.contains(&last).then_some(last).filter(|port| (0..20).any(|i| { std::thread::sleep(Duration::from_millis(if i == 0 { 0 } else { 150 })); free(*port) }));
    let Some(port) = known.or_else(|| PORTS.into_iter().find(|p| free(*p))) else { return (Road::Full, left) };
    if !open() {
        return (Road::Looking, left);
    }
    let route = Route { outside: port, here };
    let mut led = match Led::start(route) {
        Some(Ok(led)) => led,
        Some(Err(error)) => return (Road::Failed(error.to_string()), left),
        None => return (Road::Missing, left),
    };
    let end = Instant::now() + Duration::from_secs(8);
    let said = loop {
        // What counts is what is there now, not what it said.
        if status().is_ok_and(|(name, serve)| leads(&serve, &name, route)) {
            *turn = Some(led);
            return (Road::Open { name, port }, left);
        }
        let ended = !led.lives();
        let said = led.said.lock().unwrap().clone();
        if ended || page(&said).is_some() || Instant::now() >= end {
            break said;
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    let road = if page(&said).is_some() || said.contains("not enabled") { Road::NotAllowed(page(&said)) } else { Road::Failed(first(&said)) };
    (road, left)
}

#[cfg(test)]
mod tests {
    use super::{Held, Road, Route, held, leads, name, page};
    use serde_json::{Value, json};

    const PC: &str = "desk.cat-dog.ts.net";

    fn status(state: &str, own: Value) -> Value {
        json!({ "Version": "1.90.0", "TUN": true, "BackendState": state, "Self": own, "MagicDNSSuffix": "cat-dog.ts.net" })
    }

    fn web(port: u16, handlers: Value) -> Value {
        json!({ "TCP": { port.to_string(): { "HTTPS": true } }, "Web": { format!("{PC}:{port}"): { "Handlers": handlers } } })
    }

    #[test]
    fn says_what_is_missing() {
        let own = json!({ "DNSName": "Desk.cat-dog.ts.net.", "CapMap": { "https": null, "funnel": null } });
        assert_eq!(name(&status("Running", own.clone())), Ok(PC.into()));
        assert_eq!(name(&json!({ "BackendState": "Running", "Self": { "DNSName": "desk.cat-dog.ts.net." }, "CertDomains": [PC] })), Ok(PC.into()));
        assert_eq!(name(&status("Running", json!({ "DNSName": "desk.cat-dog.ts.net.", "CapMap": { "funnel": null } }))), Err(Road::NoCertificates));
        assert_eq!(name(&status("Running", json!({ "DNSName": "", "CapMap": { "https": null } }))), Err(Road::NoCertificates));
        assert_eq!(name(&status("Running", json!({ "DNSName": "a.b/#@x.", "CapMap": { "https": null } }))), Err(Road::NoCertificates));
        for (state, road) in [("NeedsLogin", Road::SignedOut), ("NeedsMachineAuth", Road::Unapproved), ("Stopped", Road::Off), ("Starting", Road::Looking), ("?", Road::Silent)] {
            assert_eq!(name(&status(state, own.clone())), Err(road));
        }
        assert_eq!(name(&Value::Null), Err(Road::Silent));
    }

    #[test]
    fn only_takes_a_port_that_nobody_uses() {
        let mine = [Route { outside: 443, here: 5000 }];
        let look = |serve: &Value, port: u16| held(serve, PC, port, &mine);
        assert_eq!([look(&json!({}), 443), look(&Value::Null, 443)], [Held::Free, Held::Free]);
        let ours = web(443, json!({ "/": { "Proxy": "http://127.0.0.1:5000" } }));
        assert_eq!([look(&ours, 443), look(&ours, 8443)], [Held::Ours(mine[0]), Held::Free]);
        // The same place on another port, or another program's place, is not ours.
        assert_eq!(look(&web(8443, json!({ "/": { "Proxy": "http://127.0.0.1:5000" } })), 8443), Held::Theirs);
        for theirs in [web(443, json!({ "/": { "Proxy": "http://127.0.0.1:3000" } })), web(443, json!({ "/notes": { "Path": "C:\\notes" } })), json!({ "TCP": { "443": { "TCPForward": "127.0.0.1:22" } } }), json!({ "AllowFunnel": { "desk.cat-dog.ts.net:443": true } }), json!({ "Foreground": { "abc": web(443, json!({ "/": { "Proxy": "http://127.0.0.1:3000" } })) } })] {
            assert_eq!(look(&theirs, 443), Held::Theirs, "{theirs}");
        }
    }

    #[test]
    fn a_route_that_became_public_or_shared_is_not_used() {
        let mine = [Route { outside: 443, here: 5000 }];
        let shared = web(443, json!({ "/": { "Proxy": "http://127.0.0.1:5000" }, "/x": { "Text": "hi" } }));
        let mut public = web(443, json!({ "/": { "Proxy": "http://127.0.0.1:5000" } }));
        public["AllowFunnel"] = json!({ "desk.cat-dog.ts.net:443": true });
        assert_eq!([held(&shared, PC, 443, &mine), held(&public, PC, 443, &mine)], [Held::Spoiled(mine[0]), Held::Spoiled(mine[0])]);
    }

    #[test]
    fn an_address_leads_here_and_nowhere_else() {
        let (route, own) = (Route { outside: 443, here: 5000 }, json!({ "/": { "Proxy": "http://127.0.0.1:5000" } }));
        let running = |one: Value| json!({ "Foreground": { "abc": one } });
        assert!(leads(&running(web(443, own.clone())), PC, route));
        // Next to what is on another port.
        let mut beside = running(web(443, own.clone()));
        beside["Foreground"]["def"] = web(8443, json!({ "/": { "Proxy": "http://127.0.0.1:3000" } }));
        assert!(leads(&beside, PC, route) && !leads(&beside, PC, Route { outside: 8443, here: 5000 }));
        let mut public = web(443, own.clone());
        public["AllowFunnel"] = json!({ "desk.cat-dog.ts.net:443": true });
        let mut both = running(web(443, own.clone()));
        both["AllowFunnel"] = json!({ "desk.cat-dog.ts.net:443": true });
        let mut twice = running(web(443, own.clone()));
        twice["Foreground"]["def"] = web(443, own.clone());
        let more = json!({ "/": { "Proxy": "http://127.0.0.1:5000" }, "/x": { "Text": "hi" } });
        for odd in [json!({}), web(443, own.clone()), running(web(443, more)), running(web(443, json!({ "/": { "Proxy": "http://127.0.0.1:50001" } }))), running(public), both, twice] {
            assert!(!leads(&odd, PC, route), "{odd}");
        }
        assert!(!leads(&running(web(443, own)), "other.cat-dog.ts.net", route));
    }

    #[test]
    fn shows_only_tailscales_own_page() {
        let said = "\nServe is not enabled on your tailnet.\nTo enable, visit:\n\n         https://login.tailscale.com/f/serve?node=n1\n";
        assert_eq!(page(said).as_deref(), Some("https://login.tailscale.com/f/serve?node=n1"));
        assert_eq!(page("visit https://login.tailscale.com.evil.example/f"), None);
        assert_eq!(Road::Open { name: PC.into(), port: 443 }.address().unwrap(), format!("https://{PC}"));
        assert_eq!(Road::Open { name: PC.into(), port: 8443 }.address().unwrap(), format!("https://{PC}:8443"));
    }
}
