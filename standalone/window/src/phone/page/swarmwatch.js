/* A swarm in hand while it works: tell its agents something, and see which one is stuck and which two change the same file. */

/** Where the person writes it. The PC says what stands on the page, and what will happen with the words. */
const watchTell = (d, a) => {
  const { title, about, yes } = a ? a.watch.tell : d.watch.tell;
  writing(title, { of: a?.who, hint: about, yes, rows: 4, value: a?.watch.late || "" }, text => act("swarmwatch.tell", { id: d.id, ...(a && { who: a.who }), yes, text }));
};

const watchSaid = (who, w) => h("p", "small watch-said", h("span", "", `${who}: ${w.text}`), h("span", w.lost ? "wait" : "", `\u00b7 ${w.far}`));

/** What was said to an agent, and the buttons for it. */
const watchWords = a => a.watch.said.map(w => watchSaid("You", w));
const watchButtons = (d, a) => a.watch.tell && h("div", "buttons row-buttons",
  a.watch.nudge && (() => { const e = button("", () => press(e, () => act("swarmwatch.nudge", { id: d.id, who: a.who })), "Nudge"); return e; })(),
  button("", () => watchTell(d, a), a.watch.label));

{
  const team = SCREENS.team.draw;
  SCREENS.team.draw = d => {
    const all = team(d);
    if (d.gone) return all;
    const w = d.watch, key = `${d.id}/notes`, wide = opened_.has(key);
    const clash = c => {
      const e = c.tell && button("", () => press(e, () => act("swarmwatch.warn", { id: d.id, file: c.file })), c.tell);
      return h("div", "wait-bar" + (c.tell ? " asks" : ""), h("p", "", c.text), c.known && h("p", "small", "They know."), e && h("div", "buttons", e));
    };
    const notes = w.notes.length > 0 && button("quiet", () => { wide ? opened_.delete(key) : opened_.add(key); draw(); }, `Notes between the agents \u00b7 ${w.noted}`);
    if (notes) notes.setAttribute("aria-expanded", String(wide));
    all.splice(-1, 0,
      w.said.map(s => watchSaid("You to all", s)), w.clashes.map(clash), w.clashes.length > 0 && h("p", "small", "What commands change is not seen here."),
      (w.tell || notes) && h("div", "quiets", w.tell && button("quiet", () => watchTell(d), "Tell all\u2026"), notes), wide && w.noted > w.notes.length && h("p", "small", "The latest ones. The older ones are on the PC."), wide && w.notes.map(n => h("p", "watch-note", h("small", "", n.by), n.text)));
    return all;
  };
}
