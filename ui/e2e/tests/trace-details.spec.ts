// Inside a trace: a span's details, the tabs, Explore's ways out, and the snapshot a person can send.
import { readFileSync } from "node:fs";
import { gunzipSync } from "node:zlib";
import type { Page } from "@playwright/test";
import { traceId } from "../app.ts";
import { expect, test } from "../fixtures.ts";

/** The trace of a call to GET /api/posts: 14 queries, 13 of them the same author lookup. */
async function openPostsTrace(page: Page): Promise<void> {
  await page.goto("/#/endpoints?view=overview");
  await page
    .getByRole("main")
    .getByRole("link", { name: /^GET \/api\/posts / })
    .first()
    .click();
  await page.getByRole("table").last().getByRole("link").first().click();
  await expect(page.getByRole("heading", { level: 2, name: "/api/posts" })).toBeVisible();
  // From its endpoint's page it opens on its Request tab: the tests start in its call tree.
  await page.getByRole("tab", { name: "Call tree" }).click();
}

test("a repeated query's details: its SQL, how many, and the line that runs it", async ({ page }) => {
  await openPostsTrace(page);
  await page.getByRole("button", { name: /SELECT author .*×13/ }).click();
  const details = page.getByRole("complementary", { name: "Details" });

  await expect(details).toContainText("13 similar queries");
  await expect(details.getByRole("code").first()).toHaveText(
    /^SELECT\s+author\.id,\s+author\.name\s+FROM\s+author\s+WHERE\s+author\.id = \d+$/,
  );
  await expect(details).toContainText("app/main.py:60 in posts");

  await details.getByRole("button", { name: "Close the details" }).click();

  await expect(details).toBeHidden();
});

test("the Request tab lists the trace's attributes, the DB tab its queries grouped or in order", async ({ page }) => {
  await openPostsTrace(page);
  await page.getByRole("tab", { name: /^Request/ }).click();
  const panel = page.getByRole("tabpanel");

  await expect(panel.getByRole("definition").filter({ hasText: "FastAPI 0.142.4" }).first()).toBeVisible();
  // The app among the facts, a link to its page; again among the attributes, as service.name.
  await expect(panel.getByRole("link", { name: "shop-api", exact: true })).toHaveAttribute("href", "#/app/shop-api");
  await expect(panel.getByRole("definition").filter({ hasText: "shop-api" })).toHaveCount(2);

  await page.getByRole("tab", { name: /^DB/ }).click();

  await expect(panel).toContainText(/14 queries · 2 unique · \d+(\.\d+)? ms/);
  // A table as the console's: its head, a row per statement; a count beside the repeated one only.
  await expect(panel.getByRole("columnheader")).toHaveText(["Query", "Time", "Each", "Share", ""]);
  const queries = panel.locator("tr[aria-expanded]");
  await expect(queries).toHaveCount(2);
  await expect(queries.first()).toContainText(/SELECT author\s*×13/);
  await expect(queries.nth(1).locator(".tp-map-times")).toHaveCount(0);

  await queries.first().click();

  await expect(panel).toContainText("13 similar queries");
  await expect(panel.getByText("Called 13 times from")).toBeVisible();

  await panel.getByRole("tab", { name: "In order" }).click();

  await expect(panel.getByRole("tab", { name: "In order" })).toHaveAttribute("aria-selected", "true");
  await expect(panel.locator("tr[aria-expanded]")).toHaveCount(14);
  await expect(panel.getByText("SELECT author").first()).toBeVisible();
});

test("the DB tab's rows fold open as the tree's, a repeat's chip opens at its fix, the list ends with what it adds up to", async ({
  page,
}) => {
  await openPostsTrace(page);
  await page.getByRole("tab", { name: /^DB/ }).click();
  const panel = page.getByRole("tabpanel");
  const authors = panel.locator("tr[aria-expanded]").first();

  // The queries of one trace: no section says where they came from.
  await expect(panel.locator("tr[data-section]")).toHaveCount(0);
  await expect(panel.locator(".tp-calls-total")).toHaveText(
    /^14 queries · \d+(\.\d+)? ms in the database( · \d+% of the request)?$/,
  );
  await expect(authors.locator(".tp-row-caret")).toBeVisible();

  const chip = authors.locator(".tp-row-issue");
  await expect(chip).toHaveAttribute("title", /how to fix it$/);
  await chip.click();

  await expect(authors).toHaveAttribute("aria-expanded", "true");
  await expect(authors.locator(".tp-row-caret .tp-icon")).toHaveCSS("transform", "matrix(0, 1, -1, 0, 0, 0)");
  // The Issues tab's card, its hint the same, first in the row's details.
  const hint = panel.locator(".tp-call-details .tp-issue-card .tp-issue-hint");
  await expect(hint).toHaveCount(1);
  const fix = await hint.innerText();

  // Pressed again, the open row stays open at its hint.
  await chip.click();
  await expect(authors).toHaveAttribute("aria-expanded", "true");

  await page.getByRole("tab", { name: /^Issues/ }).click();
  await expect(panel.locator(".tp-issue-hint").filter({ hasText: fix })).toHaveCount(1);
});

test("a query a template made says so in the DB tab; in the call tree its template's row says it", async ({ page }) => {
  await page.goto(`/#/t/${await traceId("GET /")}`);
  await page.getByRole("tab", { name: /^DB/ }).click();
  const panel = page.getByRole("tabpanel");
  const rows = panel.locator("tr[aria-expanded]");
  const authors = rows.filter({ hasText: "SELECT auth_user" });

  await expect(authors.getByTitle(/^From the template blog\/post_list\.html/)).toHaveText(
    "template blog/post_list.html",
  );
  // The posts the view read are its own: no template.
  await expect(rows.filter({ hasText: "SELECT blog_post" }).getByTitle(/^From the template/)).toHaveCount(0);

  await authors.click();

  await expect(panel.getByRole("listitem").first()).toContainText(
    /template blog\/post_list\.html\s*rendered from\s*blog\/views\.py:28 in post_list/,
  );

  await page.getByRole("tab", { name: "Call tree" }).click();

  const query = page.locator(".tp-map-row").filter({ hasText: "SELECT auth_user" });

  // It hangs under the template's own row: the template isn't said again beside it.
  await expect(query).toBeVisible();
  await expect(query.locator(".tp-from-template")).toHaveCount(0);
  await expect(page.locator(".tp-map-row").filter({ hasText: "blog/post_list.html" }).first()).toContainText("tpl");
});

test("Explore leads to the endpoint's calls, the issue and the logs around the trace", async ({ page }) => {
  await openPostsTrace(page);
  await page.getByRole("button", { name: "Explore" }).click();
  const menu = page.getByRole("menu", { name: "Explore" });

  await expect(menu.getByRole("menuitem")).toHaveCount(3);

  await menu.getByRole("menuitem", { name: /^All requests to GET \/api\/posts/ }).click();

  await expect(page.getByRole("heading", { level: 1, name: "GET /api/posts" })).toBeVisible();

  await openPostsTrace(page);
  await page.getByRole("button", { name: "Explore" }).click();
  await page.getByRole("menuitem", { name: /^Logs around this moment/ }).click();

  await expect(page.getByRole("heading", { level: 1, name: "Logs" })).toBeVisible();
});

test("Share downloads one HTML file that shows the trace with no agent behind it", async ({ page, context }, info) => {
  await openPostsTrace(page);
  await page.getByRole("button", { name: "Share" }).click();
  const dialog = page.getByRole("dialog", { name: "Share this trace" });

  await expect(dialog.getByRole("checkbox")).not.toBeChecked();

  const [download] = await Promise.all([
    page.waitForEvent("download"),
    dialog.getByRole("button", { name: "Download snapshot" }).click(),
  ]);
  // Saved under its own name: a browser opens a file by its extension, and the download's path has none.
  const file = info.outputPath(download.suggestedFilename());
  await download.saveAs(file);

  expect(download.suggestedFilename()).toMatch(/\.html$/);
  expect(readFileSync(file, "utf8")).toContain("/api/posts");

  // Offline: the file holds the console and the trace, nothing comes from the agent.
  const offline = await context.newPage();
  await offline.route("http://127.0.0.1/**", (route) => route.abort());
  await offline.emulateMedia({ colorScheme: "light" });
  await offline.goto(`file://${file}`);

  await expect(offline.getByRole("heading", { level: 2, name: "/api/posts" })).toBeVisible();
  // With no theme chosen, the system's of whoever opens it: here a light one.
  await expect(offline.locator("html")).toHaveAttribute("data-theme", "light");
});

/** The snapshot a shared file carries, unpacked as its loader does. */
function carried(file: string): { values: boolean; plans?: Record<string, unknown> } {
  const html = readFileSync(file, "utf8");
  const packed = /<script type="application\/json" id="tracepanel-snapshot">(.*?)<\/script>/s.exec(html)?.[1] ?? "{}";
  const data = (JSON.parse(packed) as { data: string }).data;
  return JSON.parse(gunzipSync(Buffer.from(data, "base64")).toString("utf8"));
}

test("Share with values asks the agent for the file with the plans of the trace's slow queries, which it shows", async ({
  page,
  context,
}, info) => {
  let slow = { trace: "", span: "" };
  // The trace as if one of its queries were slow, and an app that explains it.
  await page.route(/\/api\/traces\/[0-9A-Z]{26}(\?.*)?$/, async (route) => {
    const answer = await route.fetch();
    const trace = (await answer.json()) as { id: string; spans: { id: string; kind: string }[]; issues: unknown[] };
    const query = trace.spans.find((span) => span.kind === "sql")?.id ?? "";
    slow = { trace: trace.id, span: query };
    // biome-ignore-start lint/style/useNamingConvention: the trace format.
    trace.issues.push({
      fingerprint: "slow-e2e",
      fingerprint_version: 1,
      kind: "slow-sql",
      title: "Slow query · SELECT post",
      culprit: null,
      hint: null,
      count: 1,
      span_ids: [query],
    });
    // biome-ignore-end lint/style/useNamingConvention: the trace format.
    await route.fulfill({ response: answer, json: trace });
  });
  await page.route("**/api/explain?*", (route) =>
    route.fulfill({
      json: {
        vendor: "sqlite",
        alias: "default",
        analyzed: false,
        lines: [{ depth: 0, text: "SCAN post", warning: null }],
      },
    }),
  );
  await openPostsTrace(page);
  const asked = page.waitForRequest(
    (request) => request.method() === "POST" && request.url().includes("/api/snapshot/"),
  );
  await page.getByRole("button", { name: "Share" }).click();
  const dialog = page.getByRole("dialog", { name: "Share this trace" });
  await dialog.getByRole("checkbox").check();
  const [download] = await Promise.all([
    page.waitForEvent("download"),
    dialog.getByRole("button", { name: "Download snapshot" }).click(),
  ]);
  const file = info.outputPath(download.suggestedFilename());
  await download.saveAs(file);

  const body = (await asked).postDataJSON() as { values: boolean; plans: Record<string, { lines: unknown[] }> };
  expect(body.values).toBe(true);
  expect(Object.keys(body.plans)).toHaveLength(1);
  const snapshot = carried(file);
  expect(snapshot.values).toBe(true);
  expect(snapshot.plans).toEqual(body.plans);

  // The file shows the plan where its query is, with no app to run EXPLAIN.
  const offline = await context.newPage();
  await offline.route("http://127.0.0.1/**", (route) => route.abort());
  await offline.goto(`file://${file}#/t/${slow.trace}?tab=tree&span=${slow.span}`);
  await offline.getByRole("button", { name: "Explain", exact: true }).click();

  await expect(offline.locator(".tp-plan-line")).toHaveText(["SCAN post"]);
});
