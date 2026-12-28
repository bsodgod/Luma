/* What runs, waits for an answer or ended, in every folder. */

ICONS.clock = "M12 3.500a8.500 8.500 0 1 0 0 17 8.500 8.500 0 0 0 0-17zM12 7v5l3.500 2";
ICONS.inbox = "M4 13h5l1.500 3h3l1.500-3h5M6 5h12l2.500 8v6h-17v-6z";
MORE.unshift(["inbox", "Needs you", "work", "What runs, waits for you or has ended"]);
/** The questions on the page. One stays the same while the page is drawn anew, or its buttons would never wake up. */
let workCards = new Map(), workOrder = "";
/** Where a feature's own thing opens that is neither a chat nor a swarm, by the feature. */
const workPages = {};
const workTime = (at, over) => {
  if (over) return when(at);
  const s = (Date.now() - at) / 1000;
  return s < 60 ? "" : s < 3600 ? `${Math.floor(s / 60)} min` : span(s);
};
/** Asks until when a chat or swarm is to be set aside. */
const workLater = async (id, title) => {
  let all;
  try { ({ all } = await act("work.choices", { id })); } catch (e) { return tell(e.message, true); }
  choose(`Set aside: ${title}`, all, "", async pick => {
    const { said, away } = await act("work.later", { id, pick });
    // The sheet closes first.
    setTimeout(() => { if (away && chat() === id) leave(); if (said) setTimeout(() => tell(said), 80); }, 60);
  });
};
/** One line of it, with its question if that has no more than buttons. */
const workRow = (g, r, cards) => {
  const q = r.asks, short = q && !q.ask.parts.some(p => p.field != null) && !q.ask.fills;
  // What has to be filled in is answered in its chat.
  const to = q && !short ? ["chat", { id: q.chat }] : r.swarm ? ["team", { id: r.id }] : workPages[r.page] ? [workPages[r.page], { id: r.own }] : r.hidden ? null : ["chat", { id: r.id }];
  const told = [r.folder, r.swarm && "Swarm", r.kind, r.line || (q && !short && "Tap to answer")].filter(Boolean), why = g.name === "Failed" && r.line && told.pop();
  const about = why ? h("span", "", told.join(", "), ", ", h("span", "state failed", why)) : told.join(", ");
  const one = line(to && (() => open(...to)), r.title, about, { color: r.color, live: g.name === "Working", end: g.aside ? null : h("span", "state", workTime(r.at, g.over)) });
  const clock = r.later && tool("clock", `Set ${r.title} aside`, e => press(e.currentTarget, () => workLater(r.id, r.title)));
  const pick = pick => e => press(e.currentTarget, () => act("work.later", { id: r.id, pick }));
  if (g.aside) return h("div", "row-switch", one, tool("undo", `Bring ${r.title} back`, pick("back")));
  if (g.over && !g.all) return h("div", "row-switch", one, clock, tool("check", `Done with ${r.title}`, pick("done")));
  if (g.over) return h("div", "row-switch", one, clock, tool("check", `Mark ${r.title} as seen`, e => press(e.currentTarget, () => act("work.seen", { ids: [r.id] }))));
  const first = clock ? h("div", "row-switch", one, clock) : one;
  if (!short) return first;
  const key = q.chat + q.ask.key;
  cards.set(key, workCards.get(key) ?? askCard(q.ask, q.chat));
  return h("div", "work-asks", first, q.who && h("small", "", `${q.who} asks`), cards.get(key), q.rest > 0 && h("p", "small", `${q.rest} more ${q.rest === 1 ? "waits" : "wait"}`));
};
/** Each may stand now where another one was, and then waits before it can be answered. */
const workKeep = (cards, order) => { workCards = cards; if (workOrder !== order) { workOrder = order; cards.forEach(card => card.rest()); } };
const workKeys = rows => rows.map(r => r.id + r.asks?.ask.key).join();
/** What waits for the person, for the top of the chats. */
const workAsks = g => {
  if (!g) return [];
  const cards = new Map(), all = g.rows.map(r => { const e = workRow(g, r, cards); e.classList.add("waits"); e.dataset.id = r.asks?.chat ?? r.id; return e; });
  workKeep(cards, workKeys(g.rows));
  return all;
};
SCREENS.work = {
  tab: "more", live: () => "work",
  top: () => ({ title: "Needs you", back: true }),
  enter: () => { workOrder = ""; },
  draw: d => {
    const cards = new Map(), groups = d.groups ?? [], order = workKeys(groups[0]?.rows ?? []);
    const all = groups.map(g => part(g.name, g.rows.map(r => workRow(g, r, cards)), g.all && g.rows.length > 1 && button("quiet", e => press(e.currentTarget, () => act("work.seen", { ids: g.rows.map(r => r.id) })), "Mark all as seen")));
    workKeep(cards, order);
    return all.flat().length ? all : none("Nothing is running.");
  },
};
