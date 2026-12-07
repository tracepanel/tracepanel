import {
  ArrowUpRightIcon,
  BoxIcon,
  BugIcon,
  CableIcon,
  CircleAlertIcon,
  CompassIcon,
  DatabaseIcon,
  FlameIcon,
  GlobeIcon,
  ListChecksIcon,
  ListIcon,
  ListTreeIcon,
  ScrollTextIcon,
  TerminalIcon,
  TriangleAlertIcon,
  ZapIcon,
} from "lucide-react";
import { type ComponentProps, type ReactNode, useCallback, useEffect, useMemo, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { AgentNotes } from "./AgentNotes";
import { AppDetails, appSaidAnything } from "./AppDetails";
import { appWarnings, warningsTone } from "./AppWarnings";
import { Beside } from "./beside";
import { CallMap } from "./CallMap";
import { type ProfilesIn, rowKind, type TraceProfileOpener } from "./CallRowParts";
import type { Explain, ExplainOf } from "./CallTable";
import { ScopedCalls, ScopedIssues } from "./ChainTabs";
import { Button } from "./components/ui/button";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "./components/ui/dropdown-menu";
import { HiddenColumns } from "./DataTable";
import { ErrorView } from "./ErrorView";
import { duration, since } from "./format";
import { HeadFacts } from "./HeadFacts";
import { Hint } from "./Hint";
import { useMenuOpen } from "./hooks/useCloseOnBlur";
import { type TraceScope, useTraceScope } from "./hooks/useTraceChain";
import { IssueList } from "./IssueList";
import { ClockIcon } from "./icons";
import { RunningMark } from "./LiveMarks";
import { LogsPane } from "./LogList";
import { addedUp, groupNoun, onTheClock } from "./lib/calls";
import { callsOfTab } from "./lib/callTabs";
import { chainScope, whoseOwn } from "./lib/chainCounts";
import type { ChainWaiting } from "./lib/chainRows";
import { isTyping } from "./lib/keys";
import { pageParts, redirectedFrom, redirectNote } from "./lib/page";
import { plural } from "./lib/plural";
import {
  type Member,
  type SpanScope,
  scopedErrors,
  scopedIssues,
  scopedSpans,
  scopeWindow,
  stripTraceOf,
} from "./lib/scope";
import { type Slice, stretchText } from "./lib/slice";
import { callsTime } from "./lib/split";
import { useViewMemory, VIEW_KEYS, type ViewMemory, type ViewMemoryHeld, ViewMemoryScope } from "./lib/viewMemory";
import { linkProps, opensTraces, openTraceAt, type TraceLinks } from "./links";
import { ProfileTab } from "./ProfileView";
import {
  HopName,
  KindBadge,
  KindWords,
  RoutePath,
  StatusBadge,
  TraceBadge,
  WATERFALL_KINDS,
  WaitingIcon,
} from "./primitives";
import { RequestInfo } from "./RequestInfo";
import { Queries } from "./RunChips";
import { UnderThis, underCounts } from "./ScopeBar";
import { sqlKey } from "./SqlList";
import { type SystemCalls, systemCalls, systemOfIssue } from "./systemCalls";
import { Tabs } from "./Tabs";
import { type MarkTarget, TimeStrip } from "./Timeline";
import { SliceScope } from "./TimeSlice";
import { HeadingTitle, heading, htmxOf, outcomeOf } from "./TraceHeading";
import { CompactChips } from "./TraceList";
import type { App, Chain, Issue, IssueKind, Related, Trace, TraceError } from "./types";
import { UntracedCalls } from "./Untraced";

export type TabId = "request" | "app" | "tree" | "issues" | "sql" | "cache" | "http" | "logs" | "error" | "profile";

/** A way out of this trace that the page itself doesn't show: its group, its issues, what ran around it. */
export interface ExploreItem {
  label: string;
  hint: string;
  icon: "group" | "issue" | "logs";
  /** Where it leads, as a link (Cmd-click opens a new tab); without it, `onSelect` acts. */
  href?: string | undefined;
  onSelect?: (() => void) | undefined;
}

const EXPLORE_ICONS = { group: ListIcon, issue: CircleAlertIcon, logs: ScrollTextIcon };

/**
 * What could be better in the request (N+1, slow SQL, htmx…). Errors are kept with the issues for grouping, but a
 * trace shows its exception on the Error tab only.
 */
function findingsOf(trace: Trace): Trace["issues"] {
  return trace.issues.filter((issue) => issue.kind !== "error");
}

/**
 * The systems a request is most often opened for get a tab each: its SQL, its cache and its HTTP calls. The others
 * (Redis used directly, MongoDB, a broker…) are in the call tree, and the console has a page for each.
 */
type CallsTabId = "sql" | "cache" | "http";
const CALLS_TABS: readonly { id: CallsTabId; system: string; label: string; icon: typeof GlobeIcon }[] = [
  { id: "sql", system: "sql", label: "DB", icon: DatabaseIcon },
  { id: "cache", system: "cache", label: "Cache", icon: ZapIcon },
  // HTTP calls are spans of kind `http.client`.
  { id: "http", system: "http.client", label: "HTTP calls", icon: ArrowUpRightIcon },
];

function isCallsTab(tab: string | undefined): tab is CallsTabId {
  return CALLS_TABS.some((each) => each.id === tab);
}

/** The tab a system's calls are listed in, if it has one. */
function tabOfSystem(system: string | undefined): CallsTabId | undefined {
  return CALLS_TABS.find((each) => each.system === system)?.id;
}

/** The calls each of those tabs lists, by its id: only the systems the request called. */
function callsByTab(trace: Trace): Partial<Record<CallsTabId, SystemCalls>> {
  return Object.fromEntries(
    systemCalls(trace).flatMap((each) => {
      const tab = tabOfSystem(each.key);
      return tab ? [[tab, each]] : [];
    }),
  );
}

/** The tabs a trace shows only when it has something for them (issues, an error, SQL, the cache, HTTP calls). */
const OPTIONAL_TABS: Partial<Record<TabId, (trace: Trace, app?: App | null) => boolean>> = {
  // The app's own, in the panel: when it said anything about itself.
  app: (_trace, app) => appSaidAnything(app),
  issues: (trace) => findingsOf(trace).length > 0,
  error: (trace) => trace.errors.length > 0,
  sql: (trace) => callsByTab(trace).sql !== undefined,
  cache: (trace) => callsByTab(trace).cache !== undefined,
  http: (trace) => callsByTab(trace).http !== undefined,
  profile: (trace) => trace.profile !== undefined,
};

function hasTab(trace: Trace, tab: TabId | undefined, app?: App | null): tab is TabId {
  if (tab === undefined) return false;
  return OPTIONAL_TABS[tab]?.(trace, app) ?? true;
}

/** The App tab's content: the app's settings and versions, when it said them. */
function AppPane({ open, app, links }: { open: boolean; app: App | null | undefined; links: TraceLinks | undefined }) {
  if (!open || !appSaidAnything(app)) return null;
  return (
    <div className="@container p-4">
      <AppDetails app={app} links={links} />
    </div>
  );
}

/**
 * The tabs that list spans, over the trace's scope (its chain of calls, or what is under a row): SQL with its plans,
 * the cache's and HTTP calls grouped by what they repeat.
 */
function SpanLists({ active, ...props }: { active: TabId } & Omit<ComponentProps<typeof ScopedCalls>, "tab">) {
  if (!isCallsTab(active)) return null;
  return <ScopedCalls key={active} tab={active} {...props} />;
}

/** The Issues tab: the trace's own, or, over a chain of calls or under a row, the scope's with their apps. */
function IssuesPane({
  open,
  chain,
  findings,
  links,
  onShowSpans,
  onShowRows,
  spansNoun,
}: {
  open: boolean;
  chain: TraceScope;
  findings: readonly Issue[];
  links: TraceLinks | undefined;
  onShowSpans: (ids: readonly string[]) => void;
  onShowRows: (ids: readonly string[]) => void;
  spansNoun: (issue: Issue) => string;
}) {
  if (!open) return null;
  if (isAlone(chain)) {
    return <IssueList issues={findings} onShowSpans={onShowSpans} spansNoun={spansNoun} links={links} />;
  }
  return <ScopedIssues chain={chain} links={links} onShowRows={onShowRows} />;
}

/** A trace with no traces down its calls, and nothing under a row asked for: its tabs list its own. */
function isAlone(chain: TraceScope): boolean {
  return chain.members.length < 2 && chain.scope === null;
}

/** The issues of the trace's chain the Issues tab counts: what could be better, the chain's N+1 across apps too. */
function chainFindings(chain: TraceScope, findings: readonly Issue[]): readonly Issue[] {
  if (isAlone(chain)) return findings;
  return scopedIssues(chain.members, null, chain.chainIssues).filter((issue) => issue.kind !== "error");
}

/** Each issue's kind by its spans, in every trace of the chain: the lists mark the calls an issue points at. */
function issuesBySpan(chain: TraceScope): Map<string, IssueKind> {
  const map = new Map<string, IssueKind>();
  const issues = [...chain.members.flatMap((member) => member.trace.issues), ...chain.chainIssues];
  for (const issue of issues) {
    for (const id of issue.span_ids) {
      // An N+1 says more of a call than that it was slow.
      if (map.get(id) !== "n+1") map.set(id, issue.kind);
    }
  }
  for (const id of queriesOfCrossAppRepeats(chain)) map.set(id, "n+1");
  return map;
}

/**
 * The queries an N+1 across apps repeats. The issue names the calls (one per item); the query each of them ran in
 * the app that served it is the one found once per call.
 */
function queriesOfCrossAppRepeats(chain: TraceScope): string[] {
  return chain.chainIssues
    .filter((issue) => issue.kind === "n+1")
    .flatMap((issue) => {
      const calls = new Set(issue.span_ids.map(String));
      const byQuery = new Map<string, string[]>();
      for (const member of chain.members) {
        if (member.via === null || !calls.has(String(member.via))) continue;
        for (const span of member.trace.spans) {
          if (span.kind !== "sql") continue;
          byQuery.set(sqlKey(span), [...(byQuery.get(sqlKey(span)) ?? []), span.id]);
        }
      }
      return [...byQuery.values()].filter((ids) => ids.length === calls.size).flat();
    });
}

/** The app a trace says it is (its `service.name`), "" where it says none. */
function serviceName(trace: Trace): string {
  const service = trace.attrs["service.name"];
  return typeof service === "string" ? service : "";
}

/**
 * EXPLAIN for a query of any trace of the chain, by the app of the trace it is in (`explainOf`): none where no app of
 * the chain runs it; `can` says which queries' apps do.
 */
function chainExplain(chain: TraceScope, explainOf: ExplainOf): Explain | undefined {
  const by = new Map(chain.members.map((member) => [member.id, explainOf(member.trace)]));
  if (![...by.values()].some(Boolean)) return undefined;
  const ownerOf = (span: string) => chain.members.find((member) => member.trace.spans.some((each) => each.id === span));
  const explain: Explain = (span, analyze) => {
    const run = by.get(ownerOf(span)?.id ?? "");
    return run ? run(span, analyze) : Promise.reject(new Error("This query's app doesn't run EXPLAIN."));
  };
  explain.can = (span) => by.get(ownerOf(span)?.id ?? "") !== undefined;
  return explain;
}

/** What an issue's spans are called on its Show button: "queries", "HTTP calls", by the kind of its first span. */
function nounsOf(trace: Trace): (issue: Issue) => string {
  const byId = new Map(trace.spans.map((span) => [span.id, span]));
  return (issue) => groupNoun(byId.get(String(issue.span_ids[0])), issue.count);
}

/** A tab for a list, when the list has anything. */
function tabIfAny<T>(items: readonly unknown[], tab: T): T[] {
  return items.length > 0 ? [tab] : [];
}

/** Where an issue's spans are listed: the tab of their system, if it has one, else the call tree. */
function tabOfSpans(trace: Trace, ids: readonly string[]): TabId {
  return tabOfSystem(systemOfIssue(trace, ids[0])) ?? "tree";
}

const KIND_ICONS: Record<string, typeof GlobeIcon> = {
  http: GlobeIcon,
  task: ListChecksIcon,
  command: TerminalIcon,
  websocket: CableIcon,
};

// A command is a job wherever the console names it: the sidebar, its badge (JOB) and its first tab.
const KIND_LABELS: Record<string, string> = { task: "Task", command: "Job", websocket: "WebSocket" };

/** What the first tab is named after: a browser's view or action as the list names it (View, Click), else its kind. */
function tabLabel(trace: Trace): string {
  if (trace.kind !== "page") return KIND_LABELS[trace.kind] ?? "Request";
  const badge = pageParts(trace.name).badge;
  return badge.charAt(0) + badge.slice(1).toLowerCase();
}

/**
 * A system's tab, when the request called it: how many calls, and how long they took on the clock (calls side by
 * side, as a chain's 36 calls to another app run, counted once); what they add up to in its tooltip.
 */
function callsTabs(
  calls: Partial<Record<CallsTabId, SystemCalls>>,
  trace: Trace,
  /** Beside the tree, the marks that raise a tab's count: its calls in an N+1. */
  marks?: ReadonlyMap<string, IssueKind> | undefined,
) {
  // The chain's count, its own among them in the count's tooltip: a view's 23 HTTP calls are its 3 and its apps' 20.
  const own = callsByTab(trace);
  return CALLS_TABS.flatMap(({ id, label, icon: Icon }) => {
    const of = calls[id];
    if (!of) return [];
    const timed = of.total > 0;
    // Its time on the clock as the strip says it (the trace's queries are its Database), what they add up to apart.
    const detail = timed ? callsTime(trace, of.spans) : undefined;
    const detailTitle = timed ? addedUp(of.total, onTheClock(of.spans)) : undefined;
    const mine = own[id]?.spans.length ?? 0;
    const hint = mine < of.spans.length ? chainScope(id, of.spans.length, mine, whoseOwn(trace.kind)) : undefined;
    const repeats = marks && of.spans.some((span) => marks.get(span.id) === "n+1");
    return [
      {
        id,
        label,
        icon: <Icon />,
        count: of.spans.length,
        detail,
        detailTitle,
        hint,
        ...(repeats ? { tone: "warn" as const } : {}),
      },
    ];
  });
}

/** The App tab, when the app said anything about itself. */
function appTab(app: App | null | undefined) {
  if (!appSaidAnything(app)) return [];
  // What is wrong with the app, counted on its tab: none, no count.
  const warnings = appWarnings(app);
  const count = warnings.length ? { count: warnings.length, tone: warningsTone(warnings) } : {};
  return [{ id: "app" as const, label: "App", icon: <BoxIcon />, ...count }];
}

const SHORT_TABS: Readonly<Record<string, string>> = { sql: "Queries", http: "HTTP" };

/** A tab where the details are narrow: its name in short, no time beside its count. */
function shortTab<T extends { id: string; label: string; detail?: unknown }>(tab: T): T {
  const { detail: _detail, ...rest } = tab;
  return { ...rest, label: SHORT_TABS[tab.id] ?? tab.label } as T;
}

/** The trace's tabs, in the order they show: each list's only when it has anything. */
function traceTabs({
  trace,
  errors,
  outcome,
  findings,
  calls,
  app,
  logs,
  profiled,
  waterfall = false,
  issueBySpan,
}: {
  waterfall?: boolean;
  issueBySpan?: ReadonlyMap<string, IssueKind> | undefined;
  trace: Trace;
  /** The errors it shows: the trace's, or its chain's down its calls (scopedErrors). */
  errors: readonly TraceError[];
  outcome: ReactNode;
  findings: readonly Issue[];
  calls: Partial<Record<CallsTabId, SystemCalls>>;
  app: App | null | undefined;
  /** How many records the trace's chain of calls has: its own and those of the traces down its calls. */
  logs: number;
  /** Whether the trace or a trace down its calls was profiled. */
  profiled: boolean;
}) {
  const KindIcon = KIND_ICONS[trace.kind] ?? GlobeIcon;
  return [
    {
      id: "request" as const,
      label: tabLabel(trace),
      icon: <KindIcon />,
      // How it went and how long it took, on the tab that describes it: no separate metrics line.
      ...(waterfall ? {} : { badge: outcome, detail: duration(trace.duration) }),
    },
    // Second, but open by default: the call tree is where a slow or failing request is explained.
    { id: "tree" as const, label: waterfall ? "Details" : "Call tree", icon: <ListTreeIcon /> },
    // What failed comes before what could be better.
    ...tabIfAny(errors, {
      id: "error" as const,
      label: "Error",
      icon: <BugIcon />,
      count: errors.length,
      tone: "error" as const,
    }),
    ...tabIfAny(findings, {
      id: "issues" as const,
      label: "Issues",
      icon: <TriangleAlertIcon />,
      count: findings.length,
      tone: "warn" as const,
    }),
    // What a request is most often opened for: its SQL, cache and HTTP calls, and its logs when it wrote any.
    ...(waterfall ? callsTabs(calls, trace, issueBySpan).map(shortTab) : callsTabs(calls, trace)),
    ...(logs > 0 ? [{ id: "logs" as const, label: "Logs", icon: <ScrollTextIcon />, count: logs }] : []),
    // Recorded only when asked for: where the time went in code.
    ...(profiled ? [{ id: "profile" as const, label: "Profile", icon: <FlameIcon /> }] : []),
    // Last: the app that served it, its settings and versions, when its SDK says them. About the app, not this request.
    ...appTab(app),
  ];
}

/** Explore on its own before the host's buttons, or wherever the host's function puts it among them. */
function placeExplore(
  explore: ReactNode,
  actions: TraceViewProps["actions"],
): { explore: ReactNode; actions: ReactNode } {
  return typeof actions === "function" ? { explore: null, actions: actions(explore) } : { explore, actions };
}

/**
 * Which tab shows for the row picked: a row with more under it opens on what is wrong there, a single call on its own
 * details, the root on its error, its issues or its request. A tab the row has nothing for gives way to its details.
 */
function useWaterfallTabs(
  waterfall: boolean,
  trace: Trace,
  chain: TraceScope,
  tabs: readonly { id: TabId }[],
  active: TabId,
  setActive: (tab: TabId) => void,
) {
  useEffect(() => {
    if (waterfall && !tabs.some((tab) => tab.id === active)) setActive(tabs[0]?.id ?? "tree");
  }, [waterfall, tabs, active, setActive]);
  return (scope: SpanScope | null) => {
    chain.setScope(scope);
    // The tab stays as rows are picked, as long as the row has it; a failed record's own row says its error.
    if (!scope && trace.errors.length > 0) setActive("error");
    // A code or wait row is its stretch of the profile, where its trace has one.
    const at = scope?.at;
    if (at && chain.members.some((member) => member.id === at.trace && member.trace.profile)) setActive("profile");
  };
}

/** Findings of a group of calls, never of one of them. */
const REPEATS: ReadonlySet<string> = new Set(["n+1", "duplicates"]);

/** A row's tabs: nothing about the whole request or its app, and none at all for a row with nothing under it. */
function tabsOfRow<T extends { id: string; label: string; icon?: unknown }>(
  tabs: readonly T[],
  chain: TraceScope,
): readonly T[] {
  const scope = chain.scope;
  if (!scope) return wholeRecordTabs(tabs);
  // A code or wait row: what it is, and its profile where its trace has one.
  const at = scope.at;
  if (at) {
    const profiled = chain.members.some((member) => member.id === at.trace && member.trace.profile);
    return tabs.filter((tab) => tab.id === "tree" || (profiled && tab.id === "profile"));
  }
  // A row whose trace was profiled keeps its Profile, however little else it has.
  const profiled = chain.members.some((member) => scope.targets.includes(member.id) && member.trace.profile);
  if (isLeafRow(chain, scope)) return tabs.filter((tab) => tab.id === "tree" || (profiled && tab.id === "profile"));
  // One call with nothing under it (a query): its own Details, and its findings, error and logs where it has them; a list of
  // it alone, or a profile of its few ms, says nothing more.
  if (scopedSpans(chain.members, scope, () => true).length <= 1) {
    // A repeat (an N+1, a duplicate) is its group's: one of its calls has only what is its own.
    const own = scopedIssues(chain.members, scope, chain.chainIssues).some((issue) => !REPEATS.has(issue.kind));
    return tabs.filter((tab) => ["tree", "error", "logs"].includes(tab.id) || (own && tab.id === "issues"));
  }
  return tabs.filter((tab) => tab.id !== "request" && tab.id !== "app");
}

/** A trace's errors and its chain's, under the row picked (scopedErrors); a trace alone, its own. */
function errorsOf(trace: Trace, chain: TraceScope): readonly TraceError[] {
  return chain.members.length > 0 ? scopedErrors(chain.members, chain.scope) : trace.errors;
}

/** The record's own row: its one Details tab is what it was, the request's or the page's. */
function wholeRecordTabs<T extends { id: string; label: string; icon?: unknown }>(tabs: readonly T[]): readonly T[] {
  const tree = tabs.find((tab) => tab.id === "tree");
  return tabs
    .filter((tab) => tab.id !== "tree")
    .map((tab) => (tab.id === "request" ? { ...tab, label: "Details", icon: tree?.icon } : tab));
}

function isLeafRow(chain: TraceScope, scope: SpanScope): boolean {
  return (
    scopedSpans(chain.members, scope, () => true).length <= 1 &&
    chain.scoped.length === 0 &&
    scopedIssues(chain.members, scope, chain.chainIssues).length === 0
  );
}

/** The record's findings, on its open row as on its closed one. */
function RecordIssues({ issues }: { issues: readonly { kind: IssueKind }[] }) {
  const found = issues.filter((issue) => issue.kind !== "error");
  return <CompactChips kinds={found.map((issue) => issue.kind)} issues={found.length} />;
}

/** The rows here, among the tab's; the details and their tabs beside them, Explore among the panel's buttons. */
// Beside the tree: no start (the tree's bars say when). A calls tab's Share stays: its bars say which rows are most of
// the time, and go first when the panel is narrow.
const DETAILS_HIDES: ReadonlySet<string> = new Set(["start", "logger"]);

/** What is selected and how long it took: the row itself may be scrolled away, or have come from a link. */
function RowTitle({ chain, scope }: { chain: TraceScope; scope: SpanScope }) {
  const [from, to] = scopeWindow(chain.members, scope);
  // A code or wait row's time is its stretches', not its span's.
  const took = scope.at ? scope.at.windows.reduce((sum, [start, end]) => sum + end - start, 0) : to - from;
  const kind = scope.at?.kind ?? scopeKind(chain.members, scope);
  return (
    <h3 className="tp-details-title">
      {/* As its row says it: a merged call by itself and its app's chip, no kind (its row has none). */}
      {kind && !scope.hop ? <KindBadge kind={kind} muted={true} className="tp-map-kind" /> : null}
      {scope.hop ? (
        <span className="tp-details-name tp-details-hop">
          <HopName call={scope.hop.call} app={scope.hop.app} runtime={scope.hop.runtime} />
        </span>
      ) : (
        <span className="tp-details-name">{scope.label}</span>
      )}
      {scope.moment ? (
        // A record or an error is a moment, not a stretch: when, as its row says it.
        <span className="tp-details-took" title={`Logged ${since(scope.moment.time, scope.moment.start)}`}>
          <ClockIcon />+{duration(Math.max(scope.moment.time - scope.moment.start, 0))}
        </span>
      ) : (
        <span className="tp-details-took">
          <ClockIcon />
          {duration(took)}
        </span>
      )}
    </h3>
  );
}

/** What the view is at: its tab, the rows focused, what its parts remember, the tree's row, the details' slot. */
function useViewState(
  trace: Trace,
  {
    initialTab,
    preferredTab,
    app,
    onTabShown,
    initialMemory,
    onMemoryChange,
    initialSpan,
  }: Pick<
    TraceViewProps,
    "initialTab" | "preferredTab" | "app" | "onTabShown" | "initialMemory" | "onMemoryChange" | "initialSpan"
  >,
) {
  const [active, setActive] = useState<TabId>(() => firstTab(trace, initialTab, preferredTab, app));
  useTabShown(active, onTabShown);
  const spansNoun = useMemo(() => nounsOf(trace), [trace]);
  const [focus, setFocus] = useState<ReadonlySet<string> | undefined>(undefined);
  // What the view's parts remember (the row selected, the rows folded, the Profile tab's choices), for Back.
  const memory = useViewMemory(initialMemory, onMemoryChange);
  const [treeSpan, setTreeSpan] = useTreeSpan(memory, initialSpan);
  const [detailsSlot, setDetailsSlot] = useState<HTMLElement | null>(null);
  return { active, setActive, spansNoun, focus, setFocus, memory, treeSpan, setTreeSpan, detailsSlot, setDetailsSlot };
}

/**
 * The trace's chain of calls, and what of it the tabs list (all of it, or what is under a row of the call tree):
 * its findings, the row a trace picked from outside hangs under, each query's EXPLAIN by the app of its trace.
 */
function useTraceChain(
  trace: Trace,
  {
    related,
    loadChain,
    initialUnder,
    beside,
    waterfall,
    onExplain,
    explainIn,
    memory,
    setTreeSpan,
  }: Pick<TraceViewProps, "related" | "loadChain" | "initialUnder" | "onExplain" | "explainIn"> & {
    beside: BesideParts;
    waterfall: boolean;
    memory: ReturnType<typeof useViewMemory>;
    setTreeSpan: (span: string | undefined) => void;
  },
) {
  const findings = useMemo(() => findingsOf(trace), [trace]);
  const chain = useTraceScope(trace, related, loadChain, initialUnder);
  const focusRow = useFocusRow(chain, beside.focusTrace, beside.onOutsideChain);
  useUnderRow(chain.members, initialUnder, memory, setTreeSpan);
  const tabbed = useChainTabs(trace, chain, findings, waterfall);
  // A query's EXPLAIN by the app of its trace: the call tree's details and the DB tab alike.
  const explainOf = useCallback<ExplainOf>(
    (each) => (each.id === trace.id ? onExplain : explainIn?.(each.id, serviceName(each))),
    [trace.id, onExplain, explainIn],
  );
  const explain = useMemo(() => chainExplain(chain, explainOf), [chain, explainOf]);
  return { findings, chain, focusRow, tabbed, explainOf, explain };
}

/** A trace of its chain picked from outside, by the row it hangs under; a chain without it, given time, says so. */
/**
 * The row the tree is asked to show, the last asked: the record's row the panel's list picked, or a row a link, an
 * issue's or a record's "In the call tree", asked for after it. Either alone kept the other from ever being shown.
 */
function useLastAsked(focusRow: string | undefined, treeSpan: string | undefined): string | undefined {
  const [last, setLast] = useState(focusRow ?? treeSpan);
  useEffect(() => {
    if (focusRow) setLast(focusRow);
  }, [focusRow]);
  useEffect(() => {
    if (treeSpan) setLast(treeSpan);
  }, [treeSpan]);
  return last;
}

function useFocusRow(
  chain: TraceScope,
  focusTrace: string | undefined,
  onOutsideChain: ((id: string) => void) | undefined,
): string | undefined {
  const member = chain.members.find((each) => each.id === focusTrace);
  const inChain = member !== undefined;
  // Given time to load, a chain without it doesn't have it.
  useEffect(() => {
    if (!focusTrace || inChain) return;
    const timer = window.setTimeout(() => onOutsideChain?.(focusTrace), FOCUS_WAIT_MS);
    return () => window.clearTimeout(timer);
  }, [focusTrace, inChain, onOutsideChain]);
  return focusTrace ? (member?.via ?? undefined) : undefined;
}

/**
 * The tree's wiring beside the panel's details: where they go, what a pick tells the tabs, the record's time and
 * marks on its root row, what each row's issues mark counts and opens.
 */
function waterfallWiring({
  chain,
  findings,
  detailsSlot,
  onPicked,
  setActive,
  recordTime,
  recordMarks,
}: {
  chain: TraceScope;
  findings: readonly Issue[];
  detailsSlot: HTMLElement | null;
  onPicked: (scope: SpanScope | null) => void;
  setActive: (tab: TabId) => void;
  recordTime: number | undefined;
  recordMarks: ReactNode;
}) {
  return {
    detailsHost: detailsSlot,
    onPicked,
    onProfileTab: () => setActive("profile"),
    rootTime: recordTime,
    rootMark: recordMarks ?? (
      // In the closed records' columns (TraceList): the open one's marks under theirs.
      <span className="tp-record-marks">
        <span className="tp-record-errors" />
        <span className="tp-record-issues">
          <RecordIssues issues={chainFindings(chain, findings)} />
        </span>
        <span className="tp-record-queries" data-opens="sql">
          <Queries count={scopedSpans(chain.members, null, callsOfTab("sql")).length} />
        </span>
      </span>
    ),
    issuesIn: (targets: readonly string[]) =>
      scopedIssues(chain.members, { targets: [...targets], label: "", only: false }, chain.chainIssues).filter(
        (issue) => issue.kind !== "error",
      ).length,
    onIssues: (tab: TabId = "issues") => setActive(tab),
  };
}

/** The badge of what a scope picked, as its row in the tree has it: its first span's, or its trace's root's. */
function scopeKind(members: readonly Member[], scope: SpanScope): string | null {
  const [target] = scope.targets;
  for (const member of members) {
    const spans = member.trace.spans;
    const span =
      member.id === target ? spans.find((each) => each.parent_id === null) : spans.find((each) => each.id === target);
    if (span)
      return rowKind(
        span,
        member.trace,
        spans.find((each) => each.id === span.parent_id),
      );
  }
  return null;
}

const FOCUS_WAIT_MS = 1_500;

function rowStrip(chain: TraceScope): Trace | null {
  return chain.scope && !chain.scope.at ? stripTraceOf(chain.members, chain.scope) : null;
}

/** Heads the details: where the time of what is selected went. */
function RowStrip({
  trace,
  related,
  onSelect,
}: {
  trace: Trace | null;
  related: Related | undefined;
  onSelect: (target: MarkTarget) => void;
}) {
  if (!trace) return null;
  return (
    <header className="tp-details-head">
      <TimeStrip trace={trace} related={related} onSelect={onSelect} still={true} />
    </header>
  );
}

function WaterfallParts({
  traceId,
  rows,
  head,
  tabs,
  panel,
  explore,
  hosts,
  showRow,
  onSlot,
}: {
  head: ReactNode;
  traceId: string;
  rows: ReactNode;
  tabs: ReactNode;
  panel: ReactNode;
  explore: ReactNode;
  hosts: { details: HTMLElement | null | undefined; actions: HTMLElement | null | undefined };
  showRow: boolean;
  onSlot: (slot: HTMLElement | null) => void;
}) {
  return (
    <>
      <KindWords.Provider value={WATERFALL_KINDS}>
        <article className="tp-trace" data-variant="waterfall" data-trace={traceId}>
          {rows}
        </article>
      </KindWords.Provider>
      {hosts.actions && explore ? createPortal(explore, hosts.actions) : null}
      {hosts.details
        ? createPortal(
            <HiddenColumns.Provider value={DETAILS_HIDES}>
              <div className="tp-trace" data-variant="details">
                {tabs}
                {head}
                <div ref={onSlot} className="tp-details-row" hidden={!showRow} />
                {panel}
              </div>
            </HiddenColumns.Provider>,
            hosts.details,
          )
        : null}
    </>
  );
}

/** The panel's parts for the record open in its waterfall. */
export interface BesideParts {
  /** A trace of its chain to pick the row of, in the tree as it stands. */
  focusTrace?: string | undefined;
  /** The chain has loaded and hasn't `focusTrace`: it is no row of this tree. */
  onOutsideChain?: ((id: string) => void) | undefined;
  /** Where the selected row's details and their tabs go, beside the rows. */
  detailsHost?: HTMLElement | null | undefined;
  /** Where Explore goes, among the panel's buttons. */
  actionsHost?: HTMLElement | null | undefined;
  /** The record's time as its closed row says it (the time the page waited): its root row's too. */
  recordTime?: number | undefined;
  /** The record's marks as its closed row says them (TraceList's RecordMarks): its root row's too. */
  recordMarks?: ReactNode;
}

export interface TraceViewProps {
  trace: Trace;
  /**
   * `compact` for a narrow snapshot: no title, the tabs, Explore and `actions` in a single toolbar row.
   * `waterfall` for the panel: the call tree as the record's rows, the picked row's details beside them (`beside`).
   */
  variant?: "full" | "compact" | "waterfall" | undefined;
  /** `waterfall`: what the panel around it gives the record open. */
  beside?: BesideParts | undefined;
  /** The Explore menu; hidden when empty. */
  explore?: readonly ExploreItem[] | undefined;
  /** Called when the reader picks another tab (its bar, its keys, a tile that leads to one). */
  onTabChange?: ((tab: TabId) => void) | undefined;
  /**
   * Called with the tab on screen whenever it changes, the one the view opened on too: the host keeps it for Back
   * (the console in the URL), so Back returns to it whatever the next trace's tab was.
   */
  onTabShown?: ((tab: TabId) => void) | undefined;
  /**
   * Extra header buttons from the host page (open full page, close), shown after Explore; or a function of the
   * Explore button that places it among them (the panel: after Console, with the other icons).
   */
  actions?: ReactNode | ((explore: ReactNode) => ReactNode);
  /** In the panel, before the tabs: the way back to the trace this one was opened from. */
  lead?: ReactNode;
  /** Traces linked to this one (Celery enqueues). */
  related?: Related | undefined;
  /**
   * Asks for `related` again: the call tree does while the trace's chain has a call's trace its links don't yet (the
   * agent stored it a moment after this one), so it shows as soon as it is there.
   */
  reloadRelated?: (() => void) | undefined;
  /** Another trace's links: the call tree opens the chain of calls through them, a level at a time. */
  loadRelated?: ((traceId: string) => Promise<Related>) | undefined;
  /** The trace's whole chain of calls, on its clock: the tabs list and add it up (Logs). */
  loadChain?: ((traceId: string) => Promise<Chain>) | undefined;
  /** Where linked traces, issues, statements and logs lead; each missing leaves its links out. */
  links?: TraceLinks | undefined;
  /** A span to open in the call tree, as a link to it asks. */
  initialSpan?: string | undefined;
  /** An app of the chain whose traces the tabs start under ("Under library-api"), as the panel's list asks. */
  initialUnder?: string | undefined;
  /** Tab to open first; by default Error for a failed request, else the call tree. */
  initialTab?: TabId | undefined;
  /** The tab to open when this trace has it and no error to show first (the panel remembers the last one). */
  preferredTab?: TabId | undefined;
  /** EXPLAIN for a query of this trace; the SQL tab shows an Explain button when given. */
  onExplain?: Explain | undefined;
  /**
   * EXPLAIN for a query of another trace of its chain of calls (another app's: `service`), where that app runs it;
   * undefined where it doesn't.
   */
  explainIn?: ((traceId: string, service: string) => Explain | undefined) | undefined;
  /** Whether the app that recorded a trace profiles a request when asked: the call tree's untraced code then says how. */
  profilesIn?: ProfilesIn | undefined;
  /** The app that served it, as it said itself: an App tab after Request when it said anything (the panel). */
  app?: App | null | undefined;
  /** The part of the time to pick in the call tree, as a link asks (kinds of calls, a stretch of time). */
  initialSlice?: Slice | undefined;
  /** Called when another part of the time is picked (the console keeps it in the URL). */
  onSliceChange?: ((slice: Slice) => void) | undefined;
  /**
   * What the view's parts remember to start from (the row selected, the rows folded, the Profile tab's choices): a
   * link's, or the history entry Back returns to. Read once, as the view opens.
   */
  initialMemory?: ViewMemory | undefined;
  /** Called as what the view's parts remember changes: the host keeps it for Back, and some of it in the URL. */
  onMemoryChange?: ((memory: ViewMemory) => void) | undefined;
  /**
   * Opens a call's trace's profile by its id, from the call tree (its flame, its code rows). By default it opens as a
   * linked trace does (`links`), at its Profile tab.
   */
  onTraceProfile?: TraceProfileOpener | undefined;
}

/**
 * The tab a link asked for, until it opens or another is picked: one only the trace's chain of calls has (its
 * queries, when the trace is a browser's view) opens when the chain comes.
 */
function useAskedTab(initialTab: TabId | undefined, tabs: readonly { id: TabId }[], open: (tab: TabId) => void) {
  const asked = useRef(initialTab);
  const ids = tabs.map((tab) => tab.id).join(",");
  // biome-ignore lint/correctness/useExhaustiveDependencies: the tabs shown changed (`ids`).
  useEffect(() => {
    const tab = asked.current;
    if (tab && tabs.some((each) => each.id === tab)) {
      asked.current = undefined;
      open(tab);
    }
  }, [ids]);
  return asked;
}

/** What the trace's tabs count over its chain: the calls each lists, its issues, each span's issue. */
function useChainTabs(trace: Trace, chain: TraceScope, findings: readonly Issue[], scoped = false) {
  return useMemo(() => {
    const under = scoped ? chain.scope : null;
    const spans = scopedSpans(chain.members, under, () => true);
    return {
      calls: callsByTab({ ...trace, spans }),
      findings: under
        ? scopedIssues(chain.members, under, chain.chainIssues).filter((issue) => issue.kind !== "error")
        : chainFindings(chain, findings),
      issueBySpan: issuesBySpan(chain),
    };
  }, [trace, chain, findings, scoped]);
}

/** The Request tab: the trace's facts and parts; in the panel (`panel`) its request's line on top. */
function RequestPane({
  open,
  trace,
  related,
  links,
  panel,
  waterfall,
}: {
  open: boolean;
  trace: Trace;
  related: Related | undefined;
  links: TraceLinks | undefined;
  panel: boolean;
  waterfall: boolean;
}) {
  if (!open) return null;
  return <RequestInfo trace={trace} related={related} links={links} hero={panel && !waterfall} linked={!waterfall} />;
}

/**
 * The Call tree tab: the trace's time strip and its legend over the tree, one unit, the same on the page and in the
 * panel. The trace's time is shown here only.
 */
function TreePane({
  open,
  onSelect,
  chain,
  openTab,
  plain,
  ...tree
}: ComponentProps<typeof CallMap> & {
  plain?: boolean;
  open: boolean;
  onSelect: (target: MarkTarget) => void;
  /** What a row's "Inside this span" chips count, and where they lead. */
  chain: TraceScope;
  openTab: (tab: TabId) => void;
}) {
  if (!open) return null;
  const onProfile = tree.trace.profile ? () => onSelect({ tab: "profile" }) : undefined;
  return (
    <CallMap
      {...tree}
      expected={chain.members}
      under={
        plain
          ? undefined
          : (under, subject) => (
              <UnderThis
                counts={underCounts(chain.members, under, chain.chainIssues, chain.setScope, openTab)}
                subject={subject}
              />
            )
      }
      head={
        plain ? undefined : (
          <>
            <OnItsWay waiting={chain.waiting} />
            <TimeStrip trace={tree.trace} related={tree.related} onSelect={onSelect} />
          </>
        )
      }
      onProfile={onProfile}
      onTraceProfile={tree.onTraceProfile ?? linkedProfiles(tree.links)}
    />
  );
}

/**
 * Over a call tree that isn't all there yet: its calls whose traces are on their way, said once, so a partial tree
 * never reads as complete. Calls cut short (no answer yet) say so; the rows fill in as their traces arrive. A trace
 * the agent has, which the tree is still loading, has arrived: the panel's list shows it, and the note doesn't count
 * it ("the traces of 37 calls haven't arrived yet" beside the 37 rows).
 */
function OnItsWay({ waiting }: { waiting: readonly ChainWaiting[] }) {
  const count = waiting.length;
  if (count === 0) return null;
  return waiting.every((call) => call.cut !== null) ? (
    <p className="tp-on-its-way" role="status" data-state="cut">
      <WaitingIcon />
      {noAnswerText(count)}
    </p>
  ) : (
    <p className="tp-on-its-way" role="status" data-state="running">
      <RunningMark />
      {onItsWayText(count)}
    </p>
  );
}

/** "2 calls with no answer yet: the tree fills in if their traces arrive". */
function noAnswerText(count: number): string {
  const arrive = count === 1 ? "its trace arrives" : "their traces arrive";
  return `${plural(count, "call", "calls")} with no answer yet: the tree fills in if ${arrive}`;
}

/** "More on its way: the traces of 3 calls haven't arrived yet". */
function onItsWayText(count: number): string {
  const which = count === 1 ? "trace of 1 call hasn't" : `traces of ${count} calls haven't`;
  return `More on its way: the ${which} arrived yet`;
}

/**
 * A call's trace's profile, opened as a linked trace opens, at its Profile tab and at the stretch a code row stands
 * for; none where traces don't open.
 */
function linkedProfiles(links: TraceLinks | undefined): TraceProfileOpener | undefined {
  if (!opensTraces(links)) return undefined;
  return (id, windows) =>
    openTraceAt(links, id, { tab: "profile", stretch: windows ? stretchText(windows) : undefined });
}

/** Explore: the ways out of this trace the page itself doesn't show. */
function ExploreMenu({ explore, links }: { explore: readonly ExploreItem[]; links: TraceLinks | undefined }) {
  // In the panel a click on the page doesn't reach the menu: it closes when the frame loses focus.
  const [exploreOpen, setExploreOpen] = useMenuOpen();
  return (
    <DropdownMenu open={exploreOpen} onOpenChange={setExploreOpen}>
      {/* An icon among the header's others (share, theme, dock): its name in the hint. */}
      <Hint title="Explore" detail="This request's endpoint, its issues and the logs around it.">
        <DropdownMenuTrigger asChild>
          <Button
            variant="ghost"
            size="icon-sm"
            className="size-7.5 shrink-0 text-muted-foreground shadow-none hover:text-foreground"
            aria-label="Explore"
          >
            <CompassIcon />
          </Button>
        </DropdownMenuTrigger>
      </Hint>
      <DropdownMenuContent align="start" className="w-80">
        {explore.map((item) => {
          const Icon = EXPLORE_ICONS[item.icon];
          const body = (
            <>
              <Icon className="mt-0.5" />
              {/* A long route breaks anywhere and stops at two lines; the tooltip has all of it. */}
              <span className="grid min-w-0 gap-0.5">
                <span className="line-clamp-2 font-medium [overflow-wrap:anywhere]" title={item.label}>
                  {item.label}
                </span>
                <span className="text-xs text-muted-foreground">{item.hint}</span>
              </span>
            </>
          );
          return item.href ? (
            <DropdownMenuItem key={item.label} className="items-start gap-3 py-2" asChild>
              <a {...linkProps(links, item.href)}>{body}</a>
            </DropdownMenuItem>
          ) : (
            <DropdownMenuItem key={item.label} className="items-start gap-3 py-2" onSelect={() => item.onSelect?.()}>
              {body}
            </DropdownMenuItem>
          );
        })}
      </DropdownMenuContent>
    </DropdownMenu>
  );
}

/**
 * The tab a trace opens at: the one the link asked for, else Error for a failed one, else the one the panel remembers,
 * else the call tree. A tab the trace has not (an error tab without an error) falls back like no tab.
 */
function firstTab(
  trace: Trace,
  initialTab: TabId | undefined,
  preferredTab: TabId | undefined,
  app: App | null | undefined,
): TabId {
  if (hasTab(trace, initialTab, app)) return initialTab;
  if (trace.errors.length > 0) return "error";
  return hasTab(trace, preferredTab, app) ? preferredTab : "tree";
}

/** 1–9 open the tabs in the order they are shown; the latest list, without rebinding on every render. */
function useTabKeys(tabs: readonly { id: TabId }[], openTab: (id: TabId) => void): void {
  const shown = useRef({ tabs, openTab });
  shown.current = { tabs, openTab };
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (isTyping(event)) return;
      const tab = shown.current.tabs[Number(event.key) - 1];
      if (!/^[1-9]$/.test(event.key) || tab === undefined) return;
      event.preventDefault();
      shown.current.openTab(tab.id);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);
}

/** The console page's head: the trace's badge, name, status, time and facts, its route, Explore and the actions. */
function FullHeader({ trace, placed }: { trace: Trace; placed: { explore: ReactNode; actions: ReactNode } }) {
  const head = heading(trace);
  const status = trace.attrs["http.status_code"];
  const path = trace.attrs["http.path"];
  const route = trace.attrs["http.route"];
  const from = redirectedFrom(trace.attrs);
  return (
    <header className="tp-trace-head">
      <div className="flex items-center gap-3">
        <div className="min-w-0 flex-1">
          <div className="tp-trace-title">
            <TraceBadge word={head.badge} htmx={htmxOf(trace)} />
            <h2>
              <HeadingTitle kind={trace.kind} title={head.title} />
            </h2>
            <StatusBadge status={typeof status === "number" ? status : null} />
            <span className="tp-trace-time">{duration(trace.duration)}</span>
            <HeadFacts trace={trace} />
          </div>
          {typeof route === "string" && route !== path ? (
            <p className="tp-trace-route">
              route <RoutePath path={route} />
            </p>
          ) : null}
          {from ? <p className="tp-trace-route">{redirectNote(from)}</p> : null}
        </div>
        {placed.explore}
        {placed.actions ? <div className="flex shrink-0 items-center gap-0.5">{placed.actions}</div> : null}
      </div>
    </header>
  );
}

/** What a trace's view keeps for its parts: what they remember, and the part of its time picked. */
function ViewScopes({
  memory,
  slice,
  onSlice,
  children,
}: {
  memory: ViewMemoryHeld;
  slice: Slice | undefined;
  onSlice: ((slice: Slice) => void) | undefined;
  children: ReactNode;
}) {
  return (
    <ViewMemoryScope memory={memory}>
      <SliceScope initial={slice} onChange={onSlice}>
        {children}
      </SliceScope>
    </ViewMemoryScope>
  );
}

/** Tells the host the tab on screen whenever it changes, the first one too. */
function useTabShown(active: TabId, onTabShown: ((tab: TabId) => void) | undefined): void {
  const told = useRef(onTabShown);
  told.current = onTabShown;
  useEffect(() => {
    told.current?.(active);
  }, [active]);
}

/**
 * A span asked for in the call tree: from the link's `span`, or a log record's "in the call tree". Selected from
 * then on: the call tree opened again (another tab, then back) starts on it.
 */
function useTreeSpan(
  memory: ViewMemoryHeld,
  initialSpan: string | undefined,
): [string | undefined, (span: string | undefined) => void] {
  const [span, ask] = useState(initialSpan);
  const select = useCallback(
    (next: string | undefined) => {
      if (next) memory.set(VIEW_KEYS.span, next);
      ask(next);
    },
    [memory],
  );
  return [span, select];
}

/**
 * Opened under an app of its chain (the panel's list, an app's row): the call tree's row where that app's part
 * starts, the call its first trace served, selected once the chain has it. Not over a row the view already had (Back
 * returns to the row left).
 */
function useUnderRow(
  members: readonly Member[],
  under: string | undefined,
  memory: ViewMemoryHeld,
  select: (span: string | undefined) => void,
): void {
  const asked = useRef(under !== undefined && memory.get(VIEW_KEYS.span) === undefined ? under : undefined);
  useEffect(() => {
    const app = asked.current;
    const via = app ? members.slice(1).find((member) => member.app === app && member.via !== null)?.via : undefined;
    if (!via) return;
    asked.current = undefined;
    select(via);
  }, [members, select]);
}

export function TraceView({
  trace,
  explore = [],
  onTabChange,
  onTabShown,
  onExplain,
  explainIn,
  initialTab,
  preferredTab,
  actions,
  lead,
  related,
  reloadRelated,
  loadRelated,
  loadChain,
  links,
  initialSpan,
  initialUnder,
  app,
  onTraceProfile,
  initialMemory,
  onMemoryChange,
  variant = "full",
  beside = {},
  // The part of the time picked: the lanes and the call tree share it (SliceScope); whether apps profile.
  ...held
}: TraceViewProps) {
  const waterfall = variant === "waterfall";
  // A narrow snapshot's: the tabs carry the status and timings, one toolbar row, then the content.
  const compact = variant === "compact" || waterfall;

  const { active, setActive, spansNoun, focus, setFocus, memory, treeSpan, setTreeSpan, detailsSlot, setDetailsSlot } =
    useViewState(trace, { initialTab, preferredTab, app, onTabShown, initialMemory, onMemoryChange, initialSpan });
  const { findings, chain, focusRow, tabbed, explainOf, explain } = useTraceChain(trace, {
    related,
    loadChain,
    initialUnder,
    beside,
    waterfall,
    onExplain,
    explainIn,
    memory,
    setTreeSpan,
  });

  const outcome = outcomeOf(trace);
  const allTabs = traceTabs({
    waterfall,
    trace,
    errors: errorsOf(trace, chain),
    outcome,
    findings: tabbed.findings,
    calls: tabbed.calls,
    issueBySpan: tabbed.issueBySpan,
    app,
    logs: waterfall ? chain.scoped.length : chain.logs.length,
    profiled: chain.members.some((member) => member.trace.profile !== undefined),
  });
  const tabs = waterfall ? tabsOfRow(allTabs, chain) : allTabs;
  const onPicked = useWaterfallTabs(waterfall, trace, chain, tabs, active, setActive);
  // A tab the link asked for that only the chain has (the DB tab of a browser's view): opened once the chain came.
  const asked = useAskedTab(initialTab, tabs, setActive);

  const askedRow = useLastAsked(focusRow, treeSpan);
  // An issue's spans: the row they are all under (an N+1's group, not one of its calls), until the list picks another.
  const [treeCover, setTreeCover] = useState<readonly string[] | undefined>(undefined);
  // biome-ignore lint/correctness/useExhaustiveDependencies: a record picked in the list asks for its own row.
  useEffect(() => setTreeCover(undefined), [focusRow]);
  // A record's or an issue's row in the call tree.
  const showRow = (row: string) => {
    setTreeCover(undefined);
    setTreeSpan(row);
    setActive("tree");
  };
  const showRows = (ids: readonly string[]) => {
    setTreeCover(ids);
    setTreeSpan(ids[0]);
    setActive("tree");
  };
  // A lane or a tile opens the tab with what it drew (the call tree at its span).
  const openAt = (target: MarkTarget) => {
    if (target.tab === "tree") setTreeSpan(target.span);
    openTab(target.tab);
  };
  const treePane = (
    <TreePane
      open={waterfall ? true : active === "tree"}
      plain={waterfall}
      {...(waterfall
        ? waterfallWiring({
            chain,
            findings,
            detailsSlot,
            onPicked,
            setActive,
            recordTime: beside.recordTime,
            recordMarks: beside.recordMarks,
          })
        : {})}
      onSelect={openAt}
      trace={trace}
      issueBySpan={tabbed.issueBySpan}
      related={related}
      reloadRelated={reloadRelated}
      loadRelated={loadRelated}
      links={links}
      initialSpan={askedRow}
      initialCover={treeCover}
      explainOf={explainOf}
      onTraceProfile={onTraceProfile}
      profilesIn={held.profilesIn}
      chain={chain}
      openTab={(tab) => openTab(tab)}
    />
  );
  const panel = (
    <TracePanes
      active={active}
      trace={trace}
      related={related}
      links={links}
      waterfall={waterfall}
      compact={compact}
      app={app}
      tree={waterfall ? null : treePane}
      chain={chain}
      findings={findings}
      onShowSpans={(ids) => {
        setFocus(new Set(ids));
        setTreeCover(ids);
        setTreeSpan(ids[0]);
        setActive(tabOfSpans(trace, ids));
      }}
      onShowRow={showRow}
      onShowRows={showRows}
      spansNoun={spansNoun}
      issueBySpan={tabbed.issueBySpan}
      focus={focus}
      explain={explain}
    />
  );
  const exploreMenu = explore.length > 0 ? <ExploreMenu explore={explore} links={links} /> : null;
  const openTab = (id: TabId) => {
    asked.current = undefined;
    setActive(id);
    setFocus(undefined);
    onTabChange?.(id);
  };
  useTabKeys(tabs, openTab);

  const placed = placeExplore(exploreMenu, actions);
  const tabsBar = <Tabs label="Trace details" tabs={tabs} active={active} onChange={openTab} />;

  if (waterfall) {
    return (
      <WaterfallView
        at={{ trace, related, chain, active }}
        notes={<AgentNotes notes={related?.notes} links={links} />}
        scopes={{ memory, held }}
        parts={{ rows: treePane, tabs: tabs.length > 1 ? tabsBar : null, panel, explore: exploreMenu }}
        hosts={{ details: beside.detailsHost, actions: beside.actionsHost }}
        onSelect={openAt}
        onSlot={setDetailsSlot}
      />
    );
  }

  if (compact) {
    return (
      <ViewScopes memory={memory} slice={held.initialSlice} onSlice={held.onSliceChange}>
        <article className="tp-trace" data-variant="strip" data-trace={trace.id}>
          <StripHeader lead={lead} tabs={tabsBar} explore={placed.explore} actions={placed.actions} />
          <AgentNotes notes={related?.notes} links={links} />
          {panel}
        </article>
      </ViewScopes>
    );
  }

  return (
    <ViewScopes memory={memory} slice={held.initialSlice} onSlice={held.onSliceChange}>
      <article className="tp-trace" data-variant={variant} data-trace={trace.id}>
        <FullHeader trace={trace} placed={placed} />
        <AgentNotes notes={related?.notes} links={links} />
        {tabsBar}
        {panel}
      </article>
    </ViewScopes>
  );
}

/**
 * The panel's one toolbar row: the way back to the trace this one was opened from, the tabs, Explore and the host's
 * buttons. No status or duration here: the request list beside the trace shows them on the selected row.
 */
function StripHeader({
  lead,
  tabs,
  explore,
  actions,
}: {
  lead: ReactNode;
  tabs: ReactNode;
  explore: ReactNode;
  actions: ReactNode;
}) {
  return (
    <header className="tp-trace-strip">
      {lead}
      {tabs}
      {explore}
      {actions ? <div className="flex shrink-0 items-center gap-0.5">{actions}</div> : null}
    </header>
  );
}

/** A trace's tabs' content, one pane each, the one picked shown: its request, app, tree, issues, logs, calls, profile, error. */
function TracePanes({
  active,
  trace,
  related,
  links,
  waterfall,
  compact,
  app,
  tree,
  chain,
  findings,
  onShowSpans,
  onShowRows,
  onShowRow,
  spansNoun,
  issueBySpan,
  focus,
  explain,
}: {
  active: TabId;
  trace: Trace;
  related: Related | undefined;
  links: TraceLinks | undefined;
  waterfall: boolean;
  compact: boolean;
  app: TraceViewProps["app"];
  tree: ReactNode;
  chain: TraceScope;
  findings: readonly Issue[];
  onShowSpans: (ids: readonly string[]) => void;
  onShowRows: (ids: readonly string[]) => void;
  onShowRow: (row: string) => void;
  spansNoun: ReturnType<typeof nounsOf>;
  issueBySpan: ReadonlyMap<string, IssueKind>;
  focus: ReadonlySet<string> | undefined;
  explain: ReturnType<typeof chainExplain>;
}) {
  return (
    // The calls no trace answered: said on their rows in the call tree and the calls tabs alike.
    <UntracedCalls value={chain.untraced}>
      <div role="tabpanel" className="tp-tabpanel">
        <RequestPane
          open={active === "request"}
          trace={trace}
          related={related}
          links={links}
          panel={compact}
          waterfall={waterfall}
        />
        <AppPane open={active === "app"} app={app} links={links} />
        {tree}
        <IssuesPane
          open={active === "issues"}
          chain={chain}
          findings={findings}
          links={links}
          onShowSpans={onShowSpans}
          onShowRows={onShowRows}
          spansNoun={spansNoun}
        />
        <LogsPane open={active === "logs"} chain={chain} trace={trace} links={links} onShowRow={onShowRow} />
        <SpanLists
          active={active}
          chain={chain}
          issueBySpan={issueBySpan}
          focus={focus}
          onExplain={explain}
          links={links}
        />
        <ProfileTab trace={trace} open={active === "profile"} chain={chain} onShowRow={onShowRow} />
        {active === "error" ? (
          <ErrorView
            errors={errorsOf(trace, chain)}
            issues={trace.issues.filter((issue) => issue.kind === "error")}
            links={links}
          />
        ) : null}
      </div>
    </UntracedCalls>
  );
}

/**
 * The panel's trace: its call tree in the rows, the picked row's title, time strip, tabs and content in the details
 * beside them (Beside: what the rows already say is left out there).
 */
function WaterfallView({
  at: { trace, related, chain, active },
  notes,
  scopes: { memory, held },
  parts: { rows, tabs, panel, explore },
  hosts,
  onSelect,
  onSlot,
}: {
  /** The trace, its links and chain, and the tab open. */
  at: { trace: Trace; related: Related | undefined; chain: TraceScope; active: TabId };
  /** What AI coding agents said of the trace, over its rows. */
  notes: ReactNode;
  /** What the view remembers, and the part of the time picked. */
  scopes: {
    memory: ReturnType<typeof useViewMemory>;
    held: { initialSlice?: TraceViewProps["initialSlice"]; onSliceChange?: TraceViewProps["onSliceChange"] };
  };
  /** The rows, the tabs, the open tab's content, the Explore menu. */
  parts: { rows: ReactNode; tabs: ReactNode; panel: ReactNode; explore: ReactNode };
  hosts: { details: HTMLElement | null | undefined; actions: HTMLElement | null | undefined };
  onSelect: (target: MarkTarget) => void;
  onSlot: (slot: HTMLElement | null) => void;
}) {
  const strip = !chain.scope && active === "request" ? trace : active === "tree" ? rowStrip(chain) : null;
  const title = chain.scope && active === "tree" ? <RowTitle chain={chain} scope={chain.scope} /> : null;
  return (
    <Beside value={true}>
      <ViewScopes memory={memory} slice={held.initialSlice} onSlice={held.onSliceChange}>
        <UntracedCalls value={chain.untraced}>
          <WaterfallParts
            traceId={trace.id}
            head={
              <>
                {notes}
                {title}
                <RowStrip trace={strip} related={chain.scope ? undefined : related} onSelect={onSelect} />
              </>
            }
            rows={rows}
            tabs={tabs}
            panel={panel}
            explore={explore}
            hosts={hosts}
            showRow={active === "tree"}
            onSlot={onSlot}
          />
        </UntracedCalls>
      </ViewScopes>
    </Beside>
  );
}
