// Gives OMP the words with which Muse Code refuses. OMP reads an answer step by step, but Muse puts a refusal only into the
// whole answer at the end, so OMP took it for an empty one. Here the missing steps come right before that end.

/** Muse's service, and its address for answers. */
const MUSE = /^https:\/\/(?:[\w-]+\.)*meta\.ai\/(?:.*\/)?responses(?:\?|$)/i;
const event = (data) => `event: ${data.type}\ndata: ${JSON.stringify(data)}\n\n`;

/** The steps that were left out of this last part of an answer, or "". */
export function missing(part) {
    if (!part.includes('"refusal"') || !/"type":\s*"response\.(?:completed|incomplete)"/.test(part)) return "";
    let whole;
    try { whole = JSON.parse(part.split(/\r?\n/).filter((line) => line.startsWith("data:")).map((line) => line.slice(5)).join("\n")); } catch { return ""; }
    const steps = [];
    for (const [i, item] of (whole.response?.output ?? []).entries()) {
        const refusal = item?.type === "message" ? (item.content ?? []).filter((c) => c?.type === "refusal").map((c) => c.refusal).join("\n") : "";
        if (!refusal) continue;
        // Far from the numbers of what did come in steps.
        const at = { item_id: item.id, output_index: 900 + i };
        steps.push(
            { type: "response.output_item.added", ...at, item: { ...item, status: "in_progress", content: [] } },
            { type: "response.content_part.added", ...at, content_index: 0, part: { type: "refusal", refusal: "" } },
            { type: "response.refusal.delta", ...at, content_index: 0, delta: refusal },
            { type: "response.refusal.done", ...at, content_index: 0, refusal },
            { type: "response.output_item.done", ...at, item: { ...item, content: [{ type: "refusal", refusal }] } },
        );
    }
    return steps.map(event).join("");
}

/** Passes an answer on as it comes, with what `missing` finds. If a refusal did come in steps, nothing is added. */
export function mended() {
    const read = new TextDecoder(), write = new TextEncoder();
    let rest = "", told = false;
    const pass = (part, out) => {
        told ||= part.includes("response.refusal.delta");
        out.enqueue(write.encode((told ? "" : missing(part)) + part));
    };
    return new TransformStream({
        transform(bytes, out) {
            rest += read.decode(bytes, { stream: true });
            for (let end; (end = /\r?\n\r?\n/.exec(rest)); rest = rest.slice(end.index + end[0].length)) pass(rest.slice(0, end.index + end[0].length), out);
        },
        flush(out) {
            rest += read.decode();
            if (rest) pass(rest, out);
        },
    });
}

const DONE = Symbol.for("luma.refused");
export default function () {
    if (globalThis[DONE]) return;
    globalThis[DONE] = true;
    const real = globalThis.fetch;
    globalThis.fetch = Object.assign(async (what, how) => {
        const answer = await real(what, how);
        if (!answer.body || !MUSE.test(String(what?.url ?? what)) || !answer.headers.get("content-type")?.includes("text/event-stream")) return answer;
        return new Response(answer.body.pipeThrough(mended()), { status: answer.status, statusText: answer.statusText, headers: answer.headers });
    }, real);
}
