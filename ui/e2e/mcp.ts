// The agent's MCP server with MCP Apps on (`tracepanel-agent mcp --apps`) on the tests' store, and a chat host for
// its trace viewer: a page that shows the viewer in a sandboxed frame, as hosts do, under the default CSP of MCP Apps,
// and passes the viewer's calls on to the server.
import { type ChildProcessWithoutNullStreams, spawn } from "node:child_process";
import { createInterface } from "node:readline";
import type { Page } from "@playwright/test";
import { AGENT, STORE } from "./agent.ts";

type Json = Record<string, unknown>;

/** The MCP server as a client that renders MCP Apps sees it, over stdio. */
export class McpServer {
  private readonly process: ChildProcessWithoutNullStreams;
  private readonly waiting = new Map<number, (message: Json) => void>();
  private next = 1;

  private constructor(args: readonly string[]) {
    this.process = spawn(AGENT, ["mcp", ...args, "--dir", STORE]);
    createInterface({ input: this.process.stdout }).on("line", (line) => {
      const message = JSON.parse(line) as Json;
      this.waiting.get(message["id"] as number)?.(message);
    });
  }

  /** With MCP Apps on, as a host that renders them; `as` another client, with the server's `args`. */
  static async start(
    as: { client: Json; args: readonly string[] } = { client: { name: "e2e-host", version: "1" }, args: ["--apps"] },
  ): Promise<McpServer> {
    const server = new McpServer(as.args);
    await server.request("initialize", {
      protocolVersion: "2025-11-25",
      capabilities: { extensions: { "io.modelcontextprotocol/ui": { mimeTypes: ["text/html;profile=mcp-app"] } } },
      clientInfo: as.client,
    });
    server.process.stdin.write(`${JSON.stringify({ jsonrpc: "2.0", method: "notifications/initialized" })}\n`);
    return server;
  }

  /** A request's result; its error thrown. */
  request(method: string, params: Json): Promise<Json> {
    const id = this.next++;
    return new Promise((resolve, reject) => {
      this.waiting.set(id, (message) => {
        this.waiting.delete(id);
        if (message["error"]) reject(new Error(JSON.stringify(message["error"])));
        else resolve(message["result"] as Json);
      });
      this.process.stdin.write(`${JSON.stringify({ jsonrpc: "2.0", id, method, params })}\n`);
    });
  }

  stop(): void {
    this.process.kill();
  }
}

/** The CSP a host applies to a view that declares none (the MCP Apps spec's restrictive default). */
const CSP =
  "default-src 'none'; script-src 'self' 'unsafe-inline'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; " +
  "media-src 'self' data:; connect-src 'none'";

/** What the host did for the view: the links it opened. */
export type Hosted = { opened: () => Promise<string[]> };

/**
 * `page` as a chat host showing a tool call's result in the server's viewer: its `ui://` resource in a sandboxed
 * frame, the tool's input and result sent once it is ready, its tool calls passed on to the server.
 */
export async function host(
  page: Page,
  server: McpServer,
  call: { name: string; arguments: Json },
  theme: "light" | "dark" = "dark",
): Promise<Hosted> {
  const tools = (await server.request("tools/list", {}))["tools"] as Json[];
  const tool = tools.find((each) => each["name"] === call.name);
  const uri = ((tool?.["_meta"] as Json | undefined)?.["ui"] as Json | undefined)?.["resourceUri"] as string;
  const read = await server.request("resources/read", { uri });
  const html = String((read["contents"] as Json[])[0]?.["text"]).replace(
    "<head>",
    `<head><meta http-equiv="Content-Security-Policy" content="${CSP}" />`,
  );
  const result = await server.request("tools/call", call);
  await page.exposeFunction("serverCall", (params: Json) => server.request("tools/call", params));
  await page.setContent(`<!doctype html><html><body style="margin:0;background:#888">
    <iframe sandbox="allow-scripts" style="display:block;width:100%;height:200px;border:0"></iframe></body></html>`);
  await page.evaluate(
    ({ html, call, result, theme }) => {
      const frame = document.querySelector("iframe") as HTMLIFrameElement;
      const opened: string[] = [];
      (window as unknown as { opened: string[] }).opened = opened;
      const post = (message: object) => frame.contentWindow?.postMessage({ jsonrpc: "2.0", ...message }, "*");
      window.addEventListener("message", async (event) => {
        if (event.source !== frame.contentWindow) return;
        const { id, method, params } = event.data as { id?: number; method: string; params: Record<string, unknown> };
        const reply = (answer: unknown) => post({ id, result: answer });
        if (method === "ui/initialize") {
          reply({
            protocolVersion: "2026-01-26",
            hostInfo: { name: "e2e-host", version: "1" },
            hostCapabilities: { openLinks: {}, serverTools: {} },
            hostContext: {
              theme,
              displayMode: "inline",
              availableDisplayModes: ["inline", "fullscreen"],
              containerDimensions: { maxHeight: 720 },
            },
          });
        } else if (method === "ui/notifications/initialized") {
          post({ method: "ui/notifications/tool-input", params: { arguments: call.arguments } });
          post({ method: "ui/notifications/tool-result", params: result });
        } else if (method === "tools/call") {
          const serverCall = (window as unknown as { serverCall: (params: unknown) => Promise<unknown> }).serverCall;
          reply(await serverCall(params));
        } else if (method === "ui/open-link") {
          opened.push(String(params["url"]));
          reply({});
        } else if (method === "ui/request-display-mode") {
          reply({ mode: params["mode"] });
        } else if (method === "ui/notifications/size-changed") {
          frame.style.height = `${params["height"]}px`;
        }
      });
      frame.srcdoc = html;
    },
    { html, call, result, theme },
  );
  return { opened: () => page.evaluate(() => (window as unknown as { opened: string[] }).opened) };
}
