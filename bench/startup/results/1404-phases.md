| phase (retired instructions, median) | empty jit-sync | empty interpreter | cli jit-sync | cli interpreter |
|---|---:|---:|---:|---:|
| process before first main snapshot | 31,869,417 | 31,879,443 | 31,894,289 | 31,873,248 |
| host/launcher and instrumentation gaps | 2,284,965 | 2,284,948 | 2,350,522 | 2,342,415 |
| read SPB | 160,391 | 160,404 | 400,231 | 394,584 |
| decode and verify SPB | 129,112 | 129,176 | 14,391,549 | 14,392,450 |
| runtime construction (incl contracts) | 1,116,957 | 1,119,832 | 9,088,063 | 9,122,722 |
| emit | 171,356 | 0 | 91,803,773 | 0 |
| codegen | 542,949 | 0 | 380,821,111 | 0 |
| install | 87,447 | 0 | 9,497,794 | 0 |
| JIT orchestration and probes | 72,293 | 0 | 5,416,836 | 0 |
| application and VM execution (excl compilation) | 56,967 | 66,131 | 3,800,709 | 2,937,025 |
| runtime drop | 76,643 | 67,272 | 1,137,868 | 528,409 |
| devtrace reporting and process exit | 2,114,886 | 2,036,093 | 5,385,076 | 2,437,452 |
| instrumented whole process | 38,734,320 | 37,764,571 | 556,040,725 | 64,052,745 |
| uninstrumented whole process | 35,706,855 | 35,006,488 | 540,393,030 | 61,358,403 |
