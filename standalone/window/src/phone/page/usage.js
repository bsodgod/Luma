/* What chats and swarms took. It stands above the limits, on the page that pages.js has. */

const usageNow = { span: "week", by: "folder", took: null, wrong: "", asked: 0 };
const usageAsk = async () => {
  const mine = ++usageNow.asked;
  try { const took = await act("usage.took", { span: usageNow.span }); if (mine === usageNow.asked) Object.assign(usageNow, { took, wrong: "" }); }
  catch (e) { if (mine === usageNow.asked) usageNow.wrong = e.message; }
  if (mine === usageNow.asked && at.at === "usage") draw();
};
const usageParts = parts => parts.map(([color, n]) => { const e = paint(make("i"), color); e.style.flexGrow = n; return e; });
const usageLine = (name, one) => {
  const bar = h("div", "used-bar", usageParts(one.parts));
  bar.style.width = Math.max(1.5, one.part) + "%";
  return h("div", "limit used", h("div", "between", h("span", "", name), h("small", "", one.amount)), h("div", "meter", bar), h("small", "", one.words));
};
const usageChart = took => {
  const every = Math.ceil(took.bars.length / 7);
  const all = h("div", "used-days" + (every === 1 ? " few" : ""), took.bars.map((b, i) => { const bar = h("div", "", usageParts(b.parts)); bar.style.height = (b.part && Math.max(2, b.part)) + "%"; return h("span", "", h("span", "", bar), h("small", "", i % every === 0 && b.short)); }));
  all.setAttribute("role", "img"); all.setAttribute("aria-label", took.bars.filter(b => b.part).map(b => `${b.name}: ${b.words}`).join(". "));
  return all;
};
const usageTook = () => {
  const { took, wrong, span, by } = usageNow, group = took?.groups[by];
  const kinds = [["folder", "Folder"], ["chat", "Chat"], ["swarm", "Swarm"], ["model", "Model"], ["account", "Account"]];
  return part("Chats and swarms",
    pick("How far back", [["today", "Today"], ["week", "7 days"], ["month", "30 days"], ["all", "All"]].map(([id, name]) => ({ id, name })), span, id => { usageNow.span = id; usageAsk(); }),
    wrong ? none(wrong, button("main", usageAsk, "Try again")) : !took ? none("Adding up…") : !took.answers ? none("No answers in this time.") : [
      h("div", "used-sums", figures([["answers", took.answers], ["new", took.input], ["cached", took.cached], ["written", took.output], ["refused", took.refused || null]])),
      usageChart(took),
      h("div", "strip", kinds.map(([id, name]) => { const b = button("chip" + (id === by ? " on" : ""), () => { usageNow.by = id; draw(); }, name); b.setAttribute("aria-pressed", String(id === by)); return b; })),
      group.list.length ? h("div", "limits", group.list.map(one => usageLine(one.name, one)), group.rest && usageLine(group.rest.name, group.rest)) : none("Nothing in this time."),
      took.deleted && h("p", "small", "Without what you deleted from the history."),
    ]);
};
WIPES.push(() => Object.assign(usageNow, { span: "week", by: "folder", took: null, wrong: "", asked: usageNow.asked + 1 }));
{
  const page = SCREENS.usage, limits = page.draw;
  const again = () => { const b = tool("again", "Read again", () => press(b, () => Promise.all([act("account.refresh"), usageAsk()]), "Luma reads it again")); return b; };
  Object.assign(page, { enter: usageAsk, renew: usageAsk, top: () => ({ title: "Usage", back: true, tools: [again()] }), draw: d => [usageTook(), limits(d)] });
}
