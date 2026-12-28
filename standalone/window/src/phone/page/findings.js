
/* Findings: what chats found out about programs. */

ICONS.crosshair = "M12 5a7 7 0 1 0 0 14 7 7 0 0 0 0-14zM12 2v6M12 16v6M2 12h6M16 12h6";
MORE.push(["crosshair", "Findings", "findings", "What chats found out about programs"]);
WIPES.push(() => { fndWords = fndWhich = ""; fndList = fndOne = null; });

const FND_WHICH = [["", "All"], ["guess", "Guesses"], ["checked", "Checked"], ["wrong", "Wrong"], ["doubt", "Doubted"]];
let fndWords = "", fndWhich = "", fndList = null, fndOne = null, fndOf = "", fndWrong = "", fndAsked = 0, fndTimer = 0;

/** Asks the PC for what the list shows. An older answer that comes late is left out. */
const fndRead = async () => {
  const mine = ++fndAsked, was = fndWrong;
  fndWrong = "";
  try { const d = await act("findings.list", { query: fndWords.trim(), status: fndWhich }); if (mine === fndAsked) { came(was); fndList = d; if (at.at === "findings") draw(); } }
  catch (e) { if (mine !== fndAsked) return; fndWrong = e.message; if (!fndList && at.at === "findings") draw(); else tell(e.message, true); }
};
const fndSaid = { guess: ["", "Guess"], checked: ["done", "Checked"], wrong: ["failed", "Wrong"], doubt: ["asks", "Doubted"] };
const fndState = f => h("span", "state " + (fndSaid[f.state]?.[0] ?? ""), fndSaid[f.state]?.[1]);

SCREENS.findings = {
  tab: "more", live: () => "findings",
  top: () => ({ title: "Findings", about: live?.folder, back: true }),
  enter: () => { fndRead(); }, renew: () => fndRead(),
  draw: d => {
    // Something was written down on the PC, or it shows another folder now. The list itself can be ahead of that.
    const now = `${d.total} ${d.folder} ${d.changed}`;
    if (fndList && fndOf !== now) fndRead();
    fndOf = now;
    if (!d.folder) return none("No folder is open on the PC. Findings belong to one.");
    if (!d.total) return none("Nothing is written down here yet. When a chat finds out where something is in a program, it writes that down, and every later chat knows it.");
    let find = $("fnd-seek");
    if (!find) {
      find = make("input", "seek"); find.id = "fnd-seek"; find.type = "search"; find.placeholder = "Search findings"; find.setAttribute("aria-label", "Search findings"); find.value = fndWords;
      find.oninput = () => { calm(); fndWords = find.value; clearTimeout(fndTimer); fndTimer = setTimeout(fndRead, 350); };
    }
    if (!fndList) return [find, awaited(fndWrong, () => { fndRead(); draw(); })];
    const which = FND_WHICH.filter(([id]) => id !== "doubt" || fndList.counts.doubt || fndWhich === id).map(([id, name]) => {
      const b = button("chip" + (id === fndWhich ? " on" : ""), () => { calm(); fndWhich = id; draw(); fndRead(); }, `${name} ${fndList.counts[id]}`);
      b.setAttribute("aria-pressed", String(id === fndWhich)); return b;
    });
    const rest = fndList.found - fndList.list.length;
    return [find, h("div", "strip", which),
      fndList.list.map(f => line(() => open("finding", { id: f.id }), f.name, [f.kind, f.place, f.old && "older build"].filter(Boolean).join(", "), { end: f.state !== "guess" && fndState(f) })),
      !fndList.list.length && none("None match."), rest > 0 && h("p", "small end", `${rest} more. Search to see them.`)];
  },
};

SCREENS.finding = {
  tab: "more", own: true, live: () => "findings", renew: () => SCREENS.finding.enter(),
  top: () => ({ title: fndOne?.id === at.id ? fndOne.name : "Finding", back: true }),
  enter: () => {
    const mine = at;
    if (fndOne?.id !== mine.id) fill(scroll, none("Loading…"));
    act("findings.one", { finding: mine.id }).then(f => { fndOne = f; if (at === mine) { frame(); SCREENS.finding.draw(); } }).catch(e => { if (at !== mine) return; if (fndOne?.id === mine.id) tell(e.message, true); else fill(scroll, awaited(e.message, SCREENS.finding.enter)); });
  },
  draw: () => {
    const f = fndOne;
    if (f?.id !== at.id) return;
    // Something in the book was changed since this was read.
    if (live && (f.changed ??= live.changed) !== live.changed) { f.changed = live.changed; SCREENS.finding.enter(); }
    const place = (name, value) => value && line(() => copy(value), value, name, { end: icon("copy", 18), kind: "fnd-place" });
    const mark = (status, words, why) => act("findings.mark", { finding: f.id, status, why }).then(now => { fndOne = now; if (at.id === f.id) SCREENS.finding.draw(); tell(words); });
    const right = button(f.yours && f.status === "checked" ? "" : "main", () => press(right, () => (f.yours && f.status === "checked" ? mark("guess", "It is a guess again", "") : mark("checked", "Checked by you", ""))), f.yours && f.status === "checked" ? "Take that back" : "It is right");
    const wrong = f.status === "wrong" ? button("", () => press(wrong, () => mark("guess", "It is a guess again", "")), "It is not wrong") : button("", () => writing("What is wrong with it?", { rows: 3, yes: "Mark as wrong", hint: "In a few words. Models read it." }, async why => { await mark("wrong", "Marked as wrong", why); return {}; }), "It is wrong");
    fill(scroll, h("div", "",
      h("p", "small", [f.kind, `found by ${f.by}`, when(f.at)].filter(Boolean).join(", ")),
      markdown(f.claim),
      f.status !== "guess" && h("div", "card", h("span", "state " + (f.status === "wrong" ? "failed" : "done"), f.says), f.why && markdown(f.why)),
      f.doubt && h("div", "card", h("span", "small wait", `${f.doubter} says that this is wrong`), markdown(f.doubt)),
      part("Where", line(null, f.program, f.build || "build unknown", {}), place("Place", f.place), place("Offset", f.rva), place("Address, image base unknown", f.seen), f.old && h("p", "small", `This is about an older build than ${f.newest}, the newest one here. It can be somewhere else there.`)),
      part("What shows it", f.proof ? markdown(f.proof) : h("p", "small", "Nothing was given.")),
      part("What happened to it", f.log.map(l => h("p", "small", l))),
      h("div", "buttons row-buttons", right, wrong)));
  },
};
