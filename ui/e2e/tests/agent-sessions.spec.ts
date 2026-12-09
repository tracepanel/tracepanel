// The Agent page: what an AI coding agent did through the MCP server, for the developer. A real session of the
// agent's MCP server (as Claude Code would open it) on the tests' store: a request to an app that sends its trace,
// a failed check, a comparison, a note and a report; then its timeline, the agent's mark in the lists, the notes on
// the trace, and the search by session.
import { readFileSync } from "node:fs";
import { createServer, type Server } from "node:http";
import type { AddressInfo } from "node:net";
import type { Page } from "@playwright/test";
import { CONSOLE } from "../agent.ts";
import { expect, test } from "../fixtures.ts";
import { McpServer } from "../mcp.ts";

type Doc = Record<string, unknown>;

// Traces of their own: the seed's are other tests', and a note would change how their pages look.
const BEFORE = "01M5AGENTSE2E0000000000001";
const AFTER = "01M5AGENTSE2E0000000000002";
const MADE = "01M5AGENTSE2E0000000000003";
// Paths as long as an app's: a list that cuts them short shows. The request's trace has its path without the query,
// as the SDKs send it; the seeded ones keep theirs.
const PRODUCTS = "/agent/catalog/products?category=rain-shell";
const REQUESTED = "/agent/catalog/products?category=rain-shell&page=2";
const MADE_PATH = "/agent/catalog/products";

/** A step's trace by its path, as its row's link is named. */
const named = (path: string, then = "") =>
  new RegExp(`^GET ${path.replace(/[.*+?^${}()|[\]\\/]/g, "\\$&")}, 200${then}`);

/** Every time in a trace moved by `delta` µs. */
function shift(value: unknown, delta: number): unknown {
  if (Array.isArray(value)) return value.map((item) => shift(item, delta));
  if (value === null || typeof value !== "object") return value;
  return Object.fromEntries(
    Object.entries(value).map(([key, item]) =>
      (key === "start" || key === "time") && typeof item === "number" ? [key, item + delta] : [key, shift(item, delta)],
    ),
  );
}

/** An example of schema/examples as trace `id` on `path` (its route without the query), started at `start` (µs). */
function example(name: string, id: string, path: string, start: number): Doc {
  const doc = JSON.parse(readFileSync(new URL(`../../../schema/examples/${name}`, import.meta.url), "utf8")) as Doc;
  const moved = shift(doc, start - Number(doc["start"])) as Doc;
  const attrs = moved["attrs"] as Doc;
  // Without its log records: the Logs page's tests count the seed's.
  return {
    ...moved,
    logs: [],
    id,
    name: `GET ${path}`,
    attrs: { ...attrs, "http.path": path, "http.route": path.split("?")[0] },
  };
}

async function ingest(docs: Doc[]): Promise<void> {
  const response = await fetch(`${CONSOLE}api/ingest`, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(docs),
  });
  expect(response.status).toBe(202);
}

/** An app on this machine whose every request leaves its trace in the agent, as an SDK sends it. */
function app(): Promise<Server> {
  const server = createServer((request, response) => {
    const path = (request.url ?? "/").split("?")[0] ?? "/";
    void ingest([example("python-django-n-plus-one.json", MADE, path, Date.now() * 1000)]).then(() => {
      response.writeHead(200, { "content-type": "application/json" });
      response.end('{"products": 50}');
    });
  });
  return new Promise((resolve) => server.listen(0, "127.0.0.1", () => resolve(server)));
}

// One session for the file's tests, made once: they run in order, in one worker.
test.describe.configure({ mode: "serial" });

let session = "";
let shop: Server;

test.beforeAll(async () => {
  const now = Date.now() * 1000;
  await ingest([
    example("python-django-n-plus-one.json", BEFORE, PRODUCTS, now - 120_000_000),
    example("python-django-fixed.json", AFTER, PRODUCTS, now - 60_000_000),
  ]);
  shop = await app();
  const url = `http://127.0.0.1:${(shop.address() as AddressInfo).port}`;
  const server = await McpServer.start({
    client: { name: "claude-code", version: "2.1.3" },
    args: ["--app-url", url],
  });
  const call = (name: string, args: Doc) => server.request("tools/call", { name, arguments: args });
  try {
    await call("request", { path: REQUESTED });
    // biome-ignore lint/style/useNamingConvention: the tool's arguments.
    await call("check", { trace: BEFORE, rules: { sql_max: 10, no_new_issues: false } });
    await call("compare_traces", { before: BEFORE, after: AFTER });
    await call("annotate", { trace: AFTER, text: "N+1 removed with select_related() and prefetch_related()" });
    await call("report", { before: BEFORE, after: AFTER, title: "Fix N+1 in the product list" });
  } finally {
    server.stop();
  }
  const listed = (await (await fetch(`${CONSOLE}api/agent/sessions`)).json()) as { sessions: Doc[] };
  session = String(listed.sessions.find((each) => each["client"] === "claude-code")?.["id"]);
});

test.afterAll(() => {
  shop.close();
});

test("a session reads top to bottom: each call a step, with its verdict, traces, numbers, note and report", async ({
  page,
}, info) => {
  await page.goto("/#/agent");
  const row = page.getByRole("link", { name: /^claude-code 2\.1\.3, / });
  await expect(row).toContainText("stdio");
  await expect(row).toContainText("5");
  await page.screenshot({ path: info.outputPath("sessions.png") });

  await row.click();
  await expect(page).toHaveURL(new RegExp(`#/agent/${session}$`));
  await expect(page.getByRole("heading", { level: 1 })).toContainText("claude-code 2.1.3");
  await expect(page.getByText("5 calls · 1 request · 1 check failed · 1 report · 2 notes")).toBeVisible();

  const steps = page.getByRole("list", { name: "Session timeline" }).locator(":scope > li");
  await expect(steps).toHaveCount(5);
  expect(await steps.evaluateAll((items) => items.map((item) => item.getAttribute("data-tool")))).toEqual([
    "request",
    "check",
    "compare_traces",
    "annotate",
    "report",
  ]);

  // The request: the trace it left, marked as the agent's, its path without its query (no values).
  const request = steps.nth(0);
  await expect(request).toContainText("path: /agent/catalog/products?…");
  await expect(request.getByRole("link", { name: named(MADE_PATH) })).toContainText("agent");

  // The check: FAIL, and the rule it broke.
  const check = steps.nth(1);
  await expect(check.getByText("FAIL", { exact: true })).toBeVisible();
  await expect(check).toContainText("sql 151 > 10 (rules)");

  // Before and after, with their numbers.
  const compare = steps.nth(2);
  await expect(compare).toContainText("151 → 2 SQL");
  await expect(compare.getByRole("row", { name: /SQL queries/ })).toContainText("-99%");
  // The status as the terminal says it, the issues as counts: never a percent of them.
  await expect(compare.getByRole("row", { name: /Status/ })).toHaveText(/^Status\s*200\s*200\s*$/);
  await expect(compare.getByRole("row", { name: /Issues/ })).toHaveText(/^Issues\s*3\s*0\s*3 fixed$/);
  // At 1440 px the page's column has room for every number: Change stays.
  await expect(compare.getByRole("columnheader", { name: "Change", exact: true })).toBeVisible();

  await expect(steps.nth(3)).toContainText("N+1 removed with select_related() and prefetch_related()");

  // The report: its title, its numbers, and the files it wrote, which open from the agent.
  const report = steps.nth(4);
  await expect(report.getByRole("heading", { name: "Fix N+1 in the product list" })).toBeVisible();
  await expect(report).toContainText("3 fixed");
  const markdown = report.getByRole("link", { name: "Report (Markdown)" });
  const file = await (await page.request.get(String(await markdown.getAttribute("href")))).text();
  expect(file).toContain("## Fix N+1 in the product list");
  await expect(report.getByRole("link", { name: "After snapshot" })).toBeVisible();
  await page.screenshot({ path: info.outputPath("timeline.png"), fullPage: true });

  // A step's trace opens its page, with what the agent said of it over its tabs.
  await report.getByRole("link", { name: named(PRODUCTS, ", 6 ms") }).click();
  await expect(page).toHaveURL(new RegExp(`#/t/${AFTER}`));
  const notes = page.getByRole("region", { name: "Agent notes" });
  await expect(notes.getByRole("listitem")).toHaveText([
    /N\+1 removed with select_related\(\) and prefetch_related\(\)claude-code · \d+[smh] ago/,
    /Fix N\+1 in the product list: GET \/agent\/catalog\/products\S*: 151 → 2 SQL, 28 ms → 6 ms, 3 N\+1 fixedreport · /,
  ]);
  await page.screenshot({ path: info.outputPath("notes.png") });
  await notes.getByRole("link", { name: "claude-code" }).click();
  await expect(page).toHaveURL(new RegExp(`#/agent/${session}$`));
});

/** The step traces' names on the page that are cut short: none when each reads whole. */
async function cutNames(page: Page): Promise<string[]> {
  const steps = page.getByRole("list", { name: "Session timeline" }).locator(":scope > li");
  await expect(steps).toHaveCount(5);
  const rows = steps.getByRole("link", { name: /^GET \/agent\// });
  await expect(rows.first()).toBeVisible();
  // Each text of a row's name, and the name's cell: laid out wider than it is shown, it is cut.
  return rows
    .locator("td:first-child, td:first-child .truncate, td:first-child .tp-map-text")
    .evaluateAll((texts) =>
      texts.filter((text) => text.scrollWidth > text.clientWidth).map((text) => text.textContent ?? ""),
    );
}

test("a session in a narrow window keeps its numbers and its traces' paths", async ({ page }) => {
  await page.setViewportSize({ width: 595, height: 900 });
  await page.goto(`/#/agent/${session}`);
  const steps = page.getByRole("list", { name: "Session timeline" }).locator(":scope > li");

  // Before, after and the change, all three: the label column gives way, not the numbers.
  const compare = steps.nth(2);
  for (const name of ["Before", "After", "Change"]) {
    await expect(compare.getByRole("columnheader", { name, exact: true })).toBeVisible();
  }
  await expect(compare.getByRole("row", { name: /SQL queries/ })).toContainText("-99%");
  // A step's trace: its name and its time, the other columns gone for the name, which has all the rest of the row
  // (a path longer than that is cut at its end, never to "/…").
  const made = steps.nth(0).getByRole("link", { name: named(MADE_PATH) });
  await expect(made).toContainText(/\d+ ms/);
  const cells = await made.locator("td").evaluateAll((tds) => tds.map((td) => td.getBoundingClientRect().width));
  expect(cells).toHaveLength(2);
  expect(cells[0]).toBeGreaterThan(await made.evaluate((row) => row.getBoundingClientRect().width * 0.7));
  await expect(made.locator("td:first-child .font-mono")).toHaveText(MADE_PATH);
});

for (const width of [760, 1000, 1920]) {
  test(`a session in a ${width} px window keeps its traces' paths whole, the numbers giving way`, async ({ page }) => {
    await page.setViewportSize({ width, height: 900 });
    await page.goto(`/#/agent/${session}`);

    expect(await cutNames(page)).toEqual([]);
    // Its time stays beside it.
    const steps = page.getByRole("list", { name: "Session timeline" }).locator(":scope > li");
    await expect(steps.nth(0).getByRole("link", { name: named(MADE_PATH) })).toContainText("ms");
  });
}

test("the traces an agent made carry its mark; a session's traces are a search away", async ({ page }) => {
  await page.goto("/#/traces?q=by%3Aagent");
  await expect(page.getByRole("link", { name: named(MADE_PATH) })).toContainText("agent");

  await page.goto(`/#/agent/${session}`);
  await page.getByRole("link", { name: "Its traces in Search →" }).click();
  await expect(page).toHaveURL(/#\/traces\?q=session%3A/);
  const rows = page.getByRole("link", { name: /^GET \/agent\// });
  await expect(rows).toHaveCount(3);
});

test("with no session yet, the page says how to connect an agent", async ({ page }) => {
  await page.route("**/api/agent/sessions", (route) => route.fulfill({ json: { sessions: [] } }));
  await page.goto("/#/agent");

  await expect(page.getByText("No agent sessions yet")).toBeVisible();
  await expect(page.getByText("tracepanel-agent mcp install")).toBeVisible();
});
