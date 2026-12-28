/** What an answer knew from before, and what of it is out of date. The PC keeps that, and tells the models. */
const knewLine = (n, at) => button("quiet knew", () => knewSheet(at), icon("vault", 16), `Knew ${n} thing${n === 1 ? "" : "s"} from before`);
const knewSheet = async at => {
  const id = chat();
  let all;
  try { ({ all } = await act("knew.list", { chat: id, at })); } catch (e) { return tell(e.message, true); }
  sheet("What it knew from before", body => knewDraw(body, id, at, all), { full: true });
};
const knewDraw = (body, id, at, all) => {
  const both = all.some(r => r.own) && all.some(r => !r.own);
  const strike = async (r, now) => { const row = await act("knew.strike", { chat: id, at, ref: r.ref, now }); all.splice(all.indexOf(r), 1, row); knewDraw(body, id, at, all); };
  const does = (r, name, now) => { const b = button("quiet", () => press(b, () => strike(r, now)), name); return b; };
  const old = r => button("quiet", () => writing("What is true now?", { rows: 3, value: r.now || "", yes: "Save", hint: "One sentence. Models get it instead.", of: r.ref }, text => { if (!text) throw new Error("Write one sentence."); return strike(r, text); }), r.now ? "Change…" : "Out of date…");
  const row = r => h("div", "card", make("b", "", r.title), h("div", "small", r.about),
    r.became ? h("div", "small", r.became) : r.text && h("div", "soft", r.text.length > 420 ? r.text.slice(0, 420).trimEnd() + " …" : r.text), r.now && make("div", "", r.now), r.note && h("div", "small", r.note),
    h("div", "quiets", !r.gone && old(r), !r.gone && r.never && does(r, "Never use this again", ""), r.struck && does(r, "Use it again", null)));
  const part = (name, rows) => rows.length ? [both && h("h2", "", name), ...rows.map(row)] : [];
  body.replaceChildren(...[...part("With this message", all.filter(r => r.own)), ...part("With earlier messages", all.filter(r => !r.own))].filter(Boolean));
};
