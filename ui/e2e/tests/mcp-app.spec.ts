// With MCP Apps on, a chat host that renders them shows the trace a tool names in its viewer: the console's trace
// page, as a snapshot shows it, the data asked of the MCP server through the host, under the host's default CSP.
import { CONSOLE } from "../agent.ts";
import { expect, test } from "../fixtures.ts";
import { host, McpServer } from "../mcp.ts";

// schema/examples: an N+1, and the same page fixed.
const N_PLUS_ONE = "01M4GPC1BHG83SW8X460V23TM0";
const FIXED = "01M4GPC1ESW50X1ZHJJ3ZNP7VM";

let server: McpServer;
test.beforeEach(async () => {
  server = await McpServer.start();
});
test.afterEach(() => server.stop());

test("get_trace shows the trace in the chat, in the host's theme; the console opens through the host", async ({
  page,
}, info) => {
  const hosted = await host(page, server, { name: "get_trace", arguments: { id: N_PLUS_ONE } }, "light");
  const view = page.frameLocator("iframe");

  await expect(view.getByRole("tab", { name: /^DB/ })).toBeVisible();
  await expect(view.getByText("Tracepanel snapshot")).toBeVisible();
  await expect(view.getByRole("tab", { name: /^Issues/ })).toContainText("3");
  expect(await view.locator("html").getAttribute("data-theme")).toBe("light");
  // The host sizes the frame as the viewer asks.
  await expect(page.locator("iframe")).toHaveCSS("height", "640px");
  await page.screenshot({ path: info.outputPath("get-trace.png") });

  await view.getByRole("tab", { name: /^DB/ }).click();
  await expect(view.getByRole("tab", { name: /^DB/ })).toHaveAttribute("aria-selected", "true");

  await view.getByRole("button", { name: "Open in the console" }).click();
  await expect.poll(hosted.opened).toEqual([`${CONSOLE}#/t/${N_PLUS_ONE}`]);
});

test("compare_traces shows before and after, each the console's trace page", async ({ page }, info) => {
  await host(page, server, { name: "compare_traces", arguments: { before: N_PLUS_ONE, after: FIXED } });
  const view = page.frameLocator("iframe");
  const before = view.getByRole("button", { name: /^Before/ });
  const after = view.getByRole("button", { name: /^After/ });

  await expect(after).toHaveAttribute("aria-pressed", "true");
  await expect(after).toContainText("GET /fixed/ · 200");
  await expect(after).toContainText("0 issues");
  await expect(before).toContainText("GET / · 200");
  await expect(before).toContainText("3 issues");
  await expect(view.getByRole("tab", { name: /^DB/ })).toBeVisible();
  await page.screenshot({ path: info.outputPath("compare-after.png") });

  await before.click();
  await expect(before).toHaveAttribute("aria-pressed", "true");
  await expect(view.getByRole("tab", { name: /^Issues/ })).toContainText("3");
  await page.screenshot({ path: info.outputPath("compare-before.png") });
});
