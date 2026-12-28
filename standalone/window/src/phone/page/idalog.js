/* What agents changed in the databases of IDA. */

ICONS.scroll = "M8 3h11a2 2 0 0 1 2 2v3h-4M17 8V5a2 2 0 0 0-2-2M17 8v11a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-1h10v1a2 2 0 0 0 2 2M6 18V5a2 2 0 0 1 2-2M10 8h3M10 12h3";
MORE.push(["scroll", "IDA changes", "idalog", "Names, comments and types that agents set"]);
WIPES.push(() => { idaWords = idaSort = ""; idaList = idaOne = null; });

let idaWords = "", idaSort = "", idaList = null, idaOne = null, idaOf = "", idaWrong = "", idaAsked = 0, idaTimer = 0;

/** Asks the PC for what the list shows. An older answer that comes late is left out. */
const idaRead = async () => {
  const mine = ++idaAsked, was = idaWrong;
  idaWrong = "";
  try { const d = await act("idalog.list", { query: idaWords.trim(), sort: idaSort }); if (mine === idaAsked) { came(was); idaList = d; if (at.at === "idalog") draw(); } }
  catch (e) { if (mine !== idaAsked) return; idaWrong = e.message; if (!idaList && at.at === "idalog") draw(); else tell(e.message, true); }
};
const idaLine = (c, more) => line(() => open("idachange", { id: c.id }), c.title, more.filter(Boolean).join(", "), { end: c.mark && h("span", c.failed ? "state failed" : "state", c.mark) });

SCREENS.idalog = {
  tab: "more", live: () => "idalog",
  top: () => ({ title: "IDA changes", about: live?.folder, back: true }),
  enter: () => { idaRead(); }, renew: () => idaRead(),
  draw: d => {
    // Something was changed since, or the PC shows another folder now.
    const now = `${d.total} ${d.folder}`;
    if (idaList && idaOf !== now) idaRead();
    idaOf = now;
    const busy = d.now.map(n => h("p", "small", n));
    if (!d.folder) return none("No folder is open on the PC. The changes belong to one.");
    if (!d.total) return [busy, none("No agent of this folder changed anything in IDA yet. Each name, comment and type that one sets is listed here.")];
    let find = $("ida-seek");
    if (!find) {
      find = make("input", "seek"); find.id = "ida-seek"; find.type = "search"; find.placeholder = "Search changes"; find.setAttribute("aria-label", "Search changes"); find.value = idaWords;
      find.oninput = () => { calm(); idaWords = find.value; clearTimeout(idaTimer); idaTimer = setTimeout(idaRead, 350); };
    }
    if (!idaList) return [find, awaited(idaWrong, () => { idaRead(); draw(); })];
    const sorts = idaList.sorts.map(([id, name, n]) => {
      const b = button("chip" + (id === idaSort ? " on" : ""), () => { calm(); idaSort = id; draw(); idaRead(); }, `${name} ${n}`);
      b.setAttribute("aria-pressed", String(id === idaSort)); return b;
    });
    const rest = idaList.found - idaList.list.length;
    return [busy, find, h("div", "strip", sorts), idaList.list.map(c => idaLine(c, [c.ea, c.file, when(c.at)])), !idaList.list.length && none("None match."), rest > 0 && h("p", "small end", `${rest} more. Search to see them.`)];
  },
};

SCREENS.idachange = {
  tab: "more", own: true, live: () => "idalog", renew: () => SCREENS.idachange.enter(),
  top: () => ({ title: idaOne?.id === at.id ? idaOne.title : "Change", back: true }),
  enter: () => {
    const mine = at;
    if (idaOne?.id !== mine.id) fill(scroll, none("Loading…"));
    act("idalog.one", { change: mine.id }).then(c => { idaOne = c; if (at === mine) { frame(); SCREENS.idachange.draw(); } }).catch(e => { if (at !== mine) return; if (idaOne?.id === mine.id) tell(e.message, true); else fill(scroll, awaited(e.message, SCREENS.idachange.enter)); });
  },
  draw: () => {
    const c = idaOne;
    if (c?.id !== at.id) return;
    const place = (name, value) => value && line(() => copy(value), value, name, { end: icon("copy", 18) });
    const text = value => h("pre", "ida-text", value);
    // The title has no room for all of a long one.
    const long = value => value.length > 40 || value.includes("\n"), said = value => (long(value) ? text(value) : place("Copy it", value));
    fill(scroll, h("div", "",
      h("p", "small", [c.tool, c.kind, when(c.at)].filter(Boolean).join(", ")),
      c.failed && h("div", "card", h("span", "state failed", "Failed"), c.why && h("p", "", c.why)),
      c.unsure && h("p", "", c.unsure),
      part("Where", place("Address", c.ea), place("Offset", c.offset), line(null, c.file, "Database")),
      c.before && part("Before", said(c.before)),
      c.new && part("Set to", said(c.new)),
      c.hints.map(hint => h("p", "small", hint)),
      c.was.length > 0 && part("What changed in IDA while it ran", c.was.map(([where, what]) => line(null, what, where)), c.more > 0 && h("p", "small end", `${c.more} more`)),
      c.code && part("The script", text(c.code)),
      part("Who", line(c.open ? () => open("chat", { id: c.open }) : null, c.chat, c.agent)),
      part("Also set at this address", c.others.map(o => idaLine(o, [when(o.at), o.chat]))),
      c.reply.trim() && part("What IDA answered", text(c.reply))));
  },
};
