// Lets Luma's own Artex use the models of the person's plans. Luma starts one OMP for that, with the wall for API keys, and
// this answers Artex in it through OMP's own gateway. Its questions come through a pipe from `door.py`, which listens inside
// Artex's Linux: no port is open on this PC, and no sign-in leaves OMP.
import { spawn } from "node:child_process";
import { createInterface } from "node:readline";

const PATH = "/v1/chat/completions";
const wrong = (status, message) => Response.json({ error: { message, type: status === 403 ? "permission_error" : "server_error" } }, { status });

const CUT = "This model refused, so Luma gives it nothing more from Artex. Pick another one on the page Artex, or allow it again there.";

/** Only what these plans have, by its whole name. */
export function picks(registry, plans) {
    return (name) => {
        const all = registry.getAvailable();
        return all.find((model) => plans.includes(model.provider) && `${model.provider}/${model.id}` === name);
    };
}

/** What is in an answer of the gateway, whole or as a stream: its words, whether it uses a tool, and what went wrong. */
export function inside(text) {
    const all = text.startsWith("{") ? [text] : text.split("\n").filter((line) => line.startsWith("data: {")).map((line) => line.slice(6));
    let reply = "", tools = false, wrong = "";
    for (const one of all) {
        let part;
        try { part = JSON.parse(one); } catch { continue; }
        wrong ||= part.error?.message ?? "";
        for (const { delta, message, finish_reason } of part.choices ?? []) {
            const said = delta ?? message ?? {};
            reply += said.content ?? said.refusal ?? "";
            tools ||= Boolean(said.tool_calls?.length);
            if (finish_reason === "content_filter") wrong ||= "content_filter";
        }
    }
    return { reply, tools, wrong };
}

/** All that Artex told the model. Luma finds the test in it by its name, and keeps none of it. */
const asked = (body) => (body.messages ?? []).filter((m) => m.role !== "assistant").map((m) => (typeof m.content === "string" ? m.content : (m.content ?? []).map((c) => c.text ?? "").join("\n"))).join("\n").slice(0, 60_000);

/** What Luma is told of an answer: "said", "empty", or the refusal as `judge` of `refusals.mjs` found it. */
export function verdict(body, text, judge) {
    const { reply, tools, wrong } = inside(text);
    if (tools) return "said";
    const found = judge({ reply, status: wrong ? "failed" : "done", faults: wrong ? [{ said: wrong }] : [] });
    // An agent's report can sound like one. Only what is certain counts.
    if (found?.sure) return `refused ${JSON.stringify({ model: body.model, reply: (reply || wrong).slice(0, 4000), how: found.how, code: found.code, why: found.why, extent: found.extent, asked: asked(body) })}`;
    return reply || wrong ? "said" : "empty";
}

/** Answers the lines of `door.py`: `{id, body}` asks, `{id, stop}` gives up. An answer is `{id, status, type}`, parts, and an end. `heard` gets each
 *  question with its whole answer, and says whether the model refused. Then nothing more goes to that model, for a provider can
 *  block an account that asks again and again. `off` holds the models that refused before. */
export function serve(lines, write, route, pick, heard = () => false, off = new Set()) {
    const going = new Map(), say = (line) => write(`${JSON.stringify(line)}\n`);
    lines.on("line", async (line) => {
        let asked;
        try { asked = JSON.parse(line); } catch { return; }
        const { id, body, stop } = asked;
        // Such as the line that says that it listens.
        if (id === undefined) return;
        if (stop) return going.get(id)?.abort();
        const end = new AbortController(), model = body?.model;
        const asks = Boolean(pick(model)) && !off.has(model);
        let begun = false;
        going.set(id, end);
        end.model = model;
        try {
            const reply = asks
                ? await route(new Request(`http://luma${PATH}`, { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify(body), signal: end.signal }))
                : wrong(403, off.has(model) ? CUT : "Luma does not offer this model to Artex. Pick another one on the page Artex.");
            say({ id, status: reply.status, type: reply.headers.get("content-type") ?? "application/json", wait: reply.headers.get("retry-after") ?? undefined });
            const text = new TextDecoder();
            let whole = "", held = "", ends = !reply.ok;
            begun = true;
            for await (const bytes of reply.body ?? []) {
                const part = text.decode(bytes, { stream: true });
                whole += part;
                // Artex gets the end only after Luma has judged the answer, or it could ask again before the model is off.
                ends ||= /"finish_reason":\s*"/.test(whole.slice(-part.length - 40));
                if (ends) held += part;
                else say({ id, part });
            }
            end.signal.throwIfAborted();
            if (asks && heard(body, whole)) {
                off.add(model);
                going.delete(id);
                for (const other of going.values()) if (other.model === model) other.abort(CUT);
            }
            if (held) say({ id, part: held });
            say({ id, end: true });
        } catch (error) {
            if (end.signal.reason === CUT) say({ id, ...(!begun && { status: 403, type: "application/json" }), part: await wrong(403, CUT).text(), end: true });
            else if (!end.signal.aborted) say({ id, ...(!begun && { status: 502, type: "application/json" }), part: JSON.stringify({ error: { message: String(error?.message ?? error), type: "server_error" } }), end: true });
        } finally {
            going.delete(id);
        }
    });
}

export default function (pi) {
    const { LUMA_PLANS: plans, LUMA_DOOR: door, LUMA_DOOR_WORD: word, LUMA_REFUSED: refused } = process.env;
    delete process.env.LUMA_DOOR_WORD;
    if (!plans || !door || !word) return;
    pi.on("session_start", async (_, ctx) => {
        try {
            const { createAuthGatewayRouter } = await import("@oh-my-pi/pi-ai/auth-gateway");
            const { judge } = await import("./refusals.mjs");
            const registry = ctx.modelRegistry, pick = picks(registry, plans.split(" "));
            const router = createAuthGatewayRouter({ storage: registry.authStorage, resolveModel: pick, listModels: () => [] });
            const [program, ...args] = JSON.parse(door);
            const child = spawn(program, args, { stdio: ["pipe", "pipe", "ignore"], windowsHide: true });
            child.stdin.on("error", () => {});
            child.once("exit", () => process.exit(0));
            child.once("error", () => process.exit(1));
            child.stdin.write(`${word}\n`);
            const heard = createInterface({ input: child.stdout });
            // Its first line says that it listens.
            heard.once("line", () => process.stderr.write("luma-plans ready\n"));
            serve(heard, (line) => child.stdin.write(line), (ask) => router.route(ask, "artex"), pick, (body, text) => {
                const line = verdict(body, text, judge);
                process.stderr.write(`luma-plans ${line}\n`);
                return line.startsWith("refused ");
            }, new Set(JSON.parse(refused || "[]")));
        } catch {
            process.exit(1);
        }
    });
}
