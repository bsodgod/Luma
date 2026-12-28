//! Who may come in: the code that is good once, the yes on the PC, and the phones that got one.

use super::bell::Bell;
use serde::{Deserialize, Serialize};
use std::hint::black_box;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use windows_sys::Win32::Security::Cryptography::{BCRYPT_SHA256_ALG_HANDLE, BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom, BCryptHash};

/// 32 of them, so five random bits pick one. Without 0, O, 1 and I, which look alike.
const LETTERS: &[u8; 32] = b"23456789ABCDEFGHJKLMNPQRSTUVWXYZ";
const LONG: usize = 12;
pub const FRESH: Duration = Duration::from_secs(5 * 60);
const TRIES: u32 = 5;
/// A phone that stayed away this long has to be let in again.
pub const AWAY: u64 = 30 * 24 * 60 * 60;
pub const PHONES: usize = 10;

pub type Hash = [u8; 32];

/// Nothing works without them, so a failure of Windows lets nobody in.
pub fn random<const N: usize>() -> Option<[u8; N]> {
    let mut out = [0; N];
    // SAFETY: the buffer is as long as said, and the system's own source needs no handle.
    let status = unsafe { BCryptGenRandom(std::ptr::null_mut(), out.as_mut_ptr(), N as u32, BCRYPT_USE_SYSTEM_PREFERRED_RNG) };
    (status == 0).then_some(out)
}

/// SHA-256.
pub fn hash(data: &[u8]) -> Option<Hash> {
    let mut out = [0; 32];
    // SAFETY: both buffers are as long as said. There is no secret, and the handle is one Windows always has.
    let status = unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, std::ptr::null(), 0, data.as_ptr(), data.len() as u32, out.as_mut_ptr(), 32) };
    (status == 0).then_some(out)
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Takes as long whether they differ at the start or at the end.
fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && black_box(a.iter().zip(b).fold(0, |all, (a, b)| all | (a ^ b))) == 0
}

/// Seconds since 1970.
pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// A phone that may come in.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Phone {
    pub id: String,
    pub name: String,
    /// The hash of what the phone shows each time. The thing itself is kept nowhere.
    pub key: String,
    pub seen: u64,
    /// How it is told while its page is closed, if it wants that.
    pub bell: Option<Bell>,
}

struct Code {
    hash: Hash,
    until: Instant,
    left: u32,
}

/// A phone with the right code that waits for the yes.
struct Knock {
    ticket: Hash,
    name: String,
    /// Shown on both screens, so that the person can see that it is their phone.
    number: u16,
    until: Instant,
    said: Option<bool>,
    /// After the yes: the phone's id, and what it shows from now on. The answer with it may get lost on its way, and then
    /// the phone asks again.
    given: Option<(String, String)>,
}

#[derive(Debug, PartialEq)]
pub enum Wait {
    /// Nobody waits with this ticket.
    Gone,
    Waiting,
    No,
    /// What the phone shows from now on.
    In(String),
}

#[derive(Default)]
pub struct Gate {
    code: Option<Code>,
    knock: Option<Knock>,
    pub phones: Vec<Phone>,
}

/// What a phone calls itself, as it is shown on the PC.
fn called(name: &str) -> String {
    let name: String = crate::omp::plain(name).split_whitespace().collect::<Vec<_>>().join(" ").chars().take(24).collect();
    if name.is_empty() { "A phone without a name".into() } else { name }
}

impl Gate {
    /// Knows these from before.
    pub fn knowing(phones: Vec<Phone>) -> Self {
        let mut gate = Self { phones, ..Default::default() };
        gate.forget_old(now());
        gate
    }

    /// A new code. The one before it, and whoever used that, are out.
    pub fn new_code(&mut self, at: Instant) -> Option<String> {
        self.shut();
        let code: String = random::<LONG>()?.iter().map(|b| LETTERS[usize::from(b % 32)] as char).collect();
        self.code = Some(Code { hash: hash(code.as_bytes())?, until: at + FRESH, left: TRIES });
        Some(code)
    }

    /// Forgets the code, and turns down who waits.
    pub fn shut(&mut self) {
        (self.code, self.knock) = (None, None);
    }

    /// Forgets the code only. Who used it already waits on, or fetches the yes that was given.
    pub fn drop_code(&mut self) {
        self.code = None;
    }

    pub fn has_code(&self, at: Instant) -> bool {
        self.code.as_ref().is_some_and(|c| at < c.until)
    }

    /// The right code is used up by this. Gives a ticket to wait with, and the number to compare.
    pub fn knock(&mut self, code: &str, name: &str, at: Instant) -> Option<(String, u16)> {
        let open = self.code.as_mut().filter(|c| at < c.until)?;
        let typed: String = code.chars().filter(|c| !matches!(c, '-' | ' ')).take(LONG + 1).collect::<String>().to_uppercase();
        if !same(&hash(typed.as_bytes())?, &open.hash) {
            open.left -= 1;
            if open.left == 0 {
                self.code = None;
            }
            return None;
        }
        self.code = None;
        let ticket = hex(&random::<32>()?);
        let number = 100 + u16::from_le_bytes(random()?) % 900;
        self.knock = Some(Knock { ticket: hash(ticket.as_bytes())?, name: called(name), number, until: at + FRESH, said: None, given: None });
        Some((ticket, number))
    }

    /// Who waits for a yes, and the number on their screen.
    pub fn waiting(&self, at: Instant) -> Option<(&str, u16)> {
        self.knock.as_ref().filter(|k| k.said.is_none() && at < k.until).map(|k| (k.name.as_str(), k.number))
    }

    /// The person's word about the phone with this number.
    pub fn say(&mut self, number: u16, yes: bool) {
        if let Some(knock) = self.knock.as_mut().filter(|k| k.number == number && k.said.is_none()) {
            knock.said = Some(yes);
        }
    }

    /// How it went for the one with this ticket. A yes lets one phone in, however often it asks.
    pub fn ask(&mut self, ticket: &str, at: Instant) -> Wait {
        let Some(hashed) = hash(ticket.as_bytes()) else { return Wait::Gone };
        let Some(knock) = self.knock.as_mut().filter(|k| at < k.until && same(&hashed, &k.ticket)) else { return Wait::Gone };
        match (knock.said, &knock.given) {
            (None, _) => return Wait::Waiting,
            (Some(false), _) => {
                self.knock = None;
                return Wait::No;
            }
            // It may have been put out again meanwhile.
            (_, Some((id, token))) => return if self.phones.iter().any(|p| p.id == *id) { Wait::In(token.clone()) } else { Wait::Gone },
            _ => {}
        }
        let Some((token, key, id)) = (|| {
            let token = hex(&random::<32>()?);
            let key = hex(&hash(token.as_bytes())?);
            Some((token, key, hex(&random::<8>()?)))
        })() else {
            return Wait::Gone;
        };
        knock.given = Some((id.clone(), token.clone()));
        let new = Phone { id, name: knock.name.clone(), key, seen: now(), bell: None };
        while self.phones.len() >= PHONES {
            self.phones.remove(self.oldest());
        }
        self.phones.push(new);
        Wait::In(token)
    }

    /// The one that stayed away the longest.
    fn oldest(&self) -> usize {
        self.phones.iter().enumerate().min_by_key(|(_, p)| p.seen).map_or(0, |(i, _)| i)
    }

    /// The one that goes if another phone comes in now.
    pub fn makes_room(&self) -> Option<&Phone> {
        self.phones.get(self.oldest()).filter(|_| self.phones.len() >= PHONES)
    }

    /// The phone that shows this.
    pub fn who(&mut self, token: &str, now: u64) -> Option<String> {
        self.forget_old(now);
        let key = hex(&hash(token.as_bytes())?);
        // Looks at all of them, so the time it takes says nothing.
        let found = self.phones.iter().enumerate().fold(None, |found, (i, p)| if same(key.as_bytes(), p.key.as_bytes()) { Some(i) } else { found })?;
        let phone = &mut self.phones[found];
        phone.seen = now;
        Some(phone.id.clone())
    }

    pub fn forget_old(&mut self, now: u64) {
        self.phones.retain(|p| now.saturating_sub(p.seen) < AWAY);
    }
}

#[cfg(test)]
mod tests {
    use super::{AWAY, FRESH, Gate, PHONES, TRIES, Wait, called, hash, hex, now, random, same};
    use std::time::{Duration, Instant};

    fn paired(gate: &mut Gate, name: &str) -> String {
        let at = Instant::now();
        let code = gate.new_code(at).unwrap();
        let (ticket, number) = gate.knock(&code, name, at).unwrap();
        gate.say(number, true);
        match gate.ask(&ticket, at) { Wait::In(token) => token, other => panic!("{other:?}") }
    }

    #[test]
    fn hashes_like_everybody_else() {
        assert_eq!(hex(&hash(b"abc").unwrap()), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert_eq!(hex(&hash(b"").unwrap()), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
        assert_ne!(random::<32>(), random::<32>());
        assert!(same(b"ab", b"ab") && !same(b"ab", b"aB") && !same(b"ab", b"a"));
    }

    #[test]
    fn a_code_is_good_once_and_not_for_long() {
        let (mut gate, at) = (Gate::default(), Instant::now());
        assert_eq!(gate.knock("", "x", at), None);
        let code = gate.new_code(at).unwrap();
        assert!(code.len() == 12 && !code.contains(['0', 'O', '1', 'I']));
        assert_eq!(gate.knock(&code, "x", at + FRESH), None);
        // Typed by hand it may have dashes, spaces and small letters.
        let typed = format!("{}-{} {}", &code[..4], &code[4..8], &code[8..]).to_lowercase();
        assert!(gate.knock(&typed, "x", at + FRESH - Duration::from_secs(1)).is_some());
        assert_eq!(gate.knock(&code, "x", at), None);
        let old = gate.new_code(at).unwrap();
        let new = gate.new_code(at).unwrap();
        assert!(gate.knock(&old, "x", at).is_none() && gate.knock(&new, "x", at).is_some());
    }

    #[test]
    fn five_wrong_tries_use_a_code_up() {
        let (mut gate, at) = (Gate::default(), Instant::now());
        for (wrong, works) in [(TRIES - 1, true), (TRIES, false)] {
            let code = gate.new_code(at).unwrap();
            (0..wrong).for_each(|_| assert_eq!(gate.knock("222222222222", "x", at), None));
            assert_eq!(gate.knock(&code, "x", at).is_some(), works);
        }
    }

    #[test]
    fn nobody_is_in_before_the_yes() {
        let (mut gate, at) = (Gate::default(), Instant::now());
        let code = gate.new_code(at).unwrap();
        let (ticket, number) = gate.knock(&code, " My\u{202E} phone ", at).unwrap();
        assert_eq!(gate.waiting(at), Some(("My<U+202E> phone", number)));
        assert_eq!(gate.ask(&ticket, at), Wait::Waiting);
        assert_eq!(gate.ask("guess", at), Wait::Gone);
        gate.say(number + 1, true);
        assert_eq!(gate.ask(&ticket, at), Wait::Waiting);
        gate.say(number, false);
        gate.say(number, true);
        assert_eq!(gate.ask(&ticket, at), Wait::No);
        assert_eq!(gate.ask(&ticket, at), Wait::Gone);
        assert!(gate.phones.is_empty() && gate.who(&ticket, now()).is_none());
        // Asked again too late, or after a new code was made.
        let code = gate.new_code(at).unwrap();
        let (ticket, number) = gate.knock(&code, "x", at).unwrap();
        gate.say(number, true);
        assert_eq!(gate.ask(&ticket, at + FRESH), Wait::Gone);
        gate.new_code(at);
        assert_eq!(gate.ask(&ticket, at), Wait::Gone);
    }

    #[test]
    fn a_yes_that_got_lost_on_its_way_can_be_asked_for_again() {
        let (mut gate, at) = (Gate::default(), Instant::now());
        let let_in = |gate: &mut Gate| {
            let code = gate.new_code(at).unwrap();
            let (ticket, number) = gate.knock(&code, "x", at).unwrap();
            gate.say(number, true);
            let Wait::In(token) = gate.ask(&ticket, at) else { panic!("not in") };
            (ticket, token)
        };
        let (ticket, token) = let_in(&mut gate);
        // It shows what it got already, and asks once more all the same.
        assert!(gate.who(&token, now()).is_some());
        assert_eq!(gate.ask(&ticket, at + FRESH / 2), Wait::In(token.clone()));
        assert!(gate.phones.len() == 1 && gate.waiting(at).is_none());
        assert_eq!((gate.ask("guess", at), gate.ask(&ticket, at + FRESH)), (Wait::Gone, Wait::Gone));
        // One that was put out again does not come back by it.
        gate.phones.clear();
        assert_eq!(gate.ask(&ticket, at), Wait::Gone);
        assert!(gate.phones.is_empty());
        let (ticket, _) = let_in(&mut gate);
        gate.new_code(at);
        assert_eq!(gate.ask(&ticket, at), Wait::Gone);
    }

    #[test]
    fn a_yes_outlives_the_code() {
        let (mut gate, at) = (Gate::default(), Instant::now());
        let code = gate.new_code(at).unwrap();
        gate.drop_code();
        assert!(!gate.has_code(at) && gate.knock(&code, "x", at).is_none());
        // The way to the PC is another one for a moment, while the phone waits.
        let code = gate.new_code(at).unwrap();
        let (ticket, number) = gate.knock(&code, "x", at).unwrap();
        gate.drop_code();
        assert_eq!(gate.waiting(at), Some(("x", number)));
        assert_eq!(gate.ask(&ticket, at), Wait::Waiting);
        gate.say(number, true);
        gate.drop_code();
        assert!(matches!(gate.ask(&ticket, at), Wait::In(_)));
        gate.shut();
        assert_eq!(gate.ask(&ticket, at), Wait::Gone);
    }

    #[test]
    fn it_is_known_which_phone_makes_room() {
        let mut gate = Gate::default();
        (1..PHONES).for_each(|n| drop(paired(&mut gate, &format!("Phone {n}"))));
        assert_eq!(gate.makes_room(), None);
        paired(&mut gate, "The last");
        gate.phones.iter_mut().zip([9, 8, 2, 7]).for_each(|(p, seen)| p.seen = seen);
        assert_eq!(gate.makes_room().map(|p| (p.name.as_str(), p.seen)), Some(("Phone 3", 2)));
        paired(&mut gate, "One more");
        assert!(gate.phones.len() == PHONES && gate.phones.iter().all(|p| p.name != "Phone 3") && gate.phones[PHONES - 1].name == "One more");
    }

    #[test]
    fn a_phone_is_known_by_what_it_shows_until_it_stays_away() {
        let mut gate = Gate::default();
        let (one, two) = (paired(&mut gate, "One"), paired(&mut gate, "Two"));
        // Only the hash is kept.
        assert!(gate.phones.iter().all(|p| p.key != one && p.key != two && p.key.len() == 64));
        let start = now();
        let id = gate.who(&two, start).unwrap();
        assert_eq!(id, gate.phones[1].id);
        assert_eq!(gate.who(&gate.phones[1].key.clone(), start), None);
        assert_eq!(gate.who("", start), None);
        // Each visit starts the 30 days again.
        assert!(gate.who(&two, start + AWAY - 1).is_some() && gate.who(&two, start + 2 * AWAY - 2).is_some());
        assert_eq!(gate.who(&one, start + 2 * AWAY), None);
        assert_eq!(gate.phones.len(), 1);
        gate.phones.retain(|p| p.id != id);
        assert_eq!(gate.who(&two, start), None);
    }

    #[test]
    fn there_is_an_end_to_phones_and_names() {
        let mut gate = Gate::default();
        (0..PHONES + 2).for_each(|_| drop(paired(&mut gate, "x")));
        assert_eq!(gate.phones.len(), PHONES);
        assert_eq!(called(&"n".repeat(99)).len(), 24);
        assert_eq!(called(" \n "), "A phone without a name");
    }
}
