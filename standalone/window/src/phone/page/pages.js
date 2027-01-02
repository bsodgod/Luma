/* Swarms: many models on one goal. Each agent is a piece of light in the color of its maker. */

ICONS.pause = "M9 6v12M15 6v12";
const MODES = { waiting: "Waiting", running: "Working", done: "Done", failed: "Failed", cancelled: "Stopped", skipped: "Skipped" };
const spectrum = agents => { const e = h("div", "spectrum", agents.map(a => paint(make("i", a.state), a.color))); e.setAttribute("aria-hidden", "true"); return e; };
const ended = (state, words) => h("span", "state " + ({ failed: "failed", done: "done" }[state] ?? ""), words);

SCREENS.swarm = {
  tab: "swarm", live: () => "swarm",
  top: () => ({ title: "Swarm", tools: [live?.start && !live.start.why && tool("plus", "New swarm", () => open("team-new"), "main")].filter(Boolean) }),
  draw: d => {
    const card = t => button("swarm-card" + (t.active ? " active" : "") + (t.asks ? " asks" : ""), () => open("team", { id: t.id }),
      h("b", "", t.goal), spectrum(t.agents), h("span", "between", h("small", "", [t.folder, t.line].filter(Boolean).join(", ")), t.asks ? h("span", "state asks", "Needs you") : t.active ? h("small", "", `${t.done} of ${t.size} done`) : t.waits ? h("span", "state asks", "Waits") : t.paused ? h("small", "", "Paused") : h("small", "", when(t.at))));
    const run = r => line(() => runSheet(r), r.title, [r.line, when(r.at)].filter(Boolean).join(", "), { color: r.color, live: r.stop, end: ["error", "denied", "timeout"].includes(r.state) && ended("failed", "Failed") });
    const now = (d.teams ?? []).filter(t => t.active || t.asks || t.paused), old = (d.teams ?? []).filter(t => !now.includes(t));
    return [
      d.start?.why && h("p", "soft", d.start.why),
      !d.teams?.length && none("Several models work on one goal at the same time. One leads, plans and puts the parts together.", !d.start?.why && button("main", () => open("team-new"), "Start a swarm")),
      part("Working", now.map(card)), part("Earlier", old.map(card)), part("Agents in the background", (d.runs ?? []).map(run)),
    ];
  },
};

let plan = {};
/** What is being written for a swarm of its own. It waits under `aside` while the form continues an ended one. */
const planOwn = () => ({ goal: [plan.aside?.goal, plan.goal].filter(Boolean).join("\n\n"), folder: (plan.aside ?? plan).folder });
/** Makes the form one for a swarm of its own, with this goal over what was being written. */
const planNew = (goal, more) => { const { goal: was, folder } = planOwn(); plan = { ...plan, ...more, folder, goal: rcpOver(goal, was), from: null, aside: null }; };
const planOn = d => {
  if (plan.from?.id === d.id) return;
  plan = { ...plan, goal: "", folder: d.folder_id, from: { id: d.id, goal: d.goal }, aside: planOwn() };
};
/** Stands beside a name that may be cut off, for what costs extra has to be seen. */
const keyed = () => h("span", "keyed", "(API key)");
SCREENS["team-new"] = {
  tab: "swarm", live: () => "swarm", own: true,
  top: () => ({ title: "New swarm", back: true }),
  enter: () => { fill(scroll, none("Loading…")); SCREENS["team-new"].made = null; },
  draw: () => {
    // What is being typed stays, whatever the PC says meanwhile. Only whether one can start at all changes the form.
    if (!live?.start) return;
    if (SCREENS["team-new"].made === live.start.why) return SCREENS["team-new"].fresh?.();
    SCREENS["team-new"].made = live.start.why;
    const s = live.start, now = { size: s.size, mode: s.mode, lead: s.lead, folder: s.folder, goal: "", ...plan }, set = more => { plan = { ...plan, ...more }; Object.assign(now, more); };
    if (!s.leads.some(l => l.id === now.lead)) now.lead = s.lead;
    if (!s.modes.some(m => m.id === now.mode)) now.mode = s.mode;
    if (!s.folders.some(f => f.id === now.folder)) now.folder = s.folder;
    const goal = make("textarea"), leadOf = () => s.leads.find(l => l.id === now.lead), modeOf = () => s.modes.find(m => m.id === now.mode), folderOf = () => s.folders.find(f => f.id === now.folder);
    goal.rows = 6; goal.value = now.goal; goal.placeholder = plan.from ? "What is next? Leave it empty to push further." : "What should be done, and what counts as finished?"; goal.setAttribute("aria-label", "Goal"); goal.oninput = () => set({ goal: goal.value });
    const setting = (label, value, open, paid = () => false) => { const b = button("setting", open, h("span", "", label), h("b", ""), keyed(), icon("down", 16)); b.fresh = () => { b.children[1].textContent = value(); b.children[2].hidden = !paid(); }; b.fresh(); return b; };
    const folder = setting("Folder", () => folderOf()?.name ?? "None", () => choose("Folder", s.folders, now.folder, id => { set({ folder: id }); folder.fresh(); crowded(); return true; }));
    const lead = setting("Lead", () => leadOf()?.name ?? "None", () => choose("Who leads", s.leads.map(l => ({ ...l, about: [l.model, l.paid && "costs extra, by API key"].filter(Boolean).join(", ") })), now.lead, id => { set({ lead: id }); lead.fresh(); return true; }), () => leadOf()?.paid);
    const mode = setting("Access", () => modeOf()?.name ?? "", () => choose("What they may do", s.modes, now.mode, id => { set({ mode: id }); mode.fresh(); crowded(); return true; }));
    const apart = apartSwitch(now, s.apart, set), first = planSwitch(now, s.plan_first, set), planned = () => now.plan_first ?? s.plan_first.includes(now.size);
    // Who is at work there and what costs extra changes while the goal is written, so what the PC said last counts.
    const latest = () => live?.start ?? s, busy = h("p", "small crowded", "Another swarm is at work in this folder now. Both would change the same files.");
    const crowded = SCREENS["team-new"].fresh = () => { busy.hidden = !latest().folders.find(f => f.id === now.folder)?.busy || modeOf()?.name === "Read only"; };
    const begin = async key => {
      const made = await act("team.start", { folder: now.folder, goal: goal.value.trim(), size: now.size, lead: now.lead, mode: now.mode, plan_first: planned(), apart: now.apart ?? s.apart, from: plan.from?.id, ...(key && { key }) })
        .catch(e => { throw /did not answer/.test(e.message) ? new Error("Your PC did not answer. Look whether the swarm is in the list before you try again.") : e; });
      plan.goal = ""; planNew(""); go({ at: "team", id: made.id, deep: true }, true);
    };
    const start = button("main wide", () => {
      if (!goal.value.trim() && !plan.from) { goal.focus(); return tell("Write down the goal first.", true); }
      const extra = latest().leads.find(l => l.id === now.lead)?.ask || !planned() && latest().ask;
      return extra ? sure("Start on an API key?", extra, "Start on the API key", () => begin(true), "main") : press(start, () => begin());
    }, "Start the swarm");
    fill(scroll, ...[s.why && h("p", "soft", s.why), h("div", "form", plan.from && h("div", "between", h("p", "soft", `Continues: ${plan.from.goal.slice(0, 120)}`), button("quiet", () => { planNew(""); SCREENS["team-new"].made = null; draw(); }, "Start fresh")), goal, h("div", "label", "Agents"), pick("Agents", s.sizes.map(n => ({ id: n, name: String(n) })), now.size, n => { set({ size: n }); first.fresh(); }), h("p", "small", `${s.many} More agents use up your plans faster.`), folder, busy, lead, mode, first, apart, h("p", "small", "In a copy nothing changes in your folder until you apply it."), start)].filter(Boolean));
    start.disabled = !!s.why; crowded();
    // It goes on where the first one worked.
    folder.disabled = !!plan.from;
  },
};

SCREENS.team = {
  tab: "swarm", live: a => `team/${a.id}`,
  top: () => ({ title: "Swarm", about: live?.folder ? `${live.folder}, ${live.line}` : "", back: true, tools: [live?.goal && tool("more", "More", () => teamMenu(live))].filter(Boolean) }),
  draw: d => {
    if (d.gone) return none("This swarm is no longer in the list.");
    const id = d.id;
    // The PC says what can be done. The words are the same there.
    const does = (w, more = {}) => {
      const job = () => act(`team.${w.do}`, { id, name: w.name, draft: d.plan?.draft, ...more });
      const e = button(w.main ? "main" : "", () => w.do === "stop" ? endTeam(job) : w.do === "plan" ? planAgain(d) : press(e, job), w.name);
      e.disabled = w.off;
      return e;
    };
    const partWays = a => a.ways.flatMap(w => {
      if (w.do === "write") return button("", () => ownPart(id, a), w.name);
      if (w.do !== "again") return does(w, { who: a.who });
      const other = button("", () => choose("Try it with", a.with.map(m => ({ ...m, about: m.paid && "Costs extra, by API key" })), "", model => act("team.again", { id, who: a.who, model }).then(() => true)), "Try again with…");
      return [does(w, { who: a.who }), a.with.length > 0 && other];
    }).filter(Boolean);
    const agent = a => {
      const key = `${id}/${a.who}`, wide = opened_.has(key), works = a.state === "running";
      const second = a.asks ? "Waits for your answer" : a.undecided ? "The model refused this part" : a.declined ? a.declined : a.watch.sign ? a.watch.sign : works && a.doing ? a.doing : [a.model, a.state === "running" ? "" : MODES[a.state], a.took && span(a.took)].filter(Boolean).join(", ");
      const b = line(() => { wide ? opened_.delete(key) : opened_.add(key); draw(); }, a.title, second, { color: a.color, live: works, end: a.asks || a.undecided ? h("span", "state asks", "Needs you") : a.watch.sign ? h("span", "state asks", "Needs a look") : a.state === "failed" ? ended("failed", "Failed") : a.state === "done" ? icon("check", 18) : null, kind: a.state === "waiting" || a.state === "skipped" || a.state === "cancelled" ? "quiet-row" : "" });
      b.setAttribute("aria-expanded", String(wide));
      if (!wide) return b;
      const read = a.chat || a.reply ? (() => { const e = button("", () => press(e, async () => { const { chat: c } = await act("team.open", { id, who: a.who }); setTimeout(() => open("chat", { id: c, team: { id, who: a.who } }), 0); }), "Read its chat"); return e; })() : null;
      const stop = works ? (() => { const e = button("danger", () => press(e, () => act("team.stop_one", { id, who: a.who })), "Stop this one"); return e; })() : null;
      return [b, paint(h("div", "inside", a.task && h("p", "soft", a.task), a.error && !a.undecided && h("p", a.state === "skipped" ? "soft" : "bad", a.error), a.behind > 0 && h("p", "small", a.behind === 1 ? "1 part waits for it." : `${a.behind} parts wait for it.`), a.own && h("p", "small", "Written by you."), watchWords(a), a.reply && markdown(a.reply), a.tokens && h("small", "", `${a.tokens} tokens`), a.ways.length > 0 && h("div", "buttons row-buttons", partWays(a)), watchButtons(d, a), h("div", "buttons row-buttons", read, stop)), a.color)];
    };
    return [
      h("p", "goal", d.goal.length > 400 && !opened_.has(id) ? d.goal.slice(0, 380) + "…" : d.goal), d.goal.length > 400 && button("quiet", () => { opened_.has(id) ? opened_.delete(id) : opened_.add(id); draw(); }, opened_.has(id) ? "Less" : "All of it"),
      spectrum(d.agents), d.bar && h("div", "wait-bar" + (d.bar.asks ? " asks" : ""), h("b", "", d.bar.text), d.bar.note && h("p", "small", d.bar.note), d.plan && planShares(d), h("div", "buttons", d.bar.ways.map(w => does(w)))),
      d.error && h("p", d.stopped ? "soft" : "bad", d.error),
      d.story && part("Result", h("div", "story", markdown(d.story)), h("div", "after", tool("copy", "Copy the result", () => copy(d.story)))),
      part("Agents", d.agents.map(a => d.plan && a.who > 0 ? planAgent(d, a) : agent(a))),
    ];
  },
};
/** What was opened up on a page. It stays so while the page is drawn anew. */
const opened_ = new Set();
/** The person writes what came of a part that a model refused. */
const ownPart = (id, a) => writing("Write this part yourself", { of: a.who, label: "What came of it", yes: "Use this", rows: 7, hint: "What is there now, in which files, and what the others must know. They get it as the result of this part." }, text => act("team.write", { id, who: a.who, text }));
const endTeam = job => sure("End this swarm?", "It cannot go on after that. What it did so far stays as it is.", "End it", job);
const teamMenu = d => sheet("Swarm", body => put(body, ...[
  d.active && menuLine("pause", "Pause the swarm", () => shut(() => act("team.pause", { id: d.id }).catch(e => tell(e.message, true))), "What runs may finish, but nothing new starts"),
  d.old_plan && menuLine("again", "Keep the old plan", () => shut(() => act("team.old", { id: d.id }).catch(e => tell(e.message, true))), "The lead stops planning again"),
  !d.over && menuLine("stop", "End the swarm", () => shut(() => endTeam(() => act("team.stop", { id: d.id })))),
  menuLine("copy", "Copy the goal", () => shut(() => copy(d.goal))),
  d.follow && menuLine("next", "Continue it", () => shut(() => { planOn(d); open("team-new"); }), "A new swarm that knows how this one ended"),
  (d.follow || !d.over) && menuLine("again", "Start another one with this goal", () => shut(() => { planNew(d.goal); open("team-new"); })),
  d.over && menuLine("bin", "Remove from the list", () => shut(() => sure("Remove this swarm?", `It leaves the list here and on the PC. OMP keeps the agents' conversations. Files it changed stay as they are${d.mode_name === "Read only" ? "" : ", and that can no longer be undone"}.`, "Remove", async () => { await act("team.remove", { id: d.id }); setTimeout(() => at.at === "team" && leave(), 60); }))),
].filter(Boolean)));
const runSheet = r => sheet(r.title, async (body, one) => {
  let seen = false;
  put(body, none("Loading…"));
  const read = async () => {
    if (!sheets.includes(one)) return;
    try {
      const d = await act("run.look", { id: r.id }), low = body.scrollHeight - body.scrollTop - body.clientHeight < 60, was = body.scrollTop;
      const works = d.state === "running" || d.state === "queued", stop = works && button("danger", () => press(stop, () => act("run.stop", { id: r.id })), "Stop it");
      fill(body, ...[h("small", "", [d.model, d.took, d.tokens && `${d.tokens} tokens`, d.cost].filter(Boolean).join(", ")), h("p", "me", d.prompt), paint(h("div", "it" + (works ? " live" : ""), (d.steps ?? []).map(s => h("div", "small", [s.what, s.text].filter(Boolean).join(": "))), d.output && markdown(d.output), works && make("div", "busy", "Working")), d.color), stop && h("div", "buttons", stop)].filter(Boolean));
      body.scrollTop = low ? body.scrollHeight : was; seen = true;
      if (works) setTimeout(read, 3000);
    } catch (e) {
      const lost = /did not answer/.test(e.message);
      if (!lost || !seen) fill(body, none(e.message));
      if (lost) setTimeout(read, 3000);
    }
  };
  read();
}, { full: true });

/* The Vault. */

let project = "", docs = null, docsWrong = "", docsAsked = "", tagOnly = "", looked = "", hits = null, hunting = 0, hunts = 0;
const vaultNow = () => project && project !== live?.project ? docs?.project === project ? docs.docs : null : live?.docs ?? [];
SCREENS.vault = {
  tab: "vault", live: () => "vault",
  top: () => {
    const all = live?.projects ?? [], mine = all.find(p => p.id === (project || live?.project));
    return { title: mine?.name || "Vault", press: all.length > 1 ? () => choose("Project", all.map(p => ({ id: p.id, name: p.name, about: many(p.notes, "document") })), mine?.id, async id => {
      if (id !== live?.project) docs = { project: id, docs: (await act("vault.list", { project: id })).docs };
      project = id; tagOnly = docsWrong = ""; frame(); hunt(looked.trim()); return true;
    }) : null, tools: [mine && tool("plus", "New document", newDoc, "main")].filter(Boolean) };
  },
  enter: () => seeDocs(), renew: () => seeDocs(),
  draw: d => {
    const all = vaultNow(), shown = project || d.project, lost = unkept("doc", ([, , of, path]) => of === shown ? all?.some(n => n.path === path) : d.projects?.some(p => p.id === of));
    if (!d.projects?.length) return [lost, none("The Vault is empty. Models write down here what they learn about a project.")];
    let find = $("hunt");
    if (!find) { find = make("input", "seek"); find.id = "hunt"; find.type = "search"; find.placeholder = "Search the Vault"; find.setAttribute("aria-label", "Search the Vault"); find.value = looked; find.oninput = () => hunt((looked = find.value).trim()); }
    if (find.value.trim().length > 1) return [find, hits == null ? none("Searching…") : hits.length ? hits.map(f => line(() => openDoc(f.path, f.of), f.title, f.lines[0] ?? f.path, {})) : none("Nothing found.")];
    if (!all) {
      // The PC shows another folder than when this one was picked.
      if (!docsWrong && docsAsked !== project) seeDocs();
      return [find, awaited(docsWrong, () => { seeDocs(); draw(); })];
    }
    if (!all.some(n => n.tags.includes(tagOnly))) tagOnly = "";
    const kept = all.filter(n => !tagOnly || n.tags.includes(tagOnly)), folders = Map.groupBy ? Map.groupBy(kept, n => n.folder_name || "Other") : kept.reduce((m, n) => m.set(n.folder_name || "Other", [...m.get(n.folder_name || "Other") ?? [], n]), new Map());
    const tags = [...all.reduce((m, n) => { for (const t of n.tags) m.set(t, (m.get(t) ?? 0) + 1); return m; }, new Map())].sort((a, b) => b[1] - a[1]).slice(0, 14);
    const row = n => line(() => openDoc(n.path), n.title, when(n.at), {}), time = n => typeof n.at === "number" ? n.at : Date.parse(n.at) || 0;
    return [find,
      tags.length > 1 && h("div", "strip", tags.map(([t]) => { const b = button("chip" + (t === tagOnly ? " on" : ""), () => { tagOnly = t === tagOnly ? "" : t; draw(); }, t); b.setAttribute("aria-pressed", String(t === tagOnly)); return b; })),
      lost,
      !all.length && none("No documents in this project yet.", button("main", newDoc, "Write one")),
      !tagOnly && all.length > 8 && part("Changed last", [...all].sort((a, b) => time(b) - time(a)).slice(0, 4).map(row)),
      [...folders].map(([name, of]) => {
        const key = `vault/${name}`, wide = tagOnly || kept.length <= 8 || opened_.has(key), b = button("folder" + (wide ? " open" : ""), () => { opened_.has(key) ? opened_.delete(key) : opened_.add(key); draw(); }, icon("next", 16), h("span", "", name), h("small", "", String(of.length)));
        b.setAttribute("aria-expanded", String(!!wide)); return [b, wide && of.map(row)];
      })];
  },
};
const readDocs = async () => {
  if (!project || project === live?.project) return;
  const mine = docsAsked = project;
  docsWrong = "";
  try { const d = await act("vault.list", { project: mine }); docs = { project: mine, docs: d.docs }; }
  catch (e) { if (mine === project) docsWrong = e.message; throw e; }
  finally { if (docsAsked === mine) docsAsked = ""; }
};
const seeDocs = () => readDocs().then(() => at.at === "vault" && draw(), e => at.at === "vault" && !vaultNow() ? draw() : tell(e.message, true));
const hunt = words => {
  const mine = ++hunts, of = project || live?.project;
  clearTimeout(hunting); hits = null; calm(); draw();
  if (words.length > 1) hunting = setTimeout(async () => {
    let found = [];
    try { found = (await act("vault.search", { project: of, query: words })).found; }
    catch (e) { if (mine === hunts) tell(e.message, true); }
    if (mine !== hunts) return;
    hits = found.map(f => ({ ...f, of })); draw();
  }, 350);
};
const openDoc = (path, of = project || live?.project) => open("doc", { project: of, path });
const newDoc = () => {
  const where = live.folders ?? [], kinds = live.templates ?? [], to = { folder: where[0]?.id ?? "", template: kinds[0]?.id ?? "" };
  sheet("New document", (body, one) => {
    const title = make("input"), used = keeping(title, ["New document", project || live?.project]), make_ = button("main", async () => {
      const made = await press(make_, () => act("vault.new", { project: project || live?.project, title: title.value.trim(), ...to }));
      if (made) { used(); if (project) readDocs().catch(() => {}); shutOnly(one, () => openDoc(made.path)); }
    }, "Create");
    title.placeholder = "Title"; title.setAttribute("aria-label", "Title");
    const list = (label, all, key) => { const s = make("select"); s.setAttribute("aria-label", label); s.append(...all.map(o => { const e = make("option", "", o.name); e.value = o.id; return e; })); s.onchange = () => { to[key] = s.value; }; return h("label", "", label, s); };
    put(body, h("div", "form", title, where.length > 1 && list("Folder", where, "folder"), kinds.length > 1 && list("Starts with", kinds, "template"), h("div", "buttons", make_)));
  });
};

/** What was typed on a page and is not saved yet. It is there again when the page is. */
const unsaved = new Map();
/** What was typed on such pages and not saved, where the PC's list does not lead there any more. `leads` says so of the parts of a place. */
const unkept = (name, leads) => part("Not saved yet", [...unsaved].map(([key, mine]) => {
  const [what, id, of, path] = JSON.parse(key);
  return what === name && (id || path) && !leads([what, id, of, path]) && line(() => open(name, { id: id ?? undefined, project: of ?? undefined, path: path ?? undefined }), mine.title || path?.split("/").pop() || mine.text.trim().slice(0, 200), "It is not in the list any more", {});
}));
/** Saves what is in a form. Nothing can be written there meanwhile, as it would be lost. */
const saving = async (b, job) => { const form = b.closest(".form"); form.inert = true; try { return await press(b, job, "Saved"); } finally { form.inert = false; } };
const newer = () => h("p", "bad", "This was changed on the PC after you began to write. Copy what you need from here, then press Discard to see the newer one.");
/** A page whose text did not come. What was written there before shows in any case. */
const unread = (why, key, ask, words) => fill(scroll, unsaved.has(key) && stranded(words(unsaved.get(key)), () => { unsaved.delete(key); if (place() === key) ask(); }), awaited(why, ask));
/** Throws away what is not saved, but not by one touch beside Save. */
const discard = (key, job) => unsaved.has(key) ? sure("Discard your changes?", "What you wrote here and did not save is lost.", "Discard", job) : job();
let paper = null;
/** Begins to write in the newest version. An older one would only be refused once it is to be saved. */
const editDoc = async () => {
  const mine = at, was = paper, now = await act("vault.read", { project: mine.project, path: mine.path });
  if (at !== mine || paper !== was) return;
  paper = { ...now, writes: !now.cut };
  frame(); SCREENS.doc.draw(true);
  if (now.at !== was.at) tell(now.cut ? "It was changed meanwhile, and is now too long to change on a phone." : "It was changed meanwhile. This is the new one.");
};
SCREENS.doc = {
  tab: "vault", own: true,
  top: () => ({ title: paper?.title ?? "", about: paper?.path ?? at.path, back: true, tools: paper && !paper.writes ? [!paper.cut && (() => { const b = tool("pen", "Edit", () => press(b, editDoc)); return b; })(), tool("more", "More", () => docMenu(paper, at.project))].filter(Boolean) : [] }),
  enter: () => {
    paper = null; fill(scroll, none("Loading…"));
    const mine = at;
    act("vault.read", { project: mine.project, path: mine.path }).then(d => { if (at !== mine) return; paper = { ...d, writes: unsaved.has(place()) }; frame(); SCREENS.doc.draw(true); }).catch(e => { if (at === mine) unread(e.message, place(), SCREENS.doc.enter, kept => kept.text); });
  },
  leave: () => { paper = null; }, renew: () => { if (!paper) SCREENS.doc.enter(); },
  draw: anew => {
    if (!anew || !paper) return;
    const d = paper, key = place(), { project: of, path } = at;
    if (d.writes) {
      // Words from before belong to the document as it was then.
      let mine = unsaved.get(key);
      const box = make("textarea", "paper"), save = button("main", async () => {
        const said = await saving(save, () => act("vault.save", { project: of, path, text: box.value, at: mine?.at ?? d.at }));
        if (said) { unsaved.delete(key); if (place() === key) SCREENS.doc.enter(); }
      }, "Save"), stop = button("", () => discard(key, () => { unsaved.delete(key); if (place() !== key || !paper) return; paper.writes = false; frame(); SCREENS.doc.draw(true); }), "Discard");
      box.value = mine?.text ?? d.whole; box.setAttribute("aria-label", d.title); box.oninput = () => unsaved.set(key, mine = { text: box.value, at: mine?.at ?? d.at });
      return fill(scroll, h("div", "form", mine && mine.at !== d.at && newer(), box, h("div", "buttons row-buttons", save, stop)));
    }
    wiki = to => { const name = to.split("#")[0].trim(), one = d.links.find(l => l.name === name); if (name) one?.path ? open("doc", { project: of, path: one.path }) : tell(`There is no document called ${to} yet.`); };
    const text = markdown(d.text); wiki = null;
    fill(scroll, ...[d.tags.length > 0 && h("div", "strip", d.tags.map(t => h("span", "chip still", t))), text, d.cut && h("p", "small", "It is longer than this. The rest is on the PC."), h("small", "", [d.words && many(d.words, "word"), when(d.at)].filter(Boolean).join(", ")),
      ...part("Other documents that point here", d.back.map(b => line(() => open("doc", { project: of, path: b.path }), b.title, "", {})))].filter(Boolean));
    scroll.scrollTop = places.get(key) ?? 0;
  },
};
const docMenu = (d, of) => sheet(d.title, body => put(body, menuLine("copy", "Copy the text", () => shut(() => copy(d.text))), menuLine("bin", "Delete", () => shut(() => sure("Delete this document?", "It is removed from the Vault on the PC. This cannot be undone.", "Delete", async () => { await act("vault.remove", { project: of, path: d.path }); setTimeout(() => at.at === "doc" && leave(), 60); })))));

/* Everything else. */

const onHome = () => navigator.standalone === true || matchMedia("(display-mode: standalone)").matches;
const homeSheet = () => sheet("Luma on your home screen", body => put(body, h("ol", "ways", (/iPhone|iPad|Macintosh/.test(navigator.userAgent)
  ? ["Open this page in Safari.", "Press the Share button.", "Press \u201cAdd to Home Screen\u201d, then \u201cAdd\u201d."]
  : ["Open the menu of your browser.", "Press \u201cAdd to Home screen\u201d or \u201cInstall app\u201d."]).map(t => make("li", "", t))), h("p", "small", "The address stays the same, so the icon keeps working. If it asks for a code the first time, get one on the PC under Settings, Phone.")));

const limitsNow = () => home.limits.length > 0 && h("div", "limits", limitRows([...home.limits].sort((a, b) => b.used - a.used)).slice(0, 6));
/** The limit of one model stands under that of its plan. The fuller one decides about their place. */
const limitRows = all => {
  const plan = l => l.of && all.find(p => !p.of && p.label === l.of[0] && p.who === l.who && p.color === l.color), own = new Map();
  for (const l of all) { const p = plan(l); if (p) own.set(p, [...own.get(p) ?? [], { ...l, label: `${l.of[1]} only`, window: "", resets: l.resets === p.resets ? "" : l.resets, age: "" }]); }
  return [...new Set(all.map(l => plan(l) || l))].map(l => own.has(l) ? h("div", "limit-group", limitRow(l), own.get(l).map(limitRow)) : limitRow(l));
};
const limitRow = l => paint(h("div", "limit", h("div", "between", h("span", "", make("i", "dot"), l.label + (l.window && !l.label.toLowerCase().includes(l.window.toLowerCase()) ? `, ${l.window}` : "")), h("b", "", l.used >= 100 ? "Used up" : `${Math.round(l.used)}% used`)), meter(l.used, l.color), (l.resets || l.age) && h("small", "", [l.resets && `Resets ${l.resets}`, l.age].filter(Boolean).join(", "))), l.color);
SCREENS.more = {
  tab: "more", top: () => ({ title: "More" }),
  draw: () => [
    part("Used of your plans", limitsNow()),
    part("Luma", [["note", "Notes", "notes", "Rules, also for some tasks only"], ["gauge", "Usage", "usage", "Limits, runs and costs"], ["route", "Routing", "routing", "Which model gets which job"], ["key", "Providers", "providers", "Your accounts"], ["plug", "MCPs", "mcps", "Tools that models can use"], ["chip", "Disassembler", "disasm", "Files that are open for study"], ...MORE, ["gear", "Settings", "settings", "How agents and Luma behave"]].map(([sign, name, to, about]) => menuLine(sign, name, () => open(to), about))),
    part("This phone", !onHome() && menuLine("phone", "Put Luma on your home screen", homeSheet, "It opens like an app then, without the browser around it"), menuLine("bell", "Notify me", () => open("notify"), BELLS.find(b => b.id === bell.wants).name)),
    h("p", "small end", `Luma ${home.version}`.trim()),
  ],
};

/* Notes. */

const switchNote = async (n, on) => {
  const said = await act("note.switch", { id: n.id, on }), mine = unsaved.get(place({ at: "note", id: n.id }));
  // Words that wait there to be saved belong to the note as it is now: only its switch was changed.
  if (mine && said.at && mine.at === n.at) { mine.at = said.at; mine.on = on; }
};

SCREENS.notes = {
  tab: "more", live: () => "notes", top: () => ({ title: "Notes", back: true, tools: [tool("plus", "New note", () => open("note", { id: "" }), "main")] }),
  draw: d => [
    h("p", "soft", "Models get these with every chat in their range."), unkept("note", ([, id]) => d.notes?.some(n => n.id === id)), !d.notes?.length && none("No notes yet.", button("main", () => open("note", { id: "" }), "Write one")),
    (d.notes ?? []).map(n => h("div", "row-switch" + (n.on ? "" : " off"), line(() => open("note", { id: n.id }), n.title, [n.scope_name, when(n.at)].filter(Boolean).join(", "), {}), toggle(`Use ${n.title}`, n.on, on => switchNote(n, on)))),
  ],
};
SCREENS.note = {
  tab: "more", own: true, live: () => "notes",
  top: () => ({ title: at.id ? "Note" : "New note", back: true, tools: at.id ? [tool("bin", "Delete", () => { const id = at.id; sure("Delete this note?", "Models no longer get it. This cannot be undone.", "Delete", async () => { await act("note.remove", { id }); unsaved.delete(place()); setTimeout(() => at.at === "note" && leave(), 60); }); })] : [] }),
  enter: () => {
    const mine = at, key = place();
    SCREENS.note.made = false; fill(scroll, none("Loading…"));
    (mine.id ? act("note.read", { id: mine.id }) : Promise.resolve({ title: "", text: "", scope: "", on: true })).then(n => { if (at === mine) { SCREENS.note.of = n; SCREENS.note.key = key; SCREENS.note.draw(); } }).catch(e => { if (at === mine) unread(e.message, key, SCREENS.note.enter, kept => [kept.title, kept.text].filter(Boolean).join("\n\n")); });
  },
  leave: () => { SCREENS.note.of = null; }, renew: () => { if (!SCREENS.note.of) SCREENS.note.enter(); },
  draw: () => {
    const n = SCREENS.note.of, key = SCREENS.note.key, scopes = live?.scopes;
    // It was changed on the PC since, and nothing was written here.
    if (n?.id && !unsaved.has(key) && live?.notes?.find(o => o.id === n.id)?.at > n.at) return SCREENS.note.enter();
    if (!n || !scopes || SCREENS.note.made) return;
    SCREENS.note.made = true;
    const now = { title: n.title, text: n.text, scope: n.scope || scopes[0]?.id, on: n.on, at: n.at, ...unsaved.get(key) }, old = now.at !== n.at, keep = () => { unsaved.set(key, { ...now }); stop.hidden = false; };
    const title = make("input"), box = make("textarea", "paper"), range = make("select"), stop = button("", () => discard(key, () => { unsaved.delete(key); if (place() === key) SCREENS.note.enter(); }), "Discard"), save = button("main", async () => {
      const said = await saving(save, () => act("note.save", { ...(n.id ? { id: n.id } : {}), ...now, title: now.title.trim() }));
      if (said) { unsaved.delete(key); if (place() === key) leave(); }
    }, "Save");
    stop.hidden = !unsaved.has(key);
    title.value = now.title; title.placeholder = "Title"; title.setAttribute("aria-label", "Title"); title.oninput = () => { now.title = title.value; keep(); };
    box.value = now.text; box.placeholder = "What should every model know?"; box.setAttribute("aria-label", "Text"); box.oninput = () => { now.text = box.value; keep(); };
    range.setAttribute("aria-label", "Who gets it"); range.append(...scopes.map(s => { const o = make("option", "", s.name); o.value = s.id; o.selected = s.id === now.scope; return o; })); range.onchange = () => { now.scope = range.value; keep(); };
    fill(scroll, h("div", "form", old && newer(), title, box, h("label", "", "For", range), h("div", "between", h("span", "", "In use"), toggle("In use", now.on, async on => { now.on = on; keep(); return true; })), h("div", "buttons row-buttons", save, stop)));
  },
};

/* Usage. */

const figures = all => h("div", "figures", all.filter(([, n]) => n != null && n !== "").map(([label, n]) => h("div", "", h("b", "", String(n)), h("small", "", label))));
SCREENS.usage = {
  tab: "more", live: () => "usage", top: () => ({ title: "Usage", back: true, tools: [refresh()] }),
  draw: d => {
    const most = Math.max(1, ...(d.accounts ?? []).map(a => a.runs)), r = d.runs ?? {}, by = Map.groupBy ? Map.groupBy(d.limits ?? [], l => l.who) : (d.limits ?? []).reduce((m, l) => m.set(l.who, [...m.get(l.who) ?? [], l]), new Map());
    return [
      [...by].map(([who, all]) => part([who, all[0].plan].filter(Boolean).join(", "), h("div", "limits", limitRows(all), all[0].saved_resets > 0 && h("small", "", `${many(all[0].saved_resets, "reset")} saved up. Use one on the PC.`)))),
      !d.limits?.length && none("No plan has told its limits yet."), d.none?.length > 0 && h("p", "small", `No limits known for ${d.none.join(", ")}.`),
      part("Agents in the background", figures([["runs", r.total], ["went well", r.success == null ? null : `${Math.round(r.success)}%`], ["cost", r.cost], ["on average", r.average], ["tokens", r.tokens]])),
      part("By account", (d.accounts ?? []).filter(a => a.runs).map(a => paint(h("div", "limit", h("div", "between", h("span", "", make("i", "dot"), a.name), h("small", "", [many(a.runs, "run"), a.tokens, a.cost].filter(Boolean).join(", "))), meter(a.runs / most * 84, a.color)), a.color))),
      part("Last runs", (d.recent ?? []).map(x => line(null, x.name, [x.model, x.took, x.tokens, when(x.at)].filter(Boolean).join(", "), { color: x.color, end: x.state === "failed" && ended("failed", "Failed") }))),
    ];
  },
};
const refresh = () => { const b = tool("again", "Read again", () => press(b, () => act("account.refresh"), "Luma reads it again")); return b; };

/* Routing. */

SCREENS.routing = {
  tab: "more", live: () => "routing", top: () => ({ title: "Routing", back: true }),
  draw: d => {
    const groups = (d.routes ?? []).reduce((m, r) => m.set(r.group || "", [...m.get(r.group || "") ?? [], r]), new Map());
    const model = (m, kind) => m && paint(h("span", "model " + kind + (m.ready ? "" : " out"), make("i", "dot"), m.name + (m.paid ? " (API key)" : "")), m.color);
    return [
      h("p", "soft", "For every kind of job, the model that gets it and one that steps in."),
      button("quiet", () => writing("Where would it go?", { rows: 4, yes: "Find out", hint: "A job in your words" }, async prompt => { if (!prompt) throw new Error("Write down a job first."); const r = await act("route.test", { prompt }); tell(r.model ? `${r.label}: ${r.model}` : `${r.label}. No model is set for it yet.`); return {}; }), icon("search", 16), "Where would a job go?"),
      [...groups].map(([name, all]) => part(name, all.map(r => button("row route", () => routeSheet(r, d.efforts), h("span", "words", h("b", "", r.label), h("span", "models", model(r.main, r.now === "spare" ? "rest" : ""), model(r.spare, r.now === "spare" ? "" : "rest"), !r.main && h("small", "", "No model yet"))), h("small", "", r.effort_name))))),
    ];
  },
};
const routeSheet = (r, efforts) => sheet(r.label, (body, one) => {
  const now = { main: r.main && { id: `${r.main.provider}/${r.main.model}`, name: r.main.name, color: r.main.color, paid: r.main.paid }, spare: r.spare && { id: `${r.spare.provider}/${r.spare.model}`, name: r.spare.name, color: r.spare.color, paid: r.spare.paid }, effort: r.effort };
  const row = (label, key, also) => { const b = button("setting", () => pickModel(now[key]?.id, (id, m) => { now[key] = id && { id, name: m.name, color: m.color, paid: m.paid }; fill(); save.disabled = !now.main; return true; }, { title: label, also }), h("span", "", label), h("b", ""), keyed(), icon("down", 16)); const fill = () => { const m = now[key]; b.children[1].replaceChildren(...(m ? [make("i", "dot"), m.name] : ["None"])); b.children[2].hidden = !m?.paid; if (m) paint(b, m.color); }; fill(); return b; };
  const save = button("main", async () => { if (await press(save, () => act("route.save", { id: r.id, main: now.main?.id, spare: now.spare?.id ?? null, effort: now.effort }), "Saved")) shutOnly(one); }, "Save");
  save.disabled = !now.main;
  put(body, h("div", "form", r.about && h("p", "soft", r.about), row("Model", "main"), row("Steps in", "spare", { name: "None", about: "The job waits until the first model is back." }), h("div", "label", "Effort"), pick("Effort", efforts, now.effort, id => { now.effort = id; }), h("div", "buttons", save)));
});

/* Accounts, tools, files, settings. */

SCREENS.providers = {
  tab: "more", live: () => "providers", top: () => ({ title: "Providers", back: true, tools: [refresh()] }),
  draw: d => [
    d.omp && !d.omp.installed && h("div", "card wrong", h("p", "", "OMP is missing on the PC, so no model can work.")), d.reading && h("p", "small", "Reading your accounts…"),
    part("Your accounts", (d.accounts ?? []).map(a => { const mine = home.limits.filter(l => l.whole !== false && l.color === a.color && a.kind === "Plan"), worst = mine.sort((x, y) => y.used - x.used)[0]; return paint(h("div", "card account", h("div", "between", h("b", "", a.name), h("span", "state " + (a.ready ? "done" : "failed"), a.ready ? a.kind : "Needs you on the PC")), h("small", "", [a.about, a.models && many(a.models, "model"), a.default].filter(Boolean).join(", ")), worst && meter(worst.used, a.color), worst && h("small", "", `${Math.round(worst.used)}% used${worst.window ? ` of ${worst.window}` : ""}${worst.resets ? `, resets ${worst.resets}` : ""}${worst.age ? `, ${worst.age}` : ""}`)), a.color); })),
    !d.accounts?.length && !d.reading && none("No account yet."), h("p", "small", "Signing in and typing keys works only on the PC."),
  ],
};
SCREENS.mcps = {
  tab: "more", live: () => "mcps", top: () => ({ title: "MCPs", back: true }),
  draw: d => [
    h("p", "soft", "Tools from other programs that models can use."), !d.mcps?.length && none("None yet. Add one on the PC."),
    (d.mcps ?? []).map(m => { const test = button("quiet", () => press(test, async () => { const { said } = await act("mcp.test", { id: m.id }); tell(said); }), icon("again", 16), "Test"); test.disabled = m.busy;
      return h("div", "card", h("div", "between", h("b", "", m.name), toggle(`Use ${m.name}`, m.on, on => act("mcp.switch", { id: m.id, on }))), m.about && h("p", "soft small", m.about), h("small", "", [m.busy ? "Testing" : m.state, m.tools != null && many(m.tools, "tool"), m.routes?.join(", ")].filter(Boolean).join(", ")), m.missing?.length > 0 && h("p", "small wait", `Missing on the PC: ${m.missing.join(", ")}`), h("div", "quiets", test)); }),
  ],
};
SCREENS.disasm = {
  tab: "more", live: () => "disasm", top: () => ({ title: "Disassembler", back: true }),
  draw: d => [d.engine && h("p", "soft", d.engine), !d.units?.length && none("Nothing is open. Open a file on the PC."), (d.units ?? []).map(u => { const stop = button("quiet", () => sure(`Close ${u.name}?`, "Models can no longer read it until it is opened again on the PC.", "Close", () => act("unit.stop", { id: u.id })), "Close"); return h("div", "row", h("span", "words", h("b", "", u.name), h("small", "", u.state)), stop); })],
};
SCREENS.settings = {
  tab: "more", live: () => "settings", top: () => ({ title: "Settings", back: true }),
  draw: d => [(d.groups ?? []).map(g => part(g.name, g.items.map(i => {
    const save = value => act("setting.save", { key: i.key, value });
    if (i.kind === "switch") return h("div", "row-switch", h("div", "row", h("span", "words", h("b", "", i.title), h("small", "whole", i.locked || i.about))), (() => { const t = toggle(i.title, i.value, save); t.disabled = !!i.locked; return t; })());
    const b = line(() => choose(i.title, i.all, i.value, save), i.title, i.locked || i.about, { end: h("span", "value", i.all.find(o => o.id === i.value)?.name ?? String(i.value ?? ""), icon("down", 14)), kind: "tall-row" });
    b.disabled = i.all.length < 2; return b;
  }))), h("p", "small", "The rest, such as sign-ins and this phone's access, is on the PC.")],
};
