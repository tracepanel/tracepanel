import { duration, Empty, Hint, type Snapshot, type Trace } from "@tracepanel/ui";
import { ExternalLink, Maximize2, Minimize2 } from "lucide-react";
import { useEffect, useMemo, useState } from "react";
import { Host, type HostContext, type Shown, shownBy, type ToolResult } from "./mcpApp";
import { follow } from "./routes";
import { SnapshotApp } from "./SnapshotApp";

/** How tall the viewer is in the chat, unless the host gives less. */
const INLINE_HEIGHT = 640;

type Side = "before" | "after";
type Loaded = { snapshot: Snapshot; console: string | null };

/** The theme the host says, else the OS's. */
function applyHostTheme(context: HostContext): void {
  const dark = context.theme ? context.theme === "dark" : window.matchMedia("(prefers-color-scheme: dark)").matches;
  document.documentElement.dataset["theme"] = dark ? "dark" : "light";
}

/** The viewer's height in the chat: the host's fixed one, else ours up to its most. */
function inlineHeight(context: HostContext & { containerDimensions?: { height?: number; maxHeight?: number } }) {
  const box = context.containerDimensions;
  if (box?.height) return box.height;
  return Math.min(INLINE_HEIGHT, box?.maxHeight ?? INLINE_HEIGHT);
}

/**
 * Links in a sandboxed view: the console's own (`#/t/…`) move within the page, whose base address is the host's in
 * an `about:srcdoc` frame; the rest the host opens.
 */
function useLinks(host: Host): void {
  useEffect(() => {
    const onClick = (event: MouseEvent) => {
      const link = (event.target as Element | null)?.closest?.("a[href]");
      const href = link?.getAttribute("href");
      if (!href || event.defaultPrevented) return;
      if (href.startsWith("#")) {
        event.preventDefault();
        follow(href);
      } else if (/^https?:/.test(href)) {
        event.preventDefault();
        host.openLink(href);
      }
    };
    document.addEventListener("click", onClick);
    return () => document.removeEventListener("click", onClick);
  }, [host]);
}

/** A trace in one line, as the snapshot's bar names it. */
function line(trace: Trace | undefined): string {
  if (!trace) return "";
  const status = trace.attrs["http.status_code"] ?? trace.status;
  const issues = trace.issues.length;
  return `${trace.name} · ${String(status)} · ${duration(trace.duration)} · ${issues} ${issues === 1 ? "issue" : "issues"}`;
}

/** Before and after a change, each a pill that shows its trace. */
function Sides({
  loaded,
  side,
  pick,
}: {
  loaded: Partial<Record<Side, Loaded>>;
  side: Side;
  pick: (side: Side) => void;
}) {
  return (
    <div className="flex shrink-0 flex-wrap items-center gap-2 border-b px-6 py-2 text-sm max-[720px]:px-4">
      {(["before", "after"] as const).map((each) => {
        const snapshot = loaded[each]?.snapshot;
        return (
          <button
            key={each}
            type="button"
            className="tp-map-filter max-w-full"
            aria-pressed={side === each}
            onClick={() => pick(each)}
          >
            <span className="font-semibold">{each === "before" ? "Before" : "After"}</span>
            <span className="truncate font-mono">
              {snapshot ? line(snapshot.traces[snapshot.root] as Trace) : "loading…"}
            </span>
          </button>
        );
      })}
    </div>
  );
}

/** Open in the console (the host opens it), full screen and back, when the host can. */
function Actions({
  host,
  console,
  context,
  setContext,
}: {
  host: Host;
  console: string | null;
  context: HostContext;
  setContext: (context: HostContext) => void;
}) {
  const full = context.displayMode === "fullscreen";
  const canFull = context.availableDisplayModes?.includes("fullscreen") ?? false;
  const Icon = full ? Minimize2 : Maximize2;
  return (
    <span className="flex items-center gap-1">
      {console ? (
        <Hint title="Open in the console" detail="The agent's console, in the browser.">
          <button
            type="button"
            className="icon-button"
            aria-label="Open in the console"
            onClick={() => host.openLink(console)}
          >
            <ExternalLink className="size-4" />
          </button>
        </Hint>
      ) : null}
      {canFull ? (
        <Hint title={full ? "Back into the chat" : "Full screen"}>
          <button
            type="button"
            className="icon-button"
            aria-label={full ? "Back into the chat" : "Full screen"}
            onClick={async () => {
              const mode = await host.displayMode(full ? "inline" : "fullscreen").catch(() => undefined);
              if (mode === "inline" || mode === "fullscreen") setContext({ ...context, displayMode: mode });
            }}
          >
            <Icon className="size-4" />
          </button>
        </Hint>
      ) : null}
    </span>
  );
}

/**
 * The console as an MCP App, in a chat: the trace a tool's result names (`get_trace`), or the two it compares
 * (`compare_traces`, `report`) with before and after over it, as a snapshot file shows them. The snapshots come from
 * the MCP server through the host.
 */
export function McpViewer() {
  const host = useMemo(() => new Host(), []);
  const [context, setContext] = useState<HostContext>({});
  const [shown, setShown] = useState<Shown | null>(null);
  const [loaded, setLoaded] = useState<Partial<Record<Side, Loaded>>>({});
  const [side, setSide] = useState<Side>("after");
  const [failed, setFailed] = useState<string | null>(null);
  useLinks(host);

  useEffect(() => {
    let args: Record<string, unknown> | null = null;
    host.on("ui/notifications/tool-input", (params) => {
      args = (params["arguments"] as Record<string, unknown> | undefined) ?? null;
    });
    host.on("ui/notifications/tool-result", (params) => {
      const result = params as ToolResult;
      if (result.isError) {
        setFailed(result.content?.[0]?.text ?? "The tool failed.");
        return;
      }
      const traces = shownBy(result, args);
      if (traces) setShown(traces);
      else setFailed("The tool's result names no trace.");
    });
    host.on("ui/notifications/tool-cancelled", () => setFailed("The tool was cancelled."));
    host.on("ui/notifications/host-context-changed", (params) => setContext((now) => ({ ...now, ...params })));
    host.on("ui/resource-teardown", () => ({}));
    host.on("ping", () => ({}));
    host.initialize().then(setContext, (error: unknown) => setFailed(String(error)));
  }, [host]);

  useEffect(() => applyHostTheme(context), [context]);

  useEffect(() => {
    if (context.displayMode !== "fullscreen") host.sizeChanged(inlineHeight(context));
  }, [host, context]);

  useEffect(() => {
    if (!shown) return;
    const sides: [Side, string | undefined][] = [
      ["after", shown.after],
      ["before", shown.before],
    ];
    for (const [each, id] of sides) {
      if (!id) continue;
      host.snapshot(id).then(
        (got) => setLoaded((now) => ({ ...now, [each]: got })),
        (error: unknown) => setFailed(error instanceof Error ? error.message : String(error)),
      );
    }
  }, [host, shown]);

  const pick = (next: Side) => {
    setSide(next);
    // The new side opens on its own trace.
    follow("#/");
  };

  const current = loaded[side];
  if (failed) return <Empty title="The trace can't be shown">{failed}</Empty>;
  if (!current) return <Empty title="Loading the trace…">Tracepanel asks the MCP server for it.</Empty>;
  return (
    <SnapshotApp
      key={side}
      snapshot={current.snapshot}
      above={shown?.before ? <Sides loaded={loaded} side={side} pick={pick} /> : null}
      actions={<Actions host={host} console={current.console} context={context} setContext={setContext} />}
    />
  );
}
