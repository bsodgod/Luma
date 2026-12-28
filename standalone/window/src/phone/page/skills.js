/* Skills: what models know how to do, and when they may use it. */

ICONS.skills = "M12 6.5C10.5 5 8 4.5 3 4.5v14c5 0 7.5 .5 9 2 1.5-1.5 4-2 9-2v-14c-5 0-7.5 .5-9 2zM12 6.5v14";
MORE.push(["skills", "Skills, plugins", "skills", "What models know how to do, and when they may"]);
WIPES.push(() => { sklWords = ""; sklOne = null; });

let sklWords = "", sklOne = null;
const sklState = s => s.broken ? h("span", "state asks", "Not used") : s.when !== "fits" && h("span", "state", s.when === "off" ? "Off" : "When asked");

SCREENS.skills = {
  tab: "more", live: () => "skills",
  top: () => ({ title: "Skills, plugins", back: true }),
  draw: d => {
    const added = d.added ?? [];
    if (!d.list.length && !added.length) return none(d.wrong || (d.read ? "No skills yet. A skill tells models how to do one thing the way you want it. Write one on the PC, on the page Skills, plugins." : "Loading…"));
    let find = $("skl-seek");
    if (!find) {
      find = make("input", "seek"); find.id = "skl-seek"; find.type = "search"; find.placeholder = "Search skills"; find.setAttribute("aria-label", "Search skills"); find.value = sklWords;
      find.oninput = () => { sklWords = find.value; draw(); };
    }
    const words = sklWords.trim().toLowerCase().split(/\s+/), has = (...all) => words.every(w => all.join(" ").toLowerCase().includes(w));
    const all = d.list.filter(s => has(s.name, s.line)), theirs = added.filter(m => has(m.title, m.name, m.line, m.from));
    const groups = [...new Set(all.map(s => s.from))];
    return [find, d.wrong && h("p", "small wait", d.wrong), part("Added", theirs.map(mktRow)), groups.map(from => part(from, all.filter(s => s.from === from).map(s => line(() => open("skill", { id: s.name }), s.name, s.line || "Does not say when to use it", { end: sklState(s) })))), !all.length && !theirs.length && none("None match.")];
  },
};

SCREENS.skill = {
  tab: "more", own: true, live: () => "skills", renew: () => SCREENS.skill.enter(),
  top: () => ({ title: at.id, back: true }),
  enter: () => {
    const mine = at;
    if (sklOne?.name !== mine.id) fill(scroll, none("Loading…"));
    act("skills.one", { name: mine.id }).then(s => { sklOne = s; if (at === mine) SCREENS.skill.draw(); }).catch(e => { if (at !== mine) return; if (sklOne?.name === mine.id) tell(e.message, true); else fill(scroll, awaited(e.message, SCREENS.skill.enter)); });
  },
  draw: () => {
    const s = sklOne;
    if (s?.name !== at.id) return;
    const set = (to, b) => press(b, () => act("skills.set", { name: s.name, when: to }).then(now => { sklOne = { ...s, ...now }; })).then(() => { if (at.id === s.name) SCREENS.skill.draw(); });
    const [told, whole] = s.size.map(n => n.toLocaleString("en"));
    fill(scroll, h("div", "",
      h("p", "small", s.when === "fits" ? `${s.from}, ${told} tokens in every chat, ${whole} when it is read` : `${s.from}, ${whole} tokens when it is read`),
      !s.broken && s.can.length > 1 && pick("When it may be used", s.can, s.when, set),
      s.problem && h("p", "small" + (s.broken ? " wait" : ""), s.problem),
      s.programs > 0 && h("p", "small wait", `Brings ${many(s.programs, "program")}. A model may run ${s.programs > 1 ? "them" : "it"}, and asks you first unless it has Full access.`),
      s.line && part("When to use it", h("p", "soft", s.line)),
      part("What to do", s.body ? markdown(s.body) : h("p", "small", "It has no text."), s.cut && h("p", "small wait", "This is only the start, because the text is long. All of it is on the PC.")),
      (s.files.length > 0 || s.more) && part("Other files", s.files.map(([name, size]) => line(null, name, size)), s.more && h("p", "small", "There are more files than these."))));
  },
};
