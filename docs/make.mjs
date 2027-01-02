// Makes the documentation site from pages/*.md: node docs/make.mjs
// It needs nothing but Node. The finished pages lie beside this file, as GitHub Pages reads them, and open from the disk too.
import { readFileSync, readdirSync, writeFileSync } from "node:fs";
import { pathToFileURL } from "node:url";

const at = name => new URL(name, import.meta.url), read = name => readFileSync(at(name), "utf8").replaceAll("\r\n", "\n");
export const REPO = "https://github.com/bsodgod/Luma", HOME = "https://bsodgod.github.io/Luma/", GUIDE = `${REPO}/blob/main/standalone/window/README.md`;

/// The pages in the order in which somebody new would read them.
export const GROUPS = [
  ["Start here", ["index", "install", "sign-in", "first-chat", "words"]],
  ["Chats", ["writing", "access", "changes", "better-answers", "long-chats"]],
  ["Let it work for you", ["swarms", "needs-you", "jobs", "long-lists", "chief"]],
  ["Teach it", ["instructions", "memory", "skills", "mcp"]],
  ["Use it elsewhere", ["phone", "anywhere", "computer-use"]],
  ["Models and cost", ["plans-and-keys", "routes", "refusals"]],
  ["Security work", ["reversing", "artex"]],
  ["Look something up", ["settings", "shortcuts", "your-data", "update", "problems"]],
];

const safe = text => text.replaceAll("&", "&amp;").replaceAll("<", "&lt;").replaceAll(">", "&gt;").replaceAll('"', "&quot;");
const slug = text => text.toLowerCase().replace(/[^\p{L}\p{N} -]/gu, "").trim().replaceAll(" ", "-");
const bare = text => text.replace(/!?\[([^\[\]]*)\]\([^)]*\)/g, "$1").replace(/\[\[([^\]]+)\]\]/g, "$1").replace(/[*`]/g, "");

/// Words with `code`, **weight**, [links](page) and [[keys]].
function inline(text) {
  const kept = [], keep = html => `\0${kept.push(html) - 1}\0`;
  text = text.replace(/`([^`]+)`/g, (_, code) => keep(`<code>${safe(code)}</code>`))
    .replace(/\[\[([^\]]+)\]\]/g, (_, keys) => keep(keys.split("+").map(key => `<kbd>${safe(key)}</kbd>`).join("+")));
  text = safe(text).replace(/\[([^\]]+)\]\(([^)]+)\)/g, (_, words, to) => `<a href="${link(to)}">${words}</a>`).replace(/\*\*(.+?)\*\*/g, "<strong>$1</strong>");
  return text.replace(/\0(\d+)\0/g, (_, n) => kept[n]);
}

/// `page` or `page#part` for a page of ours; a web address stays as it is.
const link = to => /^https?:/.test(to) ? to : to.replace(/^([\w-]+)/, "$1.html");

/// The size of a picture, so that the text does not jump while it loads.
function size(name) {
  const png = readFileSync(at(name));
  return `width="${png.readUInt32BE(16)}" height="${png.readUInt32BE(20)}"`;
}

/// The text of a page as HTML, with its headings.
export function html(text) {
  const lines = text.split("\n"), out = [], heads = [];
  let i = 0;
  const until = stop => { const from = i; while (i < lines.length && !stop(lines[i])) i++; return lines.slice(from, i); };
  const item = (mark, pad) => {
    const all = [];
    while (i < lines.length && mark.test(lines[i])) {
      const one = [lines[i++].replace(mark, "")];
      while (i < lines.length && (lines[i].startsWith(pad) || (lines[i] === "" && lines[i + 1]?.startsWith(pad)))) one.push(lines[i++].slice(pad.length));
      const more = one.findIndex(line => line === "" || /^(```|!\[|> )/.test(line));
      all.push(more < 0 ? inline(one.join(" ")) : inline(one.slice(0, more).join(" ")) + html(one.slice(more).join("\n")).html);
      while (lines[i] === "" && mark.test(lines[i + 1] ?? "")) i++;
    }
    return all.map(one => `<li>${one}</li>`).join("\n");
  };
  while (i < lines.length) {
    const line = lines[i];
    if (line === "") i++;
    else if (line.startsWith("```")) {
      i++;
      const code = until(l => l.startsWith("```"));
      i++;
      out.push(`<div class="code"><pre><code>${safe(code.join("\n"))}</code></pre><button type="button" class="copy">Copy</button></div>`);
    } else if (/^##+ /.test(line)) {
      const [, marks, words] = line.match(/^(#+) (.+)/), id = slug(bare(words));
      heads.push({ id, words: bare(words), deep: marks.length });
      out.push(`<h${marks.length} id="${id}"><a href="#${id}">${inline(words)}</a></h${marks.length}>`);
      i++;
    } else if (line.startsWith("![")) {
      const [, words, name] = line.match(/^!\[([^\]]*)\]\(([^)]+)\)/);
      out.push(`<figure><a href="${name}"><img src="${name}" ${size(name)} alt="${safe(words)}" loading="lazy"></a><figcaption>${safe(words)}</figcaption></figure>`);
      i++;
    } else if (line.startsWith("> ")) {
      const all = until(l => !l.startsWith(">")).map(l => l.slice(2)).join("\n"), careful = all.startsWith("Careful: ");
      out.push(`<aside class="${careful ? "careful" : "tip"}"><strong>${careful ? "Careful" : "Good to know"}</strong>${html(all.replace("Careful: ", "")).html}</aside>`);
    } else if (line.startsWith("|")) {
      const rows = until(l => !l.startsWith("|")).map(l => l.slice(1, -1).split("|").map(cell => inline(cell.trim())));
      const row = (cells, tag) => `<tr>${cells.map(cell => `<${tag}>${cell}</${tag}>`).join("")}</tr>`;
      out.push(`<div class="table"><table><thead>${row(rows[0], "th")}</thead><tbody>${rows.slice(2).map(cells => row(cells, "td")).join("\n")}</tbody></table></div>`);
    } else if (/^\d+\. /.test(line)) out.push(`<ol>${item(/^\d+\. /, "   ")}</ol>`);
    else if (line.startsWith("- ")) out.push(`<ul>${item(/^- /, "  ")}</ul>`);
    else out.push(`<p>${inline(until(l => l === "" || /^(#|```|!\[|> |\||- |\d+\. )/.test(l)).join(" "))}</p>`);
  }
  return { html: out.join("\n"), heads };
}

/// A page: what stands between the two lines of dashes on top, and its text.
export function page(name) {
  const [, top, text] = read(`pages/${name}.md`).match(/^---\n([\s\S]+?)\n---\n([\s\S]*)$/);
  const is = Object.fromEntries(top.split("\n").map(line => line.match(/^(\w+): (.*)$/).slice(1)));
  return { name, ...is, text };
}

/// What the search looks through: each part of a page on its own, so that a find leads to the right place.
function finds(one) {
  const parts = [{ h: "", id: "", lines: [one.about] }];
  for (const line of one.text.split("\n")) {
    const head = line.match(/^##+ (.+)/);
    if (head) parts.push({ h: bare(head[1]), id: slug(bare(head[1])), lines: [] });
    else if (!/^(!\[|```)|^[\s|-]*$/.test(line)) parts.at(-1).lines.push(bare(line).replace(/^(\d+\.|[->|]) ?/, "").replaceAll("|", " ").trim());
  }
  return parts.map(p => ({ t: one.title, h: p.h, u: `${one.name}.html${p.id && "#" + p.id}`, x: p.lines.filter(Boolean).join(" "), k: p.h ? "" : one.words ?? "" }));
}

const WISP = read("../icons/luma.svg").match(/<path.+?\/>/)[0].replace(/ fill="#\w+"/, ' fill="currentColor"');
const wisp = `<svg class="wisp" viewBox="26 38 484 484" aria-hidden="true">${WISP}</svg>`;

/// The picture on top of the first page: a light goes into Wisp, and a ray leads to each of the first steps.
const hero = () => {
  const rays = [["install", "Install Luma", "Ten minutes, most of it waiting"], ["sign-in", "Sign in", "With a plan you already pay for"], ["first-chat", "Have a first chat", "Ask about a folder on your PC"], ["access", "Stay in control", "It asks before it changes things"]];
  const y = n => 47 + n * 94;
  return `<div class="hero"><svg class="rays" viewBox="0 0 520 376" aria-hidden="true"><path class="in" d="M0 240 L150 214"/>${rays.map((_, n) => `<path class="ray r${n}" d="M262 188 L516 ${y(n)}"/>`).join("")}<g class="body" transform="translate(112 90) scale(.4)"><path class="eyes" d="M334 180h136v104H334z"/>${WISP}</g></svg>
<ol>${rays.map(([to, words, about], n) => `<li class="r${n}"><a href="${to}.html"><strong>${words}</strong><span>${about}</span></a></li>`).join("")}</ol></div>`;
};

function whole(one, all) {
  const { html: body, heads } = html(one.text), n = all.indexOf(one), home = one.name === "index";
  const near = (other, word) => other ? `<a class="${word}" href="${other.name}.html"><span>${word === "next" ? "Next" : "Before"}</span>${safe(other.title)}</a>` : "<span></span>";
  const menu = GROUPS.map(([name, names]) => `<section><h2>${name}</h2><ul>${names.map(id => { const p = all.find(p => p.name === id); return `<li><a href="${id}.html"${p === one ? ' aria-current="page"' : ""}>${safe(p.short ?? p.title)}</a></li>`; }).join("")}</ul></section>`).join("\n");
  const more = (one.more ?? "").split(", ").filter(Boolean).map(id => `<a href="${GUIDE}#${id}">${safe(title(id))}</a>`);
  return `<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>${safe(home ? "Luma documentation" : one.title + " | Luma documentation")}</title>
<meta name="description" content="${safe(one.about)}">
<link rel="icon" href="icon.svg">
<link rel="stylesheet" href="site.css">
<script src="first.js"></script>
</head>
<body${home ? ' class="home"' : ""}>
<a class="skip" href="#text">Skip to the text</a>
<header>
<button type="button" id="menu" aria-expanded="false" aria-controls="pages">Menu</button>
<a class="name" href="index.html">${wisp}Luma <span>docs</span></a>
<button type="button" id="find"><span>Search</span><kbd>Ctrl K</kbd></button>
<button type="button" id="light" aria-label="Switch between light and dark"></button>
<a class="get" href="${REPO}/releases/latest">Download</a>
</header>
<div class="sides">
<nav id="pages" aria-label="Pages">${menu}</nav>
<main id="text">
<article>
<h1>${safe(one.title)}</h1>
<p class="about">${safe(one.about)}</p>
${home ? hero() : ""}
${body}
${more.length ? `<p class="more">Every detail is in the guide: ${more.join(", ")}.</p>` : ""}
</article>
<div class="near">${near(all[n - 1], "before")}${near(all[n + 1], "next")}</div>
<footer><p>Something wrong or missing here? <a href="${REPO}/issues">Tell us on GitHub</a>.</p></footer>
</main>
${heads.length > 1 ? `<nav class="here" aria-label="On this page"><h2>On this page</h2><ul>${heads.filter(h => h.deep === 2).map(h => `<li><a href="#${h.id}">${safe(h.words)}</a></li>`).join("")}</ul></nav>` : ""}
</div>
<dialog id="search" aria-label="Search"><form method="dialog"><input type="search" placeholder="What are you looking for?" aria-label="What are you looking for?" autocomplete="off" spellcheck="false"><button>Close</button></form><ol></ol><p></p></dialog>
<script src="find.js"></script>
<script src="site.js"></script>
</body>
</html>
`;
}

/// The headings of the long guide by their address there, to name a link into it.
const heads = new Map([...read("../standalone/window/README.md").matchAll(/^##+ (.+)$/gm)].map(([, words]) => [slug(words), words]));
function title(id) {
  if (!heads.has(id)) throw new Error(`The guide has no part "${id}"`);
  return heads.get(id);
}

/// Every file of the site, by its name.
export function site() {
  const all = GROUPS.flatMap(g => g[1]).map(page), files = new Map();
  for (const one of all) files.set(`${one.name}.html`, whole(one, all));
  files.set("404.html", files.get("index.html").replace("<h1>Luma documentation</h1>", "<h1>This page is not here</h1>").replace(/<p class="about">.*?<\/p>/, '<p class="about">It may have moved. Search for it, or start with one of these.</p>'));
  files.set("find.js", `window.FINDS = ${JSON.stringify(all.flatMap(finds)).replaceAll("<", "\\u003c")};\n`);
  files.set("icon.svg", read("../icons/luma.svg").replace('fill="#bdcbf9"', 'fill="#8fa3ea"'));
  files.set("llms.txt", `# Luma\n\n> ${all[0].about}\n\n${GROUPS.map(([name, names]) => `## ${name}\n\n${names.map(id => { const p = all.find(p => p.name === id); return `- [${p.title}](pages/${id}.md): ${p.about}`; }).join("\n")}`).join("\n\n")}\n`);
  return files;
}

if (import.meta.url === pathToFileURL(process.argv[1]).href) {
  const files = site();
  for (const name of readdirSync(at("."))) if (name.endsWith(".html") && !files.has(name)) console.log(`${name} has no page any more. Delete it.`);
  for (const [name, text] of files) writeFileSync(at(name), text);
  console.log(`${files.size} files`);
}
