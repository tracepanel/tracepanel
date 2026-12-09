import { createContext, useContext } from "react";
import { useBeside } from "./beside";
// A list of records as every list of the console shows them: a boxed table whose columns the reader drags wider,
// hides, brings back from the columns menu and moves, kept per browser per list. The logs table is the same, with
// rows of its own (LogTable).

import { cn } from "@tracepanel/ui/lib/utils";
import type { ReactNode } from "react";
import { Table, TableBody, TableCell } from "./components/ui/table";
import { type ColumnSpec, useColumns } from "./hooks/useColumns";
import { bodyCell, ColumnsHeader, type Density, MENU_REM, useColumnWidths } from "./TableColumns";

/** A column of a list: its spec, and what its cell shows for an item. */
export interface DataColumn<T> extends ColumnSpec {
  cell: (item: T) => ReactNode;
  /** The cell's own classes, the same for every item or by item (a count in red when there is one). */
  className?: string | ((item: T) => string | undefined) | undefined;
}

/** What the rows get from the table: an item's cells, in the reader's columns, and how many columns a row spans. */
export interface DataRows<T> {
  cells: (item: T) => ReactNode;
  span: number;
}

function classOf<T>(column: DataColumn<T>, item: T): string | undefined {
  return typeof column.className === "function" ? column.className(item) : column.className;
}

/** An item's cells: one per shown column, then the columns menu's, empty, where the table has its menu. */
function Cells<T>({
  item,
  shown,
  density,
  menu,
}: {
  item: T;
  shown: readonly DataColumn<T>[];
  density: Density;
  menu: boolean;
}) {
  return (
    <>
      {shown.map((column) => (
        <TableCell
          key={column.id}
          className={cn(bodyCell(density), "truncate", column.num && "text-right tabular-nums", classOf(column, item))}
        >
          {column.cell(item)}
        </TableCell>
      ))}
      {menu ? <TableCell className="p-0" /> : null}
    </>
  );
}

/**
 * The columns `columns` lists, as the reader left them in this browser (kept under `table`, one key per list), and
 * the rows `children` draws from them: each row a `TableRow` (or the console's own row) around `cells(item)`. The
 * column without a width takes what the others leave: the list's main column, `required`, so it can't be hidden.
 */
/** Columns a place has no room or use for, by id. */
export const HiddenColumns = createContext<ReadonlySet<string> | null>(null);

export function DataTable<T>({
  table,
  columns: allColumns,
  stickyHeader = true,
  density: asked = "default",
  boxed = true,
  header = true,
  children,
}: {
  table: string;
  columns: readonly DataColumn<T>[];
  /** Keeps the header in view while the page scrolls under it: every list's, unless one asks otherwise. */
  stickyHeader?: boolean | undefined;
  /** How tall the rows are: `compact` for a stream of records read many lines at once. */
  density?: Density | undefined;
  /** In a box of its own, as the console's pages list; off where the list fills a pane (a trace's tabs). */
  boxed?: boolean | undefined;
  /** Its column titles; off for a few rows inside something that says what they are (a step of an agent's session). */
  header?: boolean | undefined;
  children: (rows: DataRows<T>) => ReactNode;
}) {
  // Beside the waterfall every table is dense: its rows a line, as the tree's are.
  const density = useBeside() ? "dense" : asked;
  const hiddenHere = useContext(HiddenColumns);
  const columns = hiddenHere ? allColumns.filter((column) => !hiddenHere.has(column.id)) : allColumns;
  // Without its titles there is no columns menu: no column kept empty for it, the room is the columns'.
  const { ref, columns: arranged, widths } = useColumnWidths(useColumns(table, columns), header ? MENU_REM : 0);
  const shown = arranged.shown;
  const rows: DataRows<T> = {
    cells: (item) => <Cells item={item} shown={shown} density={density} menu={header} />,
    span: shown.length + (header ? 1 : 0),
  };
  return (
    // Clipped, not hidden: a sticky header stays in view as the page scrolls.
    <div className={cn("overflow-clip", boxed && "rounded-lg border bg-card")}>
      <Table ref={ref} className="table-fixed text-base" stickyHeader={stickyHeader}>
        {header ? (
          <ColumnsHeader columns={arranged} widths={widths} />
        ) : (
          // The widths the titles would set: the rows of tables like it (an agent's steps) line up with theirs.
          <colgroup>
            {shown.map((spec) => {
              const width = widths.get(spec.id);
              return <col key={spec.id} style={width === undefined ? undefined : { width: `${width}px` }} />;
            })}
          </colgroup>
        )}
        <TableBody>{children(rows)}</TableBody>
      </Table>
    </div>
  );
}
