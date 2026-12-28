
/* Work until: what is checked against the person's conditions, and how it went. */

ICONS.target = "M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18zM12 7.5a4.5 4.5 0 1 0 0 9 4.5 4.5 0 0 0 0-9zM12 12h.01";
MORE.push(["target", "Work until", "done", "What is checked against your conditions"]);

const DNE_STATE = { met: ["done", "Met"], missing: ["failed", "Missing"], unclear: ["dne-unclear", "Not shown"] };
const dneState = l => DNE_STATE[l.state] && h("span", "state " + DNE_STATE[l.state][0], DNE_STATE[l.state][1]);
const dneBusy = w => w.step === "checks" || w.step === "repairs";
const dneSays = w => {
  const round = w.last > 1 ? `, round ${w.round} of ${w.last}` : "";
  if (w.step === "checks") return `${w.who} checks this${round}`;
  if (w.step === "repairs") return `${w.who} does what is missing${round}`;
  if (w.step === "waits") return `Checked when ${w.swarm ? "the swarm" : "the answer"} is done`;
  return w.step === "held" ? "Not checked, because Luma was closed" : w.why;
};
const dneWork = w => {
  const stop = button("", () => press(stop, () => act("done.stop", { id: w.id })), "Stop");
  return h("div", "card dne",
    line(() => open(w.swarm ? "team" : "chat", { id: w.id }), w.title, dneSays(w), dneBusy(w) ? { color: w.color, live: true } : {}),
    w.lines.map(l => line(null, l.text, l.proof, { end: dneState(l) })),
    dneBusy(w) && h("div", "buttons", stop));
};

SCREENS.done = {
  tab: "more", live: () => "done",
  top: () => ({ title: "Work until", back: true }),
  draw: d => {
    const now = d.works.filter(w => w.step !== "over"), old = d.works.filter(w => w.step === "over");
    if (!d.works.length) return none("Conditions are set on the PC, in a chat or on the page of a swarm. Here you see how they are checked, and you can stop it.");
    return [part(old.length && "At work", now.map(dneWork)), part(now.length && "Earlier", old.map(dneWork))];
  },
};
