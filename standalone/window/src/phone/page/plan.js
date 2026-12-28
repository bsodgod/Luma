/* The plan of a swarm before it starts: seen here, started or stopped here, and an agent's task and route changed. */

/** Whose plans it would use, and how much. */
const planShares = d => h("div", "plan-shares", h("small", "", `About ${d.plan.answers.reduce((n, a) => n + a.n, 0)} answers with the lead's at the end`),
  d.plan.answers.map(a => paint(h("div", "", make("i", "ray"), h("span", "", `${a.n} by ${a.name}`), h("small", "", a.left)), a.color)));

/** An agent of the plan, and what can be changed about it. */
const planAgent = (d, a) => {
  const key = `${d.id}/${a.who}`, wide = opened_.has(key), draft = d.plan.draft, change = what => act("team.change", { id: d.id, who: a.who, draft, ...what });
  const quoted = titles => titles.map(t => `\u201c${t}\u201d`).join(", ");
  const b = line(() => { wide ? opened_.delete(key) : opened_.add(key); draw(); }, a.title, a.model ? `${a.route}, ${a.model}` : `The route ${a.route} has no model now`, { color: a.color, end: !a.model && ended("failed", "No model") });
  b.setAttribute("aria-expanded", String(wide));
  const lost = a.lost.length > 0 && h("p", "small plan-lost", `No longer waits for ${quoted(a.lost)}`);
  if (!wide) return [b, lost];
  // Its number moves when another one is taken out. Titles stay, but two may have the same.
  const same = d.agents.filter(o => o.title === a.title).length > 1;
  const task = () => writing("What this agent should do", { of: same ? `${a.title}/${a.who}` : a.title, value: a.task, label: "Task", rows: 9 }, text => { if (!text) throw new Error("Say what this agent should do."); return change({ task: text }); });
  const route = () => choose("Route", d.plan.routes.map(r => ({ ...r, about: [r.model, r.paid && "costs extra, by API key"].filter(Boolean).join(", ") })), a.model ? a.route : "", to => change({ route: to }).then(() => true));
  return [b, paint(h("div", "inside", h("p", "soft", a.task), a.after.length > 0 && h("p", "small", `After ${quoted(a.after)}`), lost, h("div", "buttons", button("", task, "Change the task"), button("", route, "Change the route"))), a.color)];
};

const planAgain = d => writing("Plan again, but\u2026", { label: "What should be different?", yes: "Plan again", rows: 5, hint: "Fewer agents, and leave the tests to me." }, text => act("team.plan", { id: d.id, draft: d.plan.draft, text }));

/** In the form for a new swarm: it works in a copy, and the person applies what they like of it. */
const apartSwitch = (now, usual, set) => h("div", "between plan-first", h("span", "", "Work in a copy"), toggle("Work in a copy", now.apart ?? usual, async on => set({ apart: on })));

/** In the form for a new swarm. The PC says from which size on it is the usual thing. */
const planSwitch = (now, usual, set) => {
  const e = h("div", "between plan-first", h("span", "", "Show me the plan first"), toggle("Show me the plan first", now.plan_first ?? usual.includes(now.size), async on => set({ plan_first: on })));
  e.fresh = () => e.lastChild.setAttribute("aria-checked", String(now.plan_first ?? usual.includes(now.size)));
  return e;
};
