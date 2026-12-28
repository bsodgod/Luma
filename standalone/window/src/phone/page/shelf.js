
/* The shelf: what the answers of every folder made. */

ICONS.shelf = "M4 4h5v16H4zM9 4h5v16H9zM15.5 5.2l4-1 3 15.3-4 1z";
MORE.push(["shelf", "Shelf", "shelf", "Pictures, tables and files from answers"]);
WIPES.push(() => { shelfWords = shelfPick = ""; shelfList = null; shelfSeen.clear(); });

let shelfWords = "", shelfPick = "", shelfList = null, shelfOf = "", shelfWrong = "", shelfAsked = 0, shelfTimer = 0;
/** Small pictures that are here already, by the number of the thing. */
const shelfSeen = new Map();
const SHELF_PICKS = [["", "All"], ["pictures", "Pictures"], ["tables", "Tables"], ["files", "Files"], ["starred", "Starred"]];

/** Asks the PC for what the list shows. An older answer that comes late is left out. */
const shelfRead = async () => {
  const mine = ++shelfAsked, was = shelfWrong;
  shelfWrong = "";
  try { const d = await act("shelf.list", { query: shelfWords.trim(), pick: shelfPick }); if (mine === shelfAsked) { came(was); shelfList = d; if (at.at === "shelf") draw(); } }
  catch (e) { if (mine !== shelfAsked) return; shelfWrong = e.message; if (!shelfList && at.at === "shelf") draw(); else tell(e.message, true); }
};

/** Small pictures come once they can be seen, one after the other. */
let shelfNext = Promise.resolve();
const shelfWatch = new IntersectionObserver(all => { for (const { target: b, isIntersecting } of all) if (isIntersecting) { shelfWatch.unobserve(b); shelfNext = shelfNext.then(b.read).catch(() => {}); } }, { root: scroll, rootMargin: "200px" });
const shelfPicture = i => {
  const small = make("img");
  small.alt = "";
  if (shelfSeen.has(i.id)) { small.src = shelfSeen.get(i.id); return small; }
  const place = h("span", "", icon("photo"));
  place.read = async () => {
    if (!place.isConnected) return;
    const { data } = await act("shelf.picture", { id: i.id, small: true });
    shelfSeen.set(i.id, data); small.src = data; place.replaceWith(small);
  };
  shelfWatch.observe(place);
  return place;
};
const shelfTable = (i, rows) => {
  const cells = (row, tag) => h("tr", "", row.map(c => make(tag, c.length > 12 ? "long" : "", c)));
  return h("table", "", h("thead", "", cells(i.columns, "th")), h("tbody", "", rows.map(r => cells(r, "td"))));
};
const shelfTile = i => {
  const ending = i.name.includes(".") ? "." + i.name.split(".").pop().toLowerCase() : "";
  const view = i.kind === "picture" ? shelfPicture(i) : i.kind === "file" ? h("b", "", ending) : shelfTable({ columns: i.columns.slice(0, 2) }, i.rows.slice(0, 4).map(r => r.slice(0, 2)));
  const tile = button("shelf-tile", () => shelfOpen(i), h("span", "shelf-view", view), h("span", "shelf-name", i.name), h("small", "", [i.folder, when(i.at)].filter(Boolean).join(", ")));
  tile.setAttribute("aria-label", `${i.name}, ${i.kind === "picture" ? "picture" : i.kind === "file" ? "file" : "table"}`);
  return tile;
};

const shelfOpen = i => sheet(i.name, async body => {
  const star = button("quiet", () => press(star, async () => { await act("shelf.star", { id: i.id, on: !i.star }); i.star = !i.star; words(); shelfRead(); }));
  const words = () => fill(star, i.star ? "Take the star away" : "Give it a star");
  const about = h("p", "small", [i.model, i.folder, when(i.at)].filter(Boolean).join(", "));
  words();
  if (i.kind === "file") return put(body, about, h("p", "", "This file is on the PC. Open it there."), h("div", "quiets", star));
  put(body, none("Loading…"));
  try {
    if (i.kind === "picture") {
      const big = make("img", "big"); big.src = (await act("shelf.picture", { id: i.id })).data; big.alt = i.name;
      return fill(body, about, big, h("div", "quiets", star));
    }
    const all = await act("shelf.one", { id: i.id });
    fill(body, about, h("div", "wide shelf-table", shelfTable(all, all.rows.slice(0, 500))), all.rows.length > 500 && h("p", "small end", `${all.rows.length - 500} more rows are on the PC.`), h("div", "quiets", star));
  } catch (e) { fill(body, none(e.message)); }
}, { full: true });

SCREENS.shelf = {
  tab: "more", live: () => "shelf",
  top: () => ({ title: "Shelf", back: true }),
  enter: () => { shelfRead(); }, renew: () => shelfRead(),
  draw: d => {
    // Something new came since.
    const now = `${d.total} ${d.last}`;
    if (shelfList && shelfOf !== now) shelfRead();
    shelfOf = now;
    if (!shelfList) return awaited(shelfWrong, () => { shelfRead(); draw(); });
    if (!shelfList.total) return none("Pictures, tables, charts and reports that an answer makes are kept here. Ask a chat for one.");
    let find = $("shelf-seek");
    if (!find) {
      find = make("input", "seek"); find.id = "shelf-seek"; find.type = "search"; find.placeholder = "Search the shelf"; find.setAttribute("aria-label", "Search the shelf"); find.value = shelfWords;
      find.oninput = () => { calm(); shelfWords = find.value; clearTimeout(shelfTimer); shelfTimer = setTimeout(shelfRead, 350); };
    }
    const picks = SHELF_PICKS.map(([id, name]) => {
      const b = button("chip" + (id === shelfPick ? " on" : ""), () => { calm(); shelfPick = id; draw(); shelfRead(); }, name);
      b.setAttribute("aria-pressed", String(id === shelfPick)); return b;
    });
    const rest = shelfList.found - shelfList.items.length;
    return [find, h("div", "strip", picks), h("div", "shelf-tiles", shelfList.items.map(shelfTile)), !shelfList.items.length && none(shelfWords.trim() ? "Nothing here matches." : "Nothing here yet."), rest > 0 && h("p", "small end", `${rest} more. Search to see them.`)];
  },
};
