/* An old chat from Claude Code or Codex, to read. Only the search leads here. */

SCREENS.bringin = {
  tab: "chats", own: true,
  top: () => ({ title: old?.title ?? "", about: old?.about ?? "", back: true }),
  enter: () => { old = null; fill(scroll, none("Loading…")); readOld({ turn: Number(at.path) }); },
  leave: () => { old = null; }, renew: () => { if (!old) SCREENS.bringin.enter(); },
  draw: () => {},
};
let old = null;
WIPES.push(() => { old = null; });
const readOld = async (part, end) => {
  const mine = at;
  try {
    const got = await act("bringin.read", { chat: mine.id, ...part });
    if (at !== mine) return;
    old = got; frame(); drawOld();
    scroll.scrollTop = end ? scroll.scrollHeight : 0;
  } catch (e) { if (at === mine) { if (old) throw e; fill(scroll, awaited(e.message, SCREENS.bringin.enter)); } }
};
const drawOld = () => {
  const before = old.from, after = old.all - before - old.messages.length, size = 10;
  const more = (n, which, part, end) => { const b = button("quiet", () => press(b, () => readOld(part, end)), `Show ${which} messages (${n})`); return b; };
  fill(scroll, ...[
    before > 0 && more(before, "earlier", { from: Math.max(0, before - size) }, true),
    ...old.messages.map(m => h("section", "", m.me && make("div", "me", m.me), paint(h("div", "it", make("div", "who", m.model), m.steps && make("div", "small", m.steps), m.reply && markdown(m.reply), m.end && make("div", "small", m.end)), m.color))),
    after > 0 && more(after, "later", { from: before + old.messages.length }),
  ].filter(Boolean));
};
