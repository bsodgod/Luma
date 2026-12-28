/* Markdown, built from elements and text only. */

/** In a document of the Vault, what [[a link]] does. Elsewhere those stay text. */
let wiki = null;

const inline = (into, text, deep = 0) => {
  if (deep > 6 || text.length > 20000) { into.append(text); return; }
  const mark = /(`+)([^`]|[^`][^]{0,2000}?[^`])\1(?!`)|(?<doc>\[\[[^\[\]\n]{1,300}\]\])|\*\*(?=\S)([^]{1,2000}?\S)\*\*|__(?=\S)([^_]{1,2000}?)__(?!\w)|~~([^~]{1,2000})~~|\*(?=[^\s*])([^*\n]{1,2000})\*|(?<!\w)_(?=[^\s_])([^_\n]{1,2000})_(?!\w)|!?\[([^\]\n]{0,1000})\]\(\s*<?([^\s()<>]{1,2000}(?:\([^\s()<>]{0,500}\)[^\s()<>]{0,1000})?)>?(?:\s+"[^"\n]{0,500}")?\s*\)|(https?:\/\/[^\s<>"'`)\]]{1,2000})|\\([\\`*_{}\[\]()#+\-.!~|>])/g;
  let at = 0;
  for (const m of text.matchAll(mark)) {
    into.append(text.slice(at, m.index));
    at = m.index + m[0].length;
    if (m[2] != null) into.append(make("code", "", m[2].replace(/^ (.*\S.*) $/, "$1")));
    else if (m.groups.doc) doc(into, m.groups.doc);
    else if (m[4] != null || m[5] != null) { const e = make("strong"); inline(e, m[4] ?? m[5], deep + 1); into.append(e); }
    else if (m[6] != null) { const e = make("s"); inline(e, m[6], deep + 1); into.append(e); }
    else if (m[7] != null || m[8] != null) { const e = make("em"); inline(e, m[7] ?? m[8], deep + 1); into.append(e); }
    else if (m[10] != null) link(into, m[9] || m[10], m[10]);
    else if (m[11] != null) { const url = m[11].replace(/[.,;:!?]+$/, ""); link(into, url, url); into.append(m[11].slice(url.length)); }
    else into.append(m[12]);
  }
  into.append(text.slice(at));
};
const doc = (into, text) => {
  const [to, label] = text.slice(2, -2).split("|"), follow = wiki;
  into.append(follow ? button("link", () => follow(to.trim()), (label || to).trim()) : text);
};
const link = (into, text, to) => {
  let url;
  try { url = new URL(to); } catch { /* a place in the folder, which a phone cannot open */ }
  if (!url || !["http:", "https:", "mailto:"].includes(url.protocol)) { into.append(text === to ? text : `${text} (${to})`); return; }
  const a = make("a", "", text);
  a.href = url.href; a.target = "_blank"; a.rel = "noopener noreferrer";
  into.append(a);
};
const ITEM = /^(\s*)([-*+]|\d{1,9}[.)])\s+(.*)$/;
/** What closes the block of code that begins in this line, if one does. */
const codeEnd = line => { const f = /^\s*(`{3,}(?!.*`)|~{3,})/.exec(line); return f && new RegExp(`^\\s*${f[1][0]}{${f[1].length},}\\s*$`); };
const cells = line => line.trim().replace(/^\||\|$/g, "").split(/(?<!\\)\|/).map(c => c.trim().replace(/\\\|/g, "|"));
const blocks = (into, lines, deep = 0) => {
  let i = 0;
  const p = [];
  const flush = () => { if (p.length) { const e = make("p"); inline(e, p.join("\n")); into.append(e); p.length = 0; } };
  while (i < lines.length) {
    const line = lines[i];
    const fence = /^\s{0,3}(`{3,}(?!.*`)|~{3,})/.exec(line);
    if (fence) {
      flush();
      const body = [], end = new RegExp(`^\\s{0,3}${fence[1][0]}{${fence[1].length},}\\s*$`);
      for (i++; i < lines.length && !end.test(lines[i]); i++) body.push(lines[i]);
      i++;
      const pre = make("pre"); pre.append(make("code", "", body.join("\n"))); into.append(pre);
      continue;
    }
    if (!line.trim()) { flush(); i++; continue; }
    const head = /^\s{0,3}(#{1,6})\s+(\S.*)$/.exec(line);
    if (head) { flush(); const e = make("h" + Math.min(5, head[1].length + 2)); let said = head[2].trimEnd(); while (said.endsWith("#")) said = said.slice(0, -1); inline(e, said.trimEnd()); into.append(e); i++; continue; }
    if (/^\s{0,3}([-*_])(\s*\1){2,}\s*$/.test(line)) { flush(); into.append(make("hr")); i++; continue; }
    if (/^\s{0,3}>/.test(line) && deep < 8) {
      flush();
      const body = [];
      for (; i < lines.length && /^\s{0,3}>/.test(lines[i]); i++) body.push(lines[i].replace(/^\s{0,3}> ?/, ""));
      const e = make("blockquote"); blocks(e, body, deep + 1); into.append(e);
      continue;
    }
    const item = ITEM.exec(line);
    if (item && deep < 8) {
      flush();
      const own = item[1].length, many = /\d/.test(item[2]), list = make(many ? "ol" : "ul");
      if (many) list.start = parseInt(item[2], 10);
      while (i < lines.length) {
        const m = ITEM.exec(lines[i]);
        if (!m || m[1].length > own + 1 || /\d/.test(m[2]) !== many || m[1].length < own) break;
        const body = [m[3]], in_ = m[1].length + m[2].length + 1;
        // Inside a block of code nothing ends the item, not even two empty lines.
        let shuts = codeEnd(m[3]);
        for (i++; i < lines.length; i++) {
          const next = lines[i], room = next.length - next.trimStart().length;
          if (shuts) { if (shuts.test(next)) shuts = null; body.push(next.slice(Math.min(room, in_))); continue; }
          if (!next.trim()) { const after = lines[i + 1] ?? ""; if (after.trim() && after.length - after.trimStart().length >= Math.min(in_, own + 2)) { body.push(""); continue; } break; }
          const m2 = ITEM.exec(next);
          if (room <= own + 1 && (m2 || !body.at(-1).trim() || /^\s*(#{1,6}\s|>|```|~~~)/.test(next))) break;
          body.push(next.slice(Math.min(room, in_))); shuts = codeEnd(next);
        }
        const e = make("li"), box = m[3].match(/^\[([ xX])\]\s+/);
        if (box) { body[0] = (box[1] === " " ? "\u2610 " : "\u2611 ") + body[0].slice(box[0].length); }
        blocks(e, body, deep + 1);
        // One line needs no paragraph of its own.
        if (e.firstChild?.nodeName === "P") e.firstChild.replaceWith(...e.firstChild.childNodes);
        list.append(e);
        while (i < lines.length && !lines[i].trim() && ITEM.test(lines[i + 1] ?? "")) i++;
      }
      into.append(list);
      continue;
    }
    if (line.includes("|") && (lines[i + 1] ?? "").length < 2000 && /^\s*\|?\s*:?-+:?\s*(\|\s*:?-+:?\s*)*\|?\s*$/.test(lines[i + 1] ?? "") && (lines[i + 1] ?? "").includes("|")) {
      flush();
      const table = make("table"), wide = make("div", "wide");
      const add = (line, tag) => { const tr = make("tr"); for (const c of cells(line)) { const e = make(tag); inline(e, c); tr.append(e); } table.append(tr); };
      add(line, "th");
      for (i += 2; i < lines.length && lines[i].includes("|") && lines[i].trim(); i++) add(lines[i], "td");
      wide.append(table); into.append(wide);
      continue;
    }
    p.push(line.trim()); i++;
  }
  flush();
};
const markdown = text => { const e = make("div", "md"); blocks(e, text.split(/\r\n?|[\n\u2028\u2029]/)); return e; };
