import { type DataSource, httpSource, withSnapshots } from "@tracepanel/ui";
import { sharingLoads } from "./sharedLoads";

export const base = location.href.split("#")[0] ?? location.href;

// A page with no address to go under (the MCP App, in an about:srcdoc frame) calls no API: any will do.
const api = URL.canParse("api/", base) ? new URL("api/", base) : new URL("http://localhost/api/");

export const source: DataSource = sharingLoads(withSnapshots(httpSource(api), api));
