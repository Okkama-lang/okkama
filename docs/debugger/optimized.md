# Debugging compiled code

Decision of [#1878](https://github.com/Okkama-lang/okkama/issues/1878), 2027-01-02: what a debugger shows runs on the interpreter. What it cannot show is compiled. No machine code is turned back into an interpreted action.

## What a debugger needs of an action

At a stop it reads, for each action in progress, the function, the instruction, and every variable, also one that the rest of the action does not need. It can change what happens next: a breakpoint set while the action runs, a step that ends in it. The interpreter has all of that in an activation: the program counter and one word for each register, in a build without passes and without shared registers.

## What compiled code has

| Needed | In compiled code |
| --- | --- |
| The function and the instruction | A table from return addresses to the roots of the frame, for the collector. It names no instruction. An error brings its instruction along as a constant of the code path that fails. |
| Every variable | The roots that are live after the call, in slots. Numbers, and references that are not needed any more, are in no known place. |
| One frame for each action | A short callee is compiled into its caller, and leaves no frame. |
| A variable's own value | A loop may run in a version where integers are untagged; the general registers are then old. |
| Going on in the interpreter | Nothing. An activation moves from the interpreter to machine code at a loop's header, and never back. Both represent a region that was never needed differently. |
| A breakpoint in running code | Nothing. Loops and the beginnings of functions look at an interrupt flag, and can only end the run. |

So a debugger of compiled code needs a second kind of code: each variable written to its slot before each call and at each loop's header, no callee inlined, a table from return addresses to instructions, and a way back to the interpreter at these points. Such code stays compiled only while nobody steps or stops in it. Its cost is a third engine to keep equal to the other two in everything that a program can observe, regions and failures included.

## What is built instead

A function is *closed* when no way leads from it to an action that the debugger shows: none through its calls, through a role that an object of the program has, through an object's end, or through a closure. An async function is not closed. Nothing can stop while a closed function is in progress, so nobody can tell on which engine it runs. A hot one is compiled as in an ordinary run (`sparrow-core/src/debug/closed.rs`).

- Nearly all of std is closed: in the programs of `bench/micro/std` more than nine functions of ten that are not shown.
- While errors stop the program where they arise, everything is interpreted again: such a stop shows the whole way to the error, std too.
- An action that waits for a compiled one keeps all its variables. In an ordinary run it lets go of those it does not need.

Measured on an Apple M2 Max (plain release build, 14 programs of `bench/micro/std`, 5000 operations, the best of three): a debugged run was 8.6 times slower than `okkama run` in the median and is 1.4 times slower now. Routing a web request went from 25 to 2.9 times, a request of the HTTP client from 14 to 1.4. The program's own loops and calls are interpreted as before, 20 to 190 times slower. 240 programs of `bench/micro/std` gave the same results in both, with every closed function compiled at its second call.

## When to look again

When programs of users are too slow to debug because of their own loops. The next step would then be the second kind of code above, for functions of the program without a breakpoint, and not a debugger for the code of ordinary runs. Before it: how long a pause may take to be heard, and what a region that was never needed is turned into on the way back.
