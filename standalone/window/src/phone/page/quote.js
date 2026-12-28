/* Words of a chat that the next message answers. */

Object.assign(ICONS, { reply: "M9 7l-5 5 5 5M4 12h10a6 6 0 0 1 6 6v1", quote: "M5 6h14M5 18h14M9 10h10M9 14h10M5 10v4" });

/* A message of the person's: the words it answers, each a Markdown quote, and what is said to them. The PC has the same rules in quote.rs. */

const LONGEST = 2000, ENDING = 400;
/** Highlighted words as a quote takes them. The middle of long ones is left out. */
const quoted = words => {
  const all = [...words.trim().split(/\r\n?|\n/).map(l => l.trimEnd()).join("\n")];
  return all.length <= LONGEST ? all.join("") : `${all.slice(0, LONGEST - ENDING).join("").trimEnd()}\n[…]\n${all.slice(-ENDING).join("").trimStart()}`;
};
/** The message a model gets: each quote with the reply under it, then the rest. */
const pack = (quotes, rest) => [...quotes.flatMap(q => [q.text.split("\n").map(l => l ? "> " + l : ">").join("\n"), q.reply.trim()]), rest.trim()].filter(Boolean).join("\n\n");
const splitUp = text => {
  const parts = []; let code = false;
  for (const line of text.split(/\r?\n/)) {
    const words = code ? null : line.startsWith("> ") ? line.slice(2) : line === ">" ? "" : null, last = parts.at(-1), quote = words !== null;
    if (!quote && line.trimStart().startsWith("```")) code = !code;
    if (last?.quote === quote) last.text += "\n" + (words ?? line); else parts.push({ quote, text: words ?? line });
  }
  for (const p of parts) { p.text = p.text.replace(/^\n+|\n+$/g, ""); if (!p.quote) p.text = p.text.trimEnd(); }
  return parts.filter(p => p.text.trim());
};
/** The quotes a message starts with and the rest of it, to be written anew. What was not made by `pack` stays as it is. */
const unpack = text => {
  const quotes = []; let rest = "";
  for (const p of splitUp(text)) if (p.quote) { if (quotes.length) { quotes.at(-1).reply = rest; rest = ""; } quotes.push({ text: p.text, reply: "" }); } else rest = p.text;
  return pack(quotes, rest) === text.trim() ? [quotes, rest] : [[], text];
};
/** What the person says in it, without the words it answers. */
const own = text => { const all = splitUp(text), said = all.filter(p => !p.quote); return (said.length ? said : all).map(p => p.text).join("\n\n"); };
/** It as it shows: quotes with a line at their left. */
const saidBy = text => splitUp(text).map(p => make("div", p.quote ? "quoted" : "", p.text));

/* Words highlighted in what was said, for the next message to answer. */

let picked = "", letting = 0;
/** Somebody is highlighting words in it. */
const holds = box => { const s = getSelection(); return s.rangeCount > 0 && !s.isCollapsed && s.getRangeAt(0).intersectsNode(box); };
const highlighted = () => { const s = getSelection(); return chat() && s.rangeCount && !s.isCollapsed && scroll.contains(s.getRangeAt(0).commonAncestorContainer) ? quoted(s.toString()) : ""; };
const letGo = () => {
  clearTimeout(letting); picked = ""; $("picks").hidden = true;
  if (!getSelection().isCollapsed) getSelection().removeAllRanges();
  // News that came meanwhile.
  if (chat() && shown.some(s => s.late)) redo();
};
document.addEventListener("selectionchange", () => {
  const words = highlighted();
  clearTimeout(letting);
  if (words) { picked = words; $("picks").hidden = false; return; }
  // A finger on one of the buttons may end the highlighting before its tap counts.
  const look = sure => { if (down) letting = setTimeout(look, 100); else if (!sure) letting = setTimeout(look, 400, true); else if (!highlighted()) letGo(); };
  if (picked) look();
});
const addQuote = (words, reply) => { const d = draft(); d.quotes.push({ text: words, reply }); letGo(); drawBox(); };
const mayQuote = () => draft().quotes.length < 8 || void tell("A message takes up to 8 quotes.", true);
const replying = (words, reply, done) => sheet("Reply", (body, one) => {
  const e = make("textarea"), used = keeping(e, ["Reply", words], reply), go = button("main", () => { done(e.value.trim()); used(); shutOnly(one); }, "Add to the message");
  e.rows = 3; e.placeholder = "Your reply"; e.setAttribute("aria-label", "Your reply");
  body.append(make("div", "quoted", words), e, h("div", "buttons", go));
  setTimeout(() => { e.focus(); e.setSelectionRange(e.value.length, e.value.length); }, 60);
});
$("picks").append(
  button("", () => { const words = picked; if (words && mayQuote()) { letGo(); replying(words, "", reply => addQuote(words, reply)); } }, icon("reply", 20), "Reply"),
  button("", () => { if (picked && mayQuote()) addQuote(picked, ""); }, icon("quote", 20), "Quote"));
// The highlighting stays until the button has done its work.
$("picks").addEventListener("mousedown", e => e.preventDefault());
/** The quotes that go along, over the box. */
const drawQuotes = d => {
  const now = JSON.stringify(d.quotes);
  if ($("quotes").dataset.now === now) return;
  $("quotes").dataset.now = now; $("quotes").hidden = !d.quotes.length;
  $("quotes").replaceChildren(...d.quotes.map(q => h("div", "answers", button("note", () => replying(q.text, q.reply, reply => { q.reply = reply; drawBox(); }), icon("reply", 16), h("span", "", `“${q.text.replace(/\s+/g, " ").slice(0, 200)}”`), q.reply && h("small", "", "With reply")), tool("close", "Take the quote out", () => { d.quotes = d.quotes.filter(o => o !== q); drawBox(); }))));
};
WIPES.push(letGo);

