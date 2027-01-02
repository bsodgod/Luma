const $ = (what, from = document) => from.querySelector(what), root = document.documentElement;

// Light and dark. Without a choice, the page follows the PC.
const dark = () => root.dataset.light ? root.dataset.light === "dark" : matchMedia("(prefers-color-scheme: dark)").matches;
const lamp = $("#light"), lit = () => { lamp.textContent = dark() ? "Light" : "Dark"; };
lamp.onclick = () => { root.dataset.light = dark() ? "light" : "dark"; try { localStorage.setItem("light", root.dataset.light); } catch {} lit(); };
matchMedia("(prefers-color-scheme: dark)").addEventListener("change", lit);
lit();

// The list of pages on a narrow screen.
const menu = $("#menu"), pages = $("#pages");
const open = on => { menu.setAttribute("aria-expanded", on); pages.classList.toggle("open", on); menu.textContent = on ? "Close" : "Menu"; };
menu.onclick = () => open(menu.getAttribute("aria-expanded") !== "true");
const now = $('[aria-current="page"]', pages);
if (now && pages.clientHeight && now.offsetTop > pages.clientHeight - 80) pages.scrollTop = now.offsetTop - pages.clientHeight / 2;

for (const button of document.querySelectorAll(".copy")) button.onclick = async () => {
  try { await navigator.clipboard.writeText($("code", button.parentElement).textContent); button.textContent = "Copied"; }
  catch { getSelection().selectAllChildren($("code", button.parentElement)); button.textContent = "Marked. Press Ctrl+C"; }
  setTimeout(() => { button.textContent = "Copy"; }, 2000);
};

// Which part is on screen.
const here = [...document.querySelectorAll(".here a")];
if (here.length) {
  const heads = here.map(a => document.getElementById(decodeURIComponent(a.hash.slice(1))));
  const mark = () => {
    const end = innerHeight + scrollY >= root.scrollHeight - 4, n = end ? heads.length - 1 : heads.findLastIndex(h => h.getBoundingClientRect().top < 180);
    here.forEach((a, i) => a.classList.toggle("on", i === n));
  };
  addEventListener("scroll", mark, { passive: true });
  mark();
}

// Search. It runs in the page; nothing that is typed is sent anywhere.
const box = $("#search"), field = $("input", box), list = $("ol", box), none = $("p", box);
const plain = text => text.toLowerCase().normalize("NFD").replace(/\p{M}/gu, "");
const ready = window.FINDS.map(f => ({ ...f, T: plain(f.t), H: plain(f.h), X: plain(f.x), K: plain(f.k) }));
const STOP = new Set("a an the to of in on for is it do does can i my me how what where why with and or not luma".split(" "));
function search(text) {
  let words = plain(text).split(/[^\p{L}\p{N}]+/u).filter(Boolean);
  const real = words.filter(w => !STOP.has(w));
  if (real.length) words = real;
  if (!words.length) return [];
  const begins = (where, word) => (" " + where.replace(/[^\p{L}\p{N}]+/gu, " ")).includes(" " + word);
  return ready.map(f => {
    let score = 0, missed = 0;
    for (const word of words) {
      const stem = word.length > 4 ? word.replace(/(ing|ed|es|s)$/, "") : word;
      const one = (begins(f.T, stem) ? (f.h ? 4 : 12) : 0) + (begins(f.H, stem) ? 10 : 0) + (begins(f.K, stem) ? 9 : 0) + (begins(f.X, stem) ? 3 : 0);
      if (one) score += one; else missed++;
    }
    return { f, score: missed && (missed >= words.length / 2) ? 0 : score / (1 + missed * 2) };
  }).filter(r => r.score).sort((a, b) => b.score - a.score).slice(0, 8).map(r => ({ ...r.f, words }));
}
function around(text, words) {
  const low = plain(text), first = Math.min(...words.map(w => low.indexOf(w)).filter(n => n >= 0), low.length), from = first > 50 && first < low.length ? text.indexOf(" ", first - 40) + 1 : 0;
  const out = document.createElement("span");
  out.textContent = (from ? "… " : "") + text.slice(from, from + 130) + (text.length > from + 130 ? " …" : "");
  return out;
}
let at = 0;
function show() {
  const found = search(field.value);
  at = 0;
  list.replaceChildren(...found.map((f, i) => {
    const li = document.createElement("li"), a = document.createElement("a"), name = document.createElement("strong");
    a.href = f.u;
    name.textContent = f.h ? `${f.t}: ${f.h}` : f.t;
    a.append(name, around(f.x, f.words));
    a.classList.toggle("on", i === 0);
    a.onclick = () => box.close();
    li.append(a);
    return li;
  }));
  none.textContent = field.value.trim() ? (found.length ? "" : "Nothing found. Try one other word.") : "Try “undo”, “phone” or “cost”.";
}
const look = () => { open(false); if (!box.open) box.showModal(); field.select(); show(); };
$("#find").onclick = look;
field.oninput = show;
field.onkeydown = e => {
  const all = [...list.querySelectorAll("a")];
  if (e.key === "Enter") { e.preventDefault(); all[at]?.click(); return; }
  if (e.key !== "ArrowDown" && e.key !== "ArrowUp" || !all.length) return;
  e.preventDefault();
  at = (at + (e.key === "ArrowDown" ? 1 : all.length - 1)) % all.length;
  all.forEach((a, i) => a.classList.toggle("on", i === at));
  all[at].scrollIntoView({ block: "nearest" });
};
box.onclick = e => { if (e.target === box) box.close(); };
addEventListener("keydown", e => {
  const typing = /^(INPUT|TEXTAREA)$/.test(e.target.tagName);
  if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "k" || e.key === "/" && !typing) { e.preventDefault(); look(); }
  if (e.key === "Escape") open(false);
});
