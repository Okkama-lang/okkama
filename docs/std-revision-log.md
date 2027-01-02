# Log of the std revision

What the revision changed, module by module, so that nothing is redone or undone by mistake. **Read the entry of a module,
and of the modules it uses, before touching it.** The rules of the work are in
[std-revision-protocol.md](std-revision-protocol.md).

An entry has: the ticket and the state; what was wrong; **the API, old and new, every changed name**; what else behaves
differently; the measurements before and after; the decisions not to reopen, with the reason; what was left for later.
It is started with the work on the module and finished before the merge.

## The whole std before and after the revision: #1894, #1896, #1897, #1914. Done 2027-01-02

**What was asked.** Whether the two passes made std faster, and what they made slower. Compared: `75cb1f142`, the last commit before the first pass, with
`9aa720fee`, each with its own std and its own programs of `bench/micro`, native release builds without PGO on macOS arm64. Programs are compared when they get the
same numbers of rounds and give the same checksums; the other 113 measure another work now and say nothing.

**Result.** Of 477 such programs 284 are more than 10 % faster, 26 more than 10 % slower; the geometric mean of time is 0.52. Of whole scenarios:

| One round | Before | After |
|---|---|---|
| two sets of 100 numbers, 50 questions, a union | 141 µs | 22 µs |
| 200 rows of CSV read by column | 161 µs | 95 µs |
| ten prices times a quantity, summed and written | 21.8 µs | 2.9 µs |
| a UUID read, compared and written | 1.78 µs | 0.43 µs |
| 100 draws from 8 weighted values | 15.1 µs | 9.1 µs |
| `application/json` or `text/html; charset=utf-8` read and written | 1.27 µs | 0.70 µs |

**Made slower by mistake, corrected.**

| | Before | After the passes | Now |
|---|---|---|---|
| start of an empty program on macOS | 4.6 ms | 6.0 ms | 4.8 ms |
| a parallel map of 4 tiny items, 2 workers | 5.0 ms | 6.0 ms | 4.7 ms |
| `Joined` of 100 parts with limits | 5.4 µs | 10.6 µs | 8.0 µs |
| 200 bytes sealed by `AesGcm` with a `CounterNonce` | 1.90 µs | 2.40 µs | 2.31 µs |

The start: #1713 linked CoreFoundation and Security to the program for the roots of the system. They are loaded when the roots are asked for now.

**Slower and meant so; do not reopen.**
- `Uuid.bytes()` 28 → 126 ns and `Decimal.string()` 27 → 89: a UUID keeps its text and a decimal two integers. Everything else about them is 3 to 8 times faster.
- `OrderedSet` of three values, one record of CSV, one draw of `WeightedChoices`: a map, a table and the sums are made first, and pay from a dozen values on.
- `ArchivePath` taken apart (600 → 770 ns): it keeps the text, because archives write it.
- `PasswordHash` with 8 KiB of memory 29 → 55 µs: it does not hold up the other tasks any more. With the usual policy there is no difference (13.7 ms).
- `AesGcm` is two objects more than it was: the one that makes the nonces and the one that all ciphers share.
- `Cancellation` and `Barrier`, +20 % in time with fewer instructions than before: the place of the code in the binary, not work.

**On Linux** (arm64 in Docker on the same machine, the protocol of `bench/micro`, two layouts of each binary, in the order before, after, after, before), `75cb1f142`
against `fc20dd04f`, 70 programs: all that were slower above, and examples of what was faster. The geometric mean of time is 0.63; 36 are faster, 18 the same, 16
slower. Only 24 of the 70 are `VALID` in all four runs by the protocol: their mean is 0.73, 12 faster and 6 slower. The others are `INCONCLUSIVE`, 66 of the 80 such
cells for a spread over 10 % within a run and 14 for a sample under 10 ms, so their figures, in the table below too, say the direction and not the size; the medians
of the two layouts agree. `Cancellation`, `Barrier` and the parallel map are the same there. Slower are the kinds named above, and these, a fifth to a third for one small value:

| One round | Before | After |
|---|---|---|
| `AuthenticationChallenges` of one challenge, its `items()` | 2.30 µs | 3.04 µs |
| the lines of a tiny `ByteInput` (100 lines: +3 %) | 1.73 µs | 2.24 µs |
| `ContentDisposition` read and written | 2.14 µs | 2.54 µs |
| a `ByteBuffer` written, read and flushed | 0.56 µs | 0.68 µs |
| a `ServerEvent` with its `retry` as a `Duration` | 0.33 µs | 0.42 µs |
| `XChaCha20Poly1305`: three texts sealed and opened | 7.9 µs | 9.1 µs |

They were left: no program does them often enough to notice. A `PasswordHash` with 8 KiB is 31 → 111 µs on Linux, for the reason above.

## `http/server`, 1024 connections and a place for who comes: #1942. Done 2027-01-01

**What was wrong.** A server served 64 connections and did not look at the next client until one of them ended; 64 open event streams closed it to everybody.
Nothing said so, and more than 1024 were refused.

**API.** `ServerPolicy(connections:)` is 1024 when it is not given, was 64, and has no upper bound, was 1024.

**Behaves differently.** With every connection taken, the oldest one that waits for its next request is closed for the client that came last. HTTP/2 connections
are not closed so; their `keep_alive` ends them.

**Measured**, macOS arm64: an idle connection takes 3 to 16 KiB, one with an event stream 8 to 25, with 1000 and 4000 of them. Eight busy clients beside them
get 31,800 answers a second with none, 26,800 with 1000 idle ones, 21,900 with 4000. 128 busy clients get 34,500, each between 1052 and 1103 in 4 seconds;
before, 64 of them got none.

**Decided.**
- A listener raises the soft limit of open files of its process to the hard one, at most 65536 (`allow_more_files` in `sparrow-core`). Without that the connections
  would take the files that the handlers need. Programs it starts inherit that.
- No answer of 503 when the server is full: the client is in the queue and gets its turn.

## `collections/set`, an `OrderedSet` asks its map once for a value: #1901. Done 2027-01-01

**What was wrong.** A new `OrderedSet` asked its map for each value, put it in when it was not there, and then asked for each value again when some were
there twice. No API changes.

**Speed**, release build, ns an item, the best of five. The map is `xs.reduce([:]) -> found, x { found + [x: true]; }`.

| | Before | After | The map |
|---|---|---|---|
| `OrderedSet` of 100 different | 82 | 62 | 41 |
| `OrderedSet` of 10,000 different | 157 | 103 | 99 |
| `OrderedSet`, 100 items of 97 different | 117 | 80 | 42 |
| `OrderedSet`, 10,000 items of 97 different | 63 | 43 | 31 |
| `KeyedSet` of 10,000 different | 107 | the same | 100 |

**Decided.**
- What is left is the map. It is a tree in the order of its keys, because a map is walked in that order; alone, in Rust, it takes 57 to 64 ns to find a key
  among 16,000, and here 68 among 10,000. Python's hash table takes 10 to 30 ns and has no such order. A second kind of map for sets is not worth it.
- `KeyedSet` is 5 to 10 ns over the map, `membership` 3 to 5.

## `time`, a duration is a number times a unit: #1930. Done 2027-01-01

**What was wrong.** 30 seconds were `Duration(seconds: 30.rat())`, and what anybody writes first, `Duration(seconds: 30)`, did not compile. It was the owner's
decision in #1018; the owner replaced it on 2027-01-01.

**API.**

| Before | Now |
|---|---|
| `Duration(seconds: 30.rat())` | `Duration(30 * Second)` |
| `Duration(seconds: rat(250, 1000))` | `Duration(250 * Millisecond)` |
| `Duration(seconds: (90 * 60).rat())` | `Duration(90 * Minute)`, `Duration(Hour + 30 * Minute)`, `Duration(3 * Hour / 2)` |
| `Duration(seconds: seconds)`, a rat | `Duration(seconds * Second.rat())` |
| none | `Nanosecond`, `Microsecond`, `Millisecond`, `Second`, `Minute`, `Hour`, `Day` of `time`: ints, in nanoseconds |

`Duration("1h30m")`, `seconds()` and `nanoseconds()` stay.

**Behaves differently.** A failed check shows `Duration(nanoseconds: 2000000000)`, the field that a duration has now.

**Speed**, 100,000 rounds: a sum 153 → 7 ns, an `Instant` moved 104 → 12, a difference with its text and a comparison 272 → 66.

**Decided.**
- The units are ints and not rats: the language has no `int * rat`, and `int / int` is an exact rat.
- `Duration(30)` is 30 nanoseconds. Known and accepted; the comment of `Duration` says it first.
- `Duration(seconds:)` did not stay beside it: a rat in seconds and a rat in nanoseconds look alike, and `Duration(Second / 4)` would be wrong.
- No unit factories and no wrapper objects, as before.
## `xml`, prefixes in values: #1931. Done 2027-01-01

**What was wrong.** Found by #1913. The declarations of a document went with the names that used them, so `xmlns:xs` of `xsi:type="xs:string"` was lost when the
element was written. 0.12.8 has the same fault in its own implementation; the fix for 0.12.9 changes no API.

**API.** New: `XmlElement.prefixes()`, and `prefixes is %string:string = [:]` at the end of `XmlElement(name:, attributes:, nodes:)`.

**Behaves differently.** Two elements that are read with a prefix of the document in a value are equal only if it means the same in both.

**Decided.**
- An element keeps the prefixes that its own values use, found as a word before a colon, and not every declaration in scope: those would make elements that
  say the same unequal, and an element taken out of its document would carry all of them.
- `+` and `-` keep the prefixes that the values still use.
- A prefix with one meaning in the names and another in the values of one element is `XmlError.unrepresentable`, as between two attributes.

## Second pass, the names of the whole library: #1892. Done 2027-01-01

**What was wrong.** The modules were revised one by one, so the same thing could have another name in another module. The worst were two names of failures:
`malformed` was a text that is not of its format in TOML, XML, CBOR and plists, and a value of another type in CSV, INI and settings, where such a text was
`invalid`.

**API.** Only names change, and the order of `UrlError.wrong_value`.

| Before | Now |
|---|---|
| `Invocation.bool(name)` of `cli` | `boolean(name)`, as every other reader |
| `Truth(text).bool()` of `strings` | `Truth(text).boolean()` |
| `entries()` of `Settings`, `SettingSource` and `IniSection` | `items()` |
| `Settings.keys()` | `names()` |
| `MailDate.date_time()` of `mail/date` | `zoned()`, as in TOML |
| `datetime()` of an XML-RPC value, `datetime(name)` | `local()`, `local(name)`, as in TOML |
| `ProcessArguments(maximum_arguments:, maximum_bytes:)` | `maximum_items:`, `maximum_size:` |
| `JsonItems(maximum_item:)`, `MemoryCache(maximum:)` | `maximum_size:` |
| `ByteRanges(text:, maximum:)` | `maximum_items:` |
| `RootedEntry.names(maximum:)`, `maximum` in the cases of `RepresentationError` | `limit` |
| `TomlMember`, `PlistMember`, `members()` and `members:` of `Toml` and `Plist` | `TomlField`, `PlistField`, `fields()`, `fields:`, as `JsonField` |
| `duplicate_member` of `JsonError`, `TomlError`, `PlistError`; `duplicate_member_at` | `duplicate_field`, `duplicate_field_at` |
| `MultipartBody(parts:, source:)` | `random:` |
| `invalid(…, message)` of `JsonError`, `CsvError`, `IniError`, `SettingError`; `XmlRpcError.invalid(reason)`: the text is not of this format | `malformed(…, reason)`, as in TOML, XML, CBOR and plists |
| `malformed(…, expected, value)` of `CsvError`, `IniError`, `SettingError`; `EnvironmentError.invalid(name, value, expected)`: the value is not what was asked for | `wrong_value(…, expected, value)`, as in XML |
| `UrlError.wrong_value(name, value, expected)` | `wrong_value(name, expected, value)` |
| `DbError.malformed(column, expected, found)` | `wrong_kind(column, expected, actual)` |
| `HeaderLimits(entries:, bytes:)` | `HeaderLimits(fields:, size:)` |
| `HttpLimits(header_bytes:, line_bytes:, body_bytes:)` | `header_size:`, `line_size:`, `body_size:` |
| `WebSocketLimits(message_bytes:, frame_bytes:)` | `message_size:`, `frame_size:` |
| `FormLimits(field_bytes:, file_bytes:, total_bytes:)` | `field_size:`, `file_size:`, `total_size:` |
| `MimeLimits(bytes:, header_bytes:, levels:)` | `size:`, `header_size:`, `depth:` |

**The names from now on** are in [std-principles.md](std-principles.md), section 3.

**Behaves differently.** Nothing.

**Looked at and kept.**
- `entries()` of a directory, an archive, a catalogue of translations and `CborEntry`: there an entry is the word of the domain.
- `keys()` of `TextTemplate` and `HtmlTemplate`: they are the keys of the map with the values. `Cbor.keys()`: a key there need not be a text.
- `PoolOptions(minimum:, maximum:)`, `AnyInteger(minimum:, maximum:)`, `digits(minimum:, maximum:)`: a range, not a bound of a reader.
- `maximum` of `over_limit` in `archive`, `compression` and `regex`: there `limit` names which bound it was.
- `XmlRpcKind.datetime`: the name of the type in the protocol; the reader is `local()`, for the value has no zone.
- `invalid` of `JwtError`, `CertificateError` and `CryptoError`: a text of the right form that is refused.
- `MediaType` of `http` and of `mime/media_type`: two objects, decided in #1793.

## Second pass, `message` and `mail`, heads beyond ASCII: #1887. Done 2027-01-01

**What was wrong.** A message whose head has letters beyond ASCII as they are was refused whole. RFC 6532 allows UTF-8 there, and older programs send the bytes
of a local charset, so such a message in a mailbox could not be opened at all.

**API.** Nothing is renamed. New: `field.bytes()`, the value as it came; `MessageHeader(name, bytes, charset)`, a field as another program sent it;
`data.beyond_ascii()` of `SmtpData`.

**Behaves differently.**
- A value that is received is read as UTF-8; when it is not, in the charset that the Content-Type of the same head names; when there is none, or the
  bytes are not in it, as Latin-1. So `subject()`, `addresses()` and `filename()` work for such a message.
- Such a field is sent on with the bytes it came with, also after another field was added or taken away.
- SMTP says `SMTPUTF8` for such a head when the server offers it, and sends it as it is when not.
- `MessageHeader(name, text)` takes ASCII alone, as before: what a program writes beyond it is an `EncodedWord`.

**Speed.** The head of seven fields in ASCII: 5.4 → 5.8 µs to read, 0.31 to write, as before. With a name and a subject in raw UTF-8: 8.9 and 1.9.

**Decided.** The fallback is the charset of the message and not a parameter: the sender of a raw head used the charset of its text. A program that knows
better has the bytes.

## Second pass, `http/form`, a client sends a form: #1891. Done 2027-01-01

**What was wrong.** A client could send a `FormBody`, which has no files. For a file a program had to write the boundaries and the heads of the parts itself,
and to hold the whole file in memory.

**API, all new; nothing is renamed.**

| What | How |
|---|---|
| A form with files | `client.post(url, MultipartBody(FormPart("title", "Cats"), FormPart("photo", File("cat.jpg"))))` |
| A part with any content | `FormPart("about", JsonBody(facts))`, and with a name of a file `FormPart("photo", BytesBody(picture, "image/png"), "cat.png")` |
| A file as the whole body | `client.put(url, FileBody(File("backup.tar.gz")))`, `FileBody(file, "application/x-backup")` |
| The same boundary each time, for tests | `MultipartBody(parts, PcgRandom(7))` |
| A part as a body to send | `part.opening()` |

`FormPart` is the part of both sides: a part that a server received can be put into a `MultipartBody` and sent on, once.

**Natives.** `runtime/fs_root`: `file_entry(path)` opens a file by its path, following links; it is read with `rooted_entry_piece`, off the thread of the program
when it is not in the page cache.

**Behaviour.** The length is known when that of each part is, so a form of files goes with Content-Length. It is sent again after a redirect or a lost
connection, and the files are read again. One file is open at a time. A file that is not there is a `FileError` before anything is sent; one whose size
changes while it goes is `HttpError.message`. Names are written as browsers write them: UTF-8, with `"`, CR and LF as `%22`, `%0D`, `%0A`.

**Speed.** 100 MB to a server in Python on the same machine: 41 ms; `http.client` of Python with an open file takes 62. The process has 97 MB at its most for a
file of 100 MB and for one of 400. Reading a form takes what it took.

**Decided.**
- The boundary has 128 random bits and no content is searched for it, since a file is not read beforehand.
- An `Atomic` names an object and does not own it, so a reading keeps the native entry and not a `RootedEntry`, which would end with the scope that made it.
- Small parts that are in memory are joined up to 64 KiB, so a form of fields goes out in one write with its head.

## Second pass, `http/client`, the way of a request: #1890. Done 2027-01-01

**What was wrong.** A request went through 55 async frames, most of which awaited one other thing and did nothing else. For each request the pool made two
groups of tasks and a third for each attempt, although the request awaited one task at a time.

**API.** No change.

**Inside.**
- `PoolOperation.immediate()` takes a kept connection that is free without waiting; only when there is none does `acquisition()` wait. Nearly every request goes the first way.
- `PoolOperation` has no `FutureGroup`. The request awaits the reservation and the answer itself, so what cancels the request cancels them; `cancel()` reaches them by name.
- `PoolStart.close()` waits for a conversation only when one that was released is ending.
- The deadline for the head is `Within`; `Http1Input.taken()` and the end of an incoming body without more bytes need no `await`.

**Speed.** Microseconds for a GET of a small page, client and server in one program, medians of 6 alternating runs.

| | Before | Now |
|---|---|---|
| HTTP/1.1, kept connection | 92.8 | 82.4 |
| HTTP/1.1, a new client each time | 279 | 264 |
| HTTP/2, kept connection | 101.8 | 94.6 |
| HTTP/2, a new client each time | 368 | 358 |

Python's `http.client` against `http.server` takes 81 to 83 on a kept connection. Async frames for a request: 55 → 36 in HTTP/1.1, 56 → 41 in HTTP/2;
allocated bytes 37.8 K → 31.0 K and 37.8 K → 34.4 K.

**Decided.**
- A URL was parsed once already, 1.5 µs. The server parses the Host field as an address of its own, about 1 µs, and that stays: it is a check.
- One awaited child needs no group: a cancelled task cancels what it awaits and waits for it.

**Left.** About a quarter of the time of a request goes to closing memory regions, which is work on the runtime and not on `std`.

## Second pass, `crypto/password`: #1889. Done 2027-01-01

**What was wrong.** Argon2id ran on the thread of the program, some 14 ms for each hash and each check. While one user signed in, a server worker
answered nobody else. `PasswordHash.string()` gave another text at every call and did slow work, which a `string()` must not.

**API.**

| Was | Is |
|---|---|
| `PasswordHash("…").string()` | `await PasswordHash("…").stored()` |
| `PasswordCheck(stored, "…").matches()` | `await PasswordCheck(stored, "…").matches()` |

`Argon2Policy`, `outdated()` and the errors are as before, and so are the stored texts.

**Natives.** `runtime/password`: `hash` and `matches`, both async. The work is that of `argon2-phc` and `argon2-verify` in `okkama-native`, on Tokio's blocking
pool (`host/blocking.rs`, shared with the DNS lookups). The playground has no threads and does it in place. No permission is needed.

**Speed.** One server process, 12 processors, default cost; a client asks for a small page every 2 ms while others sign in.

| Signing in at once | Sign-ins a second, before | now | The other request, median, before | now | 99 %, before | now |
|---|---|---|---|---|---|---|
| 1 | 71 | 70 | 11.2 ms | 0.15 ms | 12.4 ms | 0.31 ms |
| 4 | 72 | 256 | 53 ms | 0.20 ms | 56 ms | 0.36 ms |
| 16 | 75 | 518 | 223 ms | 1.7 ms | 834 ms | 8.1 ms |

**Decided.**
- There is only the async way: a sync one beside it would be the trap again.
- As many run at once as the host has processors, in each process; the rest wait. That bounds the memory too, 19 MiB for each at the default cost.
- One that has begun runs to its end although nobody waits for it any more. One that waits for its turn is dropped.

## Second pass, `net/tls`: #1888. Done 2027-01-01

**What was wrong.** Every connection, of a client and of a server, made its own configuration, read the key of the server again, and for a client the
roots of the system too: 150 certificates, some 0.5 ms each time and more than the handshake itself. No session was resumed. Records were copied
several times on their way, and each went to the socket with a call of its own.

**API.**

| Was | Is |
|---|---|
| | `TlsDetails.resumed()`, `TlsDetails(…, resumed: true)` |
| `TlsClientPolicy.versions()`, `TlsServerPolicy.versions()` | `settings()`, for the handshakes: what the runtime keeps for all connections of the policy |
| | `TlsClientPolicy.roots()`, for the handshakes |
| `TlsIdentity.chain()`, `secret()` | `key()`, for the handshakes; the program has the PEM texts |

**Behaves differently.**
- A policy is what connections share. The sessions of a client, the keys of a server's tickets and the roots live as long as it does; the roots are read
  when its first connection asks. `HttpClient`, `HttpServer`, `WebSocketConnecting` and a `PostgresDatabase` keep one policy each.
- `TlsIdentity` refuses a key that is not that of its first certificate. Before, the first connection failed.
- One read returns what has arrived, up to its limit, and not one record at most.
- The name for an address is the address itself, so sessions of two addresses are never mixed.

**Natives.** `runtime/tls_settings`: `identity`, `client_settings`, `server_settings`. `client` and `server` of `runtime/tls_transport` take them; `resumed`.
The certificate of a resumed session is checked like any other: authority, name and time.

**Speed.** µs on the loopback, client and server in one process; Python is `ssl` with two threads for connections and asyncio for writes.

| | Before | Now | Python |
|---|---|---|---|
| TLS 1.3, connect, 1 byte there and back | 518 to 620 | 410 to 487 | 850 to 915, resumed 593 to 745 |
| TLS 1.2, the same | 513 to 520 | 300 to 311 | 690 to 720, resumed 314 to 325 |
| 16 KB one way | 20.1 to 22.9 | 14.2 | 15.3 to 16.1 |
| 1 MB one way | 1180 to 1210 | 749 | 724 to 759 |
| 100 bytes one way | 6.1 to 6.3 | 3.8 to 3.9 | 3.8 to 3.9 |

**Decided.**
- No session is shared between policies, and a server's ticket keys are those of its process: a client that meets another worker of a Prefork server makes
  a full handshake.
- No early data (0-RTT): a request could be replayed.

## Second pass, `encoding/charset`: #1886. Done 2027-01-01

**What was wrong.** `Charset` knew UTF, US-ASCII and ISO-8859-1. A mail in windows-1251 or KOI8-R was `MimeError.charset`, its subject stayed
`=?koi8-r?B?…?=`, and a reply of an old server could not be read as a text.

**API.** No new names: `Charset(name)` takes 29 more charsets and their second names. Nothing changes for the readers, which all go through `Charset`.

**Decided.**
- The tables are generated by `okkama-rs/tools/encoding/charsets.py` from Python's codecs and compared with Node's `TextDecoder`, which implements the
  Encoding Standard of the web: no difference in the 27 charsets that both have.
- A label means what it says. The standard reads `iso-8859-1` as windows-1252 and `iso-8859-9` as windows-1254; here they stay apart, because a text
  written under the first name must not hold bytes of the second.
- A byte that a Windows code page leaves open is the control character of its number, as in browsers, so a text read and written again is the same.
  Where the standard has no character either, it is `EncodingError.malformed`.
- Chinese, Japanese and Korean charsets need tables of some hundred kilobytes, which the playground has no room for (#1893).

**Speed**, windows-1251. There was nothing to compare with before:

| | Now | Python |
|---|---|---|
| 1 MB read | 1.3 ms | 0.41 ms |
| 1 MB written | 1.3 ms | 2.0 ms |
| 6 letters read, the name looked up too | 0.21 µs | 0.32 µs |
| 6 letters written, the name looked up too | 0.21 µs | 0.24 µs |

Python reads faster because its strings hold two bytes for a letter; ours are UTF-8.

## `xml`: #1880. Done 2027-01-01

**What was wrong.** Three imports for a small document, literal arrays and wrapped names to build one, values that are texts only. `xmlns=""` in every
element written. Names found only with the prefix that the writer of the document chose. No `maybe`, no `+`, no equality, no indented output. Three error
enums with an offset and no line; an unbound prefix was reported at offset 0. A document of depth 65 to 256 was read but could not be written. The reader
made a list of events and then a tree from it, and compiled the expression of a name for each name.

**API.** The table is in the changelog. `xml`: `ParsedXml`, `XmlDocument`, `XmlElement`, `XmlAttribute`, `XmlText`, `XmlComment`, `XmlInstruction`, `XmlName`,
`XmlMaybeReader`, the role `XmlPart` with `XmlPiece`, the enum `XmlNode`, `XmlError`. An attribute is asked for with `@` before its name, as XPath writes it.
Not public any more: `EscapedXml`, `XmlCharacters`, `XmlNCName` (the constructors of `XmlText`, `XmlAttribute` and `XmlName` do their work) and `depth()`, which
served the writer's limit.

**Behaves differently.**
- `text()` is all the text of an element, descendants too. It was the element's own text.
- Namespaces are declared once, in the outermost element written; an attribute in a namespace without a prefix gets `ns1`, `ns2`, … instead of an error.
- The writer has no limits of its own. The reader has three: depth 256, items 1048576, 64 MiB.
- A wrong XML declaration, a wrong DOCTYPE and `xmlns:="u"` are refused. A DOCTYPE with declarations inside was refused before and is now.

**Speed**, µs. Python is `xml.etree.ElementTree`, whose reader is written in C:

| | Before | Now | Python |
|---|---|---|---|
| a small document read | 6.9 | 4.2 | 4.2 |
| a feed of 5.7 KB read | 347 | 110 | 75 |
| a document of 488 KB read | 63000 | 20600 | 9500 |
| a small document built and written | 4.3 | 1.8 | 3.8 |
| the feed written | – | 91 | 142 |

The feed had no comparable figure before: an element kept its text after the first writing.

**Checked.** 36000 random and damaged documents read by the module and by Python's expat: the same verdict and the same tree, and each accepted document reads
back equal after `string()`. What differs on purpose: the name in `encoding="…"` is not applied, because the text is a string already.

**Decided.**
- The reader stays in Okkama (#13): one pass over the bytes makes the tree, regular expressions look at the declaration, the DOCTYPE and names.
- One enum `XmlNode` and a role `XmlPart`: an attribute is a part that one gives, never a node that one finds.
- `+` is declared once for each kind of part, since an operand is not converted to a role. An array of elements has a constructor of its own.
- There is no DTD: one inside the document is refused, one outside is not fetched. So no entity grows and no file is read.

**Left.** A prefix used only inside a value, as in `xsi:type="xs:string"`, loses its declaration when an element is written back. There is no reader by pieces
for documents larger than memory, and none of bytes that obeys the declared encoding.

## `web`: #1858. Done 2027-01-01

**What was wrong.** An endpoint imported from four modules. A mistake of the client in a form was a 500. Every read of a body wanted a limit. Values of a
request were `text`, `int` and `boolean` only; `RequestJson` said `optional(name).text(default)` where all others say `maybe(name).text()`. Twelve error
types, eight of them for one wrong argument. A reply refused its own headers only when it was sent. A `WebRouting` had four actions, three of which said
"nothing" nearly always. A session could not change. `Cors` knew one origin and told caches nothing.

**API.** The table is in the changelog. `web`: `WebRequest`, `RequestValues`, `RequestMaybeReader`, `RequestJson`, `RequestJsonMaybeReader`, `WebRoute`,
`RouteParameter`, `WebLinks`; the replies; `WebRoutes`, `Scope`, `Resource`, `Get` and the other methods, `Route`, `Any`, `Around`, `Slashes`, `Fallback`,
`Files`, `WebSocket`; `WebRouting`, `RoutingExtras`, `RouteChain`, `Surrounding`, `ExceptionScope`; `Exception`, `WebError`. `web/session`: `Session` has
`has`, `int`, `boolean`, `maybe`, `+`, `-` and the view `Kept`; `Sessions.save`.

**Behaves differently.**
- A missing or wrong field of a form is a 422, as in JSON: the body was understood, its content was not. A path, a query, a header and a cookie stay 400.
- `json`, `form`, `text` and `bytes` read at most 1 MiB unless told.
- A chain of Arounds and scopes is built once, when the table is made, not for each request.
- `Cors` answers with the origin of the request, not with the one configured, and always with `Vary: Origin` unless it is `"*"`.
- `MemorySessions` drops expired sessions when their number has doubled since the last time, from 10000 on.
- `http` and `http/routing` are quicker for everybody: a header is checked by the native `field_fault` of `runtime/http`, and a route without parameters
  makes no new context.

**Speed**, ns for a request through a table, without a network:

| | Before | Now |
|---|---|---|
| plain text | 2094 | 1109 |
| `path().int` | 2899 | 1670 |
| `query().int` | 3241 | 2095 |
| a header | 2503 | 1347 |
| a cookie | 3465 | 2158 |
| a redirect | 2174 | 1248 |
| two Arounds | 3301 | 1909 |
| no route, 404 | 3519 | 2594 |
| JSON in, JSON out | 5176 | 3748 |
| a form | 3751 | 2488 |
| `Header("Content-Type", …)` | 408 | 99 |
| `Routes` of `http/routing`, `/` | 698 | 360 |
| `Routes`, `/notes/:id` | 1181 | 725 |

**Decided.**
- One module of 4000 lines, more than a third of it tests: an endpoint needs the request, a reply and the error at once, and the table needs all of them.
- The order of Arounds and exception scopes (#1503, #1512) did not change: an Around sees the reply that the client gets.
- `RequestValues` and `RequestMaybeReader` are roles, since a public constructor cannot take the hidden source of the values.
- A wrong argument is `InvalidArgument`, as everywhere; `WebError` is for what depends on the run: no such route, no such value, a process that failed.
- The address of `listen` is the loopback one unless told: a service is not open to the network by accident.
- `WebRouting` has two actions. What an element adds besides routes is one value, `RoutingExtras`.
- An array of routes is spread, `WebRoutes(routes...)`; there is no second constructor for it.

**Left.** `request.request()` and `request.context()` keep their names. No limit on the number of requests, no `ETag` of replies, no signed cookies without a
session.

## `uuid`: #1857. Done 2027-01-01

**What was wrong.** Five objects and a role were a UUID, so two equal ones of different makers did not compare with `==`, or compared false. No version 7,
though the comment only waited for a clock. No way to read the time of a UUID. The namespaces of the standard were typed by hand. The random ones wanted a
`SecureRandom()` each time. An error did not say where.

**API.** The table is in the changelog. `uuid`: `Uuid`, `RandomUuids`, `OrderedUuids`, `UuidNamespace`, `UuidHash`, `UuidVariant`, `UuidError`.

**Behaves differently.**
- A UUID from a name is hashed when it is made, not at the first question.
- `RandomUuids` takes any `Randomizing`, so a test can give `PcgRandom(seed)`.
- `bytes()` makes the array each time.

**Speed**, ns; Python is `uuid`.

| | Before | Now | Python |
|---|---|---|---|
| text read, the version asked | 407 | 236 | 714 |
| text read and written | 629 | 122 | 900 |
| from bytes and written | 234 | 69 | 813 |
| `bytes()` | 3 | 114 | 73 |
| a random one, written | 618 | 489 | 1797 |
| from a name, written | 479 | 180 | 1332 |
| of bits of one's own, written | 316 | 81 | |
| `order` | 475 | 15 | 74 |
| version 7, written | | 587 | 1973 |
| `time()` of version 7 | | 422 | |

**How.** The object holds its canonical text: to write it, to compare and to order it is then the work of a string. Five natives of `runtime/uuid` go between
the text, the bytes and the fields. Whole division must be written `(a / b).int()` in one expression: the quotient kept in a `let` is a rational, and cost
500 ns here.

**Decided.**
- One constructor for each thing a UUID is made from; names are told from text by the namespace. SHA-1 is the hash unless told, as RFC 9562 advises.
- Makers are `Distribution<Uuid>` with `sample()`: a program takes that role and a test gives its own.
- Version 7 has 12 bits of time within the millisecond, then 62 random ones (RFC 9562, 6.2, method 3). One object never goes back: after a tie or a clock
  set back it takes the next step. Two objects do not know of one another.
- `time()` of version 7 is the millisecond only: the 12 bits mean nothing in a UUID that somebody else made.
- Nothing makes versions 1 and 6: they give away the computer. Braces, `urn:uuid:` and text without hyphens stay refused.

**Left.** `SecureRandom.bytes(16)` is more than half of a random UUID: the call to the system.

## `url`: #1854. Done 2027-01-01

**What was wrong.** Four modules. A URL was `ParsedUrl(text).parts()`, its query a text to hand to another parser, its host four actions with four errors.
Building took a `Maybe` for each part. Nine error enums. The port of `https` was written out in six modules of `http`. A URL was checked and written anew two
or three times to be read once.

**API.** The table is in the changelog. `url`: `Url`, `UrlHost`, `UrlComponent`, `UrlQuery`, `QueryParameter`, `QueryMaybeReader`, `PercentEncoded`,
`PercentDecoded`, `PercentNormalized`, `UrlError`. `http`: `Request(url:)`, `get`, `post` and the other shortcuts of `HttpClient` take a `Url` as well as a
text; `FormBody` takes parameters one by one.

**Behaves differently.**
- Everything is checked in the constructor; there is no object that fails later. `query()` may still fail: a query need not be UTF-8.
- The bound of 8192 characters is on the text that is read (`maximum_size:`). A URL that is put together has none. No limit of 1024 segments.
- `normalized()` leaves a reference like `../faq` alone; it used to cut it to `faq`, which leads elsewhere.
- A port without a host (`http://:80/`) is refused. `Url(scheme:, host:)` takes `::1` without brackets.
- Offsets of a bad escape are of its `%`, in characters, in every reader. Bytes that are not UTF-8 in `PercentDecoded.string()` are `UrlError`, not `EncodingError`.
- The key of a pool of connections and of a scope has no default port: `https://example.org`, as browsers write an origin.
- A form of more than 10000 fields and a bad one are 400 in `web/request`, as before; the text of the second says `invalid form`.

**Speed**, ns; Python is `urllib.parse`.

| | Before | Now | Python |
|---|---|---|---|
| `https://example.org/a/b?q=1` read | 4471 | 1022 | 1886 |
| a URL with every part, a host in capitals | 7439 | 1350 | 2219 |
| `../c?x=1` read | 1285 | 426 | |
| a link resolved | 8039 | 926 | 2384 |
| two segments joined | 3975 | 213 | |
| a query of two, an integer read | 2081 | 367 | 1268 |
| a query of four with escapes | 4721 | 698 | 3403 |
| a query of two written | 1096 | 243 | 1757 |
| 20 characters encoded | 1339 | 77 | 783 |
| a form of three fields read | 4818 | 651 | |
| `Request(url:)` | 4589 | 1218 | |

**How.** One regex divides the text (RFC 3986, appendix B), each part is judged by the native `percent_normalized`, which gives the same string back when it is
canonical. The natives fail without a place; `percent_fault` finds it afterwards, so the good path pays nothing. Changes are successors of the object
(`^path = …`), so nothing is read again. The host is kept as text, and `host()` makes the name or the address when asked. IDNA lowers ASCII capitals without
its tables: 1319 ns to 55.

**Decided.**
- `UrlQuery`, not `Query`: a web application imports `db` beside it.
- `+` in the query of a URL is a plus, in a form a space: `UrlQuery(text)` and `UrlQuery(form: bytes)`. `web` reads queries as forms, as browsers write them.
- `url - "page"` keeps the other parameters as they are written; reading and writing them would make `%2B` of a `+` that a server takes for a space.
- No part is given as `Maybe`: there are `port_replaced(int)` and `port_removed()`. `Url(scheme:, host:, port:, path:)`, the rest by `+` and the changes.
- `port()` is the port to connect to, `Parts::port` the one that is written.

**Left.** The client still reads a URL more than once on its way (`http`).

## `unicode`: #1853. Done 2027-01-01

**What was wrong.** Two modules for three objects, and the form named at every normalization. An error where absence is an answer, and a float for 1/3. Categories
crossed the host as two letters and were compared with thirty texts. A text in its form already was built anew.

**API.** The table is in the changelog. `unicode`: `UnicodeCharacter`, `UnicodeCategory`, `Normalized`, `NormalizationForm`.

**Behaves differently.** `number()` is `Maybe<rat>`. Nothing else.

**Speed**, ns; Python is `unicodedata`.

| | Before | Now | Python |
|---|---|---|---|
| category of a Latin letter | 192 | 45 | 39 |
| category of `€` | 404 | 52 | |
| name | 175 | 77 | 204 |
| number of `½` | 153 | 115 | 33 |
| NFC of 57 ASCII characters | 757 | 33 | 38 |
| NFC of a text that is in NFC | 528 | 100 | 61 |
| NFC that composes | 521 | 477 | 602 |
| NFD that divides | 427 | 327 | 188 |

**How.** The natives of `runtime/unicode_character` and `runtime/unicode_normalization` are in `host/native_text.rs`. `character_category` gives the place of a
category in `UnicodeCategory`; a Rust test holds the order to the table, and an inline test the order of the enum. A text in its form, by the quick check
of UAX #15, comes back as the same string. `locale/case` asks categories by place too.

**Decided.** No object for groups of categories (a letter, a mark): a regex says that, `\p{L}`. The data stay at 17.0 for characters and 18.0 for forms, as before.

## `toml`: #1851. Done 2027-01-01

**What was wrong.** To read a file of settings a program imported two modules, and to walk it wrote a visitor of twelve actions. Four date types beside
those of `time`, a type for each kind of value, ten error enums. Nothing was written. TOML 1.0. Limits that had to be given all together.

**API.** The table is in the changelog. `toml`: `Toml`, `TomlMember`, `TomlKind`, `TomlSpecial`, `TomlMaybeReader`, `ParsedToml`, `TomlError`. The tree is in
`toml/internal/tree`, as in `plist`.

**Behaves differently.**
- TOML 1.1.0. Year 0000, second 60 and an unknown offset (`-00:00`) are not kept: `time` has no such values. Digits after the ninth of a second are cut.
- Offsets in errors are bytes, as in `json`; columns are characters. Places of values are RFC 6901 pointers.
- Limits: 128 levels, 1048576 values, 16 MiB (were 64, 10000, 1 Mi characters, 1024 members of a table).
- A key given twice is found when its table is finished or asked for, so a mistake in the text after it may be told first.
- `TomlSettings` of `config/document` takes a `Toml`; a float is its TOML text (`2.0`, was `2`); a document past the limits is `SettingError.unsupported`.
- The text has plain members first, then tables under headers. Comments are not kept.

**Speed**, ns; Python is `tomllib` 3.

| | Before | Now | Python |
|---|---|---|---|
| a document of one member | 1085 | 648 | 2031 |
| a small file of settings, 20 values | 13640 | 13619 | 41232 |
| 200 tables of 5 members | 943152 | 711972 | 2752722 |
| text by name | 236 | 29 | |
| integer of a table below | 773 | 52 | |
| two texts of an array | 1293 | 91 | |
| the small file written | – | 4761 | |

**How.** A scan over the bytes. Regexes judge numbers with signs, fractions and dates; a plain integer needs none. Members join the end of their table, and the
map of names is built once. (Until #1852 a map that started from a stored one was copied at each step, and `toml` had an action of its own for the first names.)

**Checked** with toml-test 2.2.0, its list for TOML 1.1.0: all 681 cases, and what the writer makes of each valid one is read back the same.

**Decided.** No native reader: it is faster than Python's without one. No typed lists (`texts(name)`): `list(name)` as in `plist`. An infinity is not a float,
as floats of the language are finite.

## `time`: #1850. Done 2027-01-01

**What was wrong.** Nine modules, so a program that read a date, added a day and printed it imported three. Values did not know their own text: readers
(`IsoText`), writers (`IsoDate`, `Rfc3339`, `DurationString`) and formatters stood beside them. Fifteen error enums, most without the place in the text. Two
names for one thing (`GregorianDay` and `day_number`, `DaysBetween` and `days_until`, `ZoneObservation` and `ZonedDateTime`, `Zoned` and `zone.instant`).
A duration was written `721/4s` and read by nothing.

**API.** The table is in the changelog. `time`: `TimeError`, `Duration`, `Instant`, `Weekday`, `Date`, `TimeOfDay`, `LocalDateTime`, `MonotonicInstant`, `Timing`,
`SystemClock`, `Now`. `time/zone`: `Fold`, `TimeZone`, `Zone`, `FixedZone`, `ZonedDateTime`, `Today`, `TimeZoneDatabaseVersion`.

**Behaves differently.**
- A text is refused at a place counted in characters; a day that the calendar does not have is refused at its field. Numbers that are no date are
  `out_of_range`. A pattern with a wrong field is `InvalidArgument`.
- `Duration.string()` has units from hours down; `d` is read but not written. ISO 8601 durations (`PT1H30M`) are not read.
- Patterns: `%-H`, `%3f`, `%6f`, `%9f`, `%.f`, `%z`. A `LocalDateTime` needs the date only, what is missing of the time is zero; a `TimeOfDay` needs its hour.
- `TimeOfDay("09:30")` is read without seconds.
- An offset may have seconds: RFC 3339 text of a moment before the zones, and a line of `logging`, write them (`+00:53:28`). `FixedZone` takes whole seconds
  below a day.
- `unix_seconds()` rounds down, before 1970 too.

**Speed**, ns.

| | Before | Now |
|---|---|---|
| duration made | 32 | 33 |
| duration, nanoseconds | 62 | 25 |
| duration written | 59 | 99 |
| duration read | – | 106 |
| now, of the system's clock | 124 | 122 |
| time elapsed since a reading | 407 | 292 |
| instant written | 125 | 137 |
| RFC 3339 read | 1526 | 341 |
| date made | 8 | 6 |
| date written | 179 | 138 |
| date read | 250 | 159 |
| days added | 59 | 38 |
| time of day written | 571 | 160 |
| local time, duration added | 1524 | 84 |
| local time read | 708 | 275 |
| date read by pattern | 1239 | 159 |
| local time read by pattern | 2292 | 246 |
| local time of a moment in a zone | 3402 | 309 |
| moment of a local time in a zone | 753 | 373 |

A duration is written slower because its text has units now; before it was the fraction.

**How.** One engine of patterns in `okkama-runtime-core/src/native/calendar.rs`, called by the host on the string where it is; the ISO forms are patterns with `%.f`
and `%z`. Arithmetic of local times goes by nanoseconds from 1970, so the numbers stay small. A zone is asked by whole seconds and gives every moment that
shows a local time; which one is meant is decided in `time/zone`.

**Decided.** How a duration is written was changed by #1930. Names of months and days are in
`locale/date`. A time that clocks skip is an error and never moved. `==` of two `ZonedDateTime` does not compile, as its zone is a role; compare the instants.
`time/zone` has a small clock of its own for its tests, as `testing/time` would be read by every program that uses a zone.

## `text`: #1849, #1848. Done 2027-01-01

**What was wrong.** A directory for one module, `origin` where the rest of std says `text`, no defaults, no lines. `Wrapped` ran paragraphs together.
`Shortened` gave the ending alone when the first word was too long, which is every text without spaces. Both broke a line at a no-break space and made
it an ordinary one (#1848, a bug of main too).

**API.** `text/layout` is `text`. `Indented(text, prefix = "    ")`, `Dedented(text)`, `Wrapped(text, width)` with `lines()`, `Shortened(text, width,
ellipsis = "…")` (was `placeholder`, required).

**Behaves differently.**
- An empty line between paragraphs stays, several become one. Lines of white space alone are empty.
- A first word with no room is divided between two clusters.
- An ellipsis wider than the width is left out, as in `TruncatedDisplay`; it was `InvalidArgument`.
- U+00A0, U+2007 and U+202F belong to their word.

**Speed**, µs.

| | Before | Now |
|---|---|---|
| two lines indented | 0.20 | 0.08 |
| 200 lines indented | 13.0 | 4.8 |
| two lines dedented | 0.24 | 0.11 |
| 200 lines dedented | 14.9 | 7.0 |
| three words wrapped | 0.15 | 0.08 |
| 1500 characters wrapped | 3.8 | 3.7 |
| three words shortened | 0.22 | 0.10 |
| 1500 characters shortened to 40 | 3.5 | 0.21 |

**How.** `okkama-runtime-core/src/native/layout.rs` is called by the host's text natives on the string where it is; the provider `misc` of runtime-core is gone.
`indented` is native again: in the language it is 2.7 times slower at 200 lines, above the 1.5 of #13.

**Decided.** Widths are characters here and columns in `terminal/width`; the two do not meet in one object. No argument for another first prefix: `"- " +
Wrapped(…).lines().join("\n  ")` says it. An empty line gets no prefix.

## `testing`: #1847. Done 2027-01-01

**What was wrong.** Every part of every check was required. Integers were reduced by halves only, arrays from the end only, and what throws not at all, so
the example reported was seldom the smallest. `maximum_size` capped the values at 65536 whatever the range. No texts, no objects out of values.
`testing/runner` read a form that no runner writes. Twelve error enums. Two objects for the same question, whether a test runs. Eight natives for a
counter and a file.

**API.** The table is in the changelog. Seven modules of twelve are left: `testing`, `testing/context`, `testing/property`, `testing/report`,
`testing/signal`, `testing/snapshot`, `testing/time`.

**Behaves differently.**
- The size of a case is 0 to 100, a share of the range and no bound. The reach of `AnyInteger` is the range to the power of size/100, so small, middling and
  large numbers come alike; lengths grow in proportion. The maximum of `AnyInteger` is included.
- `AnyFiltered` goes on with larger sizes when the small values do not meet the condition; before, a filter that refuses zero failed in the first case.
- A condition that throws is reduced like a false one.
- A text snapshot is compared without regard to line ends, in the file too, and shows the lines that differ. JSON is kept indented. Files are
  reached by path, so a symbolic link is followed; the size is not limited.
- `TestReport` gives one result for each sub-case, as JUnit of the runner does, and its `junit()` is byte for byte the runner's for the same run. `json()` of a
  report that was read is the document itself.
- Checks ask whether a test runs when they are checked, doubles and the clock when they are made.
- A closed `ManualClock` is `InvalidState`. Waits for the same moment wake in the order they came.

**Gone.** Positions and causes of failures, the start and the seed of a report: no runner writes them, a failure is its text.

**Speed**, µs.

| | Before | Now |
|---|---|---|
| one integer | 0.40 | 0.16 |
| one array of up to 20 integers | 4.5 | 0.89 |
| a property of 100 integers | 58 | 19 |
| 100 calls recorded and read | 6.8 | 1.25 |
| `ManualClock.instant()` | 0.046 | 0.020 |
| `ManualClock.advance()` | 0.57 | 0.20 |
| a report of 1000 tests read | 1476 | 897 |
| the same as TAP | 1232 | 276 |
| the same as JUnit | 2000 | 362 |
| start of a program with `net/tcp`, whole process | 16400 | 12600 |

**How.** A made value knows its simpler ones and makes them when they are asked for, so mapping and filtering need nothing of their own. Sub-modules
import `testing/context` and not `testing`, which brings regexes and diffs: twenty modules of std import `testing/time` for their tests, and every
program that uses them reads it. For the same reason the tests of `async/timeout` with a manual clock are in `async/internal/deadlines`.

**Decided.**
- Checks stay objects with `check()`. `Throwing` compares `text()` of errors: two values of the role `Error` cannot be compared with `==`.
- The seed of a property is 42 and not random: a test that fails today fails tomorrow. Who wants other values gives another seed.
- `check()` of a snapshot never writes; there is no environment variable for it.
- Generators are called `Any…`; `random` has `Choices` and `Shuffles` for one draw.

**Left.** A panic cannot be tested. TAP is not a format of the command line (#339). `blade test` is #1676.

## `terminal`: #1846, #1845. Done 2027-01-01

**What was wrong.** A session had to be opened, and its output and capabilities found, to write one red line; two objects opened it, three wrapped it and
three roles existed for those. A colour was a role and four objects, and a style always named both colours. The end of the input was an empty line. Eight
error enums. `cli` wrapped its help itself, because `WrappedDisplay` cut words. `move(1, 1)` went to the second row and column.

**API.** The table is in the changelog. Three modules are left of eight: `terminal`, `terminal/style`, `terminal/width`.

**Behaves differently.**
- Writing to a standard stream goes through `Stdout` and `Stderr`, so it keeps its order with what the program writes itself, and it waits like `Stdout`
  until a line ends, something is read, or `flush()`. Before, each write was a system call.
- A line over the limit stays to be read, and the terminal stays open. A secret that fails or is cancelled still closes it.
- A secret needs an input and an output that are terminals; before, only the controlling terminal would do. An LF is written after it.
- Default colours are not written: `1;33` instead of `1;33;49`.
- `WrappedDisplay` keeps several spaces inside a line, which `cli` joined.

**Speed**, ns.

| | Before | Now |
|---|---|---|
| width of 20 Latin letters | 4686 | 63 |
| width of 20 Russian letters | 4710 | 78 |
| width of 8 Japanese characters | 1821 | 270 |
| width of a text with two emoji | 2669 | 399 |
| cut 49 characters to 20 columns | 23397 | 250 |
| wrap 294 characters at 72 columns | 150 µs | 7.5 µs |
| a warning in yellow and bold, style included | 150 | 116 |
| a true colour as one of 256, style included | 53 (the colour alone) | 163 |

**How.** `display_columns`, `display_start` and `display_pieces` instead of an array of clusters and one of widths. Latin, Greek and Cyrillic characters
are counted without clusters and tables (`plain` in `runtime-core/src/native/unicode.rs`); a test compares that with the long way for every
character. `terminal_facts` asks about a stream without opening it. Opening is an ordinary call and not a future.

**Tests.** `okkama-cli/tests/terminal_pty.rs` runs `terminal/talk.ok` and `terminal/cancel.ok` under a pseudo-terminal.

**Decided.**
- One object that takes hold of the terminal by itself, as `Process` is one: there is no step to open it.
- Emphasis is six named arguments and no enum: `TextStyle(Color.red, bold: true)`.
- `size()` has zeros for what nobody knows; the program chooses 80 itself.
- The role `TerminalScreen` stays for tests of what draws. Reading and modes have no role.
- `cursor` and `alternate_screen` take a `bool`: `close()` restores both.

**For 0.12.8:** #1845 is a fix of `TerminalSession.move` there.

## `template2/generate`, `template2/html`: #1844. Done 2027-01-01

The language was decided in #1622 and #1647 and is not touched.

**What was wrong.** A source was walked one character at a time with several slices for each; the line of every generated line was counted from the
beginning. Each file was read twice, a layout was parsed for every page that uses it, each file was written with a sync to the disk. Four mistakes in
what was generated: a page that includes itself had no import; no comma before `content:` after a string; the source map of a call in `% layout`
was one character off; an import without quotes broke the registry instead of being refused.

**API.** The table is in the changelog. Blade and the language server call the program as before: `ROOT IN OUT …`, `FILE:LINE:COL: message`.

**Behaves differently.** Nothing is written when one of the templates is wrong; before, those before it were. Of two mistakes another one may be
told first. Code with nothing in it, `<% %>`, generates no line. Checked with the old generator beside the new one: 400 templates of the tests and
3,000 random projects give the same files, byte for byte, apart from the mistakes above.

**Speed.** ms, the whole process:

| | Before | Now |
|---|---|---|
| `examples/feedback-service`, 4 templates | 87 | 13 |
| a page of 10 KB | 176 | 28 |
| a page of 40 KB | 562 | 49 |
| 100 pages of 110 characters and a layout | 975 | 65 |

`HtmlOut.text(int)` 95 → 50 ns, `text(bool)` 98 → 56.

**How.** `FilterCode` in `template/internal/syntax`, which `template` uses too: `visible()` is the code with the characters of strings, regexes and
comments replaced, each at its offset, so brackets, commas and names are found by plain regexes; `until(mark, from)` finds the end of a tag.
`TemplateReading` keeps the pieces and the declarations of a template for all that include it.

**Decided.**
- Generated files are written with `write`, not `replace`: they are made again from the templates, and a sync costs 6.5 ms each.
- `FilterInput` and `FilterCall` stay public: generated modules import them.

**Left.** Two templates that include each other are an import cycle, and the compiler says so about the generated modules.

## `template`, `template/filter`: #1843. Done 2027-01-01

The language was decided in #1647 and is not touched.

**What was wrong.** The source was walked one character at a time with several slices for each, and every part counted the lines from the beginning
again. A place for an error was built for every part written. Three error enums; a place was an enum of one variant inside another. A filter
of one expression took three methods.

**API.** The table is in the changelog. `TextTemplate`, `HtmlTemplate`, `TemplateLimits` and the five built-in filters are called as before.

**Behaves differently.** A template with two mistakes may name the other one first. Checked with the old module beside the new one: 42,000
random templates and 30,000 random texts through `safe_url`, `js` and `json` give the same.

**Speed.** ns unless said otherwise; the page has 10,300 characters, 300 values and 100 filters.

| | Before | Now |
|---|---|---|
| reading 57 characters with 3 values | 22848 | 7990 |
| reading the page | 4027 µs | 773 µs |
| reading 10 KB without a tag | 1840 µs | 24 µs |
| writing 3 values | 1644 | 961 |
| writing the page | 144 µs | 73 µs |
| `js`, 19 characters | 3092 | 2027 |
| `safe_url`, 27 characters | 892 | 201 |

**How.** One regex finds the tags of the whole source. A part keeps its offset; the line and the column are counted when something failed. The size of a
piece in bytes (`template_output_size`) is served by `sparrow-core/src/natives.rs`.

**Shared with `template2`.** `template/internal/syntax`: `FilterChain(source, offset, end)`, `QuotedTemplateString(source, offset)` and
`FilterInvocation::Call::offset` speak in offsets only. `SourcePosition` and `SyntaxPosition` are gone.

**Decided.**
- `TemplateFilter` keeps `name()` and `validate()`: a wrong argument is found when the template is read, not when a page is shown.
- `TemplateLimits` stays an object, as `CsvLimits` is: six limits.

**Left.** `url` takes 1.3 µs for 19 characters in `url/percent`; it belongs to the revision of `url`. `js` spends 0.3 µs on each character that it escapes.

## `strings`: #1842. Done 2027-01-01

**What was wrong.** Five modules for one subject. Five enums that all said "this text is not that". `float()` refused an exponent, so it did not read
what `float.string()` writes, and a whole number of 309 digits stopped the program (#1841, also for the patch). `rat()` refused `1.25`, which its comment
promised. `Joined` failed past 10,000 items though nobody had asked. `JoinedParts` was an array collected backwards.

**API.** One module. The table is in the changelog. `Number`, `Truth`, `SplitFirst`, `SplitLast`, `Formatted` and `TextBuffer` are called as before.

**Behaves differently.**
- `Number(text).float()` reads `digits[.digits][e[+-]digits]`. A number past the largest float is the largest one in every spelling (#986).
- `Number("-0").float()` is -0, as `-0.0` was.
- `Number(text).rat()` reads a decimal, exactly. No exponent: `1e999999` would be a number of a million digits.
- A wrong base is `InvalidArgument`.

**Speed.** ns.

| | Before | Now | Python |
|---|---|---|---|
| `Number("42.125").float()` | 178 | 37 | 34 |
| `Number("42").float()` | 44 | 24 | |
| `Number("12345").int()` | 28 | 29 | 31 |
| an int of 24 digits | 175 | 125 | 54 |
| `Formatted` with two values | 123 | 123 | 143 |
| `SplitFirst`, both sides | 87 | 85 | 49 (`partition`) |
| `Joined`, 1000 strings | 31000 | 12000 | |

**Natives.** `float_parse` and `float_parse_valid` are in `sparrow-core/src/natives.rs` beside `int_parse`, and read the text in place. `int_parse_valid`
no longer makes the number.

**Decided.**
- No `maybe()` on `Number`. In std `maybe(name)` means "it may be absent", and a wrong text fails there too. A default for a wrong text is
  `try { Number(text).int(); } catch failure is StringsError { 80; }`.
- `Formatted` stays beside interpolation: its pattern is data, a translation for one.
- A plist still refuses a real outside a float.

**Left.** `write` of `TextBuffer` calls the runtime once for each value, 38 ns.

## `size`: nothing to change. 2027-01-01

One role, `Sizing`, with one action. Every collection of std does it; a program rarely names it.

## `statistics`: #1840. Done 2027-01-01

**What was wrong.** Every object walked any `Iterating` with a closure, arrays too, and the array was copied once more on the way to the runtime. A
population had two answers. `QuantileMethod` and `Population` said the same thing in two ways. One error with a text and three of other
modules. `Modes` was a collection for what is an array.

**API.** The table is in the changelog.

**Behaves differently.**
- A mean is the nearest float to the exact mean: 3000 random samples agree with Python's exact `statistics.mean`, of which `fmean` misses 664.
  Before, the mean of 49 ones was 0.9999999999999999 (#1839, also for the patch).
  Variances and the moments of pairs are taken from the exact means: a variance is within one unit of the last digit.
- `Pairs` of different sizes are refused by the constructor.

**Speed.** ns; 1000 values.

| | Before | Now | Python `statistics` |
|---|---|---|---|
| mean of 5 | 249 | 48 | 111 |
| mean | 17959 | 1683 | 3534 (`fmean`) |
| geometric, harmonic mean | 22260, 29295 | 4691, 2270 | 50271, 293452 |
| median | 25020 | 3516 | 34060 |
| quartiles | 25354 | 7694 | 34402 |
| deviation | 22310 | 2649 | 188735 |
| a fitted line | 91781 | 6460 | 52532 |
| correlation | 66037 | 6460 | 56243 |
| modes of words | 218276 | 236423 | 32870 |

**Natives.** They are in `sparrow-core/src/host/native_statistics.rs` and read the array in place. `statistics_paired` gives all the moments in one
call, `statistics_paired_valid` is gone.

**Decided.**
- Quantiles of a sample are the exclusive ones, of a population the inclusive ones; there is no third way to ask.
- No `Pairs` of ints: two kinds on two sides would be four constructors.

**Left.** `Modes` counts with `Frequencies`, 0.2 µs for each value: a map that is changed value by value. It belongs to `collections/frequencies`.

## `representation`: #1838. Done 2027-01-01

**What was wrong.** Three modules for one thing, two error enums. Lists of texts were wrapped one by one. `event_limit` meant both a value told
twice and a record too long. JSON was written through a checking decorator with two wrappers and two closures for each value, and a record
checked its names twice.

**API.** One module. The protocol (`Representation`, `Receiver`, `Fields`, `FieldReceiver`, `Items`, `ItemReceiver`) is as the owner decided in
#1644. The table is in the changelog.

**Behaves differently.**
- A `Record` or a row with a repeated name tells no field; before, it told those before the repeat.
- A wrong bound is `InvalidArgument` in the constructor. `maximum_depth: 0` is wrong too.
- `RepresentationJson.write` writes pieces of about 2000 characters, not each token.

**Speed.** ns for a row of four fields, 1000 rows.

| | Before | Now |
|---|---|---|
| a description read by a receiver that does nothing | 1000 | 200 to 400 |
| the same, checked | 2400 | 1350 |
| `RepresentationJson` of rows | 5500 | 1350 |
| `RepresentationJson` of a `Json` | 5800 | 2700 |
| a `Json` built and written, for comparison | 1000 | 1000 |

Python's `json.dumps` of the same rows made into dictionaries takes 490.

**Decided.**
- `RepresentationJson` makes the checks itself, with one receiver for the whole text. `CheckedRepresentation` is for readers that keep children
  and enter them later, as the templates package does.
- No document in between, as in #1644.
- `Null()` and `Scalar(…)` stay two objects: `Field("note", Null())` reads as it is meant.

**Left.** The package `okkama-templates` imports the old modules and pins a commit of std; it changes the imports and the error when it moves.

## `regex`: #1837. Done 2027-01-01

**What was wrong.** Seven modules for one thing, and two ways to do most of it: `regex.first(text)` beside `FirstRegexMatch(text, regex)`. The
limits, the parts of a text and replacements by template were only in the second way, which needed three or four objects. A match repeated
its interface in six objects. Nine error enums. Splitting, scanning and templates walked the text in Okkama, a native call for each step.

**API.** One module. `Regex` has the questions and the edits, `RegexMatch` what was found, `RegexMatches` walks a long text lazily,
`EscapedRegex` is as it was. The table is in the changelog.

**Behaves differently.**
- A match that is absent is `Maybe.none` and never an error.
- A wrong name, number or brace in a template is `RegexError.template` with its offset, also when nothing matches.
- `Regex(…)` still compiles at the first use, once.

**Speed.** ns; texts of 1000 matches, for each match.

| | Before | Now | Python `re` |
|---|---|---|---|
| `found` | 93 | 64 | 136 |
| `first` and a group as a number | 350 | 228 | 187 |
| `entire` and a group | 300 | 271 | 241 |
| `all` | 259 | 78 | 180 |
| a walk with a group of each | 310 | 156 | 207 |
| `parts` | 400 | 26 | 25 |
| `replaced` by a text | 45 | 44 | 166 |
| `expanded` by a template | 3100 | 52 | 267 |
| `replaced` by an action | 1940 | 300 | 258 |

**Natives.** `regex_state_all`, `_parts`, `_replaced` and `_template` do a whole text in one call. Eleven natives that did a step each are gone:
`regex_state_valid`, `regex_query_continue`, `regex_match_capture_name`, `regex_replacement_*`, `regex_substitution_*`.

**Decided.**
- An action is given in the parentheses, `replaced(text, (found is RegexMatch) is string { … })`: a trailing block is for the operations of
  collections only.
- `RegexMatches` stays beside `all`: it stops when the loop stops and holds at most 256 matches.
- `replaced` is always literal and `expanded` always a template, so a `$` in data is never read as a group.
- No count of replacements: `all(text).size()` gives it.

## `random`: #1836. Done 2027-01-01

**What was wrong.** Two modules that are used together. The source was the first argument and required, elsewhere in std it is the last and has a
default. Samples were taken out of a linked list, so a shuffle was quadratic; a weighted choice walked the weights and made an object for each.
Five error enums for wrong arguments.

**API.** One module. The table is in the changelog.

**Behaves differently.**
- Samples and shuffles come in another order for the same seed: Fisher and Yates from the front instead of removals. All other numbers of a seed
  are the same; 33 000 values of eleven distributions were compared.
- A sample of some values is the beginning of the shuffle of the same seed, however it is drawn.

**Speed.** PCG, ns; 1000 values.

| | Before | Now | Python `random` |
|---|---|---|---|
| `int(0, 1000)` | 87 | 85 | 117 |
| `float()` | 66 | 63 | 25 |
| `int(0, 1000)` of the system's source | 114 | 110 | 1067 |
| normal, gamma, beta, von Mises | 333, 483, 977, 626 | 330, 466, 935, 595 | 182, 481, 957, 459 |
| `Choices` | 89 | 87 | 105 |
| `WeightedChoices` | 6157 | 318 | 17716 |
| `Samples` of 10 | 81400 | 4850 | 1467 |
| `Shuffles` | 3980000 | 262000 | 89700 |

**Decided.**
- The default source is the system's, never a seeded one: what is forgotten is then only slow, not guessable.
- `SystemEntropy` of `crypto` stays beside `SecureRandom`: ciphers ask for bytes only, and a test gives them `Entropy.fake()`.
- `sample()` stays the one action of a distribution; `uuid` has distributions too.

**Left.** A step of a shuffle is two calls of the runtime for the array and one for the number, three times Python's time.

## `plist`: #1834. Done 2027-01-01

**What was wrong.** Three modules, nine value objects, two roles and a protocol of printing for what is one tree; twelve error enums. None of it
looked like `json` and `cbor`. A dictionary of more than 1024 members could be read from a file and not through `get`. A moment with a fraction
of a second could neither be written to the binary form nor read from it, and `clock.instant()` always has one. Reading the binary form
searched all objects for the end of each.

**API.** One module, one value `Plist`, one error `PlistError`, `ParsedPlist(bytes or text).root()`, `xml()` and `binary()`. The table is in the
changelog.

**Behaves differently.**
- XML is written with the DOCTYPE, a tab for each level and a line for each element, as `plutil` writes it.
- A date loses its fraction of a second in XML and is the nearest float in the binary form, instead of being refused.
- The limits are 16 MiB, 1048576 values and 128 levels, as in `cbor`, instead of 1 MiB, 4096 and 64. The names of members are not counted.
  Writing has no limits: the value is there already.
- Equal texts and integers are one object in the binary form, and its numbers are as narrow as they can be.
- A hexadecimal `<integer>` is read. The DOCTYPE is skipped and not compared with Apple's; a DTD inside the document is refused.
- Binary objects may overlap, which no reader forbids.

**Speed.** µs, best of 5; `info` is a small settings file, `big` has 600 dictionaries of five members.

| | Before | Now | Python `plistlib` |
|---|---|---|---|
| read `info`, XML | 54 | 17 | 50 |
| read `info`, binary | 29 | 6 | 20 |
| write `info`, XML | 126 | 10 | 27 |
| write `info`, binary | 77 | 33 | 44 |
| read `big`, XML | 10400 | 3070 | 8100 |
| read `big`, binary | 31700 | 780 | 1960 |
| write `big`, XML | 20200 | 1940 | 4370 |
| write `big`, binary | 15100 | 3750 | 4980 |

**Decided.**
- The reader of XML is its own, over bytes, and no longer the one of `xml`: a property list has nine elements and no attributes.
- No `null` and no conversion between integers and floats: the format has neither.
- `PlistUid` is an object, because `Plist(7)` is an integer.
- The tree and the places are in `plist/internal/tree`: a public constructor cannot name a hidden type.

**Checked** against `plutil` and `plistlib`: 300 random values in both forms, and 4800 damaged files, which are read or are a `PlistError`.

## `parallel`: #1833. Done 2027-01-01

**What was wrong.** The items went in batches, and a batch took as long as its slowest item. A worker decoded, verified and checked the whole
program for each item, on a new thread. The results were a reversed view of a linked list, called `Sequencing`. An error enum for one wrong
argument.

**API.** `ParallelMap(items, action, workers:)` with `results() is @R`, instead of `ParallelMapped(origins:, action:, workers:)`. The items are an
array. `workers()` and `InvalidWorkerCount` are gone.

**Behaves differently.** A free worker takes the next item. After an error no item is begun, and those that run are stopped, as before; but
since there are no batches, an item after the failed one may have run.

**Inside.** As many lanes as workers take indices from one counter; the futures are kept in the order of the items. In the runtime
(`serve_pool` of `sparrow-core/src/lib.rs`) a worker keeps one VM thread and one checked program; each item gets a copy of it with a heap, globals,
receiver and host session of its own. A plain `spawn` has a process for each call, as before.

**Speed.** ms, four workers, best of 3:

| | Before | Now | Python `Pool.map` |
|---|---|---|---|
| 4 small items, with the start of the workers | 7.8 | 7.6 | 50 |
| 4000 small items | 501 | 143 | 107 one by one, 50 in chunks |
| 40 000 small items | — | 1375 | — |
| 32 items, every fourth 12 times longer | 419 | 160 | — |

**Decided.** No chunks: an item that is shorter than its way to a process is better done in place. No machine code is shared between items.

**Left.** An item costs its worker some 140 µs, most of it for a new runtime. `for await` over the results as they come.

## `os`, part 3 (helpers): #1831. Done 2027-01-01

`os/port`, and `ByteInput` of `io`. The model of the port and its protocol are as they were.

**What was wrong.** A call cancelled while it was written left half a frame to the helper, which spoiled every call after it (in 0.12 too: a
ticket of 0.12.8). `ByteInput` copied all it held for each piece that came, so a large frame took time by the square of its size. A call set two timers and
took three locks. Requests, messages and replies carried a `Json` and a `Cbor` each and asked at every step which one counts.

**API.** `PortFailure` is `PortError`. `PortReply(json, bytes)`, `PortReply(cbor, bytes)` instead of four named arguments.

**Behaves differently.**
- A helper whose request was cut short is stopped; the calls that wait on it end with `PortError.crashed(method, "stopped: a request to it was
  cut short")`. A call cancelled while it waits for its answer leaves the helper alone.
- The detail of a crash names the signal by its number.

**Inside.** Roles `PortPayload` (what is sent) and `PortMembers` (what came), with a JSON and a CBOR object each. `ByteInput.ensure` gathers the
pieces and joins them once, also when it is cancelled, so no byte is lost. `ByteInput.line` still joins at each piece: a line is short.

**Speed.** ms, the same build without PGO before and after, best of 3, to the Rust helper `text_helper` and back:

| | Before | Now |
|---|---|---|
| 1 MB | 1.6 | 1.2 |
| 4 MB | 13.2 | 4.9 |
| 15 MB | 137 | 15.3 |

A small call takes 48 µs, 53 before; 19 in a blocking Python client of the same helper. The rest is spread over the tasks of the call, with
nothing that stands out.

**Left.** A pool that starts its helpers ahead of the first call.

## `os`, part 2 (environment, accounts, platform, storage): #1830. Done 2027-01-01

`os/environment`, `os/account`, `os/platform` and `os/storage` are rewritten. `os/directory` needs no change.

**What was wrong.** Operators did not work with an `Environment`. `SearchPath` was a sequence with a cursor of its own and could not find a program.
Fourteen error enums for four modules. `Platform` and `Host` were two objects about one machine. `Storage(path:).usage()` took its numbers as texts
out of a map. `User(...)` and `Group(...)` had a sequence and a cursor of their own.

**API.** The table is in the changelog. `Environment`: `in`, `+` with a map, `-` with a name, `text`, `int`, `boolean`, `list(name, separator)`,
`paths(name)`, `program(name)`, `maybe(name)`, `variables`, `home`, `temporary`; `EnvironmentError = (missing, invalid)`. `User()`, `User(name)`:
`name`, `id`, `home`; `Group(name)`: `name`, `id`, `users`; `AccountError`. `Platform`: `operating_system`, `architecture`, `byte_order`,
`processors`, `host_name`. `Storage(path)`, `Storage(capacity:, available:)`: `capacity`, `available`, `used`, `fits`.

**Behaves differently.**
- To ask for a variable by an impossible name is no error. An impossible entry of the process is left out; before, `Environment()` failed.
- `home()` no longer puts HOMEDRIVE and HOMEPATH together on Windows, where the library does not run programs either.
- A `Storage` reads at its construction, as an `Environment` does; a new one asks again.
- A machine without a name is `localhost`.
- An empty name is refused when a `User` or a `Group` is made.

**Natives.** `environment_add`, `environment_diff` and `environment_home` retired, `environment_program` new: it is the search that
`Command` does (`program_file` in `process_host.rs`). `storage_usage` gives two ints. 578 natives.

**Speed.** µs for a turn of the benchmark, best of 5. Before is the installed 0.13 build with PGO, now is a build without it.

| | Before | Now |
|---|---|---|
| `environment-values`: make, `+`, `-`, three reads | 2.35 | 2.62 |
| `os-environment-read`: make, five reads, the platform | 2.11 | 2.10 |
| `os-search-path`: now with a search for a program | 2.86 | 2.52 |
| `host-facts` | 0.66 | 0.74 |

**Decided.**
- An absent home directory is the absence of `HOME`: `EnvironmentError.missing("HOME")`, not an error of its own.
- `once let` cannot keep what the system says, so a `User` asks at each question, and `Storage` is a snapshot.
- `env.list(name)` splits at the separator of paths unless told otherwise, as before.

## `os`, part 1 (commands, processes, signals): #1829. Done 2027-01-01

`os/command`, `os/process` and `os/signal` are rewritten; `os/run`, `os/command_capture` and `os/pipeline_capture` are no more.

**What was wrong.** Reading the output of a program took four objects, `Run` was a second way to do it, and a pipeline had objects and errors
of its own. A `Process` had blocking and asynchronous streams, and one that was read through both failed while it ran. It could be made and not
started, so each action asked. Two enums `Signal`, of three signals each. Nine error enums. A command could not use the terminal.

**API.** The table is in the changelog. `Command(program, arguments...)`, or a list and `directory:`, `environment:`, `input:` (text or bytes),
`limit:`; `text()`, `bytes()`, `completion()`, `exit()`, `process()`, `string()`, `::Parts`. `Pipeline(commands...)`: the same and
`completions()`. `Commanding` is the role of both and of `FixedCommand`. `CompletedCommand`: `exit`, `success`, `text`, `bytes`, `errors`,
`error_bytes`. `Process`: `write`, `writeln`, `finish`, `bytes`, `text`, `lines`, `errors`, `exit`, `signal`, `running`, `id`, `close`.
`enum Exit = (code(code), signal(signal))`, `ExitStatus`, `ProcessError`, `Signal`, `SignalNumber`.

**Behaves differently.**
- A process is started when it is made, and closed as soon as nobody holds it; before, the garbage collector found it some time later.
- `exit()`, `running()` and `id()` answer after `close()`. A signal to a process that has ended is no error.
- `errors()` of a completed command never fails: what is not UTF-8 is U+FFFD.
- In a pipeline a command that is stopped by a broken pipe, as in `yes | head -1`, has not failed.
- `string()` is the line as one would type it in a shell, not `Command(program: …)`.
- A command takes the environment of the program when it is made, not when it runs. Nothing can change it between the two.

**Natives.** 30 retired, 15 new: `process_start`, `_read`, `_write`, `_finish`, `_exit`, `_signal`, `_running`, `_id`, `_close`, `_closed`, and one
`process_capture` for a command and for a pipeline, with `captured_exit`, `_output`, `_errors`, `_overflow`. The pipes stay with Tokio. 580
natives.

**Speed.** µs, best of 5. Before is the installed 0.13 build with PGO, now is a build without it. The time is that of the system: `fork` and
`exec`.

| | Before | Now | Python |
|---|---|---|---|
| `true` | 984 | 988 | 1822 |
| `echo` for its text | 1032 | 1011 | 1893 |
| A pipeline of three `cat` | 1546 | 1534 | 4312 |
| 1 MB of output | 1415 | 1458 | 2379 |
| A line to a running `cat` and back | 11 | 12 | 5 (blocking) |

**Decided.**
- No blocking streams of a process: an asynchronous one does the same and does not hold up the others.
- `Exit` is an enum, so an error can carry it and a test can compare it.
- The parts of a pipeline keep their own limits, environments and directories; only the first has an input.
- A command that is given an input has no `process()`: its input is what the program writes.
- A fake command is an object of `os/command`, as `FixedResolution` is of `net/dns`.

**Left.** Signals to a group of processes; a `Process` with the input or the errors of the program.

## `numbers`: #1828. Done 2027-01-01

`numbers/bigint`, `numbers/bigrational` and `numbers/float` are no more; `math/integer` is new.

**What was wrong.** An `int` has any size, and `BigInt` held an `int`: all but four of its actions repeated an operator. `BigRational` was
`rat` with other names. `ShortestFloat` looked for the shortest decimal with big fractions, up to 17 tries, although `string()` of a float is
that text. Eight error enums.

**API.** The table is in the changelog. New: `Integer(n)` with `bits()`, `gcd(other)`, `lcm(other)`, `power(exponent, bits:)`;
`IntegerError.limit(bits)`; `Decimal(value is float)`. Gone: `BigInt`, `BoundedPower`, `BigRational`, `ShortestFloat`, `InvalidBigInt`,
`BigDivisionByZero`, `InvalidBigExponent`, `InvalidBigPowerLimit`, `BigPowerLimitExceeded`, `ZeroBigRationalDenominator`,
`BigRationalDivisionByZero`, `InvalidFloatRepresentation`.

**Behaves differently.**
- A division by zero stops the program, as the operators do; it was an error to catch.
- `power()` may compute a number up to twice the limit before it refuses it. A larger one is refused before.
- `Decimal(0.1)` is 0.1, not the binary value of the float, which is what Python gives.

**Natives.** `runtime/integer` (`int_bits`, `int_gcd`) in place of `runtime/bigint`; they take an int, not its digits. `runtime/format` is gone
with its copy of `sprintf`, about 500 lines of Rust: `ShortestFloat` was its only user. The runtime takes no array of `any` any more.

**Speed.** ns, best of 6 runs. Before is the installed 0.13 build with PGO, now is a build without it.

| | Before | Now | Python |
|---|---|---|---|
| `gcd`, small numbers | 45 | 20 | 69 |
| `gcd`, 62 bits | 300 | 250 | 259 |
| `gcd`, 634 and 562 bits | 36448 | 8080 | 2026 |
| `lcm` | 43 | 17 | 94 |
| `power(n, bits: 4096)` | 47 | 48 | 111 |
| `bits()` of a small number | 13 | 9 | 38 |
| `bits()` of 1015 bits | 2003 | 97 | 63 |
| A float to a `Decimal` | 8277 | 230 | 594 |

**Decided.**
- No type of integer beside `int`, and none of fraction beside `rat`. `Integer` asks about a number; the answers are ints.
- `gcd` of numbers of one machine word is Euclid in Okkama: compiled, it is faster than a call of the runtime. Long numbers go to the
  runtime, very long ones come down to 8192 bits first by steps that a time limit can stop.
- `math`, not `numbers`: there was one module left, and `math` already had `Decimal`.

**`operators`** was read with it: a role for each operator that an object may have; nothing to change.
`Dividing` and `Remaindering` have no user in std now.

**Tests.** Inline; OCS `L09.integer.arithmetic`, `L09.integer.rejections`. Micro benchmarks `math-integer-work`, `decimal-of-float`,
`operator-adding`; `bigint-add`, `bigrational-normalize`, `numbers-bigint-arithmetic`, `numbers-rational-arithmetic` and
`numbers-float-sign` went with their objects, since `int-big*` and `rat-*` measure the language.

## `net`, part 3, connections: #1827. Done 2027-01-01

`net/tcp`, `net/tls`, `net/udp`, `net/unix`, `net/failure`, new `net/internal/failure`; `net/stream`, `net/tcp_racing` and `net/multicast` are
no more. With it `http/exchange`, `http/request_context`, `http/server` and everything that opens a connection.

**What was wrong.** A program asked a connection for `input()` and `output()` before it could do anything. Each write started a group of tasks
with two events and three cleanups. One failure had three objects around it and no name that `catch` could use; the message did not say
which address. TLS hid the cause of every failure. Options, the two ends, a Unix path and a multicast membership were objects of their own.
There was no short way to connect with TLS. Two sends at once on one UDP socket failed.

**API.** The table is in the changelog. A connection of TCP, TLS or Unix `does AsyncReading, AsyncWriting, Closing` and has `bytes(limit)`,
`write(…)`, `finish()`, `refuse()` (not TLS), `local()`, `remote()`. New: `NetworkError` as an enum, `TlsError`, `TlsConnecting`, `next()` of
the listeners, `UdpSocket.join()`, `UnixPairing`. Gone: `TcpOptions`, `TcpListeningOptions`, `TcpRacing`, `TcpEndpointRace`,
`InvalidTcpRace`, `StreamConnection`, `StreamReading`, `StreamWriting`, `StreamFailure`, `ConnectionEndpoints`, `TlsReading`, `TlsWriting`,
`TlsFailure`, `TlsPhase`, `InvalidTlsPolicy`, `InvalidTlsIdentity`, `TlsDetails::Session`, `UdpOptions`, `UdpMembership`,
`DatagramTooLarge`, `MulticastOptions`, `MulticastJoining`, `InvalidMulticastGroup`, `UnixAddress`, `UnixEndpoint`, `UnixError`,
`UnixReading`, `UnixWriting`, `UnixPaired`, `UnixSocketsUnsupported`, `NetworkFailure`, `NetworkFailureKind`, `NetworkOperation`,
`NetworkClosed`.

**Behaves differently.**
- A failure under TLS that is one of the network is a `NetworkError`. So the HTTP client sends a request again when a kept TLS connection
  turns out to be gone, also when the server left without `close_notify`; before it did so only without TLS.
- `TcpConnecting(host:)` takes an address as well and does not look it up.
- Two reads at once are `InvalidState`, not a failure of the network. Two writes at once go one after another; UDP sends do not wait.
- A Unix path where there is no socket is `NetworkError.refused`, as one where nobody listens any more.
- A write that is cancelled half-way closes the connection, as before.
- `send()` of UDP answers nothing: a datagram goes whole or fails.

**Natives.** The message of a socket failure ends with the text of the system. New codes `busy`, `not_found`, `truncated`. Reads go into memory
that is not cleared first; TLS reads the network into its own buffer. The shutdown of a half that is gone already succeeds.

**Speed.** µs, median of 5, on the loopback. Before is the installed 0.13 build with PGO, now is a build without it; Python is asyncio.

| | Before | Now | Python |
|---|---|---|---|
| TCP, 3 bytes there and back | 24.1 | 23.7 | 57.8 |
| TCP, connect and accept | 69.1 | 61.6 | 157.0 |
| TCP, 16 KB one way | 46.6 (11.2 to 46.9) | 8.2 | 5.3 |
| TLS, 3 bytes there and back | 27.9 | 20.4 | 69.3 |
| Unix pair, 3 bytes there and back | 10.1 | 9.6 | 37.3 |
| UDP, 3 bytes there and back | 41.6 | 39.2 | 49.2 |

**Decided.**
- No role for "a connection": a role cannot extend other roles, and `AsyncReading`, `AsyncWriting` and `Closing` say what is needed.
- `finish()` of TLS says goodbye and closes both directions, since TLS 1.2 has no half-closed state.
- `NetworkError` has no variant for the operation: the message says it.
- `socket()` of `TcpConnection` is public because `net/tls` takes the connection over; programs have no use for it.

**Left for later.** A TLS configuration is built for each connection and no session is resumed. Python still writes 16 KB faster; the
likely reason, not measured, is that a large write waits for the event loop after each piece that the system takes.

## `net`, part 2, name resolution: #1826. Done 2027-01-01

`net/dns`.

**What was wrong.** A table of hosts for a test took three objects and had four constructors. Four errors for one question, and "try later"
was only a text in one of them. A resolver answered with a `Sequencing`. 256 addresses were the limit.

**API.** The table is in the changelog. `Resolving` has `async addresses(host) is @IpEndpoint` and `async name(address) is HostName`. New:
`DnsError`. Gone: `HostAddresses`, `AddressName`, `UnknownHost`, `UnknownAddress`, `DnsFailure`, `ResolutionLimitExceeded`. In `http/endpoint`
`HttpEndpointSelection.endpoints()` is `@IpEndpoint` too.

**Behaves differently.** A host without addresses in a table is `InvalidArgument`. An address that several hosts have is named after the first.

**Decided.** The names of a table are texts, as in every other constructor of `net`: `HostName` and `IpAddress` are made inside.

## `net`, part 1, addresses: #1825. Done 2027-01-01

`net/ip`, `net/ip_registry`, `net/endpoint`, `net/public_suffix`, `net/interface`.

**What was wrong.** A question about an address took an enum and a set. No endpoint and no network could be read from text, though
`string()` wrote it. A port was behind a view. Five errors for one thing. A network was not walked by `for`. Nobody could get a
`NetworkInterface`, which multicast asks for. A plain host name went through the tables of IDNA twice.

**API.** The table is in the changelog. New: `InvalidAddress`, `NetworkInterfaces`, `IpAddress.unmapped()` and the eight questions,
`IpNetwork(text)`, `first()`, `last()`, `prefix()`, `order()`, `cursor()`, `IpInterface(text)`, `IpEndpoint(text)`, `HostEndpoint(text)`,
`port()` of `IpEndpoint`, `HostEndpoint`, `TcpListener` and `HttpServer`, `zone()`. Gone: `IpProperty`, `properties()`, `IpAddresses`,
`broadcast()`, `IpNetwork::Mask`, `IpEndpoint::Parts`, `HostEndpoint::Parts`, `TcpListener::Local`, `HttpServer::Local`,
`InvalidIpAddress`, `InvalidIpPrefix`, `InvalidHostName`, `InvalidPort`, `InvalidIpv6Zone`, `MissingRegistrableDomain`.

**Behaves differently.**
- An `IpAddress` keeps its bytes; the text is made when it is asked for.
- `NetworkError.error()` answers for every native failure; one that it does not know is `NetworkFailureKind.other`.
- `no_proxy` takes a network only without zeros before its prefix: `10.0.0.0/08` is no entry.

**Natives.** `runtime/net`: `ip_parse(text)` gives the 4 or 16 bytes, `[]` for another text; `ip_format(bytes)`;
`ip_endpoint(bytes, port)` makes what the sockets take. `runtime/network.network_interfaces()` is new. `registrable_name` gives `""` for a
public suffix. `runtime/net` is pure, so `once let` may use an address.

**Speed.** ns, best of 14. Before is the installed 0.13 build with PGO, now is a build without it:

| | Before | Now | Python |
|---|---|---|---|
| IPv4 read and written | 341 | 184 | 1441 |
| IPv6 read | 659 | 90 | 1890 |
| `private()` | 260 | 34 | 132 |
| An address in a network | 63 | 17 | 89 |
| A network | 496 | 58 | 2486 |
| 256 addresses walked | 148666 | 20879 | 37404 |
| An endpoint written | 54 | 135 | |
| The same with a zone | 428 | 232 | |
| `HostName("www.example.org")` | 4830 | 72 | |
| `HostName("bücher.example")` | 5837 | 1828 | 11174 |
| `registrable(host)` | 6664 | 390 | |

An endpoint is written slower because the address no longer carries its text. Python's figure for a host name is its `idna` codec.

**Decided.**
- `global()` is true for an address that is global and nothing else, so `PublicEndpoints` needs no other question. `::ffff:8.8.8.8` is
  not global: ask `unmapped()`.
- `for network` walks every address, the first and the last too: which of them a machine can have depends on the network.
- `reserved()` follows the IANA column, so 127.0.0.1 and fe80::1 are reserved too.
- The port in the text of an endpoint is obligatory; the default port of a scheme is a matter of the URL.
- `NetworkInterface` keeps its constructor: a test makes one.

## `mail`, part 5, IMAP: #1821. Done 2027-01-01

**What was wrong.** Nothing connected or signed in. Each command was an object that began it in its constructor and gave a future; a number,
a validity, a set, a name and a mailbox of numbers were five objects; about 25 error enums and seven objects of limits. An answer was read
byte by byte and parsed three times. A line of more than 8 KiB was an error, so a search that found 4000 messages failed.

**API.** The table is in the changelog. New: `ImapConnecting`, `ImapStep`, `ImapError`, `ImapDatum`, `ImapChange`, `ImapState`, `ImapFolder`,
`ImapMessage`, `ImapCopied`; in `mail/imap_search` `MarkedMail`, `BeforeMail`, `HeaderMail`, `TextMail`, `NewerMail`, `ListedMail`. The names
that are gone: the modules `mail/imap_command`, `imap_command_reading`, `imap_data`, `imap_exchange`, `imap_message`, `imap_metadata`,
`imap_name`, `imap_reading`, `imap_response`, `imap_session`, `imap_state` with all that was in them, `mail/internal/gathering`,
`ImapFeature`, `ImapCapability`, `ParsedImapCapabilities`, `ImapUidValidity`, `ImapSequence`, `ImapUidSet`, `MailboxUids`, and every
`…Limits`. `ImapMailbox` was an entry of the list and is now the open mailbox. Internal: `mail/internal/imap` has the words of the
protocol; `MailLink` got `line()`, `part()`, `wait_longer()`.

**Behaves differently.**
- `MailLink` limits the silence of a server, not a whole step; this holds for SMTP and POP3 too.
- Everything is read with PEEK: only `mark()` and `flag()` change a flag.
- An answer that is not known is left out, and what a server adds to a known one does not break it.
- A message that went away is left out of `fetch()`; `message()` and `bytes()` say `gone`. What a server did not tell of a message is none
  in it, and two answers about one message are joined.
- A status may have a code and no text, as Gmail sends it, and any bytes in the text (#1822 has the same for 0.12).
- An `ImapUid` of another mailbox, or of one that was numbered anew, is `stale` before anything is sent.
- Commands that are started together wait for each other, and one that comes during `changes()` interrupts the waiting for its time.

**Speed.** In memory, µs, best of 7:

| | Before | After | Python |
|---|---|---|---|
| 1000 heads fetched, subjects read | 487708 | 18470 | 19400 |
| A message of 4 MB | 17733 | 1866 | 160 |
| 1000 messages searched | 3913 | 211 | 96 |
| 4000 | an error | 573 | 301 |

Python's figure is `imaplib`, which gives bytes: it does not read flags, dates and numbers, nor the message of 4 MB, and we do.

**Decided.**
- TLS from the first byte is the default (RFC 8314), as for POP3; the password goes over plaintext when that is asked for.
- `move()` needs MOVE of the server: a copy and a removal are not one step, and a program that can live with that writes them.
  `remove()` needs UIDPLUS for the same reason: without it, `expunge()` removes what others have marked too.
- An `ImapUid` knows its mailbox and validity, so it can be kept between runs and cannot be used in a wrong place.
- `changes()` gives what happened, the program's own changes too, and not the answers of the server. IDLE is begun anew every 29 minutes.
- A server without IMAP4rev1 is refused. No limits: a server that a program signs in to is trusted with memory.
- Literals up to 4096 bytes go without waiting with LITERAL+ or LITERAL-; the first answer of SASL goes with the command when SASL-IR is
  offered; ESEARCH is used when offered. None of this is a parameter.
- `ImapOpened` and `ImapWire` are public only because `ImapMailbox` takes them; nothing else needs them.

**Left for later.** COMPRESS, CONDSTORE and QRESYNC, UTF8=ACCEPT, NAMESPACE, quotas, the parts of a message (BODYSTRUCTURE).

## `mail`, part 4, POP3: #1820. Done 2027-01-01

**What was wrong.** Nothing connected or signed in: the program did it, and gave the session seven arguments. A number of a message was an
object in an object, an identifier could throw. Four modules, seven error enums, two objects of limits; more than 4096 messages were an
error. A reply was read byte by byte.

**API.** The table is in the changelog. New: `PopConnecting`, `PopState`, `PopStep`, `PopError`. The names that are gone: the three
modules, `PopNumber`, `PopIdentifier`, `PopFeature`, `PopListing`, `PopListingLimits`, `PopMailboxState`, `PopMailbox`, `PreviewedPopMail`,
`PopDeleteReset`, `PopCommand`, `PopSimpleCommand`, `PopMessageCommand`, `PopReply`, `PopReplyMode`, `PopReplyLimits`, `PopReplyDecoder`,
`ParsedPopReply`, `PopReplyReading`, `PopReplyRead`, and the enums. Internal: `MailLink.block()` reads up to a line of one dot;
`mail/internal/testing` has the server by a script for the tests of SMTP, POP3 and IMAP.

**Behaves differently.**
- UIDL is asked for when the server offers it or has no CAPA. A list without identifiers, or with some, is no error.
- TOP is sent whether or not the server offers it; its refusal is `PopError.rejected`.
- With PIPELINING, LIST and UIDL go together, and so do up to 100 DELE.
- A status line may have bytes beyond ASCII, and 4096 of them.
- An answer that is not POP3, a lost connection, a timeout and a cancellation close the session; a refusal does not.

**Speed.** In memory, µs, best of 5:

| | Before | After | Python |
|---|---|---|---|
| A letter of 40 KB taken | 4233 | 71 | 153 |
| One of 4 MB | 419035 | 3730 | 15484 |
| 1000 messages listed with identifiers | 9728 | 887 | 893 |

Python's figure is `poplib` without reading the message, which ours does.

**Decided.**
- TLS from the first byte is the default (RFC 8314); SMTP begins on 587 as its providers do.
- The password goes over plaintext when `MailSecurity.plaintext` is given: a mailbox has no use without a login.
- The answers of SASL go one by one, never in the AUTH command: Microsoft 365 takes a token only so.
- An action takes the `PopMessage` of the list. A program that has only a number writes `PopMessage(3)`.
- One block has at most 256 MiB. This is not a parameter: it only stops a server that never ends.

**Left for later.** APOP is not there: MD5, and the servers have TLS. `LANG` and `UTF8` (RFC 6856).

## `mail`, part 3, mailboxes on disk: #1819. Done 2027-01-01

**What was wrong.** Mailboxes of other programs were refused: the letters P and a–z, a repeated letter, a file in cur/ without `:2,`; an
mbox with CRLF, without the last empty line, with UTF-8 in its `From ` line (#1818 has the same for 0.12). A flag took two objects, a change
of flags an object of its own. Every message was read and parsed to list the box, at most 1000 of them. The writer of an mbox had to make
the `From ` line. Both kinds left lock files that no other program knows, and shared no role. Eleven error enums.

**API.** The table is in the changelog. New: `mail/flags` (`MailFlag`, `MailFlags`), the role `MailKeeping`, `KeptMail`. `MailError` got
`missing` and `locked`. The names that are gone: `mail/mbox_store` as a module, `MailFlagKind`, `SystemMailFlag`, `SystemFlag`, `KeywordFlag`,
`StoredMail`, `MaildirLimits`, `ChangedMaildirFlags`, `MboxSeparator`, `MboxLimits`, `MboxSession`, and the enums. The IMAP modules have the
new flags.

**Behaves differently.**
- `MailFlags` is in the order of names, so two sets with the same flags are equal. A system flag that IMAP does not name is a keyword.
- `Maildir.messages()` goes by the names of the files, which is the order of delivery; new/ and cur/ are one list.
- A message whose head is wrong is an error when it is asked for, not when the box is listed.
- New files of a Maildir are called `<seconds>.M<microseconds>R<random>`, and are synchronized to the disk.
- `Mbox.add` writes at the end of the file and makes the file; it wrote the whole archive again. Other records stay byte for byte.
- A line begins a message when it has a day of the week and a time, or when it is a bare `From ` after an empty line (Thunderbird). Any
  other line with `From ` belongs to the text.
- `Status` and `X-Status` are the flags of a message in an mbox; `message()` does not have them.
- An identifier in an mbox is a digest of the message, so it holds between runs.

**Speed.** 900 messages of 4 KB, ms, best of 5:

| | Before | After | Python |
|---|---|---|---|
| A Maildir listed | 35.2 | 2.6 | 3.4 |
| The subjects of all in it | | 19.1 | 55.1 |
| An mbox listed | 64.9 | 9.7 | 26.4 |
| The subjects of all in it | | 18.0 | 59.7 |

**Decided.**
- The box acts on a `KeptMail`; an identifier that a program saved goes through `message(identifier)`.
- A keyword is `InvalidArgument` for both kinds: a silent loss is worse. `recent` is left out silently: only a server says it.
- The lock of an mbox is not waited for. A program that crashed leaves it, and the error names the file.
- An mbox is read whole. Custom limits of parsing: `ParsedMail(kept.bytes(), limits)`.

**Left for later.** Keywords in an mbox (`X-Keywords`) and in the `dovecot-keywords` of a Maildir; folders inside a Maildir.

## `mail`, part 2, SMTP: #1816. Done 2026-12-31

**What was wrong.** The sender and the recipients had to be written again next to a message that names them. One mail took a session, a
`defer`, a submission and a `quit`, and five modules. Login was `AUTH PLAIN` only. Eight error enums, two objects of limits. Every
recipient cost a round trip. Replies that real servers send ended the session (#1817 has the same for 0.12).

**API.** The table is in the changelog. New: `mail/login` (`MailLogin`, `MailToken`, `NoLogin`, `MailSecurity`, `MailAuthenticating`), for IMAP
and POP3 too; `MailSending` in `mail/smtp`. Internal: `mail/internal/link` (`MailServer`, `MailLink`: connecting, TLS, lines within a time),
`mail/internal/smtp_lines`. The names that are gone: `mail/smtp_session` and `mail/smtp_reading` as modules, `SmtpCredentials`,
`SmtpSecurity`, `SmtpFeature`, `SmtpExtension`, `SmtpReplyDecoder`, `SmtpReplyReading`, `SmtpReplyRead`, `SmtpReplyLimits`, `SmtpDataLimits`,
`SmtpBodyMode`, `PreparedSmtpData`, and the eight enums.

**Behaves differently.**
- A message that was sent on (`Resent-From`) goes to `Resent-To`, `-Cc` and `-Bcc`. When it was sent on twice, which of the fields are the
  newest cannot be told: `InvalidArgument`, and the envelope is given.
- An address is given once to the server, however often the message has it. A domain beyond ASCII goes as punycode, so only a name before
  the `@` needs `SMTPUTF8`.
- LF and CR alone become CRLF; they were an error. A NUL is `SmtpError.missing("BINARYMIME")`, like a binary part.
- A line of the message may be longer than 998 bytes: the server decides.
- The answer to QUIT after a message sent by `SmtpConnecting.submission` is not looked at: the server has the message.
- A reply has at most 200 lines of 4096 bytes.
- Plaintext without a port goes to 25; it was 587.

**Speed.** ns, best of 5 runs, two rounds in turn:

| | Before | After | Python |
|---|---|---|---|
| A session's submission of a small message, in memory | 28779 | 19964 | |
| 40 KB made ready for DATA | 346978 | 54117 | 369409 |
| The reply to EHLO read | 14022 | 2426 | |

**Decided.**
- Recipients of an envelope are one text with commas, as in `MailMessage`.
- `DATA` does not go in the group with the recipients: when all are refused, a server that said 354 would wait for a message.
- At most 100 commands go in one write: a server that stops reading until its answers are read must not stop the client.
- The user gives a login, the client takes the first mechanism of it that the server has. Getting a new token is the program's.
- The limits are not parameters: nobody sets them.

**Left for later.** `BDAT` (`CHUNKING`), so binary parts cannot be sent. SCRAM.

## `mail`, part 1, messages: #1815. Done 2026-12-31

`mail` goes in five parts: messages (this one), SMTP, mailboxes on disk (Maildir, mbox), POP3, IMAP.

**What was wrong.** A message could be composed only as a text to an array of addresses: no Cc, no files, no HTML, no name in Cyrillic.
A message that was read gave header fields only: whoever wanted the subject, the sender or the text decoded and parsed them. Nothing
read an address. A date had one object to read it and another to write it.

**API.** The table is in the changelog. New modules: `mail/address` (`MailAddress`, `MailAddresses`), `mail/date` (`MailDate`),
`mail/error` (`MailError`). The names that are gone: `ParsedMailDate`, `DeliveredMail`, `InvalidMail`.

**Behaves differently.**
- `from`, `to` and the rest are checked as addresses; a name and a subject outside ASCII are written as encoded words, a domain outside
  ASCII as punycode.
- Reading of addresses and dates is lenient: groups, comments, `;` for a comma, routes, `ada@x (Ada)`; a wrong day of the week, a leap
  second, an hour of one digit, no zone or an old one. Writing is strict.
- `string()` never fails: bytes that are not UTF-8 are shown as Latin-1.

**Speed.** ns, best of 5 runs, three rounds in turn:

| | Before | After | Python |
|---|---|---|---|
| Compose a text to two people | 10831 | 10365 | 337716 |
| Read it | 5340 | 5277 | 14883 |
| The bytes without Bcc | 1176 | 1187 | |
| Read a date | 3093 | 1408 | 1567 |
| Read a date with a comment | 3153 | 1839 | 1569 |
| Write a date | 1866 | 596 | 2617 |
| Check a Message-ID | 493 | 115 | |
| Read a list of three addresses | | 11336 | 23948 |
| Read one address | | 460 | |
| Write an address with a quoted name | | 714 | 544 |

Before, composing did not check the addresses.

**Decided.**
- Addresses are given as text with commas, as people write them and as the field has them; `cc: ""` is no field. An array is one `join`.
- `subject()` is `""` when there is no subject, `date()`, `text()` and `html()` are a `Maybe`: an empty subject and none mean the same to
  a reader, a wrong date does not.
- `addresses(name)` takes the name of the field: one action for From, To, Cc, Reply-To and Sender.
- `attachments()` is every part that is not one of the texts, pictures inside the HTML too.

**Left for later.** A head with letters outside ASCII as they are (RFC 6532) is refused. The envelope of SMTP has its own objects for
addresses until part 2.

## `mime`: #1793. Done 2026-12-27

**What was wrong.** A part needed a body object, a header that says the same as the body, and for a multipart the same boundary twice.
Reading made the whole tree with every body decoded, checked everything, and lost the bytes that came. Parameters were a list of
objects. Four objects for the types of file names, and an exception for a name that none knows. Ten error enums, five objects of
limits. Parsing went character by character.

**API.** The table is in the changelog. The names that are gone: `MimeBody`, `TextBody`, `BinaryBody`, `MultipartBody`, `MimeContent`,
`MimeMetadata`, `MimeParsedNode`, `MimeMultipartParsing`, `MimeRendered`, `MimeParameter`, `MimeParameters`, `MediaTypeLimits`,
`MimeCharacter`, `MimeScanning`, `MimeParsed`, `StandardMediaTypes`, `MappedMediaTypes`, `SystemMediaTypes`, `EmptyMediaTypes`,
`MediaTypeExtension`, `MediaMatch`, `MediaTypeFileLimits`, `ParsedEncodedWord`, `TransferEncodedBody`, `TransferDecodedBody`. Hidden from
the user: `mime/internal/parameters`. `MimeItems` and `MimePosition` moved to `mail/internal/gathering`, whose modules use them; the
revision of `mail` removes them.

**Behaves differently.**
- Reading is lenient: comments, a `;` at the end, loose words, a parameter given twice (the first counts), RFC 2231 in parts. Writing is
  strict.
- `ParsedMime.part()` reads the header only. What is wrong in a body is an error when that body is asked for.
- A part that was read is written byte for byte. A change of a header field keeps the body, unless it changes the encoding.
- A text is sent as it is when it is ASCII in lines of 998, else in quoted-printable or Base64, whichever is shorter. It was always
  quoted-printable (#935).
- `text()` ends lines with LF; `content()` keeps what was sent.
- The charset of a `MediaType` is in lower case, as in `http`.
- In `mail`: a `StoredMail` keeps the message, it is not read again; the limits of MIME count the bytes of a whole message. SMTP DATA adds
  the last line break to any message, not to Base64 alone.

**Speed.** ns, best of 5 runs:

| | Before | After | Python |
|---|---|---|---|
| Read a text of 12 KB | 103716 | 6005 | 83411 |
| Read a text and a photo of 30 KB | 3349972 | 12236 | 565050 |
| The same, and decode both | | 44889 | 625389 |
| Write a text and a photo of 30 KB | 3540638 | 168195 | 429679 |
| A media type with a charset | 1487 | 573 | 2901 |
| The type of a file name | 2187 | 777 | 1806 |
| A table of types | 43746 | 133 | |
| An encoded word | 435 | 324 | 11774 |
| Read two words | 3819 | 3158 | 5142 |

**Decided.**
- `MediaType` of `mime` has the actions of the one of `http` and stays apart from it: parameters of mail may be split and have a charset
  (RFC 2231), those of HTTP may not.
- The boundary is found, not drawn: the same parts make the same bytes, and tests need no source of randomness.
- Encoded words never fail (RFC 2047, 6.3).
- The name of a file loses the path before it: it comes from outside.

**Left for later.** `Charset` knows only UTF and Latin-1, so a text in windows-1251 or KOI8-R is `MimeError.charset`; `content()` gives its
bytes.

**Tests.** Inline. Micro benchmarks `mime-*`; `mime-validate` is gone with what it measured.

## `message`: #1792. Done 2026-12-27

**What was wrong.** A name was an object, `MessageHeaderName`, at every question. The questions had words of their own: `first`,
`membership`, `addition`, `entries`. Writing took one more object, reading was in `mime`. Three error enums.

**API.** The table is in the changelog. The words are those of `Headers` of `http`. New: `MessageHead` reads the fields at the head of
a message and says where the body begins; `mime` uses it.

**Behaves differently.**
- Spaces and tabs around a value are removed, as in `http`; they were kept, and lost on the way through a mail server.
- A head may end its lines with LF, and may be the whole message (RFC 5322, 3.5). Both were `InvalidMime`.
- `InvalidMime` for a wrong field has the offset where the field begins, not that of the wrong character.
- The lines that are read may be longer than 998 characters: the limit of the whole head, 64 KiB, protects enough. Written ones may not.

**Speed.** ns, best of 5 runs:

| | Before | After | Python |
|---|---|---|---|
| Make a field | 2864 | 373 | |
| Make a folded one | 6740 | 876 | |
| Find a field | 987 | 79 | 387 |
| Add a field | 2297 | 379 | |
| Write seven fields | 22622 | 5603 | 50521 |
| Read a head of seven | | 5400 | 10957 |

**Decided.**
- A value is ASCII. A value beyond it is an error that names `EncodedWord`, not a silent encoding: which words are encoded depends on
  the field, and in an address it is not all of it.

**Left for later.** A head with raw UTF-8 (RFC 6532) or raw bytes of an old charset is refused. Mail that comes from outside has such
heads: look at it in `mail`.

**Tests.** Inline. Micro benchmarks `message-header`, `message-header-work`, `message-head`.

## `math`: #1791. Done 2026-12-27

**What was wrong.** A `Decimal` was a text, read again by every action, and written with an exponent that people do not write:
`5.997e1`. No operators, though `BigInt` has them. Rounding in a module of its own. Three error enums.

**API.** The table is in the changelog. `math/rounding` is gone, `Rounding` is in `math/decimal`. `Extremes`, `ExtremesBy`, `Numbers`,
`Vectors` and the constants keep their names and actions.

**Behaves differently.**
- `string()` has the spelling of JSON. A text kept in a database as `1e3` reads as the same number, but is no longer the text that is
  written: compare numbers, not texts.
- An exponent past 10^18 is `DecimalError.limit`; it was `InvalidDecimal`.
- `Numbers` gathers the floats of a source that is no array at the first question, and keeps them.
- `Vectors` takes arrays.

**Speed.** ns, best of 5 runs:

| | Before | After | Python |
|---|---|---|---|
| From text | 242 | 94 | 114 |
| From an int | 142 | 9 | 81 |
| `+` | 836 | 31 | 85 |
| `*` | 874 | 9 | 86 |
| Order | 205 | 16 | 58 |
| `rounded` | 562 | 27 | 181 |
| `divided` | 852 | 31 | 212 |
| `string()` | 3 | 79 | 75 |
| `float()` | 484 | 107 | 107 |
| The sum of 1000 floats | 6445 | 1286 | 2444 |
| `accurate_sum` of 1000 | 13805 | 1503 | 8770 |
| `hypotenuse` of 1000 | 11128 | 1429 | 3375 |
| `dot` of 1000 | 28733 | 1697 | 27532 |

**Decided.**
- Rounding is always said: `divided` and `rounded` have no usual mode. `string(places)` therefore never rounds.
- There is no `/`: a quotient needs a scale and a rounding.
- A decimal is two integers, the coefficient without zeros at its end, so `==` is the equality of numbers.
- One rule for the spelling, `push_number` in `sparrow-core/src/host/native_numbers.rs`, for JSON and for `Decimal`.

**Left for later.** `ShortestFloat` of `numbers/float` works with big rationals although `float.string()` is the shortest text already.
The order of strings makes `Extremes` of words 1.7 times slower than Python.

**Tests.** Inline. Micro benchmarks `decimal-plus`, `math-decimal-arithmetic`, `math-aggregate-work`, `aggregate-extremes`.

## `logging`: #1785. Done 2026-12-27

**What was wrong.** Three kinds of logger: one with `info()`, one with a clock and fields, one with more fields. The fields were a second
JSON object with words of its own, a name was an object, and a record gave its parts through two others. Lines, streams and terminals
came in pairs, one for text and one for JSON. A file took an object of options, one of which did nothing, and a rotating file
five arguments. Twenty error enums. One failed write ended a rotating log, one failed delivery a queue, and a secret inside a
field was written.

**API.** The table is in the changelog. Modules now: `level`, `error`, `record`, `write`, `filter`, `redact`, `stream`, `queue`, `file`,
`syslog`, `logger`. Gone: `field`, `name`, `enrichment`, `named`, `line`, `rotation`. A `LogWriting` of a program changes in one place:
`enabled(name is string, level is LogLevel)`.

**Behaves differently.**
- Of two fields with one name the later counts; it was an error at the call.
- A rotating file, a queue and syslog go on after a failure (#1786, #1787); `RedactedLogs` looks at any depth (#1788).
- `IntervalRotation` rotates at the borders of its periods in its zone, and a file made in an earlier period rotates at the first
  write. The interval began with the program before.
- `QueuedLogs` over a filter asks it first and builds no record it would refuse.
- A record in `CollectedLogs` over its capacity (4096 unless given) is `LogError.full`.
- `BroadcastLogs` writes to every destination and then throws `LogError.undelivered(count, first)`.

**Speed.** One record, ns, best of 5 runs of 10,000:

| | Before | After | Python |
|---|---|---|---|
| Below the level | 92 | 92 | 148 |
| Text to standard error, no fields | 671 | 562 | |
| The same with 2 fields | 1737 | 1250 | |
| JSON to standard error, 2 fields | 1940 | 1374 | |
| Text with a cause | 2849 | 2352 | |
| Text to a stream, 2 fields | 1791 | 1078 | 5276 |
| JSON to a stream, 2 fields | 1811 | 1158 | 6080 |
| A fixed field and one more | 2387 | 1324 | |
| Filter, redaction, stream | 3172 | 2629 | |
| A file | 4474 | 3825 | 8636 |
| A file that rotates by size | 8446 | 4020 | 11640 |

One native, `log_line` of `runtime/json`, makes every line as bytes, text or JSON, with a cause or without.

**Decided.**
- Combinators stay, and there is no flat list of destinations: #1219 is in the backlog.
- `StderrLogs` has the shared buffer of the host and stays the usual destination; `StreamLogs(Stderr())` waits for its reader.
- A `Rotating` of a program says when (`needed`) and the end of the name (`suffix`); the file knows its size and time.
- `fs.flush` of `runtime/fs` did nothing and is gone.

**Tests.** Inline, and `okkama-cli/tests/logging.rs` for the real standard error. Micro benchmarks `log-*`, `logger-*`, `logging-*`,
`json-log-line`, `json-stream-logs`, `queued-logs`, `size-rotation`.

## `locale`, part 4 of 4: #1784. Done 2026-12-27

Lists, case and sorting: `locale/list`, `locale/case`, and `locale/collation`, which is `locale/sorting` now. `locale` is done.

**What was wrong.** Objects of one text, though a program has a language and many texts. To sort names it had to wrap each with four
options without a default and take the texts out again. The strengths had the words of the algorithm. The case of every language went
character by character, though only three have rules of their own. Four error enums.

**API.** The table is in the changelog.

**Behaves differently.**
- `numeric` is off unless asked for; the strength is `cases` (tertiary) and normalization is on.
- No limit on the number of items in a list or on their length.
- Keys of different orders are `InvalidArgument`; a `SortKey` says with `rules()` what it was made with, the version of ICU too.

**Speed.** An object that is kept:

| | Before | After |
|---|---|---|
| A list of three | 2.4 µs | 0.18 µs |
| A word to capitals | 0.6–0.7 µs | 0.16 µs |
| 1200 characters to lower case, German | 92 µs | 0.33 µs |
| The same in Turkish | 57 µs | 1.2 µs |
| 1200 characters to title case | 919–931 µs | 104–122 µs |
| The order of two names | 3.0 µs | 0.9 µs |
| 1000 names sorted | 2.0 ms | 1.0 ms |

The runtime keeps the last order of ICU open in each thread (`native/collation.rs`); it opened one for each text.

**Checked.** The old and the new case agree on 36,000 random texts of letters, marks and joiners in six languages. Sorting was tested with
a local ICU 76.1; the cloud has none, and there its test passes without doing anything.

**Decided.**
- `title` is split with one regular expression. Its mark is `␟`; a text that has it, or a mark that changes the letter before it, goes the
  long way by characters.
- `LocaleSorting` sorts texts; everything else is sorted with `SortedBy` of `collections/ordering` by its `SortKey`.

**Tests.** Inline. Micro benchmarks `locale-list`, `locale-case`, `locale-case-currency`.

## `locale`, part 3 of 4: #1783. Done 2026-12-27

Dates and times: `locale/date_time` is now `locale/date`.

**What was wrong.** An object for each kind of value, each of which looked up the data of the language again. Two enums with the same four
words, and a third object to say both. The names of months and days were behind an object of the insides, with widths in numbers: 4 was
"wide". The name of a zone took three objects.

**API.** The table is in the changelog.

**Behaves differently.**
- A locale that asks for another calendar gets the Gregorian one, as unknown digits give way to the usual ones; it was an error.
- An offset with seconds has the mark of direction of Hebrew after the seconds and not before them: `-03:01:01`.
- The name of a `TimeZone` may be of any length.

**Speed.** Swiss German; an object that is kept, and one made for each text:

| | Before | Kept | Made each time |
|---|---|---|---|
| A long date | 16.8 µs | 0.65 µs | 5.0 µs |
| A short time | 16.5 µs | 0.45 µs | 4.5 µs |
| Both | 21.3 µs | 1.2 µs | 7.3 µs |
| An instant with the name of its zone | 30.7 µs | 10.3 µs | 16.9 µs |

One field of the table of dates takes 0.24 µs instead of 0.90: the runtime finds it by counting tabs (`native/cldr.rs`).

**Checked.** The old and the new code wrote every style of twelve dates, nine times and four instants in eleven zones, in all locales. Only
the offset with seconds in Hebrew differs.

**Decided.**
- An instant comes as a `ZonedDateTime` of `time/zone`: a date of an instant needs a zone, and that object is both.
- The full and the long style of a time name the zone; without one the medium style is written, as before.
- `month` and `weekday` give the names as they stand alone, for the head of a calendar; `in_date: true` gives the form inside a date.
- `locale/internal/digits` has the digits for `locale/number` and `locale/date`.

**Left for later.** `ZonedDateTime.local_datetime()` takes 3 µs, a third of writing an instant: look at it with `time`.

**Tests.** Inline. Micro benchmarks `localized-date`, `locale-dates-kept`, `locale-localized-times`, `locale-gregorian-names`,
`locale-gmt-offset`.

## `locale`, part 2 of 4: #1781. Done 2026-12-27

Numbers and money: `locale/number` and `locale/currency` are now `locale/number`; 2375 lines, now 1650.

**What was wrong.** One number took a format of four parts without a default, and an object for each kind of number, which looked up the
data of the language each time. A number was read only when its digits fitted a format and its characters were those of CLDR: a French
number with a plain space was refused. Twelve public objects and two roles were the insides of the printing. To ask gold for its minor
units threw.

**API.** The table is in the changelog.

**Behaves differently.**
- `NumberFormat()` is the usual form: up to three digits after the point, none in a percent, two digits that count in a compact number
  (`1.2K`, `123K`), those of the currency in money. The old formats said it in full each time.
- Reading asks for no format. `1.5` is no German number, because the group is not where the language has it; `1234,5` without groups is.
  Any digits after the point are taken. The sign is before the number; `[1E3]` of Hindi and Gujarati is read too.
- Digits that are not decimal give way to the usual ones of the language, as CLDR says; so do they in `locale/date_time`.
- `LocaleNumbers("de").text(0.1 + 0.2)` rounds to `0,3`. Say `maximum_fraction` for more.

**Speed.** Swiss German; an object that is kept, and one made for each text:

| | Before | Kept | Made each time |
|---|---|---|---|
| A decimal | 14.3 µs | 1.8 µs | 8.0 µs |
| An int | 14.2 µs | 0.8 µs | |
| Reading | 14.1 µs | 1.8 µs | 8.5 µs |
| An amount | 23.4 µs | 0.8 µs | 14.4 µs |

**Checked.** The old and the new code wrote 1,024,306 texts: 726 locales by notations, signs, groupings, displays and numbers. They differ
in 1260, all in Central Kurdish, where the old code threw for the name of a currency (#1782 in 0.12). All that is written in the standard
and the scientific notation is read again as the same number in every locale.

**Decided.**
- An object is of a language and a format, not of a number: the data is most of the work, and a page writes many numbers.
- Money is in the module of numbers: they share the writer, and a hidden object cannot be shared between modules.
- `LocaleMoney` writes only. An amount that a person typed is `LocaleNumbers(…).number(text)`; the sign of a currency in it is refused.
- A float is written from its shortest text, so `0.1` is `0,1`.

**Tests.** Inline. Micro benchmarks `locale-decimal`, `locale-number-print`, `locale-numbers-kept`, `locale-money`, `currency-digits`,
`locale-case-currency`.

## `locale`, part 1 of 4: #1780. Done 2026-12-27

Locales themselves: `locale/tag`, `locale/data`, `locale/likely`, `locale/match` are now `locale`; `locale/system` stays. Five modules of
2389 lines, now two of 1113. Numbers and money, dates, and lists with case and sorting are the parts to come.

**What was wrong.** Every question to a locale had an object of its own: its extensions, its likely form, its fallbacks, a range, a choice.
A script that is not there was an exception. A choice had to name its fallback, which had to be among the choices. The languages of the
user came through a role, a policy and two lists. Seven error enums. The parser went over each subtag character by character.

**API.** The table is in the changelog.

**Behaves differently.**
- `language()`, `script()` and `region()` are `""` when the tag has none.
- `Locales.best` gives none when nothing suits; the caller says `else`.
- `SystemLocales` is empty when nothing is set or the locale is `C`; it was `und`. Under `LC_ALL=C` neither `LANGUAGE` nor `LANG` counts,
  as in gettext. `@latin` and `@cyrillic` of a POSIX name are the script; they were dropped.
- The second positional argument of `Locale` is the script, not the region: `Locale("de", "CH")` is refused. Name it.
- No limit on the number of ranges or locales; a tag and a range have at most 255 characters.
- The offset of `LocaleError.tag` is that of the first subtag after the longest beginning that is a tag.

**Speed.**

| | Before | After |
|---|---|---|
| `Locale("de-CH")` | 1.30 µs | 1.11 µs |
| `Locale("en")` | 0.79 µs | 0.81 µs |
| A tag with two keywords | 4.6 µs | 2.9 µs |
| `string()` | 0.10 µs | 0.001 µs |
| Likely subtags | 3.1–3.3 µs | 2.2 µs |
| Fallbacks | 3.2 µs | 0.69 µs |
| The best of four for two ranges | 2.3 µs | 0.33 µs |
| All that match | 2.6–2.8 µs | 1.7 µs |
| The keywords of a locale | 1.0–1.1 µs | 0.41 µs |

**Decided.**
- `Locale(…)` alone reads a whole tag; there is no second object for reading.
- `fallbacks()` are texts and not locales, because the last one, `root`, is none.
- `AcceptedLanguages` of `http/negotiation` stays apart: it weighs qualities, which a range does not have.

**Left for later.** `CurrencyDataVersion` and `CollationDataVersion` repeat `LocaleDataVersion`; they go with parts 2 and 4. The modules of
numbers, dates and lists only follow here.

**Tests.** Inline. Micro benchmarks `locale-matches`, `locales-chosen`, `system-locales`, `locale-extensions`, `locale-fields`,
`locale-fallbacks`, `likely-locale`.

## `json`: #1778. Done 2026-12-27

One module of 2076 lines, the model for the others. The form stays; it got what the others have and it lacked.

**What was wrong.** An array of scalars wrapped each of them. A float could be written and not read. `int()` and `integer()` came from the
time when `int` had 64 bits. A document could not be changed by a member, nor walked with its names. Streams were asynchronous only.
Wrong limits looked like wrong text. The parser made a hash set for each object, a big integer for each number, and copied strings
character by character; an item of a stream was cut out by moving the rest of the piece.

**API.** The table is in the changelog.

**Behaves differently.**
- `int()` reads an integer of up to 4096 bits. A program that relied on the refusal over 64 bits has to compare. The limit is there
  because a million digits, which fit into a request body, take 4.6 s to read; `integer()` had none. `number()` reads any.
- `JsonItems` gives the items before a mistake, then throws the mistake each time it is asked.
- `float()` past the range is the largest float, as a literal of the language is.
- `maybe(name)` and `presence(name)` look at the member when they are asked, not when they are made. The errors are the same.

**Speed.** 1000 orders, 137 KB; Python 3 beside it.

| | Before | After | Python |
|---|---|---|---|
| Parse | 927 µs | 540 µs | 887 µs |
| A small document | 0.91 µs | 0.56–0.64 µs | 0.87 µs |
| Write | 280 µs | 279 µs | 721 µs |
| Pretty | 323 µs | 322 µs | 767 µs |
| NDJSON, 1000 lines | 2460–2630 µs | 1100 µs | 1496 µs |
| Array from a stream, 1000 items | 2450–2600 µs | 1090 µs | |
| `float(name)`, was `number(name).float()` | 0.77 µs | 0.044 µs | 0.028 µs |
| `maybe(name).text()` | 0.22 µs | 0.13 µs | |
| `maybe(name)` of a null | 0.16 µs | 0.08 µs | |
| `merged` with one member | 2.55 µs | 0.56 µs | |
| `+` one member | | 0.39 µs | |

**Decided.**
- `Json(items: …)` stays for arrays of `Json`. An empty array has to say what it is: `Json(items: [])`, `Json(fields: [])`.
- `JsonLines` stays for an `AsyncWriting`, which has no `<-` chain; a `Writing` needs none: `file <- item <- "\n"`.
- `JsonKindName`, `JsonLocation` and `JsonPointerToken` stay public: `web/request` says them in its replies.
- Integers over 21 digits are still written with an exponent, as before.
- `cbor` got the arrays of scalars at the same time. `CborEntry` did not: its keys are of three kinds already.

**Left for later.** `RequestJson` of `web/request` only follows; its revision comes with `web`.

**Tests.** Inline, and Rust tests of the parser and the splitter (a stream cut at every byte). Micro benchmark `json-changes`.

## `io`: #1777. Done 2026-12-27

Eight modules of 2555 lines. Now four of 2240: `io`, `io/stream`, `io/stdin`, `io/stdout`.

**What was wrong.** Bytes in memory had four views, and each use named one of them. The end of the input was an error of `line()`, and an
empty input one of `content()`, so a tool that reads its input whole began with a `try`. Text over a stream could not be walked by `for`.
Ten error enums, most of them for calls that a program must not make. What wraps a stream was spread over five modules, and the counters
of the wrappers were objects of the runtime with fifteen natives.

**API.** The table is in the changelog.

**Behaves differently.**
- `line()` is `none` at the end, `text()` is empty there. `OpenFile` of `fs` follows: `line()` and `byte()` are `Maybe`, `content()` is
  `text()`.
- A limit below one is `InvalidArgument`, a call after `close()` `InvalidState`.
- `BufferedReading` does not close its source; whoever opened it does. `TextInput` has no `close()` either.

**Speed.**

| | Before | After |
|---|---|---|
| Buffer: write and read | 0.164 µs | 0.158 µs |
| Buffer: append | 0.077 µs | 0.074 µs |
| A line of text | 0.301 µs | 0.086 µs |
| A whole text, 440 KB | 618 µs | 308 µs |
| 16 bytes through a limit and a buffer | 0.281 µs | 0.14 µs |
| `ReadUntilEnd`, 440 KB | 143 µs | 160 µs |
| Asynchronous buffered write | 0.334 µs | 0.346 µs |
| `ByteInput.line` | 0.174 µs | 0.171 µs |
| Asynchronous read through a limit | 0.479 µs | 0.467 µs |
| 200000 lines of standard input | 0.04 s | 0.04 s |

**Decided.**
- `io/stream` keeps the roles and `IoError`: `encoding/utf` imports it, and `io` imports `encoding/utf`, so the rest cannot live there.
- `ByteBuffer` does `Reading` and `Writing` itself. `bytes(limit)` takes from the front, `content()` is a copy of what is left.
- `IoError` has only what a correct program meets: a short write, a line or a source over its limit, a source that gave more than was
  asked, a writer that failed before.
- The state of the wrappers is in `Atomic` fields of the objects. `runtime/input_state` and `runtime/io_decorators` are gone.

**Found on the way:** the REPL failed on an error enum with data in two cases, `JsonError` among them (#1779, a patch of 0.12.7 too).

**Tests.** Inline; the cases of the old tests are there. Standard input was also checked by hand with piped input.

## `i18n`: #1776. Done 2026-12-27

Four modules of 3621 lines, `i18n/{catalog,gettext,operands,plural}`. Now three of 2292: `i18n`, `i18n/plural`, `i18n/gettext`.

**What was wrong.** A message took four wrappers and a literal array. A count was a text. A `.po` file could be read and written but not
asked. Files that every translator has were refused: with `#~` entries, or with more than 4097 messages. Nothing knew that a fuzzy or an
empty translation is not shown. Six error enums. A `.po` file was read character by character through lists that were turned round, a
rule of plurals was a tree of 600 lines, and the rules of CLDR compared operands by their names.

**API.** The table is in the changelog.

**Behaves differently.**
- Of several translations the later wins, as with `Settings`; the first argument of `FallbackTranslation` won.
- A count for a message with one text gives that text; it was `WrongMessageEntry`. A message with forms and no count is
  `TranslationError.uncounted`.
- A place in a `.po` file is its line, in a `.mo` file its byte.
- The numbers of `msgstr[N]` go up from 0, as msgfmt wants them; any order was taken. `msgid"a"` without a space is taken.
- Without `Plural-Forms` the rule is that of English, as in gettext. A form that an entry lacks counts as no translation.
- `PluralNumber(-1)` has the category of 1.
- A text of several lines is written as `""` and a line for each.

**Speed.** 1000 messages, a quarter with plurals.

| | Before | After |
|---|---|---|
| Read `.po` | 20.9–21.8 ms | 4.5–4.6 ms |
| Write `.po` | 3.7–3.9 ms | 1.0–1.1 ms |
| Read `.mo` (Python: 0.85 ms) | 2.1–2.3 ms | 0.73–0.77 ms |
| Write `.mo` | — | 0.9–1.0 ms |
| A text | 0.32–0.34 µs | 0.18–0.19 µs |
| A text with a count | 1.16–1.18 µs | 0.24–0.25 µs |
| A category, the locale or the rules at hand | 12.1 µs | 0.017 µs |
| A category, all made from the tag each time | 13.0 µs | 1.06 µs |

**Decided.**
- A message is asked by its id and context as strings; there is no key object. `PluralForms` is an object, so that a `Message` has one
  constructor for a text and one for forms.
- `Translating` is what a source of one's own does: two actions. The verbs `text`, `maybe` and `has` with their defaults are
  `Translations`', and a catalog has `maybe` and `has` for itself.
- A `.po` and a `.mo` file are one `GettextCatalog`; the bytes say which it is. Lookups go through a map in both.
- A fraction as a count of a gettext catalog is `InvalidArgument`: its rules are for whole numbers, and any form would be a guess.
- `#=` flags are read as `#,`.
- `tools/generate-cldr.py` writes the rules as comparisons of ints: `CldrPlurals().rule(locale, ordinal)` and `category(rule, …)`.
  They were compared with the old ones for 225 locales and 162 numbers, both kinds: the same.
- The tables of the rules are constants of their module. A map written in an action is made at each call, which was 12 µs.

**Tests.** Inline; every case of the old tests is there. By hand: `msgfmt -c` takes what `string()` writes, `mo()` gives the bytes of
`msgfmt --no-hash`, Python's `gettext` reads them to the same catalog.

## `http`, part 15, HTTP/2: #1775. Done 2026-12-27

21 modules `http/http2_*`, `http/internal/http2_*` and `http/internal/hpack*`: 11205 lines. Now eleven, `http/internal/hpack`, `hpack_static`
and `http2_{frame,settings,head,stream,output,connection,body,conversation,server}`: 5610 lines, with the tests. `ContentLengthField` and
`HostField` of `http/internal/common_fields` are for both protocols. With this part `http` is done.

**What was wrong.** Three public modules that only `http` used. A request of the client had two tasks and two groups of its own, also a
`GET`. The client and the server had each a state with the same parts, a stream was in four lists, each walked through for every frame.
A queued frame had a ticket with five events. The fields of a request were made and checked twice, its URL was parsed again.
`Http2Fault.detailed(scope, code, stream, reason)` was written out at about 200 places.

**API.** The table is in the changelog.

**Behaves differently.**
- One table says the status of a failure for both protocols (`FailureStatus`), so what the log of requests says is what was sent. Over
  HTTP/2 a malformed body is 400 (was 500), a body that is too slow 408, too many trailers 413.
- A request that the server cannot take is answered: 431 for its head, 413 for its length, 417 for an `Expect` that nobody knows, 400
  for the rest. The stream was reset.
- `Content-Length` is said with every response of known length.
- The first request goes out in one write with the preface and the settings, and does not wait for the server's. A client does not wait
  for 100 Continue over HTTP/2: the windows hold a body back.
- A connection that ends is `NetworkClosed` for its streams. A request that got nothing is `HttpPeerGoneBeforeResponse.closed`, one that
  the server refused or did not read `unprocessed`; both may be sent again. A body that was cut is `HttpError.message`.
- The time that a connection may rest is counted from its last stream.
- A peer may send 256 KiB of a stream and 1 MiB of a connection before they are read.

**Speed**, client and server in one process over a socket.

| | Before | After |
|---|---|---|
| A request after another on one connection | 267–274 µs | 112–115 µs |
| 100 at once, each | 200–210 µs | 68–72 µs |
| A download of 7 MB | 23.6–24.3 ms | 10.9–12.1 ms |
| An upload of 7 MB | 20.4–21.6 ms | 9.0–10.0 ms |

60000 requests on one connection take as much memory as 2200.

**Decided.**
- `Http2Connection` is one object for both sides: frames, streams and windows. What a head means is for the side, the role `Http2Side`.
- What comes is taken without waiting, so a frame is always taken whole and a cancelled reader leaves nothing half done.
- Everything that goes out is bytes in one queue, `Http2Output`, and one task writes it. What was queued together goes in one write.
- A stream of the client has no task, unless a body is too long to be queued at once. A stream of the server has the task of its handler.
- The encoder keeps no dynamic table: a block does not depend on those before it, so it may be made when the request is.
- `Http2Fault` has two cases, `connection(code, reason)` and `stream(stream, code, reason)`, and is caught in one place.
- At most 200 handlers of a connection run at once, also those whose streams the client has reset (CVE-2023-44487), and at most 256
  answers to PING and SETTINGS wait to be written.

**Tests.** Inline: RFC 7541 appendix C, all limits and faults of frames, settings and heads, a server and a client in memory for the
other side. By hand: `curl` (nghttp2) and the `http2` of node against the server, the client against the server of node: large bodies both
ways, 300 at once, trailers, 103, resets, GOAWAY. In `okkama-cli/tests/cli.rs`: nothing goes to the root, a handler's panic, a
connection that is closed in the turn its input ends. Benchmarks: `hpack-*`, `http2-*`, 18 in place of 40.

**Left for later.** A request that a server refuses on every new connection ends as `ClientError.stale`; its text could say that the
server refused it. The URL is still parsed four or five times on the way of a request.

## `http`, part 14, HTTP/1.1: #1771. Done 2026-12-27

Eleven modules `http/http1_*` and `http/internal/transport_observation`: 4107 lines. Now six, `http/internal/http1_{input,head,framing,body,
output,conversation}`: 2201 lines, with the tests. `http/server` is a new way through a connection.

**What was wrong.** Eleven public modules were steps of one another, and nothing outside of `http` and `web` used them. An object began
its work in the constructor and gave out a future. Every read and write had a `FutureGroup`, an `Event` and an object to settle them, of
five kinds, from the time when a cancelled task left what it awaited running. A head was checked by the reader, the framing and the
writer. What was read past a head or a body went from object to object as a prefix and a remainder. Four errors stood beside
`HttpError`.

**API.** The table is in the changelog.

**Behaves differently.**
- A response whose body came with its head is a `ByteBody`, and its connection is free before the body is read. A server gives a
  handler a small body in the same way.
- A response that cannot have a body ends with its head, whatever its fields say (RFC 9112 §6.3): a 204 with `Content-Length: 0` was
  refused. A server takes `Content-Length` and `Transfer-Encoding` out of a 204.
- Bytes after a response close the connection. They failed the response.
- `Connection: close` is said whenever the server closes after a response, over what the handler said.
- A body over the limit is 413 over HTTP/2 too, and `WebTestClient` answers every failure as the server does; only `Cancelled` reaches
  the test.
- A head has at most 128 fields, and so have trailers. A server passes over one empty line before a request.
- An error status that the server gives by itself has `Content-Length: 0`.

**Speed**, in memory, microseconds.

| | Before | After |
|---|---|---|
| Read the head of a request from a connection | 9.99 | 0.92 |
| Parse it | 7.93 | 2.58 |
| Write a request and two empty responses | 14.79 | 3.97 |
| A body of known length | 5.72 | 1.33 |
| A body in chunks with a trailer | 16.20 | 4.87 |
| Write a response with a text | 4.88 | 3.45 |
| An exchange of the client | 59.72 | 23.20 |

Over a socket, `GET` with a text for an answer: 55.6 before, 43.8 after, on a kept connection; 130 and 123 with a new one. A body of
7 MB is received in 14 ms, it was 24. The line of a chunk with an extension costs 0.53, it was 0.44.

**Decided.**
- One awaited child needs no group: cancelling a task cancels what it awaits and waits for it (the Book, 31.5). A group is for things
  that run side by side.
- `Http1Input` keeps what was read too far. No prefix and no remainder is passed around.
- `Http1Body` says once how it ended, through one callback: whole, or not. The connection goes on after a whole one only.
- The framing of chunks is bounded by the data they bring (#1772), here too.
- Who connects again when a resting connection was closed is `http/client`; `HttpPeerGoneBeforeResponse` tells it.

**Tests.** Inline, in each module: heads, framing, chunks, limits, one write for a body in memory, 100 Continue, a server that closes,
resets or sends too much, informational responses. By hand: 24 kinds of raw traffic to the server before and after (pipelined
requests, chunks cut at any byte, HTTP/1.0, bad framing), equal but for what is listed above. Benchmarks: `http1-*`.

**Left for later.** A server that refuses a request closes with what the client still sends unread, so a client may see a reset and
not the 431 (RFC 9112 §9.6); it was so before. HTTP/2: a GET makes about 90 async frames, and a URL is parsed four or five times on its way.

## `http`, part 13, XML-RPC: #1768. Done 2026-12-27

`http/xmlrpc`: 2390 lines before, 1793 after, with the tests.

**What was wrong.** One value was ten objects behind a role, each with about ten actions that only refuse, and a visitor to find out
what a value is. Five errors; a read of the wrong kind did not name the member. The limits were mandatory, all or none, and held for
what a program writes itself. A fault was a result to be asked for its kind. A call took a literal array, the client a parsed URL and
no fields. The body went through a Latin-1 string, lists were built backwards, every piece written was encoded to count its bytes. A
double with an exponent was refused (#1769, for 0.12.6), a carriage return was lost (#1770, for 0.12.6).

**API.** The table is in the changelog.

**Behaves differently.**
- A fault is an error: `XmlRpcError.fault(code, message)`. A service throws it, the client throws it again.
- A parameter that is missing or of the wrong kind, read by the service without asking, is the fault -32602. It was a status 500.
- An int of more than 32 bits is written and read as `i8`, nil without being allowed. Both were refused.
- A date with dashes, a double with an exponent and spaces around a number are read, and so is a document in a charset that its XML
  declaration or the message names. A client does not ask for an XML media type; what is no response is `XmlRpcError.invalid`.
- `number()` reads an int too.
- There is no limit on what is written. A service takes calls of up to 1 MiB, `limit:` sets it; a client has the limit of its
  `HttpClient`. The separate limits on text, bytes and the number of values are gone; the depth is 64.
- The handler does not look at the path: a route does.

**Speed**, an array of 800 structs with four members, and a call with one int written and read again. Python is `xmlrpc.client` 3.

| | Before | After | Python |
|---|---|---|---|
| Write the array | 3.8 ms | 1.4 ms | 1.6 ms |
| Read the array | 121 ms | 8.3 ms | 10.3 ms |
| The small call | 17 µs | 3.3 µs | 7.4 µs |

**Decided.**
- The value is `XmlRpcValue` and reads as `Json` does, with the same names. The kinds that JSON does not have are `datetime()` and
  `bytes()`.
- The document is not read through `xml/parse`: its grammar has neither attributes nor processing instructions, so the text split at
  `<` is already the list of its tags. Comments and CDATA are taken out before.
- What cannot be written is refused where the value is made, `InvalidArgument`, and not when it is sent.

**Tests.** Inline: values, refusals, reads by name and position, the text of each kind, 54 documents that others send or that are none,
whole calls and responses, charsets, a client against a service in memory, the status of each bad request. By hand: 3000 random
documents of Python's `xmlrpc.client` read and written again, equal for Python; documents of 1 MiB made of one repeated piece, none
over 120 ms. Benchmarks: `http-xmlrpc-*`, `xmlrpc-float-print`.

**Left for later.** For `plist`: `PlistXmlSource`, `PlistXmlToken` and `PlistXmlText` have no user outside of it now and can be hidden.

## `http`, part 12, robots.txt and redirects: #1767. Done 2026-12-27

`http/robots`, `http/redirect`.

**What was wrong.** `robots`: rules of an odd name went to the group before it, and a file with one odd line failed (both #1765, for
0.12.6). Four errors. The agent was told twice, a URL had to be parsed first. A group was taken when its name was any part of the
agent. All groups were compiled and searched for every question. `redirect`: a URL that came back was refused (#1766, for 0.12.6),
and one test for the whole module.

**API.** The table is in the changelog. `Redirecting` has the same.

**Behaves differently.**
- A group is for a crawler when the names are equal, whatever the case. The name is the part before a slash or a space.
- No file is an error. Lines that say nothing and lines of more than 8192 characters are passed over; of a file longer than 512 KiB
  the beginning is read; what is not UTF-8 is U+FFFD.
- A pattern so costly that the matcher gives up closes the URL when it is a Disallow, and does not open it when it is an
  Allow. It was an error.
- Five redirects are followed to the file, whatever the client does.
- `Redirecting` follows to a URL that it has seen, up to the limit.

**Speed**, a file of 61 groups and 480 rules, 14 KB, for a crawler that has 300 of them.

| | Before | After |
|---|---|---|
| Read | 765 µs | 369 µs |
| One question | 16.8 µs | 6.5 µs |

**Decided.**
- A policy is for one agent, as a crawler is one. A tool that asks for several makes several.
- The names are compared and not searched, against what Python does: RFC 9309, 2.2.1.
- A `Crawl-delay` is a rule of its group and ends the names. The RFC does not know it, and to pass over it would join two groups.
- A site that cannot be reached is the error of the client. The RFC has a crawler keep out; the text says so.

**Tests.** Inline: rules, names, odd names, delays, limits; a site in memory for the fetch, the redirect and the statuses; for
`redirect` what a request becomes after each status, coming back, and each refusal. Benchmarks: `http-robots-*`,
`http-redirect-response`.

## `http`, part 11, server-sent events: #1764. Done 2026-12-27

`http/sse`, and `EventsReply` of `web/reply`, which is `EventStream` under the name that replies have there.

**What was wrong.** Five errors, one of them for the end of a stream, so that `for await` did not work. An event took its data
alone or all of its parts, and then wrote an `id:` nobody asked for. A handler joined the fields and the body itself. The inside of
the reader (`read`, `line`, `settled`, `EventDraining`) was public. A line longer than 8 KB broke the stream (#1763, for 0.12.6). A
server did not notice that the client of a quiet stream had gone.

**API.** The table is in the changelog.

**Behaves differently.**
- An empty comment goes out after 15 quiet seconds, `heartbeat:` sets the time.
- The end of a stream is none, not an error, and `next()` after `close()` is none too.
- The limit is 16 Mi characters for a whole event, lines and comments included; there is none for a line, for the type and the id,
  and none for what a program writes. A type may hold a NUL, as the standard has it.
- `ServerEvent` refuses a negative `retry`; it wrote 0.
- `event::Event::retry` is what this event said; before it was what any event before had said. That is `events.retry()`.
- A read that is cancelled, by `Within` for one, may be repeated; it closed the stream.
- A second `next()` while one is waiting is not an error of this module (`EventStreamBusy`); what happens is up to the body.

**Speed**, one process, per event of 109 characters, the median of three runs.

| | Before | After |
|---|---|---|
| Written, from a channel | 2.27 µs | 1.46 µs |
| Read, one in a read of the socket | 3.0 µs | 1.13 µs |
| Read, thirty in a read | 2.8 µs | 0.62 µs |
| Read, 4000 characters | 8.7 µs | 3.2 µs |

A read is decoded and split into lines at once; what is left of the last line, and of a character, waits for the next read.

**Decided.**
- `id: ""` is no id, as in the API of browsers. An event that takes the last id back (`id:` without a value) can be read, not
  written.
- The heartbeat waits with `Within` over `SelectedReceiving`, whose `item()` loses nothing when it is cancelled. The `item()` of
  `Receiving` does not promise that.
- `EventsReply` stays: the replies of `web` are a family of names.
- `ServerEvents(response)` throws in its constructor and leaves the body, so that a program may read what the server says about the
  refusal.

**Tests.** Inline: every line end in pieces of 1, 2, 3, 7 and 1000 bytes; a character in two reads; the limit to the character;
twenty events with a heartbeat as short as the pause between them. Benchmarks: `http-sse-*`.

**Left for later.** A client that connects again by itself, with `last_id()` and `retry()`.

## `http`, part 10, WebSocket: #1761. Done 2026-12-27

`websocket`, `websocket_client`, `websocket_server`, `websocket_origin`, the internal modules behind them, and the route of `web`.

**What was wrong.** Five errors in one domain, and `WebSocketFailure` for a wrong argument too. Two objects for a message and four
ways to send one. Limits and the client's policy took all of their parts or none, so both of our examples wrote out four to change
one. The client took a parsed URL. Neither side could learn the subprotocol they had agreed on. A refused upgrade closed the
connection without an answer. The session and the handshake looked like API. Every frame cost two to four reads of the socket, and
every message a queue, a ticket with three events and two tasks.

**API.** The table is in the changelog. Moved to `http/internal`: `websocket_session`, `websocket_handshake`. Gone:
`websocket_output` (the session writes itself), `WebSocketPolicy`, `WebSocketOpening`, `WebSocketOpeningCleanup`, the public
`WebSocketClose`. `WebSocketOutputSettlement`, which `server` used five times and which had nothing to do with WebSocket, is
`GroupSettlement` of `http/internal/settlement`.

**Behaves differently.**
- A request that opens no connection is answered (426, 400, 403) and the application is not called (also #1762, for 0.12.6).
- The codes 3000 to 4999 may all be sent and received; only 3000, 3003 and 3008 of the first thousand could (also #1762).
- A violation closes with its own code, 1007, 1009 or 1002, and says the reason in the closing frame.
- An application that throws closes with 1011. `WebSocketError.closed` out of it is a normal end: the client has left.
- `close()` does not throw when the other side keeps silent; the connection is closed after `closing` in any case.
- A failure of the transport while reading or sending is `WebSocketError.closed(1006, "")`; before it came as it was, and a
  `for await` threw it.
- `WebSocketConnecting.connection()` connects anew each time, which is what a program that reconnects wants.
- The client no longer refuses a second `Connection` option and a handshake of more than 128 fields by rules of its own: the limits
  of `Headers` and of HTTP/1.1 stand.

**Speed**, release build, one process, over loopback.

| | Before | After |
|---|---|---|
| A message of 32 characters to a server and back | 71 µs | 46 µs |
| The same, sent without waiting for the answers | 60 µs | 24 µs |
| 200 000 characters and back | 1.12 ms | 0.90 ms |
| 1 MiB of bytes and back | 5.0 ms | 4.4 ms |

One read takes what the socket has, up to 64 KiB, and frames are cut from it. A message in one frame is not copied through a buffer.

**Decided.**
- One task writes, and whoever sends waits for it. A task per message was tried: the group keeps every one of them until the
  connection closes, and the exchange slows down with each message. Do not go back to it.
- `WebSocketConnection` stays a role, so that a test may give an application a connection of its own. A role has no default
  arguments, hence `close()` beside `close(code, reason)`.
- A request without `Origin` is still refused by `SameOriginWebSockets`. Other servers let it in, as no browser sends one; here the
  program says so with `AnyOriginWebSockets`.
- `closed` ends a `for await`, `violation` is thrown by it.

**Tests.** Inline: two sessions over a connection in memory; frames cut into pieces of 1 byte to 100 000; every rule of a frame's
head; long messages sent at once; the client against a server over loopback and over TLS. Benchmarks: `websocket-*`. Three of
them measured the queue and are gone; `websocket-session-memory` covers sending.

**Left for later.** Extensions (compression) are not negotiated. A WebSocket over HTTP/2 (RFC 8441) resets the stream. A client
does not go through a proxy.

## `http`, part 9, forms, routes and static files: #1759. Done 2026-12-27

`form`, `routing`, `static`, `Request.form` in `http`, and what `web` makes of them.

**What was wrong.** To take a file from a form a program needed eight names of `http/form`, the boundary out of `Content-Type` by
its own means, and an exception for the end. Parts had to be read whether they were wanted or not. The body was kept as text of
one character per byte and cut anew for every read. A route took its pattern as an object, had a method that threw, and showed
the segments its table is made of. A policy of static files took none, three or seven arguments.

**API.** The table is in the changelog. `MultipartForm` has `next()`, so it is a source for `for await`; `FormPart` gives its
content as `text()`, `bytes()`, `saved()` (a `TemporaryFile`, or the one it is given) or `body()`. `FormPart(name:, body:,
filename:, headers:)` makes one by hand, for a test. `RoutePattern.path(parameters)` is `match(path)` in the other direction, and
`web`'s links use it. Gone from sight: `RouteSegment`, `RouteSegmentKind`, `RouteMatch`, `StaticIndexFile`,
`StaticRepresentation`, `InvalidStaticPath`, `MultipartParts`, `FormDraining`.

**Behaves differently.**
- A field that names no charset is UTF-8, not US-ASCII (#1758, also in 0.12.6).
- What is not read of a part is skipped, up to `total_bytes`. Closing its body leaves the form open.
- A file may be read as text. An unknown charset or bytes that are not in it are `HttpError.message` with the name of the part.
- In a quoted name a backslash is taken off a quote and a backslash only, and `%22` is a quote: so browsers write them.
- `Request.form` has one limit, for the whole body; the limits for one field and one name are gone with `ParsedUrlEncodedForm`.
- `StaticFiles.response(request)` answers 404 and 400 as `handling` does, where `response(request, now)` threw.
- A file or a directory that the program names does not depend on the final slash of the request (#1760, also in 0.12.6).
- A listing has no limit of bytes: `names` bounds it.
- A `Routes` without `fallback:` answers 404 with no body.

**Speed**, release build.

| | Before | After |
|---|---|---|
| A file of 8 MB in a form, read in pieces of 64 KiB | 23.6 ms | 1.2 ms |
| `RoutePattern(…).match(…)`, both made anew | 1.69 µs | 1.49 µs |
| `Get(…).routes(…)` of `web` | 0.83 µs | 0.63 µs |
| `web-routing-dispatch`: a table, a request through it and more | 23.9 µs | 24.0 µs |
| A link by the name of a route | 1.70 µs | 1.77 µs |
| `StaticFiles` answers a small file | 27 µs | 27 µs |

The body stays bytes, and the delimiter is looked for by the runtime (`bytes_find`) once per piece that comes.

**Decided.**
- No error of its own for a form: what a client sent is an `HttpError` as everywhere in `http`, and says by its variant whether the
  answer is 400, 413 or 415.
- No waiting for a read in progress after `close()` (`settled()` is gone): the form starts no tasks of its own any more, and a read
  that is cancelled closes the form.
- `filename*` stays refused in a form, as RFC 7578 has it.
- `Route` takes its pattern as text only. Two ways to write the same route are one too many.

**Tests.** Inline: a form cut into pieces of 1, 2, 3, 7, 19 bytes and whole; every limit; every way to break the format; paths from
patterns and back; directories, listings and companions of static files. Benchmarks: `http-form-read`, `http-form-parameters`,
`http-routing-*`, `http-static-*`. They do other work than before, so their numbers do not compare across this change.

**Left for later.** A client has nothing to send a form with files with. `web` gives its handlers no `multipart()`, and what
a form throws in a handler does not become its 400, 413 or 415 there: with `web`.

## `http`, part 8, handlers and the server: #1757. Done 2026-12-27

`handler`, `server_policy`, `server`, the server half of `websocket_server`, and what `web` makes of them.

**What was wrong.** Every handler wrapped its response, and the wrapper had three actions that threw for an ordinary answer. An
upgrade to WebSocket took two objects and five arguments. A policy took all of its parts or none, spoke of protocols as a set
that four places checked again, and had a number of ranges that nobody read.

**API.** The table is in the changelog. `http` has the new roles: `Answering` (what a handler answers; a `Response` is one),
`Upgrading` (what takes the connection) and the object `UpgradedConnection`. `WebSocketAccepting` and `ServerDrain` are hidden
now: `WebSocketUpgrade.upgraded(connection)` and `HttpServer.drain(limit:)` do their work.

**Behaves differently.**
- A policy allows both protocols unless told. Without TLS that is HTTP/1.1, as before; with TLS a server offers HTTP/2 too.
- `web`'s `WebApplication(policy: …)` keeps the protocols of its policy over TLS. It offered both whatever the policy said.
- Code around a WebSocket route sees 101, not 204, and when it answers something else after calling `inner`, that is sent.
  Before, the connection was upgraded all the same.
- A server's own URL is checked in one place, for its scheme too: `https` with `tls:`, `http` without.

**Speed.** A small response on a kept connection: 24.6 thousand requests a second before, 24.9 after (ab, 4 connections, the
mean of three runs in turn), which is within the noise.

**Decided.**
- The answer is a value and not a call on the context (`context.upgrade(…)`): the application of a connection may own things
  that have to live as long as the connection, and what a handler returns is owned by the server.
- An upgrade is given the context, because `http` cannot name `HttpRequestContext` without a circle of imports.
- A handler returns `Answering` and not `Responding`: the replies of `web` would each need to say that they are no upgrade.

**Tests.** Inline in the modules; an upgrade is tested whole, over memory. The benchmark `http-handler-response` measured the
wrapper and went with it.

**Left for later.** Routing, static files and forms (part 9). A refused upgrade closes the connection without an answer where
403 or 426 would say why: with WebSocket.

## `http`, part 7, the cache of a client: #1756. Done 2026-12-27

`cache`, `cache_control`, and what were `cache_memory`, `cache_freshness`, `cache_validation`, `cache_admission`.

**What was wrong.** A cache took three objects and the clock twice. Its store had seven actions, among them the ones by which
`Caching` protected itself; "nothing there" was an exception. Cache-Control had its own words for `has` and `int` and could not
be written. The rules were four public modules with eight error enums. The store was an array that every request walked, and a
full one was added up and copied for each new response.

**API.**

| Was | Is |
|---|---|
| `Caching(origin: client, cache: MemoryHttpCache(clock: SystemClock(), maximum: 67108864), clock: SystemClock())` | `Caching(client)`; also `store:`, `largest:`, `authorized:`, `clock:` |
| `MemoryHttpCache(clock:, maximum:, authenticated:)` | `MemoryCache(maximum:)`, 64 MiB unless told; `authorized:` is of `Caching` |
| the role `ResponseCaching`: `entry`, `response`, `store`, `conditional_store`, `invalidate`, `revision`, `budget` | the role `CacheStoring`: `kept(url)`, `store(response)`, `forget(url)` |
| `memory.invalidate(request)`; `size()`, `budget()` | `store.forget(url)`; `store::Usage::responses`, `store::Usage::bytes`; `clear()` |
| `CachedHttpEntry(request, result, timing, bytes, trailers)` | `CachedResponse(response:, received:, delay:).holding(bytes, trailers)` |
| `entry.key()`, `cost()`, `matches(request)`, `freshness().fresh(now)` | `kept::Head::url`, `size()`, `suits(request)`, `answers(request, now)` |
| `CacheValidation(request, entry).refreshed(result, timing)` | `kept.refreshed(answer, received, delay)`, a `Maybe` |
| `control.present("no-store")`, `count(name)` | `control.has("no-store")` |
| `control.seconds("max-age")`, `arguments(name)`, `CacheDeltaSeconds(text)` | `control.int("max-age")`, `text(name)`, `maybe(name)` |
| `Header(name: "Cache-Control", value: "public, max-age=60")` | the same, or `CacheControl("public, max-age=60")`, which is a field and is checked |
| `MissingCachedResponse` for `only-if-cached` | `ClientError.uncached(url)` |
| `CacheClosed`; `InvalidCacheControl` | `InvalidState`; `HttpError.field` |
| `http/cache_memory`, `cache_freshness`, `cache_validation`, `cache_admission`, `http/internal/scanning` | `http/cache`; the rules are in `http/internal/cache_rules` |

**Behaves differently.**
- A full store drops the responses not asked for the longest time, an eighth of the store at once. It dropped the oldest.
- Kept only when there is a use: a lifetime, or an ETag or Last-Modified to ask with. `max-stale` finds nothing else.
- `Expires` that is no date means "has gone stale", and an Age that is no number means 0. Both made a response unusable.
- A stale response is asked about with both `If-None-Match` and `If-Modified-Since`. A 304 leaves Content-Encoding alone.
- A request with `Authorization` goes past the cache, and does not wait for others like it. With `authorized: true` it is kept
  apart by the value of the field.
- A `no-cache` response is not shared with the requests that waited for it: each asks the server.
- An older response stays until the new one was read to its end; it went away when the new one began.
- A store that fails when it is given a response does not fail the program that reads it.
- `ClientResponse.bytes()` gives a body that is in memory as it is.

**Speed**, release build, µs a request; about 12 of them are `Request(url:)`.

| | Before | After |
|---|---|---|
| a kept response among 100 (`http-cache-hit`) | 28.2 | 17.1 |
| a new response in a full store of 200 (`http-cache-full`) | 46.0 | 23.9 |
| a miss, read and stored (`http-cache-response`) | 38.7 | 33.1 |
| `http-cache-storage` | 25.3 | 19.6 |
| `http-cache-revalidate` | 29.6 | 23.7 |
| `http-cache-entry` | 22.0 | 19.1 |
| `http-exchange-body`, a body in memory | 26.8 | 17.7 |

An answer from the cache by itself takes 2.6 µs, 2.7 with its body.

**Decided.**
- A store only stores. Which response may answer, what may be kept and what a change of a URL means are for `Caching`: it marks
  what is on its way as old, so no number of revisions goes through the role. Two clients with one store do not know of each
  other's requests on their way.
- The role is not async: a store across a network would make every request wait for it.
- Times are those of the wall clock. When it was set back since a response came, the response is asked about again.
- Twice the same directive has no value (RFC 9111 4.2.1): the response counts as stale.
- Only 200 is kept. Redirects and 404 with a lifetime could be.

**Tests.** Inline in the three modules, with an origin in memory.

**Left for later.** `Request(url:)` parses the URL for 12 µs: part 9 or `url`.

## `http`, part 6, conditional and range requests: #1755. Done 2026-12-27

`conditional`, and what `static` does with it.

**What was wrong.** The usual tag took two named arguments and was not a field. Reading and writing a list were two objects, and
`EntityTags()` meant `*`. The rules of RFC 9110 13.2.2 (which of four fields goes first, 304 or 412) were hidden in `StaticFiles`,
so no handler could answer `If-None-Match` without writing them again. Limits of bytes repeated those of `Headers`; a list builder
was public. Three error enums.

**API.**

| Was | Is |
|---|---|
| `EntityTag(value: "v42", weak: false)` | `EntityTag("v42")`; `EntityTag(value: "v42", weak: true)`; `EntityTag(headers)` reads the field ETag |
| `Header(name: "ETag", value: tag.string())` | the tag is a field: `Headers(tag)` |
| `tag::Tag::opaque` | `tag::Tag::value` |
| `ParsedEntityTags(text).tags()`, `EntityTags(values)`, `EntityTags()` for `*` | `EntityTags(text)`, `EntityTags(tag, other)`, `EntityTags("*")` |
| `tags.values()`, a `Sequencing`; `wildcard()` | `items()`; `any()` |
| `ByteRanges(text, ConditionalLimits(bytes:, entries:))` | `ByteRanges(text: text, maximum: 16)` |
| `ranges.ranges(size)`, a `Sequencing<ByteRange>` | `ranges.within(size)` |
| no ranges to send | `Headers(ByteRanges(ByteRange(0, 99)))` |
| `range.start()`, `end()`, `size()` | `range::Bounds::start`, `end`, `size` |
| conditions only inside `StaticFiles` | `Preconditions(request).status(tag, modified)`, `status()` when there is nothing yet, `ranged(tag)` |
| `InvalidEntityTag`, `InvalidRange`, `ConditionalLimitExceeded` | `HttpError.field`, `HttpError.too_many`; `InvalidArgument` for a wrong argument |
| `ConditionalLimits`, `ConditionalItems` | gone: the limits of `Headers` bound the text |

**Behaves differently.** `StaticFiles` obeys `If-Range` with the strong tag of the same content (`FileTags.content`); every other
one gives the whole file, as before. The last bytes of an empty file are the empty file, not 416. A list of tags that cannot be
read matches nothing: the file for `If-None-Match`, 412 for `If-Match`; it was 400.

**Speed**, release build, µs: `http-conditional-tags` 0.79 → 0.41, `http-conditional-ranges` 2.70 → 1.81, `http-entity-tags`
0.82 → 0.79, `http-static-files` the same.

**Decided.**
- `Preconditions` never throws: what a client sent wrong is no reason for a 500 in a handler that forgot to catch it.
- A date in `If-Range` is never enough: two changes in one second have the same date.
- A year of two digits in a condition is read as the one near the time of the content, so `Preconditions` needs no clock.
- A tag that is weak never passes `If-Match`, as the RFC says. So a writer needs tags made from the content.

**Tests.** Inline in `conditional` and `static`; the ranges and conditions of `StaticFiles` had none.

## `http`, part 5, cookies: #1747. Done 2026-12-27

`cookie`, `cookie_date`, `cookie_policy`, `cookie_jar`, `cookie_client`.

**What was wrong.** One flag other than the default took three objects and every attribute. A cookie with a path or a domain
could not be removed. A jar was asked with `UrlParts` and a context made of the same URL, and gave a sequence without names.
Two objects stood around the text of a saved jar, and a jar saved under another list of public suffixes was lost. Seven error
enums. The rules of a jar were four public objects. Every request looked its site up in the public suffix list three times and
went through all cookies of all sites twice.

**API.**

| Was | Is |
|---|---|
| `SetCookie(Cookie(name:, value:, attributes: CookieAttributes(domain: "", path: "/", expiry: CookieExpiry(), same_site: SameSite.lax, flags: OrderedSet([CookieFlag.secure]))))` | `SetCookie(name:, value:, http_only: false)`; also `domain:`, `path:`, `same_site:`, `secure:`, `partitioned:` |
| `CookieExpiry(instant)` | `SetCookie(name:, value:, expires: instant)`, as `max_age:` |
| `ExpiredCookie(name)`, for Path=/ only | `ExpiredCookie(name:, domain:, path:)` |
| `RequestCookies(request)` | `Cookies(request)`, `Cookies(headers)`; also `has(name)`, `items()` |
| `Header(name: "Cookie", value: "a=1; b=2")` | `Cookies(Cookie(name: "a", value: "1"), Cookie(name: "b", value: "2"))`, a field |
| `cookie.pair()` | `cookie.string()` |
| `jar.cookies(url, CookieContext(site: url, top_level: true, method: Method.get))`, a `Sequencing<Cookie>` | `jar.cookies("https://example.com/")`, a `Cookies`: `.text("sid")` |
| `jar.store(url, headers, context)` | `jar.store(headers, context)` |
| `CookieContext(site:, top_level:, method:)` | `CookieContext(request)`, `CookieContext("https://…")`; `CookieContext(request:, site:, top_level:)` for another site's page |
| `MemoryCookieJar(clock:, limits: CookieLimits(total:, per_domain:))` | `MemoryCookieJar(clock:, total:, per_domain:)` |
| `SavedCookieJar(origin: jar, destination: file).file()`, `jar.persisted_text()` | `file.replace(jar.saved())` |
| `LoadedCookieJar(origin: file, clock: SystemClock()).jar()`, `jar.restored(text)` | `MemoryCookieJar(saved: file.text())` |
| `CookieExchanging(origin:, jar: MemoryCookieJar(), contexts: FirstPartyCookies(), conflict:)` | `CookieExchanging(client)`; `jar:`, `contexts:`, `caller:` |
| `InvalidCookie` | `InvalidArgument`; `CookieError.value(name, reason)` for a value that is read |
| `MissingCookie.name(name)` | `CookieError.missing(name)` |
| `InvalidCookieStore` | `CookieError.saved(reason)`, with the line |
| `CookieJarClosed` | `InvalidState` |
| `CallerCookieConflict`, `CookieExchangeLimit` | `ClientError.request(reason)`; the limits of `Headers` |
| `http/cookie_client`; `http/cookie_policy` | `http/cookie_jar`; `http/cookie_context` |
| `http/cookie_date`, `ParsedSetCookie`, `CookieOrigin`, `CookiePathMatch`, `CookieDomainMatch` | `http/internal/…` |

**Behaves differently.**
- A jar keeps any name and value without controls (#1746); the strict grammar is that of `SetCookie`. In 0.12.5 too.
- Values lose spaces and tabs around them and nothing else (#1748, `http/internal/optional_space`). In 0.12.5 too, there for
  the members of list fields as well.
- `SetCookie` needs a name: one without can no longer be written, only received and sent back.
- A saved cookie that the public suffix list does not allow any more is left out, and the rest is read. The format is the same.
- Set-Cookie fields of a response without TLS are compared with the Secure cookies of the whole jar, as before.

**Speed**, release build, the best of three runs in turn; before is `develop` with part 4. The client asks a server in memory.

| ns a request | Before | After |
|---|---|---|
| an empty jar, a response without cookies | 19389 | 1217 |
| an empty jar, a response that sets one | 33813 | 5458 |
| 3 cookies, without | 21056 | 2506 |
| 3 cookies, sets one | 35023 | 6600 |
| 300 cookies of 100 sites, without | 36548 | 2800 |
| 300 cookies, sets one | 58068 | 7063 |

`http-cookie-pair` 0.66 → 0.26 µs, `http-cookie-render` 6.07 → 5.02 (another mix), `http-cookie-read` and `cookie-date` the
same.

**Decided.**
- A context is the request and the page it comes from; without a page it is the program's own, and then no list of suffixes is
  asked. `CookieContext` is a module of its own, so that a server that reads cookies does not load the suffix list.
- A jar has a shelf for each domain. When a cookie was last sent is noted in place, everything else makes new shelves.
- Saving is a text and not a file: where it is kept is the program's choice. The text is as secret as the cookies.
- A Cookie field of the caller is refused by a client with a jar, as before: `CallerCookiePolicy` says otherwise.
- `HttpClient` keeps two constructors: one without a jar does not pay for one.

## `http`, part 4, credentials and proxies: #1745. Done 2026-12-27

Basic, Bearer and Digest, the challenges of a 401, a proxy given by the program or named by the environment.

**What was wrong.** A token took three objects and a parsed URL. Basic, Bearer and Digest were three clients, and a fourth stood
under two of them. Digest asked for a source of randomness, had its hashing and its proof public, and sent every request twice.
A client through a proxy was another client: five required parts, no defaults, no verbs, no redirects, no cookies. The proxy
of the environment had to be chosen for each URL by hand, and no proxy was an exception. With the default `PublicEndpoints` a
proxy inside the network was refused, which is where proxies are. Ten error enums.

**API.**

| Was | Is |
|---|---|
| `BearerExchanging(origin:, scope: ParsedUrl("https://…").parts(), authorization: BearerAuthorization(SecretBytes(token)))` | `Authorizing(origin, "https://…", BearerAuthorization(token))` |
| `BasicExchanging(…, credentials: BasicCredentials(username:, password:))` | `Authorizing(origin, "https://…", BasicAuthorization("ann", password))` |
| `DigestExchanging(…, credentials: DigestCredentials(username:, password:), random: SecureRandom())` | `Authorizing(origin, "https://…", DigestAuthorization("ann", password))` |
| `ScopedAuthorization` with a role `HttpAuthorizing` that gives a header | `Authorizing` with a role `Authorization`: `response(request, origin)`, which may ask more than once |
| `BasicCredentials.authorization()` | `BasicAuthorization.header()`, `proxy_header()` |
| `AuthenticationChallenges(headers.text("WWW-Authenticate")).values()` | `AuthenticationChallenges(headers).items()`, `maybe("digest")` |
| `challenge.present(name)`, `parameter(name)` that throws, `quoted(name)`, `AuthenticationParameter` | `challenge.parameter(name) is Maybe<string>`, `parameters()` |
| `challenge::Challenge::token68`, `""` for none | `challenge::Challenge::token`, a `Maybe` |
| `Proxied(proxy: ProxyPolicy(url), resolver:, tls:, policy:, clock:)` | `HttpClient(proxy: Proxy("http://proxy.internal:3128"))` |
| `ProxyPolicy(origin: url, credentials: BasicCredentials(…))` | `Proxy(url, "ann", password)`, or both in the URL |
| `EnvironmentProxy(Environment()).proxy(url)` that throws `MissingProxy` | `HttpClient(proxy: EnvironmentProxy())`; `proxy(url) is Maybe<Proxy>` |
| | `Proxying`: the program chooses the proxy for a URL; `NoProxy` |
| | `request + field`: a request with one more field |
| `InvalidAuthentication`, `InvalidProxy` | `InvalidArgument` |
| `AuthenticationConflict`, `ProxyAuthorizationConflict`, `InvalidProxyRequest` | `ClientError.request(reason)` |
| `InvalidAuthenticationChallenge` | `HttpError.field("WWW-Authenticate", reason)` |
| `ProxyConnectRejected.status(status)` | `ClientError.proxy(status)` |
| a wrong proof of the server, `InvalidAuthentication` | `ClientError.authentication(reason)` |
| `UnsupportedDigestChallenge`, `MissingProxy`, `MissingProxyCredentials` | gone |
| `http/auth_challenge`; `http/proxy_policy`, `http/environment_proxy` | `http/auth`; `http/proxy` |
| `http/proxy_connection`, `http/proxy_tunnel`, `http/proxy_request`, `DigestChallenge`, `DigestServerProof` | `http/internal/…` |
| `HttpTransport(…, routing:)` | `HttpTransport(…, proxy:)` |

**Behaves differently.**
- Digest keeps the last challenge and answers with it at once. It asks again when the server wants another nonce, twice at most
  for a request. A body that is read once can be sent when a challenge is known; before that its 401 is the answer.
- Digest hands out a 401 whose challenge is not supported or cannot be read; it used to throw for the second.
- `Authentication-Info` without `rspauth` proves nothing and is no failure (#1744), and there is no limit of 128 nonces (#1743).
  Both are fixed in 0.12.5 too.
- Basic takes a user name and a password in UTF-8. Wrong ones, a wrong token, scope or proxy fail in the constructor.
- A proxy's URL may hold its user name and password; one from the environment may come without `http://`. `no_proxy` takes
  `*.example.com` and spaces between entries. A variable that cannot be read is named by the error, its value is not shown.
- `endpoints` applies to what a request asks for and not to the proxy's own address: an address in the URL is checked before it
  goes to the proxy, a name is looked up by the proxy.
- `Proxy-Authorization` in a request is refused by every client, as without a proxy it would reach the server.

**Speed**, release build, µs, the best of five runs in turn; before is `develop` with part 3.

| | Before | After |
|---|---|---|
| a request with Digest to a server in memory | 43.3, two exchanges | 21.0, one exchange |
| a request with Basic, the same | 14.9 | 14.9 |
| a GET on a kept connection, client and server in one process | 187 | 186 |
| the same, eight at a time | 184 | 183 |
| read the proxy of the environment and choose | 26.4 | 26.0 |

**Decided.**
- An authorization sends the request and does not only give a header. That is what Digest needs, and a token that is asked for
  again after a 401; one that only adds a field is a line, `origin.response(request + field)`.
- The scope is a text, as the URL of a request is. An https URL only.
- `EnvironmentProxy` is not a default: a client goes where the program says.
- No MD5 in Digest, as before.
- A connection to a server and one to a proxy are opened by one object, `http/internal/selected_connection`.

**Tests.** Inline: `http/auth`, `http/digest` (against a server that counts), `http/internal/digest_answer` (the examples of
RFC 7616 3.9), `http/proxy` (tables of hosts), `http/client` (a proxy on a socket), `http/internal/selected_connection` (TLS
through a tunnel). Benchmarks `http-auth-*`, `http-digest-*`, `http-proxy-*`, `http-environment-proxy`,
`http-connection-policies`.

**Left.** `http/internal/scanning` serves only the cache now and goes with part 6; so does `runtime/crypto`, whose `digest` is
the last use. A proxy that is spoken to over TLS or wants Digest is not supported. Parts 5 to 9 as listed under part 3.

## `http`, part 3, the client: #1742. Done 2026-12-26

The client, its policy, redirects, the retry, which addresses it may reach, and what an exchange says about itself.

**What was wrong.** A client with a decorator around it lost `get` and `post`. A GET failed when the server had closed the kept
connection in the meantime, and the cure was a decorator that one had to know about and that took the verbs away. To change one
timeout a program gave three. HTTP/2 was asked for with a set of versions, some of which were refused. There were two pools, one
for HTTP/1.1 and one for the rest, with the same code twice, and three openers of a connection. Nine modules said "programs use
`HttpClient` instead". There were about fifteen error enums, most of one case.

**API.**

| Was | Is |
|---|---|
| `client.get(url)`, `head`, `options`, `delete` without headers | `client.get(url, headers)`, and so for every verb |
| `Retrying(HttpClient())` of `http/retry` | `HttpClient()` |
| a decorator has `response(request)` only | `HttpClient(BearerExchanging(…)).get(url)`: a client around any `Exchanging` |
| `HttpClient(redirects: Redirects(limit: 5))` | `HttpClient(redirects: 5)` |
| `Redirecting(client, Redirects(limit: 5, https_downgrade: true))` | `Redirecting(origin: client, limit: 5, https_downgrade: true)` |
| `protocols: OrderedSet([HttpVersion.http_1_1, HttpVersion.http_2])` | `protocols: HttpProtocols.both`, or `http_1_1`, `http_2` |
| `ClientTimeouts(connection:, headers:, body_idle:)`, `HttpLimits(header_bytes:, line_bytes:, body_bytes:)`, `ClientPolicy(…)`: every argument or none | each argument has a default |
| `limits.body_bytes()`, `timeouts.connection_timeout()`, `policy.access()` | `limits::Limits::body_bytes`, `timeouts::Timeouts::connection`, `policy::Policy::endpoints` |
| `ListedNetworks([a, b])` | `ListedNetworks(a, b)` |
| `details.tls()` throwing `PlainHttpHasNoTls` | `details.tls() is Maybe<TlsDetails>`, in `request_context` too |
| `HttpTimeout.phase(name)` | `ClientError.timeout(phase)` |
| `EndpointDenied` | `ClientError.denied(host)` |
| `HttpStaleConnection` | `ClientError.stale(reason)` |
| `InvalidHttpEndpoint`, `EndpointSelectionLimit`, `InvalidClientRequest` | `ClientError.request(reason)` |
| `TooManyRedirects`, `RedirectLoop`, `NonReplayableRedirect`, `UnsafeRedirect` | `ClientError.redirect(reason)` |
| `ClientClosed`, `HttpConversationUnavailable` | `InvalidState` |
| `InvalidClientPolicy` | `InvalidArgument` |
| `UnsupportedBodyCharset` | `EncodingError.unknown(charset)` |
| `http/connection`, `http/conversation`, `http/selected_connection`, `http/transport_observation`, `http/client_request`, `http/client_protocols`, `HttpClientKey`, `RedirectResponseCleanup` | `http/internal/…` |
| `http/http2_connection`, `http/http2_tls`, `http/tls_session`, `Http1ClientProtocols` | gone; `HttpTransport` connects for every version |

**Behaves differently.**
- A request that may be sent twice (an idempotent method, a body that can be read again) goes out again when a kept connection
  turns out closed before it answered. A POST does not: it is `ClientError.stale`, and nothing was answered.
- The same holds for HTTP/2, where such a request used to fail with `Http2SessionClosed`. A request that the server says it did
  not read (GOAWAY, RFC 9113 §8.7) goes out again whatever its method, when its body can be read again.
- A `HttpClient` around a decorator is a set of verbs: closing it leaves what is under it open.

**Speed**, release build, µs, the best of six runs in turn; before is `develop` with part 1.

| | Before | After |
|---|---|---|
| a GET on a kept connection, client and server in one process | 184 | 178 |
| the same, eight at a time | 172 | 177 |
| look an address up in the IANA registries | 2.8 | 0.4 |

A request costs what it did: the difference is within the noise. The registry of addresses read about 25 prefixes from
hexadecimal text for every request; it compares integers now. The answers
are the same for 1498 addresses: both sides of every edge of every prefix, and random ones.

**Decided.**
- One pool. A connection of which the version is not known yet counts as one that takes one request at a time (#1310).
- The retry is in the transport, under cookies, redirects and decoding, so that each of them sees one answer.
- `ClientError` is what a client itself says. What `net`, `tls` and `http` say goes through as it is.
- `HttpTransport` stays public: it is the client for a TLS policy of one's own and for a proxy.

**Tests.** Inline: `http/client` (the retry, the POST that is not sent twice, verbs around a decorator), `http/internal/client_pool`
(without sockets), `http/internal/selected_connection` (the tests of #1460 and of ALPN from the modules that went),
`http/internal/unclaimed_response`. `okkama-cli` `http_clients_leave_nothing_to_the_root`, `an_http_clients_connection_timeout…`,
`a_shared_clients_opening…` hold for the one pool. Benchmarks `http-exchange-*`, `http-client-*`, `http-redirect-response`,
`ip-classification`; `http-retry-response`, `http-tls-session-version` and `http2-tls-version` went with their objects.

**Left.** A GET makes about 90 frames of async actions and reads its URL four or five times on both sides: part 8, with the
sessions. The server's policy still has its set of versions and all-or-none constructors: part 7. The next parts: (4)
credentials and proxies, (5) cookies, (6) the cache, (7) the server and routing, (8) the insides of HTTP/1 and HTTP/2, (9)
WebSocket, SSE, XML-RPC, robots.

## `http`, part 2, what a message says about its content: #1741. Done 2026-12-26

Media types, negotiation, codings, dates.

**What was wrong.** To choose between gzip and br a program made an object of every name, put them in an array, and caught an
exception when none suited. A quality was a `rat` inside a `Quality` inside a `WeightedValue`. An absent field needed another
constructor than a sent one. `http/media_type` showed eight objects of its own parser. A date was read by one object and
written by another. gzip and br had two objects each, a third was needed to choose, and all four said that they could be read
again when they could not. There were thirteen error enums.

**API.**

| Was | Is |
|---|---|
| `http/media_type`, `http/token` | `http` |
| `HttpMediaType(text)`, `type.parameters().first("charset")` | `MediaType(text)`, `type.parameter("charset")`, a `Maybe` |
| `HttpMediaType(name, HttpMediaParameters(…))` | `MediaType("multipart/form-data", ["boundary": "a b"])` |
| `MediaRange(text).matches(type)` | `MediaType("text/*").includes(type)` |
| `HttpToken(text)` throwing `InvalidToken` | `HttpToken(text).valid()` |
| `ParsedHttpDate(text).instant()`, `ParsedHttpDate(origin:, reference:)`, `HttpDate(origin: instant)` | `HttpDate(text)`, `HttpDate(text, received)`, `HttpDate(instant)` |
| `AcceptedContentCodings` | `AcceptedCodings` |
| `accepted.preference([ContentCoding("br"), ContentCoding("gzip")])` throwing `NoAcceptableValue` | `accepted.preferred("br", "gzip") is Maybe<string>` |
| `accepted.quality(HttpMediaType("text/html")).weight()`, `acceptable()` | `accepted.quality("text/html")`, a float; `accepted.accepts("text/html")` |
| the four objects made from a text | from `Headers`, from a text, or from `Preference("text/html"), Preference("*/*", 0.1)` |
| `Quality`, `ParsedQuality`, `WeightedValue`, `WeightedLanguageRange`, `CharsetName`, `MediaSpecificity`, `MediaMatch`, `NegotiationLimits`, `MediaNegotiationLimits` | `Preference`, or gone |
| `http/body_coding`: `GzipEncodedBody(body)`, `BrotliEncodedBody(body)` | `http/coding`: `EncodedBody(body, "gzip")`, `EncodedBody(body, "br", level: 5)` |
| `GzipDecodedBody(body, limit)`, `BrotliDecodedBody(body, limit)` | `DecodedBody(body, coding, limit)`, the coding as `Content-Encoding` has it |
| `ContentCoding(text)` of `http/content_coding` | a string |
| `InvalidHttpMediaType`, `HttpMediaLimitExceeded` | `HttpError.media_type(text)` |
| `InvalidHttpDate`, `HttpDateReferenceRequired` | `HttpError.date(text)` |
| `InvalidNegotiation`, `InvalidQuality`, `InvalidWeightedValue`, `InvalidContentCoding`, `NegotiationLimitExceeded` | `HttpError.field(name, reason)`, `HttpError.too_many(name)` |
| `NoAcceptableValue`, `MissingNegotiationField`, `MissingHttpMediaParameter` | `Maybe`; a field that was not sent accepts everything |

**Behaves differently.**
- Of names with one quality the one that the client named more exactly is taken, then the first of the program. It was the
  first of the client, which lists what it knows and not what it likes best. Languages keep the order of the client: there the
  order is a wish.
- `identity` that the field does not list is wanted least, so `AcceptedCodings("gzip;q=0.5").preferred("identity", "gzip")` is
  gzip.
- A coding named twice counts by its first mention. It was an error.
- `EncodedBody` and `DecodedBody` start again from their source, when the source can.
- A quoted text with an escaped backslash before its closing quote ends where it should, in every list of a field.
- `Compression` of `web/around` sends the page as it is when `Accept-Encoding` cannot be read. It answered 500 (#1740, fixed in
  0.12.5 too).

**Speed**, release build, µs, the best of three runs of both versions in turn.

| | Before | After |
|---|---|---|
| read `Accept-Language` and choose | 7.54 | 2.32 |
| the same for `Accept` | 8.77 | 4.94 |
| the same for `Accept-Encoding` | 4.29 | 2.37 |
| write a date | 2.82 | 0.78 |
| read a date | 2.10 | 0.85 |
| read a media type with two parameters | 3.22 | 2.57 |
| write a cookie | 12.89 | 6.01 |
| an answer from the cache | 31.3 | 25.5 |
| a file served | 249 | 233 |
| a body through gzip and back | 6.20 | 6.41 |

The 64 benchmarks of `http` and `web` that touch these modules are 12 % faster (geometric mean). The programs of
`http-negotiation-media` and `http-media-type` changed with the API: the first no longer makes a range and a match by hand.

**Decided.**
- `MediaType` and `HttpToken` are in `http`: every part of it needs them. Negotiation, codings and dates stay modules, because a
  handler that does not negotiate does not need them.
- A coding is a string. Content-Encoding, Accept-Encoding and `EncodedBody` then speak of the same thing.
- The limits of negotiation are not set any more: a field is at most 8192 long, and `Headers` has its own limits before that.
- `http/internal/scanning` keeps what authentication, the cache and the proxy still take from the old parser of media types. It
  goes with their parts.

**Tests.** Inline in the four modules; benchmarks `http-media-*`, `http-negotiation-*`, `http-date-*`, `http-token-valid`,
`http-body-gzip`, `http-body-brotli*`, `http-body-coding-contained`. `http-quality` and `http-content-coding-string` are gone with
their objects.

## `http`, part 1, the messages: #1739. Done 2026-12-26

`http` has 105 modules and is reviewed part by part. This part is the vocabulary of all the others.

**What was wrong.** A handler took its words from seven modules. A field was asked for by a string in one action and by a
`HeaderName` in the next, and `first` and `text` were the same question. A target took four objects, a role, a parser and two
checkers. A body of unknown length answered by an exception, so seven places caught it to go on. Every read of a request body
wanted a limit, and none gave JSON. There were fifteen error enums.

**API.**

| Was | Is |
|---|---|
| `http/header`, `http/method`, `http/status`, `http/target`, `http/version`, `http/body`, `http/message` | `http` |
| `HeaderName("Vary")` as an argument | `"Vary"` |
| `headers.first(name)`, `membership(name)`, `entries()`, `addition(field)` | `text(name)`, `has(name)`, `items()`, `headers + Header(…)` |
| `HeadersWithout(origin: headers, names: […]).headers()` | `headers - "Age" - "Vary"` |
| `ReplacedHeader(origin: headers, entry: field).headers()` | `headers.replaced(field)` |
| `field.name().string()`, `field.name().lowercase()` | `field.name()`, `field.lowercase()`; `field.named("vary")` compares |
| `ParsedRequestTarget(origin: text, method: m).target()` | `RequestTarget(text, m)`; the method is GET unless given |
| `OriginTarget(path:, query:)`, `AbsoluteTarget(parts)`, `AuthorityTarget(parts)`, `AsteriskTarget()` | `RequestTarget(path:, query:)`, `RequestTarget(url: parts)` for both, `RequestTarget("*", Method.options)` |
| `RequestTargetMethod(method, kind).valid()` | `target.suits(method)` |
| `MethodSemantics(method).safe()`, `idempotent()` | `MethodName(method).safe()`, `idempotent()` |
| `ParsedHttp1Version(text).version()`, `Http1VersionText(version).string()` | `VersionName(text).version()`, `VersionName(version).string()` |
| `body.length()` throwing `UnknownBodyLength` | `body.length() is Maybe<int>` |
| `request.bytes(limit)`, `request.text(limit)`, no JSON | the limit is 1 MiB unless given; `request.json()` |
| `InvalidHeader`, `MissingHeader`, `HeaderLimitExceeded` | `HttpError.field(name, reason)`, `missing_field(name)`, `too_many(what)` |
| `InvalidMethod`, `InvalidStatus`, `UnsupportedHttpVersion` | `HttpError.method(text)`, `status(code)`, `version(reason)` |
| `InvalidRequestTarget`, `WrongRequestTargetKind` | `HttpError.target(reason)`, `target_kind(expected, actual)` |
| `InvalidHttpMessage`, `ConflictingContentType`, `BodyLimitExceeded` | `HttpError.message(reason)`, `content_type(declared, content)`, `body_limit(limit)` |
| `BodyClosed`, `BodyAlreadyOpened`, `TrailersUnavailable` | `InvalidState` of `error` |
| `HttpAsciiLowercase(text).string()` | `text.lower()` |
| `RequestCoordinates`, `RequestTargetSnapshot`, `Http2Headers` | gone; they were steps of the constructors and of HTTP/2 |

`Request`, `RequestHead`, `Response`, `ResponseHead`, `Responding`, `Content`, `BodyOpening`, `BodyReading` and the bodies keep
their form.

**Behaves the same, and it was easy to break.** Of what a handler lets out a server answers 400 to `HttpError.message` alone, as
it did to `InvalidHttpMessage`, and `web` answers 413 to `HttpError.body_limit` alone. Every other case stays a 500: a
`catch e is HttpError` in these places would answer 400 to a mistake of the handler.

**Speed**, release build, µs, the best of five runs of both versions in turn.

| | Before | After |
|---|---|---|
| read a request target | 0.99 | 0.58 |
| a field added, removed, replaced | 1.68 | 1.04 |
| a field read as a number | 0.74 | 0.51 |
| a response with a text | 1.57 | 1.23 |
| a reply with HTML | 1.59 | 1.01 |
| an answer from the cache | 37.8 | 29.5 |
| the head of an HTTP/1 request | 8.0 | 6.9 |
| a routed request | 22.1 | 20.7 |
| an exchange over HTTP/1 | 41.5 | 39.9 |
| an exchange over HTTP/2 | 86.8 | 84.5 |
| start of a program that makes a request | 45 ms | 43 ms |
| start of a program with a `Header` and nothing else | 9 ms | 26 ms |

All 194 benchmarks of `http` and `web` together are 7 % faster (geometric mean).

**Decided.**
- The architecture of #120 stays: a head and a content or a body make a request, there is no builder. `Content` and
  `BodyOpening` are two roles, because a body read from the network has no media type of its own.
- One module, though a program with a `Header` alone starts later: such a program does not exist outside of a test, and one
  with a request loaded all of it before.
- A name of a field is a string. It is checked once, when a `Header` is made, and compared without regard to case.
- `RequestTarget(url: parts)` takes a host and port without a scheme for CONNECT. Writing them as text and reading them again
  made a tunnel request 1.5 times slower (#943 had already removed that once).

**Tests.** Inline in `std/http.ok`; benchmarks `http-header-*`, `http-target-*`, `http-message-new`, `http-method-semantics`,
`http-version`, `http-status-phrase`, `http-body-*`.

**Left for later**, in the order of the parts: media types, negotiation, codings, dates (part 2, above); the client; the cache; the server, where a handler has to
wrap its `Response` in `ResponseHandling`; the insides of HTTP/1 and HTTP/2; WebSocket, events, XML-RPC, robots.

## `html`: #1737. Done 2026-12-26

**What was wrong.** To collect the links of a page one wrote an object with six `handle` actions for six roles of six event
objects, and searched the attributes of a tag by hand. The page was not read as browsers read it: the contents of `title` and
`textarea` were tags, `<script/>` began nothing, an unclosed tag was text, a no-break space ended an attribute, a comment in
a script was not heeded. `EscapedHtml(text)` left the quotes, unsafe in an attribute. A page of unclosed tags took quadratic
time. A map of 2231 names was loaded by every program with templates or static files.

**API.**

| Was | Is |
|---|---|
| `html/entities`, `html/events` | `html` |
| `EscapedHtml(text)` left quotes; `EscapedHtml(origin: text, quotes: true)` | `EscapedHtml(text)` escapes them; `EscapedHtml(origin: text, quotes: false)` leaves them |
| `UnescapedHtml(text).string()` | the same |
| `HtmlEvents(page)`, `event.dispatch(handler)`, role `HandlingHtmlEvent` | `ParsedHtml(page)`, `match event { case HtmlEvent.start(tag) … }`; `items()` |
| role `HtmlEvent`, `HtmlEventKind`, `event.kind()` | enum `HtmlEvent` |
| `HtmlStartTag`, `StartingHtmlTag` | `HtmlEvent.start(tag)`, `HtmlTag` |
| `HtmlEndTag`, `EndingHtmlTag` | `HtmlEvent.end(name)` |
| `HtmlText`, `ContainingHtmlText` | `HtmlEvent.text(text)`; the contents of a script or a style are `HtmlEvent.raw(text)` |
| `HtmlComment`, `ContainingHtmlComment` | `HtmlEvent.comment(text)` |
| `HtmlDeclaration`, `DeclaringHtml` | `HtmlEvent.doctype(text)`, the text after the word; other declarations are comments |
| `HtmlProcessingInstruction`, `ProcessingHtmlInstruction` | `HtmlEvent.instruction(target, data)` |
| `tag.attributes()`, `HtmlAttribute` with `name()`, `value()`, `valued()` | `tag.attribute(name) is Maybe<string>`, `has(name)`, `names()` |
| | `ParsedHtml(page).tags("a")`, `ParsedHtml(page).text()` |
| | `HtmlTag("a", ["href": url]).string()`: a tag written |

**Behaves differently.** The tokenizer is the one of the HTML standard (13.2.5), with what tree construction tells it about
`script`, `style`, `title`, `textarea`, `iframe`, `noembed`, `noframes`, `xmp` and `plaintext`. So a tag that the page does not
finish is dropped, `</>` is nothing, of two attributes of one name the first counts, only ASCII white space separates, CR and
CRLF are LF, a NUL outside of text is U+FFFD. `<p hidden>` and `<p hidden="">` are the same. A walk reads as it goes.

**Speed**, release build, µs, the best of three runs, the three programs in turn; Python is `html` and `html.parser`.

| | Before | After | Python |
|---|---|---|---|
| escape a short text, with marks / without | 0.15 / 0.11 | 0.09 / 0.04 | 0.24 / 0.15 |
| escape 62 KB, with marks / without | 159 / 19 | 160 / 4.2 | 308 / 98 |
| unescape a short text, with references / without | 1.3 / 0.37 | 0.9 / 0.03 | 0.9 / 0.04 |
| unescape 90 KB full of references | 3674 | 2159 | 3113 |
| unescape 62 KB without one | 262 | 2.5 | 1.4 |
| a page of 64 KB, 4100 events | 1961 | 1718 | 5403 |
| `<a ` 4000 times | 73 114 | 343 | 585 |
| `</a ` 4000 times | 59 149 | 629 | 7.7 |
| start of a program that escapes, more than one that does not | 5700 | 2600 | |

**Decided.**
- The HTML standard is the judge, not the old native. The html5lib tokenizer tests (6984 cases with their states) all pass; the
  one difference is `<plaintext>`, which their tokenizer alone does not know.
- No tree, as before. `svg` and `math` are read like the rest, so a `<title>` or a CDATA section in them is not what a browser
  makes of it.
- Attributes are a map: their order means nothing in HTML, and `names()` is sorted.
- The table of names is one text for each first letter: a map of 2231 names costs 5 ms at every start.
- One module. Escaping apart from the rest would save less than 2 ms at the start.
- `html_escaped` is native: it stands under every insertion of a template. The rest is Okkama, as #13 decided.

**Found on the way.** Unclosed tags in 0.12: #1738, the patch keeps the old events. Natives of `csv`, `cbor`, `debug` and
`diff` entered Tokio for nothing (`needs_tokio` in `sparrow-core/src/host/mod.rs`).

**Tests.** Inline; OCS `L09.html.text` and `L09.html.page`; `examples/html/page.ok`. Benchmarks `html-*`.

**Left for later.** For `http/xmlrpc`: it escapes XML with `EscapedHtml`, where `xml` has `EscapedXml`.

## `fs`: #1725. Done 2026-12-26

**What was wrong.** To read a text took two imports and three objects, `File(path: Path("a")).text().content()`, and the file
stayed open until the collector found it. One path had four objects: `File` read it, `FileEntry` moved it, `Directory` made it,
`DirectoryTree` removed it. `text()` and `binary()` of an open file excluded each other, so a text header with bytes after it
could not be read. Times were cut to seconds, permissions could not be set. Half of the failures were
`invalid_operation("Cannot stat path")`, without the path. Every line written was a call of the system, every entry asked the
disk for its kind again.

**API.**

| Was | Is |
|---|---|
| `fs/file`, `fs/directory`, `fs/entry`, `fs/error`, `fs/stat`, `fs/temp`, `fs/link`, `fs/lock`, `fs/glob` | `fs` |
| a path is a `Path` | a string or a `Path` |
| `File(path, mode, encoding)` with `text()` and `binary()`: `FileText`, `FileBytes` | `File(path).opened(mode, charset)`: `OpenFile`, text and bytes in any order; `mode` is reading, `charset` a `Charset("UTF-8")` unless given |
| `File(path).text().content()`, `.lines()`, `File(path).binary().bytes()` | `File(path).text()`, `.lines()`, `.bytes()`: opened and closed inside |
| | `File(path).write(…)`, `append(…)` with text, bytes or a `ByteSource`; `replace(…)` as before |
| `FileBytes.seek(offset, from)` | `OpenFile.seek(offset, origin)`, from the start unless given |
| `FileEntry(path)` with `existence()`, `stat()`, `copy`, `move`, `remove` | `File(path)` with `exists()`, … and `size()`, `kind()` |
| `HardLink(…).create()` | `File(path).link(destination)` |
| | `File(path).change_mode(PermissionMode(420))` |
| `Directory.existence()` | `exists()` |
| `DirectoryEntries(origin)`, `Descendants(origin)`, `MatchingPaths(root, pattern)` | `Directory.entries()`, an array by name; `descendants()`; `matching(pattern)`, an array |
| `DirectoryTree(directory).remove()` | `Directory.remove(contents: true)` |
| | `Directory.file(name)`, `directory(name)`; `DirectoryEntry.name()`, `file()`, `directory()` |
| `SymbolicLink.existence()` | `exists()` |
| `stat().times()`: `FileTimes.access()`, `modification()`, `change()`, `creation()` | `stat().accessed()`, `modified()`, `changed()`, `created()`, which is a `Maybe<Instant>` |
| `stat().identity()`: `FileIdentity.same(…)`, `inode()` | `stat().same(…)`, `stat()::Identity::inode`, `device` |
| | `PermissionMode.string()`, `Permissions.string()`: `rw-r--r--` |
| `FileStatFromMap` | gone; `FileStat(facts)` for `fs/root` |
| `TemporaryDirectory.file(prefix)`, a `TemporaryFile` | `TemporaryFile(directory: scratch, prefix)`; `file(name)` is a `File`, `directory(name)` a `Directory` |
| `TemporaryFilePreservation` | gone: `TemporaryFile.preserve(destination)` |
| `FileError.invalid_operation(message)`, `failed(code, message)` | `refused(path, reason)`, `failed(path, code, message)` |
| `InvalidGlobPattern.detailed(pattern, message)` | `FileError.invalid_pattern(pattern, message)` |
| | `FileError.permission_denied`, `not_directory`, `is_directory` |
| `InvalidPath`, `InvalidPermissionMode` | `InvalidArgument` |
| `MissingCreationTime`, `MissingPreviousPath` | a `Maybe` |
| `NativePathStyle().style()` | `path::Grammar::style` |
| `FileRoot(directory)`, `FileWatch(path)` | the same, and a string |
| `FileEvent.previous_path()` | `previous()`, a `Maybe<Path>` |

**Behaves differently.** An open file keeps what is written until `flush()`, `sync()`, `seek()`, a read, `close()` or the end of
the program. `exists()` of a link to nothing is true for a `File`; for a `Directory` a link to a directory counts. Two shared
locks of one program live together. A pattern starts at a linked directory too. A failed `replace` of a temporary file closes it.
The default place for temporary files is `TMPDIR`, `TMP` or `TEMP`, then `/tmp`. The ETag of `http/static` is made of
nanoseconds.

**Speed**, release build, µs; the best of three runs, the three programs in turn.

| | Before | After | Python |
|---|---|---|---|
| 1 MB as text / as bytes | 570 / 2423 | 105 / 58 | 126 / 43 |
| 1 MB: `for` over the lines / `lines()` | 1390 / 1434 | 1370 / 1422 | 1360 / 921 |
| 23,000 × `line()` | 6857 | 3219 | 1928 |
| 10,000 × `writeln` | 19,710 | 1397 | 511 |
| a small file, read / written | 13.6 / 37.7 | 11.8 / 33.7 | 16.3 / 42.2 |
| exists / does not / `stat` | 2.2 / 1.7 / 2.5 | 1.4 / 1.4 / 1.4 | 1.6 / 1.6 / 1.5 |
| a directory of 50, listed | 63 | 40 | 38 |
| a tree of 1020, walked | 4592 | 850 | 856 |
| a glob over the tree, 1000 found | 5614 | 2334 | 2141 |
| a small file copied over another | 179 | 178 | 103 |

A copy over a file goes through a temporary name and a rename, so that nobody sees a half of it; Python's does not.

**Decided.**
- `File` names a place and is never open. What must be closed is an `OpenFile`, and only that.
- `entries()` and `matching()` are arrays, because the runtime has them whole; `descendants()` goes lazily.
- One module: a program that touches files needs nearly all of it. A program that only asks whether a file exists starts in 13.7 ms (was 10.1), one that reads a file in the same 13.7 ms (was 16.3).
- A file that does not follow the rules of text is `invalid_text(path)`; the offset is not given, because the file is read whole
  by the runtime.
- `size`, `kind`, `device` and `inode` of a `FileStat` are caps, the parts that need work are actions.

**In the runtime.** `runtime/fs`: new `path_kind`, `path_facts`, `file_text`, `file_put`, `directory_kinds`; gone `stat`, `lstat`,
`directory_entries`. `runtime/fs_root`: `rooted_entry_facts` for `rooted_entry_stat`. The open file and its buffer are
`native_file_state.rs`; the charsets go by the names of `Charset`.

**Tests.** Inline in `fs` and the three others; OCS `L10.fs.one-open-file`, `names-kinds-and-links`, `refusals`; a file left open
at the end in `okkama-cli/tests/fs_faults.rs`. Benchmarks: `fs-*`, new `fs-files`.

**Left for later.** The loop that reads a whole file up to a limit stands in `http/cookie_jar`, `mime/types`, `mail/mailbox` and
`mail/mbox_store`: look at it with those modules. `logging/file` works with the natives of `runtime/fs` itself. `ReadingText` of
`io/stream` calls the whole text `content()`, `File` calls it `text()`. `Path.normalized()` is slower than Python's.

**Defects of the released version**, for 0.12.4: #1722, #1723, #1724, #1726, #1727, #1728, #1729.

## `error`: read 2026-12-26, left as it is

Four errors of one case each, `InvalidArgument`, `InvalidState`, `OutOfRange`, `UnsupportedOperation`, with a reason. Every module
of the revision uses them so.

## `encoding`: #1721. Done 2026-12-26

**What was wrong.** Thirteen error enums with one payload, so that a chain of two codecs took two catches. Base64 without `=`
could not be written or read, and three modules cut and added it by hand. Only a strict `Utf8Decoded`: `io/stdin` and
`http/sse` had each written the same decoder with U+FFFD, quadratic in the bad bytes. No codec by a name: `fs/file` and
`mime/part` had a table each. Two ways to read a number from bytes. Byte order and signedness had to be written every time.
Every decoder read its input twice, and a PEM block was parsed up to six times.

**API.**

| Was | Is |
|---|---|
| `InvalidHex`, `InvalidBase64`, `InvalidBase32`, `InvalidBase85`, `InvalidUtf8`, `InvalidUtf16`, `InvalidUtf32`, `InvalidQuotedPrintable`, `InvalidPem`, `InvalidByteDecimal`, `InvalidAsciiByte`, each `.at(offset)` | `EncodingError.malformed(encoding, offset)` in `encoding/error` |
| `UnrepresentableAsciiCharacter.at(offset)`, `UnrepresentableLatin1Character.at(offset)` | `EncodingError.unrepresentable(encoding, offset)` |
| `encoding/single_byte` | `encoding/charset` |
| | `Charset(name)` with `name()`, `encoded(text)`, `decoded(bytes)`; `EncodingError.unknown(name)` |
| `encoding/bytes` (`ByteRange`, `ByteSearch`) | in `encoding/binary` |
| `Binary(bytes, order).int(signedness)` | `ByteRange(bytes).int(signedness, order)` |
| `Binary(bytes, order).float(width)` | `ByteRange(bytes).float(order)`; the length says the width |
| `ByteRange(…).integer(signedness, order)` | `ByteRange(…).int(signedness, order)` |
| `IntegerBytes(value, size, signedness, order)`, `FloatBytes(value, width, order)`, all required | unsigned, `bits64` and big-endian unless given |
| `Utf16Encoded(text, order)` and the other three, order required | big-endian unless given |
| | `padding is bool = true` in Base64 and Base32 |
| | `Utf8Decoded(bytes).lenient()` |
| | everything that makes bytes is a `ByteSource` |

The names in the errors are `hex`, `Base64`, `Base32`, `Base85`, `quoted-printable`, `UTF-8`, `UTF-16`, `UTF-32`, `US-ASCII`,
`ISO-8859-1`, `PEM` and `decimal`.

**Behaves differently.** `text()` of an HTTP exchange and a mail part know every charset of `Charset`. The natives were
renamed (`base64_text`, `utf16_encoded`, …): they take `bool` where they took a word for the order or the alphabet.

**Speed**, release build, 64 KB unless said, µs; the best of three runs, the three programs in turn.

| | Before | After | Python |
|---|---|---|---|
| Base64, write / read | 108 / 298 | 30 / 24 | 25 / 24 |
| Base64 of 32 bytes, write / read | 0.11 / 0.24 | 0.07 / 0.07 | 0.16 / 0.25 |
| Base32, write / read | 125 / 358 | 31 / 28 | 23 / 26 |
| Base85, write / read | 105 / 254 | 45 / 25 | 28 / 75 |
| hex, write / read | 58 / 382 | 25 / 29 | 3.4 / 46 |
| quoted-printable, write / read | 208 / 173 | 134 / 25 | 361 / 31 |
| UTF-16, write / read | 63 / 212 | 6.3 / 6.7 | 10 / 14 |
| Latin-1, write / read | 78 / 40 | 5.2 / 5.4 | 0.8 / 3.2 |
| UTF-8, write / read | 3.8 / 7.5 | 3.7 / 3.7 | 1.3 / 3.1 |
| UTF-8, Cyrillic, read | 106 | 37 | 51 |
| an integer of two bytes, write / read | 0.11 / 0.14 | 0.05 / 0.02 | 0.05 / 0.10 |

**Decided.**
- The codecs stay separate modules. One module of them all would add 2 ms to the start of every program that uses UTF-8
  (11.7 → 13.6 ms).
- One error for the domain; the name of the encoding is a string in it, so that a codec of a package can use it too.
- Decoders are strict. Only UTF-8 has `lenient()`, and only by that name.
- `Charset("utf-16")` is unknown: without a byte order mark nobody can tell the order. Windows-1252 is not ISO-8859-1.
- A decoder reads its input once; the native that finds the place of the fault is asked only after a refusal.

**In the runtime.** The codecs are `okkama-runtime-core/src/codec.rs`; `sparrow-core/src/host/native_encoding.rs` is their
only provider, and the PEM reader uses the same Base64.

**Tests.** Inline in all ten modules; OCS `L09.encoding.binary-numbers`, `charset-by-name`, `pem-blocks`, `one-error`,
`padding-and-lenient`. Benchmarks: `encoding-*`, `utf16-encode`, `latin1-decode`, `binary-*`, `byte-*`.

**Left for later.** For `fs`: `encoding` of `File` is a string with a list of its own, and could be a `Charset`. For `http` and
`mime`: `UnsupportedBodyCharset`, `UnsupportedMimeCharset` and `WordCharset` of `mime/word` could go. `crypto/x509` reads the
Base64 of its PEM itself, because it forgives white space.

## `digest`: #1720. Done 2026-12-26

**What was wrong.** Nine modules for one idea, two of them insides. MD5 and SHA-1 were computed in Okkama, block by block. A
short digest made two native states and two wrapper objects, and `hex()` was a second pass. `ReadDigest(…).digest()` but
`AsyncReadDigest(…).result()`; asked twice, both read the stream again and gave the digest of nothing more. BLAKE2 had six
lengths of the 64 it has. A keyed BLAKE2 stood with the plain digests and could not check a tag.

**API.**

| Was | Is |
|---|---|
| `digest/sha2`, `sha3`, `shake`, `blake2`, `legacy`, `read`, `state` | `digest` |
| `digest/host` `HostDigest` | gone; `runtime/digest` for std itself |
| `digest/blocks` `DigestBlocks64`, `DigestCompression64` | gone: they were the frame of MD5 and SHA-1 in Okkama |
| `Blake2b(length, origin)`, `Blake2s(length, origin)` | `Blake2b(origin, length)`, any length, the full one unless given |
| `Shake128(length, origin)`, up to 1 MiB | the same, up to 2,147,483,647 bytes |
| `Blake2bMac(key:, origin:)`, `Blake2sMac` in `digest/blake2` | `Blake2bMac(key, message)` in `crypto/blake2`, with `matches(tag)` |
| `ReadDigest(…).digest().hex()` | also `ReadDigest(…).hex()`, `bytes()` |
| `await AsyncReadDigest(…).result()` | `await AsyncReadDigest(…).digest()` |
| `read.continued(digest)` | `ReadDigest(source, digest)` |
| `InvalidShakeLength`, `InvalidBlake2Length`, a wrong key length | `InvalidArgument` |
| `DigestInputTooLong`, `InvalidDigestBlock`, `InvalidDigestPadding` | gone |

**Speed**, release build.

| | Before | After | Python |
|---|---|---|---|
| SHA-256 of a short text, hex | 0.57 µs | 0.28 µs | 0.31 µs |
| the same in two pieces | 0.70 µs | 0.55 µs | |
| SHA3-256 of a short text, hex | 0.63 µs | 0.39 µs | 0.52 µs |
| MD5 of a short text, hex | 2.2 µs | 0.31 µs | 0.33 µs |
| SHA-1 of a short text, hex | 12.6 µs | 0.24 µs | 0.30 µs |
| MD5, 64 KB | 1644 µs | 93 µs | 116 µs |
| SHA-1, 64 KB | 12,178 µs | 27 µs | 30 µs |

Long inputs to the other algorithms take what they took: SHA-256 0.44 to 0.46 ms for 1 MB. (Measured again on 2026-12-26 with
#1721: the first figures were taken on a loaded machine and were two to three times too high in every column.)

**Decided.**
- One object for an algorithm, not `Digest(algorithm, …)`: the name says what is computed, and a role takes any of them.
- A tag under a key belongs to `crypto`; `digest` knows no secrets and does not import `crypto`.
- `state(…)` keeps its name: `checksum` and `crypto/hmac` have it too.
- MD5 and SHA-1 come from the crates that the UUIDs and certificates use; `md-5` and `sha1` have one version now, and seven old
  crates left the build.

**Found on the way.** The profile build named `csv/input`, which #1714 removed: a release build would have stopped.
`okkama-rs/tools/pgo/test_build.py` checks the names on every change.

**Tests.** Inline; OCS `L09.digest.block-boundaries`: every algorithm at 13 lengths around its block, whole and in pieces, and
every BLAKE2 length, against Python's `hashlib`.

**Left for later.** For `http`: `runtime/crypto` `digest` is a second way to a digest, used by `http/digest` and
`http/cache_admission`.

## `diff`: #1719. Done 2026-12-26

**What was wrong.** Unusable for files: at most 512 lines a side, 4096 characters a line. Only lists of lines, so a text
without a last line feed looked like one with it. The header was always `left` and `right`, so `patch` and `git apply` could
not take the result. Three error enums for a computation that cannot fail. The indexes of an edit began with 0 and were
given for both sides, also where only one had the line.

**API.**

| Was | Is |
|---|---|
| `Diff(left: lines, right: lines)` | `Diff(before, after)`: two texts or two arrays of lines |
| | `from:` and `to:`, the names in the header; a tab after a name with spaces, as git writes it |
| `unified()`, `unified(context)`, 0 to 64 | the same, any number that is not negative |
| `contextual()`, `contextual(context)` | the same |
| `edits() is @DiffEdit`, `edit::Line::kind`, `text`, `left`, `right` | `lines() is @DiffLine`: `kept(text, before, after)`, `removed(text, before)`, `added(text, after)`, numbers from 1 |
| `ratio()` | the same |
| `InvalidDiff`, `DiffLimitExceeded`, `UnavailableDiff` | `InvalidArgument` for a negative context or a name of two lines |

**Behaves differently.** `\ No newline at end of file` is written. Where a block of added or removed lines can stand in
several places, it goes where it begins and ends with the least indent, so a new function is shown whole. In
`testing/check`, `TextEquals` has no bound on the text it compares; the message still ends at 8192 characters.

**Speed**, release build, µs, `unified()`; Python is `difflib.unified_diff`.

| | Before | After | Python |
|---|---|---|---|
| 5 lines | 2.7 | 1.5 | 8.6 |
| 100 lines, 10 changed | 33 | 13 | 113 |
| 500 lines, 50 changed | 148 | 54 | 1972 |
| 500 lines, all changed | 178 | 43 | 156 |
| 10,000 lines, 100 changed | refused | 909 | 86,525 |
| 10,000 lines, all changed | refused | 889 | 3300 |
| 100,000 lines, 10 changed | refused | 9616 | |

The worst case, 100,000 random lines a side of eight different ones, takes 0.55 s.

**Decided.**
- Myers' algorithm in linear space, shared with `okkama fmt --check`. Past 1024 changes in one stretch it settles for a good
  answer, as git does; below that the diff is a shortest one.
- A line is an enum, not an object: the numbers it has depend on what it is.
- A list of lines is a text whose every line ends with a line feed; a line feed inside a line makes two.

**Tests.** Inline; `okkama-runtime-core/src/lines.rs` (4000 random pairs against the definition of the longest common
subsequence); OCS `L09.diff.texts`. By hand: 5000 random pairs, each unified and context diff applied by a strict reader and
counted against a shortest one, and 250 with `git apply`. `patch` of macOS is no judge: it fails on the output of `diff`
itself for context diffs and for texts without a last line feed.

**Left for later.** Nothing.

## `debug`: #1717. Done 2026-12-26

**What was wrong.** An enum with data, `Maybe` above all, a range and an array of such values were `<native>`: the values a
program is debugged for. Every number of an array took a line of its own, so three numbers were five lines. There was no form
for a log but `runtime/debug.data_dump`, which refuses objects. An empty array was `@?`, a field that a constructor had not
set yet was an error, a float lost its last digits. The insides of the module, `render`, `array`, `map`, `object` and `more`,
were public actions. Each question about a value turned all of it into a second value first, at every level again.

**API.**

| Was | Is |
|---|---|
| `import "debug/dumper" take Dumper` | `import "debug" take Dump` |
| `Dumper(value).all()` | `Dump(value).string()` |
| | `Dump(value).line()`: the same on one line |
| `Dumper(value).max_depth(2).max_items(10)` | `Dump(value: value, depth: 2, items: 10)`; 8 and 100 unless given, `InvalidArgument` for a wrong one |
| `type()`, `kind()`, `size()`, `fields()` | the same |
| `render`, `array`, `map`, `object`, `more` | inside |
| `runtime/debug`: `data_leaf`, `data_keys`, `data_items` | gone; `data_text` writes the whole value |

**Behaves differently.** What fits in 80 columns is on one line; numbers fill their lines, each begins with the index of its
first. `type()` is the declared type: `@any` and `@string` where `@(int | string)` and `@?` were; `Maybe<int>` has its
argument, another generic enum does not, because the program does not keep it. `kind()` of a range is `range`. A byte is `7`
and not `byte(7)`. The interactive session shows its results with it.

**Speed**, release build, the best of five, the lower of two runs.

| | Before | After | Python 3 |
|---|---|---|---|
| 5000 objects of two fields, an object | 6594 ns | 555 ns | 5566 ns `pprint`, 999 ns `repr` (20,000 dataclasses) |
| one object of two fields | 5500 ns | 774 ns | |
| map of 5000, an entry | 3635 ns | 191 ns | |
| 20,000 numbers, a number | 1301 ns | 69 ns | |
| the first 10 of 20,000 numbers | 6.0 ms | 1.4 µs | |

**Decided.**
- The runtime writes the text in one walk over its own words, `sparrow-core/src/dump.rs`, and reads no more than it shows.
- `string()` and `line()` differ in line breaks only.
- `data_dump` stays the primitive of #965: literals of scalars, enums, arrays and maps; an object is refused and the message
  names `Dump`.
- Failing tests keep their form of a value, `Point(x: 1)`, as the source writes it (#756).

**Tests.** Inline; Rust tests of the 80th column, of a field not bound yet and of the refusals in `host/native_debug.rs`;
conformance `debug.dump`, whose expected text was made by hand. Benchmarks `dumper-shape`, `debug-dumper-work`. The patch for
0.12 (#1716) shows enums with data and ranges in the old `Dumper`.

## `db`: #1715. Done 2026-12-26

**What was wrong.** 18 modules; a program that read a row imported from six of them. A pool wanted an adapter of each driver,
and there were two pools: only one could prepare. About twenty error enums. A boolean was `flag` for SQLite and `boolean` for
PostgreSQL, so portable code could not read one; `int` and `integer`, `maybe` and `presence` did the same thing. A transaction
was begun, committed and rolled back by hand, and any error but the one caught left it open. Rows one at a time needed a
`Query(origin:, statement:)` or ended with an exception. Options had no defaults. Sessions, frames, pages and native cells were
public.

**API.** `db`, `db/sqlite`, `db/postgres`, `db/pool`; what a driver needs besides is in `db/internal/`.

| Was | Is |
|---|---|
| `db/value`, `db/statement`, `db/row`, `db/read`, `db/query`, `db/connection`, `db/transaction`, `db/prepared`, `db/error`, `db/acquisition` | `db` |
| `db/sqlite/backup`, `db/sqlite/blob`, `db/sqlite/script` | `db/sqlite` |
| `db/postgres/wire`, `db/postgres/auth` | `db/internal/postgres_wire`, `db/internal/postgres_auth` |
| `execution(Statement(text: sql, values: [a, b]))`, `execution(sql, [a, b])` | `execution(sql, a, b)`; a list is `values...`; `execution(statement)` |
| `Statement(text:, values:, limits:)`, `DbLimits` | `Statement(sql, a, b)`; the limits are fixed: 1 MiB of SQL, 1024 values |
| `Query(connection, statement).one()` | `connection.query(sql, a).one()`, `query(statement)`; on a connection, a transaction, a pool |
| `Query(prepared, [a])`, `prepared.rows([a])` | `prepared.query(a)` |
| `connection.rows(statement)` with `row()`, `RowsEnded` | `for await (await db.query(sql).rows()) -> row`; `DbRows.next()` is a `Maybe<Row>` |
| `QueryRows` | `DbRows` |
| `RowReading.row()`, `closed()` (a driver's side) | `batch()`: the next rows, none at the end; `connection.reading(statement)` |
| | `Committed(db, async (change is Transaction) is int { ... }).outcome()`: commits, or rolls back on any error |
| `transaction(TransactionOptions())` | `transaction()`; `TransactionOptions(isolation:, read_only:, deferrable:)`, each has a default |
| `PooledTransactions(lease).transaction(options)`, `prepared_transaction`, `Prepared(origin:, text:).statement()` | `transaction(options)`, `prepared(sql)`, of every connection, transaction and lease |
| `row.integer`, `row.floating`, `row.flag` | `row.int`, `row.float`, `row.boolean`; the same after `maybe(name)` |
| `row.presence(name)` | `row.has(name)`, and `row.maybe(name)` |
| `Row(columns:, values:)`, `DbColumns` | `Row(names:, values:)` |
| `row.value(name)` read through `ObservedDbValue` | `row.value(name).cell()`, a `DbCell` to `match`; `row.item(index)` |
| `DbValue` with `kind()` and `print(output)`, `DbValueKind`, `DbValueWriting`, `DbValueCapture`, `DbNativeValue` | `DbValue` with `cell() is DbCell` |
| `affected_rows()`, `affected_known()`, `Execution(n)` | `affected() is Maybe<int>` |
| `DbPool(origin: SqliteConnector(database), options:, clock:)`, `DbPreparedPool(origin: SqliteAcquiring(database), ...)`, the same for PostgreSQL | `DbPool(database)`, `DbPool(database, PoolOptions(maximum: 32))` |
| `DbConnecting.connection()` | `opened()`, as a database may give a connection of its own kind from `connection()` |
| `PoolOptions` with all five parts | each has a default: 0 to 10 connections, 10 minutes idle, 30 of age, 30 s to wait |
| | `pool.execution`, `pool.query`: one statement on a connection of its own |
| `SqliteTransactions(connection, mode)` | `SqliteOptions(transactions: SqliteTransactionMode.immediate)`; `connection.transaction(options, mode)` |
| `SqliteOptions` with all its parts | each has a default; `SqliteDatabase(path)` |
| `SqliteBackup(...).report()`, `BackupReport` | `connection.backup(target)`: the number of pages |
| `SqliteScript(connection).executions(text)` | `connection.script(text)`, `transaction.script(text)` |
| `OpenedSqliteBlob(connection, ...).blob()` | `connection.blob("table", "column", row)`, `transaction.blob(...)` |
| `PgTransport`, `PgCancelRoute` | `PostgresTransport(input:, output:, origin:, cancel:)` |
| `PostgresOptions` with all its parts | `PostgresOptions("shop")`, the rest has defaults |

| Error | Is |
|---|---|
| `DbFailure.detailed(kind, operation, code, message)` | `DbError.failed(kind, operation, code, message)` |
| `DbClosed`, `DbBusy`, `TransactionEnded`, `IndeterminateCommit` | `DbError.closed`, `busy`, `ended`, `indeterminate` |
| `NoRows`, `TooManyRows` | `DbError.no_rows`, `too_many_rows` |
| `QueryLimitExceeded.limit`, `DbBoundaryLimit.kind` | `DbError.over_limit(limit, what)` |
| `MissingColumn`, `AmbiguousColumn` | `DbError.missing_column(name)`, `ambiguous_column(name)` |
| `RowValueFailure.located`, `WrongDbValue` | `DbError.malformed(column, expected, found)` |
| `InvalidStatement`, `InvalidQueryLimit`, `InvalidRow`, `InvalidRowIndex`, `InvalidPoolOptions`, `InvalidSqliteOptions`, `InvalidSqliteBackup`, `InvalidPostgresOptions`, ... | `InvalidArgument` |
| `QueryCleanupFailure`, `InvalidDbValue`, `InvalidExecution`, `AffectedRowsUnknown`, `RowsEnded` | gone |

**Behaves differently.** `int` reads an integer of any size and a decimal without a fraction, `decimal` an integer or a text,
`float` an integer up to 2^53, `boolean` 0 and 1. The first eight rows of SQLite come with the opening of the query, so a
failure in them is thrown by `rows()` itself. When a read fails and closing the rows fails too, the failure of the read is the
answer. The bytes of all values of a statement have no limit of their own.

**Speed**, release build, ns an operation, best of several.

| SQLite in memory | Before | After | Python 3 `sqlite3` |
|---|---|---|---|
| `query(...).one()` | 18201 | 9029 | 1344 |
| insert of three values in a transaction | 7480 | 5786 | 820 |
| the same, prepared | 7144 | 5480 | |
| a row of 10,000, `all` | 1359 | 602 | 636 |
| a row of 10,000, one at a time | 1372 | 675 | 572 |
| a row of floats | 1428 | 558 | 631 |
| a row read with `maybe` | 1314 | 542 | |

| PostgreSQL 17.6 in Docker | Before | After |
|---|---|---|
| a row of 10,000, `all` | 1140 | 443 |
| a row of 10,000, one at a time | 1059 | 493 |
| a row of floats | 1272 | 393 |
| a row read with `maybe` | 1142 | 393 |
| `query(...).one()` | 300991 | 280781 |
| insert | 234387 | 223928 |

**Decided.**
- The work of SQLite stays on a thread of its own. The way there and back is what remains between `one()` and Python, which
  blocks its only thread.
- The value names of #188 (`DbInteger`, `DbText`, ...) stay.
- `rows()` is `async` and runs the statement, so that a refusal is thrown where the query is written and the object it gives
  owns its cursor in a field. An `Atomic` only names what it holds: rows opened later inside the object went back to the pool
  too early.
- `DbRowSource` is what a `Query` asks for its rows. `DbExecuting` cannot be it: a prepared statement runs one text only.
- `connection()` of a database gives its own connection (`script`, `blob`, `backup`), `opened()` of the role any.
- A DbValue is asked for its cell once, when the statement is made.

**Left for later.** Nothing.

## `csv`: #1714. Done 2026-12-25

**What was wrong.** `CsvRecords("a,b\n1,2\n")` was `InvalidCsv`: LF had to be named in a dialect, which then refused CRLF. The
byte order mark that spreadsheets write became a part of the first name. A stream, which holds one row at a time, stopped at
10,000 rows or 4 MiB; so did writing, at 10,000 rows. Rows were read by four objects with four sets of limits; a synchronous
stream was read with `row()` until `EndOfCsv`, knew no dialect and gave no records. Twelve error enums, none of which named a
line or a reason. Three separate scanners, one of them in two copies.

**API.**

| Was | Is |
|---|---|
| `csv/input`, `csv/stream` | `csv` |
| `CsvRecords(text)` | the same; `CsvRecords(bytes)`; `items()`, `names()`; `CsvRecords(origin:, names: [...])` for a text without names |
| `CsvRecords(origin: upload)` with `for await`, `next()` | `CsvReading(upload)` |
| `CsvStream(origin)`: `row()`, `next()`, `close()`, `closed()` | `CsvReading(origin)`: `for`, `for await`; `record.values()` is the row |
| `CsvStream(text:)` | `CsvRows(text)` |
| `CsvInput(reading).read()` | `CsvReading(reading)`, or `CsvRows(bytes).items()` |
| `CsvRows(text).map() -> row { row; }` | `CsvRows(text).items()` |
| `CsvString(rows, dialect).string()` | `Csv(rows, dialect).string()`, `bytes()`; `Csv().row("Ada", 36)` |
| `CsvRecord(fields: row).string()` | `Csv([row]).string()` |
| `CsvField(text).string()`, `size()`; `CsvDialect.encoded`, `decoded`, `size`, `symbol`, `record`; `CsvSymbol` | `Csv([[text]], dialect).string()`; the scanner is hidden |
| `CsvDialect(";", "'", "\n")` | `CsvDialect(delimiter: ";", quote: "'", line_ending: "\n")`, each has a default |
| `maximum_bytes`, `maximum_input`, `maximum_field`, `maximum_rows`, `maximum_columns` | `limits: CsvLimits(total_size:, rows:, row_size:, columns:, field_size:)`, in bytes |
| | `record.float`, `number`, `has`, `names`, `values`, `row`; `maybe(name).float()`, `number()`, `present()` |
| `CsvMaybeValue` | `CsvMaybeReader` |
| `InvalidCsv.at(offset)`; `InvalidUtf8` from a stream | `CsvError.invalid(offset, line, column, message)`, the offset in bytes |
| `CsvLimitExceeded.kind(kind)`, `CsvLimit`, `CsvByteLimitExceeded` | `CsvError.over_limit(line, message)` |
| `MissingCsvColumn.named`, `MissingCsvValue.at` | `CsvError.missing_column`, `CsvError.missing` |
| `InvalidCsvValue.at(row, column, value, expected)` | `CsvError.malformed(row, column, expected, value)`, the order of `SettingError` |
| `EmptyCsvRecord` | `CsvError.empty_row(row)` |
| `InvalidCsvDialect`, `InvalidCsvLimits` | `InvalidArgument` |
| `AsyncCsvOrigin.walked` | `InvalidState` |
| `EndOfCsv`, `ClosedCsvStream` | gone: the walk ends, and there is nothing to close |

**Behaves differently.** LF and CRLF end a line, both in one text; a CR alone is still wrong. A byte order mark at the start is
skipped. `CsvRecords` and `CsvReading` pass blank lines over, but count them in `row()`. `maybe` of an unknown column is
absent, as in `json`. `boolean` reads `TRUE` and `FALSE`. An unclosed quote is reported where it opens and not at the end. A
row of one empty field is written `""`. There is no default limit on rows or on the whole text; a row has 16 MiB, a field 1 MiB,
16,384 columns. What is written has no limits: it is the program's own.

**Speed**, release build, ns a row, 5000 rows of five fields, one of them quoted.

| | Before | After | Python 3 `csv` |
|---|---|---|---|
| write | 1575 | 106; 143 with `row()` | 473 |
| rows | 934 | 198; 185 with `items()` | 475 |
| records, one field read by name | 1086 | 219 | 944 |
| a stream | 1454 | 248 | |

**Decided.**
- A native parser, `sparrow-core/src/csv.rs`, for texts and streams alike, confirmed by the owner (2026-12-25). #13 had
  moved CSV to Okkama (2026-11-22) because that was within 1.5 times of the native code of the time. That Okkama code took
  934 ns for a row of the table above. The fastest form found in Okkama since, by splitting strings, takes 198 ns a row to
  169 of this parser without quotes, and 472 to 176 with one quoted field, before any check of the text, its limits or its
  places: past the 1.5 of #13.
- A table keeps the text once and the bounds of its fields; a record reads its field when asked. A record therefore keeps the
  text of its table, or of its 64 KiB of a stream.
- What can be walked again is `Iterating` (`CsvRecords`, `CsvRows`); a stream is a `Batching`, `CsvReading`.
- A quote inside an unquoted field stays a mistake, as RFC 4180 has it.
- Nothing is done about cells that a spreadsheet would take for formulas: only the program knows who opens the file.

**Left for later.** `strings/parse` `Number.float()` reads no exponent.

## `crypto/x509`: #1712. Done 2026-12-25

**What was wrong.** To ask whether a certificate is good for a host took five modules, an OID written by hand and four objects
made only to be given to a fifth. The names of a certificate were three levels of objects deep. Twelve error enums. A
certificate file went through `PemBlock`. Four modules of HTTP, the mail and Postgres each chose between a DNS and an IP
identity. Below, the runtime wrote what it had read as JSON with hex inside, and read that JSON again at every question; the
roots of the system were read, checked and written twice; and every TLS connection checked the signatures of all 120 to 150
roots of the system to use one.

**API.**

| Was | Is |
|---|---|
| `crypto/x509/certificate`, `name`, `trust`, `value` | `crypto/x509` |
| `ParsedCertificate(der).certificate()` | `Certificate(der)`, `Certificate(pem)` |
| `der()` | `bytes()`; `pem()` |
| `validity().starts()`, `ends()`; `CertificateValidity` | `starts()`, `ends()` |
| `names().dns()`, `names().ips()`; `CertificateNames` | `names()`, `addresses()`, arrays |
| `subject().relative_names().first().attributes().first().value()` | `subject().common_name()`, a `Maybe` |
| `DistinguishedName`, `RelativeDistinguishedName` | `CertificateName`: `common_name()`, `values(oid)`, `string()`, `groups()` |
| `NameAttribute(identifier:, value:)`, `identifier()` | `CertificateNameAttribute(oid, value)`, `oid()` |
| `extensions().items()`; `CertificateExtensions` | `extensions()`, an array |
| `extensions().extension(oid)`, `MissingCertificateExtension` | `extension(oid)`, a `Maybe` |
| `extensions().critical()` | `extensions()` and `critical()` of each |
| `extensions().constraints().authority()` | `authority()` |
| `constraints().limited()`, `maximum_depth()`, `MissingCertificateDepth` | `path_limit()`, a `Maybe` |
| `extensions().key_usages()`, `purposes()` | `key_usages()`, `purposes()` |
| `CertificateExtension.identifier()` | `oid()` |
| `CertificatePurpose("1.3.6.1.5.5.7.3.1")` | `CertificatePurpose.server`; an enum with `other(oid)` |
| `PemTrustStore(pem)` | `TrustedCertificates(pem)` |
| `TrustStore.certificates()`: `Sequencing<Certificate>` | `@Certificate`; the same in `CertificateChain` |
| | `CertificateChain(pem)`, `leaf()` |
| `DnsCertificateIdentity(HostName(h))`, `IpCertificateIdentity(address)`, the role `CertificateIdentity` | the object `CertificateIdentity(text)`, or of a `HostName` or an `IpAddress` |
| `VerifiedCertificateChain(chain:, trust:, host:, at:, purpose:)`, `path()` | `VerifiedCertificateChain(chain, "example.com", trust, purpose, at)`, the last three have defaults; `certificates()` |
| `CertificateVerificationFailed.because(CertificateFailure.x)` | `CertificateError.x`; `invalid_name`, `invalid_purpose`, `invalid_signature` are `wrong_name`, `wrong_purpose`, `wrong_signature` |
| `CertificateFailureCode(message).failure()` | `CertificateRefusal(failure).error()` |
| `InvalidCertificate`, `InvalidDistinguishedName`, `InvalidTrustStore` | `CertificateError.invalid(reason)` |
| `CertificateLimitExceeded`, `TrustStoreLimitExceeded` | `CertificateError.over_limit(reason)` |
| `CertificateBackendUnavailable`, `UnsupportedCertificateName`, `UnsupportedCertificatePurpose` | `CertificateError.unsupported(reason)` |
| `SystemTrustUnavailable` | `CertificateError.no_system_roots(reason)` |
| `ParsedPublicKey.spki()` of `crypto/key` | `bytes()`, and `pem()`: it is a `PublicKey` |

**Behaves differently.** The rule that a chain breaks is in the error itself, not only in its cause. A name made by a program
is taken as it is; its OIDs were checked. A verified chain is checked once.

**Speed**, release build, µs, one P-256 certificate; the system is macOS with 120 to 150 roots.

| | Before | After |
|---|---|---|
| read a certificate, PEM; DER | 40.9; 21.3 | 9.3; 2.3 |
| the common name of the subject | 7.1 | 2.3 |
| the end of its validity | 6.4 | 0.05 |
| its DNS names | 7.1 | 1.9 |
| all its extensions; one | 11.2; 8.6 | 5.1; 5.1 |
| key usages; purposes; the public key | 6.6; 8.1; 6.2 | 2.0; 2.2; 1.7 |
| check a chain against one authority | 153 | 102 |
| read the roots of the system | 15 350 | 1 220 |
| check a server's chain against roots already read, as every TLS connection does | 9 060 | 390 |

**Decided.**
- A certificate is its bytes: the runtime reads them again at every question instead of keeping a record of them.
- `Certificate(pem)` refuses a text with several certificates; a file with a chain is a `CertificateChain`.
- `names()` are the DNS names of subjectAltName only. The common name is not a host name, and browsers stopped reading it as
  one.
- `SystemTrustStore` reads the roots at every `certificates()`, because the system may change them; a client that holds a
  `TlsClientPolicy` has read them once.
- `at` is a moment and not a clock: a check is about one moment.

**Left for later.** A TLS server that asks its clients for certificates: a client is checked for a host too, which few of them
name. `encoding/pem` reads its text into characters, for `encoding`. The choice between a name and an address of a URL is still
made in four modules of `http`, for `url`.

## `crypto`: #1711. Done 2026-12-25

`crypto/x509` is #1712 and has an entry of its own.

**What was wrong.** To encrypt one text a program needed four modules and a nonce, which it had to draw, never repeat, and
store beside the message: the one mistake that breaks AES-GCM was left to the caller. Every object took its hash first and
its entropy last without defaults. Three enums named the same hashes. A key of a PEM file went through `PemBlock`,
`SecretBytes` and a curve given again. `JwtHmacKey`, `JwtRsaKey`, `JwtEcdsaKey` and `JwtEd25519Key` took the algorithm beside
the key, which could contradict it. Thirteen error enums. The entropy given to RSA was read and thrown away.

**API.**

| Was | Is |
|---|---|
| `crypto/secret`, `crypto/nonce` (the entropy), `crypto/constant_time`, `crypto/error` | `crypto` |
| `crypto/aead`, `aes_gcm`, `chacha20_poly1305`, `nonce` (`CounterNonce`) | `crypto/cipher` |
| `crypto/ed25519`, `ecdsa`, `rsa`, `key_format` | `crypto/key` |
| `secret.export_bytes()`, `ExportedSecret(secret).bytes()` | `secret.bytes()`; `text()` |
| `SecretBytes(SystemEntropy().bytes(32))` | `SecretBytes(32)` |
| | `secret.matches("text")` |
| `RandomNonce(entropy: e, size: 12).bytes()` | nothing to do, or `e.bytes(12)` |
| `AesGcm(key).sealed(nonce, aad, message)` | `AesGcm(key).sealed(message, context)`: the nonce is in front |
| the same, for a protocol | `AesGcm(key, nonce).sealed(message, context)`: the bytes are the old ones |
| `opened(nonce, aad, sealed)`, `opened_text` | `opened(sealed, context)`, `opened_text` |
| role `Sealing`; `algorithm()` of a cipher | role `Cipher`; gone |
| `HmacHash`, `KdfHash`, `RsaHash` | `SecureHash` |
| `Hmac(hash:, key:, origin:)` | `Hmac(key, message)`, `Hmac(key, message, hash)`; `matches` takes hex too |
| `HkdfSecret(hash, input, salt, info, length)` | `Hkdf(input, info, salt, size, hash)`; info is text or bytes |
| `Pbkdf2Secret(hash, password, salt, iterations, length)` | `Pbkdf2(password, salt, rounds, size, hash)` |
| `PasswordHash(password:, policy:, entropy:)` | `PasswordHash("…")`, `PasswordHash("…", policy, entropy)` |
| `PasswordCheck(stored:, password:)` | `PasswordCheck(stored, "…")`; `outdated()` has a default |
| `Argon2Policy(memory_kib:, …)`, `parameters()`, `arguments()` | `Argon2Policy(memory:, …)`, `string()` |
| `Ed25519PrivateKey(seed:)`, `(entropy:)` | `Ed25519PrivateKey(secret)`, `()`, `(pem)`; the secret is a seed or a document |
| `EcdsaPrivateKey(curve:, pkcs8:)`, `EcdsaPublicKey(curve:, spki:)` | `EcdsaPrivateKey(pem)`, `EcdsaPublicKey(pem)`, or the document: the curve is read from it |
| `RsaPrivateKey(bits:, entropy:)`, the `entropy:` of PSS and OAEP | `RsaPrivateKey(bits)`; gone |
| `PrivateKeyPem(pkcs8:).string()`, `PublicKeyPem(key:).string()` | `key.pem()` |
| `KeyAlgorithmName(oid)` | `ParsedPrivateKey(pem).algorithm()` |
| | `algorithm()` of every key that signs: `SignatureAlgorithm` |
| `X25519PrivateKey(entropy:)`, `raw()` | `X25519PrivateKey()`, `bytes()` |
| `JwtHmacKey(algorithm:, secret:, id:)` | `JwtKey(secret, id, hash)` |
| `JwtRsaKey`, `JwtEcdsaKey`, `JwtEd25519Key` with `signing:` or `verifying:` | `JwtKey(key, id)` |
| `JwtAlgorithm`, `JwtAlgorithmName` | `key.algorithm()`, a string |
| `JwtKeys.key(id)` | `JwtKeys.get(id)` |
| `InvalidJwt`, `JwtAlgorithmMismatch`, `JwtSignatureMismatch`, `JwtExpired`, `JwtNotYetValid`, `JwtAudienceMismatch`, `JwtIssuerMismatch`, `JwtUnknownKey` | `JwtError.invalid`, `wrong_algorithm`, `wrong_signature`, `expired`, `not_yet_valid`, `wrong_audience`, `wrong_issuer`, `unknown_key` |
| `InvalidJwtKey`; `JwtKeyCannotSign` | `InvalidArgument`; `InvalidState` |
| `InvalidCryptoInput`, `AuthenticationFailed`, `CryptoUnavailable` | `CryptoError.invalid`, `authentication_failed`, `unsupported` |
| `SecretLimit`; `SecretClosed` | `InvalidArgument`; `InvalidState` |
| `HostOperation`, `DecimalArgument` | `crypto/internal/host` |

**Behaves differently.** An RSA key of a PEM file signs and checks by PKCS #1 v1.5 with SHA-256; it was refused as a key
without a scheme. The signature of a token is checked once, its times at every question. New: PS256, PS384 and PS512; HKDF
and PBKDF2 over SHA-224 and SHA-3.

**Speed**, release build, µs. Most of it is the host's, and stays as it was.

| | Before | After | Python |
|---|---|---|---|
| HMAC of a text | 0.64 | 0.63 | 1.41 |
| seal a text with AES-GCM | 1.03 | 0.98 | |
| open it | 1.08 | 1.04 | |
| seal 100 KB with AES-GCM | 58 | 61 | |
| sign with Ed25519; check | 21.6; 33.1 | 21.8; 33.0 | |
| sign with P-256; check | 88.7; 42.3 | 87.2; 41.3 | |
| sign with RSA-2048 | 718 | 707 | |
| HKDF | 1.23 | 1.17 | |
| hash a password | 13 880 | 13 535 | |
| make an HS256 token | 5.1 | 5.1 | |
| check it, one question | 5.7 | 6.2 | |
| check it, two questions | 11.4 | 6.2 | |

A token is checked once and the result kept: that costs 0.4 µs and saves a whole check at the second question.

**Decided.**
- The nonce is the cipher's business. It stands in front, 12 or 24 bytes, as other libraries write it. The host writes it
  there (`aead-seal-front:`), so nothing is copied twice.
- A context is called so and not `aad`; it comes last, because most messages have none.
- A key knows its algorithm and a token cannot choose. That is why `JwtKey` takes no name of an algorithm.
- `JwtError.expired(at)` has seconds since 1970, as the token does: an error cannot carry an `Instant`.
- ECDSA stays deterministic, on RustCrypto (#943).
- `internal/host` has the operations over the host; `digest` uses them too.

**Left for later.** Argon2 takes 14 ms on the thread of the program, so a login holds up a server's worker for that long. A
reader of JWKS (RFC 7517). `db/postgres/auth` derives the salted password twice, for `db`.

## `config`: #1709. Done 2026-12-25

**What was wrong.** To read a port from a file and the environment one had to know `SettingKey`, `EnvironmentBinding`,
`SettingSource`, `SettingSourceKind` and `LayeredSettings`, from five modules. The same setting could be read through
`Settings`, `ScalarSetting` and `ScalarSettingOr`. A required setting gave a `Maybe`. A failure did not say which file or
variable the bad value came from. INI had a document, a writer role, a content role and an object to make a string, and
ten error enums. Every lookup searched a sorted index by comparing arrays of segments.

**API.**

| Was | Is |
|---|---|
| `config/key`, `config/source`, `config/value` | `config` |
| `SettingKey("server", "port")`, `SettingKeyFromString(text, ".")` | `"server.port"` |
| `SettingEntry(key, [value], source)` | `Setting(key, value, source)`; value is a text, int, float, bool or `@string` |
| `SettingSource(kind:, name:)`, `SettingSourceKind` | a string: `"app.toml"`, `"$APP_PORT"`, `"--port"`, `"default"` |
| role `SettingReading` | role `SettingSource`: `entries() is @Setting` |
| `LayeredSettings(a, b)`, `SettingOverlay` | `Settings(a, b)`; the later wins |
| `settings.int(name)` gives `Maybe<int>` | `settings.int(name)`, or `settings.maybe(name).int()` |
| `bool(name)`, `texts(name)`, `membership(key)` | `boolean(name)`, `list(name)`, `has(name)` |
| `ScalarSetting(settings, key).text()` | `settings.text(name)` |
| `ScalarSettingOr(settings, key, "x").text()` | `settings.maybe(name).text() else "x"` |
| | `settings.get("server")`: the settings below a name |
| `EnvironmentSettings(environment:, names: [EnvironmentBinding(…)], source:)` | `EnvironmentSettings(["APP_PORT": "server.port"])` |
| | `EnvironmentSettings("APP_")`: `APP_SERVER__PORT` is `server.port` |
| `TomlSettings(ParsedToml(text).root(), source)`; JSON and INI alike | `TomlSettings(text, "app.toml")`; a parsed document too |
| `ParsedIni(text).document()`, `document.section(name)`, `section.value(name)`, `membership` | `root()`, `get(name)`, `text(name)`, `has` |
| | `int`, `float`, `boolean`, `maybe` of an INI section; `IniEntry(name, 8080)` |
| `IniString(document).string()`, `print(to)`, roles `IniContent`, `IniWriting` | `document.string()` |
| `Option(name, key: SettingKey(…))` in `cli` | `Option(name, key: "server.port")`; `key()` is a string |
| `MissingSetting`, `DuplicateSetting`, `MalformedSetting`, `NonScalarSetting`, `InvalidSettingKey`, `InvalidSettingDocument` | `SettingError.missing`, `duplicate`, `malformed`, `malformed`, `invalid_key`, `invalid` and `unsupported` |
| `InvalidIni`, `MissingIniSection`, `MissingIniEntry`, `DuplicateIniSection`, `DuplicateIniEntry` | `IniError.invalid`, `missing_section`, `missing`, `duplicate_section`, `duplicate` |
| `SettingLimitExceeded` and the limits of INI with their errors | gone |

**Behaves differently.** Sources are read at the first question, once. A JSON `null` is no setting; it was the text "null".
INI entries before the first section belong to the section `""`; they were an error. The writer quotes a value only when it
would be read back as another. An error in a document has its line and column.

**Speed**, release build, µs.

| | Before | After | Python |
|---|---|---|---|
| parse an INI file of 100 entries | 71 | 53 | 263 |
| parse an INI file of 10 000 entries | 5428 | 4118 | 21 766 |
| write an INI file of 100 entries | 84 | 38 | 83 |
| find an INI entry | 0.34 | 0.13 | |
| settings of a TOML text, 100 | 178 | 75 | |
| settings of a JSON text, 100 | 212 | 100 | |
| settings of an INI text, 100 | 172 | 68 | |
| two layers of 100 | 200 | 173 | |
| read a setting | 1.20 | 0.11 | |
| ask for one that is absent | 0.57 | 0.04 | |

**Decided.**
- A key is one string with dots. A segment that holds a dot itself cannot be written, and nobody needed one.
- A source is a string to show to a person. Nothing asked for its kind.
- A required setting is the plain read and a missing one is an error with the key: the words are those of `json` and `toml`.
- The limits are gone: a program reads its own configuration, and the text is in memory already.
- `Setting` is a source too, so a default needs no object around it.

**Found on the way.** #1710, `reduce` from a name bound to `[:]` was seven times as slow as from `[:]`: a patch for 0.12.4.

## `compression`: #1708. Done 2026-12-25

**What was wrong.** Text had to be encoded and decoded by the caller. A codec by hand was a machine of six actions whose
output was a `Reading` to be read with a guessed limit. Two roles differed in one action, so everything over them existed
twice. Nothing wrote through a codec, so a `.tar.gz` could only be made in memory. Four enums. A `.gz` file of several
streams was "damaged". Inflating took 3.4 times as long as in Python.

**API.** The five formats have the same four objects, here gzip.

| Was | Is |
|---|---|
| `compression/state`, `compression/read` | `compression` |
| `GzipCompressed(Utf8Encoded(text).bytes())` | `GzipCompressed(text)`; bytes as before |
| `GzipDecompressed(origin:, limit:)`, the limit required | `GzipDecompressed(packed)`, 1 GiB unless told; `text()` beside `bytes()` |
| roles `Compressing`, `Decompressing` | role `Coding` |
| `codec.write(piece)`, then `codec.output().bytes(n)` | `codec.write(piece)` gives the bytes |
| `codec.finish()`, then `codec.output().bytes(n)` | `codec.finish()` gives the last bytes |
| `finished()`, `close()`, `closed()` of a codec | gone: a codec holds only memory |
| `CompressedReading(origin:, compressor:)`, `DecompressedReading(origin:, decompressor:)` | `CodedReading(origin, codec, portion)` |
| | `CodedWriting(sink, codec)`; `close()` writes the end, the sink stays open |
| `CompressionOutput`, `DecompressionBudget` | gone: they were insides |
| `CompressionLimitExceeded.maximum(n)` | `CompressionError.over_limit(n)` |
| `InvalidCompressedData.because(reason)` | `CompressionError.damaged(reason)` |
| `UnsupportedCompression.format(name)` | `CompressionError.unsupported(name)` |
| `InvalidCompressionLimit.maximum(n)` | `InvalidArgument` |
| | `CompressionError.not_text` |

`remainder()` of a decompressor stays.

**Behaves differently.** Gzip streams and zstd frames that follow one another are read as one; the limit is for all of them.
What follows and is neither is damage in `GzipDecompressed` and the `remainder()` of a decompressor. After a failure and
after `finish()` a codec throws `InvalidState`; the runtime keeps count of it.

**Speed**, release build, 883 KB of log lines and a JSON text of 85 bytes, µs.

| | Before | After | Python |
|---|---|---|---|
| gunzip | 1099 | 460 | 320 |
| gunzip through a stream | 1382 | 550 | |
| gunzip, 85 bytes | 4.0 | 1.5 | 1.4 |
| gzip | 9033 | 9056 | 8365 |
| gzip through a stream | 9807 | 9192 | |
| gzip, 85 bytes | 5.8 | 5.8 | 4.0 |

zstd and Brotli as before.

**Decided.**
- `zlib-rs` inflates, `miniz_oxide` deflates. At level 6 both deflate in the same time, and `miniz_oxide` makes 119 KB where
  `zlib-rs` makes 146 KB.
- One `CodedReading`, not a reading for each direction: the codec's name says the direction.
- The default limit is the one `archive` has for an entry.
- `CodedWriting.flush()` sends on what the sink holds. The codec has no flush of its own: nobody needed it yet.

**Left for later.** For `http`: `GzipEncodedBody`, `GzipDecodedBody` and the two of Brotli are one object with a codec.

## `compare`: #1707. Done 2026-12-25

**What was wrong.** A descending order that keeps equal items in place, and an order by two keys, had to be written as an
object each time. The module had no tests and its comment did not mention `<`.

**API.** `Comparing<T>` and `Order` are as they were. New:

| Was | Is |
|---|---|
| an object with `order` of its own | `Descending(key)`: the reverse order; `key()` |
| an object with `order` of its own, or two sorts | `Keys(first, second)`: the second decides between equal first ones; nests |

**Speed**, release build, 10 000 items by two keys, ms.

| | By hand | `Keys` | Python |
|---|---|---|---|
| two integers, the second descending | 3.1 | 0.5 | 2.7 |
| a text and a descending integer | 6.4 | 2.2 | 3.8 |

**Decisions.** The runtime sorts by such keys itself when they are made of numbers and texts; with a key that has an
`order` of its own the actions run. In an `order` action of an object in std two keys stay a plain `if`: `Keys` would make
two objects for every comparison (4.3 ms against 3.1). `Pair` is not `Comparing`: it takes types without an order.

**Left for the modules' own turn.** Many places in `http`, `mail`, `i18n`, `config` and `message` write
`a.order(b) == Order.equal`, `!= Order.greater` and the like where `==` or `<=` says it.

## `collections`: #1702, with #1698, #1703, #1704. Done 2026-12-25

**What was wrong.** A set compared a value with every other one, and `addition()` wrapped the set in one more object, so ten
additions were ten sets deep. Counting was linear in the number of different words. `Heap` could not be walked. `Deque`
made six helper objects an operation. Views over views asked their source twice for every position they skipped: sixteen
nested `Filtered` over a hundred numbers took 310 ms (#1704, fixed for 0.12.3 too). `SortedBy` ran an action for every
comparison of two integers. Four enums said "empty".

**API.**

| Was | Is |
|---|---|
| `set.addition(x)`, `set.difference(x)` | `set + x`, `set - x`, of the same type; gone from the role `Set<T>` |
| `OrderedSet` of any values | `OrderedSet` of map keys; `LinearSet` for the rest, arrays among them |
| `SetWith`, `SetWithout`, `DistinctList` | `set + x`, `set - x`, `LinearSet` |
| `AbsentFrom(set).membership`, `DifferentFrom(x).comparison` | a closure |
| `KeyedFrequencies(xs)`, a walk in key order | `Frequencies(xs)`, `counts()` is the map in key order |
| `Frequencies` of any values | `Frequencies` of map keys; `LinearFrequencies` for the rest |
| | `common()`: the most frequent first |
| `heap.top()`, `remainder()`, `addition(x)` | `heap.first()`, `tail()`, `heap + x`; `for heap -> x` in ascending order |
| `Heap(root:, size:)`, `HeapRepresenting`, `KeyedSet(entries:)`, `Deque(front:, back:, size:)` | gone: they showed the insides |
| `EmptyListAccess.operation(name)`, `EmptyDequeAccess.operation(name)` | `EmptySequence.empty` |
| `EnumerationOverflow` | gone: integers have no largest one |
| `Chained(origins: parts)` | `Chained(header, rows, footer)`; for a collection of parts `Flattened(parts)` |
| `collections/views` `Flattened` | `collections/combining` |
| `Sliced(origin:, start:, stop:, step:)` | `step` is 1 when left out |
| `Mapped(origin: xs, mapping: f)` and the other views by name only | `Mapped(xs, f)` too |

**Behaves differently.** `Mapped` computes an item when it is read, once, not when the walk comes to it. `Chunked` and
`Windowed` read their source once instead of twice, and nothing past the arrays asked for. `Cycled`, `Combinations`,
`Permutations` and `CartesianProduct` take any collection, not only an indexed one. `Modes` of `statistics` needs values
that can be map keys; for others `LinearFrequencies(values).common()`.

**Speed**, release build, ns an item at 10 000 items.

| | Before | After | Python |
|---|---|---|---|
| `Heap`: take all | 650 | 59 | 207 |
| `KeyedSet`: make | 617 | 101 | 10 |
| `KeyedSet`: ask | 366 | 80 | 16 |
| `OrderedSet` of 100 different | 326 | 62 | 9 |
| `Frequencies` of 100 different | 301 | 60 | 16 |
| `SortedBy` an integer | 311 | 27 | 82 |
| `Deque`: two in, one out | 726 | 83 | 38 |
| `Deque`: walk | 79 | 32 | 12 |
| `Filtered` | 29 | 17 | 41 |
| `Dropped` | 35 | 6 | 2 |
| `Sliced`, step 3 | 52 | 24 | 6 |
| `Pairwise` | 36 | 21 | 27 |
| `Enumerated` | 22 | 13 | 34 |
| `Combinations` of 20 by 3, a result | 304 | 87 | 36 |
| `Permutations` of 7, a result | 419 | 156 | 46 |
| `CartesianProduct` of 20 × 20 × 20, a result | 98 | 65 | 37 |

`Sorted`, `Mapped`, `Taken`, `Zipped` and `Reversed` are as fast as they were; `Windowed` takes 100 instead of 85 and a
binary search 237 instead of 215.

**Decided.**
- Two names and not one for keys and other values: a program cannot choose by type, and a set that is quietly linear is
  the trap this work removed. `LinearSet` says what it costs.
- `Set<T>` has no `+`: the role would have to name the type of the answer. Hold an `OrderedSet<T>` to change it.
- `Union` and the other sets of two sets are views and have no `+`: gather them first, `OrderedSet(either) + x`.
- `Deque` keeps `prefix` and `suffix`: `+` would not say which end. `List` has no index on purpose, and `Deque.item` walks.
- A heap is its sorted beginning and a leftist tree of what was added later: draining runs no comparison.
- Keys of `SortedBy` with a natural order are compared by the runtime (`intrinsics.rs` `key_parts`; since #1932 by
  the fields the compiler reads from `order`, so names are free to change).
- `Chained` takes its parts one by one and `Flattened` a collection of them: `@@T` cannot be unpacked into `...Iterating<T>`.
- A view never reads past the last item it gives (#1700) and takes every position of its source once (#1704).

**Tests.** Inline in every module; `t/op/sort-keys.ok` (every natural order against the same keys compared by an action);
conformance `L09.collections.*`. Benchmarks `bench/micro/std/collections-*`, `heap-top`, `deque-ends`, `keyed-set`.

**Left for later.** Maps with small integer keys: 60–100 ns an entry against 10–16 in Python, in the engine and not in std.
`MailFlags` of `mail/mailbox` keeps `addition` and `difference`, `Headers` and `Environment` too: with their modules.

## `cli`: #1695. Done 2026-12-25

**What was wrong.** `todo done --help` answered "missing required operand: ID". Every program declared its help, read
`ProcessArguments().strings()` and put the refusal together by hand, with the path of the subcommand if it knew it. An
operand could not be read by its name. Six enums. More than 1024 files stopped the program with `SettingLimitExceeded`
(#1694, fixed for 0.12.3), more than 4096 were refused. Usage broke lines inside words.

**API.**

| Was | Is |
|---|---|
| `cli/command` | `cli`; `cli/arguments` stays, for raw arguments |
| `command.invocation(ProcessArguments().strings())` | `command.invocation()`; `invocation(arguments)` for a given list |
| `Flag(name: "help", short: "h")`, `call.flag("help")`, `command.usage(program: …)` | every command answers `--help` and `-h`: `CliFailure.help(usage)` |
| `CliFailure.detailed(index, token, message)` | `CliFailure.mistake(report, index)`, the report ready to print |
| `call.operands()[0]` | `call.text("ID")`, `int`, `float`, `bool`, `texts` take operands too |
| | `call.mistake("top", "expected 0 or more")`, the program's own refusal; `call.usage()` |
| `usage(program:, width:)`, `completion(program:, shell:)` | `usage(width)`, `completion(shell)`; the name is the command's |
| `InvalidCommandSyntax`, `UndeclaredCliName`, `InvalidHelpWidth` | `InvalidArgument` |
| `InvalidArgumentEncoding.located`, `ArgumentLimitExceeded.exceeded` | `ArgumentFailure.encoding(index, offset)`, `ArgumentFailure.limit` |
| `Invocation(command:, path:, settings:)` | `Invocation(command:, arguments:)` |

**Behaves differently.** `ProcessArguments()` has no limits unless they are given. A declared `help` is `InvalidArgument`;
a declared letter `h` is the command's own. An option of a subcommand may repeat one of the command above it, and the
later value wins. Two declarations with one settings key are refused by `settings()`, not when the command is made. A
repeated operand that was not given has no entry in `settings()`, so it no longer hides the configuration. Usage has two
columns, the letter first, wrapped at words. Messages say "unknown option", "given twice", "a command is missing".

**Speed**, release build.

| | Before | After | Python |
|---|---|---|---|
| read four arguments | 3.7 µs | 2.0 µs | |
| read six and convert two | 4.3 µs | 2.5 µs | |
| usage and completion of a bare command | 15.5 µs | 15.1 µs | |
| a whole program (`bench/startup/cli.ok`) | 6.7 ms | 5.8 ms | 28.5 ms |
| an empty program | 4.3 ms | | |

One pass, linear: 150 ns an argument at 100 000. The bytecode of a small tool is 41 KB instead of 69.

**Decided.**
- Help is a failure, not a `bool` on `Invocation`: a program that forgets the `bool` runs the command it was asked about.
- The text is in the failure and the program prints it. `cli` writes nothing and ends no process: a command is data.
- An error enum cannot hold an object, so the report is a string beside the index; the token is `arguments[index]`.
- `-n5` stays refused: `-interface` with a letter `i` would silently read `nterface` (#1403).
- Each spelling has an action of its own, so a run compiles only what its arguments use (#1404).

**Left for later.** For `config`: the limits of `SettingEntry` and `Settings`; `SettingOverlay` is a tree for a handful of
keys. For `terminal`: `WrappedDisplay` breaks words; `cli` has its own `CliText`.

## `checksum`: #1691. Done 2026-12-25

**What was wrong.** Three modules for three objects and a role. Text had to be encoded by the caller, only an integer came
out, a stream needed a loop, and a wrong initial value had an enum of its own. The bytes were copied for every call.

**API.**

| Was | Is |
|---|---|
| `checksum/crc`, `checksum/adler32`, `checksum/state` | `checksum` |
| `Crc32(Utf8Encoded(text).bytes())` | `Crc32(text)`; `state(text)` too, and in `Adler32` and `Crc16Ccitt` |
| | `bytes()`, the highest first; `hex()` |
| | each does `Digesting`: `ReadDigest(origin: file, digest: Crc32())` |
| `InvalidChecksumInitial.detailed(initial, maximum)` | `InvalidArgument` |

`Crc32(origin:, initial:)`, `Crc16Ccitt(initial)`, `Adler32(…)`, `state(bytes)`, `checksum()` and `Checksumming` stay.

**Speed**, release build.

| | Before | After | Python |
|---|---|---|---|
| `Crc32`, 16 bytes | 127 ns | 28 ns | 84 ns |
| `Crc16Ccitt`, 16 bytes | 163 ns | 45 ns | 94 ns |
| `Adler32`, 16 bytes | 110 ns | 20 ns | 59 ns |
| `Crc32`, 1 MB | 25 µs | 12 µs | 27 µs |
| `Crc16Ccitt`, 1 MB | 2561 µs | 261 µs | 2183 µs |
| `Adler32`, 1 MB | 328 µs | 74 µs | 61 µs |

`checksum()` is counted once an object.

**Decided.**
- `state(more)` keeps its name: it is the name in `digest`, and an object is both. A better name would be for both, with
  `digest`.
- `Crc16Ccitt` has no default initial value: the variants differ in nothing else.
- `bytes()` has the highest byte first, as PNG, zlib and XMODEM write it. ZIP and gzip write the lowest first, by hand.

**Left for later.** For `digest`: `ReadDigest(…).digest()` is a `Digesting`, so the integer of a stream's checksum is not at
hand, only `hex()` and `bytes()`; `AsyncReadDigest` calls the same action `result()`.

## `cell`: #1690. Done 2026-12-25

**What was wrong.** Nothing in `Cell`: reading and replacing its value takes 1 to 2 ns, a Python variable 21. What it is
used for was slow in one case: `all.replace(all.value() + bytes)` copied all the bytes at every step. That was the engine,
and `data = data + part` without a cell was the same.

**API.** Unchanged.

**Speed**, release build, ns for one step of two bytes. The other rows are the same loop over other values, unchanged.

| | Before, 10 000 steps | Before, 100 000 | After, 10 000 | After, 100 000 | Python, 100 000 |
|---|---|---|---|---|---|
| `@byte` | 470 | 6979 | 41 | 26 | 19 |
| `@int` | 52 | 41 | | | 17 |
| `string` | 25 | 9 | | | 37 |

Reading a byte tests one more bit of the header. A loop that compares every byte takes 1.65 ns instead of 1.58; reading
by index and `map` did not change.

**Decided.**
- No `update(action)`: `count.update((n is int) is int { n + 1; })` is longer than `count.replace(count.value() + 1)`, and
  `Cell<T>` knows nothing of `+`.

**Left for later.** For `collections`: `map + [key: value]` takes about 1 µs a step with the text of the key; Python 98 ns.

## `cbor`: #1689. Done 2026-12-25

**What was wrong.** The module follows `json` and differed from it without a reason: no reads by key in one step, no place
in the errors, other names for the same things. An entry with an integer key, which is all COSE and CWT have, took no
scalar.

**API.**

| Was | Is |
|---|---|
| `order.get("id").int()` | `order.int("id")`; also `text`, `float`, `rat`, `boolean`, `bytes`, `list`, with a text or an integer key; `get` stays |
| `CborEntry(1, Cbor(-7))` | `CborEntry(1, -7)`, and every other scalar |
| `CborError.wrong_kind(expected, actual)` | `wrong_kind(pointer, expected, actual)` |
| `missing_key(key)`, `missing_index(index, size)` | `missing(pointer)` |
| `unrepresentable(value)` | `unrepresentable(pointer, value)` |
| `repeated_key(key)`, building a map | `duplicate_key(key)` |
| `duplicate_key(offset)`, decoding | `duplicate_key_at(offset)` |
| `invalid_limit(name, amount)` | `InvalidArgument` |
| `CborMaybeReader.items()` | `list()`; new `maybe(int)` |
| | `Cbor.pointer()` |

**Speed**, release build, ns.

| | Before | After | `json` |
|---|---|---|---|
| an integer by its key | 220 | 59 | 55 |
| a text by its key | 230 | 73 | 63 |
| `int()` of a value | 50 | 45 | |
| a map of two entries | 858 | 814 | 463 |
| decode an order of eight values | 380 | 400 | 833 |
| encode it | 80 | 80 | 188 |

The runtime has `cbor_member_int`, `_float`, `_text`, `_boolean` and `cbor_pointer`; a repeated key is searched for once,
and again only for the message.

**Found on the way:** `Json.maybe(name)` searched the whole document at every read, 650 µs for an order of 2000 (#1687, a fix
of 0.12.3 too).

**Decided.**
- The pointer is found when an error or `pointer()` asks for it, never at a read. A key that is no text stands in it in
  diagnostic notation; a tag is no step.
- `missing` carries no size: the place says it.
- `Cbor([1, 2, 3])` of scalars came with #1778, as in `json`; `Cbor(@byte)` is a byte string.

## `calendar`: #1685. Done 2026-12-25

**What was wrong.** A month needed three objects: `YearMonth` for its numbers, `MonthDates` for its dates, `CalendarMonth`
for its rows. There was no next month, no "is this date in it", no text, and no way from a date to its ISO week, which is
the usual question. Three enums said "no such date". The rows computed every date through its day number.

**API.**

| Was | Is |
|---|---|
| `YearMonth(year: 2026, month: 8)` | `Month(2026, 8)`, `Month(date)` |
| `MonthDates(origin: month)` | `month` itself: `for month -> date`, `size()`, `first()`, `last()`, `item(i)` |
| `CalendarMonth(origin: month, first_weekday: Weekday.monday)` | `month.weeks()`, `month.weeks(Weekday.sunday)`, a `@Week` |
| `CalendarWeek(start)`, seven days from `start` | `Week(date)`, the Monday week around `date`; `Week(date, first)`; the old meaning is `Week(date, date.weekday())` |
| `InvalidYearMonth`, `InvalidCalendarMonth`, `InvalidIsoWeek` | `InvalidDate` of `time/date` |
| | `Month.shifted(n)`, `Week.shifted(n)`, `IsoWeek.shifted(n)`, `contains(date)`, `string()` |
| | `IsoWeek(date)`; `IsoWeek` walks its dates; `Year(date)`; `Year` walks its months |

`Year(2028).leap()`, `IsoWeek(2026, 53)` and the capability `Calendar` (`year`, `month`, `week`) stay.

**Speed**, release build, ns, with Python 3 doing the same.

| | Before | After | Python |
|---|---|---|---|
| walk the dates of a month | 1037 | 580 | 3045 |
| walk the rows of a month | 58995 | 1539 | 5493 |
| `IsoWeek(year, week).first()` | 720 | 60 | 123 |

A week makes its dates from its first one and the length of the month, not seven times from a day number. Whole division
is one machine operation since #1686: `GregorianDay.date()` of `time/date` went from 583 ns to 49 (Python 114).

**Decided.**
- A week that would leave years 1 to 9999 is refused as a whole, so `weeks()` of 9999-12 and `Week` of 9999-12-31 are
  `InvalidDate`, as before.
- `Week` and `IsoWeek` are two objects: a week that begins on Sunday has no ISO number.
- Text is ISO 8601: `2026-08`, `2026-W33`; a week is its first and last day, `2026-08-10/2026-08-16`.

**Left for later.** For `time/date`: the leap rule and the length of a month are written there and here; `Weekday` has no
number.

## `async`: #1679. Done 2026-12-25

**What was wrong.** Starting many futures that wait for one `Event`, and cancelling many waiters of an `Event`, `Lock`,
`Semaphore` or `Channel`, was quadratic. A collector needed an array with a declared type and a named argument, and its
results came back as `Sequencing<T>`, so `values[0]` was not possible. `Within` and `Before` asked for a clock at every
call. A selection and the completions had to be walked by hand with `loop` and `try`. Six enums said "wrong argument".

**API.**

| Was | Is |
|---|---|
| `let pending is @Future<int> = [a, b]; AllFutures(origins: pending)` | `AllFutures(a, b)`; an array is spread: `AllFutures(pending...)`; `origins:` stays for any `Sequencing` |
| the same for `Raced`, `FirstSuccessful`, `FutureCompletions` | `Raced(a, b)`, `FirstSuccessful(a, b)`, `FutureCompletions(a, b)` |
| `AllFutures.results() is Sequencing<T>`, `values.item(1)` | `results() is @T`, `values[1]` |
| `loop { last if stream.remaining_count() == 0; let done = await stream.completion(); … }` | `for await FutureCompletions(a, b) -> done { … }` (new action `next()`) |
| `SelectedReceiving(receivers: [a.receiving(), b.receiving()])` | `SelectedReceiving(a.receiving(), b.receiving())`; `receivers:` stays |
| `loop` with `try { await selected.item() } catch ChannelClosed` | `for await selected -> message { … }` (new action `next()`) |
| `Within(origin:, limit:, clock: SystemClock())`, the same for `Before` | `Within(origin:, limit:)`, `Before(origin:, deadline:)`; `clock:` only for a clock of one's own |
| `InvalidChannelCapacity.capacity(n)`, `EmptyChannelSelection`, `DuplicateChannelReceiver`, `InvalidPermitCount.permits(n)`, `InvalidPartyCount.parties(n)` | `InvalidArgument` with the reason |
| `ConcurrentChannelSelection` | `InvalidState` with the reason |

`ChannelClosed`, `NoFutures`, `TimedOut`, `BrokenBarrier`, `AtomicClosed` and `FinishedFutureGroup` stay: programs catch them.

**Behaves differently.** A channel capacity over 2^31 - 1 is `InvalidArgument`; it was a runtime failure nobody could catch
by type.

**Speed**, release build, ns per task. Everything is linear now.

| | Before | After |
|---|---|---|
| start in a group, all waiting for one `Event`, 5 000 tasks | 568 | 305 |
| the same, 40 000 | 3895 | 274 |
| the same, 80 000 | 7463 | 195 |
| cancel 40 000 waiters of an `Event` | 7641 | 301 |
| cancel 40 000 waiters of a `Lock` | 28042 | 262 |
| cancel 40 000 waiters of a `Channel` | 28330 | 370 |

At 40 000 tasks, ns per task against Python's asyncio: all 610 / 2910, first of many 618 / 3287, in order of completion
810 / 3626, lock 959 / 2725, semaphore 1050 / 3300, channel 333 / 1192. The small benchmarks (`bench/micro/std/async-*`)
did not change.

The work is in the runtime: a group finds its child by an index once it has more than 32 (`Group` in
`sparrow-core/src/primitives.rs`), a waiter leaves its queue from the end it is likely to be at, and waiting for an event
does not search the queue for itself.

**Decided.**
- The futures come one by one or spread. A bare array, `AllFutures(pending)`, is refused: `...Future<T>` takes futures.
- `next()` exists beside `item()` and `completion()`: `for await` walks, the others take one step and throw at the end.
- `AllFutures` of nothing is an empty array; the others throw `NoFutures`.
- No `try_send`, `try_receive` or `closed()` on channels, as before.
- The other std modules keep `origins:` and `clock:` until their own turn; both forms are right.

**Found on the way.** A generic object was not inferred when a constructor's default was left out: #1681, fixed in 0.12.3.

**Tests.** Inline in the ten modules; `sparrow-core` (`group_tests`, `selection_tests`, `tests/all_futures.spa`, which
checks that the results keep their resources until the owning scope ends); OCS L08.

**Left for later.** For `time`: `Duration(seconds: 5.rat())` should take an `int`; with it, every timeout gets shorter.

## `archive`: #1675, with #1674. Done 2026-12-25

**What was wrong.** TAR and ZIP had two unrelated APIs; a file took three wrappers; an entry read from TAR gave its bytes
only to a visitor of six actions; 13 error enums. The check for a repeated path made TAR quadratic. An archive made by `tar`
on macOS was refused ("invalid UTF-8": binary attributes), and so was any made with `tar -C dir -c .` (names with `./`).

**API.**

| Was | Is |
|---|---|
| `archive/entry`, `/limits`, `/metadata`, `/path`, `/stream` | one module `archive`; `archive/tar` and `archive/zip` stay |
| `ArchiveFile(path: ArchivePath("a"), metadata: m, text: "x")` | `ArchiveFile("a", "x")`, metadata optional; `bytes:` for bytes (was `data:`) |
| `ArchiveDirectory(path:, metadata:)`, `ArchiveFifo(path:, metadata:)` | `ArchiveDirectory("docs")`, `ArchiveFifo("pipe")` |
| `ArchiveSymbolicLink`, `ArchiveHardLink` | `ArchiveLink("latest", "v2")`; `kind: ArchiveKind.hard_link` |
| `ArchiveEntryKind` | `ArchiveKind` |
| `ArchiveEntryVisitor`, `entry.accept(visitor)` | `entry.kind()`, `size()`, `bytes()`, `text()`, `target()`, `device()` on every entry |
| `entry.path() is ArchivePath` | `entry.path() is string`; `ArchivePath(text)` checks and takes a path apart |
| `ArchiveMetadata(modified:, comment:)`, both required | everything has a default |
| `metadata.modification() is LocalDateTime`, `ArchiveModificationFromEpoch` | `metadata.modified() is Instant` |
| `MissingArchiveMode`, `MissingArchiveOwnership` thrown | `mode()` and `owner()` are `Maybe` |
| `ArchiveOwnership(user:, group:, user_identity:, group_identity:)` | `ArchiveOwner(user:, group:, user_id:, group_id:)`, all with defaults |
| `ArchiveLimits(entries, entry_size, total_size, path_length)`, all required | all with defaults, and `extensions`, `extensions_size` (were arguments of `ParsedTar`) |
| `ArchiveBudget.entered / expanded / completed`, `entries_remaining` and the like | `admitted(path, size)`, `extended(size)`; `entries()`, `size()` say what was admitted |
| `limits.path(name) is ArchivePath` | `limits.path(name) is string`, `""` for the directory the archive was made from |
| `ParsedTar(origin:, limits:).entries()` | `ParsedTar(bytes)`; `entries()`, `get(path)`, `has(path)` |
| `ZipArchive(bytes).entries()` read an archive | `ParsedZip(bytes)` reads, with the same actions; `ZipArchive(entry, …).bytes()` makes one, as `TarArchive` does |
| `await zip_entry.bytes(limit:)` | `entry.bytes()`; the bound is `ArchiveLimits(entry_size:)` |
| `ZipEntry.method()`, `compressed_size()` | `ParsedZip.method(path)`, `compressed_size(path)` |
| `ZipCompression(ZipMethod.deflated, 9)`, `ZipArchiveEntry` | `ZipCompression.smallest`, `stored`, `deflated(9)` |
| `ZipMethod.bzip2`, `lzma`, `zstandard` (nothing could use them) | `ZipMethod.other(code)` |
| `zip.add(name:, bytes:)`; `tar.write(entry)`, `tar.finish()` | `add(entry)` and `close()` in both; role `ArchiveWriting` |
| `TarReading.entry()`, `finished()`, `EndOfArchive`, role `ReadingArchive` | `for TarReading(input) -> entry { … }` |
| 13 enums (`InvalidTar`, `InvalidZip`, `UnsafeArchivePath`, …) | `ArchiveError`; a wrong constructor argument is `InvalidArgument` |
| | new in `fs/stat`: `PermissionMode.bits()` |

**Behaves differently.** Names lose a leading `./` and a directory its `/`; binary attributes of macOS are skipped. ZIP
entries carry a mode, a time, a comment and symbolic links. An unsafe target of a link is refused when `target()` is asked,
not with the whole archive. An encrypted ZIP entry is listed and refused when its content is asked for.

**Speed**, release build, ms. Entries of 15 bytes; TAR before was quadratic.

| | Before | After | Python |
|---|---|---|---|
| TAR write, 4000 entries | 415 | 24 | 59 |
| TAR read, 4000 entries | 318 | 15 | 46 |
| ZIP write, 4000 entries | 65 | 29 | 42 |
| ZIP list, 4000 entries | 10 | 9 | 8 |
| ZIP write, one file of 9 MB | 133 | 8 | 19.5 |
| ZIP read, one file of 9 MB | 94 | 11 | 1.8 |
| CRC-32, 9 MB | 67 | 0.35 | 0.25 |
| deflate, 9 MB | 56 | 8 | 19 |
| inflate, 9 MB | 39 | 7 | 1.9 |

The last three come from the runtime (#1674): bytes went into and out of the shared natives as one value per byte. They are
one copy of memory now (`Array::packed` in `okkama-runtime-core/src/heap.rs`, `native_origin.rs`), and **every** native of
`okkama-runtime-core` with an `@byte` gains by it: compression, checksums, digests, HPACK, split JSON.

**Decided.**
- An entry is a role with every question on it, not one object per kind that has to be cast.
- The default time is 1980-01-01, so that the same entries always make the same bytes.
- `close()` ends an archive in both formats; after a failed write it does not, so half an archive never looks whole.
- All protections stay: unsafe paths, repeated paths, limits, overlaps, bombs, checksums.

**Tests.** Inline in the three modules: archives made by Python (PAX, GNU, ZIP, ZIP64), round trips, every refusal, archives
cut at every byte, limits one by one, a failing sink. By hand: `tar`, `bsdtar`, `zip`, `unzip -t`, `zipinfo` and Python's
`tarfile` and `zipfile`, both ways. Benchmarks: `bench/micro/std/archive-*`, `tar-round-trip`, `zip-round-trip`.

**Left for later.** For `checksum`: CRC-16 (31 ms against 19 in Python for 9 MB) and Adler-32 (3.6 against 0.5). For
`compression`: inflate is still slower than Python's.
