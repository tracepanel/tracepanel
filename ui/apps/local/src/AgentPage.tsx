import {
  type AgentCall,
  AgentNote,
  type AgentSession,
  type AgentSessionDetail,
  ago,
  type DataColumn,
  type DataSource,
  DataTable,
  dayTime,
  duration,
  Empty,
  HiddenColumns,
  type TraceSummary,
} from "@tracepanel/ui";
import { cn } from "@tracepanel/ui/lib/utils";
import { CheckIcon, FileTextIcon, InfoIcon, SearchXIcon, XIcon } from "lucide-react";
import { type ReactNode, useCallback } from "react";
import { useLatch, useSearch } from "./data";
import { EmptyPage, PageShell } from "./EmptyPage";
import { usePaintWhen } from "./firstPaint";
import { useMedia } from "./hooks";
import { RefreshControl } from "./refresh";
import { href, traceHref } from "./routes";
import { pageMeta } from "./sections";
import { EndpointName, TracesTable } from "./tables";
import { CrumbBar, Loading, Mono, PageHeader, Tr } from "./ui";

/* The Agent page: what AI coding agents did through the MCP server, for the developer to see. Its sessions, then one
   session as a timeline read top to bottom: each tool call a step, with its verdict, the traces it made or read (as
   every list shows a trace), before and after with their numbers, a report with its files, the notes it left. */

const NO_SESSIONS: AgentSession[] = [];

/** A session's client as people name it: its name and version, or that it said none. */
function clientName(session: Pick<AgentSession, "client" | "client_version">): string {
  if (!session.client) return "Unknown client";
  return session.client_version ? `${session.client} ${session.client_version}` : session.client;
}

/** `PASS` in lime, `FAIL` in coral, a refused call in amber: the status pills every list has. */
function Verdict({ call }: { call: Pick<AgentCall, "ok" | "verdict"> }) {
  if (!call.ok) {
    return (
      <span className="tp-status" data-tone="warn" title="The tool refused: a bad search, no such trace…">
        refused
      </span>
    );
  }
  if (!call.verdict) return null;
  return (
    <span className="tp-status" data-tone={call.verdict === "PASS" ? "ok" : "error"}>
      {call.verdict}
    </span>
  );
}

/** A count that says something only when there is one, in its tone; a dash otherwise. */
function Count({ value, tone }: { value: number; tone?: "ok" | "error" | undefined }) {
  if (!value) return <span className="text-muted-foreground">–</span>;
  return (
    <span className={cn(tone === "ok" && "text-ok", tone === "error" && "font-semibold text-error")}>{value}</span>
  );
}

const SESSION_COLUMNS: DataColumn<AgentSession>[] = [
  {
    id: "client",
    label: "Session",
    required: true,
    cell: (session) => (
      <span className="flex min-w-0 items-baseline gap-2">
        <span className="truncate font-medium">{clientName(session)}</span>
        <span className="shrink-0 text-sm text-muted-foreground">{session.transport}</span>
      </span>
    ),
  },
  { id: "project", label: "Project", width: 12, drop: 3, cell: (session) => <Mono>{session.project}</Mono> },
  { id: "calls", label: "Calls", width: 5.5, num: true, cell: (session) => session.counts.calls },
  {
    id: "requests",
    label: "Requests",
    width: 6.5,
    num: true,
    drop: 2,
    cell: (session) => <Count value={session.counts.requests} />,
  },
  {
    id: "passed",
    label: "Passed",
    width: 6,
    num: true,
    cell: (session) => <Count value={session.counts.checks_passed} tone="ok" />,
  },
  {
    id: "failed",
    label: "Failed",
    width: 6,
    num: true,
    cell: (session) => <Count value={session.counts.checks_failed} tone="error" />,
  },
  {
    id: "reports",
    label: "Reports",
    width: 6,
    num: true,
    drop: 1,
    cell: (session) => <Count value={session.counts.reports} />,
  },
  {
    id: "notes",
    label: "Notes",
    width: 5.5,
    num: true,
    drop: 1,
    cell: (session) => <Count value={session.counts.notes} />,
  },
  {
    id: "seen",
    label: "Last call",
    width: 7,
    num: true,
    className: "text-muted-foreground",
    cell: (session) => ago(session.last_seen),
  },
];

/** The sessions, the latest active first, each a link to its timeline. */
function SessionsTable({ sessions }: { sessions: readonly AgentSession[] }) {
  return (
    <DataTable table="agent:sessions" columns={SESSION_COLUMNS}>
      {({ cells }) =>
        sessions.map((session) => (
          <Tr
            key={session.id}
            href={href({ name: "session", id: session.id })}
            tone={session.counts.checks_failed > 0 ? "error" : undefined}
            aria-label={`${clientName(session)}, ${session.project}, ${session.counts.calls} calls, ${ago(session.last_seen)}`}
          >
            {cells(session)}
          </Tr>
        ))
      }
    </DataTable>
  );
}

/** How to connect an agent: what the page shows before any session. */
function HowToConnect() {
  return (
    <>
      Connect your coding agent to this project's traces: run <Mono>tracepanel-agent mcp install</Mono> in the project
      (or <Mono>uv run tracepanel mcp install</Mono>, <Mono>npx @tracepanel/js mcp install</Mono>), then ask it to fix
      and check something. Each session shows here step by step: its requests, checks, reports and notes.
    </>
  );
}

/** The Agent page: the sessions, live as every list. */
export function AgentPage({ source }: { source: DataSource }) {
  const meta = pageMeta("agent");
  const load = useCallback(
    () => (source.listAgentSessions ? source.listAgentSessions() : Promise.resolve(NO_SESSIONS)),
    [source],
  );
  const { data } = useSearch(load, "");
  const answered = useLatch(data !== undefined);
  usePaintWhen(answered);
  if (data === undefined) return <PageShell title={meta.label} description={meta.description} />;
  if (data.length === 0) {
    return (
      <EmptyPage section="agent" title={meta.label} description={meta.description} empty="No agent sessions yet">
        <HowToConnect />
      </EmptyPage>
    );
  }
  return (
    <main className="flex min-h-0 min-w-0 flex-col bg-background">
      <PageHeader title={meta.label} description={meta.description} actions={<RefreshControl />} />
      <section className="min-h-0 flex-1 overflow-y-auto px-10 pt-6 pb-10" aria-label="Sessions" data-scroll="">
        <SessionsTable sessions={data} />
      </section>
    </main>
  );
}

/** What a session's calls add up to, in words: "3 requests · 2 checks passed · 1 failed · 1 report". */
function countsLine(session: AgentSession): string {
  const { counts } = session;
  const said = [
    [counts.calls, "call", "calls"],
    [counts.requests, "request", "requests"],
    [counts.checks_passed, "check passed", "checks passed"],
    [counts.checks_failed, "check failed", "checks failed"],
    [counts.reports, "report", "reports"],
    [counts.notes, "note", "notes"],
    [counts.refused, "refused", "refused"],
  ] as const;
  return said
    .filter(([count]) => count > 0)
    .map(([count, one, many]) => `${count} ${count === 1 ? one : many}`)
    .join(" · ");
}

/** One session, read top to bottom; live while the agent works. */
export function SessionPage({ id, source }: { id: string; source: DataSource }) {
  const load = useCallback(
    (session: string) => (source.getAgentSession ? source.getAgentSession(session) : Promise.resolve(null)),
    [source],
  );
  const { data } = useSearch(load, id);
  if (data === undefined) return <Loading />;
  if (data === null) {
    return (
      <Empty
        title="Session not found"
        action={<a href={href({ name: "agent", q: "" })}>Back to Agent</a>}
        icon={SearchXIcon}
        page={true}
      >
        The store keeps the latest 100 sessions; clearing it takes them all.
      </Empty>
    );
  }
  return (
    <main className="min-h-0 min-w-0 overflow-y-auto bg-background" data-scroll="">
      <div className="grid min-w-0 grid-cols-[minmax(0,1fr)] gap-7 px-10 pt-7 pb-16 *:min-w-0">
        <SessionHead session={data} />
        <Timeline session={data} source={source} />
      </div>
    </main>
  );
}

function SessionHead({ session }: { session: AgentSessionDetail }) {
  return (
    <header className="grid grid-cols-[minmax(0,1fr)] gap-3 *:min-w-0">
      <CrumbBar
        items={[{ label: "Agent", href: href({ name: "agent", q: "" }) }, { label: clientName(session) }]}
        actions={<RefreshControl />}
      />
      <h1 className="text-2xl leading-snug font-semibold tracking-tight">
        {clientName(session)}{" "}
        <span className="font-normal text-muted-foreground">
          on <Mono>{session.project}</Mono>
        </span>
      </h1>
      <p className="text-base text-muted-foreground">
        Started {dayTime(session.started)} · last call {ago(session.last_seen)} · over {session.transport}
      </p>
      <p className="flex flex-wrap items-baseline gap-x-4 gap-y-1 text-base">
        <span>{countsLine(session)}</span>
        <a
          href={href({ name: "traces", q: `session:${session.id}` })}
          className="text-brand no-underline hover:underline"
        >
          Its traces in Search →
        </a>
      </p>
    </header>
  );
}

/** The calls, oldest first: one step each, on a line down the left. */
function Timeline({ session, source }: { session: AgentSessionDetail; source: DataSource }) {
  return (
    <ol className="grid grid-cols-[minmax(0,1fr)]" aria-label="Session timeline">
      {session.calls.map((call, index) => (
        <Step key={call.id} call={call} session={session} source={source} last={index === session.calls.length - 1} />
      ))}
    </ol>
  );
}

/** A step's tone on the line: a failed check coral, a passed one lime, a refusal amber. */
function stepTone(call: AgentCall): string {
  if (!call.ok) return "bg-warn";
  if (call.verdict === "FAIL") return "bg-error";
  if (call.verdict === "PASS") return "bg-ok";
  return "bg-brand";
}

function Step({
  call,
  session,
  source,
  last,
}: {
  call: AgentCall;
  session: AgentSessionDetail;
  source: DataSource;
  last: boolean;
}) {
  return (
    <li
      className="grid grid-cols-[7.5rem_minmax(0,1fr)] gap-x-4"
      aria-label={`${call.tool}${call.verdict ? ` ${call.verdict}` : ""}: ${call.summary}`}
      data-tool={call.tool}
    >
      <time className="pt-0.5 text-right text-sm text-muted-foreground tabular-nums" title={dayTime(call.time)}>
        {dayTime(call.time).split(" ").pop()}
      </time>
      <div className={cn("relative grid min-w-0 gap-2.5 border-l pl-5", last ? "pb-2" : "pb-7")}>
        <span className={cn("absolute top-1.5 -left-[5px] size-2.5 rounded-full", stepTone(call))} aria-hidden />
        <div className="flex min-w-0 items-baseline gap-2.5">
          <Mono className="shrink-0 font-semibold">{call.tool}</Mono>
          <Verdict call={call} />
          <span className={cn("min-w-0 flex-1 [overflow-wrap:anywhere]", !call.ok && "text-muted-foreground")}>
            {call.tool === "annotate" ? null : call.summary}
          </span>
          <span className="shrink-0 text-sm text-muted-foreground tabular-nums">{duration(call.duration)}</span>
        </div>
        <Args call={call} />
        <StepDetail call={call} session={session} source={source} />
      </div>
    </li>
  );
}

/** The arguments that name a trace: its row under the step says it. */
const TRACE_ARGS = new Set(["id", "trace", "before", "after"]);

/** What the call was asked, as the server kept it (`path: /api/products?…`); the traces it named are its rows. */
function Args({ call }: { call: AgentCall }) {
  const named = new Set(call.traces);
  const shown = Object.entries(call.args).filter(
    ([key, value]) =>
      // The note and the report's title show below as they are.
      !(call.tool === "annotate" && key === "text") &&
      !(call.tool === "report" && key === "title") &&
      !(TRACE_ARGS.has(key) && named.has(String(value))),
  );
  if (!shown.length) return null;
  return (
    <p className="flex min-w-0 flex-wrap gap-x-3 gap-y-0.5 text-sm text-muted-foreground">
      {shown.map(([key, value]) => (
        <span key={key} className="min-w-0 [overflow-wrap:anywhere]">
          {key}: <Mono className="text-foreground/80">{typeof value === "string" ? value : JSON.stringify(value)}</Mono>
        </span>
      ))}
    </p>
  );
}

/** What a step shows under its line: its check's rules, its before and after, its report, its note, its traces. */
function StepDetail({ call, session, source }: { call: AgentCall; session: AgentSessionDetail; source: DataSource }) {
  const detail = (call.detail ?? {}) as Record<string, unknown>;
  const parts: ReactNode[] = [];
  if (call.tool === "annotate" && call.ok) {
    parts.push(
      <ul key="note" className="rounded-md border border-brand/25 bg-brand-soft/60 px-3 py-2 text-sm">
        <AgentNote
          note={{
            id: call.id,
            time: call.time,
            source: "annotate",
            text: call.summary,
            // biome-ignore lint/style/useNamingConvention: wire format.
            session_id: null,
            client: session.client || null,
          }}
        />
      </ul>,
    );
  }
  if (call.tool === "check" && Array.isArray(detail["endpoints"])) {
    parts.push(<CheckRules key="rules" endpoints={detail["endpoints"] as CheckEndpoint[]} />);
  }
  if (call.tool === "report") {
    parts.push(<Report key="report" detail={detail as ReportDetail} source={source} />);
  } else if (call.tool === "compare_traces" && isSide(detail["before"]) && isSide(detail["after"])) {
    parts.push(
      <BeforeAfter
        key="numbers"
        before={detail["before"]}
        after={detail["after"]}
        issues={detail["issues"] as IssueCounts | undefined}
      />,
    );
  }
  parts.push(<StepTraces key="traces" call={call} traces={session.traces} />);
  return <>{parts}</>;
}

/** The traces a step named, as every list shows a trace; those gone, said so. */
function StepTraces({ call, traces }: { call: AgentCall; traces: AgentSessionDetail["traces"] }) {
  // On a phone the name keeps the room: the time stays, when it ran is the step's own time beside it.
  const narrow = useMedia("(max-width: 40rem)");
  const ids = [...new Set(call.traces)];
  if (!ids.length) return null;
  const stored = ids.flatMap((id) => (traces[id] ? [traces[id] as TraceSummary] : []));
  const gone = ids.filter((id) => !traces[id]);
  return (
    <div className="grid gap-1.5">
      {stored.length ? (
        <HiddenColumns.Provider value={narrow ? NARROW_HIDDEN : null}>
          <TracesTable
            table="agent:traces"
            items={stored}
            selectedId={null}
            hrefFor={(id) => traceHref(id)}
            header={false}
            nameMin={STEP_NAME_MIN}
          />
        </HiddenColumns.Provider>
      ) : null}
      {gone.map((id) => (
        <p key={id} className="text-sm text-muted-foreground">
          Trace <Mono>{id}</Mono> is no longer stored: newer traces took its place.
        </p>
      ))}
    </div>
  );
}

/** The room a step's trace keeps for its name ("GET /api/catalog/products" whole), the numbers giving way first. */
const STEP_NAME_MIN = 20;

/** A step's traces on a phone: the columns that go so the name is read whole. */
const NARROW_HIDDEN: ReadonlySet<string> = new Set(["when", "status", "queries", "issues", "app"]);

interface CheckResult {
  rule: string;
  status: "ok" | "fail" | "info";
  text: string;
}

interface CheckEndpoint {
  endpoint: string;
  verdict: "PASS" | "FAIL";
  results: CheckResult[];
}

const RESULT_ICONS = { ok: CheckIcon, fail: XIcon, info: InfoIcon } as const;
const RESULT_TONES = { ok: "text-ok", fail: "text-error", info: "text-muted-foreground" } as const;

/** A check's rules, a line each, for each endpoint it checked. */
function CheckRules({ endpoints }: { endpoints: readonly CheckEndpoint[] }) {
  return (
    <div className="grid gap-2">
      {endpoints.map((endpoint) => (
        <div key={endpoint.endpoint} className="grid gap-1">
          {endpoints.length > 1 ? (
            <span className="flex items-center gap-2 text-sm">
              <EndpointName endpoint={endpoint.endpoint} />
              <Verdict call={{ ok: true, verdict: endpoint.verdict }} />
            </span>
          ) : null}
          <ul className="grid gap-0.5 text-sm">
            {endpoint.results.map((result) => {
              const Icon = RESULT_ICONS[result.status] ?? InfoIcon;
              return (
                <li key={`${result.rule}:${result.text}`} className="flex min-w-0 items-baseline gap-2">
                  <Icon className={cn("size-3.5 shrink-0 translate-y-0.5", RESULT_TONES[result.status])} />
                  <span className="min-w-0 [overflow-wrap:anywhere]">{result.text}</span>
                </li>
              );
            })}
          </ul>
        </div>
      ))}
    </div>
  );
}

/** One side of a comparison, as compare_traces and report give it: id, duration_us, sql, status, http_status, issues. */
type Side = Readonly<Record<string, unknown>>;

function isSide(value: unknown): value is Side {
  return typeof value === "object" && value !== null && "duration_us" in value && "sql" in value;
}

/** A side's number by its wire name; 0 when it has none. */
function numberOf(side: Side, key: string): number {
  const value = side[key];
  return typeof value === "number" ? value : 0;
}

/** `-78%`; nothing from nothing or without a change. */
function change(before: number, after: number): string {
  if (!before || before === after) return "";
  const percent = Math.round(((after - before) * 100) / before);
  return `${percent > 0 ? "+" : ""}${percent}%`;
}

interface Row {
  label: string;
  before: string;
  after: string;
  change: string;
  better: boolean | null;
}

const NUMBER_COLUMNS: DataColumn<Row>[] = [
  // A few short words: the numbers keep the room, all three on a phone too; the words wrap instead.
  {
    id: "label",
    label: "",
    required: true,
    min: 5,
    className: "whitespace-normal text-muted-foreground",
    cell: (row) => row.label,
  },
  { id: "before", label: "Before", width: 6.5, num: true, required: true, cell: (row) => row.before },
  { id: "after", label: "After", width: 6.5, num: true, required: true, cell: (row) => row.after },
  {
    id: "change",
    label: "Change",
    width: 8,
    num: true,
    required: true,
    className: (row) => (row.better === null ? "text-muted-foreground" : row.better ? "text-ok" : "text-error"),
    cell: (row) => row.change,
  },
];

/** A status as people read it: the HTTP status, else the trace's. */
function statusOf(side: Side): string {
  return numberOf(side, "http_status") ? String(numberOf(side, "http_status")) : String(side["status"] ?? "");
}

/** How the issues changed: fixed, new, still there (counts). */
interface IssueCounts {
  fixed: number;
  new: number;
  still: number;
}

/** "3 fixed", "1 new", "3 fixed, 1 new": as the report says it, never a percent; nothing when none changed. */
function issuesChange(counts: IssueCounts | undefined): Pick<Row, "change" | "better"> {
  if (!counts) return { change: "", better: null };
  const said = [counts.fixed ? `${counts.fixed} fixed` : "", counts.new ? `${counts.new} new` : ""].filter(Boolean);
  return { change: said.join(", "), better: counts.new ? false : counts.fixed ? true : null };
}

/** Before and after with their numbers: time, SQL, status, issues, as the report's table has them. */
function BeforeAfter({ before, after, issues }: { before: Side; after: Side; issues?: IssueCounts | undefined }) {
  const row = (label: string, key: string, shown: (value: number) => string): Row => {
    const [old, now] = [numberOf(before, key), numberOf(after, key)];
    return {
      label,
      before: shown(old),
      after: shown(now),
      change: change(old, now),
      better: old === now ? null : now < old,
    };
  };
  const rows: Row[] = [
    row("Time", "duration_us", duration),
    row("SQL queries", "sql", String),
    {
      label: "Status",
      before: statusOf(before),
      after: statusOf(after),
      change: "",
      better: null,
    },
    {
      label: "Issues",
      before: String(numberOf(before, "issues")),
      after: String(numberOf(after, "issues")),
      ...issuesChange(issues),
    },
  ];
  return (
    <div className="max-w-[36rem]">
      <DataTable table="agent:numbers" columns={NUMBER_COLUMNS} stickyHeader={false} density="compact">
        {({ cells }) =>
          rows.map((item) => (
            <Tr key={item.label} className="cursor-default">
              {cells(item)}
            </Tr>
          ))
        }
      </DataTable>
    </div>
  );
}

interface ReportDetail {
  title?: string;
  endpoint?: string;
  before?: Side;
  after?: Side;
  issues?: IssueCounts;
  files?: { report: string | null; before: string | null; after: string | null };
}

/** A report: its title, before and after, its issues, and the files it wrote (to attach to the PR). */
function Report({ detail, source }: { detail: ReportDetail; source: DataSource }) {
  const files = detail.files;
  const url = source.agentFileUrl;
  const links = [
    ["Report (Markdown)", files?.report],
    ["Before snapshot", files?.before],
    ["After snapshot", files?.after],
  ] as const;
  const issues = detail.issues;
  return (
    <div className="grid gap-2.5">
      {detail.title && detail.title !== detail.endpoint ? (
        <h3 className="text-md font-semibold">{detail.title}</h3>
      ) : null}
      {detail.before && detail.after ? (
        <BeforeAfter before={detail.before} after={detail.after} issues={detail.issues} />
      ) : null}
      {issues && issues.fixed + issues.new + issues.still > 0 ? (
        <p className="text-sm">
          Issues: <span className={cn(issues.fixed && "text-ok")}>{issues.fixed} fixed</span> ·{" "}
          <span className={cn(issues.new && "font-semibold text-error")}>{issues.new} new</span> ·{" "}
          <span className={cn(issues.still && "text-warn")}>{issues.still} still there</span>
        </p>
      ) : null}
      {url && links.some(([, path]) => path) ? (
        <p className="flex flex-wrap gap-x-4 gap-y-1 text-sm">
          {links.map(([label, path]) =>
            path ? (
              <a
                key={label}
                href={url(path)}
                target="_blank"
                rel="noreferrer"
                className="inline-flex items-center gap-1 text-brand no-underline hover:underline"
              >
                <FileTextIcon className="size-3.5" aria-hidden="true" />
                {label}
              </a>
            ) : null,
          )}
        </p>
      ) : null}
    </div>
  );
}
