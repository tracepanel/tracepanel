// The console and the panel on a phone: every page within the screen, its lists keeping their names, the trace's
// tabs reached by touch, the panel opened and closed with a tap.
import type { Page } from "@playwright/test";
import { laidOut, openApp, panel, pill, traceId, unreadNames } from "../app.ts";
import { expect, test } from "../fixtures.ts";

/** What sticks out past the screen's right edge, as nothing on a page may: the page itself, or its main column. */
async function overflow(page: Page): Promise<{ page: number; main: number }> {
  await laidOut(page);
  return page.evaluate(() => {
    const main = document.querySelector("main");
    return {
      page: document.documentElement.scrollWidth - window.innerWidth,
      main: main ? main.scrollWidth - main.clientWidth : 0,
    };
  });
}

const PAGES = [
  ["HTTP", "#/endpoints"],
  ["HTTP's endpoints", "#/endpoints?view=overview"],
  ["Pages", "#/pages"],
  ["Tasks", "#/tasks"],
  ["Jobs", "#/jobs"],
  ["Services", "#/services"],
  ["Database", "#/calls/sql"],
  ["Redis", "#/calls/redis"],
  ["HTTP calls", "#/calls/http"],
  ["Logs", "#/logs"],
  ["Errors", "#/errors"],
  ["Issues", "#/issues"],
  ["Search", "#/traces?q="],
] as const;

for (const [name, hash] of PAGES) {
  test(`${name} fits a phone's screen, its list keeping the name column`, async ({ page }) => {
    await page.goto(`/${hash}`);
    await expect(page.getByRole("main")).toBeVisible();
    // The list, where the page has one: its first column (the name) is there and has room to be read.
    const table = page.getByRole("main").locator("table").first();
    if (await table.count()) {
      await expect(table.locator("tbody tr").first()).toBeVisible();
      const first = await table.locator("thead th").first().boundingBox();
      expect(first?.width ?? 0).toBeGreaterThan(120);
    }

    expect(await overflow(page)).toEqual({ page: 0, main: 0 });
  });
}

test("the menu opens as a drawer with a tap, and a section in it goes there", async ({ page }) => {
  await page.goto("/#/endpoints");

  await page.getByRole("button", { name: "Menu", exact: true }).tap();
  await page
    .getByRole("dialog")
    .getByRole("link", { name: /^Tasks/ })
    .tap();

  await expect(page).toHaveURL(/#\/tasks/);
  await expect(page.getByRole("dialog")).toBeHidden();
});

test("search opens full screen from the bar", async ({ page }) => {
  await page.goto("/#/endpoints");

  await page.getByRole("button", { name: "Search", exact: true }).tap();

  const dialog = page.getByRole("dialog");
  const width = page.viewportSize()?.width ?? 0;
  // Once it has zoomed in.
  await expect(async () => {
    const box = await dialog.boundingBox();
    expect({ x: box?.x, width: box?.width }).toEqual({ x: 0, width });
  }).toPass();
});

test("a trace's name has a line of its own, and every tab is reached by touch", async ({ page }) => {
  await page.goto(`/#/t/${await traceId("GET /account/orders/")}`);
  await expect(page.getByRole("heading", { name: "/account/orders/" })).toBeVisible();

  for (const tab of ["Request", "Issues"]) {
    await page.getByRole("tab", { name: new RegExp(`^${tab}`) }).tap();
    await expect(page.getByRole("tab", { name: new RegExp(`^${tab}`) })).toHaveAttribute("aria-selected", "true");
    expect(await overflow(page)).toEqual({ page: 0, main: 0 });
  }
  // The tabs with no room in the row are in More.
  for (const tab of ["DB", "HTTP calls", "Logs"]) {
    const more = page.getByRole("button", { name: /^More tabs/ });
    if (await more.isVisible()) {
      await more.tap();
      await page.getByRole("menuitem", { name: new RegExp(`^${tab}`) }).tap();
    } else {
      await page.getByRole("tab", { name: new RegExp(`^${tab}`) }).tap();
    }
    await expect(page.getByRole("tab", { name: new RegExp(`^${tab}`) })).toHaveAttribute("aria-selected", "true");
    expect(await overflow(page)).toEqual({ page: 0, main: 0 });
  }
});

test("the call tree's names keep the room on a phone", async ({ page }) => {
  await page.goto(`/#/t/${await traceId("GET /account/orders/")}?tab=tree`);

  const row = page.locator(".tp-map-row").filter({ hasText: "/account/orders/" }).first();
  await expect(row).toBeVisible();

  const name = await row.locator(".tp-map-name").boundingBox();
  const width = page.viewportSize()?.width ?? 0;
  expect(name?.width ?? 0).toBeGreaterThan(width * 0.5);
  expect(await overflow(page)).toEqual({ page: 0, main: 0 });
});

test("a tap on the pill opens the panel across the screen's bottom; its close button closes it", async ({ page }) => {
  const posts = { status: 200, trace: await traceId("GET /api/posts"), queries: 14, totalMs: 5, issues: 1 };
  await openApp(page, { posts });
  await page.getByRole("button", { name: "Load posts" }).tap();
  await expect(pill(page)).toContainText("GET /app/api/posts");
  const width = page.viewportSize()?.width ?? 0;
  const pillBox = await pill(page).boundingBox();
  expect((pillBox?.x ?? -1) >= 0 && (pillBox?.x ?? 0) + (pillBox?.width ?? 0) <= width).toBe(true);

  await pill(page).tap();

  const frame = page.locator("iframe");
  await expect(frame).toBeVisible();
  const height = page.viewportSize()?.height ?? 0;
  // Once it has slid in.
  await expect(async () => {
    const box = await frame.boundingBox();
    expect({ x: box?.x, width: box?.width, bottom: Math.round((box?.y ?? 0) + (box?.height ?? 0)) }).toEqual({
      x: 0,
      width,
      bottom: height,
    });
  }).toPass();
  const box = await frame.boundingBox();
  // At least half the screen, the page still in sight above it.
  expect(box?.height ?? 0).toBeGreaterThan(height * 0.5);
  expect(box?.height ?? 0).toBeLessThan(height - 40);
  // The rows, then a row's details under them: one column, no dock to move to.
  await expect(panel(page).getByRole("region", { name: "Pages and requests in this browser tab" })).toBeVisible();
  await expect(panel(page).getByRole("button", { name: /^Dock to/ })).toHaveCount(0);

  await panel(page).getByRole("button", { name: "Close", exact: true }).tap();

  await expect(frame).toBeHidden();
});

test("the panel's request row on a phone keeps its path whole: the status is its dot, the marks go first", async ({
  page,
}) => {
  const orders = { status: 200, trace: await traceId("GET /account/orders/"), queries: 3, totalMs: 5 };
  await openApp(page, { orders });
  await page.getByRole("button", { name: "Load orders" }).tap();
  await pill(page).tap();

  const root = panel(page).locator(".panel-wf .tp-map-row[data-root]").first();
  await expect(root).toContainText("GET /account/orders/");
  const path = root.locator(".tp-map-name > .tp-map-text");
  const cut = await path.evaluate((text) => text.scrollWidth > Math.ceil(text.getBoundingClientRect().width));

  expect(cut).toBe(false);
  // Read out still, though only its dot shows.
  await expect(root.locator(".tp-status")).toHaveText("200");
  // Its calls' names read too, beside their marks: the queries, the HTTP calls' hosts and paths.
  await expect(panel(page).locator(".panel-wf .tp-map-row").filter({ hasText: "127.0.0.1/rates" })).toHaveCount(2);
  expect(await unreadNames(panel(page).locator(".panel-wf .tp-map-row"))).toEqual([]);
});
