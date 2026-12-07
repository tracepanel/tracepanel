import { BotIcon, MessageSquareTextIcon } from "lucide-react";
import { ago } from "./format";
import { cn } from "./lib/utils";
import { linkProps, type TraceLinks } from "./links";
import type { Note } from "./types";

/** A trace an AI coding agent made (its `request` tool): the same small mark in every list of traces. */
export function AgentMark({ className }: { className?: string | undefined }) {
  return (
    <span
      className={cn(
        "inline-flex shrink-0 items-center gap-0.5 rounded-sm border border-brand/35 bg-brand-soft px-1 text-2xs leading-4 font-medium text-brand",
        className,
      )}
      title="Made by an AI coding agent (its request tool, through the MCP server)"
    >
      <BotIcon className="size-3" aria-hidden="true" />
      agent
    </span>
  );
}

/** Who left a note and when: its session's client, how long ago, the session's page where there is one. */
function NoteSource({ note, links }: { note: Note; links?: TraceLinks | undefined }) {
  const by = note.source === "report" ? "report" : (note.client ?? "") || "agent";
  const session = note.session_id && links?.session ? links.session(note.session_id) : undefined;
  return (
    <span className="shrink-0 text-xs text-muted-foreground">
      {session ? (
        <a {...linkProps(links, session)} className="text-muted-foreground hover:text-foreground hover:underline">
          {by}
        </a>
      ) : (
        by
      )}{" "}
      · {ago(note.time)}
    </span>
  );
}

/** One note: what the agent said, then who and when. */
export function AgentNote({ note, links }: { note: Note; links?: TraceLinks | undefined }) {
  return (
    <li className="flex min-w-0 items-baseline gap-2">
      <MessageSquareTextIcon className="size-3.5 shrink-0 translate-y-0.5 text-brand" aria-hidden="true" />
      <span className="min-w-0 flex-1 [overflow-wrap:anywhere]">{note.text}</span>
      <NoteSource note={note} links={links} />
    </li>
  );
}

/**
 * What AI coding agents said of a trace (`annotate`, a report's summary on its after trace), above its tabs: the
 * developer sees on the trace itself what the agent changed and why.
 */
export function AgentNotes({ notes, links }: { notes: readonly Note[] | undefined; links?: TraceLinks | undefined }) {
  if (!notes?.length) return null;
  return (
    <section
      className="tp-agent-notes mx-3 my-2 rounded-md border border-brand/25 bg-brand-soft/60 px-3 py-2 text-sm"
      aria-label="Agent notes"
    >
      <ul className="grid gap-1">
        {notes.map((note) => (
          <AgentNote key={note.id} note={note} links={links} />
        ))}
      </ul>
    </section>
  );
}
