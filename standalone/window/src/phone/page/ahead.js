/* Plan first: the switch at the box, and the plan of a chat, with the person's yes to it. */

/** On the page "Needs you", its line opens the chat. */
workPages.ahead = "chat";
const aheadLine = p => `The plan is ready: ${many(p.steps.filter(s => !s.off).length, "step")}`;
/** Behind the plus. A new chat has no say from the PC yet, and some chats cannot plan. */
const aheadSwitch = (now, inNew, busy) => {
  if (!inNew && now.plans == null) return null;
  const t = toggle("Plan first", !!now.plans, on => inNew ? (fresh = { ...fresh, plans: on }, drawBox(), true) : act("ahead.turn", { id: chat(), on }));
  t.disabled = !!busy;
  return h("div", "row-switch", h("div", "row menu", icon("steps"), h("span", "words", h("b", "", "Plan first"), h("small", "", "It looks, writes a plan and waits for your yes"))), t);
};

/** What the PC says it is now decides, so a yes from here names the plan that was on this screen. */
const aheadSheet = () => {
  const id = chat(), wide = new Set(), foot = make("div", "ahd-foot");
  return sheet("The plan", (body, one) => {
    let was = null, wakes = 0, rested = false, ready = () => {};
    const lineOf = (p, part, s, i) => {
      const key = `${part}/${i}`, about = `${p.at}/${key}`, on = wide.has(key), change = what => act("ahead.step", { id, key: p.key, part, at: i, ...what }).then(() => wide.delete(key));
      const more = [s.changed && !s.off && h("i", "", "Changed by you"), ...s.files.map(f => h("code", "", f)), s.note && h("span", "soft", `You: ${s.note}`)].filter(Boolean);
      const b = line(() => { on ? wide.delete(key) : wide.add(key); was = null; one.redraw(true); }, part === "steps" ? `${i + 1}. ${s.text}` : s.text, more.length > 0 && more, { kind: s.off ? "ahd off" : "ahd" });
      b.setAttribute("aria-expanded", String(on));
      if (!on) return b;
      const strike = button("", () => press(strike, () => change({ what: "off", off: !s.off })), s.off ? "Put it back" : "Leave it out");
      const words = () => writing("Change the words", { value: s.text, rows: 4, of: about }, text => change({ what: "text", text }));
      const note = () => writing("Comment", { value: s.note, rows: 4, of: about, label: part === "steps" ? "Your comment" : "Your answer" }, text => change({ what: "note", text }));
      const kept = part === "steps" && s.fixed || s.told;
      return [b, h("div", "inside", kept && h("p", "small", "These words name your own folder on the PC. Change them there."), h("div", "buttons", part === "steps" && !s.fixed && !s.off && button("", words, "Change the words"), !s.told && !s.off && button("", note, "Comment"), part === "steps" && strike))];
    };
    // `mine`: only what is open here changed, so the buttons need no rest of their own.
    one.redraw = mine => {
      const p = head?.running ? null : head?.plan, now = JSON.stringify([p ?? null, !!head?.running]);
      if (now === was) return;
      was = now;
      // A finger that was on its way to the line over the box, or to a plan that was another one, must not say yes.
      if (!mine) { clearTimeout(wakes); rested = false; wakes = setTimeout(() => { rested = true; ready(); }, 700); }
      if (!p) { ready = () => {}; fill(foot); foot.hidden = true; return void fill(body, none(head?.running ? "The model is answering. Look again when it is done." : "This plan is gone.")); }
      fill(body, h("p", "small", p.count), p.after && h("p", "small", p.after), p.steps.map((s, i) => lineOf(p, "steps", s, i)), part("Not sure about", p.unsure.map((s, i) => lineOf(p, "unsure", s, i))));
      const go = button("main", async () => { if (await press(go, () => act("ahead.go", { id, key: p.key }))) shutOnly(one); }, "Do it");
      const again = button("", () => writing("Think again", { label: "What should be different?", yes: "Think again", rows: 4, hint: "What should be different? You can leave this empty if your comments say it.", of: p.at }, text => act("ahead.again", { id, key: p.key, text })), "Think again");
      ready = () => { go.disabled = !rested || !!p.go; again.disabled = !rested || !!p.again; };
      ready();
      foot.hidden = false;
      fill(foot, h("p", "small" + (p.loud && !p.go ? " wait" : ""), p.go ?? p.line), p.with && h("p", "small", `With ${p.with}${p.paid ? " (API key)" : ""}`), h("div", "row-buttons", go, again));
    };
    one.redraw();
  }, { full: true, foot });
};
