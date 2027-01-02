# Looking back

Decision of [#1879](https://github.com/Okkama-lang/okkama/issues/1879), 2027-01-02: the debugger remembers the last statements of a run and shows them again. Nothing is run a second time and nothing is undone.

## Why nothing is replayed

To run a program again to an earlier point, everything it took from outside has to be recorded: the results of 582 native functions, the order in which tasks went on, timers, files, connections, and whatever a native library of a package does. One that is missed leads to a run that differs without saying so. And what the program has done outside, a row in a database or a reply to a client, would have to be kept from happening twice.

To show an earlier point only what a debugger shows has to be kept, and that is little. A value of the language never changes, and the heap does not move an object. So the registers of an action at a statement, kept as roots of the collector, are its variables as they were, with everything they reach.

## What is kept

- For each statement: its place, the registers of its action, the actions that waited for it, and its task. An action that calls or awaits stands at one statement until it is back, so it is kept once for all that its callees do.
- Two things that a debugger shows of an object do change, and each change is kept: a field that a constructor binds after it has let `self` out, and the start of a destructor.
- The last 10,000 statements, or as many as `history` says. The oldest makes room for the next one.
- What the program could have freed stays while a kept statement reaches it. When a program holds more than 512 MiB after a collection, half of the history goes, as long as that helps.

The state of an `Atomic`, a channel or a native handle is not kept. The debugger does not show it in the present either.

## What the user sees

- **Step Back**: the line before in the same action and task, over the calls it made; from the first line of an action, the line that called it. **Reverse**: the breakpoint before, in any task, or the earliest statement that is kept, and the stop says so.
- Steps and **Continue** go forward through what is kept by the same rules, up to where the run really stands. Only then does the program run.
- Watches, hovers and conditions work on the values of that time. Breakpoints that were set later count too.
- A breakpoint stops there each time it is passed, whatever its hit count: how often it was hit before is not kept. One with a log message does not stop and does not write again.
- After an uncaught error the run stands at its end without variables. The line before shows them.
- A program started with `okkama debug --listen` keeps statements only while a debugger is attached.

## What is left out

Changing something in the past and going on from there; the output and the input of that time; statements of std, which has no stops; a longer past on a disk.

## What it costs

Measured on an Apple M2 Max, plain release build, the program under `okkama debug` without a stop:

| | Without a history | 10,000 statements |
| --- | --- | --- |
| Four programs of short loops, calls and objects, without the start | 1 | 1.8 to 2.6 times as long |
| 14 programs of `bench/micro/std`, against `okkama run`, median | 1.5 times as long | 2.3 times as long |
| Peak memory of four such programs | 15 to 19 MB | 18 to 24 MB |
| Peak memory of one that makes an array of 20,000 numbers in each turn | 23 MB | 330 MB |

Keeping 1,000 statements takes the same time, 100,000 take 30 to 45 MB more. So 10,000 is the default. `"history": 0` or `--history 0` turns it off for a program that is too slow.

An ordinary run is as fast as before: the kernels of `bench/loops` retire the same instructions for each step. All it has of this is one comparison when a destructor begins.
