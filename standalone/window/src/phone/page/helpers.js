/* What works in a chat besides its model: the helpers it started, and commands that take long. */

const helpersBar = h("div", "going");
helpersBar.hidden = true;
$("strip").before(helpersBar);
const helpersHere = () => at.at === "chat" && live?.all || [];
const helpersDraw = () => {
  const all = helpersHere(), busy = all.filter(a => a.works), of = kind => { const n = busy.filter(a => a.kind === kind).length; return n && many(n, kind); };
  const words = !busy.length ? "The helpers are done" : busy.length === 1 ? [busy[0].name, busy[0].now].filter(Boolean).join(": ") : [of("helper"), of("command")].filter(Boolean).join(" and ") + " at work";
  helpersBar.hidden = !all.length;
  if (all.length) fill(helpersBar, button("note", helpersSheet, icon("swarm", 16), h("span", "", words), icon("next", 14)));
};
const helpersSheet = () => sheet("At work", (body, one) => {
  const id = chat();
  one.redraw = () => {
    const all = chat() === id ? helpersHere() : [];
    fill(body, all.length ? all.map(a => {
      const stop = a.stops && tool("stop", `Stop ${a.name}`, () => press(stop, () => act("helpers.stop", { chat: id, id: a.id })));
      const e = line(null, a.name, a.now, { color: a.color, live: a.works, end: stop });
      if (a.tone) e.querySelector("small").className = a.tone;
      return e;
    }) : none("Nothing is at work any more."));
  };
  one.redraw();
});
/** The helpers of an answer with their latest words, while they work and after. */
const crewCard = (all, id) => {
  const busy = all.filter(a => a.works).length;
  const card = h("div", "card crew", h("small", "soft", `${many(all.length, "helper")}, ${busy ? `${busy} at work` : "all have ended"}`));
  for (const a of all) card.append(line(() => crewSheet(a, id), a.name, [a.how, a.last].filter(Boolean).join(": "), { color: a.color, live: a.works }));
  return card;
};
/** All that one said and did. While it works, there is more every few seconds. */
const crewSheet = (a, id) => sheet(a.name, (body, one) => {
  const words = h("div", "crew-words", h("p", "small", "Loading…"));
  body.append(h("p", "small", a.model), words);
  const read = async () => {
    if (!body.isConnected) return;
    let next = 2500;
    try {
      const got = await act("helpers.said", { chat: id, id: a.id });
      if (!got.read) next = 700;
      else {
        const low = body.scrollHeight - body.scrollTop - body.clientHeight < 60;
        const stop = got.stops && button("", () => press(stop, () => act("helpers.stop", { chat: id, id: a.id })), "Stop this helper");
        fill(words, got.parts.map(p => p.kind === "said" ? markdown(p.text) : p.kind === "told" ? h("div", "me", p.text) : p.kind === "thought" ? h("div", "thought", p.text) : p.kind === "wrong" ? h("div", "bad", p.text) : h("div", "step" + (p.ok === false ? " failed" : ""), h("code", "", p.text), p.ok === false && " (failed)")), !got.parts.length && h("p", "small", got.works ? "It has not said anything yet." : "OMP kept nothing of what it said."), got.works && h("div", "busy", "Working"), stop);
        if (low) body.scrollTop = body.scrollHeight;
        if (!got.works) return;
      }
    } catch (e) { fill(words, h("p", "bad", e.message)); return; }
    setTimeout(read, next);
  };
  setTimeout(read, 0);
}, { full: true });
{
  const { draw, leave } = SCREENS.chat;
  Object.assign(SCREENS.chat, { live: a => `helpers/${a.id}`, draw: () => { helpersDraw(); draw(); }, leave: () => { helpersBar.hidden = true; leave(); } });
}
