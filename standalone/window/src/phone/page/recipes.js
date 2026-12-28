/* Recipes: texts with blanks to fill in. What comes of one goes to the form that its message or swarm has anyway. */

ICONS.recipes = "M12 20h9M16.5 3.5a2.1 2.1 0 0 1 3 3L8 18l-4 1 1-4z";
MORE.push(["recipes", "Recipes", "recipes", "Texts you fill in and send"]);
WIPES.push(() => { rcpValues = {}; });

/** What was filled in so far, by recipe. */
let rcpValues = {};

SCREENS.recipes = {
  tab: "more", live: () => "recipes",
  top: () => ({ title: "Recipes", back: true }),
  draw: d => d.list.length ? d.list.map(r => line(() => open("recipe", { id: r.name }), r.name, r.about || r.text.split("\n")[0], { end: r.swarm && h("span", "state", "Swarm") })) : none("No recipes yet. A recipe is a message you send again and again, with blanks for what differs. Write one on the PC, on the page Skills and plugins."),
};

SCREENS.recipe = {
  tab: "more", own: true, live: () => "recipes",
  top: () => ({ title: at.id, back: true }),
  enter: () => { fill(scroll, none("Loading…")); SCREENS.recipe.made = false; },
  draw: () => {
    // What is being typed stays, whatever the PC says meanwhile.
    if (SCREENS.recipe.made || !live?.list) return;
    SCREENS.recipe.made = true;
    const r = live.list.find(r => r.name === at.id);
    if (!r) return fill(scroll, none("This recipe is gone."));
    // The recipe may be another one by now than when this was filled in.
    const was = rcpValues[r.name] ?? {};
    const values = rcpValues[r.name] = Object.fromEntries(r.blanks.map(b => [b.key, b.kind === "choice" && !b.options.includes(was[b.key]) ? b.first : was[b.key] ?? b.first]));
    const use = button("main wide", async () => {
      const said = await press(use, () => act("recipes.fill", { name: r.name, values }));
      if (!said?.text) return;
      delete rcpValues[r.name];
      if (said.swarm) { planNew(said.text, { size: said.size, mode: said.mode }); return open("team-new"); }
      const next = draft("new");
      next.words = rcpOver(said.text, next.words);
      open("new");
    }, r.swarm ? "On to the swarm" : "Put into a new chat");
    fill(scroll, h("div", "form rcp", r.about && h("p", "soft", r.about), r.blanks.map(b => rcpField(b, values)), use, part("The text", h("p", "soft", r.text))));
  },
};

/** What was being written there stays, under the text. Put there again, the text still stands there once. */
const rcpOver = (text, was = "") => !text || was === text || was.startsWith(text + "\n\n") ? was : was ? `${text}\n\n${was}` : text;

const rcpField = (b, values) => {
  const name = b.must ? b.label : `${b.label} (may stay empty)`;
  if (b.kind === "choice") {
    const e = button("setting", () => choose(b.label, b.options.map(o => ({ id: o, name: o })), values[b.key], id => { values[b.key] = id; e.firstChild.textContent = id; e.setAttribute("aria-label", `${b.label}: ${id}`); return true; }), h("b", "", values[b.key]), icon("down", 16));
    e.setAttribute("aria-label", `${b.label}: ${values[b.key]}`);
    return h("div", "field", h("div", "label", b.label), e);
  }
  const e = make(b.kind === "long" ? "textarea" : "input");
  if (b.kind === "long") e.rows = 4;
  e.value = values[b.key]; e.autocomplete = "off"; e.setAttribute("aria-label", name);
  if (b.kind === "file" || b.kind === "folder") e.placeholder = "Its path in the folder, like src/main.rs";
  e.oninput = () => { values[b.key] = e.value; };
  return h("div", "field", h("div", "label", name), e);
};
