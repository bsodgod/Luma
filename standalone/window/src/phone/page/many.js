/* Long lists: one job, done for every item by many agents. A phone sees how far they are, and can stop them. */

ICONS.table = "M4 5h16v14H4zM4 10h16M10 5v14";
MORE.push(["table", "Long lists", "many", "One job, done for every item of a list"]);

workPages.many = "manylist";

const manyColor = { done: "done", failed: "failed", refused: "failed", missing: "failed" };
const manyDo = (d, w) => button(w.main ? "main" : "", e => press(e.currentTarget, () => act(`many.${w.what}`, { list: d.id, name: w.name })), w.name);
/** How far it is. The meter of the limits would turn red near its end. */
const manyMeter = d => { const m = h("div", "meter", make("i")); m.firstChild.style.width = `${Math.round((100 * d.over) / Math.max(d.all, 1))}%`; m.setAttribute("aria-hidden", "true"); return m; };
/** What a list waits for, with what can be done about it. */
const manyBar = d => d.text && h("div", "card", h("p", d.needs ? "wait" : "", d.text), d.note && h("p", "small", d.note), d.ways.length > 0 && h("div", "buttons", d.ways.map(w => manyDo(d, w))));

SCREENS.many = {
  tab: "more", live: () => "many",
  top: () => ({ title: "Long lists", back: true }),
  draw: d => {
    const one = l => line(() => open("manylist", { id: l.id }), l.title, h("span", "", l.folder, ", ", l.far, l.wrong && ", ", l.wrong && h("span", "state failed", l.wrong)), { color: l.color, live: l.works, end: l.needs && h("span", "state asks", "waits") });
    return d.lists?.length ? d.lists.map(one) : none("No list is at work. Start one on the PC, on the page Long list.");
  },
};

SCREENS.manylist = {
  tab: "more", live: () => `many/${at.id}`,
  top: () => ({ title: live?.title ?? "Long list", about: live?.folder, back: true }),
  draw: d => {
    if (!d.id) return none("This list is not open on the PC any more.");
    const row = r => {
      const said = r.cells.map((c, i) => c && h("span", "", h("span", "small", `${d.columns[i]}: `), c)).filter(Boolean);
      return h("div", "many-row", h("div", "", h("b", "", r.item), r.state !== "done" && h("span", `state ${manyColor[r.state] ?? ""}`, r.state)), said.map(s => h("p", "", s)), !said.length && r.note && h("p", "small", r.note));
    };
    const buttons = [d.pauses && manyDo(d, { what: "pause", name: "Pause" }), d.stops && manyDo(d, { what: "stop", name: "Stop" })].filter(Boolean);
    return [h("p", "small many-far", d.far, d.wrong && ` · ${d.wrong}`), manyMeter(d), manyBar(d), buttons.length > 0 && h("div", "buttons row-buttons", buttons),
      d.rows.length > 0 && part(d.rows.length < d.over ? `The last ${d.rows.length}` : "Done so far", d.rows.map(row))];
  },
};
