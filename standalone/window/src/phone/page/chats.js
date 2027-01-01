/* The chats: their list, a new one, and one that is open. */

/** What the PC says to every screen. */
let home = { chats: [], older: [], start: null, limits: [], teams: 0, wrong: "", loaded: false }, folderOnly = "", sought = "", seeking = false;
/** Where the words looked for were said, and the message to go to once its chat is here. */
let spoken = { of: "", all: [] }, hearing = 0, goal = null;
let head = null, says = [], shown = [], asked = "", opened = 0, reopen = 0, failed = "";
const chat = () => at.at === "chat" ? at.id : null;
const near = () => scroll.scrollHeight - scroll.scrollTop - scroll.clientHeight < 90;
const STATE = { asks: "Needs you", works: "Working", done: "Done", failed: "Failed" };

SCREENS.chats = {
  tab: "chats", live: () => "work", soon: true,
  top: () => ({ title: "Luma", tools: [home.chats.length > 0 && tool("search", "Search chats", () => { seeking = !seeking; sought = ""; hearFor(); draw(); if (seeking) $("seek")?.focus(); }), tool("plus", "New chat", () => open("new"), "main")].filter(Boolean) }),
  foot: () => false,
  enter: () => { workOrder = ""; },
  draw: d => {
    if (!home.start) return none("Loading…");
    const words = sought.toLowerCase().split(/\s+/).filter(Boolean), fits = c => { const all = `${c.title} ${c.folder} ${c.model}`.toLowerCase(); return words.every(w => all.includes(w)); };
    const folders = [...new Map([...home.chats, ...home.older].map(c => [c.folder_id, c.folder]))];
    if (folderOnly && !folders.some(([id]) => id === folderOnly)) folderOnly = "";
    const mine = c => !folderOnly || c.folder_id === folderOnly, all = home.chats.filter(c => (mine(c) || c.state === "asks") && fits(c)), row = c => chatRow(c);
    const chips = folders.length > 1 && h("div", "strip", [["", "All"], ...folders].map(([id, name]) => { const b = button("chip" + (id === folderOnly ? " on" : ""), () => { folderOnly = id; spoken = { of: "", all: [] }; hearFor(); draw(); }, name); b.setAttribute("aria-pressed", String(id === folderOnly)); return b; }));
    let field = seeking && ($("seek") ?? null);
    if (seeking && !field) { field = make("input", "seek"); field.id = "seek"; field.type = "search"; field.value = sought; field.placeholder = "Search chats and what was said"; field.setAttribute("aria-label", "Search chats and what was said"); field.oninput = () => { sought = field.value; hearFor(); draw(); }; }
    const found = h("div", "found");
    const by = (state, pinned) => all.filter(c => c.state === state && (pinned == null || c.pinned === pinned));
    const rest = all.filter(c => !["asks", "works", "aside"].includes(c.state));
    // With their buttons, so that a yes needs no second page. One the PC has not sent that way yet leads to its chat.
    const cards = words.length ? [] : workAsks(d.groups?.find(g => g.name === "Needs you")), there = new Set(cards.map(c => c.dataset.id));
    found.append(...[part("Needs you", cards, by("asks").filter(c => !there.has(c.id)).map(row)), part("Working", by("works").map(row)), part("Not sent yet", words.length || folderOnly ? [] : unsent()), part("Pinned", rest.filter(c => c.pinned).map(row)), part(folders.length > 1 || cards.length || by("asks").length || by("works").length || rest.some(c => c.pinned) ? "Chats" : "", rest.filter(c => !c.pinned).map(row)), part("Set aside", by("aside").map(row))].flat(3));
    const older = spoken.chats ?? [], said = spoken.all.filter(mine), wants = sought.trim(), more = words.length ? 0 : home.older.filter(mine).reduce((n, o) => n + o.n, 0);
    found.append(...part("Older chats", older.map(row)), ...(older.length && spoken.why ? [h("p", "small", spoken.why)] : []), ...(more ? [h("p", "small end", `${many(more, "older chat")} not listed. Search to find ${more === 1 ? "it" : "them"}.`)] : []));
    found.append(...part("Said in chats", said.map(s => line(() => { if (s.old) return open("bringin", { id: s.chat, path: s.old }); goal = s; open("chat", { id: s.chat }); }, marked(s.text), [s.title, s.folder, when(s.when)].filter(Boolean).join(", "), { kind: "said" }))));
    if (!all.length && !older.length && !said.length && !more) found.append(home.chats.length ? none(wants.length > 1 && spoken.of !== wants ? "Looking through what was said…" : spoken.why || "Nothing matches.") : none("No chats yet.", button("main", () => open("new"), "Start one")));
    const wrong = home.wrong && h("div", "card wrong", h("p", "", home.wrong), button("", e => press(e.currentTarget, () => act("luma.start"), "Luma is starting again"), "Start again"));
    return [field, wrong, resumeCard(home.resume), chips, found];
  },
};
/** What was written into a chat that the list does not lead to any more: it is older than those, or gone. */
const unsent = () => [...drafts].filter(([id, d]) => id !== "new" && (d.words.trim() || d.quotes.length || d.pictures.length) && !home.chats.some(c => c.id === id))
  .map(([id, d]) => line(() => open("chat", { id }), d.words.trim().slice(0, 200) || (d.quotes.length ? "A quote" : many(d.pictures.length, "picture")), "Its chat is not in the list", {}));
/** Looks for the words in what was said, once the typing rests. */
const hearFor = () => {
  const of = sought.trim(), folder = folderOnly;
  clearTimeout(hearing);
  if (of.length < 2) { spoken = { of: "", all: [] }; return; }
  hearing = setTimeout(async () => {
    let got;
    try { const { found, chats, why } = await act("chat.find", { query: of, folder }); got = { of, all: found, chats, why }; } catch (e) { got = { of, all: [], why: e.message }; }
    if (sought.trim() !== of || folder !== folderOnly) return;
    spoken = got;
    if (at.at === "chats") draw();
  }, 300);
};
/** The words looked for stand between two signs that no text has. */
const marked = text => h("span", "", text.split(/\u0001([^\u0002]*)\u0002?/).map((t, i) => t && (i % 2 ? h("mark", "", t) : t)));
/** Goes to the message that was found. The same words may have been sent more than once. */
const reach = () => {
  if (!goal || head?.loading || head?.closed || !says.length) return;
  const to = goal; goal = null;
  if (to.chat !== chat()) return;
  const words = m => (m.me.trim() || "[picture]"), all = says.flatMap((m, i) => (to.start.length < 300 ? words(m) === to.start : words(m).startsWith(to.start)) ? [i] : []);
  if (!all.length) return tell("This is not in the chat any more.");
  const box = shown[all[Math.min(to.before, all.length - 1)]].box;
  box.scrollIntoView({ block: "start" });
  box.classList.add("spot"); setTimeout(() => box.classList.remove("spot"), 2500);
};
const chatRow = c => {
  const works = c.state === "works", second = c.until ? c.until : works && c.doing ? c.doing : [c.folder, c.swarm ? "in a swarm" : c.model].filter(Boolean).join(", ");
  const end = c.state === "works" ? c.steps && h("span", "state works", c.steps) : STATE[c.state] && c.state !== "done" ? h("span", "state " + c.state, STATE[c.state]) : null;
  const e = line(() => open("chat", { id: c.id }), c.title, second, { color: c.color, live: works, end, kind: c.state === "asks" ? "asks" : c.new ? "new" : "" });
  if (works) e.setAttribute("aria-label", `${c.title}, working`);
  // The PC names those of a swarm, and older ones, in no list that this could change.
  if (c.swarm || !home.chats.includes(c)) return e;
  return swipes(c.id, c.title, e, [
    { sign: "pin", name: c.pinned ? "Unpin" : "Pin", act: () => act("chat.pin", { chat: c.id, on: !c.pinned }).catch(e => tell(e.message, true)) },
    { sign: "clock", name: "Set aside", act: () => workLater(c.id, c.title) },
    { sign: "bin", name: "Remove", kind: "danger", act: () => removeChat(c.id) },
  ]);
};
const removeChat = id => sure("Remove this chat?", "It leaves the list here and on the PC. Files it changed stay as they are.", "Remove", async () => { await act("chat.remove", { chat: id }); setTimeout(() => { if (chat() === id) leave(); }, 60); });

/* The box a message is written in. The same one serves a new chat. */

const text = $("text"), drafts = new Map(), tries = new Map();
let sending = false;
const draft = (key = chat() ?? "new") => { if (!drafts.has(key)) drafts.set(key, { words: "", pictures: [], quotes: [] }); return drafts.get(key); };
/** Words of the person's whose chat, document or note is gone or does not open. They stay until they have another place. */
const stranded = (words, forget, pictures = []) => h("div", "card", h("p", "", "You wrote this here, and it was not sent or saved."), words && h("div", "me", saidBy(words)), pictures.length > 0 && h("p", "small", many(pictures.length, "picture")), h("div", "quiets",
  words && button("quiet", () => copy(words), icon("copy", 16), "Copy"),
  button("quiet", () => {
    const to = draft("new");
    if (to.pictures.length + pictures.length > 8) return tell("A message takes up to 8 pictures. Take some out of the new chat first.", true);
    to.words = rcpOver(words, to.words); to.pictures.push(...pictures); forget(); open("new");
  }, icon("chat", 16), "Put into a new chat"),
  button("quiet", () => sure("Throw this away?", "What you wrote here is lost then.", "Throw away", forget), icon("bin", 16), "Throw away")));
const grow = () => { text.style.height = "auto"; text.style.height = Math.min(text.scrollHeight + 2, innerHeight * 0.38) + "px"; };
const refuse = why => { $("refused").textContent = why ?? ""; $("refused").hidden = !why; };
/** All of it, as it is sent. */
const whole = () => pack(draft().quotes, text.value);
/** One on its way into the running answer, as the PC names it: in a line, with a word about quotes and pictures behind it. */
const onWay = (line, words) => { const said = own(words).split(/\s+/).filter(Boolean).join(" "); return line === said || line.startsWith(said + " ["); };
/** How often the PC has it: said, or waiting for the answer to end. */
const count = words => says.filter(m => m.me === words).length + (head?.waiting ?? []).filter(w => w.text === words).length + (head?.given ?? []).filter(line => onWay(line, words)).length;
/** What was written after these words, once they are sent. Nothing if it does not go on from them. */
const since = (all, sent) => { const left = all.trimStart(); return left.startsWith(sent) && /^(\s|$)/.test(left.slice(sent.length)) ? left.slice(sent.length).trimStart() : null; };
/** The PC had it all along, so it must not stand there as if it were still to be sent. */
const arrived = () => {
  const one = tries.get(chat()), d = draft();
  if (sending || !one?.lost || count(one.words) <= one.had) return;
  tries.delete(chat()); refuse("");
  const left = since(whole(), one.words), sent = JSON.parse(one.same)[1];
  if (left === null) return;
  Object.assign(d, { words: left, quotes: [], pictures: d.pictures.filter(p => !sent.includes(p.id)) });
  text.value = left; drawBox(); grow();
};
text.addEventListener("input", () => { draft().words = text.value; const one = tries.get(chat()); if (!sending && one && since(whole(), one.words) === null) tries.delete(chat()); grow(); drawBox(); });
// With a real keyboard Enter sends, as on the PC. On glass it starts a new line.
text.addEventListener("keydown", e => { if (e.key === "Enter" && !e.shiftKey && !e.isComposing && matchMedia("(hover: hover) and (pointer: fine)").matches) { e.preventDefault(); $("send").click(); } });

/** Makes a photo small enough for the way and for a model. It also becomes a format that every model takes. */
const smaller = async file => {
  const whole = await createImageBitmap(file, { imageOrientation: "from-image" }), by = Math.min(1, 1800 / Math.max(whole.width, whole.height)), c = make("canvas");
  c.width = Math.max(1, Math.round(whole.width * by)); c.height = Math.max(1, Math.round(whole.height * by));
  const pen = c.getContext("2d"); pen.fillStyle = "#fff"; pen.fillRect(0, 0, c.width, c.height); pen.drawImage(whole, 0, 0, c.width, c.height); whole.close();
  return c.toDataURL("image/jpeg", 0.85);
};
$("photo").onclick = () => addSheet();
/** What else goes with a message, and how it is answered. */
const addSheet = () => sheet("Add", (body, one) => {
  const inNew = at.at === "new", key = place();
  one.redraw = () => {
    const now = inNew ? start() : head;
    if (!now || place() !== key) return;
    // The phone opens its own choice of pictures only while a finger is on the glass, so that comes before the sheet closes.
    const all = [menuLine("photo", "Photos", () => { $("files").click(); shut(); }, "Up to 8, from your pictures or the camera")];
    const kind = now.modes?.length ? aheadSwitch(now, inNew, !inNew && (head?.running || head?.loading || !!head?.shortening)) : null;
    if (kind) all.push(kind);
    if (now.fast) all.push(h("div", "row-switch", h("div", "row menu", icon("bolt"), h("span", "words", h("b", "", "Fast"), h("small", "", now.fast.about))), toggle("Fast", now.fast.on, on => setFast(now, on, one))));
    if (now.efforts?.length > 2) all.push(h("div", "effort", h("b", "", "How hard it thinks"), pick("How hard it thinks", now.efforts, now.effort, id => setEffort(id).catch?.(e => tell(e.message, true))), h("small", "", now.efforts.find(e => e.id === now.effort)?.about ?? "")));
    fill(body, all);
  };
  one.redraw();
});
const setEffort = id => at.at === "new" ? (fresh = { ...fresh, effort: id }, drawBox(), sheets.at(-1)?.redraw?.(), true) : act("chat.effort", { chat: chat(), effort: id });
const setFast = async (now, on, one) => {
  const f = now.fast, set = to => at.at === "new" ? (fresh = { ...fresh, fast: { ...f, on: to } }, drawBox(), true) : act("chat.fast", { chat: chat(), on: to });
  if (!on || !f.asks) return set(on);
  sure("Turn on fast mode?", f.about, "Turn on", () => set(true), "");
  // It is on only once that is answered.
  setTimeout(() => one?.redraw?.(), 0); return {};
};
$("files").onchange = async () => {
  const key = chat() ?? "new", to = draft(key), files = [...$("files").files];
  $("files").value = ""; calm();
  if (to.pictures.length + files.length > 8) tell("A message takes up to 8 pictures.", true);
  const all = files.slice(0, 8 - to.pictures.length).map(file => ({ file, url: "", id: "", busy: true }));
  to.pictures.push(...all); drawBox();
  for (const one of all) {
    // Meanwhile they may have gone along to another chat, or been taken out.
    if (![...drafts.values()].some(d => d.pictures.includes(one))) continue;
    try {
      one.url = await smaller(one.file).catch(() => { throw new Error("This picture cannot be read."); });
      drawBox();
      one.id = (await post("/api/picture", { data: one.url.slice(one.url.indexOf(",") + 1) }, 70000)).id; one.busy = false;
    } catch (e) { drafts.forEach(d => { d.pictures = d.pictures.filter(p => p !== one); }); tell(e.message, true); }
    drawBox();
  }
};

/** What a new chat starts with: as on the PC, until something else is picked here. */
let fresh = {};
const start = () => {
  const s = { ...home.start, ...fresh };
  // Full access may have been switched off on the PC since it was picked here.
  if (!s.modes?.some(m => m.id === s.mode)) s.mode = home.start?.mode;
  return s;
};
const allWhy = () => at.at === "new" ? home.start?.why ?? "" : head?.why ?? "";

/** When Stop last came under a finger that was on its way to Send. */
let stopCame = 0;
const drawBox = () => {
  const inNew = at.at === "new", d = draft(), now = inNew ? start() : head, running = !inNew && !!head?.running, why = allWhy();
  if (!inNew && !chat()) return;
  $("pictures").hidden = !d.pictures.length;
  $("pictures").replaceChildren(...d.pictures.map(p => { const box = h("div", "thumb" + (p.busy ? " busy" : "")), i = make("img"); if (p.url) { i.src = p.url; i.alt = "A picture for this message"; box.append(i); } box.append(tool("close", "Take it out", () => { d.pictures = d.pictures.filter(o => o !== p); drawBox(); })); return box; }));
  drawQuotes(d);
  const alone = $("send").hidden || $("stop").hidden, has = !!(text.value.trim() || d.pictures.length || d.quotes.some(q => q.reply)), ready = !d.pictures.some(p => p.busy);
  if (running && ($("stop").hidden || !has && !$("send").hidden)) stopCame = Date.now();
  $("stop").hidden = !running; $("send").hidden = running && !has;
  // One button less beside the words, and they may fit into fewer lines.
  if (alone !== ($("send").hidden || $("stop").hidden)) grow();
  $("send").disabled = sending || !has || !ready || !!why || (inNew ? !home.start : !head || head.closed || head.loading);
  $("send").setAttribute("aria-label", running ? "Send when this answer is done" : "Send");
  $("photo").disabled = inNew ? !home.start : !head || !!head.closed || !!head.loading;
  $("why").hidden = !why; $("why").textContent = why;
  text.placeholder = d.quotes.length && !has ? "Write something to go with the quote" : inNew ? "What should it do?" : running ? "Write the next message" : "Message the model";
  const chips = [];
  if (now?.name) {
    chips.push(paint(chip(now.model ? `Model: ${now.name}` : now.name, () => pickModel(now.model, (id, m) => inNew ? (fresh = { ...fresh, model: id, name: m.name, color: m.color, paid: m.paid, fast: m.fast }, drawBox(), draw(), true) : act("chat.model", { chat: chat(), model: id })), now.model && make("i", "dot"), h("span", "", now.name + (now.paid ? " (API key)" : "")), icon("down", 14)), now.color));
    const mode = now.modes?.find(m => m.id === now.mode);
    if (mode) { const b = chip("Access", () => choose("What it may do", now.modes, now.mode, id => inNew ? (fresh = { ...fresh, mode: id }, drawBox(), true) : act("chat.mode", { chat: chat(), mode: id })), h("span", "", mode.name), icon("down", 14)); if (now.mode === "full") b.classList.add("warn"); b.disabled = !inNew && (running || head?.loading || !!head?.shortening); chips.push(b); }
    // What is not as usual shows here too. All of it is changed behind the plus.
    const set = [now.plans && "Plan first", now.fast?.on && "Fast", now.efforts?.length > 2 && now.effort !== "auto" && now.efforts.find(e => e.id === now.effort)?.name].filter(Boolean);
    if (set.length) chips.push(chip(`Also: ${set.join(", ")}`, addSheet, h("span", "", set.join(", "))));
  }
  $("chips").replaceChildren(...chips); $("chips").hidden = !chips.length;
  drawStrip();
};
/** What goes on besides the answer, over the box: only while there is something. */
const drawStrip = () => {
  const all = [], h_ = at.at === "chat" ? head : null, one = (sign, words, open, kind = "") => all.push(button("note " + kind, open, icon(sign, 16), h("span", "", words), open && icon("next", 14)));
  if (h_?.plan) one("steps", aheadLine(h_.plan), aheadSheet, h_.plan.go && h_.plan.again ? "" : "wait");
  if (h_?.todo) one("steps", h_.todo.line, todoSheet);
  if (h_?.aside) one("side", h_.aside.busy ? `On the side: ${own(h_.aside.question)}` : h_.aside.error ? "The side question got no answer" : `Answered on the side: ${own(h_.aside.question)}`, sideSheet);
  if (h_?.shortening) one("squeeze", h_.clearing ? "Clearing out old tool output." : "Compacting the chat. The model writes a summary of its beginning.", null, "busy");
  if (h_?.notice) one("squeeze", h_.notice, null, "whole");
  if (h_?.left) one("undo", `${many(h_.left, "message")} left out, because the PC went back in this chat`, null);
  const n = (h_?.given?.length ?? 0) + (h_?.waiting?.length ?? 0);
  if (n) one("chat", h_.paused ? `${many(n, "message")} on hold` : n === 1 ? `Next: ${own(h_.waiting[0]?.text ?? "") || h_.given[0] || "a picture"}` : `${n} messages wait for this answer to end`, waitingSheet, h_.paused ? "wait" : "");
  $("strip").hidden = !all.length; $("strip").replaceChildren(...all);
};
const enterBox = () => { text.value = draft().words; refuse(tries.get(chat())?.why); grow(); drawBox(); };

$("send").onclick = async () => {
  const typed = text.value.trim(), id = chat(), key = id ?? "new", d = draft(), quotes = [...d.quotes], words = pack(quotes, typed), pictures = d.pictures.map(p => p.id);
  if (!typed && !pictures.length && !quotes.some(q => q.reply) || sending) return;
  const same = JSON.stringify([words, pictures]);
  // The PC may have it although its answer got lost. By this name it knows it again and does not do it twice.
  if (tries.get(key)?.same !== same) tries.set(key, { same, words, key: crypto.randomUUID(), had: count(words) });
  sending = true; refuse(""); calm(); drawBox();
  const one = tries.get(key);
  try {
    if (id) await post("/api/send", { chat: id, text: words, key: one.key, pictures });
    else {
      const s = start(), made = await act("chat.new", { key: one.key, folder: s.folder, model: s.model, effort: s.effort, fast: !!s.fast?.on, mode: s.mode, plans: !!s.plans, text: words, pictures });
      sending = false; tries.delete(key); drafts.delete(key); fresh = { folder: s.folder };
      // What was written meanwhile goes along to the chat.
      draft(made.id).words = since(d.words, typed) ?? d.words;
      draft(made.id).pictures = d.pictures.filter(p => !pictures.includes(p.id));
      // Somebody who went on to another chat meanwhile may be writing there.
      if (at.at === "new") { text.value = ""; go({ at: "chat", id: made.id, deep: true }, true); } else drawBox();
      return;
    }
    tries.delete(key);
    // What was typed stays until the PC has it.
    d.words = since(d.words, typed) ?? d.words;
    d.quotes = d.quotes.filter(q => !quotes.includes(q));
    d.pictures = d.pictures.filter(p => !pictures.includes(p.id));
    if (chat() === id) { text.value = d.words; grow(); scroll.scrollTop = scroll.scrollHeight; }
  } catch (e) {
    one.lost = true; one.why = e.message;
    if ((chat() ?? "new") === key) refuse(e.message);
  }
  sending = false; arrived(); drawBox();
};
$("stop").onclick = () => { if (Date.now() - stopCame > 700) press($("stop"), () => post("/api/stop", { chat: chat(), i: says.length - 1 })); };

/* Which model. */

let models = null, modelsAt = 0;
const readModels = async () => {
  if (!models?.length || Date.now() - modelsAt > 60000) { models = (await act("chat.models")).groups; modelsAt = Date.now(); }
  return models;
};
const pickModel = (now, done, { title = "Model", also } = {}) => sheet(title, async (body, one) => {
  const find = make("input", "seek"), all = make("div", "models");
  find.type = "search"; find.placeholder = "Search models"; find.setAttribute("aria-label", "Search models");
  all.append(none("Asking for your models…")); put(body, find, all);
  const pickOne = (b, id, m) => async () => { if (id === now || await press(b, async () => done(id, m))) shutOnly(one); };
  const fill = groups => {
    const words = find.value.toLowerCase().split(/\s+/).filter(Boolean);
    const rows = groups.map(g => part(g.name, g.models.filter(m => words.every(w => `${m.id} ${m.title} ${g.name}`.toLowerCase().includes(w))).slice(0, words.length ? 60 : 40).map(m => {
      const more = [m.cyber, m.title !== m.name && m.title, g.paid && "costs extra, by API key", m.sees && "sees pictures"].filter(Boolean).join(", ");
      const b = line(() => {}, m.name, more, { color: m.color, end: m.id === now && icon("check"), kind: m.id === now ? "on" : "" });
      b.onclick = pickOne(b, m.id, { ...m, paid: g.paid }); return b;
    })));
    if (also && !words.length) { const b = line(() => {}, also.name, also.about, {}); b.onclick = pickOne(b, null, null); rows.unshift([b]); }
    const list = rows.flat(3);
    all.replaceChildren(...(list.length ? list : [none(groups.length ? "No model matches." : "No models yet. Sign in to a provider on the PC, or allow an API key there.")]));
  };
  try { const groups = await readModels(); if (!sheets.includes(one)) return; fill(groups); find.oninput = () => fill(groups); }
  catch (e) { all.replaceChildren(none(e.message)); }
}, { full: true });

/* A new chat: Wisp. Each ray is an account, as bright as what is left of its plan. */

SCREENS.new = {
  tab: "chats",
  top: () => ({ title: "New chat", back: true }),
  foot: () => true,
  enter: () => { enterBox(); readModels().then(() => at.at === "new" && draw()).catch(() => {}); },
  leave: () => { draft("new").words = text.value; },
  draw: () => {
    if (!home.start) return none("Loading…");
    const s = start(), folder = s.folders?.find(f => f.id === s.folder);
    const where = s.folders?.length ? button("where", () => choose("Folder", s.folders, s.folder, id => (fresh = { ...fresh, folder: id }, draw(), true)), icon("folder", 18), h("span", "", folder?.name ?? "Pick a folder"), icon("down", 16)) : none("No folder yet. Open one on the PC first.");
    return [rays(s), h("div", "middle", where, s.folders?.length ? h("p", "soft small", "The model works in this folder on your PC.") : null)];
  },
};
const rays = s => {
  const groups = (models ?? []).filter(g => g.models.length).slice(0, 7), mine = groups.findIndex(g => g.models.some(m => m.id === s.model)), n = Math.max(groups.length, 1);
  const high = Math.max(230, 74 + n * 34), mid = high / 2, box = drawing(`0 0 360 ${high}`), left = 78;
  box.setAttribute("class", "luma"); box.setAttribute("role", "group"); box.setAttribute("aria-label", "Models to start with");
  const y = i => high / 2 + (i - (n - 1) / 2) * 34;
  const enters = [112, mid + 4];
  box.append(shape("path", { d: `M0 ${mid + 40} L${enters[0]} ${enters[1]}`, class: "beam" }));
  groups.forEach((g, i) => {
    const first = g.models.find(m => m.id === g.first) ?? g.models[0], on = i === mine, one = on ? g.models.find(m => m.id === s.model) : first;
    const used = home.limits.filter(l => l.whole !== false && l.color === first.color && !g.paid).reduce((most, l) => Math.max(most, l.used), -1);
    const from = [118, mid], pickIt = () => { fresh = { ...fresh, model: one.id, name: one.name, color: one.color, paid: g.paid }; drawBox(); draw(); };
    const ray = shape("g", { class: "ray" + (on ? " on" : ""), role: "button", tabindex: 0, "aria-pressed": String(on), "aria-label": `${g.name}, ${one.name}` },
      shape("path", { d: `M${from[0]} ${from[1]} L212 ${y(i)}`, class: "light" }), shape("rect", { x: 206, y: y(i) - 17, width: 154, height: 34, class: "hit" }));
    const name = shape("text", { x: 220, y: y(i) + (used >= 0 ? -1 : 5) }), left_ = shape("text", { x: 220, y: y(i) + 12, class: "left" });
    name.textContent = g.name.length > 19 ? g.name.slice(0, 18) + "…" : g.name; ray.append(name);
    if (used >= 0) { left_.textContent = used >= 100 ? "used up for now" : `${Math.round(used)}% used`; ray.append(left_); }
    ray.addEventListener("click", pickIt); ray.addEventListener("keydown", e => { if (e.key === "Enter" || e.key === " ") { e.preventDefault(); pickIt(); } });
    box.append(paint(ray, first.color));
  });
  // Its face is over the place where the rays begin.
  box.append(wisp(left - 28, mid - 62, 122));
  return box;
};

/* One chat. */

/** The next chat that asks something: after this one in the list, then from its start. */
const nextAsks = id => { const i = home.chats.findIndex(c => c.id === id); return [...home.chats.slice(i + 1), ...home.chats.slice(0, i + 1)].find(c => c.state === "asks" && c.id !== id); };
/** The list may be another one by the time it is touched. */
const moreAsk = n => { const b = button("others", () => { const to = nextAsks(at.id); if (to) go({ at: "chat", id: to.id, deep: true }, true); }, h("span", "state asks", `${n} more`)); b.setAttribute("aria-label", "Open the next one that needs you"); return b; };

SCREENS.chat = {
  tab: "chats", own: true,
  top: () => {
    const c = home.chats.find(c => c.id === at.id), others = home.chats.filter(c => c.state === "asks" && c.id !== at.id).length;
    return { title: head?.title ?? c?.title ?? "", about: head?.running && !says.at(-1)?.ask && c?.doing || (head?.folder ?? c?.folder ?? ""), back: true, tools: [others && moreAsk(others), head && !head.closed && tool("more", "More", chatMenu)].filter(Boolean) };
  },
  foot: () => !!head && !head.gone,
  enter: () => { head = null; says = []; shown = []; asked = ""; failed = ""; opened = 0; scroll.replaceChildren(); enterBox(); },
  leave: () => { if (at.id) draft(at.id).words = text.value; clearTimeout(reopen); $("jump").hidden = true; letGo(); },
  draw: () => drawChat(),
};
const openChat = async () => {
  // The PC keeps only a few chats at hand and puts the others away.
  const id = chat(), left = opened + 5000 - Date.now();
  clearTimeout(reopen);
  if (left > 0) { reopen = setTimeout(() => { if (chat() === id && head?.closed && (!head.gone || at.team)) openChat(); }, left); return; }
  opened = Date.now();
  // An agent's chat is in no list, so its swarm has to name it.
  try { await (at.team ? act("team.open", at.team) : post("/api/open", { chat: id })); }
  catch (e) { if (chat() === id) { failed = e.message; drawChat(); } }
};
const drawChat = () => {
  const low = near() || !shown.length;
  if (!head || head.closed || head.loading || !says.length) {
    const id = chat(), words = whole(), { pictures } = draft(), left = head?.gone && !at.team && (words || pictures.length > 0);
    shown = [];
    fill(scroll, left && stranded(words, () => { drafts.delete(id); tries.delete(id); text.value = ""; if (chat() === id) drawChat(); }, pictures), none(head?.gone && !at.team ? "This chat is no longer on the PC." : head && !head.closed && !head.loading ? "Nothing was said here yet." : failed || "Opening the chat…"));
    return;
  }
  const first = !shown.length;
  if (first) scroll.replaceChildren();
  while (shown.length > says.length) shown.pop().box.remove();
  says.forEach((m, i) => {
    let s = shown[i];
    const ways = head.ways && i === says.length - 1 && !m.live ? JSON.stringify(head.ways) : "";
    if (s && s.of === m && s.ways === ways && !s.late) return;
    if (!s) { s = shown[i] = { box: make("section"), said: make("div"), ask: make("div"), steps: null }; s.box.append(s.said, s.ask); scroll.append(s.box); }
    s.of = m; s.ways = ways;
    drawSaid(s, m, i);
    // It stays as it is while it is the same question, or what was typed would be gone.
    const key = m.ask ? [m.ask.key, ...(m.ask.about ?? [])].join() : "";
    if (s.key !== key) { s.key = key; s.ask.replaceChildren(...(m.ask ? [askCard(m.ask)] : [])); }
    const more = s.ask.querySelector(".more");
    if (more) { more.hidden = !m.rest; more.textContent = m.rest === 1 ? "1 more waits after this one." : `${m.rest} more wait after this one.`; }
  });
  // Who comes back to a chat finds it where it was.
  const was = first && fromBelow ? places.get(place()) : null;
  if (was != null) scroll.scrollTop = was; else if (low && !picked) scroll.scrollTop = scroll.scrollHeight;
  if (!low && says.at(-1).live) $("low").classList.add("fresh");
  // A new question comes into view by itself, but only for who is at the end anyway.
  const ask = says.at(-1).ask;
  if (filled.get(chat())?.key !== ask?.key) filled.delete(chat());
  if (ask && ask.key !== asked && low && was == null) shown.at(-1).ask.scrollIntoView({ block: "start" });
  asked = ask?.key ?? "";
  reach();
  drawJump();
};
const drawSaid = (s, m, i) => {
  // Drawing it anew would take away what somebody is highlighting in it.
  if (s.late = holds(s.said)) return;
  const id = chat(), it = paint(make("div", "it" + (m.live ? " live" : "")), m.color), mine = h("div", "me", saidBy(m.me));
  it.append(make("div", "who", m.model));
  for (const n of m.notes) it.append(make("div", "small", n));
  if (m.did || m.steps) {
    const b = button("steps" + (s.open ? " open" : ""), () => { s.open = !s.open; drawSaid(s, m, i); if (s.open) readSteps(s, i); }, icon("next", 14), h("span", "", m.steps || many(m.did, "step")));
    b.setAttribute("aria-expanded", String(!!s.open));
    it.append(b);
    if (s.open) it.append(h("ol", "did", (s.steps ?? []).map(t => h("li", t.state, h("b", "", t.title + (t.state === "failed" ? " (failed)" : "")), t.raw && h("code", "", t.raw), t.said && h("pre", "", t.said))), !s.steps && h("li", "", "Loading…")));
    if (s.open && s.seen !== m.steps + m.did) readSteps(s, i);
  }
  if (m.reply.trim()) it.append(markdown(m.reply.trim()));
  if (m.made?.length) it.append(...madeUnder(s, m.made, id, i));
  if (m.crew?.length) it.append(crewCard(m.crew, id));
  if (m.live && !m.ask) it.append(make("div", "busy", "Working"));
  if (m.why || m.error) it.append(h("div", "bad", m.why || m.error));
  if (m.why && m.error && m.error !== m.why) it.append(h("details", "", make("summary", "", "What the service said"), h("pre", "", m.error)));
  if (m.end) it.append(make("div", "small", m.end));
  if (m.knew) it.append(knewLine(m.knew, i));
  if (m.files) it.append(filesCard(m.files, i));
  if (m.ran) it.append(ranCard(m.ran, { chat: id }));
  if (m.skills) it.append(make("div", "small", m.skills));
  if (s.ways) it.append(waysOn(head.ways, i));
  if (!m.live && m.reply.trim()) it.append(h("div", "after", tool("copy", "Copy the answer", () => copy(m.reply.trim())), m.used && h("small", "", m.used)));
  if (m.pictures) {
    s.pictures ??= h("div", "seen", Array.from({ length: Math.min(m.pictures, 8) }, (_, n) => shot(id, i, n)));
    mine.append(s.pictures);
  }
  // What a model goes on with after a summary has no words of the person's.
  s.said.replaceChildren(...(m.me || m.pictures ? [mine, it] : [it]));
};
const readSteps = async (s, i) => {
  const m = s.of;
  if (s.reading) return;
  s.reading = true;
  try { s.steps = (await act("chat.steps", { chat: chat(), at: i })).steps; s.seen = m.steps + m.did; }
  catch (e) { s.steps ??= []; s.seen = m.steps + m.did; tell(e.message, true); }
  // While it works there is a next one soon enough.
  setTimeout(() => { s.reading = false; if (shown[i] === s && s.open) { const low = near() && !picked; drawSaid(s, s.of, i); if (low) scroll.scrollTop = scroll.scrollHeight; } }, m.live ? 900 : 0);
};
const waysOn = (w, i) => {
  const id = chat(), b = (kind, label, name, body) => { const e = button(kind, () => press(e, () => act(name, { chat: id, at: i, ...body })), label); return e; };
  const l = w.limit, then = l?.can && (l.waits ? b("", "Do not go on by itself", "chat.wait", { on: false }) : b("main", "Go on by itself then", "chat.wait", { on: true }));
  return h("div", "buttons", l && h("p", "small", l.text), then, w.again && b(l?.can || w.key ? "" : "main", "Try again", "chat.again"), w.other && b("", `Try with ${w.other.name}${w.other.paid ? " (API key)" : ""}`, "chat.again", { model: w.other.model }), w.go_on && b("main", "Continue", "chat.go_on"), w.sign_in && h("p", "small", "Signing in again works only on the PC, on its Providers page."), w.key && h("p", "small", "An API key can be turned on only on the PC, in its Settings."));
};
const drawJump = () => {
  const card = chat() && shown.length && shown.at(-1).key ? shown.at(-1).ask : null, it = card?.getBoundingClientRect(), top = $("top").getBoundingClientRect().bottom, end = $("foot").getBoundingClientRect().top;
  $("jump").hidden = !card || it.top < end - 60 && it.bottom > top + 60;
  $("low").hidden = !chat() || !shown.length || !$("jump").hidden || near();
  if ($("low").hidden) $("low").classList.remove("fresh");
};
$("low").onclick = () => scroll.scrollTo({ top: scroll.scrollHeight, behavior: "smooth" });
$("jump").onclick = () => shown.at(-1)?.ask.scrollIntoView({ block: "start", behavior: "smooth" });
scroll.addEventListener("scroll", drawJump, { passive: true });

/** A picture that was sent. It is asked for once it can be seen, one after the other. */
let shots = Promise.resolve();
const watch = new IntersectionObserver(all => { for (const { target: b, isIntersecting } of all) if (isIntersecting) { watch.unobserve(b); shots = shots.then(b.read).catch(() => {}); } }, { root: scroll, rootMargin: "150px" });
const shot = (id, i, n) => {
  const b = button("shot", () => press(b, b.read), icon("photo"));
  b.setAttribute("aria-label", "Show the picture");
  b.read = async () => {
    if (!b.isConnected || b.querySelector("img")) return;
    const small = make("img"); small.src = (await act("chat.picture", { chat: id, at: i, n })).data; small.alt = "A picture you sent";
    b.replaceChildren(small);
    b.onclick = () => sheet("Picture", body => { const big = small.cloneNode(); big.className = "big"; put(body, big); }, { full: true });
  };
  watch.observe(b); return b;
};

/* What an answer changed in the folder. */

const signs = (plus, minus) => h("span", "signs", plus > 0 && h("i", "plus", `+${plus}`), minus > 0 && h("i", "minus", `\u2212${minus}`));
const filesCard = (f, i) => {
  const id = chat(), who = { chat: id, at: i, key: f.key };
  if (f.not) return h("div", "small", f.not);
  const back = again => { const b = button("quiet", () => sure(again ? "Undo that?" : "Undo these changes?", again ? "The files become what the model had made of them." : "The files become what they were before this answer. What was changed since stays as it is.", again ? "Undo that" : "Undo", async () => {
    const said = await act("chat.undo", { ...who, again });
    if (said.left?.length) tell(`Not put back: ${said.left.join("; ")}`, true); else tell(`Put back ${many(said.back, "file")}`);
  }), icon("undo", 16), again ? "Undo that" : "Undo"); return b; };
  return h("div", "files", button("sum", () => filesSheet(who), icon("files", 18), h("span", "", `${many(f.n, "file")} changed`), signs(f.plus, f.minus), icon("next", 14)),
    h("div", "quiets", f.can_undo && back(false), f.back > 0 && back(true), (() => { const b = button("quiet", () => press(b, () => act("chat.explain", who)), "Explain"); return b; })()), f.back > 0 && h("small", "", `${many(f.back, "file")} put back`));
};
const filesSheet = who => sheet("Changed files", async body => {
  put(body, none("Loading…"));
  try {
    const { files } = await act("chat.files", who);
    fill(body, ...files.map(f => line(() => diffSheet(who, f), f.path.split(/[\\/]/).pop(), f.path, { end: h("span", "ends", f.state && h("small", f.state, f.state), f.back && h("small", "", "put back"), signs(f.plus, f.minus)) })));
  } catch (e) { fill(body, none(e.message)); }
}, { full: true });
const diffSheet = (who, f) => sheet(f.path.split(/[\\/]/).pop(), async body => {
  put(body, none("Loading…"));
  try {
    const d = await act("chat.diff", { ...who, path: f.path });
    if (d.not || !d.text) return fill(body, none(d.not || "There is nothing to show."));
    const lines = d.text.split("\n"), first = lines.findIndex(l => l.startsWith("@@")), box = make("div", "diff");
    for (const l of lines.slice(Math.max(first, 0))) box.append(l.startsWith("@@") ? make("div", "gap", l.replace(/^@@ -\d+(?:,\d+)? \+(\d+).*?@@ ?/, "Line $1  ")) : make("div", l[0] === "+" ? "plus" : l[0] === "-" ? "minus" : "", l || " "));
    fill(body, h("p", "small", f.path), h("div", "wide", box), d.cut && h("p", "small", "It is longer than this. The rest is on the PC."));
  } catch (e) { fill(body, none(e.message)); }
}, { full: true });

/* What else there is to do with a chat. */

const menuLine = (sign, label, act, about) => line(act, label, about, { before: icon(sign), kind: "menu" });
const chatMenu = () => sheet(head.title, (body, one) => {
  const id = chat(), h_ = head, busy = h_.running || h_.loading || h_.shortening, next = f => () => shut(f);
  const pinIt = line(async () => { if (await press(pinIt, () => act("chat.pin", { chat: id, on: !h_.pinned }))) shutOnly(one); }, h_.pinned ? "Unpin" : "Pin to the top", "", { before: icon("pin"), kind: "menu" });
  const clear = line(async () => { if (await press(clear, () => act("chat.clear", { chat: id }))) shutOnly(one); }, "Clear out old tool output", `What commands and files gave back goes. So do older thinking, long blocks of code, and long texts between tags, such as skills or rules, also yours. Other words stay, and the model can look up most of what went.${h_.by_use ? " Your next message costs more once, because the model reads the chat anew." : ""}`, { before: icon("squeeze"), kind: "menu" });
  const squeeze = menuLine("squeeze", "Compact", next(() => writing("Compact this chat", { label: "What has to stay in the summary", hint: "What has to stay in it, such as all addresses and names. You can leave this empty.", rows: 3, yes: "Compact", of: id }, text => act("chat.shorten", { chat: id, text }))), `The model writes a summary of its beginning. You can say what has to stay in it. It is kept in the Vault too. ${h_.cost ?? ""}`.trim());
  clear.disabled = squeeze.disabled = busy || !!h_.why;
  put(body, ...[
    h_.full != null && h("div", "fill", h("span", "small", `${Math.round(h_.full)}% full`), meter(h_.full, h_.color)),
    h_.side && menuLine("side", "Ask on the side", next(sideSheet), "The model answers now, and the chat does not change."),
    trailMenu(next),
    !h_.swarm && menuLine("pen", "Rename", next(() => writing("Rename the chat", { value: h_.title }, title => act("chat.name", { chat: id, title })))),
    !h_.swarm && pinIt, !h_.swarm && menuLine("clock", "Set aside…", next(() => workLater(id, h_.title)), "It comes back at a time, or when you are at the PC."), clear, squeeze,
    h_.swarm && menuLine("swarm", "Show its swarm", next(() => open("team", { id: h_.swarm }))),
    !h_.swarm && menuLine("bin", "Remove from the list", next(() => removeChat(id))),
  ].filter(Boolean));
});
const todoSheet = () => sheet("Task list", (body, one) => {
  const id = chat(), doing = name => { const go = async () => { await act("chat.list", { chat: id, act: name }); };
    const b = button(name === "Resume" ? "main" : name === "Delete" ? "danger" : "", () => name === "Delete" && head?.todo?.all.some(t => t.step === "now" || t.step === "open") ? sure("Delete this list?", "What the model did so far stays. If it is at work, it stops.", "Delete", go) : press(b, go), name);
    return b; };
  one.redraw = () => fill(body, h("p", "soft small", head?.todo?.about ?? "This list is gone."), head?.todo?.can?.length > 0 && h("div", "buttons", head.todo.can.map(doing)), ...(head?.todo?.all ?? []).map(t => h("div", "todo " + t.step, t.step === "done" ? icon("check", 16) : make("i", "dot"), h("span", "", t.text))));
  one.redraw();
});
const sideSheet = () => sheet("On the side", (body, one) => {
  const id = chat(), said = make("div"), box = make("textarea"), used = keeping(box, ["aside"]), go = button("main", async () => { if (box.value.trim() && await press(go, () => act("chat.aside", { chat: id, text: box.value.trim() }))) { box.value = ""; used(); } }, "Ask");
  box.rows = 3; box.placeholder = "Your question"; box.setAttribute("aria-label", "Your question");
  put(body, h("p", "soft small", "The model answers from what it knows of this chat, and the chat does not change."), said, box, h("div", "buttons", go));
  let was = null;
  one.redraw = () => {
    const a = head?.aside, now = JSON.stringify(a ?? null);
    go.disabled = !!a?.busy || !head?.side;
    if (now === was) return;
    was = now;
    said.replaceChildren(...(a ? [h("div", "me", saidBy(a.question)), paint(h("div", "it" + (a.busy ? " live" : ""), a.answer.trim() && markdown(a.answer.trim()), a.busy && !a.answer.trim() && make("div", "busy", "Working"), a.error && h("div", "bad", a.error)), head.color),
      h("div", "quiets", a.answer.trim() && button("quiet", () => copy(a.answer.trim()), icon("copy", 16), "Copy"), (() => { const b = button("quiet", async () => { if (await press(b, () => act("chat.aside_close", { chat: id }))) shutOnly(one); }, icon("close", 16), "Put it away"); return b; })())] : []));
  };
  one.redraw();
}, { full: true });
const waitingSheet = () => sheet("Waiting messages", (body, one) => {
  const id = chat();
  // What was asked to go. The PC may have done it although its answer got lost, so what it lists counts as well.
  let out = null;
  const gone = () => { const { key } = out, e = tell("Message removed.", false, () => act("chat.next_undrop", { chat: id, key }).catch(e => tell(e.message, true)), "Undo"); out = null; setTimeout(() => e.remove(), 8000); };
  const remove = async w => {
    const mine = out = { key: w.key, text: w.text, had: count(w.text) };
    try { await act("chat.next_drop", { chat: id, key: w.key }); if (out === mine) gone(); }
    catch (e) { if (out !== mine) return; if (e.message !== SILENT) out = null; throw e; }
  };
  one.redraw = () => {
    const h_ = head?.waiting ? head : null, all = [];
    // One that went out by itself meanwhile is in the chat now.
    if (out && h_ && !h_.waiting.some(w => w.key === out.key)) { if (count(out.text) < out.had) gone(); else out = null; }
    if (!h_ || !(h_.given.length + h_.waiting.length)) return void fill(body, none("Nothing waits any more."));
    if (h_.paused) { const b = button("main", async () => { await press(b, () => act("chat.next_go_on", { chat: id })); }, "Go on with them"); all.push(h("p", "soft", "On hold. Nothing here goes out by itself."), h("div", "buttons", b)); }
    if (h_.given.length) { const b = button("quiet", () => press(b, () => act("chat.next_back", { chat: id })), icon("undo", 16), "Take back"); all.push(...h_.given.map(t => h("div", "card", h("p", "", t), h("small", "", "Goes into the answer at its next step"))), h("div", "quiets", b)); }
    for (const w of h_.waiting) {
      const now = button("quiet", () => press(now, () => act("chat.next_now", { chat: id, key: w.key })), icon("send", 16), "Send now"), drop_ = button("quiet", () => press(drop_, () => remove(w)), icon("bin", 16), "Remove");
      const [quotes, rest] = unpack(w.text);
      all.push(h("div", "card", w.text ? saidBy(w.text) : h("p", "", w.pictures ? many(w.pictures, "picture") : ""), h("div", "quiets", w.now && now, button("quiet", () => writing("Change the message", { value: rest, rows: 5, of: w.key }, text => act("chat.next_edit", { chat: id, key: w.key, text: pack(quotes, text) })), icon("pen", 16), "Edit"), drop_)));
    }
    fill(body, ...all);
  };
  one.redraw();
});

/* A question of the model's. */

/** What is filled in so far, by chat. It is there again when the chat is, and goes with its question. */
const filled = new Map();
const askCard = (ask, where = chat()) => {
  const card = make("div", "ask"), buttons = make("div", "buttons"), refused = make("p", "bad"), read = [];
  const was = filled.get(where)?.key === ask.key ? filled.get(where).given : [];
  const keep = () => filled.set(where, { key: ask.key, given: ask.fields.map((f, i) => ({ ...read[i](), secret: f.secret })) });
  card.addEventListener("input", keep);
  card.append(make("h2", "", ask.allow ? "Allow this?" : "The model asks"));
  // Only its claim. What would run stands below it, whole.
  if (ask.says) card.append(make("p", "says", `The model says: ${ask.says}`));
  if (ask.text) card.append(make("div", ask.fills ? "plain" : "what", ask.text));
  for (const text of ask.about ?? []) card.append(make("p", "small", text));
  const field = i => {
    const f = ask.fields[i], box = make("div", "field"), id = `f${i}-${ask.key.slice(0, 8)}`;
    if (f.kind === "choice") {
      if (f.label) box.append(make("div", "label", f.label));
      const marks = f.options.map((o, j) => {
        const line = make("label", "pick"), mark = make("input");
        mark.type = f.many ? "checkbox" : "radio"; mark.name = id; mark.checked = was[i]?.on[j] ?? o.on; mark.disabled = o.off;
        line.append(mark, make("span", "", o.label)); box.append(line);
        return mark;
      });
      const other = f.other ? make("input") : null;
      if (other) { other.value = was[i]?.typed ?? ""; other.placeholder = "Something else"; other.setAttribute("aria-label", "Something else"); box.append(other); }
      read[i] = () => ({ on: marks.map(m => m.checked), typed: other?.value ?? "" });
    } else if (f.kind === "card") {
      let side = was[i]?.side ?? null;
      const sides = make("div", "sides");
      const pick = (text, means) => { const b = make("button", "", text); b.setAttribute("aria-pressed", String(side === means)); b.onclick = () => { side = side === means ? null : means; for (const [e, m] of all) e.setAttribute("aria-pressed", String(side === m)); keep(); }; return [b, means]; };
      const all = [pick(f.yes, true), pick(f.no, false)];
      sides.append(all[0][0], all[1][0]); box.append(make("div", "label", f.label), sides);
      read[i] = () => ({ side });
    } else {
      const input = make(f.long ? "textarea" : "input");
      input.id = id; input.value = was[i]?.text ?? f.value; input.placeholder = f.hint; input.autocomplete = "off";
      if (f.long) input.rows = 4; else { input.type = f.secret ? "password" : "text"; if (f.number) input.inputMode = "decimal"; }
      if (f.label) { const l = make("label", "", f.label); l.htmlFor = id; box.append(l); } else input.setAttribute("aria-label", "Your answer");
      box.append(input);
      read[i] = () => ({ text: input.value });
    }
    return box;
  };
  for (const p of ask.parts) {
    if (p.field != null) card.append(field(p.field));
    else if (p.title != null) card.append(make("div", "title", p.title));
    else if (p.code != null) card.append(make("div", "what", p.code));
    else card.append(make("div", "plain", p.text));
  }
  const all = [];
  let wakes = 0, sent = false;
  const add = (label, main, body) => {
    const b = make("button", main ? "main" : "", label);
    b.onclick = async () => {
      sent = true; all.forEach(b => b.disabled = true); refused.hidden = true;
      try { await post("/api/answer", { chat: where, key: ask.key, ...body() }); filled.delete(where); }
      catch (e) { sent = false; refused.textContent = e.message; refused.hidden = false; all.forEach(b => b.disabled = false); }
    };
    all.push(b); buttons.append(b);
  };
  ask.options.forEach((o, i) => add(o, i === 0, () => ({ choice: i })));
  if (ask.fills) add("Send answer", true, () => ({ given: ask.fields.map((_, i) => read[i]()) }));
  if (ask.skip) add(ask.skip, false, () => ({ skip: true }));
  // A finger that was on its way to something else must not answer this, also when the card only moved.
  card.rest = () => { clearTimeout(wakes); all.forEach(b => b.disabled = true); wakes = setTimeout(() => { if (!sent) all.forEach(b => b.disabled = false); }, 700); };
  card.rest();
  refused.hidden = true;
  card.append(refused, buttons);
  card.append(make("p", "small more"));
  return card;
};
