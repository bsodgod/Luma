
/* The line to the PC. */

let stream = null, heard = 0, again = 0, wait = 500, missed = false;
const TAB = crypto.randomUUID();
const lost = why => { $("lost").hidden = !why; $("lost").textContent = why; };
const present = () => { if (!document.hidden) post("/api/here", { tab: TAB }, 4000).catch(() => {}); };
const connect = () => {
  clearTimeout(again); stream?.close(); stream = null;
  if (!inside) return;
  // Only our own names and ids, which need no encoding. Luma reads them as they are.
  const wants = [["tab", TAB], ["chat", chat()], ["page", heeds()], ["seen", document.hidden ? "" : "1"], ["fills", "1"]].filter(([, v]) => v).map(p => p.join("=")).join("&");
  const mine = stream = new EventSource(`/api/events?${wants}`), page = heeds();
  heard = Date.now();
  const on = (name, act) => mine.addEventListener(name, e => { if (stream !== mine) return; heard = Date.now(); wait = 500; lost(""); act(JSON.parse(e.data)); });
  let next = null;
  on("beat", () => {});
  // Going on would push out another page, which would then push out this one.
  on("full", () => { mine.close(); stream = null; lost("Luma is open in too many tabs. Come back to this one to go on here."); });
  // Something is new, and the PC wants to know whether somebody looks at this page now.
  on("there", present);
  on("list", all => { light("on"); if (stale(all.version)) return; home = { ...home, ...all }; if (missed) { missed = false; here().renew?.(); } offer(); sweep().catch(() => {}); redo(["chats", "new", "more"].includes(at.at)); if (at.at === "new" && home.loaded && !models?.length) readModels().then(all => all.length && at.at === "new" && redo()).catch(() => {}); });
  on("page", d => { live = d; last.set(page, d); redo(); });
  on("chat", now => { next = says.slice(0, now.count); head = now; });
  // The PC leaves out what the person said while that is the same.
  on("say", m => { m.me ??= next[m.i]?.me ?? ""; if (m.more) m.reply = (next[m.i]?.reply ?? "") + m.reply; next[m.i] = m; });
  on("end", () => { says = next ?? []; arrived(); if (head?.closed && (!head.gone || at.team)) openChat(); redo(); });
  mine.onerror = () => { if (stream === mine) retry(); };
};
const retry = async () => {
  missed = true;
  stream?.close(); stream = null; clearTimeout(again);
  // A stream does not say why it ended.
  const answer = await fetch("/api/me", { signal: AbortSignal.timeout(6000) }).catch(() => null);
  if (!inside || stream) return;
  if (answer?.status === 401) return outside("This phone was removed on the PC.");
  if (!answer?.ok) lost(AWAY);
  clearTimeout(again); again = setTimeout(connect, wait); wait = Math.min(wait * 2, 8000);
};
// The PC says something every 10 seconds. A phone that slept may not notice that the line is dead.
setInterval(() => { if (inside && stream && !document.hidden && Date.now() - heard > 25000) { lost(AWAY); retry(); } }, 3000);
const back = () => { if (inside && !document.hidden && (!stream || Date.now() - heard > 12000)) { wait = 500; retry(); } };
// After a sleep the list is an old one, and what is new comes with the next.
document.addEventListener("visibilitychange", () => {
  if (document.hidden) { returned = true; swept = ""; }
  else if (inside && stream && Date.now() - heard <= 12000) { present(); offer(); sweep().catch(() => {}); }
  back();
});
addEventListener("focus", back); addEventListener("online", back); addEventListener("pageshow", back);

// An iPhone lays its keyboard over the page instead of making it smaller.
const view = window.visualViewport;
if (view) {
  const fit = () => {
    const low = near(), over = innerHeight - view.height > 100 && view.scale === 1, app = document.querySelector(".app");
    app.style.height = over ? view.height + "px" : ""; app.style.top = over ? view.offsetTop + "px" : ""; app.style.bottom = over ? "auto" : "";
    document.documentElement.style.setProperty("--keys", over ? innerHeight - view.height - view.offsetTop + "px" : "0px");
    document.body.classList.toggle("typing", over);
    if (low && chat()) scroll.scrollTop = scroll.scrollHeight;
  };
  view.addEventListener("resize", fit); view.addEventListener("scroll", fit);
}

/* Coming in. */

// The code leaves the address bar before anything else happens.
const invite = decodeURIComponent(location.hash.slice(1)).replace(/[^0-9a-z-]/gi, "").slice(0, 16);
// So does what a notice wants to show.
let wanted = new URLSearchParams(location.search).get("open");
if (location.hash) history.replaceState(null, "", "/"); else if (location.search) history.replaceState(history.state, "", "/");
// The camera may open a new code on a page that is still there.
addEventListener("hashchange", () => location.reload());

const clean = () => {
  while (sheets.length) drop();
  inside = false; stream?.close(); stream = null; clearTimeout(again); clearTimeout(reopen); after = null;
  home = { chats: [], older: [], start: null, limits: [], teams: 0, wrong: "", loaded: false }; at = { at: "chats" }; live = head = paper = models = docs = null; says = []; shown = []; fresh = {}; plan = {}; project = tagOnly = looked = ""; hits = null; hunts++; spoken = { of: "", all: [] }; goal = null; twins = 0;
  WIPES.forEach(wipe => wipe());
  last.clear(); places.clear(); drafts.clear(); tries.clear(); unsaved.clear(); halfway.clear(); filled.clear(); opened_.clear(); text.value = ""; lost(""); $("jump").hidden = true;
  history.replaceState(null, "", "/"); frame();
};
/** The phone may have opened a page that it kept from before the PC got a newer Luma. Once, for the way may still be too slow. */
const stale = version => {
  const mine = document.querySelector("meta[name=luma]")?.content;
  if (!mine || !version || mine === version) return false;
  try { if (sessionStorage.getItem("anew") === version) return false; stow(true); sessionStorage.setItem("anew", version); } catch { return false; }
  location.reload(); return true;
};
/** Luma's page stays on the phone, and only that, so that it opens at once and also while the PC is off. */
const stay = () => { if ("serviceWorker" in navigator) navigator.serviceWorker.register("/sw.js", { updateViaCache: "none" }).catch(() => {}); };
const outside = why => { if (!inside && scroll.querySelector(".door")) return; clean(); knock(why); };
const sign = () => { const s = drawing("0 0 24 24", shape("path", { d: "M12 4 21 19H3z" })); for (const [k, v] of Object.entries({ class: "sign", width: 44, height: 44, "aria-hidden": "true" })) s.setAttribute(k, v); return s; };
const knock = (why, code = "", called = /iPhone/.test(navigator.userAgent) ? "iPhone" : /iPad/.test(navigator.userAgent) ? "iPad" : /Android/.test(navigator.userAgent) ? "Android phone" : "Phone") => {
  light("on");
  const box = make("div", "door"), form = make("form"), said = make("p", "bad", why || ""), come = make("button", "main", "Ask to come in");
  const field = (label, id, value) => { const l = make("label", "", label), i = make("input"); i.id = id; i.value = value; i.autocomplete = "off"; l.append(i); form.append(l); return i; };
  const secret = field("Code", "code", code), name = field("What the PC should call this phone", "called", called);
  secret.autocapitalize = "characters"; secret.spellcheck = false; secret.maxLength = 16; name.maxLength = 24;
  said.hidden = !why; said.setAttribute("role", "alert"); form.append(said, come);
  box.append(sign(), make("h2", "", "Luma on your phone"), make("p", "", code && !why ? "The PC asks you before it lets this phone in." : "On the PC, open Settings, press \u201cLet a phone in\u201d and point the camera at the square, or type its code here."), form);
  scroll.replaceChildren(box);
  form.onsubmit = async e => {
    e.preventDefault();
    come.disabled = true; said.hidden = true;
    let used = false;
    try {
      const { ticket, number } = await post("/api/pair", { code: secret.value, name: name.value });
      used = true;
      const waits = make("div", "door");
      waits.append(sign(), make("h2", "", "Say yes on the PC"), make("p", "", "Check that the PC shows this number:"), make("div", "number", number));
      scroll.replaceChildren(waits);
      for (let missed = 0; ;) {
        await new Promise(r => setTimeout(r, 1200));
        try { if ((await post("/api/wait", { ticket })).in) break; missed = 0; }
        catch (e) { if (!/did not answer/.test(e.message) || ++missed > 20) throw e; }
      }
      enter();
    } catch (e) { knock(e.message, used ? "" : secret.value, name.value); }
  };
};
const enter = () => {
  inside = true; scroll.replaceChildren(); wait = 500;
  // Sheets that were open are gone, and the place under them is shown.
  const { over = 0, ...to } = history.state?.at ? history.state : { at: "chats" };
  twins = over; history.replaceState(to, "", "/"); recall(); show(to); follow(wanted); wanted = null; stay(); lookBell(false).catch(() => {});
};

/* A phone that is short of memory throws the page away while something else is on its screen, and a notice that is touched
   loads it anew. What was being written is there again. */

const allOf = map => [() => [...map], was => was.forEach(([key, one]) => map.set(key, one))];
/** What is kept, by name: how it is now, and how it comes back. What may be long is last, or it would take the room of the others. */
const WRITTEN = {
  // Pictures are too much for this, and the PC forgets them.
  drafts: [() => [...drafts].filter(([, d]) => d.words || d.quotes.length).map(([id, { pictures, ...rest }]) => [id, rest]), was => was.forEach(([id, rest]) => Object.assign(draft(id), rest))],
  // Nobody hears any more whether one arrived. It counts as lost until the PC shows it.
  tries: [() => [...tries], was => was.forEach(([key, one]) => tries.set(key, { ...one, lost: true }))],
  fresh: [() => fresh, was => { fresh = was; }],
  // What is typed into a field for a password stays nowhere.
  filled: [() => [...filled].map(([id, one]) => [id, { ...one, given: one.given.map(g => g.secret ? null : g) }]), was => was.forEach(([id, one]) => filled.set(id, one))],
  plan: [() => plan, was => { plan = was; }],
  recipes: [() => rcpValues, was => { rcpValues = was; }],
  halfway: allOf(halfway),
  unsaved: allOf(unsaved),
};
/* A page that is opened anew has nothing of what another one kept, and the other one may be gone. So a page leaves a copy when it goes
   out of sight, and takes it away when it is seen again. A new page takes the newest. The words are then only there: the page they came
   from forgets them, for what was sent from one page must not wait in another to be sent once more. */

const COPIES = "written", DAY = 24 * 60 * 60 * 1000;
/** Those that wait, by the page they came from, for a day at most. Where another page took the words, a mark without them stays for longer. */
const copies = () => Object.fromEntries(Object.entries(JSON.parse(localStorage.getItem(COPIES)) ?? {}).filter(([, copy]) => copy.at > Date.now() - (copy.words ? DAY : 30 * DAY)));
const setCopies = all => Object.keys(all).length ? localStorage.setItem(COPIES, JSON.stringify(all)) : localStorage.removeItem(COPIES);
const leaveCopy = () => {
  const all = copies(), by = sessionStorage.getItem("by"), words = Object.fromEntries(Object.keys(WRITTEN).map(name => [name, sessionStorage.getItem(name)]));
  // Another page has them by now.
  if (all[by] && !all[by].words) return;
  delete all[by];
  if (plan.goal || ["drafts", "filled", "halfway", "unsaved"].some(name => words[name]?.length > 2)) all[by] = { at: Date.now(), words };
  setCopies(all);
};
/** What waits for this page goes into its own store. Says whether another page took what this one had left. */
const takeCopy = () => {
  const all = copies(), by = sessionStorage.getItem("by"), gone = !!all[by] && !all[by].words;
  const from = by && !gone ? "" : Object.keys(all).filter(one => all[one].words).sort((a, b) => all[b].at - all[a].at)[0], words = all[from]?.words;
  delete all[by]; if (words) all[from] = { at: Date.now() };
  setCopies(all); sessionStorage.setItem("by", by ?? TAB);
  if (gone || words) for (const name in WRITTEN) words?.[name] ? sessionStorage.setItem(name, words[name]) : sessionStorage.removeItem(name);
  return gone;
};
const stow = leaves => {
  if (!inside) return;
  if (chat() || at.at === "new") draft().words = text.value;
  // What was sent since the last time must not come back.
  try { for (const name in WRITTEN) sessionStorage.removeItem(name); } catch {}
  for (const name in WRITTEN) try { sessionStorage.setItem(name, JSON.stringify(WRITTEN[name][0]())); } catch {}
  if (leaves === true || document.hidden) try { leaveCopy(); } catch {}
};
/** The person sees this page again. */
const seen = () => {
  if (!inside || document.hidden) return;
  let gone = false;
  try { gone = takeCopy(); } catch {}
  if (gone) { inside = false; location.reload(); }
};
const recall = () => { try { takeCopy(); } catch {} for (const name in WRITTEN) try { const was = JSON.parse(sessionStorage.getItem(name)); if (was) WRITTEN[name][1](was); } catch {} };
// A page that is thrown away often hears only that it is hidden.
addEventListener("pagehide", () => stow(true)); addEventListener("pageshow", seen);
document.addEventListener("visibilitychange", () => document.hidden ? stow() : seen());
if (canRing()) navigator.serviceWorker.onmessage = e => follow(e.data?.open);
const begin = async () => {
  const answer = await fetch("/api/me", { signal: AbortSignal.timeout(6000) }).catch(() => null);
  if (answer?.ok) { bell.wants = (await answer.json().catch(() => ({}))).wants ?? "off"; return enter(); }
  if (answer?.status === 401) { clean(); return knock("", invite); }
  clearTimeout(begins); begins = setTimeout(begin, 3000);
  light("off", "Your PC is not there. It may be asleep, or Luma is closed on it.", e => { clearTimeout(begins); press(e.currentTarget, begin); });
};
let begins = 0;
begin(); opening();
