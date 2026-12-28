// Tries real apps on the second desktop. Nothing shows on screen, and all of it is closed at the end.
//
//     node src/computer/trial.mjs <Luma.exe> <empty folder> [<program> ...]
//     node src/computer/trial.mjs <Luma.exe> <empty folder> --account
//
// The second one is for the account of the AI, which has to be set up. It signs in there and leaves it on.
//
// Each check is a line, and one that fails ends it with 1.
import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { own, speaker } from "./computer.mjs";

const account = process.argv.includes("--account");
const [luma, folder, ...more] = process.argv.slice(2).filter((one) => one !== "--account").map((one) => resolve(one));
mkdirSync(folder, { recursive: true });
const desk = own(speaker(luma, account ? ["--ai-account", "ask"] : undefined)), wait = (ms) => new Promise((done) => setTimeout(done, ms));
let bad = 0;
const check = (name, good, but = "") => { console.log(`${good ? "good" : "BAD "}  ${name}${good ? "" : `: ${but}`}`); bad += !good; };
const part = async (name, does) => { const from = Date.now(); try { await does(); } catch (error) { check(name, false, error.message); } console.log(`      ${name}: ${Date.now() - from} ms`); };
const start = async (app, title) => {
    const before = new Set((await desk.windows()).map((w) => w.id));
    await desk.open(app);
    for (let i = 0; i < 50; i++, await wait(200)) { const w = (await desk.windows()).find((w) => !before.has(w.id) && (!title || w.title.includes(title))); if (w) return w; }
    throw new Error("no window came");
};
const see = async (w, name) => { const { tree, picture } = await desk.look(w.id, true); writeFileSync(join(folder, `${name}.png`), Buffer.from(picture.data, "base64")); return tree; };
const ref = (tree, like) => like.exec(tree)?.[1] ?? "none";
const root = process.env.SystemRoot, programs = process.env["ProgramFiles(x86)"];

const named = async (name) => (await desk.find(name)).find((app) => app.name === name) ?? { id: name };
if (account) {
    await part("signing in", async () => check("it is there", Array.isArray(await desk.windows())));
    await part("Calculator", async () => {
        const w = await start(await named("Calculator"));
        let tree = await see(w, "calculator");
        for (const key of ["Four", "Five", "Plus", "Six", "Equals"]) await desk.step(w.id, { do: "press", ref: ref(tree, new RegExp(`button "${key}" \\[ref=(e\\d+)\\]`)) });
        await wait(300);
        check("buttons are pressed by name", /Display is 51/.test(tree = await see(w, "calculator")), tree);
        await desk.step(w.id, { do: "keys", keys: "esc" });
        await desk.step(w.id, { do: "type", text: "12*12" });
        await desk.step(w.id, { do: "keys", keys: "enter" });
        for (let i = 0; i < 20 && !/Display is 144/.test(tree); i++, await wait(200)) tree = await see(w, "calculator");
        check("the keyboard works", /Display is 144/.test(tree), tree);
    });
    await part("Notepad", async () => {
        const w = await start(await named("Notepad")), words = "HELLO FROM A CHAT, Ab {c}: é €5_x", name = `trial ${Date.now()}.txt`, file = join(process.env.ProgramData, "LumaAI", "Shared", name);
        // It opens again what it had last, and says so if a file is gone, such as the one from here.
        let tree = await see(w, "notepad");
        if (/Cannot find/.test(tree)) await desk.step(w.id, { do: "press", ref: ref(tree, /button "OK" \[ref=(e\d+)/) });
        await desk.step(w.id, { do: "keys", keys: "ctrl+n" });
        await wait(1000);
        tree = await see(w, "notepad");
        await desk.step(w.id, { do: "type", ref: ref(tree, /document "Text editor" \[ref=(e\d+)/), text: words });
        await wait(300);
        check("each letter arrives", (tree = await see(w, "notepad")).includes(JSON.stringify(words)), tree);
        await desk.step(w.id, { do: "keys", keys: "ctrl+s" });
        const box = /- edit "File name:" \[ref=(e\d+)/, from = Date.now();
        // It takes a while after a fresh start.
        do await wait(500); while (!box.test(tree = await see(w, "notepad")) && Date.now() - from < 10_000);
        console.log(`      the box to save in: ${Date.now() - from} ms`);
        await desk.step(w.id, { do: "set", ref: ref(tree, box), text: file });
        await desk.step(w.id, { do: "keys", keys: "enter" });
        await wait(1500);
        check("it saves where it was told to", existsSync(file) && readFileSync(file, "utf8").replace(/^\ufeff/, "") === words, tree);
        rmSync(file, { force: true });
    });
    await part("Paint", async () => {
        const w = await start(await named("Paint")), undo = /- button "Undo"[^\n]*\(disabled\)/;
        await wait(1200);
        const before = await see(w, "paint");
        await desk.step(w.id, { do: "drag", x: 500, y: 400, to_x: 900, to_y: 700 });
        await wait(500);
        const tree = await see(w, "paint");
        check("the mouse draws", undo.test(before) && !undo.test(tree), tree);
    });
    await part("the browser", async () => {
        const w = await start(await named("Microsoft Edge"), "Edge");
        await wait(1000);
        await desk.step(w.id, { do: "keys", keys: "ctrl+l" });
        await desk.step(w.id, { do: "type", text: "about:version\n" });
        await wait(1500);
        let tree = await see(w, "browser");
        check("it goes to a page, and tells what is in it", /LumaAI/.test(tree), tree);
        await desk.step(w.id, { do: "keys", keys: "ctrl+l" });
        await desk.step(w.id, { do: "type", text: "Ab {c}: \"d\" é ñ €5_x" });
        await wait(300);
        check("capitals and signs arrive as they are", (tree = await see(w, "browser")).includes(JSON.stringify("Ab {c}: \"d\" é ñ €5_x")), tree);
    });
    desk.end();
    process.exit(bad ? 1 : 0);
}
await part("Character Map", async () => {
    const w = await start({ id: "x", path: join(root, "System32/charmap.exe") });
    let tree = await see(w, "charmap");
    const field = ref(tree, /- edit "Characters to copy[^\n]*\[ref=(e\d+)\]/);
    await desk.step(w.id, { do: "set", ref: field, text: "Luma" });
    check("a field is filled in by name", /: "Luma"/.test(tree = await see(w, "charmap")), tree);
    await desk.step(w.id, { do: "keys", keys: "ctrl+a" });
    await desk.step(w.id, { do: "type", ref: field, text: "typed" });
    check("typing goes into a field", /typed/.test(tree = await see(w, "charmap")), tree);
});
await part("a browser", async () => {
    const page = join(folder, "page.html"), exe = [join(programs, "Microsoft/Edge/Application/msedge.exe")].find(existsSync) ?? more.find((one) => /msedge|chrome|brave/.test(one));
    if (!exe) return console.log("      there is none");
    writeFileSync(page, `<title>Trial page</title><body style="height:3000px;margin:20px"><input aria-label=Name id=n> <button onclick="o.textContent='Hello '+n.value">Greet</button> <input type=password aria-label=Secret> <select aria-label=Kind><option>One<option>Two</select><p id=o>nothing</p><script>addEventListener("keydown",(e)=>{if(e.ctrlKey&&e.key==="k"){e.preventDefault();o.textContent="shortcut"}});addEventListener("scroll",()=>{document.title="Trial page "+Math.round(scrollY)})</script>`);
    const w = await start({ id: "x", path: exe }, "");
    let tree = await see(w, "browser");
    await desk.step(w.id, { do: "set", ref: ref(tree, /- edit "Address[^\n]*\[ref=(e\d+)\]/), text: pathToFileURL(page).href });
    await desk.step(w.id, { do: "keys", keys: "enter" });
    await wait(1500);
    tree = await see(w, "browser");
    check("it goes to an address", /Greet/.test(tree), tree);
    await desk.step(w.id, { do: "type", ref: ref(tree, /- edit "Name"[^\n]*\[ref=(e\d+)\]/), text: "Ann" });
    await desk.step(w.id, { do: "press", ref: ref(tree, /- button "Greet" \[ref=(e\d+)\]/) });
    await wait(300);
    check("typing and pressing work", /Hello Ann/.test(tree = await see(w, "browser")), tree);
    const no = await desk.step(w.id, { do: "type", ref: ref(tree, /- edit "Secret"[^\n]*\[ref=(e\d+)\]/), text: "x" }).then(() => "typed", (error) => error.message);
    check("nothing is typed into a password", /fills in passwords/.test(no), no);
    await desk.step(w.id, { do: "keys", keys: "ctrl+k" });
    await wait(300);
    check("shortcuts reach it", /shortcut/.test(tree = await see(w, "browser")), tree);
    await desk.step(w.id, { do: "scroll", x: 400, y: 400, down: 600 });
    await wait(700);
    check("it scrolls", (await desk.windows()).some((one) => one.id === w.id && /Trial page [1-9]/.test(one.title)), JSON.stringify(await desk.windows()));
});
for (const program of more) await part(program.split(/[\\/]/).pop(), async () => {
    const w = await start({ id: "x", path: program });
    await wait(1500);
    const tree = await see(w, program.split(/[\\/]/).pop());
    check(`${w.app} tells ${tree.split("\n").length} controls`, tree.split("\n").length > 3, tree);
});
await part("Paint of the store", async () => {
    const w = await start({ id: "Microsoft.Paint_8wekyb3d8bbwe!App" });
    await wait(1200);
    let tree = await see(w, "paint");
    await desk.step(w.id, { do: "drag", x: 400, y: 400, to_x: 700, to_y: 600 });
    await wait(400);
    tree = await see(w, "paint");
    check("it runs, and tells its controls", tree.split("\n").length > 20, tree);
});
await part("Calculator of the store", async () => check("one that cannot run here says so", /only runs on the desktop of the person/.test(await desk.open({ id: "Microsoft.WindowsCalculator_8wekyb3d8bbwe!App" }).catch((error) => error.message))));
desk.end();
await wait(3000);
process.exit(bad ? 1 : 0);
