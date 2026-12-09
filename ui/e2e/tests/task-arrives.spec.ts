// biome-ignore-all lint/style/useNamingConvention: the trace format's field names.
// A task a request enqueued a moment ago waits for a worker in the call tree only until its run arrives: the row turns
// into the run as the agent stores it, within a second or two, not at the page's next refresh (15 s), in the panel
// and on the console's page. Its row is there from the trace's first render, before the trace's links come: the rows
// below the enqueue don't move down a line when they do.
import type { FrameLocator, Locator, Page } from "@playwright/test";
import { CONSOLE } from "../agent.ts";
import { openApp, panel, pill } from "../app.ts";
import { expect, test } from "../fixtures.ts";

const CROCKFORD = "0123456789ABCDEFGHJKMNPQRSTVWXYZ";

/** A trace id from this moment, `tail` making it this test's. */
function idNow(tail: string): string {
  let time = Date.now();
  let head = "";
  for (let i = 0; i < 10; i++) {
    head = CROCKFORD[time % 32] + head;
    time = Math.floor(time / 32);
  }
  return `${head}${tail.padStart(16, "0")}`;
}

async function ingest(doc: object): Promise<void> {
  const response = await fetch(`${CONSOLE}api/ingest`, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify([doc]),
  });
  expect(response.status).toBe(202);
}

/** A request that enqueued `similar` a moment ago (as Go's asynq or BullMQ records it), and the run a worker made. */
function traces(tail: string): { request: object; run: object; id: string } {
  const id = idNow(`R${tail}`);
  const start = Date.now() * 1000 - 200_000;
  const common = { status: "ok", logs: [], errors: [], issues: [] };
  const request = {
    ...common,
    id,
    kind: "http",
    name: "GET /products",
    start,
    duration: 80_000,
    attrs: { "service.name": "go-shop", "http.method": "GET", "http.route": "/products", "http.status_code": 200 },
    spans: [
      {
        id: "r",
        parent_id: null,
        kind: "http",
        name: "GET /products",
        start,
        duration: 80_000,
        status: "ok",
        attrs: {},
      },
      {
        id: "e",
        parent_id: "r",
        kind: "task.enqueue",
        name: "enqueue similar",
        start: start + 75_000,
        duration: 1_000,
        status: "ok",
        attrs: { "task.id": `t-${tail}`, "task.name": "similar" },
      },
      {
        id: "q",
        parent_id: "e",
        kind: "redis",
        name: "LPUSH",
        start: start + 75_200,
        duration: 300,
        status: "ok",
        attrs: { "db.system": "redis", "db.statement": "LPUSH celery" },
      },
      {
        id: "s",
        parent_id: "r",
        kind: "sql",
        name: "SELECT product",
        start: start + 77_000,
        duration: 1_000,
        status: "ok",
        attrs: { "db.statement": "SELECT * FROM product_below", "db.vendor": "postgresql" },
      },
    ],
    links: [],
  };
  const runStart = start + 77_000;
  const run = {
    ...common,
    id: idNow(`T${tail}`),
    kind: "task",
    name: "similar",
    start: runStart,
    duration: 2_000,
    attrs: {
      "service.name": "go-shop-worker",
      "task.id": `t-${tail}`,
      "task.name": "similar",
      "task.state": "SUCCESS",
    },
    spans: [
      {
        id: "t",
        parent_id: null,
        kind: "task",
        name: "similar",
        start: runStart,
        duration: 2_000,
        status: "ok",
        attrs: {},
      },
    ],
    links: [{ kind: "enqueued_by", trace_id: id, span_id: "e" }],
  };
  return { request, run, id };
}

/** The enqueue's rows, in the tree's order: its message sent (LPUSH), then the task, waiting or run. */
async function underEnqueue(tree: Locator): Promise<string[]> {
  const rows = await tree.locator(".tp-map-row").allInnerTexts();
  return rows.flatMap((row) => {
    if (/LPUSH/.test(row)) return ["LPUSH"];
    if (/waiting for a worker/.test(row)) return ["waiting"];
    if (/^task\s/i.test(row.trim()) && /similar/.test(row)) return ["run"];
    return [];
  });
}

/**
 * Records, as the page (and the panel's frame) changes, how far below the enqueue's row the first row after
 * its own ones sits (the query run after it), into window.below: once both show, it keeps its place.
 */
async function recordBelow(page: Page): Promise<void> {
  await page.addInitScript(() => {
    const below: number[] = [];
    (window as unknown as { below: number[] }).below = below;
    const look = () => {
      const rows = [...document.querySelectorAll<HTMLElement>(".tp-map-timed .tp-map-row")];
      const enqueue = rows.find((row) => /enqueue/i.test(row.innerText));
      const after = rows.find((row) => /SELECT/.test(row.innerText));
      const gap = enqueue && after ? after.getBoundingClientRect().top - enqueue.getBoundingClientRect().top : 0;
      if (gap > 0 && below.at(-1) !== Math.round(gap)) below.push(Math.round(gap));
    };
    // At each change of the page, and on a timer besides: a frame the panel's iframe draws needn't fire its own.
    new MutationObserver(look).observe(document, { subtree: true, childList: true, characterData: true });
    setInterval(look, 4);
  });
}

/** Where the row below the enqueue was seen, in every frame of the page (the panel's among them). */
async function belowSeen(page: Page): Promise<number[]> {
  const seen = await Promise.all(
    page.frames().map((frame) => frame.evaluate(() => (window as unknown as { below?: number[] }).below ?? [])),
  );
  return seen.flat();
}

/** The trace's links a little late, as from a busy agent: the trace shows first, its links after. */
async function slowLinks(page: Page, id: string): Promise<void> {
  await page.route(`**/api/traces/${id}/related*`, async (route) => {
    await new Promise((resolve) => setTimeout(resolve, 800));
    await route.continue();
  });
}

async function expectArrives(scope: Page | FrameLocator, run: object): Promise<void> {
  const tree = scope.locator(".tp-map-timed");

  await expect(tree.getByText("waiting for a worker…")).toBeVisible();
  // Where its run will be: after the queue's push, not above it, then below it.
  expect(await underEnqueue(tree)).toEqual(["LPUSH", "waiting"]);

  await ingest(run);

  // Before the page's next refresh (every 15 s): the links are asked again while the task waits.
  await expect(tree.getByText("waiting for a worker…")).toBeHidden({ timeout: 4_000 });
  await expect(tree.getByRole("button", { name: /^task\s.*similar/ })).toBeVisible();
  expect(await underEnqueue(tree)).toEqual(["LPUSH", "run"]);
}

test("in the panel, a task's run replaces its waiting row as it arrives", async ({ page }) => {
  const { request, run, id } = traces("P1");
  await ingest(request);
  await expect.poll(async () => (await fetch(`${CONSOLE}api/traces/${id}`)).status).toBe(200);
  await slowLinks(page, id);
  await recordBelow(page);
  await openApp(page, { products: { status: 200, trace: id, queries: 0, totalMs: 80 } });
  await page.getByRole("button", { name: "Load products" }).click();
  await pill(page).click();
  const frame = panel(page);

  await expectArrives(frame, run);

  // One place from the first frame both showed in: the task's row was there before the links came.
  const below = await belowSeen(page);
  expect(below).toEqual([below[0]]);
});

test("on the console's page, a task's run replaces its waiting row as it arrives", async ({ page }) => {
  const { request, run, id } = traces("C1");
  await ingest(request);
  await expect.poll(async () => (await fetch(`${CONSOLE}api/traces/${id}`)).status).toBe(200);
  await slowLinks(page, id);
  await recordBelow(page);
  await page.goto(`/#/t/${id}?tab=tree`);

  await expectArrives(page, run);

  // One place from the first frame both showed in: the task's row was there before the links came.
  const below = await belowSeen(page);
  expect(below).toEqual([below[0]]);
});
