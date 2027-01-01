# Chapter 24. Building a web service

A command-line tool runs once and exits. A web service starts and keeps
answering, many requests at a time, until someone stops it. This chapter
builds a small one: a JSON API for notes, with the four operations most
services begin with, list, read, create and delete:

```text
GET    /api/notes        a page of notes: {"items": […], "next": "…"}
POST   /api/notes        create one from {"title": "…"}; 201 and its location
GET    /api/notes/:id    one note, or 404
DELETE /api/notes/:id    remove it; 204, or 404
```

The previous chapter's habits carry over: decide in values, keep the outside
world behind a role, test without the real thing. What is new is
concurrency. Requests overlap, so state shared between them needs an owner
(Section 25.9), and every endpoint is an `async` action (Chapter 20). The
chapter builds the service over memory first, then puts PostgreSQL behind
the same role without touching a line of the API.

## 24.1 What a service is made of

HTTP is a protocol of messages. A request carries a method, a target, header
fields and perhaps a body; a response carries a status, header fields and
perhaps a body [@rfc9110]. A service is a function from requests to
responses that keeps some state between them. The standard library's
`web` module gives that function a shape with four parts, each of them a
value:

- **A route table** (`WebRoutes`) says which method and path reach which
  endpoint. It is declared, like `cli`'s commands in Chapter 23, and
  it is checked when it is built: two routes for the same method with the same shape are refused,
  a known path with the wrong method answers 405 with `Allow`, and `HEAD`
  falls back to `GET` when no `HEAD` route applies.
- **An endpoint** is any bound action of type
  `async (WebRequest) is Responding`. A controller object keeps its
  dependencies in its fields and offers one action per operation.
- **A request** (`WebRequest`) gives the route parameters, the query, the
  header fields and a body read under a byte limit, each typed.
- **A reply** is a value that knows how to become a response:
  `JsonReply`, `CreatedReply`, `NoContentReply`, `TextReply` and others, each
  with the defaults of its kind.

The server itself (`web/app`) binds the table to an address and serves it.
It is the only part that touches the network, and the tests in this chapter
never start it.

## 24.2 The service

The notes service is one module. Its parts are shown together, then taken
one at a time.

{{example:notes/api}}

- **`Note`** is a value with an identifier and a title, and knows its JSON
  form.
- **`NoteStore`** is the role for storage. The API depends on the role, so
  memory today and a database tomorrow are two implementations of one
  contract (Section 25.5). Its actions are `async`, because a database
  answers later; Section 24.9 shows that doer.
- **`StoreRefusal`** is what a store may refuse: a title that is already
  taken. The store knows the rule; it does not know HTTP.
- **`MemoryStore`** keeps every note in one `Shelf` value inside an `Atomic`.
  Section 24.8 explains why it is built that way.
- **`NotesApi`** is the controller. Each endpoint reads what it needs from
  the request, asks the store, and returns a reply.
- **`StoreRefusals`** is an exception scope: it turns the store's refusals
  into statuses (Section 24.6).
- **`NotesService.routes()`** is the route table: one place that says which
  URL reaches which action. `Scope("/api", …)` writes the prefix once, and
  `Resource` writes a path once for several methods.

## 24.3 Endpoints

An endpoint reads the request through typed accessors.
`request.path().int("id")` reads the `:id` of the pattern as an `int`; a value
that is not a number is answered 400 by the framework before the endpoint
continues, so `/api/notes/seven` never reaches the store. The query and the
header fields read the same way. A parameter that may be absent is read with
`maybe`, which gives a `Maybe` (Chapter 7), so a default is one `else`:
`request.query().maybe("limit").int() else 20`. Absent means the default;
present but malformed, `?limit=many`, is still a 400. The endpoint never sees
a string where it asked for a number.

The body is read with a limit: `await request.json(4096)` accepts at most
4096 bytes, and `request.json()` at most one megabyte. It requires a JSON
media type and parses the document at once. A
body that is too large is a 413, a body of the wrong type a 415, a syntax
error a 400, and a member that is missing or of the wrong kind, read later
from the returned `RequestJson`, a 422 that names the JSON pointer. None of
these needs a line in the endpoint. A form reads the same way: `await
request.form()` gives its fields, `form.text("title")`, and a missing one is a
422 that names it. Reading without a limit is not offered:
a service that accepts any body accepts a body larger than its memory.

Replies are values. `JsonReply(value:)` is 200 with `application/json`;
`CreatedReply(location:, value:)` is 201 with a `Location` field and the new
resource; `NoContentReply()` is 204 with no body at all. Each takes only what
differs from its defaults, so an endpoint states its outcome and not the
framing. A reply cannot be inconsistent: `TextReply(text: "", status:
Status.no_content)` is refused with `InvalidArgument`, because a 204 cannot
carry a body, even an empty one. `NoContentReply` is the way to say
"nothing".

An endpoint ends with one reply or one thrown error, and nothing in between
writes to the network. `add` is typical: read the body, check the title,
ask the store, answer 201. It has no status codes for the body's own
failures, no header handling and no serialisation code, because each of
those belongs to a value that already knows it.

## 24.4 Lists come in pages

A list endpoint that returns every note works on the first day and fails
on a later one, when a client asks for a hundred thousand notes and the
service builds the whole answer in memory. A list in an API is therefore a
page: some items, and a way to ask for the ones after them.

There are two common ways to say "the ones after them". An *offset* page asks
for "items 40 to 59": `?offset=40&limit=20`. It is easy to write and has two
faults. A note created or deleted before position 40 while the client reads
shifts every later item by one, so the client sees one note twice or misses
one. And a database answers an offset by reading and throwing away the first
forty rows, so every page reads all the pages before it. A *keyset* page,
also called a cursor page, asks for "items after the last one I saw":
`?after=40&limit=20`, where 40 is the identifier of the previous page's last
note. Creations and deletions elsewhere in the list do not move it, and a
database answers it from the index on the key, reading only the page's own
rows.

`NotesApi.list` is a keyset page:

- `after` and `limit` come from the query, with defaults `0` and `20`. A
  `limit` outside 1..100 is a 400; a service sets its own upper bound,
  because a client that may ask for any number of items may ask for all of
  them.
- The endpoint asks the store for `limit + 1` notes. If it gets more than
  `limit`, there is a next page, and the extra note is not shown; this costs
  one item and saves a second query that would count.
- The answer is `{"items": […]}`, plus `"next": "/api/notes?after=2&limit=2"`
  when there is a next page. The client follows the link it was given and
  never builds one. When `next` is absent, the list is over.

The order is the store's, and it must be stable. `MemoryStore.after` filters
and takes from `notes().values()`, which is in identifier order because a map
keeps its keys sorted (Section 8.3): iteration order never depends on
hashing or on the order of insertion, so two calls with the same `after` see
the same sequence. A store over a database writes the same contract as
`ORDER BY id`.

The cursor here is the identifier itself, which is fine for a list ordered
by identifier. A list ordered by something else, a date or a title, needs a
cursor that carries every key of the order, and services usually make it
opaque (an encoded token) so that clients cannot build one by hand. The
endpoint changes; the shape, items plus a link, does not.

## 24.5 Failures become statuses

A service has the same three kinds of failure as a tool (Section 23.5), and
HTTP gives each a place.

**The client's mistakes** are 4xx statuses. An endpoint states its own with
`throw Exception.status(404, "no note 9")`, and `confirm … else throw`
turns a precondition into one (`confirm await store.removed(id) else throw
…`). The framework answers a thrown `Exception` with a problem-details body,
RFC 9457's standard JSON form for errors [@rfc9457]:

```text
HTTP/1.1 404 Not Found
Content-Type: application/problem+json

{"type":"about:blank","title":"Not Found","status":404,"detail":"no note 9"}
```

Clients get one shape for every error, and the `detail` goes to them, so it
must never carry internal diagnostics.

**Translated failures** of the layers below are the subject of the next
section: the store refuses in its own terms, and an exception scope turns
the refusal into a status.

**Bugs** are not caught. Any other error reaches the server, which answers
500 without a body (over HTTP/1.1 with `Connection: close`, closing the
connection; HTTP/2 has no such field). The client learns that the
request failed and nothing about why, which is both the safe answer and the
honest one. A failure of the database itself or a lost connection takes the
same path: it is not the client's mistake, and nothing the client could
change would fix it. A timeout is answered alike, with another status: a
`TimedOut` that leaves the endpoint gets 503 Service Unavailable, the answer
the server also gives when its own deadline for the handler runs out.

## 24.6 Exception scopes

The store refuses a duplicate title with `StoreRefusal.duplicate(title)`,
an error of its own. It could have thrown `Exception.status(409, …)`
directly, and it would have been wrong to: a store that speaks HTTP cannot
be used by a command-line import tool, and every other caller would have to
know that 409 means "taken". The refusal belongs to the store; the status
belongs to the service.

The translation is an object that does `ExceptionScope`. Its one action,
`scoped`, receives the request and the endpoint, runs the endpoint, and
answers what it throws:

```typescript okkama
object StoreRefusals does ExceptionScope {
    StoreRefusals();

    async scoped(request is WebRequest, endpoint is async (WebRequest) is Responding) is Responding {
        let reply is Responding = try {
            await endpoint(request);
        }
        catch StoreRefusal.duplicate(title) {
            ProblemReply(status: Status.conflict, detail: "a note titled '" + title + "' exists");
        };
        reply;
    }
}
```

The table gives it a place: `Scope("/api", StoreRefusals(), …)` puts it
around every route of the scope. A scope can sit on the whole table or on a
`Scope`, at the level where its errors can occur, and the rules are the ones
of Section 10.12's boundary:

- **It catches what it knows.** `StoreRefusals` names one case of one enum.
  Every other error passes outwards unchanged, to the next scope or to the
  framework.
- **Outer before inner.** The levels nest outer before inner: the table,
  each `Scope`, the `Resource`. Within one level its arounds come first, in
  the order they are written, and its exception scope stands inside them,
  nearer the endpoint. An error thrown by the endpoint meets the innermost
  scope first.
- **The framework is last.** After every scope has had its chance, the
  framework answers a thrown `Exception` with its problem reply, and lets
  anything else reach the server's 500.

A scope answers with a reply, `ProblemReply(status:, detail:)` here, which
gives the same RFC 9457 body as a thrown `Exception`. It could also throw
`Exception.status(409, …)` and let the framework answer; the reply is more
direct, and it lets a scope add header fields, a `Retry-After` for a quota
for example.

The test that checks it is a client's test: post the same title twice and
read a 409 with the problem's `detail`. When Section 24.9 replaces the store,
the refusal comes from a database constraint instead of a scan, and this
scope and this test stay as they are.

## 24.7 Code around endpoints

Some concerns belong to every request rather than to one endpoint: an access
log, authentication, a maintenance switch, headers that every reply carries.
`web` puts them in the table with `Around`, at the level they apply
to: the whole table, a `Scope`, or a `Resource`. An around is any object that
does `Surrounding`: it receives the request and the rest of the chain as
`inner`, and may call it, work with its reply, or answer by itself.

What an endpoint throws reaches the arounds as a reply already: the one an
exception scope of the table made for it, on whatever level the scope stands,
or else the problem reply of an `Exception`. So an around sees the reply the
client gets, and adding an around anywhere never takes an error away from a
scope. The price is small: a scope outside an inner around meets a failed
request twice, first the error and then the reply made of it, which is one
more reason for a scope to translate errors and do nothing else. An error no
scope knows passes through the arounds on its way out: `await inner(request)`
throws it, and an around may catch it, record it and throw it on. The
server's 500 is made after the whole chain, so no around sees that reply;
an around that counts failed requests counts the errors.

For request logging, pass the application's `Logger` as
`WebApplication(routes: routes, logger: log)`. It logs every request,
including 404s and fallbacks, at info: `GET /notes?limit=5 200 0.412 ms`.
The client address is the `address` field; elapsed time uses the application's
`clock`. The line is written when the server reports how the exchange ended
on the wire, so it says what the client got, not what the handler returned.
An `Exception` the routes answer keeps its status at info. An error that
leaves the routes, an `Exception` that escapes them included, is logged at
error with its cause attached and the status the server answered it with,
then propagates: 500, or 503 for a `TimedOut` or a handler that the server's
own deadline cancelled, and over HTTP/1.1 the server's own statuses for a
broken or too large request (400, 408, 413, 431). When no whole response
went out, the `end` field says how the exchange ended: `cut` when the
response began and did not finish, `reset` when an HTTP/2 stream was reset
without a status, `dropped` when nothing went out at all, for example
because the client went away, and `shutdown` when the server stopped before
it answered; the status is then `-`. A request that the server cut off as it
stopped is no failure of the handler: its line stays at info and names no
cause. Without `logger:`, the
application logs nothing. `AccessLog` remains available for an explicit text
destination or a route-local log, keeping its address-first format.
`WebTestClient(application)` tests the application's logging without sockets.

The standard library also brings `BearerAuth` and `Cors`. The example below
makes reading public and changing guarded, and adds its own around:

{{example:24-guarded-tests}}

- `Around(BearerAuth(token: …))` sits on the inner `Scope("/notes", …)` that
  holds only `POST` and `DELETE`, so the `GET` routes beside it are untouched.
  A request without `Authorization: Bearer s3cret` gets 401 with
  `WWW-Authenticate: Bearer`; the token is compared in constant time.
- `Maintenance` is the application's own around. While its switch is on it
  answers 503 itself and never calls `inner`, so no endpoint runs. The switch
  is an `Atomic<bool>`: an operator can flip it from another task, and every
  request sees one consistent value.
- Arounds run outer before inner, in the order they are written, so
  maintenance is decided before authentication, and authentication before
  the endpoint.

An around and an exception scope look alike and differ in what they see. An
around sees every request and every reply, including the problem reply of an
`Exception` thrown further in; an exception scope sees only the errors that
an endpoint throws, and only the ones it names. Logging and authentication
are arounds; translating a layer's errors is a scope.

An around at the top of the table also learns which route matched:
`request.route()` is a `WebRoute`, `template("/notes/:id")` with every
`Scope` and `Resource` prefix, or `fallback` for a request no route matched.
Metrics and traces label by it rather than by the path, so `/notes/7` and
`/notes/8` count as one series. Requests the table answers before any chain
(405, a malformed path, the redirect to a declared final slash) pass no
around at all.

An around is where cross-cutting code goes, and only there. An endpoint that
checks a token itself, or writes its own log line, is the "same `defer` around
every use" smell of Section 25.7 in HTTP form.

## 24.8 State shared between requests

Requests are served concurrently, so the store is shared by every task that
serves a request. Okkama does not let objects change in place, and a `Cell`
cannot cross into async code (Section 25.9). That leaves two shapes: an
owner task that receives messages, or an `Atomic`, one value that tasks
share and replace whole.

`MemoryStore` uses an `Atomic`, and keeps everything it owns in one value,
`Shelf`: the next identifier and the map of notes. Adding a note reads the
shelf, checks that the title is free, builds a new shelf with the note
added, and publishes it with `compare_and_replace(expected:, revised:)`,
which succeeds when the current value is structurally equal to `expected`.
If it differs, the loop reads again and decides again. Deleting works the same way. Each
operation is one atomic publication of a complete, consistent value, so a
reader never sees a note without its identifier counted, and two concurrent
creations never get the same identifier.

The check and the publication are one decision. If `added` checked the title
against one shelf and published against another, two requests with the same
title could both pass the check. Because the check is inside the loop, a
retry checks again against the shelf it will publish over, and the rule
"titles are unique" holds for every value that is ever published.

When does the retry actually happen? Section 20.3 says that the code of a
task between suspension points runs without another task interleaving, except
when it explicitly starts another task, for example with `spawn`.
`MemoryStore.added` is `async` but never awaits, so two requests cannot
interleave inside it, and as written its loop always succeeds the first time. The
loop is there for the version that waits: a store that asks a spam filter
about the title between reading the shelf and publishing has a suspension
point in the middle, other requests run there, and `compare_and_replace` is
what notices that the shelf moved. The loop costs one comparison when it
succeeds, and it keeps the store correct under a change that nobody will
remember to review for concurrency.

The owner-task shape of Section 25.9 suits stores that do slow work in
order, such as appending to a file. A store that already lives elsewhere,
a database, needs neither: it is a role whose implementation sends queries,
and the database is the owner.

## 24.9 A database behind the role

`NoteStore` was written for this moment. A store over PostgreSQL is another
doer of the same role, in a module of its own:

{{example:notes/postgres}}

- **It holds a pool, not a connection.** `DbPool` (`db/pool`) hands out
  connections and takes them back. A statement asked of the pool itself, as
  here, takes one for as long as it runs. Requests run concurrently, and one
  connection runs one statement at a time, so a store that held one
  connection would refuse every request that came while another was at work.
- **It does not know that it is a pool.** The field is a `DbExecuting`, the
  role of whatever runs statements: the pool, one connection, or an open
  transaction. A test can run the store inside a transaction and roll it
  back.
- **Parameters are never SQL text.** `$1` and `$2` are PostgreSQL's
  placeholders, and the values travel separately, as `DbInteger(id)` and
  `DbText(title)`. A title such as `'); DROP TABLE notes; --` is a strange
  note and nothing more.
- **The database decides uniqueness.** The table declares `title` `UNIQUE`,
  and an insert of a taken title fails with SQLSTATE 23505, which the driver
  reports as `DbError.failed` with that code. `added` catches it, throws
  the role's `StoreRefusal.duplicate`, and rethrows every other failure with
  a bare `throw;` (Section 10.6). There is no read-then-write, and no race
  between two servers: the constraint is checked where the data lives.
- **Pages come from the index.** `WHERE id > $1 ORDER BY id LIMIT $2` is the
  keyset page of Section 24.4 in SQL. With the primary key's index, the
  thousandth page can seek to its starting key rather than discard all
  earlier pages. `LIMIT` bounds this query's rows; `.all(count)` also
  refuses a result that exceeds its bound.
- **Each read takes only what it needs.** `.maybe()` is at most one row,
  `.one()` exactly one, `.all(limit)` a bounded list (`db`). `removed`
  asks for the deleted row back, `RETURNING id`, so "was there a note" is the
  presence of a row and not a count to compare.

What did not change is the point. `NotesApi`, `StoreRefusals`, the route
table and every test of Section 24.10 are the same code. The duplicate title
is still a 409, because `StoreRefusals` translates the role's refusal,
whichever doer raised it. The role's actions became `async` once, when the
role was written, and the memory store behaves as before: an action that
never awaits runs its body to the end the first time it is awaited
(Section 20.3).

Wiring is a different `main` (Section 24.11), and it is the only place that
names PostgreSQL:

```typescript okkama
let pool = DbPool(PostgresDatabase("postgresql://notes@127.0.0.1:5432/notes"), PoolOptions(maximum: 8));
defer pool.close();
let service = NotesService(api: NotesApi(store: PostgresStore(pool)));
```

Building the pool opens nothing; the first connection is made when the
first request needs one. `PoolOptions` bounds the pool, at most eight
connections here. The rest are its defaults: a connection is retired on reuse
after ten idle minutes or thirty in service (a connection in use is not interrupted), and
a request that cannot get a connection within thirty seconds fails with
`TimedOut`, which reaches the client as a 503, not as a hang.

The tests of this chapter run over `MemoryStore`, in the book's sandbox, with
no database. They check the HTTP contract, which is the same for both
stores. What they cannot check is that the SQL is right: that `RETURNING`
names the columns `note` reads, that the constraint has the code the store
expects. That belongs to a second run of the same tests with `Fresh`
building a `PostgresStore` over a disposable database, in CI, where a
database is part of the environment. One suite, two stores: the role is the
contract, and both doers are tested against it.

## 24.10 Testing without a network

`web/testing` gives `WebTestClient`, which calls a route table the way a real
HTTP client calls a server, without a socket. A request goes through the
routes, their arounds and exception scopes, and comes back as the same
`ClientResponse` a real client reads:

{{example:24-notes-tests}}

- `Fresh().client()` builds the whole service over an empty `MemoryStore`, so
  every test starts from nothing and tests cannot see each other's notes.
- The tests check what a client sees: statuses (`::Head::code`), JSON bodies
  and the problem `detail`. They exercise the framework's own answers too, the
  400 for a non-number identifier or limit and the 404 for a missing note.
- The paging test follows `next` exactly as a client would, from the first
  page to the last, and checks that the last page has no link. It never
  builds a URL of its own after the first.
- Tests are `async test`, because endpoints are `async` actions.
- Nothing here listens on a port, so the tests run in parallel with others,
  in the book's sandbox, and in CI without a network.
- A failure comes back as a real client sees it. An error that is not an
  `Exception` is the server's HTTP/1.1 500 with `Connection: close` and no
  body, the very value the server writes, after the arounds have seen the error pass.
  Five errors that the server answers from the state of its connection reach
  the test instead: `Cancelled`, `TimedOut`, `HttpServerBodyTimedOut`,
  `HttpError` and `Http1LimitExceeded`.

The last test is about concurrency. `Poster` is one client creating one note,
and `spawn Poster(…).run()` starts it as a task of the current run
(Section 20.4); four of them run concurrently against one service, and
`AllFutures(posting...).results()` waits for all four. The test then reads the
list and expects identifiers 1 to 4. A lost update would show here: notes
are keyed by identifier, so two creations that got the same one would leave
three notes, not four.

As Section 24.8 explained, this store as written cannot lose an update, because
nothing interleaves inside `added`. The test is still worth its lines. It
states the property that clients rely on, four creations make four notes,
in the terms they see it, and it keeps stating it when someone adds an
`await` to `added`. A test of concurrency that passes on correct code and
would fail on a plausible wrong change is the kind worth keeping; one that
only passes is not.

## 24.11 Running it

The program that serves the API for real is short:

```typescript okkama
async main() is int {
    let service = NotesService(api: NotesApi(store: MemoryStore()));
    await WebApplication(service.routes()).listen(8000);
    0;
}
```

With PostgreSQL, `main` builds the pool and the store of Section 24.9 instead
of `MemoryStore()`, and keeps everything else.

`listen` serves until the process receives SIGTERM or SIGINT. Then the
server stops accepting connections, gives the requests in flight ten seconds
to finish, closes, and `listen` returns, so `main` can finish its own
cleanup: the `defer pool.close()` of the database version runs after the
last request has finished with its connection. A second signal ends the
process at once. A deployment that stops a service with SIGTERM therefore
gets a graceful shutdown without any code in the service.

Without an address the service listens on `127.0.0.1`, where only this machine
reaches it; `listen(8000, address: "0.0.0.0")` opens it to the network. The
address is an IP literal; `web/app` does no name resolution. The port,
the address, the database URL and other settings come in the same layers as
a tool's (Section 23.10): a flag, then the environment, then a default, read
in `main` and passed down. A database password does not belong in a URL that
a log might print: `PostgresDatabase(url:, password:)` takes it separately,
as `SecretBytes`. HTTPS takes a TLS identity, `listen(443, tls: identity)`,
and then offers HTTP/2 and HTTP/1.1 to clients.

### More than one CPU

The code of one process runs on one CPU, however many the machine has. The
application can serve from several processes behind one port:

```ok ignore
let app = WebApplication(routes: routes, prefork: Prefork(processes: 4));
await app.listen(8000);
```

`Prefork()` without a number is one process for each CPU. The process that
called `listen` then answers no request itself: it starts the program four more
times and hands each new connection to the copy that has the fewest open. Each
copy runs `main` from the start and serves when it comes to `listen`; the first
starts alone and the others once it listens, so a wrong setting is reported
once, and tables that `main` creates are there. A copy that dies is replaced.
SIGTERM to the first process lets all of them finish as above, within thirty
seconds, and none outlives it.

What the processes do not share is memory. `MemoryStore` would become four
stores with a quarter of the notes in each, and the same holds for sessions,
rate limits and caches kept in an `Atomic` or an owner task. State that every
request must see belongs in the database of Section 24.9; each process has a
pool of its own there, so the database sees four times `maximum` connections. A
job that must run once, such as a nightly cleanup, runs in the process whose
`OKKAMA_WORKER` variable is `1`.

## 24.12 What the design costs

The service is longer than a script that would answer the same four requests
with a mutable dictionary and a handler per URL. What the extra length buys:

- **The route and method are checked before the endpoint runs.** Typed
  path and query reads and bounded body reads validate their values when
  the endpoint asks for them, translating client mistakes into statuses.
- **Errors have one shape** (RFC 9457) and the right status. A layer's
  refusals are translated in one place, and bugs are not dressed up as
  client mistakes.
- **Lists are bounded.** No request can make the service build an answer of
  every note, and pages stay correct while the list changes.
- **Shared state cannot be torn.** The store publishes whole values through
  an `Atomic`, the one thing tasks can share and replace, and an `Atomic` is
  replaced whole, never in part.
- **Storage is replaceable.** The database arrived as a new doer of the
  role, and the API, the routes and the tests did not change.
- **The service is tested as its clients see it,** without a network and
  without a running server.

The memory store pays for it with a new shelf on every change, and with a
scan of every title on every creation. A large store belongs in a database
behind the same role, where the index does the scan and there is no shelf
to rebuild. The endpoints and the role are `async`, so every call is a
future that is awaited; Chapter 20 explains what that buys.
