import { type RowCounts, withChain } from "./lib/chainCounts";
import type {
  AgentSession,
  AgentSessionDetail,
  App,
  AwsCall,
  AwsOperation,
  CallRow,
  CallsSummary,
  Capabilities,
  Chain,
  Counts,
  EndpointDetail,
  EndpointRow,
  ExplainPlan,
  GraphqlDetail,
  GraphqlRow,
  IssueDetail,
  IssueRow,
  JobRow,
  KnownValues,
  LiveTasks,
  LogBucket,
  LogRow,
  MailRow,
  Page,
  PageRow,
  Related,
  RpcRow,
  SearchSpec,
  ServiceMap,
  TaskRow,
  Trace,
  TraceGroup,
  TraceSummary,
  TracesOverview,
  User,
  WebsocketRow,
} from "./types";

// biome-ignore-start lint/style/useNamingConvention: wire format.
const EMPTY_OVERVIEW: TracesOverview = {
  summary: null,
  series: [],
  histogram: [],
  slow_threshold: 1_000_000,
  slow_rule: null,
  kinds: [],
  slowest: [],
  failing: [],
};
// biome-ignore-end lint/style/useNamingConvention: wire format.

/** Traces by id, and the task runs each led to. */
export interface TracesWithRuns {
  traces: TraceSummary[];
  runs: Record<string, TraceSummary[]>;
  /** What each one's whole chain adds up to; none from an agent too old to say. */
  counts?: Record<string, RowCounts> | undefined;
}

/** A search query the API rejected (unknown filter, bad value): `message` is meant for the user. */
export class SearchError extends Error {}

/**
 * Where the UI gets its data: an app's /__tracepanel__/api/ or the agent itself.
 * Components never fetch; apps pass data from a source down as props.
 */
export interface DataSource {
  listTraces(query?: { ids?: readonly string[]; limit?: number }): Promise<TraceSummary[]>;
  /**
   * These traces, and the task runs each led to, by its id (those it enqueued, and theirs): the panel's list nests
   * them under their request. Optional: without it the list has no runs.
   */
  listTracesWithRuns?: (ids: readonly string[]) => Promise<TracesWithRuns>;
  searchTraces(q: string, before?: number | null): Promise<Page<TraceSummary>>;
  getTrace(id: string): Promise<Trace | null>;
  searchLogs(q: string, before?: number | null): Promise<Page<LogRow>>;
  /** How many records the search finds over time, by level; a source without it shows no chart. */
  logSeries?(q: string): Promise<LogBucket[]>;
  searchMails(q: string, before?: number | null): Promise<Page<MailRow>>;
  /** One system's calls (`sql`, `redis`, `http`, `mongodb`, `neo4j`…) by what they repeat, heaviest first. */
  listCalls(system: string, q: string): Promise<CallRow[]>;
  /** The same calls at a glance, over all of them: how many, their time, how many failed. */
  callsSummary(system: string, q: string): Promise<CallsSummary | null>;
  listEndpoints(q: string): Promise<EndpointRow[]>;
  listTasks(q: string): Promise<TaskRow[]>;
  /** The tasks in flight (queued, running, waiting to be retried) and the workers; with `service`, that app's. */
  liveTasks(service?: string): Promise<LiveTasks>;
  listWebsockets(q: string): Promise<WebsocketRow[]>;
  listGraphql(q: string): Promise<GraphqlRow[]>;
  /** With `service`, only that app's calls. */
  getGraphqlOperation(operation: string, service?: string): Promise<GraphqlDetail | null>;
  listJobs(q: string): Promise<JobRow[]>;
  /** RPC calls served (gRPC and others), by method. */
  listRpcs(q: string): Promise<RpcRow[]>;
  /** Pages viewed in a browser, by path. */
  listPages(q: string): Promise<PageRow[]>;
  /** Any group of traces named by a search: what a group page shows. */
  summarizeTraces(q: string): Promise<TraceGroup | null>;
  /** Calls to AWS's APIs by service and operation. */
  listAws(q: string): Promise<AwsOperation[]>;
  /** The latest calls to AWS of a search: one operation's (`aws:S3 op:GetObject`). */
  listAwsCalls(q: string): Promise<AwsCall[]>;
  /** Databases, caches, mail, brokers and APIs the project talks to, and who calls them. */
  listServices(q: string): Promise<ServiceMap>;
  /** The trace that enqueued this one, and the traces it enqueued (Celery). */
  related(traceId: string): Promise<Related>;
  /**
   * The trace and every trace down the chain of its calls, each on its clock: what the trace's tabs list and add up.
   * Optional: without it the chain is the trace and the calls' traces its links bring whole.
   */
  chain?: (traceId: string) => Promise<Chain>;
  /** With `service`, only that app's calls: two apps can serve the same route. */
  getEndpoint(method: string, route: string, service?: string): Promise<EndpointDetail | null>;
  /** `group`: "endpoint" groups requests by method + route (the HTTP page), "operation" by trace name. */
  tracesOverview(q: string, group?: "operation" | "endpoint"): Promise<TracesOverview>;
  /** With `service`, only the values that app's pages can find. */
  knownValues(service?: string): Promise<KnownValues>;
  /** The sidebar's numbers; with `service`, only that app's (service.name). */
  counts(service?: string): Promise<Counts>;
  /** The user of this browser session; null when anonymous. Development only. */
  /** null when anonymous; rejects where switching users isn't offered (FastAPI, Django without auth). */
  currentUser(): Promise<User | null>;
  searchUsers(q: string): Promise<User[]>;
  /** Log this browser session in as another user (or out with null). */
  switchUser(id: string | null): Promise<User | null>;
  /**
   * What the backend adds to the store: EXPLAIN where the app serving the console runs it. With `service`, what the
   * connected apps of that service say they do (none connected: nothing).
   */
  capabilities(service?: string): Promise<Capabilities>;
  /** What an app said about itself (its settings and versions); null where the agent doesn't serve it. Optional. */
  app?: (service: string) => Promise<App | null>;
  explain(traceId: string, spanId: string, analyze: boolean): Promise<ExplainPlan>;
  listIssues(q?: string): Promise<IssueRow[]>;
  /** One issue; with `q` (since:, until:), its series and requests within that period. */
  getIssue(fingerprint: string, q?: string): Promise<IssueDetail | null>;
  searchSpec(): Promise<SearchSpec>;
  /** The AI coding agents' sessions, the latest active first. Optional: a source without them has no Agent page. */
  listAgentSessions?: () => Promise<AgentSession[]>;
  /** One session with its calls, oldest first; null when there is none. */
  getAgentSession?: (id: string) => Promise<AgentSessionDetail | null>;
  /** Where a file a session's report wrote opens (`reports/<folder>/<file>`). */
  agentFileUrl?: (path: string) => string;
  /** Delete everything stored; resolves to how many traces. Optional: a source may not offer it. */
  clearStore?: () => Promise<number>;
  /**
   * A trace shared as one HTML file, made by the agent: with `values`, what otherwise stays local and `plans`, the
   * query plans fetched for it (by `<trace id>/<span id>`). Null when the trace is gone. Optional too.
   */
  snapshotFile?: (traceId: string, values: boolean, plans?: Record<string, ExplainPlan>) => Promise<Blob | null>;
}

async function getJson<T>(url: URL): Promise<T | null> {
  const response = await fetch(url, { headers: { accept: "application/json" } });
  if (response.status === 404 || response.status === 204) return null;
  if (response.status === 400) {
    const body = (await response.json()) as { error?: string };
    throw new SearchError(body.error ?? "Invalid search");
  }
  if (!response.ok) throw new Error(await failure(response, url));
  return (await response.json()) as T;
}

/** Why a call failed, as the answer says it (an SDK's proxy with no console: its 503's `error`), else its status. */
async function failure(response: Response, url: URL): Promise<string> {
  const body = (await response.json().catch(() => null)) as { error?: unknown } | null;
  return typeof body?.error === "string" ? body.error : `tracepanel API ${url.pathname}: HTTP ${response.status}`;
}

/** A backend that adds nothing to the store: no EXPLAIN, no users, nothing in flight. */
export const NO_CAPABILITIES: Capabilities = {
  explain: false,
  users: false,
  profile: false,
  // biome-ignore lint/style/useNamingConvention: wire format.
  profile_memory: false,
  // biome-ignore lint/style/useNamingConvention: wire format.
  profile_all: false,
  // biome-ignore lint/style/useNamingConvention: wire format.
  profile_memory_all: false,
  request: false,
  // biome-ignore lint/style/useNamingConvention: wire format.
  live_tasks: false,
};

/** An empty store, with nothing in flight: what a source answers that has nothing to count. */
export const NO_COUNTS: Counts = {
  issues: 0,
  errors: 0,
  sections: { http: 0, graphql: 0, tasks: 0, websockets: 0, jobs: 0, rpc: 0, pages: 0, mails: 0, aws: 0, systems: [] },
  // biome-ignore lint/style/useNamingConvention: wire format.
  live_tasks: false,
};

/** No values known yet: no filter offers any. */
export const NO_KNOWN: KnownValues = {
  route: [],
  logger: [],
  db: [],
  targets: {},
  ops: {},
  task: [],
  // biome-ignore lint/style/useNamingConvention: wire format.
  task_system: [],
  queue: [],
  job: [],
  rpc: [],
  page: [],
  in: [],
  // biome-ignore lint/style/useNamingConvention: wire format.
  log_route: [],
  apps: {},
  slow: {},
  span: [],
  extra: [],
};

/** Nothing in flight: what a source without task events answers. */
export const NO_LIVE_TASKS: LiveTasks = { now: 0, tasks: [], workers: [] };

/** No linked traces: what a trace page shows when the API has nothing (or is unreachable). */
const NO_RELATED: Related = {
  // biome-ignore lint/style/useNamingConvention: wire format.
  enqueued_by: null,
  enqueued: [],
  connection: null,
  // biome-ignore lint/style/useNamingConvention: wire format.
  connection_events: [],
  // biome-ignore lint/style/useNamingConvention: wire format.
  sent_by: null,
  delivered: [],
  // biome-ignore lint/style/useNamingConvention: wire format.
  called_by: null,
  calls: [],
  via: {},
};

/** Source for the shared JSON API contract under `base` (for example "/__tracepanel__/api/"). */
export function httpSource(base: string | URL): DataSource {
  const root = new URL(base, location.href);
  const url = (path: string, params: Record<string, string | number | null | undefined> = {}): URL => {
    const result = new URL(path, root);
    for (const [key, value] of Object.entries(params)) {
      if (value !== undefined && value !== null && value !== "") result.searchParams.set(key, String(value));
    }
    return result;
  };
  return {
    async listTraces(query = {}) {
      const params = { ids: query.ids?.length ? query.ids.join(",") : undefined, limit: query.limit };
      return (await getJson<{ traces: TraceSummary[] }>(url("traces", params)))?.traces ?? [];
    },
    async listTracesWithRuns(ids) {
      const params = { ids: ids.join(","), limit: ids.length, runs: 1, counts: 1 };
      const body = (await getJson<Partial<TracesWithRuns>>(url("traces", params))) ?? {};
      return { traces: body.traces ?? [], runs: body.runs ?? {}, counts: body.counts };
    },
    async searchTraces(q, before) {
      // With each row's chain numbers: a view's queries and issues are those of the calls under it, as the panel says.
      const body = await getJson<{
        traces: TraceSummary[];
        next: number | null;
        counts?: Record<string, RowCounts>;
      }>(url("traces", { q, before, counts: 1 }));
      const items = (body?.traces ?? []).map((trace) => withChain(trace, body?.counts?.[trace.id]));
      return { items, next: body?.next ?? null };
    },
    getTrace(id) {
      // A trace not stored yet (on its way) is no error: the browser logs none for its 204.
      return getJson<Trace>(url(`traces/${encodeURIComponent(id)}`, { missing: "no-content" }));
    },
    async searchLogs(q, before) {
      const body = await getJson<{ logs: LogRow[]; next: number | null }>(url("logs", { q, before }));
      return { items: body?.logs ?? [], next: body?.next ?? null };
    },
    async logSeries(q) {
      const body = await getJson<{ series: LogBucket[] }>(url("logs/series", { q }));
      return body?.series ?? [];
    },
    async searchMails(q, before) {
      const body = await getJson<{ mails: MailRow[]; next: number | null }>(url("mails", { q, before }));
      return { items: body?.mails ?? [], next: body?.next ?? null };
    },
    async listCalls(system, q) {
      return (await getJson<{ calls: CallRow[] }>(url("calls", { system, q })))?.calls ?? [];
    },
    async callsSummary(system, q) {
      return (await getJson<CallsSummary>(url("calls/summary", { system, q }))) ?? null;
    },
    async listEndpoints(q) {
      return (await getJson<{ endpoints: EndpointRow[] }>(url("endpoints", { q })))?.endpoints ?? [];
    },
    async tracesOverview(q = "", group = "operation") {
      return (await getJson<TracesOverview>(url("traces/overview", { q, group }))) ?? EMPTY_OVERVIEW;
    },
    async capabilities(service) {
      return (await getJson<Capabilities>(url("capabilities", { service }))) ?? NO_CAPABILITIES;
    },
    // An agent from before answers 404: the same as an app that said nothing.
    app(service) {
      return getJson<App>(url("app", { service }));
    },
    async explain(trace, span, analyze) {
      const response = await fetch(url("explain", { trace, span, analyze: analyze ? 1 : null }));
      const body: unknown = await response.json();
      if (!response.ok) {
        const message = (body as { error?: string } | null)?.error;
        throw new Error(message ?? `tracepanel API explain: HTTP ${response.status}`);
      }
      return body as ExplainPlan;
    },
    async currentUser() {
      const found = await getJson<{ user: User | null }>(url("users/me"));
      // No users/me at all: this backend can't switch users, so the widget shows no button for it.
      if (found === null) throw new Error("user switching is not available");
      return found.user;
    },
    async searchUsers(q) {
      return (await getJson<{ users: User[] }>(url("users", { q })))?.users ?? [];
    },
    async switchUser(id) {
      const response = await fetch(url("users/switch"), {
        method: "POST",
        // The header proves the request comes from tracepanel's own page, not another site.
        headers: { "content-type": "application/json", "x-tracepanel": "1" },
        // biome-ignore lint/style/useNamingConvention: wire format.
        body: JSON.stringify({ user_id: id }),
      });
      const body = (await response.json()) as { user?: User | null; error?: string };
      if (!response.ok) throw new Error(body.error ?? `HTTP ${response.status}`);
      return body.user ?? null;
    },
    async clearStore() {
      // A DELETE: another site can't send one without a CORS preflight, which the console never allows.
      const response = await fetch(url("store"), { method: "DELETE", headers: { accept: "application/json" } });
      if (!response.ok) throw new Error(`tracepanel API /store: HTTP ${response.status}`);
      return ((await response.json()) as { deleted: number }).deleted;
    },
    async counts(service) {
      return (await getJson<Counts>(url("counts", { service }))) ?? NO_COUNTS;
    },
    async knownValues(service) {
      return (await getJson<KnownValues>(url("values", { service }))) ?? NO_KNOWN;
    },
    async listTasks(q = "") {
      return (await getJson<{ tasks: TaskRow[] }>(url("tasks", { q })))?.tasks ?? [];
    },
    async liveTasks(service) {
      return (await getJson<LiveTasks>(url("tasks/live", { service }))) ?? NO_LIVE_TASKS;
    },
    getGraphqlOperation(operation, service) {
      return getJson<GraphqlDetail>(url("graphql/detail", { operation, service }));
    },
    async listJobs(q = "") {
      return (await getJson<{ jobs: JobRow[] }>(url("jobs", { q })))?.jobs ?? [];
    },
    async listRpcs(q = "") {
      return (await getJson<{ rpc: RpcRow[] }>(url("rpc", { q })))?.rpc ?? [];
    },
    async listPages(q = "") {
      return (await getJson<{ pages: PageRow[] }>(url("pages", { q })))?.pages ?? [];
    },
    summarizeTraces(q) {
      return getJson<TraceGroup>(url("traces/summary", { q }));
    },
    async listGraphql(q = "") {
      return (await getJson<{ graphql: GraphqlRow[] }>(url("graphql", { q })))?.graphql ?? [];
    },
    async listWebsockets(q = "") {
      return (await getJson<{ websockets: WebsocketRow[] }>(url("websockets", { q })))?.websockets ?? [];
    },
    async listAws(q = "") {
      return (await getJson<{ operations: AwsOperation[] }>(url("aws", { q })))?.operations ?? [];
    },
    async listAwsCalls(q = "") {
      return (await getJson<{ calls: AwsCall[] }>(url("aws/calls", { q, limit: "20" })))?.calls ?? [];
    },
    async listServices(q = "") {
      return (await getJson<ServiceMap>(url("services", { q }))) ?? { apps: [], links: [], services: [], edges: [] };
    },
    async related(traceId) {
      return (await getJson<Related>(url(`traces/${traceId}/related`))) ?? NO_RELATED;
    },
    async listAgentSessions() {
      return (await getJson<{ sessions: AgentSession[] }>(url("agent/sessions")))?.sessions ?? [];
    },
    getAgentSession(id) {
      return getJson<AgentSessionDetail>(url(`agent/sessions/${encodeURIComponent(id)}`));
    },
    agentFileUrl(path) {
      return url(`agent/files/${path.split("/").map(encodeURIComponent).join("/")}`).href;
    },
    async chain(traceId) {
      return (await getJson<Chain>(url(`traces/${traceId}/chain`))) ?? { traces: [], issues: [], capped: false };
    },
    getEndpoint(method, route, service) {
      return getJson<EndpointDetail>(url("endpoints/detail", { method, route, service }));
    },
    getIssue(fingerprint, q = "") {
      return getJson<IssueDetail>(url("issues/detail", { fingerprint, q }));
    },
    async listIssues(q = "") {
      return (await getJson<{ issues: IssueRow[] }>(url("issues", { q })))?.issues ?? [];
    },
    async searchSpec() {
      return (await getJson<SearchSpec>(url("search"))) ?? ({} as SearchSpec);
    },
  };
}
