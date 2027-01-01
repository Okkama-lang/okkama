# Protocol of the std revision

The owner's assignment of 2026-12-25. **Read this and the [log](std-revision-log.md) of what is already done before every
module of the revision**, and update the progress table
when a module is done. What a good API looks like is in [std-principles.md](std-principles.md); this document says how the
work goes. Where the two differ, this one is newer.

## The goal

The language is fast; the standard library must not spoil it. Without a fast library of good quality there is no way into
production.

## Order

Top to bottom, in alphabetical order, one module at a time. No survey of the whole library first. A folder is one module of
the table below; a big one (`http`, `mail`, `mime`, `locale`) goes part by part. `std/runtime` has no row of its own: a
native is reviewed with the public module that uses it. The generated `locale/internal` data is not reviewed.

## What to look at

1. **Ergonomics.** Comfortable to use, proper objects and actions, consistent and beautiful. The model is `json`:
   - one object is read without casts, and built and written in one expression;
   - scalars go in as they are, without wrappers;
   - an object answers in the form the caller needs;
   - the same names mean the same thing in every module;
   - a failure is one typed enum that says where and what.
2. **Speed.** Efficient code, no wasted copies, no quadratic growth, no detours. Whatever can be made faster is made faster.

## Steps for a module

1. **Read all of it**, its tests, and everything in std, the examples, the books, the packages and the blog that uses it.
2. **Write the common tasks as a caller would.** Too many lines, wrappers, casts or surprising names are findings.
3. **Measure** the hot paths on a release build before any change: n up to 10^5, 5 repeats, 3 s a point at most. Compare
   with Python's standard library where it has the same task.
4. **One ticket for the module**, with every finding: inconveniences as before/after code, slow places with numbers, plain
   nonsense and bugs. Milestone of the current version, card on the board.
5. **Implement it.** Tests that pin the behaviour first. A breaking change is fine: there is no outside code before the beta.
   Nothing is removed from std: a capability stays, its form may change.
6. **Measure again** and write the numbers into the ticket. A module does not get slower. The old build, the new one and
   Python run in turn, three times, in one sitting: figures of different hours differ by the load of the machine.
7. **Everything that belongs to it** in the same change: users in std, examples, packages and
   `okkama-rs/tools/playground/smoke.mjs` (only the CI of develop runs it); Book, Bible and `/man/`
   comments; CHANGELOG with before/after; the std inventory; the maps.
8. **Write the entry in the [log](std-revision-log.md)**: what was wrong, the old and the new API name by name, the numbers,
   the decisions (the owner, 2026-12-25: so that nothing is redone twice). Start it with the work, not after it. A module is
   not done without it.
9. **Fill in the progress table**, then the next module.

A bug in the compiler or the runtime that the review finds gets its own ticket. A defect, of speed too, whose fix changes
neither the language nor the std API is a patch: its ticket goes to the milestone of the current patch release (v0.12.9), its
branch starts from main. When that milestone holds ten tickets or more, the module in hand is finished and the patch release
follows at once (the owner, 2026-12-25). The owner decides only where the change
contradicts an earlier decision or where two forms are equally good.

## Progress

| Module | Files | Lines | Ticket | State |
|---|---|---|---|---|
| `archive` | 7 | 4451 | #1675, #1674 | done 2026-12-25 |
| `async` | 10 | 2570 | #1679 | done 2026-12-25 |
| `calendar` | 1 | 537 | #1685 | done 2026-12-25 |
| `cbor` | 1 | 1449 | #1689 | done 2026-12-25 |
| `cell` | 1 | 62 | #1690 | done 2026-12-25 |
| `checksum` | 3 | 333 | #1691 | done 2026-12-25 |
| `cli` | 2 | 2229 | #1695 | done 2026-12-25 |
| `collections` | 13 | 5032 | #1702 | done 2026-12-25 |
| `compare` | 1 | 34 | #1707 | done 2026-12-25 |
| `compression` | 8 | 2283 | #1708 | done 2026-12-25 |
| `config` | 6 | 2907 | #1709 | done 2026-12-25 |
| `crypto` | 21 | 4827 | #1711, `crypto/x509` #1712 | done 2026-12-25 |
| `csv` | 3 | 3502 | #1714 | done 2026-12-25 |
| `db` | 18 | 11750 | #1715 | done 2026-12-26 |
| `debug` | 1 | 230 | #1717 | done 2026-12-26 |
| `diff` | 1 | 697 | #1719 | done 2026-12-26 |
| `digest` | 9 | 1856 | #1720 | done 2026-12-26 |
| `encoding` | 10 | 1855 | #1721 | done 2026-12-26 |
| `error` | 1 | 20 | — | read 2026-12-26, left as it is |
| `fs` | 12 | 4233 | #1725 | done 2026-12-26 |
| `html` | 2 | 3622 | #1737 | done 2026-12-26 |
| `http` | 105 | 52784 | #1739 (part 1: messages), #1741 (part 2: content), #1742 (part 3: client), #1745 (part 4: credentials, proxies), #1747 (part 5: cookies), #1755 (part 6: conditions, ranges), #1756 (part 7: cache), #1757 (part 8: handlers, server), #1759 (part 9: forms, routes, files), #1761 (part 10: WebSocket), #1764 (part 11: server-sent events), #1767 (part 12: robots.txt, redirects), #1768 (part 13: XML-RPC), #1771 (part 14: HTTP/1.1), #1775 (part 15: HTTP/2) | done 2026-12-27 |
| `i18n` | 4 | 3621 | #1776 | done 2026-12-27 |
| `io` | 8 | 2645 | #1777 | done 2026-12-27 |
| `json` | 1 | 2028 | #1778 | done 2026-12-27 |
| `locale` | 11 | 6724 | #1780 (part 1 of 4: locales), #1781 (part 2: numbers and money), #1783 (part 3: dates), #1784 (part 4: lists, case, sorting) | done 2026-12-27 |
| `logging` | 17 | 5080 | #1785 | done 2026-12-27 |
| `mail` | 27 | 14582 | #1815 (messages), #1816 (SMTP), #1819 (mailboxes), #1820 (POP3), #1821 (IMAP) | done 2027-01-01 |
| `math` | 4 | 807 | #1791 | done 2026-12-27 |
| `message` | 1 | 379 | #1792 | done 2026-12-27 |
| `mime` | 6 | 4303 | #1793 | done 2026-12-27 |
| `net` | 14 | 5728 | #1825 (addresses), #1826 (dns), #1827 (connections) | done 2027-01-01 |
| `numbers` | 3 | 723 | #1828 (now `math/integer`) | done 2027-01-01 |
| `operators` | 1 | 80 | read with #1828 | nothing to change |
| `os` | 12 | 4613 | #1829 (part 1: commands, processes, signals), #1830 (part 2: environment, accounts, platform, storage), #1831 (part 3: helpers) | done 2027-01-01 |
| `parallel` | 1 | 362 | #1833 | done 2027-01-01 |
| `plist` | 3 | 3131 | #1834 | done 2027-01-01 |
| `random` | 2 | 1043 | #1836 | done 2027-01-01 |
| `regex` | 7 | 2289 | #1837 | done 2027-01-01 |
| `representation` | 3 | 1541 | #1838 | done 2027-01-01 |
| `size` | 1 | 15 | read with #1840 | nothing to change |
| `statistics` | 1 | 487 | #1840 | done 2027-01-01 |
| `strings` | 5 | 709 | #1842 | done 2027-01-01 |
| `template` | 3 | 2509 | #1843 | done 2027-01-01 |
| `template2` | 2 | 2649 | #1844 | done 2027-01-01 |
| `terminal` | 8 | 2313 | #1846 | done 2027-01-01 |
| `testing` | 12 | 4652 | #1847 | done 2027-01-01 |
| `text` | 1 | 197 | #1849 | done 2027-01-01 |
| `time` | 9 | 2756 | #1850 | done 2027-01-01 |
| `toml` | 2 | 3131 | #1851 | done 2027-01-01 |
| `unicode` | 2 | 318 | #1853 | done 2027-01-01 |
| `url` | 4 | 2964 | #1854 | done 2027-01-01 |
| `uuid` | 2 | 531 | #1857 | done 2027-01-01 |
| `web` | 10 | 8218 | #1858 | done 2027-01-01 |
| `xml` | 5 | 2015 | #1880 | done 2027-01-01 |

## Second pass

The first pass ended on 2027-01-01. What it left that an ordinary program meets has a ticket each; the rest stays in the "Left" lines of the log.

| What | Ticket | State |
|---|---|---|
| `encoding`: the older charsets of one byte | #1886 | done 2027-01-01 |
| `message`, `mail`: heads with raw UTF-8 and old charsets | #1887 | done 2027-01-01 |
| `net`: one TLS configuration, sessions resumed | #1888 | done 2027-01-01 |
| `crypto`: a password is hashed beside the other tasks | #1889 | done 2027-01-01 |
| `http`: a URL is parsed once, fewer async frames | #1890 | done 2027-01-01 |
| `http`: a client sends a form with files | #1891 | done 2027-01-01 |
| all: the same thing has one name | #1892 | done 2027-01-01 |

The second pass ended on 2027-01-01. New leftovers go to the Backlog and not into this list.
