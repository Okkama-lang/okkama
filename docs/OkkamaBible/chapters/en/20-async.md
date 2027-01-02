# Chapter 20. Async, futures and structured concurrency

A program waits. It waits for a file, a socket, a database, a timer, another
part of itself. While one part waits, another could work, and every language
of the last twenty years has had to say how. Okkama's answer has four parts. An
`async` action returns a `Future<T>` instead of a `T`. `await` waits for a
future inside another async action, and nowhere else. `spawn` starts work that
runs beside the code that started it. And one cooperative scheduler runs one
task at a time. Waiting lets other tasks run; `spawn` also enters a new task
immediately, and leaving a scope can wait for an `async destroy`.

Here is the smallest async program worth reading:

{{example:20-lazy}}

- `Oven("rye").baked()` does not bake. The call returns a future, and the
  first line of output shows that nothing has run yet: `done: false`, and no
  `baking rye`.
- The first `await pending` starts the body, which prints `baking rye` and
  produces `"rye bread"`.
- The second `await pending` does not bake again. A future runs its body at
  most once and keeps the outcome; every later `await` reads it.
- `async main()` is what makes `await` legal in `main`. A program whose `main`
  is synchronous can create futures but cannot wait for them.

## 20.1 A future is a value that is not computed yet

An action declared `async` and `is T` is checked as producing a `T`. Calling
it produces a `Future<T>`:

```text
Oven("rye").baked()          : Future<string>
await Oven("rye").baked()    : string
```

A future has exactly three public actions, and none of them reads the value:

- `done()` is `true` once the future has settled: with a value, with a
  failure, or cancelled with its cleanup finished;
- `cancel()` asks the future to stop (Section 20.5);
- `cancelled()` is `true` once cancellation has finished.

The only way to get the value is `await`. There is no `result()`, no
`value()`, no `get()` that blocks. That is deliberate: a call that blocks the
thread until a value is there would stop the one scheduler, and with it every
other task of the program.

The rules around `await` are few:

- There is no implicit await. A `Future<int>` is not an `int`, and passing one
  where the other is expected is a type error.
- `await` is legal only inside an `async` action, `async main` included.
  Awaiting in a synchronous action is a compile error, and so is awaiting
  something that is not a future.
- A failure thrown by the body is kept like a value and thrown again at every
  `await`, where an ordinary `try`/`catch` takes it.
- Locals survive suspension. The body resumes at the operand it was waiting
  for, without evaluating earlier operands or statements again.
- `await` is a unary operator: `(await reply.item()).string()` needs the
  parentheses, and `await load() + 1` means `(await load()) + 1`.
- An `async` action declared `is void` produces a future without a value. It
  is awaited for its effect, as a statement, never as an expression.
- A statement that drops a future is a compile error (issue #1194). The call
  is lazy, so `Worker().run();` would never run the body: await the future,
  `spawn` it, return it, pass it on or store it. Only that statement is
  refused. A local that holds a future and is never used is not an error
  (the linter reports the unused `let`), and the result of `spawn` may be
  dropped, since the task already runs.

The call is lazy. That choice decides more than it seems to. A lazy future
that nobody awaits still holds its receiver and arguments but does not run
its body. An action can build several and decide later which to
await. A future that starts when it is created would already be running by
then, and the caller would own a task it may not want. `spawn` is the explicit
way to start one now (Section 20.4).

## 20.2 Where futures came from

The future is older than most languages that have one. Baker and Hewitt
named it in 1977, in work on actor systems, as a value that stands for a
computation still running; their paper is about collecting the futures that
nobody will ever read [@baker1977]. Halstead's Multilisp made it a
language construct in 1985: `(future e)` starts evaluating `e` in parallel and
returns a placeholder at once, and any strict use of the placeholder waits
for the value [@halstead1985]. That future is eager and implicit: a program
does not say where it waits.

Liskov and Shrira's promises (1988) moved the idea to distributed calls and
made it typed: a call returns a promise, the caller continues, and claiming
the promise later yields the result or the exception the call raised
[@liskov1988]. The two halves Okkama keeps are already there: the outcome
includes failures, and it is collected explicitly.

The `async`/`await` pair came from F#. Its asynchronous workflows (2007,
described in [@syme2011]) let a programmer write a sequential-looking body
that waits at each `let!`, and an F# `Async<T>` is a *recipe*: it
runs only when started, and it can be started more than once. C# 5 (2012)
took the syntax with a different value: its `Task<T>` is already running when
the call returns. JavaScript's promises (2015) and `async` functions (2017)
are eager in the same way. Rust's futures (2019) went back to lazy values that
do nothing until polled.

Okkama sits between them. Its future is lazy like F#'s and Rust's: a call
starts nothing. But it runs at most once and keeps its outcome, like C#'s and
JavaScript's: awaiting it twice does not run it twice. A future in Okkama is a
single computation that has not started yet, not a recipe for many.

The price of `async`/`await` in every language that has it is what Nystrom
called the colour of a function [@nystrom2015]: an async function can be
called from anywhere, but its result can be awaited only from another async
function, so asynchrony spreads up the call graph. Okkama pays it in full, and
on purpose. An action that can suspend says so in its signature, because a
suspension point is where other tasks run (Section 20.3), and a reader who
cannot see where that happens cannot reason about the code.

## 20.3 One scheduler, one task at a time

A run has one scheduler. `async main` drives it until the root future
settles; a synchronous `main` does not drive it at all. Async does not create
threads, and it does not make CPU-bound work faster: two tasks that compute
take turns on one core. What async gives is that a task waiting for
something does not hold up the others.

Scheduling is cooperative. One task runs at a time, until it suspends at an
`await` of a future that has not settled, or until it ends. Then the
scheduler runs the next ready task. A task becomes ready when something it
waits for happens: a future it awaits completes, an `Event` it waits on is
set, a channel hands it a value, a permit it asked for is returned, or it is
cancelled. Ready tasks run in the order they were woken.

The rule that matters most is what waking does *not* do. It does not run the
woken task. The task that called `set()` or `cancel()` keeps running until it
suspends, and only then does the woken task get its turn:

{{example:20-wake}}

`main: after set` comes before `waiter: woke`. Waking alone does not interrupt
the current task. A task can read some state, decide, and write the result
without another task intervening, provided it neither suspends nor starts
another task in between. Besides explicit `await`, scope exit may suspend
for `async destroy` (Section 20.9); `spawn` enters its new task immediately.

This is the single-thread scheduling model of asyncio, JavaScript and Trio;
Kotlin's coroutines depend on their dispatcher. Predictable suspension points
make cooperative concurrency easier to reason about than
threads.

Two kinds of start stay immediate. `spawn` runs the new task at once, until
its first suspension, before the statement after `spawn`. The first `await` of
a cold future runs its body at once too; the awaiting task is suspended
anyway. And awaiting a future that has already settled does not suspend at
all: it returns the kept outcome, and no other task runs in between.

None of this is a thread-safety guarantee. Two tasks that each read, `await`
and then write can still lose an update, because the `await` between the read
and the write lets the other task in. Cooperative scheduling tells a reader
where interleaving can happen; it does not make it impossible.

### Where the rule came from

Cooperative multitasking is older than async. Classic Mac OS ran its
applications this way from MultiFinder in 1987 to Mac OS 9, and 16-bit
Windows did the same: a program kept the processor until it called back into
the system, so one program stuck in a loop froze the machine. Okkama accepts
that cost inside one run and not across programs. A task that computes
without awaiting holds up every other task of its run, and nothing preempts
it (Section 20.15). Erlang went the other way: its processes are preempted,
so a process that keeps computing does not starve the rest. It does not need
the guarantee above, because its processes share no memory. Go started
cooperative and made goroutines asynchronously preemptible in Go 1.14, in
2020, so that "loops without function calls no longer potentially deadlock
the scheduler" [@go114].

The narrower rule, that waking never runs the woken code inside the waker,
has its own history in JavaScript. Promises/A+ requires that a promise's
callbacks "must not be called until the execution context stack contains
only platform code" [@promisesaplus], that is, never inside the call that
settled the promise. The reason was a class of bugs that Isaac Schlueter
called releasing Zalgo [@schlueter2013]. An API that calls its callback
sometimes at once and sometimes later runs the code after the call in two
different orders, and only one of them gets tested. His advice was to pick
one timing and keep it.

## 20.4 `spawn`: work that runs beside its starter

`spawn` takes a call of an object's action and starts it now. Its result is
a `Future<T>` of the action's result: the ordinary future for an async call,
or a worker future for a synchronous call. `await` collects it later;
there is no second type for a running task, and no
`Future<Future<T>>`. What `spawn` starts depends on the action:

- **An async action** becomes a task of the current run. It shares the
  scheduler with its starter and may hold objects, futures,
  channel endpoints and other values that only make sense inside one run.
  It gives concurrency, not parallelism: it runs when the others wait.
- **A synchronous action** runs in a separate worker process, in parallel
  with the program. Receiver and arguments are evaluated in the parent, left
  to right, and copied to the worker; only transferable values cross: `int`,
  `float`, `string`, `char`, `byte`, `bool`, and arrays and maps of them.
  Objects, futures, closures and native handles cannot. The worker's result
  or failure comes back into the future.

```typescript okkama
async main() is int {
    let left is Future<int> = spawn Worker(seed: 7).calculate(input: 20);
    let right is Future<int> = spawn Worker(seed: 9).calculate(input: 6);
    (await left) + (await right);
}
```

Both workers compute at the same time, before either future is awaited. The
form is narrow on purpose: only `spawn Receiver(…).action(…)` or a bound
action value is a spawn target, not a block or an arbitrary expression, so
what crosses the process boundary is always a receiver and arguments that the
compiler has checked.

The bound action value is how an object made earlier is spawned. A
long-lived object that owns a background loop, such as a batch exporter that
a tracer shares, is made first and started later; `spawn batch.run()` names
a local, not a fresh receiver, and the compiler refuses it, saying how to
bind it. The action is bound to a typed name first, and its call is spawned:

{{example:20-started}}

The task runs at once, until its first suspension, so its line comes first;
`batch` stays the tracer's, and `exporting` is the future to await or
cancel at shutdown.

(This chapter's examples do not start worker processes; they run in a sandbox
that forbids it. The program above is the specification's.)

A spawned task must be accounted for. When `async main` returns, the
scheduler cancels every spawned task that has not finished and waits for its
cleanup. A spawned task whose failure reached no one (no `await` returned
it, and no group or collector passed it on) makes the whole run fail, with
that task's failure: an error is not lost because nobody was listening, and
starting to wait for it is not enough. A task that only stops because the
scheduler cancels it here has not failed, unless its cleanup fails (Section
20.13).

## 20.5 Structured await and cancellation

`cancel()` asks a future to stop. Cancellation is cooperative: it is
delivered at the task's suspension point, unwinds the task like a failure
(its `defer`s and `destroy`s run), and the task's `await`s then throw the
built-in `Cancelled`. A future that never started is simply marked cancelled;
its body never runs.

{{figure:structured-await|Figure 20.1. Structured await: cancelling a task cancels the future it awaits, and the task resumes only after that future has settled.}}

What happens to the future a cancelled task was waiting for? Okkama's answer
is that `await` is *structured* (issue #147). Cancelling a task cancels the
future it awaits, if that future is its own: one its `await` started, a task
it spawned, or an asynchronous operation it requested. And the cancelled
task does not finish until that future has settled, cleanup included. Only
then does its own `await` throw `Cancelled` and its own cleanup run:

{{example:20-cancel}}

- `order.cancel()` returns at once. It does not run the delivery's cleanup;
  that happens when `main` suspends at `await order`.
- The delivery is cancelled because the order was waiting for it, and only
  the order. Its `defer` runs first: the van returns before the order closes.
- `await order` throws `Cancelled` only after both have finished, and
  `cancelled()` is then `true`.

A future that another task also awaits is not cancelled with one of its
waiters: the cancelled task only stops waiting for it, and the others still
get its outcome.

### When the await has already finished

There is a moment between two states that the rule above does not cover. A
task's awaited future settles; the task becomes ready to resume; before its
turn comes, someone cancels it. Is the task still "waiting at a suspension
point"?

The cancellation rule is:

- An `await` is finished once its future has settled. A cancellation that
  arrives after that does not undo it; the task runs on with the value or
  the failure it was given.
- The cancellation stays requested, and the task's next `await` raises
  `Cancelled` before it starts anything.

The rule is the one that keeps information: a value that arrived is not
discarded, a failure that happened is not hidden behind `Cancelled`, and a
task that is cancelled still stops at its next suspension. A sibling of an
`AllFutures` that failed in the same turn appears among the secondary
failures, in input order. `Within` and `Before` apply the
rule to their origin (Section 20.7): an origin that finishes although the
deadline cancelled it keeps its value or its failure, and an origin still
awaiting a frame of its own is stopped at that `await` like any other task.

A related rule settles what a stream of completions does after it is
cancelled (issue #548). Cancelling a pending `completion()` request
cancels the stream's unfinished inputs, waits for their cleanup and fails
with the cancellation; every later request fails the same way, with
`Cancelled` rather than `NoFutures`, because the stream was cancelled, not
exhausted.

The rule makes a common case need nothing at all. A task that awaits one
child needs no group, no supervisor and no "settle" object in a `defer`:
cancelling the task reaches the child and waits for it. Groups exist for real
fan-out, where one task owns several children at once (Section 20.7).

This is structured concurrency in Smith's sense [@smith2018]: no child
outlives the scope that is waiting for it. Smith's Trio makes the scope
explicit, as a *nursery* block that every task must be started in. Kotlin
(2018) made every coroutine a child of a scope, so that a scope does not
finish before its children and cancelling it cancels them
[@elizarov2018]. Okkama gets the same property from the await itself, without
a scope object: the thing a task is waiting for is its child for as long as it
waits. What it does not get is the nursery's guarantee for work that nobody
awaits. A spawned task that its starter forgets runs on until `async main`
returns and the scheduler cancels it.

### Where structured concurrency came from

Smith's argument starts from Dijkstra's letter about `goto` [@dijkstra1968].
A `goto` lets control leave a block and never come back, so a reader cannot
treat the block as a unit: whatever it was supposed to finish may still be
going on elsewhere. Structured programming replaced it with constructs that
have one entry and one exit. A function that starts a thread or a goroutine
and returns does what `goto` did, Smith says: the work it started outlives the
call, and no caller can know when it ends or where its errors go. A nursery
puts concurrency back into the shape of a block.

The idea is older than the name. Erlang [@armstrong2003] linked processes so
that a crash travels along the links, and supervisors restart what they
started, so that a tree of processes fails and recovers as one. That tree is
built and torn down at run time, by convention and library; the language does
not stop a process from outliving its parent.

After Trio the idea went into the mainstream quickly. Kotlin made every
coroutine the child of a `CoroutineScope` in 2018 [@elizarov2018]. Swift
shipped task groups and `async let` with structured child tasks in 2021
[@se0304]. Python 3.11 (2022) added `asyncio.TaskGroup`. Java 21 (2023)
previewed `StructuredTaskScope` [@jep453]. All of them give the scope an
object or a block. Okkama gives it the `await`: a task that waits for a future
it started owns it while it waits, which covers the common case of one child
without any extra construct, and leaves the objects of Section 20.7 for the
cases with many.

## 20.6 Channels and the state owner

Okkama has no mutable fields. The one value tasks can share and replace is
an `Atomic` (Section 20.8), a single cell replaced whole; a counter, a cache
or a repository that several tasks update is not written to by all of them.
They send each other values. `async/channel` provides `Channel<T>`, a bounded FIFO
of values of one type, and two capabilities over it: `Sending<T>`, which can
send but not receive, and `Receiving<T>`, which can receive but not send.
Either endpoint can also close the channel.

{{figure:state-owner|Figure 20.2. The state owner: tasks send commands through a channel to the one task that holds the state.}}

A component with state is one task that owns the state as a local binding and
changes it by rebinding that binding to a successor. Everybody else talks to
it through a channel:

{{example:20-ledger}}

- The ledger's balance is a local of `run()`. Nobody else can reach it, so
  nobody else can change it, and the commands that change it are handled one
  at a time, in the order they arrived.
- `balance = balance.deposited(sum)` rebinds the local to the successor that
  `deposited` returned. `Balance` itself never changes.
- A command that needs an answer carries its own reply channel of capacity 1.
  Every request has its own, so concurrent answers cannot reach the wrong
  client.
- The teller holds only a `Sending<Command>`. It can ask; it cannot read the
  ledger's inbox, close the reply channels of others or touch the balance.

This is the actor pattern of Erlang [@armstrong2003] built from ordinary
parts: a task, a channel and a match over commands, with no new syntax. What
Erlang's mailboxes do not have, and Okkama's channels do, is a bound. A
channel of capacity 4 holds four values; the fifth `send` suspends until the
owner takes one, so a fast producer cannot bury a slow owner under messages.
Capacity 0 is a rendezvous: a `send` finishes only when a receiver takes the
value.

The rest of a channel's contract is short:

- values, blocked senders and waiting receivers are served in FIFO order, and
  each value is received exactly once;
- either endpoint may `close()` the channel, any number of times; after it,
  sends throw `ChannelClosed`, values already buffered can still be received,
  and then `item()` throws `ChannelClosed` too;
- dropping an endpoint does not close the channel, and neither does the
  failure of a task that used it. The owner closes it, usually in a `defer`;
- a value nobody received is destroyed once, with the channel, when nothing
  outside the channel's messages can reach it any more: usually when the
  scope that made the channel closes. An endpoint that a child outliving that
  scope holds keeps the unread values until the child's group closes, or, for
  a spawned task, until the end of the program (Section 20.9);
- cancelling a task blocked in `send` or `item()` ends its wait,
  and the next value goes to the next waiter. A hand-off that the other side
  has already committed is finished and not undone: the cancelled task's
  `await` takes the value (or the send's success), the cancellation waits for
  its next `await`, and under `Within` or `Before` the committed receive wins
  over the deadline.

There is no `try_send`, no `try_receive`, no `closed()`: a task that wants to
know whether it can proceed waits, and the scheduler runs somebody else
meanwhile.

### Several channels at once: `SelectedReceiving`

A task that serves more than one source waits on all of them and takes
whichever message comes first. `SelectedReceiving` does that over receivers
of one element type:

{{example:20-select}}

- **One message per step.** Each step of `for await` commits to exactly
  one receive and gives a `SelectedItem`: `source()` is the position of
  the winning receiver in the array, `value()` the message.
- **Fair by rotation.** When several sources are ready, the first in the
  array wins the first tie, and the next tie starts from the source after
  the previous winner. Neither source starves the other, and the order of
  the output above is the same on every run.
- **Closed means exhausted.** A closed channel's buffered messages are still
  delivered. The loop above ends when every source is closed and empty;
  `item()`, one step by itself, throws `ChannelClosed` then.
- **Mistakes are typed errors.** No receivers at all, or the same channel
  twice, is `InvalidArgument`, and a second `item()` while one is pending is
  `InvalidState`.
- **Cancellation withdraws every alternative.** A task cancelled while it
  waits takes nothing from any channel; a receive that already committed is
  delivered. `Within` and `Before` (Section 20.7) put a deadline on `item()`.

This is Go's `select` and CSP's guarded choice [@hoare1978] as an object:
the choice has a name, a type and an error vocabulary, and it composes with
the deadlines the next section introduces.

## 20.7 Fan-out, races and deadlines

Structured await covers a task that waits for one thing. When a task starts
several and waits for all of them, or for the first, it needs an object that
owns them all. `async/collect` and `async/timeout` provide them:

{{example:20-fanout}}

- `AllFutures(first, second, …).results()` starts all three quotes and waits
  for all of them. Futures that are already in an array are spread:
  `AllFutures(quotes...)`. The results are an array in the order of the inputs, not the
  order of completion. If one fails, the others are cancelled and their
  cleanup awaited before the failure is thrown.
- `Within(origin:, limit:).outcome()` gives the courier 20 milliseconds.
  When the limit passes, the courier's request is cancelled, and `Within`
  waits for what the courier actually does. Here the cancellation stops it:
  its cleanup runs (`courier: request withdrawn`), and then `TimedOut` is
  thrown. `TimedOut` means that the deadline's cancellation stopped the
  courier, with the two exceptions named below. A courier that settled before `Within` saw its timer, one that
  finishes anyway because its last `await` had already finished when it was
  cancelled (Section 20.5), and one that catches the `Cancelled` and returns
  a fallback or throws keep their outcome: `Within` returns the value or
  throws the courier's own failure (issue #1335). The limit is therefore a
  request, not a hard bound on the clock: a value can arrive later than the
  limit. A cancellation of the task that awaits `Within` stays a
  cancellation, and so does a cancellation of the courier that somebody else
  requested before `Within` asked it to stop: another wrapper's limit over the
  same courier, or a second pending `outcome()`, counts as somebody else. One
  case cannot be told apart: a courier that ends `Cancelled` because a future
  it awaited was cancelled by somebody else gives `TimedOut` once the limit
  has passed. Each `outcome()` is its own race with its own limit; to share
  one outcome, keep the future it returned. `Before` is the same with a
  deadline computed once and shared by several operations.

One case gives `TimedOut` although a value was made. A courier that is itself
still awaiting a frame of its own, Okkama code two frames or more above the
wait, is stopped at that `await` by the rule of Section 20.5, even when the
inner frame makes its value in the same turn. The value stays in the inner
future. To keep such values, put only the waiting call under `Within` and
process its result outside, or keep the inner future and `await` it after
`TimedOut`.

A deadline on an action that returns nothing, such as `flush()`, `commit()` or
`close()`, is written the same way. `Within<T>` uses `T` only as a result, so a
void action makes it a `Within<void>` (Section 17.3), and its `outcome()` is a
void action too:

{{example:20-deadline-void}}

The first flush finishes within the limit. The second one is cancelled when
the limit passes, its cleanup runs (`journal: flush withdrawn`), and
`TimedOut` reaches the caller. A failure of the action itself arrives as it
is, as with any other `Within`. By the same inference `Raced`,
`FirstSuccessful` and `FutureCompletions` take void futures (`winner()` and
`outcome()` are then void actions, and a completion is a `Future<void>`), and a
`FutureScope` may have a body that returns nothing. The children of a
`FutureGroup` or a `FutureScope` still refuse void, and so does `AllFutures`,
whose `results()` is an array of values.

The other collectors and the two owners of a changing set of children
follow.

### The first to finish: `Raced` and `FirstSuccessful`

{{example:20-race}}

- `Raced(…).winner()` starts every origin and returns the first
  outcome to settle, a success or a failure. The waiter that never wakes is
  cancelled, and its `defer` runs (`waiter 1 ends`) before `winner 2` is
  printed: the race is over only when no origin is still running.
- `FirstSuccessful(…).outcome()` passes over failures while a success
  is still possible. When every origin fails, the first failure is thrown,
  and the later ones travel with it as secondary failures (Section 20.13).
- With no origins at all, both throw `NoFutures`. `AllFutures` of nothing is
  an empty result instead, since all of nothing has succeeded.
- A race returns one outcome and destroys none. Every origin is still its
  own future: a loser settles with `Cancelled` when the cancellation reaches
  it first, and with its own outcome when it had already finished. A channel
  receive that had already taken its message is finished (Section 20.6), so
  a losing receive holds that message. Keep the origins and `await` the
  losers after the race to get what they hold; a loser that nobody awaits
  takes its message with it. A race of receives takes a message from every
  channel that has one. To take exactly one and leave the others in their
  channels, use `SelectedReceiving` (Section 20.6).
- Each call of `winner()`, `outcome()` or `results()` is a new Future over
  the same origins. The origins are never restarted, and one that has already
  settled answers at once, earlier origins first, so a second call can end
  differently from the first: after this race, the cancelled waiter 1 comes
  first, and a second `winner()` throws `Cancelled` (issue #1339). To share
  one outcome, keep the Future the call returned and `await` it wherever it
  is needed.

### In the order they finish: `FutureCompletions`

{{example:20-completions}}

`FutureCompletions(…)` hands back the futures in the order they settle, not
the order they were given. Each step of `for await` gives the next one,
already settled, so awaiting it costs nothing. `remaining_count()` says how
many have not been handed out. `completion()` is one step by itself; after
the last one it throws `NoFutures`. This is the shape of a crawler that handles each page as
it arrives, or a server that answers whichever backend replies first and
keeps the rest.

### A changing set of children: `FutureGroup`

The collectors take their origins at once. A task that discovers its work
while it runs (a connection per client, a request per link found) needs an
owner it can add to:

{{example:20-group}}

- `start(f)` registers a future and starts it. The same future registered
  twice is one child, so `active()` counts two.
- `wait()` seals the group and waits for every child. A child's failure is
  observed there: the first in registration order is thrown, and the others
  travel with it.
- After `wait()` or `cancel()`, the group is finished, and `start` throws
  `FinishedFutureGroup`. A group cannot quietly grow after its owner stopped
  waiting for it.

### A body with its children: `FutureScope`

A `FutureGroup` passed around can be waited for by anyone, or by no one.
`FutureScope` ties the group to one body:

{{example:20-scope}}

The body receives a `Supervising<int>`, a role that can start children,
count them and cancel them, but cannot wait for the group. Waiting is what
ends a group, and the scope keeps that for itself. The scope's `outcome()` is the body's
result once every child has finished (`a done`, `b done`, then `outcome
batch`). When the body fails, the scope cancels the children it started,
waits for their cleanup (`c done`), and then throws the body's failure. A
scope owns children of one result type; children of another type get a
nested scope. The children's type is a value type: a void future cannot be
started in a group or a scope (#1295), while a body that returns nothing
makes a scope whose `outcome()` is void. The Trio and Kotlin nurseries of Section 20.5 have the same
shape. Okkama's version names the capability the body gets (`Supervising`),
so the body cannot finish the scope it runs in.

Each of these objects follows the rule of Section 20.5: a child it cancels is
waited for, so when its `results()`, `winner()`, `outcome()` or `wait()`
returns or throws, no child it started is still running. The deadline uses a monotonic clock: the system's, unless the
program passes one in as `clock:` (a manual clock in a test); a civil `Instant` is not
accepted as a deadline, so a change of the wall clock cannot fire or hold
back a timeout.

## 20.8 Waiting for each other: events, locks, semaphores, barriers

Channels carry values. The other modules of `async/` coordinate tasks without
carrying anything:

- `Event` (`async/event`) is a one-way latch. `wait()` suspends until somebody
  calls `set()`; after that, every `wait()` returns at once. `Event(true)`
  starts set. The examples of this chapter use events to hand control from
  one task to another at a point the reader can see.
- `Lock` (`async/lock`) gives one task at a time a `LockGuard`; `close()` on
  the guard releases it.
- `Semaphore` (`async/semaphore`) hands out up to *n* `Permit`s; a task that
  asks for one more waits until a permit is closed.
- `Barrier` (`async/barrier`) releases a group of tasks together, once the
  last of them has arrived.
- `Atomic<T>` (`async/atomic`) is a cell with `value()`, `replace()` and
  `compare_and_replace()`. It is the one value that several tasks can share
  and change in place (a `Cell` changes in place too, but never leaves its
  frame, Section 18.6), and it exists for coordination, not for application
  state: a counter of active tasks, a flag that a loop polls.
  `compare_and_replace()` compares, so calling it needs a `T` that compares
  (Section 17.6).
- `Cancellation` (`async/cancellation`) is a token that long synchronous
  loops check between steps, because cancellation reaches a task only at a
  suspension point and a loop that never suspends would never see it.

A lock holds across a suspension:

{{example:20-lock}}

`b` asks for the guard while `a` holds it, and waits. `a`'s `defer` closes
the guard when `a` leaves, and only then does `b` enter. The guard is a
resource: its `destroy` closes it when its owner leaves, even without an
explicit `defer`. Calling `close()` releases it earlier and is idempotent;
the same holds for a semaphore's permit.

A semaphore admits up to *n* at once:

{{example:20-semaphore}}

The third job waits for a permit until the gate opens and the first job's
`defer` closes its own. `permits()` counts what is free.

A barrier releases its parties together:

{{example:20-barrier}}

Each `wait()` returns the arrival's index, and the last arrival gets
`parties - 1`. The last one does not suspend, so it goes first, and the
others follow in the order they arrived. After a release the barrier starts
a new generation, ready for the next phase.

A cancellation request reaches code that checks it:

{{example:20-cancellation}}

`check()` throws the builtin `Cancelled` once the request is made. Here the
record `stop` makes it, so the next step's check throws and `c` is never
processed. The monitor waits with `wait()` and wakes when the request is
made. Both hold the restricted `Cancelling` role, which can observe a
request but not make one. Only the holder of the `Cancellation` decides.

All of them are cooperative: a task waiting on any of them is suspended, and
the scheduler runs others. Waking a waiter follows the rule of Section 20.3:
`set()`, `close()` on a guard or a permit, or the last arrival at a barrier
makes the waiters ready; they run after the current task suspends, in the
order they started waiting.

A lock in Okkama protects less than a lock in Java. The only shared mutable
memory is an `Atomic`, replaced whole in one step, so a lock serializes
*sections of work*, for
example two tasks that must not talk to the same device at once. When the
work is "update the shared state", the state owner of Section 20.6 is the
better tool: it needs no lock because nobody but the owner can reach the
state.

## 20.9 Resources across suspension

A resource held by a task must be released when the task ends, however it
ends: by returning, by failing, or by being cancelled. Chapter 11 described
`defer` and `destroy` for synchronous code. Both work unchanged across
`await`: the scope that registered them is still the scope when the task
resumes, and unwinding a cancelled task runs them like any other unwinding.

Some cleanup has to wait itself: return a connection to a pool, flush a
buffer to a socket, tell a server that a session ends. An `async destroy`
block is allowed to `await`, and the scope that owns the object awaits it
when it closes (issue #154):

{{example:20-lease}}

- `job.cancel()` returns before any cleanup has run: `done` is still `false`.
- The job is cancelled at its `await`. Its scope closes, and the lease's
  `async destroy` runs. It waits for `returned`, which `main` sets.
- The cleanup is *shielded*: cancellation does not interrupt it. The job's
  future settles only after the lease has been returned, so `await job`
  throws `Cancelled` after `lease: returned to the pool`, never before.

Shielding belongs to `async destroy`. A `defer await` (Section 11.3) is
ordinary code of the task: a cancellation that arrives while it waits is
delivered at that `await`, the deferred work stops there, and the task ends
`Cancelled`. Cleanup that must finish whatever happens belongs in an `async
destroy`. And a cancellation that arrives after the body has produced its
value, while only its scope's `async destroy` still runs, changes nothing: the
destroy finishes and the task keeps its value.

An `async destroy` can only belong to an object owned by an async scope. A
synchronous action cannot await, so it cannot own an object whose cleanup
suspends: `Lease has an async destroy; own it in an async action`. The rule
keeps "every cleanup has run" true at the end of every scope.

### What a future keeps, and for how long

A future holds the values it was given in two ways. A value it *takes*, such as
a fresh object passed straight into an async action, belongs to the task: the
body owns it and destroys it when the body ends. A value it *borrows*, a
binding or a parameter of whoever created the future, stays with its owner.
The future only reads it, so the owner must not destroy it while the future
can still run.

Two rules keep that true without anyone writing cleanup by hand:

{{example:20-keeps}}

- `Desk.start(lamp)` returns a future that borrows its parameter. The lamp
  goes back to the caller beside the future, and the caller's scope destroys
  it when it closes, after the future has been awaited (`off: desk` follows
  `read 4`). A function can return such a future further in the same way: what
  it borrows travels with it to whoever receives it.
- `Desk.lend` starts a child in its caller's group and returns while the
  child still waits on the gate. The child outlives `lend`'s scope, so
  everything of `lend` the child can still use goes with it: `lent` is not
  destroyed when `lend` ends. It is destroyed when the program ends, after
  `main ends`, by the same owner that settles every task left running at the
  end.

The end of the program is that owner's scope, and it closes like any other
async scope (issue #1367). An `async destroy` of what it keeps is awaited,
shielded, in the usual reverse order, whether `main` returned or failed, and
the tasks and I/O such a destroy starts run while it waits. By then every
task of the program has ended: the end settles the tasks first (Section
20.13) and closes what they borrowed after them. A destroy that awaits one of
them gets its outcome, `Cancelled` if the end cancelled it, and a destroy that
waits for something only such a task could bring cannot complete: the run
ends as a stuck `async main` does ("When nothing can run", Section 20.13). A
cleanup that cannot finish is an error: it fails a run that had not failed
(exit 1), and after an earlier failure it follows that one as a secondary
failure, once, without changing its report or its exit status.

The second rule has a price. What a running child borrows is kept until the
program ends, not until the child finishes, because two children can borrow
the same value. A server that starts one detached child per request and lets
each borrow a large value keeps all of them alive. Wait for the children
(`await group.wait()`, a `FutureScope`) when that matters. A child that
borrows no value with a `destroy` leaves nothing behind once it has finished.
The standard library's HTTP server and client look after their own work: a
server's connection, an HTTP/2 stream and a client's connections are let go
when they end, with what they held, instead of waiting for the end of the
program.
Closing a client, or letting it leave its scope, ends its connections; their
work stops on the scheduler's next turns.

The rule does not depend on where the child is bound or whose value it reads
(issue #882). A child created in the same expression that starts it,
`group.start(Reader().later(lamp, gate))`, leaves its starter at that moment,
so the starter keeps what the child borrows. A child bound in an inner block,
`{ let child = Reader().later(lamp, gate); group.start(child); }`, can borrow
`lamp` from the action around the block: when that action ends, the child is
still running, and `lamp` waits for the end of the program as well. Every
owner the child borrows from keeps the value, not only the one it leaves. A
group is kept this way too: a group that a running task borrows, a child of
another group of the block, one started directly in the block or a spawned
task, goes with the task when its block closes, whatever the order in which
the groups were made, and closes after the task has finished (issues #1356,
#1360). If it reaches the end of the program, the end awaits its `async
destroy` (Section 20.13).

A future that has finished with a result and is then given to a child reads
its arguments no more, so it keeps nothing alive for that child that only its
arguments reach (issue #1314). A child given `f = lamp.shine()` after
`await f` reads only the result of `f`: `lamp` is destroyed when its own scope
ends, not when the child's group closes or the program ends. What the result
reaches is kept for the child like anything else it borrows. The rule covers
only that case: a finished child that its group keeps, and a future that
ended with a failure, still keep what their arguments borrow, as before.

What the result of a finished future borrows lives as long as the result needs
it, through the end of the result's own `destroy` (issue #1346). A child's
result is kept by its group, or by the program for a detached task, until that
closes. If the result borrows a value of another owner, an outer block's pool
for instance, and the block closes first, the pool goes with the result and is
destroyed after it, so the result's `destroy`, an `async destroy` too, can
still read it, also when the program's end keeps the result (issue #1367).
This holds whether the child finished before or after its starter's scope
closed, for a finished future that a child was given, and for a future that a
child was given before that future finished (issue #1354), also when the
child's group closes while the child still runs (issue #1356). It holds as
well for a finished future returned by the action that owns the value its
result borrows, a pool the action made for instance (issue #1357): the pool
goes with the future, whether the caller binds it, takes its result or drops
it, and is destroyed after the result. A value the action returns beside the
future, in a pair, stays the caller's like any other returned value. An
unfinished future returned by such an action, whose fresh receiver holds the
pool (`Client(pool).count()`), keeps the pool until its task finishes: the pool
is destroyed when the body is done with it, or with the future when the caller
drops it unawaited (issue #1359).

## 20.10 Streams: `for await`

A source that produces values one at a time, each after a wait, is consumed
with `for await`. The source is anything with an `async next()` that returns
`Maybe<T>`: `Maybe.some(value)` is the next item, `Maybe.none` the end.

{{example:20-stream}}

Each iteration awaits one `next()`; there is no prefetch, so the loop asks for
a value only when the body is ready for it. `last` leaves the loop without
asking again, `next` goes to the next item, and failures and cancellation
unwind as in an ordinary loop. The loop does not close its source: here the
reader closes the channel when it has sent everything, and that close is what
`next()` turns into `Maybe.none`.

A channel's receiving end is such a source since 0.5.5 (issue #199): its
`next()` gives `Maybe.none` once the channel is closed and drained. Before
that, a program wrapped the receiver in a small object of its own with that
one action, and any object with an `async next()` of that shape still works
the same way.

### What in the standard library is async

More than a hundred std modules have async actions, and they are where a
program waits for the world:

- **networks**: `net/tcp`, which also races connection attempts to the several
  addresses of a host, `net/udp`, `net/unix`, `net/tls` and `net/dns`;
- **HTTP**: the client and the server, about fifty modules under `http/`;
- **databases**: `db`, `db/sqlite`, `db/postgres` and `db/pool`. Rows come one at a time through `for await`;
- **processes and terminals**: `os/process` and the capture of commands and
  pipelines, `terminal`;
- **the rest**: `fs/watch` (changes to files), `logging/queue` and
  `logging/syslog`, `mail` (SMTP), and `time` for waiting on time.

Reading and writing ordinary files, JSON, text and everything that only
computes are synchronous: they do not wait for anything another task could
use the time for. Which operations of the library suspend is the library's
decision and may change between releases; the language rules of this chapter
do not depend on it.

## 20.11 Async in roles, generics and tests

Being async is part of an action's signature, and roles keep it. A role that
declares `async load(key is string) is string` is implemented only by an
`async` action of the same shape; a synchronous `load` does not do the role:

{{example:20-shape-rejected}}

The rule goes both ways. A caller of a role's async action always gets a
future, whoever implements it, so the caller's code does not change when a
cache in memory replaces a database; and an implementation cannot quietly
block the scheduler by answering synchronously where the role promised to
wait.

`Future<T>` is an ordinary generic type, invariant like every Okkama generic:
a `Future<Money>` is not a `Future<Amount>` even if `Money` does `Amount`
(Chapter 17). `Channel<T>`, `Sending<T>` and `Receiving<T>` are the same, and
a reply channel in a command carries its own `T`.

A role's fake (Chapter 15) may have async actions too, and tests may be async:

{{example:20-store-tests}}

The second test spawns two greeters and awaits both. `spawn` needs a call of
the form `Receiver(…).action(…)` or of a typed bound action value: in the
first form the receiver is built in the `spawn` itself, and an object made
earlier is spawned through its bound action (Section 20.4). An async test runs
on the same scheduler as `async main`; when it ends, its spawned tasks are
cancelled and drained; a task that only stops on that cancellation is fine,
and a failure that reached no one fails the test.

### Async actions as values

A bound async action is a value of type `async (T, …) is R`. A policy that
should not know what it repeats takes one:

{{example:20-retry}}

`Retry.run` calls `work(attempt)` and gets a future, as from any async call.
It awaits the future inside `try` and, on `Busy`, runs again with the next
attempt number until the attempts run out; then it rethrows the last
failure, which `main` catches. `Endpoint(failures: 2).fetch` is the action
bound to its object, so whatever the work needs between attempts lives in
that object's fields. The attempt number is an argument because the endpoint
is immutable and has nowhere to count. One `Retry` value serves both
endpoints.

An anonymous action may be async too (since 0.10.0, #1499), and what the work
needs is then captured on the spot:

{{example:20-async-closure}}

`greet` is a value; calling it starts nothing. Each call makes a future of its
own with its own run of the body, and that run begins at the first `await` or
at `spawn`, as with a named async action. Two runs of one closure may overlap:
they share the captured values, which are immutable, and have separate
locals. Cancelling a run unwinds the closure's body, with its `defer` and
`destroy`, and an error thrown in the body comes out of the `await` with its
type. When the behaviour has a name in the domain, a named object still reads
better (Section 18.7).

The blocks of `map`, `for` and other operations on collections are not
anonymous actions, and this section changes nothing about them.

### Time in tests

Code that waits for time is the hardest to test: a test that really waits 30
seconds is slow, and one that waits less is flaky. `testing/time` gives a test
a `ManualClock`, which `Within`, `Before` and every other user of the
`Timing` role accept in place of the system clock. Its time moves only when
the test calls `advance`:

{{example:20-deadline-tests}}

- `spawn` runs `Dispatch.eta()` until it suspends, waiting on the clock;
  `clock.pending()` is 1.
- After 29 seconds of manual time nothing has fired, and the task is still
  waiting.
- The thirtieth second fires the deadline. The courier is cancelled, and
  `await eta` returns −1 without a second of real time passing.

The test is deterministic twice over: the clock moves only when told, and the
scheduler runs tasks in an order fixed by the rules of Section 20.3. A test of
concurrent code in Okkama does not need retries, sleeps or timeouts of its
own.

## 20.12 Worked examples: a pool and a pipeline

The pieces of this chapter fit together in a pool that lends a limited number
of connections to whoever asks. Four jobs share a pool of two:

{{example:20-pool}}

The output follows from the rules of Section 20.3, step by step:

- `spawn` runs each job at once, until it suspends. Jobs 1 and 2 get a
  permit without waiting, print `connected` and suspend at `go.wait()`. Jobs
  3 and 4 find no permit left and suspend in `permit()`, in that order.
- `main` prints its line, sets `go` and suspends at `await all.results()`.
  Setting `go` made jobs 1 and 2 ready; it ran neither.
- Job 1 resumes, returns 10 and ends. Its scope closes, so the connection's
  `destroy` runs: the permit goes back, and job 3, the first waiting for
  the semaphore, becomes ready behind job 2. Job 2 does the same and wakes
  job 4.
- Job 3 resumes inside `permit()`, connects, and its `go.wait()` returns at
  once because `go` is already set, so it ends without suspending. Then
  job 4.

Nothing in the program says "job 3 after job 2". The order comes from three
rules: a wake makes a task ready but does not run it, ready tasks run in the
order they were woken, and waiters of a semaphore are served first come,
first served. The pool itself is a dozen lines, and no line of it handles
concurrency: the `Semaphore` bounds the connections, `destroy` returns them
on every path out of a job, cancellation included, and `AllFutures` makes
`main` wait for all four.

### A pipeline with backpressure

The second classic shape is a pipeline: stages connected by channels, each a
task that reads from one channel and writes to the next.

{{example:20-pipeline}}

- Each stage closes its output in a `defer`, so the end of the input travels
  down the pipeline: the source finishes and closes `numbers`, `Square` sees
  `ChannelClosed`, leaves its loop and closes `squares`, and `Total` returns
  its sum.
- The channels hold one buffered value each. Values being processed or sent
  by stages are additional; when `Total` is slow, `send` suspends the stages
  behind it. That is backpressure, and it needs no code: the bound of the
  channel is the policy.
- The interleaving of `source: sent` and `total: got` looks irregular, but it
  is fixed by the rules of Section 20.3, so it is the same on every run.

Neither shape needs a lock, a shared variable or a callback. Tasks own their
state, channels move values between them, and the scheduler decides only the
order, deterministically.

## 20.13 Failures across tasks

A failure inside a task belongs to the task's future. It is kept there, like
a value, and thrown at every `await` of that future, where an ordinary
`try`/`catch` takes it. A failure that reaches no one is not dropped:

{{example:20-lost}}

`main` finishes normally, but the run exits with status 1 and prints the
payment's failure on stderr: `Refused: Refused.because("card expired")`. When
`async main` returns, the scheduler cancels the spawned tasks still running,
waits for their cleanup, and then looks for a spawned task whose failure
reached no one. A failure reaches a task when its `await` returns it, or a
collector such as a group's `wait()` throws it or attaches it; starting to
wait is not enough, so a task whose waiters were all cancelled before it
failed is still reported. The first one found in spawn order fails the run. A
failure cancelled away is not one of them: `Cancelled` is what the scheduler
asked for, unless a cleanup failed on the way. When `main` has failed as well, its failure is not lost: the
task's failure comes first, and `main`'s own failure, with the failures of
its cleanup, follows it as a secondary (Section 11.14).

A program that runs for weeks should not keep such a failure to itself until
its end. As soon as it is certain that nothing can await a failed task any
more, because nothing in the program reaches its future, its failure is
written to stderr with its stack, and the program goes on:

```text
A task failed and nothing awaits it:
Refused: Refused.because("card expired")
```

The collector finds this out, and the message is written when the scheduler
turns to the next task, so it may come some time after the failure, and a
program that ends soon does not write it. An error of the same type from the
same place is written in full once. After that only its count is, at 10, at
100, at 1000 and so on, so that one broken client does not fill the log. Such
a task is let go of with all that it held. The end of the program is the same
with and without these messages: the run still fails with the first failure
that reached no one (#1943).

The rule is the asynchronous form of the one in Chapter 10: a failure is
either handled or reported, never lost on the way. A program that really does
not care whether a background task failed says so where it starts it, with a
`try` around the body of the task.

### When nothing can run

A task that waits for an event only another waiting task can set waits
forever. The scheduler notices when that has happened to the whole program:
no task is ready, and no pending timer, socket operation or
process worker could wake one.

{{example:20-stuck}}

Both clerks print their line and wait; `main` waits for the first of them.
No task is ready and no pending operation can wake one, so the run ends
with status 1 and, on stderr, `RuntimeError: async main cannot complete: no
task can make progress`. The lines already printed stay printed. An
`async destroy` that the end of the program awaits (Section 20.9) and that
gets stuck the same way ends the run with `RuntimeError: the end of the
program cannot complete: no task can make progress`, after the run's own
failure if it had one. There only the end's own work counts: a task the end
will never resume, such as one that a plain `destroy` at the end starts, does
not hold that report back with its timer or its I/O (issue #1391).

The check is exact, not a guess. It never fires because something took long:
a task that waits for a timer an hour away is not stuck, and other tasks can
run while it waits. It is also global. Two tasks that wait for each other
while a third keeps a timer or a socket alive are not reported until nothing
else is pending, so a server that listens forever never trips it, and a
deadlock inside it shows up as requests that never complete, as in any other
language.

Go's runtime makes the same global check and stops with `fatal error: all
goroutines are asleep - deadlock!` [@goruntime]. Node.js exits with code 13
when a top-level `await` never settles [@nodeexit]. Python's `asyncio.run`
and Rust's Tokio have no such check: the event loop waits for an event that
cannot come, and the process hangs.

## 20.14 Okkama among other languages

| | Okkama | C# | JavaScript | Python asyncio | Rust | Kotlin | Go |
|---|---|---|---|---|---|---|---|
| A call starts the work | no (lazy) | yes | yes | no (coroutine) | no (lazy) | `async {}`: yes | `go`: yes |
| Outcome kept, awaitable again | yes | yes | yes | Task: yes | no | `Deferred`: yes | — |
| Wait only in async code | yes | yes | yes | yes | yes | `suspend` only | no colour |
| Runs between suspension points without interleaving | waking does not interrupt; `spawn` starts immediately | no (thread pool) | yes | yes | depends on executor | depends on dispatcher | no |
| Cancelling a waiter cancels what it waits for | its own, unshared future (#147) | no | no | yes | dropping a future | yes (scope) | no |
| Children outlive their scope | spawned only | yes | yes | without TaskGroup | yes (`spawn`) | no | yes |
| Parallelism | process workers | threads | workers | processes, threads | threads | threads | threads |
| Lost failure | written to stderr, fails the run at its end | unobserved-task event | `unhandledrejection`; Node.js exits | "never retrieved" log | `#[must_use]` warning | cancels the scope | a panic ends the program |

Two columns stand out. JavaScript and asyncio make the same promise as Okkama
about interleaving, and pay the same price, a colour on every function that
waits. Go makes no promise and pays no colour: any function can block, any
goroutine can run at any moment, and shared state needs locks or channels by
convention. Okkama chose the coloured side because it already makes effects
visible elsewhere (successors, `^` fields, `try`), and a suspension point is
an effect: the place where the rest of the program may change things.

## 20.15 Limits

- **Detached work.** A spawned task that its starter neither awaits nor
  cancels runs until `async main` returns. Nothing ties it to the scope that
  spawned it; only `FutureGroup` and `FutureScope` do that, explicitly.
- **No cancellation in synchronous code.** Cancellation is delivered at a
  suspension point. A long synchronous loop sees it only if it checks a
  `Cancellation` token.
- **Some std I/O is synchronous.** Since 0.5.5 a server reads rooted
  files off the program's thread (issue #121), a child process's pipes are
  asynchronous (issue #196), and CSV streams are walked with `for await`
  (issue #204). Since 0.6.2 the I/O decorators have asynchronous forms such
  as `LimitedAsyncReading` (issue #131), several channels are waited on with
  `SelectedReceiving` (issue #509), and cleanup guards of the HTTP and
  TCP modules are `async destroy` objects (issue #329). The other modules
  for ordinary files still read and write synchronously.

## 20.16 What this design costs

Laziness costs an explicit `spawn` wherever work should start now, and a
reader has to know that `Oven("rye").baked()` alone does nothing; written as a
statement of its own, it is refused (Section 20.1). Colour costs
async signatures all the way up from the first action that waits, and an
`async main`. The single scheduler costs parallelism inside one process: the
only way to use two cores is a worker process, which copies its arguments and
its result and cannot share objects. Structured await costs a waiting caller
the time the child takes to clean up when it is cancelled.

A suspended task keeps what it holds: a task holding a large collection
keeps that collection alive while it waits.

What they buy is a program with explicit `await` and `spawn`, and declared
`async destroy` cleanup at scope exit, in which a task settles the awaited
work it started and still owns unshared,
in which a failure cannot disappear, and in which the scheduling rules
determine the order of ready tasks. External I/O can still determine which
task becomes ready first.
