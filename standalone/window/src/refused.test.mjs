import assert from "node:assert/strict";
import test from "node:test";
import { mended, missing } from "./refused.mjs";

const event = (data) => `event: ${data.type}\ndata: ${JSON.stringify(data)}\n\n`;
const NO = "I'm sorry, but I can't help with that request.";
const end = (output) => event({ type: "response.completed", response: { status: "completed", output } });
const refusal = { id: "m1", type: "message", role: "assistant", status: "completed", content: [{ type: "refusal", refusal: NO }] };
const types = (text) => [...text.matchAll(/^event: (.+)$/gm)].map((m) => m[1]);
async function through(text, size) {
    const bytes = new TextEncoder().encode(text), parts = [];
    for (let i = 0; i < bytes.length; i += size) parts.push(bytes.slice(i, i + size));
    return new Response(ReadableStream.from(parts).pipeThrough(mended())).text();
}

test("a refusal that is only in the whole answer comes in steps too", async () => {
    const start = event({ type: "response.created", response: { instructions: 'never a "refusal"' } });
    for (const size of [1, 7, 100_000]) {
        const out = await through(start + end([refusal]) + "data: [DONE]\n\n", size);
        assert.deepEqual(types(out), ["response.created", "response.output_item.added", "response.content_part.added", "response.refusal.delta", "response.refusal.done", "response.output_item.done", "response.completed"]);
        assert.ok(out.startsWith(start) && out.endsWith(end([refusal]) + "data: [DONE]\n\n"));
        assert.equal(JSON.parse(/data: (.*refusal\.delta.*)/.exec(out)[1]).delta, NO);
    }
});

test("every other answer goes through as it is", async () => {
    const words = { id: "m2", type: "message", content: [{ type: "output_text", text: 'He said "refusal". Grüße' }] };
    const told = event({ type: "response.refusal.delta", item_id: "m1", delta: NO }) + end([refusal]);
    for (const text of [end([words]), told, "data: not JSON \"refusal\" \"type\":\"response.completed\"\n\n", "half an event", ""]) {
        for (const size of [1, 100_000]) assert.equal(await through(text, size), text);
    }
    assert.equal(missing(end([])), "");
});
