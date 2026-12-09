import {
  type App,
  type Chain,
  type DataSource,
  Empty,
  type ExploreItem,
  type Related,
  Running as RunningTime,
  Skeleton,
  type Trace,
  TraceView,
  type TraceViewProps,
  WaitingIcon,
} from "@tracepanel/ui";
import { cn } from "@tracepanel/ui/lib/utils";
import { SearchXIcon, UnplugIcon } from "lucide-react";
import { type ReactNode, useCallback, useEffect, useRef, useState } from "react";
import { useServiceCapability } from "./hooks";
import { track, useRefresh } from "./refresh";
import { withShare } from "./ShareDialog";

/** A just-finished request may not be stored yet (the SDK writes in the background): retry briefly. */
const TRACE_RETRIES = 6;
/** On the console's page, opened from a list or a link: a trace that isn't stored says so after one more look. */
const PAGE_RETRIES = 1;
const TRACE_RETRY_MS = 300;
/**
 * How long a trace may be on its way: a view or an action in the browser goes out once it ends (15 s at the longest),
 * a request once the SDK wrote it. Until then a trace that isn't stored is arriving, asked for again and again, less
 * often as it takes longer.
 */
export const ARRIVING_MS = 60_000;
const ARRIVING_RETRY_MS = 3000;
const ULID_TIME = 10;
// An app's clock a little ahead of the browser's.
const CLOCK_SKEW_MS = 10_000;
const CROCKFORD = "0123456789ABCDEFGHJKMNPQRSTVWXYZ";

/** When a trace started, by its id (a ULID: its first ten characters are the time, in ms); null for another id. */
function startedAt(id: string): number | null {
  let ms = 0;
  for (const char of id.slice(0, ULID_TIME)) {
    const value = CROCKFORD.indexOf(char);
    if (value === -1) return null;
    ms = ms * 32 + value;
  }
  return id.length === 26 ? ms : null;
}

/** Whether a trace that isn't stored may still arrive: it started a moment ago, by its id (not in the future). */
function recent(id: string): boolean {
  const started = startedAt(id);
  if (started === null) return false;
  const age = Date.now() - started;
  return age > -CLOCK_SKEW_MS && age < ARRIVING_MS;
}

export interface TraceScreenProps {
  id: string;
  source: DataSource;
  /** The Explore menu for the loaded trace. */
  explore?: ((trace: Trace) => ExploreItem[]) | undefined;
  onTabChange?: TraceViewProps["onTabChange"];
  onTabShown?: TraceViewProps["onTabShown"];
  variant?: "full" | "compact" | "waterfall" | undefined;
  beside?: TraceViewProps["beside"];
  initialTab?: TraceViewProps["initialTab"];
  preferredTab?: TraceViewProps["preferredTab"];
  actions?: TraceViewProps["actions"];
  /** In the panel, before the tabs: the way back to the trace this one was opened from. */
  lead?: TraceViewProps["lead"];
  /** Where linked traces, issues, statements and logs lead. */
  links?: TraceViewProps["links"];
  /** A span to open in the call tree. */
  initialSpan?: string | undefined;
  /** An app of the chain whose traces the tabs start under. */
  initialUnder?: string | undefined;
  /** The part of the time picked in the call tree, and where it goes as it changes. */
  initialSlice?: TraceViewProps["initialSlice"];
  onSliceChange?: TraceViewProps["onSliceChange"];
  /** What the view's parts remember to start from (Back, a link), and where it goes as it changes. */
  initialMemory?: TraceViewProps["initialMemory"];
  onMemoryChange?: TraceViewProps["onMemoryChange"];
  /** The way back when the trace is gone (the console's page); the panel has none to offer. */
  back?: ReactNode;
  /** A Share button, when the source can make a snapshot: the console's trace page. */
  shareable?: boolean | undefined;
  /** Called once the trace has loaded, with it (null when it isn't stored). */
  onLoaded?: ((trace: Trace | null) => void) | undefined;
  /**
   * Whether the trace is known to be on its way (the panel lists it; the agent hasn't stored it yet): it shows as
   * arriving and loads once it is stored. Unset: as its id says, a trace that started a moment ago may still arrive.
   */
  arriving?: boolean | undefined;
  /** Still running in the browser (lib/live): a view still open, a request the page waits for. Its pane says so. */
  running?: Running | undefined;
  /** In the panel's waterfall, in place of the screens for a trace not here yet. */
  waiting?: ReactNode;
}

/**
 * A trace still running in the browser: when it started (µs), whether it is a view (or a request), and where its time
 * stops while it waits for its end, its calls all answered (µs).
 */
export interface Running {
  start: number;
  view: boolean;
  until?: number | undefined;
}

// What each app said, as last loaded: the next trace of the same app opens with its App tab at once (the panel
// reopens the tab used last).
const told = new Map<string, App | null>();

/** What the app that served the trace said about itself, reloaded for each trace: the panel's App tab. */
function useApp(source: DataSource, service: string | null): App | null {
  const [, setLoaded] = useState(0);
  useEffect(() => {
    if (service === null || !source.app) return;
    let cancelled = false;
    const keep = (app: App | null) => {
      told.set(service, app);
      if (!cancelled) setLoaded((count) => count + 1);
    };
    source.app(service).then(keep, () => keep(null));
    return () => {
      cancelled = true;
    };
  }, [source, service]);
  return service === null ? null : (told.get(service) ?? null);
}

/** The app a trace says it is, "" where it says none. */
function serviceName(trace: Trace): string {
  const service = trace.attrs["service.name"];
  return typeof service === "string" ? service : "";
}

/** The service whose App tab the panel shows (its variants are compact and strip); none on a page. */
function serviceOf(trace: Trace | null | undefined, variant: TraceScreenProps["variant"]): string | null {
  const service = trace?.attrs["service.name"];
  const panel = variant === "compact" || variant === "waterfall";
  return panel && typeof service === "string" ? service : null;
}

/** How often the links are asked again while a task the trace enqueued waits for its run: a worker takes it soon. */
const ENQUEUED_ASK_MS = 1_000;
/** How long after its enqueue a task's run is asked for that often; then on the page's clock, as everything else. */
const ENQUEUED_FOLLOW_MS = 60_000;

/**
 * Whether a task this trace enqueued in the last minute has no run linked yet: its row says "waiting for a worker"
 * until the links are asked again.
 */
function awaitsRun(trace: Trace | null, related: Related | undefined, now: number): boolean {
  if (!trace || !related) return false;
  const linked = new Set(Object.values(related.via));
  return trace.spans.some(
    (span) =>
      span.kind === "task.enqueue" &&
      !linked.has(span.id) &&
      now - (span.start + span.duration) / 1000 < ENQUEUED_FOLLOW_MS,
  );
}

/**
 * Traces linked to this one, reloaded while it is open (tasks a request enqueued finish later): on the page's clock,
 * every second while a task it enqueued a moment ago waits for its run, so the run shows as it arrives, and when the
 * view asks (`again`: its chain has a call's trace its links don't yet). Kept with the id they are for: while the
 * next trace loads, the one on screen doesn't get the next one's links.
 */
function useRelated(
  id: string,
  source: DataSource,
  trace: Trace | null,
): { relatedOf: (traceId: string) => Related | undefined; again: () => void } {
  const [related, setRelated] = useState<{ id: string; related: Related } | undefined>(undefined);
  const [asked, setAsked] = useState(0);
  const { cycle, tick } = useRefresh();
  // biome-ignore lint/correctness/useExhaustiveDependencies: `tick` reloads on "refresh now", `cycle` on the clock, `asked` while a run is awaited.
  useEffect(() => {
    let cancelled = false;
    track(source.related(id)).then(
      (result) => !cancelled && setRelated({ id, related: result }),
      () => undefined,
    );
    return () => {
      cancelled = true;
    };
  }, [id, source, cycle, tick, asked]);
  const current = related?.id === id ? related.related : undefined;
  const waiting = trace?.id === id && awaitsRun(trace, current, Date.now());
  // biome-ignore lint/correctness/useExhaustiveDependencies: `current`, each answer, asks again a second after it.
  useEffect(() => {
    if (!waiting) return;
    const timer = window.setTimeout(() => setAsked((count) => count + 1), ENQUEUED_ASK_MS);
    return () => window.clearTimeout(timer);
  }, [waiting, current]);
  const again = useCallback(() => setAsked((count) => count + 1), []);
  return { relatedOf: (traceId) => (related?.id === traceId ? related.related : undefined), again };
}

const loaders = new WeakMap<DataSource, (traceId: string) => Promise<Related>>();

/** Another trace's links, for the call tree to open the chain of calls: one function per source, so it keeps still. */
function relatedLoader(source: DataSource): (traceId: string) => Promise<Related> {
  let load = loaders.get(source);
  if (!load) {
    load = (traceId) => source.related(traceId);
    loaders.set(source, load);
  }
  return load;
}

const chainLoaders = new WeakMap<DataSource, (traceId: string) => Promise<Chain>>();

/** A trace's whole chain of calls, for its tabs to list: one function per source, so it keeps still. */
function chainLoader(source: DataSource): ((traceId: string) => Promise<Chain>) | undefined {
  const chain = source.chain;
  if (!chain) return undefined;
  let load = chainLoaders.get(source);
  if (!load) {
    load = (traceId) => chain(traceId);
    chainLoaders.set(source, load);
  }
  return load;
}

/**
 * What the apps that recorded traces can do, each trace of the chain by its own app: run EXPLAIN (by the app's
 * service), and profile a request when asked (by the trace).
 */
function useAppsCan(source: DataSource) {
  const explains = useServiceCapability(source, "explain");
  const profiles = useServiceCapability(source, "profile");
  return { explains, profilesIn: (trace: Trace) => profiles(serviceName(trace)) };
}

/**
 * A trace's queries' EXPLAIN, where the app that recorded it runs it (`explains`, by its service): the agent asks
 * that app, or the console of that app answers it itself. Undefined where it doesn't.
 */
function explainer(source: DataSource, traceId: string, service: string, explains: (service: string) => boolean) {
  return explains(service) ? (span: string, analyze: boolean) => source.explain(traceId, span, analyze) : undefined;
}

/**
 * What the trace view gets for this trace: its Explore menu, EXPLAIN for its queries and those of the other traces of
 * its chain (where their apps run it), and its actions with Share where it can be shared.
 */
function ownParts(
  trace: Trace,
  source: DataSource,
  given: Pick<TraceScreenProps, "explore" | "actions" | "shareable"> & { explains: (service: string) => boolean },
) {
  const { explore, actions, shareable, explains } = given;
  return {
    explore: explore?.(trace),
    onExplain: explainer(source, trace.id, serviceName(trace), explains),
    explainIn: (traceId: string, service: string) => explainer(source, traceId, service, explains),
    actions: withShare(trace, source, actions, shareable === true),
  };
}

/** The loading bar: on the page inset as the trace's head will be, across the panel. */
export function TraceLoading({ variant }: { variant: TraceScreenProps["variant"] }) {
  // The trace's shape while it loads: its name, its tabs and the first rows where they will be, not a blank pane.
  return (
    <div className={cn("grid gap-5", variant === "full" ? "mx-4 pt-1" : "p-4")} role="status" aria-busy="true">
      <span className="sr-only">Loading</span>
      <div className="flex items-center gap-3">
        <Skeleton width="2.75rem" height="1.25rem" />
        <Skeleton width="18rem" height="1.75rem" />
        <Skeleton width="3rem" />
      </div>
      <div className="flex gap-6 border-b pb-2.5">
        {["6rem", "5.5rem", "4.5rem"].map((width) => (
          <Skeleton key={width} width={width} height="1.125rem" />
        ))}
      </div>
      <div className="grid gap-3.5">
        {["60%", "45%", "70%", "35%"].map((width) => (
          <Skeleton key={width} width={width} />
        ))}
      </div>
    </div>
  );
}

/** What the screen shows for a trace: it, null when it is gone, "arriving" while it is on its way. */
type Loaded = Trace | null | "arriving" | "unreachable";

function isTrace(value: Loaded | undefined): value is Trace {
  return value !== undefined && value !== null && value !== "arriving" && value !== "unreachable";
}

function traceOf(value: Loaded | undefined): Trace | null {
  return isTrace(value) ? value : null;
}

interface Loading {
  id: string;
  source: DataSource;
  /** Quick looks left before it is gone, or on its way. */
  retries: number;
  /** Whether it may still arrive, asked after the quick looks. */
  onItsWay: () => boolean;
  show: (value: Loaded) => void;
}

/**
 * Loads a trace: retried briefly while it may not be stored yet, then, while it is on its way, less and less often
 * until it is stored. Returns the way to stop.
 */
/** How often a trace is asked for again while the agent doesn't answer. */
const UNREACHABLE_RETRY_MS = 3_000;

function loadTrace({ id, source, retries, onItsWay, show }: Loading): () => void {
  let cancelled = false;
  let timer: number | undefined;
  const later = (then: () => void, ms: number) => {
    timer = window.setTimeout(then, ms);
  };
  const missing = (left: number, delay: number) => {
    if (left > 0) return later(() => attempt(left - 1, delay), TRACE_RETRY_MS);
    if (!onItsWay()) return show(null);
    show("arriving");
    later(() => attempt(0, Math.min(delay * 1.5, ARRIVING_RETRY_MS)), delay);
  };
  const attempt = (left: number, delay: number) => {
    source.getTrace(id).then(
      (result) => {
        if (cancelled) return;
        if (result === null) missing(left, delay);
        else show(result);
      },
      // No answer at all (the agent restarting, gone): said as such, not as a trace gone, and asked again.
      () => {
        if (cancelled) return;
        show("unreachable");
        later(() => attempt(left, delay), UNREACHABLE_RETRY_MS);
      },
    );
  };
  // Known to be on its way (the list says so): it says so at once, not after the quick looks, while it is asked for.
  if (onItsWay() && retries > 0) show("arriving");
  attempt(retries, TRACE_RETRY_MS);
  return () => {
    cancelled = true;
    window.clearTimeout(timer);
  };
}

/** Traces loaded before their screen opens (preloadTrace): the screen shows one at once, with no placeholder first. */
const PRELOADED = new Map<string, Trace>();

/** The most traces kept loaded ahead: Follow new's next one, and a few it moved past before they opened. */
const PRELOADED_KEPT = 4;

/**
 * Loads trace `id` ahead of its screen: Follow new opens the next request with its trace there, the one on screen
 * staying until then, not a placeholder in between. Settles either way: one that isn't there loads as ever.
 */
export async function preloadTrace(source: DataSource, id: string): Promise<void> {
  const trace = await source.getTrace(id).catch(() => null);
  if (!trace) return;
  PRELOADED.set(id, trace);
  for (const key of PRELOADED.keys()) if (PRELOADED.size > PRELOADED_KEPT) PRELOADED.delete(key);
}

function preloaded(id: string): { id: string; value: Loaded } | undefined {
  const trace = PRELOADED.get(id);
  return trace ? { id, value: trace } : undefined;
}

/**
 * The trace, once loaded (null when it is gone), retried briefly while it may not be stored yet, and for as long as
 * it is on its way (`arriving`): it shows the moment it is stored. The trace on screen stays until the next one is
 * loaded: following new requests swaps one for the other instead of blinking through an empty pane.
 */
function useTrace(
  id: string,
  source: DataSource,
  onLoaded: ((trace: Trace | null) => void) | undefined,
  variant: TraceScreenProps["variant"],
  arriving: boolean | undefined,
): Loaded | undefined {
  const [loaded, setLoaded] = useState<{ id: string; value: Loaded } | undefined>(() => preloaded(id));
  const waiting = useRef(arriving);
  waiting.current = arriving;
  // Stored at last, as the list says: asked for again at once.
  const known = arriving === false;
  const have = holds(loaded, id);
  // biome-ignore lint/correctness/useExhaustiveDependencies: a new `onLoaded` is no new trace to load.
  useEffect(() => {
    // Loaded already: the list catching up with the store is no reason to load it again. Loaded ahead: told so once.
    if (have) {
      if (PRELOADED.delete(id)) onLoaded?.(traceOf(loaded?.value));
      return;
    }
    const ahead = PRELOADED.get(id);
    if (ahead) {
      PRELOADED.delete(id);
      setLoaded({ id, value: ahead });
      onLoaded?.(ahead);
      return;
    }
    // A request still in flight has the widget's id until its answer names its trace: nothing to ask for yet.
    if (id.startsWith("~")) {
      setLoaded({ id, value: "arriving" });
      return;
    }
    return loadTrace({
      id,
      source,
      retries: retriesFor(variant),
      onItsWay: () => waiting.current ?? recent(id),
      show: (value) => {
        setLoaded({ id, value });
        // Told once there is an answer: a trace, or none; not while it is on its way or the agent is silent.
        if (value !== "arriving" && value !== "unreachable") onLoaded?.(value);
      },
    });
  }, [id, source, variant, known]);
  return shownFor(loaded, id, arriving === true);
}

/** The panel follows requests as they happen, before the agent may have stored them; the page doesn't. */
function retriesFor(variant: TraceScreenProps["variant"]): number {
  return variant === "full" ? PAGE_RETRIES : TRACE_RETRIES;
}

/** Whether the trace `id` is loaded. */
function holds(loaded: { id: string; value: Loaded } | undefined, id: string): boolean {
  return loaded?.id === id && isTrace(loaded.value);
}

/**
 * What the screen shows while it is asked for `id`: what came of it, else the trace before it, which stays on screen
 * while this one loads (that one gone or arriving says nothing of this one). One the list knows is on its way says so
 * at once: the trace before it on screen would read as this one.
 */
function shownFor(
  loaded: { id: string; value: Loaded } | undefined,
  id: string,
  arriving: boolean,
): Loaded | undefined {
  if (loaded?.id === id) return loaded.value;
  return arriving ? "arriving" : before(loaded);
}

/** The trace on screen before: it stays while the next one loads. */
function before(loaded: { id: string; value: Loaded } | undefined): Trace | undefined {
  return traceOf(loaded?.value) ?? undefined;
}

/** The trace pane while there is no trace to show: loading, on its way, or gone. */
function NoTrace({
  loaded,
  variant,
  back,
  running,
}: {
  loaded: Loaded | undefined;
  variant: TraceScreenProps["variant"];
  back: ReactNode;
  running: Running | undefined;
}) {
  if (loaded === undefined) return <TraceLoading variant={variant} />;
  if (loaded === "arriving") return <TraceArriving variant={variant} running={running} />;
  if (loaded === "unreachable") {
    return (
      <Empty title="No answer from Tracepanel" icon={UnplugIcon} page={true}>
        The agent didn't answer: it may be restarting. Trying again…
      </Empty>
    );
  }
  return (
    <Empty title="Trace not found" action={back} icon={SearchXIcon} page={true}>
      It is no longer in the local store: older traces are removed as new ones arrive, and the store starts fresh after
      a Tracepanel upgrade.
    </Empty>
  );
}

/**
 * A trace the list has and the agent hasn't stored yet: it opens here as it arrives. Still running in the browser (a
 * view open, a request the page waits for), it says so, its time ticking, as its row in the list does (lib/live).
 */
function TraceArriving({ variant, running }: { variant: TraceScreenProps["variant"]; running: Running | undefined }) {
  return (
    <div className={cn("grid", variant === "full" ? "" : "h-full")} role="status" aria-busy="true">
      {running ? <StillRunning running={running} /> : <OnItsWay />}
    </div>
  );
}

/** Still running in the browser: a view open, a request the page waits for, its time ticking. */
function StillRunning({ running }: { running: Running }) {
  const { view, start, until } = running;
  return (
    <Empty title={view ? "View still open" : "Request in flight"} icon={RunningIcon} page={true}>
      <RunningTime start={start} until={until} className="tp-arriving-time" />
      {view ? VIEW_RUNS : REQUEST_RUNS}
    </Empty>
  );
}

const VIEW_RUNS =
  "Its trace is sent once it ends: when its calls have answered, or 15 s after it started. Its requests are listed as they answer.";
const REQUEST_RUNS = "The page is still waiting for its answer. Its trace opens here once its app has written it.";

/** Ended, not stored yet. */
function OnItsWay() {
  return (
    <Empty title="Trace on its way" icon={WaitingIcon} page={true}>
      The agent hasn't stored it yet: a view or an action in the browser is sent once it ends, a request once its app
      has written it. It opens here as it arrives.
    </Empty>
  );
}

/** The empty state's icon for a trace still running: the ring every running thing turns. */
function RunningIcon({ className }: { className?: string }) {
  return <span className={cn("tp-running tp-running-big", className)} role="img" aria-label="running" />;
}

export function TraceScreen(props: TraceScreenProps) {
  const { id, source, variant, onLoaded, arriving } = props;
  const loaded = useTrace(id, source, onLoaded, variant, arriving);
  const trace = traceOf(loaded);
  const { relatedOf, again } = useRelated(id, source, trace);
  // The panel (compact, or docked as a strip) has an App tab: the console's trace page doesn't.
  const app = useApp(source, serviceOf(trace, variant));
  const can = useAppsCan(source);
  // Beside the tree, nothing to show yet is one row, not a screen: the record's own, its time ticking.
  if (trace === null && props.waiting && loaded !== null) return props.waiting;
  if (trace === null) return <NoTrace loaded={loaded} variant={variant} back={props.back} running={props.running} />;
  return <LoadedTrace props={props} trace={trace} related={relatedOf(trace.id)} reload={again} app={app} can={can} />;
}

/** The trace, loaded: its view, with what its apps can do and what links to it. */
function LoadedTrace({
  props: {
    id: _id,
    source,
    explore,
    actions,
    shareable,
    back: _back,
    onLoaded: _onLoaded,
    arriving: _arriving,
    running: _running,
    ...shown
  },
  trace,
  related,
  reload,
  app,
  can: { explains, profilesIn },
}: {
  props: TraceScreenProps;
  trace: Trace;
  related: Related | undefined;
  reload: () => void;
  app: App | null;
  can: ReturnType<typeof useAppsCan>;
}) {
  return (
    <TraceView
      key={trace.id}
      trace={trace}
      {...ownParts(trace, source, { explore, actions, shareable, explains })}
      profilesIn={profilesIn}
      {...shown}
      related={related}
      reloadRelated={reload}
      loadRelated={relatedLoader(source)}
      loadChain={chainLoader(source)}
      app={app}
    />
  );
}
