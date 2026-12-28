/* How screens and sheets move, and what a finger does with them. Without this file all of it still works, only at once.
   A screen that is left stays behind as a picture of itself: it lies under the next one, so that a finger can pull that away. */

const app = document.querySelector(".app"), calmer = matchMedia("(prefers-reduced-motion: reduce)");
const GLIDE = "cubic-bezier(.32,.72,0,1)", PUSH = 420;
/** Whether anything may move. */
const moves = () => !!app?.animate && !calmer.matches;

/** Pictures of the screens below this one, by how deep they lie. */
const below = new Map();
let running = [], veil = null, veiled = 0;
/** What still moves is where it was going. */
const settle = () => { for (const end of running.splice(0)) end(); };
const lift = () => { clearTimeout(veiled); veil?.remove(); veil = null; };
/** This screen as it is now, without its names, so that nothing finds it. */
const picture = () => {
  const one = app.cloneNode(true), was = [...app.querySelectorAll(".scroll, .strip, .wide")].map(e => [e.scrollTop, e.scrollLeft]), words = text.value;
  for (const e of one.querySelectorAll("[id]")) e.removeAttribute("id");
  one.classList.add("still"); one.inert = true; one.setAttribute("aria-hidden", "true"); one.style.transform = "";
  /** Puts it into the page. How far down it was only holds while it is there. */
  const lay = over => {
    one.classList.toggle("over", !!over); app.parentElement.append(one);
    [...one.querySelectorAll(".scroll, .strip, .wide")].forEach((e, i) => { [e.scrollTop, e.scrollLeft] = was[i] ?? [0, 0]; });
    const box = one.querySelector(".write textarea"); if (box) box.value = words;
    return one;
  };
  return { lay, remove: () => one.remove() };
};
const slide = (e, from, to, time = PUSH, ease = GLIDE) => e.animate([{ transform: `translate3d(${from},0,0)` }, { transform: `translate3d(${to},0,0)` }], { duration: time, easing: ease, fill: "both" });
const shade = (e, from, to, time = PUSH, ease = GLIDE) => { const s = h("div", "shade"); e.append(s); return [s, s.animate([{ opacity: from }, { opacity: to }], { duration: time, easing: ease, fill: "both" })]; };
/** Lets these run, and does `done` once, at their end or when something else begins. */
const run = (all, done) => {
  let over = false;
  const end = () => { if (over) return; over = true; running = running.filter(one => one !== end); done(); all.forEach(a => a.cancel()); };
  running.push(end);
  // Nothing moves on a page that is out of sight, and it must not wait there half way.
  const time = moves() ? all[0].effect.getTiming().duration : 0;
  if (!time) return end();
  all[0].onfinish = end; setTimeout(end, time + 120);
};
/** Another screen comes: `in` from the right over this one, or `out`, where this one leaves to the right. */
const change = (how, draws) => {
  settle(); lift();
  const deep = at.depth ?? 0, was = how && app?.animate && picture();
  if (how === "in" && was) below.set(deep, was);
  draws();
  for (const key of below.keys()) if (key >= (at.depth ?? 0) && how !== "in" || key > (at.depth ?? 0)) { if (how === "out" && key === (at.depth ?? 0) && was) hold(below.get(key)); below.delete(key); }
  if (!was || !moves()) return lift();
  if (how === "in") {
    const old = was.lay(), [dark, fades] = shade(old, 0, 1);
    app.classList.add("front");
    run([slide(app, "100%", "0"), slide(old, "0", "-30%"), fades], () => { was.remove(); dark.remove(); app.classList.remove("front"); });
  } else if (how === "out") {
    const old = was.lay(true), [dark, fades] = shade(app, 1, 0);
    run([slide(old, "0", "100%"), slide(app, "-30%", "0"), ...(veil ? [slide(veil.e, "-30%", "0")] : []), fades], () => { was.remove(); dark.remove(); });
  }
};
/** A screen that has to ask the PC first shows its old picture until it has something. */
const hold = one => {
  if (!one) return;
  if (!waits()) return one.remove();
  const e = one.lay(); e.classList.add("veil"); veil = { e, remove: one.remove };
  const look = left => { if (!veil || veil.e !== e) return; if (left <= 0 || !waits()) lift(); else veiled = setTimeout(look, 40, left - 40); };
  look(900);
};
const keepUp = hold;
/** Nothing is there yet but the word that something comes. */
const waits = () => !scroll.children.length || !!scroll.querySelector(":scope > .none.comes");

/* The finger. */

/** How fast it was at its end, in dots per millisecond, from the last tenth of a second. */
const speed = (trace, i) => { const end = trace.at(-1), first = trace.find(p => end[2] - p[2] < 100) ?? end; return end[2] > first[2] ? (end[i] - first[i]) / (end[2] - first[2]) : 0; };
/** The rest of the way, as fast as the finger was, but neither at once nor slowly. */
const rest = (far, v) => Math.round(Math.min(360, Math.max(160, Math.abs(far) / Math.max(Math.abs(v), 0.9) * 1.4)));
/** Something under the finger that moves sideways by itself. */
const sideways = (e, dx) => { for (; e && e !== app; e = e.parentElement) if (e.scrollWidth > e.clientWidth + 1 && /auto|scroll/.test(getComputedStyle(e).overflowX) && (dx < 0 ? e.scrollLeft + e.clientWidth < e.scrollWidth - 1 : e.scrollLeft > 0)) return true; return false; };
const scrolled = (e, top) => { for (; e; e = e.parentElement) { if (e.scrollTop > 0) return true; if (e === top) return false; } return false; };

/** What a finger that is down does so far. Each kind says whether it wants it, and then gets all of it. */
let hand = null;
const KINDS = [
  { // Pulls this screen away and shows the one below.
    wants: (t, dx, dy) => !sheets.length && at.deep && dx > 0 && dx > Math.abs(dy) * 1.5 && !t.closest?.(".swipes.open") && !sideways(t, dx),
    begin: hold => {
      settle(); lift(); document.activeElement?.blur?.();
      hold.under = below.get((at.depth ?? 1) - 1); hold.old = hold.under?.lay(); app.classList.add("front");
      hold.dark = hold.old && h("div", "shade"); hold.old?.append(hold.dark);
    },
    move: (hold, dx) => {
      const x = Math.max(0, dx), far = x / innerWidth;
      app.style.transform = `translate3d(${x}px,0,0)`;
      if (hold.old) { hold.old.style.transform = `translate3d(${(far - 1) * 30}%,0,0)`; hold.dark.style.opacity = 1 - far; }
    },
    end: (hold, dx, dy, trace) => {
      const v = speed(trace, 0), x = Math.max(0, dx), away = v > 0.35 || v > -0.2 && x > innerWidth * 0.45, time = rest(away ? innerWidth - x : x, v);
      const all = [slide(app, x + "px", away ? "100%" : "0", time)];
      if (hold.old) all.push(slide(hold.old, `${(x / innerWidth - 1) * 30}%`, away ? "0" : "-30%", time), hold.dark.animate([{ opacity: 1 - x / innerWidth }, { opacity: away ? 0 : 1 }], { duration: time, easing: GLIDE, fill: "both" }));
      run(all, () => {
        app.style.transform = "";
        if (!away) { app.classList.remove("front"); hold.dark?.remove(); hold.under?.remove(); if (hold.old) hold.old.style.transform = ""; return; }
        // It is there already. The page below only has to become the real one.
        if (hold.old) { hold.old.style.transform = ""; hold.dark.remove(); hold.old.classList.add("over"); }
        pulled = { done: () => { app.classList.remove("front"); keepUp(hold.under); } }; leave();
      });
    },
  },
  { // Shows what can be done with a line.
    wants: (t, dx, dy) => { const one = t.closest?.(".swipes"); return !sheets.length && one && Math.abs(dx) > Math.abs(dy) * 1.5 && (dx < 0 || one.classList.contains("open")) && !sideways(t, dx); },
    begin: hold => { hold.row = hold.on.closest(".swipes"); hold.line = hold.row.lastElementChild; hold.wide = hold.row.firstElementChild.offsetWidth; hold.from = hold.row.classList.contains("open") ? -hold.wide : 0; if (swiped !== hold.row.dataset.id) shutRow(); hold.row.classList.add("drawn"); },
    move: (hold, dx) => { const x = Math.min(0, hold.from + dx), over = Math.max(0, -x - hold.wide); hold.x = -(Math.min(-x, hold.wide) + over * 0.3); hold.line.style.transform = `translate3d(${hold.x}px,0,0)`; },
    end: (hold, dx, dy, trace) => {
      const v = speed(trace, 0), wide = v < -0.3 || v < 0.3 && -hold.x > hold.wide / 2;
      swiped = wide ? hold.row.dataset.id : ""; hold.line.style.transform = ""; hold.row.classList.remove("drawn"); hold.row.classList.toggle("open", wide);
      hold.row.firstElementChild.inert = !wide;
    },
  },
  { // Pulls a sheet down.
    wants: (t, dx, dy) => { const box = t.closest?.("dialog.sheet"); return box && box === sheets.at(-1)?.box && dy > 0 && dy > Math.abs(dx) && !scrolled(t, box); },
    begin: hold => { hold.box = sheets.at(-1).box; hold.box.classList.add("held"); document.activeElement?.matches?.("input, textarea") && document.activeElement.blur(); },
    move: (hold, dx, dy) => { hold.y = Math.max(0, dy); hold.box.style.transform = `translate3d(0,${hold.y}px,0)`; },
    end: (hold, dx, dy, trace) => {
      const v = speed(trace, 1), high = hold.box.offsetHeight, away = v > 0.5 || v > -0.2 && hold.y > high / 3;
      if (away) { hold.box.dataset.y = hold.y; hold.box.dataset.time = rest(high - hold.y, v); return shut(); }
      hold.box.style.transform = ""; hold.box.classList.remove("held");
      if (moves()) hold.box.animate([{ transform: `translate3d(0,${hold.y}px,0)` }, { transform: "none" }], { duration: 320, easing: GLIDE });
    },
  },
];
/** Set while a screen that a finger pulled away becomes the one below. */
let pulled = null;
/** The line whose buttons show. */
let swiped = "";
const shutRow = () => { if (!swiped) return; swiped = ""; for (const e of document.querySelectorAll(".swipes.open")) { e.classList.remove("open"); e.firstElementChild.inert = true; } };
/** A finger that rests on a line, and what came of it. */
let resting = 0, rested = false;

if (app?.animate) {
  const field = t => t.closest?.("textarea, input, select");
  document.addEventListener("touchstart", e => {
    clearTimeout(resting);
    if (e.touches.length > 1) { if (hand?.kind) hand.kind.end(hand, hand.dx, hand.dy, hand.trace); hand = null; return; }
    const { clientX: x, clientY: y } = e.touches[0], on = e.target;
    rested = false;
    if (swiped && !on.closest?.(".swipes.open")) shutRow();
    // Words that are being highlighted have the finger to themselves. The phone's own way back begins at the very edge.
    hand = !getSelection().isCollapsed || field(on) || !sheets.length && x < 22 ? null : { on, x, y, dx: 0, dy: 0, trace: [[x, y, e.timeStamp]], kind: null };
    const row = hand && !sheets.length && on.closest?.(".swipes");
    if (row && !row.classList.contains("open")) resting = setTimeout(() => { if (!hand || hand.kind) return; hand = null; rested = true; down = false; row.dispatchEvent(new Event("rest")); }, 480);
  }, { passive: true });
  document.addEventListener("touchmove", e => {
    if (!hand) return;
    const { clientX: x, clientY: y } = e.touches[0], dx = x - hand.x, dy = y - hand.y;
    if (!hand.kind) {
      if (Math.hypot(dx, dy) < 9) return;
      clearTimeout(resting);
      // The page began to move by itself, and nothing can stop that.
      hand.kind = e.cancelable && KINDS.find(k => k.wants(hand.on, dx, dy));
      if (!hand.kind) { hand = null; return; }
      // It starts where it is, not where it came down.
      hand.x = x; hand.y = y; hand.kind.begin(hand); down = true;
    }
    e.preventDefault();
    hand.dx = x - hand.x; hand.dy = y - hand.y; hand.trace.push([x, y, e.timeStamp]); if (hand.trace.length > 12) hand.trace.shift();
    hand.kind.move(hand, hand.dx, hand.dy);
  }, { passive: false });
  const up = e => {
    clearTimeout(resting);
    const was = hand; hand = null;
    if (!was?.kind) return;
    was.trace.push([was.trace.at(-1)[0], was.trace.at(-1)[1], e.timeStamp]);
    was.kind.end(was, was.dx, was.dy, was.trace);
    down = false; if (late) setTimeout(() => { late = false; redo(); }, 80);
  };
  document.addEventListener("touchend", up); document.addEventListener("touchcancel", up);
  // The tap that ends a long touch does nothing more.
  addEventListener("click", e => { if (rested) { rested = false; e.preventDefault(); e.stopImmediatePropagation(); } }, true);
  document.addEventListener("contextmenu", e => { if (e.target.closest?.(".swipes, .dock, .top")) e.preventDefault(); });
}

/** A sheet leaves downwards, from where a finger let go of it. */
const sink = box => {
  if (!moves()) { box.close(); return box.remove(); }
  const from = +(box.dataset.y ?? 0), time = +(box.dataset.time ?? 300), of = { duration: time, easing: GLIDE, fill: "forwards" };
  box.style.pointerEvents = "none";
  try { box.animate([{ opacity: 1 }, { opacity: 0 }], { ...of, pseudoElement: "::backdrop" }); } catch {}
  const gone = () => { if (box.isConnected) { box.close(); box.remove(); } };
  box.animate([{ transform: `translate3d(0,${from}px,0)` }, { transform: "translate3d(0,100%,0)" }], of).onfinish = gone; setTimeout(gone, time + 120);
};

/* The opening. Wisp lights up when Luma opens, and stays dark while the PC is not there. */

const dawn = $("dawn"), dawnSays = $("dawnsays");
/** `on` once the PC has answered, `off` while it does not. */
const light = (state, words, again) => {
  if (!dawn || dawn.hidden && state === "on") return;
  if (state === "on") { dawn.className = "dawn on"; setTimeout(() => { dawn.hidden = true; }, moves() ? 620 : 0); return; }
  dawn.hidden = false; dawn.className = "dawn " + state;
  fill(dawnSays, words && h("p", "", words), again && button("", again, "Try now"));
};

/** An iPhone shows a white page while an app opens, unless it was given a picture of just its size when it was put on the home screen. */
const opening = () => {
  if (!APPLE || onHome() || !document.head) return;
  const [w, tall] = [screen.width, screen.height], by = devicePixelRatio, c = make("canvas"), link = make("link");
  c.width = w * by; c.height = tall * by;
  const pen = c.getContext("2d"); pen.fillStyle = "#141415"; pen.fillRect(0, 0, c.width, c.height);
  link.rel = "apple-touch-startup-image"; link.media = `(device-width: ${w}px) and (device-height: ${tall}px) and (-webkit-device-pixel-ratio: ${by}) and (orientation: portrait)`; link.href = c.toDataURL("image/png");
  document.head.append(link);
};
