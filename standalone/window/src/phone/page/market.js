/* What was added from others: skills and plugins. They stand in the list of skills.js, and each has a screen of its own. */

WIPES.push(() => { mktSeen = null; mktTexts = {}; });

/** What the thing on screen has and what is odd about it, or why nobody knows. The PC reads its files for that, so it comes a little later. */
let mktSeen = null;
/** Its texts that were opened here, by the key of their part. */
let mktTexts = {};

// What it is set to comes first: that can be changed here, and a newer version is taken on the PC.
const mktSign = m => { const word = m.off || m.state === "off" ? "Off" : m.state === "asked" ? "When asked" : m.newer ? "Newer version" : ""; return word && h("span", m.off ? "state asks" : "state", word); };
const mktHas = m => m.skills ? `Plugin, ${many(m.skills, "skill")}` : m.commands ? `Plugin, ${many(m.commands, "command")}` : "Plugin";
const mktAbout = m => m.off ? h("span", "small wait", m.off) : m.what === "plugin" ? mktHas(m) : m.line || (m.state === "off" ? "Skill" : "Does not say when to use it");
const mktRow = m => line(() => open("market", { id: m.id }), m.title, mktAbout(m), { end: mktSign(m) });

/** The box of a new chat with this name in front. What was being written there stays behind it, but not a name alone. */
const mktBegin = (type, was = "") => {
  const old = was.trim();
  return old === type || old.startsWith(type + " ") ? was : `${type} ${/^\/\S*$/.test(old) ? "" : old}`;
};
const mktUse = type => { const next = draft("new"); next.words = mktBegin(type, next.words); open("new"); };

/** Asks before something that this phone cannot take back, and shows what came of it. */
const mktLess = (what, yes, job, words = "") => {
  const mine = at;
  sure(what, `${words} You can only switch it back on the PC.`.trim(), yes, async () => {
    const now = await job();
    if (at === mine) { live = now; last.set(heeds(), now); draw(); }
    return now;
  }, "main");
};

/** One of its texts, which opens below its name. It is a stranger's, so it stands there letter for letter. */
const mktText = (id, p) => {
  const mine = at, t = mktTexts[p.key], show = to => { if (at === mine) { mktTexts[p.key] = to; draw(); } };
  const read = () => { if (t) return show(null); show({}); act("market.text", { id, key: p.key }).then(show, e => show({ wrong: e.message })); };
  const row = line(read, p.name, p.kind, { end: h("span", "state", t ? "Hide" : "Read") });
  row.setAttribute("aria-expanded", String(!!t));
  return [row, t && (t.wrong ? h("p", "small wait", t.wrong) : t.text == null ? h("p", "small", "Loading…") : h("pre", "theirs", t.text)), t?.cut && h("p", "small wait", "This is only the start, because the text is long. All of it is on the PC.")];
};

SCREENS.market = {
  tab: "more", live: a => "market/" + a.id,
  top: () => ({ title: live?.title ?? "Added", back: true }),
  enter: () => {
    const mine = at, seen = to => { if (at === mine) { mktSeen = to; draw(); } };
    mktSeen = null; mktTexts = {};
    act("market.look", { id: mine.id }).then(seen, e => seen({ wrong: e.message }));
  },
  renew: () => { if (!mktSeen || mktSeen.wrong) SCREENS.market.enter(); },
  leave: () => { mktSeen = null; mktTexts = {}; },
  draw: m => {
    if (!m.id) return none("This is gone.");
    const from = [m.name, m.from, m.license].filter(Boolean).join(" · ");
    const more = h("p", "small", "Adding, allowing, switching on again and newer versions are done on the PC.");
    if (m.off) return [h("p", "small", from), h("p", "small wait", `Luma switched it off. ${m.off}`), more];
    const plugin = m.what === "plugin", skills = m.parts.filter(p => p.kind === "skill"), commands = m.parts.filter(p => p.kind === "command");
    const usable = p => p.type && p.when !== "off" && !p.problem;
    const use = p => sure(p.name, p.line || "Does not say when to use it.", "Use in a new chat", () => mktUse(p.type), "main");
    const row = (p, end) => line(usable(p) ? () => use(p) : null, p.kind === "command" ? p.type : p.name, p.problem ? h("span", "small wait", p.problem) : p.line, { end });
    const one = !plugin && skills.find(usable);
    // What it is set to now stands among what a phone may set it to.
    const names = { fits: "When it fits", asked: "Only when I say so", off: "Off" }, all = [...(names[m.state] ? [{ id: m.state, name: names[m.state] }] : []), ...m.can];
    // What works already keeps it.
    const it = `In chats and agents that start from now on, ${plugin ? `all skills of ${m.title} are` : `${m.title} is`}`;
    const to = c => mktLess(c.id === "off" ? "Switch off?" : "Only when you say so?", c.id === "off" ? "Switch off" : "Only when I say so", () => act("market.set", { id: m.id, when: c.id }), c.id === "off" ? `${it} not used any more.` : `${it} used only when you begin with the name.`);
    const parts = h("div", "parts", all.map(c => { const b = button(c.id === m.state ? "on" : "", () => { if (c.id !== m.state) to(c); }, c.name); b.setAttribute("aria-pressed", String(c.id === m.state)); return b; }));
    parts.setAttribute("role", "group"); parts.setAttribute("aria-label", "When it may be used");
    // Until the numbers are there, only what is switched on is known, and the page says so.
    const unsure = !mktSeen ? h("p", "small", "Looking at its files…") : mktSeen.wrong && h("p", "small wait", `Nobody can say now what it has. ${mktSeen.wrong}`);
    const bit = (name, n, on, words, act) => (on || n > 0) && line(null, name, [n, words].filter(Boolean).join(", "), { end: on && act });
    return [
      h("p", "small", from),
      m.gone && h("p", "small wait", "It is not on GitHub any more. What you have goes on working."),
      m.newer && h("p", "small", "There is a newer version. You can look at it on the PC."),
      !plugin && skills[0]?.line && h("p", "soft", skills[0].line),
      !plugin && skills[0]?.problem && h("p", "small wait", skills[0].problem),
      one && h("div", "buttons", button("main wide", () => mktUse(one.type), "Use in a new chat")),
      all.length > 0 && part(plugin ? "All its skills" : "When it may be used", all.length > 1 ? parts : h("p", "small", all[0].name)),
      plugin && part("Skills", skills.map(p => row(p, p.when === "asked" ? h("span", "state", "When asked") : p.when === "off" && h("span", "state", "Off")))),
      part("Commands", commands.map(p => row(p))),
      part("What else it brings",
        bit("Helpers", mktSeen?.helpers, m.helpers, m.helpers ? "on" : "off", button("", () => mktLess("Switch off its helpers?", "Switch off", () => act("market.helpers", { id: m.id, on: false })), "Switch off")),
        bit("Programs", mktSeen?.programs, m.programs, m.programs ? "allowed" : "packed away", button("", () => mktLess("Pack its programs again?", "Pack again", () => act("market.programs", { id: m.id, on: false })), "Pack again")),
        unsure),
      part("What to know about it", (mktSeen?.odd ?? []).map(o => h("p", "small wait", o)), mktSeen?.read && h("p", mktSeen.warns ? "small wait" : "small", mktSeen.read), (mktSeen?.why ?? []).map(w => h("p", "small wait", w))),
      part("Its texts", (mktSeen?.texts ?? []).map(p => mktText(m.id, p))),
      more,
    ];
  },
};
