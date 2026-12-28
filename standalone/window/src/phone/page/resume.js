/* What was cut off when Luma ended, at the top of the list of chats. Nothing of it goes on before somebody says so. */

const resumeDo = (kind, word, what, body, label) => {
  const b = button(kind, () => press(b, () => act(`resume.${what}`, body)), word);
  if (label) b.setAttribute("aria-label", label);
  return b;
};
const resumeCard = d => d && h("div", "wait-bar asks cut-card", h("b", "", d.title), h("p", "small", d.why),
  d.rows.map(r => h("div", "row-switch", line(() => open("chat", { id: r.id }), r.title, r.about), r.go && resumeDo("", r.go, "go", { id: r.id }, r.go.replace("Go on", `Go on with ${r.title}`)))),
  h("div", "buttons", d.all && resumeDo("main", d.all, "all"), resumeDo("", "Not now", "later")));
