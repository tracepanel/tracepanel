// A table's columns as the reader arranges them: a header edge to drag for a wider or narrower column, and a menu to
// show or hide columns. The choices live in useColumns, per browser. Every list of the console is built from these:
// DataTable, and LogTable with rows of its own.

import { cn } from "@tracepanel/ui/lib/utils";
import { Columns3CogIcon, GripVerticalIcon, XIcon } from "lucide-react";
import {
  type DragEvent,
  type HTMLAttributes,
  type KeyboardEvent,
  type PointerEvent,
  type ReactNode,
  useLayoutEffect,
  useRef,
  useState,
} from "react";
import { useBeside } from "./beside";
import { Button } from "./components/ui/button";
import {
  DropdownMenu,
  DropdownMenuCheckboxItem,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuLabel,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "./components/ui/dropdown-menu";
import { TableHead, TableHeader, TableRow } from "./components/ui/table";
import { useMenuOpen } from "./hooks/useCloseOnBlur";
import type { ColumnSpec, Columns } from "./hooks/useColumns";

/** A column's name in a table's header, every table's and the lists drawn as one (a profile's functions). */
export const HEAD_TEXT =
  "text-xs font-semibold tracking-wide text-(--tp-table-head-text) uppercase light:text-2xs light:font-medium light:tracking-[0.06em]";
/**
 * One header for every list, the logs' too: a header cell's height, type and padding. The table's own text is
 * `text-base`. On white, lower and lighter type on a quiet band, the rows carry the weight.
 */
const HEAD_CELL = `h-10 px-5 first:pl-6 phone:px-3 phone:first:pl-4 light:h-[2.125rem] ${HEAD_TEXT}`;

/**
 * How tall a list's rows are: `default` for the lists of records a reader scans a row at a time, `compact` for a
 * stream read many lines at once (the logs), one line of text with little room around it.
 */
export type Density = "default" | "compact" | "dense";

// On white every list's text is 13px (monospace a half step smaller, as it reads larger), the records' rows 36px.
const LIGHT_TEXT = "light:text-sm light:[&_.font-mono]:text-[0.78125rem]";
const BODY_CELLS = new Map<Density, string>([
  ["default", `px-5 py-3 first:pl-6 phone:px-3 phone:first:pl-4 light:py-2 ${LIGHT_TEXT}`],
  ["compact", `px-5 py-1.5 first:pl-6 phone:px-3 phone:first:pl-4 ${LIGHT_TEXT}`],
  // Beside the panel's waterfall: a row of a line, as the tree's rows are.
  ["dense", `h-[1.625rem] px-5 py-0.5 first:pl-6 phone:px-3 phone:first:pl-4 ${LIGHT_TEXT}`],
]);

/** A body cell's padding at the list's density: the same sides for every list, the height by density. */
export function bodyCell(density: Density): string {
  return BODY_CELLS.get(density) ?? "";
}

/** What the columns menu's own column takes, in rem: the header's last cell, empty in every row. */
export const MENU_REM = 2.25;

/** The narrowest a column gets, and what the column that takes the rest keeps at least without a `min` of its own. */
const MIN_WIDTH = 40;
const MIN_REST = 160;
/** The share of a narrow table's room the column that takes the rest keeps at least. */
const REST_SHARE = 0.45;
/** The arrow keys move the edge as a drag would. */
const KEY_STEPS = new Map([
  ["ArrowLeft", -16],
  ["ArrowRight", 16],
]);

/** Which edge of its header a column is dragged by: the one toward the column that takes the rest. */
type ColumnEdge = "start" | "end";

function rowOf(head: HTMLTableCellElement): HTMLTableRowElement | null {
  return head.parentElement instanceof HTMLTableRowElement ? head.parentElement : null;
}

/** What the other columns of a fixed width take. */
function othersWidth(head: HTMLTableCellElement): number {
  const others = Array.from(rowOf(head)?.cells ?? []).filter(
    (cell) => cell !== head && !cell.hasAttribute("data-flex"),
  );
  return others.reduce((sum, cell) => sum + cell.offsetWidth, 0);
}

function roomOf(head: HTMLTableCellElement): number {
  return head.closest("[data-slot=table-container]")?.clientWidth ?? Number.POSITIVE_INFINITY;
}

/** The widest a column can get with every other column as it is and the flexible one at its minimum. */
function widest(head: HTMLTableCellElement): number {
  return roomOf(head) - othersWidth(head) - MIN_REST;
}

/** What a header takes to show its name whole: its name's own width and the cell's sides. */
function headFloor(head: HTMLTableCellElement): number {
  const name = head.querySelector(".truncate");
  if (!name) return MIN_WIDTH;
  const style = getComputedStyle(head);
  return Math.ceil(name.scrollWidth + Number.parseFloat(style.paddingLeft) + Number.parseFloat(style.paddingRight));
}

/** A width the column can take: never so narrow its header's name is cut, nor wider than the room leaves it. */
function clamp(head: HTMLTableCellElement, width: number): number {
  return Math.max(MIN_WIDTH, headFloor(head), Math.min(width, widest(head)));
}

/** Where a cell's text ends, truncated or not: an ellipsis only paints over text that is laid out in full. */
function textRight(cell: Element): number {
  const walker = document.createTreeWalker(cell, NodeFilter.SHOW_TEXT);
  const range = document.createRange();
  let right = 0;
  for (let node = walker.nextNode(); node; node = walker.nextNode()) {
    range.selectNodeContents(node);
    right = Math.max(right, range.getBoundingClientRect().right);
  }
  return right;
}

function contentWidth(cell: HTMLTableCellElement): number {
  const right = textRight(cell);
  if (right === 0) return 0;
  return right - cell.getBoundingClientRect().left + Number.parseFloat(getComputedStyle(cell).paddingRight);
}

/** The column's cells: its header, and its cell in each record's row (not the opened details under one). */
function columnCells(head: HTMLTableCellElement): HTMLTableCellElement[] {
  const count = rowOf(head)?.cells.length ?? 0;
  const rows = Array.from(head.closest("table")?.tBodies[0]?.rows ?? []);
  const cells = rows.filter((row) => row.cells.length === count).map((row) => row.cells[head.cellIndex]);
  return [head, ...cells.filter((cell) => cell !== undefined)];
}

/** As wide as its widest value: what a double click on the edge does. */
function fitted(head: HTMLTableCellElement): number {
  return clamp(head, Math.ceil(Math.max(...columnCells(head).map(contentWidth))) + 1);
}

/** What an arrow key does to the width: toward the column that takes the rest narrows the other way. */
function keyStep(key: string, edge: ColumnEdge): number {
  const step = KEY_STEPS.get(key) ?? 0;
  return edge === "end" ? step : -step;
}

/** The width a key gives a column: an arrow moves its edge, Enter fits it to its values; other keys none. */
function keyWidth(head: HTMLTableCellElement, key: string, edge: ColumnEdge): number | undefined {
  if (key === "Enter") return fitted(head);
  const step = keyStep(key, edge);
  return step === 0 ? undefined : clamp(head, head.offsetWidth + step);
}

function headOf(handle: HTMLElement): HTMLTableCellElement | null {
  return handle.closest("th");
}

/** The edge to drag; arrow keys move it too, Enter or a double click fits the column to its values. */
function ResizeHandle({
  label,
  edge,
  width,
  onDraft,
  onWidth,
}: {
  label: string;
  edge: ColumnEdge;
  width: number | undefined;
  onDraft: (width: number | undefined) => void;
  onWidth: (width: number) => void;
}) {
  const start = useRef<{ x: number; width: number; last: number } | null>(null);
  const sign = edge === "end" ? 1 : -1;
  const down = (event: PointerEvent<HTMLDivElement>) => {
    const head = headOf(event.currentTarget);
    if (!head) return;
    event.preventDefault();
    event.currentTarget.setPointerCapture(event.pointerId);
    start.current = { x: event.clientX, width: head.offsetWidth, last: head.offsetWidth };
  };
  const move = (event: PointerEvent<HTMLDivElement>) => {
    const head = headOf(event.currentTarget);
    if (!start.current || !head) return;
    start.current.last = clamp(head, start.current.width + sign * (event.clientX - start.current.x));
    onDraft(start.current.last);
  };
  const up = () => {
    if (start.current) onWidth(start.current.last);
    start.current = null;
    onDraft(undefined);
  };
  const key = (event: KeyboardEvent<HTMLDivElement>) => {
    const head = headOf(event.currentTarget);
    const next = head ? keyWidth(head, event.key, edge) : undefined;
    if (next === undefined) return;
    event.preventDefault();
    onWidth(next);
  };
  const fit = (event: { currentTarget: HTMLElement }) => {
    const head = headOf(event.currentTarget);
    if (head) onWidth(fitted(head));
  };
  return (
    // biome-ignore lint/a11y/useSemanticElements: an <hr> can't be focused and dragged; a separator role can.
    <div
      role="separator"
      aria-orientation="vertical"
      aria-label={`Resize the ${label} column`}
      aria-valuenow={width === undefined ? undefined : Math.round(width)}
      aria-valuemin={MIN_WIDTH}
      tabIndex={0}
      title="Drag to resize, double-click to fit"
      className={cn(
        "absolute inset-y-0 z-10 w-2 cursor-col-resize touch-none outline-none",
        "after:absolute after:inset-y-2 after:left-1/2 after:w-px after:bg-border",
        // A step darker than the border while it is the one in hand, gray as the table: the brand's color is for
        // what the reader picked. Focused from the keyboard, it is thicker too.
        "hover:after:inset-y-0 hover:after:bg-muted-foreground active:after:inset-y-0 active:after:bg-muted-foreground",
        "focus-visible:after:inset-y-0 focus-visible:after:w-0.5 focus-visible:after:bg-muted-foreground",
        edge === "end" ? "-right-1" : "-left-1",
      )}
      onPointerDown={down}
      onPointerMove={move}
      onPointerUp={up}
      onPointerCancel={up}
      onKeyDown={key}
      onDoubleClick={fit}
    />
  );
}

/** How a table's header names are set, read from its header: the font, the letter spacing, a cell's two sides. */
interface HeadType {
  font: string;
  spacing: number;
  sides: number;
}

function headTypeOf(table: HTMLTableElement | null): HeadType | undefined {
  const cell = table?.tHead?.rows[0]?.cells[0];
  if (!cell) return undefined;
  const style = getComputedStyle(cell);
  return {
    font: `${style.fontWeight} ${style.fontSize} ${style.fontFamily}`,
    spacing: Number.parseFloat(style.letterSpacing) || 0,
    sides: Number.parseFloat(style.paddingLeft) + Number.parseFloat(style.paddingRight),
  };
}

let measurer: CanvasRenderingContext2D | null | undefined;
const nameWidths = new Map<string, number>();

/** A header name's width in px, in capitals as the header shows it. */
function nameWidth(label: string, type: HeadType): number {
  const key = `${type.font}|${type.spacing}|${label}`;
  const known = nameWidths.get(key);
  if (known !== undefined) return known;
  measurer ??= document.createElement("canvas").getContext("2d");
  if (!measurer) return 0;
  measurer.font = type.font;
  const width = measurer.measureText(label.toUpperCase()).width + type.spacing * label.length;
  nameWidths.set(key, width);
  return width;
}

/** The narrowest a column gets on its own: its header's name whole. Before the header is measured, the minimum. */
function floorOf(spec: ColumnSpec, type: HeadType | undefined): number {
  return type ? Math.max(MIN_WIDTH, Math.ceil(nameWidth(spec.label, type) + type.sides) + 1) : MIN_WIDTH;
}

/** A column's width in px: as dragged, or by default; the column that takes the rest at its minimum. */
function wantedWidth(columns: Columns, spec: ColumnSpec, rem: number, type: HeadType | undefined, room = 0): number {
  const width = spec.width === undefined ? restMin(spec, rem, room) : (columns.widthOf(spec.id) ?? spec.width * rem);
  return Math.max(width, floorOf(spec, type));
}

/**
 * What the column that takes the rest keeps at least, in px: on a narrow screen (a phone) never more than its share
 * of the room, so the name column stays and the other columns go instead; a `firm` one never more than the room.
 */
function restMin(spec: ColumnSpec | undefined, rem: number, room = 0): number {
  const least = spec?.min === undefined ? MIN_REST : spec.min * rem;
  if (room <= 0) return least;
  return Math.min(least, spec?.firm ? room : Math.round(room * REST_SHARE));
}

/**
 * Whether a column keeps its width when the table is narrow: a column of numbers or one value's width (a time, a
 * badge), cut it would say less.
 */
const keepsWidth = (spec: ColumnSpec) => Boolean(spec.fixed || spec.num);

/**
 * The shown columns that fit in `room`: while they don't, the ones that may be left out go, the highest `drop`
 * first; on a screen narrower still (a phone), the others too, from the end. Anywhere else the others go only when
 * the table can't hold them even narrowed, the column that takes the rest at its least: it never gets less. Never
 * the column that takes the rest, a required one or one the reader showed. Before the table is measured, all of them.
 */
function fitting<S extends ColumnSpec>(
  columns: Columns,
  shown: readonly S[],
  room: number,
  rem: number,
  type: HeadType | undefined,
): S[] {
  if (room <= 0) return [...shown];
  const droppable = shown
    .filter((spec) => spec.drop !== undefined && !columns.chosen(spec.id))
    .sort((a, b) => (b.drop ?? 0) - (a.drop ?? 0));
  const last = shown
    .filter((spec) => spec.drop === undefined && spec.width !== undefined && !spec.required && !columns.chosen(spec.id))
    .reverse();
  let kept = [...shown];
  const wanted = () => kept.reduce((total, spec) => total + wantedWidth(columns, spec, rem, type, room), 0);
  // The ones without a `drop` go before any column is narrowed on a phone only (as `phone:` in theme.css).
  for (const spec of [...droppable, ...(onPhone() ? last : [])]) {
    if (wanted() <= room) break;
    kept = kept.filter((each) => each !== spec);
  }
  // Narrowed as far as they go, and still no room for the rest's least: the next from the end goes, at any width.
  const needed = () => {
    const widths = fitWidths(columns, kept, room, rem, type);
    const rest = kept.find((spec) => spec.width === undefined);
    const taken = [...widths.values()].reduce((total, width) => total + width, 0);
    return taken + (rest ? restMin(rest, rem, room) : 0);
  };
  for (const spec of last) {
    if (!kept.includes(spec)) continue;
    if (needed() <= room) break;
    kept = kept.filter((each) => each !== spec);
  }
  return kept;
}

/** A phone's screen, as the `phone:` variant (theme.css) has it: a narrow console, or a narrow touch screen. */
function onPhone(): boolean {
  if (typeof window === "undefined") return false;
  const narrow = window.matchMedia("(max-width: 40rem)").matches;
  const embedded = document.documentElement.hasAttribute("data-embedded");
  return narrow && (!embedded || window.matchMedia("(pointer: coarse)").matches);
}

/**
 * Each column's width in px, as dragged or by default: the ones that may be narrowed scaled down together when the
 * room left to the column that takes the rest would fall under its minimum (a narrow panel, one column too many);
 * none narrower than its header's name.
 */
function fitWidths(
  columns: Columns,
  shown: readonly ColumnSpec[],
  room: number,
  rem: number,
  type: HeadType | undefined,
): Map<string, number> {
  const wanted = shown.flatMap((spec) =>
    spec.width === undefined ? [] : [[spec, wantedWidth(columns, spec, rem, type)] as const],
  );
  // Fixed columns keep their width; the others share what is left.
  const sum = (fixed: boolean) =>
    wanted.reduce((total, [spec, width]) => (keepsWidth(spec) === fixed ? total + width : total), 0);
  const total = sum(false);
  const left =
    room -
    sum(true) -
    restMin(
      shown.find((spec) => spec.width === undefined),
      rem,
      room,
    );
  const scale = room > 0 && total > left ? Math.max(left, 0) / total : 1;
  const fit = (spec: ColumnSpec, width: number) =>
    keepsWidth(spec) ? width : Math.max(width * scale, floorOf(spec, type));
  return new Map(wanted.map(([spec, width]) => [spec.id, Math.floor(fit(spec, width))]));
}

/**
 * The columns as they fit in the room the table has, kept current as it resizes: `columns` with the ones left out
 * for room gone from `shown`, and each one's width. `reserved` (rem) is what columns outside the spec take, a menu's;
 * `ref` goes on the table. Measured again as the theme or the fonts change what a header's name takes.
 */
export function useColumnWidths<C extends Columns>(given: C, reserved: number) {
  const ref = useRef<HTMLTableElement>(null);
  const [room, setRoom] = useState<{ width: number; rem: number; type?: HeadType | undefined }>({
    width: 0,
    rem: 16,
  });
  useLayoutEffect(() => {
    const container = ref.current?.parentElement;
    if (!container) return;
    const measure = () =>
      setRoom({
        width: container.clientWidth,
        rem: Number.parseFloat(getComputedStyle(document.documentElement).fontSize) || 16,
        type: headTypeOf(ref.current),
      });
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(container);
    const theme = new MutationObserver(measure);
    theme.observe(document.documentElement, { attributes: true, attributeFilter: ["data-theme", "style", "class"] });
    let live = true;
    void document.fonts?.ready.then(() => live && measure());
    return () => {
      live = false;
      observer.disconnect();
      theme.disconnect();
    };
  }, []);
  const left = room.width - reserved * room.rem;
  const columns: C = { ...given, shown: fitting(given, given.shown as C["shown"], left, room.rem, room.type) };
  return { ref, columns, widths: fitWidths(columns, columns.shown, left, room.rem, room.type) };
}

/** A header cell's width: as dragged right now, or as set; none for the column that takes the rest. */
function sized(width: number | undefined, draft: number | undefined) {
  const shown = draft ?? width;
  return { flex: width === undefined, shown, style: shown === undefined ? undefined : { width: `${shown}px` } };
}

// What a header carries while it is dragged onto another: its column's id.
const DRAGGED = "application/x-tracepanel-column";

/** A header a column can be dropped on: `onMove` gets the dropped column's id; `over` while one is above it. */
function useDrop(onMove: ((moved: string) => void) | undefined) {
  const [over, setOver] = useState(false);
  if (onMove === undefined) return { over, props: {} };
  const carries = (event: DragEvent) => event.dataTransfer.types.includes(DRAGGED);
  return {
    over,
    props: {
      onDragOver: (event: DragEvent) => {
        if (!carries(event)) return;
        event.preventDefault();
        setOver(true);
      },
      onDragLeave: () => setOver(false),
      onDrop: (event: DragEvent) => {
        setOver(false);
        const moved = event.dataTransfer.getData(DRAGGED);
        if (moved) onMove(moved);
      },
    },
  };
}

// A column's step from the keyboard, by the arrow pressed on its focused name.
const STEPS = new Map([
  ["ArrowLeft", -1],
  ["ArrowRight", 1],
]);

/**
 * What makes a header's name move its column: dragged onto another header, or focused, a step with the arrow keys.
 * None when the column stays where it is.
 */
function movable(
  id: string,
  label: string,
  onStep: ((by: number) => void) | undefined,
): HTMLAttributes<HTMLSpanElement> {
  if (onStep === undefined) return {};
  return {
    draggable: true,
    tabIndex: 0,
    role: "button",
    "aria-label": `Move the ${label} column with the arrow keys`,
    title: "Drag to move the column (or focus it and press ← →)",
    className: "cursor-grab active:cursor-grabbing",
    onKeyDown: (event: KeyboardEvent) => {
      const by = STEPS.get(event.key);
      if (by === undefined) return;
      onStep(by);
      event.preventDefault();
    },
    onDragStart: (event: DragEvent) => {
      event.dataTransfer.setData(DRAGGED, id);
      event.dataTransfer.effectAllowed = "move";
    },
  };
}

/**
 * The side of a header its own buttons sit on: the end, away from the name; the start in a column of numbers, whose
 * name sits at the end, over its values.
 */
type Side = "start" | "end";

// The remove button at the side's edge, the grip beside it or in its place.
const BUTTON_AT = new Map<Side, string>([
  ["end", "right-2"],
  ["start", "left-2"],
]);
const GRIP_AT = new Map<Side, [alone: string, beside: string]>([
  ["end", ["right-2", "right-7"]],
  ["start", ["left-2", "left-7"]],
]);

const sideOf = (num: boolean): Side => (num ? "start" : "end");

// Room for the hover controls on their side, so they never sit over the name: only the name's far end gives way (it
// truncates sooner), its near end stays put. Wide enough for the remove button and the grip beside it.
const ROOM_AT = new Map<Side, string>([
  ["end", "group-hover/head:pr-6 group-focus-within/head:pr-6"],
  ["start", "group-hover/head:pl-6 group-focus-within/head:pl-6"],
]);

/** A header cell's classes: the shared density, its name's side, and what a move says (hovered, dropped on). */
function headClass(side: Side, moves: boolean, over: boolean, className: string | undefined, dense = false): string {
  return cn(
    HEAD_CELL,
    // Beside the waterfall: as low as a row, its name in the small print.
    dense && "h-[1.625rem] text-2xs light:h-[1.625rem]",
    "group/head relative transition-colors",
    side === "start" && "text-right",
    // A header that moves says so on hover: a step darker, a grip at its end, the grab cursor on its name. Opaque:
    // a sticky header's rows scroll under it.
    moves && "hover:bg-[color-mix(in_oklab,var(--tp-table-head),var(--color-foreground)_4%)]",
    over && "bg-brand-soft",
    className,
  );
}

/** The header's name, dragged to move its column before or after another; focused, the arrow keys move it a step. */
function DragLabel({
  id,
  label,
  side,
  onStep,
  room,
}: {
  id: string;
  label: string;
  side: Side;
  onStep: ((by: number) => void) | undefined;
  /** Whether the header has hover controls the name makes room for. */
  room: boolean;
}) {
  const { className: moves, ...props } = movable(id, label, onStep);
  const className = cn(moves, room && ROOM_AT.get(side));
  return (
    <span
      {...props}
      className={cn(
        "flex min-w-0 items-center rounded-sm focus-visible:outline-2 focus-visible:outline-ring",
        side === "start" && "justify-end",
        className,
      )}
    >
      <span className="truncate">{label}</span>
    </span>
  );
}

/** A column that may go, taken off from its header: the columns menu brings it back. */
function RemoveColumn({ label, side, onRemove }: { label: string; side: Side; onRemove: () => void }) {
  return (
    <button
      type="button"
      aria-label={`Hide the ${label} column`}
      title={`Hide the ${label} column`}
      onClick={onRemove}
      className={cn(
        // 16px to see, 24px to hit (WCAG 2.5.8): a miss beside it doesn't start a drag of the column.
        "absolute top-1/2 flex size-4 -translate-y-1/2 items-center justify-center rounded-sm bg-muted text-muted-foreground opacity-0 transition-opacity group-hover/head:opacity-100 hover:text-foreground focus-visible:opacity-100 after:absolute after:-inset-1 after:content-['']",
        BUTTON_AT.get(side),
      )}
    >
      <XIcon className="size-3" />
    </button>
  );
}

/**
 * A grip on hover at the header's side, where nothing moves for it: the name stays over its column's values. `beside`
 * the remove button when there is one.
 */
function Grip({ side, beside }: { side: Side; beside: boolean }) {
  const [alone, next] = GRIP_AT.get(side) ?? ["", ""];
  return (
    <GripVerticalIcon
      aria-hidden="true"
      className={cn(
        "pointer-events-none absolute top-1/2 size-3.5 -translate-y-1/2 text-muted-foreground opacity-0 transition-opacity group-hover/head:opacity-70",
        beside ? next : alone,
      )}
    />
  );
}

/** A header's own buttons: the remove one, for a column that may go, and the resize handle, on its edge. */
function HeadControls({
  label,
  side,
  movable,
  onRemove,
  edge,
  width,
  onDraft,
  onWidth,
}: {
  label: string;
  side: Side;
  movable: boolean;
  onRemove: (() => void) | undefined;
  edge: ColumnEdge | undefined;
  width: number | undefined;
  onDraft: (width: number | undefined) => void;
  onWidth: (width: number) => void;
}) {
  return (
    <>
      {movable ? <Grip side={side} beside={onRemove !== undefined} /> : null}
      {onRemove ? <RemoveColumn label={label} side={side} onRemove={onRemove} /> : null}
      {edge ? <ResizeHandle label={label} edge={edge} width={width} onDraft={onDraft} onWidth={onWidth} /> : null}
    </>
  );
}

/**
 * A column's header cell, `width` px wide; without one, it takes what the others leave. `edge` puts the resize handle
 * on the side that faces that column; none, the column has no handle. With `onMove`, its name drags onto another
 * header to move the column there; with `onRemove`, a button on hover takes the column off. `num`: a column of
 * numbers, its name at the end, over its values.
 */
function ColumnHead({
  id,
  label,
  width,
  onWidth,
  edge,
  num = false,
  onMove,
  onStep,
  onRemove,
  className,
}: {
  id: string;
  label: string;
  width: number | undefined;
  onWidth: (width: number) => void;
  edge?: ColumnEdge | undefined;
  num?: boolean | undefined;
  onMove?: ((moved: string) => void) | undefined;
  /** Moves the column a step left (-1) or right (1): the keyboard's way to do what a drag does. */
  onStep?: ((by: number) => void) | undefined;
  onRemove?: (() => void) | undefined;
  className?: string | undefined;
}) {
  const [draft, setDraft] = useState<number | undefined>(undefined);
  const { flex, shown, style } = sized(width, draft);
  const drop = useDrop(onMove);
  const side = sideOf(num);
  const dense = useBeside();
  return (
    <TableHead
      data-flex={flex || undefined}
      style={style}
      className={headClass(side, onStep !== undefined, drop.over, className, dense)}
      // Its name is its label: the resize handle inside has a name of its own.
      aria-label={label}
      {...drop.props}
    >
      <DragLabel
        id={id}
        label={label}
        side={side}
        onStep={onStep}
        room={onStep !== undefined || onRemove !== undefined}
      />
      <HeadControls
        label={label}
        side={side}
        movable={onStep !== undefined}
        onRemove={onRemove}
        edge={edge}
        width={shown}
        onDraft={setDraft}
        onWidth={onWidth}
      />
    </TableHead>
  );
}

/**
 * The columns menu: each column that may go, shown or hidden; `children` adds the table's own view options; reset
 * goes back to the defaults.
 */
function ColumnsMenu({
  columns,
  changed,
  onReset,
  children,
}: {
  columns: Columns;
  /** Whether a reset would change anything: the columns or the table's own options. */
  changed: boolean;
  onReset: () => void;
  children?: ReactNode;
}) {
  // In the panel a click on the page doesn't reach the menu: it closes when the frame loses focus.
  const [open, setOpen] = useMenuOpen();
  // Beside the waterfall the details' tables keep the columns they were given: no menu to change them.
  if (useBeside()) return null;
  return (
    <DropdownMenu open={open} onOpenChange={setOpen}>
      <DropdownMenuTrigger asChild>
        <Button variant="ghost" size="icon-xs" className="text-muted-foreground" aria-label="Columns" title="Columns">
          <Columns3CogIcon />
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end" className="w-56">
        <DropdownMenuLabel>Columns</DropdownMenuLabel>
        {columns.specs
          .filter((spec) => !spec.required)
          .map((spec) => (
            <DropdownMenuCheckboxItem
              key={spec.id}
              checked={columns.isShown(spec)}
              onCheckedChange={(checked) => columns.setShown(spec.id, checked === true)}
              // The menu stays open: several columns are usually changed at once.
              onSelect={(event) => event.preventDefault()}
            >
              {spec.label}
            </DropdownMenuCheckboxItem>
          ))}
        {children}
        <DropdownMenuSeparator />
        <DropdownMenuItem disabled={!changed} onSelect={onReset}>
          Reset to defaults
        </DropdownMenuItem>
      </DropdownMenuContent>
    </DropdownMenu>
  );
}

/** Which header edge resizes a column: the one facing the column that takes the rest, which has none itself. */
function edgeOf(shown: readonly ColumnSpec[], index: number): ColumnEdge | undefined {
  const flex = shown.findIndex((spec) => spec.width === undefined);
  if (index === flex) return undefined;
  return index < flex ? "end" : "start";
}

/** What takes a column off from its header, as the menu would: any column that may go; the required ones stay. */
function hideOf(spec: ColumnSpec, columns: Columns): (() => void) | undefined {
  return spec.required ? undefined : () => columns.setShown(spec.id, false);
}

/** The step a column's name takes it with the arrow keys: onto the shown column beside it, if any. */
function stepOf(columns: Columns, index: number): (by: number) => void {
  return (by) => {
    const spec = columns.shown[index];
    const next = columns.shown[index + by];
    if (spec && next) columns.move(spec.id, next.id);
  };
}

/**
 * A table's header row: a ColumnHead for each shown column, in the reader's order and at the widths `widths` gives
 * (useColumnWidths), and the columns menu in a last column of its own; `children` adds the table's own options to
 * the menu. `onRemove` replaces what a header's remove button does for a column (none: the menu's hide).
 */
export function ColumnsHeader({
  columns,
  widths,
  changed = columns.changed,
  onReset = columns.reset,
  onRemove = hideOf,
  children,
}: {
  columns: Columns;
  widths: ReadonlyMap<string, number>;
  changed?: boolean | undefined;
  onReset?: (() => void) | undefined;
  onRemove?: ((spec: ColumnSpec, columns: Columns) => (() => void) | undefined) | undefined;
  children?: ReactNode;
}) {
  const dense = useBeside();
  return (
    // A band a step off the rows, opaque (a sticky header's rows scroll under it), a hairline under each cell: a
    // collapsed table's own borders stay behind with the rows a sticky header leaves.
    <TableHeader className="bg-(--tp-table-head) [&_th]:shadow-[inset_0_-1px_0_var(--tp-table-head-rule)] [&_tr]:border-b-0">
      <TableRow className="hover:bg-transparent">
        {columns.shown.map((spec, index) => (
          <ColumnHead
            key={spec.id}
            id={spec.id}
            label={spec.label}
            num={spec.num}
            width={widths.get(spec.id)}
            onWidth={(width) => columns.setWidth(spec.id, width)}
            edge={edgeOf(columns.shown, index)}
            onMove={(moved) => columns.move(moved, spec.id)}
            onStep={stepOf(columns, index)}
            onRemove={onRemove(spec, columns)}
          />
        ))}
        <TableHead className={cn("relative w-9 px-1 text-right", dense && "h-[1.625rem]")}>
          <ColumnsMenu columns={columns} changed={changed} onReset={onReset}>
            {children}
          </ColumnsMenu>
        </TableHead>
      </TableRow>
    </TableHeader>
  );
}
