/* Instructions: what every model always knows, and what some models alone do. */

ICONS.instruct = "M4 5h16v11H9l-5 4zM8 9h8M8 12h5";
MORE.push(["instruct", "Instructions", "instruct", "What models always know, without you saying it again"]);

SCREENS.instruct = {
  tab: "more", live: () => "instruct",
  top: () => ({ title: "Instructions", back: true, tools: [tool("plus", "For some models", () => open("instruct-one", { id: "" }), "main")] }),
  draw: d => [
    h("p", "soft", "They count from your next message, also in open chats."),
    unkept("instruct-one", ([, id]) => id === "0" || d.some?.some(one => one.id === id)),
    part("For every model", line(() => open("instruct-one", { id: "0" }), d.all?.text ? d.all.text.split("\n")[0] : "Nothing yet", d.all?.note || "Tap to write", { kind: "tall-row" })),
    part("For some models", d.some?.length ? d.some.map(one => line(() => open("instruct-one", { id: one.id }), one.names.join(", ") || "No model yet", one.text.split("\n")[0] || "Nothing yet", { kind: "tall-row" })) : none("None yet.", button("main", () => open("instruct-one", { id: "" }), "Write one"))),
    h("div", "row-switch", h("div", "row", h("span", "words", h("b", "", "Helpers and swarms too"), h("small", "whole", "With this off, only the chats you write in get them."))), toggle("Helpers and swarms too", !!d.helpers, on => act("instruct.helpers", { on }))),
  ],
};

/** A model by its name alone: it is the same one on every account. */
const insBare = id => id.split("/").at(-1).toLowerCase();
/** Ticks models, as many as one likes. `now` is changed in place, and `done` hears of each change. */
const insTick = (now, done) => sheet("Which models get it", async body => {
  const find = make("input", "seek"), all = make("div", "models"), has = id => now.findIndex(m => insBare(m) === insBare(id));
  find.type = "search"; find.placeholder = "Search models"; find.setAttribute("aria-label", "Search models");
  all.append(none("Asking for your models…")); put(body, find, all);
  const fill = groups => {
    const words = find.value.toLowerCase().split(/\s+/).filter(Boolean), had = new Set();
    const rows = groups.map(g => part(g.name, g.models.filter(m => !had.has(insBare(m.id)) && had.add(insBare(m.id)) && words.every(w => `${m.id} ${m.title} ${g.name}`.toLowerCase().includes(w))).slice(0, 60).map(m => {
      const on = has(m.id) >= 0;
      const b = line(() => { const i = has(m.id); i >= 0 ? now.splice(i, 1) : now.push(m.id); done(); fill(groups); }, m.name, "", { color: m.color, end: on && icon("check"), kind: on ? "on" : "" });
      b.setAttribute("aria-pressed", String(on)); return b;
    })));
    const list = rows.flat(3);
    all.replaceChildren(...(list.length ? list : [none("No model matches.")]));
  };
  try { const groups = await readModels(); fill(groups); find.oninput = () => fill(groups); } catch (e) { all.replaceChildren(none(e.message)); }
}, { full: true });

SCREENS["instruct-one"] = {
  tab: "more", own: true, live: () => "instruct",
  top: () => ({ title: at.id === "0" ? "For every model" : "For some models", back: true, tools: at.id && at.id !== "0" ? [tool("bin", "Delete", () => { const id = at.id; sure("Delete these instructions?", "These models no longer get them. This cannot be undone.", "Delete", async () => { await act("instruct.remove", { id }); unsaved.delete(place()); setTimeout(() => at.at === "instruct-one" && leave(), 60); }); })] : [] }),
  enter: () => {
    const mine = at, key = place(), me = SCREENS["instruct-one"];
    me.made = false; fill(scroll, none("Loading…"));
    (mine.id ? act("instruct.read", { id: mine.id }) : Promise.resolve({ text: "", models: [], at: "" })).then(one => { if (at === mine) { me.of = one; me.key = key; me.draw(); } }).catch(e => { if (at === mine) unread(e.message, key, me.enter, kept => kept.text); });
  },
  leave: () => { SCREENS["instruct-one"].of = null; }, renew: () => { if (!SCREENS["instruct-one"].of) SCREENS["instruct-one"].enter(); },
  draw: () => {
    const me = SCREENS["instruct-one"], one = me.of, key = me.key, every = at.id === "0";
    if (!one) return;
    // It was changed on the PC since, and nothing was written here.
    const there = every ? live?.all : live?.some?.find(o => o.id === at.id);
    if (at.id && !unsaved.has(key) && there && there.at !== one.at && me.seen !== there.at) { me.seen = there.at; return me.enter(); }
    if (me.made) return;
    me.made = true;
    const now = { text: one.text, models: [...one.models], at: one.at, ...unsaved.get(key) }, old = now.at !== one.at;
    const keep = () => { unsaved.set(key, { ...now, models: [...now.models] }); stop.hidden = false; };
    const box = make("textarea", "paper"), names = h("b", ""), stop = button("", () => discard(key, () => { unsaved.delete(key); if (place() === key) me.enter(); }), "Discard");
    const show = () => { names.textContent = now.models.length ? now.models.map(m => m.split("/").at(-1)).join(", ") : "Choose models"; };
    const save = button("main", async () => {
      const said = await saving(save, () => { if (!every && !now.models.length) throw new Error("Choose at least one model first."); return act("instruct.save", { id: one.id ?? "", ...now }); });
      if (said) { unsaved.delete(key); if (place() === key) leave(); }
    }, "Save");
    stop.hidden = !unsaved.has(key); show();
    box.value = now.text; box.placeholder = every ? "For example: Answer in German. I am new to programming, so explain what you do." : "What should only these models do?"; box.setAttribute("aria-label", "Text"); box.oninput = () => { now.text = box.value; keep(); };
    const which = !every && button("setting", () => insTick(now.models, () => { show(); keep(); }), h("span", "", "Models"), names, icon("down", 16));
    fill(scroll, h("div", "form", old && newer(), which, box, every ? null : h("p", "small", "It counts more than what every model gets."), h("div", "buttons row-buttons", save, stop)));
  },
};
