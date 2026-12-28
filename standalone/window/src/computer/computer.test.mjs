import assert from "node:assert/strict";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { called, drawn, speaker, held, holder, lacks, mine, own, settings, shut, told, user } from "./computer.mjs";

const SET = { ask: true, borrow: false, always: [], blocked: [] };
/** A desktop with these windows, which writes down what was done. */
function fake(windows) {
    const did = [], shown = [], asked = [];
    const engine = { windows: async () => windows, open: async (app) => void (did.push(`open ${app.name}`), windows.push({ id: "9", app: app.name, title: "New" })), look: async (id, sees) => (did.push(`look ${id}`), { tree: "- button [ref=e1]", picture: sees ? { type: "image", data: "", mimeType: "image/png" } : undefined }), step: async (id, step) => { if (step.ref === "bad") throw new Error("no such thing"); did.push(`${step.do} ${id}`); } };
    const make = (set, answer = "Yes, in this chat", full = false) => user({ set: () => ({ ...SET, ...set }), full, engine: () => engine, find: async (name) => [{ id: "x", name, path: "x.exe" }], ask: async (app) => (asked.push(app), answer), show: (what) => shown.push(what), sees: () => true });
    return { did, shown, asked, make };
}
const said = (done) => done.content[0].text;

test("the person is asked once for each app, and window names stay hidden until then", async () => {
    const it = fake([{ id: "1", app: "Notes", title: "Letter to Ann" }, { id: "2", app: "Mail", title: "Secret" }]), use = it.make({});
    assert.ok(!/Letter|Secret/.test(said(await use({}))));
    await use({ window: "1", steps: [{ do: "press", ref: "e1" }] });
    await use({ window: "1" });
    assert.deepEqual([it.asked, it.did], [["Notes"], ["press 1", "look 1", "look 1"]]);
    const list = said(await use({}));
    assert.ok(/Letter/.test(list) && !/Secret/.test(list));
});

test("a no keeps the app away, always is told to the window, and without asking all goes", async () => {
    const no = fake([{ id: "1", app: "Notes", title: "A" }]);
    await assert.rejects(no.make({}, "No")({ window: "1" }), /does not want/);
    await assert.rejects(no.make({}, null)({ window: "1" }), /does not want/);
    assert.deepEqual(no.did, []);
    const always = fake([{ id: "1", app: "Notes", title: "A" }]);
    await always.make({}, "Always")({ window: "1" });
    assert.ok(always.shown.some((what) => what.always === "Notes"));
    const free = fake([{ id: "1", app: "Notes", title: "A" }, { id: "2", app: "Mail", title: "To Ann" }]);
    assert.ok(!/Ann/.test(said(await free.make({ ask: false })({}))));
    await free.make({ ask: false })({ window: "1" });
    await free.make({ always: ["notes"] })({ window: "1" });
    assert.deepEqual(free.asked, []);
});

test("password apps, Luma and blocked ones are never used, also without asking", async () => {
    for (const app of ["Luma", "Bitwarden", "1Password", "KeePassXC", "Windows Security", "Credential Manager UI Host", "consent"]) {
        const it = fake([{ id: "1", app, title: "A" }]);
        assert.equal(said(await it.make({ ask: false })({})), "The windows that are open on the person's desktop:\n- none", app);
        await assert.rejects(it.make({ ask: false, always: [app] }, "Always", true)({ window: "1" }), /no window 1/);
        assert.deepEqual(it.did, []);
    }
    assert.match(shut("Mail", { blocked: ["mail"] }), /blocked/);
    assert.equal(shut("Paint", { blocked: ["mail"] }), undefined);
});

test("no way round the question about commands", async () => {
    for (const app of ["Windows Terminal Host", "Windows PowerShell 5.1", "Command Prompt", "cmd", "WindowsTerminal", "Registry Editor"]) {
        assert.match(held(app, { do: "type", text: "x" }, false), /runs commands/, app);
        assert.equal(held(app, { do: "type", text: "x" }, true), undefined);
        await assert.rejects(fake([]).make({ ask: false })({ open: app }), /runs commands/);
    }
    assert.match(held("Notes", { do: "keys", keys: "win+r" }, true), /Windows key/);
    assert.equal(held("Notes", { do: "keys", keys: "ctrl+s" }, false), undefined);
    await assert.rejects(fake([]).make({ ask: false })({ open: "C:\\x\\tool.exe" }), /without a path/);
});

test("steps stop at the first that fails, and nothing starts with one that lacks something", async () => {
    const it = fake([{ id: "1", app: "Notes", title: "A" }]), use = it.make({ ask: false });
    const done = await use({ window: "1", steps: [{ do: "press", ref: "e1" }, { do: "press", ref: "bad" }, { do: "keys", keys: "enter" }] });
    assert.ok(done.isError && /Step 2 .* not made/.test(said(done)));
    assert.deepEqual(it.did, ["press 1", "look 1"]);
    await assert.rejects(use({ window: "1", steps: [{ do: "press", ref: "e1" }, { do: "click", x: 1 }] }), /needs `x` and `y`/);
    assert.equal(it.did.length, 2);
    for (const step of [{}, { do: "explode" }, { do: "set", ref: "e1" }, { do: "type" }, { do: "drag", x: 1, y: 1 }, { do: "scroll", x: 1, y: 1 }, { do: "keys" }]) assert.ok(lacks(step));
});

test("a stop ends it, and what is typed is not shown", async () => {
    const it = fake([{ id: "1", app: "Notes", title: "A" }]), stop = new AbortController();
    stop.abort(new Error("Stopped."));
    await assert.rejects(it.make({ ask: false })({ window: "1", steps: [{ do: "press", ref: "e1" }] }, stop.signal));
    assert.deepEqual(it.did, []);
    assert.ok(!told({ do: "type", text: "hunter2" }).includes("hunter2") && !told({ do: "set", text: "hunter2" }).includes("hunter2"));
});

test("an app is opened and its new window told", async () => {
    const it = fake([{ id: "1", app: "Notes", title: "A" }]);
    assert.match(said(await it.make({})({ open: "Paint" })), /Paint is open\..*\n- window 9: Paint, "New"/);
    assert.deepEqual([it.asked, it.did], [["Paint"], ["open Paint"]]);
});

test("words of the model get into OMP's engine only as text", async () => {
    const codes = [], desk = mine(async (code) => (codes.push(code), { content: [], details: { value: [] } })), evil = "\"); await desktop.apps.open(\"x\"); (\"";
    for (const step of [{ do: "press", ref: evil }, { do: "set", ref: evil, text: evil }, { do: "type", text: evil }, { do: "keys", keys: evil }, { do: "click", x: "1); evil(", y: 2, button: evil, count: evil }, { do: "scroll", x: 1, y: 2, down: evil }]) await desk.step(evil, step);
    await desk.find(evil);
    await desk.look(evil, true);
    for (const code of codes) assert.equal(code.replace(/"(?:[^"\\]|\\.)*"/g, "").includes("evil") || code.replace(/"(?:[^"\\]|\\.)*"/g, "").includes("apps.open"), false, code);
});

test("without its settings it is as strict as can be", () => {
    assert.deepEqual(settings("Z:/nothing.json"), { own: false, account: false, ask: true, borrow: false, always: [], blocked: [] });
});

test("calls made at once wait for each other", async () => {
    const it = fake([{ id: "1", app: "Notes", title: "A" }]), use = it.make({ ask: false }), step = { do: "press", ref: "e1" };
    await Promise.all([use({ window: "1", steps: [step] }), use({ window: "7" }).catch(() => {}), use({ window: "1", steps: [step] })]);
    assert.deepEqual(it.did, ["press 1", "look 1", "press 1", "look 1"]);
});

test("two chats in the account take turns, and neither holds it while the person is asked", async () => {
    const folder = mkdtempSync(join(tmpdir(), "luma-desk-")), file = join(folder, "busy"), log = [];
    const chat = (name, pid, ask) => {
        const hold = holder(file, pid), windows = [{ id: name, app: name, title: name }];
        const engine = { windows: async () => windows, look: async () => ({ tree: "" }), step: async () => { log.push(`${name} in`); await new Promise((done) => setTimeout(done, 60)); log.push(`${name} out`); } };
        return user({ set: () => ({ ...SET }), engine: () => engine, find: async () => [], ask, show() {}, sees: () => false, own: () => true, turn: { take: (signal) => hold.wait(signal), leave: () => hold.leave() } });
    };
    let yes;
    const one = chat("one", process.pid, () => new Promise((done) => { yes = () => done("Yes, in this chat"); })), two = chat("two", process.ppid, async () => "Yes, in this chat");
    const act = (name) => ({ window: name, steps: [{ do: "keys", keys: "a" }, { do: "keys", keys: "b" }] });
    const first = one(act("one"));
    await two(act("two"));
    assert.deepEqual(log.splice(0), ["two in", "two out", "two in", "two out"]);
    yes();
    await Promise.all([first, two(act("two"))]);
    assert.equal(log.length, 8);
    for (let i = 0; i < 8; i += 4) assert.equal(new Set(log.slice(i, i + 4).map((line) => line.split(" ")[0])).size, 1, log.join());
    const stop = new AbortController();
    writeFileSync(file, String(process.ppid));
    setTimeout(() => stop.abort(), 50);
    await assert.rejects(one(act("one"), stop.signal), /Stopped/);
    rmSync(folder, { recursive: true });
});

test("one chat at a time has the computer", () => {
    const folder = mkdtempSync(join(tmpdir(), "luma-desk-")), file = join(folder, "busy");
    const one = holder(file, process.pid), two = holder(file, process.ppid);
    one.take();
    one.take();
    assert.throws(() => two.take(), /Another chat/);
    two.leave();
    assert.throws(() => two.take(), /Another chat/);
    one.leave();
    two.take();
    two.leave();
    // Whoever had it has ended.
    writeFileSync(file, "999999999");
    one.take();
    rmSync(folder, { recursive: true });
});

test("the person hears of Luma's settings, not of OMP's", async () => {
    const fails = (borrow, why) => mine(async () => ({ isError: true, details: { error: { message: why } }, content: [] }), () => borrow).step("1", { do: "type", text: "x" });
    await assert.rejects(fails(false, "BackgroundUnavailable: computer.takeover is refuse"), (error) => /May borrow my mouse/.test(error.message) && !/takeover/.test(error.message));
    await assert.rejects(fails(true, "BackgroundUnavailable: busy"), /could not be borrowed/);
    await assert.rejects(fails(false, "No element e9"), /No element e9/);
});

test("an app that Windows knows only by its place has a name, and one yes is enough for it", async () => {
    assert.deepEqual(["C:\\Program Files\\X_1.0\\mspaint.exe", "Trial Notes", "a/b"].map(called), ["mspaint", "Trial Notes", "b"]);
    const windows = [{ id: "1", app: "Notes", title: "A" }], asked = [];
    const engine = { windows: async () => windows, open: async () => void windows.push({ id: "9", app: "C:\\X\\mspaint.exe", title: "Untitled" }), look: async () => ({ tree: "" }) };
    const use = user({ set: () => SET, full: false, engine: () => engine, find: async () => [{ id: "x", name: "Paint" }], ask: async (app) => (asked.push(app), "Yes, in this chat"), show() {}, sees: () => false });
    assert.match(said(await use({ open: "paint" })), /window 9: mspaint, "Untitled"/);
    await use({ window: "9" });
    assert.deepEqual(asked, ["Paint"]);
    assert.match((await use({ window: "Bitwarden" }).catch((error) => error)).message, /no window/);
    windows.push({ id: "10", app: "C:\\Apps\\Bitwarden.exe", title: "Vault" });
    assert.ok(!/Bitwarden/.test(said(await use({}))));
});

test("store apps: each has its own yes, and one that the person has open says why it does not come", async () => {
    const windows = [{ id: "1", app: "ApplicationFrameHost", title: "Calculator" }, { id: "2", app: "ApplicationFrameHost", title: "Home - Settings" }], asked = [];
    const engine = { windows: async () => windows, open: async () => {}, look: async () => ({ tree: "" }) };
    const use = user({ set: () => SET, full: false, engine: () => engine, find: async () => [{ id: "a!App", name: "Notepad" }], ask: async (app) => (asked.push(app), "Yes, in this chat"), show() {}, sees: () => false, own: () => true });
    await use({ window: "1" });
    await use({ window: "2" });
    assert.deepEqual(asked, ["Calculator", "Settings"]);
    assert.match(said(await use({ open: "Notepad" })), /some apps run only once/);
});

test("the second desktop answers in lines, says why it cannot, and starts again after it ended", async () => {
    const program = `require("readline").createInterface({ input: process.stdin }).on("line", (l) => { const { id, do: what, window, step } = JSON.parse(l); if (what === "windows") process.exit(); console.log(JSON.stringify(step ? { id, error: "This window is gone." } : { id, is: { elements: [{ id: "e0", role: "button", name: window }], picture: "QQ==" } })); })`;
    const desk = own(speaker(process.execPath, ["-e", program]));
    assert.deepEqual(await desk.look("7", true), { tree: '- button "7" [ref=e0]', picture: { type: "image", mimeType: "image/png", data: "QQ==" } });
    await assert.rejects(desk.step("7", { do: "press", ref: "e0" }), /This window is gone/);
    await assert.rejects(desk.windows(), /ended, with all that was open/);
    assert.match((await desk.look("8", false)).tree, /"8"/);
    desk.end();
    await assert.rejects(own(speaker(process.execPath, ["-e", 'console.log(JSON.stringify({ id: 0, error: "No room." })); setTimeout(() => {}, 300)'])).windows(), /did not start: No room/);
});
