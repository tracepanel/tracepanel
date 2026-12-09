// The panel's note that older requests left the local store: said once the store answered without a row the list
// asked it for, never for a row it wasn't asked for (a task run its request's answer listed) or while the list waits.
import type { Page } from "@playwright/test";
import { CONSOLE } from "../agent.ts";
import { type Call, openApp, panel, pill, records, traceId } from "../app.ts";
import { expect, test } from "../fixtures.ts";
import { SALES_REPORT } from "../seed.ts";

const NOTE = "Older requests left the local store: it keeps the newest traces.";

async function posts(): Promise<Call> {
  return { status: 200, trace: await traceId("GET /api/posts"), queries: 14, totalMs: 5 };
}

async function broken(): Promise<Call> {
  return { status: 500, trace: await traceId("GET /api/error"), queries: 0, totalMs: 11 };
}

/** Whether the note was ever on screen, from now on: a frame of it is a frame too many. */
async function watchNote(page: Page): Promise<() => Promise<boolean>> {
  const frame = await (await page.locator("iframe").elementHandle())?.contentFrame();
  if (!frame) throw new Error("no panel");
  await frame.evaluate(() => {
    const seen = { note: false };
    (globalThis as unknown as { seenNote: typeof seen }).seenNote = seen;
    const look = () => {
      if (document.querySelector(".panel-let-go")) seen.note = true;
      requestAnimationFrame(look);
    };
    look();
  });
  return () => frame.evaluate(() => (globalThis as unknown as { seenNote: { note: boolean } }).seenNote.note);
}

test("a request's task run is in its tree, not a record the store let go: no note under the list", async ({ page }) => {
  const call = await posts();
  const task = await traceId(SALES_REPORT);
  const [run] = (await (await fetch(`${CONSOLE}api/traces?ids=${task}`)).json()).traces;
  // The request led to a task run, as the agent lists it with the request's answer: a trace the list never asked for.
  await page.route("**/api/traces?*", async (route) => {
    const answer = await (await route.fetch()).json();
    const asked = new URL(route.request().url()).searchParams.get("ids")?.split(",") ?? [];
    const runs = asked.includes(call.trace) ? { ...answer.runs, [call.trace]: [run] } : answer.runs;
    await route.fulfill({ json: { ...answer, runs } });
  });
  await openApp(page, { posts: call });
  await page.getByRole("button", { name: "Load posts" }).click();
  await pill(page).click();
  const noted = await watchNote(page);

  await expect(records(page)).toHaveText([/^req\s*GET\s*\/api\/posts/i]);

  // Polled a few times over: still the one record, and never the note.
  await page.waitForTimeout(2_500);
  await expect(records(page)).toHaveCount(1);
  await expect(panel(page).getByText(NOTE)).toHaveCount(0);
  expect(await noted()).toBe(false);
});

test("a request the store let go leaves the list, and one line under it says so", async ({ page }) => {
  await page.clock.install();
  const [first, second] = [await posts(), await broken()];
  // The store rotated: the older request's trace is gone from it, the newer one's still there.
  await page.route("**/api/traces?*", async (route) => {
    const answer = await (await route.fetch()).json();
    const traces = answer.traces.filter((trace: { id: string }) => trace.id !== first.trace);
    const { [first.trace]: _, ...counts } = answer.counts ?? {};
    await route.fulfill({ json: { ...answer, traces, counts } });
  });
  await openApp(page, { posts: first, boom: second });
  await page.getByRole("button", { name: "Load posts" }).click();
  await page.getByRole("button", { name: "Load boom" }).click();
  // Long past the time a trace may take to arrive: not on its way, gone.
  await page.clock.fastForward("01:30");
  await pill(page).click();

  await expect(records(page)).toHaveText([/^req\s*GET\s*\/api\/error/i]);
  await expect(panel(page).getByText(NOTE)).toBeVisible();
});
