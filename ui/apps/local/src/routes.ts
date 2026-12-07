import type { TraceAt, TraceLinks } from "@tracepanel/ui";
import { readJson, writeItem } from "@tracepanel/ui/lib/storage";
import { useEffect, useState } from "react";

/** Where work comes in: each has an overview of its groups and a list of its calls. */
export type EntrySection = "endpoints" | "graphql" | "tasks" | "websockets" | "jobs" | "rpc" | "pages";
const ENTRY_SECTIONS: EntrySection[] = ["endpoints", "graphql", "tasks", "websockets", "jobs", "rpc", "pages"];

/** A system's page of operations: `calls/sql`, `calls/redis`, `calls/mongodb`, `calls/neo4j`… one per system in the data. */
export type CallsSection = `calls/${string}`;

/** `traces` is search results (⌘K "search all"), not a menu item. */
export type Section =
  | EntrySection
  | "agent"
  | "services"
  | CallsSection
  | "aws"
  | "mails"
  | "logs"
  | "errors"
  | "issues"
  | "traces";
const SECTIONS: Section[] = [
  ...ENTRY_SECTIONS,
  "agent",
  "services",
  "aws",
  "mails",
  "logs",
  "errors",
  "issues",
  "traces",
];

/** An entry point's list: every call (what a page opens on), or its groups. */
export type EntryView = "calls" | "overview";

// What `view=` says: every call, the groups, or Live on (an old link to Tasks' Live).
const VIEWS: Record<string, { view?: EntryView; live?: boolean }> = {
  calls: { view: "calls" },
  overview: { view: "overview" },
  live: { live: true },
};

/**
 * `#/<section>?q=…` a section, every call (`&view=overview` its groups), `#/group/<section>/<key>` one group of
 * an entry point (an endpoint, an operation, a task, a consumer, a job), `#/t/<id>?from=…&tab=…` a trace: one page wherever it is opened from,
 * with `from` (the hash it was opened from) for the way back and `part`/`range` the part of its time picked, `#/app/<service>` an app's settings and versions. `view=live` (Tasks' Live was a list of its own once)
 * opens the section with Live on (`live`): it is read, never written. `#/agent/<id>` an AI coding agent's session.
 */
export type Route =
  | { name: "home" }
  | { name: Section; q: string; view?: EntryView | undefined; open?: string | undefined; live?: boolean | undefined }
  | { name: "group"; section: EntrySection; key: string; q?: string | undefined }
  | {
      name: "trace";
      id: string;
      from?: string | undefined;
      tab?: string | undefined;
      span?: string | undefined;
      /** The part of the time picked in the call tree: kinds of calls (`sql view`), a stretch in ms (`12.4-18.9`). */
      part?: string | undefined;
      range?: string | undefined;
      /** `all`: every log record in the call tree, its info and debug ones too. */
      logs?: string | undefined;
      /** An app of the trace's chain: its tabs list what that app's traces did ("Under library-api"). */
      under?: string | undefined;
      /** The Profile tab's choices: `memory` (else its time), `own` or `all` frames, the stretch it opened at. */
      profile?: string | undefined;
      frames?: string | undefined;
      at?: string | undefined;
    }
  | { name: "issue"; fingerprint: string; error?: boolean | undefined; q?: string | undefined }
  | { name: "app"; service: string }
  | { name: "session"; id: string };

/** A trace id: a ULID, in Crockford's alphabet (no I, L, O or U). */
export const TRACE_ID = /^[0-9A-HJKMNP-TV-Z]{26}$/;

// A search's period: its since:/until: terms, which every list of the same traces can take.
const PERIOD_TERM = /^(?:since|until):\S+$/;

export function periodOf(q: string): string {
  return q
    .split(/\s+/)
    .filter((term) => PERIOD_TERM.test(term))
    .join(" ");
}

/** `q` looking at `period` instead of its own. */
export function withPeriod(q: string, period: string): string {
  const rest = q.split(/\s+/).filter((term) => term && !PERIOD_TERM.test(term));
  return [...rest, ...period.split(/\s+/).filter(Boolean)].join(" ");
}

/** The period of the page on screen: a link into a group or a list keeps looking at it. */
export function currentPeriod(): string {
  const route = parse(location.hash);
  return "q" in route && route.q ? periodOf(route.q) : "";
}

// What Slower than keeps (`duration>500ms`), or the slow call a request made (`call:… call_duration>100ms`).
const SLOWER_TERM = /^(?:call_)?duration>=?\S+$/;
const CALL_TERM = /^call:\S+$/;

/**
 * The Slower than terms of a search, as a group's page takes them from its list: `duration>`, and `call_duration>`
 * with the `call:` it is about. Empty without them.
 */
export function slowerTermsOf(q: string): string {
  const terms = q.split(/\s+/).filter(Boolean);
  const call = terms.some((term) => term.startsWith("call_duration>"));
  return terms.filter((term) => SLOWER_TERM.test(term) || (call && CALL_TERM.test(term))).join(" ");
}

/**
 * One group's page, over the period the page it is opened from looks at, and with its Slower than: a list of the
 * slow calls opens on the group's slow calls ("12 of 340 calls over 500 ms").
 */
export function groupRoute(section: EntrySection, key: string): Route {
  const route = parse(location.hash);
  const q = "q" in route && route.q ? [periodOf(route.q), slowerTermsOf(route.q)].filter(Boolean).join(" ") : "";
  return { name: "group", section, key, q: q || undefined };
}

/** One endpoint's group: its key is "METHOD route", the way the agent's issue endpoints write it too. */
export function endpointGroup(method: string, route: string): Route {
  return groupRoute("endpoints", `${method} ${route}`);
}

/** An issue's page, remembering whether it is an error (listed under Errors) or another finding. */
export function issueRoute(fingerprint: string, kind: string): Route {
  return { name: "issue", fingerprint, error: kind === "error", q: currentPeriod() || undefined };
}

const CALLS_SECTION = /^calls\/[\w.:-]+$/;

/** A system's page. */
export function callsSection(system: string): CallsSection {
  return `calls/${system}`;
}

/** The system a page lists the operations of, or null for any other page. */
export function systemOfSection(section: string): string | null {
  return CALLS_SECTION.test(section) ? section.slice("calls/".length) : null;
}

function sectionOf(path: string): Section | null {
  return (SECTIONS as string[]).includes(path) || CALLS_SECTION.test(path) ? (path as Section) : null;
}

export function isEntry(section: string): section is EntrySection {
  return (ENTRY_SECTIONS as string[]).includes(section);
}

/** `issue/<fingerprint>?in=errors&q=…`: an issue's page. */
function issueOf(path: string, params: URLSearchParams): Route | null {
  const issue = /^issue\/([0-9a-f]{16})$/.exec(path);
  if (!issue?.[1]) return null;
  return {
    name: "issue",
    fingerprint: issue[1],
    error: params.get("in") === "errors",
    q: params.get("q") || undefined,
  };
}

/** `agent/<id>`: an AI coding agent's session. */
function sessionOf(path: string): Route | null {
  const session = /^agent\/([0-9A-Za-z-]{1,64})$/.exec(path);
  return session?.[1] ? { name: "session", id: session[1] } : null;
}

/** `app/<service>`: an app's page. */
function appOf(path: string): Route | null {
  const app = /^app\/(.+)$/.exec(path);
  return app?.[1] ? { name: "app", service: decodeURIComponent(app[1]) } : null;
}

// What a trace's address says besides its id: where it was opened from, its tab, its span, the part of its time.
// The view's own (span, profile, frames, at) are the keys it remembers them by (VIEW_PARAMS).
const TRACE_PARAMS = ["from", "tab", "span", "part", "range", "logs", "under", "profile", "frames", "at"] as const;

/** `t/<id>?from=…&tab=…`: a trace's page. */
function traceOf(path: string, params: URLSearchParams): Route | null {
  // `traces/` is how the widget wrote it before; old links still open.
  const trace = /^(?:t|traces)\/(.+)$/.exec(path);
  if (!(trace?.[1] && TRACE_ID.test(trace[1]))) return null;
  const given = TRACE_PARAMS.flatMap((key) => {
    const value = params.get(key);
    return value === null ? [] : [[key, value] as const];
  });
  return { name: "trace", id: trace[1], ...Object.fromEntries(given) };
}

/** A trace's address: its id, then what it says besides. */
function traceAddress(route: Extract<Route, { name: "trace" }>): string {
  const params = new URLSearchParams();
  for (const key of TRACE_PARAMS) {
    const value = route[key];
    if (value) params.set(key, value);
  }
  return `#/t/${route.id}${params.size ? `?${params}` : ""}`;
}

export function parse(hash: string): Route {
  const raw = hash.replace(/^#\/?/, "");
  const [path = "", query = ""] = raw.split("?");
  const params = new URLSearchParams(query);
  const q = params.get("q") ?? "";
  const named = issueOf(path, params) ?? appOf(path) ?? sessionOf(path);
  if (named) return named;
  const trace = traceOf(path, params);
  if (trace) return trace;
  const group = /^group\/([a-z]+)\/(.+)$/.exec(path);
  if (group?.[1] && group[2] && isEntry(group[1])) {
    return { name: "group", section: group[1], key: decodeURIComponent(group[2]), q: q || undefined };
  }
  const section = sectionOf(path);
  if (section) {
    return { name: section, q, open: params.get("open") ?? undefined, ...VIEWS[params.get("view") ?? ""] };
  }
  return { name: "home" };
}

/** Errors and other issues share a page; `in` says which list it belongs to, for the crumbs and the menu. */
function issueHref(route: Extract<Route, { name: "issue" }>): string {
  const params = new URLSearchParams();
  if (route.error) params.set("in", "errors");
  if (route.q) params.set("q", route.q);
  return `#/issue/${route.fingerprint}${params.size ? `?${params}` : ""}`;
}

export function href(route: Route): string {
  if (route.name === "home") return "#/";
  if (route.name === "trace") return traceAddress(route);
  if (route.name === "issue") return issueHref(route);
  if (route.name === "app") return `#/app/${encodeURIComponent(route.service)}`;
  if (route.name === "session") return `#/agent/${route.id}`;
  if (route.name === "group") {
    const query = route.q ? `?${new URLSearchParams({ q: route.q })}` : "";
    return `#/group/${route.section}/${encodeURIComponent(route.key)}${query}`;
  }
  const params = new URLSearchParams();
  if (route.q) params.set("q", route.q);
  // Every call is what a section opens on; its groups are named.
  if (route.view === "overview") params.set("view", "overview");
  // The row a list has open (a statement, a log record, an email): it is still open after Back.
  if (route.open) params.set("open", route.open);
  return `#/${route.name}${params.size ? `?${params}` : ""}`;
}

// In the widget's iframe a new entry would land in the page's own history: Back would step through the panel.
const EMBEDDED = window.parent !== window;

/** Go to a console address (`#/…`), as a link in the console would. */
export function follow(target: string, replace = false): void {
  if (replace || EMBEDDED) {
    // The entry's own state (its scroll, see scroll.ts) stays with it. The address is the page's own, not one
    // under the document's base: in an about:srcdoc frame (the MCP App) that is the host's.
    history.replaceState(history.state, "", `${location.href.split("#")[0]}${target}`);
    window.dispatchEvent(new HashChangeEvent("hashchange"));
  } else {
    location.hash = target;
  }
}

export function go(route: Route, replace = false): void {
  follow(href(route), replace);
}

/** Open a console address in a new tab, as Cmd-click or a middle click on a link would. */
export function openInNewTab(target: string): void {
  window.open(`${location.href.split("#")[0]}${target}`, "_blank", "noopener");
}

/**
 * Where a trace opens from here: its page, remembering this page as the way back. From one trace to a linked one, the
 * way back is that trace as it is on screen (its tab, its row, its own way back): Back and the crumbs go where the
 * browser's Back goes.
 */
export function traceHref(id: string, tab?: string, span?: string, at?: string): string {
  return href({ name: "trace", id, from: location.hash || undefined, tab, span, at });
}

/** A linked trace's address with nothing to go back to (the panel's links to the console, a snapshot's). */
function linkedHref(id: string, at: TraceAt | undefined): string {
  return href({ name: "trace", id, tab: at?.tab, span: at?.span, at: at?.stretch });
}

/** Where a trace's parts lead in the console: linked traces, issues, every request with a call, its logs. */
export function consoleLinks(prefix = "", newTab = false): TraceLinks {
  return {
    trace: (id, at) => `${prefix}${prefix ? linkedHref(id, at) : traceHref(id, at?.tab, at?.span, at?.stretch)}`,
    issue: (fingerprint, kind) => `${prefix}${href(issueRoute(fingerprint, kind))}`,
    call: (key) => `${prefix}${href({ name: "traces", q: `call:${key}` })}`,
    search: (q) => `${prefix}${href({ name: "traces", q })}`,
    logs: (traceId, filters) =>
      `${prefix}${href({ name: "logs", q: [`chain:${traceId}`, filters].filter(Boolean).join(" ") })}`,
    app: (service) => `${prefix}${href({ name: "app", service })}`,
    session: (id) => `${prefix}${href({ name: "session", id })}`,
    newTab,
  };
}

/** Open a trace on its page, remembering where from: every list in the console opens traces this way. */
export function openTrace(id: string, tab?: string): void {
  follow(traceHref(id, tab));
}

// The console's history entries in this browser tab, each numbered in its own `history.state` (`entry`), and the
// address of each by its number: an in-app Back knows whether the entry before is where it means to go, and then
// goes Back as the browser would, with that entry's scroll and view (NAVIGATION.md, rule 4).
const TRAIL_KEY = "tracepanel:trail";
let entry = -1;

function readTrail(): string[] {
  const trail = readJson(TRAIL_KEY, "sessionStorage");
  return Array.isArray(trail) ? trail.map((each) => (typeof each === "string" ? each : "")) : [];
}

/** Numbers the entry on screen, if it is new, and notes its address (a tab switch replaces it in place). */
function noteEntry(): void {
  const state: Record<string, unknown> = history.state && typeof history.state === "object" ? history.state : {};
  const trail = readTrail();
  if (typeof state["entry"] === "number") {
    entry = state["entry"];
  } else {
    // A new entry: the ones after the one it was made from are gone, as the browser's Forward is.
    entry += 1;
    trail.length = Math.max(entry, 0);
    history.replaceState({ ...state, entry }, "");
  }
  trail[entry] = location.hash;
  // Where it can't be kept, Back always goes to its address.
  writeItem(TRAIL_KEY, JSON.stringify(trail), "sessionStorage");
}

/**
 * Back to `target`, the page this one was opened from: the browser's Back where the entry before is that page (its
 * scroll and view come back with it), else to its address (a reload, a link opened in a new tab).
 */
export function goBack(target: string): void {
  if (!EMBEDDED && entry > 0 && readTrail()[entry - 1] === target) history.back();
  else follow(target);
}

export function useRoute(): Route {
  const [route, setRoute] = useState(() => parse(location.hash));
  useEffect(() => {
    const onChange = () => {
      if (!EMBEDDED) noteEntry();
      setRoute(parse(location.hash));
    };
    window.addEventListener("hashchange", onChange);
    // Child effects run first: a redirect made before this listener existed (home → HTTP) must still count.
    onChange();
    return () => window.removeEventListener("hashchange", onChange);
  }, []);
  return route;
}
