// What the page on the phone keeps, counts and shows: node --test src/phone/page.test.mjs
import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import vm from "node:vm";

const file = name => readFileSync(new URL(name, import.meta.url), "utf8");
const SCRIPT = [...file("door.rs").matchAll(/^    include_str!\("(page\/[\w-]+\.js)"\)/gm)].map(([, name]) => file(name)).join("\n");
const IDS = [...file("page/page.html").matchAll(/<(\w+) id="(\w+)"/g)];

/** As much of an element as the page uses. */
class Element extends EventTarget {
  children = []; parent = null; className = ""; hidden = false; disabled = false; value = ""; own = ""; dataset = {}; named = {}; offsetHeight = 0; scrollTop = 0;
  style = { setProperty() {} };
  classList = {
    add: name => { if (!this.is(name)) this.className += ` ${name}`; },
    remove: name => { this.className = this.className.split(" ").filter(one => one !== name).join(" "); },
    toggle: (name, on) => (on ? this.classList.add : this.classList.remove)(name),
    contains: name => this.is(name),
  };
  constructor(tag) { super(); this.tag = tag; }
  is(name) { return this.className.split(" ").includes(name); }
  matches(what) {
    const [last, ...before] = what.split(" ").reverse(), [tag, ...kinds] = last.split(".");
    return (!tag || this.tag === tag) && kinds.every(kind => this.is(kind)) && (!before.length || this.inside(before.reverse().join(" ")));
  }
  closest(what) { return what.split(", ").some(one => one.startsWith("[role=") ? this.named.role === one.slice(6, -1) : this.matches(one)) ? this : this.parent?.closest(what) ?? null; }
  inside(what) { return !!this.parent && (this.parent.matches(what) || this.parent.inside(what)); }
  get all() { return this.children.flatMap(one => [one, ...one.all]); }
  querySelectorAll(what) { return this.all.filter(one => one.matches(what)); }
  querySelector(what) { return this.querySelectorAll(what)[0] ?? null; }
  get textContent() { return this.own + this.children.map(one => one.textContent).join(" "); }
  set textContent(text) { this.replaceChildren(); this.own = String(text); }
  get firstChild() { return this.children[0] ?? null; }
  get firstElementChild() { return this.firstChild; }
  get isConnected() { return true; }
  // A browser writes the word "false" or "undefined" for such a thing.
  append(...inside) { assert.ok(!inside.some(one => one == null || typeof one === "boolean"), `${inside.map(String)} would be written`); for (const one of inside.map(one => one instanceof Element ? one : Object.assign(new Element("#text"), { own: String(one) }))) { one.remove(); one.parent = this; this.children.push(one); } }
  prepend(...inside) { const was = this.children; this.children = []; this.append(...inside, ...was); }
  before(...inside) { const { parent } = this; for (const one of inside) { one.remove(); one.parent = parent; } parent.children.splice(parent.children.indexOf(this), 0, ...inside); }
  replaceChildren(...inside) { for (const one of [...this.children]) one.remove(); this.own = ""; this.append(...inside); }
  remove() { if (this.parent) this.parent.children = this.parent.children.filter(one => one !== this); this.parent = null; }
  setAttribute(name, value) { this.named[name] = value; }
  getAttribute(name) { return this.named[name] ?? null; }
  getBoundingClientRect() { return { top: 0, bottom: 0, height: 0 }; }
  click() { return this.onclick?.({ target: this, currentTarget: this }); }
  focus() {} blur() {} showModal() {} close() {} scrollTo() {} scrollIntoView() {} removeAttribute() {}
}

const storage = all => ({ getItem: name => all.get(name) ?? null, setItem: (name, value) => all.set(name, String(value)), removeItem: name => all.delete(name), clear: () => all.clear() });
/** An answer that broke off on its way. */
const CUT = "cut";
/** The page as a phone loads it. `stored` outlives it, as in a browser. The PC lets it in, or answers with `status`. */
async function page(stored = new Map(), status = 200, places = [null], kept = new Map(), search = "") {
  const body = new Element("body"), ids = new Map(IDS.map(([, tag, id]) => [id, new Element(tag)])), sent = [];
  body.append(...ids.values());
  const window = new EventTarget(), streams = [];
  const document = Object.assign(new EventTarget(), {
    body, documentElement: new Element("html"), hidden: false,
    getElementById: id => ids.get(id), createElement: tag => new Element(tag), createElementNS: (_, tag) => new Element(tag),
    querySelector: what => body.querySelector(what), querySelectorAll: what => body.querySelectorAll(what),
  });
  const pc = { said: {} };
  const world = {
    document, console, URLSearchParams, AbortSignal, setTimeout: (job, ms) => setTimeout(job, ms).unref(), clearTimeout, setInterval() {}, innerHeight: 780,
    addEventListener: window.addEventListener.bind(window), crypto: { randomUUID }, navigator: { userAgent: "Test" }, location: { hash: "", search, origin: "https://desk", reload() { this.reloads = (this.reloads ?? 0) + 1; } },
    matchMedia: () => ({ matches: false, addEventListener() {} }), requestAnimationFrame: setTimeout, getSelection: () => ({ isCollapsed: true, rangeCount: 0 }),
    ResizeObserver: class { observe() {} }, IntersectionObserver: class { observe() {} disconnect() {} },
    history: {
      get state() { return places.at(-1); },
      pushState(state) { places.push(state); }, replaceState(state) { places[places.length - 1] = state; },
      back() { places.pop(); window.dispatchEvent(Object.assign(new Event("popstate"), { state: places.at(-1) })); },
    },
    sessionStorage: storage(stored), localStorage: storage(kept),
    EventSource: class extends EventTarget { constructor(url) { super(); this.url = url; streams.push(this); } close() {} },
    fetch: async (path, { body } = {}) => {
      const what = body ? JSON.parse(body) : {}; sent.push([path, what]);
      const said = pc.said[what.do ?? path] ?? {};
      if (said instanceof Error) throw said;
      return { ok: status === 200, status, json: async () => { if (said === CUT) throw new SyntaxError("cut"); return said; } };
    },
  };
  world.window = world.self = world;
  vm.createContext(world); vm.runInContext(SCRIPT, world);
  const run = code => vm.runInContext(code, world);
  const calm = () => new Promise(done => setTimeout(done, 5));
  await calm();
  return {
    run, sent, pc, stored, streams, calm, find: what => body.querySelectorAll(what),
    tell: (name, data) => streams.at(-1).dispatchEvent(Object.assign(new Event(name), { data: JSON.stringify(data) })),
    /** Types into the last one of these. */
    type(what, words) { const field = body.querySelectorAll(what).at(-1); assert.ok(field, what); field.value = words; field.oninput?.(); field.dispatchEvent(new Event("input")); },
    async press(words) { const one = body.querySelectorAll("button").findLast(one => one.textContent.includes(words) || one.getAttribute("aria-label") === words); assert.ok(one, words); one.click(); await calm(); },
    /** A finger on the glass, at this place and time. What stands in its way keeps it from the element. */
    async tap(on, at = 0, x = 100, y = 700, target = on) {
      const e = Object.assign(new Event("click", { cancelable: true }), { detail: 1, clientX: x, clientY: y });
      Object.defineProperties(e, { target: { value: target }, timeStamp: { value: at } }); window.dispatchEvent(e);
      if (!e.defaultPrevented) on.click(); await calm();
      return !e.defaultPrevented;
    },
    /** Something else comes on the phone's screen. */
    async hide(hidden = true) { document.hidden = hidden; document.dispatchEvent(new Event("visibilitychange")); await calm(); },
  };
}
/** A chat that is open, with what was said in it. */
async function chat(phone, says, head = {}, id = "a") {
  phone.run(`go({ at: "chat", id: "${id}", deep: true })`);
  phone.tell("chat", { title: "A chat", count: says.length, waiting: [], given: [], ...head });
  says.forEach((one, i) => phone.tell("say", { i, me: "", reply: "", notes: [], ...one }));
  phone.tell("end", {}); await phone.calm();
}
const START = { folders: [], leads: [], modes: [], sizes: [], plan_first: [] };
const FORM = { key: "k1", fills: true, options: [], fields: [
  { kind: "choice", label: "Which?", options: [{ label: "One", on: true }, { label: "Two", on: false }] },
  { kind: "text", label: "Notes", value: "", long: true },
  { kind: "text", label: "Password", value: "", secret: true },
  { kind: "card", label: "Keep the old one?", yes: "Keep it", no: "Drop it" },
], parts: [{ field: 0 }, { field: 1 }, { field: 2 }, { field: 3 }] };

test("what was being written is there after the phone threw the page away", async () => {
  const old = await page();
  old.run(`open("team-new")`); old.tell("page", { start: START }); old.type(".form textarea", "A goal");
  old.run(`rcpValues = { fix: { file: "main" } }; unsaved.set("doc", { text: "A paper" })`);
  await chat(old, [{ me: "Hello" }]); old.type("textarea", "A half message");
  await old.hide();
  const next = await page(old.stored);
  assert.equal(next.run(`plan.goal`), "A goal");
  assert.equal(next.run(`rcpValues.fix.file`), "main");
  assert.equal(next.run(`unsaved.get("doc").text`), "A paper");
  await chat(next, [{ me: "Hello" }]);
  assert.equal(next.run("text.value"), "A half message");
});

test("what the PC has does not come back as still to be sent", async () => {
  const old = await page();
  await chat(old, []); old.type("textarea", "Send this");
  await old.hide(); assert.match(old.stored.get("drafts"), /Send this/);
  await old.press("Send");
  assert.ok(old.sent.some(([path, what]) => path === "/api/send" && what.text === "Send this"));
  assert.doesNotMatch([...old.stored.values()].join(), /Send this/);
});

test("nor when the page ends in front of the person, long after it was hidden", async () => {
  const old = await page();
  await chat(old, []); old.type("textarea", "Send this too"); await old.hide(); old.run("document.hidden = false");
  await old.press("Send");
  const next = await page(old.stored); await chat(next, []);
  assert.equal(next.run("text.value"), "");
});

test("a message on its way when the page went counts as sent once the PC shows it", async () => {
  const old = await page();
  await chat(old, []); old.type("textarea", "Was it sent?");
  old.pc.said["/api/send"] = new Error("cut"); await old.press("Send"); await old.hide();
  const next = await page(old.stored);
  await chat(next, []); assert.equal(next.run("text.value"), "Was it sent?");
  await chat(next, [{ me: "Was it sent?" }]); assert.equal(next.run("text.value"), "");
});

test("a phone that was put out keeps nothing", async () => {
  const old = await page();
  await chat(old, []); old.type("textarea", "Mine"); await old.hide(); assert.ok(old.stored.size);
  await page(old.stored, 401);
  assert.equal(old.stored.size, 0);
});

test("a half-filled form stays with its question, but never a password", async () => {
  const parts = phone => phone.find("div.ask").at(-1).all.filter(one => ["radio", "password"].includes(one.type) || one.tag === "textarea");
  const now = phone => [...parts(phone).map(one => one.type === "radio" ? one.checked : one.value), ...phone.find("div.sides button").map(one => one.getAttribute("aria-pressed") === "true")];
  const phone = await page(), asks = { ask: FORM };
  await chat(phone, [asks]); assert.deepEqual(now(phone), [true, false, "", "", false, false]);
  const [one, two, notes, password] = parts(phone);
  one.checked = false; two.checked = true; notes.value = "use WAL"; password.value = "hunter2";
  phone.find("div.ask")[0].dispatchEvent(new Event("input")); await phone.press("Drop it");
  phone.run("history.back()"); await chat(phone, [asks]);
  assert.deepEqual(now(phone), [false, true, "use WAL", "hunter2", false, true]);
  await phone.hide(); assert.doesNotMatch([...phone.stored.values()].join(), /hunter2/);
  const next = await page(phone.stored); await chat(next, [asks]);
  assert.deepEqual(now(next), [false, true, "use WAL", "", false, true]);
  // The next question starts with nothing of this one.
  await chat(next, [{ ask: { ...FORM, key: "k2" } }]);
  assert.deepEqual(now(next), [true, false, "", "", false, false]);
});

test("a sheet that closed has its words when it opens again, until they are used", async () => {
  const phone = await page(), rename = () => phone.run(`writing("Rename", { value: "Old" }, name => names.push(name))`);
  phone.run("var names = []"); rename(); phone.type("input", "New name"); phone.run("shut()");
  rename(); assert.equal(phone.find("input").at(-1).value, "New name");
  await phone.press("Save"); assert.equal(phone.run("names.join()"), "New name");
  rename(); assert.equal(phone.find("input").at(-1).value, "Old"); phone.run("shut()");
  // Each has its own words.
  phone.run(`writing("Tell it", { of: 1 }, () => {})`); phone.type("input", "For the first"); phone.run("shut()");
  phone.run(`writing("Tell it", { of: 2 }, () => {})`); assert.equal(phone.find("input").at(-1).value, "");
});

test("words that came too late for an agent stand in its sheet, and only there", async () => {
  const phone = await page(), told = late => phone.run(`watchTell({ id: "s1", watch: { tell: { title: "Tell all", about: "", yes: "Tell all" } } }, { who: 2, watch: { late: ${JSON.stringify(late)}, tell: { title: "Tell it", about: "", yes: "Start it again" } } })`);
  const words = () => phone.find("textarea").at(-1).value;
  told("use tabs\n\nkeep the old name"); assert.equal(words(), "use tabs\n\nkeep the old name"); phone.run("shut()");
  told(""); assert.equal(words(), ""); phone.run("shut()");
  phone.run(`watchTell({ id: "s1", watch: { tell: { title: "Tell all", about: "", yes: "Tell all" } } })`); assert.equal(words(), "");
});

test("red words are gone once something else is tried or opened", async () => {
  const phone = await page(), red = () => phone.find("div.told.wrong").length;
  await phone.run(`tell("It failed.", true); press(button(""), async () => ({}))`); assert.equal(red(), 0);
  phone.run(`tell("It failed.", true); open("team-new")`); assert.equal(red(), 0);
  await phone.run(`press(button(""), async () => { throw new Error("It failed again."); })`); assert.equal(red(), 1);
  // A menu does what it has to do once it is closed, and a search with every letter.
  phone.run(`sheet("Menu", () => {}); shut()`); assert.equal(red(), 0);
  phone.pc.said["findings.list"] = new Error("cut"); await phone.run("fndRead()"); assert.equal(red(), 1);
  phone.run(`SCREENS.findings.draw({ total: 1, folder: "work" })[0].oninput()`); assert.equal(red(), 0);
});

test("a message counts as sent while it waits for the answer or is on its way into it", async () => {
  const phone = await page(), box = () => [phone.run("text.value"), phone.run(`tries.size`)];
  const sent = async (words, before, after) => {
    await chat(phone, [{ me: "Hello", live: true }], before); phone.type("textarea", words);
    phone.pc.said["/api/send"] = new Error("cut"); await phone.press("Send"); assert.deepEqual(box(), [words, 1]);
    await chat(phone, [{ me: "Hello", live: true }], after); return box();
  };
  assert.deepEqual(await sent("Read it too", {}, { waiting: [{ key: "w", text: "Read it too" }] }), ["", 0]);
  assert.deepEqual(await sent("Two\nlines", {}, { given: ["Two lines [picture]"] }), ["", 0]);
  // The same words that waited before are another message.
  const waits = { waiting: [{ key: "w", text: "Go on" }] };
  assert.deepEqual(await sent("Go on", waits, waits), ["Go on", 1]);
});

test("the PC may leave out what the person said", async () => {
  const phone = await page();
  assert.match(phone.streams.at(-1).url, /fills=1/);
  await chat(phone, [{ me: "A long log", reply: "One" }]);
  phone.tell("chat", { ...phone.run("head") }); phone.tell("say", { i: 0, reply: " two", more: true, notes: [] }); phone.tell("end", {});
  assert.deepEqual(phone.run("[says[0].me, says[0].reply].join()"), "A long log,One two");
});

test("continuing a swarm does not cost the goal that was being written", async () => {
  const phone = await page(), ended = `{ id: "t1", goal: "Its goal", folder_id: "f2" }`;
  const goal = () => phone.run("plan.goal"), begin = () => phone.run(`plan = { goal: "My goal", folder: "f1" }`);
  begin(); phone.run(`planOn(${ended})`); assert.equal(goal(), "");
  phone.run(`planNew("")`); assert.deepEqual([goal(), phone.run("plan.folder"), phone.run("plan.from")], ["My goal", "f1", null]);
  begin(); phone.run(`planOn(${ended}); planOn(${ended}); plan.goal = "And more"; planNew("")`); assert.equal(goal(), "My goal\n\nAnd more");
  begin(); phone.run(`planNew("Its goal"); planNew("Its goal")`); assert.equal(goal(), "Its goal\n\nMy goal");
  phone.run(`plan = { folder: "f1" }; planOn(${ended}); planNew("")`); assert.deepEqual([goal(), phone.run("plan.folder")], ["", "f1"]);
  // Started, the continued one is done with, and the own goal is next.
  begin(); phone.run(`planOn(${ended}); plan.goal = "Go on"; home.loaded = true; open("team-new")`);
  phone.tell("page", { start: START });
  phone.pc.said["team.start"] = { id: "t2" };
  await phone.press("Start the swarm"); assert.ok(phone.sent.some(([, what]) => what.do === "team.start" && what.goal === "Go on"), JSON.stringify(phone.sent)); assert.deepEqual([goal(), phone.run("plan.from")], ["My goal", null]);
});

test("a chat of a swarm cannot be renamed", async () => {
  const phone = await page(), menu = async head => { await chat(phone, [{ me: "Hello" }], head); phone.run("chatMenu()"); const words = phone.find("dialog")[0].textContent; phone.run("shut()"); return words; };
  assert.match(await menu({}), /Rename/);
  assert.doesNotMatch(await menu({ swarm: "t1" }), /Rename/);
});

const wait = ms => new Promise(done => setTimeout(done, ms)), last = (phone, what) => phone.find(what).at(-1), asked = (phone, what) => phone.sent.filter(([path, with_]) => (with_.do ?? path) === what).map(([, with_]) => with_);
const label = (phone, words) => phone.find("button").findLast(one => one.textContent.includes(words) || one.getAttribute("aria-label") === words);

test("the list of what was asked leads to each message", async () => {
  const phone = await page(), listed = () => last(phone, "dialog").querySelectorAll("b").map(b => b.textContent);
  await chat(phone, [{ me: "> quoted\n\nWhy that?\nAnd this?" }, { me: "", pictures: 1 }, { me: "```c\nmov eax, 1\n```" }, { me: "> only quoted" }]);
  phone.run("chatMenu()"); assert.match(label(phone, "What you asked").textContent, /4 messages/);
  await phone.press("What you asked"); assert.deepEqual(listed(), ["Why that?", "A picture", "mov eax, 1", "only quoted"]);
  await phone.press("A picture"); assert.equal(phone.find("dialog").length, 0);
  assert.deepEqual(phone.run("JSON.stringify(shown.map(s => s.box.className))"), JSON.stringify(["", " spot", "", ""]));
  await chat(phone, []); phone.run("chatMenu()"); assert.equal(label(phone, "What you asked"), undefined);
});

test("a full chat gets room in two ways", async () => {
  const phone = await page(), CLEAR = "Clear out old tool output", SHORTEN = "Compact", strip = () => phone.run(`$("strip").textContent`);
  const shown = async head => { await chat(phone, [{ me: "Hello", reply: "Hi" }], { full: 85, why: "", ...head }); phone.run("chatMenu()"); const lines = [CLEAR, SHORTEN].map(name => label(phone, name)); return { off: lines.map(one => one.disabled), words: lines[0].textContent }; };
  const rests = await shown({});
  assert.deepEqual(rests.off, [false, false]); assert.doesNotMatch(rests.words, /costs/); assert.doesNotMatch(strip(), /Clearing|Shortening/);
  await phone.press(CLEAR); assert.equal(asked(phone, "chat.clear")[0].chat, "a"); assert.equal(asked(phone, "chat.shorten").length, 0);
  // While OMP is at it, neither can be pressed.
  assert.deepEqual((await shown({ shortening: true, clearing: true })).off, [true, true]); assert.match(strip(), /Clearing out old tool output\./);
  await shown({ shortening: true, clearing: false }); assert.match(strip(), /Compacting the chat\./);
  assert.match((await shown({ by_use: true, cost: "It costs." })).words, /Your next message costs more once/); assert.match(label(phone, SHORTEN).textContent, /Vault too\. It costs\.$/);
  await phone.press(SHORTEN); phone.type("dialog textarea", " all addresses\nand names "); await phone.press("Compact");
  assert.equal(asked(phone, "chat.shorten")[0].text, "all addresses\nand names");
});

test("the second tap of a double tap does nothing to what has opened under it", async () => {
  const phone = await page(), modes = [{ id: "ask", name: "Ask" }, { id: "full", name: "Full access" }];
  phone.tell("list", { chats: [], loaded: true, start: { folders: [], model: "m", name: "M", modes, mode: "ask", efforts: [], why: "" } }); phone.run(`open("new")`);
  assert.ok(await phone.tap(label(phone, "Access"), 1000));
  assert.ok(!await phone.tap(label(phone, "Full access"), 1200)); assert.equal(phone.run("start().mode"), "ask");
  // Nor a third one, but one that takes its time, or one elsewhere.
  assert.ok(!await phone.tap(label(phone, "Full access"), 1500));
  assert.ok(await phone.tap(label(phone, "Full access"), 2000)); assert.equal(phone.run("start().mode"), "full");
  const tabs = ["Swarm", "Vault", "More"].map(name => phone.run(`button("", () => {}, "${name}")`));
  assert.deepEqual([await phone.tap(tabs[0], 3000, 100), await phone.tap(tabs[1], 3100, 200), await phone.tap(tabs[1], 3200, 200)], [true, true, true]);
  // A label hands its tap on to the mark in it, at once and at the same place.
  const pick = phone.run(`h("label", "pick", make("input"))`);
  assert.ok(await phone.tap(tabs[2], 4000) && await phone.tap(pick, 4001) && await phone.tap(pick.children[0], 4001));
});

test("a second tap on Send does not stop the answer", async () => {
  const phone = await page(); await chat(phone, [{ me: "Hello" }]); phone.type("textarea", "Go on"); await phone.press("Send");
  await chat(phone, [{ me: "Hello" }, { me: "Go on", live: true }], { running: true });
  const stop = () => phone.run(`$("stop").onclick()`);
  assert.equal(phone.run(`$("stop").hidden`), false); await stop(); assert.equal(asked(phone, "/api/stop").length, 0);
  await wait(720); await stop(); assert.equal(asked(phone, "/api/stop").length, 1);
});

test("a question that moved up under the finger waits before it can be answered", async () => {
  const phone = await page(), row = id => ({ id, title: id, at: 0, asks: { chat: id, rest: 0, ask: { key: "k" + id, text: "ls", options: ["Approve", "Deny"], parts: [], fields: [] } } });
  const groups = (...ids) => ({ groups: [{ name: "Needs you", rows: ids.map(row) }, { name: "Working", rows: [] }] }), yes = () => phone.find("div.ask button.main").map(one => one.disabled);
  phone.run(`open("work")`); phone.tell("page", groups("a", "b")); assert.deepEqual(yes(), [true, true]);
  await wait(720); assert.deepEqual(yes(), [false, false]);
  phone.tell("page", groups("a", "b")); assert.deepEqual(yes(), [false, false]);
  await phone.find("div.ask button.main")[0].click(); phone.tell("page", groups("b")); assert.deepEqual(yes(), [true]);
  await wait(720); assert.deepEqual(yes(), [false]);
  // Also after another page was on the screen.
  phone.run(`history.back()`); phone.run(`open("work")`); phone.tell("page", groups("b")); assert.deepEqual(yes(), [true]);
  // One that is on its way is not sent again.
  await wait(720); await phone.find("div.ask button.main")[0].click(); phone.tell("page", groups("c", "b")); await wait(720); assert.deepEqual(yes(), [false, true]);
});

test("an answer that breaks off is none", async () => {
  const phone = await page(); phone.pc.said["vault.read"] = CUT; phone.pc.said["many.go"] = null;
  await assert.rejects(phone.run(`act("vault.read")`), /did not answer/);
  assert.equal(await phone.run(`act("many.go").then(JSON.stringify)`), "{}");
});

test("a page that was thrown away under an open sheet comes back where it was", async () => {
  const a = { at: "chat", id: "a", deep: true }, phone = await page(new Map(), 200, [{ at: "chats" }, a, { ...a, over: 1 }, { ...a, over: 2 }]);
  assert.deepEqual(phone.run("[at.at, at.id].join()"), "chat,a");
  phone.run("leave()"); assert.equal(phone.run("at.at"), "chats"); assert.equal(phone.run("twins"), 0);
});

test("only the words that were sent leave the box", async () => {
  const phone = await page(), box = () => phone.run("text.value");
  const late = async (words, more, key) => { await chat(phone, [{ me: "Hello" }]); phone.type("textarea", words); const sent = phone.run(`$("send").onclick()`); phone.type("textarea", more); await sent; await phone.calm(); return box(); };
  assert.equal(await late("First message", "First message\nand the next"), "and the next"); phone.type("textarea", "");
  assert.equal(await late("First message", "First messages"), "First messages"); phone.type("textarea", "");
  // The answer got lost, and the PC shows it later.
  phone.pc.said["/api/send"] = new Error("cut"); assert.equal(await late("Lost", "Lost and more"), "Lost and more");
  phone.type("textarea", "Lost and more words"); await chat(phone, [{ me: "Hello" }, { me: "Lost" }]); assert.equal(box(), "and more words"); assert.equal(phone.run("tries.size"), 0);
});

test("half a text is there again when what it was about has changed, and says so", async () => {
  const phone = await page(), task = value => phone.run(`writing("Task", { of: "Tests", rows: 9, value: "${value}" }, () => {})`), words = () => last(phone, "dialog").textContent;
  task("Old"); phone.type("dialog textarea", "Mine"); phone.run("shut()"); task("New");
  assert.equal(last(phone, "dialog textarea").value, "Mine"); assert.match(words(), /has changed since/);
  phone.type("dialog textarea", "Mine too"); phone.run("shut()"); task("New"); assert.match(words(), /has changed since/); phone.run("shut()");
  // Kept by a page from before.
  phone.run(`halfway.set([...halfway.keys()][0], "Plain")`); task("New"); assert.equal(last(phone, "dialog textarea").value, "Plain"); assert.doesNotMatch(words(), /has changed since/);
});

test("what was not saved is thrown away only after a question", async () => {
  const phone = await page(); phone.pc.said["vault.read"] = { path: "a.md", title: "A", text: "Old", whole: "Old", cut: false, at: 1, tags: [], links: [], back: [] };
  phone.run(`open("doc", { project: "p", path: "a.md" })`); await phone.calm();
  await phone.press("Edit"); await phone.press("Discard"); assert.equal(phone.find("dialog").length, 0);
  await phone.press("Edit"); phone.type("textarea.paper", "New"); await phone.press("Discard"); assert.match(last(phone, "dialog").textContent, /Discard your changes/);
  assert.equal(phone.run("unsaved.size"), 1); await phone.press("Discard"); assert.equal(phone.run("unsaved.size"), 0); assert.equal(phone.find("textarea.paper").length, 0);
});

test("a document that changed meanwhile is read again before it is edited", async () => {
  const phone = await page(), doc = (text, at, more) => phone.pc.said["vault.read"] = { path: "a.md", title: "A", text, whole: text, cut: false, at, tags: [], links: [], back: [], ...more };
  doc("Old", 1); phone.run(`open("doc", { project: "p", path: "a.md" })`); await phone.calm(); doc("Newer", 2);
  await phone.press("Edit"); assert.equal(phone.find("textarea.paper")[0].value, "Newer"); assert.match(phone.find(".told").map(one => one.textContent).join(), /changed meanwhile/);
});

test("words whose chat, document or note is gone still show, and can go elsewhere", async () => {
  const phone = await page(); await chat(phone, [{ me: "Hello" }]); phone.type("textarea", "Half a message"); phone.run(`draft().pictures = [{ id: "p1" }]`);
  phone.tell("chat", { id: "a", closed: true, gone: true, count: 0 }); phone.tell("end", {}); await phone.calm(); assert.match(phone.run("scroll.textContent"), /was not sent or saved.*Half a message/);
  await phone.press("Put into a new chat"); assert.deepEqual([phone.run("at.at"), phone.run("text.value")], ["new", "Half a message"]); assert.equal(phone.run(`draft("new").pictures.map(p => p.id).join()`), "p1");
  phone.run("leave()"); assert.equal(phone.run(`drafts.get("a")?.words ?? ""`), "");
  phone.run(`unsaved.set(place({ at: "note", id: 7 }), { title: "T", text: "Mine" })`); phone.pc.said["note.read"] = new Error("This note is gone."); phone.run(`open("note", { id: 7 })`); await phone.calm();
  assert.match(phone.run("scroll.textContent"), /T\n\nMine/); await phone.press("Throw away"); assert.equal(phone.run("unsaved.size"), 1); await phone.press("Throw away"); assert.equal(phone.run("unsaved.size"), 0);
});

test("a removed message can be had back", async () => {
  const phone = await page(); await chat(phone, [{ me: "Hello" }], { running: true, waiting: [{ key: "k1", text: "And then", pictures: 0, now: true }] });
  phone.run(`waitingSheet()`); await phone.press("Remove"); assert.equal(asked(phone, "chat.next_drop")[0].key, "k1");
  // A reader of the screen hears of it, and still has a button in it.
  const said = phone.find(".told").at(-1); assert.match(said.textContent, /Message removed.*Undo/); assert.deepEqual([said.tag, said.named.role, said.children.map(one => one.tag).join()], ["div", "status", "button"]);
  await said.children[0].click(); await phone.calm(); assert.equal(asked(phone, "chat.next_undrop")[0].key, "k1");
});

test("a removed message can be had back also when the PC's answer got lost", async () => {
  const phone = await page(), one = (key, text) => ({ key, text, pictures: 0, now: true }), told = () => phone.find(".told").map(one => one.textContent).join(), list = (says, ...waiting) => chat(phone, says, { running: true, waiting });
  const remove = async (fails, words) => { await list([{ me: "Hello" }], one("k1", words), one("k2", "Last")); phone.run("waitingSheet()"); phone.pc.said["chat.next_drop"] = fails; await phone.find("dialog button").filter(b => b.textContent.includes("Remove"))[0].click(); await phone.calm(); };
  await remove(new Error("cut"), "And then"); assert.match(told(), /did not answer/);
  phone.tell("chat", { title: "A chat", count: 1, waiting: [one("k2", "Last")], given: [], running: true }); phone.tell("say", { i: 0, me: "Hello", reply: "", notes: [] }); phone.tell("end", {}); await phone.calm();
  assert.match(told(), /Message removed.*Undo/); await phone.press("Undo"); assert.equal(asked(phone, "chat.next_undrop")[0].key, "k1");
  // The PC never heard of it, and the message went out: nothing was removed.
  phone.run("shut()"); await remove(new Error("cut"), "Go on");
  phone.tell("chat", { title: "A chat", count: 2, waiting: [one("k2", "Last")], given: [], running: true }); ["Hello", "Go on"].forEach((me, i) => phone.tell("say", { i, me, reply: "", notes: [] })); phone.tell("end", {}); await phone.calm();
  assert.doesNotMatch(told(), /Message removed/);
});

test("a list whose first question failed says so and can be asked again", async () => {
  const phone = await page(); phone.pc.said["shelf.list"] = new Error("Gone wrong."); phone.run(`open("shelf")`); phone.tell("page", {}); await phone.calm();
  assert.match(phone.run("scroll.textContent"), /did not answer/); assert.doesNotMatch(phone.run("scroll.textContent"), /Loading/);
  phone.pc.said["shelf.list"] = { items: [], found: 0 }; await phone.press("Try again"); assert.match(phone.run("scroll.textContent"), /are kept here/);
});

test("the Vault of another project says that it got no answer, and is asked for when the PC shows another folder", async () => {
  const phone = await page(), vault = project => phone.tell("page", { project, projects: ["a", "b"].map(id => ({ id, name: id, notes: 1 })), docs: [] }), shown = () => phone.run("scroll.textContent");
  const other = { docs: [{ path: "x.md", title: "Of a", tags: [], at: 1 }] };
  phone.run(`open("vault")`); vault("a"); phone.run(`project = "a"`); vault("a"); assert.equal(asked(phone, "vault.list").length, 0);
  phone.pc.said["vault.list"] = new Error("Gone wrong."); vault("b"); await phone.calm(); assert.equal(asked(phone, "vault.list").length, 1); assert.match(shown(), /did not answer/); assert.doesNotMatch(shown(), /Loading/);
  // It does not ask over and over by itself.
  vault("b"); await phone.calm(); assert.equal(asked(phone, "vault.list").length, 1);
  phone.pc.said["vault.list"] = other; await phone.press("Try again"); await phone.calm(); assert.match(shown(), /Of a/); assert.equal(asked(phone, "vault.list").length, 2);
});

test("what is on the screen is asked for again once the PC is back", async () => {
  const phone = await page(); phone.pc.said["shelf.list"] = { items: [], found: 0 }; phone.run(`open("shelf")`); await phone.calm(); const n = asked(phone, "shelf.list").length;
  phone.tell("list", { chats: [] }); assert.equal(asked(phone, "shelf.list").length, n);
  phone.run("missed = true"); phone.tell("list", { chats: [] }); assert.equal(asked(phone, "shelf.list").length, n + 1);
  phone.tell("list", { chats: [] }); assert.equal(asked(phone, "shelf.list").length, n + 1);
  // What failed in between is told, and no more once it came.
  await phone.calm(); const good = phone.pc.said["shelf.list"]; phone.pc.said["shelf.list"] = new Error("away"); phone.run("shelfRead()"); await phone.calm(); assert.equal(phone.find(".told.wrong").length, 1);
  phone.pc.said["shelf.list"] = good; phone.run("shelfRead()"); await phone.calm(); assert.equal(phone.find(".told.wrong").length, 0);
});

test("a new swarm that could not start can, once the PC says so", async () => {
  const phone = await page(); phone.run(`home.loaded = true; open("team-new")`);
  phone.tell("page", { start: { ...START, why: "No account is signed in." } }); assert.match(phone.run("scroll.textContent"), /No account/);
  phone.tell("page", { start: START }); assert.doesNotMatch(phone.run("scroll.textContent"), /No account/);
  phone.type(".form textarea", "My goal"); phone.tell("page", { start: START }); assert.equal(last(phone, ".form textarea").value, "My goal");
});

test("a swarm on an API key asks before it starts, and says who else is in the folder", async () => {
  const phone = await page(), sent = () => phone.sent.filter(([, what]) => what.do === "team.start").map(([, what]) => what.key);
  const start = { ...START, folder: "f", folders: [{ id: "f", name: "F", busy: true }], mode: "ask", modes: [{ id: "ask", name: "Ask" }], size: 2, sizes: [2, 4], plan_first: [4], lead: "a", leads: [{ id: "a", name: "A" }, { id: "b", name: "B", ask: "The plan of B is away." }], ask: "The plan of an agent is away." };
  phone.pc.said["team.start"] = { id: "t2" };
  const fresh = () => { phone.run(`plan = {}; home.loaded = true; open("team-new")`); phone.tell("page", { start }); phone.type(".form textarea", "A goal"); };
  // With the plan shown first its cards say it, so only the lead counts.
  fresh(); phone.run("plan.plan_first = true; SCREENS['team-new'].made = null; draw()"); await phone.press("Start the swarm"); assert.deepEqual(sent(), [undefined]);
  fresh(); const lead = () => phone.find(".form .setting").find(b => b.textContent.startsWith("Lead")).children[2];
  assert.equal(lead().hidden, true); phone.run(`SCREENS["team-new"].made = null`); phone.tell("page", { start: { ...start, leads: start.leads.map(l => ({ ...l, paid: true })) } }); assert.equal(lead().hidden, false);
  phone.run(`SCREENS["team-new"].made = null`); phone.tell("page", { start }); await phone.press("Start the swarm"); assert.match(phone.find("dialog")[0].textContent, /The plan of an agent is away/); assert.equal(sent().length, 1);
  await phone.press("Cancel"); assert.equal(sent().length, 1); assert.equal(last(phone, ".form textarea").value, "A goal");
  await phone.press("Start the swarm"); await phone.press("Start on the API key"); assert.deepEqual(sent(), [undefined, true]); assert.equal(phone.run("at.at"), "team");
  // The PC finds out meanwhile that another one began, and that the plan is back.
  fresh(); const words = () => phone.find(".crowded")[0]; assert.equal(words().hidden, false);
  phone.tell("page", { start: { ...start, ask: null, folders: [{ id: "f", name: "F" }] } }); assert.equal(words().hidden, true); await phone.press("Start the swarm"); assert.deepEqual(sent(), [undefined, true, undefined]);
});

test("a page that a notice opened has what was being written", async () => {
  const { kept, first } = await half(), next = await page(new Map(), 200, [null], kept, "?open=chat/a");
  assert.deepEqual([next.run("at.id"), words(next)], ["a", "Half"]); assert.doesNotMatch(all(kept), /Half/);
  // The first one lives on. The words are not in two places, or they could be sent twice.
  await first.hide(false); assert.equal(first.run("location.reloads"), 1); assert.doesNotMatch(all(first.stored), /Half/);
  assert.equal(words(await page(first.stored, 200, [null], kept)), undefined);
});

/** The words of the chat "a" on a page, all that a store has, and a page out of sight with half a message in that chat. */
const words = phone => phone.run(`drafts.get("a")?.words`), all = store => [...store.values()].join();
const half = async (kept = new Map(), text_ = "Half") => { const first = await page(new Map(), 200, [null], kept); await chat(first, [{ me: "Hello" }]); first.type("textarea", text_); await first.hide(); assert.match(all(kept), new RegExp(text_)); return { kept, first }; };

test("so has one that the person opened anew", async () => {
  const { kept, first } = await half(); assert.equal(words(await page(new Map(), 200, [null], kept)), "Half");
  // Also when the phone had thrown the first one away, and shows it again.
  const again = await page(first.stored, 200, [null], kept); assert.equal(words(again), undefined);
});

test("a copy waits only while its page is out of sight", async () => {
  const { kept, first } = await half(); await first.hide(false); assert.equal(first.run("location.reloads ?? 0"), 0); assert.equal(kept.size, 0); assert.equal(words(first), "Half");
  first.type("textarea", "Half and more"); first.run("stow()"); assert.equal(kept.size, 0);
  // What was sent is in no copy, also when the page is hidden while it goes.
  await first.press("Send"); await first.hide(); assert.equal(kept.size, 0); assert.ok(!words(await page(new Map(), 200, [null], kept)));
  await first.hide(false); await chat(first, [{ me: "Hello" }]); first.type("textarea", "Gone"); const sent = first.run(`$("send").onclick()`); await first.hide(); await sent; await first.calm(); assert.equal(kept.size, 0);
  // Closing it leaves one too.
  await first.hide(false); await chat(first, [{ me: "Hello" }]); first.type("textarea", "Closed"); first.run(`stow(true)`); assert.match(all(kept), /Closed/);
});

test("a copy is gone after a day, and when the phone was put out", async () => {
  const { kept, first } = await half(), old = { ...JSON.parse(kept.get("written")) }; for (const by in old) old[by].at -= 25 * 60 * 60 * 1000;
  kept.set("written", JSON.stringify(old)); assert.equal(words(await page(new Map(), 200, [null], kept)), undefined); assert.equal(kept.size, 0);
  // Nobody took it, so its own page still has the words.
  await first.hide(false); assert.equal(words(first), "Half"); assert.equal(first.run("location.reloads ?? 0"), 0);
  await first.hide(); assert.ok(kept.size); await page(new Map(), 401, [null], kept); assert.equal(kept.size, 0);
});

test("two pages do not take each other's copy", async () => {
  const kept = new Map(), [first, second] = [await page(new Map(), 200, [null], kept), await page(new Map(), 200, [null], kept)];
  for (const [phone, text] of [[first, "First"], [second, "Second"]]) { await chat(phone, [{ me: "Hello" }]); phone.type("textarea", text); await phone.hide(); await wait(3); }
  await first.hide(false); assert.deepEqual([words(first), first.run("location.reloads ?? 0")], ["First", 0]); await first.hide(); await wait(3); await second.hide(false); await second.hide();
  // The newest is taken, and the other one waits on.
  assert.equal(words(await page(new Map(), 200, [null], kept)), "Second"); assert.match(all(kept), /First/); assert.doesNotMatch(all(kept), /Second/);
});

test("chats that the list leaves out can be found by their name", async () => {
  const phone = await page(), one = (id, title, more) => ({ id, title, at: 0, folder: "F", folder_id: "f", group: "", model: "M", color: "#fff", ...more });
  phone.tell("list", { chats: [one("a", "New one")], loaded: true, older: [{ folder_id: "f", folder: "F", n: 11 }, { folder_id: "g", folder: "Old one", n: 1 }], start: START }); await phone.calm(); assert.match(phone.run("scroll.textContent"), /12 older chats not listed/);
  // A folder that only they have can be picked too.
  await phone.press("Old one"); assert.match(phone.run("scroll.textContent"), /1 older chat not listed. Search to find it/); assert.doesNotMatch(phone.run("scroll.textContent"), /Nothing matches|New one/);
  phone.pc.said["chat.find"] = { found: [], chats: [] }; phone.run(`seeking = true; sought = "boat"; hearFor(); draw()`); await wait(400); await phone.press("All"); await wait(400);
  assert.deepEqual(asked(phone, "chat.find").map(what => what.folder), ["g", ""]);
  phone.pc.said["chat.find"] = { found: [], chats: [one("z", "Boiler plan")] };
  phone.run(`seeking = true; sought = "boiler"; hearFor(); draw()`); await wait(700); assert.match(phone.run("scroll.textContent"), /Older chats.*Boiler plan/); assert.doesNotMatch(phone.run("scroll.textContent"), /Nothing matches/);
});

test("above a chat, the others that ask are one touch away", async () => {
  const phone = await page(), one = (id, state) => ({ id, title: `Chat ${id}`, at: 0, folder: "F", folder_id: "f", group: "", model: "M", color: "#fff", state }), all = [one("a", "asks"), one("b", "asks"), one("c", "asks"), one("d", "done")];
  const list = chats => { phone.tell("list", { chats, loaded: true, older: [], start: START }); return phone.calm(); }, others = () => phone.find("button.others"), touch = async () => { await others()[0].click(); await phone.calm(); return phone.run("at.id"); };
  await list(all); await phone.press("Chat a"); assert.equal(others()[0].textContent, "2 more"); assert.equal(others()[0].getAttribute("aria-label"), "Open the next one that needs you");
  // One after the other and around, past the one that is done. Back leads to the list and not through all of them.
  assert.deepEqual([await touch(), await touch(), await touch()], ["b", "c", "a"]); phone.run("leave()"); await phone.calm(); assert.equal(phone.run("at.at"), "chats");
  await phone.press("Chat a"); await list([all[0], all[1], one("c", "done"), all[3]]); assert.equal(others()[0].textContent, "1 more");
  // The last one is answered on the PC just before the finger comes down.
  const [late] = others(); phone.run(`home.chats.find(c => c.id === "b").state = "done"`); await late.click(); await phone.calm(); assert.equal(phone.run("at.id"), "a");
  await list([all[0], all[3]]); assert.equal(others().length, 0);
  await list([one("a", "done"), all[1]]); assert.equal(await touch(), "b"); assert.equal(others().length, 0);
});

test("chats that were cut off can go on, and nothing goes on by itself", async () => {
  const phone = await page(), list = resume => { phone.tell("list", { chats: [{ id: "a", title: "One", at: 0, folder: "F", folder_id: "f", group: "", model: "M", color: "#fff" }], loaded: true, older: [], start: START, resume }); return phone.find("div.wait-bar"); };
  assert.equal(list(null).length, 0);
  const row = (id, title, go) => ({ id, title, about: "Boat, 14 steps", go });
  const [card] = list({ title: "2 chats were cut off at 03:12", why: "Luma was closed while they worked.", all: "Go on with all", rows: [row("a", "One", "Go on"), row("b", "Two", "")] });
  assert.match(card.textContent, /2 chats were cut off at 03:12.*closed while they worked.*One.*14 steps.*Two/s);
  assert.equal(phone.sent.filter(([, body]) => body.do?.startsWith("resume.")).length, 0);
  await phone.press("Go on with One"); assert.equal(asked(phone, "resume.go").at(-1).id, "a");
  assert.equal(phone.find("button").filter(b => b.getAttribute("aria-label") === "Go on with Two").length, 0);
  await phone.press("Go on with all"); assert.equal(asked(phone, "resume.all").length, 1);
  await phone.press("Not now"); assert.equal(asked(phone, "resume.later").length, 1);
  assert.equal(list({ title: "A chat was cut off at 03:12", why: "", all: "", rows: [row("a", "One", "Go on (API key)")] }).length, 1);
  await phone.press("Go on with One (API key)"); assert.equal(asked(phone, "resume.go").length, 2);
});

test("a finding that was changed on the PC is read again", async () => {
  const phone = await page(), one = name => phone.pc.said["findings.one"] = { id: 3, name, kind: "function", claim: "", program: "", build: "", status: "guess", log: [] };
  one("Old name"); phone.run(`open("finding", { id: 3 })`); phone.tell("page", { total: 1, folder: "f", changed: 1 }); await phone.calm(); const n = asked(phone, "findings.one").length;
  phone.tell("page", { total: 1, folder: "f", changed: 1 }); await phone.calm(); assert.equal(asked(phone, "findings.one").length, n);
  one("New name"); phone.tell("page", { total: 1, folder: "f", changed: 2 }); await phone.calm(); assert.equal(asked(phone, "findings.one").length, n + 1);
  phone.tell("page", { total: 1, folder: "f", changed: 2 }); await phone.calm(); assert.equal(asked(phone, "findings.one").length, n + 1);
});

test("what was written leads back to its page when no list does", async () => {
  const phone = await page(), one = id => ({ id, title: `Chat ${id}`, folder: "F", folder_id: "f", model: "M", color: "#fff" }), shown = () => phone.run("scroll.textContent");
  phone.run(`draft("a").words = "In the list"; draft("z").words = "Half of it"; draft("y").pictures.push({ id: "p" }); draft("x"); draft("new").words = "A new one"`);
  phone.tell("list", { chats: [one("a")], loaded: true, start: START }); await phone.calm();
  assert.match(shown(), /Not sent yet.*Half of it.*1 picture/); assert.doesNotMatch(shown(), /In the list|A new one/); await phone.press("Half of it"); assert.equal(phone.run("at.id"), "z");
  phone.run(`unsaved.set(place({ at: "note", id: 7 }), { title: "Gone note", text: "" }); unsaved.set(place({ at: "note", id: 8 }), { title: "Still there", text: "" }); unsaved.set(place({ at: "note", id: "" }), { title: "New note", text: "" }); open("notes")`);
  phone.tell("page", { notes: [{ id: 8, title: "Eight", at: 1 }] }); assert.match(shown(), /Not saved yet.*Gone note/); assert.doesNotMatch(shown(), /Still there|New note/); await phone.press("Gone note"); assert.deepEqual([phone.run("at.id"), phone.run("unsaved.has(place())")], [7, true]);
  for (const [of, path] of [["p", "gone.md"], ["p", "here.md"], ["q", "its.md"], ["away", "far.md"]]) phone.run(`unsaved.set(place({ at: "doc", project: "${of}", path: "in/${path}" }), { text: "Mine" })`);
  const vault = { project: "p", projects: [{ id: "p", name: "P", notes: 1 }, { id: "q", name: "Q", notes: 0 }], docs: [{ path: "in/here.md", title: "Here", tags: [], at: 1 }] };
  phone.run(`open("vault")`); phone.tell("page", vault); assert.match(shown(), /Not saved yet.*gone\.md.*far\.md/); assert.doesNotMatch(shown(), /here\.md|its\.md/);
  await phone.press("gone.md"); assert.ok(phone.run("unsaved.has(place())"));
  phone.run(`open("vault")`); phone.tell("page", { projects: [] }); assert.match(shown(), /Not saved yet.*far\.md.*The Vault is empty/);
});

/** Opens a page while the PC does not answer, and has the line to it break and come back. Gives how often the PC was asked before and after. */
const breaks = async (phone, opens, what, answer, said = { list: { chats: [] } }) => {
  phone.pc.said[what] = answer; phone.run(opens); if (said.page) phone.tell("page", said.page); await phone.calm(); const n = asked(phone, what).length;
  phone.streams.at(-1).onerror(); await phone.calm(); phone.run("connect()"); phone.tell("list", said.list); await phone.calm();
  return [n, asked(phone, what).length];
};
test("every page that asked in vain asks again by itself once the line is back", async () => {
  const wrong = new Error("away"), list = { chats: [] }, none = { page: { total: 1, folder: "f", now: [], changed: 1 }, list };
  for (const [opens, what, said] of [
    [`open("shelf")`, "shelf.list"], [`open("findings")`, "findings.list", none], [`open("finding", { id: 3 })`, "findings.one", none], [`open("idalog")`, "idalog.list", none], [`open("idachange", { id: 3 })`, "idalog.one", none],
    [`open("usage")`, "usage.took"], [`open("doc", { project: "p", path: "a.md" })`, "vault.read"], [`open("note", { id: 7 })`, "note.read", { page: { scopes: [], notes: [] }, list }], [`open("skill", { id: "s" })`, "skills.one"], [`open("bringin", { id: "c", path: "1" })`, "bringin.read"],
    [`project = "b"; open("vault")`, "vault.list", { page: { project: "a", projects: [{ id: "a" }, { id: "b" }], docs: [] }, list }],
  ]) assert.deepEqual(await breaks(await page(), opens, what, wrong, said ?? { list }), [1, 2], what);
  // What is there and may be read or written in stays as it is.
  const text = { path: "a.md", title: "A", text: "Old", whole: "Old", cut: false, at: 1, tags: [], links: [], back: [] };
  assert.deepEqual(await breaks(await page(), `open("doc", { project: "p", path: "a.md" })`, "vault.read", text), [1, 1]);
  assert.deepEqual(await breaks(await page(), `open("note", { id: 7 })`, "note.read", { id: 7, title: "T", text: "", at: 1 }), [1, 1]);
});

test("a note can be read while the PC has no list of notes yet", async () => {
  const phone = await page(); phone.pc.said["note.read"] = { id: 7, title: "T", text: "Its words", scope: "a", on: true, at: 1 };
  phone.run(`open("note", { id: 7 })`); phone.tell("page", { wait: "Loading\u2026" }); await phone.calm(); phone.tell("page", { scopes: [{ id: "a", name: "All" }], notes: [{ id: 7, at: 1 }] });
  assert.equal(phone.find("textarea.paper")[0]?.value, "Its words");
  // Thrown away only after a question, as a document is.
  phone.type("textarea.paper", "Other words"); await phone.press("Discard"); assert.match(last(phone, "dialog").textContent, /Discard your changes/); assert.equal(phone.run("unsaved.size"), 1);
  await phone.press("Discard"); assert.equal(phone.run("unsaved.size"), 0);
});

test("pictures: no more than eight, and one that fails leaves the chat its words went to", async () => {
  const phone = await page(), told = () => phone.find(".told").map(one => one.textContent).join(); await chat(phone, [{ me: "Hello" }]);
  phone.run(`var fail; globalThis.createImageBitmap = () => new Promise((_, no) => { fail = no; }); draft().pictures = [{ id: "a" }]; $("files").files = Array.from({ length: 9 }, () => ({}))`);
  const done = phone.run(`$("files").onchange()`); assert.match(told(), /up to 8 pictures/); assert.equal(phone.run("draft().pictures.length"), 8);
  // The chat is gone, and the words go into a new one.
  phone.tell("chat", { id: "a", closed: true, gone: true, count: 0 }); phone.tell("end", {}); await phone.calm(); await phone.press("Put into a new chat");
  const left = () => phone.run(`draft("new").pictures.map(p => p.id || "busy").join()`); assert.equal(left(), ["a", ...Array(7).fill("busy")].join());
  // One that was taken out is not sent.
  phone.run(`draft("new").pictures.splice(2)`); phone.run("fail()"); await done; assert.match(told(), /cannot be read/); assert.equal(left(), "a"); assert.equal(asked(phone, "/api/picture").length, 0);
});

test("removing a swarm says that its changes cannot be undone any more, if it could make any", async () => {
  const phone = await page(), asks = mode => { phone.run(`teamMenu({ id: "t1", over: true, mode_name: "${mode}" })`); phone.find("dialog button").findLast(one => one.textContent.includes("Remove from the list")).click(); const words = last(phone, "dialog").textContent; phone.run("shutAll()"); return words; };
  assert.match(asks("Ask first"), /Files it changed stay as they are, and that can no longer be undone\./); assert.match(asks("Read only"), /Files it changed stay as they are\./);
});

test("what an answer ran stands under it, and a phone runs only what it may and was asked about", async () => {
  const phone = await page(), ran = { warn: "It says “All <b>14</b> tests pass”, but nothing was run.", text: "Ran 2 commands.", try: null };
  await chat(phone, [{ me: "Fix it", reply: "Done.", ran }]);
  const card = () => last(phone, ".files"), names = () => card().querySelectorAll("button").map(b => b.textContent.trim());
  // Words of a model stay words.
  assert.match(card().querySelector(".wait").textContent, /<b>14<\/b>/); assert.equal(card().querySelector("b"), null); assert.deepEqual(names(), []);
  // Without the key there is only what came of it.
  const last_ = { key: null, command: "cargo test", stop: false, last: "After that you ran cargo test, at 14:02. It worked, 12 s.", lines: "14 passed" };
  await chat(phone, [{ me: "Fix it", reply: "Done.", ran: { ...ran, try: last_ } }]);
  assert.match(card().textContent, /It worked, 12 s\..*14 passed/); assert.deepEqual(names(), []);
  await chat(phone, [{ me: "Fix it", reply: "Done.", ran: { ...ran, try: { ...last_, key: "k1" } } }]);
  await phone.press("Try it"); assert.equal(asked(phone, "ran.try").length, 0); assert.match(last(phone, "dialog").textContent, /Run this on your PC\?.*cargo test/);
  phone.pc.said["ran.try"] = {}; await phone.press("Run it"); assert.deepEqual(asked(phone, "ran.try").map(one => [one.key, one.chat]), [["k1", "a"]]);
});

test("what the model says of a step stands with what it really is, as words", async () => {
  const phone = await page(), says = '"Reading <b>a</b> file"', ask = { key: "k1", allow: true, text: "Allow tool: bash\nCommand: rm -rf build", options: ["Approve", "Deny"], parts: [], fields: [] };
  phone.pc.said["chat.steps"] = { steps: [{ title: says, raw: "bash rm -rf build", state: "failed", said: "no" }, { title: "read a.txt", raw: null, state: "done", said: "" }] };
  await chat(phone, [{ me: "Fix it", live: true, ask: { ...ask, says } }]);
  const card = last(phone, "div.ask"), at = one => card.children.indexOf(card.querySelector(one));
  assert.equal(card.querySelector(".says").textContent, `The model says: ${says}`); assert.ok(at("h2") < at(".says") && at(".says") < at(".what"));
  assert.equal(card.querySelector(".what").textContent, ask.text);
  await chat(phone, [{ me: "Fix it", live: true, ask }]); assert.equal(last(phone, "div.ask").querySelector(".says"), null);
  await chat(phone, [{ me: "Fix it", reply: "Done.", did: 2, steps: "2 steps, 1 failed" }]);
  await phone.press("2 steps, 1 failed"); await phone.calm();
  assert.deepEqual(last(phone, ".did").querySelectorAll("li").map(li => li.children.map(one => [one.tag, one.textContent])), [[["b", `${says} (failed)`], ["code", "bash rm -rf build"], ["pre", "no"]], [["b", "read a.txt"]]]);
});

const PLAN = { at: 5, key: "k1", count: "2 steps, 1 file", line: "After it, it asks you.", loud: false, with: "opus", paid: true, go: null, again: null,
  steps: [{ text: "Read the table and write it into a file of its own, whole.", files: ["src/table.rs"], note: "only the second", off: false }, { text: "Rename all.", files: [], note: "", off: true }, { text: "Put it into ~/x.", files: [], note: "", off: false, fixed: true }], unsure: [{ text: "Who else reads it?", files: [], note: "" }] };
const foot = phone => phone.find("div.ahd-foot button").map(b => b.disabled);

test("a plan is shown whole, and yes names what was seen", async () => {
  const phone = await page(); await chat(phone, [{ me: "Do" }], { plans: true, plan: PLAN });
  await phone.press("The plan is ready: 2 steps"); await wait(720);
  const seen = phone.find("dialog").at(-1).textContent;
  for (const words of [PLAN.steps[0].text, "src/table.rs", "You: only the second", "2. Rename all.", "Who else reads it?", PLAN.line, "With opus (API key)"]) assert.ok(seen.includes(words), words);
  // What names the person's own folder is changed on the PC.
  await phone.press("3. Put it"); assert.ok(!phone.find("button").some(b => b.textContent === "Change the words")); await phone.press("3. Put it");
  await phone.press("1. Read"); await phone.press("Comment"); phone.type("textarea", "all of it"); await phone.press("Save");
  assert.deepEqual(phone.sent.at(-1), ["/api/do", { do: "ahead.step", id: "a", key: "k1", part: "steps", at: 0, what: "note", text: "all of it" }]);
  await phone.press("2. Rename"); await phone.press("Put it back"); assert.deepEqual([phone.sent.at(-1)[1].at, phone.sent.at(-1)[1].off], [1, false]);
  phone.tell("chat", { title: "A chat", count: 1, waiting: [], given: [], plans: true, plan: { ...PLAN, key: "k2", after: "Look whether they are in this one." } }); phone.tell("end", {}); await wait(720);
  assert.ok(phone.find("dialog").at(-1).textContent.includes("Look whether they are in this one."));
  await phone.press("Do it"); assert.deepEqual(phone.sent.at(-1), ["/api/do", { do: "ahead.go", id: "a", key: "k2" }]);
  assert.equal(phone.find("dialog").length, 0);
});

test("the first touch after a plan opened says nothing", async () => {
  const phone = await page(), told = async plan => { phone.tell("chat", { title: "A chat", count: 1, waiting: [], given: [], plans: true, ...plan }); phone.tell("end", {}); await phone.calm(); };
  await chat(phone, [{ me: "Do" }], { plans: true, plan: PLAN });
  await phone.press("The plan is ready"); assert.deepEqual(foot(phone), [true, true]);
  // To open a step in that time does not end it.
  await phone.press("1. Read"); assert.deepEqual(foot(phone), [true, true]);
  await wait(720); assert.deepEqual(foot(phone), [false, false]);
  await phone.press("1. Read"); assert.deepEqual(foot(phone), [false, false]);
  await told({ plan: PLAN }); assert.deepEqual(foot(phone), [false, false]);
  await told({ plan: { ...PLAN, key: "k2" } }); assert.deepEqual(foot(phone), [true, true]);
  await wait(720); assert.deepEqual(foot(phone), [false, false]);
  // Why there is no yes stands there.
  await told({ plan: { ...PLAN, key: "k3", go: "Every step is left out." } }); await wait(720); assert.deepEqual(foot(phone), [true, false]);
  assert.ok(phone.find("dialog").at(-1).textContent.includes("Every step is left out."));
  await told({ running: true }); assert.ok(phone.find("dialog").at(-1).textContent.includes("The model is answering. Look again when it is done."));
  await told({ plan: null }); assert.ok(phone.find("dialog").at(-1).textContent.includes("This plan is gone."));
});

test("a new chat can plan first", async () => {
  const phone = await page(); phone.pc.said["chat.new"] = { id: "b" };
  phone.run(`home.start = { folder: "f", model: "a/opus", name: "opus", mode: "ask", modes: [{ id: "ask", name: "Ask" }], efforts: [] }; open("new")`);
  const made = async () => { phone.type("textarea", "Tidy up"); await phone.run(`$("send").onclick()`); return phone.sent.findLast(([, what]) => what.do === "chat.new")[1].plans; };
  phone.run(`$("photo").onclick()`); await phone.press("Plan first"); await phone.press("Close"); assert.match(phone.run(`$("chips").textContent`), /Plan first/); assert.equal(await made(), true);
  phone.run(`go({ at: "chats" })`); phone.run(`open("new")`); assert.equal(await made(), false);
  // A chat that cannot plan has no such switch.
  await chat(phone, [], { name: "opus", modes: [{ id: "ask", name: "Ask" }], mode: "ask" });
  phone.run(`$("photo").onclick()`); assert.doesNotMatch(phone.find("dialog").at(-1).textContent, /Plan first/);
});

test("a plan that waits opens its chat from \"Needs you\"", async () => {
  const phone = await page(); phone.run(`open("work")`);
  phone.tell("page", { groups: [{ name: "Needs you", rows: [{ id: "ahead-c1", own: "c1", page: "ahead", hidden: true, title: "A chat", at: 0, line: "The plan is ready: 2 steps" }] }] });
  await phone.press("The plan is ready"); assert.equal(phone.run("at.at + at.id"), "chatc1");
});

test("a chat is set aside from a phone, and what is back is ticked off there", async () => {
  const phone = await page(), row = (id, more) => ({ id, title: `Chat ${id}`, folder: "x", at: 0, line: "", later: true, ...more });
  phone.run(`open("work")`);
  phone.tell("page", { groups: [{ name: "Not done yet", over: true, rows: [row("a")] }, { name: "Done since you looked", over: true, all: true, rows: [row("b"), row("c")] }, { name: "Set aside", aside: true, rows: [row("d", { line: "until tomorrow 09:00" })] }] });
  const tools = phone.find("button").map(b => b.getAttribute("aria-label")).filter(Boolean);
  for (const name of ["Set Chat a aside", "Done with Chat a", "Set Chat b aside", "Mark Chat b as seen", "Bring Chat d back"]) assert.ok(tools.includes(name), name);
  assert.ok(!tools.includes("Set Chat d aside"));
  assert.equal(phone.find("button").filter(b => b.textContent === "Mark all as seen").length, 1);
  await phone.press("Done with Chat a"); assert.deepEqual([asked(phone, "work.later")[0].id, asked(phone, "work.later")[0].pick], ["a", "done"]);
  await phone.press("Bring Chat d back"); assert.equal(asked(phone, "work.later")[1].pick, "back");
});

test("what an answer knew is shown on a phone, and struck there", async () => {
  const phone = await page(), row = more => ({ ref: "turn:1", own: true, title: "Where is it?", about: "Answer", text: "In maps.rs.", never: true, struck: false, ...more });
  phone.pc.said["knew.list"] = { all: [row()] }; phone.pc.said["knew.strike"] = row({ became: "Not used.", now: "", struck: true, never: false, note: "This chat hears it with your next message." });
  phone.run(`at = { at: "chat", id: "c1" }; document.body.append(knewLine(2, 0))`);
  await phone.press("Knew 2 things"); assert.ok(phone.find("div.card")[0].textContent.includes("In maps.rs."));
  await phone.press("Never use this again");
  const [sent] = asked(phone, "knew.strike"); assert.deepEqual([sent.chat, sent.at, sent.ref, sent.now], ["c1", 0, "turn:1", ""]);
  const card = phone.find("div.card")[0].textContent; assert.ok(card.includes("Not used.") && card.includes("Use it again") && !card.includes("In maps.rs."));
});

test("the helpers of an answer say on a phone what they said", async () => {
  const phone = await page(), one = more => ({ id: "ReadNotes", name: "Read notes", model: "opus", color: "#112233", how: "Reading a.md", works: true, last: "I start with the notes.", ...more });
  phone.pc.said["helpers.said"] = { read: true, works: false, stops: false, parts: [{ kind: "said", text: "I start with **the notes**." }, { kind: "step", text: "read a.md", ok: false }, { kind: "told", text: "Look at b too." }, { kind: "wrong", text: "500 broken" }] };
  await chat(phone, [{ me: "Do", reply: "Two are at work.", live: true, crew: [one(), one({ id: "B", name: "B", works: false, how: "Done", last: "All fine." })] }]);
  const card = phone.find("div.crew")[0].textContent;
  for (const words of ["2 helpers, 1 at work", "Reading a.md: I start with the notes.", "Done: All fine."]) assert.ok(card.includes(words), words);
  await phone.press("Read notes"); await wait(30);
  const [sent] = asked(phone, "helpers.said"); assert.deepEqual([sent.chat, sent.id], ["a", "ReadNotes"]);
  const seen = phone.find("dialog").at(-1).textContent;
  for (const words of ["I start with", "the notes", "read a.md", "(failed)", "Look at b too.", "500 broken"]) assert.ok(seen.includes(words), words);
});

test("a task list can be paused and deleted from a phone", async () => {
  const phone = await page(), list = can => ({ todo: { line: "Task list, 1 of 2 done: Two", about: "The model wrote this list.", can, all: [{ text: "One", step: "done" }, { text: "Two", step: "now" }] } });
  await chat(phone, [{ me: "Do" }], list(["Pause", "Stop", "Delete"]));
  await phone.press("Task list, 1 of 2 done"); assert.ok(phone.find("dialog").at(-1).textContent.includes("The model wrote this list."));
  await phone.press("Pause"); assert.deepEqual([asked(phone, "chat.list")[0].chat, asked(phone, "chat.list")[0].act], ["a", "Pause"]);
  // Steps are still open, so it asks first.
  await phone.press("Delete"); assert.equal(asked(phone, "chat.list").length, 1);
  assert.ok(phone.find("dialog").at(-1).textContent.includes("Delete this list?"));
});

test("fast mode is switched from a phone, and Claude's price is asked about", async () => {
  const phone = await page(), of = (on, asks) => ({ name: "m", model: "a/m", efforts: [], modes: [], fast: { on, asks, about: "It costs more." } });
  await chat(phone, [{ me: "Do" }], of(false, false));
  phone.run(`$("photo").onclick()`); await phone.press("Fast"); assert.deepEqual([asked(phone, "chat.fast")[0].chat, asked(phone, "chat.fast")[0].on], ["a", true]);
  await chat(phone, [{ me: "Do" }], of(false, true));
  phone.run(`$("photo").onclick()`); await phone.press("Fast"); assert.equal(asked(phone, "chat.fast").length, 1);
  assert.ok(phone.find("dialog").at(-1).textContent.includes("It costs more.")); await phone.press("Turn on");
  assert.equal(asked(phone, "chat.fast").length, 2);
  await chat(phone, [{ me: "Do" }], { ...of(false, false), fast: null }); phone.run(`$("photo").onclick()`); assert.doesNotMatch(phone.find("dialog").at(-1).textContent, /Fast/);
});

const row = (id, more) => ({ id, title: `Chat ${id}`, folder: "f", folder_id: "f", model: "m", color: "#112233", state: "", pinned: false, swarm: false, ...more });
test("what waits is answered at the top of the chats, and stays there once", async () => {
  const phone = await page(), ask = { key: "k", allow: true, text: "npm test", options: ["Allow", "Deny"], parts: [], fields: [] };
  phone.tell("list", { chats: [row("a", { state: "asks" }), row("b")], start: { folders: [] } }); await phone.calm();
  assert.match(phone.run("scroll.textContent"), /Needs you.*Chat a/); assert.equal(phone.find(".ask").length, 0);
  phone.tell("page", { groups: [{ name: "Needs you", rows: [{ id: "a", title: "Chat a", at: 1, asks: { chat: "a", ask, rest: 0 } }] }] }); await phone.calm();
  assert.equal(phone.run("scroll.textContent").split("Chat a").length, 2);
  // A finger that was on its way to something else answers nothing.
  assert.ok(phone.find(".ask")[0].querySelectorAll("button").every(b => b.disabled));
  await wait(750); await phone.press("Deny");
  const { chat, key, choice } = phone.sent.findLast(([path]) => path === "/api/answer")[1]; assert.deepEqual([chat, key, choice], ["a", "k", 1]);
});

test("a chat of the list is pinned, set aside and removed from its line, one of a swarm is not", async () => {
  const phone = await page();
  phone.tell("list", { chats: [row("s", { swarm: true, state: "asks" }), row("a")], start: { folders: [] } }); await phone.calm();
  assert.deepEqual(phone.find(".swipes").map(e => e.dataset.id), ["a"]); assert.equal(phone.find(".acts")[0].inert, true);
  await phone.press("Pin"); assert.deepEqual([asked(phone, "chat.pin")[0].chat, asked(phone, "chat.pin")[0].on], ["a", true]);
  phone.find(".swipes")[0].dispatchEvent(new Event("rest")); assert.equal(phone.find("dialog").length, 1); await phone.press("Close");
  await phone.press("Remove"); assert.equal(asked(phone, "chat.remove").length, 0); assert.match(phone.find("dialog").at(-1).textContent, /Remove this chat/);
});

test("the round button makes what its page is for, and the pages stay the same buttons", async () => {
  const phone = await page(); phone.tell("list", { chats: [], start: { folders: [] } }); await phone.calm();
  const first = phone.find(".dock button")[1]; await phone.press("Swarm"); phone.tell("page", { start: START, teams: [] }); await phone.calm();
  assert.equal(phone.find(".dock button")[1], first); assert.equal(phone.find(".main-act .tool")[0].getAttribute("aria-label"), "New swarm");
  await phone.press("More"); assert.equal(phone.find(".main-act")[0].hidden, true);
  await phone.press("Chats"); assert.equal(phone.find(".main-act .tool")[0].getAttribute("aria-label"), "New chat"); await phone.press("New chat"); assert.equal(phone.run("at.at"), "new");
});

test("while the PC is away the phone says so, and comes in by itself", async () => {
  const phone = await page(new Map(), 502); assert.match(phone.run("dawnSays.textContent"), /not there.*Try now/); assert.equal(phone.streams.length, 0);
});

test("the worker keeps Luma's page alone, and shows it while the PC is away", async () => {
  const kept = new Map(), heard = {}; let pc = null;
  const world = { addEventListener: (name, act) => { heard[name] = act; }, URL, setTimeout: (done, ms) => setTimeout(done, ms / 100), location: { origin: "https://desk" }, Response: { error: () => "error" },
    caches: { open: async () => ({ put: async (at, page) => void kept.set(at, page), match: async at => kept.get(at) }) }, fetch: async () => { if (pc instanceof Error) throw pc; return pc; } };
  vm.createContext(world); vm.runInContext(file("page/sw.js"), world);
  const said = (name, ok = true, kind = "text/html; charset=utf-8") => ({ name, ok, headers: { get: () => kind }, clone: () => said(name, ok, kind) });
  const ask = async (path = "/", mode = "navigate") => { let answer; heard.fetch({ request: { url: `https://desk${path}`, mode }, waitUntil() {}, respondWith(what) { answer = what; } }); return answer && (await answer).name; };
  assert.equal(await ask("/api/me", "cors"), undefined); assert.equal(await ask("/api/events"), undefined);
  pc = said("one"); assert.equal(await ask(), "one"); assert.deepEqual([...kept.keys()], ["/"]);
  pc = new Error("away"); assert.equal(await ask(), "one"); pc = said("Bad gateway", false); assert.equal(await ask(), "one");
  pc = said("two"); assert.equal(await ask("/?open=chat/a"), "two"); pc = new Error("away"); assert.equal(await ask(), "two");
});

test("the limit of one model is not shown as that of the plan, and an old number says so", async () => {
  const phone = await page(), limit = (label, used, more) => ({ label, used, window: "", resets: "in 5d", color: "#112233", whole: true, age: "", ...more });
  phone.tell("list", { chats: [], start: START, limits: [limit("Week", 50), limit("7 Day", 4, { age: "as of 3h ago" }), limit("7 Day (Fable)", 97, { whole: false, of: ["7 Day", "Fable"] })] }); await phone.calm();
  await phone.press("More"); assert.match(phone.run("scroll.textContent"), /7 Day 4% used\s+Resets in 5d, as of 3h ago\s+Fable only 97% used/); assert.equal(phone.find(".limit-group").length, 1); assert.match(phone.run("scroll.textContent"), /Fable only.*Week/);
  phone.run(`open("providers")`); phone.tell("page", { accounts: [{ name: "Claude", color: "#112233", kind: "Plan", ready: true }] }); await phone.calm();
  assert.match(phone.run("scroll.textContent"), /50% used/); assert.doesNotMatch(phone.run("scroll.textContent"), /97%/);
});

test("what a swarm did in a copy is applied or discarded, and undo is not offered", async () => {
  const phone = await page(), files = [{ path: "a.ts", by: "Parser", state: "new", plus: 1, minus: 0 }], words = () => phone.run("scroll.textContent");
  phone.run(`home.loaded = true; open("changed", { id: "t1" })`);
  phone.tell("page", { id: "t1", key: "k", copy: true, n: 1, sum: "1 file", files, gaps: [], back: 0, until: "In a copy." });
  assert.match(words(), /Apply all.*Discard/); assert.doesNotMatch(words(), /Undo/);
  phone.pc.said["changed.bring"] = { applied: 0, left: ["a.ts (was changed)"] };
  await phone.press("Apply all"); await phone.press("Apply");
  assert.ok(phone.sent.some(([, what]) => what.do === "changed.bring" && what.id === "t1" && what.key === "k"));
  assert.match(phone.find(".told").map(one => one.textContent).join(), /Not applied: a\.ts/);
  await phone.press("Discard"); assert.match(phone.find("dialog").at(-1).textContent, /nothing brings them back/);
  // While somebody works there, neither can be pressed.
  phone.tell("page", { id: "t1", key: "k", copy: true, n: 1, sum: "1 file", files, gaps: [], back: 0, off: "At work.", until: "In a copy." }); assert.doesNotMatch(words(), /Apply all/);
});

test("chat: what an answer made is under it, as on the PC", async () => {
  const phone = await page(), pic = n => ({ id: 0, kind: "picture", name: `${n}.png`, hash: `${n}.png` }), all = Array.from({ length: 11 }, (_, n) => pic(n));
  phone.pc.said["shelf.made"] = { data: "data:image/png;base64,AA" };
  await chat(phone, [{ me: "Show me", reply: "Here they are.", live: true, made: all }]);
  // The last place says how many more there are.
  assert.equal(phone.find("button.made").length, 8); assert.match(phone.find("div.mades")[0].textContent, /4 more/);
  const first = phone.find("button.made")[0]; phone.tell("say", { i: 0, me: "Show me", reply: "Here they are. And", notes: [], live: true, made: all }); phone.tell("end", {}); await phone.calm();
  assert.equal(phone.find("button.made")[0], first, "a picture that is here is not asked for with every word");
  await phone.press("4 more"); assert.equal(phone.find("button.made").length, 11);
  phone.find("button.made")[10].click(); await phone.calm();
  const last = asked(phone, "shelf.made").at(-1); assert.match(JSON.stringify(last), /10\.png/); assert.match(JSON.stringify(last), /"small":false/);
  assert.match(phone.find("dialog")[0].textContent, /Picture 11 of 11/); await phone.press("Back"); await phone.calm(); assert.match(phone.find("dialog")[0].textContent, /Picture 10 of 11/);
});

test("chat: a table under an answer shows its first rows, and the rest on a tap", async () => {
  const phone = await page(), table = { id: 7, kind: "table", name: "Sizes", columns: ["Name", "Size"], rows: [["a", "1"], ["b", "2"]], total: 20 };
  await chat(phone, [{ me: "List", reply: "Done.", made: [table] }]);
  assert.match(phone.find("div.made-table")[0].textContent, /Sizes[^]*Name[^]*Show all 20 rows/); assert.equal(phone.find("div.mades").length, 0);
});

test("instructions are written for some models, and kept until they are saved", async () => {
  const phone = await page(); phone.pc.said["chat.models"] = { groups: [{ name: "Plan", models: [{ id: "a/one", name: "one", title: "One" }, { id: "a/two", name: "two", title: "Two" }] }, { name: "Key", models: [{ id: "b/one", name: "one", title: "One" }] }] };
  phone.run(`open("instruct-one", { id: "" })`); await phone.calm();
  phone.type("textarea.paper", "Be brief"); await phone.press("Save"); assert.ok(!phone.sent.some(([, one]) => one.do === "instruct.save"));
  await phone.press("Models"); await phone.calm(); assert.equal(phone.find("button.row").filter(b => b.named["aria-pressed"]).length, 2);
  await phone.find("button.row").find(b => b.named["aria-pressed"] && b.textContent.includes("two")).click(); phone.run("shut()"); await phone.calm();
  assert.equal(phone.run("unsaved.size"), 1); await phone.press("Save");
  const [, sent] = phone.sent.find(([, one]) => one.do === "instruct.save"); assert.deepEqual([sent.text, [...sent.models], sent.id], ["Be brief", ["a/two"], ""]); assert.equal(phone.run("unsaved.size"), 0);
});
