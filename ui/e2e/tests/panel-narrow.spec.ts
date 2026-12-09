// The panel in a window as narrow as a phone, with a mouse: its call tree laid out as on a phone, every name read.
import { openApp, panel, pill, traceId, unreadNames } from "../app.ts";
import { expect, test } from "../fixtures.ts";

test.use({ viewport: { width: 375, height: 800 } });

test("the panel's call tree in a narrow window reads its names: the request's path, the queries, the calls", async ({
  page,
}) => {
  const orders = { status: 200, trace: await traceId("GET /account/orders/"), queries: 3, totalMs: 5 };
  await openApp(page, { orders });
  await page.getByRole("button", { name: "Load orders" }).click();
  await pill(page).click();
  const rows = panel(page).locator(".panel-wf .tp-map-row");

  await expect(rows.filter({ hasText: "GET /account/orders/" }).first()).toBeVisible();
  await expect(rows.filter({ hasText: "127.0.0.1/rates" })).toHaveCount(2);
  expect(await unreadNames(rows)).toEqual([]);
});
