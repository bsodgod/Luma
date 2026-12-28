/* Notices, also while this page is closed. The PC sends them through the maker of this phone's browser. */

const BELLS = [
  { id: "off", name: "Off", about: "This phone stays quiet" },
  { id: "asks", name: "Only when I am needed", about: "When a model asks you something, or when what you set aside is back" },
  { id: "all", name: "Everything", about: "Also when a chat or a swarm is done, or could not finish" },
];
const APPLE = /iPhone|iPad/.test(navigator.userAgent) || /Macintosh/.test(navigator.userAgent) && navigator.maxTouchPoints > 1;
/** What this phone wants, whether the PC still reaches it, and what is needed to say yes. */
let bell = { wants: "off", same: false, key: "", by: "", trouble: "" }, worker = null;
const canRing = () => "serviceWorker" in navigator && "PushManager" in window && "Notification" in window;
const allowed = () => canRing() && Notification.permission === "granted";
const ringer = async () => (await navigator.serviceWorker.getRegistration("/"))?.pushManager.getSubscription() ?? null;
/** Asks the PC how it stands. What the phone allowed can end by itself, so it is asked for again without a word. */
const lookBell = async open => {
  if (!canRing()) return;
  let mine = await ringer().catch(() => null);
  bell = await act("notify.look", { to: mine?.endpoint ?? "", open });
  if (open || bell.wants !== "off") worker = await navigator.serviceWorker.register("/sw.js", { updateViaCache: "none" }).then(() => navigator.serviceWorker.ready);
  if (bell.wants !== "off" && !bell.same && bell.key && allowed()) await setBell(bell.wants);
};
/** Called by a tap. An iPhone only asks the person within a few seconds of one, so nothing slow comes before `subscribe`. */
const setBell = async wants => {
  let mine = await worker?.pushManager.getSubscription() ?? null;
  if (wants === "off") {
    await act("notify.off"); await mine?.unsubscribe().catch(() => {});
    navigator.clearAppBadge?.().catch(() => {});
  } else {
    // One that was made for another key of the PC is of no use, and stands in the way of a new one.
    if (mine && !bell.same) { await mine.unsubscribe(); mine = null; }
    try { mine ??= await worker.pushManager.subscribe({ userVisibleOnly: true, applicationServerKey: bell.key }); }
    catch (e) { throw new Error(Notification.permission === "denied" ? "This phone does not allow it." : e.name === "NotAllowedError" ? "The phone did not ask you. Press it again." : "The phone could not reach its maker's service for notices. Try again in a moment."); }
    const { endpoint, keys } = mine.toJSON();
    await act("notify.on", { wants, to: endpoint, p256dh: keys.p256dh, auth: keys.auth });
  }
  bell = await act("notify.look", { to: wants === "off" ? "" : mine.endpoint, open: true });
};
/** Why this phone cannot be told anything while the page is closed. */
const noBell = () => APPLE && !onHome() ? ["An iPhone allows this only for apps on its home screen. Put Luma there, open it from its icon, and come back to this page.", button("", homeSheet, "Show me how")]
  : !canRing() ? [APPLE ? "This needs iOS 16.4 or newer." : "This browser cannot do that. Chrome, Edge and Firefox can."]
  : Notification.permission === "denied" ? [APPLE ? "Notices from Luma are switched off on this iPhone. Switch them on in the iPhone's own Settings, under Notifications, Luma. Then come back." : "Notices from this page are blocked. Allow them in the settings of your browser for this page, then come back."] : null;
SCREENS.notify = {
  tab: "more", top: () => ({ title: "Notify me", back: true }),
  enter: () => lookBell(true).catch(e => { bell = { ...bell, trouble: e.message }; }).then(() => at.at === "notify" && draw()),
  draw: () => {
    const no = noBell(), ready = !no && worker && bell.key;
    const line = b => {
      const e = button("choice" + (b.id === bell.wants ? " on" : ""), async () => { if (b.id !== bell.wants && await press(e, () => setBell(b.id))) draw(); else draw(); }, h("span", "words", h("b", "", b.name), h("small", "", b.about)), b.id === bell.wants && icon("check"));
      e.setAttribute("aria-pressed", String(b.id === bell.wants)); e.disabled = !ready && b.id !== "off"; return e;
    };
    const test = button("", () => press(test, () => act("notify.test"), "Sent. It comes in a few seconds."), "Send a test");
    return [
      no && h("div", "card", h("p", "", no[0]), no[1]),
      !no && bell.trouble && h("p", "bad", bell.trouble),
      !no && h("div", "", BELLS.map(line)),
      !no && bell.wants !== "off" && h("div", "buttons", test),
      !no && bell.wants !== "off" && !bell.same && !bell.trouble && h("p", "bad", "The PC cannot reach this phone any more. Choose it again."),
      h("p", "small end", `It works while Luma runs on the PC, also when this page is closed. A notice says which chat it is and what happened, nothing more. ${bell.by || "The maker of your browser"} carries it, and it is locked: only this phone can read it.`),
    ];
  },
};
/** What is on the lock screen and over with, or in front of the person now, goes away. An iPhone keeps each for 30 seconds. */
let sweeping = 0, swept = "";
const sweep = async (again = true) => {
  if (!allowed() || document.hidden) return;
  // The PC says something many times a second while models work, and this asks the phone itself.
  const what = JSON.stringify([home.asks, at.at, at.id, (home.rings ?? []).map(r => r.n)]);
  if (again && what === swept) return;
  swept = what;
  (home.asks ? navigator.setAppBadge?.(home.asks) : navigator.clearAppBadge?.())?.catch(() => {});
  const stands = new Set((home.rings ?? []).map(r => r.at)), now = `${at.at}/${at.id}`;
  const over = async () => (await (await navigator.serviceWorker.getRegistration("/"))?.getNotifications() ?? []).filter(n => !stands.has(n.tag) || n.tag === now);
  (await over()).forEach(n => n.close());
  clearTimeout(sweeping);
  if (again && (await over()).length) sweeping = setTimeout(() => sweep(false).catch(() => {}), 31000);
};
/** Opens what a notice is about, on top of what is there. */
const follow = to => {
  const [name, id] = String(to ?? "").split("/");
  if (inside && at.at !== to && MORE.some(([, , page]) => page === to)) return open(to);
  if (inside && (name === "chat" || name === "team") && /^[\w-]{1,64}$/.test(id ?? "") && !(at.at === name && at.id === id)) open(name, { id });
};
/** An iPhone that slept for long only brings the page to the front when a notice is touched, and does not say which. So the newest one is offered. */
let heardRing = 0, returned = false;
const offer = () => {
  const all = (home.rings ?? []).filter(r => r.n > heardRing && (bell.wants === "all" || bell.wants === "asks" && r.asks) && r.at !== at.at && r.at !== `${at.at}/${at.id}`);
  const old = document.querySelector(".told[data-at]");
  if (old && !home.rings?.some(r => r.at === old.dataset.at)) old.remove();
  if (document.hidden) return;
  heardRing = Math.max(heardRing, ...(home.rings ?? []).map(r => r.n));
  const one = all.sort((a, b) => a.asks - b.asks || a.n - b.n).at(-1);
  if (returned && one) tell(`${one.title}: ${one.say}`, false, () => follow(one.at), "Open").dataset.at = one.at;
  returned = false;
};
WIPES.push(() => {
  bell = { wants: "off", same: false, key: "", by: "", trouble: "" }; heardRing = 0;
  try { sessionStorage.clear(); localStorage.clear(); } catch {}
  globalThis.caches?.delete("page").catch(() => {});
  // Nobody sends anything here any more.
  if (canRing()) { ringer().then(s => s?.unsubscribe()).catch(() => {}); navigator.clearAppBadge?.().catch(() => {}); }
});
