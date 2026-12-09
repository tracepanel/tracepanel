# Tracepanel

[![CI](https://github.com/tracepanel/tracepanel/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/tracepanel/tracepanel/actions/workflows/ci.yml)
[![CodSpeed](https://img.shields.io/endpoint?url=https://codspeed.io/badge.json)](https://app.codspeed.io/tracepanel/tracepanel)

Tracepanel shows what your app does on each request, background task and
command: its SQL queries, its calls to Redis, caches, HTTP APIs and other
services, its logs and its errors. It finds N+1 queries, duplicates, slow SQL
and other issues, and names the line of code that caused each one.

You read it in a panel docked on your app's pages and in a console at
`/__tracepanel__/`. It runs on your machine while you develop, and the traces
stay in your project.

[![A 40-second demo: Swagger UI's Try it out on an endpoint, and the panel docked under it with the request's call tree, an N+1 with its query plan, a background task, its profile, and the same call after the fix](https://raw.githubusercontent.com/tracepanel/tracepanel/main/assets/demo-video.jpg)](https://tracepanel.dev/video/demo.mp4)

40-second demos: [Django](https://tracepanel.dev/video/demo.mp4),
[Next.js](https://tracepanel.dev/video/demo-js.mp4),
[Spring Boot](https://tracepanel.dev/video/demo-java.mp4),
[Gin](https://tracepanel.dev/video/demo-go.mp4).

This repository holds the agent, the console and the panel. Your app records
traces through an SDK, and the SDK starts the agent.

## Get started

Pick the SDK for your app's language:

| Language | Install | Frameworks | Repository | Docs |
| --- | --- | --- | --- | --- |
| Python | `pip install tracepanel` | Django, FastAPI, Starlette, Flask, Falcon, any ASGI or WSGI app | [tracepanel-python](https://github.com/tracepanel/tracepanel-python) | [Python](https://tracepanel.dev/docs/python) |
| Django | `pip install django-tracepanel` | Django 5.2, 6.0 and 6.1 | [django-tracepanel](https://github.com/tracepanel/django-tracepanel) | [Django](https://tracepanel.dev/docs/django) |
| JavaScript | `npm install @tracepanel/js` | Express, Fastify, Koa, Hono, NestJS, Next.js, Nuxt, Bun, an SPA on Vite | [tracepanel-js](https://github.com/tracepanel/tracepanel-js) | [JavaScript](https://tracepanel.dev/docs/javascript) |
| Java, Kotlin | `dev.tracepanel:tracepanel-spring-boot` or `dev.tracepanel:tracepanel-ktor` on Maven Central | Spring Boot 3.5 and 4, Ktor 3 | [tracepanel-java](https://github.com/tracepanel/tracepanel-java) | [Java](https://tracepanel.dev/docs/java) |

Each SDK's README shows the setup for its frameworks. Once it is on, open a
page of your app and click the badge in the corner.

A service in another language needs no SDK. Export its traces with
OpenTelemetry and they show in the console (see
[OpenTelemetry](#opentelemetry)).

## What it shows

The panel lists the requests a page made, its `fetch()` calls included, each
with its call tree, SQL, logs and issues. Here a Next.js store lists its
products, and loads each product's category, brand and reviews in a query of
its own:

![A Next.js app's Swagger UI with an endpoint run, and the panel docked under it with the request's call tree and its three N+1 queries](https://raw.githubusercontent.com/tracepanel/tracepanel/main/assets/panel-call-tree.png)

Each issue names the line that ran it and the fix. Here a Spring Boot store,
with the `@Async` task the request queued:

![The panel docked under Swagger UI on a Spring Boot request's Issues tab: each N+1 with the line in CatalogController.java it comes from and the fix](https://raw.githubusercontent.com/tracepanel/tracepanel/main/assets/panel-issues.png)

The console covers the whole app: HTTP endpoints, GraphQL operations,
background tasks, commands, WebSockets, RPC methods and the pages users viewed
in the browser. Each has charts over time and the slowest and failing ones:

![The console's HTTP page: requests and latency over time, the slowest and the failing endpoints](https://raw.githubusercontent.com/tracepanel/tracepanel/main/assets/console-http.png)

Every system the app calls has a page: the database, Redis, the cache, HTTP
calls, MongoDB, AWS, LLM calls, file storage and more. The Services page draws
the apps and the systems they call, and copies the diagram as Mermaid:

![The Services page: Python, Node and browser apps, the databases, caches and brokers they call, and an arrow for each call](https://raw.githubusercontent.com/tracepanel/tracepanel/main/assets/console-services.png)

What else is in a trace:

- Linked traces. A task links to the request that queued it, and a call to
  another app links to that app's trace, by the W3C trace context.
- Logs from the language's usual loggers, each line on the request or task
  that wrote it, with one search across them. A trace's Logs tab lists its
  whole chain of calls, each line with its app, or what is under one row of
  the call tree, added up by level, app and logger. The DB, HTTP calls and
  Issues tabs do the same, and an N+1 across apps (a service's query once
  per call of a resolver) is one issue. The Profile tab shows each app's
  profile of the chain.
- Errors with their stack and the source of your frames, and in Python and
  Node their local variables.
- `EXPLAIN` of a query (a SELECT, or a WITH that only reads), one click
  from the query.
- Profiles on request: where the time went as a flame graph, and memory in
  Python and Node.
- LLM calls with their model, tokens and estimated cost.

A trace can be shared as one HTML file that opens in any browser.

## Issues it finds

| Issue | What it is |
| --- | --- |
| N+1 queries and calls | the same query or call once per item, for SQL, Redis, caches, HTTP, MongoDB, AWS and other systems |
| Duplicates | the same read with the same values more than once in a trace |
| Slow SQL | a query over the threshold (2 s on an analytical warehouse), with its plan |
| Slow HTTP and datastore calls | an outgoing call over the threshold, and for MongoDB the index its filter needs |
| Large results | a `SELECT` without a `LIMIT` that read many rows |
| Long transactions | a transaction that holds its locks too long |
| Work before commit | a task queued, an email sent or an HTTP call made inside a transaction |
| Blocking calls | a synchronous call in async code, which holds up the event loop |
| Queue waits | a task that waited for a free worker |
| Risky migrations | a Django migration that locks or rewrites a table, or can't be undone |
| htmx mistakes | a redirect htmx swaps into the page, a whole page in a fragment |
| Errors | an unhandled exception, grouped across requests |

The fix uses your ORM's API where the agent knows it: Django, SQLAlchemy,
Prisma, Drizzle, TypeORM, Sequelize, Knex, Mongoose, Hibernate and Exposed.
[Issues](https://tracepanel.dev/docs/issues) lists what triggers each one.

The SDKs also fail a test that makes an N+1 or duplicate queries: pytest in
Python, Vitest in JavaScript and JUnit in Java.

## The agent

Each project has one agent, `tracepanel-agent`. It takes the traces from your
app, finds the issues, keeps the traces in `.tracepanel/` in your project and
serves the panel and the console. Your app does no analysis and keeps no
store.

You don't install the agent yourself. `pip install tracepanel` and
`npm install @tracepanel/js` bring it, and the Java SDK downloads it from
npm the first time. The first trace starts it, and it exits after 30
minutes unused. To install it alone:

```bash
pip install tracepanel-agent
# or
npm install @tracepanel/agent
```

To run it in the foreground from your project's directory, with the console on
http://127.0.0.1:8765/:

```bash
tracepanel-agent --serve 127.0.0.1:8765
```

| Command | What it does |
| --- | --- |
| `tracepanel-agent --serve HOST:PORT` | runs the agent and serves the console at that address |
| `tracepanel-agent mcp` | runs the MCP server for AI coding agents |
| `tracepanel-agent mcp install` | sets the MCP server up for the project's coding agents |
| `tracepanel-agent check` | checks the traces against the project's budgets, for CI |
| `tracepanel-agent licenses` | prints the agent's license and the notices of the code it is built from |
| `tracepanel-agent --help` | lists the options, such as `--dir` for the store and `--otlp` |

The Python and JavaScript SDKs also have `tracepanel dev`, which runs the agent
in the foreground, and `tracepanel run <command>`, which turns Tracepanel on for
one command.

### An app in a container

An app in a container reaches the agent on the host only when the agent
listens on an address the container can reach. Other machines on your
network can reach that address too, so they need the agent's token. The
agent makes it the first time, in `.tracepanel/agent.token`, readable by you
only, and keeps it across restarts. Your app sends it from
`TRACEPANEL_AGENT_TOKEN`. Pass it from the host's environment as the stack
starts. Never write it into the image or the compose file:

```yaml
services:
  api:
    environment:
      TRACEPANEL_AGENT: tcp:host.docker.internal:7701
      TRACEPANEL_CONSOLE_URL: http://host.docker.internal:7702/
      TRACEPANEL_AGENT_TOKEN: ${TRACEPANEL_AGENT_TOKEN:?see .tracepanel/agent.token}
    extra_hosts:
      - "host.docker.internal:host-gateway"
```

```bash
tracepanel-agent --listen tcp:0.0.0.0:7701 --serve 0.0.0.0:7702
TRACEPANEL_AGENT_TOKEN=$(cat .tracepanel/agent.token) docker compose up
```

On Linux, the Docker bridge's address, such as `tcp:172.17.0.1:7701`, keeps
the rest of the network out. OrbStack on macOS brings a container's calls to
`host.docker.internal` from `127.0.0.1`, so there the agent can stay on
`127.0.0.1` and needs no token. This machine never needs one.

To open the console from another machine, open its address once with
`?token=` and the token. The console moves it into a cookie for its port.
OpenTelemetry exporters send it as a header:
`OTEL_EXPORTER_OTLP_HEADERS=Authorization=Bearer%20<token>`. To pick the
token yourself, set `TRACEPANEL_AGENT_TOKEN` for the agent too.

## OpenTelemetry

The agent takes OpenTelemetry spans over OTLP/HTTP on `127.0.0.1:4318`, where
OpenTelemetry's exporters send them by default. A service in any language that
exports its traces with OpenTelemetry shows in the console while the agent
runs. The agent reads the spans by OpenTelemetry's semantic conventions and
finds the same issues in them. `--otlp HOST:PORT` moves the address, and
`--otlp off` turns it off. Without `--otlp`, the agent reads the address from
`TRACEPANEL_OTLP` (`HOST:PORT` or `off`).

A Rust app shows through tracing-opentelemetry. tower-http's `TraceLayer`
request span is a request, named by its method and path. The queries sqlx logs
at `sqlx::query=debug` are SQL queries, analyzed as any other, and the other
`tracing` events are the trace's log records.

Only one agent on a machine gets a port. With several projects running at
once, the first project's agent takes `127.0.0.1:4318`, and the others take
no OTLP. Give each other project a port of its own in its environment, where
its SDK starts the agent, and point its exporters there:

```bash
export TRACEPANEL_OTLP=127.0.0.1:4319
export OTEL_EXPORTER_OTLP_ENDPOINT=http://127.0.0.1:4319
```

The agent writes the address it serves OTLP on to `.tracepanel/otlp.addr`.
The console shows it at the foot of the sidebar. When the port is taken, the
console names the project whose agent holds it and suggests a free one. The
agent tries the port again every 10 seconds and takes it over once the other
project's agent has stopped.

Calls between services link their traces by the W3C trace context, whether
each service uses a Tracepanel SDK or OpenTelemetry.

## AI coding agents

The agent runs an MCP server that gives Claude Code, Cursor, VS Code or Codex
your traces. Set it up from your project's directory:

```bash
tracepanel-agent mcp install
```

It finds the coding agents the project uses by their files and adds the
server to each one's project config: `.mcp.json` for Claude Code,
`.cursor/mcp.json`, `.vscode/mcp.json` and `.codex/config.toml`. It keeps
their other servers, and running it again changes nothing. `--client`
names the coding agents instead, as in `--client cursor,codex` or `all`. It
also adds a short block on when to use the tools to `AGENTS.md`, and to
`CLAUDE.md` when there is one. `--no-instructions` leaves them alone, and
`tracepanel-agent mcp uninstall` removes what it added.

The configs run the command of the project's SDK, which reads the store it
keeps. It looks from the directory up for the project: `uv run tracepanel mcp`
under uv, `npx @tracepanel/js mcp` (or `pnpm exec`, `yarn`, `bun run` by the
lockfile), `go run github.com/tracepanel/tracepanel-go/cmd/tracepanel mcp`.
Java projects and others run `tracepanel-agent mcp`. The first line says which
and why. `--command` names another, as in
`tracepanel-agent mcp install --command "uv run tracepanel mcp"`.

The tools find a trace, read it in a few lines, wait for the request the
coding agent makes and compare the traces before and after a fix. A trace's
151 SQL queries fold into lines such as
`sql SELECT auth_user ×50 · 0.7 ms  [n+1] — blog/views.py:28`. `get_profile`
reads a profiled trace's CPU or memory profile as text, with the hottest
functions and their lines. It then reads the profiles of the traces down its
chain of calls, one per app. The answers leave out SQL parameters and local
variables unless you start the server with `--values`. The
[AI coding agents](https://tracepanel.dev/docs/ai-agents) page lists the tools
and the setup for each editor.

When each service runs in a project of its own, with its own agent and store,
the answers follow a chain of calls into the other projects, as the console
does. The server asks their agents on this machine, even when no agent runs
for its own project. Their traces come with their project's name and a link
to its console. An agent that doesn't answer in time is named, and its traces
are left out.

`request` makes a GET request to your app and returns the response with the
trace it left, so the coding agent reproduces a bug without a shell.
`request_write` sends POST, PUT, PATCH and DELETE, and your editor asks you
first. Both call the app on this machine only: the address the app's latest
request came to, or `--app-url`, as in
`tracepanel-agent mcp --app-url http://127.0.0.1:8000`.

`check` answers `PASS` or `FAIL`, with a line per rule:

```text
FAIL  GET /api/products: 3 of 4 rules broken
  FAIL new issue: N+1: 24 similar queries · SELECT shop_review at shop/api.py:40
  FAIL sql 74 > 10 (budget GET /api/*)
  FAIL time 182 ms (baseline 31 ms, +487%)
```

It holds each endpoint to no errors and no new issues since its previous
trace. `baseline_save` keeps each endpoint's time, the most SQL and the
issues of its latest 10 traces, in `.tracepanel/`, and `check` then fails what
got worse. SQL that varied is held to its range, `sql 13 (baseline 9–16)`,
with a percent only over its most: `sql 19 (baseline 9–16, +19%)`. A profiled
request's time isn't held to it: profiling slows it. Budgets go in
`tracepanel.toml` in the project's root, committed with the code:

```toml
[budgets."GET /api/*"]
sql_max = 10
time_max_ms = 200

[budgets."task shop.tasks.*"]
no_new_issues = false
```

A pattern is a method and a path, a path alone, a kind and a name (`task`,
`command`), or `*`. A `*` matches anything. The most specific pattern wins.
Python projects may keep them as `[tool.tracepanel.budgets]` in
`pyproject.toml`. In CI, run the tests, then `tracepanel-agent check
--budgets --format github`. It exits 1 when a rule is broken and annotates
the lines the issues point at.

Once a change passes, `report` writes what it did for the pull request or the
chat, in Markdown:

```text
## Fix N+1 in the product list

GET /api/catalog/products: 74 → 2 SQL, 17 ms → 8 ms, 3 N+1 fixed
```

A table of time, SQL, status and issues before and after follows, then the
issues fixed or new with their file and line, the statements that changed,
and links to both traces in the console. It also saves both traces as
snapshot files in `.tracepanel/reports/`, the same single HTML file the
console's Share makes, to attach to the pull request. Without `--values` the
snapshots leave the values out, as Share does. Every answer ends with a link
to the trace, tab and row it names in the console, when the console runs.

### What the coding agent did

The console's Agent page shows what each coding agent session did, so you see
the same runtime the agent saw. A session is one MCP connection. Its timeline
lists each tool call in order: the requests it made with the traces they
left, each `check` with its verdict and the rules it broke, before and after
with their numbers, and each report with its files. Traces the agent made
carry an `agent` mark in the lists. Search finds them with `by:agent`, and a
session's traces with `session:<id>`.

`annotate` leaves a short note on a trace, such as `N+1 removed with
select_related()`. `report` adds its summary to the after trace. The notes
show above the trace's tabs in the console and the panel. The session log
keeps arguments without values: a path without its query, header names
without their values, no request body. With `--values` it keeps them all.
The store keeps the latest 100 sessions.

### The trace in the chat

Chat apps that render MCP Apps can show the trace itself next to the answer:
the console's trace page with its call tree, issues, SQL and logs, and before
and after for `compare_traces` and `report`. Claude (web, desktop, mobile),
ChatGPT, VS Code Copilot and Goose render them. Claude Code and Codex do not,
and get the same text as before. It is off by default. Turn it on with
`--apps`, as in `tracepanel-agent mcp --apps`, or `TRACEPANEL_MCP_APPS=1`.
`tracepanel-agent mcp install --apps` writes the flag into the configs. The
viewer reads the trace from the store through the MCP server and loads
nothing from the network. It leaves the values out, as the answers do,
unless the server runs with `--values`.

### Over HTTP

The agent that serves the console also serves the MCP server at `/mcp` on
the console's port, over Streamable HTTP, with the same tools and answers.
It suits a coding agent that reaches the app only over the network, such as
one outside a devcontainer:

```bash
tracepanel-agent --serve 127.0.0.1:8765
claude mcp add --transport http tracepanel http://127.0.0.1:8765/mcp
```

`tracepanel-agent mcp install --http` writes the URL into each config:
`{"type": "http", "url": …}` for Claude Code and VS Code, `{"url": …}` for
Cursor, `url = …` for Codex. It takes the console's address from
`.tracepanel/console.addr`. An agent an SDK starts serves the console on any
free port, which changes when it restarts, so give it a fixed one, or keep
stdio, the default. Options go in the URL: `?values=1` shows the values,
`?apps=1` turns on MCP Apps, and both stay off unless the URL asks.

`/mcp` answers this machine only, as the console does. It refuses a request
from another site's page (by its `Origin`) and one whose `Host` isn't
`localhost`, `127.0.0.1` or `[::1]`, as a DNS rebinding attack sends. When
the console listens on other addresses, as `--serve 0.0.0.0:8765` does,
other machines still get `403` until you start the agent with
`TRACEPANEL_MCP_REMOTE=1`. They then send the agent's token, the one in
`.tracepanel/agent.token` (or `TRACEPANEL_AGENT_TOKEN`) that the console
takes too, as `Authorization: Bearer <token>`:

```bash
claude mcp add --transport http tracepanel http://devbox:8765/mcp \
  --header "Authorization: Bearer $(cat .tracepanel/agent.token)"
```

## Privacy

Traces stay in `.tracepanel/` in your project. Add it to `.gitignore`. The
agent sends nothing anywhere. By default the console and the OTLP intake
listen on `127.0.0.1`, and the agent takes traces from this machine only.
Where it listens on other addresses, other machines need its token (see
[An app in a container](#an-app-in-a-container)).
The console answers a `Host` of `localhost`, an IP address or the name
given to `--serve`, and takes no writes from other sites' pages.
Tracepanel masks values under names that look secret, such as passwords,
tokens and keys.

The SDKs turn on in development only: in the framework's debug or dev mode for
Python and Java, and unless `NODE_ENV` is `production` for JavaScript.

## Platforms

- Linux: x86_64, arm64, armv7, armv6, i686, ppc64le, s390x, riscv64 (glibc and
  musl)
- macOS: Apple silicon and Intel
- Windows: x86_64, x86, arm64

## Verify a build

Each release signs where its files came from: the wheels and the sdist, the
npm packages, and the agent's binary for each platform. pip, npm and the Java
SDK install the same binary, so one check covers all three. To check it with
the GitHub CLI:

```bash
# Installed with pip
gh attestation verify "$(which tracepanel-agent)" --repo tracepanel/tracepanel
# Installed with npm (node_modules/.bin holds a launcher, not the binary)
gh attestation verify "$(node -p "require('@tracepanel/agent').binaryPath()")" \
  --repo tracepanel/tracepanel
# Downloaded by the Java SDK
gh attestation verify ~/.cache/tracepanel/agent/VERSION/PLATFORM/tracepanel-agent \
  --repo tracepanel/tracepanel
```

A downloaded wheel, sdist or npm package checks the same way. It passes when
this repository's release workflow built the file from a tagged commit.

## Links

- [tracepanel.dev/docs](https://tracepanel.dev/docs): the documentation
- [CHANGELOG.md](CHANGELOG.md): what changed in each version
- [CONTRIBUTING.md](CONTRIBUTING.md): building and testing this repository

## License

The agent, the console and the panel are free to use under the
[Functional Source License](LICENSE) (FSL-1.1-ALv2). Each release becomes
Apache License 2.0 two years after it is published. The license reserves one
thing: offering Tracepanel itself as a commercial product or hosted service.

The SDKs are under the MIT License.
