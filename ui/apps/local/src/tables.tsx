import {
  AgentMark,
  AliasChip,
  AppChip,
  ago,
  type CallRow,
  CopyButton,
  type DataColumn,
  type DataSource,
  DataTable,
  DetailsFooter,
  duration,
  type EndpointRow,
  type GraphqlRow,
  ISSUE_LABELS,
  IssueChip,
  type IssueKind,
  type IssueRow,
  isSlow,
  issueTitle,
  type JobRow,
  KindBadge,
  type LogColumn,
  LogRecord,
  type LogRow,
  LogTable,
  MailList,
  type MailRow,
  MethodBadge,
  NeutralTag,
  type PageRow,
  percent,
  RoutePath,
  type RpcRow,
  type Span,
  SqlCode,
  StateBadge,
  StatementPlan,
  StatusBadge,
  TaskName,
  type TaskRow,
  type TraceSummary,
  traceLabel,
  useAttributeColumns,
  type WebsocketRow,
} from "@tracepanel/ui";
import { Badge } from "@tracepanel/ui/components/ui/badge";
import { Button } from "@tracepanel/ui/components/ui/button";
import { TableCell, TableRow } from "@tracepanel/ui/components/ui/table";
import { namesOperation } from "@tracepanel/ui/lib/graphql";
import { ESTIMATE, money, providerName, tokens } from "@tracepanel/ui/lib/llm";
import { pageParts } from "@tracepanel/ui/lib/page";
import { systemOfPage } from "@tracepanel/ui/lib/systems";
import { cn } from "@tracepanel/ui/lib/utils";
import { ArrowRightIcon, ChevronRightIcon, Columns3Icon, ListFilterIcon } from "lucide-react";
import { Fragment, type ReactNode, useEffect, useState } from "react";
import { useMedia, useServiceCapability } from "./hooks";
import { currentPeriod, endpointGroup, go, groupRoute, href, issueRoute, traceHref, withPeriod } from "./routes";
import { useRuntimeOf, useScope } from "./scope";
import { graphqlOperation, requestPath, taskSystem } from "./sections";
import { type Noun, overText, shareText } from "./slower";
import { useSummaries } from "./summaries";
import { FitChips, Meter, Mono, Tr } from "./ui";

/** What a trace is: its method and path, a GraphQL operation, or its kind and name (a task, a job, a WebSocket). */
function TraceName({ trace }: { trace: TraceSummary }) {
  const operation = graphqlOperation(trace);
  return (
    <span className="flex min-w-0 items-center gap-2.5">
      <SourceBadge
        kind={trace.kind}
        graphql={operation !== null}
        method={traceMethod(trace)}
        htmx={trace.htmx}
        name={trace.name}
      />
      <SourceText kind={trace.kind} text={operation ?? sourceText(trace.kind, trace.path ?? null, trace.name)} />
      {trace.agent ? <AgentMark /> : null}
    </span>
  );
}

function traceMethod(trace: TraceSummary): string | null {
  return trace.method ?? trace.name.split(" ")[0] ?? null;
}

// A count that says something only when there is one: in its color then, a dash otherwise.
const flagged = (tone: string) => (count: number) => (count ? `font-semibold ${tone}` : "text-muted-foreground");
export const errorCount = flagged("text-error");
const warnCount = flagged("text-warn");
const MUTED = "text-muted-foreground";

const TRACE_COLUMNS: DataColumn<TraceSummary>[] = [
  { id: "trace", label: "Trace", required: true, cell: (trace) => <TraceName trace={trace} /> },
  {
    id: "status",
    label: "Status",
    width: 6.5,
    num: true,
    // Last of the ones that go for room: a failed row's edge says it too, and the time says more on a phone.
    drop: 0.5,
    cell: (trace) => <TraceStatus trace={trace} />,
  },
  {
    id: "duration",
    label: "Duration",
    width: 6.75,
    num: true,
    // Slow for what it is, as the agent counts it (the overview's "slow"): amber, as the panel's record says it.
    cell: (trace) => <span className={isSlow(trace) ? "text-warn" : undefined}>{duration(trace.duration)}</span>,
  },
  { id: "queries", label: "Queries", width: 6.25, num: true, drop: 2, cell: (trace) => trace.queries },
  {
    id: "issues",
    label: "Issues",
    width: 14,
    drop: 1,
    cell: (trace) => <IssueChips kinds={trace.issue_kinds ?? []} />,
  },
  { id: "when", label: "When", width: 6.5, num: true, className: MUTED, cell: (trace) => ago(trace.start) },
];

/**
 * A trace's outcome: a task's state, a request's status, else (a page's action, a job) "failed" when it failed: a
 * failed row's Status was empty beside its red edge.
 */
function TraceStatus({ trace }: { trace: TraceSummary }) {
  if (trace.task_state) return <TaskState state={trace.task_state} />;
  if (trace.http_status == null && trace.status === "error") return <StateBadge state="failed" />;
  return <StatusBadge status={trace.http_status} />;
}

/** A trace's issues on one line, as every row of a list: the ones that fit, "+N" for the others. */
function IssueChips({ kinds }: { kinds: readonly IssueKind[] }) {
  return (
    <FitChips
      chips={kinds.map((kind) => <IssueChip key={kind} kind={kind} />)}
      names={kinds.map((kind) => ISSUE_LABELS[kind])}
    />
  );
}

/** The app that answered, as its chip has it everywhere: shown where the list has more than one app. */
const APP_COLUMN: DataColumn<TraceSummary> = {
  id: "app",
  label: "App",
  width: 10,
  drop: 3,
  cell: (trace) => (trace.service ? <TraceApp service={trace.service} /> : null),
};

function TraceApp({ service }: { service: string }) {
  return <AppChip name={service} runtime={useRuntimeOf(service)} compact />;
}

/**
 * The columns for these rows: the app's only where they come from more than one; each time with its bar, on the
 * scale of the typical longest listed (the 90th percentile: one far longer doesn't flatten the rest, it reaches the
 * end), as the panel's records have theirs.
 */
function traceColumns(items: readonly TraceSummary[], wide: boolean, whole: boolean): DataColumn<TraceSummary>[] {
  if (whole) return wholeNameColumns(items);
  const times = items.map((trace) => trace.duration).sort((a, b) => a - b);
  const longest = Math.max(1, times[Math.floor((times.length - 1) * 0.9)] ?? 1);
  // A task's state ("● failure") is longer than a request's status ("● 200"): its column as wide as it takes.
  const states = items.some((trace) => trace.task_state);
  const columns = TRACE_COLUMNS.map((column) => {
    if (column.id === "duration") {
      const width = wide ? 8.5 : (column.width ?? 6.75);
      return { ...column, width, cell: (trace: TraceSummary) => <TraceTime trace={trace} longest={longest} /> };
    }
    return column.id === "status" && states ? { ...column, width: 8 } : column;
  });
  return withApp(items, columns);
}

/** The app's column after the name, where the rows come from more than one app. */
function withApp(items: readonly TraceSummary[], columns: DataColumn<TraceSummary>[]): DataColumn<TraceSummary>[] {
  if (new Set(items.map((trace) => trace.service)).size < 2) return columns;
  const [trace, ...rest] = columns;
  return trace ? [trace, APP_COLUMN, ...rest] : columns;
}

/**
 * A few rows read for what they are (an agent's step): the name takes every bit of room the others leave and keeps
 * what it takes whole, the other columns going for it, the least telling first (When last); the time stays, as wide
 * as its value, without a bar (a step's two traces are no scale). Issues only where a row has one.
 */
function wholeNameColumns(items: readonly TraceSummary[]): DataColumn<TraceSummary>[] {
  const states = items.some((trace) => trace.task_state);
  const issues = items.some((trace) => trace.issue_kinds?.length);
  const columns = TRACE_COLUMNS.flatMap((column): DataColumn<TraceSummary>[] => {
    switch (column.id) {
      case "trace":
        return [{ ...column, min: Math.max(...items.map(nameRem)), firm: true }];
      case "duration":
        return [{ ...column, width: 6.5, required: true }];
      case "status":
        return [states ? { ...column, width: 8 } : column];
      case "issues":
        return issues ? [column] : [];
      case "when":
        return [{ ...column, drop: 0.25 }];
      default:
        return [column];
    }
  });
  return withApp(items, columns);
}

/**
 * What a trace's name takes in its cell, in rem: its badge, its text in monospace (0.6 of its 0.875rem a character,
 * the dark theme's, the larger), the agent's mark, the gaps between and the cell's sides; a little over rather than
 * cut short.
 */
function nameRem(trace: TraceSummary): number {
  const operation = graphqlOperation(trace);
  const text = operation ?? sourceText(trace.kind, trace.path ?? null, trace.name);
  return 2.75 + 4.5 + 0.625 + text.length * 0.53 + (trace.agent ? 4.625 : 0) + 0.5;
}

/** A trace's time and its bar: slow for what it is (isSlow) in amber, as its record in the panel. */
function TraceTime({ trace, longest }: { trace: TraceSummary; longest: number }) {
  const slow = isSlow(trace);
  return (
    <span className="flex items-center justify-end gap-2">
      <span className="tp-list-track" aria-hidden="true">
        <span
          style={{ width: `${Math.min(Math.max((trace.duration / longest) * 100, 2), 100)}%` }}
          data-slow={slow ? "" : undefined}
        />
      </span>
      <span className={cn("w-16 text-right", slow && "font-semibold text-warn")}>{duration(trace.duration)}</span>
    </span>
  );
}

const traceTone = (trace: TraceSummary) => (trace.status === "error" ? "error" : trace.issues > 0 ? "warn" : undefined);

/**
 * Traces, one a row, each a link to its trace. `table` names the list, where the reader's columns are kept: the
 * search's results, an entry point's calls, a group's, an issue's.
 */
export function TracesTable({
  table,
  items,
  selectedId,
  hrefFor,
  newIds,
  header = true,
  wholeNames = false,
}: {
  table: string;
  items: readonly TraceSummary[];
  selectedId: string | null;
  /** Where a row opens: its trace page, as a link. */
  hrefFor: (id: string) => string;
  /** Rows that just arrived: highlighted for a moment. */
  newIds?: ReadonlySet<string> | undefined;
  /** The column titles; off for a few rows under what says what they are (an agent's step). */
  header?: boolean | undefined;
  /**
   * The names whole where the room lets them, the other columns left out for them first (When too): a few rows read
   * for what they are (an agent's step), not scanned by their numbers.
   */
  wholeNames?: boolean | undefined;
}) {
  // A phone: no room for the bars (app.css hides them below 1100px), the column is the time's alone.
  const wide = !useMedia("(max-width: 40rem)");
  return (
    <DataTable table={table} columns={traceColumns(items, wide, wholeNames)} header={header} stickyHeader={header}>
      {({ cells }) =>
        items.map((trace) => (
          <Tr
            key={trace.id}
            selected={trace.id === selectedId}
            tone={traceTone(trace)}
            href={hrefFor(trace.id)}
            // One clean name, as the panel's list gives its rows: the cells read in pieces (a path cut at its start).
            aria-label={traceLabel(trace)}
            fresh={newIds?.has(trace.id)}
          >
            {cells(trace)}
          </Tr>
        ))
      }
    </DataTable>
  );
}

/** One URL that serves many GraphQL operations: a button to see them one by one. */
function GraphqlOperations({ item }: { item: EndpointRow }) {
  if (item.graphql_operations === 0) return null;
  return (
    <button
      type="button"
      className="ml-1 shrink-0 rounded-md border border-brand/30 bg-brand-soft px-1.5 font-sans text-xs text-brand hover:bg-brand/15"
      title="One URL, many GraphQL operations: see them one by one"
      onClick={(event) => {
        event.stopPropagation();
        go({ name: "graphql", q: withPeriod(`route:${item.route}`, currentPeriod()), view: "overview" });
      }}
    >
      GraphQL · {item.graphql_operations} {item.graphql_operations === 1 ? "operation" : "operations"}
    </button>
  );
}

/** A p95 column: a bar against the slowest of the list, the time beside it. */
export function p95Column<T extends { p95: number }>(items: readonly T[], label = "p95"): DataColumn<T> {
  const slowest = Math.max(...items.map((item) => item.p95), 1);
  return {
    id: "p95",
    label,
    width: 8.5,
    fixed: true,
    cell: (item) => (
      <Meter value={item.p95} max={slowest}>
        {duration(item.p95)}
      </Meter>
    ),
  };
}

/** The Last column: when the list's item was last seen. */
export function lastColumn<T extends Pick<EndpointRow, "last_seen">>(): DataColumn<T> {
  return {
    id: "last",
    label: "Last",
    width: 6.5,
    num: true,
    drop: 2,
    className: MUTED,
    cell: (item) => ago(item.last_seen),
  };
}

/**
 * Under a row's name, with Slower than on: how many of the group's are that slow, of all it has ("12 of 340 calls
 * over 500 ms"). One line for every list grouped by something: requests, tasks, each system's calls.
 */
function SlowerShare({ text }: { text: string | null }) {
  if (text === null) return null;
  return <span className="text-sm font-normal text-warn tabular-nums">{text}</span>;
}

/** The share of a group's that is slow: its count, how many it has without Slower than (`all`), in the row's noun. */
type Share<T> = (item: T) => string | null;

/** A list's columns with its first one saying the row's share of slow ones under what it says already. */
function withShare<T>(columns: DataColumn<T>[], share: Share<T> | undefined): DataColumn<T>[] {
  const [first, ...rest] = columns;
  if (!(first && share)) return columns;
  const cell = (item: T) => {
    const text = share(item);
    if (text === null) return first.cell(item);
    return (
      <span className="flex min-w-0 flex-col gap-0.5">
        {first.cell(item)}
        <SlowerShare text={text} />
      </span>
    );
  };
  return [{ ...first, cell }, ...rest];
}

/** A row's share, from its count and its `all_` count, in its noun, with the time Slower than keeps. */
function shareOf<T>(
  slower: string | null | undefined,
  noun: Noun,
  count: (item: T) => number,
  all: (item: T) => number | null,
): Share<T> | undefined {
  const over = slower ? overText(slower) : null;
  return over ? (item: T) => shareText(count(item), all(item), noun, over) : undefined;
}

/** The time Slower than keeps (`duration>`'s value: 500ms), null without it. */
interface Over {
  slower?: string | null | undefined;
}

function endpointColumns(items: readonly EndpointRow[]): DataColumn<EndpointRow>[] {
  return [
    {
      id: "endpoint",
      label: "Endpoint",
      required: true,
      cell: (item) => (
        <span className="flex min-w-0 items-center gap-2.5">
          <MethodBadge method={item.method} />
          <RoutePath path={item.route} />
          <GraphqlOperations item={item} />
        </span>
      ),
    },
    { id: "calls", label: "Calls", width: 5.25, num: true, cell: (item) => item.calls },
    { id: "p50", label: "p50", width: 6.5, num: true, drop: 3, cell: (item) => duration(item.p50) },
    p95Column(items),
    { id: "queries", label: "Queries / call", width: 9, num: true, drop: 4, cell: (item) => item.avg_queries },
    {
      id: "issues",
      label: "With issues",
      width: 7.75,
      num: true,
      drop: 1,
      className: (item) => warnCount(item.with_issues),
      cell: (item) => item.with_issues || "—",
    },
    {
      id: "errors",
      label: "Errors",
      width: 6,
      num: true,
      className: (item) => errorCount(item.errors),
      cell: (item) => item.errors || "—",
    },
    lastColumn(),
  ];
}

export function EndpointsTable({ items, slower }: { items: readonly EndpointRow[] } & Over) {
  const share = shareOf<EndpointRow>(
    slower,
    ["request", "requests"],
    (item) => item.calls,
    (item) => item.all_calls,
  );
  return (
    <DataTable table="endpoints" columns={withShare(endpointColumns(items), share)}>
      {({ cells }) =>
        items.map((item) => (
          <Tr
            key={`${item.method} ${item.route}`}
            tone={countTone(item.errors, item.with_issues)}
            href={href(endpointGroup(item.method, item.route))}
          >
            {cells(item)}
          </Tr>
        ))
      }
    </DataTable>
  );
}

/** What every page of calls lists per row: how often, in how many requests, how many failed, how long. */
type CallStats = Pick<CallRow, "calls" | "traces" | "errors" | "total" | "slowest" | "most_per_trace" | "origin">;

/** A column only one page has (the cache's hit rate). */
interface ExtraColumn<T> {
  head: string;
  cell: (item: T) => ReactNode;
}

function callStatsColumns<T extends CallStats>(
  items: readonly T[],
  name: (item: T) => ReactNode,
  extra: readonly ExtraColumn<T>[],
): DataColumn<T>[] {
  const heaviest = Math.max(...items.map((item) => item.total), 1);
  const own: DataColumn<T>[] = extra.map((column, index) => ({
    id: index ? `extra-${index}` : "extra",
    label: column.head,
    width: 6.75,
    num: true,
    cell: column.cell,
  }));
  return [
    {
      id: "name",
      label: "Name",
      required: true,
      cell: (item) => (
        <span className="flex flex-col gap-0.5">
          <Mono className="flex min-w-0 items-center gap-2 font-semibold [&_.tp-alias]:max-w-[50%] [&_.tp-alias]:truncate">
            {name(item)}
          </Mono>
          <Mono className="truncate text-base text-muted-foreground">{item.origin}</Mono>
        </span>
      ),
    },
    { id: "calls", label: "Calls", width: 5.25, num: true, cell: (item) => item.calls },
    { id: "requests", label: "Requests", width: 6.75, num: true, drop: 2, cell: (item) => item.traces },
    {
      id: "repeated",
      label: "Max / request",
      width: 9,
      num: true,
      drop: 3,
      cell: (item) => <RepeatedCount most={item.most_per_trace} />,
    },
    // A count of what went wrong, as every list's: red when there are some, a dash when none.
    {
      id: "failed",
      label: "Failed",
      width: 5.5,
      num: true,
      className: (item) => errorCount(item.errors),
      cell: (item) => item.errors || "—",
    },
    ...own,
    {
      id: "total",
      label: "Total time",
      width: 8.5,
      fixed: true,
      cell: (item) => (
        <Meter value={item.total} max={heaviest}>
          {duration(item.total)}
        </Meter>
      ),
    },
    { id: "slowest", label: "Slowest", width: 6.5, num: true, drop: 1, cell: (item) => duration(item.slowest) },
  ];
}

/**
 * The table of the pages of calls (Database, Redis, Cache, HTTP calls): the same columns on each, heaviest first.
 * A row opens in place to what the page shows for it: the statement, the ways to its requests. `table` keeps each
 * system's columns apart.
 */
function CallStatsTable<T extends CallStats>({
  items,
  name,
  extra,
  share,
  ...rest
}: {
  table: string;
  items: readonly T[];
  keyOf: (item: T) => string;
  name: (item: T) => ReactNode;
  extra?: readonly ExtraColumn<T>[] | undefined;
  share?: Share<T> | undefined;
  details: (item: T) => ReactNode;
  open: string | null;
  onOpen: (key: string | null) => void;
}) {
  return (
    <OpeningTable items={items} columns={withShare(callStatsColumns(items, name, extra ?? []), share)} {...rest} />
  );
}

/**
 * A table whose rows open in place, one at a time, to their details across it: the pages of calls' and AWS's. A row
 * with failures is red at its edge.
 */
export function OpeningTable<T extends Pick<CallStats, "errors">>({
  table,
  items,
  columns,
  keyOf,
  details,
  open,
  onOpen,
}: {
  table: string;
  items: readonly T[];
  columns: DataColumn<T>[];
  keyOf: (item: T) => string;
  details: (item: T) => ReactNode;
  open: string | null;
  onOpen: (key: string | null) => void;
}) {
  return (
    <DataTable table={table} columns={columns}>
      {({ cells, span }) =>
        items.map((item) => {
          const key = keyOf(item);
          const opened = open === key;
          return (
            <Fragment key={key}>
              <Tr selected={opened} tone={toneOf(item)} onClick={() => onOpen(opened ? null : key)}>
                {cells(item)}
              </Tr>
              <CallStatsDetails open={opened} span={span}>
                {opened ? details(item) : null}
              </CallStatsDetails>
            </Fragment>
          );
        })
      }
    </DataTable>
  );
}

const toneOf = (item: Pick<CallStats, "errors">) => (item.errors > 0 ? "error" : undefined);

/** A row that failed is red at its edge, one with issues amber. */
function countTone(failures: number, issues: number): "error" | "warn" | undefined {
  if (failures) return "error";
  return issues ? "warn" : undefined;
}

/** An open row's details, across the table. */
function CallStatsDetails({ open, span, children }: { open: boolean; span: number; children: ReactNode }) {
  if (!open) return null;
  return (
    <TableRow className="hover:bg-transparent">
      <TableCell colSpan={span} className="space-y-3 bg-muted/40 px-5 py-4 whitespace-normal">
        {children}
      </TableCell>
    </TableRow>
  );
}

/** "Show N requests with this …" and the latest call, under an open row. */
function RequestLinks({
  q,
  traces,
  what,
  sample,
  span,
}: {
  q: string;
  traces: number;
  what: string;
  sample: string;
  /** The latest call's span: its trace opens on its call tree, that call selected. */
  span: string;
}) {
  const requests = traces === 1 ? "request" : "requests";
  return (
    <DetailsFooter open={{ label: `Latest ${what}`, link: { href: traceHref(sample, "tree", span) } }}>
      <Button variant="outline" size="sm" asChild>
        <a href={href({ name: "traces", q })}>
          Show {traces} {requests} with this {what}
        </a>
      </Button>
    </DetailsFooter>
  );
}

interface TableProps<T> {
  items: readonly T[];
  /** The row shown open, kept in the URL by the page. */
  open: string | null;
  onOpen: (key: string | null) => void;
}

/**
 * Whether a statement can get a plan: where the app the console shows runs EXPLAIN (its sample is that app's trace),
 * or, with every app shown, where the app behind the console does. Which statements, StatementPlan says.
 */
function useExplains(source: DataSource): boolean {
  const { service } = useScope();
  return useServiceCapability(source, "explain")(service);
}

/** What an open SQL row adds: the statement and its plan. */
function SqlDetails({ item, source }: { item: CallRow; source: DataSource }) {
  const statement = item.statement ?? item.template;
  const vendor = item.vendor ?? "";
  const explains = useExplains(source);
  return (
    <>
      <SqlCode sql={statement} vendor={vendor} />
      {explains ? (
        <StatementPlan
          statement={statement}
          vendor={vendor}
          load={(analyze) => source.explain(item.sample_trace, item.sample_span, analyze)}
        />
      ) : null}
    </>
  );
}

/** A name's text in a row of a flex box: cut with an ellipsis, so the chips beside it keep their size. */
function Cut({ children }: { children: ReactNode }) {
  return <span className="min-w-0 truncate">{children}</span>;
}

/** What a row is: its operation and template, where it went, and what kind of call it was (an HTTP method). */
function OpName({ item }: { item: CallRow }) {
  if (item.family === "sql") {
    return (
      <>
        <Cut>{item.name}</Cut>
        <AliasChip value={item.target} />
      </>
    );
  }
  if (item.family === "llm") {
    return (
      <>
        <Cut>
          {item.op} {item.template}
        </Cut>
        <AliasChip value={providerName(item.target)} />
      </>
    );
  }
  if (item.family === "http" && namesOperation(item.template)) {
    // A call to a GraphQL server by its operation (the agent's template), its host beside it: its URL is every one's.
    return (
      <>
        <MethodBadge method={item.op} />
        <Cut>{item.template}</Cut>
        <AliasChip value={item.target} />
      </>
    );
  }
  if (item.family === "http") {
    return (
      <>
        <MethodBadge method={item.op} />
        <Cut>
          {item.target}
          {item.template}
        </Cut>
      </>
    );
  }
  return (
    <>
      <Cut>
        {item.op} {item.template}
      </Cut>
      <AliasChip value={item.target} />
    </>
  );
}

/**
 * The columns only some families have: Redis says who sent a command, a cache how often a read found its key, a
 * storage what holds its files, an LLM its tokens, their estimated cost and its calls' p95.
 */
const EXTRA: Partial<Record<CallRow["family"], ExtraColumn<CallRow>[]>> = {
  redis: [{ head: "Via", cell: (item) => VIA_LABELS[item.via ?? ""] ?? item.via ?? "—" }],
  cache: [{ head: "Hit rate", cell: hitRate }],
  storage: [{ head: "Backend", cell: (item) => item.vendor ?? "—" }],
  llm: [
    { head: "Tokens", cell: llmTokens },
    { head: "Cost", cell: llmCost },
    { head: "p95", cell: (item) => (item.p95 === null ? "—" : duration(item.p95)) },
  ],
};

/** "1,234 / 56": an LLM's tokens in and out. */
function llmTokens({ tokens_in, tokens_out }: CallRow): ReactNode {
  if (tokens_in === null) return "—";
  return <span title="Input and output tokens">{`${tokens(tokens_in)} / ${tokens(tokens_out ?? 0)}`}</span>;
}

/** "~$0.0123", an estimate and said so; a dash for a model without a price. */
function llmCost({ cost }: CallRow): ReactNode {
  return cost === null ? "—" : <span title={ESTIMATE}>{money(cost)}</span>;
}

/** What sent a Redis command: the app itself, a cache, or a task queue publishing a task. */
const VIA_LABELS: Record<string, string> = { direct: "Direct", cache: "Cache", task: "Task queue" };

/** How often a cache's reads found their key. */
function hitRate({ hits, misses }: CallRow): string {
  const found = hits ?? 0;
  const reads = found + (misses ?? 0);
  return reads > 0 ? percent(found, reads) : "—";
}

/** The system a page of calls lists: its rows', or its family's name while it has none. */
function systemOf(items: readonly CallRow[], family: string): string {
  return items[0]?.system ?? family;
}

/** What an open row of a page of calls shows: SQL's statement and plan, and the requests that made the call. */
function CallDetails({ item, source, slower }: { item: CallRow; source: DataSource } & Over) {
  return (
    <>
      {item.family === "sql" ? <SqlDetails item={item} source={source} /> : null}
      <RequestLinks
        q={slowCalls(item.key, slower)}
        traces={item.traces}
        what={systemOfPage(item.system, item.family).one}
        sample={item.sample_trace}
        span={item.sample_span}
      />
    </>
  );
}

/** The requests that made a call; with Slower than on, those where it was that slow (`call_duration>`). */
function slowCalls(key: string, slower: string | null | undefined): string {
  return slower ? `call:${key} call_duration>${slower}` : `call:${key}`;
}

/**
 * One system's operations, the same table for every system: SQL, Redis, a cache, MongoDB, a broker, HTTP calls, or a
 * system the console has never heard of. An open row shows SQL's statement and plan, and the requests that made it.
 */
export function CallsTable({
  items,
  source,
  open,
  onOpen,
  slower,
}: TableProps<CallRow> & { source: DataSource } & Over) {
  const family = items[0]?.family ?? "datastore";
  return (
    <CallStatsTable
      // Each system's page keeps its own columns.
      table={`calls/${systemOf(items, family)}`}
      items={items}
      keyOf={(item) => item.key}
      name={(item) => <OpName item={item} />}
      extra={EXTRA[family]}
      share={shareOf<CallRow>(
        slower,
        ["call", "calls"],
        (item) => item.calls,
        (item) => item.all_calls,
      )}
      details={(item) => <CallDetails item={item} source={source} slower={slower} />}
      open={open}
      onOpen={onOpen}
    />
  );
}

/** How many times at most in one request; flagged from 3 on, where a loop (an N+1) is the likely cause. */
function RepeatedCount({ most }: { most: number }) {
  return (
    <span className="inline-flex items-center gap-2">
      {most >= 3 ? (
        <Badge
          variant="outline"
          className="border-warn/30 bg-warn-soft text-warn"
          title="Several times in one request: an N+1, or a duplicate"
        >
          Repeated
        </Badge>
      ) : null}
      {most}×
    </span>
  );
}

// The Logs page's own columns, after Logger: what was running when a record was logged (a request, a task, a job or
// a page), the app, the trace.
const LOG_COLUMNS: LogColumn<LogRow>[] = [
  {
    id: "source",
    label: "Source",
    width: 15.5,
    drop: 1,
    cell: (log) => (
      <SourceCell
        kind={log.trace_kind}
        htmx={log.trace_htmx}
        method={log.method}
        path={log.path}
        name={log.trace_name}
        className="max-w-none"
        compact={true}
      />
    ),
  },
  {
    id: "service",
    label: "App",
    width: 7.5,
    hidden: true,
    drop: 3,
    cell: (log) => <AppChip name={log.service} compact />,
  },
  {
    id: "trace",
    label: "Trace",
    width: 9.5,
    hidden: true,
    drop: 3,
    cell: (log) => (
      <a className="font-mono text-muted-foreground hover:text-foreground" href={traceHref(log.trace_id, "logs")}>
        {log.trace_id}
      </a>
    ),
  },
];

export function LogsTable({
  items,
  onFilter,
  open,
  onOpen,
  highlight,
}: {
  items: readonly LogRow[];
  /** The search's words, marked in the messages. */
  highlight?: readonly string[];
  /** The record shown open, by id, kept in the URL by the page. */
  open: string | null;
  onOpen: (key: string | null) => void;
  /** Narrows the current list: each key replaces the same filter in the query. */
  onFilter: (terms: Record<string, string>) => void;
}) {
  return (
    // Clipped, not hidden: the header stays in view as the page scrolls.
    <div className="overflow-clip rounded-lg border bg-card">
      <LogTable
        table="logs"
        logs={items}
        keyOf={logKey}
        columns={LOG_COLUMNS}
        open={open}
        onOpen={onOpen}
        highlight={highlight}
        details={(log) => (
          <div className="px-5 py-4">
            <LogDetails log={log} onFilter={onFilter} />
          </div>
        )}
        stickyHeader={true}
        windowed={true}
      />
    </div>
  );
}

/** A record's key in the list and in the page's address: its id. */
const logKey = (log: LogRow): string => String(log.id);

/** A value as a search term: quoted when it has spaces. */
function term(value: string): string {
  return /\s/.test(value) ? `"${value}"` : value;
}

/** A row of the log's details, and the filter its icon applies, if any. */
type LogField = [key: string, value: string, filter?: Record<string, string> | undefined];

/**
 * Where the record was written, from its trace: the app, the request (or task, job) and its status, the user. The
 * record carries none of it itself; the trace does, once for all of its records.
 */
/** The search a record's attribute narrows to, when it is one the search knows: an extra= field, its template. */
function attrFilter(key: string, value: string): Record<string, string> | undefined {
  if (key.startsWith("extra.")) return { [key]: term(value) };
  return key === "log.template" ? { template: term(value) } : undefined;
}

function logContext(log: LogRow): LogField[] {
  const user: LogField[] = log.user_id ? [["user", log.user_id, { user: term(log.user_id) }]] : [];
  return [["app", log.service, { service: term(log.service) }], requestField(log), ...user];
}

/** What wrote a record, by its trace's kind: a request, a task, a job, a page. */
const SOURCES: Record<string, string> = { task: "task", command: "job", page: "page", websocket: "connection" };

function sourceOf(log: LogRow): string {
  return SOURCES[log.trace_kind] ?? "request";
}

// The search key a task's or a job's records are found by: its name.
const NAMED: Record<string, "task" | "job"> = { task: "task", command: "job" };

/** "GET /api/stats/ → 200", filtering by its path; a task or a job by its name, filtering by it. */
function requestField(log: LogRow): LogField {
  const named = NAMED[log.trace_kind];
  if (named) return [named, log.trace_name, { [named]: term(log.trace_name) }];
  return log.method && log.path ? httpField(log.method, log.path, log.http_status) : [sourceOf(log), log.trace_name];
}

function httpField(method: string, path: string, status: number | null | undefined): LogField {
  return ["request", `${method} ${path}${status ? ` → ${status}` : ""}`, { path: term(path) }];
}

/** The records logged inside the same call as this one (a view, a query, a Kafka send), and inside any of its kind. */
function InsideSources({ log, onFilter }: { log: LogRow; onFilter: (terms: Record<string, string>) => void }) {
  const innermost = log.spans[0];
  if (innermost === undefined) return null;
  return (
    <>
      <Button variant="outline" size="xs" onClick={() => onFilter({ span: term(innermost.name) })}>
        this {innermost.system} call
      </Button>
      <Button variant="outline" size="xs" onClick={() => onFilter({ in: innermost.system })}>
        any {innermost.system} call
      </Button>
    </>
  );
}

/** Shortcuts to the records around this one: its trace's, every run of its task or job, its logger's, its path's. */
function LogSources({ log, onFilter }: { log: LogRow; onFilter: (terms: Record<string, string>) => void }) {
  const named = NAMED[log.trace_kind];
  return (
    <div className="flex flex-wrap items-center gap-2">
      <span className="mr-1 text-base text-muted-foreground">Show logs from</span>
      <Button variant="outline" size="xs" onClick={() => onFilter({ trace: log.trace_id })}>
        this {sourceOf(log)}
      </Button>
      {named ? (
        <Button variant="outline" size="xs" onClick={() => onFilter({ [named]: log.trace_name })}>
          every run of {log.trace_name}
        </Button>
      ) : null}
      <Button variant="outline" size="xs" onClick={() => onFilter({ logger: log.logger })}>
        this logger
      </Button>
      {log.path ? (
        <Button variant="outline" size="xs" onClick={() => onFilter({ path: log.path ?? "" })}>
          this path
        </Button>
      ) : null}
      {log.user_id ? (
        <Button variant="outline" size="xs" onClick={() => onFilter({ user: log.user_id ?? "" })}>
          this user
        </Button>
      ) : null}
      <InsideSources log={log} onFilter={onFilter} />
    </div>
  );
}

/** The spans around a record, outermost first, each with its path from the outermost: a key no two share. */
function outward(spans: LogRow["spans"]): { path: string; span: LogRow["spans"][number] }[] {
  const reversed = [...spans].reverse();
  return reversed.map((span, depth) => ({
    path: reversed
      .slice(0, depth + 1)
      .map((around) => around.name)
      .join(" › "),
    span,
  }));
}

/**
 * Where in its trace a record was logged: the spans around it, outermost first, as one link to the call tree open at
 * the innermost.
 */
function LoggedIn({ log }: { log: LogRow }) {
  if (log.spans.length === 0) return null;
  const path = (
    <>
      {outward(log.spans).map(({ path: key, span }, index) => (
        <Fragment key={key}>
          {index > 0 ? <ChevronRightIcon className="size-3.5 text-muted-foreground" aria-hidden="true" /> : null}
          <KindBadge kind={span.system} muted={true} />
          <span className="max-w-80 truncate font-mono text-xs">{span.name}</span>
        </Fragment>
      ))}
    </>
  );
  return (
    <section className="flex flex-wrap items-center gap-2" aria-label="Logged inside">
      <span className="mr-1 text-base text-muted-foreground">Logged inside</span>
      {log.span_id ? (
        <a
          href={traceHref(log.trace_id, "tree", log.span_id)}
          title="Open the call tree here"
          className="inline-flex min-w-0 items-center gap-1.5 rounded-md border bg-background px-2 py-0.5 hover:border-brand/40 hover:bg-brand-soft"
        >
          {path}
          <ArrowRightIcon className="size-3.5 text-muted-foreground" aria-hidden="true" />
        </a>
      ) : (
        <span className="inline-flex min-w-0 items-center gap-1.5 rounded-md border bg-background px-2 py-0.5">
          {path}
        </span>
      )}
    </section>
  );
}

/** A field's filter: the logs with that value. */
function FilterBy({ name, value, onFilter }: { name: string; value: string; onFilter: () => void }) {
  return (
    <Button
      variant="ghost"
      size="icon-xs"
      className="size-5 text-muted-foreground"
      title={`Show logs with ${name} = ${value}`}
      aria-label={`Show logs with ${name} = ${value}`}
      onClick={onFilter}
    >
      <ListFilterIcon />
    </Button>
  );
}

/** An attribute shown as a column of the table, or no longer: what the columns menu does, from the record. */
function AsColumn({ name }: { name: string }) {
  const columns = useAttributeColumns();
  if (columns === null) return null;
  const shown = columns.has(name);
  const label = shown ? `Hide the ${name} column` : `Show ${name} as a column`;
  return (
    <Button
      variant="ghost"
      size="icon-xs"
      className={cn("size-5", shown ? "text-brand" : "text-muted-foreground")}
      title={label}
      aria-label={label}
      aria-pressed={shown}
      onClick={() => columns.toggle(name)}
    >
      <Columns3Icon />
    </Button>
  );
}

/** The search a record's own field narrows to: its logger, its level, an attribute the search knows. */
function ownFilter(name: string, value: string): Record<string, string> | undefined {
  if (name === "logger") return { logger: term(value) };
  if (name === "level") return { level: value };
  return attrFilter(name, value);
}

function LogDetails({ log, onFilter }: { log: LogRow; onFilter: (terms: Record<string, string>) => void }) {
  const filterBy = (name: string, value: string, filter: Record<string, string> | undefined) =>
    filter ? <FilterBy key="filter" name={name} value={value} onFilter={() => onFilter(filter)} /> : null;
  const context: LogField[] = [
    ...logContext(log),
    ["trace_id", log.trace_id, { trace: log.trace_id }],
    // The span it was logged in, filtered by span_id: (the trace's call tree opens at it).
    // biome-ignore lint/style/useNamingConvention: the search's key, as the query spells it.
    ...(log.span_id ? [["span_id", log.span_id, { span_id: log.span_id }] as LogField] : []),
  ];
  return (
    <LogRecord
      log={log}
      header={
        <>
          <LogSources log={log} onFilter={onFilter} />
          <LoggedIn log={log} />
        </>
      }
      footer={
        <DetailsFooter open={{ label: `Open ${sourceOf(log)}`, link: { href: traceHref(log.trace_id, "logs") } }}>
          <CopyButton text={JSON.stringify(log, null, 2)} label="Copy the record as JSON" />
          {/* The page's address opens this record: the URL keeps it. */}
          <CopyButton text={window.location.href} label="Copy a link to the record" icon="link" />
        </DetailsFooter>
      }
      context={context.map(([name, value, filter]) => ({ name, value, actions: [filterBy(name, value, filter)] }))}
      actions={(name, value) => [
        filterBy(name, value, ownFilter(name, value)),
        name in log.attrs ? <AsColumn key="column" name={name} /> : null,
      ]}
    />
  );
}

/**
 * An issue's title: an error's type in red and its message; another issue's kind in its chip, then the title without
 * it ("N+1" and "50 similar queries · …", as the trace's Issues tab and the issue's page say it). The place it was
 * raised under it.
 */
function IssueTitle({ item }: { item: IssueRow }) {
  const [type, ...message] = item.title.split(": ");
  return (
    <span className="flex flex-col gap-0.5">
      {item.kind === "error" ? (
        <span>
          <strong className="font-semibold text-error">{type}</strong>
          {message.length ? <span>: {message.join(": ")}</span> : null}
        </span>
      ) : (
        <span className="flex items-baseline gap-2">
          <IssueChip kind={item.kind} />
          <span className="min-w-0 font-medium [overflow-wrap:anywhere]">{issueTitle(item.title)}</span>
        </span>
      )}
      {item.culprit ? (
        <Mono className="text-base text-muted-foreground [overflow-wrap:anywhere]">{item.culprit}</Mono>
      ) : null}
    </span>
  );
}

/**
 * An endpoint ("GET /api/posts/{id}") as every list names a request: the method's badge, then its route. A name
 * without a method is the trace's own (a task's), with its kind's badge.
 */
export function EndpointName({
  endpoint,
  kind = "http",
  wrap = false,
}: {
  endpoint: string;
  kind?: TraceSummary["kind"];
  /** In a column of a row that wraps (an issue's): a long route wraps at its slashes, never cut. */
  wrap?: boolean;
}) {
  const { method, path } = requestOf(endpoint, kind);
  if (path !== null && wrap) return <WrappedEndpoint method={method} route={path} />;
  return <SourceCell kind={kind} htmx={null} method={method} path={path} name={endpoint} className="max-w-none" />;
}

/** A request's method and route from its endpoint ("GET /api/posts"); null for a task's or a job's name. */
function requestOf(endpoint: string, kind: TraceSummary["kind"]): { method: string | null; path: string | null } {
  const [method = "", ...route] = endpoint.split(" ");
  return kind === "http" && route.length > 0 ? { method, path: route.join(" ") } : { method: null, path: null };
}

/** A request's method in its badge, then its route wrapped where it must, after a slash first. */
function WrappedEndpoint({ method, route }: { method: string | null; route: string }) {
  return (
    <span className="flex min-w-0 items-start gap-2">
      <MethodBadge method={method} />{" "}
      <Mono className="min-w-0 text-base [overflow-wrap:anywhere]">
        {route.split(/(?<=\/)/).map((part, index) => (
          // biome-ignore lint/suspicious/noArrayIndexKey: the parts of one route never reorder.
          <Fragment key={index}>
            {index > 0 ? <wbr /> : null}
            {part}
          </Fragment>
        ))}
      </Mono>
    </span>
  );
}

/** Where an issue happened: its endpoints, one a line, or the task or job it happened in, how many more. */
function IssuePlaces({ item, entries }: { item: IssueRow; entries: ReadonlyMap<string, TraceSummary> }) {
  const entry = entries.get(item.last_trace_id);
  if (!item.endpoints.length && entry) return <EndpointName endpoint={entry.name} kind={entry.kind} />;
  const shown = item.endpoints.slice(0, 3);
  return (
    <span className="flex flex-col gap-0.5">
      {shown.map((endpoint) => (
        <EndpointName key={endpoint} endpoint={endpoint} wrap={true} />
      ))}
      {item.endpoints.length > shown.length ? (
        <span className="text-base text-muted-foreground">+{item.endpoints.length - shown.length} more</span>
      ) : null}
    </span>
  );
}

/**
 * The task or job each issue without an endpoint happened in, by its latest trace: a task's error names its task
 * where a request's names its endpoint.
 */
function useEntries(items: readonly IssueRow[], source: DataSource): ReadonlyMap<string, TraceSummary> {
  return useSummaries(
    items.filter((item) => !item.endpoints.length).map((item) => item.last_trace_id),
    source,
  );
}

/** Up to three of the values, one a line, and how many more there are. */
function FirstOf({ values, count }: { values: readonly string[]; count: number }) {
  return (
    <span className="flex flex-col gap-0.5">
      {values.slice(0, count).map((value) => (
        <Mono key={value} className="truncate text-base">
          {value}
        </Mono>
      ))}
      {values.length > count ? (
        <span className="text-base text-muted-foreground">+{values.length - count} more</span>
      ) : null}
    </span>
  );
}

function issueColumns(entries: ReadonlyMap<string, TraceSummary>): DataColumn<IssueRow>[] {
  return [
    {
      id: "issue",
      label: "Issue",
      required: true,
      // The title wraps: it is the row's reading.
      className: "whitespace-normal",
      cell: (item) => <IssueTitle item={item} />,
    },
    {
      id: "endpoints",
      label: "Endpoints",
      // Room for a method's badge and a usual path, or a task's name: the issue's own title is the row's reading, and
      // takes the rest.
      width: 17,
      drop: 1,
      // A long route wraps, as the title beside it does: never cut.
      className: "whitespace-normal",
      cell: (item) => <IssuePlaces item={item} entries={entries} />,
    },
    {
      id: "events",
      label: "Events",
      width: 5.75,
      num: true,
      className: "font-semibold",
      cell: (item) => item.occurrences,
    },
    { id: "last", label: "Last seen", width: 7, num: true, className: MUTED, cell: (item) => ago(item.last_seen) },
    {
      id: "first",
      label: "First seen",
      width: 7.25,
      num: true,
      drop: 3,
      className: MUTED,
      cell: (item) => ago(item.first_seen),
    },
  ];
}

export function IssuesTable({ items, source }: { items: readonly IssueRow[]; source: DataSource }) {
  const entries = useEntries(items, source);
  return (
    <DataTable table="issues" columns={issueColumns(entries)}>
      {({ cells }) =>
        items.map((item) => (
          // No coloured edge: every row of these lists is an error or an issue, so an edge on all of them says nothing.
          <Tr key={item.fingerprint} href={href(issueRoute(item.fingerprint, item.kind))}>
            {cells(item)}
          </Tr>
        ))
      }
    </DataTable>
  );
}

const MAIL_COLUMNS: DataColumn<MailRow>[] = [
  {
    id: "subject",
    label: "Subject",
    required: true,
    cell: (mail) => <span className="block truncate font-medium">{mail.subject || "(no subject)"}</span>,
  },
  { id: "to", label: "To", width: 12, drop: 1, cell: (mail) => <FirstOf values={mail.recipients} count={2} /> },
  {
    id: "from",
    label: "From",
    width: 11,
    drop: 2,
    cell: (mail) => <Mono className="text-base text-muted-foreground">{mail.sender ?? "—"}</Mono>,
  },
  {
    id: "source",
    label: "Sent from",
    // A request's method and a long path whole: the subject takes the rest.
    width: 22,
    cell: (mail) => (
      <SourceCell
        kind={mail.trace_kind}
        htmx={mail.trace_htmx}
        method={mail.method}
        path={mail.path}
        name={mail.trace_name}
        className="max-w-none"
      />
    ),
  },
  { id: "when", label: "When", width: 6.5, num: true, className: MUTED, cell: (mail) => ago(mail.time) },
];

export function MailsTable({
  items,
  source,
  open,
  onOpen,
}: {
  items: readonly MailRow[];
  source: DataSource;
  /** The email shown open, by its span, kept in the URL by the page. */
  open: string | null;
  onOpen: (key: string | null) => void;
}) {
  return (
    <DataTable table="mails" columns={MAIL_COLUMNS}>
      {({ cells, span }) =>
        items.map((mail) => (
          <Fragment key={mail.span_id}>
            <Tr
              selected={open === mail.span_id}
              tone={mail.sent === false ? "error" : undefined}
              onClick={() => onOpen(open === mail.span_id ? null : mail.span_id)}
            >
              {cells(mail)}
            </Tr>
            {open === mail.span_id ? (
              <TableRow className="hover:bg-transparent">
                <TableCell colSpan={span} className="bg-muted/40 px-5 py-4 whitespace-normal">
                  <MailPreview mail={mail} source={source} />
                </TableCell>
              </TableRow>
            ) : null}
          </Fragment>
        ))
      }
    </DataTable>
  );
}

/** The message itself lives in its trace: load it and show the sent email. */
function MailPreview({ mail, source }: { mail: MailRow; source: DataSource }) {
  const [span, setSpan] = useState<Span | null | undefined>(undefined);
  useEffect(() => {
    let cancelled = false;
    source.getTrace(mail.trace_id).then(
      (trace) => !cancelled && setSpan(trace?.spans.find((item) => item.id === mail.span_id) ?? null),
      () => !cancelled && setSpan(null),
    );
    return () => {
      cancelled = true;
    };
  }, [mail, source]);
  if (span === undefined) return <p className="text-sm text-muted-foreground">Loading…</p>;
  if (span === null)
    return <p className="text-sm text-muted-foreground">The request that sent it is no longer stored.</p>;
  return (
    // On the cell's edges, as every open row's details: the trace's Emails tab pads the list, a row's cell does here.
    <div className="grid gap-3 [&_.tp-mails]:p-0">
      <MailList spans={[span]} />
      <DetailsFooter open={{ label: "Open request", link: { href: traceHref(mail.trace_id, "tree", mail.span_id) } }} />
    </div>
  );
}

/** TASK / CMD tag where HTTP rows show their method. */
/** What a log line or an email came from: a request (method and path), a task, a job or a websocket. */
function SourceCell({
  kind,
  htmx,
  method,
  path,
  name,
  className,
  compact = false,
}: {
  kind: TraceSummary["kind"];
  htmx: TraceSummary["htmx"];
  method: string | null;
  path: string | null;
  name: string;
  /** `max-w-none` in a column of a fixed width, which holds the limit itself. */
  className?: string;
  /** The size of a dense table's cells (the logs'): the badge and the path at the text's size. */
  compact?: boolean;
}) {
  const operation = graphqlOperation({ kind, name });
  return (
    // A table cell ignores max-width: the cell's content holds the limit, so a long task name truncates.
    <span
      className={cn(
        "flex max-w-[21.25rem] min-w-0 items-center gap-2",
        compact &&
          "gap-1.5 [&_.tp-method]:px-1 [&_.tp-method]:text-2xs [&_[data-slot=badge]]:h-4 light:[&_.tp-method]:px-0",
        className,
      )}
    >
      <SourceBadge kind={kind} graphql={operation !== null} method={method} htmx={htmx} name={name} />
      {/* Read and copied as "GET /books": the gap is the layout's, the space the text's. */}{" "}
      {/* In a dense table, the row's own size: the badge sets the path apart, not a smaller type. A column of
          them is cut at one side, the start, as a task's name always is: every path too. */}
      <SourceText
        kind={kind}
        startCut={compact}
        text={operation ?? sourceText(kind, path, name)}
        className={cn(!compact && "text-base")}
      />
    </span>
  );
}

/** What a source is, at its start: an HTTP request's method, else its kind (a task, a job, a GraphQL operation). */
function SourceBadge({
  kind,
  graphql,
  method,
  htmx,
  name,
}: {
  kind: TraceSummary["kind"];
  graphql: boolean;
  method: string | null;
  htmx: TraceSummary["htmx"];
  name: string;
}) {
  if (graphql) return <KindBadge kind="graphql" />;
  // A page's view or action by what happened (VIEW, CLICK), as its trace's header and the panel say it.
  if (kind === "page") return <MethodBadge method={pageParts(name).badge} />;
  return kind === "http" ? <MethodBadge method={method} htmx={htmx} /> : <KindBadge kind={kind} />;
}

/** A source's text after its badge, one line: a task's name cut at its start, as everywhere a task is named. */
function SourceText({
  kind,
  text,
  className,
  startCut = false,
}: {
  kind: TraceSummary["kind"];
  text: string;
  className?: string | undefined;
  /** Cut at the start whatever it is: a column of sources cut at one side. */
  startCut?: boolean;
}) {
  if (kind === "task" || startCut) return <TaskName name={text} className={className} />;
  return <Mono className={cn("truncate", className)}>{text}</Mono>;
}

/** A source's text: a request's path, a WebSocket's without its "WS ", anything else its name. */
function sourceText(kind: TraceSummary["kind"], path: string | null, name: string): string {
  if (kind === "http") return requestPath({ name, path });
  if (kind === "page") return pageText(name);
  return kind === "websocket" ? name.replace(/^WS /, "") : name;
}

/** A page's view or action after its badge, as its header says it: `"Delete" · /books`. */
function pageText(name: string): string {
  const { label, page } = pageParts(name);
  return page ? `${label} · ${page}` : label;
}

/** A name in a list's main column: one line, cut short with an ellipsis. */
const nameCell = (name: string) => <Mono className="block truncate">{name}</Mono>;

/**
 * A name beside a row's own (a queue, an operation's type, a job's source, what ran a task) in its own case, one quiet
 * tag for all of them. The upper-case words are a trace's kind and a request's method; a state is a status's shape.
 */
function NameTag({ children }: { children: ReactNode }) {
  return <NeutralTag>{children}</NeutralTag>;
}

function taskColumns(items: readonly TaskRow[]): DataColumn<TaskRow>[] {
  return [
    { id: "task", label: "Task", required: true, cell: (item) => <TaskName name={item.task} /> },
    {
      id: "system",
      label: "System",
      width: 7.5,
      fixed: true,
      drop: 2,
      cell: (item) => <NameTag>{taskSystem(item.system)}</NameTag>,
    },
    { id: "runs", label: "Runs", width: 5, num: true, cell: (item) => item.runs },
    {
      id: "failed",
      label: "Failed",
      width: 5.5,
      num: true,
      className: (item) => errorCount(item.failures),
      cell: (item) => item.failures || "—",
    },
    {
      id: "retried",
      label: "Retried",
      width: 6,
      num: true,
      drop: 1,
      className: (item) => warnCount(item.retries),
      cell: (item) => item.retries || "—",
    },
    p95Column(items),
    {
      id: "wait",
      label: "Queue wait p95",
      width: 9.25,
      num: true,
      drop: 3,
      className: (item) => (item.wait_p95 === null ? MUTED : undefined),
      cell: (item) => (item.wait_p95 === null ? "eager" : duration(item.wait_p95)),
    },
    {
      id: "queues",
      label: "Queues",
      width: 11.25,
      drop: 4,
      // In the menu, not on screen: the Queue filter says them, and the task's name keeps the room.
      hidden: true,
      cell: (item) => (
        <span className="flex gap-1">
          {item.queues.map((queue) => (
            <NameTag key={queue}>{queue}</NameTag>
          ))}
        </span>
      ),
    },
    lastColumn<TaskRow>(),
  ];
}

export function TasksTable({ items, slower }: { items: readonly TaskRow[] } & Over) {
  const share = shareOf<TaskRow>(
    slower,
    ["run", "runs"],
    (item) => item.runs,
    (item) => item.all_runs,
  );
  return (
    <DataTable table="tasks" columns={withShare(taskColumns(items), share)}>
      {({ cells }) =>
        items.map((item) => (
          <Tr
            key={item.task}
            tone={countTone(item.failures, item.with_issues)}
            href={href(groupRoute("tasks", item.task))}
          >
            {cells(item)}
          </Tr>
        ))
      }
    </DataTable>
  );
}

/**
 * A GraphQL operation's name, or "anonymous" when the client sent none. A row with no type ran no operation (a
 * document that didn't parse): what the SDK named it instead (`syntax error`).
 */
function OperationName({ item }: { item: GraphqlRow }) {
  if (item.name) return nameCell(item.name);
  if (!item.type) {
    return (
      <span className="text-muted-foreground italic" title="No operation: the document didn't parse">
        {item.operation}
      </span>
    );
  }
  return (
    <span className="text-muted-foreground italic" title="The client sent no operationName">
      anonymous
    </span>
  );
}

function graphqlColumns(items: readonly GraphqlRow[]): DataColumn<GraphqlRow>[] {
  return [
    {
      id: "type",
      label: "Type",
      // The widest type, `subscription`, whole, with room for how fonts render on other systems.
      width: 10.5,
      fixed: true,
      cell: (item) => (item.type ? <NameTag>{item.type}</NameTag> : null),
    },
    { id: "operation", label: "Operation name", required: true, cell: (item) => <OperationName item={item} /> },
    { id: "calls", label: "Calls", width: 5.25, num: true, cell: (item) => item.calls },
    {
      id: "errors",
      label: "Errors",
      width: 6,
      num: true,
      className: (item) => errorCount(item.errors),
      cell: (item) => item.errors || "—",
    },
    p95Column(items),
    { id: "p50", label: "p50", width: 6.5, num: true, drop: 3, cell: (item) => duration(item.p50) },
    { id: "queries", label: "Queries / call", width: 9, num: true, drop: 4, cell: (item) => item.avg_queries },
    lastColumn(),
  ];
}

export function GraphqlTable({ items, slower }: { items: readonly GraphqlRow[] } & Over) {
  const share = shareOf<GraphqlRow>(
    slower,
    ["operation", "operations"],
    (item) => item.calls,
    (item) => item.all_calls,
  );
  return (
    <DataTable table="graphql" columns={withShare(graphqlColumns(items), share)}>
      {({ cells }) =>
        items.map((item) => (
          <Tr
            key={item.operation}
            tone={countTone(item.errors, item.with_issues)}
            href={href(groupRoute("graphql", item.operation))}
          >
            {cells(item)}
          </Tr>
        ))
      }
    </DataTable>
  );
}

const JOB_SOURCES: Record<string, string> = { "manage.py": "manage.py", custom: "tracepanel.trace" };

/** A row of a list grouped by name (jobs, RPC methods): its name, a badge, how often it ran, failures and time. */
type NamedRow = Pick<JobRow, "failures" | "with_issues" | "p95" | "last_seen"> & {
  name: string;
  /** The first two cells, when not the name and a badge (a page and the action on it). */
  label?: ReactNode;
  badge: ReactNode;
  count: number;
  /** Queries per run or call, calls per page view. */
  average: number;
  /** How many it has without Slower than: null without it. */
  all: number | null;
};

/** A named row's badge: a string as a name's tag, a node (a page's action) as it is. */
function NamedBadge({ badge }: { badge: ReactNode }) {
  return typeof badge === "string" ? <NameTag>{badge}</NameTag> : badge;
}

function namedColumns(head: [string, string, string, string], items: readonly NamedRow[]): DataColumn<NamedRow>[] {
  return [
    { id: "name", label: head[0], required: true, cell: (item) => item.label ?? nameCell(item.name) },
    { id: "badge", label: head[1], width: 11, cell: (item) => <NamedBadge badge={item.badge} /> },
    { id: "count", label: head[2], width: 5.5, num: true, cell: (item) => item.count },
    {
      id: "failed",
      label: "Failed",
      width: 5.5,
      num: true,
      className: (item) => errorCount(item.failures),
      cell: (item) => item.failures || "—",
    },
    p95Column(items),
    { id: "average", label: head[3], width: 8.75, num: true, drop: 3, cell: (item) => item.average },
    lastColumn(),
  ];
}

function NamedTable({
  section,
  head,
  items,
  noun,
  slower,
}: {
  section: "jobs" | "rpc" | "pages";
  /** Column titles: the name, the badge, the count, the queries. */
  head: [string, string, string, string];
  items: readonly NamedRow[];
  /** What its count counts, as its share of slow ones says it. */
  noun: Noun;
} & Over) {
  const share = shareOf<NamedRow>(
    slower,
    noun,
    (item) => item.count,
    (item) => item.all,
  );
  return (
    <DataTable table={section} columns={withShare(namedColumns(head, items), share)}>
      {({ cells }) =>
        items.map((item) => (
          <Tr
            key={item.name}
            tone={countTone(item.failures, item.with_issues)}
            href={href(groupRoute(section, item.name))}
          >
            {cells(item)}
          </Tr>
        ))
      }
    </DataTable>
  );
}

export function JobsTable({ items, slower }: { items: readonly JobRow[] } & Over) {
  const rows = items.map((item) => ({
    ...item,
    name: item.job,
    badge: JOB_SOURCES[item.source] ?? item.source,
    count: item.runs,
    average: item.avg_queries,
    all: item.all_runs,
  }));
  return (
    <NamedTable
      section="jobs"
      head={["Job", "Source", "Runs", "Queries / run"]}
      items={rows}
      noun={["run", "runs"]}
      slower={slower}
    />
  );
}

export function RpcTable({ items, slower }: { items: readonly RpcRow[] } & Over) {
  const rows = items.map((item) => ({
    ...item,
    name: item.rpc,
    badge: item.system ?? "rpc",
    count: item.calls,
    average: item.avg_queries,
    all: item.all_calls,
  }));
  return (
    <NamedTable
      section="rpc"
      head={["Method", "System", "Calls", "Queries / call"]}
      items={rows}
      noun={["call", "calls"]}
      slower={slower}
    />
  );
}

/** What a row of Pages is: a page's view, or an action on it with what started it (click "Save"). */
function PageAction({ item }: { item: PageRow }) {
  if (!item.action) return <span className="text-muted-foreground">view</span>;
  return (
    <span className="block truncate">
      <span className="mr-2 inline-flex align-middle">
        <MethodBadge method={item.trigger ?? "action"} />
      </span>
      {item.action.replace(/^(click|submit) /, "")}
    </span>
  );
}

/**
 * Pages and what is done on them: a page's views (its load, an SPA's route change), then its actions (a click or a
 * submit that called the API, background calls nobody started); the path once, the actions under it.
 */
export function PagesTable({ items, slower }: { items: readonly PageRow[] } & Over) {
  const rows = items.map((item, index) => ({
    ...item,
    label: (
      <Mono className={cn("block truncate", items[index - 1]?.page === item.page && "text-muted-foreground/50")}>
        {item.page}
      </Mono>
    ),
    badge: <PageAction item={item} />,
    average: item.avg_calls,
    all: item.all_count,
  }));
  return (
    <NamedTable
      section="pages"
      head={["Page", "Action", "Count", "Calls each"]}
      items={rows}
      noun={["view", "views"]}
      slower={slower}
    />
  );
}

function websocketColumns(items: readonly WebsocketRow[]): DataColumn<WebsocketRow>[] {
  return [
    { id: "consumer", label: "Consumer", required: true, cell: (item) => nameCell(item.consumer) },
    { id: "connections", label: "Connections", width: 9, num: true, cell: (item) => item.connections },
    { id: "received", label: "Received", width: 7, num: true, drop: 3, cell: (item) => item.received },
    {
      id: "delivered",
      label: "From layer",
      width: 8.25,
      num: true,
      drop: 2,
      className: (item) => (item.delivered ? undefined : MUTED),
      cell: (item) => item.delivered || "—",
    },
    {
      id: "errors",
      label: "Errors",
      width: 6,
      num: true,
      className: (item) => errorCount(item.errors),
      cell: (item) => item.errors || "—",
    },
    p95Column(items, "Handler p95"),
    {
      id: "paths",
      label: "Paths",
      width: 10,
      drop: 4,
      cell: (item) => <Mono className="block truncate text-muted-foreground">{item.paths.join(", ")}</Mono>,
    },
    lastColumn(),
  ];
}

export function WebsocketsTable({ items, slower }: { items: readonly WebsocketRow[] } & Over) {
  const share = shareOf<WebsocketRow>(
    slower,
    ["connection", "connections"],
    (item) => item.connections,
    (item) => item.all_connections,
  );
  return (
    <DataTable table="websockets" columns={withShare(websocketColumns(items), share)}>
      {({ cells }) =>
        items.map((item) => (
          <Tr
            key={item.consumer}
            tone={countTone(item.errors, item.with_issues)}
            href={href(groupRoute("websockets", item.consumer))}
          >
            {cells(item)}
          </Tr>
        ))
      }
    </DataTable>
  );
}

/** How a task run ended, where requests show their status code; or where a task in flight is. */
export function TaskState({ state }: { state: string }) {
  return <StateBadge state={state} />;
}
