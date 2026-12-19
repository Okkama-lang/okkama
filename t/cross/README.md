# Cross-feature programs (#1616)

Each file is a small program about its own domain in which several language features feed each other: the result of
one is the input of the next (a selection matched by an array pattern, a reduction in a guard, a membership test in an
interval case). Expected values follow the Bible's rules; the files run in every t/ configuration. The OCS twins are
the `L12.cross.*` cases.

## Inventory

| Program | Checks | Features that feed its domain flow |
|---|---:|---|
| 01-log-parser.ok | 40 | array patterns, regex cases, `in`, `qw`, `if let`, `$`, spreads, selections/`#`, postfix reductions/comparisons, named shorthand |
| 02-http-router.ok | 40 | array/rest patterns, regex guards, method `in`/`qw`, `$`, interval cases, selections, postfix operations, named shorthand |
| 03-inventory-roles.ok | 41 | generic Membership and role delegation `uses`, `in`, `$`, interval cases, `qw`, selections, postfix operations |
| 04-variant-workflow.ok | 40 | `.case`, `in`, `qw`, regex cases, `$`, array/enum spreads, selections/`#` |
| 05-grid-walk.ok | 44 | nested array patterns, `@@int` selections/`#`, let-else, named shorthand, `in`, `$`, postfix operations |
| 06-expression-evaluator.ok | 43 | regex cases, array/rest patterns, recursive `.case`, let-else, `$`, selections, spreads, `in`, postfix operations |
| 07-async-scheduler.ok | 42 | `spawn`/`await`/cancel/defer plus `in`, `$`, interval cases, guarded `for`, `qw`, array spreads, named shorthand, selections, postfix operations |
| 08-bank-ledger.ok | 40 | errors/catch/successors/ownership plus `in`, guarded `for`, array spreads, interval cases, selections, postfix operations |
| 09-text-statistics.ok | 42 | regex filtering, `$`, endpoint array patterns, `in`/`qw`, selections/`#`, postfix operations |
| 10-config-merge.ok | 44 | guarded map entries, `in`, let-else, guarded `for`, `qw`, `$`, array spreads, interval cases, selections, postfix operations |
| 11-event-replay.ok | 40 | variant `.case`, membership, guarded map entries, array spreads, regex cases, selections, `$`, postfix operations |
| 12-generic-containers.ok | 40 | generic containers, delegation `uses`, `.case`, let-else, `in`, `$`, `qw`, spreads, selections, postfix operations |

Total: **496 checks**, each run in four configurations. All programs include
empty, singleton, rejected/filtered and boundary fixtures specific to their
own domain. The turnstile retains its initial state on empty input; event replay
records every event position, including duplicate/rejected events.
