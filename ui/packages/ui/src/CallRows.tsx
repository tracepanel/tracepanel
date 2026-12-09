import { type CSSProperties, type ReactNode, useEffect, useLayoutEffect, useMemo, useRef } from "react";
import { CodeRow, indentOf } from "./CallCode";
import {
  aliasBeside,
  aliasOf,
  Bar,
  barPlace,
  CallStatus,
  Caret,
  CUT_NOTE,
  clipped,
  clockNote,
  foldOf,
  HiddenLogs,
  hopText,
  hopTimes,
  kindBadgeColour,
  narrowed,
  OpText,
  OwnBar,
  OwnTime,
  ownerFor,
  type RowContext,
  RowTime,
  rowState,
  SpanFold,
  SpanName,
  sameRoute,
  spanButton,
  TaskState,
  type Within,
} from "./CallRowParts";
import { issueOfRepeats, rowTime, timeTitle } from "./CallTable";
import {
  CHAIN_LEVELS,
  childrenOf,
  type Mark,
  type Node,
  ownChildren,
  type Remote,
  rootOf,
  type ServedRun,
  type SpanNode,
} from "./callTree";
import { DumpBadge, DumpLine } from "./Dump";
import { duration, since } from "./format";
import { withoutAnsi } from "./lib/ansi";
import { answers, type GroupAnswer, groupAnswer } from "./lib/callAnswer";
import { templatePlace } from "./lib/callFields";
import { callTemplate, groupNouns } from "./lib/calls";
import { isDump } from "./lib/dump";
import { spanKindLabel } from "./lib/handler";
import { foldKeys } from "./lib/keys";
import { traceRuntime } from "./lib/runtime";
import { type TraceLinks, traceLinkProps } from "./links";
import { MigrationNotes } from "./Migrations";
import { RowFlame } from "./ProfileHint";
import {
  AliasChip,
  AppChip,
  GroupStatus,
  ISSUE_CHIP_SHRINKS,
  IssueChip,
  KindBadge,
  TaskName,
  TemplateChip,
  Times,
} from "./primitives";
import { RunChips } from "./RunChips";
import { SignalNotes } from "./SignalNotes";
import { CompactChips } from "./TraceList";
import type { IssueKind, Span, Trace, TraceSummary } from "./types";
import { untracedNote, useGroupUntraced, useUntraced } from "./Untraced";

/** The selected row's details, under it: where the click was, not past the end of a long tree. */
function RowDetails({ id, ctx }: { id: string; ctx: RowContext }) {
  const box = useRef<HTMLDivElement>(null);
  const shown = ctx.selected === id;
  // A row near the bottom edge: scrolled just enough for the details to start in view.
  useEffect(() => {
    const top = box.current?.getBoundingClientRect().top;
    if (shown && top !== undefined && top > window.innerHeight - 64) box.current?.scrollIntoView({ block: "nearest" });
  }, [shown]);
  if (!shown || !ctx.details) return null;
  return (
    <div className="tp-map-inline" ref={box}>
      {ctx.details}
    </div>
  );
}

/** A trace of its own under a span of this one: a task (or one waiting for a worker), or another app's trace. */
export type Linked = Extract<Node, { type: "task" | "waiting" }>;

/** How a linked row looks: its kind, its text, its bar on the request's timeline and its time. */
interface LinkedView {
  status: string | undefined;
  kind: string;
  text: ReactNode;
  track: ReactNode;
  time: string;
  timeTitle?: string | undefined;
}

/** A task's run in a worker, or the trace another app served for a call. */
function runView(node: Extract<Node, { type: "task" }>, trace: Trace, within: Within | undefined): LinkedView {
  return {
    status: node.run.status,
    kind: node.kind === "call" ? "app" : "task",
    text: (
      <>
        {node.kind === "task" ? (
          <TaskName name={node.run.name} className="tp-map-text" />
        ) : (
          <span className="tp-map-text">{node.run.name}</span>
        )}
        <TaskState state={node.run.task_state} />
        {node.kind === "call" ? <CallApp node={node} /> : null}
        {/* What its own trace found, before it is opened. */}
        <RowChips>
          <RunChips trace={node.run} />
        </RowChips>
      </>
    ),
    track: <Bar trace={trace} start={node.run.start} length={node.run.duration} within={within} />,
    time: duration(node.run.duration),
    timeTitle: clockNote(node),
  };
}

/** Which app served a call: its runtime's mark, and its project (another agent's) or its service (this one's). */
function CallApp({ node }: { node: Extract<Node, { type: "task" }> }) {
  const name = appName(node);
  return name ? <AppChip name={name} runtime={traceRuntime(node.whole?.attrs ?? {})} compact /> : null;
}

export function appName(node: Extract<Node, { type: "task" }>): string | undefined {
  const service = node.whole?.attrs["service.name"];
  return node.remote?.project ?? (typeof service === "string" ? service : undefined);
}

/** How long after its enqueue a task with no run linked yet is taken to be waiting for a worker. */
const WAITING_MS = 60_000;

/**
 * A task enqueued that no worker has run yet. Before the trace's links say so (`known`), one enqueued a moment ago
 * is taken to wait (a worker takes it soon); an older one shows its name until its run takes the row.
 */
function waitingView(node: Extract<Node, { type: "waiting" }>, trace: Trace): LinkedView {
  const recent = Date.now() - (node.span.start + node.span.duration) / 1000 < WAITING_MS;
  const name = node.span.attrs["task.name"];
  return {
    status: undefined,
    kind: "task",
    text: (
      <span className="tp-map-text tp-map-waiting">
        {node.known || recent ? "waiting for a worker…" : typeof name === "string" ? name : ""}
      </span>
    ),
    track: <span className="tp-map-track" aria-hidden="true" />,
    time: `+${duration(Math.max(node.span.start - trace.start, 0))}`,
  };
}

/** A trace of its own under a span of this one: a task (or one waiting for a worker), or another app's trace. */
function LinkedRow({
  node,
  ctx,
  indent,
  depth,
  dim,
}: {
  node: Linked;
  ctx: RowContext;
  indent: CSSProperties;
  depth: number;
  dim: boolean;
}) {
  const children = childrenOf(node);
  // Open from the start (what the other app did is why it is here), but for one of many deeper down the chain: a
  // click on the fold turns it the other way.
  const open =
    children.length > 0 ? dim || (node.type === "waiting" || node.opened) !== ctx.collapsed.has(node.key) : undefined;
  useChainLoad(node, open, ctx.onChain);
  const inner = useLinkedContext(node, ctx);
  const root = node.type === "task" ? node.whole?.spans.find((span) => span.parent_id === null) : undefined;
  return (
    <div>
      <LinkedButton node={node} ctx={inner} indent={indent} dim={dim} open={open} />
      <RowDetails id={node.key} ctx={ctx} />
      {open ? (
        <>
          <Rows nodes={children} depth={depth + 1} ctx={inner} />
          {/* Its request's own code, as a span's is under its rows: the request is this row. */}
          {root ? <CodeRow span={root} ctx={inner} depth={depth + 1} /> : null}
        </>
      ) : null}
    </div>
  );
}

/**
 * What the rows of a call's trace are drawn with: no bar past the call's end (see Clock), and that trace's own code
 * and profile for their code rows.
 */
function useLinkedContext(node: Linked, ctx: RowContext): RowContext {
  const call = node.type === "task" ? node.clock?.call : undefined;
  const whole = node.type === "task" && !node.remote ? node.whole : undefined;
  const open = ctx.onTraceProfile;
  const profilesIn = ctx.profilesIn;
  const code = useMemo(() => (whole ? ownerFor(whole, open, profilesIn) : undefined), [whole, open, profilesIn]);
  return {
    ...ctx,
    ...(call ? { within: narrowed(ctx.within, call) } : {}),
    ...(code ? { code } : {}),
  };
}

/** A call's trace whose own calls can open under it: this agent's, not too far down the chain. */
function chainedTrace(node: Linked): string | undefined {
  if (node.type !== "task" || node.remote || node.level >= CHAIN_LEVELS) return undefined;
  return node.whole?.id;
}

/**
 * While a call's trace is open, the links of its own calls load: the traces they reached open under them. Asked
 * before the row paints: the tree counts them on their way from its first frame ("More on its way" never blinks).
 */
function useChainLoad(node: Linked, open: boolean | undefined, onChain: (traceId: string) => void): void {
  const whole = chainedTrace(node);
  useLayoutEffect(() => {
    if (open && whole) onChain(whole);
  }, [open, whole, onChain]);
}

/** The linked row itself; `open` is set when it has rows to fold: a first click selects it, a second folds it. */
function LinkedButton({
  node,
  ctx,
  indent,
  dim,
  open,
}: {
  node: Linked;
  ctx: RowContext;
  indent: CSSProperties;
  dim: boolean;
  open: boolean | undefined;
}) {
  const view = linkedView(node, ctx.trace, ctx.within);
  const selected = ctx.selected === node.key;
  return (
    <button
      type="button"
      className="tp-map-row"
      data-dim={dim ? "" : undefined}
      data-kind="task"
      data-status={view.status}
      aria-expanded={open}
      aria-current={selected ? "true" : undefined}
      onClick={() => {
        if (selected && open !== undefined) ctx.onToggle(node.key);
        ctx.onSelect(node.key);
      }}
      onKeyDown={foldKeys(open, () => ctx.onToggle(node.key))}
    >
      <span className="tp-map-name" style={indent}>
        <Caret open={open} onToggle={() => ctx.onToggle(node.key)} />
        <KindBadge kind={view.kind} muted={true} className="tp-map-kind" />
        {view.text}
        <LinkedFlame node={node} ctx={ctx} />
      </span>
      {view.track}
      <span className="tp-map-time" title={view.timeTitle}>
        {view.time}
      </span>
    </button>
  );
}

/** A call's trace with a profile: its flame, as a code row's, and a click on it opens that trace's profile. */
function LinkedFlame({ node, ctx }: { node: Linked; ctx: RowContext }) {
  const whole = node.type === "task" ? node.whole : undefined;
  if (!whole?.profile) return null;
  const open = ctx.onTraceProfile;
  return <RowFlame trace={whole} onOpen={open && !hasRemote(node) ? () => open(whole.id) : undefined} />;
}

function hasRemote(node: Linked): boolean {
  return node.type === "task" && node.remote !== undefined;
}

function linkedView(node: Linked, trace: Trace, within: Within | undefined): LinkedView {
  return node.type === "task" ? runView(node, trace, within) : waitingView(node, trace);
}

/** Where a row is drawn: how deep, how far in, whether it is only on the way to a filtered row, under which span. */
interface RowPlace {
  ctx: RowContext;
  indent: CSSProperties;
  depth: number;
  mark: Mark | undefined;
  parent: Span | undefined;
}

type RowProps<T extends Node["type"]> = { node: Extract<Node, { type: T }>; place: RowPlace };

export function Rows({
  nodes,
  depth,
  ctx,
  parent,
}: {
  nodes: Node[];
  depth: number;
  ctx: RowContext;
  parent?: Span | undefined;
}) {
  return (
    <>
      {nodes.map((node) => {
        const mark = ctx.marks?.get(node.key);
        if (ctx.marks && !mark) return null;
        const place = { ctx, indent: indentOf(depth), depth, mark, parent };
        return <Row key={node.key} node={node} place={place} />;
      })}
    </>
  );
}

const ROWS: { [T in Node["type"]]: (props: RowProps<T>) => ReactNode } = {
  span: SpanRow,
  group: GroupRow,
  log: LeafRow,
  error: LeafRow,
  task: PlacedLinkedRow,
  waiting: PlacedLinkedRow,
};

function Row(props: RowProps<Node["type"]>) {
  const Shown = ROWS[props.node.type] as (props: RowProps<Node["type"]>) => ReactNode;
  return <Shown {...props} />;
}

function PlacedLinkedRow({ node, place: { ctx, indent, depth, mark } }: { node: Linked; place: RowPlace }) {
  return <LinkedRow node={node} ctx={ctx} indent={indent} depth={depth} dim={mark === "path"} />;
}

/** How a log record or an error reads as a row: its kind, its level, when, what it says. */
function leafView(node: Extract<Node, { type: "log" | "error" }>) {
  if (node.type === "error") {
    const text = `${node.error.type.replace(/^builtins\./, "")}: ${node.error.message}`;
    return { kind: "error", level: "error", time: node.error.time, text };
  }
  // A dump is a kind of its own, its badge and its line: printed to be looked at, not logged.
  if (isDump(node.log)) return { kind: "dump", level: "dump", time: node.log.time, text: "" };
  return { kind: "log", level: node.log.level, time: node.log.time, text: withoutAnsi(node.log.message) };
}

/** A leaf's badge: its level, muted, or a dump's own. */
function LeafBadge({ kind, level }: { kind: string; level: string }) {
  if (kind === "dump") return <DumpBadge className="tp-map-kind" />;
  return <KindBadge kind={level} muted={true} className="tp-map-kind" />;
}

/** A leaf's text: a dump's call site and first value, coloured; any other's message or error. */
function LeafText({ node, text }: { node: Extract<Node, { type: "log" | "error" }>; text: string }) {
  if (node.type === "log" && isDump(node.log)) return <DumpLine log={node.log} className="tp-map-text" />;
  return <span className="tp-map-text">{text}</span>;
}

/** A log record or an error: a point on the timeline, at its time since the request started. */
function LeafRow({
  node,
  place: { ctx, indent, mark },
}: {
  node: Extract<Node, { type: "log" | "error" }>;
  place: RowPlace;
}) {
  const view = leafView(node);
  return (
    <>
      <button
        type="button"
        className="tp-map-row"
        {...rowState(ctx, node.key, mark)}
        data-kind={view.kind}
        data-level={view.level}
        onClick={() => ctx.onSelect(node.key)}
      >
        <span className="tp-map-name" style={indent}>
          <span className="tp-map-caret" />
          <LeafBadge kind={view.kind} level={view.level} />
          <LeafText node={node} text={view.text} />
        </span>
        <Bar trace={ctx.trace} start={view.time} length={0} point={true} within={ctx.within} />
        <span className="tp-map-time" title={`Logged ${since(view.time, ctx.trace.start)}`}>
          +{duration(Math.max(view.time - ctx.trace.start, 0))}
        </span>
      </button>
      <RowDetails id={node.key} ctx={ctx} />
    </>
  );
}

/**
 * The template a call ran from, unless the row it hangs under is that template, named already (a line of it still
 * says where).
 */
function FromTemplate({ span, parent }: { span: Span | undefined; parent: Span | undefined }) {
  if (!span || saidAbove(span, parent)) return null;
  return <TemplateChip attrs={span.attrs} />;
}

/** Whether the row a call hangs under is the template it ran from. */
function saidAbove(span: Span, parent: Span | undefined): boolean {
  return parent?.kind === "template" && parent.name === templatePlace(span.attrs);
}

/** A group's kind, its call's template, its alias, the page template that made it, how many, how they went and its issue. */
function GroupName({
  node,
  ctx,
  parent,
  answer,
}: {
  node: Extract<Node, { type: "group" }>;
  ctx: RowContext;
  parent: Span | undefined;
  answer: GroupAnswer;
}) {
  const issue = groupIssue(node, ctx.issueBySpan);
  const first = node.spans[0];
  const untraced = useGroupUntraced(node.spans);
  return (
    <>
      {/* HTTP calls' kind goes, as a call's does: their method says it (GET in its colour). */}
      {first?.kind === "http.client" ? null : (
        <KindBadge
          kind={spanKindLabel(first?.kind, ctx.trace.attrs)}
          muted={true}
          className="tp-map-kind"
          {...kindBadgeColour(first?.kind)}
        />
      )}
      {/* A trace answered none of its calls: why, in the tooltip of what they repeat. */}
      <span
        className="contents"
        data-untraced={untraced === undefined ? undefined : ""}
        title={untraced === undefined ? undefined : untracedNote(untraced)}
      >
        <OpText text={callTemplate(first)} kind={first?.kind} />
        {/* How many, right after what: never pushed away from its name. */}
        <Times count={node.spans.length} />
      </span>
      <AliasChip value={aliasOf(first)} />
      <FromTemplate span={first} parent={parent} />
      <GroupStatus answer={answer} />
      <RowChips>
        {ctx.issuesIn ? (
          <IssuesMark ctx={ctx} rowKey={node.key} targets={node.spans.map((span) => span.id)} kind={issue} />
        ) : issue ? (
          <IssueChip kind={issue} className={ISSUE_CHIP_SHRINKS} />
        ) : null}
      </RowChips>
    </>
  );
}

/** The calls a group's issue is on: its own, or a resolver's call it repeats, right under it (Book.author's GET /authors/{id}). */
function groupSpans(node: Extract<Node, { type: "group" }>): Span[] {
  return [...node.spans, ...node.members.flatMap(childSpans)];
}

function groupIssue(node: Extract<Node, { type: "group" }>, issueBySpan: ReadonlyMap<string, IssueKind>) {
  return issueOfRepeats(groupSpans(node), issueBySpan);
}

/**
 * The issues an open group's calls show: not the group's own, which its row says once (an N+1 is the 36 calls
 * together, not each of them); another one a call has on its own still shows on its row.
 */
function withoutGroupIssue(
  node: Extract<Node, { type: "group" }>,
  issueBySpan: ReadonlyMap<string, IssueKind>,
): ReadonlyMap<string, IssueKind> {
  const issue = groupIssue(node, issueBySpan);
  if (!issue) return issueBySpan;
  const said = new Set(groupSpans(node).map((span) => span.id));
  return new Map([...issueBySpan].filter(([id, kind]) => !(said.has(id) && kind === issue)));
}

/**
 * A row's chips after its name: its issue, then what a call's trace found. Short of room they go whole, the last
 * first, onto a line that doesn't show (.tp-map-chips): never a chip cut down to an empty pill.
 */
/** A row's findings as a count, its kind on hover: a click opens them. Beside the tree, in place of their names. */
function IssuesMark({
  ctx,
  rowKey,
  targets,
  kind,
}: {
  ctx: RowContext;
  rowKey: string;
  targets: readonly string[];
  kind: IssueKind | undefined;
}) {
  const count = ctx.issuesIn?.(targets) ?? 0;
  if (count === 0) return null;
  return (
    // biome-ignore lint/a11y/noStaticElementInteractions: inside the row's button; the keys are the row's.
    // biome-ignore lint/a11y/useKeyWithClickEvents: the row's button takes the keys.
    <span
      data-issue-kind={kind}
      onClick={(event) => {
        event.stopPropagation();
        ctx.onSelect(rowKey);
        ctx.onIssues?.();
      }}
    >
      <CompactChips kinds={kind ? [kind] : undefined} issues={count} />
    </span>
  );
}

/** A mark's place in its row, there empty too: beside the bars every row's status and logs line up (the panel). */
function Slot({ of, children }: { of: "status" | "logs"; children: ReactNode }) {
  return (
    <span className="tp-map-slot" data-slot={of}>
      {children}
    </span>
  );
}

function RowChips({ children }: { children: ReactNode }) {
  return <span className="tp-map-chips">{children}</span>;
}

/** Repeats of one call folded into one row (×N), its calls as ticks on the timeline; open, each call a row. */
function GroupRow({ node, place: { ctx, indent, depth, mark, parent } }: RowProps<"group">) {
  const open = ctx.collapsed.has(`open:${node.key}`);
  const time = useMemo(() => rowTime(node.spans), [node.spans]);
  const issueBySpan = useMemo(() => withoutGroupIssue(node, ctx.issueBySpan), [node, ctx.issueBySpan]);
  const answer = useMemo(() => groupAnswerOf(node), [node]);
  return (
    <div className="tp-map-group">
      <button
        type="button"
        className="tp-map-row"
        {...rowState(ctx, node.key, mark)}
        data-kind={node.spans[0]?.kind}
        data-category={ctx.categories.get(node.spans[0]?.id ?? "")}
        data-status={answer.tone}
        aria-expanded={open}
        onClick={() => {
          ctx.onSelect(node.key);
          if (!(ctx.opensOnly && open)) ctx.onToggle(`open:${node.key}`);
        }}
        onKeyDown={foldKeys(open, () => ctx.onToggle(`open:${node.key}`))}
      >
        <span className="tp-map-name" style={indent}>
          <Caret open={open} onToggle={() => ctx.onToggle(`open:${node.key}`)} />
          <GroupName node={node} ctx={ctx} parent={parent} answer={answer} />
        </span>
        <GroupTicks spans={node.spans} trace={ctx.trace} within={ctx.within} />
        <RowTime time={time.clock} title={timeTitle(time, groupNouns(node.spans[0]))} />
      </button>
      <RowDetails id={node.key} ctx={ctx} />
      {open ? (
        <Rows nodes={node.members} depth={depth + 1} ctx={{ ...ctx, marks: undefined, issueBySpan }} parent={parent} />
      ) : null}
    </div>
  );
}

/** How a group's calls went, each with the trace served for it as its own row takes it (see rowStatus). */
function groupAnswerOf(node: Extract<Node, { type: "group" }>): GroupAnswer {
  return groupAnswer(node.members.map((member) => ({ span: member.span, served: member.served?.run })));
}

/** Where each call of a group started, on the request's timeline. */
function GroupTicks({ spans, trace, within }: { spans: readonly Span[]; trace: Trace; within: Within | undefined }) {
  return (
    <span className="tp-map-track" aria-hidden="true">
      {spans.map((span) => {
        const [at] = clipped(span.start, 0, within);
        const left = Math.min(Math.max(((at - trace.start) / Math.max(trace.duration, 1)) * 100, 0), 100);
        return <span key={span.id} className="tp-map-bar" data-tick="" style={{ left: `${left}%` }} />;
      })}
    </span>
  );
}

/** The spans right under a row: a signal's receivers among them. */
function childSpans(node: Extract<Node, { type: "span" }>): Span[] {
  return ownChildren(node).flatMap((child) => (child.type === "span" ? [child.span] : []));
}

/** On the way to a row shown: open by itself, unless folded by hand since. Undefined off the way. */
function onPath(mark: Mark | undefined, key: string, ctx: RowContext): boolean | undefined {
  return mark === "path" ? !ctx.pathFolded?.has(key) : undefined;
}

/** A span's fold: none without rows under it; open unless folded, on the way to a filtered row unless folded there. */
function spanFold(node: Extract<Node, { type: "span" }>, mark: Mark | undefined, ctx: RowContext): boolean | undefined {
  const hasChildren = node.children.length > 0;
  return foldOf(hasChildren, hasChildren && (onPath(mark, node.key, ctx) ?? !ctx.collapsed.has(node.key)));
}

/** A span: its kind, its name and what goes with it, its bar and its time; its rows under it, open or folded. */
function SpanRow({ node, place }: RowProps<"span">) {
  return node.served ? <HopRow node={node} served={node.served} place={place} /> : <OwnRow node={node} place={place} />;
}

function OwnRow({ node, place: { ctx, indent, depth, mark, parent } }: RowProps<"span">) {
  const { span } = node;
  const fold = spanFold(node, mark, ctx);
  const issue = ctx.issueBySpan.get(span.id);
  return (
    <div>
      <button type="button" {...spanButton(ctx, node, mark, fold)} data-root={span.parent_id === null ? "" : undefined}>
        <span className="tp-map-name" style={indent}>
          <CallLead call={answers(span)} span={span}>
            <SpanFold ctx={ctx} node={node} parent={parent} fold={fold} />
            <SpanName span={span} />
          </CallLead>
          <Slot of="status">
            <CallStatus node={node} />
          </Slot>
          <AliasChip value={aliasBeside(span)} />
          <FromTemplate span={span} parent={parent} />
          <SignalNotes span={span} parent={parent} under={childSpans(node)} />
          <MigrationNotes span={span} />
          <Slot of="logs">
            <HiddenLogs count={ctx.hiddenLogs.get(span.id)} shown={ctx.logsShown} onShow={ctx.onShowLogs} />
          </Slot>
          <RowChips>
            {/* Beside the tree, a folded row says what is under it too: its findings don't hide in the fold. */}
            {ctx.issuesIn && (issue || fold === false) ? (
              span.parent_id === null ? null : (
                <IssuesMark ctx={ctx} rowKey={node.key} targets={[span.id]} kind={issue} />
              )
            ) : issue ? (
              <IssueChip kind={issue} className={ISSUE_CHIP_SHRINKS} />
            ) : null}
            {span.parent_id === null && ctx.rootMark ? (
              // biome-ignore lint/a11y/noStaticElementInteractions: inside the row's button; the keys are the row's.
              // biome-ignore lint/a11y/useKeyWithClickEvents: the row's button takes the keys.
              <span
                className="inline-flex flex-none items-center gap-1 phone:contents"
                onClick={(event) => {
                  event.stopPropagation();
                  ctx.onSelect(node.key);
                  // Its queries open the Queries tab, its findings the Issues tab.
                  const opens = (event.target as HTMLElement).closest("[data-opens]") ? "sql" : "issues";
                  ctx.onIssues?.(opens);
                }}
              >
                {ctx.rootMark}
              </span>
            ) : null}
          </RowChips>
        </span>
        <OwnBar span={span} ctx={ctx} />
        <OwnTime span={span} ctx={ctx} />
      </button>
      <RowDetails id={node.key} ctx={ctx} />
      {fold ? (
        <>
          {/* A child's bar never runs past its parent's: an SDK timing starts to the millisecond and durations to
              the microsecond puts a call that ends with its caller a little past it. */}
          <Rows
            nodes={node.children}
            depth={depth + 1}
            ctx={{ ...ctx, within: narrowed(ctx.within, span) }}
            parent={span}
          />
          <CodeRow span={span} ctx={ctx} depth={depth + 1} />
        </>
      ) : null}
    </div>
  );
}

/* ---------- a call and the trace served for it, one row ---------- */

/** The served trace's name, where it says more than the path (a GraphQL operation's): what grows in the row. */
function ServedName({ text, name }: { text: string; name: string }) {
  const shown = sameRoute(text, name) ? "" : name;
  return (
    <span className="tp-map-text tp-map-hop-name" title={shown || undefined}>
      {shown}
    </span>
  );
}

/** The call's bar, the way there and back pale; the server's time inside it, solid, on the call's clock (Clock). */
function HopBar({
  trace,
  span,
  run,
  within,
}: {
  trace: Trace;
  span: Span;
  run: TraceSummary;
  within: Within | undefined;
}) {
  const [from, long] = clipped(span.start, span.duration, within);
  const call = barPlace(trace, from, long);
  const [at, length] = clipped(run.start, run.duration, narrowed(within, span));
  const server = barPlace(trace, at, length);
  return (
    <span className="tp-map-track" aria-hidden="true">
      <span className="tp-map-bar" data-call="" data-past={call.past} style={call.style} />
      <span className="tp-map-bar" data-server="" style={server.style} />
    </span>
  );
}

/**
 * A call merged with the trace another app served for it (see hopOf): open, that trace's rows straight under it, by
 * the chain's rules (one of many deeper down starts folded); a first click selects it, as a span's.
 */
function HopRow({ node, served, place }: { node: SpanNode; served: ServedRun; place: RowPlace }) {
  const { ctx, indent, depth, mark, parent } = place;
  const { span } = node;
  const has = node.children.length > 0;
  const fold = foldOf(has, has && (onPath(mark, node.key, ctx) ?? served.opened !== ctx.collapsed.has(node.key)));
  useChainLoad(served, fold, ctx.onChain);
  const inner = useLinkedContext(served, ctx);
  const root = served.whole?.spans.find((each) => each.parent_id === null);
  const under = { ...inner, within: narrowed(ctx.within, span) };
  const text = hopText(span);
  return (
    <div>
      <button type="button" {...spanButton(ctx, node, mark, fold)} data-hop="">
        <span className="tp-map-name" style={indent}>
          <CallLead span={span}>
            <SpanFold ctx={ctx} node={node} parent={parent} fold={fold} />
            <OpText text={text} kind={span.kind} className="tp-map-hop-path" />
            <span className="tp-map-hop" aria-hidden="true">
              →
            </span>
            <span className="sr-only">served by</span>
            <CallApp node={served} />
            <ServedName text={text} name={served.run.name} />
          </CallLead>
          {/* After what served it: the answer is the served trace's when the call says none. */}
          <Slot of="status">
            <CallStatus node={node} />
          </Slot>
          <FromTemplate span={span} parent={parent} />
          <Slot of="logs">
            <HiddenLogs count={ctx.hiddenLogs.get(span.id)} shown={ctx.logsShown} onShow={ctx.onShowLogs} />
          </Slot>
          <RowChips>
            {ctx.issuesIn ? (
              <IssuesMark ctx={ctx} rowKey={node.key} targets={[span.id]} kind={ctx.issueBySpan.get(span.id)} />
            ) : (
              <>
                <HopIssue span={span} served={served} ctx={ctx} />
                <RunChips trace={served.run} />
              </>
            )}
          </RowChips>
          <LinkedFlame node={served} ctx={ctx} />
        </span>
        <HopBar trace={ctx.trace} span={span} run={served.run} within={ctx.within} />
        <RowTime
          time={span.duration}
          title={node.cut ? `${CUT_NOTE}\n${hopTimes(span, served)}` : hopTimes(span, served)}
        />
      </button>
      <RowDetails id={node.key} ctx={ctx} />
      {fold ? (
        <>
          <Rows nodes={node.children} depth={depth + 1} ctx={under} />
          {/* The served request's own code, as a span's is under its rows: the request is this row. */}
          {root ? <CodeRow span={root} ctx={under} depth={depth + 1} /> : null}
          <CodeRow span={span} ctx={ctx} depth={depth + 1} />
        </>
      ) : null}
    </div>
  );
}

/** The call's own issue (an N+1 of calls), unless the served trace's chips say that one already. */
function HopIssue({ span, served, ctx }: { span: Span; served: ServedRun; ctx: RowContext }) {
  const issue = ctx.issueBySpan.get(span.id);
  if (!issue || served.run.issue_kinds.includes(issue)) return null;
  return <IssueChip kind={issue} className={ISSUE_CHIP_SHRINKS} />;
}

/**
 * What a call's row says before its answer (its fold, kind, text, what served it): short of room, it gives way and is
 * cut at its end, so the answer after it stays whole however narrow the tree and deep the row. A row with no answer
 * to keep (`call` false: a query, a function) is as it was, its text cut first.
 */
function CallLead({ call = true, span, children }: { call?: boolean; span: Span; children: ReactNode }) {
  // No trace answered it: why, in its tooltip.
  const untraced = useUntraced(span.id);
  if (!call) return children;
  return (
    <span
      className="tp-map-lead"
      data-http={span.kind === "http.client" ? "" : undefined}
      data-untraced={untraced === undefined ? undefined : ""}
      title={untraced === undefined ? undefined : untracedNote(untraced)}
    >
      {children}
    </span>
  );
}

/** A trace of its own this trace led to: what it was, when it started, how long it took, a link to it. */
/** Where a linked trace opens: here, or in its own project's console in a tab of its own. */
export function OpenRun({
  run,
  words,
  links,
  remote,
  whole,
}: {
  run: TraceSummary;
  words: { open: string };
  links?: TraceLinks | undefined;
  remote?: Remote | undefined;
  /** The run's trace, when this agent has it whole: it opens with its root row selected. */
  whole?: Trace | undefined;
}) {
  if (remote) {
    return (
      <a className="tp-map-open" href={`${remote.console}#/t/${run.id}`} target="_blank" rel="noopener">
        Open in {remote.project}'s console
      </a>
    );
  }
  // A row of the call tree leads to the run's own call tree, on the row that stands for all of it.
  const open = traceLinkProps(links, run.id, { tab: "tree", span: whole ? rootOf(whole) || undefined : undefined });
  return open ? (
    <a className="tp-map-open" {...open}>
      {words.open}
    </a>
  ) : null;
}
