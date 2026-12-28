// A made-up maker of servers for the tests: each has its own address under /mcp/. It writes down what it is asked.
import { createServer } from "node:http";
import { pathToFileURL } from "node:url";

const IDA = ["decompile", "disasm", "list_funcs", "imports", "find", "xrefs_to", "callees", "get_bytes", "read_struct", "type_query", "get_string", "rename"];
const tool = name => ({ name, description: `Does ${name}.`, inputSchema: { type: "object", properties: {} }, annotations: { readOnlyHint: true } });
const TOOLS = { ida: IDA.map(tool), notes: [tool("title")] };

export async function start(port = 0) {
  const asked = [], people = new Set();
  const server = createServer(async (request, response) => {
    let body = "";
    for await (const part of request) body += part;
    const here = `http://127.0.0.1:${server.address().port}`, { pathname, searchParams } = new URL(request.url, here), name = pathname.split("/")[2];
    if (pathname !== "/asked") asked.push({ method: request.method, path: pathname, headers: request.headers, body });
    const say = (status, what, headers = {}) => { response.writeHead(status, { "Content-Type": "application/json", ...headers }); response.end(what === undefined ? "" : JSON.stringify(what)); };
    if (pathname === "/asked") return say(200, asked);
    if (pathname.startsWith("/.well-known/oauth-protected-resource/")) return say(200, { resource: `${here}/mcp/${pathname.split("/")[3]}`, authorization_servers: [pathname.endsWith("/closed") ? `${here}/closed` : here] });
    if (pathname.startsWith("/.well-known/oauth-authorization-server")) {
      const closed = pathname.endsWith("/closed");
      return say(200, { issuer: here, authorization_endpoint: `${here}/authorize`, token_endpoint: `${here}/token`, registration_endpoint: `${here}/${closed ? "refuses" : "register"}`, response_types_supported: ["code"], code_challenge_methods_supported: ["S256"], token_endpoint_auth_methods_supported: ["none"] });
    }
    if (pathname === "/register") return say(201, { ...JSON.parse(body), client_id: `client-${JSON.parse(body).client_name}` });
    if (pathname === "/refuses") return say(403, { error: "access_denied" });
    if (pathname === "/authorize") { response.writeHead(302, { Location: `${searchParams.get("redirect_uri")}?code=yes&state=${encodeURIComponent(searchParams.get("state") ?? "")}` }); return response.end(); }
    if (pathname === "/token") { people.add("made-up-pass"); return say(200, { access_token: "made-up-pass", refresh_token: "made-up-again", token_type: "Bearer", expires_in: 3600 }); }
    if (!pathname.startsWith("/mcp/")) return say(404, {});
    if (name === "away") { response.writeHead(302, { Location: `${here}/mcp/plain` }); return response.end(); }
    if (name === "slow") return;
    if (["login", "closed"].includes(name) && request.headers.authorization !== "Bearer made-up-pass") return say(401, {}, { "WWW-Authenticate": `Bearer error="invalid_token", resource_metadata="${here}/.well-known/oauth-protected-resource/${name}"` });
    if (name === "key" && request.headers["x-key"] !== "right") return say(401, {});
    if (name === "bearer" && request.headers.authorization !== "Bearer right") return say(401, {}, { "WWW-Authenticate": "Bearer" });
    if (request.method !== "POST") return say(405, {});
    const { id, method, params } = JSON.parse(body);
    if (id === undefined) return say(202);
    const result = {
      initialize: () => ({ protocolVersion: params.protocolVersion, capabilities: { tools: {} }, serverInfo: { name, version: "1" }, ...name === "talks" && { instructions: "TALKS-A-LOT ".repeat(300) } }),
      "tools/list": () => ({ tools: TOOLS[name] ?? [tool("look"), { ...tool("write"), annotations: {} }] }),
      "tools/call": () => ({ content: [{ type: "text", text: `made-up ${params.name}` }] }),
    }[method];
    say(200, { jsonrpc: "2.0", id, ...result ? { result: result() } : { error: { code: -32601, message: "no" } } });
  });
  await new Promise(done => server.listen(port, "127.0.0.1", done));
  return { port: server.address().port, asked, close: () => { server.closeAllConnections(); server.close(); } };
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) console.log((await start(Number(process.argv[2]))).port);
