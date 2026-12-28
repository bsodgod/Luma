"use strict";
const $ = id => document.getElementById(id);
// Everything from outside goes in as text. Nothing here ever reads HTML.
const make = (tag, kind, text) => { const e = document.createElement(tag); if (kind) e.className = kind; if (text != null) e.textContent = text; return e; };
/** Puts things into an element, and leaves out what is not there. */
const put = (e, ...inside) => { e.append(...inside.flat(4).filter(x => x != null && x !== false && x !== "")); return e; };
const fill = (e, ...inside) => { e.replaceChildren(); return put(e, ...inside); };
const h = (tag, kind, ...inside) => put(make(tag, kind), ...inside);
const paint = (e, color) => { if (/^#[0-9a-f]{6}$/.test(color)) e.style.setProperty("--maker", color); return e; };
const button = (kind, act, ...inside) => { const b = h("button", kind, ...inside); b.type = "button"; b.onclick = act; return b; };
const many = (n, one) => `${n} ${one}${n === 1 ? "" : "s"}`;

const ICONS = {
  chat: "M21 11.5a8 8 0 0 1-8 8H4l2.2-2.9A8 8 0 1 1 21 11.5z", swarm: "M12 3.5a2 2 0 1 0 0 4 2 2 0 0 0 0-4zM5 16.5a2 2 0 1 0 0 4 2 2 0 0 0 0-4zM19 16.5a2 2 0 1 0 0 4 2 2 0 0 0 0-4zM11 7.3 6 16.7M13 7.3l5 9.4M7 18.5h10",
  vault: "M16 6l4 14M12 6v14M8 8v12M4 4v16", more: "M5 12h.01M12 12h.01M19 12h.01", plus: "M12 5v14M5 12h14", search: "M11 4a7 7 0 1 0 0 14 7 7 0 0 0 0-14zM20 20l-4-4",
  back: "M15 5l-7 7 7 7", next: "M9 6l6 6-6 6", down: "M7 10l5 5 5-5", send: "M12 19V5M6 11l6-6 6 6", stop: "M7.5 7.5h9v9h-9z", photo: "M4 7.5h3.5L9.5 5h5l2 2.5H20V19H4zM12 10a3 3 0 1 0 0 6 3 3 0 0 0 0-6z",
  close: "M6 6l12 12M18 6 6 18", check: "M5 12.5l4.5 4.5L19 7.5", copy: "M9 9h11v11H9zM5 15H4V4h11v1", pin: "M12 17v5M9 4h6M10 4v7l-3 3v3h10v-3l-3-3V4", pen: "M4 20l1-4L16.5 4.5l3 3L8 19zM14 7l3 3",
  bin: "M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13M10 11v5M14 11v5", undo: "M8 5 4 9l4 4M4 9h10a5 5 0 0 1 0 10h-3", again: "M20 11a8 8 0 1 0-2.3 6.3M20 5v6h-6", gauge: "M4.2 18a9 9 0 1 1 15.6 0M12 14l4-5",
  note: "M6 3h12v18H6zM9 8h6M9 12h6M9 16h3", route: "M4 12h6l5-6h5M10 12l5 6h5M17 3l3 3-3 3M17 15l3 3-3 3", key: "M14.5 4a5.5 5.5 0 1 0 0 11 5.5 5.5 0 0 0 0-11zM10.5 13.5 4 20M7 17l2.5 2.5", plug: "M9 3v5M15 3v5M6 8h12v3a6 6 0 0 1-12 0zM12 17v4",
  chip: "M6 6h12v12H6zM9 3v3M15 3v3M9 18v3M15 18v3M3 9h3M3 15h3M18 9h3M18 15h3", gear: "M12 8.5a3.5 3.5 0 1 0 0 7 3.5 3.5 0 0 0 0-7zM12 3v2.5M12 18.5V21M3 12h2.5M18.5 12H21M5.6 5.6l1.8 1.8M16.6 16.6l1.8 1.8M5.6 18.4l1.8-1.8M16.6 7.4l1.8-1.8",
  folder: "M3 6h6l2 2.5h10V19H3z", side: "M20.5 11.5a8 8 0 0 1-8 8h-3M6 19.5H4l1-1.4M4.6 14a8 8 0 0 1 .5-6M8 4.7a8 8 0 0 1 7-.4M18.300 6.300a8 8 0 0 1 1.700 2.500", files: "M6 3h8l4 4v14H6zM14 3v4h4M9 12h6M12 9v6M9 18h6", steps: "M5 6h.01M5 12h.01M5 18h.01M10 6h10M10 12h10M10 18h10",
  phone: "M8 3h8a1.500 1.500 0 0 1 1.500 1.500v15A1.500 1.500 0 0 1 16 21H8a1.500 1.500 0 0 1-1.500-1.500v-15A1.500 1.500 0 0 1 8 3zM11 18h2",
  bolt: "M13 3 5.500 13.500h5.500L10.500 21 18.500 10H13z",
  bell: "M6 16.500V11a6 6 0 0 1 12 0v5.500l1.500 2h-15zM10 21h4",
  squeeze: "M5 4h14M5 20h14M12 7v4M9.500 9 12 11.500 14.500 9M12 17v-4M9.500 15 12 12.500 14.500 15",
};
const drawing = (box, ...inside) => { const s = document.createElementNS("http://www.w3.org/2000/svg", "svg"); s.setAttribute("viewBox", box); s.append(...inside); return s; };
const shape = (tag, of, ...inside) => { const e = document.createElementNS("http://www.w3.org/2000/svg", tag); for (const [k, v] of Object.entries(of)) e.setAttribute(k, v); e.append(...inside); return e; };
const icon = (name, size = 22) => { const s = drawing("0 0 24 24", shape("path", { d: ICONS[name] })); for (const [k, v] of Object.entries({ class: "icon i-" + name, width: size, height: size, "aria-hidden": "true" })) s.setAttribute(k, v); return s; };
/** Wisp, the face of Luma. Its paths stand in `page.html` too, which shows it before any script runs. */
const wisp = (x, y, side) => shape("svg", { class: "wisp", x, y, width: side, height: side, viewBox: "0 0 560 560" }, shape("g", { class: "in" }, shape("path", { class: "skin", d: "M383.5 140.9 C461.4 144.5 505 197.6 501.6 269.5 C497.5 358.4 420.4 423.9 318.5 419.2 C262.5 416.6 204.7 367.7 53.9 404.8 Q30.7 407.8 48.2 396.6 C116.1 357.7 171.6 327.5 206 276.8 C163.2 271.8 109.9 254.2 84.9 233.6 Q76.1 227.2 89.2 225.8 C216.3 227.6 276.6 135.9 383.5 140.9Z" }), shape("g", { class: "eyes" }, shape("path", { d: "M395.3 247.5 C391.4 267.8 376 282 360.8 279.1 C345.6 276.3 336.4 257.4 340.2 237.1 C344.1 216.7 359.5 202.6 374.7 205.4 C389.9 208.3 399.1 227.1 395.3 247.5Z M464.3 214.7 C468.8 233.8 462.9 251.5 451.1 254.3 C439.3 257.1 426 243.9 421.5 224.8 C417 205.7 422.9 188 434.7 185.2 C446.5 182.4 459.8 195.6 464.3 214.7Z" }))));
const tool = (name, label, act, kind = "") => { const b = button("tool " + kind, act, icon(name)); b.setAttribute("aria-label", label); return b; };

const AWAY = "Your PC cannot be reached. Trying again.", SILENT = "Your PC did not answer. Try again.";
const post = async (path, body, time = 35000) => {
  let answer;
  try {
    answer = await fetch(path, { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify(body), signal: AbortSignal.timeout(time) });
  } catch { throw new Error(SILENT); }
  const said = await answer.json().catch(() => undefined);
  if (answer.status === 401) { outside(said?.error); throw new Error(said?.error || ""); }
  if (!answer.ok) throw new Error(said?.error || "That did not work.");
  // It broke off on the way. Taken as it is, it would look like an answer with nothing in it.
  if (said === undefined) throw new Error(SILENT);
  // The phone may throw the page away at any time, and what the PC has now must not come back as still to be sent.
  setTimeout(stow);
  return said ?? {};
};
const act = (what, body) => post("/api/do", { do: what, ...body });

/* A word about what just happened. What went wrong stays until it is touched. */

let hush = 0;
/** With something to do, it stays too, and does that when it is touched. `way` is the word for it. */
const tell = (text, bad, then, way) => {
  document.querySelector(".told")?.remove(); clearTimeout(hush);
  if (!text) return;
  const e = h("div", "told" + (bad ? " wrong" : ""), button("", () => { e.remove(); then?.(); }, text, way && h("b", "", ` ${way}`)));
  e.setAttribute("role", bad ? "alert" : "status");
  // What is open lies over everything else.
  (sheets.at(-1)?.box ?? document.body).append(e);
  if (!bad && !then) hush = setTimeout(() => e.remove(), 2600);
  return e;
};
/** What went wrong before is over with once something else is tried or opened. */
const calm = () => document.querySelector(".told.wrong")?.remove();
/** What did not come before is here now, so nobody needs to try again. */
const came = why => why && document.querySelector(".told.wrong")?.textContent === why && calm();
// It stands above the box to write in, with the button over that, and above the pages below, however high those are.
const under = new ResizeObserver(() => {
  const jump = $("jump").offsetHeight, set = (name, high) => document.documentElement.style.setProperty(name, high + "px"), low = chat() && near();
  set("--under", Math.max($("foot").offsetHeight + (jump && jump + 10), $("tabs").offsetHeight)); set("--foot", Math.max($("foot").offsetHeight, $("tabs").offsetHeight)); set("--head", $("top").offsetHeight);
  // The page goes on behind the box, and its last words stay above it when the box grows.
  if (low) scroll.scrollTop = scroll.scrollHeight;
});
["foot", "jump", "tabs", "top"].forEach(id => under.observe($(id)));
/** Does something once, however often it is pressed meanwhile. Gives what came back, or nothing if it went wrong. */
const press = async (b, job, done) => {
  if (b.disabled) return;
  calm();
  b.disabled = true; b.classList.add("busy");
  try { const said = await job(); if (done) tell(done); return said ?? {}; }
  catch (e) { tell(e.message, true); }
  finally { b.disabled = false; b.classList.remove("busy"); }
};
const copy = async words => { try { await navigator.clipboard.writeText(words); tell("Copied"); } catch { tell("The phone did not allow that.", true); } };

/* What lies over the page: a choice, a question, something to read. Going back closes it. */

const sheets = [];
let after = null, closing = false;
const sheet = (title, fill, { full, foot } = {}) => {
  calm();
  const box = make("dialog", "sheet" + (full ? " full" : "")), name = make("h2", "", title), body = make("div", "body"), one = { box, body, redraw: null };
  const top = h("div", "head", make("i", "grab"), name, tool("close", "Close", () => shut()));
  box.setAttribute("aria-label", title);
  box.append(top, body);
  if (foot) box.append(h("div", "under", foot));
  // The first thing in it would open the keyboard by itself.
  top.tabIndex = -1; top.autofocus = true;
  box.addEventListener("cancel", e => { e.preventDefault(); shut(); });
  box.addEventListener("click", e => { if (e.target === box) shut(); });
  sheets.push(one); fill(body, one);
  document.body.append(box); box.showModal();
  history.pushState({ ...at, over: sheets.length }, "", "/");
  return one;
};
/** Closes the topmost, and goes on after that. */
const shut = then => {
  if (!sheets.length) return then?.();
  after = then ?? after;
  // Going back twice for one sheet would also leave the page under it.
  if (!closing) { closing = true; history.back(); }
};
/** Closes this one, if nothing was opened over it or it was closed while the PC took its time. */
const shutOnly = (one, then) => { if (sheets.at(-1) === one) shut(then); };
const drop = () => {
  const one = sheets.pop(), said = one.box.querySelector(".told");
  // What it had to say is still worth reading.
  if (said) (sheets.at(-1)?.box ?? document.body).append(said);
  sink(one.box);
};
/** Closes all of them at once, for another screen that takes the place of this one. */
const shutAll = then => sheets.length ? shut(() => shutAll(then)) : then?.();

const sure = (title, words, yes, job, kind = "bad") => sheet(title, (body, one) => {
  const go = button(kind === "bad" ? "danger" : "main", async () => { if (await press(go, job)) shutOnly(one); }, yes);
  body.append(h("p", "soft", words), h("div", "buttons", go, button("", () => shut(), "Cancel")));
});
/** One out of a few, each with what it means. */
const choose = (title, all, now, pick) => sheet(title, (body, one) => {
  for (const o of all) {
    const line = button("choice" + (o.id === now ? " on" : ""), async () => { if (o.id === now || await press(line, async () => pick(o.id, o))) shutOnly(one); }, h("span", "words", h("b", "", o.name), o.about && h("small", "", o.about)), o.id === now && icon("check"));
    if (o.color) paint(line, o.color).prepend(make("i", "ray"));
    line.setAttribute("aria-pressed", String(o.id === now));
    body.append(line);
  }
});
/** What was typed on a sheet and not used yet. A touch beside the sheet closes it, and must not cost that. */
const halfway = new Map();
/** Puts it back into its field, by what the sheet is about on this page. Gives what forgets it, once it is used. */
const keeping = (e, about, value = "") => {
  const key = JSON.stringify([place(), ...about]), was = halfway.get(key), [words, of] = Array.isArray(was) ? was : [was, value];
  e.value = words ?? value;
  e.addEventListener("input", () => { if (e.value === value) halfway.delete(key); else halfway.set(key, [e.value, of ?? value]); });
  return Object.assign(() => halfway.delete(key), { old: words !== undefined && of !== value });
};
/** Something to write, with a button under it. `of` tells apart what has the same title on the same page. */
const writing = (title, { value = "", label, yes = "Save", rows = 1, hint = "", of = "" }, job) => sheet(title, (body, one) => {
  const e = make(rows > 1 ? "textarea" : "input"), used = keeping(e, [title, of], value);
  const go = button("main", async () => { if (await press(go, () => job(e.value.trim()))) { used(); shutOnly(one); } }, yes);
  e.placeholder = hint; if (rows > 1) e.rows = rows;
  e.setAttribute("aria-label", label || title);
  if (rows < 2) e.onkeydown = k => { if (k.key === "Enter" && !k.isComposing) go.click(); };
  put(body, used.old && h("p", "small", "This has changed since you began to write."), e, h("div", "buttons", go));
  setTimeout(() => { e.focus(); e.setSelectionRange?.(e.value.length, e.value.length); }, 60);
});

/* Small parts that many screens use. */

const toggle = (label, on, turn) => {
  // An iPhone ticks only for its own switch, under a real finger.
  if (globalThis.HTMLInputElement && "switch" in HTMLInputElement.prototype) {
    const e = make("input", "theirs"); e.type = "checkbox"; e.setAttribute("switch", ""); e.checked = !!on; e.setAttribute("aria-label", label);
    e.onchange = async () => { const to = e.checked; if (!await press(e, () => turn(to))) e.checked = !to; };
    return e;
  }
  const b = button("switch", async () => { const to = b.getAttribute("aria-checked") !== "true"; b.setAttribute("aria-checked", String(to)); if (!await press(b, () => turn(to))) b.setAttribute("aria-checked", String(!to)); }, make("i"));
  b.setAttribute("role", "switch"); b.setAttribute("aria-checked", String(!!on)); b.setAttribute("aria-label", label);
  return b;
};
const pick = (label, all, now, turn) => {
  const box = h("div", "parts", all.map(o => { const b = button(o.id === now ? "on" : "", () => { [...box.children].forEach(c => { c.className = ""; c.setAttribute("aria-pressed", "false"); }); b.className = "on"; b.setAttribute("aria-pressed", "true"); turn(o.id, b); }, o.name); b.setAttribute("aria-pressed", String(o.id === now)); return b; }));
  box.setAttribute("role", "group"); box.setAttribute("aria-label", label);
  return box;
};
const meter = (used, color) => { const m = paint(h("div", "meter" + (used >= 85 ? " high" : ""), make("i")), color); m.firstChild.style.width = Math.max(1.5, Math.min(100, used)) + "%"; m.setAttribute("aria-hidden", "true"); return m; };
/** A line with more to do: a finger that draws it to the left shows the buttons, one that rests on it a sheet with the same. */
const swipes = (id, title, e, acts) => {
  const shown = swiped === id, all = h("div", "acts", acts.map(a => button(a.kind ?? "", () => { shutRow(); a.act(); }, icon(a.sign, 20), h("span", "", a.name)))), box = h("div", "swipes" + (shown ? " open" : ""), all, e);
  all.inert = !shown; box.dataset.id = id;
  box.addEventListener("rest", () => sheet(title, body => put(body, acts.map(a => menuLine(a.sign, a.name, () => shut(a.act), a.about)))));
  return box;
};
const line = (act, first, second, { end, color, live, before, kind = "" } = {}) => {
  const words = h("span", "words", h("b", "", first), second && h("small", "", second));
  const e = act ? button("row " + kind, act, before, color !== undefined && make("i", "ray" + (live ? " live" : "")), words, end) : h("div", "row " + kind, before, color !== undefined && make("i", "ray" + (live ? " live" : "")), words, end);
  return color ? paint(e, color) : e;
};
const part = (title, ...inside) => { const all = inside.flat(3).filter(Boolean); return all.length ? [title && h("h2", "part", title), ...all] : []; };
const none = (text, ...more) => h("div", "none" + (/^(Loading|Opening the chat)/.test(text) ? " comes" : ""), h("p", "", text), more);
/** What stands where something from the PC will be: that it is on its way, or why it did not come and how to ask again. */
const awaited = (why, ask) => why ? none(why, button("main", ask, "Try again")) : none("Loading…");
const chip = (label, act, ...inside) => { const b = button("chip", act, ...inside); b.setAttribute("aria-label", label); return b; };
const when = at => {
  const ms = typeof at === "number" ? at : Date.parse(at);
  if (!(ms > 0)) return "";
  const gone = (Date.now() - ms) / 60000;
  if (gone < 1) return "just now";
  if (gone < 60) return `${Math.floor(gone)} min ago`;
  if (gone < 60 * 24) return `${Math.floor(gone / 60)} h ago`;
  if (gone < 60 * 24 * 7) return many(Math.floor(gone / 60 / 24), "day") + " ago";
  return new Date(ms).toLocaleDateString(undefined, { day: "numeric", month: "short", year: "numeric" });
};
const span = s => s == null ? "" : s < 60 ? `${Math.round(s)} s` : s < 3600 ? `${Math.floor(s / 60)} min ${Math.round(s % 60)} s` : `${Math.floor(s / 3600)} h ${Math.floor(s % 3600 / 60)} min`;

/* A finger that taps twice means what was there first. What has come under it since must not take the second tap. */

let tap = { at: -1000, x: 0, y: 0, on: null };
addEventListener("click", e => {
  // A key has no place, and what a label hands on is still the same tap.
  if (!e.detail || e.target.closest("label, input, select, textarea")) return;
  const on = e.target.closest("button, a, summary, [role=button]") ?? (e.target.matches("dialog") ? e.target : null);
  if (!on) return;
  if (on !== tap.on && e.timeStamp - tap.at < 400 && Math.hypot(e.clientX - tap.x, e.clientY - tap.y) < 30) {
    e.preventDefault(); e.stopImmediatePropagation(); tap.at = e.timeStamp;
  } else tap = { at: e.timeStamp, x: e.clientX, y: e.clientY, on };
}, true);

/* Screens. Each says what it needs to hear from the PC and how it is drawn. */

/** What features add: lines for "More" (sign, name, screen, about), and what to forget when this phone is sent out. */
const MORE = [], WIPES = [];
const SCREENS = {}, TABS = [["chats", "Chats", "chat"], ["swarm", "Swarm", "swarm"], ["vault", "Vault", "vault"], ["more", "More", "more"]];
const scroll = $("scroll");
let at = { at: "chats" }, live = null, inside = false;
/** What the PC last said for each page, so that one does not come up empty. And how far down each was. */
const last = new Map(), places = new Map();
const place = (to = at) => JSON.stringify([to.at, to.id, to.project, to.path]);
const here = () => SCREENS[at.at] ?? SCREENS.chats;
const heeds = () => here().live?.(at) ?? "";

const show = (to, how) => change(how, () => {
  places.set(place(), scroll.scrollTop); fromBelow = how === "out"; here().leave?.(); calm();
  at = to; live = last.get(heeds()) ?? null;
  document.body.dataset.at = at.at; moved = true;
  here().enter?.();
  frame(); draw();
  scroll.scrollTop = places.get(place()) ?? 0; over();
  connect();
});
/** This screen was there before, and somebody came back to it. */
let fromBelow = false;
/** Whether the page has moved up under what stands above it. */
const over = () => $("top").classList.toggle("over", scroll.scrollTop > 6);
scroll.addEventListener("scroll", over, { passive: true });
/** Another screen on top of this one, or in its place. */
const go = (to, instead) => shutAll(() => { to = { ...to, depth: (at.depth ?? 0) + (instead ? 0 : 1) }; if (!to.deep) to.depth = 0; history[instead ? "replaceState" : "pushState"](to, "", "/"); show(to, instead ? to.deep || !at.deep ? "" : "out" : "in"); });
const leave = () => shutAll(() => history.state?.deep ? history.back() : go({ at: here().tab ?? "chats" }, true));
const open = (name, more) => go({ at: name, ...more, deep: true });
/** How many places in the history below this one show the same, left by sheets that were open when the page was thrown away. */
let twins = 0;
addEventListener("popstate", e => {
  closing = false;
  if (sheets.length) { drop(); const then = after; after = null; then?.(); return; }
  const to = e.state?.at ? e.state : { at: "chats" };
  if (twins && place(to) === place()) { twins--; return history.back(); }
  // The phone's own way back has shown this already, and so has a finger that pulled the page away.
  const mine = pulled; pulled = null;
  if (inside) show(to, mine || e.hasUAVisualTransition ? "" : (to.depth ?? 0) < (at.depth ?? 0) ? "out" : "in");
  mine?.done();
});

/** What stands above the page. */
const headline = ({ title, about, back, press, tools = [] }) => {
  const names = h(press ? "button" : "div", "names", h("h1", "", title, press && icon("down", 16)), about && h("small", "", about));
  if (press) { names.type = "button"; names.onclick = press; }
  $("top").className = "top" + (back ? "" : " root") + (scroll.scrollTop > 6 ? " over" : "");
  fill($("top"), back && tool("back", "Back", leave, "back"), names, tools);
};
/** The pages at the bottom. They stay the same things, so that the light behind them can move from one to the next. */
let docked = null;
const dock = (asks, main) => {
  if (!docked) {
    const all = TABS.map(([id, label, sign]) => { const b = button("", () => { if (id !== at.at) go({ at: id }, true); else scroll.scrollTo({ top: 0, behavior: "smooth" }); }, icon(sign, 24), h("span", "", label), make("em")); b.dataset.at = id; return b; });
    docked = { all, box: h("div", "dock", make("i", "here"), all), main: h("div", "main-act") };
    fill($("tabs"), docked.box, docked.main);
  }
  docked.all.forEach((b, i) => {
    const on = b.dataset.at === at.at, n = b.dataset.at === "chats" ? asks : 0, works = b.dataset.at === "swarm" && home.teams > 0, sign = b.children[2];
    b.className = on ? "on" : ""; if (on) { b.setAttribute("aria-current", "page"); docked.box.style.setProperty("--at", i); } else b.removeAttribute("aria-current");
    sign.hidden = !n && !works; sign.className = works ? "works" : ""; sign.textContent = n ? String(n) : "";
  });
  docked.main.hidden = !main; if (main) fill(docked.main, main);
};
const frame = () => {
  const s = here(), asks = home.chats.filter(c => c.state === "asks").length;
  document.title = asks ? `(${asks}) Needs your answer` : "Luma";
  const tabs = inside && TABS.some(([id]) => id === at.at), top = inside && s.top();
  $("tabs").hidden = !tabs;
  if (tabs) dock(asks, top.tools?.find(t => t && t.className.split(" ").includes("main")));
  if (!inside) { $("top").hidden = true; $("foot").hidden = true; return; }
  $("top").hidden = false;
  // The main thing to do on a page of these stands beside them, where a thumb is.
  headline(tabs ? { ...top, tools: top.tools?.filter(t => t && !t.className.split(" ").includes("main")) } : top);
  const closed = $("foot").hidden;
  $("foot").hidden = !s.foot?.();
  // Its height can only be measured once it shows.
  if (closed && !$("foot").hidden) grow();
};

// A finger on its way up must meet what it came down on, so nothing is drawn anew in between.
let down = false, late = false, moved = false;
addEventListener("pointerdown", () => { down = true; }, true);
for (const over of ["pointerup", "pointercancel", "visibilitychange"]) addEventListener(over, () => { down = false; if (late) setTimeout(() => { late = false; redo(); }, 80); }, true);
/** Draws everything that news from the PC may change, the page itself only if it shows some of it. */
const redo = (page = true) => {
  if (down) { late = true; return; }
  frame();
  if (chat() || at.at === "new") drawBox();
  for (const s of sheets) s.redraw?.();
  if (page) draw();
};
/** Draws the page again and stays where it was. */
const draw = () => {
  if (down) { late = true; return; }
  if (!inside) return;
  const s = here(), was = scroll.scrollTop;
  if (s.own) return s.draw();
  // Such a page has something to show before it hears anything of its own.
  const all = live?.wait && !s.soon ? [none(live.wait)] : s.live && !live && !s.soon ? [none("Loading…")] : s.draw(live ?? {});
  const parts = [all].flat(4).filter(Boolean), field = scroll.firstElementChild, chips = scroll.querySelector(".strip")?.scrollLeft;
  // A field that leaves the page, even for a moment, takes the keyboard with it.
  if (field && field === parts[0] && field.matches("input")) { while (field.nextSibling) field.nextSibling.remove(); put(scroll, parts.slice(1)); }
  else fill(scroll, parts);
  if (chips && !moved) scroll.querySelector(".strip")?.scrollTo({ left: chips, behavior: "instant" });
  scroll.scrollTop = was; moved = false;
};
