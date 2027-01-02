# Changelog

## 0.19.0 (2027-01-02)

### Changed

- `mcp install` sets VS Code up in `.mcp.json`, which its Copilot reads, and
  takes the server an older install wrote out of `.vscode/mcp.json`. VS Code
  drops that file's Local harness in February 2027.

## 0.18.0 (2026-12-10)

### Added

- The console and the panel work on a phone: lists keep their name column,
  dialogs open full screen, the panel spans the screen's bottom with a drag
  tab, and controls take a fingertip's tap.
- `tracepanel-agent mcp install` sets the MCP server up for Claude Code,
  Cursor, VS Code and Codex in the project, with when to use it in
  `AGENTS.md` and `CLAUDE.md`. `mcp uninstall` takes it out.
- `mcp install` writes the project's SDK command (`uv run tracepanel mcp`,
  `npx @tracepanel/js mcp`, `go run …`), found from the directory up.
  `--dir`, `--values` and `--apps` go after `--command` too.
- `mcp install --invoked-as CMD`: an SDK's CLI passes how it was run, and the
  hints install prints name that command, not `tracepanel-agent`.
- MCP: `request` and `request_write` call the app and return its trace.
  `check` says PASS or FAIL against the budgets in `tracepanel.toml` and the
  baseline `baseline_save` keeps (each endpoint's latest 10 traces).
- `tracepanel-agent check` for CI: exits 1 on FAIL, `--format github`
  annotates. `check`, `compare_traces`, `find_traces` and `report` return
  JSON too, with console links (`console`, `console_url` per trace).
- MCP: `report` writes a change's before and after as Markdown for the PR,
  with both traces as snapshot files in `.tracepanel/reports/`. Answers end
  with a console link to the exact trace, tab and row.
- MCP Apps, off by default (`mcp --apps`): `get_trace`, `compare_traces` and
  `report` show the trace in chat apps that render them, such as Claude and
  ChatGPT. Other clients get the same text.
- MCP over Streamable HTTP at `/mcp` on the console's port, this machine
  only (`TRACEPANEL_MCP_REMOTE=1` and the agent's token for others).
  `mcp install --http` writes the URL. `?values=1` and `?apps=1` go in it.
- MCP: answers follow a chain of calls into other projects on this machine
  through their agents, as the console does, with their console links.
- The console's Agent page: each MCP session's calls as a timeline, with
  verdicts, traces, before and after, and reports. `annotate` and `report`
  add notes to a trace. `by:agent` and `session:` find the agent's traces.

### Security

- Callers from other machines (an app in a container, the LAN) need the
  store's token, `agent.token` or `TRACEPANEL_AGENT_TOKEN`, for the trace
  intake, the console and OTLP. This machine needs none, as before.
- The console refuses a `Host` another site may own (DNS rebinding) and
  writes or EXPLAIN from other sites' pages, with a 403 that says why.

### Changed

- The store's format is now version 25. The agent starts a new store file,
  `traces.v25.sqlite3`, and doesn't read the old one, which you can delete.
- Share gets its file from the agent, which makes it for `report` too. A
  snapshot with values shows the query plans it carries.
- The agent is no longer published to Maven Central: the Java SDK downloads
  it from npm, as the other SDKs do. Versions already there stay.

### Fixed

- A chain of calls through three projects, each with its own agent, is
  followed to the end in the console and MCP, not one project deep. An agent
  that stopped is said by each MCP server for 10 minutes, not "not traced".
- A second `mcp install` changes nothing: the `AGENTS.md` it wrote no longer
  reads as Codex's, which added `.codex/config.toml`.
- MCP says when only an older agent's store is there, and that agent runs.
- Panel: no "Older requests left the local store" note under a request that
  started a task. Follow new opens the next request or action straight from
  the one open, with no placeholder. Rows keep their place and status.
- `compare_traces` and the Agent page say the status code and the issues
  fixed or new, not "ok" and a percent.

## 0.17.0 (2026-11-20)

### Changed

- A trace's DB, Cache and HTTP tabs: share bars of the time on the clock, a
  group's time per call, a total line, a section per call across a chain, and
  an N+1's chip that opens at its fix. Rows fold open as the call tree's.
- On an SPA the pill heads with its view or latest click and their chain's
  numbers, and names the page's runtime (Angular), not its API's: by name
  alone where a monogram would repeat it. Micronaut is named.

### Fixed

- A load the console fails says why as the answer gives it (an SDK's proxy
  with no console behind it names the reason and the fix), not "HTTP 503".
- The N+1 hint for Hibernate names `@EntityGraph` on a Micronaut Data
  repository too, not only on Spring Data's.
- In the panel, a view's calls look as they will once its trace loads: no
  REQ badge or empty caret, a blank app chip and their bars breathing.
- An N+1 group's time in the call tree is its time on the clock, as in the
  DB, Cache and HTTP tabs: first start to last end is on hover in both.
- The console's request list loads in milliseconds on a big store, not a
  second: a chain's numbers read only its own calls, not the whole table.
- On an SPA a click on the pill opens the panel on the view or click it
  heads with, not on the page's first view.
- In a narrow panel a query's row keeps its statement (its template goes)
  and a call's section its path (its app's chip down to its mark).

## 0.16.0 (2026-11-10)

### Changed

- A call no trace answered has no "not traced" label on its row: its
  tooltip and its details say why.

### Fixed

- A flame graph keeps its zoom, and Show all its whole graph, while the
  trace's chain reloads.
- The panel's details are never narrower than 24rem, so the top's actions,
  the time strip's scale and a field's value fit.

## 0.15.0 (2026-11-06)

### Added

- A call can name the trace that served it (`tracepanel.served_by`). A
  page's own document now shows in its browser view's call tree.
- A record's Error tab has the errors down its chain, and an error's row in
  the call tree has its stack.

### Changed

- The panel is one list: the tab's records newest first, the open one as its
  call tree in place, the row picked with its details beside it.
- Slow by what a trace is: a request from 1 s, a page's view from 2.5 s,
  an action from 1 s. Tasks and jobs never are. Lists show it in amber,
  and `has:slow` finds it.

## 0.14.0 (2026-11-04)

### Fixed

- One fact, one written value: every place that says a share's time for
  the same trace says the time strip's text. The header's queries, Redis
  commands and GC and the DB tab said 26 ms where the strip said Database
  25 ms (a Go request's 25.514 ms of queries, rounded with the rest). Now
  it is 25 ms everywhere. A task's two queries read 0.6 ms in the strip
  too, not 1 ms. Where calls ran side by side, the DB tab says their time
  on the clock (the strip's Database) and, apart, what they add up to ("12
  ms added up"). Its Share column is of that sum ("Share of sum"), and its
  percents add up to 100% as the strip's do. The hover card's "Most time"
  names the share with the most time before rounding, its time as the
  strip writes it and no percent ("Most time: Waiting 6 ms of the server's
  16 ms"). The Profile tab's functions list every share its bar shows: a
  Node request's 0.5 ms of GC had no row. The MCP server's lines of a
  trace (find_traces, get_trace, compare_traces) say its time and its
  queries' as the header does ("88 ms · 3 SQL (25 ms)", not "88.4 ms · 3
  SQL (25.5 ms)"), with what queries side by side add up to apart ("· 57
  ms added up").
- Every view of a trace's time says it from one result, worked out once
  for the trace or a stretch of it: the time strip's legend, the hover
  card, the Profile tab's head and bar, a code row and the stretch it
  opens, an app's sums in a chain, and the MCP server's get_profile. The
  Profile tab's bar read 36% where the strip read 37%, its percents added
  up to 87–99%, a stretch's bar to 93%. Now the total is written as the
  page's header writes a time (123 ms, 1.6 s), and each share is rounded
  once to that step, by largest remainder, so the shares as read add up to
  the total as read and the percents to 100%. A share shorter than the
  step is written as the header writes its time ("0.6 ms" of 310 ms),
  never rounded away. A Go request over before its profiler's first sample
  opens its Profile tab on the strip's shares, its own code Not profiled,
  and its code rows open their stretches. What a profile covers is the
  time less its Not profiled share ("123 ms profiled of the trace's 123
  ms", 27 µs Not profiled), never more than the trace. The sample count is
  one line wherever it is said, a stretch's its own ("4 samples, one every
  1 ms", "1 sample"). A stretch whose ends read the same says them apart
  ("170.2 ms – 170.5 ms"). get_profile lists Not profiled as a share, not
  as a function, and says its times as the console does. Database is the
  time in queries, the DB tab's time: opening a connection (a pool's wait,
  a login) is its caller's time, split by its stacks as a transaction's
  own time is (a FastAPI request read "Database 47 ms" of "1 query 8 ms":
  39 ms waiting for a connection), and a collector's pause during a query
  stays the query's.
- A failed read of the store or a broken trace now answers with an error in
  the panel and the console. It read as no trace, so a call could say "not
  traced".
- A trace's time is split one way everywhere: the time strip and its
  legend, the call tree's code rows and the Profile tab's bar, flame and
  list read the same split, so for the same stretch they say the same
  shares. Spans say what ran when: a query's time is the database's, a
  collector's pause is GC's. In a span's own code a timed profile splits
  each 10 ms stretch by the stacks seen in it: those that waited are
  Waiting, those running your code are Your code, those running only the
  framework's (a view's serializer) are the framework's. A stretch
  without samples goes as the one before it. A FastAPI endpoint's trace
  that read "Your code 3 ms · Waiting 65 ms" on its strip and "your code
  28 ms · waiting 80 ms" on its Profile tab now reads "Database 33 ms ·
  Your code 14 ms · GC 7 ms · Waiting 55 ms" on both, the Profile tab's
  list with "SQL postgresql 33 ms" and "GC 7 ms" rows under the
  functions. A profile of part of the trace counts only the time it
  covers: a call tree row of 7 ms opens a profile of 7 ms, not of the
  whole 10 ms stretch it touched. A code row whose code ran in pieces
  between calls opens the profile of those pieces, kept in the link,
  saying "10 ms profiled of these stretches' 10 ms". A wait row that
  holds several waits says so ("waiter.acquire and 3 more waits in
  get_author"). The Profile tab's legend names its shares as the strip
  does ("Your code", "Waiting"). Times are said rounded so the parts add
  up to the whole: each share, and each function's own time within it,
  rounded by largest remainder to the step the total is said in, so a 10
  ms row's profile lists 7 ms and 3 ms, not 7 ms and 4 ms. The MCP
  server's get_profile splits a timed profile the same way and says its
  time by share, a query's time as the database's.
- Go's and Node's profiles are split the same way as Python's and the
  JVM's: a query's time is Database, not "waiting · SQL postgresql", and
  the strip's legend and the Profile tab's bar give the same numbers. Go's
  CPU profiler keeps no sample's time, so the agent places a Go profile
  on the trace's clock as it stores it: its samples spread evenly over
  the trace's own code, the rest of that time waiting off the CPU
  ("waiting · off CPU"). Its Profile tab says so ("30 samples of CPU
  time, one every 1 ms, spread evenly over your code's time"), and so
  does get_profile. A Node profile from an SDK that doesn't say when it
  saw each stack is placed the same way. A request's root span counts
  its framework's time once: a stretch of it read twice the framework's
  share and no waiting.
- Your app's code is Your code whichever span it runs under: a request's
  root span or a middleware's own time is split by its stacks as a
  handler's is, your code's samples Your code, the framework's
  "Framework & middleware", the idle ones Waiting. A Next.js listing whose
  helper ran after its route handler's span ended read "Framework &
  middleware 18 ms" and no Your code. The framework's share has one name
  in every trace, "Framework & middleware": a task's read "Framework".
- The Profile tab's All frames list says which of its functions waited,
  as Your code's list does ("waiting ·
  AsyncIOBackend.run_sync_in_worker_thread", muted): their time is the
  bar's waiting, not a package's. A FastAPI sync endpoint's event loop
  waiting for its worker thread read as a library function beside the
  bar's packages and waiting, in neither share at a glance.
- Hovering a box of the Profile tab's flame graph shows its whole tip
  wherever the box is: a box in the bottom rows showed only the top of
  it, or none, cut by the flame's scrolling card. The tip is over the
  page now, below the pointer, or above it where it wouldn't fit, inside
  the window.
- The files on PyPI carry their PEP 740 attestations, as the release
  says: they were signed but not uploaded, so PyPI showed no provenance
  for tracepanel-agent.
- The time strip paints a span's waits as its legend counts them, in any
  span: a Node task waiting on its event loop inside a function span
  with no calls of its own was painted Your code's purple while its
  legend said "Waiting 125 ms 91%", and the gap was said
  "waiting · 0 µs". Its waits are hatched now, said for how long each
  span waited, and hovering them shows Waiting's numbers.
- The Profile tab opens on Your code whenever your code ran enough of
  the time the profile computed, its waits left out: a Node task idle on
  its event loop for 91% of its time opened on All frames ("node:internal
  1 ms, node:net 1 ms"), so its bar didn't read as the strip's until
  switched.
- The widget's hover card says where the time went as the strip's legend
  does: the collector's pauses are GC's own share there too, with the
  same names and the same rounding. A Django page's card read "Most
  time: Your code 157 ms · 53%" where its strip and Profile tab read
  "Your code 154 ms · 52%" and "GC 2 ms".
- The time strip's axis counts in round steps, evenly spaced, each said
  with the decimals its step needs: a 3 ms trace's axis read "0, 0.8 ms,
  2 ms, 2 ms, 3 ms", now "0, 0.5 ms, 1.0 ms, 1.5 ms, 2.0 ms, 2.5 ms". A
  137 ms one reads "0, 25 ms, 50 ms … 125 ms".
- A profile of only part of a trace reads as the strip does. A Node BFF's
  request profiled only in its last 5 ms showed "Framework & middleware
  3 ms 60%" and "External calls 2 ms" on its Profile tab, and "External
  calls 28.0 ms (560%)" in get_profile. A call's time, a query's and the
  collector's pauses are their spans' wherever the profile has samples
  or not, and a span's own code before the first sample is its own
  share, "Not profiled". The strip, the Profile tab's bar and get_profile
  all read "External calls 28 ms 80% · Not profiled 3 ms 9% · Framework &
  middleware 3 ms 8% · GC 1 ms 3%", and the tab and an app's profile
  over a chain say "5 ms profiled of the trace's 35 ms".
- A code or wait row of a trace that calls other apps opens the profile
  of its own stretches, as in a trace of one app: a Node BFF's "event
  loop" wait row of 70 ms opened the whole trace's 176 ms, each app's.
- What a profile covered is never said as more than the trace: get_profile
  said "42.0 ms profiled of the trace's 41.6 ms", its stacks rounded to
  whole milliseconds, and "1 samples". It says "41.6 ms profiled of the
  trace's 41.6 ms" and "1 sample", and the Profile tab caps it the same way.
- A timed profile's Profile tab opens on Your code, whose bar is the
  strip's, however little of the time was your code's: a Node BFF's
  opened on All frames. The profiles of a chain say where most of an
  app's time went as Your code's list does ("HTTP GET 127.0.0.1"), not a
  runtime function of 1 ms ("defaultPrepareStackTrace").
- The percentages of a trace's time add up to 100%: in the strip's
  legend, the Profile tab's bar, the widget's card and get_profile, each
  share's is rounded by largest remainder, as their times are. A Node
  task's legend read 5% + 2% + 1% + 91% = 99% for 7, 3, 2 and 125 ms of
  137 ms. It reads 5%, 2%, 2%, 91%.

## 0.13.1 (2026-11-03)

### Added

- A shared trace's snapshot file opens in the theme of whoever opens it
  (their system's) and has the console's theme switch in its header:
  Auto, Dark, Light. The pick is kept for the next snapshot in that
  browser, and the file still opens with storage blocked, in the
  system's theme.

### Fixed

- While the call tree loads traces the agent has (an opened call's, its
  links slow to come), its note no longer says "More on its way: the
  traces of 37 calls haven't arrived yet" beside the panel's list showing
  all 37 with their numbers: they have arrived. The note counts the calls
  whose traces haven't, once the trace's chain says so, never a call the
  agent has the trace of ("the trace of 1 call hasn't arrived yet" beside
  its row in the list, while the chain loaded). And a view whose calls
  are rows under it in the list has no loading placeholder of its own
  while its chain loads the first time: its placeholder over the call's
  row, the call's under it, sandwiched a real row between two that said
  nothing.
- A view's call answered by an app whose trace the agent stored before
  the view's says so in its call tree ("GraphQL query Books → gateway",
  200), as the panel's list does, not "not traced": once the call ended
  more than 5 seconds before the view was stored, its trace was no longer
  waited for, and the tree didn't look further than the view's links,
  which can miss a trace stored first.
- A view's calls to the host that served the page are grouped under the
  page's app ("next-app ×2" over the two GET /openapi.json Swagger UI
  asked for), not the host ("127.0.0.1:8160 ×2"): the app that traced
  the page's own load serves that host, as a service map's link names
  the app a router's calls reached.
- The pill's count of a page's requests counts its view's calls no trace
  answered, as the panel's list does (GET /docs and the two GET
  /openapi.json Swagger UI asked for, untraced, are 3 requests, not 1),
  and so does the panel docked at the right: the page's own load sits
  under its view, whose calls were not this page's there, its list gone
  and its count 1. The pill's hover card lists them too, as the list
  does: "not traced" beside the name, or "failed" in red where the
  status would be, a click opening the view's call tree. It listed only
  the traced ones ("Other requests on this page · 2" under "5
  requests"). A view's call that got no answer counts on a page whose
  own load was traced, too.
- The request picker of the panel docked narrow ("Pages and requests in
  this browser tab") lists a view's calls as the panel's list does: under
  their host's or app's row, "not traced" beside a call no trace
  answered, "failed" in red for one that got no answer, and no numbers
  for either. It said "200 · 54 ms · 0 queries" for each, as if traced.
- A view's call that got no answer (a network error, an abort, status
  0) stays its row in the panel's list, from in flight to its view's
  trace stored, and says "failed" in red where its status would be, as
  the call tree says it, what failed in its tooltip. Once the view's
  trace loaded, it left the list. It has no numbers to wait for.
- In the panel's list, a view's calls through a gateway (an Apollo
  Router sending its traces over OTLP) keep one row each, in the order
  they started, from the moment they leave until their traces are
  stored. A call that answered stays, its time stopped, while the view
  still runs. Before, only the calls in flight showed, and an answered
  one vanished until the view's trace came. The row keeps its name (the
  GraphQL operation, never "POST /graphql"), its place and its identity
  as it gains its status, its numbers and what it called. A call whose
  trace is on its way opens the view's call tree.
- A view's calls to one host sit under one row from the moment they
  leave, named by the app that host was served by before
  ("graphql-router ×5"), as the Services map links them. A host no app
  has served yet is named by itself ("127.0.0.1:8043 ×5") until a trace
  of its calls names the app, which the same row then shows, and a
  trace's app wins over the one before. Its numbers are its rows' added up,
  a finding they share said once, as the view's chain says it, also when
  an app with an SDK answered the calls ("library-bff ×8" said 0 queries
  and 16 issues over eight calls of 4 queries and 2 issues each, the
  view 32 queries and 2 issues): it counted those calls' own numbers,
  not what ran under them. Until the view's chain counts them it says
  "…", as a router's group does, never their own numbers added up for
  the moment ("12.1 s · 0 · 16" for under a second, then "32 · 2"), and
  the view's row says "…" too while a call's numbers are still on their
  way, its time as it is: it said what had come so far ("24 · 1", then
  "32 · 1"). The group used to appear only
  once the traces came, taking the place of the rows that were there.
- The panel docked at the right keeps the selected row in sight below
  the list's head as rows arrive: eight calls a view made at once
  scrolled the list to its end by a row, and VIEW /parallel, the row the
  panel showed, went under "This page". A row scrolled into view with
  the keyboard stops below the head too.
- A view whose calls all went through a gateway stays in the panel's
  list when the same page is opened again. With no traced request under
  it, it counted as an empty view and left the list for the new one.
- A view's time in the panel's list, on the pill and in its card stops
  at its last call's answer when its calls went through a gateway. It
  ran on while the view waited for its end, then jumped back (6.5 s,
  then 5.6 s): only the answers that named a trace stopped it.
- A query's details stay where they are as Explain runs: scrolled to
  their end, they moved down by a line on the click (the hint under the
  buttons went while the plan was on its way, the pane scrolling up by
  its height), and stayed moved once the plan came. The hint stays until
  the plan takes its place, and a plan explained again stays until the
  new one comes.
- After the page reloads, the rows of the pages before it keep their
  numbers while their chains load again (VIEW / and its GraphQL query
  Books said "…" for seconds on a slow network): the panel keeps the
  chains it had for the browser tab's session.
- A number on its way says "…" everywhere, and only while it is on its
  way. A row of the panel's list whose trace never reached the agent
  (the store was cleared since), or whose chain can't be loaded, says
  what is known instead of "…" for good. A call whose trace hasn't come
  yet, deeper in a chain, looks as its trace's row will (its status, its
  time, its numbers "…"), not a dimmed row saying "waiting".
- "not traced" shows its last letter whole in the call tree and the
  HTTP calls tab ("not trace"), and so does "waiting for a worker…":
  an italic word leans past its box, and a tight cell cut it off.
- A GraphQL call shows the document it ran in its details in the
  caller's call tree, not only in the server's trace: the document the
  call sent (tracepanel-js's browser recording keeps it from its next
  release), else the one of the trace that served it. A gateway that sends its
  document over OTLP (Apollo Router's `supergraph` span in its
  deprecated mode or with `graphql.document` turned on, Hive Gateway)
  has it on its trace too, on its Request tab: the agent dropped it with
  the gateway's inner spans.
- In a narrow call tree a call's status stays whole ("200", not "20" or
  nothing beside "GraphQL query Features → library-router"), at any
  width the panel docks at and however deep the call sits: the served
  trace's name gives way first, then the call's path, the app's name and
  the call's kind, cut at their end before the status is. A call no
  trace answered keeps "not traced" whole beside its status the same
  way, not "not tra", what is before them cut with an ellipsis, and as
  narrow as the panel docked right an HTTP call's kind goes, its method
  saying it, so its path keeps the room ("GET /openapi.json", not
  "HTTP.… GET …").
- A call under a request in the panel's list to a host that sends no
  traces (a third-party API the BFF calls) stays once it is no longer
  waited for and says "not traced", as the call tree does. Its row went
  five seconds after the call, leaving nothing in its place. And "not
  traced" is said for good, never a moment before the call's trace
  shows: a call is waited for 10 seconds after the last call of the
  chain to its host ended (an app over OTLP sends its spans in batches,
  and the agent holds a gateway's spans of a page until its last
  operation's came), not 5 seconds after its own, and judged by a chain
  asked for after that, never an older one. Four of a page's GraphQL
  operations through Apollo Router said "not traced" from 6.3 to 8.3 s,
  then showed their traces.
- A page's own document (GET /docs, which its server traced) is no
  longer one of its view's calls in the panel's list: it joined their
  group ("next-app ×3" over GET /docs and the two GET /openapi.json
  Swagger UI asked for). A group whose calls no trace answered says no
  numbers instead of "…" for good, and "not traced" says what is true of
  a file a traced app serves too (Next.js serves public/ files
  untraced): that host sent no trace for the call.
- The panel's count of a page's requests ("This page · 8 requests", and
  the count beside its name in the panel's header) counts a view's calls
  through a gateway too, in flight, answered and stored. Once they
  answered it said 0, while the pill counted 40 HTTP calls down the
  view's chain.
- Calls of a view alike in name (eight of one GraphQL operation, two of
  them queued by the browser) keep their own times in the panel's list
  as the view's trace comes: each row is matched to its call by the span
  id its traceparent carried where the widget sees it, else by when the
  call started and ended, never by its name and place. Two rows traded
  8.1 s for 4.1 s. A call whose trace comes later than it is waited for
  (a gateway sends its traces in batches) keeps its row until it does:
  it left the list for a moment.
- A request's time is the time the page waited for it, the same on the
  pill, in its card and in the panel's list while it runs, once it
  answers and once its trace is stored: from the call to its answer as
  the browser timed it, never less than its server's own time (its trace
  still says that one). A call the browser queued behind others (six at
  a time to one host) ticked to 11.9 s, then dropped to its server's
  6.0 s. The row over a view's calls to one host ("library-router ×5")
  says their time on the same clock from in flight to stored, never
  less: it went from 5.2 s to 5.1 s as their traces came, the view's
  trace timing the calls a hair apart from the page.
- A view's time in the panel's list stops at its last call's answer also
  once that call's trace is stored: the answer's own end stops it, not
  the stored trace's, which ends after the answer went out. It ran on to
  4.1 s for a moment after a 503 at 4.0 s, then went back to 4.0 s. The
  panel's list asks for a request that ended a moment ago every 0.4 s
  until its trace is stored, so its "…" goes as soon as the pill's does,
  not up to two seconds later. And the pill says "…" for a view's
  numbers as long as its row in the list does, while a call of it still
  waits for its trace, asking for its chain every second until then: it
  said 19 queries, then 24, while the list's row said "…", then 24.
## 0.13.0 (2026-11-03)

### Fixed

- A view's call tree shows the apps it called as soon as their traces
  are stored, about a second after the view, instead of up to 15 s
  later at the page's next refresh. "More on its way" stays until the
  tree has every one of them, also while a called app's own calls are
  still loading.
- A call with no answer yet, in the call tree of a narrow dock, shows
  the hourglass alone when its words don't fit beside the call's name,
  instead of cutting them ("no answer ye"). The words go whole or not
  at all, before the name gives way, as in the panel's list. The
  tooltip still says it.
- A click on the pill opens the panel every time. The pill draws itself
  again as its time ticks or a request's numbers come in, and a redraw
  between the press and the release lost the click.
- The panel's list shows a call cut short when its trace comes, however
  late. It asked for a row's calls again only for 20 s after the row
  ended, so a call answered later than that stayed "no answer yet"
  until the panel was opened again.
- An app's row in the panel's list ("FA text-campaigns" over its
  requests) opens the call tree, at the call where that app's part of
  the chain starts, instead of the tab picked last in another trace
  (often DB). A trace's row still opens on the tab picked last, and now
  says so in its tooltip: "Opens on DB, the tab you used last".
- Every block of code or text copies, with the same button in its
  corner: a request's and a response's body, a query plan, an error,
  an email's text and an LLM call's tool parts, besides SQL, GraphQL
  documents and log messages. A body copies as it was stored, not as
  laid out. A cut one says it copies what was kept.
- A call to a host that sends no traces (a gateway's remote subgraph)
  says "not traced" on its row, in the call tree and the HTTP calls tab,
  and its details say why: "Not traced: reviews.example.test sends no
  traces to Tracepanel". It looked like a call that did nothing, beside
  one whose subgraph showed how it ran. Said only once no trace came in
  the few seconds a call's trace is waited for. The MCP server's
  get_trace lists those hosts too.
- A view an SPA redirects from at once (`/sms-campaigns` sending on to
  `/sms-campaigns/campaigns` as it renders) is no longer a row of its
  own, "VIEW /sms-campaigns 0 µs" with nothing under it. The view it
  sent to says "redirected from /sms-campaigns" in the panel's list,
  its head and the console's trace page. The console's Pages list and
  counts leave it out. A view that called anything, failed, or lasted
  until the next one came later than 100 ms stays, and so does a page's
  load.
- A view's counts say what they cover. Its HTTP calls tab and the
  pill count every call down its chain, so a view that made one call
  read "HTTP calls 8" beside one row under it, as if calls were
  missing. The count's tooltip now says "8 HTTP calls down its chain
  of calls: 1 by this view, 7 by the apps it called", on the pill and
  on the DB, Cache and HTTP calls tabs.
- Apollo Router's answers to a browser's CORS preflights are no longer
  traces of their own ("router", a few hundred µs each, one per call of
  a view): its CORS layer answers them before it reads the request, so
  they say nothing a request did.
- A row in the panel's list whose view went out with a call unanswered
  says "no answer" beside its name, not beside its time. The time
  column widened to "15.0 s no answer" for every row and cut the other
  rows' names short in a narrow dock.

## 0.12.0 (2026-11-02)

### Fixed

- A view's pane while it is open reads its time on a line of its own:
  "1.8 s", then "Its trace is sent once it ends…", not "1.8 sIts trace".
- A call to a GraphQL server is named by its operation ("GraphQL query
  Authors"), as its request is, not by the URL every operation shares
  ("POST 127.0.0.1:8051/graphql"): in the call tree, the HTTP calls tab,
  the calls list, the hover card's findings and the MCP tools. The calls
  group by it.
- The hover card open as a request answers fills in once its trace is
  stored: where its time went and what to fix first, without hovering
  again. It kept the request's head alone, though the pill counted its
  issues.
- An open view whose calls have all answered stops its time at the last
  answer while it waits for its end: 6.0 s, then 6.1 s once it ends, not
  6.8 s then 6.1 s. On the pill, its card, the panel's list and its pane.
- Work in flight shows as it runs. The pill shows the newest request
  still in flight, browser-queued ones too, with a turning ring and its
  time so far, not the last one that finished. An open view runs the
  same way. Its hover card, the panel's list and the panel's pane show
  the same ring and time, and the card draws again while it is open.
- A call that never answered no longer looks slow. A view the browser
  sent after its longest wait says "no answer yet" beside its time, in
  the list, on the pill and in the call tree, its time never red, and
  its call keeps its row while it is still waited for.
- One count everywhere. A request's or a view's numbers are those of
  its whole chain of calls, on the pill as in the list, "…" until they
  are counted, never a 0 that jumps. A route change of an SPA starts a
  new page: the pill no longer counts the last view's requests, and the
  pill, the list and the switcher count the same ones.
- The panel docked at the right follows a new view as the bottom dock
  does. A trace on its way says so at once, not the trace before it,
  and Follow new stays on a view as its requests come and as it ends.
  The switcher names a view as the list does ("VIEW /authors").
- A call tree with calls whose traces haven't arrived says more is on
  its way, and fills in as they arrive.
- The console's API answers with an ETag, a 304 when nothing changed,
  and gzipped when large. A reload of a slow page fetched about 2.9 MB
  of it for the panel, now about 55 KB. The panel loads a trace's chain
  once at a time.
- "Open in Logs" on a trace's Logs tab lists what the tab listed: the
  records of its whole chain of calls (`chain:<id>`, its chip "chain of
  VIEW /campaigns"), with the app, level and logger picked there. A
  browser's view, whose own trace has no records, opened an empty page.
- A stacked bar is one solid bar, its parts flush, its top rounded and
  its base square, in every chart. A chart's tooltip names each part by
  its colour's swatch, top first, in the text's own colour.
- A profile's waits say what was in flight. Your code's hatched wait
  boxes and its rows under the functions are named by the calls the
  function waited on ("waiting · SQL snowflake", "waiting · HTTP GET
  analytics.example.com"), else by the frame that waited ("waiting ·
  sleep"), the same for a Python, a JVM, a Go and a Node profile. A row
  opens its call in the call tree. All frames keeps the frames.
- The MCP server's `get_profile` names waits the same way: its function
  lists and paths say "waiting · SQL postgresql" or "waiting · sleep"
  where they said "sleep (waiting)" or "off the CPU", and a Go or Node
  profile's time off the CPU that no call explains is "waiting (no
  call)". The console and the MCP server share one rule, with its cases
  in `schema/waits.json`.
- A chain's Profile tab names each app's waits as the trace's own tab
  does, its traces merged too: "waiting · HTTP GET
  analytics.example.com", not "waiting". So does the MCP server's
  profile of an app in a chain.
- A running ring never reads "0 µs". A view on its first frame, or one
  whose start is a moment ahead of the browser's clock, reads "…" until
  it has run, then its time from its start, on the pill, in its card and
  in the list.
- A GraphQL request keeps one name from running to done. One its server
  answered with a 503 before the operation ran was "GraphQL query
  Authors" while it ran and "POST /graphql" once it answered. The pill
  and the list keep the operation the request carried, and the agent
  names a trace after the GraphQL operation in its attributes or in the
  body its SDK captured, where its server named it by the request line.
  The widget and the agent share one rule for the body, with its cases
  in `schema/graphql-names.json`.
- PostgreSQL plans nest right. A first-level node no longer sits at
  the root's depth with its details two levels below it: each "->"
  level adds one, and a node's details sit one level below it. MySQL's
  EXPLAIN ANALYZE tree nests by its own indent too.
- A WITH statement is named by what it does: a CTE that deletes is
  "DELETE review (WITH)" in the call tree, the DB tab and the Database
  page, not "WITH review". A WITH that only reads is "SELECT books
  (WITH)". Its op filter is that verb too. A keyword in a string, a
  quoted name or a comment doesn't count.
- EXPLAIN of a query with CTEs (`WITH … SELECT`). The console now shows
  Explain for it wherever it shows one for a SELECT, and every SDK runs
  it. A WITH whose CTE changes data (`WITH gone AS (DELETE … RETURNING
  id) SELECT …`) is not explained: the query's plan says so ("This
  query changes data (DELETE inside WITH): it isn't explained.") instead
  of the buttons. So is a `SELECT … INTO` and a second statement after
  a `;`. A keyword in a string, a quoted name or a comment doesn't
  count.
- A query that locks rows (`FOR UPDATE`, `FOR SHARE`, `LOCK IN SHARE
  MODE`) is explained, not analyzed: EXPLAIN ANALYZE runs it, and its
  locks would wait for other transactions.
- The console offers EXPLAIN ANALYZE by the query's `db.system`, as the
  agent runs it, so a query an SDK records without `db.vendor` has it
  too, MariaDB's among them.

The agent, the console and the SDKs share one rule for this, with its
cases in `schema/explainable.json`.

## 0.11.0 (2026-11-02)

### Fixed

- A Go or a Node.js profile's waiting is under the function of yours
  that waited, as a Python or a JVM profile's is. Their profilers sample
  the CPU only, so the time off it has no stack: it was one "waiting"
  box beside your functions. Now each query's, HTTP call's or cache
  call's time is waiting under the function its call site
  (`code.origin`) names, in the flame graph, the function list and the
  MCP server's profile. Where that function was never sampled, it is
  the nearest sampled function of yours above the call in the trace (a
  traced function, the handler), never a guess by line. With none, and
  for the time no call took, it is one "waiting" box of its own.
- One function is one box and one row in a profile. A Python task
  awaiting the ORM (`await Order.objects.aupdate()`) and awaiting its
  own coroutine listed `refresh_tracking shop/tasks.py:26` twice, with
  a second small box: the SDK names the line a coroutine awaits at,
  and each line was a function of its own. The function list, the
  flame graph and the MCP server's profile now tell functions apart by
  their name and where they are defined.
- A profile whose CPU time is an estimate says so. Go on macOS weighs
  its samples against the process's CPU time (the kernel there hands
  the profiler's signals out unevenly) and sends `estimated_from`, the
  samples taken: the Profile tab shows its time as "≈ 30 ms", "CPU
  time estimated from 12 samples", and the MCP server's profile says
  its times are approximate.
- The call tree's legend splits waiting out of the code's time, as the
  Profile tab does, in every language: a Python task that slept 311 ms
  of 345 said "Your code 341 ms 99%" beside the strip's hatched
  "waiting · 311 ms", and a Node.js task awaiting a 120 ms timer said
  "Your code 136 ms 98%". Waiting is a share of its own, last, hatched
  as the strip draws it. With a profile that says when its samples
  were taken, the strip's hatched stretches add up to it. Without, the
  profile's waiting (a Go or Node.js profile's time off the CPU) less
  the calls' time does. The page's card says the same.
- The Memory view says what its list adds up to apart from the peak. A
  Django task's header said "251 KB peak" over a list of 25 KB in all,
  "framework & runtime 25 KB 99%", with nothing to tell the two apart:
  the peak is the level the memory reached, the list where what was
  held then (or at the end) was allocated. It now says "The list:
  25 KB held at the peak, by where it was allocated. Its shares are of
  these", a Node.js app's "≈" and "(sampled)", as its heap sampler's
  bytes are.

## 0.10.3 (2026-11-01)

### Fixed

- Waiting has one name and one look in every language's profile. In
  Your code, a JVM's parked thread showed as the JDK's
  `VirtualThread.park`, in the flame graph and as a row of the function
  list, a Python task's sleep as asyncio's `sleep`, and a Go or a
  Node.js profile's time off the CPU as "off the CPU", while the bar
  called all of them waiting. Now each is one hatched "waiting" box
  under the function of yours that waited, and one "waiting" row. All
  frames keeps the frame that waited.
- A profile's Memory in Your code lists your functions only, as its
  flame graph has them. A Django task whose flame graph was one
  "framework & runtime" box still listed redis's
  `CaseInsensitiveDict.__setitem__` and pydantic's
  `BaseModel.__init__` under Allocated in. Now a library's bytes count
  to the function of yours that called it, and the sites with none of
  your code are one "framework & runtime" row. A frame that waits
  allocates as any other: its bytes are its caller's, not waiting's.
  All frames lists every site as before.
- The function list under a profile's flame graph shows "framework &
  runtime" and "waiting" apart from the functions: muted, without a
  file, after a rule at the bottom, in every language and in Memory.
  They were rows among the functions, often the first, as if they were
  functions.
- The pill and its hover card say a request's time as the panel's list
  does. A 0.45 ms request read "0 ms" on the pill and in the card while
  the list said 0.5 ms, and the card's "Most time" said 4.6 ms where
  the panel said 5 ms. All of them now share one formatter.

## 0.10.2 (2026-11-01)

### Fixed

- A profile's Your code shows your code only. Its bar named the
  packages the time ran in, so a Next.js route read as
  @opentelemetry/sdk-trace 34%, next and node:internal, and its flame
  graph started at OpenTelemetry's onStart. Now the bar has your code,
  one "framework & runtime" for the samples that ran none of it, and
  waiting. The flame graph has your functions only, a library call's
  time counted to the function of yours that made it. Time in
  OpenTelemetry's or Tracepanel's own code (a span started, an
  attribute set) is the framework & runtime's even under your code.
  All frames keeps every frame and the packages. The MCP server's
  `get_profile` reads a profile the same way.
- A JVM profile's Your code no longer has Hibernate 6's lazy proxies
  (`Brand$HibernateProxy.getName`) or the JDK's interface proxies, and
  a thread parked (on a database's socket, a lock, a sleep) is waiting,
  as in a Python profile. A Spring request's bar read java 77%: its
  virtual threads parked on Postgres. The agent reads every Java SDK's
  profiles so, earlier ones too.
- The Profile tab's Your code or All frames is one choice for Time and
  Memory. Memory opened on All frames when its sites were mostly a
  library's, though Time showed Your code. The first choice is now the
  time profile's.
- A profile's memory no longer counts Tracepanel's or OpenTelemetry's
  own allocations as the app's: a Django task's Memory view had
  `tracepanel` 15% and the profiler's `count` as a site. The agent
  leaves such sites out of every SDK's profiles, earlier ones too.
- A Go or a Node.js profile says it is CPU time: "30 ms on the CPU of
  the trace's 99 ms", its samples "of CPU time". Their profilers sample
  the CPU only, so "30 samples, one every 1 ms" of a 99 ms request
  read as the request's time. The rest of the trace's time is waiting,
  off the CPU (the database, the network, a lock), one hatched share
  and box, as a Python or a JVM profile has its waits. `get_profile`
  says the same.

## 0.10.1 (2026-11-01)

### Changed

- Back returns to exactly where you were. In the panel, a linked trace
  (a task, the trace a call reached) opened from a call tree came back
  on another tab, often Issues. Now Back and Esc return to the same
  tab, the row selected, the rows folded, the Logs chip and the part
  of the time picked, the Profile tab's choices and the scroll, one
  step at a time down a chain of linked traces. The Back button names
  where it goes, such as "Call tree · GET /shelf".
- A linked trace opened from a row of the call tree opens on its call
  tree, its root row selected. A flame or a code row opens its Profile
  at the stretch the row stands for, and a code row of a call's trace
  says in its tooltip that it opens that trace.
- A trace opened fresh opens on one rule in the panel and the console:
  the tab its link names, else Error when it failed, else the tab last
  picked in a trace's tab bar, else the call tree. Profile and App are
  never carried over, so picking a job in the panel's list after a
  profile no longer shows its empty Profile. The console's lists of
  HTTP requests and tasks opened on Request before.
- In the console, the trace page's address holds its row and its
  Profile choices as well as its tab, so a reload or a shared link
  opens the same view. A trace opened from another one goes back to
  that trace, not the list before it: the crumbs show the way it came,
  and Esc goes where the browser's Back goes.
- A request opened from an issue's list opens on its Issues or Error
  tab. The latest call of a query or an AWS operation opens on its row
  in the call tree.
- Each row of the panel's list and the console's trace lists has one
  accessible name: its method and whole path, its status, its time
  and its findings, such as "GET /api/openapi.json, 200, 12 ms".

### Fixed

- A task a request enqueued a moment ago shows its run in the call tree
  as the run arrives, in the panel and on the console's page. Its row
  said "waiting for a worker…" until the page's next refresh, up to
  15 s, while the panel's list already had the run. The trace's links
  are asked again every second while such a task, enqueued in the last
  minute, waits.
- A code row in the call tree is named by the function of yours that
  ran most and the function of yours that called it there, as the flame
  graph draws it: `editDistance in (*App).similar`. Before, it named the
  two functions that ran most, `editDistance · (*App).card`, which read
  as a function and its caller and changed from one run to the next
  with the few samples of the second.
- The panel lists a server-rendered page's own request under the view
  the browser recording made of its load, as one load: `VIEW /docs`
  with `GET /docs` and the page's calls under it. Before, a Next.js
  page with `<Tracepanel />` showed the two side by side, as if the
  page had loaded twice.
- A profile's Your code is the app's own frames only, in the console
  and in MCP's `get_profile`. A sample with none of them, such as a
  Node worker in the runtime's timers and OpenTelemetry's exporter or a
  JVM thread parked in the JDK, is the library code it was running, its
  innermost frame alone. Before, it showed whole, every framework and
  runtime frame on the way there, and filled a JavaScript or Java
  task's profile with them.
- A profile's packages are named as their ecosystems name them:
  `org.springframework` and `com.acme`, not `org` and `com`. A scoped
  npm package by its scope and name, such as
  `@opentelemetry/sdk-trace-base`, and a Go module by its path, such as
  `github.com/acme/kit`.
- Nothing in the widget moves while it is out of sight: the closed
  panel's hourglass of a trace on its way stops until the panel opens
  again, and the pill's card shimmers only while it shows and loads.
  The pill itself moves only for its short pulse when a new request
  takes it.
- A long value is read whole in every code block: a dump's value, a
  query, a GraphQL document, a request's or response's body and a query
  plan wrap their long lines inside their box, each line's indentation
  kept. Before, a dump's details cut a long line off on the right in the
  docked panel, such as a `datetime.datetime(...)` in a dict.
- The Windows wheels and npm packages carry LICENSE, NOTICE and
  THIRD-PARTY-NOTICES with LF line endings, as every other platform's
  do. Their CRLF copies kept the agent's releases since 0.5.0 off Maven
  Central.

## 0.10.0 (2026-10-31)

### Added

- A Rust app that exports its `tracing` spans over OTLP, through
  tracing-opentelemetry, shows as other OpenTelemetry services do.
  tower-http's `TraceLayer` request span is a request served, named by
  its method and path, such as `GET /books`, with the status code from
  its `finished processing request` event. Before, it was a command
  named `request`.
- The queries sqlx logs (its `sqlx::query` events) are `sql` spans
  under the span they ran in, with their statement, rows and time. They
  are listed and analyzed as any query: N+1, slow and large results.
  Their call site is the nearest span the app's own code made, such as
  a handler under `#[tracing::instrument]`, never sqlx's own code. A
  span a dependency made, such as reqwest-tracing's call, takes the same
  call site. sqlx doesn't say which database it is: the app's
  `db.system.name` resource attribute names it, else it shows as `sql`.
- The other events of OpenTelemetry spans are the trace's log records,
  in any language. The level comes from `level`, the logger from
  `target` (the Rust module that logged it) or else the span's scope,
  and the other attributes are kept as `extra.*`. An event `tracing`
  logged with no message reads as its fields, such as `id=2 status=200`.
  tower-http's own events of a request's start and end aren't kept.
- Dumps: what a developer prints to look at, such as python-devtools'
  `debug()`, arrives as a log record with `log.kind` `dump`, its
  arguments in `dump.args` and its call site in `code.origin`. The
  call tree always shows a dump, with the Logs chip off too, as a DUMP
  row with its call site and its first argument, `expr = value`. Its
  details lay out each argument with its type and length, its value as
  printed and coloured as Python. The Logs page lists dumps with the
  same look, and its Kind menu finds them: `has:dump`, or
  `has!=dump` for the records logged. The MCP server's `get_trace`
  shows a trace's dumps with their values, and `search_logs` lists
  them so.
- The trace schema documents `log.kind` and `dump.args`, a list of
  objects (`expr`, `repr`, `type`, `len`). Every other attribute is
  still a scalar or a list of scalars.
- A dump may say the language its values are printed in, `dump.lang`:
  `python`, `javascript` (TypeScript too), `go`, `java`, `kotlin`,
  `rust` or another name. Its
  values are coloured in it, else in its dumper's language, else in its
  call site's file's. The colouring reads each SDK's printed values:
  Node's `util.inspect` (`Order { id: 7, items: [Array] }`,
  `Map(2) {…}`), Go's (`main.Order{ID: 7}`, `[]int{1, 2}`,
  `map[string]int{…}`, `&{…}`, `nil`) and Java's and Kotlin's
  `toString` (`Order(id=7)`, `Order[id=7]`, `{a=1}`, `null`) and
  Rust's `Debug` (`Order { id: 7 }`, `Some(3)`, `None`, `Ok(…)`). A key
  in a value stays a key, not a keyword, such as `type: 'book'`.
- The source around an error's frame and a dump's call site in Rust
  (`.rs`) are coloured as Rust: keywords, strings, characters,
  comments, attributes, macros, numbers and calls.
- The traces of other GraphQL gateways read as Apollo Router's do:
  WunderGraph Cosmo Router, Hive Gateway (and GraphQL Mesh, through The
  Guild's OpenTelemetry plugin), Hive Router and Grafbase Gateway. The
  gateway's request stays, named after its operation, such as `GraphQL
  query Books`, with its requests to subgraphs as calls that link the
  subgraphs' traces. Its own stages (parse, normalize, validate, plan,
  execute, its fetch around each request) are left out, their time
  still in the request. Parsing and planning stay when they take 5 ms
  or more. Grafbase Gateway's request to a subgraph, which it records
  as an internal span, is a call too. Its calls link the subgraphs'
  traces once its `trace_context` propagation is on, off by default.
  Hive Gateway's start and its schema loaded are no traces. Hive
  Gateway is told by its span names and attributes too, so its stages
  fold under a tracer the app named otherwise.
- An N+1 a Go app's code ran through GORM (the Go SDK's `db.client`
  `gorm`) names GORM's fix: `Joins()` or `Preload()` the association
  for a related row looked up by its id, `Preload()` it for related
  rows, and one grouped query for an aggregate run per row (a `Count`
  in a loop). Through pgx or database/sql alone it keeps the generic
  hint: a join, or one batched query.
- A profiled trace may say why it was profiled: `profile.reason` on its
  root span, `setting`, `header`, `cookie`, `parent` or `code` (another
  word is kept as sent). Its Profile tab says it under the time and the
  memory, such as "Profiled: by the panel's cookie", and the MCP
  server's `get_trace` says it after what was profiled. The trace
  schema documents it.

### Changed

- Every app has a mark of its own: its framework's, else its language's,
  in the Services table and map, an app's page, the app switcher, the
  app chips and the panel's pill alike. A runtime's mark is a monogram
  Tracepanel draws (Dj for Django, FA for FastAPI, SB for Spring Boot,
  Go for Go) in the theme's icon colour, and the Kotlin icon in its own
  colours, the one logo whose owner's policy lets a tool show it to name
  the language. The Go, Node.js and Rails logos are monograms now: their
  policies ask for permission or a link. A page in the browser shows a
  globe. Each mark is named for screen readers and in its tooltip. Go
  apps built with Gin, Echo or gRPC and Python apps on Starlette show
  their framework. ui/packages/ui/src/icons/BRANDS.md lists each brand,
  its policy and the condition followed.

### Fixed

- A call's repeats folded into one row (×N), in the call tree and in a
  trace's HTTP and cache calls tabs, say how they went, as each call's
  own row does: `2 failed` in red for the ones that failed (a 5xx or no
  answer), `3 × 404` in amber for the ones answered 4xx (`4xx` when the
  codes differ). The row's edge is the worst of them. Before, the row
  looked fine until it was opened.
- A call the page's trace went out before it ended (a route change)
  runs on the time strip's lane to where it was cut, the trace's end,
  fading out there, as its bar in the call tree now does too. Before,
  it was a mark of no width at its start, and its bar in the call tree
  a sliver. A call answered 4xx is amber on the lane, as its row is.
- A group opened from a list with Slower than on keeps it: the page of
  an endpoint, a task, a WebSocket consumer or a job is of its slow
  calls, says how many of all it has ("12 of 340 requests over 500
  ms", as the list's row did) and has a link to all of them. Its period,
  its chart's drag and its View all calls keep it too. Before, the page
  showed every call. `call_duration>` goes along with its `call:`. A
  GraphQL operation's page can't keep it and says so.
- An app's mark is the same wherever it shows, the Services page and
  map, its page, the app switcher, a chain's app chips: its framework's
  (Django), from whichever of its roles says it, never its busiest
  role's. A Django app whose worker ran more than its web showed
  Python's mark until its requests caught up.
- A database driver's HTTP request that reached a service which records
  traces too still links the two traces, though it left the call tree.
  The connection or query it served keeps the W3C span ids its requests
  carried the trace on with (`db.http_w3c_span_ids`), so the called
  service's trace is called by the caller's trace through that span,
  and the caller lists it among its calls. The services page counts
  each called trace once, through the database's server.
- Only a CORS preflight is left out of what arrives over OTLP, not
  every `OPTIONS` request. An `OPTIONS` that asks for another method
  (its `Access-Control-Request-Method` header, when the instrumentation
  recorded it) is one. Without the header, only an `OPTIONS` with no
  spans under it, no error and a 2xx status (or none) is taken for one.
  An `OPTIONS` handler that did work, failed or answered otherwise is a
  trace as any other request.

## 0.9.5 (2026-10-31)

### Added

- Every page of the console has an App filter when its rows come from
  more than one app: the HTTP, GraphQL, Tasks, WebSocket, Jobs, RPC and
  Pages pages, every system's page (Database, Redis, Kafka, HTTP
  calls…), AWS, Emails, Logs, Errors, Issues, Services and the traces.
  It searches `service:`, as the sidebar's app does, and lists the apps
  with rows on that page only. With the sidebar on one app it is not
  shown. `/api/values` answers `apps`, the apps of each page.
- A Slower than filter on every page with times: the traces, the HTTP,
  GraphQL, Tasks, WebSocket, Jobs, RPC and Pages pages, and every
  system's page (Database, HTTP calls, MongoDB, Kafka, LLM, Storage…).
  Its first pick is where the agent calls that page's rows slow: a
  query from the app's `slow_sql_ms` (2 s on a warehouse), an HTTP call
  from `slow_http_ms`, a request from 500 ms. Then 1 s, 5 s, or a time
  of one's own. It searches `duration>500ms`. It replaces the traces'
  Duration menu.
- A row grouped by something keeps only its slow ones with Slower than
  on, its numbers theirs, and says how many of how many: "12 of 340
  calls over 500 ms", "3 of 20 runs over 1 s". Rows with none are gone.
  On a system's page an opened row's requests are those where that call
  was that slow (`call:<id> call_duration>500ms`, a new trace filter).
  `duration` is a filter of `/api/calls` and the HTTP, GraphQL, Tasks,
  WebSocket, Jobs, RPC and Pages lists, whose rows answer how many they
  have without it (`all_calls`, `all_runs`, `all_connections`,
  `all_count`). `/api/values` answers `slow`, each page's slow time,
  from the limits the apps' SDKs send.

### Changed

- The Logs page's Level menu lists each level once. Its "WARNING and
  above" and "ERROR and above" rows are gone: a level's row offers "and
  above" on hover, and the chip says "WARNING and above" whenever the
  levels checked are a level and every one above it, however they were
  checked. The search keeps `level>=warning`, so links from before
  filter the same.

## 0.9.4 (2026-10-30)

### Fixed

- The call tree shows the warnings and worse of the calls' traces
  opened under the calls, their info and debug records counted on their
  row until the Logs chip shows them, as it does for the trace itself.
  They showed every record. A call's trace's own records count on its
  call's row.
- A browser's view is a view wherever it shows: its call tree's first
  row and its first tab say view (or click, or bg, as its row in the
  list does), not page.

### Changed

- In the panel's list, a row's chain of apps folds under it and opens
  again, as an app's row does. It starts open.
- A query on an analytical warehouse (Snowflake, BigQuery, Databricks,
  Redshift, ClickHouse) is slow from 2 s, not 100 ms, and a transaction
  there long from 10 s, not 500 ms. A warehouse answers in seconds by
  design, so every query was a "Slow query" and every transaction a
  "Long transaction". The app's own limits still apply when they are
  higher. A slow warehouse query's hint says what helps there: cache the
  result, pre-aggregate it, run it off the request, or check the
  warehouse's size and queue. It no longer says to add an index.
- An SDK can set the slow query and long transaction limits for one
  database in its hello (`slow_sql_ms_by_db`, `long_transaction_ms_by_db`,
  by `db.system`). They win over the app's limits and the warehouse
  defaults. Older SDKs send none, and older agents ignore them.

## 0.9.3 (2026-10-30)

### Fixed

- The panel's list folds an app's traces into a run (×3) only when they
  are the same operation: a gateway's GraphQL operations all go to
  `POST /graphql`, so different ones were grouped under the first's
  name. A run's traces are named as the same rows outside a run: their
  badge and operation, or their method and path, not the path alone.
- The panel's list counts as the pill and the tabs do. A view's row
  says the queries and issues of its whole chain, as the pill and its
  tabs, where it said nothing. An app's row, a run's, and a trace that
  called other apps say what they and everything under them did, so a
  row no longer says 0 queries over one that says 3. Issues count once
  however many traces have them, as the Issues tab counts them.

## 0.9.2 (2026-10-30)

### Fixed

- The panel's list shows the apps a browser's view called under it, as
  it does for a request. A call through a gateway (Apollo Router, over
  OTLP) answers the page with no trace id for the widget, so a view
  whose calls all went through one had nothing under it.
- The page's pill says what a view's calls did once it ends: its
  queries, its HTTP calls and its issues down the chain, as the panel's
  tabs count them. It said the view's name and time only.
- A call says what it was answered, in the call tree and the HTTP calls
  tab alike, whatever sent it: its status code, or failed when no
  answer came. Answered 5xx or not at all it is an error, red. Answered
  4xx it is a warning, amber, not an error. The agent no longer maps an
  OpenTelemetry HTTP call answered 4xx as an error, though its span's
  status and `error.type` say one. A call whose trace another app served
  shows that trace's status when it has none of its own.
- A call the browser hadn't ended when it sent the page's trace (on a
  route change, or after its longest wait) takes the time of the trace
  served for it, not 0 µs. Its time says so on hover. A browser's call
  that got no answer (status 0 from an older SDK) shows as failed.
- The panel's Profile button shows while the `tracepanel_profile`
  cookie is set, even when no app connected to this agent profiles on
  request, so it can always be turned off. The cookie is the host's,
  not the port's: one set in another console on the same host makes the
  page ask the apps it calls for a profile, and a gateway that passes
  headers on asks theirs. The button shows the mode the cookie asks
  for, memory included, where it was shown as time.

## 0.9.1 (2026-10-30)

### Fixed

- The panel waiting for a trace on its way (the view of a page still
  open, which the browser sends once it ends) no longer fills the
  browser's console with errors. The agent answers a trace not stored
  yet with 204 when asked so (`?missing=no-content`), not 404.
- A trace that came over OTLP has its own span, the request (or the
  task, the command) the others hang under, as an SDK's trace has. Its
  spans had no parent instead, so a trace like Apollo Router's opened
  empty under the call that reached it, and a trace with several such
  spans showed each as its root.

## 0.9.0 (2026-10-30)

### Added

- The call tree's untraced code says, on hover, how to see what ran
  there: profile the request with the panel's flame. Only where the app
  that recorded it profiles a request when asked, and the trace has no
  profile yet.
- `TRACEPANEL_OTLP` sets where the agent takes OTLP (`HOST:PORT` or
  `off`) when `--otlp` doesn't. The SDKs start the agent in the app's
  environment, so each project can have a port of its own. Only one
  agent on a machine gets `127.0.0.1:4318`, and before this the
  others ran without OTLP and nothing said so.
- The agent writes the address it serves OTLP on to
  `.tracepanel/otlp.addr`, and the console shows it at the foot of the
  sidebar. When the port is taken, the console and the agent's log name
  the project whose agent holds it and the setting to use instead:
  `TRACEPANEL_OTLP=127.0.0.1:4319` with a free port. `api/capabilities`
  has it as `otlp`.
- An agent says whose it is on its OTLP port (`GET /tracepanel`), so
  the project that holds a taken port is named even when its agent
  serves no console. An agent from before this shows as an older
  Tracepanel agent. An agent whose port was taken tries it again every
  10 seconds and takes it over once its holder has gone. The console's
  notice then turns into the address.
- Apollo Router over OTLP: its request to a subgraph is an HTTP call
  (`POST`, the subgraph's URL), and the subgraph's trace links to it,
  though the Router's span names only its URL. The Router's own stages
  (`supergraph`, `execution`, `fetch`, `subgraph`, `format_response`…)
  are left out of the tree, their time in the request. Parsing and
  planning a query show when they take 5 ms or more. Its trace is
  named after its operation, `GraphQL query Books`, not `POST /`.
- An OTLP client span that names only its URL (`url.full`,
  `http.url`) carries the trace on: the service it called links its
  trace to it. A client span around another to the same URL is one
  call, the inner span kept.
- Over OTLP, a browser's CORS preflight (an `OPTIONS` request the
  server answers before the request it asks about) and Apollo Router's
  own work outside a request (its `starting`, a schema reloaded) are no
  traces, as the SDKs leave the preflight out.
- A span an OpenTelemetry instrumentation made ends its details with
  "As received over OTLP", collapsed: why it became what it is (an
  HTTP call, a query, a step that is no call), whether it links the
  trace of the service it called, and its name, kind, scope and
  attributes as they came. It tells why a span did or didn't become a
  call. The console and the panel show it.

### Changed

- A database driver's own HTTP requests leave the call tree: the
  requests Snowflake's connector makes to log in, run a query and fetch
  its results (and BigQuery's, Databricks', Elasticsearch's, DynamoDB's
  clients, under any SDK or OpenTelemetry) are its transport, not the
  app's calls. Their time stays in the connection or the query, which
  counts them (`db.http_calls`). An HTTP call the app makes while a
  query runs stays.
- What is on its way shows it: the hourglass of a trace on its way (the
  console's page, the panel's) and of a call waiting for its trace in the
  panel's list turns over and over until it arrives. With reduced motion
  asked for, it stays still.

### Fixed

- A trace whose spans' parents loop (a span its own ancestor, from a
  broken instrumentation) no longer keeps the agent busy forever: the
  search for the transaction a span ran in stops at the trace's size.
- A query's comments (an ORM's or sqlcommenter's tags, a traceparent,
  a note) no longer name it or set it apart from its repeats: it is
  named by what it does (`SELECT orders`, not its comment), and the same
  query with a different traceparent in its comment is one row, its
  N+1 and duplicates found. Its statement keeps them, and a SELECT
  after a comment gets its EXPLAIN. A line comment (`-- a note`) is
  closed when the statement is put on one line, so the line it ended
  still reads as SQL.
- The panel's list no longer leaves a request without its apps' rows
  when another request comes while that request's chain is loading (a
  busy agent, a page that makes its calls at once): the chain is asked
  again, not dropped.

## 0.8.0 (2026-10-29)

### Added

- The MCP tool `get_profile` reads the profiles of every trace down the
  trace's chain of calls after its own. Each app's profile is apart, its
  traces added up as one, never one profile across apps. A trace that
  wasn't profiled itself gets its chain's. `chain: false` keeps to the
  trace's own profile. `get_trace` says which traces down its chain were
  profiled. `compare_traces` says when the traces' chains have profiles
  of their own that it doesn't compare.

### Fixed

- With reduced motion asked for, a drag edge's line (the panel's, the
  list's, the sidebar's, a details pane's) shows at once under the
  pointer instead of fading in. A toggle flips without sliding.
- A long log list no longer loses an arrow key pressed before it has
  drawn the rows the scroll brought into view: the lines around the
  focused one stay drawn, so a held key moves a row a press.
- A chain's Profile tab has the memory its traces measured: Time or
  Memory, as a trace's own tab has it, where one of them measured it.
  Memory shows each app's peak, what it kept and where it allocated most,
  then its sites by package, as a flame of bytes and as a list. An app's
  several traces add up as one, their peak the largest of one of them.
- A snapshot holds the trace's whole chain of calls, as the console shows
  it: the traces its calls' traces called in turn, down to the chain's
  limits (6 levels, 60 traces), other projects' traces included. Its tabs
  add up the same traces as the console's, and its call tree opens them.

## 0.7.0 (2026-10-29)

### Added

- The panel's list has, under a request that called other apps, a row
  per app it called (its chip, `×37`, their queries and findings), open
  until folded (its arrow, or ← on the keyboard): each of the app's
  traces in the order it started on the request's clock, a row of its
  own: its method and path (`/authors/7`), the route in its tooltip.
  Each opens in turn to what it called. Three or more of one route in a
  row are a run (`GET /authors/{author_id} ×36`, their time on the
  clock), open while the app has up to 50 traces and folded beyond. A
  list longer than 50 rows shows the first 50 and `Show all`. A trace's
  row opens it beside the list. The app's row opens the request with its
  tabs under that app (`Under library-api`). The rows stay folded or
  open as the user left them while the browser tab does, and Follow new
  keeps to the list's own requests. Each level sits a step deeper than
  the row it is under, with the tree's corner. A call whose trace hasn't
  reached the agent yet is a dimmed row with its method, path and an
  hourglass, where that trace's row will be, until the trace arrives or
  5 s after the call ended (a service without tracepanel sends none). A
  row whose calls take long to load has a placeholder row meanwhile.
- A new span kind, `sql.connect`: the time a driver took to open a
  connection to the database (logging in to Snowflake, PostgreSQL's or
  MySQL's handshake). It counts as the database's time in the breakdown and
  shows with the SQL filter, so a request that opens a connection no longer
  shows that time as its code's.
- A database driver's HTTP requests (Snowflake's login, each query's
  request) are its statement's or its connection's: the database's time in
  the breakdown, and no N+1 or duplicate HTTP calls of their own, as an LLM
  call's requests are the model's.
- In a GraphQL request, an N+1's hint names the field whose resolver
  repeats it, such as `Book.author`, when the SDK records resolvers as
  steps, and suggests a DataLoader for repeated HTTP calls and datastore,
  Redis, cache and RPC commands too, not only for SQL. Repeated calls to
  another service from a backend for frontend are the field's N+1 then.
  The DataLoader named for GraphQL Yoga and Apollo Server (the JS SDK) is
  the `dataloader` package.
- The call tree opens a chain of calls across apps a level at a time: a
  browser view's call to its BFF, the BFF's calls to each service, their
  SQL. A service's trace opens by itself when it is one of a few calls, and
  is a click away in a fan-out. An N+1 of calls to another service groups
  as one row (×N), each call with its service's trace under it. The related
  API brings up to 50 call traces whole (was 20).
- A chain's profiles in the call tree: a call's trace from another app
  that has a profile (the panel's Profile toggle asked for it, and the
  browser and each SDK passed the ask on with `X-Tracepanel-Profile`) shows
  the flame a code row has, and a click on it, or "Open its profile" in its
  details, opens that trace at its Profile tab (in the panel in place, with
  the way back). The code rows inside it, its request's own code too, name
  what ran from that trace's profile, on the call's clock.
- A trace's Logs tab lists the records of its whole chain of calls: its
  own and those of every trace down its calls (up to six levels and 60
  traces), in time order on its clock, each with its app. A chip per app
  narrows the list. Selecting a row in the call tree (a span, a group such
  as `Book.author ×36`, a service's trace) says how many records are under
  it: those logged in it, in the spans under it and in the services' traces
  its calls reached. A click opens the Logs tab on them, its chip ("Under
  Book.author ×36") lets go back to the whole chain, and its menu narrows
  to the span's own records. Over the list: counts by level and logger, how
  the records lie over the time, and the first error, each a filter. A
  record in no span (a browser's console) counts by its time.
- `GET /api/traces/{id}/chain`: a trace and every trace down its chain of
  calls, on its clock. `GET /api/traces/{id}/logs?scope=&span=&only=`: the
  records of the chain, of the trace alone, or under some of its spans,
  with what they add up to.
- A trace's DB, HTTP calls and Issues tabs list its whole chain of calls
  too, each query and call with its app, the tabs' counts the chain's. A
  service's query that each of a BFF's calls runs groups as one statement
  (`SELECT author` ×36 in 36 traces). Over each list: how many, their time
  and their time on the clock (overlapping calls once), the slowest, a chip
  per app, database, host and table, and the N+1 and repeats among them,
  each a filter. A call tree row's details, under their title, have a
  chip for each kind of thing inside the row ("Inside this span": `1
  issue`, `5 queries`, `3 HTTP calls`, `2 logs`, `Profile`), with its
  tab's icon, in the tabs' order, the issues in their amber. Each opens
  its tab on the row with the same chip as the Logs tab's. A row with
  nothing under it has none. EXPLAIN works on another app's query of the
  chain too.
- A trace's Profile tab over its chain of calls: each profiled app's own
  profile, never one flame across apps (an app's several traces merged, the
  service's 36 calls as one), one under another in the order the apps ran,
  with a chip per app to show one alone. Over them, what each app's adds up
  to: its time, of it waiting, the function that ran most. A row's
  "Inside this span" chips count its profiles: a span's opens its own
  trace's profile at the span's time (where the samples are timed) and the
  profiles of the traces its calls reached, per app.
- An N+1 across apps: when each of one span's calls to another app (a
  resolver's 36 `GET /authors/{id}`) runs the same query in that app, the
  chain has one issue on the caller's calls, naming the field and the query,
  with a DataLoader for its hint. It is found when the chain is read: the
  traces of one request arrive apart. The Issues tab over a chain lists each
  issue once with its apps and how many traces have it, the worst first,
  and leads to its row in the call tree.
- `GET /api/traces/{id}/calls?system=&scope=&span=&only=` and
  `GET /api/traces/{id}/issues?scope=&span=&only=`: a scope's calls of one
  system with what they add up to, and its issues. `chain` has the chain's
  N+1 across apps. MCP: `list_calls` takes `trace` (with `system`, `span`,
  `only`, `chain`), and `get_trace` names an N+1 across apps with its hint.
- MCP: `search_logs` takes `trace` (with `span`, `only`, `chain`) for a
  trace's records and its chain's, added up by level and app. `get_trace`
  says the traces down its calls and their warnings and errors.

### Changed

- The trace's DB, HTTP calls, Issues, Logs and Profile tabs open on one
  header, in the console and the panel: the apps first (`All apps`, then
  each app's chip with its mark and how many), then one line of what the
  list adds up to (`37 HTTP calls · 2 unique · 116 ms on the clock ·
  slowest 84 ms`, the sum on hover), then the chips that narrow it. An
  N+1 there is its badge and its title in the UI's font, whole on hover.
  The Profile tab's apps are a table: profiled, waiting, the function
  most time went in. The line the lists had of their own is gone, and so
  is the app's chip in the middle of a sentence.
- The service map's boxes say what each is: an icon, its name, and what
  runs it or where. They carry no trace or call counts and no summed time.
  A box with failures or issues says so in a small badge (`16 failed`,
  ⚠ 2), and a line with failures has one on its middle. The numbers show
  on hover: an app role's traces, p50, p95, error rate and issues, a
  server's calls, average per call and error rate, and the same for the
  calls a line stands for. The services API gives each app role its
  `p50`, `p95` and `issues`, and each call between apps its `p50` and
  `p95`. The Mermaid copy has no counts on its arrows.
- The service map is a canvas: drag it or scroll with two fingers to move
  around, pinch or ctrl+wheel to zoom at the pointer, the arrow keys to
  pan, + and − to zoom, and a Fit button (or 0) for the whole map. A
  short press on a box still opens it. It is at least 440 pixels tall
  (less in a short window), as tall as the map up to the window, on a
  dot grid that moves and scales with it, and shows in narrow windows too.
- The service map's lines and arrowheads stand out in both themes (at
  least 3:1 on the canvas), each arrowhead in its line's colour, over a
  quieter, sparser dot grid that a line's halo keeps from breaking it
  up. A map that fits opens at 100% in the middle of the canvas, never
  shrunk into empty space. A bigger one opens fitted, at half size at
  least. Fit does the same and forgets a zoom the user chose, which the
  map otherwise keeps. The layers sit closer, so a row of apps needs
  less width.
- The Services page reads each trace's issues from one index: the store
  gets it when it opens, with no new store format.
- A list's paths are cut in the middle, not at the end: the last
  segment stays whole (`/api/cat…/trail-runner-gtx`), and the whole path
  is in the tooltip. In the panel's narrow list the numbers make room
  first: a 2xx status is left out (any other shows), the queries show as
  a number without the icon, and the rows under a request are indented
  less. The traces of a run (`GET /authors/{author_id} ×36`) don't repeat
  the method. Each shows its path with the shared part quiet and the
  part that differs bright (`/authors` `/7`).
- A trace's tabs and lists say the time of their calls on the clock, calls
  that ran side by side counted once, as a group of the call tree says
  it: the DB and HTTP calls tabs, the lists' headers (`36 queries · 1
  unique · 312 ms`) and the trace's head. What the calls add up to is in
  the tooltip (`1.1 s total`). A chain's 36 parallel calls to a service
  no longer read as 19 s in a 1.8 s request.
- In the call tree, an HTTP or RPC call and the trace another app served
  for it are one row: the call's method and path, the app that served it
  (and its trace's name where it says more, such as `GraphQL query
  Books`), what that trace found (N+1, its queries) and its flame. The
  bar is the call's time with the server's part inside it, the rest the
  network's, and the time's tooltip says both. Opened, the row shows the
  served trace's own rows (its handler, its SQL) right under it, and its
  details have the call, then what served it. A call no trace served (an
  external API) is a row as before.
- The console and the panel are about 5% smaller (type, spacing, rows,
  icons), the pill on the page with them.
- Resize edges (the panel's, the request list's, the details pane's, the
  sidebar's) stay a 1px neutral line while hovered or dragged, a step
  stronger than the border, instead of a thick violet one. The area to
  grab is wider.
- An app is named by one chip everywhere: a round chip with its mark and
  its name in the UI's font, the same as the app filters over a trace's
  tabs (which are that chip as a button). The call tree, the lists, the
  Profile tab's table and headings, the Logs tab's and the Logs page's
  App column and an issue's apps had a square monospace badge. In dense
  rows the chip is smaller, never another look.
- The panel's list gives a method or a kind (`GET`, `GQL`, `VIEW`) a slot
  that fits five letters, not seven: the name or path follows a small
  gap after it, lined up at each depth, and keeps the room. The rows
  under a request line up their names too at the default width.
- The panel's Console button is the solid primary violet in both themes,
  as tall as the icons beside it: its white text was on a light lavender
  in the dark theme and read as blurred. Primary buttons darken on hover
  instead of fading, so their text keeps its contrast.

### Fixed

- EXPLAIN of a query with named parameters (`%(age)s`, `:name`) sends
  the app their names as the span recorded them, as `param_names`. The
  app passes each value back under its name, where before it guessed the
  names from the statement's placeholders.
- EXPLAIN of a Python app's query in the agent's console reads as in
  that app's own console. The agent shows the plan the app sends: SQL
  Server's SHOWPLAN as a tree with its estimates, and SQLite's temporary
  B-trees flagged. Before, it rebuilt the plan from the database's rows,
  which made SQL Server's one flat line per row.
- The agent asks only the app that recorded a query to EXPLAIN it. When
  that app couldn't take the request down its connection (a Python app
  runs EXPLAIN at its own console), the agent asked whichever one app
  could, such as a Node BFF, which answered that it had no such
  database. Now the answer says where the plan is (`library-api runs
  EXPLAIN only from its own console`), or that no app of that service is
  connected.
- A linked trace's SELECT has its query plan in the call tree, as in the
  DB tab: opening another app's query there showed no Explain. Explain
  now shows where the app that recorded the query runs EXPLAIN, and each
  trace of a chain asks about its own app. Before, it showed where the
  console's app ran EXPLAIN, so it could be missing for a service that
  runs it, or offered for one that can't. Every console offers it for
  each trace whose app runs it, as `GET /api/capabilities?service=` says,
  whichever app serves that console: a Python or Java app's console sends
  EXPLAIN of another app's trace to the agent.
- The DB and HTTP calls tabs' Time column says a row's time on the
  clock, as the header over it does: `GET /authors/{id} ×36` that ran
  side by side reads 490 ms, not 12.7 s under a header of 673 ms. What
  the calls add up to is in its tooltip (`12.7 s total, 36 calls`), and
  the rows go by the time shown. Share is that time's share of the
  header's time on the clock. Rows that ran side by side each count
  theirs, so the shares can add up to more than 100%.
- The line between the call tree and its details runs the whole height
  of the tree and drags anywhere along it: it could be grabbed only as
  far down as the details reached, and on the console's trace page it
  stopped short of the view's bottom by the page's padding. The arrow
  keys move it when focused, and its width is kept as before.
- A merged call's row in the call tree (`GET /authors/1 → library-api`)
  no longer shows an empty chip or a query count's icon without its
  number when the row is short of room: the app's name is cut first (a
  few letters and its tooltip stay), then what the served trace found
  goes whole, its query count first, and the path stays. A row's own
  issue is cut to a few letters at the least, never to an empty pill.
- An N+1 of calls is said once, on its group's row (`Book.author ×36`),
  not again on each of the 36 calls when the group is open.
- A group's details say where its calls ran from only when they all ran
  from one place, never an empty `from`.
- An app's chip has its mark everywhere it names the app: the app filters
  over the trace's DB, HTTP calls, Issues, Logs and Profile tabs, the
  lists, the Profile tab's apps. Where its runtime is not known, the
  plain app icon.
- A code row of the call tree is named by the profile's samples of its
  own time. A handler's code before its transaction and after the commit
  was named after the transaction's loop (`list_books · book_out` twice):
  a sample bucket (10 ms) holds both, and goes now to the row whose code
  takes most of it.
- Log records from a coloured logger (GraphQL Yoga's, a Node app's
  `chalk`) no longer show raw ANSI escape sequences: the agent stores their
  text, so search finds their words, and the console strips the escapes
  from records stored before.
- The call tree's details pane always scrolls to its last line. Before the
  view scrolled it up under the tabs, the pane ran past the panel's bottom
  by the height of the tree's head, and its last attributes were out of
  reach (its own scrolling never moves the view).
- A group of calls in the call tree (×N) shows how long they ran from the
  first's start to the last's end: 36 calls run side by side take about one
  call's time, not their sum. The sum is on hover and in the details.
- In the call tree's chain of calls, another app's trace is drawn inside the
  call that reached it: each app's clock differs a little from the other's,
  and the served request's bars ran before the call or past its end. It is
  centred in the call (the way there and back split before and after), a
  note on its time says how far its clock was off, and its log records sit
  on the same clock. No bar runs past its parent's. Times stay as measured.
- GraphQL resolvers run once per item (`Book.author` for each of 36 books)
  group as one row (×36) in the call tree, each with its calls under it.

## 0.6.0 (2026-10-28)

### Added

- An N+1 from a JavaScript app that reads through Prisma, Drizzle,
  TypeORM, Sequelize, Knex or Mongoose gets that ORM's fix: `include` for
  Prisma and Sequelize, `with` or a join for Drizzle, `relations` or
  `leftJoinAndSelect()` for TypeORM, a join or `whereIn()` for Knex,
  `populate()` for Mongoose. The JS SDK names the ORM in `db.client`, as the
  Python SDK names Django and SQLAlchemy. Other queries keep the general
  hint.
- An N+1 from a Java or Kotlin app that reads through Hibernate (JPA,
  Spring Data JPA) or Exposed gets that ORM's fix: `join fetch` or
  `@EntityGraph` for an entity loaded by its key, `@BatchSize` or
  `hibernate.default_batch_fetch_size` for a collection, `.with()` or
  `load()` (or a join) for Exposed. The Java SDK names the ORM in
  `db.client`. A by-key lookup written without spaces around `=`, as
  Hibernate writes it, now counts as one. A count or an average a
  repository method reads per row gets one grouped query as its fix
  instead.
- The MCP server reads profiles. `get_profile` gives a profiled trace's
  CPU profile as text: the functions by their own time and in all, the
  hottest paths with their files and lines, the time spent waiting, and what
  wasn't sampled. With `kind: memory` it gives the peak, what the trace kept
  and the top allocation sites. A trace with no profile gets an answer that
  says how to record one: an `X-Tracepanel-Profile: 1` header, or `memory`
  for memory too. `get_trace` says when a trace was profiled, and
  `compare_traces` shows the functions whose own time changed most and the
  memory's peak and sites, before and after. An AI coding agent can profile a
  request, fix the code and check the result without the console.

### Changed

- A query in a raw OpenTelemetry span is named by its table alone, without
  its schema or quotes: `FROM "public"."category"` is `SELECT category`,
  `` `shop`.`book` `` is `book`, `[dbo].[orders]` is `orders`, as the
  JavaScript and Python SDKs name theirs.
- The MCP server gives a time of a second or more in seconds, as the
  console does: `7.9 s`, not `7910 ms`.

### Fixed

- A long source path in a call's details (a Java query's
  `src/main/java/…/CatalogController.java:109 in card`) wraps instead of
  making the details pane scroll sideways, in the console and the panel. A
  long value or plan line wraps too. A statement scrolls in its own block.

## 0.5.1 (2026-10-26)

### Changed

- The console, the in-page panel, the pill and its card and a shared
  snapshot file start dark, whatever your system's theme. To go back to
  light, click the theme button in the console's sidebar or the panel's
  toolbar: it switches to Light, then to Auto, which follows the system. A
  theme you chose before stays, so if you already picked Light or Auto,
  nothing changes for you.
- The panel's Profile button is lit when your app's settings profile every
  request (`profile = true`), with no cookie, and shows the memory dot when
  they profile memory too (`profile_memory = true`). Before, it looked off
  while every request was profiled. Its hint names the setting, and a click
  only adds memory on top, never less than the settings profile. When both
  are set the button offers nothing and its hint says to change the
  settings. `api/capabilities` answers `profile_all` and
  `profile_memory_all` from the app's hello.

## 0.5.0 (2026-10-26)

AWS, LLM calls, file storage and migrations in the console, memory and GC
pauses in profiles, task workflows, Django signals, an app's settings and
warnings, and a new look for the call tree, the lists and the light theme.

The store's format is now version 24. The agent starts a new store file,
`traces.v24.sqlite3`, and doesn't read the old one: the traces and issues an
earlier agent recorded stay in that file, and you can delete it.

### Added

- The agent carries its licenses wherever it goes. `tracepanel-agent
  licenses` prints its license, its notice and the notices of everything it
  is built from, and the console's sidebar has a Licenses link that opens
  them (`/api/licenses`). The notices now also cover what the console's
  bundle takes from its build tools (Tailwind CSS, tw-animate-css, Vite and
  Rolldown), the shadcn/ui components copied into it, Rust's standard
  library and the musl C library of the static Linux builds. On Maven
  Central the license, the notice and the third-party notices are published
  beside the binaries.
- AWS has a page of its own in Data, shown once the app called AWS: every
  call by service and operation (S3 GetObject, DynamoDB Query, Lambda
  Invoke), with its p95, its failures by error code (`NoSuchKey 3`), the
  SDK's retries, the region and where in the code it is called from. A row
  opens to the apps and lines that call it and its latest calls, each a way
  to its trace, and S3's, DynamoDB's and SQS's rows lead to their Storage,
  DynamoDB and Amazon SQS pages, which analyze them. Its search takes
  `aws:`, `op:`, `region:`, `error:` and `failed:`. In the services map each
  AWS service is a box of its own (Amazon S3, AWS Lambda), named as AWS
  names it, all inside one `AWS · <region>` frame per region, as an app's
  roles are framed. A Django storage on S3 or a task queue on SQS is that
  service's box. The API's services have a `cloud` field with the service
  and its region.
- S3's own operations get S3's hints: a HeadObject per key says list the
  prefix once with ListObjectsV2, a DeleteObject per key DeleteObjects, the
  same GetObject twice is a duplicate. A slow storage call over the network
  is an issue (`slow_http_ms`), a slow S3 call with a presigned URL hint. A
  slow DynamoDB Scan says Query with a global secondary index, and a
  FilterExpression to put the attribute in the key condition. SNS reads
  Amazon SNS in titles. A call to AWS made for a storage, a cache or a task
  queue is the layer's issue, as Redis commands under a cache call are, so
  an SDK can send such calls with their own kind.
- LLM calls are a span kind of their own, `llm`: each call an app makes to
  a model through OpenAI's or Anthropic's API, with OpenTelemetry's GenAI
  attributes. A `function` span with `gen_ai.operation.name`, as the Python
  SDK sends them for now, becomes one when it arrives, and so does a model
  call an OpenTelemetry instrumentation records (`gen_ai.*`, the older names
  too). The agent estimates each call's cost from its tokens and a dated
  table of list prices (`tracepanel.cost_usd`): a model without a price has
  none, and an `llm-prices.json` in the store's directory, or
  `--llm-prices FILE`, overrides or adds models. A model's HTTP requests are
  its own: no slow HTTP call, no duplicate for a retry. Calls made one by
  one in a loop are an N+1 with a hint (one embeddings request for every
  text, concurrent requests, the Batch API), but not calls made at once or
  an agent's turns waiting on a tool, and the same prompt sent twice is a
  duplicate. In the call tree they have their badge and colour, an LLM share
  of the time strip and its lane, a chip, and details (Provider, Model asked
  and answered, Tokens, Cost marked as an estimate, Time to first token,
  Finish reason, Tool calls). Captured messages read as a conversation, a
  turn each, the history folded. The trace's header says `2 LLM calls 2.3 s
  · 2,816 tokens · ~$0.00298`, and the console has an LLM page of them by
  provider, operation and model, with their tokens, cost and p95.
- File storage calls are a span kind of their own, `storage`: each call a
  Django storage makes to its backend (save, open, exists, url, listdir...),
  on the local disk or S3. A `function` span with `storage.op`, as the Python
  SDK sends them for now, becomes one when it arrives. The agent finds their
  issues as it does other systems': the same call repeated in a loop is an
  N+1 with a hint for what it asks (one listdir() instead of an exists() per
  file, URLs not signed one by one), the same file asked twice a duplicate,
  and on the local disk only many of them together count. In the call tree
  they have their badge and colour, a Storage share of the time strip and
  its lane, a chip, and details (Storage, Backend, Operation, Path, Bytes).
  A loop's calls fold into one row by directory, `exists avatars/*`. The
  trace's header counts them, `9 storage calls`, the console has a Storage
  page of them, and the services map a node per storage (`Amazon S3`).
- Migrations in the console. A migrate job's first tab says what it did
  (`1 applied · 1 faked · 2 risky operations`) and lists each migration it
  applied or unapplied with its operations, their rows, time and whether
  they ran in a transaction, and the plan's migrations it didn't get to. An
  operation that locks or rewrites a table, or has no reverse, has the
  issue's chip and its reason. Migrations and operations are span kinds of
  their own, `migration` and `migration.operation`, with a badge, a colour,
  a filter and their details in the call tree: the Python SDK's `function`
  spans with `migration.app` or `migration.operation` become them when they
  arrive. A risky operation of a migration applied for real (not faked) is
  an issue of the trace, `migration-risk`, its reason the title, the
  migration and the operation where, with what to do instead. A migrate
  job's trace keeps the app's unapplied migrations true: those it applied
  go from the warning, those it unapplied come back, and the warning links
  to it (`migrate` in `api/app`).
- A `manage.py collectstatic` job's first tab says how many files it
  copied, linked, left unmodified and post-processed, and each phase's time
  with its files (Copy, Post-process, Clear).
- Taskiq is listed among the task systems: `task.system` `taskiq` reads
  Taskiq in the console.
- Profiles show memory and GC pauses. A profile can say what the trace's
  code allocated (`memory`: its peak, what it kept, where the memory was)
  and the garbage collector's runs (`gc`: how many, their pauses and when).
  The schema and the agent take them, and a profile without them stays
  valid. A profiled trace's header says them in one line
  (`↑ 42 MB peak · GC 3× 12 ms`). The Profile tab switches between Time and
  Memory: the trace's peak, what it kept and allocated in all, its memory by
  package, a flame graph of bytes and the sites it was allocated at, with a
  note where the sites are the end's rather than the peak's or other traces
  ran in the process meanwhile. On the time strip the pauses are a GC share
  of their own.
- The panel's Profile button can profile memory too. One flame the size of
  the toolbar's other icons: muted while off, orange while profiling time,
  with a dot at its corner for time and memory (slower). A click, Enter or
  Space moves to the next and round, its hint says the mode and what a click
  does, and a screen reader hears each change. It sets the
  `tracepanel_profile` cookie to `1` or `memory`. Time and memory is there
  only when the app says `profile_memory`, a new field of `api/capabilities`
  (false for an app that doesn't say it). Else the button is Off and Time.
- A profile can say when each stack was seen (`bucket_us`, `stacks[].at`),
  which frames wait rather than compute (`frames[].waiting`, an await's
  `at_line`) and how many samples weren't taken because the trace's thread
  ran other traces too (`dropped`). The schema and the agent take them, and
  a profile without them stays valid. With them, the Profile tab reads in
  the trace's own time, as the time strip does: what wasn't sampled is said
  and filled in from the samples around it. Waiting is a share of its own,
  hatched, and with a range picked it profiles that stretch.
  The time strip, its legend and the call tree split the code's own time
  into what it waited in (`waiting · 1.5 s`, a `wait` row named by the wait:
  `asyncio.sleep in send_digest`, its line on hover) and what it computed,
  and a click opens the profile at that stretch.
- Pick a part of a trace's time in its call tree, by kind or by range. A
  share's stretch of the time strip, or its entry in the legend, says its
  time, its percent and how many calls on hover. A click on it keeps that
  kind's calls in the tree (Database, Templates, View code...), with the rows
  on the way to them dimmed and opened. A drag across the lanes, or across
  the tree's bars, keeps the calls of that stretch of time and shows it as
  `12.4 → 18.9 ms · 6.5 ms`. Both go into the page's URL (`part=` and
  `range=`), so a link opens the tree with them. A click on the share again,
  Show all, Esc or a double click lets them go. The panel does the same, and
  its Console button opens the trace with what was picked.
- A long stretch of a trace's own code with nothing it called traced reads
  as code. On the time strip it is its share's colour, and in the call tree
  it is a row of its own under the span, its bars where it fell, named by
  what ran: with a profile, its functions (`aggregate · render_csv`), else
  `untraced code`. With a profile, the flame of the panel's Profile
  toggle after its name, and a click on the row, open the profile.
  `api/capabilities?service=` says whether an app profiles on request. A
  transaction's time says on hover how long it was open and how much of that
  its SQL took, and a row whose name says its database has no chip saying it
  again.
- Task workflows. A task run's related traces have a Workflow part: the
  workflow's first run, the step before it (the run that sent it, or a job it
  waited for), the steps after it, its callbacks and its group's other tasks,
  each with how it ended and how long it took. A long group lists its first
  five, how many more, and a search for them all. The agent links runs by
  the ids an SDK records: `task.parent_id`, `task.depends_on`,
  `task.root_id` and `task.group_id`. `api/traces/{id}/related` has them in
  `workflow` for a run in one, and the search takes `group:`. A step sent
  from inside the run before it stays its `enqueued_by`, listed once.
- A task's facts say when it was due (`task.eta`, as "Oct 21 15:45:20.345 ·
  2 min late"), its priority, its time limit (`task.timeout`, and "stopped
  by its time limit" when it failed on it) and its workflow: the task it
  follows, what it waits for, its root and its group, each a link to its
  run. A callback (`task.callback`, RQ's `on_success`, `on_failure` and
  `on_stopped`) says whose: Callback of.
- A task workflow drawn whole. Below a run's related traces, the Workflow
  part draws every run of its workflow, left to right as they ran: the
  request that started it, each task's latest run with how it ended, how
  long it took and how many runs it had, a group's tasks in a frame (its
  first five, then a search for the rest), a callback on a dashed line. The
  run on screen is marked, every other box opens its trace. The agent finds
  the runs from the one asked for, by the same ids, at most 100 of them, and
  sends them in `workflow.graph`: the nodes, the edges between them and
  whether it was cut. A snapshot carries every run the graph shows.
- A task's workflow graph is compact: a box is one line, a dot for its
  state, its name and its time, as wide as names need. The run on screen is
  filled, not outlined. The graph starts at the page's left edge, under its
  heading, and its runs are no longer listed again as rows of the related
  traces above it.
- A request's tasks in the panel. A task's row in the call tree and under
  Related traces names what its own trace found (N+1, Long transaction,
  Error…) and its queries, as the lists do. In the panel a task opens in the
  panel itself, with a way back to the request (Back, or Esc). The panel's
  list nests the runs a request sent under it as the workers record them.
  The pill says what a request's tasks ran into as its other numbers do: the
  Tasks icon, then a red "5 failed" chip and the amber "3 issues" one, the
  same chips as its own, and its ring turns red when one failed. The agent
  lists a trace's runs (those it enqueued, and theirs) with
  `api/traces?ids=…&runs=1`.
- Django signals in the call tree. A send's row names its signal
  (`post_save`, or a project signal's dotted path), its sender
  (`auth.Group`), how many receivers it ran and, in red, how many of them
  failed: under `send_robust()` the trace stays ok, so this is where a
  failure shows. Each receiver is a row under it with its file and line, or
  what it raised. Its details list the signal, the sender, whether it was
  robust, the receivers and the line that sent it, and a receiver's its
  function, where it is defined and its exception. The time its receivers
  took is the breakdown's Signals share, a chip that shows the sends with
  all they did. The same send repeated in a loop folds into one row, ×N.
  The sends nobody received are a line among the request's facts, "Sent
  with no receiver". `schema/trace.schema.json` documents the `signal.*`
  and `exception.*` attributes.
- Queries a template made as it rendered say so. In the DB tab and the call
  tree such a query has a chip with its template and line
  (`template blog/list.html:4`), its "Called from" names the view's line it
  was rendered from, and its details have a Template row. An N+1 a template
  made opens its hint with the template and its line, then the fix:
  `select_related()` for a lookup by key, `prefetch_related()` for related
  rows, or for an ORM the agent doesn't know, loading them in the view. The
  line comes from `code.template_line`, which the Python SDK records.
- A template's context in the call tree. A template's details list each
  name it was rendered with and its value, as the Python SDK recorded it:
  repr-ed, cut, secrets masked, a long one folded under "Show all". A
  template's context stays on this machine, as a request's headers do: a
  snapshot shared without its values leaves it out.
- A response's body beside its request's, as Django Silk shows them. A
  request's parts are Headers, Query, Request body, Cookies, Session,
  Response headers and Response body: JSON laid out and coloured as a task's
  arguments are, a form as its fields, a body cut at the SDK's limit laid out
  as far as it goes and marked with how much of it is shown, and one kept by
  its size only (an image, a page) saying so. The same parts show in the
  console, in the panel and on the call tree's request row. A response's body
  stays on this machine, as a request's does.
- An app's settings and versions, as a debug toolbar shows them. The panel
  has an App tab after Request: the settings of the app that served the
  request, a filter above them, secrets masked by the SDK as `********`, and
  the versions of what it runs on, the agent's too. On the Services page an
  app's row opens its page with the same, and a link to its own work, and a
  trace's facts name its app, a link to that page. The SDK says them once,
  in its hello, and the agent serves them at `api/app?service=`. The Python
  SDK sends them from Django and Flask. For an app whose SDK doesn't, the
  page says so and the panel has no App tab.
- An app's warnings on top of its App tab and its page: what its checks
  found wrong with it, the most serious first. Each says its level in the
  colour a log record's has, its id, what it is about, its message and its
  hint. The Python SDK sends Django's system checks, the migrations not
  applied yet and the model changes with no migration. The App tab counts
  them, red with an error among them. An app with none shows nothing more.
  The SDK says them in its hello, or in an `{"app": {...}}` frame once its
  checks ran, and `api/app` serves them in `checks` and `migrations`.

### Changed

- AWS's services are listed under AWS in the sidebar, not as items of their
  own: DynamoDB, Amazon SNS, Amazon SQS and any other system named for AWS
  show, indented, while the AWS page or one of theirs is open. Their pages
  still open from the AWS page's rows, the services map, search and their
  URLs, and without calls to AWS's API they stay items of their own. The
  Data group now reads databases and caches, brokers, the calls out (HTTP
  calls, AWS, LLM), Storage, then Logs.
- Third-party logos show only where their owners allow it. The services map
  draws PostgreSQL, MySQL, SQLite, Redis and RabbitMQ with their kind's icon
  and their name. A runtime (in the panel's pill, the app switcher, an app's
  page and the app chips) shows its owner's mark, unaltered and in its own
  colour, only for Go, Ruby on Rails and Node.js. Every other runtime shows
  the plain app icon and its name. NOTICE says that product names and logos
  are trademarks of their owners and that their use implies no endorsement.
- A trace's time is one strip over its call tree, in the Call tree tab, on
  the console's page and in the panel alike, for every kind of trace: its own
  lane in the colours of where its time went, a lane per system it called
  named by what its marks are (`139 queries`, `1 log record`), and the
  shares of the time and the call tree's filters as its legend. It replaces
  the tiles, the lanes and the bar over the call tree. On the console's page
  the first tab (Request, Task, Job, Page) has the trace's facts only. What
  the trace called is one quiet line in the page's header after its duration
  (`139 queries 29 ms · 3 unique`).
- A call tree and its strip show a trace's warnings and worse, not every
  record: its info and debug records stay out of the tree and the log lane,
  a quiet note on the span they were logged in says how many (`3 logs`),
  and the legend's Logs chip, or a click on the note, shows them all
  (`logs=all` in the URL). The Logs tab and the Logs page show every record,
  as before. A request with no view or handler recorded counts its own time
  as "Your code": it can't be told from the framework's then.
- A wait the app awaited through `sync_to_async` is named as the app wrote
  it, `await sync_to_async(…) in product_feed`. A few ms of code beside a
  long wait (or the reverse) is no longer a row of its own: under 5 ms, or
  under a fifth of the span's own time and a twentieth of the trace's, it
  folds into one row with the rest.
- The call tree has colour and rhythm. A row's kind badge is a soft fill of
  its share's colour, the strip's and its legend's (SQL blue, your code
  purple, templates green, the framework grey), and so is its bar, slimmer
  and rounded. A wait is an outlined badge. Faint guides run down the
  indent, the fold arrows step back, and the selected row is marked at its
  edge. A query's verb and an HTTP call's method (in its colour) stand
  apart from what they act on, and the framework's steps and library code
  read quieter than yours. A call that took a fifth of the trace has its
  time in amber, half of it in red. Rows are a little tighter.
- The call tree's details read as a trace's info tab does: a call's fields,
  its attributes, a template's context and a linked run's facts in the same
  rows under the same headings, with no boxes. A request in a workflow's graph
  shows its method in the call tree's muted badge, and in Tasks a system and
  a worker in Now are the same neutral tag, labels rather than buttons.
- The call tree's request row shows what its Request tab shows: the same parts
  behind the same switch, Headers to Attributes. Every trace has the switch, a
  task run's with its one part, Attributes, and the attributes are one card with
  their namespaces as headings inside it. A task's arguments, keyword arguments,
  result and retry reason sit under its other facts, a line each in the same
  columns, not cut short. Its arguments and result, Python literals as the SDK
  writes them, show as the JSON they stand for, coloured: `{"attempts": 3}`, a
  tuple as an array, None as null. An error's locals copy, and an email's HTML
  and Text switch as a request's parts do.
- The code's own time is "Your code" in every kind of trace, a request's view
  or handler too. A call tree's rows look one way: a task a request enqueued
  has the grey kind box of the other rows, and its bar where it ran, running
  to the right edge and fading there when it outlasts the request. A task's
  run is a "task" and a command a "job" wherever a row names them.
- A trace's first tab is one anatomy for every kind. In the panel it heads
  with the trace's line as the page's header says it (its badge, name, how
  it ended, its time) and what handled it under, quietly: a request's view
  or handler, a task's queue and worker. Its facts follow in one order, its
  kind's own first, then App, Runtime, Started and Trace ID, nothing its head
  says again. A related trace is a row as the call tree draws a linked one:
  a grey kind box, its name, its state and findings, its time.
- A trace's info tab reads as one page, in the console and in the panel: its
  facts, Related traces, Workflow and Attributes share one heading style and one
  row, a name in a muted column and a hairline under it, with no boxes or bands
  of capitals. An attribute's namespace is a quiet heading over its rows. Only
  ids, paths and code are in monospace, and a body or a document keeps its box.
- A trace's facts look like its related traces under them: names in muted
  text, not capitals, a hairline under each row, no grey box around them.
- A trace opened from HTTP, Tasks, Jobs or another entry point's lists, or
  from a group's page, opens on what it was: its Request or Task tab. One
  opened from Traces, a search or ⌘K opens on its call tree. An error still
  comes first, and a link naming its tab still opens that tab.
- A trace's DB, Cache and HTTP calls tabs are tables like the console's
  lists: a head (Query or Call, Time, Share), hairline rows and columns to
  size and hide. Over the table a line says how many, how many unique and
  their time (`4 queries · 4 unique · 11 ms`), with the Grouped and In order
  switch at its end, as the Logs tab has its button there. A repeated query
  says `×13` beside its name as in the call tree, one made once no count,
  and the share of the time is a percent instead of a bar. In order lists
  each query's start. An open row reads as the call tree's details: what it
  is, the statement, its fields, the query plan and where it was called from.
  A query opened in the call tree has the same Query plan.
- Every list of names and values reads one way: a request's headers and
  attributes, a call's fields and all its attributes, a log record's fields,
  an app's settings, a template's context, an error's locals and an email's
  addresses. A list is one item a line (`signal.unreceived`, `db.params`,
  shown as JSON or joined with commas before), JSON and a Python repr are
  laid out and coloured, a long value folds under "Show all", and each one
  copies as it came. A log message that is JSON is coloured as well.
- One badge for a trace's kind and one for a task's state, wherever they show:
  the lists, the call tree, Related traces, the panel, ⌘K and Now. TASK, JOB,
  WS, RPC, GQL, PAGE and a request's method share a shape and a colour, a span's
  kind in the call tree is a muted one of the same, and a failed run says
  "failure" everywhere.
- An entry point opens on its calls: HTTP on All requests, Tasks on All
  runs, Pages on All events, and so on, from the menu, ⌘K or a group's way
  back. Its switch, a smaller one, reads "By task | All runs" on every one
  of them, the groups at `view=overview`. A link that named a list still
  opens it. Its heading is its name in the menu (HTTP, not HTTP
  endpoints), and its Overview is folded over the calls and open over the
  groups, until you fold or open it yourself: that choice stays, as before.
- Every table has a clear head in both themes: on white a quiet cool band
  a step off the rows, its names a touch darker, a hairline under it, as the
  dark theme's band. A header that stays in view as the list scrolls keeps
  its band opaque and casts a soft shadow on the rows under it, only while
  they scroll under it. A log's time shows whole, to the millisecond, and a
  column's name is never cut: a column narrowed by a drag or a narrow page
  stops at its name's width.
- A crisp light theme: a white page and sidebar drawn with hairlines, no
  shadows, near-black text and one grey for labels. Lists have denser rows, a
  white header over a strong rule and smaller filter chips. A method or a
  trace's kind is its colour in monospace and a status a dot before its code,
  the same in lists, a trace's header, its related traces and the panel. Issue
  chips and a call's kind keep a soft square fill. The current page in the
  sidebar is a grey row, the open tab is underlined in near-black and page
  titles are smaller. The dark theme is as it was.
- No outline or ring around a focused control, in the console, the panel or
  the widget's pill: keyboard focus shows as a light tint over the control
  instead.
- Set user in the panel is an outlined button of one size. A logged-in user
  lights its icon with a dot, and their name is in its hint (`Acting as
  alice · click to change`), so a long name no longer stretches the toolbar.
  Docked at the bottom, the list's toolbar row keeps Follow new, Profile and
  Clear in one tight group on the right. As the list narrows, the logo drops
  its wordmark, then Follow new its name, then Set user its label, and the
  row never wraps.
- Tasks from Huey, django-q2 and Channels workers are named as their
  projects name them in a run's System column and filters: Huey, django-q2,
  Channels. The API schema lists them among the task systems.
- The Tasks page's Now shows a task's arguments as the JSON its trace shows,
  `[42] {"to": "ann"}`, not as Python wrote them, and empty ones not at all.
  A long task name is cut at its start, so its handler stays in sight.
- A long task name is cut at its start everywhere it shows, as on Now, so
  the handlers of one consumer no longer read the same. That is the Tasks
  page's lists and its Overview, a task's page and its crumb, a trace's
  heading, the call tree's task rows and the tasks it sent, a request's
  enqueued tasks, the Task filter and ⌘K, in the console and in the panel.
  A cut name starts where a whole one does, after a "…". In the call tree,
  "enqueue" stays whole before it. The whole name shows on hover.

### Fixed

- An N+1 in a GraphQL request names the DataLoader of its server library:
  `strawberry.dataloader` for Strawberry, graphql-sync-dataloaders (sync)
  or aiodataloader (async) for Graphene, and a DataLoader with no library
  named for any other. It said Strawberry's on every GraphQL trace before.
  The library comes from `graphql.library`, which the Python SDK records.
- A model call recorded by an OpenTelemetry GenAI instrumentation counts its
  prompt cache writes in its cost when it names them by the conventions'
  older `gen_ai.usage.cache_creation.input_tokens`. They are stored as
  `gen_ai.usage.cache_write.input_tokens`, the current name, and were left
  out before.
- Menus in the light theme are white, with a hairline border, a soft shadow
  and the item under the pointer a faint grey. A menu took the focus as it
  opened and was greyed over, its shadow gone. Explore is an icon now, its
  name in the hint, and in the panel the first after Console, so the
  toolbar has room for the tabs.
- A call tree says each thing once. A range picked is said by the legend's
  chip alone (`Time 11 ms – 1.6 s`, × lets it go), and its bands over the
  strip and the tree are a hairline and a tint that cover no axis or lane
  label. Only a drag picks a range there: a click on a code row or on the
  strip's code time opens the Profile tab at that stretch, the call tree
  keeps the whole time. Show all shows only with two or more things picked.
  Profile is turned on in the panel's toolbar only, and a trace without a
  profile has no flame. The code's own time has no popup: a wait row says
  where it waited after its name (`tasks.py:108`), and with a profile its
  flame and a click open it. The legend no longer repeats the strip's
  waiting and untraced time, which its share says on hover. A task's trace
  has no Tasks chip that picks only itself, and a query under its
  template's row doesn't name the template again. A task's name cut to fit
  drops its module path first and keeps its last segment readable
  (`build_sales_report`), and in the panel's list a row with no status
  takes that room too. The strip's trace lane is one clear line, each
  moment in its share's colour, hatched only where a timed profile says the
  code waited. A lane of a store's calls (queries, Redis, cache,
  datastores) shows only when one of them is flagged: the trace lane shows
  them in colour. Messages, HTTP and RPC calls, logs and errors keep their
  lanes. The Profile tab's time by package and the strip's legend are one
  look: one bar, an inline legend (name, time, percent), largest first and
  waiting last.
- Library frames are summed up by their packages, on one line: "10 library
  frames · faststream ×9 · sqlalchemy", every module on hover and when opened.
  The list of every module ran past the error's edge.
- An attribute's name gets the room it needs, up to 24rem or 40% of the
  width, and wraps past it: `messaging.rabbitmq.destination.routing_key` was
  cut at 11rem while its value had the rest of the row.
- A task's facts: the copy button of its arguments, keyword arguments and
  result sits right after the value, not at the row's far end, and a result
  of None reads as JSON's null, as the rest of the value does.
- A trace a task or message is linked to in two ways is listed once in
  Related traces, under the first name that fits: a request that enqueued
  and sent a task through a broker, or enqueued it and delivered to it.
- The GraphQL page's By operation table shows an operation's type whole:
  `mutation` and `subscription` were cut short. A row with no type, a
  document that didn't parse, has no type pill and is named as the SDK names
  it (`syntax error`), not `query` and `anonymous`.
- A worker that stopped leaves the Tasks page's Now within 90 seconds, not
  an hour later as an idle worker. Workers beat every 30 seconds, and three
  missed heartbeats drop a worker and the tasks it ran. A worker that stops
  cleanly says so in a `worker_stopped` task event and leaves at once, with
  any task still running on it.
- A trace's tabs never show cut. In the panel, docked at the bottom or on
  the right, and in the console, the tabs that don't fit go into a More menu
  at the row's end, with their counts, and a dot on it when one of them has
  issues or errors. When that would leave less than half of them in the row,
  the tabs but the open one show their icon and count only, their name in
  the tooltip. The open tab always stays in the row.
- A group page's Time button is its own size again, not stretched across
  the page.
- The slowest and failing lists above a section's table no longer widen the
  page sideways when a name is long, as a task's often is: it is cut short.
- A task, a job, a WebSocket or an RPC call in the panel's list reads as
  its row in the console's lists does: its kind's badge, then its name. A
  task's whole name was its badge, in capitals. A GraphQL operation has the
  console's GQL badge too. A row with no status keeps its place, so its time
  and queries stand under a request's.
- A small share no longer reads 0%. One failed call in 389 showed "0%" in
  the error colour on the Database page: a share that is neither none nor
  all now reads "<1%" or ">99%", wherever the console and the panel show a
  percent (the tiles of every page, a cache's hit rate, the time breakdown,
  a profile).
- SQL Server's queries get the issues other databases' get. A lookup by key
  written with SQL Server's `[table].[id]` names, as Django's mssql backend
  writes it, is one: a loop of them in library code is an N+1, and its hint
  says `select_related()`, not `prefetch_related()`. IN lists of `@P1`,
  `@name` and `:1` placeholders collapse, a span's table keeps its schema
  (`SELECT dbo.orders`), and EXPLAIN knows those placeholders. The console
  lays a SQL Server statement out in its own dialect and colours its
  `[names]`, `TOP` and `@P1`.
- A count of one reads as one: a task's group of one says "1 task" in its
  facts and its workflow graph, and an endpoint in the search "1 call".
- Agents started at the same moment on one store, as an app's workers start
  them when they fork together, no longer leave two running: the first holds
  `agent.lock` in the store's directory, the others exit at once with status
  3, and every process sends to that one, which the console shows live.
- A list fits a narrow window. Below 1280 px the sidebar is a rail until the
  reader opens it, a choice kept for narrow windows apart from wide ones. A
  column of numbers, a status or a badge keeps its width, a list's minor columns
  (Queries, Issues, First seen and the like) are left out while there is no room
  for them and come back when there is, and a call's name is cut with an
  ellipsis before its alias. At 1024 px every column was cut mid-word.
- Nothing is cut mid-word at 1440 px. A request's issue chips show the ones that
  fit and how many more, all of them named on hover. A call's alias and template
  chips keep their size while the call's text beside them is cut, in the call
  tree and the DB tab. The WebSockets table's headers are whole, and a dotted
  attribute name such as `db.transaction.savepoint` wraps after a dot, not
  inside a word.
- The sidebar shows its Problems at 1440 × 900. Its items are 32 px tall with
  tighter gaps, a list longer than the column fades at the edge it goes on past
  and keeps the current page in view, and its footer reads "Local ·
  .tracepanel/" on one line, starting where the items' icons do. Errors and
  Issues fell below the fold with nothing to say so.
- Names in a list start at one edge. A method or a trace's kind before a name
  takes one slot, as wide as PATCH, in both themes, in the tables, the overview
  lists, the Logs page's Source and ⌘K: a path after GQL started 14 px left of
  one after PATCH.
- On the trace page the call tree, the Logs tab's table and the loading bar sit
  on the page's content edges, as the trace's head, tiles and tabs do. They
  stuck out 16 px on each side.
- A trace, an issue, a group and an app open with one header: their crumbs at
  one place, the same space above them and the page's full width. The crumbs sat
  at three heights and an app's page was narrower. A headline's method or kind
  is its own width, not a list's slot.
- A call's details in the call tree give its fields, Called from, a template's
  context and all its attributes one column of names, so every value starts at
  one edge. Each list sized its own, and their values started at different
  places.
- Columns share the room by what they hold. On Issues an issue's title has the
  room and Endpoints is narrower, its title wrapping in two lines rather than
  three. On Emails a request's path in Sent from shows whole. The Logs page's
  Source column cuts every source at its start, as a task's name is, and never
  leaves a dot after the ellipsis: "….Thumbnail" reads "…Thumbnail".
- Names in a list start at one edge on Linux too. The slot a method or a
  trace's kind takes is sized in the badge's own font, as wide as DELETE: it
  fit PATCH by half a pixel on macOS and missed it on Linux. In a narrow call
  tree an issue's chip is cut with an ellipsis rather than past the row's
  name.
- The sidebar keeps Errors and Issues in view. With many systems (Kafka,
  RabbitMQ, HTTP calls, Logs, Emails) its list scrolls and the Problems group
  stays below it, above the footer, with its red and amber counts: at
  1440 × 800 they were below the fold again.
- A system that doesn't name itself has a proper name. An RPC call with no
  `rpc.system` was "rpc" in the sidebar beside the RPC entry point: its page
  is RPC calls now, and its issues say "RPC calls". A database or a broker
  that names no system reads Datastore or Broker, and any other system the
  agent doesn't know starts with a capital.
- A request reads its method once. One with no path, from an SDK that sent
  only its URL, read "POST POST /hooks/stripe" in the lists, the panel and
  ⌘K: its name after the method is its path there now.
- Every page's header has one refresh control. Services and Database, which
  refresh on demand only, had a "Refresh" text button where every other page
  has the refresh icon beside its auto-refresh menu: they have the same icon
  button now. Issues' filters start with Time, as every page's do, not with
  Type.
- Nothing to show looks one way everywhere. A trace, an issue or a group
  that isn't stored and a search that matches nothing show what a section
  with nothing stored yet shows: an icon in its tile, a title, what to do,
  and the way back as a button, in the middle of the page. They were bare
  centred text with a link that read as bold text.
- One thing is drawn one way wherever it shows. A request's method is its
  badge in Errors' and Issues' Endpoints, on an issue's page, in a trace's
  HTTP calls tab and in the pill and its hover card, where it was plain text
  or purple. An issue reads its kind in its chip, then its title without it
  ("N+1" and "13 similar queries"), in the lists, on its page and in a
  trace's Issues tab, which had small orange capitals. A page's action reads
  CLICK "Delete" · /books in the lists, as in its header, and a failed one
  says "failed" in Status. A task's error names its task where a request's
  names its endpoint. A failed HTTP call has a failed row's red edge and its
  status's badge. A job's first tab is Job, not Command. What ran a task, a
  queue and a job's source are one quiet tag in their own case.
- A copy button follows its value in every row of names and values: a
  trace's attributes, a request's headers, query, cookies and session, a
  call's details, an app's settings and versions, and related traces, as a
  trace's facts already had it. It sat at the row's far end, a screen away
  from a short value. An attribute's name no longer has a tooltip repeating
  it: it wraps whole.
- One switch for a choice of views. An entry point's By/All lists are the
  pill switch a trace's parts, a profile and the Database tab have, the
  chosen one raised on a muted track, where they were a bordered card with
  the brand's colour. GraphQL's own type switch above the search is gone:
  the Type filter does it, on its calls too. A trace's Workflow and Related
  traces are named on the same full-width pill track as its Attributes, in
  the console and the panel, not in bold headings of another kind.
- An open row's actions are one footer. A log record, an email and a query
  opened in their lists, and a finding in a trace's Issues tab, end with
  their own buttons, then the way to the trace at the right end as an
  outlined button with its arrow: "Open request", "Latest query", "All
  occurrences". Logs had a filled button at the top, Emails an outlined one
  at the left, a query a button and a text link. An email's card lines up
  with the row's edges, not 15 px inside them.
- A trace that called nothing (a task, a WebSocket, a GraphQL operation, a
  job, the latest occurrence of an error) no longer shows Duration as one
  full-width tile with an empty bar: its header says how long it took, and
  the lanes under it draw it.
- A value the SDK masked (`********`: a password, a token, a session id, a
  secret setting) has no copy button anywhere: attributes, a request's
  cookies and session, an app's settings, a trace's facts, a call's details.
  It copied the asterisks.
- A trace loads in its own shape: its name, its tabs and its first rows where
  they will be, not a blank page under a progress line. A trace that isn't
  stored says so after one more look on the console's page, within a second,
  not four. The panel waits longer for a request it has only now seen.
- A list page loads in its own shape: the search, the filters and its first
  rows where they will be, so nothing pops in under a bare progress line.
- Every list's header stays in view as its rows scroll under it, as the
  Logs page's did: a long HTTP or Tasks list no longer scrolls its column
  names away.
- The panel shows what the console's trace page shows. Its Request tab has
  the page's lanes under the request's line (not its tiles: the tabs carry
  the duration and the queries), the request's method
  is its own width there, a request's row in its list counts its findings as
  its Issues tab does (three N+1s read 3, not 1), and docked at the bottom
  of a narrow window the list takes a quarter of the width, so the trace's
  tabs keep their names. Its App tab stays the panel's own: the console
  opens an app's page from the trace's facts.
- On the Services map a call's line leaves its box's right side and arrives
  at the middle of the other's left, an S through the gap between their
  columns. Lines started inside a card, crossed the cards beside them and
  landed on a database's bottom edge.
- A group's page has the seven tiles an entry point's Overview has, in the
  same order (Calls, Errors, Slow, p50, p95, p99, Avg queries): it had eight
  of its own, p75 and p90 among them. An issue's long route and title wrap
  in their row instead of being cut ("/campaigns/{id}/r…"). As a rail the
  sidebar's items are the 32 px rows they are open, so a 1024 px window
  shows more of them and toggling moves nothing up or down.
- Smaller things read one way. A trace's start, an overview's range and an
  app's last word say a moment as "Oct 23 15:13:40", on the 24-hour clock,
  and a list's Last column goes from "5m ago" to "3h ago" to "Oct 21". A
  trace's own lane is named as what it is (task, job, websocket, page), a
  WebSocket's and a page's first tabs are WebSocket and Page, and a task's
  breakdown says Framework, not Framework & middleware. A failed trace's own
  lane is red in both themes. Rows of Errors and Issues have no coloured
  edge, which every one of them had. The hover card's fix line names the
  fix (`select_related()`), not the template twice. The panel's Console
  button is filled in both themes. RabbitMQ has an icon of its own beside
  Kafka's. A trace opened directly has a crumb back to its list.
- A latency chart with one point no longer puts p95 and p50 beside it, where
  they crowded the dot: its legend names them. The Logs chart's legend reads
  debug, info, warning and error, in the case every chart's legend has.
- A profile's Functions list has its column names inside its box, in the
  header row's case and colour every table has, not in sentence case above
  it.
- ⌘K's Go to list, longer than the palette, fades at the edge it goes on
  past, as the sidebar does: its last row was cut in half.
- A trace's facts start their second column's values at one x on every
  trace: its column of names is at least as wide as the first's. With short
  names ("Route", "Task ID") the values moved a few pixels from trace to
  trace.
- The pill's hover card stands on the pill: as wide as it (320 px at least)
  and with its edges on the pill's. Its left edge was 8 to 20 px off.
- The sidebar's items read a little larger, 15 px in 34 px rows in both
  themes (they were 14 px in dark and 13 px in light). Its group titles stay
  small, and Problems stays pinned in view.
- On the Services map a project's roles in one layer sit together in one
  frame, one under another: the shop's worker, web and command were spread
  with a gap and its frame overlapped the blog's. A call past a layer is
  routed around the frames in between, and calls recorded under a role the
  app doesn't list start at the app's box, not at an empty spot.
- A system's operations list shows no failures as a dash and some in red,
  as every list's Errors, Failed and With issues columns do: it was the only
  one to say "0". Counts of what happened (calls, queries, runs) say 0.
- A group's and an entry point's seven summary tiles sit in one row again:
  sharing their last four tiles had made them four columns over two rows.
- An app's traces whose SDK named no `service.role` are one of its roles by
  their kind (a request's its web, a task's its worker, a command its
  command), on the Services map and in its table: they were a second,
  disconnected box of the same app at the bottom of the map, with its calls
  drawn from it. What runs an app comes from its latest trace that says so,
  and an app whose SDK never says has a plain app's mark, not an empty tile.
- The Services page reads its apps and calls as fast as before an app's
  role-less traces became its roles: the roles are merged over the grouped
  rows, and what runs each app is read once a group, not a JSON path a row.
- A trace with nothing to place beside its own lane (no queries, calls, logs
  or errors) has no lanes: a single bar from 0 to its duration said what its
  header says. With other lanes its own stays, their reference, on the
  console's trace page and in the panel's Request tab.

## 0.4.1 (2026-10-21)

### Changed

- The agent reads its cloud settings as `TRACEPANEL_API_KEY`, which was
  `TRACEPANEL_TOKEN`, and `TRACEPANEL_INGEST_URL`, which was
  `TRACEPANEL_CLOUD_URL`. The old names are no longer read.
- The code that answered a request is a handler in Java, Kotlin and
  JavaScript apps, and a view only in Python ones, as Django calls it. The
  request's facts, the call tree, the time breakdown and the widget's card
  say which by the trace's `telemetry.sdk.language`. A handler whose SDK
  keeps a longer name, Spring's `com.shop.BookController.list` behind
  `BookController#list`, shows it on hover. The data keeps `code.view` and
  spans of kind `view`, and the search keeps `view:`.

### Fixed

- A worker on the Tasks page's Now no longer reads idle between two tasks
  while tasks of its queues wait. An RQ worker forks a process for each job,
  and the console often asked in that gap. A worker that ended a task in the
  last 2 seconds, with a task of its queues still queued, counts one running
  in `api/tasks/live`. A heartbeat names the worker of a running task whose
  `started` event did not.
- The p50 column on HTTP and GraphQL, Avg on Services and For in Now's table
  are wide enough for their values at 1280 px and up: "810 ms" was cut to
  "810 …".
- The logs table has no day headings between records. Each record's time
  says its day instead, today's too: "Oct 21 15:45:20.345", the Time column
  wide enough for it. Time of day in the columns menu is Date and time now.
- A column's resize edge is a darker gray on hover, while dragged and when
  focused, not the brand's purple. From the keyboard it is thicker too.

## 0.4.0 (2026-10-21)

### Added

- The search box lists the fields a page searches by, with what each takes,
  when it is empty or after a space: `level:`, `logger:`, `route:`, `in:`,
  `extra.*` and the rest on Logs, each page its own. The arrows and Enter
  take one to type its value.
- An opened record's exception shows as an error's frames: its type and
  message first, the app's frames in view and the libraries' folded into "N
  library frames". It reads Python tracebacks, JVM stack traces and
  JavaScript stacks. Raw shows the text as logged, and copy copies it.
- A message that is a JSON object or array opens indented, with Raw beside
  it. The table keeps it on one line.
- "WARNING and above" and "ERROR and above" in the Level filter, as
  `level>=warning`. The chart's legend shows such a filter, and a click on it
  that leaves a level and those above writes one too.
- Now on the Tasks page, one line above the overview: how many tasks are
  running, queued and retrying, and the workers, each with the tasks it runs.
  The counts open a table of the tasks in flight: how long each has run or
  waited, its attempt, and its last error or its arguments. A row opens the
  trace that sent the task. With nothing in flight the line says idle and
  when the last run ended, and before any worker is seen that none is
  connected. Projects without task events have no Now.
- Now names Spring's scheduled tasks "Spring @Scheduled" and BullMQ's jobs
  "BullMQ". A worker's label says the app it serves, not the system of its
  last task, which flipped for an app that runs several kinds.
- Live on the Tasks page, as on the Logs page: the overview, the list and Now
  reload every 2 seconds, and hold while the list is scrolled down. Runs that
  came in since the last reload are highlighted in All runs for a moment. A
  link to the earlier Live list (`view=live`) opens Tasks with Live on.
- Tasks is in the menu as soon as a worker sends task events, before any task
  has ended. `api/counts` says so in `live_tasks`. With no runs stored yet the
  page shows Now, and its list says runs show up when tasks finish.
- Task events: an app tells the agent of a task's steps before its trace
  exists, in a frame that is an object on its connection (`{"tasks":
  [...]}`): `enqueued`, `started`, `retried`, `finished`, and a worker's
  `heartbeat`. Any task queue can send them. The agent keeps the tasks in
  flight in memory, not in the store, drops a running one whose worker went
  silent for two minutes, and serves them at `api/tasks/live`. An app that
  sends them says `live_tasks` in its hello, and `api/capabilities` says so.
- Live on the Logs page: the records reload every 2 seconds, as a tail does,
  and hold while one is open or the list is scrolled down. The browser keeps
  it on.
- The search's words are marked in the logs' messages. An opened record
  copies as JSON, or as a link to itself. A column's name, focused, moves its
  column with the arrow keys. A trace's Logs tab counts its records and opens
  them in Logs.
- An app says what it offers the console in its hello, the one place it says
  so: `capabilities` for what it does down its connection or records in its
  traces, `console` for what it answers at its own console (EXPLAIN in
  Python and Java, switching users in Django). The agent alone answers
  `api/capabilities` from it, and offers the `console` ones only to the
  console that app serves (named in a `Tracepanel-Console` header).
- The panel lists a form's POST that redirected, before the page it led to:
  the SDK names it in a short-lived cookie, and the next page's widget picks
  it up.
- Profile: the time in code at a glance, then where it went by package
  (your code, `django.db`, `django.template`, …). Click packages to light
  their frames, one or several. A colored flame graph tells each call's path
  and time on hover. The functions table shows each function's whole path.
  "Your code / All frames" switches the frames, and a page spent mostly in
  libraries opens on all frames.
- The Profile button stays lit while it is on, and every request is profiled
  until it is turned off.
- Every list of the console has the logs table's columns: endpoints, calls,
  traces, tasks and Now, jobs, pages, WebSockets, GraphQL, RPC, emails,
  issues, services, a system's calls and a group's. Drag a header's edge to
  resize a column, hide it with the × on its header and bring it back from
  the columns menu, or move it by a drag or with the arrow keys. Each list
  keeps its own columns in the browser. The list's main column (Endpoint,
  Task, Trace and the like) always stays.

### Changed

- The SDKs of 0.4 need this agent: an app says what it offers in its hello,
  not at its own console. The SDKs of 0.3 keep installing an agent of 0.3
  through their pins, so nothing changes for them until they upgrade.
- The logs table and every other list share one header and one text size.
  The logs keep their compact rows. The columns fit the page's width, so a
  list with many columns no longer scrolls sideways, and the main column gets
  the room the short values leave. Tasks shows its queues from the columns
  menu.

- The logs table draws only the rows in view and a screenful around them.
  Thousands of records loaded scroll as lightly as a hundred.
- The Logs page has the Overview of an entry point's page: its records over
  time when open, how many records, errors and warnings when folded. The
  chart no longer folds on its own. Every page folds its Overview with the
  others, as this browser last left it.
- Every table's text is one size, the logs' a step up and the others' a step
  down to meet it.
- Debug records step back in the logs table, and a record opened from a link
  scrolls into view. All attributes (the column) writes lists and objects as
  JSON, as the record's fields do.
- The logs chart and the list agree: a click on the legend filters the list by
  level, as the Level filter does (it hid the level in the chart alone), and
  levels are named in capitals in the table, the chart and the filter alike.
  The count says "50 of 1,204" while older pages hold more. A search that
  finds nothing keeps the chart of its time range and offers to clear it. One
  the store refuses no longer shows a loading bar for ever.
- The logs table reads and moves like a list of records: a message's text
  selects and copies (the row opens the record, unless text was selected),
  the arrow keys go from record to record, Enter opens one and Escape closes
  it. A day's heading tops records of another day than today's, Time and
  Level keep their width in a narrow panel.
- A log record opens the same way everywhere: on the Logs page, in a trace's
  Logs tab and in the call tree, its message and its exception to copy, then
  its fields with their own copy buttons. Its time is local, to the
  millisecond, with the date and the offset (it was UTC).
- One set of proportions across the console: the sidebar at the page's text
  size (it was larger than the pages it leads to), one header style for every
  table, a lower search box, and charts on the tables' 24-hour clock. The
  columns menu lists an attribute column once, under Attribute columns.
- Request tab: the method, URL, status and time on top, the request's facts
  in a card, then its parts in one card with a switch, as browser devtools
  show them: Headers, Query, Body, Cookies, Session, Response and every other
  attribute. The headers every browser sends are folded. A form's body shows
  as fields.
- The panel's icon buttons explain themselves in a tooltip: what they do,
  and their key.
- The panel header is quieter: Explore, the user and Console are plain
  buttons and icons, and the user sits next to the request list.
- With the panel docked at the bottom, the page scrolls to its end above it.
- Logs: one table on the Logs page and in a trace's Logs tab. A record takes
  one line, its message cut short (the whole of it on hover and in its
  details), and an exception's last line follows it in red. The level is a
  colored dot and its name. The header stays in view as the page scrolls.
- Logs columns: drag a header's edge to resize a column, double-click it to
  fit the column to its values, or move it with the arrow keys. The columns
  menu shows and hides columns (App, Trace and Attributes are there too) and
  switches the time between the time of day and how long ago (in a trace:
  since the request started). The browser keeps these choices.
- The density rule applies: the shared styles' own root size won over it,
  so it did nothing. It now sets the size the UI was always shown at, 15px
  at the usual 16px browser size.
- Logs: any attribute can be a column of its own, from the columns menu's
  Attribute columns, or from the attribute's own button in an opened record.
  The column's header takes it off again. A column's name drags onto another
  header to move it there (a grip shows at the header's end on hover), and the
  browser keeps the order. Every column but Message hides from its header's
  ×, as from the columns menu.
- A log record's details say where it was logged ("Logged inside"): the
  spans around it, as one link to the call tree there. The Show logs from row
  adds this call and any call of its kind to this request, logger and path.
  Its fields are a compact list, the same as a request's headers, with their
  buttons lined up.
- Logs: the records over time sit above the table, a bar per slice of the
  period, its levels stacked. A level hides from the legend, and a drag
  across the bars narrows the search to that time, as the calls' chart does.
  `GET /api/logs/series?q=` gives the counts by level. The chart folds to its
  title, and the browser keeps it folded.
- The console's filter buttons (Time, Level, Route…) are smaller, to sit
  with the denser tables.

- The agent is on Maven Central, as `dev.tracepanel:tracepanel-agent`: the
  binary of each platform, with the platform as its classifier
  (`darwin-arm64`, `linux-x64-gnu`, …). The same binaries as on PyPI and npm,
  for the Java SDK, which reaches Maven Central or a company's mirror of it.
- Releases carry signed build provenance: the wheels and the sdist, the npm
  packages, and the agent's binary for each platform. `gh attestation verify
  FILE --repo tracepanel/tracepanel` checks one. The files on PyPI carry PEP
  740 attestations too.
- The Request tab shows what a request carried, as an SDK records it: its
  query, headers, body (JSON indented), cookies and session, and the
  response's headers. They stay on this machine: the cloud and a snapshot
  without values get none of them.
- A trace can carry a profile, sampled by an SDK when asked for: the trace
  view shows it in a Profile tab, a flame graph from the outermost call down
  and the functions by their own time and in all. The panel's Profile button
  asks the app to profile the next request, when the app can. Profiles stay
  on this machine.
- `GET /api/capabilities` says whether a connected app profiles on request
  (`profile`) and records what its requests carry (`request`).

### Fixed

- Pages hold still while they load. The menu shows no entry point it then
  takes away, and keeps its items while another app's load. The filters come
  in one step with the values they offer, in a row that keeps its height. An
  entry point's Now, Overview, switch and list show together, as do the Logs'
  chart and list and a system's tiles and list. A page that may turn out
  empty shows its title until it knows, not a search it then takes away.
  Switching By task and All runs keeps the rows on screen, dimmed, until the
  others come. An issue's requests no longer move down when its latest
  occurrence loads.
- Live is a choice of the one auto-refresh menu, on every page, instead of a
  switch beside it: Live, Off, 5s, 15s, 1m. Chosen, the button says "Live"
  with a pulsing light, or "Live · paused" while a record is open or the
  list is scrolled down.
- A load or a reload shows the console once, whole, and fades it in: the
  menu with its sections and the page with its lists, not piece by piece.
- A system's tiles fill their row when there is no hit rate to show.
- A trace page's tiles have no stray line under them and through their gaps,
  and are the other pages' tiles: their corners and number size. Its tabs sit
  in the page's column, the first at its left edge.
- A menu longer than the sidebar fades out at its foot instead of cutting an
  item in half.
- The Overview is one bar, the same open or folded: its numbers bold with
  their labels quiet and a rule between them, its time range at the end.
  Only its chevron turns, and nothing on it moves. A range over two days
  shows the end's date too. The tiles are smaller, on every page and the
  trace page alike.
- Tasks' Now is the Overview's bar with a light: pulsing while tasks run,
  steady with workers idle, hollow with none. Idle names the last run, how
  it ended and when, so a queue whose tasks take milliseconds still shows it
  works. Each worker says idle or how many it runs instead of a bare count.
- A narrow column's hover buttons no longer sit over its name: the name
  makes room for them and stays where it was.
- Tasks' Now table fits the page: a long worker name, arguments or error are
  cut to one line, whole on hover. Now stands over the Overview, chevron for
  chevron, busy or idle. An overview's time range is on the 24-hour clock,
  as the tables and charts are.
- The widget's pill, hover card and panel edge take their colors from the
  console's palette, in both themes, where they kept a copy of their own: a
  color changed for the console changes them too.
- The chips in dense rows (findings in the request lists, the call tree and
  the issue lists, an email's Sent or Not sent) are the console's badge in a
  compact size, as tall as a line of the row's text. A row with one is no
  taller than a row without.
- A logs table with more columns than room no longer widens the page past
  the window, cutting off the chart and squeezing Message out: its columns
  fit the room again.
- A list's auto-refresh no longer loses rows once older pages are loaded. New
  rows pushed rows out of the first page, while the older pages still began
  where it used to end, and the rows between showed nowhere.
- A time range picked on a chart (drag to zoom) rounds out to whole seconds.
  It rounded the end down, and a record or a call in the range's last second
  dropped out of the list it narrowed.
- In the console, the Request tab no longer repeats the method, URL, status
  and time the trace's own header already shows. The panel, which hides that
  header, keeps them on top of the tab.

## 0.3.7 (2026-10-19)

### Added

- Each trace in a list (`GET /api/traces`) carries its `service`.

### Changed

- With the page recording on, the panel's Follow new opens the view or the
  action a new request belongs to, once the agent has it, and stays there
  while that group's requests arrive. It used to jump to each request.
- When the requests in a tab come from more than one app, each request's row
  in the panel names its app, as the call tree does. A Next.js page and the
  API it calls can both answer `GET /projects`, and the two rows looked
  alike.

## 0.3.6 (2026-10-19)

### Changed

- In the call tree, a click on a row's chevron opens or closes the rows
  under it and nothing else. It used to select the row and open its
  details too. On a focused row the arrow keys do the same.
- The chip naming the app that served a call has the size and shape of the
  row's other chips.

### Fixed

- In the panel, the calls a page view or an action made are listed under
  it, with a tree's corner, also in the narrow list and also when the page
  records itself after the badge loaded. They were listed flat, apart from
  what made them.

## 0.3.5 (2026-10-19)

### Added

- The call tree opens the trace another app served for a call under that
  call: the app's view, queries, calls and issues. A chip names the app and
  its runtime. This works when the apps share an agent and when each project
  runs its own. A call used to show the other app's trace as one row.
- A query plan is in colour, as the statement above it. The operation stands
  out, a full scan's in the warning colour. Tables and indexes read as names,
  and the costs recede.

### Changed

- The panel's list of requests marks a request's issues with one chip and
  their count, so the path keeps its room. The chip's title names them.
- Explain and Explain analyze follow the query plan's heading. On a wide
  statement they were scrolled out of view at the far end.
- The console and the panel are 5% smaller.

### Fixed

- EXPLAIN runs a query that has no parameters, such as one with its values
  written in the SQL. It answered that the parameters were not recorded.
- In the call tree, a row with a long database alias and an issue keeps its
  call's text in view. The alias, the chip and the text ran into each other
  and into the bar.
- On the Services page, an app's calls to itself are a loop on its box. They
  were drawn as a stray line under it.

## 0.3.4 (2026-10-18)

### Fixed

- A Spring Boot app is named Spring Boot in the widget and the console, as
  the Java SDK labels it. It read "Spring", the first word of the name. A
  Spring MVC app seen through OpenTelemetry is still named Spring.

## 0.3.3 (2026-10-17)

### Fixed

- "Show N queries" on an issue scrolls to the group it opens. A group last in
  a long list used to open below the fold.
- The widget's pill shows a request's time as the console does. It read the
  time the app wrote before sending the response, so near half a millisecond
  the two could differ by one: 650 ms in the pill, 649 ms in the console.

## 0.3.2 (2026-10-17)

### Fixed

- An HTTP call that two layers of instrumentation both record, such as
  Next.js's fetch and undici under it, counts as one call. It is no longer
  reported as a duplicate of itself.

## 0.3.1 (2026-10-16)

A lighter console, and highlighted source in more languages.

### Added

- The source around an error's frame is highlighted in JavaScript,
  TypeScript, Java and Kotlin too, as in Python and Go.

### Changed

- The console's script is a fifth smaller (913 KB from 1,172 KB): SQL is
  formatted with the dialects of PostgreSQL, MySQL and SQLite only, and the
  source around a frame is highlighted by a tokenizer of the console's own,
  in place of Prism's grammars.

## 0.3.0 (2026-10-15)

Logs in their context: each record knows the spans it was written in, and
the search finds it by them. EXPLAIN in the agent's own console, run by the
app that recorded the query, and calls to another project's app followed to
its trace. Limits on one trace, and a store that keeps its issues whole.

The store's format changes: a project's local store starts empty after the
upgrade.

### Added

- `span_id:` finds the records logged in a span, and a record's details on
  the Logs page show its span, a filter away.
- A call an app of another project on this machine served shows under it in
  the call tree, opening in that project's console. Agents with a console
  say where they are in the user's cache (with a token only they and this
  user can read), and ask each other which of their traces served a call,
  by the W3C ids the call carried.
- EXPLAIN in the agent's own console: an app that says it can (in its
  hello) runs a recorded query's EXPLAIN on its database when the agent asks
  it, down the connection it sends its traces on. The agent writes the
  statement and reads the plan from the rows, for every SDK alike, and the
  console offers Explain once such an app is connected.
- `span:` finds traces by any of their spans' names, a view, a template or
  the app's own block, with `*` wildcards. Its hints name the spans that
  aren't calls (those have `call:`, `db:` and the rest).
- The agent stores a trace with at most 2,000 spans and 1,000 log records,
  whatever sent it: an SDK without limits of its own or OpenTelemetry. Its
  earliest spans are kept, each with its parent, and its first records. The
  Request tab says how many went (`tracepanel.dropped_spans`, `_logs`).
- A stored trace says when the agent received it (`received`): the Request
  tab says when the app's clock is off this machine's.
- A group's page picks its period, from the same presets and range as a
  list's Time, or by dragging over its calls chart.
- Tasks' System menu offers what ran this project's tasks (Celery, RQ,
  Spring's @Async, a RabbitMQ or Kafka listener), not Python's list.
- Logs: a record a task or a job wrote is found by its name, with the Task
  and Job filters or `task:` and `job:`, and `kind:` finds the records of
  each kind of trace. A task's record says it was a task's, with a button
  for every run of it, and opens the task.
- A search chip can be changed: click it, and it goes back into the box as
  text, Enter makes it a chip again.
- Logs know where in the work they were logged: each record keeps the span
  it was written in and the spans around it. `in:kafka`, `in:sql` or
  `in:view` finds the records logged inside such a call, `span:` inside a
  span by its name, and a record's details show the chain, each step a
  click away. `template:` finds every record written from the same message.
- A call's details in the call tree start with its fields in its system's
  words: a Kafka publish's topic, partition and offset, a RabbitMQ queue or
  exchange and routing key, a Redis command's key, a gRPC call's service and
  method. Every attribute follows, as recorded.
- A request's Request tab lists its own fields first and the traces linked
  to it after them, alike ones as one row: 36 deliveries to one listener are
  `×36`, with how many failed.

### Fixed

- A record's attributes came in another order on the Logs page than in its
  trace (the store keeps them sorted by name). Both list them the same way:
  where it was logged first, then its thread and template, its extra fields
  last.
- A record shows where it was logged, its code, thread, template and extra
  fields: picked in the call tree, or opened by a click on it in a trace's
  Logs tab, which shows it as the call tree does.
- A trace's Logs tab overlapped a record's time and level once the time was
  a clock. The line between the call tree and its pane runs down the whole
  view, however few the rows.
- A span whose parent never reached the agent (cut by a limit, lost on the
  way) was missing from the call tree: it shows under the request.
- An issue whose requests rotation removed pointed at a latest trace that
  was gone, and its page showed it as not found. An issue still counts
  every time it happened (its occurrences and first seen stay), its latest
  trace is the newest still stored, and with none left its page says they
  were rotated out. Links to the traces removed go with them.
- A group with one call, or calls a moment apart, gets a time axis of 10
  minutes, not one moment repeated.
- The services map shows whole, its lines' bends included: it scrolls only
  sideways, and a line routed around the boxes is inside the diagram.
- Stat tiles that don't fit one row split into two even ones, never one
  tile alone on the second.
- Enter in the search box took the first suggestion, not what was typed:
  `logger:org` became the first of the loggers starting with org. Enter
  takes what was typed, a suggestion only when the arrows picked one, and
  Tab the first. Typing the start of several values suggests all of them
  first, with a wildcard (`logger:org*`).
- A filter's menu found nothing when its key was typed in its box too
  (`logger:org` in the Logger menu).
- Typing a filter into the search box with pauses (`logger:o`) could empty
  it: the page took a search that matched nothing for an empty store and
  replaced the box. A filter still being typed stays out of the search.
- The logs' Route menu offers the routes whose requests logged anything,
  not every route. A filter's menu has one Clear.
- Emails is listed only once the app has sent one: only some frameworks
  send them through what an SDK records.
- The console asks what the backend behind it can do (`api/capabilities`):
  Explain shows only where EXPLAIN runs (the app serving the console, or a
  connected app that runs it for the agent), the user switcher only where
  the app can switch users (Django). Nothing asks for what can't answer.
- A stack's frames with no source are one line each, with nothing to open.
- A trace's Logs tab shows when each record was logged (14:03:21.146), the
  time since the request started on hover. The logs and emails lists name
  their last column Source and Sent from: a task's or a job's, not only a
  request's.

## 0.2.0 (2026-10-14)

Pages: what users do in a browser, each view and action over the requests it
made, in the console and in the panel. Apps in many more languages and
frameworks, the JVM's first.

### Added

- A Pages section in the console: each page a browser viewed, then what users
  did on it. A view is the page's load or an SPA's route change. An action is a
  click or a submit that called the API (`click "Save"`), or background calls
  nobody started. Each row has its count, failures, time and the calls it made
  to the API, opens its own page, and `page:` searches them. A trace of kind
  `page` comes from the browser: tracepanel-js records a page's views and
  actions with their `fetch()` calls, errors and console, and sends them to the
  console's address, `POST /api/ingest`, as an SDK sends its traces. A dev
  server (Vite's plugin) serves that address on the page's origin. The console
  takes JSON only, so a page on another site can't send to it.

- The panel lists what the user did in the browser when tracepanel-js
  records the page: each view and action (`click "Save"`) is a row, its
  requests under it, and opens with its calls, errors and console. Before
  the page's first request, the pill shows its view and load time, as it
  shows a server page's own load, and the runtime's mark it learned in the
  tab.

- A browser app in Services: its row opens Pages, the map draws its work as
  coming from Users, and `role:browser` finds it. An app recorded in the browser
  is labelled Browser.

- Apps in more languages and frameworks in the console, the panel and the
  services map. Java by its release (`Java 21 · Spring Boot 4.1`, `Java 8` for
  1.8) and Kotlin by Kotlin's own version. OpenTelemetry's other languages read
  as people write them (.NET, C++, PHP, Ruby, Rust, Swift, Erlang, and Deno by
  its runtime). Marks for Spring, Ktor, Quarkus, Rails, Laravel, Symfony,
  ASP.NET Core, Phoenix, Actix Web, Rocket, Vapor, Fastify, Koa, Hono, Gin,
  aiohttp and Falcon, and for those languages. A trace that comes over OTLP is
  labelled with its framework from the instrumentation that recorded it: these,
  and Micronaut, Vert.x, Javalin, Helidon, Play, Starlette, Tornado, Pyramid,
  hapi, Echo, Fiber, Sinatra, Slim and Axum.

### Changed

- The panel, the console and the services map show the mark of a Node.js
  app's framework: Express, NestJS, Next.js, Nuxt, or Node.js or Bun for a
  plain server. An app the JavaScript SDK traces is labelled Node 26 or Bun
  1.3, not by OpenTelemetry's language name, nodejs.
- A trace's SQL tab is named **DB**: the tabs fit on a narrower panel.
- Search reads a quote escaped inside a quoted value (`name:"/ › click
  \"Save\""`): an action's page, named after a button, lists its calls.
- The page widget shows the framework of the app that answered a page's
  calls when the page's server didn't name one (an SPA from a dev server),
  and the panel names a Node.js trace's runtime Node, not Nodejs.
- The console refreshes every 15 seconds by default, not every 5. A choice
  you made in its refresh menu stays.
- Before a page makes its first traced request (an SPA from a dev server),
  the widget's pill says "Waiting for requests", not `GET /` at 0 ms.
- An error's local variables line up: the names take the width of the
  longest one, not a third of the frame.
- Pages leads the entry points in the sidebar: work comes in from the browser,
  then its requests, then what they start.
- A view's or an action's trace is headed by what was done on which page (CLICK
  "Save" · /books), not by its path's first word.
- A span's attribute values wrap at spaces first, and the mono ones are the size
  of the text beside them.
- The services map's entries have a mark: a globe for Clients, a terminal for
  CLI · cron, people for Users.

### Fixed

- An app's runtime in Services and on the map is its latest trace's. After an
  upgrade it read the largest version string instead (Spring Boot 4.9 over
  4.10, Java 8 over 21), and could take the language and the framework from
  different traces. An upgraded app stays one app, as before.

- The page widget's text on a page that isn't in UTF-8: its arrows and dots
  came out garbled, as the agent served `widget.min.js` without a charset and
  the page read it in its own encoding. The agent names UTF-8 for every text
  file it serves now.

## 0.1.1 (2026-10-13)

### Changed

- The Services map fits the width it has until you pick a zoom yourself: a
  project with several apps no longer opens with its diagram cut off on the
  right.
- The Share dialog says what a file without values keeps: the trace's
  shape, timings and issues.
- The Issues page and the API describe the issues as they are now: N+1 and
  duplicate calls, slow queries and calls, blocking calls, transactions.
- The README and the PyPI page install with `pip install tracepanel`, with
  no `--pre`.

## 0.1.0 (2026-10-13)

### Added

- An RPC section in the console: the calls the app served over gRPC and
  other RPC systems, by method (`helloworld.Greeter/SayHello`), with calls,
  failures, p95 and a page per method, as the other entry points have. An
  OTLP root server span with `rpc.system` is a trace of the new kind `rpc`,
  named `Service/Method`, with `rpc.*` attributes. `GET /api/rpc` lists the
  methods, `/api/counts` counts them, and `rpc:` and `system:` search them.
- A new issue, `slow-call`: a datastore query (MongoDB, Elasticsearch,
  DynamoDB, Cassandra and the like) over `slow_sql_ms`, or an RPC call such
  as gRPC over `slow_http_ms`, which was a `slow-http` until now. A slow
  MongoDB query's hint names the index its filter and sort need, as the
  shell creates it (`db.users.createIndex({"email": 1})`): without one,
  MongoDB reads the whole collection (COLLSCAN in `explain()`).
- Share a trace as one HTML file. **Share** on a trace's page in the console,
  or its icon in the panel's bar, downloads the console itself with the trace
  and the traces linked to it inside: it opens in any browser, read-only, with
  no agent and no network (about 0.7 MB: the console inside is gzipped), for a
  teammate, a pull request or a bug report. By default it leaves out what
  stays local on the way to Tracepanel Cloud: query parameters, email bodies,
  a user's name and email, log fields and the local variables of errors.
  **Include values** keeps them, with the plans of slow queries. The agent
  serves the data at `GET /api/snapshot/{id}`.
- A new issue, `large-result`: a SELECT with no LIMIT that returned
  `large_result_rows` rows or more (1000 by default), as the SDK counts what
  was fetched (`db.response.returned_rows`, OpenTelemetry's name for it, which
  the OpenTelemetry mapping keeps). The hint says how to page or stream it.
- A slow query whose LIKE pattern starts with `%` (Django's `contains` and
  `icontains`) says why no index helps, and what to do instead: match the
  start, or a trigram index or full-text search.
- Two new issues. `queue-wait`: a task that waited in its queue longer
  than `queue_wait_ms` (1 s by default) before a worker took it, a sign the
  workers are all busy. `blocking-call`: SQL, an HTTP call, Redis or a cache
  call made synchronously on an event loop's thread (the SDK marks it), which
  makes every other request on the loop wait. One issue per place in the
  code, once its calls cost 5 ms together, with what to use instead.
- The agent takes OpenTelemetry spans over OTLP/HTTP (`--otlp`, by default
  127.0.0.1:4318, where exporters send them unless told otherwise), protobuf
  or JSON, gzipped or not. A service exporting with any OpenTelemetry SDK
  shows in the console with no Tracepanel SDK: each service's work for one
  request, task or command is a trace, its spans mapped by the semantic
  conventions and analyzed as an SDK's. A port in use is said and skipped.
- A trace links to the trace in another app that its call reached, by the
  W3C trace context the call carried: `called_by` on one, `calls` on the
  other, and the call tree shows the reached app's trace under the call. The
  architecture diagram draws an arrow from app to app in place of the
  server the caller saw (its HTTP host), and an app only other apps call
  has no clients arrow. `/api/services` lists these app links.
- Tiles above a system's page sum up its calls, all of them and with the
  page's filters: how many and in how many requests, their time and p95, how
  many per request (up to the most in one), how many failed (a click shows
  them), and a cache's hit rate. `/api/calls/summary` answers them.
- The Services page draws the project's architecture from its calls: where
  work comes in, the apps' roles framed by project, the servers they call,
  and an arrow per call, laid out left to right in layers (dagre), so a
  broker sits between the app that enqueues and the worker that takes.
  Arrows are thicker for more calls and red with failures, and one opens
  its traces. A box opens where its calls are listed, and hovering it brings
  out its arrows. "Copy as Mermaid" puts the same diagram on the clipboard
  for a README or an issue. A zoom is kept across visits, and the table
  below keeps the numbers.
- The services diagram and table show one card per server (its address and
  port), however many ways the app uses it: Redis as a datastore and as a
  cache backend is one card, "Cache redis · Database 1". Its calls are the
  server's: a cache's commands to Redis count once.
- Spans an OpenTelemetry instrumentation recorded are mapped by the agent,
  from the semantic conventions (older and current attribute names alike),
  so every SDK can send them as they are (kind `otel`). SQL becomes a query
  with its fingerprint and parameters, whichever form the instrumentation
  records them in, and gets the same issues as an SDK's own. So do Redis, HTTP
  calls and gRPC. MongoDB, Elasticsearch and OpenSearch, Cassandra, DynamoDB,
  Memcached, Kafka, RabbitMQ and SQS get a span kind each. A database, broker
  or RPC system the agent doesn't know gets its family's kind (`db`,
  `messaging`, `rpc`) under its own name, so it is never lost.
- One model for every call to another system: SQL, Redis, a cache,
  datastores, brokers, RPC and HTTP. Each system the app called gets a page,
  with the same columns and filters (time, target, operation, failed), and
  issues by its family's rules: N+1 and duplicates for any datastore or RPC
  system, a publish per item for a broker. A new system needs no code.
- The MCP tool `list_calls` lists the calls to any system (`system:redis`,
  `system:sql`) with the key `call:` finds their traces by.
- A trace has a tab for each list a request is most often opened for:
  Database (SQL with its plans), Cache, HTTP calls and Logs, each when the
  request has any. The calls to other systems (Redis used directly,
  MongoDB, a broker) are in the call tree, and the console has a page for
  each. A tile per system shows its calls and time. The Mail tab is gone:
  an email is in the call tree, and the Emails page lists them all.
- The call tree's details pane can be resized: drag its edge, or focus it
  and use the arrow keys. The width is kept, and a double click restores the
  default.
- The call tree's time breakdown and its filters are one row: a share of
  the time with rows in the tree (Database, Templates, Cache…) is a filter
  chip with their count, and Logs, Errors and the other filters follow it.

### Changed

- Repeats of a system's calls get that system's way to batch them: `$in` or
  `$lookup` for MongoDB, `_mget` and `_msearch` for Elasticsearch,
  `BatchGetItem` for DynamoDB, `SendMessageBatch` for SQS, a single flush for
  Kafka, confirms waited for once for RabbitMQ. Other systems keep their
  family's hint.
- A datastore call (MongoDB, Elasticsearch and the like) can keep its
  values apart from its statement, as SQL does: with `db.params_hash` on
  the span, two calls are the same only with the same values too. An SDK
  then puts the query's shape in `db.statement` and its values in
  `db.params`, which stay on this machine.
- Finding a trace's issues costs half what it did: the issues go into its
  document without parsing the whole document into a tree and writing it out
  again, which cost three times the analysis itself (Django's N+1 example:
  928 µs, now 413 µs).
- The console's lists read less. The calls lists (Database, Redis, Cache,
  HTTP and the other systems) count calls from one index, without reading the
  table: on 500 traces, 52 ms became 10 ms. The Services page, and the pages
  that group traces by an attribute (tasks, GraphQL, commands, WebSockets),
  read a trace's attributes from a column of their own rather than from its
  whole document: Services went from 65 ms to 2 ms.
- The store's format is version 19 (a trace's `attrs` column). The agent
  starts a new store file. The traces in the old one aren't carried over.
- Writing traces costs less. Each insert is prepared once rather than for
  every row, and a new trace no longer looks for rows of an earlier copy of
  itself. Rotating a full store deletes the oldest traces' rows by their ids,
  instead of reading every row of every table to find them. 200 traces into a
  store at its 2,000: 552 ms, now 210 ms.
- The store's format is now version 18: one table of calls in place of the
  tables for queries, HTTP calls, Redis and cache calls. A store from an
  earlier version is left as it is, and the agent starts a new, empty one.
- System pages live at `#/calls/<system>`, and `/api/calls?system=` lists any
  system's calls. `/api/queries`, `/api/redis` and `/api/cache` are gone, and
  `/api/calls` answers for every system, not only HTTP.
- The trace search takes `call:<key>` for a call to any system, SQL included.
  `query:`, `redis_call:` and `cache_call:` are gone.
- The MCP tool `list_queries` is now `list_calls`.
- `/api/counts` lists the systems with calls (`sections.systems`) in place of
  the `calls`, `redis` and `cache` flags, and `/api/values` gives each
  system's targets and operations in place of `host`, `redis` and `cache`.

### Fixed

- The panel no longer blinks through an empty pane when a new request
  arrives: the request on screen stays until the next one is loaded.
- The search palette's Go to lists every system's page, as the sidebar does,
  and the sidebar's list scrolls when it is taller than the window.
- The divider between the call tree and its details runs the full height.
- A trace received twice (sent again with late spans) counted its queries,
  calls and services twice.

## 0.0.1a2 (2026-10-12)

### Added

- The agent is on npm too, as `@tracepanel/agent`: `npx tracepanel-agent`
  runs the same binaries as the PyPI wheels, one package per platform.
- Redis is a span kind of its own, `redis`: a datastore, not a cache. A
  cache operation (`cache`, from any cache library) is a span of its own too,
  with its Redis commands as children when its backend is Redis. Issues are
  found on the layer they are fixed on: a cache N+1 on the cache operations,
  not again on their Redis commands.
- Outgoing HTTP calls, Redis commands and cache operations get the same
  analysis as SQL. Calls a loop makes to one endpoint
  (`GET api.example.com/users/{id}`) or one key pattern (`user:{id}`) are an
  N+1. The same read made twice is a duplicate. An HTTP call slower than
  `slow_http_ms` (500 ms by default) is a new issue, `slow-http`. Repeated Redis
  commands and cache operations are an issue only when they cost
  `n_plus_one_min_ms` (5 ms by default) together, by their median call: an
  in-memory store answers in a fraction of a millisecond.
- Three data pages next to Database: Redis, Cache and HTTP calls. Each lists
  what the app called, grouped by key pattern or endpoint, with the same
  columns (calls, requests, most in one request, failures, total and slowest
  time) and the same filters (time, where to, operation, failed). Redis also
  says what sent a command (the app, a cache, a task queue), and Cache its hit
  rate. Each shows in the sidebar once the app has used it, and links to the
  requests that made the call.
- Database gets the same filters: `op:` (SELECT, INSERT…) and `failed:`.
- In a trace: an HTTP calls tab, tiles with the Redis commands and HTTP calls,
  lanes on the timeline, "Redis" and "External calls" in the time breakdown (a
  cache's Redis commands count as Cache), and similar calls folded into one
  row of the call tree, like queries.

### Changed

- The store's format is now version 16. A store from an earlier version is
  left as it is, and the agent starts a new, empty one.

## 0.0.1a1 (2026-10-12)

The first release of the Tracepanel agent. It is an alpha: the store format
and the protocol can still change between versions.

### Added

- The agent receives the traces and logs of a project's processes over a
  local socket, or over TCP with `--listen tcp:HOST:PORT` (the default on
  Windows). There is one agent per project. The first trace starts it, and it
  exits after 30 minutes unused.
- It finds N+1 queries, duplicate and slow SQL, long transactions, work done
  inside a transaction, htmx mistakes and errors. Each issue names the line of
  code it comes from and the fix for the ORM in use.
- It keeps the newest traces in `.tracepanel/` in the project, and serves the
  panel, the console and their API on `127.0.0.1`. Several apps can share one
  store, and the console shows one app or all of them.
- The panel on your pages: a badge with the request's status, time, queries
  and issues, and a hover card. A click opens the panel, docked at the bottom
  or on the right. It lists every request the page made, `fetch()` calls
  included, each with its call tree, SQL, issues and logs. The call tree's
  details open beside a wide tree and under the row in a narrow one.
- The console at `/__tracepanel__/`: HTTP endpoints, GraphQL operations,
  background tasks, commands and WebSockets, the services an app calls, SQL,
  logs, emails, errors and issues, with charts over time. One search covers all
  of them, with filters such as `route:`, `status:`, `level>=warning` or
  `extra.order_id:42`.
- Logs, each line linked to the request, job or command that wrote it.
- `tracepanel-agent mcp` gives AI coding agents the traces over MCP: recent
  traces, one trace in a few lines, the next trace that matches, and a
  comparison of two traces. SQL parameters and local variables stay out unless
  you pass `--values`.
- Wheels for Linux (x86_64, arm64, armv7, armv6, i686, ppc64le, s390x,
  riscv64, glibc and musl), macOS (Apple silicon and Intel) and Windows
  (x86_64, x86, arm64), and an sdist for other platforms.
- The license is the Functional Source License (FSL-1.1-ALv2). This version
  becomes Apache License 2.0 two years after its release.
