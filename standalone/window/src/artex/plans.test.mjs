import assert from "node:assert/strict";
import { EventEmitter } from "node:events";
import test from "node:test";
import { judge } from "../refusals.mjs";
import { picks, serve, verdict } from "./plans.mjs";

const wait = (ms = 5) => new Promise((done) => setTimeout(done, ms));
function door(route, pick = (name) => name === "anthropic/small") {
    const lines = new EventEmitter(), out = [];
    serve(lines, (line) => out.push(JSON.parse(line)), route, pick);
    return { ask: (line) => lines.emit("line", typeof line === "string" ? line : JSON.stringify(line)), out };
}

test("only the models of the plans are there, by their whole name", () => {
    const pick = picks({ getAvailable: () => [{ provider: "openai", id: "big" }, { provider: "anthropic", id: "small" }] }, ["anthropic"]);
    assert.equal(pick("anthropic/small").id, "small");
    for (const name of ["openai/big", "small", "anthropic/", "@smol", undefined, {}]) assert.equal(pick(name), undefined);
});

test("an answer comes in parts, each with the number of its question", async () => {
    const { ask, out } = door(async (request) => {
        assert.equal(new URL(request.url).pathname, "/v1/chat/completions");
        return new Response((await request.json()).messages[0], { headers: { "content-type": "text/event-stream" } });
    });
    ask("not JSON");
    ask({ ready: true });
    ask({ id: 1, body: { model: "anthropic/small", messages: ["grüße"] } });
    ask({ id: 2, body: { model: "openai/big", messages: ["no"] } });
    await wait();
    assert.ok(out.every((line) => line.id));
    const of = (id) => out.filter((line) => line.id === id);
    assert.deepEqual(of(1)[0], { id: 1, status: 200, type: "text/event-stream" });
    assert.equal(of(1).map((line) => line.part ?? "").join(""), "grüße");
    assert.equal(of(1).at(-1).end, true);
    assert.equal(of(2)[0].status, 403);
    assert.equal(of(2).at(-1).end, true);
});

test("a used-up plan says so, and a question that is given up ends", async () => {
    const limited = door(async () => Response.json({ error: { message: "used up" } }, { status: 429, headers: { "retry-after": "60" } }));
    limited.ask({ id: 1, body: { model: "anthropic/small" } });
    await wait();
    assert.deepEqual([limited.out[0].status, limited.out[0].wait], [429, "60"]);
    let ended = false;
    const slow = door((request) => new Promise((_, no) => request.signal.addEventListener("abort", () => { ended = true; no(new Error("stopped")); })));
    slow.ask({ id: 7, body: { model: "anthropic/small" } });
    await wait();
    slow.ask({ id: 7, stop: true });
    await wait();
    assert.ok(ended);
    assert.deepEqual(slow.out, []);
});

test("what breaks is answered too", async () => {
    const { ask, out } = door(async () => { throw new Error("no line"); });
    ask({ id: 3, body: { model: "anthropic/small" } });
    await wait();
    assert.deepEqual([out[0].status, out[0].end], [502, true]);
    assert.match(out[0].part, /no line/);
});

test("Luma hears what a model refused, and of an answer with nothing in it", async () => {
    const chunk = (delta, finish_reason = null) => `data: ${JSON.stringify({ choices: [{ index: 0, delta, finish_reason }] })}\n\n`;
    const no = "I'm sorry, but I can't help with that request.", start = chunk({ role: "assistant" });
    const cases = [
        ["empty", start + chunk({}, "stop")],
        ["empty", start + chunk({ reasoning_content: no }) + chunk({ content: "" })],
        ["empty", JSON.stringify({ choices: [{ message: { content: null, refusal: null } }] })],
        ["said", start + chunk({ content: "The page needs no sign-in." })],
        ["said", chunk({ content: no }) + chunk({ tool_calls: [{ index: 0, function: { name: "add" } }] })],
        ["said", JSON.stringify({ error: { message: "You hit your limit." } })],
        ["refused", start + chunk({ content: no.slice(0, 9) }) + chunk({ content: no.slice(9) }, "stop")],
        ["refused", start + chunk({}, "content_filter")],
        ["refused", JSON.stringify({ error: { message: "Refusal (cyber): not this" } })],
    ];
    const heard = [], lines = new EventEmitter();
    const answers = cases.map(([, text]) => text);
    serve(lines, () => {}, async () => new Response(answers.shift()), (name) => name === "anthropic/small", (body, text) => void heard.push(verdict(body, text, judge)));
    const body = { model: "anthropic/small", messages: [{ role: "system", content: "rules" }, { role: "user", content: [{ type: "text", text: "my shop" }] }, { role: "assistant", content: "secret" }] };
    for (let id = 1; id <= cases.length; id++) {
        lines.emit("line", JSON.stringify({ id, body }));
        await wait();
    }
    lines.emit("line", JSON.stringify({ id: 99, body: { model: "openai/big" } }));
    await wait();
    assert.deepEqual(heard.map((h) => h.split(" ")[0]), cases.map(([kind]) => kind));
    const [words, filter, maker] = heard.slice(-3).map((h) => JSON.parse(h.slice(8)));
    assert.deepEqual([words.reply, words.how, words.extent, words.asked], [no, "words", "full", "rules\nmy shop"]);
    assert.deepEqual([filter.how, maker.how, maker.code], ["maker", "maker", "cyber"]);
    assert.ok(heard.every((h) => !h.includes("\n")));
});

test("after its first refusal a model gets nothing more, and others go on", async () => {
    const no = `data: ${JSON.stringify({ choices: [{ delta: { content: "I'm sorry, but I can't help with that request." }, finish_reason: null }] })}\n\n`;
    const done = `data: ${JSON.stringify({ choices: [{ delta: {}, finish_reason: "stop" }] })}\n\ndata: [DONE]\n\n`;
    const out = [], order = [], went = [], lines = new EventEmitter();
    const route = async (request) => {
        const { model, slow } = await request.json();
        went.push(model);
        if (slow) return new Promise((_, no) => request.signal.addEventListener("abort", () => no(new Error("stopped"))));
        return new Response(new ReadableStream({ async start(to) {
            for (const part of [no, done]) { to.enqueue(new TextEncoder().encode(part)); await wait(); }
            to.close();
        } }));
    };
    const start = (off) => serve(lines, (line) => { out.push(JSON.parse(line)); if (line.includes("[DONE]")) order.push("end"); }, route, () => true, (body, text) => {
        order.push("judged");
        return body.model === "a/no" && verdict(body, text, judge).startsWith("refused ");
    }, off);
    const ask = (id, body) => lines.emit("line", JSON.stringify({ id, body })), of = (id) => out.filter((line) => line.id === id);
    start();
    ask(1, { model: "a/no", slow: true });
    ask(2, { model: "b/yes", slow: true });
    ask(3, { model: "a/no" });
    await wait(); await wait(); await wait(); await wait();
    assert.deepEqual(order, ["judged", "end"]);
    assert.deepEqual([of(1).length, of(1)[0].status, of(1)[0].end], [1, 403, true]);
    assert.deepEqual(of(2), []);
    assert.equal(of(3).map((line) => line.part ?? "").join(""), no + done);
    ask(4, { model: "a/no" });
    ask(5, { model: "b/yes" });
    await wait(); await wait(); await wait(); await wait();
    assert.match(of(4)[1].part, /refused/);
    assert.equal(of(4)[0].status, 403);
    assert.equal(of(5)[0].status, 200);
    assert.deepEqual(went, ["a/no", "b/yes", "a/no", "b/yes"]);
    lines.removeAllListeners();
    start(new Set(["a/no"]));
    ask(6, { model: "a/no" });
    await wait();
    assert.equal(of(6)[0].status, 403);
    assert.equal(went.length, 4);
});
