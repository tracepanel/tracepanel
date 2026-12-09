import type { components } from "./api.gen";
import { shifted } from "./lib/scope";
import { type DataSource, NO_CAPABILITIES, NO_COUNTS, NO_KNOWN, NO_LIVE_TASKS } from "./source";
import type { Chain, ChainTrace, ExplainPlan, Related, RemoteCall, Trace } from "./types";

/**
 * A snapshot: a trace and what is linked to it, as the agent's `GET /snapshot/{id}` returns it, plus the query plans
 * the console fetched for it (EXPLAIN runs in the app, which the file can't reach). The agent writes it into one HTML
 * file with the console (`POST /snapshot/{id}`), and that file opens anywhere, with no agent and no network.
 */
export type Snapshot = components["schemas"]["Snapshot"] & {
  /** Plans by `<trace id>/<span id>`. */
  plans?: Record<string, ExplainPlan>;
};

const GLOBAL = "__TRACEPANEL_SNAPSHOT__";

/** The snapshot this page was opened from, if it is a snapshot file. */
export function readSnapshot(): Snapshot | null {
  const found: unknown = (window as unknown as Record<string, unknown>)[GLOBAL];
  return typeof found === "object" && found !== null ? (found as Snapshot) : null;
}

/** The source, able to share traces too: the agent's `snapshot/{id}` under the same API root makes the file. */
export function withSnapshots(source: DataSource, api: URL): DataSource {
  return {
    ...source,
    async snapshotFile(traceId, values, plans) {
      const url = new URL(`snapshot/${encodeURIComponent(traceId)}`, api);
      const response = await fetch(url, {
        method: "POST",
        headers: { accept: "text/html", "content-type": "application/json" },
        body: JSON.stringify(values ? { values, plans } : { values }),
      });
      if (response.status === 404) return null;
      if (!response.ok) throw new Error(`tracepanel API ${url.pathname}: HTTP ${response.status}`);
      return new Blob([await response.arrayBuffer()], { type: "text/html" });
    },
  };
}

const NOTHING_LINKED: Related = {
  // biome-ignore-start lint/style/useNamingConvention: wire format.
  enqueued_by: null,
  enqueued: [],
  connection: null,
  connection_events: [],
  sent_by: null,
  delivered: [],
  called_by: null,
  calls: [],
  via: {},
  // biome-ignore-end lint/style/useNamingConvention: wire format.
};

const none = async () => [];
const nothing = async () => null;
const noPage = async () => ({ items: [], next: null });
const noUsers = () => Promise.reject(new Error("a snapshot has no users"));

/** What a snapshot doesn't hold: no store to search, no app to ask. */
const EMPTY: Omit<DataSource, "getTrace" | "related" | "explain"> = {
  listTraces: none,
  searchTraces: noPage,
  searchLogs: noPage,
  searchMails: noPage,
  listCalls: none,
  callsSummary: nothing,
  listEndpoints: none,
  listTasks: none,
  liveTasks: async () => NO_LIVE_TASKS,
  listWebsockets: none,
  listGraphql: none,
  getGraphqlOperation: nothing,
  listJobs: none,
  listRpcs: none,
  listAws: none,
  listAwsCalls: none,
  listPages: none,
  summarizeTraces: nothing,
  listServices: async () => ({ apps: [], links: [], services: [], edges: [] }),
  getEndpoint: nothing,
  tracesOverview: async () => ({
    summary: null,
    series: [],
    histogram: [],
    // biome-ignore lint/style/useNamingConvention: wire format.
    slow_threshold: 1_000_000,
    // biome-ignore lint/style/useNamingConvention: wire format.
    slow_rule: null,
    kinds: [],
    slowest: [],
    failing: [],
  }),
  knownValues: async () => NO_KNOWN,
  // A snapshot is a file: nothing behind it runs EXPLAIN.
  capabilities: async () => NO_CAPABILITIES,
  counts: async () => NO_COUNTS,
  currentUser: noUsers,
  searchUsers: none,
  switchUser: noUsers,
  listIssues: none,
  getIssue: nothing,
  searchSpec: async () => ({}) as Awaited<ReturnType<DataSource["searchSpec"]>>,
};

/** How many of a trace's calls the agent's links bring whole (`call_traces`). */
const CALL_TRACES = 50;

/** A trace's links as the agent answers them: with the whole traces of its calls the snapshot holds. */
function linksOf(snapshot: Snapshot, id: string): Related {
  const related = (snapshot.related[id] as Related | undefined) ?? NOTHING_LINKED;
  const calls = [
    ...related.calls.slice(0, CALL_TRACES).map((call) => call.id),
    ...remoteIds(related.remote_calls ?? []),
  ];
  const whole = Object.fromEntries(
    calls.flatMap((call) => (snapshot.traces[call] ? [[call, snapshot.traces[call]]] : [])),
  );
  // biome-ignore lint/style/useNamingConvention: wire format.
  return Object.keys(whole).length > 0 ? { ...related, call_traces: whole } : related;
}

/** Other projects' traces for the calls, and those their own calls reached in turn. */
function remoteIds(calls: readonly RemoteCall[]): string[] {
  return calls.flatMap((call) => [call.trace.id, ...remoteIds(call.remote_calls ?? [])]);
}

const NO_CHAIN: Chain = { traces: [], issues: [], capped: false };

/**
 * The chain of one of the snapshot's traces, as the agent's `traces/{id}/chain` answers it: the part of the shared
 * trace's chain under it, on its clock. None for a trace outside it, and in a snapshot of an older agent.
 */
function chainOf(snapshot: Snapshot, id: string): Chain {
  const top = snapshot.chain?.traces.find((each) => each.id === id);
  if (!(snapshot.chain && top)) return NO_CHAIN;
  // The chain lists a trace after the one above it.
  const under = new Set([id]);
  const traces = snapshot.chain.traces.flatMap((each): ChainTrace[] => {
    const first = each.id === id;
    if (!(first || (each.parent !== null && under.has(each.parent)))) return [];
    under.add(each.id);
    const doc = snapshot.traces[each.id] as Trace | undefined;
    const shift = each.shift - top.shift;
    return [
      {
        ...each,
        parent: first ? null : each.parent,
        via: first ? null : each.via,
        level: each.level - top.level,
        shift,
        // The schema's trace document is the console's Trace.
        ...(doc ? { trace: shifted(doc, shift) as unknown as NonNullable<ChainTrace["trace"]> } : {}),
      },
    ];
  });
  const issues = snapshot.chain.issues.filter((issue) => under.has(issue.trace_id));
  return { traces, issues, capped: snapshot.chain.capped };
}

/** A source that reads a snapshot: its traces, their links, their chain and the plans it carries. */
export function snapshotSource(snapshot: Snapshot): DataSource {
  return {
    ...EMPTY,
    // The plans it carries are its EXPLAIN: with them, its queries offer theirs.
    capabilities: async () =>
      Object.keys(snapshot.plans ?? {}).length > 0 ? { ...NO_CAPABILITIES, explain: true } : NO_CAPABILITIES,
    getTrace: async (id) => (snapshot.traces[id] as Trace | undefined) ?? null,
    related: async (id) => linksOf(snapshot, id),
    chain: async (id) => chainOf(snapshot, id),
    async explain(trace, span, analyze) {
      const plan = analyze ? undefined : snapshot.plans?.[`${trace}/${span}`];
      if (!plan) throw new Error("This snapshot has no plan for this query: EXPLAIN runs in the app.");
      return plan;
    },
  };
}
