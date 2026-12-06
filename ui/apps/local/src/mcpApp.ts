import type { Snapshot } from "@tracepanel/ui";

/**
 * The console as an MCP App: the trace viewer the agent's MCP server (`tracepanel-agent mcp --apps`) gives a chat host
 * that renders MCP Apps (`ui://tracepanel/trace`). The page is the console with no snapshot in it; the host talks to
 * it over postMessage, JSON-RPC as the MCP Apps spec (2026-01-26) has it: `ui/initialize`, then the tool's input and
 * result; the snapshots of the traces the result names come from the server's `ui_trace_snapshot`, a tool only the
 * app sees, through the host's `tools/call`.
 */

const GLOBAL = "__TRACEPANEL_MCP_APP__";

/** The protocol version of MCP Apps this viewer speaks. */
const PROTOCOL = "2026-01-26";

/** Whether this page is the MCP App: the agent's loader says so (`viewer_page`). */
export function readMcpApp(): boolean {
  return (window as unknown as Record<string, unknown>)[GLOBAL] === true;
}

type Json = Record<string, unknown>;

/** What the host says about where the view is: its theme and how it is shown. */
export type HostContext = {
  theme?: "light" | "dark";
  displayMode?: "inline" | "fullscreen" | "pip";
  availableDisplayModes?: string[];
};

/** A tool's result, as `ui/notifications/tool-result` carries it. */
export type ToolResult = {
  content?: { type: string; text?: string }[];
  structuredContent?: Json;
  isError?: boolean;
};

type Pending = { resolve: (value: unknown) => void; reject: (error: Error) => void };

/** The host on the other side of postMessage: requests out, its replies and notifications in. */
export class Host {
  private next = 1;
  private readonly pending = new Map<number, Pending>();
  private readonly handlers = new Map<string, (params: Json) => unknown>();

  constructor() {
    window.addEventListener("message", (event: MessageEvent<unknown>) => {
      if (event.source !== window.parent) return;
      this.receive(event.data);
    });
  }

  /** What to do on the host's notification or request `method`; a request is answered with what it returns. */
  on(method: string, handler: (params: Json) => unknown): void {
    this.handlers.set(method, handler);
  }

  request(method: string, params: Json): Promise<unknown> {
    const id = this.next++;
    return new Promise((resolve, reject) => {
      this.pending.set(id, { resolve, reject });
      this.send({ id, method, params });
    });
  }

  notify(method: string, params: Json = {}): void {
    this.send({ method, params });
  }

  private send(message: Json): void {
    window.parent.postMessage({ jsonrpc: "2.0", ...message }, "*");
  }

  private receive(data: unknown): void {
    if (typeof data !== "object" || data === null || (data as Json)["jsonrpc"] !== "2.0") return;
    const message = data as Json;
    const id = message["id"];
    const method = message["method"];
    if (typeof method !== "string") {
      const waiting = typeof id === "number" ? this.pending.get(id) : undefined;
      if (!waiting) return;
      this.pending.delete(id as number);
      const error = message["error"] as { message?: string } | undefined;
      if (error) waiting.reject(new Error(error.message ?? "the host refused"));
      else waiting.resolve(message["result"]);
      return;
    }
    const handler = this.handlers.get(method);
    const params = (message["params"] as Json | undefined) ?? {};
    if (id === undefined) {
      handler?.(params);
      return;
    }
    // A request: ping and teardown answered whatever is registered.
    Promise.resolve(handler ? handler(params) : {}).then(
      (result) => this.send({ id, result: result ?? {} }),
      (error: unknown) => this.send({ id, error: { code: -32603, message: String(error) } }),
    );
  }

  /** The handshake: the host's context. */
  async initialize(): Promise<HostContext> {
    const result = (await this.request("ui/initialize", {
      protocolVersion: PROTOCOL,
      appInfo: { name: "tracepanel", version: "1" },
      appCapabilities: { availableDisplayModes: ["inline", "fullscreen"] },
    })) as { hostContext?: HostContext } | undefined;
    this.notify("ui/notifications/initialized");
    return result?.hostContext ?? {};
  }

  /** Has the host open `url` (a sandboxed view can't). */
  openLink(url: string): void {
    this.request("ui/open-link", { url }).catch(() => undefined);
  }

  async displayMode(mode: "inline" | "fullscreen"): Promise<string | undefined> {
    const result = (await this.request("ui/request-display-mode", { mode })) as { mode?: string } | undefined;
    return result?.mode;
  }

  sizeChanged(height: number): void {
    this.notify("ui/notifications/size-changed", { width: document.documentElement.clientWidth, height });
  }

  /** A trace's snapshot, its parts asked one after another; and its console link, when an agent serves one. */
  async snapshot(id: string): Promise<{ snapshot: Snapshot; console: string | null }> {
    let data = "";
    let console: string | null = null;
    for (let part = 0, parts = 1; part < parts; part++) {
      const result = (await this.request("tools/call", {
        name: "ui_trace_snapshot",
        arguments: { id, part },
      })) as ToolResult;
      const got = result.structuredContent;
      if (result.isError || !got) throw new Error(result.content?.[0]?.text ?? `trace ${id} can't be read`);
      data += String(got["data"] ?? "");
      parts = Number(got["parts"] ?? 1);
      console = typeof got["console"] === "string" ? got["console"] : null;
    }
    return { snapshot: JSON.parse(data) as Snapshot, console };
  }
}

/** The traces a tool's result names: `get_trace`'s `id`, `compare_traces`' and `report`'s `before` and `after`. */
export type Shown = { after: string; before?: string | undefined };

function idOf(value: unknown): string | undefined {
  if (typeof value === "string" && value) return value;
  if (typeof value === "object" && value !== null) {
    const id = (value as Json)["id"];
    if (typeof id === "string" && id) return id;
  }
  return undefined;
}

/** The traces in a tool's result, else in its arguments. */
export function shownBy(result: ToolResult | null, args: Json | null): Shown | null {
  for (const from of [result?.structuredContent, args]) {
    if (!from) continue;
    const after = idOf(from["after"]);
    if (after) return { after, before: idOf(from["before"]) };
    const id = idOf(from["id"]);
    if (id) return { after: id };
  }
  return null;
}
