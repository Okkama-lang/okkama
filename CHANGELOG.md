# Changelog

All notable changes to Okkama. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/)
and versions follow [Semantic Versioning](https://semver.org/). A release version lives in
`okkama-rs/Cargo.toml` and in the `vX.Y.Z` tag.

## [Unreleased]

### Language

- Single backticks interpolate expressions from left to right (#1811). Write
  `` `Order {id:06} costs {price:>10.2f}` `` for a padded ID and a fixed-point
  price. Double literal braces. Format specifications are checked at compile
  time. Decimal rounding stays exact. The editor understands expressions
  inside substitutions. Double quotes, raw fences and runtime patterns with
  `Formatted` retain their meanings.
- SPB 24 combines whole division and string formatting. Rebuild existing `.spb` files.

- **Breaking (#1807)** Declare a view (formerly “capability”) with `shows` instead of `cap` in both positions.
  Change only the declaration keyword. Types, acquisition and reads still use
  `Customer::BusinessCard`, `customer::BusinessCard` and `card::full_name`.
  Both `shows()` and `cap()` remain valid action names.

  ```diff
   object Customer {
       has name is string;
  -    cap BusinessCard {
  +    shows BusinessCard {
           full_name is string { name; }
       }
   }
  -cap Customer::Persistence {
  +shows Customer::Persistence {
       stored_name is string { Customer::name; }
   }
  ```

- Objects with no constructor accept named fields. Any explicit constructor disables this form (#1795).
- An object action can return `^Self` with the current type arguments (#1797).
- Successor updates support `+=`, `-=` and `*=`. They read the original field even after a staged write (#1798).
- Group delegated signatures with `by store { count() is int; reset() is void; }` (#1800).
- Select fields from a view once, in order, with optional aliases, e.g. `let (:id as key, :name) = card;` (#1803).
- Positional arguments may precede named arguments on actions and full constructors. A call such as
  `payment.send(amount, currency: code)` evaluates arguments in source order, then omitted defaults (#1805).
- **Action delegation (#1794).** Replace `uses` with `by` after the signature, e.g. `close() is void by origin;`.
  The old spelling is a syntax error. Both words remain available as identifiers.

- **Collection metaoperators are written in brackets: `[+] xs` replaces `@+ xs` (#1661).** `[+] [-] [*] [/] [%] [&]
  [|] [^]` fold a flat array or an integer range into `Maybe<T>`; `[<] [<=] [>] [>=]` compare adjacent elements into
  a `bool`: `[+] prices else 0`, `if [<=] versions { … }`. Only the spelling changes: meaning, precedence, the lazy
  `else` and speed are those of 0.12. Breaking: `@+ xs` (0.12.1) and `xs[+]` (0.12.0) are errors; the message and its
  quick fix give the new form. `[ + ] xs`, an unsupported operator (`[==] xs`) and a missing collection have messages
  of their own. Arrays such as `[-1]`, indexing, selections, patterns and `@int` types are unaffected.
- Flat keyed object actions: `text(=> "hello", name is string) is string { ... }`.
  A family has one key type (`string`, `int`, `char`, `bool` or payload-free enum)
  and one result type. Visible consts select the same canonical values as literals;
  optional declaration-only `as name` binds a local constant. Calls select one
  direct method before ordinary argument checking, without a hidden key argument.
  Formatting, documentation and editor tools show flat signatures (#1629).
- A default value that calls its own action, directly or through another action, is a compile error at the default instead of a compiler crash (#1638).

### Standard library

- **POP3 connects, signs in and gives messages (#1820).** `mail/pop3` is the whole client. It speaks TLS on 995 unless another
  `security` is given, signs in with a `MailLogin` or a `MailToken`, and has no limit on the size of a mailbox.

  | Before | Now |
  |---|---|
  | A program opened TCP and TLS and sent CAPA, STLS, USER and PASS itself | `await PopConnecting(host:, login: MailLogin("ada", "secret")).session()` |
  | `PopSession(input, output, owner, capabilities, [], PopReplyLimits(), PopListingLimits())` | `PopSession(input, output, owner, capabilities)` |
  | `await session.mailbox().messages()`, `session.messages()` | `await session.messages()` |
  | `entry.number().number()`, `entry.size()`, `entry.identified()`, `entry.identifier().string()` | `listed::Listed::number`, `::size`, `::identifier` (a `Maybe<string>`) |
  | `await mailbox.message(number)`, `.bytes(number)` | `await session.message(listed)`, `.bytes(listed)`; `PopMessage(3)` stands for a number |
  | `await mailbox.preview(number, lines)`, bytes; `PreviewedPopMail` | `await session.preview(listed, lines)`, a `MailMessage` |
  | `await mailbox.delete(number)` | `await session.remove(listed, other)` |
  | `PopDeleteReset(session).reset()` | `await session.reset()` |
  | `state.size()`, `state::Mailbox::count` | `state::Mailbox::size`, `state::Mailbox::count` of `PopState` |
  | `capabilities.features().membership(PopFeature.top)` | `capabilities.has("TOP")`, `parameters("EXPIRE")`, `mechanisms()` |
  | `PopCommandRejected`, `PopSessionClosed`, `InvalidPopReply`, `InvalidPopData` and three more | `PopError`: `rejected(step, code, text)`, `malformed`, `disconnected`, `timed_out`, `missing`, `closed` |

  `mail/pop3_session`, `mail/pop3_reply` and `mail/pop3_reading` are gone.

- **Mailboxes on disk are lists of messages with flags, those of other programs too (#1819).** `Maildir` and `Mbox` take a path,
  do the same things (the role `MailKeeping`) and have no limits. A message is read from the disk when it is asked for.

  | Before | Now |
  |---|---|
  | `SystemFlag(SystemMailFlag.seen)`, `KeywordFlag("$Work")` | `MailFlag.seen`, `MailFlag.keyword("$Work")` of `mail/flags` |
  | `flags.membership(flag)`, `flags.addition(flag)`, `flags.difference(flag)` | `flag in flags`, `flags + flag`, `flags - flag`; `flags.string()`, `MailFlags("\\Seen $Work")` |
  | `Maildir(Path("Mail/inbox"), limits)` | `Maildir("Mail/inbox")` |
  | `StoredMail`, `stored::Mail::identifier`, `stored.flags()` | `KeptMail`, `kept::Kept::identifier`, `kept::Kept::flags`; `kept.bytes()` |
  | `box.add(message)`, which gave nothing | `box.add(message)`, `box.add(message, flags)` give the `KeptMail` |
  | `ChangedMaildirFlags(origin: box, identifier: id, flags: flags).mail()` | `box.flag(kept, flags)` |
  | `box.remove(id)` | `box.remove(kept, other)`; `box.message(id)` finds one |
  | `Mbox(path).session()`, `session.add(MboxRecord(separator: MboxSeparator("From …"), message: message))` | `Mbox("archive.mbox").add(message)` |
  | `session.remove(id)`, `session.messages()` | `box.remove(kept)`, `box.messages()`, `box.flag(kept, flags)` |
  | `MboxArchive(record)`, `MboxRecord(separator:, message:)` | `MboxArchive(message, other)`; `MboxRecord(message)`, `MboxRecord(message, "From …", flags)` |
  | `record.separator().string()` | `record::Record::separator`, `record::Record::flags` |
  | `InvalidMailbox`, `MissingStoredMail`, `MboxConflict`, `InvalidMbox`, `InvalidMailFlag` and six more | `MailError.missing`, `MailError.locked`, `MailError.malformed`; `InvalidArgument` for a wrong flag; `FileError` |

  `mail/mbox_store` is gone: `Mbox` is in `mail/mbox`. Neither leaves a lock file behind: a Maildir needs none, and an mbox has
  `<path>.lock`, which other mail programs know, while it is changed. A message is on the disk for good when `add` ends.

- **A mail is sent in one call to the people it names, with a password or a token (#1816).**

  ```okkama
  import "mail/login" take MailLogin;
  import "mail/smtp" take SmtpConnecting;

  let sending = SmtpConnecting(host: "smtp.example.test", login: MailLogin("ada", "secret"));
  let submission = await sending.submission(message);      // everyone in To, Cc and Bcc; Bcc itself is not sent
  submission.complete();                                   // every recipient was accepted
  ```

  | Was | Is |
  |---|---|
  | `import "mail/smtp_session"`, `"mail/smtp"`, `"mail/smtp_reading"` | `import "mail/smtp"` |
  | `session()`, `submission(message:, sender:, recipients: [...])`, `quit()` | `submission(message)` of `SmtpConnecting`; the same of a session, for several messages |
  | `recipients: ["a@x.test", "b@x.test"]` | `submission(message, sender: "…", recipients: "a@x.test, b@x.test")`, for others than the message names |
  | `credentials: SmtpCredentials(user:, password: SecretBytes("secret"))` | `login: MailLogin("ada", "secret")`, also for servers with `LOGIN` only; `MailToken("ada@example.test", token)` for OAuth (`XOAUTH2`) |
  | `SmtpSecurity.implicit_tls` with `port: 465` | `MailSecurity.implicit_tls` in `mail/login`; the port is the usual one of the security |
  | `capabilities().features().membership(SmtpFeature.start_tls)` | `capabilities().has("STARTTLS")` |
  | `has_maximum_size()`, `maximum_size()`, `extensions()` | `maximum_size()` is a `Maybe<int>`, `names()`, `parameters(name)` |
  | `SmtpFailure`, `InvalidSmtpReply`, `SmtpLimitExceeded`, `InvalidSmtpEnvelope`, `InvalidSmtpData`, `MissingSmtpExtension`, `InvalidSmtpCapabilities`, `MissingSmtpSize` | `SmtpError`: `.rejected(step, code, text)`, `.unexpected`, `.malformed`, `.disconnected`, `.timed_out`, `.uncertain`, `.missing(extension)`, `.too_large(size, limit)`, `.closed` |
  | `SmtpReply(code: 250, lines: ["a", "b"])`, `SmtpReplyDecoder`, `SmtpReplyReading` | `SmtpReply(250, "a", "b")`, `SmtpReply(bytes)` |
  | `PreparedSmtpData(origin:, capabilities:)` | `SmtpData(message)` with `bytes()`, `size()`, `eight_bit()`, `binary()` |
  | — | the role `MailSending`: a test gives a fake in place of a server |

  With a server that has `PIPELINING` the sender and all recipients go in one round trip instead of one each. Replies are read as
  servers write them: text in any language, long lines, `AUTH=`, a repeated extension. A mail with LF at the ends of its lines is sent
  with CRLF. Forty kilobytes are made ready in 55 µs instead of 350.
- **A mail is written with files and copies, and answers with its subject, people, date and text (#1815).**

  ```okkama
  import "mail/message" take MailMessage, ParsedMail;
  import "mime/part" take Attachment, MimePart, Multipart;

  let message = MailMessage(
      from: "Ada <ada@example.test>",
      to: "Grace <grace@example.test>, alan@example.test",
      cc: "office@example.test",
      subject: "Menu",
      content: Multipart("mixed", MimePart("See the menu."), Attachment("menu.pdf", bytes))
  );

  let mail = ParsedMail(message.bytes()).message();
  mail.subject();                                          // "Menu"
  mail.addresses("From")[0].name();                        // "Ada"
  mail.text() else "";                                     // "See the menu."
  mail.attachments()[0].filename() else "";                // "menu.pdf"
  ```

  | Was | Is |
  |---|---|
  | `MailMessage(from:, to: ["a@x.test", "b@x.test"], subject:, text:)` | `MailMessage(from:, to: "a@x.test, b@x.test", subject:, text:)`; an array is `to: people.join(", ")` |
  | — | `cc:`, `bcc:`, `reply_to:`; `content:` in place of `text:` for HTML, files and parts; names and subjects in any language |
  | `DecodedWords(mail.headers().text("Subject")).string()` | `mail.subject()` |
  | — | `mail.addresses("From")`, `mail.text()`, `mail.html()`, `mail.attachments()` |
  | `ParsedMailDate(mail.headers().text("Date")).date_time()` | `mail.date()` is a `Maybe<MailDate>`; `MailDate(text)` in `mail/date`, with `instant()`, `date_time()`, `offset_known()` |
  | — | `MailAddress("Ada <ada@example.test>")`, `MailAddress(name:, address:)`, `MailAddresses("a@x.test, b@x.test")` in `mail/address` |
  | `DeliveredMail(message).bytes()` | `(message - "Bcc" - "Resent-Bcc").bytes()` |
  | — | `message + field`, `message - "Bcc"`, `message.replaced(field)` |
  | `InvalidMail.located(offset, reason)` | `MailError.malformed(what, offset, reason)` in `mail/error` |

  Addresses and dates are read as mail has them: groups, comments, old time zones, a wrong day of the week. A date is read in 1.4 µs
  instead of 3.1 and written in 0.6 instead of 1.9.
- **A mail is a text, files and parts, read when they are asked for (#1793).**

  ```okkama
  import "mime/part" take Attachment, MimePart, Multipart, ParsedMime;

  let mail = Multipart("mixed", MimePart("See the menu."), Attachment("menu.pdf", bytes)).part();
  mail.bytes();                                            // types, encodings and the boundary are chosen

  let read = ParsedMime(mail.bytes()).part();
  read.parts()[0].text();                                  // "See the menu."
  for read.leaves() -> part {
      part.filename() else "a text";
      part.content();                                      // decoded
  }
  ```

  | Was | Is |
  |---|---|
  | `MimePart(headers:, body: TextBody(origin:, charset:))`, `BinaryBody(bytes)` | `MimePart("Hello")`, `MimePart(page, "text/html")`, `MimePart(bytes, "image/png")`, `Attachment(name, bytes)`, `MimePart(headers, bytes)` |
  | `MultipartBody(subtype:, boundary:, parts:)`, then a `MimePart` with the same boundary in its header | `Multipart("mixed", a, b)`; `Multipart(subtype:, parts:, boundary:, preamble:, epilogue:)` |
  | `part.body().bytes()`, `ParsedMime(bytes).node().children()`, `MimeContent(part)`, `MimeMetadata(headers)` | `part.content()`, `part.text()`, `part.parts()`, `part.leaves()`, `part.type()`, `part.encoding()`, `part.disposition()`, `part.filename()` |
  | `part.headers(headers:, bounds:)` | `part + field`, `part - "Bcc"`, `part.replaced(field)`, `part.headed(headers)` |
  | `MediaType(type:, subtype:, parameters: MimeParameters(MimeParameter(…)))`, `parameters().first("charset")` | `MediaType("text/html", ["charset": "utf-8"])`, `parameter("charset")` is a `Maybe`, `parameters()` is a map; the same of `ContentDisposition` |
  | `StandardMediaTypes()`, `MappedMediaTypes(entries:, fallback:)`, `SystemMediaTypes(fallback:, files:)`, `EmptyMediaTypes()` | `MediaTypes()`, `types + ["okk": "text/x-okkama"]`, `MediaTypes(File("/etc/mime.types").text())`, `MediaTypes([:])` |
  | `types.type(path)` throws `UnknownMediaType` | `types.type(path)` and `types.type("menu.pdf")` are a `Maybe<MediaType>`, also in a `MediaIdentifying` of your own |
  | `EncodedWord(text, charset, maximum)`, `ParsedEncodedWord(text, offset)` | `EncodedWord(text)`, `DecodedWords(text)`, which never fails |
  | `TransferEncodedBody(source, encoding)`, `TransferDecodedBody(source, encoding)` | `TransferEncoded(bytes, encoding)`, `TransferDecoded(bytes, encoding)` |
  | `MimeLimits(header_bytes:, line_bytes:, parts:, depth:, body_bytes:)`, `MediaTypeLimits`, `MediaTypeFileLimits` | `MimeLimits(bytes:, header_bytes:, parts:, levels:)`, each with a default |
  | `InvalidMime`, `InvalidMediaType`, `MimeLimitFailure`, `UnsupportedMimeCharset` and others | `MimeError.malformed(what, offset, reason)`, `.charset(name)`, `.too_many(what)` |
  | `MailMessage(headers, TextBody(…))`, `message.body()`, `message.limits()` | `MailMessage(headers, MimePart("Hello"))` or a `Multipart`, `message.part().text()` |

  A part that was read is written exactly as it came, which signatures need, and a broken attachment no longer hides the rest of the
  mail. A mail of 41 KB with a photo is read in 12 µs instead of 3.3 ms and written in 0.17 ms instead of 3.5; Python takes 0.57 and
  0.43. A text that is sent in SMTP may end without a line break.
- **The fields of a mail are asked by name, and a head is read from bytes (#1792).**

  ```okkama
  import "message/header" take MessageHead, MessageHeader, MessageHeaders;

  let fields = MessageHeaders(MessageHeader("Subject", "Hello"), MessageHeader("To", "grace@example.test"));
  fields.text("subject");                                  // "Hello"
  fields.maybe("Cc").text() else "nobody";
  let sent = fields + MessageHeader("Cc", "alan@example.test") - "Bcc";
  sent.bytes();                                            // as they are sent, long lines folded

  let head = MessageHead(message);                         // up to the empty line
  head.headers().text("Subject");
  message.slice(head.end(), message.size());               // the body
  ```

  | Was | Is |
  |---|---|
  | `MessageHeader(name: MessageHeaderName("To"), value: to)` | `MessageHeader("To", to)` |
  | `headers.first(name)`, `membership(name)`, `entries()`, `addition(field)` | `text(name)`, `has(name)`, `items()`, `headers + field` |
  | — | `maybe(name).text()`, `headers - "Bcc"`, `replaced(field)`, `field.named("bcc")`, `field.lowercase()` |
  | `MessageHeaders(entries: fields, maximum_entries: 50)` | `MessageHeaders(fields, limit: 50)` |
  | `RenderedMessageHeaders(headers).bytes()`, `RenderedMessageHeaders(origin:, maximum_bytes:)` | `headers.bytes()`, `headers.bytes(limit)` |
  | `InvalidMessageHeader`, `MissingMessageHeader`, `MessageHeaderLimitExceeded` | `MessageError.field(name, offset, reason)`, `.missing_field(name)`, `.too_many(what)` |

  A message whose lines end with LF, as in files of Unix, is read too, and so is one without a body. A field is made in 0.4 µs instead
  of 2.9 and found in 0.08 instead of 1.
- **`Decimal` is written as people write it, has operators, and is ten times faster (#1791).**

  ```okkama
  import "math/decimal" take Decimal, Rounding;

  let price = Decimal("19.99");
  (price * 3 + Decimal("0.10")).string();                                // "60.07"; it was "6.007e1"
  Decimal("19.90").string(2);                                            // "19.90"; string() is "19.9"
  price < 20;                                                            // true
  price.divided(by: 3, scale: 2, rounding: Rounding.half_even).string(); // "6.66"
  ```

  | Was | Is |
  |---|---|
  | `Decimal("59.97").string()` is `"5.997e1"`, `Decimal("1000").string()` is `"1e3"` | `"59.97"`, `"1000"`, as JSON writes them; an exponent only from `1e21` up and `1e-7` down |
  | `a.plus(b)`, `a.minus(b)`, `a.times(Decimal(3))`, `a.divided(by: Decimal(7), …)` | also `a + b`, `a - b`, `a * 3`, `-a`, `a < 3`, `a.divided(by: 7, …)` |
  | — | `string(places)`, `int()`, `abs()`, `negated()`, `Decimal(coefficient: 1999, exponent: -2)` |
  | `a.coefficient()`, `a.exponent()` | `a::Parts::coefficient`, `a::Parts::exponent` |
  | `import "math/rounding" take Rounding` | `import "math/decimal" take Decimal, Rounding` |
  | `InvalidDecimal`, `DecimalDivisionByZero`, `DecimalLimitExceeded` | `DecimalError.invalid(text)`, `.division_by_zero`, `.limit(digits)` |
  | `Vectors(left:, right:)` of any `Sequencing<float>` | of arrays |

  A sum of two decimals takes 31 ns instead of 836, a product 9 instead of 874, a division 31 instead of 852, reading one 94 instead of
  242. Writing one takes 79: it was kept as text. `Numbers` and `Vectors` of `math/aggregate` are 5 to 17 times faster.
- **Logging has one logger, and a destination is put together from objects that say what they do (#1785).**

  ```okkama
  import "logging/logger" take Logger;
  import "logging/file" take LogFile, SizeRotation;
  import "logging/redact" take RedactedLogs;
  import "logging/stream" take StreamLogs;

  let file = LogFile(path: "app.log", rotation: SizeRotation(10000000));
  let log = Logger(name: "shop", destination: RedactedLogs(StreamLogs(file), "password", "card"));
  log.error("payment failed", failure, JsonField("order", 17));   // with the error that caused it
  let request = log + JsonField("request", id);                   // every record has the field
  let db = log.child("db");                                       // "shop.db"
  ```

  | Was | Is |
  |---|---|
  | `NamedLogging(name:, destination:, clock:, fields:)`, `FieldLogging(origin: log, fields: LogFields(JsonField("request", id)))` | `Logger(name:, destination:, level:, fields:, clock:, process:)`, `log + JsonField("request", id)` |
  | `LogFields(…)`, `EmptyLogFields()`, `CombinedLogFields(base:, added:)` | a `Json` object; of two fields with one name the later counts, it was an error |
  | `LogName("shop", "db")`, `ChildLogName(origin:, segment:).name()` | the text `"shop.db"`, `log.child("db")` |
  | `LogLevelFromName(text).level()`, `LogLevelOrder(left:, right:).order()` | `LogLevelName(text).level()`; two `LogLevelName` compare |
  | `LogRecord(occurred:, level:, message:, context: LogContext(name:, fields:, process:), cause:)` | `LogRecord(time:, level:, name:, message:, fields:, process:, cause:)` |
  | `record.context().fields().values()`, `record.context().name().string()`, `record.has_cause()` and `record.cause()` | `record::Entry::fields`, `::name`, `::cause`, a `Maybe<Error>` |
  | `TextLogLine(origin: record, zone: z).string()`, `JsonLogLine(record).string()` | `record.text_line(z)`, `record.json_line()` |
  | `TextStreamLogs(origin:, zone:)`, `JsonStreamLogs(stream)` | `StreamLogs(origin:, zone:)`, `StreamLogs(origin:, json: true)` |
  | `TextTerminalLogs`, `JsonTerminalLogs`, `LogStyles([LogStyle(level:, style:)])` | `TerminalLogs(output)`, which has styles; others are a map from `LogLevel` |
  | `LevelThresholds(fallback:, overrides: [LevelOverride(name:, level:)])` | `LogLevels(level:, overrides: ["shop.db": LogLevel.debug])`, or `level:` and `overrides:` of `AllowedLogs` |
  | `RedactedLogs(origin:, names: ["password"])` | `RedactedLogs(logs, "password")`; `replacement:` when wanted |
  | `LogFile(path: Path("app.log"), options: FileLogOptions(permissions:, flush_each:, sync_each:))` | `LogFile("app.log")`; `permissions:` and `sync:` when wanted |
  | `RotatingLogFile(path:, options:, rotation: SizeRotating(n), backups:, clock:)`, `IntervalRotating` | `LogFile(path:, rotation: SizeRotation(n))`, `IntervalRotation(interval, zone)`; five old files are kept unless `backups:` says |
  | `QueuedLogs(…, options: LogQueueOptions(…))`, `SynchronousLogDelivery(logs)`, role `LogDraining` | `QueuedLogs(origin: logs, scope:)`; `capacity:` and `overflow:` when wanted |
  | `SyslogLogs(…, options: SyslogOptions(…))` | `SyslogLogs(origin:, application:, scope:)`; `host:`, `facility:`, `limit:` when wanted |
  | `InvalidLogName`, `InvalidLogRotation`, `InvalidSyslogOptions` and sixteen more | `LogError`; `InvalidArgument` and `InvalidState` of `error` |

  `IntervalRotation` follows the periods of the clock in its zone and the time of the file, so a program started every day rotates a daily log.
  A line with two fields takes 1.25 µs to standard error instead of 1.74, 1.08 to a stream instead of 1.79, and 4.0 to a file that rotates
  instead of 8.4.
- **Lists, case and sorting in a language: `LocaleLists`, `LocaleCase`, `LocaleSorting` (#1784).**

  ```okkama
  import "locale/list" take LocaleLists, ListKind;
  import "locale/case" take LocaleCase;
  import "locale/sorting" take LocaleSorting, SortKey, SortStrength;

  LocaleLists("en").text(["tea", "milk", "bread"]);                  // "tea, milk, and bread"
  LocaleCase("tr").upper("istanbul");                                // "İSTANBUL"
  LocaleSorting("de").sorted(["Zebra", "Äpfel", "Birne"]);           // ["Äpfel", "Birne", "Zebra"]
  LocaleSorting("de", SortStrength.letters).same("ÄPFEL", "apfel");  // true
  SortedBy(people, (person is Person) is SortKey { german.key(person.name()); });
  ```

  | Was | Is |
  |---|---|
  | `LocalizedList(values: xs, locale: l, kind: ListKind.conjunction, style: ListStyle.long).string()` | `LocaleLists(l).text(xs)`; the kind and the style may be given |
  | `LocalizedCase(text: t, locale: l).upper()`, `lower()`, `title()` | `LocaleCase(l).upper(t)`, `lower(t)`, `title(t)` |
  | `locale/collation` | `locale/sorting` |
  | `CollatedString(origin: a, locale: l, options: o).order(CollatedString(origin: b, …))` | `LocaleSorting(l).order(a, b)`; `sorted(texts)`, `same(a, b)` |
  | `CollatedString(…).key()` | `LocaleSorting(l).key(t)`, a `SortKey` that compares; `key(t).bytes()` |
  | `CollationOptions(strength:, case_first:, numeric:, normalization:)` | the same words of `LocaleSorting`, when they are not the usual ones |
  | `CollationStrength.primary`, `secondary`, `tertiary`, `quaternary`, `identical` | `SortStrength.letters`, `accents`, `cases`, `punctuation`, `everything` |
  | `CollationCaseFirst.locale_default` | `SortCase.automatic` |
  | `CollationDataVersion` | gone; `SortKey.rules()` has the version |
  | `InvalidLocalizedList`, `InvalidCollation`, `UnavailableCollation`, `IncompatibleCollation` | `LocaleError.sorting(reason)`, `LocaleError.unavailable(reason)`, `InvalidArgument` |

  Sorting 1000 names takes 1.0 ms instead of 2.0, a list 0.18 µs instead of 2.4, 1200 characters to title case 104 µs instead of 931 and
  to lower case 0.3 instead of 92.
- **Dates and times in a language: `LocaleDates` (#1783).**

  ```okkama
  import "locale/date" take LocaleDates, DateStyle, NameWidth;

  let german = LocaleDates("de");
  german.text(Date(2026, 11, 12));                          // "12.11.2026"
  german.text(TimeOfDay(9, 30, 0, 0));                      // "09:30:00"
  german.text(ZonedDateTime(now, Zone("Europe/Berlin")));   // "12.11.2026, 09:30:00"
  LocaleDates("fr", DateStyle.long).text(day);              // "12 novembre 2026"
  german.month(8);                                          // "August"
  german.weekday(Weekday.monday, NameWidth.narrow);         // "M"
  ```

  | Was | Is |
  |---|---|
  | `locale/date_time` | `locale/date` |
  | `LocalizedDate(origin: d, locale: l, style: DateStyle.long).string()`, `LocalizedTime`, `LocalizedLocalDateTime` | `LocaleDates(l, DateStyle.long).text(d)`; the styles are medium unless given |
  | `LocalizedInstant(origin: i, zone: z, locale: l, style: s).string()` | `LocaleDates(l, …).text(ZonedDateTime(i, z))` |
  | `TimeStyle`, `DateTimeStyle(date: DateStyle.long, time: TimeStyle.short)` | `LocaleDates(l, DateStyle.long, DateStyle.short)` |
  | `GregorianLocaleData(l).month(8, 4, true)`, `weekday(day, 4, true)`, `era(4)`, `period(time, 3, false)` | `LocaleDates(l).month(8)`, `weekday(day)`, `era()`, `period(time)`; the width is a `NameWidth`, `in_date: true` for the form inside a date |
  | `LocalizedZoneName(origin: LocalizedZoneObservation(zone: z, instant: i), data: …, wide: true).string()` | `LocaleDates(l).zone(ZonedDateTime(i, z))` |
  | `LocalizedGmtOffset(offset: o, data: …, table: …, wide: true).string()` | `LocaleDates(l).offset(o)` |
  | `InvalidLocalizedDateTime` | `InvalidArgument` for a month that is none or an offset of a day |

  A locale that asks for another calendar, as `th-u-ca-buddhist`, gets the Gregorian one; it was an error. A date takes 0.7 µs from an
  object that is kept and 6 µs with a new one, instead of 16.8.
- **Numbers and money in a language: `LocaleNumbers` and `LocaleMoney` (#1781).**

  ```okkama
  import "locale/number" take LocaleNumbers, LocaleMoney, NumberFormat, NumberNotation;

  let german = LocaleNumbers("de");
  german.text(1234567.891);                     // "1.234.567,891"; also an int or a Decimal
  german.percent(0.256);                        // "26 %"
  german.number("1.234,5");                     // Decimal("1234.5"), as a person types it
  LocaleNumbers("de", NumberFormat(fraction: 2)).text(5);                                   // "5,00"
  LocaleNumbers("en", NumberFormat(notation: NumberNotation.compact_short)).text(1234567);  // "1.2M"
  LocaleMoney("de", "EUR").text(Decimal("-1234.5"));                                        // "-1.234,50 €"
  ```

  | Was | Is |
  |---|---|
  | `LocalizedDecimal(origin: x, locale: l, format: f).string()`, `LocalizedInteger`, `LocalizedBigInteger`, `LocalizedFloat`, `LocalizedSpecialNumber` | `LocaleNumbers(l, f).text(x)`; the format may be left out |
  | `LocalizedPercent(origin: x, locale: l, format: f, scale: PercentScale.percent)` | `LocaleNumbers(l, f).percent(x)`, `per_mille(x)` |
  | `LocalizedDecimalFromString(origin: s, locale: l, format: f).decimal()` | `LocaleNumbers(l).number(s)` |
  | `LocalizedIntegerFromString(origin: s, locale: l, grouping: g).integer()` | `LocaleNumbers(l).int(s)` |
  | `NumberFormat(notation:, grouping:, sign:, precision: NumberPrecision(minimum_integer:, minimum_fraction:, maximum_fraction:, rounding:))` | `NumberFormat()`, `NumberFormat(fraction: 2)`, `NumberFormat(minimum_fraction: 0, maximum_fraction: 2)`; `integer:`, `rounding:`, `grouping:`, `sign:`, `notation:` when they are not the usual ones |
  | `locale/currency` | `locale/number` |
  | `LocalizedCurrency(amount: x, currency: Currency("EUR"), locale: l, format: CurrencyFormat(numbers:, display:, accounting:, currency_digits: true)).string()` | `LocaleMoney(l, "EUR").text(x)`; `format:`, `display:`, `accounting:` when wanted |
  | `Currency("XAU").digits()` throwing | `Currency(code).digits()`, a `Maybe<int>` |
  | `CurrencyDataVersion` | `LocaleDataVersion` of `locale` |
  | `NumberLocaleData(l).symbol(0)`, `localized(text)` | `LocaleNumbers(l)::Symbols::decimal`, `digits(text)` |
  | `InvalidLocalizedNumber`, `InvalidNumberFormat`, `InvalidCurrency` | `LocaleError.number(text, reason)`, `InvalidArgument`, `LocaleError.currency(code)` |
  | `NumberPrinting`, `NumberMagnitude`, `NumberQuantized`, `NumberPattern`, `NumberZeroes` and the other parts of the printing | internal |

  The object keeps the data of the language, so one is made for many numbers: a decimal takes 1.8 µs instead of 14.3, an amount
  0.8 instead of 23.4, reading 1.8 instead of 14.1. A number is read with any kind of space, apostrophe and minus, with the digits
  0 to 9 too, and with as many digits as it has. Digits that are not decimal, as in `zh-u-nu-hant`, give way to the usual ones
  of the language; they were an error. The name of a currency is written in Central Kurdish too.
- **`locale`: a locale answers for itself, and `Locales` chooses one (#1780).**

  ```okkama
  import "locale" take Locale, Locales;
  import "locale/system" take SystemLocales;

  let supported = Locales("en", "de", "fr");
  let locale = supported.best("de-CH", "en") else Locale("en");     // de
  supported.best(SystemLocales().items());                          // what the user of the computer wants
  Locale("th-TH-u-ca-buddhist").keyword("ca") else "gregory";       // "buddhist"
  Locale(language: "zh", region: "TW").likely();                    // zh-Hant-TW
  Locale("de-CH").fallbacks();                                      // ["de-CH", "de", "root"]
  ```

  | Was | Is |
  |---|---|
  | `locale/tag`, `locale/data`, `locale/likely`, `locale/match` | `locale` |
  | `Locale("de", "CH")`, `Locale("sr", "Latn", "RS", [])` | `Locale("de-CH")` or `Locale(language: "de", region: "CH")`; the script, the region and the variants may be left out |
  | `LocaleFromLanguageTag(tag).locale()`, `CompleteLanguageTag(tag).tag()` | `Locale(tag)` |
  | `script()`, `region()`, `language()` throwing `MissingLocaleSubtag` | the same, `""` without one |
  | `LocaleExtensions(locale).unicode()`, `UnicodeLocaleKeyword` | `locale.keyword("ca")`, `locale.keywords()` |
  | `LocaleExtensions(locale).attributes()`, `transformations()`, `private_use()` | `locale.attributes()`, `locale.extension("t")`, `locale.private_use()` |
  | `locale.extensions()` of `LanguageExtension` | `locale.extensions()`, the keys, and `locale.extension(key)` |
  | `locale.base_tag()`, `locale.suffix()` | `locale.base()`, a locale; `suffix()` is gone |
  | `LikelyLocale(locale).locale()` | `locale.likely()` |
  | `LocaleFallbacks(locale)` of `LocaleDataKey` | `locale.fallbacks()`, tags |
  | `LookedUpLocale(requested: […], available: […], fallback: x).locale()` | `Locales(…).best(…) else x` |
  | `FilteredLocales(requested: […], available: […])` | `Locales(…).matching(…)` |
  | `BasicLanguageRange(range).matches(locale)` | `locale.matches(range)` |
  | `PreferredLocales(Environment())` | `SystemLocales()`; `SystemLocales(environment)` reads the variables alone |
  | `PreferredLanguageReading`, `FixedLanguagePreferences`, `SystemLanguagePreferences`, `PreferredLocalePolicy` | `Locales` and `best` |
  | `InvalidLocale`, `InvalidLanguageRange`, `InvalidLocaleSelection`, `InvalidPreferredLocales`, `PreferredLocaleUnavailable`, `InvalidLocaleData`, `MissingDataLocale` | `LocaleError.tag(text, offset, reason)`, `range(text)`, `system(reason)` |

  When nothing is set, or `LC_ALL=C`, `SystemLocales` is empty; it was `und`. `sr_RS@latin` is `sr-Latn-RS`. The limits of 128
  ranges and 512 locales are gone. Choosing one of four locales takes 0.33 µs; it took 2.3 µs.
- **`http` is one module for the words of every message: requests, responses, methods, statuses, fields, targets, bodies
  (#1739).**

  ```okkama
  import "http" take Request, Response, Method, Status, Headers, Header, TextBody, JsonBody, RequestTarget;

  let fields = Headers(Header("Accept", "text/html"), Header("Age", "0"));
  if fields.has("accept") { fields.text("Accept"); }
  (fields + Header("Vary", "Accept") - "Age").items();
  RequestTarget("/search?q=okkama").path();
  await request.json();                            // also text() and bytes(), at most 1 MiB unless told
  ```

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

  Reading a request target takes 0.58 µs instead of 0.99, adding and removing fields 1.04 instead of 1.68, an answer from the
  cache 29.5 instead of 37.8.
- **Media types, what a client accepts, codings and dates of `http` are said in strings (#1741).**

  ```okkama
  import "http" take MediaType;
  import "http/negotiation" take AcceptedMediaTypes, AcceptedCodings;
  import "http/coding" take EncodedBody;
  import "http/date" take HttpDate;

  MediaType("text/html; charset=UTF-8").parameter("charset") else "";                       // utf-8
  AcceptedMediaTypes(request::Head::headers).preferred("application/json", "text/html");    // Maybe<string>
  EncodedBody(body, AcceptedCodings("gzip;q=0.8, br").preferred("br", "gzip") else "identity");
  HttpDate("Sun, 06 Nov 1994 08:49:37 GMT").instant();
  ```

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

  Of types a client wants equally the program's first is taken, not the client's. A body that is coded while it is read can be
  read again when its source can. Reading an `Accept-Language` and choosing takes 2.3 µs instead of 7.5, an HTTP date is
  written in 0.8 instead of 2.8 and read in 0.9 instead of 2.1.
- **One way to send credentials, and a proxy as a part of the client (#1745).**

  ```okkama
  import "http/auth" take Authorizing, BearerAuthorization;
  import "http/client" take HttpClient;
  import "http/digest" take DigestAuthorization;
  import "http/proxy" take EnvironmentProxy, Proxy;

  let api = HttpClient(Authorizing(HttpClient(), "https://api.example.com/v1/", BearerAuthorization(token)));
  await api.get("https://api.example.com/v1/items");

  HttpClient(proxy: Proxy("http://proxy.internal:3128"), redirects: 5);
  HttpClient(proxy: EnvironmentProxy());        // http_proxy, https_proxy, all_proxy, no_proxy
  ```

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

  Digest answers with the nonce it has, so a request takes one round trip and not two. A user name and a password of Basic may
  be in UTF-8. A challenge that cannot be answered leaves the 401 as the response. The address of a proxy is no longer checked
  against `endpoints`, so a proxy inside the network works with a client's defaults; an address in the URL of a request is.

- **The files of a form come through `for await`, a table of routes takes its patterns as text, and serving files needs only
  the directory (#1759).**

  ```okkama
  for await MultipartForm(request) -> part {
      match part::Part::filename {
          case Maybe.some(_) { (await part.saved()).preserve(place); }        // a temporary file with the content
          case Maybe.none { log.info(part::Part::name + ": " + await part.text()); }
      }
  }
  let fields = await request.form();                                      // a form without files

  Routes(Route(Method.get, "/users/:id", ShowUser()), Route("/health", Health()));
  StaticFiles(root: root, policy: StaticPolicy(precompressed: true));
  ```

  | Was | Is |
  |---|---|
  | the boundary out of `Content-Type` by hand, `ParsedMultipartForm(origin:, boundary:, limits:).parts()`, `parts.part()` until `MultipartFormEnded` | `for await MultipartForm(request) -> part`; `MultipartForm(origin:, boundary:, limits:)` for another source |
  | `FormText(part).text()`, `FormText(part, charset, maximum)` | `part.text()`, `part.text(charset: "latin1")`; also `part.bytes()`, `part.saved()`, `part.body()` |
  | `part.name()`, `part.file()`, `part.filename()` | `part::Part::name`, `part::Part::filename`, a `Maybe` that a field has not |
  | `ParsedUrlEncodedForm(origin:, limits:).parameters()` | `await request.form(limit: 65536)`, 1 MiB unless told |
  | `FormLimits(…)`, all or none | any of them: `FormLimits(files: 5)` |
  | `InvalidFormLimits`; `InvalidMultipartForm`, `FormLimitExceeded`, `UnsupportedFormCharset`; `MultipartFormClosed`, `MultipartPartUnread` | `InvalidArgument`; `HttpError` (`message`, `too_many`, `body_limit`, `media_type`); `InvalidState` |
  | `Route(method:, pattern: RoutePattern("/a"), handling:)` | `Route(Method.get, "/a", handler)` |
  | `route.method()`, `method_token()`, `pattern()`, `name()` | `route::Entry::method`, a `Maybe`; `route::Entry::pattern`, `route::Entry::name` |
  | `pattern.match(path)` with `matched()` and `parameters()` | `pattern.match(path)`, a `Maybe` of the parameters |
  | `Routes(routes:, fallback:)`, `Routes(routes:, fallback:, rejection:, slashes:)` | the same with 404 for `fallback` and any of the rest left out, or the routes one by one |
  | `StaticPolicy()`, `(indexes, listing, precompressed)`, seven arguments | any of them: `StaticPolicy(listing: true)` |
  | `StaticFiles(root:, media: StandardMediaTypes(), policy: StaticPolicy())` | `StaticFiles(root)` |
  | `files.response(request, now)`, `files.file_response(request, path)` | `files.response(request)`, `files.response(request, path)` |
  | `InvalidRoute`, `InvalidStaticPolicy` | `InvalidArgument` |

  New is `RoutePattern.path(["id": "a b"])`, the path that a pattern would match with these parameters, and
  `RoutePattern.names()`. What a program does not read of a part is skipped, and closing one part no longer closes the form. A
  field without a charset is UTF-8, as browsers send it. A file of 8 MB in a form is read in 1.2 ms, before in 23.6.

- **WebSocket: one message, one error, and every part has a default (#1761).**

  ```okkama
  let connection = await WebSocketConnecting("wss://example.com/chat").connection();
  await connection.send("hello");                       // also bytes, Json and a message that came
  for await connection -> message {
      out.writeln(message.text());
  }
  await connection.close();
  ```

  | Was | Is |
  |---|---|
  | `TextWebSocketMessage(text)`, `BinaryWebSocketMessage(bytes)` | `WebSocketMessage(text)`, `WebSocketMessage(bytes)` |
  | `message.kind()` | `message::Message::kind` |
  | `send_text(text)`, `send_bytes(bytes)`, `send_json(value)`, `send(message)`, each giving the connection | `send(…)` for all four, giving nothing |
  | `ping(bytes)`, `close(code, reason)` | also `ping()` and `close()`, which is 1000 |
  | `WebSocketFailure`, `WebSocketClosed`, `WebSocketMessageIsNotText`, `WebSocketMessageIsNotBinary` | `WebSocketError.violation(code, reason)`, `closed(code, reason)`, `binary`; `bytes()` of a text message is its UTF-8 |
  | a refusal of the server as `WebSocketFailure` | `WebSocketError.refused(status)`, and `handshake(reason)` for a wrong 101 |
  | `WebSocketFailure` for a wrong argument | `InvalidArgument` |
  | `WebSocketLimits()` or all three, `limits.message_bytes()` | `WebSocketLimits(message_bytes: 1048576)`, `limits::Limits::message_bytes` |
  | `WebSocketConnecting(url: ParsedUrl(url).parts(), …, policy: WebSocketPolicy(limits:, opening:, closing:, access:))` | `WebSocketConnecting(url: url, …, limits:, opening:, closing:, endpoints:)`; `WebSocketPolicy` is gone |
  | `connection()` gives the same connection each time | opens a new one each time |
  | `protocols: ["v2", "v1"]`, and the choice was not told | `protocols: WebSocketProtocols("v2", "v1")`, `connection.protocol()` |
  | `WebSocketUpgrade(…, deadline:)` | `WebSocketUpgrade(…, opening:, closing:)` |

  `http/websocket_origin` has two more policies: `ListedOriginWebSockets("https://app.example.com")` and
  `AnyOriginWebSockets()`. `WebSocket(path:, application:)` of `web/routing` takes `protocols:`, `limits:` and `access:`.
  A request that opens no connection is answered: 426, 400, or 403 for its origin. A connection is closed with 1007 for text that
  is not UTF-8, 1009 for a message that is too long, 1011 when the application fails. A short message to a server and back takes
  46 µs instead of 71, one of a stream of them 24 µs instead of 60. `http/websocket_session` and `http/websocket_handshake` are
  internal now.

- **Server-sent events: a handler answers with the channel, a client walks the response (#1764).**

  ```okkama
  return EventStream(events.receiving());                                    // in a handler
  await sending.send(ServerEvent(data: "{}", event: "update", id: "42"));

  for await ServerEvents(response) -> event {                                // in a client
      out.writeln(event::Event::data);
  }
  ```

  | Was | Is |
  |---|---|
  | `Response(…, headers: EventStreamHeaders().headers(), body: EventBody(events))` | `EventStream(events)`, also with `headers:` and `heartbeat:` |
  | `await events.event()` until it throws `EventStreamEnded` | `for await events -> event`, or `next()` that gives none |
  | `ServerEvents(response.body().reading())` | also `ServerEvents(response)`, which checks the status and the type |
  | `ServerEvent(data)` or all of `event:`, `identifier:`, `retry:` | any of `event:`, `id:`, `retry:`, `comment:` |
  | `ServerEvent(comment: text, keep_alive: true)` | the heartbeat of the stream, or `comment:` of an event |
  | `event::Event::identifier`, `identifier_supplied`, `event.retry()` | `event::Event::id`, `event::Event::retry` (`Maybe`), and `event.json()` |
  | `events.last_identifier()` | `events.last_id()`, `events.retry()` |
  | `InvalidServerEvent`, `EventStreamLimit`, `EventStreamBusy`, `EventStreamEnded`, `MissingEventRetry` | `ServerEventsError.too_long(limit)`, `refused(status)`, `media_type(name)`; `InvalidArgument` |

  A stream sends an empty comment when it was quiet for 15 seconds, so that proxies keep the connection and the server notices a
  client that has gone; `EventsReply` of `web/reply` does it too. An event may have 16 Mi characters, or as many as `limit:` says.
  Reading an event takes 1.1 µs instead of 3.0, thirty that came together 0.6 µs each, writing one 1.5 µs instead of 2.3.
- **`json`: arrays of scalars as they are, `+` and `-` for members, `float()`, and streams read by `for` (#1778).**

  ```okkama
  import "json" take Json, JsonField, JsonItems;

  let order = Json(JsonField("id", 4711), JsonField("price", 12.5), JsonField("tags", ["new", "vip"]));
  let paid = order + JsonField("state", "paid") - "tags";
  paid.float("price");
  for paid.fields() -> field { field::Member::name; }
  for JsonItems(file) -> item { item.int("id"); }     // for await over a stream that is waited for
  log <- paid <- "\n";
  ```

  | Was | Is |
  |---|---|
  | `Json(items: [Json("new"), Json("vip")])` | `Json(["new", "vip"])`; strings, ints, floats, `Decimal`s and bools, in `JsonField(name, …)` too |
  | `json.integer()`, `integer(name)`; `int()` up to 64 bits | `int()`, `int(name)`, of up to 4096 bits, and `number()` for more; the readers of `maybe` and `presence` and `RequestJson` follow |
  | `json.number(name).float()` | `json.float(name)`, also `float()`, in the readers of `maybe` and `presence`, and in `RequestJson` |
  | `json.merged(Json(JsonField("state", "paid")))` | `json + JsonField("state", "paid")`; `json - "tags"` takes one out; `merged(other)` joins two objects |
  | `names()`, then `get(name)` for each | `fields()` |
  | `file <- json.string()` | `file <- json`; `Json` is a `ByteSource` |
  | `pretty(2)` | `pretty()`; another indentation is `pretty(4)` |
  | `JsonItems` of an `AsyncReading` | of a `Reading` too |
  | `JsonItems(…, maximum_item: 0)`, `ParsedJson(text, 0)`: `JsonError.invalid`; `JsonError.invalid_indentation` | `InvalidArgument` of `error` |

  `cbor` takes arrays of scalars in the same way: `Cbor(["new", "vip"])`.

  137 KB are parsed in 0.54 ms instead of 0.93, a thousand lines of NDJSON are read in 1.1 ms instead of 2.5, `float(name)` takes
  0.04 µs instead of 0.77, and one more member 0.39 µs instead of 2.5.
- **`io`: bytes in memory are one object, a line at the end of the input is `none`, and one module has all that wraps a stream (#1777).**

  ```okkama
  import "io" take ByteBuffer, TextInput;
  import "io/stdin" take Stdin;

  let buffer = ByteBuffer();
  buffer <- "hello" <- packet;
  buffer.bytes(2);                                // taken from the front
  buffer.content();                               // what is left, not taken

  let command = Stdin().line() else return 0;
  let rest = Stdin().text();
  for TextInput(reading) -> line { … }
  ```

  | Was | Is |
  |---|---|
  | `io/buffer`, `io/decorators`, `io/input`, `io/text`, `io/transfer`; `Utf8Input` of `io/stdin` | `io` |
  | `buffer.writing().write(b)`, `buffer.reading().bytes(n)`, `buffer.content().bytes()`, `content().size()`, `buffer.closing().close()` | `buffer.write(b)`, `buffer.bytes(n)`, `buffer.content()`, `buffer.size()`, `buffer.close()`; the buffer itself goes where a `Reading` or a `Writing` is wanted |
  | `Utf8Input(origin: r)`, `input.content()` | `TextInput(r)`, `input.text()`; `for` walks its lines, `lenient: true` puts U+FFFD for bad bytes |
  | `Utf8Output(origin: w)` | `TextOutput(w)` |
  | `Utf8Input(origin: Stdin()).content()` in a `try` | `Stdin().text()`, empty for an empty input |
  | `Stdin(decoding: InputDecoding.lenient)` | `Stdin(lenient: true)` |
  | `Stdin().line()`, `Utf8Input.line()`, `OpenFile.line()` throwing `EndOfInput` | `Maybe<string>` |
  | `OpenFile.byte()` throwing `EndOfInput`, `OpenFile.content()` | `Maybe<byte>`, `text()` |
  | the role `ReadingText` with `line()` and `content()` | with `line() is Maybe<string>` and `text()` |
  | `ChainedReading([a, b])`, `TeeWriting([a, b])` | `ChainedReading(a, b)`, `TeeWriting(a, b)` |
  | `TimedAsyncReading(origin, limit, clock)` | `TimedAsyncReading(origin, limit)`; the clock is the system's unless given |
  | `Stdin().chunks(n)` only | `Chunks(reading, n)` for any `Reading` |
  | `BufferedReading(r).close()` | `r.close()`: a wrapper does not close its source |
  | `IncompleteWrite.after(n)`, `LineTooLong.after(n)`, `ReadLimitExceeded.limit(n)`, `InvalidReading`, `BrokenAsyncWriting` | `IoError.incomplete(written)`, `too_long(limit)`, `excess(limit, given)`, `broken` |
  | `InvalidReadLimit`; `ClosedBuffer`, `ClosedInput`, `ClosedReading` | `InvalidArgument`, `InvalidState` of `error` |

  A line of text is read in 0.09 µs instead of 0.30, a whole text of 440 KB in 0.31 ms instead of 0.62, and 16 bytes through a limit and
  a buffer in 0.14 µs instead of 0.28.
- **`i18n`: a message is an id and a text, a count is an int, and a `.po` file is a catalog too (#1776).**

  ```okkama
  import "i18n" take Message, PluralForms, Translations;
  import "i18n/gettext" take GettextCatalog;

  let english = Translations("en",
      Message("unread", PluralForms(one: "letter", other: "letters"))
  );
  let texts = Translations(english, GettextCatalog(File("ru.po").bytes()));    // the later wins
  texts.text("unread", 21);                       // письмо
  texts.text("Open", "menu");                     // Open of a menu, not of a door
  texts.maybe("Save") else "Save";
  ```

  | Was | Is |
  |---|---|
  | `i18n/catalog` | `i18n` |
  | `MessageCatalog(locale: Locale("ru"), entries: [SingularMessage(key: MessageKey(context: "menu", identity: "Open"), text: "Открыть")])` | `Translations("ru", Message("Open", "Открыть", "menu"))` |
  | `PluralMessage(key: k, forms: [PluralForm(category: PluralCategory.one, text: "…"), …])` | `Message("unread", PluralForms(one: "…", other: "…"))`; `ordinal: true` for places |
  | `catalog.text(MessageKey(context: "", identity: "Save"))` | `texts.text("Save")` |
  | `catalog.plural(key, PluralNumber("21"))` | `texts.text("unread", 21)`, or `PluralNumber("1.5")` as the count |
  | `catalog.membership(key)`; no way to ask without an error | `texts.has("Save")`; `texts.maybe("Save") else "Save"` |
  | `FallbackTranslation(primary: a, fallback: b)` | `Translations(b, a)`, of any number |
  | the role `Translating` with `membership`, `text`, `plural` | `Translating` with `has(id, context)` and `translation(id, context, count)` |
  | `PluralCategoryOf(origin: PluralNumber("21"), locale: Locale("ru"), kind: PluralKind.cardinal).category()` | `PluralRules("ru").category(21)`, `ordinal(2)` |
  | `i18n/operands`, `number.operand("i")`, `number.relation(…)` | the cap `Operands` of `PluralNumber`: `whole`, `visible`, `fraction`, `significant` |
  | `ParsedPo(text).document()`, `ParsedPo(origin:, charset:)`, `ParsedMo(bytes).document()`, `GettextCatalog(origin: bytes, locale: l)` | `GettextCatalog(text)`, `GettextCatalog(bytes)` for `.po` and `.mo` alike |
  | `PoDocument`, `document.entries()`, `trailing_comments()`, `PoString(document).string()` | `GettextCatalog`, `items()`, `ending()`, `string()`; `mo()` writes a `.mo` file, `catalog + entry` changes one |
  | `PoEntry`, `PoComments`, `PoComment`, `PoCommentKind` | `GettextEntry` with `comments(kind)`, `flagged("fuzzy")`; `GettextComment`, `GettextCommentKind` |
  | `GettextMetadata`, `GettextHeader`, `GettextCharset` | `catalog.header("Language")`; `Charset` of `encoding/charset` |
  | `rule.index(Decimal("5"))` | `rule.index(5)` |
  | `MissingMessage`, `WrongMessageEntry` | `TranslationError.missing(id, context)`, `uncounted(id, context)` |
  | `InvalidCatalog.located(offset, reason)` | `GettextError.po(line, reason)`, `mo(offset, reason)`, `rule(reason)` |
  | `InvalidPluralNumber`, `InvalidMessageCatalog` | `InvalidArgument` of `error` |

  A fuzzy or empty translation is not shown. Obsolete entries (`#~`) are read and kept, a `.po` file is decoded by the charset of its
  header, and the limits of 4097 messages and 1 MiB are gone. A catalog of 1000 messages is read in 4.5 ms from `.po` (was 21)
  and in 0.74 from `.mo` (was 2.1), and written in 1.1 (was 3.8); a text is found in 0.19 µs (was 0.33), one with a count in 0.24
  (was 1.17). The category of a number takes 0.02 µs with the rules at hand (was 12), and 1.1 with
  the locale read first (was 13).
- **HTTP/2 is two to three times as fast, and what it is made of belongs to the client and the server alone (#1775).**

  | Was | Is |
  |---|---|
  | `http/http2_server`, `http/http2_session`, `http/http2_settings` | internal; a program uses `HttpClient` and `HttpServer`, with `protocols:` where it matters |
  | `Http2SessionClosed`, `Http2ServerClosed`, `Http2Unprocessed`, `InvalidHttp2Settings` | `InvalidState`, `HttpError.message(reason)`, `ClientError` |

  | | Before | Now |
  |---|---|---|
  | A request after another on one connection | 271 µs | 113 µs |
  | A hundred requests at once, each | 207 µs | 70 µs |
  | A download of 7 MB | 24 ms | 11 ms |
  | An upload of 7 MB | 21 ms | 10 ms |

  An error that a handler does not catch has the same status over HTTP/2 as over HTTP/1.1: a malformed body is 400 and not 500, one
  that comes too slowly 408, too many trailers 413. A request that the server cannot take is answered with 431, 413, 417 or 400,
  where its stream was reset. A response of known length says it.
- **What HTTP/1.1 is made of belongs to the client and the server alone (#1771).**

  | Was | Is |
  |---|---|
  | `http/http1_head`, `http1_framing`, `http1_reading`, `http1_writing`, `http1_message_writing`, `http1_body`, `http1_body_writing`, `http1_body_check`, `http1_chunk`, `http1_continue`, `http1_session` | internal; a program uses `HttpClient` and `HttpServer` |
  | `Http1Limits(head_bytes:, line_bytes:, fields:, body_bytes:)`, `limits.http1()` | `HttpLimits(header_bytes:, line_bytes:, body_bytes:)`; a head has at most 128 fields |
  | `Http1LimitExceeded` | `HttpError.body_limit(limit)`, `HttpError.too_many(what)` |
  | `UnsupportedTransferCoding`, `MissingHttp1Host`, `Http1SessionClosed` | `HttpError.message(reason)`, `InvalidState` |
  | no way from a message to its head | `request.head()`, `response.head()`: `Request(head: request.head(), body: …)` |
  | `OneShotBody(reading)` | also `OneShotBody(reading, length)` |

  A small response is a value at once, and its connection is free before it is read. A server says `Connection: close` whenever it
  closes after a response. A 204 with a `Content-Length` is read, not refused, and a 204 is sent without one. Bytes after a
  response close the connection and leave the response as it is. A body over the limit is answered with 413 over HTTP/2 too.
  An exchange over a kept connection costs the client 23 µs instead of 60, a request to a server 44 instead of 56.
- **An XML-RPC value is one object that reads as `Json` does, and a fault is an error (#1768).**

  ```okkama
  let rpc = XmlRpcClient(origin: HttpClient(), url: "https://example.com/RPC2");
  let order = await rpc.result(XmlRpcCall("order", XmlRpcValue(4711)));
  order.text("customer");
  order.maybe("note").text() else "";
  order.list("lines").map() -> line { line.int("quantity"); };

  Route("/RPC2", XmlRpcHandling(Orders()));        // Orders returns a value or throws XmlRpcError.fault(code, message)
  ```

  | Was | Is |
  |---|---|
  | `XmlRpcInteger(7)`, `XmlRpcText("a")`, `XmlRpcBoolean(true)`, `XmlRpcFloat(1.5)`, `XmlRpcDouble(d)`, `XmlRpcDateTime(t)` | `XmlRpcValue(…)` |
  | `XmlRpcBinary(bytes)`, `XmlRpcArray(a, b)`, `XmlRpcNil()` | `XmlRpcValue(bytes: bytes)`, `XmlRpcValue(items: [a, b])`, `XmlRpcValue()` |
  | `XmlRpcStruct(XmlRpcMember("id", XmlRpcInteger(7)))` | `XmlRpcValue(XmlRpcField("id", 7))` |
  | `value.item(0)`, `value.member("id").int()`, `values()` | `value.at(0)`, `value.int("id")` or `value.get("id")`, `items()`, `names()` |
  | `bool()`, `decimal()`, `local_date_time()` | `boolean()`, `number()`, `datetime()` |
  | `XmlRpcWriting`, `value.print(writer)` | `value.kind()` and the reads; `value.string()` is its XML |
  | `XmlRpcCall(method: "sum", parameters: [a, b])`, `call.method()`, `call.parameter(0)` | also `XmlRpcCall("sum", a, b)`; `call::Call::method`, `call.at(0)` |
  | `XmlRpcCallWire(call, limits).bytes()`, `ParsedXmlRpcCall(bytes, limits).call()` | `call.string()`, `ParsedXmlRpc(bytes).call()`; `ParsedXmlRpc(text).result()` reads a response |
  | `XmlRpcResult`, `XmlRpcSuccess(value)`, `XmlRpcFailure(XmlRpcFault(code:, message:))`, `result.kind()` | the value itself; `throw XmlRpcError.fault(code, message)` |
  | `XmlRpcClient(origin:, endpoint: ParsedUrl(url).parts(), limits: XmlRpcLimits())` | `XmlRpcClient(origin:, url: url)`, also with `headers:` |
  | `XmlRpcHandling(path: "/RPC2", calling: service, limits: XmlRpcLimits())` | `Route("/RPC2", XmlRpcHandling(service))`; `limit:` is the size of a call, 1 MiB unless given |
  | `InvalidXmlRpc`, `XmlRpcLimitExceeded`, `WrongXmlRpcValue`, `WrongXmlRpcResult`, `XmlRpcHttpFailed` | `XmlRpcError`; `InvalidArgument` for a value that cannot be written |

  A parameter that a service reads and does not find is answered with the fault -32602, not with a status 500. Ints of up to 64 bits
  go as `i8`, `nil` needs no permission, and what other implementations send is read: doubles with an exponent, dates with dashes,
  documents that are not UTF-8. A large response is read 15 times as fast, a call is written 3 times as fast.
- **`http/robots` answers for one crawler, and `Redirecting` only counts (#1767).**

  ```okkama
  let robots = await FetchedRobots(origin: client, site: "https://example.com", agent: "okkabot").policy();
  robots.allowed("https://example.com/private/x");
  robots.delay() else Duration(seconds: 1.rat());
  ```

  | Was | Is |
  |---|---|
  | `RobotsPolicy(text)`, `policy.allowed("okkabot", ParsedUrl(url).parts())` | `RobotsPolicy(text: text, agent: "okkabot")`, `policy.allowed(url)` with text or parts |
  | `policy.delay("okkabot")`, `MissingCrawlDelay` | `policy.delay()`, a `Maybe` |
  | `policy.sitemaps()` as URL parts | as text |
  | `policy.selected(agent)`, `FetchedRobots.fetch()` | gone: `policy()` is all |
  | `FetchedRobots(origin:, site: ParsedUrl(url).parts(), agent:)` | `FetchedRobots(origin:, site: url, agent:)`, also with `headers:` |
  | `InvalidRobots`, `RobotsLimitExceeded`, `RobotsFetchFailed` | `RobotsError.refused(status)`; there is no file that cannot be read |

  A group is for a crawler when its name is the crawler's, not a part of it: the rules for `bot` are not for `okkabot`. Up to five
  redirects are followed to a `robots.txt`, as RFC 9309 has it. Reading a file and asking about a URL take half the time. A
  redirect to a URL seen before is followed within the limit.
- **A handler answers with a `Response`, and a server's policy has a default for each part (#1757).**

  ```okkama
  object Hello does Handling {
      Hello();

      async handling(request is Request, context is HttpRequestContext) is Answering {
          Response(status: Status.ok, content: TextBody(text: "hello"));
      }
  }

  WebSocketUpgrade(application: chat, context: context);        // the other answer
  HttpServer(listener: listener, handling: Hello(), policy: ServerPolicy(connections: 256));
  ```

  | Was | Is |
  |---|---|
  | `handling(…) is HandlingResult` with `ResponseHandling(Response(…))` | `handling(…) is Answering` with `Response(…)` |
  | `WebSocketHandlingResult(origin: WebSocketUpgrade(protocols:, limits:, access:, deadline:), application: chat)` | `WebSocketUpgrade(application: chat, context: context)`; the rest has defaults |
  | `result.kind() == HandlingKind.websocket`, `WrongHandlingKind` | `answer.upgrading()`, a `Maybe`; `answer.response()` always answers |
  | `WebSocketHandling.handle(…) is WebSocketHandling`, ending with `self` | `handle(…) is void` |
  | `RouteRejecting.malformed`, `disallowed` give a `HandlingResult` | a `Response` |
  | `ServerPolicy(protocols: OrderedSet([HttpVersion.http_1_1, HttpVersion.http_2]), limits:, timeouts:, connections:, ranges:)`, all or none | `ServerPolicy(protocols: HttpProtocols.both, limits:, timeouts:, connections:)`, any of them; `ranges` did nothing, `StaticPolicy` has them |
  | `policy.timeouts().keep_alive_timeout()` | `policy::Policy::timeouts::Timeouts::keep_alive` |
  | `InvalidServerPolicy`; `HttpError.version` and `BadRequest` of a server's constructor | `InvalidArgument`; `InvalidState` for a server that serves already |

  With `tls:` a server offers HTTP/2 as well as HTTP/1.1 unless its policy names one. Code around a WebSocket route of `web`
  sees the answer 101, and may refuse the upgrade after it as well as before.

- **A client with a cache is `HttpClient(Caching(HttpClient()))` (#1756).**

  ```okkama
  import "http/cache" take Caching, MemoryCache;
  import "http/cache_control" take CacheControl;
  import "http/client" take HttpClient;

  let client = HttpClient(Caching(HttpClient()));
  await client.get("https://example.com/logo.png");       // from the server
  await client.get("https://example.com/logo.png");       // from memory, as long as max-age or Expires says

  Headers(CacheControl("public, max-age=3600"));
  CacheControl(response::Head::headers).maybe("max-age").int() else 0;
  ```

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

  A full store drops what was not asked for the longest time, not what came first. A response that cannot be used again, without
  a lifetime and without a validator, is no longer kept; `Expires: 0` with an ETag is, and is asked about. A POST makes the cache
  drop what is on its way from its own URL and nothing else. Requests with `Authorization` no longer wait for each other. A body
  that is in memory already, a kept one above all, is given by `bytes()`, `text()` and `json()` without a copy.

- **A handler can answer 304 and 412: the preconditions of a request (#1755).**

  ```okkama
  import "http/conditional" take ByteRange, ByteRanges, EntityTag, Preconditions;

  let tag = EntityTag("v42");
  match Preconditions(request).status(tag) {
      case Maybe.some(status) { Response(status: status, headers: Headers(tag)); }      // 304 or 412
      else { Response(status: Status.ok, headers: Headers(tag), body: body); }
  }
  ByteRanges("bytes=0-99, -100").within(1000);
  ```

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

  `StaticFiles` sends a range for an `If-Range` with the tag of the same content, answers `bytes=-5` of an empty file with the
  empty file and not 416, and takes a list of tags that it cannot read for one that matches nothing, not for a 400.

- **Cookies by name, in a jar that is asked with a URL (#1747).**

  ```okkama
  import "http/client" take HttpClient;
  import "http/cookie" take Cookies, SetCookie;
  import "http/cookie_jar" take MemoryCookieJar;

  Headers(SetCookie(name: "theme", value: "dark", http_only: false, same_site: SameSite.strict));
  Cookies(request).maybe("theme").text() else "light";

  let jar = MemoryCookieJar();
  let client = HttpClient(cookies: jar);
  jar.cookies("https://example.com/").text("sid");       // what a request there would send
  File("cookies").replace(jar.saved());
  MemoryCookieJar(saved: File("cookies").text());
  ```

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

  A saved jar is read after an update of Okkama too; it was refused as a whole when the list of public suffixes had changed.
  A jar keeps what servers set in practice (#1746), and `х` at the end of a value (#1748). What a jar adds to a request takes
  1.2 µs instead of 19.4 when it is empty and 2.8 instead of 36.5 with 300 cookies of a hundred sites.

- **The HTTP client repeats what may be repeated, and every wrapped client has its verbs (#1742).**

  ```okkama
  import "http" take Headers, Header, JsonBody;
  import "http/client" take HttpClient;
  import "http/client_policy" take ClientTimeouts, HttpProtocols;
  import "http/exchange" take ClientError;

  let client = HttpClient(redirects: 5, protocols: HttpProtocols.both,
      timeouts: ClientTimeouts(headers: Duration(seconds: 5.rat())));
  await client.get(url, Headers(Header("Accept", "text/csv")));
  try { await client.get(url); } catch ClientError.timeout(phase) { … }
  ```

  | Was | Is |
  |---|---|
  | `client.get(url)`, `head`, `options`, `delete` without headers | `client.get(url, headers)`, and so for every verb |
  | `Retrying(HttpClient())` of `http/retry` | `HttpClient()` |
  | a decorator has `response(request)` only | `HttpClient(Caching(…)).get(url)`: a client around any `Exchanging` |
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

  A GET no longer fails because the server closed a kept connection in the meantime; a POST then is `ClientError.stale` and is
  not sent twice. An address is looked up in the IANA registries in 0.4 µs instead of 2.8.
- **`html` is one module, and it reads a page as a browser does (#1737).**

  ```okkama
  import "html" take ParsedHtml, HtmlEvent, HtmlTag, EscapedHtml;

  for ParsedHtml(page).tags("a") -> link { link.attribute("href") else ""; }
  ParsedHtml(page).text();                         // the words, without scripts and styles
  for ParsedHtml(page) -> event {
      match event {
          case HtmlEvent.start(tag) { tag.name(); }
          case HtmlEvent.text(text) { text; }
          else {}
      }
  }
  HtmlTag("a", ["href": "/?a=1&b=2"]).string();    // <a href="/?a=1&amp;b=2">
  EscapedHtml(text).string();                      // the quotes too
  ```

  | Before | After |
  |---|---|
  | `import "html/entities"`, `"html/events"` | `import "html"` |
  | `EscapedHtml(text)` | `EscapedHtml(origin: text, quotes: false)` |
  | `EscapedHtml(origin: text, quotes: true)` | `EscapedHtml(text)` |
  | `for HtmlEvents(page) -> event { event.dispatch(handler); }`, `HandlingHtmlEvent`, `HtmlEventKind` | `for ParsedHtml(page) -> event { match event { … } }` |
  | `HtmlStartTag`, `HtmlAttribute`, `tag.attributes()` | `HtmlTag`, `tag.attribute(name)`, `has(name)`, `names()` |
  | `HtmlEndTag`, `HtmlText`, `HtmlComment`, `HtmlDeclaration`, `HtmlProcessingInstruction` and their roles | `HtmlEvent.end(name)`, `text`, `raw`, `comment`, `doctype`, `instruction(target, data)` |

  Tags are split by the tokenizer of the HTML standard: the contents of `title`, `textarea`, `script` and `style` are not
  tags, a tag that the page does not finish is dropped, the first of two attributes of one name counts. Markup without `>`
  no longer takes quadratic time. A program that escapes HTML, and so every one with templates or static files, starts 3 ms
  sooner; escaping a short text takes half the time.
- **`fs` is one module: a file and a directory are named by a string, and each does everything that can be done to it
  (#1725).**

  ```okkama
  import "fs" take File, Directory, FileMode;

  File("notes.txt").text();                        // opened, read and closed; also lines() and bytes()
  File("notes.txt").write("hello");                // also append(…); replace(…) in one step, durable
  File("notes.txt").copy("notes.bak");             // move, remove, link, exists, size, kind, stat, change_mode

  let log = File("app.log").opened(FileMode.appending);
  defer log.close();
  log.writeln("started");                          // text and bytes in any order, buffered until flush() or close()

  let source = Directory("src");
  source.directory("css").create(parents: true);
  for source.entries() -> entry { entry.name(); entry.kind(); }
  source.matching("**/*.ok");                      // descendants(), file("a.ok"), move, remove(contents: true)
  ```

  A small file is read in 11.8 µs (was 13.6), a megabyte of bytes in 58 µs (was 2.4 ms), 10,000 lines are written in 1.4 ms (was
  19.7), a tree of 1020 entries is walked in 0.85 ms (was 4.6). Breaking:
  - `fs/file`, `fs/directory`, `fs/entry`, `fs/error`, `fs/stat`, `fs/temp`, `fs/link`, `fs/lock` and `fs/glob` are `fs`;
    `fs/path`, `fs/root` and `fs/watch` stay;
  - `File(path: Path("a"), mode: m).text()` and `.binary()` are `File("a").opened(m)`, one `OpenFile` for text and bytes; a
    file is opened with a `Charset`, not with the name of an encoding;
  - `FileEntry` is `File` (`existence()` is `exists()`), `HardLink(a, b).create()` is `File(a).link(b)`;
  - `DirectoryEntries(origin: d)`, `Descendants(origin: d)` and `MatchingPaths(root: d, pattern: p)` are `d.entries()`,
    `d.descendants()` and `d.matching(p)`; `DirectoryTree(d).remove()` is `d.remove(contents: true)`;
  - `stat().times().modification()` is `stat().modified()`, also `accessed()`, `changed()` and `created()`, a `Maybe`, all to
    the nanosecond; `stat().identity().same(…)` is `stat().same(…)`;
  - `TemporaryDirectory.file(name)` is a `File`; a temporary file in it is `TemporaryFile(directory: scratch)`;
  - `FileError.invalid_operation(message)` and `failed(code, message)` are `refused(path, reason)` and
    `failed(path, code, message)`; new are `not_directory`, `is_directory`, `permission_denied` and `invalid_pattern`, which
    was `InvalidGlobPattern`; `InvalidPath` and `InvalidPermissionMode` are `InvalidArgument`;
  - `event.previous_path()` of `fs/watch` is `previous()`, a `Maybe`; `NativePathStyle().style()` is
    `path::Grammar::style`.
- **`encoding`: one error, usual defaults, a charset by its name, and faster codecs (#1721).**

  ```okkama
  import "encoding/base64" take Base64Decoded;
  import "encoding/binary" take IntegerBytes, ByteRange;
  import "encoding/charset" take Charset;
  import "encoding/error" take EncodingError;
  import "encoding/utf" take Utf8Decoded;

  try { Utf8Decoded(Base64Decoded(text).bytes()).string(); }
  catch EncodingError.malformed(encoding, offset) { … }        // one catch for the whole chain

  Base64Decoded(origin: token, padding: false).bytes();        // without =
  Utf8Decoded(log).lenient();                                  // U+FFFD in place of what is not UTF-8
  Charset("iso-8859-1").decoded(body);
  IntegerBytes(8080, 2).bytes();                               // unsigned and big-endian unless told
  ByteRange(frame, 2, 6).float();
  ```

  Of 64 KB: Base64 is read in 24 µs (was 298), hex in 29 µs (was 382), UTF-16 in 6.7 µs (was 212). Breaking:
  - `InvalidHex`, `InvalidBase64`, `InvalidBase32`, `InvalidBase85`, `InvalidUtf8`, `InvalidUtf16`, `InvalidUtf32`,
    `InvalidQuotedPrintable`, `InvalidPem`, `InvalidByteDecimal` and `InvalidAsciiByte` are
    `EncodingError.malformed(encoding, offset)`; `UnrepresentableAsciiCharacter` and `UnrepresentableLatin1Character` are
    `EncodingError.unrepresentable(encoding, offset)`;
  - `encoding/single_byte` is `encoding/charset`, `encoding/bytes` is part of `encoding/binary`;
  - `Binary(bytes, order).int(signedness)` is `ByteRange(bytes).int(signedness, order)`, `float(width)` is `float(order)`:
    the length says the width; `ByteRange.integer(…)` is `int(…)`.

  Everything that makes bytes here is a `ByteSource`. A request body may be in any charset that `Charset` knows.
- **`digest` is one module, and all of it runs in the runtime (#1720).**

  ```okkama
  import "digest" take Sha256, Blake2b, ReadDigest;

  Sha256("hello world").hex();
  Sha256().state(head).state(rest).bytes();
  ReadDigest(file.binary(), Sha256()).hex();       // a file or a stream
  Blake2b(origin: data, length: 20).hex();         // any length up to 64, 64 unless given
  ```

  MD5 and SHA-1 were computed in Okkama: SHA-1 of 64 KB takes 27 µs (was 12 ms), MD5 93 µs (was 1.6 ms). SHA-256 of a
  short text takes 0.28 µs (was 0.57). Breaking:
  - `digest/sha2`, `sha3`, `shake`, `blake2`, `legacy`, `read` and `state` are `digest`; `digest/host` and `digest/blocks`,
    which were insides, are gone;
  - `Blake2b(length, text)` is `Blake2b(text, length)`, `Blake2s` the same;
  - `Blake2bMac` and `Blake2sMac` are in `crypto/blake2`, next to `crypto/hmac`, and have `matches(tag)`;
  - `AsyncReadDigest.result()` is `digest()`; `ReadDigest` has `bytes()` and `hex()` and reads its source once;
    `continued(digest)` is the argument `digest`;
  - `InvalidShakeLength` and `InvalidBlake2Length` are `InvalidArgument`; `DigestInputTooLong`, `InvalidDigestBlock` and
    `InvalidDigestPadding` are gone.
- **`diff` compares texts of any size and writes a patch (#1719).**

  ```okkama
  import "diff" take Diff, DiffLine;

  let changes = Diff(before, after);          // two texts, or two arrays of lines
  changes.unified();                          // as `diff -u`, "" when nothing changed
  Diff(before: old, after: new, from: "a/app.ok", to: "b/app.ok").unified();   // for `git apply`

  for changes.lines() -> line {
      match line {
          case DiffLine.kept(text, before, after) { … }
          case DiffLine.removed(text, before) { … }
          case DiffLine.added(text, after) { … }
      }
  }
  ```

  It refused more than 512 lines or a line over 4096 characters, always had `left` and `right` in the header, and could
  not tell a text without a last line feed. 500 lines with 50 changes take 54 µs (was 148), 10,000 lines with 100 changes
  0.9 ms. A new block among like ones is shown whole, from its first line to its last. Breaking: `Diff(left:, right:)` is
  `Diff(before, after)`; `edits()` is `lines()`, `DiffEdit` and `DiffEditKind` are `DiffLine`, whose numbers begin with 1;
  `InvalidDiff`, `DiffLimitExceeded` and `UnavailableDiff` are gone, a negative context is `InvalidArgument`.
  `okkama fmt --check` compares files the same way. A failed `TextEquals` of `testing/check` shows the changed lines of a
  text of any size, under `--- expected` and `+++ actual`.
- **`debug`: `Dump` shows any value, on one line where it fits (#1717).**

  ```okkama
  import "debug" take Dump;

  Dump(order).string();
  // Order {
  //     id: 7,
  //     lines: @Line (2) [
  //         [0] Line { sku: "A-1", count: 2 },
  //         [1] Line { sku: "B-9", count: 1 }
  //     ],
  //     status: Status.sent("DHL", 3)
  // }
  Dump(order).line();                       // the same on one line, for a log
  Dump(value: order, depth: 2, items: 10);  // bounds, 8 levels and 100 items unless given
  ```

  Enums with data, `Maybe` and ranges were `<native>` and are shown as they are written. An empty array or map has its
  type (`@string (0) []`, was `@?`), a float always shows that it is one (`42.0`) with all its digits, and a field
  that a constructor has not set yet is `<not bound>` instead of an error. An object of two fields takes 0.8 µs (was
  5.5), the first ten of 20,000 numbers 1.4 µs (was 6 ms). Breaking: module `debug/dumper` is `debug`, `Dumper` is
  `Dump`; `all()` is `string()`; `max_depth(n)` and `max_items(n)` are the arguments `depth` and `items`; `render`,
  `array`, `map`, `object` and `more` were insides and are gone.
- **`db`: one module, one error, a pool of any database, a transaction around a block (#1715).**

  ```okkama
  let pool = DbPool(PostgresDatabase("postgres://app:secret@db/shop"));      // or SqliteDatabase(Path("app.db"))
  await pool.query("SELECT name FROM users WHERE id = $1", DbInteger(7)).one();

  for await (await db.query("SELECT id FROM big").rows()) -> row { row.int("id"); }

  let id = await Committed(db, async (change is Transaction) is int {        // rolled back if it throws
      let row = await change.query("INSERT INTO moves(amount) VALUES (10) RETURNING id").one();
      row.int("id");
  }).outcome();
  ```

  Before, a program imported from six modules to read a row, a pool took an adapter of each driver and all five of its
  options, a transaction was rolled back by hand, and a boolean had another name in each database. Reading rows is twice as
  fast on SQLite and PostgreSQL, one row by its key twice as fast on SQLite. Breaking:
  - `db/value`, `db/statement`, `db/row`, `db/read`, `db/query`, `db/connection`, `db/transaction`, `db/prepared`, `db/error`
    and `db/acquisition` are `db`; `db/sqlite/{backup,blob,script}` are `connection.backup`, `blob` and `script`;
  - values follow the SQL: `execution(sql, a, b)`, `query(sql, a, b)`, `prepared.query(a)`; a list is `values...`;
  - `SqliteConnector`, `SqliteAcquiring`, `PostgresConnector`, `PostgresAcquiring` and `DbPreparedPool` are gone: a pool takes
    the database, and everything that runs statements prepares them;
  - `connection.rows(statement)` and `Query(origin:, statement:)` are `db.query(sql).rows()`, for `for await`;
  - `integer`, `floating`, `flag` are `int`, `float`, `boolean`, which read both databases; `presence(name)` is `has(name)`;
    `affected_rows()` is `affected()`, a `Maybe<int>`; a `DbValue` of one's own says its `cell()`;
  - about twenty errors are `DbError`: `failed(kind, operation, code, message)`, `closed`, `busy`, `ended`, `indeterminate`,
    `no_rows`, `too_many_rows`, `over_limit(limit, what)`, `missing_column(name)`, `ambiguous_column(name)`,
    `malformed(column, expected, found)`; a wrong option is `InvalidArgument`;
  - `SqliteTransactions(db, mode)` is `SqliteOptions(transactions: mode)`; `PgTransport` and `PgCancelRoute` are
    `PostgresTransport`.

  New: `pool.execution` and `pool.query` for one statement, defaults for every option, `row.item(index)`.
- **`csv`: one module, LF and CRLF alike, streams walked with `for`, one error (#1714).**

  ```okkama
  for CsvRecords(text) -> record { record.int("age"); }
  for CsvReading(file.reading()) -> record { record.text("name"); }      // any length; for await for an upload
  Csv().row("name", "age").row("Ada", 36).string();                      // "name,age\r\nAda,36\r\n"
  ```

  Before, a text with LF line ends was `InvalidCsv` unless a dialect said LF, the byte order mark of a spreadsheet became a
  part of the first column's name, a stream stopped at 10,000 rows or 4 MiB and was read with `row()` until `EndOfCsv`, and a
  row could be written from strings only. Reading is 4 to 6 times faster, writing 15 times. Breaking:
  - `csv/input` and `csv/stream` are `csv`; `CsvInput(reading).read()` is `CsvReading(reading)`, or `CsvRows(bytes).items()`;
    `CsvStream(origin)` and `CsvRecords(origin: upload)` are `CsvReading(origin)`, which gives records, `record.values()` a row;
  - `CsvString(rows)` is `Csv(rows)`; `CsvRecord(fields: row).string()` is `Csv([row]).string()`; `CsvField` is gone;
  - `CsvDialect(";", "\"", "\n")` is `CsvDialect(delimiter: ";", line_ending: "\n")`, and its scanner is hidden;
  - the limits are one `CsvLimits(total_size:, rows:, row_size:, columns:, field_size:)`; there is none on the number of rows,
    nor on what is written, unless given;
  - twelve errors are `CsvError`: `invalid(offset, line, column, message)`, `over_limit(line, message)`,
    `missing_column(column)`, `missing(row, column)`, `malformed(row, column, expected, value)`, `empty_row(row)`; a wrong
    dialect or limit is `InvalidArgument`;
  - `record.maybe(name)` of a column that is not there is absent; `CsvRecords` passes blank lines over; an unclosed quote is
    reported where it opens; a row of one empty field is written as `""`.

  New: `float`, `number`, `has`, `names`, `values` and `row` of a record, `names:` for a text without a row of names,
  `items()` of `CsvRecords` and `CsvRows`, both from bytes too.
- **`crypto/x509`: one module, a certificate from its PEM text, a check in one line (#1712).**

  ```okkama
  let certificate = Certificate(pem);
  certificate.names();                      // ["example.com", "www.example.com"]
  certificate.ends();
  certificate.subject().string();           // "C=US, O=Example, CN=example.com"

  VerifiedCertificateChain(CertificateChain(pem), "example.com").leaf();      // CertificateError says why not
  ```

  Before, the check took a `CertificateChain`, a `TrustStore`, a `DnsCertificateIdentity(HostName("example.com"))`, an
  `Instant` and a `CertificatePurpose("1.3.6.1.5.5.7.3.1")`, from five modules. Breaking:
  - `crypto/x509/certificate`, `name`, `trust` and `value` are `crypto/x509`;
  - `ParsedCertificate(der).certificate()` is `Certificate(der)`, or `Certificate(pem)`; `der()` is `bytes()`, and there is
    `pem()`; `validity().starts()` and `ends()` are `starts()` and `ends()`; `names().dns()` and `ips()` are `names()` and
    `addresses()`;
  - what `extensions()` answered the certificate answers itself: `key_usages()`, `purposes()`, `authority()`,
    `path_limit()` as a `Maybe`, `extension(oid)` as a `Maybe`; `extensions()` is an array of `CertificateExtension`;
  - `DistinguishedName`, `RelativeDistinguishedName` and `NameAttribute` are `CertificateName` and
    `CertificateNameAttribute`: `common_name()`, `values(oid)`, `string()`, `groups()`;
  - `PemTrustStore(pem)` is `TrustedCertificates(pem)`; `DnsCertificateIdentity` and `IpCertificateIdentity` are
    `CertificateIdentity`, from a text, a `HostName` or an `IpAddress`; `CertificatePurpose` is an enum: `server`, `client`;
  - `VerifiedCertificateChain(chain, host, trust, purpose, at)`: the system's roots, a server and now unless told; `path()` is
    `certificates()`;
  - `CertificateVerificationFailed`, `CertificateFailure` and ten other errors are `CertificateError`; `invalid_chain(rule)`
    says which rule a chain breaks;
  - `ParsedPublicKey` of `crypto/key`, which `public_key()` answers, is a `PublicKey`: `spki()` is `bytes()`.

  A certificate is read 9 times faster and the roots of the system 12 times. A TLS client that trusts the system spent
  9 ms of every new connection on checking the signatures of all the roots; now it checks those that the server's chain
  names, in 0.4 ms.
- **`crypto`: a cipher that keeps its own nonce, keys from PEM files, one error (#1711).**

  ```okkama
  let key = SecretBytes(32);                                // a new random key
  let cipher = XChaCha20Poly1305(key);
  let sealed = cipher.sealed("balance: 42", "record 7");    // a fresh nonce stands in front
  cipher.opened_text(sealed, "record 7");

  Hmac(key, body).matches(request.header().text("X-Signature"));
  PasswordCheck(PasswordHash("correct horse").string(), attempt).matches();

  let token = JwtToken(claims, JwtKey(Ed25519PrivateKey(pem)), lifetime).string();
  JwtVerified(token, JwtKey(ParsedPublicKey(public_pem).verifying_key())).claims();
  ```

  Before, a program drew the nonce itself with `RandomNonce(entropy: SystemEntropy(), size: 12)`, kept it beside the
  message and gave it back to `opened(nonce, aad, sealed)`. Breaking:
  - `crypto` has what every module needs: `SecretBytes`, `Entropy`, `SystemEntropy`, `ConstantTimeEqual`, `SecureHash`,
    `CryptoError`. `crypto/cipher` has the ciphers, `crypto/key` all keys that sign. `crypto/error`, `secret`, `nonce`,
    `constant_time`, `aead`, `aes_gcm`, `chacha20_poly1305`, `ed25519`, `ecdsa`, `rsa` and `key_format` are gone;
  - `AesGcm(key)`, `ChaCha20Poly1305(key)` and `XChaCha20Poly1305(key)` put a new nonce in front of every message:
    `sealed(message, context)`, `opened(sealed, context)`. For a protocol with nonces of its own, `AesGcm(key, nonce)` adds
    nothing to the message. The role `Sealing` is `Cipher`;
  - `export_bytes()` of a secret is `bytes()`, and there is `text()`; `ExportedSecret` and `RandomNonce` are gone:
    `entropy.bytes(12)`;
  - `Hmac(key, message)` is HMAC-SHA-256, another hash comes last: `Hmac(key, message, SecureHash.sha512)`; `HmacHash`,
    `KdfHash` and `RsaHash` are one `SecureHash`; `HkdfSecret` is `Hkdf(input, info, salt)`, `Pbkdf2Secret` is
    `Pbkdf2(password, salt, rounds)`;
  - `PasswordHash` and `PasswordCheck` take the password as text or as a secret; the policy and the entropy have defaults.
    `Argon2Policy(memory:, iterations:, parallelism:)`;
  - a private or public key is made from the text of a PEM file or from its document, and `pem()` writes it back;
    `PrivateKeyPem`, `PublicKeyPem` and the curve beside a document are gone. The operations of RSA take no entropy: the
    host never used it. An RSA key of a PEM file signs by PKCS #1 v1.5 with SHA-256, it refused before;
  - one `JwtKey` for every kind of key, which says the algorithm itself, instead of `JwtHmacKey`, `JwtRsaKey`, `JwtEcdsaKey`
    and `JwtEd25519Key` with a `JwtAlgorithm`; `JwtKeys.key(id)` is `get(id)`;
  - `InvalidCryptoInput`, `AuthenticationFailed` and `CryptoUnavailable` are `CryptoError.invalid`,
    `authentication_failed` and `unsupported`; nine errors of JWT are `JwtError`; a wrong argument is `InvalidArgument`, a
    closed secret `InvalidState`;
  - `X25519PrivateKey()` makes a key; `raw()` of the public one is `bytes()`.

  New: JWT with RSA-PSS (PS256, PS384, PS512), HMAC tags compared as hex, HKDF and PBKDF2 over SHA-224 and SHA-3.
- **`config`: settings from everywhere they can be given, read by a dotted name (#1709).**

  ```okkama
  let settings = Settings(
      Setting("server.port", 8080),                         // a default
      TomlSettings(text, "app.toml"),
      EnvironmentSettings(["APP_PORT": "server.port"]),
      call.settings(),                                      // the command line
  );
  settings.int("server.port");
  settings.maybe("server.debug").boolean() else false;
  settings.get("server").text("host");
  settings.source("server.port");                           // "$APP_PORT"
  ```

  Before, a name was `SettingKey("server", "port")`, an environment variable `EnvironmentBinding(name:, key:)`, a source
  `SettingSource(kind: SettingSourceKind.document, name: "app.toml")`, and the layers a `LayeredSettings`. Breaking:
  - `config/key`, `config/source` and `config/value` are `config`; `SettingKey`, `SettingEntry`, `SettingOverlay`,
    `LayeredSettings`, `ScalarSetting`, `ScalarSettingOr` and `EnvironmentBinding` are gone: `Setting` and `Settings` do
    their work, and anything with `entries()` is a source, `SettingSource`;
  - `int(name)`, `text(name)`, `float(name)` require the setting; one that may be absent is read by `maybe(name)`. `bool`
    is `boolean`, `texts` is `list`, `membership` is `has`;
  - `TomlSettings`, `JsonSettings` and `IniSettings` take the text or the parsed document, and a name; a JSON `null` is no
    setting, it was the text "null";
  - `ParsedIni(text).root()` is the document, `get(section)` a section, read as settings are: `int(name)`,
    `maybe(name).boolean()`. `document.string()` writes it, with quotes only where they are needed; `IniContent`,
    `IniWriting`, `IniString` and the size limits are gone;
  - in `cli` the `key` of an `Option`, a `Flag` and an `Operand` is a string: `Option(name: "port", key: "server.port")`;
  - seven errors are `SettingError`, ten of INI `IniError`. A failure names the full key, the value and its source.

  New: `EnvironmentSettings("APP_")` takes every variable of a prefix, `APP_SERVER__PORT` as `server.port`. A TOML file of
  100 settings is read in 75 µs instead of 178, one setting in 0.11 instead of 1.20.
- **`compression`: text in and out, one kind of codec, writing through it (#1708).** The five formats are used alike:

  ```okkama
  let packed = GzipCompressed("tea ".repeat(1000)).bytes();
  GzipDecompressed(packed).text();
  let tar = TarWriting(CodedWriting(file, GzipCompressor()));        // a .tar.gz
  for TarReading(CodedReading(file, GzipDecompressor())) -> entry { … }
  ```

  Before, text went through `Utf8Encoded(text).bytes()` and back through `Utf8Decoded(…).string()`, a limit was required,
  and nothing wrote through a codec. Breaking:
  - `Compressing` and `Decompressing` are the role `Coding`: `write(piece)` gives the bytes that are ready and `finish()`
    the last ones. `output()`, `finished()`, `close()` and `closed()` are gone, and so is what stood behind them,
    `CompressionOutput` and `DecompressionBudget`;
  - `CompressedReading(origin:, compressor:)` and `DecompressedReading(origin:, decompressor:)` are
    `CodedReading(origin, codec)`; new is `CodedWriting(sink, codec)`, whose `close()` writes the end of the stream;
  - `compression/state` and `compression/read` are `compression`;
  - `CompressionLimitExceeded`, `InvalidCompressedData` and `UnsupportedCompression` are `CompressionError.over_limit`,
    `damaged` and `unsupported`, beside `not_text`; `InvalidCompressionLimit` is `InvalidArgument`.

  A limit is 1 GiB unless told another. Unpacking gzip, zlib and deflate takes less than half the time: 883 KB of log lines
  0.46 ms instead of 1.10, a JSON text of 85 bytes 1.5 µs instead of 4.0.
- **`compare` has a descending key and a key of two: `Descending(key)` and `Keys(first, second)` (#1707).** By club, the
  slowest of a club first:

  ```okkama
  SortedBy(runners, (r is Runner) is Keys<string, Descending<int>> {
      Keys(r.club(), Descending(r.minutes()));
  });
  ```

  Before, each such order was an object of its own with an `order` action. They nest, keep the places of equal items and
  work in `SortedBy`, `ExtremesBy`, `Heap` and with `<`. Keys made of numbers and texts are compared by the runtime:
  10 000 items by two integers take 0.5 ms, with the object written by hand 3.1 ms.
- **`archive` is one module with one way to use it (#1675).** Making and reading an archive takes what it says and
  nothing more, and TAR and ZIP have the same actions:

  ```okkama
  let bytes = ZipArchive(ArchiveDirectory("docs"), ArchiveFile("docs/a.txt", "hello")).bytes();
  ParsedZip(bytes).get("docs/a.txt").text();
  for TarReading(input) -> entry { … }
  ```

  Before, one file was `ArchiveFile(path: ArchivePath("docs/a.txt"), metadata: ArchiveMetadata(modified: …, comment: ""),
  text: "hello")`, and what was read from a TAR archive gave its bytes only to a visitor of six actions. Breaking:
  - `archive/entry`, `/limits`, `/metadata`, `/path` and `/stream` are `archive`;
  - an entry has a `string` path and `kind()`, `size()`, `bytes()`, `text()`, `target()`, `device()` instead of
    `accept(visitor)`; `ArchiveSymbolicLink` and `ArchiveHardLink` are `ArchiveLink`, `ArchiveEntryKind` is `ArchiveKind`;
  - metadata and limits have defaults; times are `Instant`; `mode()` and `owner()` are `Maybe`; `ArchiveOwnership` is
    `ArchiveOwner(user:, group:, user_id:, group_id:)`;
  - `ParsedTar(bytes)` and the new `ParsedZip(bytes)` have `entries()`, `get(path)` and `has(path)`; `ZipArchive(entries)`
    now makes an archive, as `TarArchive` does; reading a ZIP entry needs no `await`;
  - `TarWriting` and `ZipWriting` have `add(entry)` and `close()`; `TarReading` is walked by `for`;
  - `ZipCompression` is `smallest`, `stored` or `deflated(level)`;
  - thirteen error enums are one, `ArchiveError`.

  New: ZIP entries keep permissions, times, comments and symbolic links; archives made by `tar` on macOS and by
  `tar -C dir -c .` are read, they were refused. A TAR archive of 4000 small files is written in 24 ms instead of 415
  and read in 15 instead of 318. Every changed name: `docs/std-revision-log.md`.
- **`async` takes futures as they are and is walked by `for await` (#1679).**

  ```okkama
  let pages = await AllFutures(first.page(), second.page()).results();   // pages[0]
  for await FutureCompletions(jobs...) -> done { … }
  for await SelectedReceiving(shop.receiving(), phone.receiving()) -> order { … }
  await Within(origin: client.request(), limit: limit).outcome();
  ```

  Before, the futures had to be in an array of a declared type, `AllFutures(origins: pending)`, the results were a
  `Sequencing<T>` read with `item(1)`, and every deadline named `clock: SystemClock()`. `origins:`, `receivers:` and
  `clock:` still work. Breaking: `AllFutures.results()` is `@T`; a wrong argument of `Channel`, `SelectedReceiving`,
  `Semaphore` and `Barrier` is `InvalidArgument` and a second `item()` of a selection `InvalidState`, instead of
  `InvalidChannelCapacity`, `EmptyChannelSelection`, `DuplicateChannelReceiver`, `InvalidPermitCount`,
  `InvalidPartyCount` and `ConcurrentChannelSelection`.
- Groups and queues of many tasks are linear (#1679): starting 80 000 tasks that wait for one `Event` took 7463 ns a task
  and takes 195; cancelling 40 000 that wait for a `Lock`, 28042 and 262, for a `Channel`, 28330 and 370.
- **`calendar` is `Year`, `Month`, `Week` and `IsoWeek`, each made from its numbers or from a date (#1685).**

  ```okkama
  for Month(2026, 8) -> date { … }
  Month(today).shifted(1).last();
  month.weeks();                       // rows of a wall calendar; weeks(Weekday.sunday)
  IsoWeek(today).string();             // "2026-W33"
  ```

  Before, a month could not list its dates, `MonthDates(origin: YearMonth(year: 2026, month: 8))` did, the rows were
  `CalendarMonth(origin: month, first_weekday: Weekday.monday)`, and the ISO week of a date could not be asked for.
  New: `shifted`, `contains` and text for months and weeks, `Month(date)`, `Year(date)`, `Week(date)`, `IsoWeek(date)`,
  a year walks its months and an ISO week its dates. Breaking: `YearMonth` and `MonthDates` are `Month`; `CalendarMonth`
  is `month.weeks(first)`; `CalendarWeek(start)` is `Week(date, first)`, which begins on Monday unless told otherwise;
  `InvalidYearMonth`, `InvalidCalendarMonth` and `InvalidIsoWeek` are `InvalidDate`. Walking a month's rows takes 1.5 µs
  instead of 59, its dates 0.6 instead of 1.0.
- **`cbor` reads members by key as `json` does (#1689).** `order.int("id")`, `text`, `float`, `rat`, `boolean`, `bytes`
  and `list` take a text or an integer key; before, it was `order.get("id").int()`. An entry with an integer key takes
  scalars: `CborEntry(1, -7)`, before `CborEntry(1, Cbor(-7))`. An error names the place of the value as an RFC 6901
  pointer, `CborError.wrong_kind("/orders/1/id", …)`, and so does the new `value.pointer()`. Breaking:
  `CborError.missing_key(key)` and `missing_index(index, size)` are `missing(pointer)`; `wrong_kind` and
  `unrepresentable` begin with the pointer; a key repeated in a map being built is `duplicate_key(key)`, was
  `repeated_key`, and in decoded bytes `duplicate_key_at(offset)`, was `duplicate_key`; a wrong limit is
  `InvalidArgument`, was `CborError.invalid_limit`; `CborMaybeReader.items()` is `list()`. Reading a member takes 59 ns
  instead of 220.
- Whole division `(a / b).int()` and `int(a / b)` of integers is one machine operation (#1686), not a rational that is
  then truncated: 3 ns instead of 49. The result and the error of a zero divisor are the same. Dates gain most: the date
  of a day number took 583 ns and takes 49. Bytecode is SPB 22 (`int.div`): rebuild `.spb` files.
- `fs/stat`: `PermissionMode.bits()` gives the number back (#1675).
- Bytes go to and from the natives of compression, checksums, digests, HPACK and JSON lines as one copy of memory, not one
  value at a time (#1674). For 9 MB: CRC-32 67 → 0.35 ms, deflate 56 → 8, inflate 39 → 7.
- `template` is now a Mojolicious-style runtime template engine instead of the Mustache one (#1647). `TextTemplate`
  and `HtmlTemplate` take a source, `includes` (name → source) and custom `filters`, and render `%string:string`
  values: `<%= key %>` (HTML-escaped in `HtmlTemplate`), `<%== key %>` (raw), filters left to right
  (`<%= q | url %>`), `<%= include "footer" %>`, `<%# … %>`, `<%%` and `=%>`, the tag syntax of `template2`.
  Shipped filters in `template/filter`: `html`, `url`, `json`, `js`, `safe_url`; custom ones implement
  `TemplateFilter`. No context refusals or implicit checks. `HtmlTemplate.rendering(values)` goes into `HtmlReply`.
  Breaking: the Mustache modules (`template/compile`, `engine`, `html`, `html_library`, `json`, `library`, `model`,
  `path`, `render`, `sections`, `tree`) are gone; sections and loops move to `template2`.
- `template2` takes the same filters (#1647): `<%= expr | url %>`, `%= expr | f("a", 3)`, custom ones declared with
  `% filter slug = filters.Slug();`; bitwise OR inside a tag needs parentheses, `<%= (a | b) %>`. The generator no
  longer refuses values by HTML context (event and `style` attributes, `<script>`, unquoted and raw attributes) and
  no longer checks URLs implicitly: `href="<%= link %>"` is escaped and written as is, `| safe_url` checks it on
  request. `<%= %>` also escapes quotes everywhere. `template/html_state` is gone.
- `template2` generator fixes (#1653): multi-line strings inside tags keep their exact text; malformed `% params`
  and stray `}` are generation errors at the template position instead of crashes; `qw` words, regexes with spaces
  between parts and non-nesting block comments are scanned like the Okkama lexer; a wrapper call without arguments
  generates valid code.

- New `representation`: one way for application data to describe itself to any consumer. `Record(Field("name", "Ada"))`,
  `Sequence(…)` and `Rows(orders, (o is Order) is @Field { … })` (a row is projected only when it is entered) compose
  service results without a page class, builder, reflection or JSON tree. `representation/checked` enforces the
  protocol (exactly one delivery, unique names, no reentry, depth and member bounds); `representation/json` writes
  JSON straight from the description and reads an existing `Json`. `JsonReply(value: page)` in `web/reply` answers
  with it. See `docs/representation.md` (#1644, #1646).
- `template2` compiles each `.tok` to one flat keyed action, called as
  `Template2().render(=> "posts", :posts)` through `import "template2" take Template2;`.
  `% params` retains types, imports and defaults; unknown keys and invalid arguments
  are compile errors. Mojo-style escaping, named includes/layouts,
  captures, streaming `write`, `.html()` and source maps remain available.
  Blade owns generation and regeneration; editor completion, signatures,
  definitions, typo fixes and “Add key” work with source templates (#1622, #1626, #1629).
- `std/web/app`: `WebApplication(routes: routes, prefork: Prefork(processes: 4))` lets `listen()` serve from four
  processes that share the port, so a server uses more than one CPU: a blog page with SQLite, 4 CPUs, 60 connections went
  from 3800 to 14800 requests a second. `Prefork()` is one process for each CPU; without it nothing changes. The
  processes share no memory: sessions, limits and caches kept in it are each process's own. `OKKAMA_WORKER` is a
  process's number. Dead processes are replaced, with a limit; SIGTERM lets requests finish; none outlives the first
  process. Linux and macOS; TCP only (#1670).
- `std/web/reply`: `HtmlReply` takes a template2 page (`HtmlReply(Template2().render(=> "feedback/form", …))`) or `Html` as well as a string, with status and headers (#1627).
- `std/template`: quoted URL attributes (`href`, `src`, `action`, …) accept http, https, mailto and relative references and refuse other schemes, including concealed ones; `title` and `textarea` take escaped text; common form attributes accept values. Names are also found in enclosing contexts. `HtmlTemplate` takes `TemplatePartials` for layouts (#1623).
- **`checksum` is one module, and a checksum is a digest too (#1691).**

  ```okkama
  import "checksum" take Crc32;

  Crc32("123456789").hex();                                  // "cbf43926"
  Crc32(head).state(rest).bytes();                           // four bytes, the highest first
  ReadDigest(origin: file, digest: Crc32()).digest().hex();  // of a file or a stream
  ```

  Before, text had to be encoded first and `checksum()`, an `int`, was the only answer. Breaking: `checksum/crc`,
  `checksum/adler32` and `checksum/state` are `checksum`; a wrong initial value is `InvalidArgument` instead of
  `InvalidChecksumInitial`. CRC-16 takes 261 µs a megabyte instead of 2561, Adler-32 74 instead of 328, and a
  CRC-32 of 16 bytes 28 ns instead of 127.
- **`cli`: help on every command and reports ready to print (#1695).**

  ```okkama
  import "cli" take CliCommand, CliFailure;

  try {
      let call = todo.invocation();                   // the arguments of the process
      if call.command() == done { close(call.int("ID") else 0); }
      0;
  }
  catch CliFailure.help(usage) { Stdout().write(usage); 0; }
  catch CliFailure.mistake(report, _) { Stderr().write(report); 2; }
  ```

  Every command answers `--help` and `-h`, a subcommand with a required operand too; it used to answer "missing
  required operand". A report names the whole command: `todo done: ID is missing`, then `Try 'todo done --help'.`
  `call.text`, `int`, `float`, `bool` and `texts` read operands by name, and `call.mistake("top", "expected 0 or
  more")` is the program's own refusal in the same words. Usage has two columns wrapped at words. Any number of
  arguments is read; reading four takes 2.0 µs instead of 3.7.

  Breaking: `cli/command` is `cli`; a declared `help` flag is refused, remove it; `CliFailure.detailed(index, token,
  message)` is `CliFailure.mistake(report, index)`; `usage(program:, width:)` is `usage(width)` and
  `completion(program:, shell:)` is `completion(shell)`; `InvalidCommandSyntax`, `UndeclaredCliName` and
  `InvalidHelpWidth` are `InvalidArgument`; `InvalidArgumentEncoding` and `ArgumentLimitExceeded` are
  `ArgumentFailure.encoding(index, offset)` and `ArgumentFailure.limit`.
- **`collections`: sets with `+` and `-`, a heap that can be walked, and counts by frequency (#1702).**

  ```okkama
  let names = OrderedSet(["Ada", "Lin"]) + "Grace" - "Lin";
  "Grace" in names;                                     // true
  Frequencies(words).common()[0].item();                // the most frequent word
  for Heap(jobs) + urgent -> job { … }                  // from the least to the greatest
  for Chained(header, rows, footer) -> line { … }
  Taken(Filtered(users, active), 10);                   // arguments by place or by name
  ```

  Before, `set.addition(x)` gave a `Set<T>` wrapped around the old one, `heap.top()` and `heap.remainder()` were the only
  way through a heap, and the most frequent word took a loop. Breaking:
  - `addition` and `difference` of a set are `+` and `-`; `SetWith`, `SetWithout`, `AbsentFrom`, `DifferentFrom` and
    `DistinctList` are gone;
  - `OrderedSet` and `Frequencies` take values that can be map keys; `LinearSet` and `LinearFrequencies` take the others,
    such as arrays; `KeyedFrequencies(xs)` is `Frequencies(xs).counts()`;
  - `Heap.top`, `remainder`, `addition` are `first`, `tail`, `+`;
  - `Chained(origins: parts)` is `Flattened(parts)`, and `Flattened` is in `collections/combining`;
  - `EmptyListAccess` and `EmptyDequeAccess` are `EmptySequence`; `EnumerationOverflow` is gone.

  At 10 000 items, ns an item: taking all from a `Heap` 59 instead of 650, making a `KeyedSet` 101 instead of 617,
  `Frequencies` 60 instead of 301, `SortedBy` an integer 27 instead of 311, a queue on `Deque` 83 instead of 726.
  Every changed name: `docs/std-revision-log.md`.

### Tools

- `okkama fmt` and editor formatting keep short single-expression actions,
  computed fields, collection blocks and braced match arms on one line
  (#1812, #1806). The 100-column limit includes indentation and punctuation.
  Long chains wrap at calls. Arm spelling and optional semicolons stay as written.
- The REPL takes a backtick string of several lines, and a bracket or a quote in its text, or in a regex, no longer opens
  a continuation (#1813).
- `okkama man` shows the automatic constructor of an object that declares none: `Customer(:name, :age)` (#1813).
- Completion after `object::` offers the object's views, and after `object::View::` the view's computed fields; it offered
  the object's actions (#1814).
- `okkama lint` advises to leave an unread field out of `let (:name, :age) = card;`. The old advice, `_age`, named another
  field (#1813).
- A `const` made of a backtick string with a substitution is refused with the substitution as the reason (#1813).
- The guides of `okkama agents` are at Application Design v0.7, Project Layout v0.5 and Design Evaluation v0.3 (#1789), with
  the same idioms, criteria, scales, IDs and commands. A claim about excess authority names the consumer, the path and the
  promise: a permitted call counts even when nobody makes it, and creating another object is an independent path that counts only
  if the promise covers it (`design AD-03`, `evaluate OI-013`). `design AD-05` tries removal before a new boundary, `design
  AD-09` matches the evidence to the claim. `layout PL-02` and `PL-06` compare a file of the same build module with an import and
  ask which tests the command reaches. `evaluate D-08` tells a longer search from two places that must change together.
- The long guides of `okkama agents` can be read in pieces, by a tool that shows only so much of an output (#1736):
  `okkama agents language --index` lists the sections with their sizes and the steps to read the guide in, each at most
  24 KiB and ending with the command of the next one. `okkama agents language 3.5`, `style 1.2` or `design 0-5` prints a
  section or a range, `okkama agents std http` one group of std's modules, `okkama agents idioms OI-013 --accepted` the
  accepted text alone. The entry page, the help and the start of each long guide give the size and the first step.
  Before, `language` printed 90 KB at once. The full guides, IDs, names and JSON fields stay; the JSON gains `bytes`,
  `index` and `reading`.
- `okkama agents`, its workflow, the evaluation protocol and the written `AGENTS.md` separate a change from a review
  (#1736): a request for a review is no permission to edit or to run the project. A table says which commands only read
  (`check`, `lint`, `fmt --check`) and which may write or run code (`blade check` and `blade test` run generators).
  `okkama agents init --check` reports an `AGENTS.md` written before this.
- The `accessor` note of `okkama lint` asks instead of ordering (#1736): "Does the caller need the promised value, or is it
  making a decision that belongs to `Invoice`? A semantic query can legitimately return a stored value." The code, the
  severity, the place and the idiom are as before. `okkama --help` says that lint exits 1 for errors and warnings and 0
  for notes alone, and that `fmt --check` exits 1 when a file would change.
- The evaluation guide is at revision 0.2.1 (#1736), with the same scales: two neighbouring OI marks that fit the same facts
  give the lower one, a missing fact stays insufficient evidence, and D-08 shows a one-file program at 8, 9 and 10.
- `okkama agents idioms` prints the 18 accepted idioms, offline (#1730): a short definition of each with when it applies,
  the question to ask and its limit; `idioms OI-013` the accepted text with an example, a counterexample and exceptions;
  `--checklist` one question per idiom; each also as JSON with the revision of the catalogue. The entry page, the help,
  `AGENTS.md` and `CLAUDE.md` send an agent there before it proposes a design or a verdict. `okkama agents init --check`
  now also tells a file that an earlier build of the same version wrote.
- `okkama agents evaluate` prints Design Evaluation v0.2, a method to review and compare designs by hand (#1734): the
  protocol, a card for each of the 18 idioms and of ten design properties with levels from 0 to 10, scoring, calibration and
  the form of the report. `evaluate D-04`, `evaluate OI-013`, `evaluate protocol`, `--checklist`, each also as JSON. It only
  prints: the reviewer reads the code and gives the scores.
- `okkama agents design` is Application Design v0.6 (#1732): five questions to the object model, relations between
  constructor arguments, what each side of a contract may claim, grounds for a stronger result. Every section names its
  idioms.
- `okkama agents layout` is Project Layout v0.4 (#1733): what each boundary costs, one owner for paired operations,
  agreements that imports do not show, the price of making a name public.
- `blade new` makes a project with a first test: `src/main.ok` has an object, `main` and a `test` block, so `blade test`
  passes at once and shows where tests go. It used to end in "Test run requires at least one test", exit status 4
  (#1683).
- `okkama agents` teaches application design and project layout offline (#1680): `okkama agents design` and
  `okkama agents layout`, their checklists alone (`--checklist`) or the section of one (`design AD-06`,
  `layout PL-03`), each also as JSON. The entry page, `AGENTS.md` and `CLAUDE.md` route an agent by task, and
  `okkama agents init --check` also checks a `CLAUDE.md` it wrote.
- The language reference, the style guide and the workflow of `okkama agents` were audited against the accepted
  idioms (#1680): construction, caps, roles, fakes, keyed actions, equality and successors now say what the catalogue
  says; the workflow covers Blade projects and running the tests of every module, which `blade test` does not.
- `okkama man` and `okkama agents std` list the top-level std modules once, before the directories; `okkama agents
  std` leaves out std's internal modules. `okkama lint --help` names the two word-list rules.
- `okkama lint` takes the files of a module together, as `okkama check` does: `okkama lint shop/*.ok`. A file whose
  siblings were given with it no longer reports their names as unknown, and each finding is printed once (#1640).
- `okkama lint`, `okkama check` and the editor keep the findings of a file with a syntax error for the declarations that
  parsed. One missing bracket used to hide every finding of the file until it was fixed (#1641).
- A default value is linted where it is declared. Its findings appeared again at every call that left the argument out,
  and an unused default had none (#1642).
- Blade runs a project's own generator again when a module it imports changes, not only when its main file does (#1625).
- A program too large for the numbers in its bytecode is a compile error that names the table and the limit, never a
  damaged program (#1630).
- VS Code extension 0.15.3 highlights `[+] xs` and the other bracketed metaoperators (#1661).
- VS Code extension 0.15.2 highlights `% filter name = …` in `.tok` templates (#1647).
- Stack traces and compiler diagnostics name a keyed action as declared, `Box.at(=> K)`: `okkama run`, `okkama exec` (with or without the map), `OKKAMA_TRACE=vm`, infinite recursion, endless specialization and an action called before its object is built (#1643).
- New lint note `keyed-forwarding` (OI-060): every public variant of a keyed family, three or more, only hands its parameters unchanged to an ordinary public action of another public object, over at least three objects and three actions. It asks whether the keys name one behavior; adapted arguments, shared verbs, catalogues, queries and executors with their own steps stay quiet. A note never changes lint's exit status (#1635).
- `okkama lint` and the editor link an idiom finding to its page in the Okkama idiom catalogue: `accessor` (OI-002), `hidden-error` (OI-038) and `non-exhaustive-match` (OI-028). Lint prints `    = idiom OI-NNN (title): URL` under the finding; the editor sets the diagnostic's `codeDescription`. A generated file (first line `// Generated by … Do not edit.`) gets no lint finding; its errors still show (#1633).
- `okkama lint` and the editor name a keyed action as its declaration spells it, `get(=> "email")`, in the `accessor`, `unused-hidden` and `hidden-error` findings, never by an internal name (#1634).
- The compiler checks and lowers objects with many actions in linear time: 100,000 actions in one object build in under a second (#1631).
- Blade writes generated modules to `target/generated/`, mirroring input paths. Project imports and LSP overlays resolve these build artifacts without committing them; a source module beside its template conflicts with its generated module (#1628).

- Editor support for `.tok` templates: HTML and Okkama highlighting in VS Code 0.15.0; source-mapped diagnostics, hover, completion, signature help, definitions and template symbols in `okkama lsp` (#1624).
- Blade runs `[[generate]]` code generators before build, run, test and check, and with `blade generate`: each input file becomes an Okkama module under `target/generated/`, regenerated only when its input, generator or toolchain changes. New `blade test` and `blade check` (#1621).

### Fixed

- A log file that rotates goes on after a write or a rotation failed. The first error was thrown at every later record, so a disk
  that was full for a second ended the log until the program was started again (#1786).
- `QueuedLogs` and `SyslogLogs` go on after a record that was not delivered: it is counted in `dropped()`, and the next one is sent.
  One record too long for a datagram, or a restart of the syslog daemon, ended logging for good (#1787).
- `RedactedLogs` hides a field at any depth. A password inside another field, as in `{"user": {"password": …}}`, was written
  as it is (#1788).
- The REPL goes on after an error enum with data in two or more cases, such as `JsonError`. Every input after `import "json"`
  with a use of it failed: "the session program repeats the object name" (#1779).
- A `.gz` file made of several streams (`cat a.gz b.gz`, `pigz`, `bgzip`) and a `.zst` file of several frames were
  "damaged": what followed the first one was an error. They are read as one, as RFC 1952 and RFC 8878 have it (#1708).
- A queue made of a plain array, `queue + [job]` and `queue.drop(1)`, takes the same time a step at any length. Every
  step copied the whole array: two in and one out took 72 µs a step at 100 000 items and take 0.12 (#1703).
- Counting with a map takes time per word that does not grow with the text: `found + [word: (found[word] else 0) + 1]` in a
  `reduce` that starts from `[:]` grows the map in place although the block reads it; every step copied a path of the
  map. Counting 100 000 items takes 56 ns an item instead of 630 (#1698).
- Bytes gathered with `+` one part at a time take linear time, as arrays and strings do; every step copied all of them.
  Gathering 200 KB two bytes at a time takes 26 ns a step instead of 6979. A slice that keeps at least half of a long
  `@byte` shares its bytes, so taking heads off a buffer is linear too (#1690).
- `Instant.string()` takes about a fourteenth of the time it took: it went through `LocalDateTime` arithmetic in big
  rationals, and now asks the runtime for the text, as `Rfc3339` has done since #1180. The text and the errors are the
  same (#1668).
- A thread that spins for another one's answer offers its CPU while it does (#1669). The scheduler and a SQLite worker
  spin up to 50 µs for each other; when more threads had work than there were CPUs, those spins kept it waiting. Four
  processes of a web server with SQLite on four CPUs now answer 2.6 times as many requests; one process as before.
- A server under a CPU quota (`docker --cpus`, a Kubernetes CPU limit) is no longer stopped for the time it spins. Spins
  now take only what the program's work leaves of the quota. With two CPUs of quota on a machine with four, a blog page
  with SQLite answers about a fifth more requests at 8 and 60 connections, and as many as before at one (#1672).
  A quota of one CPU on a machine with several is treated the same way (#1706): a program that sends SQLite one query
  after another takes about a fifth less time than without spins, and a busy server answers as many requests.

## [0.12.6] — 2026-12-27

A fix release of the stable line. A program that compiled with 0.12.5 compiles with 0.12.6 and needs no change. HTTP streams of
any length are read and written to their end, forms and events come through as browsers and servers send them, a WebSocket that
is refused gets an answer, and `robots.txt` and redirects follow what sites do. A value made by one argument of a call is no
longer destroyed by another.

### Fixed

- `FormText` reads a field of a multipart form that names no charset as UTF-8, which is what browsers send. A field with any
  letter beyond ASCII failed with `InvalidAsciiByte` (#1758).
- `FileReply` sends its file on a route that ends with a slash too. The answer to `GET /report/` was 404 (#1760).
- A server answers a request that opens no WebSocket: 403 for an `Origin` that it does not take, 426 for a plain GET or another
  version of the protocol, 400 for a malformed one. It closed the connection without a word (#1762).
- A WebSocket may be closed with any code from 3000 to 3999. A client that closed with 3001 was answered with 1002, a violation
  (#1762).
- `ServerEvents` reads an event whose data is one line of up to 1 MiB, which is what `EventBody` writes. A line longer than 8 KB
  ended the stream with `EventStreamLimit` (#1763).
- `RobotsPolicy` keeps the rules of a crawler whose name has a digit or a version, such as `MJ12bot` or `Bad/1.0`, to that
  crawler. They went to the group before, so that a site which shuts out one of them was closed to everybody. A `Crawl-delay` ends
  the list of names as a rule does. A page in place of `robots.txt`, and a line that is not UTF-8, no longer fail the whole
  file (#1765).
- `Redirecting` and `HttpClient(redirects: …)` follow a redirect to a URL seen before, up to the limit. A site that checks for
  cookies sends its visitors away and back, and that was `RedirectLoop` (#1766).
- `http/xmlrpc` reads a double with an exponent, such as `1e-05`. The specification has none, but Python writes every small and
  every large float that way, and the whole call or response was refused (#1769).
- `http/xmlrpc` keeps the carriage returns of a string, of the name of a member and of a fault. They were written as they are,
  and a reader of XML turns `\r\n` into `\n` (#1770).
- A chunked body of HTTP/1.1 is read and written to its end. The sizes of the chunks were counted against the limit for a head,
  64 KiB, so that a stream of events ended with an error after some thirteen thousand of them, and a download in chunks of
  4 KiB after 32 MiB (#1772).
- A value that a call made is not destroyed before the call that takes it. In `gone(inner(board), board.busy())` the action `busy`
  could reach the value of `inner` through an `Atomic`, took it for its own and destroyed it, and `gone` got a destroyed object.
  The same for the operands of a constructor, an enum case, an array and a map, and for a receiver (#1753).

## [0.12.5] — 2026-12-27

A fix release of the stable line. A program that compiled with 0.12.4 compiles with 0.12.5 and needs no change. The fixes are
mostly for HTTP clients: the cache no longer hangs or refuses requests, the jar keeps the cookies that servers set, and digest
authentication goes on for as long as the program does. A `defer` no longer destroys the value an action returns.

### Fixed

- `HtmlEvents` reads a page whose tags have no `>` in time proportional to its length. The end of each tag was looked for up
  to the end of the page: 12 KB of `<a ` took 74 ms and take 0.6 ms (#1738).
- `Compression` of `web/around` sends the reply without compression when `Accept-Encoding` cannot be read, such as
  `gzip;q=high`. The client got 500 instead of the page (#1740).
- `DigestExchanging` keeps working with a server that gives a new nonce to every request, as nginx does. After 128 of them
  every further request failed with `InvalidAuthentication`: "digest nonce history limit" (#1743).
- `DigestExchanging` takes an `Authentication-Info` without `rspauth`, such as `nextnonce="…"`. It was an
  `InvalidAuthentication`, though the field is allowed and the answer was fine (#1744).
- A client's jar keeps the cookies that servers set in practice: with a space, a comma, a quote, a backslash or a character
  beyond ASCII in the value, and with brackets in the name, as `user[id]=7`. It dropped them without a word, and a login did
  not last (#1746). What a program writes with `SetCookie` keeps the strict grammar of a server.
- A cookie of a request and a member of a list field keep the last byte of a word that ends in `х`, `Р` or `à`:
  `RequestCookies(request).text("city")` gave 11 bytes of the 12 of `Астрах`, and decoding them failed (#1748).
- A `defer` no longer destroys the value that its action returns. It happened when the value came from a call, was returned
  without a name, had a `destroy`, and the deferred call read it from an `Atomic` (#1752).
- A client with a cache (`http/cache`, `Caching`) does not wait for a program to read the body of another response. Asking for
  one URL twice before reading the first body hung for ever. Requests for a URL whose answer must not be stored no longer go
  one after another: twenty at once to a server that takes 0.1 s took 2 s, now 0.2 s (#1749).
- The same client takes any number of requests at once. The 257th URL failed with `CacheAdmissionExceeded` (#1750).
- The same client does not fail a GET with `InvalidCacheRevalidation`: a 304 without an ETag refreshes the stored response, a
  304 about another one makes the client ask again, and a POST to another URL meanwhile changes nothing (#1751).

## [0.12.4] — 2026-12-26

A fix release of the stable line. A program that compiled with 0.12.3 compiles with 0.12.4 and needs no change. Most of the
fixes are in files and links. Among the others are the root certificates on macOS, ranges inside `@any` and a test runner
that missed a panic of the runtime.

### Fixed

- `reduce` that starts from a name bound to `[:]` builds its map in place, as one that starts from `[:]` itself does. With
  `let nothing is %string:int = [:]; names.reduce(nothing) -> known, name { known + [name: 1]; }` every step made a new
  version of the map: 10 000 names took 6.5 ms and take 0.95 ms, 100 names 52 µs and 7 µs (#1710).
- `Dumper` and the interactive session show a value of an enum with data and a range: `Status.sent(3) (Status)`,
  `Maybe.none`, `1..5 (range)`, alone and inside arrays, maps and objects. They were `<native>` (#1716).
- A range inside an `@any` literal is expanded, as in every other array: `let xs is @any = [1, 2..5];` has four elements. It
  was a lowering error (#1718).
- `okkama run -t` reports a test in which the runtime itself panics as failed, with the panic. It said `PASS` (#1726).
- On macOS `SystemTrustStore` has the roots the system trusts, 150 where there were 123: `https://example.com/` opens as in
  Safari and `curl`. They were read from `/etc/ssl/cert.pem`, which lags behind. `SSL_CERT_FILE` and `SSL_CERT_DIR` still go
  first. The roots are asked for once in a process, which takes about 50 ms (#1713).
- `FileEntry.existence()` is true for a link whose target is gone, as its description says (#1722), and all three
  `existence()` answer `false` below a file, `notes.txt/x`, instead of failing (#1723). `stat()` of such a path is
  `FileError.not_found`.
- `File(path).binary().bytes()` reads what is left in one call and not byte by byte: a megabyte takes 76 µs, it took 2.4 ms (#1724).
- Two shared locks of one program on one file live together; the second was refused (#1727).
- `MatchingPaths` starts at a link to a directory, such as `/tmp` on macOS; it was refused (#1728).
- `FileTimes.creation()` gives the time where the file system keeps it. It always threw `MissingCreationTime` (#1729).

## [0.12.3] — 2026-12-25

A fix release of the stable line. A program that compiled with 0.12.2 compiles with 0.12.3. One kind of program now stops
where it went on before: a `reduce` whose map literal repeats a key (#1697).

### Language

- A generic object is inferred when a constructor's default argument is left out: with
  `Box(v is T, n is int = 1)`, `Box(3)` and `Box(v: 3)` are `Box<int>`. It used to be
  `Cannot infer generic parameter "T"` unless every parameter was given (#1681).
- A map literal that repeats a key fails inside `reduce` too. `keys.reduce([:]) -> found, k { found + [k: 1, "a": 2]; }`
  used to keep the last value when `k` was `"a"`; it now stops with `Duplicate key in map literal: "a"`, as the same
  literal does everywhere else (#1697).

### Standard library

- `archive/tar` reads archives made by `tar` on macOS and by `tar -C dir -c .` (#1677). The first have binary attributes
  and were refused with "invalid UTF-8"; the names of the second start with `./` and were refused as a dot segment.
  Attributes no entry is made from are skipped, and a leading `./` is dropped. `../a` is refused as before.
- `Json.maybe(name)` no longer searches the whole document for the pointer of its error message at every read (#1687):
  two reads in each of 2000 orders took 650 µs an order and take 0.8, at any size. `pointer()` finds it when asked.
- A command line of `cli/command` reads as many files or values of a repeated option as `ProcessArguments()` accepts,
  4096 by default. More than 1024 used to stop the program with `SettingLimitExceeded`: a `SettingEntry` now holds
  4096 values (#1694).
- `Taken`, `Sliced` and `Zipped` (`collections/views`, `collections/combining`) stop at their last item. They used to ask
  the source for one more, so `Taken(origin: Filtered(…), count: 3)` over an endless source gave three items and hung,
  and a mapping ran once more than its results were used (#1700).
- Views over views take time in proportion to their number. `Filtered`, `Dropped` and `DroppedWhile` asked their source
  twice for every item they skipped, `Pairwise` up to four times and `Chunked` twice for every chunk, so each layer
  multiplied the work, and a mapping under a filter ran twice. Sixteen nested `Filtered` over 100 numbers took 310 ms and
  take 0.4 (#1704).
- A program that uses an HTTP/2 or WebSocket connection no longer fails after its last line because the connection was
  closing. When the other side closed the connection at the very moment its reader was stopped, the end of the input
  belonged to nobody and the finished program exited with `EndOfHttp2Frames.reached` (#1684).
- `db/pool` keeps its connections. A connection belonged to the scope that took the lease and closed with it, so a pool
  over PostgreSQL opened a new connection for every lease; over SQLite the pool did reuse them, but every lease stayed in
  memory until the program ended (about 1 KB each, and longer and longer collections). `minimum` above 1 reopened
  connections on every lease with either. Now each connection belongs to a task of the pool. A connection that has just
  been opened is lent even when `lifetime` is shorter than its opening, instead of being replaced for ever (#1665).

### Runtime and tools

- Programs, workers and the REPL start on Linux machines with less than 1 GiB of RAM and swap together. The system
  refused the 1 GiB stack Sparrow reserves for a run, and `okkama` ended with "VM thread: Resource temporarily
  unavailable" before the program began. Sparrow now takes the largest stack the system grants (512 MiB, 256 MiB, …
  down to 16 MiB); recursion deeper than that is "Stack overflow", as before. If even 16 MiB is refused, the message
  says that memory or a limit is the likely reason (#1664).
- A program started by `okkama run`, `okkama exec`, `sparrow` or `blade run` gets an argument that is not UTF-8 as the
  bytes it was given: `ProcessArguments()` holds them and `strings()` throws `InvalidArgumentEncoding`. The command
  used to panic with exit status 101 before the program started. A file name or an option of the tool itself that is
  not UTF-8 is an ordinary error (#1692).
- SQLite on a machine with one CPU: Sparrow and the SQLite worker no longer spin while the other needs the only core.
  A short query takes about a fifth of the time it took. Machines with more CPUs, and
  containers whose CPU time is limited on such a machine, behave as before (#1666).
- Busy tasks no longer keep sockets, child processes and timers waiting. Sparrow looked at them only when no task was
  ready to run, so tasks that kept each other ready delayed a timeout or a connection for as long as they went on. It
  now looks about every millisecond, between two tasks' turns; one long computation still delays them (#1667).

## [0.12.2] — 2026-12-23

A fix release of the stable line. Nothing changes for a program that compiled with 0.12.1.

### Standard library

- `WebRequest.form(limit)` answers a form of more than 10000 fields with a 400 and a body over `limit` with a 413.
  The first used to leave the route as `QueryLimitExceeded`, a 500 (#1651).
- `WebTestClient` keeps its cookies for the site `https://127.0.0.1`, so the Secure cookie that `web/session` sets
  comes back with later requests and a login can be tested end to end. It used to be dropped (#1652).
- The overview of `http/form` names `WebRequest.form` instead of a `web/form` module that does not exist (#1650).

### Tools

- The compiler reports a regex match or substitution it cannot compile because the standard library module
  `runtime/regex` is not loaded (a program lowered on its own, or a std root without the module) as a diagnostic at
  the regex instead of panicking. Found by the scheduled fuzzing of `analyze` and `ir_verify` (#1648).

## [0.12.1] — 2026-12-19

Replaces 0.12.0. The collection operators of 0.12.0 read like indexing: `xs[+]` sat next to `xs[0]`, `xs[..3]` and
`xs[0, #]` and was hard to tell from them. In 0.12.1 they are prefix metaoperators with `@`, the sign of arrays in
Okkama: `@+ prices else 0`, `@< timestamps`. What they do has not changed. Use 0.12.1 instead of 0.12.0.

**What to check when you upgrade from 0.12.0:**

- `xs[op]` is an error. The message and its quick fix give the replacement: `numbers[+]` becomes `@+ numbers`
  (#1619).

### Language

- **Collection metaoperators are prefix: `@+ xs` (#1619).** `@+ @- @* @/ @% @& @| @^` fold a flat array or an
  integer range from its first element into `Maybe<T>`, and `@< @<= @> @>=` compare adjacent elements into a `bool`.
  The meaning is the one of 0.12.0. `@` and the operator are one token (`@ + xs` is refused). A metaoperator is a
  unary prefix operator: member access, calls, indexing and selections bind tighter (`@+ matrix[0]`,
  `@+ orders.map($.amount()) else 0`), and `else` applies to the reduction. `okkama fmt` writes one space after the
  metaoperator and keeps needed parentheses (`@* (1..=10) else 1`). Array types (`@int`, `@@int`), array casts and
  regex literals are unchanged.

### Tools

- The VS Code extension 0.14.1 highlights the metaoperators (#1619).

## [0.12.0] — 2026-12-19

Replaced by 0.12.1, which writes the collection operators as prefix metaoperators (`@+ xs` instead of `xs[+]`).

The third stable line, made of what the development line 0.11 added to 0.10. It is mostly the language: code says
what it means in fewer words. `match` takes arrays apart (`case ["assets", file...]`), tests intervals
(`case 200..300`) and regexes (`case m{^/users/(?<id>\d+)$}`); `value in collection` asks a collection; `xs[+]`
reduces and `xs[0, #]` selects; `$` is the current element of `filter` and `map`; a `for` takes a guard; `qw/GET
HEAD/` is a word list; `f(:name)` passes a variable by its name; `if let` and `let … else` handle absence; an action
can forward to a field with `uses`. Regexes are part of the language and are checked by the compiler, and they run 10
to 700 times faster. Every change is pinned in the conformance suite and in the t/ suite, including twelve programs
where the new features work together.

**What to check when you upgrade from 0.10:**

- A standalone `_` no longer names a variable or a parameter; use a name (#1570).
- `qw/` and `qw{` always start a word list, and `m/`, `m{` right after `case` start a regex: a name `qw` or `m`
  that divides needs a space, `qw / 2` (#1566, #1580).
- `Regex("a|ab")` takes its alternatives in order, as Perl does, and finds `a` in `ab`; put the longer one first to
  prefer it (#1546).
- A `reduce` block that changes the type of its accumulator is an error, and an overload called with the accumulator
  is chosen by the accumulator's own type (#1555). A constructor that refuses a call no longer supplies type arguments
  to another one (#1556).
- `.spb` files of SPB 20 are refused by version: recompile them (#1569).
- `lower()`, `upper()` and the regex flag `i` follow Unicode 18.0. Building from source needs Rust 1.100 (#1172).

### Language

- **`value in collection` tests membership (#1568).** The result is a `bool`. An array answers by `==` against its
  elements (an array literal takes its element type from the value), an int range by its bounds without being walked
  (`status in 200..300`, `day in 1..=31`), a map by its keys, and an object through the new std role
  `operators.Membership<T>` (`membership(value is T) is bool`), the one operator asked of its right operand; the value
  has exactly the type `T`. The sets of `collections/set` do `Membership<T>`; a `Set<T>` reference does not and gets a
  hint to `set.membership(v)`. A string is refused with a pointer to `text.contains(part)`. Both operands are evaluated
  once, left to right. `in` has the precedence of `==` and does not chain with itself, `==` or `!=`; there is no
  `not in`, write `!(v in c)`. Elsewhere `in` stays an ordinary name. `redirect`, `session` and `gettext` use it.
- **Match arrays by structure (#1601).** `case ["run", file, options...]` binds a file and a typed array remainder;
  without rest the length must match exactly, and one `name...` or `_...` per level may stand at either end or in
  the middle, taking the contiguous span between fixed prefix and suffix, possibly empty. Arrays and variants nest
  both ways; length is checked before item reads, the subject runs once, and bindings belong to the guard and body.
  A false guard continues to the next case. Ignored and unused rests are not materialized; a used rest follows slice
  semantics and is extracted once. Coverage accounts for lengths and item tests; guarded cases prove no coverage.
  Only arrays match; multiple rests, computed items, wrong types, duplicate names and unreachable cases are errors.
  **Compatibility:** direct `case [x, y]` always binds names, regardless of outer variables. To compare values, write
  `let expected = [x, y]; case expected` or `case _ if xs == [x, y]`; computed-item diagnostics show this migration.
- **Array subscripts select slices and multiple spans (#1599).** `items[..3]`, `items[1..=4]` and
  `items[0..2, # - 1..]` return arrays, preserving order, duplicates, overlaps and element types; one scalar index
  still returns an element. `#` is the last index of the nearest enclosing array subscript, usable in arithmetic;
  the receiver runs once, selectors and bounds once in written order. Both explicit range bounds run before checking;
  a miss skips later selectors and `else` supplies the whole result, lazily, with the matching type. Empty slices
  succeed. Bounds require `int`; negative, reversed and excessive bounds fail without clamping, inclusive ends must
  name elements, and unrelated failures bypass the fallback. Strings and maps keep their existing operations;
  unbound `#`, missing inclusive ends and invalid receiver, bound or fallback types are diagnosed.
- **`$` names the current element in collection `filter` and `map` (#1570).**
  `values.filter($ > 0).map($ * $)` is the one-binding explicit block form
  written as one positional expression. Arrays, ranges and `Iterating<T>` keep
  their evaluation order, eager results and type rules; nested shorthand binds
  its own `$` inside its argument, while ordinary calls keep the outer binding.
  Typed maps and `reduce`/`any`/`all`/`find` require explicit blocks. Unbound `$`,
  named or extra arguments, a second block and invalid predicates are diagnosed.
  Standalone `_` can no longer name a variable or parameter: use a named binding;
  wildcard/remainder patterns, `_name`, regex anchors and replacements are unchanged.

- **Postfix operator reductions and collection comparisons (#1571).** `values[+]` folds a flat array or integer
  range left from its first element into `Maybe<T>`: empty gives none, singleton some(element) without an operator
  call; `else` supplies an explicit lazy fallback. `+ - * / % & | ^` use ordinary operator roles and require
  `T op T → T`, so integer `[/]` is rejected. `[<] [<=] [>] [>=]` compare adjacent pairs into `bool`, stop at the
  first failure and give true for empty/singleton input. The source runs once; ranges are not materialized.
  Maps require `.keys()`/`.values()`; nested collections, unsupported sources/operators and unstable result types
  are diagnosed. Indexing and seeded `reduce` keep their existing syntax and behavior.
- **An action can forward to a field with `uses` (#1586).** `closed() is bool uses origin;` means exactly
  `closed() is bool { origin.closed(); }`. The full signature stays on the wrapper; the target is the same-named public
  action of the field's declared type, a role included, and its parameter names, order and types, result and `async`
  must match exactly, or the declaration shows both signatures. The wrapper's defaults apply and every argument is
  passed on; only a direct field may follow `uses`. Ordinary and hidden actions, sync and async, may delegate;
  constructors, `destroy` and successors keep bodies. Lowering receives the ordinary body, so the code is the same as
  the handwritten forward. `HttpConversation` uses it for `closed`, `close` and HTTP/2 `accepting`. fmt keeps
  consecutive delegations together.
- **`[Color...]` lists the cases of an enum (#1602).** Inside an array literal, a payload-free enum spreads every case
  once, in declaration order: `for [CompletionShell...] -> shell { … }`, `[Color.red, Color..., Color.blue]`,
  `[Level... if verbose]` (the guard runs once, false leaves a typed empty array). Imported enums spread by their
  imported or qualified name. An enum with any payload case (`Maybe` too) is an error even under a false guard, and so
  are other types and the form outside an array literal. Without a guard the IR equals the cases written out; with one,
  the cases are pushed in the guard's branch, with no array of their own.
- **A match case may be an interval (#1603).** Over an `int`, a `char` or a `byte`, `case 200..300`, `case 'a'..='z'`,
  `case ..0`, `case ..=b` and `case 1..` test that the subject lies between constant bounds, at the top or in a payload
  field (`case Response.status(200..300)`), beside literals and other intervals in one case. Bounds are constants of
  the subject's exact type: literals in any spelling, named and imported constants, constant expressions such as
  `byte(127)`; a variable is refused with a pointer to a guard, and there is no conversion between int, char and byte.
  The subject is evaluated once and compared with the bounds; the range is never built, so a huge interval costs two
  comparisons. Empty and reversed intervals are errors (`10..10` with "write `10..=10`", `20..10`, `..byte(0)`);
  overlaps are legal and the first case wins; a case the earlier ones cover in full is unreachable. Intervals and
  literals together cover the type (`..0`, `0`, `1..`; byte 0 to 255; every char without the surrogates), and a value
  match with a gap names it: "match over int does not cover 0". A bare `..`, `a..=` and chained ranges are syntax
  errors; outside a case pattern `1..5` is still a range value, and over a range subject a range case is `==`. Constant
  int, char and byte patterns such as `case byte(127)` now count toward coverage. `StatusCode.class()` uses intervals.
- **An array literal spreads arrays (#1600).** `[0, middle..., 9]`, `["build", flags... if release, target]` and, in a
  variadic action, `[first, values..., last]` add the elements of an array or a variadic binding in their order, one
  level. Spreads go anywhere in the literal, as often as needed, next to elements and ranges; each source is evaluated
  once in its place, and a guard covers the whole spread, a skipped source not evaluated. Elements join as they are, so
  they already have the array's element type: an `@int` into `@float` or `@any` is an error, and so are a scalar (with
  "Make an array of it first") and a string (with `s.characters()...`). Module constants spread too. The literal is
  built once, with no intermediate arrays. A map literal still takes no spread.
- **A match case may be a regex (#1580).** In a `match` over a string, `case m{^/users/(?<id>\d+)$} if id != "0"`
  tries the subject, evaluated once, with the search of `=~`, in case order; a hit binds the named groups for the guard
  and the body, and a false guard goes on to the next case with no second search. Compact and block cases, both
  delimiters and every flag but `g` work; an unnamed group, `g`, a non-string subject and a regex beside other
  patterns are errors with the text to write. A regex case proves no coverage, even `m/.*/`. It is the guarded case
  `case _ if subject =~ m/…/ && guard`, with the same IR. Right after `case`, `m/` and `m{` start a regex (`case m / 2`
  divides). Editors highlight it and show the groups' types; rename reaches the pattern.
- **A `let` may leave when its value is absent (#1605).** `let price = prices[item] else next;`,
  `let line = reader.read() else last total;` and `let user = users.find(id) else return Reply.missing;` bind the value
  of a `Maybe`, or of an index or key read written as the whole value, and take the exit when it is absent. The source
  is evaluated once, one layer is unwrapped, and the exit is checked and runs as the standalone statement: `next` and
  `last` on the innermost loop, `return` on the action, its value computed only when taken. It is the `match` with the
  cases `Maybe.some` and `Maybe.none`, with the same IR. Inside an expression, an argument or a rebind an exit is still
  a syntax error, now with a message that points at the whole-`let` form.
- **A match pattern may name a case by its place (#1607).** `case .north`, `case .received(.cash(amount))` and, for a
  `Maybe<Maybe<int>>`, `case .some(.some(n))`: `.name` is the case of the enum the pattern's position expects, the
  subject's or a payload field's type after substitution. It is the qualified case, with the same coverage, duplicate
  and guard rules and the same code; both spellings mix. Nothing else is searched: an unknown name is
  `Direction has no case "up"; its cases: .north, .south`, a position that expects no enum is an error, and outside a
  match pattern the shorthand is a syntax error. Editors highlight it, complete the cases after `case .`, and hover and
  go-to-definition work on case patterns in both spellings.
- **A refused case pattern declares its names (#1607).** `case Maybe.som(n): n;` reports the unknown case only, not
  also `Undefined variable "n"`.
- **`if let` binds the value of a `Maybe` (#1604).** `if let text = ticket.line() { out.writeln(text); }` runs the block
  when the source holds a value, with the value bound to `text`; `else` takes `none`, and `else if let` chains. The
  source is evaluated once, exactly one layer is unwrapped (`Maybe<Maybe<int>>` gives a `Maybe<int>`), present `false`,
  `0` and `""` enter the block, and the name lives in the block only. It is the `match` with the cases `Maybe.some` and
  `Maybe.none`, with the same IR. A source that is not a `Maybe` is an error; an ordinary `if` over a `Maybe` is still an
  error, now pointing at `if let`. A statement with a block only: no compact form, no type, no value.
- **Guarded elements and entries in collection literals (#1569).** `["build", "--release" if release]` has
  `"--release"` only when `release` holds, and `["Accept": json, "Authorization": token if signed]` has the second
  entry only when `signed` does. The guard runs first; a skipped part is not evaluated at all, neither key nor value nor
  the bounds of a range. The type comes from every part, so an all-skipped literal is still a typed empty array or map.
  Regex groups of a guard are names in its part. Repeated constant keys stay an error; computed keys that repeat fail
  only when both entries are kept. A conditional value before a guard goes in parentheses.
- **Regexes are part of the language (#1546).** `line =~ m/^(?<key>\w+)=(?<value>.*)$/` matches, `!~` asks for the
  opposite, `text =~ s/\s+/ /g` gives a new string, `for text =~ m/\d+/g -> found { … }` walks over the matches and
  `qr/…/` is a `Regex`. The command is always written; braces may replace the slashes (`m{^/usr/}`); the flags are `i`,
  `m`, `s`, `x`, `a` and `g`. The type follows from the pattern: without groups a match is a `bool`, one group `(…)`
  gives its text as `Maybe<string>`, and named groups are variables wherever the match is certain: in the branch of an
  `if`, to the right of `&&`, after `confirm … else throw`, in `return x if …` and in the body of a guarded `case`. A
  group that a match can lack is a `Maybe<string>`.
- **A wrong regex is a compile error that shows what to write instead (#1546)**, made from the program's own pattern:
  `(?i)` becomes the flag, `\1` in a replacement becomes `$1`, a group in a condition becomes `(?:…)` or a named one. The
  same for habits of other languages: `=~ /…/`, `==` with a regex, `split(/,/)`.
- **An expression means the same in a `...string` tail as in a variable (#1553).**
  `out.writeln("sum ", (1..11).reduce(0) -> a, b { a + b; })` prints `sum 55`; it was refused with
  `Reduce initial value must be string, got int`. The same holds for `find … else 0`, `loop { last 5; }`,
  `Maybe.some(1) else 0` and `try? … else 9`, also inside branches. The tail converts the finished value, and
  `string` is only a hint for an expression that does not say its type (`Maybe.none else "empty"`).
- **An `any` target does not type the computation behind it (#1555).** A `reduce` under a parameter, `let`, field,
  result or element of type `any` takes its accumulator from the initial value, so `let x is any = xs.reduce(0) ->
  a, b { a + b; };` is accepted. **Breaking:** a block that changed the type of such an accumulator
  (`reduce(0) -> a, b { "x"; }`) is an error, and an overload called with the accumulator is chosen by its own type;
  for an accumulator of type `any`, start from a value of type `any`.
- **A tail `...T` converts like `...string` when the target makes `T` a `string` (#1556):** `let names is
  Bag<string> = Bag("a", 1);`. Without a target the arguments stay exact equations. **Breaking:** a constructor that
  refuses a call no longer supplies type arguments to another constructor.
- **Shorthand named arguments (#1567).** `Article(:id, :title, published: true)` is
  `Article(id: id, title: title, published: true)`: `:name` passes the local, parameter or field of that name, the
  call-site twin of the shorthand constructor `Article(:id, :title, :published);`. It works wherever the long form
  does, for constructors and actions, and mixes with long named arguments; a missing name is an ordinary
  `Undefined variable` error. Renaming the local in the editor writes the label out: `Article(:id, title: heading)`.
- **A `for` takes a guard (#1576).** `for users -> user if user.active() { user.notify(); }` runs the body only for
  the elements the guard admits; it is `for users -> user { if user.active() { … } }`, so the guard is a `bool` that
  runs once per element before the body, and `last` stops before the next one. The named groups of a regex the guard
  matches are variables of the body: `for lines -> line if line =~ m/^(?<key>\w+)=(?<value>.*)$/ { … }`. Arrays,
  ranges, `keys()`, `characters()`, `Iterating`, `Batching` and `for await` all take one.
- **Word lists (#1566).** `qw/GET POST PUT/` is `["GET", "POST", "PUT"]`, and `qw{…}` is the same with braces, which
  suit words with slashes and lists over several lines. The compiler splits the words on whitespace; the value is an
  ordinary `@string`, empty for `qw//`. Punctuation belongs to the words, so `qw/GET, POST/` holds `"GET,"`; the linter
  warns about such commas and quotes (`word-list-comma`, `word-list-quotes`). **Breaking:** `qw/` and `qw{` always
  start a list, as `qr/` does; a name `qw` divides with a space, `qw / 2`.

### Standard library

- **A regex takes its ways in their order, as Perl does (#1546).** `Regex("a|ab")` finds `a` in `ab`; write the longer
  alternative first to prefer it. **Breaking:** it was the longest one. An entire match still tries every way.
- Regexes have lazy quantifiers (`*?`, `+?`, `??`, `{m,n}?`) and the word boundaries `\b` and `\B` (#1546).
- In a regex a backslash before any ASCII punctuation is that character (`\/`, `\"`, `\#`), as in Perl (#1546).
- Regexes are 10 to 700 times faster: a walk over 40,000 pairs of one text takes 27 ms instead of 0.8 s, `replaced` over
  40,000 gaps 1 ms instead of 0.76 s, 40,000 checks of short texts 4 ms instead of 53. A text may have any length (the
  limit was 1,048,576 characters). No pattern can hang a program, as before (#1546).
- **Sliding windows: `Windowed(origin:, size:)` in `collections/views` (#1574).** For `[1, 2, 3, 4, 5]` and size 3 it
  walks `[1, 2, 3]`, `[2, 3, 4]`, `[3, 4, 5]`: only whole windows, one item apart, from any `Iterating`. A size below
  one is an `InvalidArgument`. The first window reads only `size` items, and a step shares the window with the one
  before, so windows of 1,000 over 100,000 numbers take 70 ms.
- **The item with the least or greatest key: `ExtremesBy(origin:, key:)` in `math/aggregate` (#1583).**
  `ExtremesBy(origin: ["plum", "fig", "pear"], key: …length…)` gives `"fig"` as `minimum()` and `"plum"` as
  `maximum()`: the item itself, which need not be comparable, and the first of equal keys. Each call walks the source
  once and computes every key once; an empty source is an `EmptySequence`. Over 100,000 items it takes 10 ms against
  50 ms for `SortedBy(…).first()` and `.last()`.
- **Text cut at one separator: `SplitFirst` and `SplitLast` in the new `strings/split` (#1589).**
  `SplitFirst(origin: "name=John=Doe", separator: "=")` gives `left()` `"name"` and `right()` `Maybe.some("John=Doe")`;
  `SplitLast(origin: "archive.tar.gz", separator: ".")` gives `"archive.tar"` and `"gz"`. Without the separator `right()`
  is none, with one at the end it is a present `""`. Nothing else is trimmed or changed, and an empty separator is an
  `InvalidArgument`. `http/target` and `http/cookie` read their `?` and `=` with it.
- **Both sides of a split: `SplitWhile(origin:, condition:)` in `collections/views` (#1587).** For `[1, 2, 3, 10, 2]`
  and `n < 5`, `prefix()` is `[1, 2, 3]` and `remainder()` walks `10, 2`: from the first item that fails, later items
  unchecked. One search serves both, k + 1 condition calls for k accepted items (`TakenWhile` and `DroppedWhile` together
  take 2k + 2), and it never reads past the failing item, so the rest may be endless.
- **Runs of adjacent equal items: `GroupedRuns(origin:)` and `GroupedRunsBy(origin:, key:)` in `collections/views`
  (#1590).** `GroupedRuns(origin: [200, 200, 500, 200])` walks `[200, 200]`, `[500]`, `[200]`; `GroupedRunsBy` groups
  adjacent items with equal keys and keeps every item, equal keys or not. Each item is read and keyed once per walk, an
  early stop reads one item past the last run, and a walk keeps only its current run, so endless input with finite runs
  works.

- `lower()`, `upper()` and the regex flag `i` follow Unicode 18.0 (it was 17.0). Of the letters that existed before, only
  `ɷ`, `ɼ`, `ꭋ` and `ꭌ` change: they got capitals. `trim()` removes the same characters, and character properties,
  `\p{…}` and display widths stay at 17.0 (#1172).

### Tools

- The language server offers the replacement shown by an error as a quick fix (#1546).
- The diagnostics of `okkama-wasm` carry that replacement as `fix` (`span`, `range`, `text`), so the playground can
  apply it with one click (#1563).
- Completion after `.` in a nested payload pattern offers the cases of the field's enum: `case .received(.`,
  `case .moved(.north, .`, and for a `Maybe<Maybe<T>>` subject `case .some(.some(.`, after generic substitution (#1611).

### Fixed

- `Regex.all`, `parts`, `replaced` and `RegexMatches` find `^` once, at the beginning of the text, and not again after
  every match (#1560).
- A walk over the matches of a long text that is not ASCII (`for text =~ m/…/g`, `RegexMatches`, `Regex.all`, `parts`)
  takes time linear in the text. It was quadratic: 8,000 matches in a Russian text took 180 ms and take 2.5 (#1564).
- `rat(n, d)` takes a `byte` computed in place: `rat(loop { last byte(2); }, 3)` (#1554).
- `parts()` and `normalized()` of a path in the root whose name is `..` and a line break keep the two dots (#1557).

### Runtime and tools

- SPB 21: the instruction `mbuilder.insert` puts an entry of a map literal with guards and refuses a key it already has
  (#1569). Files of SPB 20 are refused by version; recompile them.
- The releases are built with Rust 1.100.1 (LLVM 23). A build from source needs Rust 1.100; extensions still need only
  1.97 (#1172).
- A conversion between `int` and `rat` takes 4 ns less, so programs with `rat` run 4 to 8% faster (#1172).
- Regexes read their matches two to three times faster: a walk by `g` takes 290 ns a match instead of 600, a match with
  one group 130 instead of 220. With named groups a walk is faster than Perl's, with numbered ones 1.8 times slower
  (it was 4 times, #1561).
- A collection under a very deep recursion (hundreds of thousands of calls) no longer costs several times more at some
  frame sizes: a program a million calls deep takes 180 ms instead of 330 (#1537).
- `bench/micro/run.py --stacks 0,1360,2720` runs each cell at several stack depths (`SPARROW_CORE_STACK_SHIFT`) and marks
  a cell that depends on them, so a lucky or unlucky depth no longer looks like a change of the code (#1549).
- fancy-regex and five crates under it are no longer in the binaries: only the path functions used them, and they now
  work without regular expressions (#1170).
- Packages for Linux arm64: `.deb`, `.rpm` and `.tar.gz` named `linux-aarch64` (glibc 2.17+). The CLI image
  `ghcr.io/okkama-lang/okkama` has `linux/arm64` next to `linux/amd64`, so containers on Apple silicon run Okkama
  natively: a start takes milliseconds, not the 0.15 s of emulation (#1558).

## [0.10.0] — 2026-12-17

The second stable line. It brings what the development line 0.9 added to 0.8: short programs run up to five times
faster, loops run up to 3.6 times faster, anonymous actions may be async, comparisons chain, and a folder is imported as
one module. 0.8.3 was the last release of the 0.8 line; the fixes prepared after it (#1522, #1538, #1540) are here.

**What to check when you upgrade from 0.8:**

- `okkama`, `sparrow` and `blade` print several lines for `--version` and `-V`; `-v` prints the version alone (#1500).
- A `match` over `ExchangeEnd` needs the new case `shutdown` (#1533).
- Code that does `WebRouting` itself takes a `RouteChain` in `routes` (#1512).
- An error thrown in a worker process arrives as itself, or as a `NativeFailure`, and not as a runtime failure (#1507).

### Language

- A role's fake works in every build, not only in tests (#1494). `Role.fake()` constructs it in production code as
  in tests; its body is parsed and checked in every build, and a stub in it warns at every launch. A role without a
  `fake` block has none: `Role "Clock" has no fake`. Tests stay test-only.
- **An assignment takes a postfix `if` (#1535).** `pointers = pointers.advanced_left() if total < target;` means
  `if total < target { pointers = …; }`: the condition comes first, and when it is false the value is not evaluated and
  the name keeps its object. The same for `^field = v if c;` and for a field in a constructor. `let` takes none, and says
  why.
- **Comparisons chain (#1536).** `if 0 < x < 10` means `0 < x && x < 10`, and `10 > x > 0` the same from the other end.
  It works in any condition, `confirm 0 < x < 10 else throw …` included.
  A chain may be longer (`low <= a < b <= high`), each operand is evaluated once, and nothing after the first false
  comparison is. It goes one way: `a < b > c` is a syntax error. Objects that do `Comparing` chain too. It was a type
  error before (`Operator < cannot be applied to bool and int`).
- **`import "DIR/*"` imports a folder as one module (#1534).** `import "io/*";` gives `io.Stdout()` and `io.Stdin()`;
  `as` and `take` work as for a file. A name means exactly what the import of the one file that declares it would make it
  mean. The folder is looked up in every place an import is, so a project's own `db/` does not hide `db` of the standard
  library. A name that two files declare is an error where it is used, with both files named. Only the files whose names
  are used are loaded. Blade rebuilds when a name appears in an imported folder, and the editor offers every name of it.
- **Anonymous actions may be async (#1499).** `async (id is int) is string { prefix + await table.fetch(id); }` is a value
  of type `async (int) is string`. It captures what its body uses, as a synchronous one does, and goes wherever a bound
  async action went: to a retry policy, a transaction, `spawn`. Each call gives a lazy `Future` of its own. It cannot
  capture a `Cell`, and a synchronous and an async action do not convert into each other. It was a syntax error before.
- **An error thrown in a worker process keeps its type (#1507).** `await` of a `spawn` of a synchronous action throws the
  error the action threw, with its payload, so `catch e is Refused` and `catch e is Error` take it. It used to be a runtime
  failure with the error's text, which no `catch` takes. A worker that panics, hits a runtime failure or dies now throws a
  `NativeFailure` of the domain `core.worker`, with the code `panic`, `runtime`, `exit` or `transport`, and the parent can
  catch that too.

### Performance

- **Number loops run up to 3.6 times faster (#1525, #1526; epic #1524).** A `for` over a range and an action that
  reads an array now get the fast version of a function that a `loop` already had: an int is checked once, when it is
  made, and not at each use. In that version a turn takes one jump and not two, a counter below its limit is not checked
  for overflow, an index below the array's length is not checked against its bounds, and the array's header is read once
  for the whole loop. Nothing changes in results: an int that outgrows a machine word sends the call to the general
  version, as before. Numbers: `bench/loops/README.md`.
- **`map`, `filter` and role calls in loops are about twice as fast (#1527).** Loops that fill arrays, make or read
  objects without a `destroy`, and call short methods now keep their ints as bare machine numbers too, and an array being
  filled keeps its length in a register. On an Apple M2 Max a step of `map` takes 1.2 ns instead of 2.5 (Go 0.7),
  `filter` 1.3 instead of 2.6 (Go 1.6), `map`, `filter` and `reduce` in a row 2.9 instead of 7.1 (Go 2.5), a role call
  1.8 instead of 3.4 (Go 1.6). An int that outgrows a machine word still sends the call to the general version; a loop
  that keeps doing so is no longer tried.
- **Recursion is about 10% faster (#1527).** A function that calls itself jumps straight to its own code and does not look
  its address up. `fib` takes 1.20 ns a call instead of 1.34 (Go 0.93),
  and `02-calls` is 11% faster.
- **Some functions no longer stall on entry and exit on Apple processors (#1532).** Compiled code saved and restored its
  registers by a chain of steps that an M2 can wait on for a long time; it is one step now. Most programs do not change;
  a program of closures (`09-closures`) is 17% faster.
- **Programs that walk collections are faster (#1529).** Compiled code stores less to the stack in loops: `06-collections` is
  15% faster, `map` and `filter` about 10%. `SPARROW_CORE_SEAL=late` turns it off for a comparison.
- **A loop that calls short methods through a role is up to 30% faster (#1528).** When a role has at most four
  implementers and the method is a few instructions of arithmetic and field reads, the loop tests the object's type
  and runs the method in place of a call. An object loaded later is still called through the role's table.

### Standard library

- **A pool of SQLite connections can begin IMMEDIATE transactions (#1510).**
  `DbPreparedPool(SqliteAcquiring(database, SqliteTransactionMode.immediate), options, clock)` makes every
  `transaction(options)` and `prepared_transaction(options)` of its leases take the write lock at `BEGIN`, waiting for it
  within the busy timeout, so a transaction that reads, checks and then writes is not refused on the way. The same second
  parameter is on `SqliteConnector`, for `DbPool`. Without it nothing changes: transactions are DEFERRED.
- **An `Around` on any level leaves the errors to every `ExceptionScope` (#1512).** In `web/routing`, an `Around` in a
  `Scope` or a `Resource` used to answer an `Exception` with its problem reply before the scopes of the outer levels saw
  it, so `/admin` with an `Around` of its own lost the table's mapping. Now the outer scopes are asked first, innermost
  first, about errors of the application's own types too, and the `Around` sees their reply: the one the client gets. A
  scope outside an inner `Around` meets a failed request twice, first the error and then the reply.
  **Breaking for code that does `WebRouting` itself:** `routes(prefix, scopes is @ExceptionScope)` is
  `routes(prefix, chain is RouteChain)`. Pass `chain` on to the routings you hold; `chain.endpoint(action)` puts it around
  an endpoint you serve yourself. Tables made of the routings of std need no change.
- **Cancelling a SQLite operation that waits for a lock ends the wait at once (#1522).** The operation used to be answered
  only when its busy timeout ended, up to 60 s later.
- **A request cut off when the server stops is logged as such (#1533).** The server says itself that it ended the
  exchange: the new `ExchangeEnd.shutdown`, over HTTP/1.1 and HTTP/2. The request log writes it at info with
  `end=shutdown` and no cause; it used to be an error with "Operation was cancelled". A `match` over `ExchangeEnd`
  needs the new case. A response that had begun is still `cut` with its status.

### Tools

- **`--version` says what a program was built from (#1500).** `okkama`, `sparrow` and `blade` print the commit, whether
  the sources were as committed, the build profile with PGO, the Rust compiler and the platform; `okkama` adds its
  standard library with a digest, so that two installations can be compared. A build without Git metadata says
  `unknown`. `-v` prints the version alone.
  **Breaking for scripts:** `--version` and `-V` print several lines now; the first one is `okkama 0.10.0`, as before. Use
  `-v` where one line is wanted. `blade` printed the bare number and now prints `blade 0.10.0`.
- **`okkama repl` works inside a Blade project (#1538).** Every input was refused with "Module version v1.0.0 is not allowed
  in a blade project". A variable may also keep a value of one of the project's own types between inputs.
- **The VS Code extension has one identity, `Okkama-lang.okkama-vscode` (#1540).** The Marketplace had that name, while
  releases and `make install` installed `local.okkama-vscode`, another extension to VS Code, which never updated from
  the Marketplace. `make install` removes the old copy, and the extension (0.13.1) offers to.

### Runtime

- **A run starts in the interpreter and compiles only what is hot (#1515, #1519).** A function is compiled at its 50th
  call, and a running loop moves to compiled code at its 5 000th turn. The compiler works on a thread of its own while
  the program goes on. A short program no longer pays for code it runs once: on an Apple M2 Max a tool that reads its
  options and a JSON file takes 6 ms instead of 33, a small search with a data dump 3.7 instead of 6.8, and an empty
  program 3.4 instead of 4.5. Long-running programs reach the same speed as before.
  A function too large to compile now runs interpreted where it was refused before. `SPARROW_CORE_TIER=0` compiles every
  function at its first call, as before; runs with `--stats` do so too.
- **Removed: three experimental switches (#1453).** `SPARROW_CORE_CHEAP_CODEGEN`, `SPARROW_CORE_REUSE_CONTEXTS` and
  `SPARROW_CORE_CODE_BATCH`, off by default since 0.7.10, do nothing now. Measured on the whole benchmark ladder, the first
  made programs slower and the other two changed nothing.

## [0.8.3] — 2026-12-16

Fixes of the stable line. Reading an object through a cap is now as fast as through accessor actions, and a SQLite
database in WAL survives a concurrent cold start. Nothing a program may write changes.

### Performance

- **Reading an object through a cap costs what its accessors cost (#1514).** A cap read where it was made is now the
  direct call of its projection, so the compiler inlines it and keeps an object that never leaves the action in
  registers, as it did for accessor actions. The two-pointer search of the report was 2.1 times slower with a cap than
  with accessors on an Apple M2 Max and now takes the same time. A cap that comes from elsewhere, a parameter or a
  field, is also read without a call where the projection is a field or small enough to inline.

### Fixed

- **Connections that open a new SQLite file in WAL at the same moment all open it (#1511).** SQLite refuses a
  concurrent switch to WAL at once, whatever the busy timeout, so a server whose workers opened a fresh database
  together could fail to connect with `SQLITE_5`. The switch is now repeated within the busy timeout of
  `SqliteOptions`; with a timeout of 0 it is still refused at once, as before.

### Tools

- **`make install` removes the library older versions left behind (#1501).** `install.sh` up to 0.5.8 installed
  `lib/okkama/native/<os>-<arch>/libokkama_native.*`, which nothing has used since 0.6.0. An upgrade now removes
  exactly these files and their empty directories; other files in the prefix stay. `docs/install.md` describes what an
  upgrade replaces.

### Compiler

- **A repeated enum case no longer breaks the cases after it (#1521).** With a case declared twice and a case with a
  payload after it, comparing the enum's values made the compiler panic; now the repetition is reported, and nothing
  else.
- **An enum declared twice is an error, not a panic (#1530).** The second declaration replaced the payloads of the
  first, so `==` or `match` on the enum could make the compiler panic. The first declaration now stays as it is and the
  repetition is reported.
- **`panic` as an operand compiles (#1531).** An arithmetic operator, a comparison or a concatenation with `panic` on
  either side gave an internal compiler error. The operands run from left to right and the panic ends the action, as it
  already did in an argument or after `&&`.

## [0.8.2] — 2026-12-14

Fixes of the stable line, most of them found by applications written in Okkama (Renewal, RoomBook, TaskRunner).
Nothing a program may write changes; one default behaves as it was documented to (`SqliteJournal.default_mode`).

### Documentation

- **web: the reference matches the code (#1504).** Route examples write parameters as `:id` (the `{id}` they showed
  is a literal segment and never matched); `RequestJson.text()` and `get(name)` answer 422, as JSON reading
  failures always do, not 400; a `RequestJsonOptional` is made by `optional(name)`; and `request.path().int()` says
  that an `int` has no fixed width, so a store with 64-bit integers needs its own bound.
- **fs: `FileEntry.stat()` says it follows a symbolic link (#1508)**, as it always did: a link to a file reads as the
  file and a broken link is `FileError.not_found`; `SymbolicLink` reads the link itself. Its comment said the
  opposite.
- **SQLite concurrency in `okkama man db/sqlite` (#1505).** One user per connection (`DbBusy` at once, from any
  task), SQLite's locks and the busy timeout, why a read transaction that then writes is refused at once, DEFERRED
  against IMMEDIATE transactions (a pool begins DEFERRED ones), journal modes on an existing file, and the cleanup
  pattern; which guarantee is Okkama's and which SQLite's. `DbBusy` and the `db/pool` transactions say the same.
- **What a SQLite connection refuses, in `okkama man db/sqlite` (#1498).** The authorizer deliberately refuses
  PRAGMA (also as a table-valued function), ATTACH and DETACH, BEGIN/COMMIT/END/ROLLBACK and
  SAVEPOINT/RELEASE/ROLLBACK TO, with a `DbFailure` of kind permission, "SQLITE_23", "not authorized". The page
  names the alternatives: `SqliteOptions` for connection settings, the transaction objects for transactions, and a
  schema-version table of the application's own instead of `PRAGMA user_version`.

### Fixed

- **Binding the result of `Future.cancel()` is a semantic error, not an internal compiler error (#1506).** `cancel()`
  produces no value: `let g = f.cancel();` now says `Expression does not produce a value` at its place, and the
  reference shows `cancel() is void` (it showed `Future<T>`). The statement `f.cancel();` is unchanged.
- **ISO and RFC 3339 parsing refuse an impossible date or time with their documented errors (#1497).**
  `IsoText("2026-02-30").date()` threw the date's `InvalidDate` instead of `InvalidIsoDate`; `local_date_time()`
  let `InvalidIsoDate` and `InvalidTimeOfDay` through instead of `InvalidIsoLocalDateTime`, and `Rfc3339` parsing
  likewise. Each now throws its own error, with the calendar failure kept as its cause in the report.
- **`SqliteJournal.default_mode` keeps the journal mode of an existing file (#1505).** It was documented to leave
  the journal mode as SQLite has it, but a file connection set the rollback journal (DELETE): opening a WAL database
  with `SqliteOptions()` turned it back into a rollback journal, and failed with busy while another connection had
  it open in WAL. It now sets no mode: a new file still gets SQLite's DELETE journal, a memory database MEMORY, and
  `delete_mode`, `wal` and `memory` still set theirs.
- **An `Around` no longer hides a table's exceptions from its `ExceptionScope` (#1503).** In `web/routing`, a
  table-level `ExceptionScope` stood outside the table's Arounds, and an `Around` answers every `Exception` from
  further in with its problem reply, so adding even a pass-through `Around` disabled the table's mapping (a scope
  that turned std's 422 into 400 answered 422). Now, at each level (the table, a `Scope`), the level's exception
  scope stands inside its Arounds, nearer the endpoint: it sees the exception, and the Arounds see the reply it made,
  the one the client gets. Levels still nest outer before inner, and Arounds keep their written order. The module
  reference (`okkama man web/routing`), the `Surrounding` doc and Bible §24.6–24.7 state the order with an example.
- `WebApplication.listen()` returns when SIGTERM or SIGINT finds a request still in flight after the drain's ten
  seconds, as documented: the request is cut off and the program goes on. Before, the drain's `TimedOut` escaped
  `listen()`, and with a request logger the cut-off request's cancellation was reported after `main` returned, so the
  process ended with 1 (#1509).

## [0.8.1] — 2026-12-13

The first fixes-only release of the stable line (0.8.x on `main`; new features go to the unstable 0.9 on `develop`,
#1493). Nothing a program may write changes.

### Documentation

- The Rust SDK 0.1.1 (`okkama-ext`, `okkama-ext-macros`, `okkama-ext-abi`) is on crates.io, published from the v0.8.0
  tag. The extension guide and its checked fixture now depend on `okkama-ext = "0.1.1"` from crates.io; the
  walkthrough was checked registry-only against the released Okkama 0.8.0.
- The README is a short front door with the website's positioning ("Build backends that know the rules"): one checked
  example (a queued job cannot complete; `examples/jobs/lifecycle.ok`, run by `examples/check.py`), Rust through an
  `okkama-ext` adapter, the Playground and Dev Stack, and links to the detailed documentation.

### Fixed

- **A `CancellationToken` constructed directly is a token nothing can request (#1481).** `CancellationToken()`
  ended the run with the uncatchable runtime failure "Invalid cancellation capability" at its first use. It is now
  what its documentation says: `requested()` is false, `check()` does nothing, and `wait()` waits until its Future
  is cancelled. Tokens from `cancellation.cancelling()` are unchanged.
- **A stub in a REPL input is named at the line you typed (#1485).** `...;` in the first line of an input said
  `"<input>" line 2` in its warning and its panic; it now says line 1, as the input's diagnostics do.
- **`okkama build -o DIR/` names the output path (#1486).** An output that names a directory, existing or not, is
  refused at once with "cannot write `DIR/`: it is a directory", and nothing is written; a missing directory used
  to be reported through the source map beside it (`DIR/.map`).
- **A compact match case with an exit explains itself (#1488).** `case 1: return 2;` used to say `Expect ";" after a
  compact match case`; it now says that a compact case holds a value, `throw` or `panic`, and that control flow
  needs a block case, as `else` fallbacks do since #1458. Bible §16 states the rule.
- **A Sparrow stack line cuts a long instruction text (#1490).** A `trap` with a literal longer than 4096
  characters printed it whole in the trace; the line now cuts it like the report's message (#1470).
- **`sparrow --stats`: hinted room unused (#1492)** counts only room a builder actually reserved; room the memory
  budget refused was counted too.
- Code comments that described the code wrongly (#1487), and an attribute on the wrong function (#1489).
- #1310 (a mixed HTTP/1.1 and HTTP/2 client hanging on a second request) was already fixed in 0.7.3 and is closed.

## [0.8.0] — 2026-12-12

Okkama 0.8.0 is the first stable release. It is a baseline: the language, the standard library and the tools as
they stand at the end of the engineering series 0.2–0.7, with documentation checked against the code that ships.
The code is 0.7.10 with the fixes found while the books were checked (see "Fixed in 0.8.0"). What changes is
the promise: this is the version to build on, and the one the documentation, the website and the examples
describe.

### What "stable" means from now on

- **An even minor version is a stable line; an odd minor version is a development line.** 0.8.x is stable; the
  next development line is 0.9.x. The patch number carries fixes. This replaces the 0.7.x rule, in which the
  parity of the patch number marked stability.
- A stable line receives fixes. New features and breaking changes to the language or the standard library land
  in a development line first.
- The runtime is **Sparrow Tweed**: Sparrow is the engine, Tweed its current generation.

### The language at 0.8.0

Okkama is a statically typed language for backend software built around domain code. Its one idea is to give
every part of a program the narrowest contract sufficient for its job, and to let the compiler hold it there.

- **Objects** are immutable, keep their fields private, and compose without inheritance (`does`).
- **Roles** narrow behaviour: a consumer gets only the actions its job needs. **Caps** narrow representation: a
  consumer sees a named view of an object, never its fields.
- **Successors** (`^`) are how state changes: an action returns a new object that says what happened, the old
  one stays as it was, and the result must be used.
- **Valid by construction:** constructors establish invariants with `confirm`, so an invalid object is never
  built.
- **Enums with payloads**, recursive ones included, and **exhaustive `match`** with nested and literal patterns
  and guards. Absence is `Maybe<T>`, never null. **Errors are enums**, caught by case.
- **Generics**, modules with `hidden` declarations, `const`, `once let`, exact big integers and rationals,
  explicit mutable state in `Cell<T>`, and equality as a static rule: a role never compares an implementation's
  fields.
- **Async** with structured `await`, tasks, channels, cancellation and timeouts, and **deterministic resource
  ownership**: a resource is destroyed by the scope that owns it, `async destroy` included.
- **Tests** live next to the code (`test` blocks, `fake` roles) and run with `okkama -t`.

### The standard library

One library in one style, covering what a backend needs: an HTTP server (routing, sessions, CSRF, HTTPS) and
client, WebSocket, PostgreSQL and SQLite; JSON, XML, CSV, TOML, CBOR, plist and HTML; templates; email (SMTP, IMAP,
POP3); cryptography, digests, UUIDs, compression and archives; regular expressions with Unicode properties; text,
locales, calendars, time zones and collation; files, processes, helper processes (`os/port`), logging and
configuration. Every module is documented, in the terminal (`okkama man`) and at
[okkama-lang.github.io/man](https://okkama-lang.github.io/man/).

### Runtime and tools

- **Sparrow Tweed** compiles every function to machine code before it runs (Cranelift), and has an interpreter for
  the same bytecode; the collector is precise and async frames are stackless. Built for WebAssembly, it runs the
  [Playground](https://okkama-lang.github.io/playground/) in the browser.
- **`okkama`**: run, check, build and exec, `fmt`, `lint`, `man`, `repl`, a language server for editors, and
  `okkama agents`, which teaches an AI agent the language from the toolchain itself.
- **Blade** creates, builds and runs projects and packages, native ones included.
- **Native extensions:** a stable C ABI and the Rust SDK (`okkama-ext` 0.1.1) bring Rust libraries in through a
  small adapter; any other language runs behind `os/port`.
- **Packages** for macOS 12+ (Apple Silicon and Intel) and Linux x86_64 (.deb, .rpm, archive), a container image
  `ghcr.io/okkama-lang/okkama`, and a VS Code extension.
- **The conformance suite** is the executable specification: 1820 cases, all passing on both engines, and a
  release gate that requires evidence for every core language rule (234 contracts).

### How we got here

- **0.4.0:** Sparrow compiles every function to machine code; errors are enums across the language and the
  standard library.
- **0.4.1:** the language proof of concept is complete: `async destroy`, `const`, operator roles, `Cell<T>`.
- **0.5.0:** cooperative async scheduling on every engine.
- **0.5.4 and 0.5.5:** the standard library is reviewed module by module, documented in full, and gains the web
  stack and the data formats.
- **0.6.0:** the rebuild, Sparrow Tweed: ownership tracked per instance, resources destroyed by their owning
  scope.
- **0.6.3:** the Okkama Bible, every rule with its reason, checked against the source.
- **0.6.6:** Okkama in the browser: the Playground, and Sparrow's interpreter.
- **0.6.8:** native extensions through a stable C ABI, helper processes in any language, and the guide for AI
  agents.
- **0.7.1:** trees and pattern matching: recursive enums, nested patterns, coverage checked case by case.
- **0.7.9:** equality becomes a static rule, and the language gate checks every core rule against conformance.
- **0.7.10:** the runtime does less work and holds less memory; extensions get cancellation notification and
  zero-copy byte transfer (SDK 0.1.1).

### Fixed in 0.8.0

An independent check of the Bible, the Book and the Sparrow Book against the code, claim by claim (about 4600 claims,
some 280 corrected in the text), found these defects; each is fixed, with a test and a conformance case where it is a
language rule:

- Language: an untyped alias of a bound action keeps the action-type boundary it needs before a call (#1473); a call
  through a role or a bound action on an object still being built fails before its arguments are evaluated (#1475); an
  operator's right operand must match exactly and is never converted to a role or `any` (#1477, as designed in #215);
  `none` is refused in every binding position and works as a member name, and a rebinding accepts every name a binding
  accepts (#1471, #1472). Cap names may be written in any case.
- Runtime: `rat.float()` rounds once, to the nearest binary64 (#1474); a map key that holds itself is refused instead
  of hanging (#1476); an array-bounds failure names the index and the length, and a report cuts very long texts with a
  marker (#1470).
- std: a WebSocket session over an input that ends at once starts and closes cleanly (#1479). Every std/http module
  and 140 more public objects have inline tests, and CI refuses a new public object without one (#1478).
- Tools: the fuzz crate's lockfile follows the workspace version (#1482).

### Documentation in 0.8.0

- **A new README** for someone who has never heard of Okkama: what it is for, one domain example with the
  compiler's own refusals, the standard library, Rust libraries, and where to try it. Installation, the language
  tour and contributing moved to their own pages (`docs/install.md`, `docs/tour.md`, `CONTRIBUTING.md`).
- **The Book, the Bible and the Sparrow Book, in English and Russian**, checked against the 0.8.0 code: every runnable
  example runs, every error example fails with the quoted diagnostic, and each document keeps an audit record.
  The Book gained a checker for all its code blocks and diagnostics (`docs/tools/`).
- **Documentation states the intended behaviour, never a defect:** every mismatch found while checking became an
  issue and was fixed in 0.7.10, so the books describe the language as it is meant to work.
- **The extension guide** describes SDK 0.1.1 and the host extras; the install guide gives the real platform
  minimums (macOS 12, glibc 2.17).

## [0.7.10] — 2026-12-12

Okkama 0.7.10 is a runtime and performance release. Native extensions get an optional table of host extras
beyond ABI 1: cancellation is told to the extension by the host, and large `@byte` values cross the boundary
without a copy on the VM thread (SDK 0.1.1). The collector and the ownership walks skip what can hold nothing:
int arrays of small values are collector leaves, and a container that can reach no resource is marked so for
good. Float arithmetic tests finiteness once per group, the end of a run no longer walks deep await chains
quadratically, and the shipped macOS executables start faster with chained fixups. It also carries the fixes
found while the books were checked against the code for 0.8.0: a generic bound now holds for role arguments,
every std object that uses time takes the caller's clock, and a dozen diagnostics and tools say what they mean.
Every figure below is a count (instructions retired, allocations, bytes); times are in the release report.

### Breaking

- Platform: the macOS executables (`okkama`, `sparrow`, `blade`) need macOS 12.0 or later, on arm64 and x86_64;
  they were built for 11.0. They link with chained fixups, which cut the dynamic loader's work before `main`:
  `okkama --version` 33.30 M → 28.15 M instructions (−15.5%), `sparrow --version` 31.92 M → 27.65 M (−13.4%),
  medians of 51 runs. `tools/package.sh` refuses a macOS executable without them (#1173). Only the three CLI
  executables take the 12.0 target; Cargo's host tools build as before (#1446).
- Language: a generic bound is a promise about every value of the type argument. A role argument meets a bound
  only by being that role; that some object does both roles no longer lets a value of one pass where the other
  is required, which compiled and then failed at run time (#1456). Narrowing a role to another role by a typed
  binding stays an explicit conversion, checked when it runs.
- std: every object that waits, measures or checks a date takes its clock from the caller, as the last named
  parameter `clock is Timing = SystemClock()`: `Port`, `TcpConnecting`, TLS, the HTTP/1 and HTTP/2 sessions and
  openers, `WebApplication`, `StaticFiles`, `Files`, `FileReply` and PostgreSQL join the HTTP client, the cookie jar
  and the sessions; a test drives them with one manual clock (#1460). The positional order of `StaticFiles`
  changed: pass `clock:` by name.

### Added

- Extensions: an optional table of host extras beyond ABI 1. A host that has it (0.7.10 and later) passes it
  to an extension's optional `okkama_extension_attach` export once, before any other callback; an older host
  never calls it, and ABI 1 itself is unchanged, byte for byte. Revisions only ever append entries
  (`OKK_EXTRAS_REVISION`, `okk_extras` in `okkama_ext.h`) (#1321).
- Extensions: extras revision 1, cancellation notification (`cancel_watch`/`cancel_unwatch`). A blocking native
  stuck in a system call learns of a cancellation from the host, at once on a task cancellation or teardown and
  within 2 ms on a run interruption, instead of polling `okk_cancel` from a watcher thread per call: the
  frozen-socket sample is released by `future.cancel()` and `Within(…)` with 0 SDK watcher threads and 2 host
  registrations (1 watcher thread before). `OKKAMA_EXT_CANCEL_WATCH=0` offers the entries null (#1289).
- Extensions: extras revision 2, large `@byte` values without a copy on the VM thread: a retained view of an
  argument for the whole call, and a block the host allocates and adopts as the result. A 68 MiB result with the
  same value as an argument: 0 copies on the VM thread instead of 2 (136 MiB), 54.6 M fewer instructions;
  checked mode still copies every view. `OKKAMA_EXT_BYTES_VIEW=0` turns it off (#1300).
- `--stats`: `machine code, committed bytes` (#457); `heap pages, peak bytes`, `heap empty pages kept, peak`,
  `heap large objects, peak bytes`, `heap mark work list, peak bytes`, `heap liveness map, peak bytes` (#1185);
  elements traced and scanned for smalls, arrays marked small, large builder buffers moved and their bytes, hinted
  room unused (#1186); `end walk steps` (#1396).
- Tools: `tools/profile/macos-startup*`, an instruction counter for the cost of a process before `main` (#1173);
  `bench/jit-pages/`, machine code against committed pages per program (#457); `bench/blocking/`, the counts of
  blocking native work (#7, investigation only: no change to how such work runs).
- A/B switches, off by default: `SPARROW_CORE_CODE_BATCH=callees|page`, which finalizes a first-called function
  with up to 16 small callees in the room left on its last code page (#457).
- SDK 0.1.1 (`okkama-ext`, `okkama-ext-macros`, `okkama-ext-abi`): `okkama_ext::extras`, the host's
  cancellation notification for `Cancel::on_cancel`/`fd`/`wait`, `HeldBytes` and `HostBytes` (#1321, #1289,
  #1300). An extension built with it still loads on Okkama 0.6.8–0.7.9 and keeps the 0.1.0 behaviour there.
- A/B switches, off by default: `SPARROW_CORE_SEAL=early` seals JIT blocks once their last predecessor is
  emitted, so loop-invariant roots stop going through loop-header parameters: steady instructions 06 −13.8%,
  02 −7.5%, 07 −6.9%, 10 −3.9%, 08-roles −0.8%, cold CLI start +1.07% (#1182). `SPARROW_CORE_CHEAP_CODEGEN=300`
  and `SPARROW_CORE_REUSE_CONTEXTS=1` for short CLI programs (#1404). Their defaults wait for a ladder A/B
  (#1453).
- Language: `Maybe.none == m` takes its type from the right operand, as `m == Maybe.none` does from the left
  (#1457). A map key's type may cycle through an object and a variant whose recursion ends, such as a linked
  chain of stops (#1461).

### Changed

- Runtime: int arrays whose elements are all small are collector leaves, found when first marked or made so at
  birth (slices, flat concatenation, sorts, `removed`/`replaced`). Builders learn the length of their call site and
  take that room at the first push. 06-collections, 20 repetitions: elements traced 8 496 920 → 146 558,
  collections 50 → 41, large buffers moved 1 060 → 106 (104 MB → 10 MB); steady instructions −2.9%, every other
  ladder program within ±0.25%. On by default; `SPARROW_CORE_SMALLS=0` and `SPARROW_CORE_BUILDER_HINTS=0` turn
  them off (#1186).
- Runtime: a container that can reach no resource identity is marked inert for good: ownership walks skip it,
  and it needs no structure-index entry or watch. It is set where a walk finds nothing to index and at birth
  (slices, concatenation, `map.new` and `map.merge` of such parts, the shared empty values). 11-ownership per
  repetition: walks 1 210 → 940, walk steps 6 642 → 6 372, summaries inherited 2 999 → 2 099, steady
  instructions 75.36 M → 71.02 M (−5.8%); destroy traces are unchanged. `SPARROW_CORE_INERT=0` turns it off (#1183).
- Runtime: a new object whose fields hold only inert containers (an empty array, an empty map, a slice of an
  inert array) gets no resource identity, the same on both engines; message pins and lent values skip inert
  containers too. Destroys happen in the same order; only the identities' numbering changes (#1444).
- JIT: a group of checked float operations tests finiteness once, at its results that leave the group, and
  replays the group exactly in a cold path when the test fails. 03-float steady instructions −37.5% (cold
  −19.8%); its general version −28.5% (`Mandel.escape` 92 bytes larger). Failures are reported at the same
  operation with the same text. On by default (`SPARROW_CORE_FLOAT_GROUPS=sinks`; `0` and `all` for A/B) (#1184).
- Runtime: the walk at the end of a run remembers the frames it proved for one epoch, so an await chain of depth
  d costs O(d) instead of O(d²): 16 000 deep, end walk steps 128.1 M → 32 008, instructions 6 316 M → 1 702 M;
  the ladder within ±0.35%. `SPARROW_CORE_END_MEMO=0` restores the old walk (#1396).
- Runtime: marking takes long arrays and builder buffers 256 elements at a time, and a compiled unit drops its
  Cranelift context right after code generation. Peak footprint: bench/startup cli.ok 27.26 → 19.56 MB,
  08-roles 19.33 → 15.94 MB, 06-collections 19.92 → 18.02 MB, 10-app 15.14 → 13.30 MB, 11-ownership 19.61 →
  17.84 MB; 04-bigint +0.18 MB. On by default; `SPARROW_CORE_MARK_SLICES=0` and `SPARROW_CORE_KEEP_UNIT_CONTEXT=1`
  turn them off (#1185).
- Runtime: a string or big-integer literal is one heap value per instruction per runtime, shared by every inline
  site, closure entry and recompile, on both engines: 8 callers × 12 inline sites of one literal allocate 203 runtime
  strings instead of 298 (#1222).
- JIT: speculative compilation no longer compiles the function being compiled again when a callee calls it back
  (mutual recursion): one compile fewer per such cycle (#1442).
- std: SQLite requests carry their operation in the job itself, and integers bind and read without temporary
  decimal strings: −4.26% allocations per prepared point query (141.3 → 135.3 Rust requests). On by default;
  `SPARROW_CORE_SQLITE_COMPACT_JOBS=0` and `SPARROW_CORE_SQLITE_INTEGER_WIDTH=0` turn them off (#1447).
- CI: every job has a timeout, and t/ under GC stress on the interpreter is its own parallel Wave job (#1449).

- Runtime: speculative compilation skips units that would be stale on arrival and calls that lie only on a
  path to a throw, and holds a unit's closure entries until it is installed; contracts count a value's cells
  once; std's `cli/command` compiles only the option checks a program uses. A short CLI program: −12.3%
  instructions (−13.2% without the compile worker), footprint 18.1 → 16.0 MiB (#1404).
- Tools: the toolchain preparation for Rust 1.100.1: clippy-clean on 1.100.1 and 1.97.1, the stamp of
  `tools/gate` follows Cargo 1.100's layout, and the runtime's 25 `char` calls that read std's Unicode tables are
  audited for Unicode 18. The pin stays at 1.97.1 (#1172).

### Fixed

- Extensions: a library loaded through a hard link (or named twice by different paths) is the same extension,
  instead of failing with `duplicate extension symbol … in two extensions` (#1443).
- Tools: `tools/package.sh` without `--target` works under macOS `/bin/bash` 3.2 (#1448).
- Runtime: #1186's builder learning no longer sits inline on every builder's hot path: micro reduce-build
  +6.1% → +2.6% and filter-map +3.9% → +2.7% instructions against 0.7.9 (#1454).
- Tools: in Wave's interpreter job, t/'s `sparrow` configuration inherited `SPARROW_CORE_INTERPRET=1` and
  compared the interpreter with itself; each configuration now owns its engine switches (#1451).
- Compiler: a map key type that cycles through an object and a variant no longer overflows the compiler's stack
  (#1461). One diagnostic per error where there were two: a recursive error enum, a refused fake or constructor,
  and a comparison obligation (#1463). `any` in a native extension declaration is refused when it is checked, and
  `okkama ext declare` refuses such an export instead of generating a module that does not check (#1463, #1467).
- Diagnostics: a `main()` result outside 0..255 fails as a `RuntimeError` like every run-time failure (#1455); the
  roles-do-not-compare diagnostic names `file:line:col` (#1458); `m else next` and `m else return 1` say what an
  `else` after a `Maybe` takes; a `char` action that needs `import "compare"` says so; a repeated variant map key
  names the variant, not an internal name (#1458, #1463).
- Runtime: a reset while a TCP connection's options are set is `connection_reset`, as on reads and writes (#1465);
  invalid UTF-8 in the environment no longer panics the CLI, and an unreadable switch is the error that names it
  (#1467).
- Tools: the REPL keeps a cell's `...` stubs and warns about them (#1459); `okkama build -o /dev/null` succeeds with
  its warnings, and the source map is written before the program (#1462); `okkama fmt` places comments by syntax,
  never by their text (#1464); `SPARROW_CORE_CONTRACT_CELLS` refuses an unreadable value (#1462).
- Blade: `blade run --all` stops every app when one cannot be waited on; `blade add` and `blade remove` know apps'
  dependencies; a missing app entry is named as the app's (#1466).

Release micro A/B against 0.7.9 (66 programs, two layout seeds, ABBA): geometric mean −0.25%. Known: micro
map-literal-12 is +8–12% on Linux from stack placement, not extra work (#1452).

## [0.7.9] — 2026-12-12

Okkama 0.7.9 makes equality a static rule. A role no longer compares structurally: a consumer that receives a
`Pricing` cannot observe the implementation's fields through `==`, at any depth, in any container or at any
comparison entry point (#1348). Against an explicit enum constructor, `==` compares the tag and only that case's
fields. The release also brings literal subpatterns and guards in `match`, variants as map keys, `...` stubs,
Unicode property classes in regexes, and the first executable coverage gate of the language rules (#1400).

### Breaking

- Language: values of a role type do not compare with `==`/`!=`, nor anything that holds a role (an object field,
  an array, a map value, a variant payload, a generic argument). The same holds for `contains`, `index_of`, array
  `-`, `test.is`/`test.isnt`, value patterns and `Atomic.compare_and_replace`. Compare what the role declares
  instead (`a.price() == b.price()`). This supersedes the role equality of #299 (#1348, #1352).
- Language: `any`, caps and opaque handles are refused at every statically visible depth, with the path to the
  leaf in the message (`Cannot compare Order and Order: Order.pricing → Pricing is a role`) (#1349).
- Language: a generic parameter that a body compares requires comparable arguments at every instantiation;
  `Atomic<T>.compare_and_replace` requires a comparable `T` at the call, and `Atomic<T>` without it stays legal
  (#1350).

### Added

- Conformance: the language rules are a catalogue of 234 contracts with stable ids, scopes and normative
  anchors; every negative case names its diagnostic line and has a positive control. `ocs gate --profile
  language-core` runs on both Sparrow engines in Wave and blocks; a pull request that changes a language rule must
  bring its evidence (`ocs changed`). The gate passes on 0.7.9: 1658 language cases on each engine (#1400).
- Language: against an explicit enum constructor, `==` and `!=` are directed by it: a payload-free case
  (`x == Payment.pending`, `m == Maybe.none`, either side) compares the tag only, and a case with a payload compares
  the tag and then that case's fields. A binding, a constant or a call is not a constructor (#1349, #1348).
- Language: `...` is a statement stub (#1402). An action whose body or branch is `...` still has its declaration
  and its other paths checked. Every launch writes `unimplemented at "file.ok" line N` to stderr for each stub site
  of the program it loads, before any user code runs, and `run -t` also covers test and fake bodies. Reaching a stub
  is a panic: not catchable, the run reports the site and exits 1. A built artifact keeps the sites, so an unused
  stub still warns. The SPB format moves to version 20. Editor highlighting in VS Code extension 0.13.0.
- Language: a variant pattern takes literals and plain enum cases as subpatterns: `case Expr.add(Expr.num(0), x)`,
  `case Expr.bin(Op.add, l, r)`, `case Token.word("let")`, negative and based ints, chars and bools. A float or a
  constant's name stays refused. Scalar `match` uses the same exhaustiveness checker, so a bool `match` with `true`
  and `false` needs no `else` (#1241).
- Language: case guards, `case P if cond`, in variant and scalar matches. A false guard goes on to the next case; a
  guarded case never counts for exhaustiveness; the bindings are borrowed during the guard; a guard cannot `await`,
  and a `catch` takes none. `case _ if cond` is a guarded remainder, so a scalar guard reads the subject:
  `case _ if n < 0` (#1242).
- Language: a variant is a map key when every payload of every case is a key type, recursively:
  `[Reading.value(1): "one"]`, `%Maybe<int>:V`. Keys compare by case and payloads and sort by case declaration
  order, then payloads (#289).
- std: Regex Dialect 1 has Unicode property classes `\p{…}` and `\P{…}`: General_Category (`\p{L}`, `\p{Lu}`,
  `\p{Letter}`), Script and Script_Extensions (`\p{sc=Greek}`, `\p{scx=…}`), and Alphabetic, White_Space,
  Uppercase, Lowercase and Emoji, also inside classes and as `\pL`. Names match loosely; an unknown one is a syntax
  error at its offset. The data is Unicode 17.0.0, as for case folding; `ignore_case` does not widen a property
  (#1220).

### Changed

- Language: `0x` and `0b` literals are exact integers of any width, like decimal ones: `0x8000_0000_0000_0000` is
  `9223372036854775808` instead of a lexical error. Bitwise operations keep their 64-bit window (#1433).
- Language: named arguments are evaluated in the order they are written, then the omitted defaults in declaration
  order, as the reference promised; they were evaluated in parameter order (#1434).
- Language: `okkama run` on a module without `main` is a semantic error before anything runs, not a runtime
  failure (#1436).

### Fixed

- std: `os/port` waits on a private flag with `compare_and_replace` instead of comparing the outcome, which held an
  opaque JSON node; `url/value`, `html/events` and `xml/parse` no longer rely on role equality. No public change
  (#1351).
- Language: a refused search's `else` fallback no longer adds `Optional fallback requires Maybe<T>` (#1439).
- Conformance: the OCS endpoint's check mode analyses test and fake bodies, as `okkama check` does (#1440).
- Language: a variant pattern on a value of a role type is refused with a message that names the role and the
  variant (`Variant pattern Coded.coded(code) cannot take apart a value of role type Error; …`) instead of
  `Undefined variable` (#1438).

- Language: a public `const` whose type reaches a hidden type is an error: `Public constant "N" exposes hidden type
  "T"`; `hidden const` stays allowed (#1435).
- Language: array and map difference in a module constant (`const REST = [1, 2] - [2];`) is computed instead of
  failing with `expected array value` (#1437).

## [0.7.8] — 2026-12-11

Okkama 0.7.8 is a small std release. `crypto/key_format` reads RSA private keys in the PKCS#1 form GitHub and older
OpenSSL give them in (#1431).

### Changed

- std: `ParsedPrivateKey` (`crypto/key_format`) also reads a PKCS#1 `RSA PRIVATE KEY` PEM block, the form GitHub
  gives App keys in and older OpenSSL writes. `pkcs8()` returns it wrapped as a PKCS#8 `PrivateKeyInfo`, byte for
  byte what `openssl pkcs8 -topk8 -nocrypt` writes, so `algorithm()` answers `rsa` and
  `RsaPrivateKey(pkcs8: parsed.pkcs8())` loads it (#1431).

## [0.7.7] — 2026-12-11

Okkama 0.7.7 continues the 0.7.x series with diagnostics and Blade. A built program that fails under `blade run`
or `okkama exec` now shows the same source-level stack as `okkama run`, from a location map written beside the
artifact (#1403), and a mistyped command-line option is answered with the declared spelling it clearly meant. Blade
builds and runs several named programs of one project, alone or together (#1406). HTTP request logs say what the
server actually wrote, from a report the server makes for each exchange (#1281). Sparrow's current version is
called Tweed everywhere (#1426).

### Added

- Blade: several programs in one project (#1406). `[apps."NAME"]` (a project-relative path such as `cmd/web`)
  declares each app's entry, output, args, env and own dependencies, instead of `[build]`/`[run]`. `blade build APP`
  and `blade run APP [-- ARGS]` act on the app named exactly as declared; with several apps and none named Blade
  asks instead of guessing. `blade build --all` builds each app on its own; `blade run --all` builds every app,
  starts none when one fails to build, then runs them together: output lines marked `[APP]`, an app that ends with
  0 ends alone, one that fails stops the others (SIGTERM, then SIGKILL after 5 s) and its status is Blade's, and
  SIGINT/SIGTERM stop and reap every app. Each app compiles only its entry and what it imports, rebuilds when a file
  it read changes (the build's location map lists them) and builds and loads only the native packages it reads. An
  app's dependencies join the project's: one `pkg/`, one version per package, and a package declared differently in
  two places is refused. Projects with `[build]`/`[run]` work as before.

- `okkama build` writes `FILE.spb.map` beside the artifact: the source places of its instructions, with project
  files named relative to the build directory, std files relative to the std directory and no source text. `okkama
  exec`, and so `blade run`, reports an uncaught failure with the source line and stack `okkama run` shows, when the
  map was written for that very artifact (checked by digest) and a source line only when the file still has the
  text it was built from (#1403).

- `cli/command`: when one declared option, flag or child command is clearly what a refused argument meant, the
  `CliFailure` message ends with it: `-interface` is refused as `unknown short option; did you mean --interface?`.
  Leading dashes do not count; otherwise a name at most two edits away (one under six letters, none under three) is
  offered only when no other name is as near. What is accepted does not change. The module's documentation and Bible
  23.5 answer a `CliFailure` in `main` with one line and `Try '… --help'.`, no trace (#1403).

- `http/request_context`: the server reports how each exchange ended on the wire (#1281). `context.watch(watcher)`
  tells an `ExchangeWatching` once: `ExchangeEnd.answered(status)` (the whole response went out), `cut(status)` (it
  began and did not finish), `reset` (an HTTP/2 stream reset with no status) or `dropped` (nothing went out).
  HttpServer over HTTP/1 and HTTP/2 and `WebTestClient` report; `report(end)` is theirs to call, and only the first
  report counts.

### Changed

- Tweed is the only name of Sparrow's current version (#1426): the code, the benchmarks, the docs, the Bible's
  figures and the conformance cases no longer name the version before it, and history says "Sparrow 0.5". The micro
  runner's `--engines tomato` alias is gone (`sparrow` is the engine).

- Request logs (`WebApplication(logger:)`, `AccessLog`) are written from the server's report, not predicted from
  what the handler returned (#1281): a handler its deadline cancelled is 503, a response whose body broke keeps its
  status with `end: "cut"`, and an exchange with nothing written is `-` with `end: "dropped"` (or `"reset"` over
  HTTP/2). The time taken now runs until the response was written. Called without a server or `WebTestClient`
  (a handler run by hand), they write nothing until the context is told `report(end)`.

- `okkama exec` no longer shows instruction numbers, opcodes and registers in a failure's stack by default: without
  a matching map it names the functions only; `OKKAMA_TRACE=vm` asks for the stack in Sparrow terms (#1403).

## [0.7.6] — 2026-12-11

Okkama 0.7.6 is a small maintenance release of the 0.7.x series. The SPB verifier and the extension binder now check a
native's ABI signature by one rule (#1223), and the release gate no longer trips over a Blade test racing a freshly
written executable (#1424). Programs, std and the ABI behave as in 0.7.5. The official CLI image can now be built and
published for a release as soon as it is cut (#1237).

### Added

- The Image workflow's manual run takes `version`, a published release to build instead of the Dockerfile's pin: its
  archive checksum is the release's own `.sha256` asset and its revision the commit its tag points to. With `publish`
  on `main`, it pushes `ghcr.io/okkama-lang/okkama:<version>` once (#1237).

### Changed

- One check of a native's ABI signature serves both the SPB verifier (std natives) and the extension binder; the only
  difference, how a signature may name a handle, is now spelled out (`HandleNames`) and pinned by a contract test.
  Which signatures load does not change (#1223).

### Fixed

- Blade's toolchain-probe tests run every freshly written stand-in `okkama` through one retry for ETXTBSY, not only the
  first probe, so a test thread forking at the wrong moment no longer fails the release gate (#1424).

## [0.7.5] — 2026-12-11

Okkama 0.7.5 continues the 0.7.x development series (the first stable release is planned for 0.8.0, #1224). Its theme
is async and HTTP reliability.

**The end of the program.** It awaits an `async destroy` of what it keeps to the end, as an async scope does, instead
of refusing it (#1367); it waits only for timers and I/O of its own work (#1391), at any await depth (#1394), and keeps
the wakes of Futures that become its own (#1411). In the REPL, what a cell's end gave up never runs again (#1395).

**Ownership of what tasks borrow.** A value, a Future or a group that a running task still reads is no longer destroyed
under it, whatever the declaration order, the form of the block or the way the task was started (#1311, #1345,
#1353, #1354, #1356, #1360); what a result borrows lives through the end of that result's `destroy` (#1346, #1357),
and an unfinished Future keeps what its inputs borrow until its task finishes (#1359). A value whose task has finished
is destroyed when the scope that received it closes (#1358).

**Channels.** Unread messages that hold their own channel, or channels that hold only each other (also through a
Future in a message, or once the last outside holder has gone), are destroyed once nothing can read them (#1312,
#1347, #1362, #1363, #1364, #1365).

**HTTP.** HTTP/2 costs much less per frame (#1305), and the shared HTTP client no longer keeps what a request that gave
up used to connect (#1316).

**Tooling.** The editor analyses a file with the other files of its module (#1399) and no longer warns about missing
documentation while editing (#1382); the VS Code extension speaks English and ships with the release as a checked
VSIX (#1398, #1401). Release checks include a native cold-start A/B (#1405).

**Security and robustness.** `serde_json` 1.0.157 (RUSTSEC-2026-0649, -0650, #1408); constant ranges, format widths,
`repeat` and `characters()` keep to their bounds and the memory budget (#1234).

### Added

- **The VS Code extension ships with the release (#1398).** Each release (and nightly) carries one
  platform-independent `okkama-vscode-<version>.vsix` with its `.sha256`, built once in `packages.yml` from the
  release's commit (`.github/workflows/vscode.yml`, also run by the Wave): Node 24.11.0 and every npm package pinned by
  lockfile, vsce 4.1.1 in `tools/vscode`, install scripts off. Before publication the job runs the editor tests
  (grammar checks and TextMate tokenization), checks the package (`tools/vscode/check-vsix.py`: identity
  `local.okkama-vscode`, version, the grammar, client and licence bytes, exactly the locked production packages each
  with its licence text, no tests), requires a higher extension version whenever the extension changed since the
  previous release tag, and writes and verifies the checksum; the publish job verifies every asset's checksum again.
  The release notes open with a VS Code section: download, install or update (**Extensions: Install from VSIX…** or
  `code --install-extension … --force`), that the VSIX does not include Okkama, the Okkama version it was tested
  with, and how `okkama.serverPath` selects the packaged server. The package smoke test drives each packaged CLI's
  `okkama lsp` as the extension does (`tools/vscode/lsp-smoke.py`: the installation's own std, the release's version,
  diagnostics without `missing-docs`, hover, symbols, formatting). `make vscode` builds through the same script. The
  installers do not install the extension or change VS Code settings. Extension 0.12.0: it states its licence
  (GPL-3.0-only) and carries `LICENSE` and the bundled language-client libraries' licence texts; the README covers
  release installs, which Okkama runs the server and the diagnostics the editor shows.

### Changed

- The VS Code extension speaks English: its settings, the message shown when the language server fails to start,
  and its README and changelog. Version 0.11.1; the language server, the syntax rules and the dependencies are
  unchanged (#1401).
- Release checks: before a tag, a native cold-start A/B against the previous release is required
  (`bench/startup/run.py`: an empty program and a short CLI that parses its options, reads a JSON config and prints
  one line; default JIT and interpreter measured apart, fresh processes, outputs checked). Shared CI timings do not
  replace it (#1405, related to #1404).
- The end of the program awaits an `async destroy` of what it keeps to the end (a detached task's result, a value lent
  to a task that outlived its lender), as an async scope does: shielded from cancellation, on a failing end too, with
  the tasks and I/O the destroy starts running meanwhile. Before, the end closed what it kept synchronously and refused
  such a destroy ("an object with an async destroy was released in a synchronous scope", exit 1). The run's own
  failure stays first and keeps the exit status; a failing destroy follows it as a secondary failure, after `main`'s
  and the let-go failures. A destroy that can never complete (or a task it started that cannot settle) is reported as
  "the end of the program cannot complete: no task can make progress", after the run's own failure if there is one;
  there is no timeout. By then the program's tasks have ended (the end cancels them first, §20.13): a destroy that
  awaits one gets its outcome (`Cancelled`), and one that waits for something only such a task could bring cannot
  complete. An unfinished cleanup is an error (owner, 2026-12-06). A Future such a destroy awaits completes for it
  even when a task the end gave up started it first and its timer or I/O came while only that task awaited it
  (#1411).

  **Compatibility.** A program whose `async destroy` at the end was refused, or was silently lost (a value carried to
  the end only by a running task), now runs it. Where that destroy needs a task the end has already cancelled (it
  awaits the task, or waits for something only the task would bring), it cannot finish, and the run ends with that
  cleanup failure: exit 1 when there was no failure before; otherwise the earlier failure stays the report and keeps
  its exit status, and the cleanup failure follows it once as a secondary failure. The order in which the end cancels
  tasks is unchanged (#1367).
- A Future that finished with a result and is then given to a child that outlives its starter no longer keeps alive,
  for that child, what only its arguments borrowed: such a value is destroyed when its own scope ends, not when the
  child's group closes or the program ends (#1314).
- HTTP/2: a body whose length its source knows (a body in memory, for one) ends its stream with its last DATA frame
  instead of an empty DATA frame after it, on the client and on the server (#1305).
- The editor (`okkama lsp`) no longer shows the `missing-docs` warning on each undocumented public declaration while
  it is being written (#1382). Analysis errors and the other lint rules, `unresolved-doc-link` among them, still
  show, and so does a completed std wave's `missing-docs` error; `okkama lint`, `okkama man`, doctests and the std
  documentation gates are unchanged.

### Performance

- HTTP/2 costs much less per frame (#1305). The reader takes frames from a 64 KiB buffer instead of two or three
  reads of the transport per frame (the server's per-read timers only when it waits for the peer); the writer sends
  every queued group in one write (a WINDOW_UPDATE pair, the frames of a group); a DATA grant carries up to four
  frames; frames other than HEADERS are handled without an async step. Sparrow's byte buffers copy whole slices
  instead of byte by byte (also io/buffer). Between an Okkama client and server over loopback (h2c, one process,
  Linux in Docker, medians of three interleaved runs): a 4 MiB PUT 35–41 → 10.6–11.1 ms, a 4 MiB GET 34.5–35.6 →
  10.8–11.0 ms, a 3-byte PUT 473–500 → 358–377 µs; HTTP/1.1 unchanged (4 MiB PUT 2.4–3.1 ms). With curl as the client
  the server takes 21–23 → 10 ms per 4 MiB PUT and 7.4–8.1 → 4.0–4.1 ms per 4 MiB GET. Per DATA frame (both sides):
  146 → 39 awaits, 89 → 25 futures, 143 → 23 native calls. Std micro-benchmarks: −25% by geometric mean over the
  35 HTTP/2 cells and four buffer and body cells (frame bytes −86%, frame validation −91%, input run −45%, send data
  −19%), none slower beyond the noise. The copies of a DATA payload are as many as before.
- Closing a scope costs nearly what it did in 0.7.4 again (#1421). The close of a region (`region_close_until`) had
  grown by half with this release's ownership rules (#1311, #1353, #1356, #1357, #1362, #1364), and every close paid
  for parts that only a close with groups, pins or kept Futures uses. The micro cell `cancel-async-cleanup` (a task
  with an `async destroy`, cancelled and awaited) ran 287 more instructions per iteration (+2.7%; the same work by
  every runtime counter) and took 4.7% longer by the mean over link orders (one link order alone moves the cell by
  about 2%, hence +1.3% and +13.8% on the release report's two). Those parts are out of line now, and the tests "this
  Future has ended" and "this value is not pinned" are inline: +21 instructions against 0.7.4 (+0.2%; 26 more
  branches and 56 more loads per iteration stay, the tests the new rules need), and about +1.5% in time (−0.6% to
  +3.2% over four comparisons, eight link orders in three of them). No rule changed.

### Fixed

- The editor (`okkama lsp`) analyses an open file with the other files of its module, as `okkama check` takes them
  (#1399). A file shown alone no longer reports a sibling's declarations as unknown, and hover, go to definition and
  completion reach them. In a blade project the module is the files `[build] entry` lists; a file the project does
  not list is analysed alone. Outside a project, a file of the same directory joins when it declares the same module
  (name and version) and a module-level name the module's files use that no other such file declares; a file with a
  second `main()` does not join, so a directory of separate programs stays apart, and nothing is taken from other
  directories. The sibling's unsaved text is used when it is open, its file otherwise; a sibling's error is shown in
  that file, not copied onto the open one, and imports stay with their file. A client that can watch files is asked
  to report changed `.ok` files and `blade.toml`, and the open files are checked again. No directory of more than 64
  `.ok` files, and no file over 1 MiB, is read for siblings.
- VS Code highlighting: `test.case(name) { … }` (a named sub-case, #809) is highlighted as a test action, not as a
  `match` case keyword (#1398, extension 0.12.0).
- An `async destroy` at the end of the program that awaits a chain of nested async calls deeper than 61 (a recursion,
  say) completes as it would in `main`. Before, such a chain was not counted as the end's work: the run reported "the
  end of the program cannot complete" and exited 1. An await cycle is still reported as before (#1394).
- The report that the end of the program cannot complete no longer waits for the timers and I/O of tasks the end has
  given up and will never resume (a task that a plain `destroy` at the end starts, for one). Before, an `async
  destroy` stuck at the end was reported only after such a task's timer fired (3.5 s instead of at once in the
  review's probe), and never when that task waited for I/O that did not come: the run hung. The timers and I/O of the
  end's own work are still awaited; there is no timeout, and what the end cancels and when is unchanged (#1391).
- An object that owns a `FutureGroup` is destroyed again when a Future that reaches it runs in that group: its own
  action started from outside, an action given the object or a related object, a returned group whose child was given
  it, two objects that start each other's actions, nested groups, and a group a running child of its own borrows when
  the group's owner closes first. Before, the scope's close carried the object into its own group, and neither had its
  `destroy` run, not even when the program ended. The destroy now runs when the object's owner closes, as for an object
  bound where it is used that starts its own action: with the owner when the child has finished or the group was
  waited, after the program's end while the child still runs (Bible 20.9). Programs that ran their destroys before
  see no change (#1311).
- An unread channel message that holds a capability of its own channel (a fresh or a borrowed endpoint, or the channel
  itself) is destroyed with the channel's last capability outside the message, as an unread message without one is.
  Before, neither the message nor what it held was ever destroyed (#1312).
- Unread messages of channels that hold only each other's capabilities (two channels, or a ring of more) are destroyed
  with the last of those channels' capabilities held outside the messages, as one channel's unread message is: each
  message once, where the same program reading the messages in that scope destroys them. A capability held outside,
  such as a receiving end the caller keeps, keeps the messages until it closes, and so does another holder of one of
  the capabilities inside them (an unread message of a channel outside, a running child). Before, neither the
  messages nor what they held were ever destroyed (#1347).
- A result that a running child still reads through a pin is kept whole when the caller drops it instead of binding
  it: before, its parts were destroyed at the caller's scope end, under the child, and its own `destroy` ran after
  theirs (#1345).
- A value a running child still reads is no longer destroyed under it when the caller drops it and calls an action on
  it (or on a part of it) in the same block, a Future the child awaits included. The value belongs to the caller's
  scope (Bible 11.5): it is destroyed once, when that scope closes if nothing holds it for the child any more (a child
  that has finished holds it only through a result that borrows it, #1358), otherwise when what keeps it for the child
  closes. Before, the first action called on it took it over as a fresh argument and destroyed it on return. The same rule moves a destroy later for a value that
  an unread channel message or a result a group keeps also borrows, when it is passed to a new child as an argument:
  the child borrows it instead of owning it, and it is destroyed once, when the child's group closes, not at the end of
  the child's body (#1353).
- A result kept by a group or by the program no longer reads, in its `destroy`, a value it borrows from another owner
  that closed first: the value now lives until the result's destroy (an async one included) has ended, whether the
  child finished before or after its starter's scope closed, and for a finished Future given to a child. Before, the
  value was destroyed with its owner and the result's destroy read it afterwards (#1346).
- The HTTP/2 and mixed clients no longer keep, until they close, what a request that gave up used to connect. When
  the request that asked for a new connection timed out or was cancelled while others still waited for that connection,
  a few small values of its connection state (three on HTTP/2, two on a mixed client) stayed until the client was
  closed or left its scope, more with every such request (0.7.3 Known limitations). A connection's opening now makes
  its own. The request still leaves by its own deadline, the others still get their answers over that connection, and
  no request is sent again (#1316).
- A Future given to a child that outlives its starter before that Future finished (not run yet, or still running)
  now keeps what its result borrows as a finished one does: the value lives through the end of the result's `destroy`.
  The same holds for a Future that a finished group child was given, which its group takes along. Before, the value
  was destroyed with its owner and the result's destroy read it afterwards (#1354).
- A finished Future returned by the action that owns a value its result borrows (`let pool = Pool("local"); let f =
  Client(pool).open(); await f; f;`) now takes that value with it: the value lives through the end of the result's
  `destroy`, an `async destroy` included, and is destroyed after the result, whether the caller binds the Future, takes
  its result, drops it or passes it on, and whether the value reached the result through the Future's receiver or its
  argument. A value the action returns beside the Future stays the caller's. Before, the value was destroyed with the
  action, and the result read it afterwards, in its `destroy` and even before. One working program changes: when a
  child of the caller's group read the value and finished before the caller's scope closed, the value is now destroyed
  with that scope, after the result, as when the action returns the result itself, instead of when the group closes
  (#1357).
- An unread message holding a channel capability that a holder outside the channel also kept (an unread message of
  another channel, a value taken out of one, a child the capability was lent to) is now destroyed once that holder
  goes without anybody having read the channel: with the closing region that held it, or, for a child that ended
  without reading it, when the child's group closes. Before, nothing checked the channel again, and its messages
  (with what they held, a pair of channels holding each other included) were never destroyed (#1364).
- Unread messages of channels that hold each other's capabilities only through a Future inside a message (in its
  inputs, or in those of a Future it holds: `Note(Res("note"), Worker().holds(notes.sending()))`) are now destroyed
  as when the messages hold the capabilities themselves: with the last capability outside them, for one channel
  and for several. Such a Future is one that does not run and that nobody else holds: only the reader of the message
  can await it. A Future that already runs can read the channel, which stays open. Before, these messages were
  never destroyed (#1363).
- In the REPL, a task that a cell's end gave up (a task a plain `destroy` started while that end awaited an `async
  destroy`) no longer runs on in a later cell, after the cell's values were destroyed, and a later cell no longer
  waits for its timer before it reports that it cannot complete. A task a cell spawns otherwise still runs on in the
  next cell, as before (#1395).
- A constant range whose endpoints are at the edges of `int` (`const W = [-9223372036854775807 - 1 ..=
  9223372036854775807]`) is reported as a range of more than 1048576 elements; before, the compiler crashed (also on
  0.7.4). Under a memory budget, `runtime/format::sprintf_values` measures a pattern's widths and precisions before it
  builds the text (`%500000000d` reached 1.5 GB under `--max-memory 64M`), `characters()` measures its array before it
  builds it, and `repeat`, `characters()` and a byte array a builder finishes are written in place, with no host copy
  of the whole result; a large precision pads its zeros at once (1.6 million digits took 23 s) (#1234).
- An unfinished Future returned by an action whose fresh receiver holds a value of that action (`let pool =
  Pool("local"); Client(pool).count()`) now keeps the value until its task finishes: the body reads it, and it is
  destroyed, once, when the body is done with it, or with the Future when the caller drops it unawaited. Before, the
  value was destroyed with the action, before the body read it (also on 0.7.4). With the value as an argument
  (`Opener().count(pool)`) it stays with the caller's scope, as before (#1359).
- A group that a running task borrows goes with that task when the block that made the group closes, in every
  declaration order (made before or after the task's own group, or in an inner block), when the task was started
  directly in the block, and when it was spawned: the group lives until the task finishes and is never closed under
  it. Carried to the end of the program, the end awaits its `async destroy` (Bible 20.13); one that waits for a task
  the end has cancelled first cannot complete and is reported (exit 1), as #1367 describes. Before, the group closed
  with the block while the task still ran, and the task read it afterwards (#1356, #1360, also on 0.7.4).
- A Future given to a running child goes with the child when the child's group closes under it, to the program's
  end or to another group of the child, so it runs once and its result's `destroy` runs, after the child and before
  what the result borrows, an `async destroy` included (#1367).
  Before, the Future closed with the block: it could still run after its close, and its result's `destroy` never ran
  or read a value already destroyed (part of #1356).
- A bound channel end that a child outliving its block borrows (`let rx = ch.receiving(); group.start(read(rx))`, or
  `spawn`) is no longer destroyed before the child takes it. The block's close now hands its Futures over before it
  closes its channel capabilities, so the child takes the end with it, as it takes a fresh one, and an unread message
  is destroyed after the child has read it (a group child) or at the program's end (a spawned task), an `async
  destroy` of a part included (#1367). A message that a group child leaves unread is destroyed when that child's group
  closes, later than on 0.7.4, where it went with the block (or with the action that started the child). Before, the
  end closed with the block and the message was destroyed under the child, which then read it (#1362).

### Security

- `serde_json` 1.0.157 in both lockfiles (`okkama-rs`, `okkama-rs/fuzz`), the first release patched for
  RUSTSEC-2026-0649 and RUSTSEC-2026-0650; with it `serde` 1.0.230, and the yanked `ecdsa` 0.17.0,
  `elliptic-curve` 0.14.1 and `p521` 0.14.0 move to 0.17.1, 0.14.3 and 0.14.1. No advisory is suppressed; the
  third-party notices follow (#1408).

### Known limitations

- Unread messages of a ring of more than 256 channels that hold each other's capabilities are never destroyed
  (#1347).

## [0.7.4] — 2026-12-05

Okkama 0.7.4 continues the 0.7.x development series (the first stable release is planned for 0.8.0, #1224).

**Rust extension SDK.** It now stands on its own (#1238). `okkama-ext`, `okkama-ext-macros` and `okkama-ext-abi`
(C ABI 1, unchanged) build outside this repository as packaged crates that a project names as `okkama-ext = "0.1.0"`.
They are licensed MIT OR Apache-2.0; the rest of Okkama stays GPL-3.0-only. They have been checked on macOS arm64 and
Linux x86_64 with this release's binaries, and the external packages were built on them. New in the SDK:
- blocking functions see cancellation as a flag, a callback, a descriptor or a future (#1257, #1289);
- a taken value goes back when the host discards it (#1290);
- a state declares the native memory it owns (#1301);
- any function name can be exported (#1256).

**Runtime.** Sparrow's interpreter, JIT entries and heap reach their memory through raw blocks and loans, not
re-derived references (#1328–#1333). A live extension state stays counted (#1324), and a large `@byte` is written once
(#1326).

**Language and std.** `Within` and `Before` return what the origin actually ended with, a value or its own failure, and
end with `TimedOut` only when the deadline stopped it (#1335).

**Tooling.** `okkama lint` reports what `okkama check` reports and no longer calls a builtin's import unused
(#1336–#1338).

**Packaging.** Every package installs the licence text and the third-party notices (#1340, #1341). An official CLI
image, `ghcr.io/okkama-lang/okkama:0.7.3`, repackages the published archive (#1237).

### Added

- **An official CLI image (#1237).** `ghcr.io/okkama-lang/okkama:0.7.3` runs Okkama without installing it:
  `docker run --rm -v "$PWD:/work" ghcr.io/okkama-lang/okkama:0.7.3 run hello.ok`. It is the published v0.7.3 Linux
  x86_64 archive, checked against its SHA-256, on `debian:trixie-slim` pinned by digest, as a non-root user
  (uid 10001), linux/amd64 only and with no `latest` tag (tools/docker/runtime/README.md). The `Image` workflow builds
  and smokes it on every change and publishes a version only from a manual run on main, never over an existing tag.
- **Rust SDK: a state can declare the native memory it owns (#1301).** `#[state(bytes = method)]` (with or without
  `shared`) names a `fn(&self) -> usize`; the SDK adds its value to the payload box's size in `state_new`, so a
  `#[state(shared, bytes = held)] struct Image(Picture)` holding 200 MB of pixels is no longer reported as a few dozen
  bytes. Another signature is a compile error. The value is read once, at creation (ABI 1 cannot report growth,
  #1321), on the VM thread, and capped at `u32::MAX`, the host's limit; if it panics, a `Taken` state goes back to
  its source (#1290). Additive inside ABI 1: such an extension loads on 0.7.3, whose
  host counts the bytes only until the next collection (#1324).
- **Rust SDK: blocking functions can see cancellation (#1257).** A `#[native(blocking)]` function may take
  `cancel: &Cancel` as its last parameter; `cancel.requested()` reads the host's `okk_cancel` flag, which turns true
  when the task is cancelled (a `Within`/`Before` limit too), the run times out or is interrupted, or the runtime
  tears down. The parameter is not part of the Okkama signature, and ABI 1 already passed the flag, so released
  hosts work unchanged: with Okkama 0.7.2, a 100 ms `Within` over a 3 s cooperative call returns after ~150 ms instead
  of ~3 s. Functions without the parameter behave as before. docs/extensions.md states the contract: cancellation is
  a request, the outcome is unknown, the host discards the result.
- **Rust SDK: cancellation as a callback, a descriptor or a future (#1289).** `cancel.on_cancel(f)` (a guard),
  `cancel.fd()` (unix, readable on the request, for `poll(2)`) and `cancel.wait()` (a future for any executor) are
  served by one watcher thread per extension that polls registered calls every 2 ms and sleeps while there are none,
  instead of a helper thread per call. Registrations end before the function returns. Latency ≤ one tick (median
  1.2 ms); a registration costs ~0.2 µs. With Okkama 0.7.2, `Within(100 ms)` around a read that never returns
  settles after 102–105 ms, also for 32 concurrent calls (one watcher thread). No new dependency, ABI 1 unchanged.
- **Rust SDK: a value taken from a source goes back when the host discards it (#1290).** A function that pulls (a
  consumer poll, a queue pop, a stream read) returns `Taken::new(value, give_back)` (or `Result<Taken<T>, Failure>`);
  the SDK calls `give_back(value)` exactly when the value did not reach the program: the host discarded the result
  after a cancellation (also one after the function returned) or refused an allocation while writing it. The shim now
  keeps the value in the job until the host has accepted it. With Okkama 0.7.2, 400 pulls under a 1 ms `Within`
  lose 19–31 items without it and none before publication with it (10 runs, 251 give-backs). The Okkama signature is
  `T`'s; ABI 1, released hosts and the shims of functions without `Taken` are unchanged (macro expansion
  byte-identical). Values lost by the runtime after publication are #1302.

### Fixed

- **Third-party notices ship with the binaries, also in the symbols archives (#1341).** okkama, sparrow and blade
  statically link 182 Rust crates (MIT, Apache-2.0, BSD, ISC, Zlib and others; C from AWS-LC, ring/BoringSSL,
  zstd, mimalloc and SQLite) and the Rust standard library, and embed the Public Suffix List (MPL-2.0), tzdb and
  Unicode data; none of their notices were shipped, and the `-symbols.tar.gz` archives with the unstripped binaries
  carried no licence at all. tools/third-party/notices.py generates THIRD-PARTY-NOTICES from `cargo tree` of the
  three release targets and tools/third-party/inventory.json: every linked crate with its licence and every distinct
  licence text once, unchanged, (also AWS-LC's s2n-bignum and jitterentropy licences, which aws-lc-sys refers to but does not ship, fetched from the
  upstream commit), plus the embedded data with provenance (the PSL's Source Code Form included) and the
  open questions. It is installed with the Rust standard library's COPYRIGHT-library.html (RUST-STD-COPYRIGHT.html)
  through tools/package-licenses.txt in every format, and beside the binaries in the symbols archive;
  tools/check-installed-license.sh gains `symbols`. `notices.py --check` (packages.yml, audit.yml) fails when a
  linked crate has a licence outside the allowed list or no licence text, or when the committed file is stale.

- **Every package installs the licence text (#1340).** The macOS `.pkg` carried no licence at all, and
  `install.sh --prefix` from the tar.gz left LICENSE in the unpacked archive; the `.rpm` marked it `%doc`, so
  `dnf` in container images (`tsflags=nodocs`) dropped it. The texts listed in tools/package-licenses.txt (the
  GPL-3.0-only LICENSE and the Unicode License V3 of the CLDR, Unicode and IDNA data the runtime embeds, as they are
  in the repository) now go to `<prefix>/share/doc/okkama/` from the tar.gz (also inside the archive) and its
  install.sh (uninstall.sh removes them), to `/usr/local/share/doc/okkama/` from the `.pkg`, into
  `/usr/share/doc/okkama/copyright` from the `.deb` (the texts concatenated: minimised Ubuntu images keep only that
  file) and to `/usr/share/licenses/okkama/` as `%license` from the `.rpm`. tools/check-installed-license.sh checks
  each format byte for byte; packages.yml runs it on every platform's packages and after `dpkg -i` and
  `rpm -i --excludedocs` in each install-test image, and fails on a missing or different text.

- **`okkama lint`: an import a builtin needs is not unused (#1336).** `import "compare" take Comparing;` for
  `ordering()` was reported as unused, though the program does not compile without it (examples/bible/08-collections,
  08-words, std/config/ini.ok). The checker records the standard declarations a file's builtin forms rest on: a
  standard type in a builtin's signature (`order` gives `Order`, `cursor` a `Cursor`), `ordering` through `Comparing`,
  operators through their roles and `Order`, `for` through `Iterating` or `Batching`, `<-` through `Writing` and
  `ByteSource`. Such a name is used when its import is what loads the module; with the module loaded anyway (another
  name of the import is used, another import reaches it) it is still reported. Over std and examples, removing every
  import lint reports leaves each of the 57 files compiling (before: 3 did not).
- **`okkama lint` reports what `okkama check` reports (#1337).** lint stopped after the analysis, so it missed the
  errors and warnings of later stages: the generic specialization limit of lowering (a documented
  17-grow-rejected passed lint with exit 0) and the literal Regex patterns outside Dialect 1 (#1221). Each of lint's
  passes (test mode and production, as check's profiles) now runs those stages on its own analysis when it has no
  error, as check does, so nothing is analysed twice: lint over std takes 27.1 s instead of 24.5 s. An error or a
  warning fails the run as lint's own do. The 69 compile-time rejected Bible examples get check's diagnostic,
  without duplicates; std/regex/pattern.ok and examples/bible/06-patterns.ok show the Regex warning check shows.
  The editor keeps the inspection without them.
- **`okkama lint --help` names doc-note (#1338).** The help, the Book's §28.3 tables (EN, RU), the VS Code README and
  okkama-rs/README.md now list every lint rule (doc-note; unresolved-doc-link in the Book; the README had the old name
  unused-private) and say that lint prints check's findings too.
- **Sparrow: debug builds check the runtime's loans (#1333, step 3 of #1330).** For developers, no visible behaviour:
  in a debug build a helper that derives the runtime from the context takes the loan out of it until it returns,
  so code it reaches with the context alone may derive the runtime only under a loan of its own; a missing loan,
  nested or not, on the JIT or the interpreter, stops with "internal error (#1333 loan check)" instead of going
  unnoticed. Release builds are unchanged byte for byte.
- **Sparrow: the JIT's entries lend the runtime too (#1332, step 2 of #1330).** Every entry from Rust into compiled
  code now runs under the entering frame's loan, as the interpreter's entries do since #1331. `Runtime::invoke` (a
  closure called by its helper, a destroy, a function an intrinsic calls) lends and puts back around the call. An
  async body (`resume`, both engines) runs under an open loan that `run_body` puts back on its way out, after
  `running.pop`: a store between the body's return and that pop cost 2–3 ns per resumption on the Linux release
  build, the same store after it costs nothing. The loan exposes the reference's provenance, which machine code uses
  when it writes runtime fields at fixed addresses. In a debug build a context starts with no runtime on both
  engines again. No measurable cost on the micro and ladder A/B.
- **Sparrow interpreter: entries from Rust without a re-derived `&mut` (#1331, step 1 of #1330).** The runtime put a
  pointer to itself in the context and went on using its own `&mut` (the root), kept that `&mut` protected over
  each entry while the code under it reached the runtime only through the context (the seam), and kept the
  interpreter behind a `Box` that every entry reborrowed. Under Rust's aliasing models each of these is undefined
  behaviour on the very first entry; Miri stopped every interpreter test that runs a program. Now the interpreter
  has a raw owner, the interpreter's entries and the four places where Rust calls a helper directly lend the
  entering frame's own reference to the context (`Runtime::lend_to_ctx`), and with the interpreter in a debug build
  the context starts with no runtime at all, so a missing loan on the outer level fails at once (nested ones are
  Miri's). The nine interpreter tests that run programs, and three tests that reach the direct helper calls
  (future inputs, all futures, a scope inside a scope's body), pass under Miri (Stacked and Tree Borrows) in a build
  without the JIT, in a new CI job. The JIT's hot entry is unchanged (#1332).
- **Sparrow interpreter: the register stack's chunks are raw blocks (#1329).** Its chunks were `Box<[Word]>`, and
  each new frame's pointer was taken through a `&mut` to the whole chunk, which under Rust's aliasing models
  invalidated the register pointers of the frames below it; the interpreter writes them again when the runtime
  re-enters it above them. Miri (Stacked and Tree Borrows) reported undefined behaviour in a test of exactly that.
  A chunk is now one of the heap's raw blocks (#1328), addressed only by its exposed address; stack limits, the
  overflow refusal and frames are unchanged. The CI Miri job runs the register stack's tests under both models.
- **Sparrow heap: pages and large objects are raw blocks (#1328).** The heap kept them as `Box<[u64]>` and addressed
  their cells by integer words taken from the box before it moved into its page or into the list of large objects;
  under Rust's aliasing models a moved or reborrowed box invalidates those addresses, and Miri reported undefined
  behaviour in 46 (Stacked Borrows) and 44 (Tree Borrows) of the 57 heap tests. No miscompilation was seen, but the compiler was
  free to make one. A `Block` is a raw allocation with `Layout::array::<u64>`, addressed only by its exposed address
  and freed by its drop; #1326's uninitialised and zeroed `@byte` paths are kept, and accounting and layouts are
  unchanged. The heap tests now pass under Miri with both models, and a new CI Miri job runs `heap::` under each
  (the 14 that take minutes there and the one that builds a JIT are skipped under Miri).
- **Sparrow: a large `@byte` is written once (#1326).** `bytes_new` zero-filled a large array before copying the
  extension's bytes over all of it, and `bytes_reserve` built a temporary zeroed vector and copied it in (twice the
  memory at its peak, two passes). Now every large `@byte` the runtime builds from a slice (an extension's result,
  but also file reads, `+`, codecs, the worker wire) is allocated uninitialised and the copy fills it (the padding
  after the last byte is zeroed), and a reserved array is zeroed in place; the collector sees an array only once it
  is whole. Measured at the heap level on an M2 Max, release, median of 5: `bytes_new` 64 MiB 1.80–1.88 →
  1.30–1.31 ms (16 MiB 0.50–0.56 → 0.30–0.32), `bytes_reserve` 64 MiB 2.41–2.45 → 0.54 ms (16 MiB 0.80–0.84 → 0.13).
  ABI 1 is unchanged. docs/extensions.md now states what remains (#1300): ABI 1 copies `@byte` arguments and
  results of async exports on the VM thread (per platform, as measured, since #1334), with the alternatives for
  large data.
- **Sparrow: a live extension state's size stays counted (#1324).** The `bytes` an extension declares in
  `state_new` were charged once, as pressure, and dropped out at the first collection: a live state declaring 64 MiB
  left the runtime's held memory (`MemoryScope::Runtime`, the embedders' and the playground's memory budget) and the
  collection threshold, so 100 dead 8 MiB states next to it took 101 collections instead of 13. Now a state's bytes
  are pressure while fresh, then part of the held memory and the threshold until its payload drops (explicit release
  or collection); a state released before the next collection no longer brings it closer. The CLIs' `--max-memory`
  (the process allocator's reading) is unchanged. The allocation path is unchanged; ABI 1 too. Under a runtime's
  own memory budget (embedders, the playground) a program that passed on 0.7.3 can now stop earlier: its live
  states, and the ones it left to the collector until a collection finds them, count there; Fable's probe, four
  unreleased states of 48 MiB under 64 MiB, stops at the second.
- **Rust SDK: any function name can be exported (#1256).** A `#[native]` function named `execute`, `guard` or `job`
  no longer clashes with the SDK's hidden helpers: the generated shims name every SDK item by its full path and
  their own locals `__okk_*`, so the user's functions, types (`Job`, `Call`, `Work`), imports (`std::io::Read`), a
  `Result` alias or lowercase constants cannot break them; a raw name such as `r#box` is accepted by `extension!`.
  Exported symbols, signatures and ABI 1 are unchanged.

### Changed

- **The Rust extension SDK is MIT OR Apache-2.0 (#1238, owner's decision).** `okkama-ext`, `okkama-ext-macros` and
  `okkama-ext-abi` state `license = "MIT OR Apache-2.0"`, each package holds `LICENSE-MIT` and `LICENSE-APACHE`
  (copies of tools/sdk/licenses, the official texts) instead of the repository's GPL `LICENSE`, and their sources and
  `okkama_ext.h` carry the SPDX identifier. The rest of Okkama (compiler, runtime, standard library) stays
  GPL-3.0-only. `sdk_crates_carry_their_license` and tools/sdk/check.py check the field and both texts byte for byte
  in the tree and in every packaged `.crate`. The crates stay unpublished (`publish = false`). An additional
  permission under GPL v3 section 7 for extensions using only the C ABI is a draft under review, not in effect.
- **`Within` and `Before` return what the origin actually ended with (#1335, owner's decision).** The limit asks the
  origin to stop and the wrapper waits for its outcome, as before; now `TimedOut` is thrown only when that cancellation
  stopped the origin. An origin that finishes anyway, because its last `await` had already finished when the limit
  passed, returns its value, or throws its own failure as the primary one; so does an origin that catches the
  `Cancelled` and returns a fallback or throws (both gave `TimedOut` before). A cancellation somebody else requested of
  the origin before the wrapper did stays `Cancelled`, and so does a cancellation of the wrapper itself, now without its
  own `TimedOut` attached as a "Secondary cleanup failure" (a run that ended while a timed-out wrapper waited for its
  origin's cleanup failed with exit 1). The limit is a request, not a hard bound: a value can arrive after it. The
  boundary still depends on the depth of the origin's code, one frame further than before: an origin of one Okkama frame
  over its wait (a wrapper around a native pull, #1283) used to lose a value it made whenever its wait and a shorter
  limit fell due in the same scheduler turn (989 of 1000 timeouts in the repro) and now keeps it; an origin two frames
  or more above the wait is still stopped at its own `await` (a plain `await` is unchanged, Bible 20.5) and gives
  `TimedOut`, the value staying in the inner future. Put only the waiting call under `Within`, or keep the inner future
  and `await` it after `TimedOut`. A repeated `outcome()` races the origin anew, with its own limit (after a `TimedOut`
  it throws the origin's `Cancelled`); the comment that said it returns the same future was wrong. Two pending
  `outcome()` calls of one wrapper, like two wrappers over one origin, are each other's "somebody else": when the limit
  passes, the first throws `TimedOut` and the second `Cancelled` (0.7.3: `TimedOut` twice); keep the Future that
  `outcome()` returned to share one outcome. One case still gives `TimedOut` without the deadline stopping the origin:
  it ends `Cancelled` because a future it awaited was cancelled by somebody else. Devtrace `OKKAMA_DEV=async` shows each
  timer batch and each timeout's decision.
- **Rust extension SDK on its own (#1238).** The extension ABI 1 (the `okk_*` types and constants, and
  `okkama_ext.h`) moved unchanged into a new crate `okkama-ext-abi` with no dependencies; the runtime re-exports it,
  so Sparrow and the SDK share one definition. `okkama-ext` now depends on it instead of `okkama-runtime-abi`, whose
  std native table stays internal, so the SDK (`okkama-ext`, `okkama-ext-macros`, `okkama-ext-abi`) contains no
  compiler, Sparrow or other workspace crate and needs no vendored patch. The SDK has its own version, 0.1.0, apart
  from Okkama's and from the wire ABI's number; existing extensions build unchanged unless they named ABI 1's C
  names through `okkama_ext` (`okkama_ext::okk_slot`, `OKK_OK`, …), which it no longer re-exports: take them from
  `okkama-ext-abi`. ABI 1 is frozen: the ABI crate checks every layout at compile time on each target, and tests
  compile the C header against the Rust definitions and compare its declarations with ABI 1 as released (identical
  from 0.6.8 to 0.7.3). The header now states that `cancelled()` may be called from any thread until `execute`
  returns. Each crate has a README, its MSRV (1.97) and edition written out and, for `okkama-ext` and the ABI crate,
  `[package.metadata.okkama] ext-abi = 1`; `extension!` documents the descriptor it adds, so a crate with
  `missing_docs` gets no warning. `tools/sdk/check.py` (also a Wave job, on Rust 1.97.0 and stable) packages the
  three crates from a commit, serves them from a local registry that replaces crates.io in an empty `CARGO_HOME`,
  runs the unpacked packages' tests and builds consumers that name `okkama-ext = "0.1.0"` only; with a released
  host it also runs a conformance extension (including `Cancel`, the cancellation watcher and `Taken`) and the
  guide's Blade walkthrough, and with `--minimal-versions` resolves each package to its minimal direct versions on
  nightly: `okkama-ext-macros` now asks for the quote 1.0.35 and proc-macro2 1.0.91 that syn 2.0.119 needs, where it
  asked for any 1.x (#1325). Checked with the released Okkama
  0.7.3 on macOS arm64; docs/extensions.md walks from an empty project to a Blade package and keeps the table of
  tested combinations. Nothing is published to crates.io yet.

### Documentation

- **`@byte` copy costs per platform (#1334).** docs/extensions.md gave about 0.025–0.09 ms per MiB (an M2 Max) for
  the copies an async export's `@byte` makes on the VM thread; okkama-image measured about 7 times that on GitHub's
  Linux runner. It now gives the figures per platform and condition, measured with the new `tools/sdk/copy-cost`
  (an extension that only copies, timed by the host's own callback timing, so decoding and other work stay out):
  the local M2 Max (0.022 ms/MiB, up to 0.09 on fresh pages), GitHub's macOS runner (0.05–0.5 ms/MiB) and GitHub's
  Linux x86_64 runner with glibc (an argument of 32 MiB or more 0.42–1.05 ms/MiB on every call, because glibc maps
  such a block anew each time; smaller ones 0.4–0.6 ms/MiB the first time and 0.07–0.1 later; a result 0.08–0.29
  ms/MiB). On that Linux runner 1 ms is reached from about 2–4 MiB on the first call, not from 12 MiB. The tool
  repeats the measurement on any machine with a development build.
- **Repeated `results()`, `winner()` and `outcome()` calls (#1339).** async/collect said that repeated calls
  return the same future. They do not: each call is a new Future over the same inputs, which are never restarted,
  and an input that has already settled answers at once, earlier inputs first. A second `Raced.winner()` can
  therefore throw `Cancelled` (the loser the first race cancelled comes first), and so can a second
  `AllFutures.results()` after a failure. The module comment and the Bible (20.7, EN/RU) now say so and show how to
  share one outcome: keep the Future the call returned and await it wherever it is needed. Two tests in
  std/async/collect.ok fix the repeated calls and the kept Future for `Raced` and `AllFutures`. Behaviour is
  unchanged.

## [0.7.3] — 2026-12-04

Okkama 0.7.3 continues the 0.7.x development series with tooling and runtime fixes; the first stable release is planned
for 0.8.0 (#1224). Many of the fixes were found while external packages (Prometheus, #1262, and the native ones) were
written on 0.7.2 or while this release was prepared. Tooling: `okkama check` catches an invalid literal Regex pattern
before the program runs and `okkama lint` notes an action that only hands out a field, both advisory; `okkama run -t`
refuses an argument after its files (exit 2). Language: a type parameter used only as a result is inferred as `void`, so
a deadline fits a void action; an index or a key fallback may `throw`; a default value may name its object's type
parameters. Runtime: a cancellation no longer loses a value that has settled or a message that was committed (#1302,
#1304); a value a running child can still read is no longer destroyed under it (#1313); what the end of the program
keeps is destroyed, exactly once, also when a task's failure ends it, and no failure is lost there: neither `main`'s
own, nor one that reached no one (#1315, #1317, #1318, #1320); a constructor that hands out `self` keeps its group and
resources and never destroys an unfinished object (#1303, #1307, #1308). Std: a `Surrounding` learns which route
matched, a request log line carries the status the server answers, HTTP clients and servers no longer keep request
bodies, finished connections, HTTP/2 streams or a client's connections until the program ends (#1271, #1291, #1309), a
client of both HTTP versions no longer hangs on a second request (#1310), and HTTP/2 bodies no longer shrink to tiny
frames (#1293). The Bible now says that a race destroys no outcome (#1306).

Programs that relied on the old behaviour should read the entries of #1270, #1280, #1295, #1304, #1313 (some values are
destroyed later: while a child can still read them), #1315 and #1318 (when a task's failure ends the run, the `destroy`s
of what the end of the program keeps now run, and their failures and `main`'s own follow the task's failure as
secondaries), and #1320 (a spawned task's failure that reached no one now fails the run: every waiter was cancelled
first, or a failed completion taken from `FutureCompletions` was never awaited; and a failure that reached someone is
not reported again for another task that rethrew the same failure).

### Added

- **`okkama check` validates literal Regex patterns (#1221).** A string literal passed straight to the standard
  `Regex(expression)` (positional or named) that is not Regex Dialect 1, or passes one of its four limits, is a
  warning at the scalar the runtime's offset names (the closing quote when the offset is the end, the whole literal
  for a limit), with `prepare()`'s words, for example
  `app.ok:6:15: warning: Regex throws InvalidRegex at offset 3: invalid regex expression`. The check still passes
  (exit 0): construction stays lazy and the throw catchable, and build and run are unchanged. A dynamic pattern, a
  constant, a concatenation, the flags overload and any other object named `Regex` are not checked; `okkama lint`,
  the editor and the playground's IDE calls do not repeat it (the playground's check does). The validator is the
  runtime's own: the pattern-length limit, the parser and the NFA compiler with its state limit moved unchanged from
  Sparrow's provider into `okkama_runtime_core::regex_dialect`, which Sparrow and the compiler share (a recorded
  differential test pins status, offset, kind, limit and the compiled program over every pattern of the regex tests).
- **`okkama lint` reports accessors (#1195).** The new finding `accessor` marks a public action of a public object,
  without parameters, whose body is only one of the object's fields (`cents() is int { cents; }`, also `self.cents`
  and `return cents;`), on the action's name, pointing to the style guide's 1.2 (tell, don't ask). Not reported:
  hidden and async actions, successors, constructors, caps, `main`, tests, a role's fake, an action that answers a
  role the object does (the role asks the question), and `string() is string`, the text conversion the language
  calls. It is the first finding of the new severity `note` (owner's ruling): `okkama lint` prints
  `file:line:column: note[accessor]: …`, the editor shows it as Information, and a note never makes lint's exit
  status 1, so a deliberate accessor (style guide 11.4) can stay; errors and warnings keep exit status 1.
- **A `Surrounding` learns the matched route's template (#1268).** `WebRequest.route()` answers the new
  `web/request.WebRoute`: `template(pattern)`, the full pattern of the route that matched with every `Scope` and
  `Resource` prefix (`"/api/notes/:id"` for `/api/notes/7`, the text a named route links from), or `fallback` for a
  request no route matched (the table's `Fallback` or its 404) and for a `WebRequest` built without a table. One
  `Around` at the top of a table can now label metrics, logs and traces by route, with a bounded number of series,
  instead of repeating each path in a per-resource `Around`; the request's path never appears in it. A HEAD answered by
  a GET route gives the GET route's template, `Any`, `Files` (`"/assets/*file"`) and `WebSocket` routes give theirs,
  and a table with named routes keeps it. The template is fixed when the table is built; `http/routing` is unchanged.
  Requests the table answers before any chain (405, a malformed path, the redirect to a declared final slash) still
  pass no `Surrounding`, and a table served under another http table reports its own template, without the outer
  prefix. `WebRequest(…)` takes an optional `route:` (default `WebRoute.fallback`); `AccessLog` and the
  `WebApplication` logger write what they wrote before.
- **A deadline on a void action: a type parameter used only as a result is inferred as `void` (#1295).**
  `Within(origin: txn.commit(), limit: …, clock: …).outcome()` over an `async commit() is void` was
  `Cannot infer generic parameter "T" for object "Within"`; it is now a `Within<void>`, its `outcome()` is a void
  action, the action's own failure arrives as itself, and the limit cancels it, runs its cleanup and throws
  `TimedOut`; `Before` likewise. The rule (owner's approval of the reviewer's option (a), Bible 17.3): a parameter
  that its object uses only as the argument of `Future<…>`, as an action's or action type's result, or as such a
  parameter of another generic object is inferred as `void` from a void future or a void action; any other use (a
  field, a parameter, a local, an element, a key, `Maybe<T>`, a bound, any expression of type `T` in a body,
  `let x = await origin;` included, or passing it to an object that uses it so) refuses `void` at the construction,
  naming the parameter and the use (`Generic parameter "T" for object "Kept" cannot be void: field "latest" has type
  Maybe<T>, and void stands only for a result`). `void` stays a result marker: `Within<void>` cannot be written, a
  variant's parameter is never `void`, and a void future and an `int` one at once is the usual conflict. User
  generics that pass a `Future<T>` on, std's `Raced`, `FirstSuccessful` and `FutureCompletions` over void futures,
  and `FutureScope` with a body that returns nothing gain the same (`AllFutures`, whose `results()` holds values,
  refuses void).
  `FutureGroup` and `FutureScope` children stay one value type: `start` with a void future now says so. Compiler only
  (analysis and the specialization's result in lowering); no syntax or runtime change.

### Fixed

- **A spawned task's failure is reported unless it reached someone (#1320)**: it counted as received when a waiter
  started waiting, so a task whose waiters were all cancelled first failed silently (exit 0), and so did a cancelled
  task whose cleanup failed; now the run exits 1 with it.
- **When a task's failure ends the run, `main`'s own failure is no longer lost (#1318)**: it follows the task's, with
  its cleanup failures, as a secondary (Bible 20.13); the exit status and the first line are unchanged.
- **A failing `destroy` of the result of a task that std's internal discarding group lets go is reported once,
  independently of the collector (#1317)**: exit 1 with it, a secondary of the run's own failure, or its awaiter's.
- **`SPARROW_TRACE_DESTROY` marks a refused async destroy as `destroy refused:` instead of a destroy (#1319).**
- **A value lent to a spawned child is destroyed when the program ends with a failure (#1315).** When a spawned
  child's unobserved failure ended the run, the values the end of the program keeps (Bible 20.9: what a child still
  running borrows) were never destroyed: their `destroy` did not run, against chapter 11's exactly once. They are now
  destroyed after `main` ends on that path too. The exit status and the report stay the child's failure; a `destroy`
  that fails there is printed after it as a `Secondary cleanup failure`. The same holds when `async main` itself
  fails: such a failing `destroy` used to replace `main`'s failure in the report, and is now its secondary.
- **A child keeps what its fresh receiver borrows (#1313).** Bible 20.9 says a value a running child can still read
  is not destroyed when its owner ends. A child whose receiver or argument was made in the start expression,
  `group.start(Reader(lamp).later(gate))` or `spawn Reader(lamp).later(gate)`, reached `lamp` only through that
  receiver, so `lamp` was destroyed with the starter's scope and the child then read a destroyed value (the same on
  0.6.9). A Future of the starter held by such a receiver, not yet run or already finished, was destroyed the same way
  before the child awaited it, and so was what a finished Future's result reached only through its own receiver
  (`spawn Caster(lamp).wrapped()` handed to a child). All of them now stay as when the child is given them directly:
  until the group closes, or the program ends for a spawned task. The receiver still ends with the child; a child that
  has finished keeps nothing.
- **A constructor that fails after `self` escaped no longer destroys the unfinished object (#1307).** The Bible
  (12, `12-partial`) says the object never existed, so its own `destroy` does not run; its fields close. Once `self`
  had escaped, a region owned the object and its destroy ran anyway, on a half-built object: a destroy reading a field
  the constructor never bound trapped, or quietly added a secondary failure. The lowered `destroy` of an object whose
  constructor hands out `self` now returns at once while its construction is unfinished, the twin of the check that
  refuses its actions; other objects' destroys are unchanged.
- **A failed constructor of an object with an async destroy reports its own failure alone (#1308).** A constructor
  unwinds synchronously, where an async destroy is refused before its body runs, so the #1307 check never ran and the
  failure carried a secondary "an object with an async destroy was released in a synchronous scope" for an object
  that never existed. Sparrow now gives an object whose construction never completed no destroy at all, sync or
  async; a completed object with an async destroy released by a synchronous scope is still refused.
- **A constructor that makes a Future from `self` keeps its own group and resources (#1303).** Once a constructor
  uses `self` as a value, the object is built there (#279), but it was left without an owner until the constructor
  returned, while the field values it holds already belonged to the constructor. The first walk that took free values
  took it: a new Future's inputs (`continuing = Helper(self).run();`), a spawned task, a callee storing it. The
  constructor's exit then could not reach the fields through the object and closed them: the object's `FutureGroup`
  was dead, so every later `start` was an orphan of #817 and its running child went to the root until the program
  ended; a resource the object holds was destroyed while a child could still read it. The object now belongs to the
  constructor's root from the moment it is built, like its fields; a Future made from it owns only the collaborator
  and borrows the object. The HTTP/2 server's stream (`Http2ServerStream`) has this shape: its child no longer starts
  orphaned, and with #1291 it no longer goes to the root when `headers()` returns either. Found alongside: #1307 (a
  constructor that fails after `self` escaped runs the unfinished object's `destroy`; long-standing).
- **A settled await keeps its value under `Within`, `Before` and cancellation (#1302).** Bible 20.5 says a value that
  arrived is not discarded, but two orderings dropped one. Under `Within`/`Before`, when the timer's notification was
  queued just before the origin's, the outcome was `TimedOut` although the origin had already settled; now an origin
  that has settled wins, with its value or its failure, whatever it is (until now only a channel selection, #940). And a
  native async call (an extension's job or a builtin request) whose result was ready but not yet published could be
  published after a cancellation was requested, by a `Within` that had given up or of the task awaiting it: the
  extension's `complete` ran and the value was lost. A cancellation requested before publication now withdraws the
  result: the call fails with `Cancelled` without `complete`, and the job's `drop` lets the extension take the value
  back (#1290's give-back). A cancellation after publication still leaves the value to its awaiter. The 400-pull probe
  of #1302 now receives every value with none lost after publication. Found alongside: a committed channel receive
  has the same hole under task cancellation (#1304).
- **HTTP/2 bodies no longer slow to a crawl (#1293).** The receiving side of an HTTP/2 connection announced
  flow-control credit on every read, so a reader taking each DATA frame as it came sent a WINDOW_UPDATE pair per
  frame, and an Okkama sender, which sends whatever credit it has, shrank its frames to the size of those updates: a
  4 MiB PUT between an Okkama client and server over h2c went out in ~8 400 DATA frames of ~500 bytes and took
  ~650 ms. Credit is now announced when what is held reaches what the peer has left of the window (half the window
  when the body is drained), for the connection and for each stream; the peer can always send, and DATA beyond the
  announced windows is still a FLOW_CONTROL_ERROR. The same PUT now takes ~40 ms in frames of ~11 KiB on average
  (32 × 4 MiB: 25.0 → 2.2 s; 4 concurrent 4 MiB PUTs on one connection: ~2.3 s → ~0.17 s; a 4 MiB GET: ~830 →
  ~50–95 ms; Linux, loopback, two processes). HTTP/1.1 stays faster (~3 ms per 4 MiB): the rest is the HTTP/2
  stack's per-frame cost (#1305).
- **A client of both HTTP/1.1 and HTTP/2 no longer hangs on a second request (#1310).** With
  `protocols: OrderedSet([HttpVersion.http_1_1, HttpVersion.http_2])` (and through a proxy, whatever the protocols),
  a request sent while an earlier response's body was still unread waited, with no timeout, for that HTTP/1.1
  connection, which the body kept until it was read or dropped: over cleartext, or over TLS when ALPN chose
  HTTP/1.1. The pool now opens another connection, as the HTTP/1.1 client does, and waits for a connection in use
  only when `connections` are all taken; an HTTP/2 connection is still shared. Not a regression: 0.7.2 hangs alike.
- **A deadline that keeps a committed receive no longer swallows the cancellation (#1304).** When the task awaiting
  a `Within` or `Before` was cancelled after the origin's receive had committed, the wrapper kept the value but the
  task's cancellation counted as delivered, so the task ran on past its next `await` to the end (a selection since
  #940, a plain receive with #1304). The wrapper now declines the cancellation and re-arms it: the `await` of the
  wrapper takes the value and the task's next `await` raises `Cancelled` (Bible 20.5). The same holds when the
  awaited future is a receive that was started in a group and then awaited, as std starts its reads (it was lost,
  the awaiting task raised `Cancelled`); a spawned child with code of its own keeps the structured rule. Bible 20.7
  now says that a losing origin of `Raced` or `FirstSuccessful` keeps its outcome in its own future and the race
  does not return it: a losing receive that had already taken a message holds it, so keep the losing receives and
  `await` them; `SelectedReceiving` takes exactly one message and leaves the others in their channels (#1306).
- **A committed channel hand-off is finished at its commit (#1304).** A sender that hands a message to a parked
  receive commits it: the message leaves the channel and the send completes. If the receiving task was cancelled
  before the receive's driver published, its `await` raised `Cancelled` and the message was lost (a plain receive, a
  selection, a buffered channel alike); a sender cancelled after its message was taken reported `Cancelled` too; and
  under `Within`/`Before` a plain receive committed by the timer's own send lost to `TimedOut` (only a selection was
  kept, #940). A taking wait (a channel receive, a selection, the sender's half of the hand-off) is now finished at
  the commit: a cancellation that comes after it lets the `await` take the value or the send's success and waits for
  the next `await`, and the committed origin of `Within`/`Before` wins over the timer, also when the wrapper is
  cancelled while its timer cleans up, as a selection did (#940). An uncommitted receive is still
  cancelled, and the next value goes to the next waiter. Event, timer, barrier and group waits are unchanged (#663); a
  lock guard or a permit granted to a task cancelled before it ran is dropped and gives its permit back, as before.
  Bible 20.6.
- **A refused certificate chain names the rule it broke (#1299).** X.509 verification follows RFC 5280 strictly below
  the root (as `openssl verify -x509_strict`): a leaf without `authorityKeyIdentifier`, as `openssl x509 -req` makes
  it unless told, fails as `CertificateFailure.invalid_chain`, and nothing said why. The failure's cause (the
  `NativeFailure` a diagnostic shows under "Caused by") now names the rule, for example "invalid_chain: the leaf has
  no authorityKeyIdentifier (strict RFC 5280 profile)", and so does every other strict, CA and path refusal; the
  `CertificateFailure` value is unchanged. `crypto/x509/trust` documents the strict profile and the OpenSSL recipe.
  Whether to accept such leaves is a security-policy question for the owner; verification is unchanged.
- **The HTTP client's body limit and compression documented as they behave (#1297, documentation).**
  `HttpLimits.body_bytes()` said "Bytes in a body read whole", and `okkama man http/client` that a body is read
  whole within the body limit "or piece by piece with reading()", as if `reading()` were unbounded. It is not, as the
  okkama-docs contracts say: the limit bounds every response body, whole or streamed (HTTP/1.1 refuses a longer
  Content-Length at the head and stops a chunked body at the limit), and a compressed answer the client decodes is
  bounded by its decoded bytes (`CompressionLimitExceeded`). The page also never said that a request without an
  `Accept-Encoding` of its own asks for `br, gzip`. Both now say so; behaviour is unchanged. A separate limit for
  streamed bodies, or not offering compression by default, is a proposal for the owner.
- **`okkama man net/failure` shows a pattern that compiles (#1298, documentation).** The module overview, and so
  the SYNOPSIS of `okkama man net/failure`, gave `catch NetworkFailure.detailed(kind, operation, code, message)`:
  four fields in the wrong order, copied from `DbFailure`, so copying it was "Wrong number of variant pattern
  bindings". `NetworkFailure.detailed` has three, `(operation, kind, message)`, as the comment on the enum said.
  The overview now gives a checked `okkama` fence, which `okkama run -t` (and the std gate) compiles, so it cannot
  drift again. A scan of every `Enum.variant(…)` in std comments against its declaration found no other wrong
  synopsis; `smtp_session`'s `SmtpFailure.rejected(hello)` now reads `rejected(SmtpStep.hello, …)`.
- **`okkama fmt` keeps a `case _ { … }` remainder (#1296).** A `match` whose remainder arm was written
  `case _ { … }` (a block body) passed `okkama check`, but `okkama fmt` printed it as `else { … }`, its own
  token check refused the result, and `fmt --check` failed with "formatting would change tokens … Case became
  Else". The parser now records how the remainder was spelled (`case _` or `else`), and the formatter prints it
  that way, as it already did for the compact `case _: value;`. The token check is unchanged.
- **`Expect: 100-continue` documented as it behaves (#1292, documentation).** The module header of
  `http/http1_continue` (and so `okkama man` and the Bible's std index) and the comment on `Http1Session`'s
  constructor with `continue_wait` said the body goes after the wait. It does not, as the session's contract and the
  Book say: with no interim or final response within `continue_wait`, `exchange` throws `TimedOut`, closes the
  connection and never sends the body. The comments now say so; behaviour is unchanged. Sending the body once the
  wait is over (RFC 9110 §10.1.1 allows it) is a proposal for the owner.
- **An index or a key fallback may `throw` (#1267).** `m[k] else throw E.missing(k)` and
  `xs[i] else throw E.position(i)` were a syntax error ("Expect \";\" after let declaration"), though the language
  guide (section 5, Absence) and the Bible (7.5) give the fallback after a `Maybe`, an index or a key the same three
  right sides. The index postfix parsed its `else` with a plain expression; it now shares the general fallback's
  right side (a value, `panic "…"` or `throw value`, also used by a compact match case). The fallback stays lazy:
  the error and its arguments are built only when the element or the key is missing; the expression has the
  element's type, and a value of another type is still an error.
- **`okkama run -t` refuses an argument after its files (#1280).** Test options are read before the file only, and
  a test run has no `main` to receive program arguments, so `okkama run -t app.ok --filter TEXT` used to drop the
  filter and run every test. Anything after the module's files is now a usage error (exit 2) that names the order:
  an option (`--filter`, `--seed`, `--report`, `--workers`, a budget) gets "`--filter` after the file is not read:
  with -t, options go before the file", a missing `.ok` file "is not a file", and any other word "a test run takes no
  program arguments". `okkama run` without `-t` still passes what follows the file to the program. The agents'
  language guide (section 8) wrote the filter after the file; it and the workflow guide now show
  `okkama run -t [--filter TEXT] app.ok`, and `okkama help run` says that options go before FILE.
- **`spawn`'s diagnostic and the guides show how to start an existing object's action (#1288, documentation and
  diagnostic only).** `spawn` takes `Receiver(…).action(…)` or a call of a typed bound action value, so an object
  made earlier and shared (a batch exporter, a pool, a scheduler) is started through a bound action; the error did
  not say so. It now reads "spawn requires a direct object action or a typed bound action value; to spawn an action
  of an existing object, bind it first: `let run is async () is void = batch.run; spawn run();`". The language guide
  (3.10, with a runnable example), the style guide (7.2) and the Bible (20.4, example `20-started`, EN and RU) show
  the bound form. The language is unchanged: `spawn local.action(…)` is still refused.
- **`WebTestClient` answers an endpoint's error as `HttpServer` does (#1269).** An error that leaves the route table
  and is not an `Exception` (an escaped `Exception` too, which the server does not know) used to reach the test as
  the error; it now comes back as the server's response, 500 with `Connection: close` and no body, which both take
  from one internal value (`http/internal/failure_response`). The five errors the HTTP/1 server answers from its
  connection's state still reach the test, as documented in `web/testing`: `Cancelled`, `TimedOut`,
  `HttpServerBodyTimedOut`, `InvalidHttpMessage` and `Http1LimitExceeded`. Arounds see the error pass, as under a
  server, and a `WebApplication` logger logs it at error; the 500 is made after the chain. A test that wants the
  error calls the table's `handling()` directly. The Bible (chapter 24) now says that a `TimedOut` leaving an
  endpoint reaches the client as 503, as the server answers it, not 500.
- **A request log line carries the status the server answers (#1270).** `WebApplication(…, logger:)` and `AccessLog`
  wrote 500 for every error that left the routes, and an `Exception` that escaped them with its own status at info,
  while the server answered 503 for a `TimedOut`, 400/408/413/431 over HTTP/1.1 for a broken or too large request,
  and 500 for the escaped `Exception`. Both now ask the servers' own tables (`http/internal/failure_response`,
  HTTP/1 by phase and HTTP/2, which `HttpServer` uses too), by the request's version: the status token changes, an
  escaped `Exception` is logged at error with itself as cause; format, levels otherwise and the `address` field
  are unchanged. A cancelled handler is still logged as 500 (documented): the server answers 503 when its deadline
  cancelled it and nothing when the client left, which the log cannot tell apart.
- **An HTTP/1.1 client request no longer keeps its body until the program ends (#1271).** Every request an
  `HttpClient` sent over HTTP/1.1 kept about its body's size in memory for the rest of the run (8 MiB × 32 PUTs
  peaked at about 600 MiB), whether the client was kept, made fresh per request or the body streamed in pieces. The
  session's two per-exchange groups, the request's write and the response head's read, were made inside the
  lease's constructor and named only by an `Atomic`, which borrows, so their owner had closed before anything
  started in them: each write, with the head and body bytes it sends, and each head read went to the root and stayed
  there until the program ended (Bible 20.9). The exchange now owns both groups, and they end with it: the same 32
  PUTs peak at about 280 MiB, as 4 do; HTTP/2 is the next entry (#1291). `OKKAMA_DEV=runtime`
  counts the Futures left to the root by function (`future detached to the root: <function>`).
- **An HTTP/2 client request no longer keeps its body until the program ends, nor a server its finished connections
  and streams (#1291).** Over HTTP/2 each request left its stream's task to the root, which keeps it until the program
  ends (Bible 20.9), and the task named the request: 4 MiB × 32 PUTs peaked at about 530 MiB. The stream's task now
  ends with the response that keeps it: the read that delivers the end of the body, the exchange when the answer is a
  head alone, and an exchange that fails or times out before its response wait for a stream that is over, so nothing
  is left behind; the same 32 PUTs peak at about 250 MiB, as 4 do. A response left unread, or a stream that ends after
  its response or never, cannot wait; its task no longer names the request (32 unread responses: 539 → 262 MiB), and
  it is now let go as soon as it finishes, instead of staying until the program ends. So are the HTTP/2 server's
  streams and every server connection, HTTP/1.1 too: one HTTP/2 connection carrying 10^5 requests peaks at 250 MiB
  instead of 2172 MiB, and the server's root entries at shutdown for 8 and 40 requests fall from 25 and 121 to none. A
  failure of that work is still reported when the server or session closes. A client's connections follow in the next
  entry (#1309). The cost is within noise on the micro A/B (geomean −0.2%), except one HTTP/2 session exchange, +1.9%.
  `OKKAMA_DEV=runtime` reports `root reaches bytes at shutdown`, the byte arrays the root's Futures keep alive.
- **An HTTP client's connections end with the client (#1309).** Each `HttpClient`, HTTP/1.1, HTTP/2 or both, left
  its connection's work to the root, which kept it until the program ended (Bible 20.9) with what it reached, among
  it the client's TLS settings (about 160 KB per client). A connection is now let go when it ends: when the pool
  drops it, when the client is closed, or when the client leaves its scope without `close()`; its work stops on the
  scheduler's next turns. Six clients a round, closed or left, over HTTP/1.1 and h2c leave nothing at shutdown
  instead of 2 root entries per HTTP/1.1 client, and a client's own clock and resolver are destroyed with its scope.
  A connection that fails to open still fails the request that waited for it, as before. Behind it, a group of
  std's own lets go of a child it cancelled once the child ends, instead of keeping it to the end of the program; a
  failure there is still reported at the end. `OKKAMA_DEV=runtime` names what the root keeps
  (`root entry at shutdown: <type>`) and identities whose owner never closed (`identity reclaimed while owned`,
  `identity left owned at shutdown`).
- **A default value may name its generic object's type parameters (#1294).** `pick(c is Maybe<T> = Maybe<T>.none)`
  or `Range(start is Bound<K> = Bound<K>.unbounded)` stopped the compiler with `internal compiler error: type <error>
  reached lowering` at every call that left the parameter out. A default is checked again at each such call, in the
  declaring module, and that check saw none of the object's type parameters. It now sees them, standing for the
  call's type arguments (in generic code, the caller's own parameters), anonymous actions in the default included,
  and an anonymous action's types resolve in the declaring module even where the caller did not import them (before,
  `internal compiler error: unreachable expression reached lowering`, also for `Slot<int>`). A default that fits no
  type argument is still reported once, at its declaration; one that fits there but not at a call (a synchronous
  action leaving out a default that makes an object with an async destroy) is now a semantic error at that call
  instead of an internal one. Book 11.4 and Bible 13.2 say so; Bible 17 says "no default type arguments".

### Known limitations

- In the HTTP/2 and mixed clients, when several requests wait for one connection that is still opening and the first of
  them gives up (its timeout or a cancellation), a few small values of that opening (2 to 3 per such event) stay until
  the client is closed or leaves its scope; nothing is kept past that (#1316).

## [0.7.2] — 2026-12-03

0.7.2 stabilizes the 0.7.x development line (#1224); the final stable release of this line is planned as 0.8.0. It
changes no syntax and no std API. It fixes the ownership defects found while preparing it: building a chain of
resource holders with `reduce` or by recursion is linear again, a fresh value a functional operation reads in place
can no longer be destroyed by a call it is lent to, a value a scope keeps stays kept while that scope's destroys run,
and a value lent to a spawned task or a group's child lives while the child can read it.

Compatibility with 0.7.1 (owner's rulings of 2026-12-03, Bible §11.5 and 11.11): three resources may now be destroyed
earlier, at the end of the operation that last needs them, instead of when the scope around it ends:
- a `reduce` accumulator a step replaces and neither keeps nor passes on dies at the end of that step;
- what a `map`, `filter`, `reduce` or `find` does not keep from a temporary source dies when the operation ends;
- an array a functional operation builds and passes straight to a call is the call's and dies when the call returns.
A `destroy` that logs or closes something therefore runs sooner in such programs; the conformance case L07
traversal.early-exits records the new order. Nothing that a program still uses is destroyed earlier.

### Fixed

- **Each `reduce` step owns its accumulator (#1249).** A `reduce` whose accumulator may hold a resource owns the
  start in a region of its own; each step takes the accumulator it is given into a region of its own and closes it
  keeping its new value, which the reduce then owns (Bible 11.11: each step is an iteration). The result leaves
  fresh, so a call, a spawned task or a send that takes it owns it, as before.
  - Building a chain of resource holders link by link, `(0..n).reduce(Held.none_left) -> rest, i {
    Held.held(Res(i), rest); }`, was quadratic: 5 000 links 0.99 s, 20 000 links 15.8 s; an object with a `Maybe` link
    11.4 s for 5 000. The chain stayed free, so every step's region close and a constructor's adopt of the previous
    link walked all of it. Now 40 000 links take 0.05–0.08 s (17 walk steps a link, with kept packets, #1250).
  - Resources destroyed while the accumulator still held them: an accumulator passed to a call in a step (the call
    adopted it); one read by a step's `defer`; items a cursor or a batching source made, which the chain keeps.
  - A start value passed to a call in a step was destroyed by that call and then used (`reduce(Res(20)) -> acc, i {
    self.see(acc); acc; }`).
  - Timing, a difference from 0.7.1 (owner's ruling, Bible 11.11): a replaced accumulator neither kept nor passed on
    is destroyed at the end of its step; in 0.7.1 it lived until the scope around the `reduce` ended. A fold that
    rotates a log closes each old segment as soon as its successor exists (examples/bible/11-rotation). A cursor
    item the chain keeps and later drops dies at the end of the step that drops it.
  - `SPARROW_CORE_STATS` counts the resource walks' steps (`resource walk steps`).
- **A fresh value is moved whole or read in place (#1251).** Where a fresh value (a call's result, a literal, what
  a functional operation built) is used decides who owns it. Moved whole (an argument or receiver of a call, a
  `spawn` or `send` argument, a constructor field, a literal element, a `let`, a return), its taker owns it. Read
  in place, an owner adopts it first, so its parts are only lent and no call can adopt and destroy them:
  - `map`, `filter`, a growing `reduce` and the other functional operations own what they build, and a temporary
    array or dictionary they read, in a region of their own, closed keeping the result: the result is fresh. An
    array from `map` passed to a spawned task was owned by the scope that made it and destroyed before the task
    read it (`kicked c3 c2 c1 back m6`). Passed straight to a call, the call owns it and destroys it when it returns
    (owner's ruling, Bible §11.5: one rule for fresh direct arguments; in 0.7.1 it lived until the scope ended).
  - The source of a `for` that is a temporary array or dictionary is owned by the scope around the loop, as a
    cursor source is (#483); before, `for [Res(1), Res(2)] -> r { … }` destroyed each item at the first call it was
    lent to, and never destroyed the rest.
  - A fresh cursor item is owned by its step: a call the step lends it to no longer destroys it; one the step
    keeps moves on with its value.
  - The base of an index (`tmp[i]`) and of a builtin that lends a part (`first()`, `values()`, a slice) is owned by
    the scope that reads it: `map(…)[0].number()` and `[Res(1), Res(2)].filter() -> r { r.number() < 3; }` destroyed
    the items they read at once.
  - Timing (owner's ruling): the items a functional operation does not keep from a temporary source die when the
    operation ends: `map(…).reduce(0) -> s, r { s + r.number(); }` destroys the map's items before the sum is used.
    That holds for a temporary list or other cursor or batching source too: `self.listed().filter(…)` passed to a
    spawned task was destroyed before the task read it. An outer borrow never becomes owned; a bound source and
    the source of a `for` stay with their owner (#483). Conformance case L07 traversal.early-exits changes with it
    (`-src` before `mapped3` and `found1`), per D2.
  - A throw in a cursor step of a `reduce` destroys the step's links before the cursor's item: `c2 c1 c3`.
- **A value lent to a child task is kept while the child can read it (#1252, a 0.7.1 defect).** Bible §20.9 says
  every owner a child task borrows from keeps the value until the child ends; Sparrow took to a surviving child only
  the closing scope's own values. A `spawn` of a binding, of a part or of a filter of one, a group child bound in an
  inner block, a group child lent a parameter: the owner destroyed the value before the child read it. A Future that
  survives a close (a group child, a running task) now also pins what other owners keep of what it borrows; when such
  an owner ends while the child can still run, the value goes to the child's group, or to the root for a spawned task,
  and is destroyed when that ends. A child that has already ended keeps nothing (t/lang/lent-to-children.ok).
  - A task (a `Future`) lent to a child is kept for it the same way, whether an outer scope or a group owns it: its
    result was destroyed before the child read it. A task a child registers in its own group still ends with that
    group, when the child's body ends.
- **A value a scope keeps stays kept while the scope's destroys run (#1253, a 0.7.1 defect).** A scope that ends
  keeping a value (a function returning it, a block's value) set the kept resources free before it ran the destroys of
  the older ones it dropped. A `destroy` that reached the kept value (through an `Atomic`) and passed it to an action
  let that action take it and destroy it while the scope was returning it, whether the scope owned the value (bound)
  or only tracked it (a call's result returned unbound). The scope now owns what it keeps until those destroys have
  run and sets it free afterwards; it is destroyed once, after its last use (t/lang/kept-while-destroying.ok).
- **A chain of resource holders built by recursion is linear (#1250).** A function that returns what it built
  closes its region keeping the result, which left every kept identity free; the caller then tracked the result,
  walking all of it, and its own close walked it again, so each level of `Held.held(Res(i), self.chain(i - 1))`
  walked the whole chain: 2 000 links 1.7 s (48 M walk steps), 4 000 links 6.9 s. Sparrow now keeps such a graph
  as one *kept packet*: a close that keeps one value reaching at least 8 identities hands them on as a unit, and the
  next track, adopt, transfer or close takes the unit at its root instead of walking it (see `docs/map/ownership.md`).
  - Linear in every shape checked: a variant or an object with a `Maybe` built by recursion, `let rest = ` the
    recursive call, a tree of two sub-results, async recursion, an accumulator passed down and returned, a
    successor rebound in a loop. 2 000 links: 8–34 walk steps per link instead of 24 000.
  - Unchanged: which resources are destroyed, by which scope, in which order and when. Anything that would take a
    packet apart (a pin, a message, a group) dissolves it first into
    exactly the state without packets. `SPARROW_CORE_PACKETS=0` turns packets off (the oracle of the differential);
    `SPARROW_CORE_PACKET_MIN=N` sets the threshold (default 8; 1 is the stress setting).
  - A region close no longer repeats its keep walk when no group or Future was drained (the same set, walked twice).
  - Also linear when each link borrows a distinct resource an outer scope owns (#1254): such a packet's frontier grows
    by one entry a link, and walks skip it while nothing in it can be found (2 000 links: 8 M → 20 k walk steps).

## [0.7.1] — 2026-12-03

0.7.1 is the unstable release of the 0.7.x line (odd patch numbers are unstable): trees and pattern matching. An enum
case may now carry its own enum, so trees and syntax trees are declared directly, and a `match` takes them apart with
nested patterns, its coverage checked case by case with a missing value named. It also fixes three ownership defects
found while preparing it: a value kept by a rebound successor outlived the scope that destroyed it, `defer`s on the
failure path closed the wrong regions, and a `return`, `next` or `last` inside a `defer` crashed the compiler.

### Added

- **Recursive variants (#287).** A case may carry its own enum, directly or through an array, a `Maybe`, an object's
  field, a type argument or another variant: `enum Tree = (leaf, node(left is Tree, value is int, right is Tree))`.
  `match` takes such a value apart, and `==` and `!=` compare it by case and payload at any depth with the runtime's
  deep equality (a comparison expanded field by field would not end). Nothing changes at run time: a payload is
  one reference, which the collector, `destroy` and equality already walk without a depth limit. Three kinds are
  refused with their own error: a variant no case of which can be built without itself, an error enum that contains
  itself, and a generic variant whose recursive uses grow its type arguments (`Nest<@T>` inside `Nest<T>`).
- **Nested variant patterns (#288).** A payload field of a variant pattern takes a pattern of its own, as deep as the
  parser's nesting limit allows, through generic and recursive variants: `case Expr.add(Expr.num(a), Expr.neg(x))`,
  `case Pair.both(Maybe.none, _)`. The first case whose whole pattern matches runs, and its bindings read the
  payloads the pattern proved. Patterns are typed in the checker, and exhaustiveness and redundancy follow Maranget's
  usefulness algorithm: a gap is named by a witness (`Non-exhaustive match: missing Pair.both(Maybe.none, _)`) and a
  case that earlier cases cover together is an error (`Unreachable case: earlier cases already cover …`). A variant
  match lowers through a decision tree that reads each tested tag once on a path and a payload only under the case
  that proved it; equal subtrees are built once, so the tree grows with the patterns, not exponentially. Flat matches
  are checked by their cases alone, for any number of cases, and compile to the same bytecode as before (1069 corpus
  programs byte-identical). Not in this release, each with its own error: literals and payload-free enum cases
  inside a variant pattern (#1241), case guards (`Case guards are not supported`, #1242), nested patterns in `catch`;
  a match too large to check is refused with `Match is too complex to check; split it into nested matches`.

### Fixed

- **`return` inside a `defer` is a semantic error (#1246).** Deferred code runs as its block ends and cannot leave
  the action; such a `return` made the compiler overflow its stack. It is now refused: `` `return` cannot leave the
  action from a `defer`; the deferred code runs as its block ends ``. An anonymous action inside a `defer` returns
  from itself, and a loop inside a `defer` keeps its own `next` and `last`, as before. A `next` or `last` that would
  leave a `defer` for a loop outside it re-ran the same defer in the same way; it is refused too (`` `next` cannot
  leave a `defer` for a loop outside it ``), and a `next`/`last` refused for any reason (outside a loop, directly in
  a functional block) no longer reaches later passes as a jump. Should an exit ever reach a running defer again, the compiler
  now stops with an internal error instead of overflowing its stack (#1247).

- **A value an inner scope owns, kept by a rebound successor, lives as long as the binding (#1243).** A payload a
  `match` bound, a value a holder lends or a block's `let`, passed to a successor that stores it
  (`keeper = keeper.keep(item)`) where `keeper` was declared in an outer scope, was still destroyed when the inner
  scope ended, so the kept object reached a destroyed value afterwards. This predates 0.7.1's nested patterns.
  A rebind now takes ownership of what the new value holds from nested scopes, as a constructor's field and a
  `reduce` step's result already did: each nested scope hands it to the next one out, so a holder an inner scope
  made keeps what it holds from a scope between too (constructor fields follow the same chain now), and the
  binding's scope destroys it once, when it ends, after its last use. Nothing is destroyed twice, values the
  successor does not keep still go with their own scope, and no program is refused. This replaces the earlier
  ruling (#592) that a rebound value is always fresh. One std path changes: `Redirecting.response` keeps the
  responses of earlier hops, which the final `ClientResponse` holds in its history, until that response is
  released (their bodies are still closed at the hop). A loop that keeps a value per iteration while its body owns
  another resource walks the keeper once per iteration: a keeper of 8000 values took 482 ms instead of 341 ms.

- **A defer on the failure path closes and keeps what it does on the normal exit (#1245).** Each `defer` is lowered
  twice, for the normal exit and for the failure path, and the second copy ran after its scope had already left the
  compiler's stack of scopes while its region was still open. A block, a loop or a `match` inside such a defer was
  then placed one scope too deep: its region was never closed (what it held was never destroyed; with
  `OKKAMA_VERIFY_OWNERSHIP=1` the program was refused), `next` and `last` left one scope too few, and a value the
  defer kept by a rebind stayed with the region being unwound. Scopes now have an identity apart from their depth
  (bindings, loops and the regions a rebind hands its value through refer to it), the scope stays on the stack
  until its failure path is built, and a defer's fresh values belong to its scope on both paths. A defer now closes
  the same regions in the same order and destroys the same values on both paths: once, after their last use, newest
  first. What a defer makes directly, outside a block of its own (a `reduce` or `map` collecting resources, a `map`
  over a source with a `destroy`, a `filter`, a `find`, an `await`), now belongs to the innermost scope still open:
  when `next` left an inner block first, it went to that block's closed region, so collected values were never
  destroyed and `OKKAMA_VERIFY_OWNERSHIP=1` refused the program. Only failure paths change in compiled code: 99
  functions in std, each with the same calls, one fewer empty region in 46.

- **A yanked dependency is replaced.** `pin-project-lite` 0.2.17 was yanked with every release before 0.2.19; the
  workspace and fuzz lockfiles take 0.2.19 (`cargo audit --deny warnings` refused the yanked one).
- **A pattern no longer rebinds a constant (#1244).** With `const zero = 0` in scope, `case Shape.circle(zero)` (flat,
  nested or in a `catch`) bound a new `zero` that hid the constant and matched every circle. It is now refused:
  `Constant "zero" cannot be rebound by a pattern; bind another name`. Other names bind as before; literal patterns
  stay out of scope (#1241).

## [0.7.0] — 2026-12-02

0.7.0 opens the 0.7.x line: from now on even patch numbers are stable and odd ones are unstable. It carries 0.6.11
forward with real fixes: small calls are inlined again in programs that have a `destroy`, and a log line per web
request costs about half as much. A baseline of Sparrow's start and peak memory against 0.6.11 (#1236) found no
regression.

### Fixed

- **One `destroy` no longer switches off small-call inlining for the whole program (#1202).** Since 0.6.7, plain
  constructors, successors and accessors are inlined and their objects become fields, but only in programs with no
  type that has a `destroy`, and almost every real program has one (std's resources count). The leaf check refused
  the placeholders the region passes leave behind; it now ignores the unread ones. Ownership is unchanged: a
  resource is destroyed exactly once on every path, as before (new t/lang/inline-destroy.ok, IR tests).

### Performance

- **Request logging costs less (#1201).** `StderrLogs`' writer thread no longer wakes for every line: after a batch
  it takes the lines that arrive within a millisecond together, and a quiet process's line still goes out at once. Each
  line is also cheaper to make: the system clock's domain is formatted once per process instead of on every
  monotonic reading, a request's duration is cut from its nanosecond digits instead of five rational operations, and
  a text line without a cause is made in one native call (`runtime/json` `log_text_line`) instead of seven calls,
  four objects, seven strings and a byte array; a line it cannot make byte for byte goes the old way. On a 4-CPU
  Linux runner the throughput loss of a log line per request on an empty "hello" route fell from about 26% to 13–16%
  with the writer change; on macOS arm64 the per-line work then takes the request line's loss from 10.3% to 8.7% and
  the handler's from 6.3% to 4.7% (server CPU per line 5.5 → 4.8 µs and 3.0 → 2.8 µs, every line written). On a
  route that calls a local upstream and parses its JSON the loss is 1–3% before and after. Output bytes, order, drop
  counting, drains, limits, defaults and the API are unchanged. A loss of zero would need a logger that builds no
  record, which changes the API; the remaining cost is accepted and #1201 is closed with these numbers.

## [0.6.11] — 2026-12-01

0.6.11 is the last 0.6.x verification release, about a newcomer's first hour. `okkama man` now covers the builtin
types, and a call of an action a builtin type lacks names the close ones or lists them all (#1196); `okkama fmt
--check` shows what would change as a unified diff, with its exit status unchanged (#1198). The README leads with what
Okkama is for — a general-purpose language for complex backend software — and the background job lifecycle (#1225).
The compiled code is the same as 0.6.10's: every micro and ladder program builds to identical bytecode, and the runtime
crates are unchanged, so speed is unchanged.

- **README: a general-purpose language for complex backend software (#1225).** The introduction leads with the
  problems backend code shares (absence, failure, business rules that must hold as the code grows) and shows them on a
  background job that can be started but not completed before it runs (`queued.complete()` does not compile); the
  [complete example](https://okkama-lang.github.io/examples/job-lifecycle.ok) runs as it is. The payment example that
  opened the README is gone, and with it the one-line compact `if` of #1227.
- **Tooling: builtin types in `okkama man`, and their actions in "no builtin action" errors (#1196).** `okkama man
  string` (or `char`, `int`, `float`, `rat`, `byte`, `bool`, `@T`, `%K:V`, `Future`, `range`) lists the type's builtin
  actions with their signatures — from the table the compiler checks calls against, with the editor's parameter names
  and summaries — and the forms that take a block; `okkama man string slice` shows one, `--format json` gives them as
  data. A call of an action the type lacks names the close ones (`"lenght"`, `size`, `toUpper`, `substring` →
  `length`, `length`, `upper`, `slice`) or else lists all of them: `Type "char" has no builtin action "letter"; its
  builtin actions: code, string`. The editor's completion now offers `reverse_bits` and `swap_bytes` too, and a test
  keeps it and the compiler's table in step. Whether `char` gets a `letter()` question is left to the owner.
- **`okkama fmt --check` shows what would change (#1198).** It printed only the name of a file that is not formatted,
  so learning the layout took `fmt -w` on a copy and a manual diff. It now prints a unified diff per such file
  (`--- FILE`, `+++ FILE<TAB>(formatted)`, three lines of context, the hunks GNU `diff -u` gives); the exit status
  is unchanged (1 if any file would change). Formatting only changes whitespace, so in a changed line trailing spaces
  show as `·`, trailing tabs as `→` and a carriage return as `␍`, and `\ No newline at end of file` marks a last line
  without one. The line matching is the runtime's `runtime/diff` LCS, moved to `okkama_runtime_core::lines` so the
  compiler (wasm32 too) shares it, without the 512-line limit of the std API.

## [0.6.10] — 2026-12-01

0.6.10 is a stabilization release. A statement that drops an async call's Future, so that its body would never run,
is a compile error (#1194, the owner's rule: the explicit drop only); two defects of the same analysis found on the way
are fixed: a successor's Future awaited inside a `try` (#1215) and one of two bound Futures chosen by an `if` or a
`match` (#1216). A range expanded into an array now keeps to the memory budget and the array length limit (#1233,
found by the release's own fuzzing). The nightly fuzzing is green again: its caches survive a red run, ASan reports name functions, the
`exec` target keeps full-depth allocation stacks in a compressed StackDepot (peak ~1.3–1.4 GB against a 1.6 GB
criterion under the 2 GB limit), its summary reaches the job log (#1218), and it gets three times the window, since
replaying its corpus took most of 600 s (#1214). Speed is unchanged against 0.6.9: the micro A/B moves −0.53% over 66
constructs with no cell beyond noise (0.6.9's `string-concat` watch item: −0.4% on recheck). The SPB format stays 19.

- **Language: a statement that drops a Future is a compile error (#1194).** An async call is lazy, so
  `Worker().run();` compiled and its body never ran. Such a statement is now refused with "Future result must be used:
  an async call runs only when its Future is awaited or spawned, so this one would never run". Only that explicit
  drop is refused (owner's decision): awaiting the Future (in a `try` too), spawning it, returning it, passing it on,
  storing it or cancelling it is unchanged, the result of `spawn` may still be dropped since the task already runs,
  and a binding that holds a Future and is never used still compiles (the linter reports it). A successor's Future
  keeps its own error. No file of std, the examples, t/ or the conformance suite drops a Future this way; the suite
  gains `L08.future.dropped-statement`.
- **Fixed: a successor's Future awaited inside a `try` was rejected (#1215).** `let p = account.deposited(900);
  let n = try { (await p).balance(); } catch e is Refused { 0; };` failed with "binding \"p\" can leave scope
  without consumption": every handler started from the state at the entry of the `try`, as if the body could fail
  before the await. A handler now starts without the obligations an `await` discharged before every point of the body
  that can fail (an await discharges its Future also when the successor fails); any other discharge in the body, such
  as passing the value to a call whose later argument fails first, still leaves the obligation to the handler.
- **Fixed: awaiting one of two bound Futures chosen by an `if` dropped the other (#1216).** `let x = await if flag
  { a; } else { b; };` was accepted and discharged both `a` and `b`, so the Future not chosen never ran and nothing
  said so; the same for the value of a `match` or a `try`/`catch`. A branching value now carries a binding's
  obligation only when every arm that leaves it pending carries it, so the program is reported at `a` and `b`;
  a value each arm creates for itself (`if c { C().inc(); } else { C().inc(); }`) is unchanged.
- **Fixed: a range expanded into an array ignored the memory budget and the length limit (#1233).**
  `[0..4611686018427387903]` under `--max-memory 64M` grew to 19 GB within seconds, and a range whose end passes the
  inline integers was first collected in a host vector outside every budget; found by the `exec` fuzz target at the
  2 GB RSS limit (in 0.6.9 as well). `builder.range` now checks the whole array before building any of it: past the
  length limit (what the builder holds and the range together) it fails with the error `builder.finish` gives, and
  under a memory budget its bytes — the buffer's real growth and each big integer — are measured first, so a range
  past the budget stops the run with "Execution budget exhausted: memory" and nothing built. The builder then grows
  once and is written in place, with no staging vector. Ranges within the limits give the same arrays as before, on
  the JIT and on the interpreter alike; the fuzz input is pinned in `fuzz/regressions/exec`.
- **Fuzzing: the nightly keeps its caches and names functions (#1214).** The build and corpus caches are saved
  whatever the outcome (a red run saved none, so every nightly since 0.6.6 started cold), ASan reports get a
  symbolizer, and a test holds the `exec` target to keeping nothing per run. The `exec` target, which links and
  lowers the std closure of every input, reached the 2 GB RSS limit through ASan's StackDepot (~3M distinct
  allocation stacks): it now runs with `compress_stack_depot=2`, which packs the depot in the background with stacks
  of full depth (`malloc_context_size` unchanged, no check weakened) — peak 1.30–1.40 GB in the release measurements.
  Its window is three times the others' (1800 s at 600, `EXEC_SECONDS`; the job's timeout 180 minutes): before
  mutating, libFuzzer replays the whole restored corpus, which took 420–620 s of a 600 s window. Minimizing the
  corpus with `-merge=1` was measured and not adopted (13 minutes of merge per night for about a minute of window).
- **Fuzzing: the job log shows the `exec` target's summary (#1218).** The summary read `exec`'s libFuzzer log as
  binary (it holds program output), so the job log had no INITED, Done or `stat::` line for `exec`, nor the ASan
  summary of a finding; it now reads the log as text.

## [0.6.9] — 2026-11-30

0.6.9 is a stabilization release: it fixes the regressions and correctness defects found in 0.6.7 and 0.6.8 and what
got in users' way. A `builder.sized` hint no longer spends the memory budget of a run that never needs it (#1206); a
failed write to stdout or stderr is a `NativeFailure` a program catches (#1199), and a web server whose log reader has
gone keeps answering 200 instead of 500 (#1212, found by the release check); CBOR keys nested deep encode in linear
time instead of overflowing the stack (#1204); `okkama fmt` accepts table tests (#1192), `okkama lint` stops asking
for a fake's documentation (#1193), a regex with `\p{…}` says what is wrong and `okkama man regex` lists the group
(#1197); `okkama ext declare` writes a formatted module and an aliased type fails the extension's build (#1205); the
OIR verifier lends an inlined function's rights to its own instructions only (#1203), and the passes' self-check bites
after inlining (#1207). `curve25519-dalek` 5.1.0 fixes RUSTSEC-2026-0620 (#1211). Speed is unchanged against 0.6.8:
the micro A/B moves +0.15% over 66 constructs with no cell beyond noise. The SPB format stays 19.

- **Security: `curve25519-dalek` 5.1.0 (#1211).** RUSTSEC-2026-0620 (a scalar multiplication bug in the AVX-512
  backend, behind Ed25519 keys and signatures) is fixed by updating the dependency from 5.0.0, in the workspace and the
  fuzz lockfiles.
- **Fixed: a size hint could stop a run under a memory budget (#1206).** Since 0.6.7 (#1171) `builder.sized`
  reserved its hint (up to 32 MiB) before the first push, and the reservation counted against `--max-memory`, so a
  hint larger than the result stopped a run that never needed the memory ("Execution budget exhausted: memory").
  A hint whose room would cross the budget is now no hint: the builder grows as it is filled, under the budget.
- **Fixed: a failed write to standard output or error could not be caught (#1199).** A write or flush the system
  refused — typically EPIPE, when the reader of a pipe has gone — ended the run with an engine error that no `catch`
  saw, so a server logging through `Stderr()` died on its first logged request once its log reader closed. It is now
  a `NativeFailure` of domain `core.stdio` with the I/O code (`broken_pipe`, …), caught as any other failure;
  uncaught, the run still ends with a failure (exit code 1).
- **Fixed: a request log line that could not be written turned the response into 500 (#1212).** Found by the 0.6.9
  check of #1199: with `logger:` writing to a stderr whose reader had gone, `WebApplication` answered every request
  with 500 (and 0.6.8 died). A line the destination or the access log's output refuses is now dropped; the response
  stands.
- **Fixed: CBOR map keys nested deep took quadratic time and could overflow the stack (#1204).** The canonical
  encoding (`canonical_encoding()`) encoded every map key again at every level, by recursion, and so did the
  repeated-key check of two non-text keys; 400 000 levels took 40 s and a deep enough value built in code aborted the
  process. A map's key order is now computed once and kept with the map, and keys are compared by streaming their
  encodings up to the first differing byte: linear time, no recursion, the same bytes.
- **Fixed: `okkama fmt` refused any file with `test.case(name) { … }` (#1192).** The formatter printed the `if` the
  parser makes of a table test's sub-case and then refused its own output, so such a module could never pass
  `fmt --check`. It now prints `test.case(name) { … }` as written, as it does `test.throws`.
- **Fixed: `okkama lint` asked for documentation of a role's fake (#1193).** A module with a documented role that has
  a `fake { … }` block could never be lint-clean: `missing-docs` reported the fake, its actions and its implicit
  constructor under internal names (`Carts$fake.Carts$fake`). A fake is test-only and is no longer part of the
  module's documented surface.
- **`\p{…}` in a regex says what is wrong; `okkama man regex` lists the group (#1197).** A Unicode property class
  (`\p{L}`, `\P{Lu}`) failed with a bare "invalid regex expression"; `InvalidRegex` now says that property
  classes are not part of Okkama Regex Dialect 1, and `man regex/pattern` lists the escapes and shorthands the
  dialect has. `okkama man GROUP` (`regex`, `std/regex`) lists the group's modules instead of "no module".
- **Extensions and tools: small fixes (#1205).** `okkama ext declare` writes a module `okkama fmt` leaves as it is
  (a blank line between declarations). A type alias in a `#[native]` signature (`type Bytes = Vec<u8>`) fails the
  extension's build at the type with a message saying aliases are not resolved, instead of a "signature mismatch"
  when the library binds. `SPARROW_CORE_COMPILE_THREADS` and `SPARROW_CORE_RELOADS` refuse a value they cannot read
  instead of quietly taking the default. `okkama ir --help` names all ten passes. The native extension tests fail in
  CI when there is no C compiler instead of passing silently.
- **The IR passes' self-check bites after inlining (#1207).** `OKKAMA_IR_PASSES=…,sabotage-int-add`, the deliberately
  wrong pass that proves the pass checks catch a broken pass, corrupted the first addition in module order, which
  after `inline` could be a callee's dead body: the program's output did not change and the check proved nothing.
  It now corrupts code the program can still run.
- **The OIR verifier lends an inlined function's rights to its instructions only (#1203).** Since 0.6.7 (#1112) a
  function that received an inlined constructor, successor or method could create, advance or read that object with
  instructions of its own, and the verifier accepted them. Every instruction `inline` copies now records the
  function it came from, and only those instructions have that function's rights; the program the compiler emits is
  unchanged.

## [0.6.8] — 2026-11-28

0.6.8 opens Okkama to code in other languages and to agents. A trusted native library now plugs into a program
through a stable C ABI (`okkama run --ext`, the Rust SDK `okkama-ext`, Blade packages with `[native]` and the root's
allow list; #1083), and code in any language runs as a helper process behind `os/port` with a framed protocol, typed
failures, timeouts, restarts and pools (#1081); `import "cbor"` reads and writes CBOR (#1082). Logging no longer stalls
a server: `Logger` writes through a non-blocking host buffer, costs a tenth of what it did, and `WebApplication` logs
every request itself (#1179–#1181). `okkama agents` carries a checked language reference, a style guide (draft 1) and
the std map for AI agents, and `okkama agents init` writes a project's AGENTS.md (#1188–#1191). Speed is unchanged
against 0.6.7: the micro A/B moves +0.1% over 66 constructs with no cell beyond noise, and the cross-language ladder
±0.2%. The SPB format stays 19. `Logger`'s default destination is now `StderrLogs()` (byte-identical lines).

- **Docs (0.6.8 addendum, 2026-11-29): a native extension from scratch.** Bible 21.5.4 (EN and RU) now walks
  through a minimal library: its `Cargo.toml` (a `cdylib` on `okkama-ext`) and `lib.rs` (`#[native]`,
  `extension!`), `cargo build`, `okkama ext declare`, an Okkama call under `--ext` with its output, the `.dylib` and
  `.so` names, the Blade packaging and a `NativeFailure` caught as any other failure; `examples/extensions/imagekit`
  stays the example for states, blocking work and error enums. Checked on 0.6.8.
- **Fixed: a collection could misread its liveness map (#1200).** Since 0.6.7 (#1114) the sweep asks a map of
  4 KiB granules whether a page held a live cell. With the map off (pages spread over more than 4 GiB, as Linux
  places them) it still computed a page's offset from a previous collection's base: a debug build overflowed, and a
  page taken after the map was built could be looked up past its end. A page outside the map is now simply walked.
- **Logging never stalls a server (#1180).** `Logger` now writes through `StderrLogs()`: a line is formatted on
  the calling task and handed to a bounded buffer that a host thread writes to stderr, so a slow or stuck reader
  of stderr no longer stops other tasks (measured: a request that logs nothing waited 2.6 s behind a stalled pipe
  before). Lines are byte-identical. When the buffer is full whole lines are dropped and
  `okkama: N log lines dropped` reaches the log; a closed stderr (EPIPE) is silent. `await logger.drain()` waits for
  what was accepted (at most two seconds); `WebApplication.listen()` drains its logger at shutdown, and the program
  drains at exit.
- **Logging costs a tenth (#1180).** Building and formatting a log line takes 0.9–2 µs instead of 15–18 µs, with
  byte-identical text and JSON lines, and a call below the logger's level is one comparison (31 ns). On the way,
  `rat` arithmetic runs in machine words whenever its parts fit (`Duration(seconds:)` 516 → 94 ns), an RFC 3339
  timestamp is one native call (9.2 → 0.3 µs), and JSON writes integer numbers and checks small objects' names for
  repeats more cheaply.
- **The web framework logs requests itself (#1181).** `WebApplication(routes, logger: Logger(name: "web"))` writes
  one line per finished request, 404s included: `GET /notes?limit=5 200 0.412 ms`, with the client address as a
  field. Exceptions keep their status; any other error is logged at error with status 500 and its cause, and passes
  on. Without a logger nothing is written. The request object never carries a logger. `WebTestClient` now takes a
  `WebApplication` too.
- **The Okkama style guide, draft 1 (#1189).** `okkama agents style` now prints the whole guide: encapsulation (an
  object tells, it is not asked; it gives the form you need), immutability through successors, small objects with
  constructors that only assign, roles as parameter types and decorators instead of options, the flat API shape,
  typed errors, owned tasks, resources with `destroy`, tests beside the code with fakes, the anti-patterns, and the
  pragmatic exceptions that make it milder than Elegant Objects. Each rule has its reason and a bad and a good
  example, and all 86 examples are checked in CI. It stays a draft until the owner reviews it.
- **Helper processes: `os/port` (#1081).** Code in any language, called from Okkama through a helper process (the
  Erlang "ports" model). `Port(command:, instances:)` starts a helper with the first call; `await port.call(method:,
  payload:, bytes:, timeout:)` sends a JSON or CBOR payload and raw bytes and returns a `PortReply`. Calls carry ids,
  so many run at once on one helper; a pool sends each call to the least busy helper. A helper that crashes, hangs
  past the timeout or breaks the protocol is stopped and the next call starts a fresh one; the calls waiting on it
  fail with a typed `PortFailure` (with the exit and the tail of its stderr for a crash), and the program goes on. The
  protocol (`docs/port-protocol.md`, version 1): length-prefixed frames, JSON or CBOR messages, raw bytes in frames
  of their own. The Rust crate `okkama-port` writes the helper side in a few lines (`okkama_port::serve`); a Python
  helper written from the spec alone answers the same example. Bible 21.5.3.
- **CBOR in std (#1082).** `import "cbor"`: `Cbor`, an immutable CBOR (RFC 8949) value read without casts and built
  in code; `ParsedCbor(bytes).root()` decodes one item with limits on depth, items and size (malformed input fails
  with a typed `CborError` and its byte offset; duplicate keys are refused); `CborItems` reads a CBOR sequence from a
  stream. `encoding()` writes the preferred serialization (shortest floats, bignums past 64 bits, definite lengths),
  `canonical_encoding()` the core deterministic one for hashing and signing, `string()` the diagnostic notation. A
  `rat` is tag 30; unknown tags, simple values and undefined are kept and written back. The codec is native, like
  json's; every RFC 8949 Appendix A vector that maps to a value round-trips, and a fuzz target `cbor` checks it.
- **Native extensions: the example and the docs (#1083).** `examples/extensions/imagekit` wraps the Rust `image`
  crate as an Okkama package (decode, resize on a blocking worker, encode), and `examples/extensions/thumbs` uses it
  to shrink a directory of PNGs concurrently with `blade build` and `blade run`. `docs/extensions.md` is the guide
  for extension authors (C ABI, Rust SDK, declarations, loading, Blade, the limits of ABI 1), and the security model
  gains a section on native code. New micro cells measure an extension call (`ext-scalar`, `ext-bytes`,
  `ext-state`, `ext-async`).
- **Native extensions, step 6: Blade (#1083).** A package carries native code by naming its cdylib crate in
  `[native] crate = "native"`; it enters a project only when the root's `[native] allow` lists it (transitive
  packages too), and `blade sync` says which packages carry native code. `blade build` builds them with cargo into
  `target/native/`, rebuilding only when the sources or the toolchain change; `blade run` loads them, and
  `blade run --no-native` does neither.
- **Native extensions, step 5b: the Rust SDK (#1083).** The crates `okkama-ext` and `okkama-ext-macros` write an
  extension in plain Rust: `#[native] fn decode(bytes: &[u8]) -> Result<Image, Failure>`, `#[native(blocking)]` for
  work longer than a millisecond, `#[state]` and `#[state(shared)]` for data behind a `native object`,
  `#[native(release)]` for the function a wrapper's `destroy` calls, and `extension!` for the descriptor. Symbols and
  signatures come from the Rust types, and a panic never crosses into the runtime. `okkama ext declare LIB` prints the
  Okkama declarations of a library as a starting module. Rust `rat` is not supported yet.
- **Native extensions, step 5a: loading (#1083).** `okkama run --ext PATH` (repeatable) loads a trusted native library
  and binds the program's natives that std does not provide to it; `--no-native` loads nothing. The library's
  `okkama_extension` descriptor is checked whole before any of its code runs (ABI version, signatures against the
  program's declarations, duplicates); a mismatch refuses the run with both signatures. Workers and the REPL get the
  same switches; restricted runs and the playground refuse external natives. `OKKAMA_EXT_CHECK=1` hands extensions
  views that are wiped after each call, so a use after return shows up.
- **Native extensions, step 4: async (#1083).** An extension's `native async` function returns an ordinary Future:
  `prepare` copies the inputs on the VM thread, `execute` runs on a blocking worker with no access to the VM, and
  `complete` builds the result back on the VM thread, so other tasks keep running meanwhile. Cancellation and
  `--timeout` are cooperative (`okk_cancel`); the Future settles only after `execute` returns, and each job is dropped
  exactly once.
- **Native extensions, step 3: states (#1083).** An extension keeps its own data behind a `native object`:
  `state_new` hands a payload to the runtime, `state_get` reads it back, `state_release` closes it. The extension's
  `drop` runs exactly once per state, at the first of release, the collector finding the object unreachable, or the
  runtime ending; a closed state answers `already_closed`, and a state of another type stops the run as a contract
  fault. A package's `.ok` wrapper owns the state like any resource (`destroy { release(state); }`).
- **Native extensions, step 2: values (#1083).** An extension now reads and builds every value of the signature
  language: big integers (a sign and big-endian magnitude bytes), rationals (numerator and denominator,
  reduced on the way in), arrays and maps (a view of the elements, new ones
  built item by item), `?T` (`OKK_NONE` or the value), and `bytes_reserve` for a result written in place. Every
  allocation counts against the run's memory budget; once it runs out, each further host call answers `OKK_STOPPED`
  and the run ends with the ordinary memory stop. A fuzz target `ext` drives a hostile extension through the host table
  (stale tokens, wrong kinds, broken UTF-8, lengths past the view) and checks that each answer is a status, not a crash.
- **Native extensions, step 1: the seam (#1083).** An embedder registers extension descriptors (`Limits.extensions`,
  the C ABI of `okkama-runtime-abi/include/okkama_ext.h`); at runtime creation the runtime binds the program's
  natives that the std table does not name to them, refusing a signature mismatch, a duplicate or a std shadow. Calls
  go through a sync adapter: scalars by value, strings and bytes as checked call tokens with views, `text_new`,
  `bytes_new`, `fail` (an ordinary `NativeFailure`), `interrupted`; anything the extension gets wrong is an internal
  error that stops the run. Restricted runs and the playground refuse external natives. A call through the ABI costs
  0.25× std's own crc32 native on 64 bytes.
- **Fixed: the fuzz crate builds again.** It now carries the main workspace's `[patch.crates-io]` for the vendored
  num-bigint and cranelift-frontend; since 0.6.7 (#1151) it built sparrow-core against crates.io's
  cranelift-frontend, which lacks `set_stack_map_reloads`, and the nightly Fuzz runs failed.
- **Native extensions, step 0: one signature language (#1083).** The native table names a `native object` with
  its module, as SPB does (`runtime.host_crypto::DigestState`), so two modules may declare handles of one short name
  and a native is typed against its own module's handle only; the #976 rule refusing such programs is gone. The
  signature language gains `?T` (`Maybe<T>`), and `Signature::try_parse` reports a malformed signature instead of
  panicking, for signatures that extensions will bring. Groundwork of the native-extension ABI designed in
  okkama-docs/runtime/native-abi-1083.md.
- **`okkama agents`, the toolchain teaching AI agents (#1190, #1188).** `okkama help` opens with a line for agents,
  and `okkama agents` prints an entry page: what Okkama is, the workflow (`check`, `fmt -w`, `lint`, `run -t`), where
  std lives and how to look things up. Its sections are built into the binary, so they always describe it:
  `language` (a reference for a reader who has never seen Okkama, every example checked in the Wave by
  `docs/agents/check.py`), `style` (a short form until the style guide #1189), `workflow` and `std` (every module
  with its summary). `okkama agents init [DIR]` writes a project's AGENTS.md (`--claude`: CLAUDE.md too), never over
  an existing file without `--force`; `--check` tells a current file from a stale or foreign one.

## [0.6.7] — 2026-11-28

0.6.7 is a performance release. Against 0.6.6 the cross-language ladder runs 27% faster cold and 41% faster after
warm-up (geometric means over eleven programs, same machine and command), and the micro-benchmark A/B moves 30% over
66 language constructs, none slower by more than 3%. After warm-up Go is now 1.23× ahead (2.1× at 0.6.6), Java 1.43×
(2.5×), Kotlin 1.32× (2.3×); cold, Sparrow is 2.4× faster than Java and 2.9× faster than Kotlin. Small-int function
versions and float code (#1113, #1178), OIR inlining and scalar replacement (#1112), the collector's sweep by page,
marking and safepoints (#1114, #1174, #1175), background compilation (#1147), builders in the heap with
`builder.sized` (#1171, #1150), one allocation per chain of string `+` (#1177), bounded string slices (#1176),
vendored num-bigint and cranelift-frontend changes (#1148, #1151) and ownership indexes inherited by slices (#1152).
The SPB format is now 19 (`builder.sized`, `str.concat_n`): programs built by 0.6.6 must be rebuilt. Nothing in the
language or the public std changes.

- **Float code gets small-int versions (#1178).** A function whose registers include floats now also gets the
  untagged small-int version of #1113 when its instructions are float arithmetic and comparisons besides small-int
  arithmetic (no conversions): float arithmetic is pure, so a restart in the general version repeats nothing
  observable. In 03-float's Mandelbrot loop the int counter's slow path (a helper call) disappeared, and with it the
  floats' trips through the stack: steady 10.44 → 5.20 ms (−50%; Go 3.8 ms), the rest of the ladder within ±2.7%.
- **No reloads of GC roots in loops (#1151).** A synchronous function with a loop keeps values that are live across
  a call in registers instead of reloading them from their stack-map slot after every call: the slot is still
  written at the definition and listed in every stack map, which is exact because the collector never moves
  objects. Cranelift's frontend is vendored with one switch for this (`set_stack_map_reloads`). Functions without a
  loop (recursion, closures, role methods) keep reloading, which is cheaper there. Steady: 07-objects −16%, 10-app
  −7%, 06-collections −2.5%; 09-closures +4.8% (its hot loop calls a closure every iteration), 03-float +2.8%, the
  rest within ±2%. `SPARROW_CORE_RELOADS=always|never` compares.
- **Slices inherit their parent's ownership index (#1152, step 1).** The structure index of an array (the
  children that may hold a resource) keeps each child's position; a copied slice of an indexed array takes the
  part of the parent's index inside its range instead of scanning its elements at its first walk. 11-ownership:
  structure indexes built per repetition 1002 → 2, walk steps 13 147 → 7 747, steady −7%; programs without
  `destroy` are untouched.
- **Large builders grow in place (#1150).** A builder buffer past the small size classes is a raw allocation that
  grows and shrinks by `realloc`: doubling leaves no garbage buffer behind and counts only its growth toward the
  next collection, and `finish` shrinks it to its length and keeps it as the array, never copying a large result.
  Room a shrink gives back no longer counts toward the next collection. 06-collections steady 7.56 → 6.67 ms
  (−12%; 50 collections over 20 repetitions instead of 80), peak footprint 25.0 → 22.0 MB; the rest of the ladder
  within ±1.7%.
- **String slices share their text (#1176).** A slice or substring of 64 bytes or more shares its source's
  storage (the flat string, or a version's text buffer) when it keeps at most twice what it holds, the rule array
  slices follow (#249): `rest = rest.slice(1, n)` in a loop shares until half is left, copies that half once, and
  so on, O(n) in all where every step used to copy. A version over a flat string is never taken for a growable
  text buffer: `+` continues a chain only when the storage is a buffer, and a write into anything else is refused.
  New micro cell `string-rest`. The ladder is unchanged (±1.4%).
- **One allocation for a chain of string `+` (#1177).** `a + b + c …` of strings evaluates its parts left to right
  and joins them with one new instruction, `str.concat_n` (opcode 164, SPB 19): the string is allocated once and
  each part copied once, where pairwise `+` copied everything built so far at each step. A part of 256 bytes or
  more, or one in a chain of text buffers, takes the pairwise path, so `s = s + a + b` in a loop keeps its
  amortized appends; the result is marked for the next `+` as the last pairwise one would be. Past the 4 GiB a
  string holds the failure is the pairwise one, raised once every part is evaluated. 05-strings steady −16%, the
  rest of the ladder within ±2%.
- **Builders in the heap (#1171).** An array under construction is a heap cell (`heap::BUILDER`: length,
  capacity and a buffer in the heap) instead of a Rust payload with a vector: machine code pushes while the length
  is below the capacity (a store and an increment, no helper call); a full buffer moves to one twice as big;
  `finish` makes the buffer the array in place when its cell fits the length (same size class, or a large cell at
  most an eighth bigger) and copies otherwise; outgrown and copied-from buffers serve the next builders until the
  next collection. New instruction `builder.sized` (SPB 19, opcode 163; the assembly header is `sparrow 19`): a map
  over a range, an array or a dictionary makes its builder with room for the source's length (capped at 4M
  elements), so it never grows and its buffer becomes the array. Steady: 10-app −14%, 11-ownership −14%, 08-roles
  −8%, 05-strings −3%, 06-collections unchanged; cold 10-app −10%, 08-roles −4%; 08-roles peak footprint
  28.4 → 21.1 MB. Sizing `filter` by its source was measured and not done (06 −4…−6%, 10-app +5%).
- **Faster collections (#1150).** Small ints sort by their tagged words without a comparison call when no budget
  polls (equal ints are indistinguishable, so the unstable sort of words is the stable sort of values), and a
  builder push reaches its items without a virtual downcast. 06-collections steady 10.9 → 7.4 ms (−32%), 10-app
  −3%, 08-roles −4%.
- **Faster strings (#1149).** Pieces and flat concatenations of ASCII strings are flagged ASCII without a scan;
  split by one character searches the character; split and replace search line-sized texts directly instead of
  building a two-way searcher per call; replace writes its result in one pass, and split and replace reuse their
  vectors across calls; short pieces are copied by overlapping word moves instead of a memcpy call. 05-strings
  steady 12.3 → 9.05 ms (−26%), 10-app −4%. Split pieces as views of their text were measured on paper and not
  done (−1%, for unbounded retention).
- **Faster marking (#1174).** The collector's object tracing is generic over its visitor, so marking's visitor is
  inlined into the field loops, and objects with nothing to trace (plain strings, big integers, arrays of raw words)
  are marked without being queued. bench/gc marking: burst −33%, deep −30%, payload −16%, ownership −8%; steady
  burst −9%, 11-ownership −4%, 08-roles −2%.
- **Compiling in the background (#1147, step 2).** A function's first compile also emits the static callees it
  calls lazily (two levels deep, at most 64 waiting) and hands their Cranelift codegen to worker threads
  (one where there is a second core, `SPARROW_CORE_COMPILE_THREADS` sets the number, 0 turns it off; a worker
  costs about 3 MB of peak footprint, its heap's share of Cranelift's working set); a callee's first call
  installs its finished code, so definitions keep the order a synchronous run gives them, and a unit whose lazy
  callee was compiled in between is compiled again (the call is then direct). Statistics, profiles, dumps, memory
  budgets, polling and sessions compile on the VM thread. Cold runs −3…−13% (11-ownership 24.9 → 21.8 ms), first
  repetition 11-ownership −22%, 06-collections −10%; steady unchanged.
- **Less to compile on the first run (#1147, step 1).** cranelift-frontend builds without std (its safepoint
  spiller's sets in hashbrown); handlers with the same target share one failure exit and a function's later failure
  exits one cold return; int add, subtract and multiply check no status without a memory budget or polling.
  Compile time and machine code down on 06, 08, 10 and 11; first repetition 11-ownership −8%. Measured and not kept:
  dropping the status check after a lazy call's compile (a register-allocation loss on 09-closures), branch edges
  straight to their blocks (07-objects +32%), compile-context reuse (no gain).
- **A safepoint that is not due costs almost nothing (#1175).** Every allocating helper asked the heap whether a
  collection was due through a huge out-of-line function (its prologue ran before the check) and a thread-local
  lookup in another crate (a call on macOS) for the map-node count. The check is now inline, the collection out
  of line, and the heap reads its thread's node counter through a pointer it takes once. 10-app −6%, 05-strings
  −7%, 06-collections −7%, 11-ownership −3%, 08-roles −2% (steady).
- **Long integer addition and subtraction faster without an add-carry intrinsic (#1148).** num-bigint's fallback
  carry (`b || d`) became a branch per digit on aarch64 (and every target but x86). Okkama now carries num-bigint
  0.4.8 in `okkama-rs/vendor/` with `|` in its add and subtract carries and four digits per addition step, until
  upstream takes the change (owner's decision). 04-bigint steady 205 → 118 ms with the same output; new micro
  cell `int-big-add` (eight additions of a 4096-bit integer per iteration).
- **The sweep skips pages with no live cell (#1114).** Big integers and payloads get page classes of their own,
  so a general page never holds Rust memory to release. Marking sets a byte per 4 KiB of the pages' span, and a
  general page whose bytes stay clear goes back whole without reading a cell; its free list is threaded when the
  allocator takes it. Owner pages are still swept eagerly, so every box drops in the collection that finds it
  dead. Under collector stress, pages that died whole are now poisoned too (before, empty pages escaped the
  poison). bench/gc sweep: tiny −94%, deep −60%, burst −35%, ownership −31% (bigint +8%, payload +4%); steady:
  ownership −10%, tiny −5.5%, deep and burst −2%; 10-app sweep 32.1 → 16.8 ms (steady −3.7%), 11-ownership
  −10%, 08-roles and 05-strings unchanged. Peak footprint: burst +4%, payload +1.6%, others unchanged.
- **Database column names take a keyed hash (#1103).** A result set's schema keyed its column names, which the
  server chooses, by the engine's unkeyed FastHasher: 1024 colliding names of 4096 bytes made a schema take 66 ms
  instead of 1.3 ms and every `row.get(name)` 63 µs. The schema now uses std's keyed RandomState (SipHash-1-3); a
  100-column schema costs ~0.5 µs more, lookups are slightly faster. A per-process seed would not have helped
  (`"id"` and `"id\0"` collide under every seed). FastHasher is documented for engine-assigned keys only and
  refuses text and byte keys in debug builds; every other FastMap/FastSet keys engine-assigned integers.
- **Small-int versions of pure int functions (#1113).** A synchronous function made only of int arithmetic and
  comparisons, moves, small constants, branches and returns (a receiver only passed on) is compiled as a small-int
  version: its ints are untagged machine words without tag checks or stack maps. A result outside −2^62..2^62−1, a
  divisor 0 or −1, or a big int argument restarts the call from its entry in the general version, which is
  compiled at the first restart; the function has no effects, so nothing observable repeats, and results,
  failures and traces are the general version's. Off under `--max-steps` and other budgets (a restart would count
  steps twice) and with `SPARROW_CORE_SMALL_INTS=0`. Micro A/B against #1112: baseline 2.14 → 0.85 ns (−60%),
  constructor −57%, successor −53%, compare −47%, int-small −40%, the rest within ±1% (int-big, recursion,
  method-call, for-loop, match); 01-arith steady 20.1 → 10.8 ms; Lcg.run's code 964 → 464 bytes. examples/ and
  t/ give the same output with the versions on and off under the ownership verifier (364 programs).
- **Objects that never leave a function are not made (#1112).** Two OIR passes: `inline` puts small callees that
  cannot fail (constructors, successors, accessors; branched ones without loops up to 64 instructions) into their
  callers, and `scalars` replaces plain objects (no destroy, no `once`, not in a region) that never leave the
  function by their fields, loop-carried ones included. Failure reports are unchanged (only callees that cannot
  fail are inlined); `--max-steps` counts an inlined callee's entry no more (owner's decision). Micro A/B against
  the previous step: successor 10.0 → 2.46 ns (−76%), constructor −58%, for-loop 47.0 → 16.1 ns (−66%);
  07-objects steady 8.4 → 5.4 ms (−36%); 10-app unchanged. examples/ and t/ give the same output with and without
  the passes under the ownership verifier (364 programs).
- **Cheaper int text and empty builders (#1111).** A small int becomes text through a stack buffer, without a Rust
  String per number; an empty builder (a filter that kept nothing) finishes as the shared empty array. Measured:
  10-app and 06-collections within noise (−2% to +0.5% over two seeds); the builder redesign that the audit's
  estimate needs is #1171 (postponed by the owner).
- **Closure calls through an entry word (#1110).** A closure carries its entry: its function's code when it takes
  the arguments alone, otherwise a second compilation of the body whose prologue reads the captures from the
  closure (made for each (function, captures) a compiled `fn.closure` names). A call is one load, a test and a call
  with the closure as a trailing argument, instead of resolving the function, comparing arities and loading the
  captures at every call site; async functions, natives and bodies over 400 instructions keep the general path.
  09-closures steady 27.3 → 21.0 ms (−23%); micro closure-call −15%, closure-create +5% (the entry word is written).
- **Fixes (2).** The ownership check refuses again a loop that overwrites a resource held in a block parameter
  while it may be in no region (a regression of #1093, #1138). An async main's interpreter stack obeys the memory
  budget, a worker spawned by an emulated worker is emulated too, and a worker's failure reads "RuntimeError:"
  once (#1141). Without aws-lc (the playground) ECDSA verification works through RustCrypto for P-256 and P-384
  with the same answers as aws-lc (#1142).
- **Fixes.** The playground refuses failureText offsets outside the report instead of trapping, recovers after a
  trapped call, places hover and definition as the language server does and completes the page's own std/
  modules (#1139). The fuzz differential mode reads the one exceptions list, `differ.py` fails when nothing was
  compared, and workers.spa runs its spawns (#1144). Blade's run and build no longer fail with status 2 on a symlink loop in an import or std tree: the
  walk skips a link back to a directory it is inside (#1140). An internal compiler error reads the same in
  `okkama check` and `okkama build`, with its prefix once; `sparrow` reports main's result outside 0..255 by the
  one rule `okkama run` uses (#1143). The listen-backlog test reads the queue's limit on macOS instead of counting
  peers (#1169).
- **Smaller binaries (#1109).** Release packages ship stripped binaries (re-signed on macOS) with a separate
  `-symbols.tar.gz` for crash addresses; the REPL's line editor, Markdown, TOML, Brotli, regex-syntax and SQLite's
  bundled C are optimised for size; the core reads the runtime tables from one module instead of a second copy.
  macOS okkama 22.8 → 20.1 MB stripped; Linux okkama 25.49 → 24.69 MB before stripping (stripping saves about
  3.9 MB more). One crypto provider and fancy-regex out of the binary wait in #1170.
- **Smaller machine code: one failure exit per function (#1108).** The calls of a function share one cold exit per
  inlined activation and handler, entered with the instruction's position from a two-instruction trampoline,
  instead of a copy of the trace-and-exit code after every call; failure reports are unchanged. Stack maps of a
  newly compiled function are spliced in at their place instead of sorting every map again. On 10-app: machine
  code 58 676 → 45 624 bytes (−22%), CLIF −14%, compile time ~14.9 → ~13.4 ms (−10%); micro A/B within noise
  (+0.3%).
- **Rare paths out of the hot layout (#1107, stage 2).** The failure blocks after every call, the allocation's
  refill, the first call of a callee not yet compiled, an array index out of bounds and the BigInt paths of integer
  operations are cold blocks now, placed after the hot code. Micro A/B against the previous step: recursion −11.9%,
  method-call −8.1%; int-big and the other controls unchanged.
- **One shared empty array, empty map and fieldless value (#1168, part of #1106; owner's decision).** `[]`, `[:]`
  and a value of a fieldless type without destroy, runtime role or Error role are one instance per representation
  or type, made once and kept by the heap; nothing observes the difference (no fields, no identity, no in-place
  writer). An extension of a session that would make a published type unshareable is refused. Micro A/B against
  the previous step: map-empty 39.37 → 7.33 ns (−81%; what remains is `size()` and the loop), match −9%; the rest
  within ±1.7%.
- **Small array literals and closures allocated inline (#1167, part of #1106).** Array literals of up to 16
  elements (byte arrays packed) and closures are allocated by the JIT's own allocator in the layouts the runtime
  writes, instead of a call into the runtime. Micro A/B against the previous step: closure-create 14.32 → 5.49 ns
  (−62%), array-literal 12.42 → 8.22 ns (−34%), map-reduce −5%, filter-map −4%; controls within ±0.6%.
- **Byte bit operations, `>>>`, `abs`, `sign`, `sqrt` and bit actions inline (#1166, part of #1106).** They ran
  through the runtime's shared path on every use; the JIT now does them in machine code when the operands allow it
  (bytes always, tagged-small ints, valid shift counts, a non-negative `sqrt`), and the rest keeps the exact path.
  Micro A/B against 0.6.6: byte 10.18 → 2.72 ns (−73%); controls within ±1.5%.
- **Float at native speed on the fast path (#1105).** The inline int→float and float→int conversions no longer
  call a safepoint (they allocate nothing; a collection is due only after an allocation, whose slow path is a
  safepoint). `+ − × ÷` check finiteness with one subtraction (`x − x`) instead of `fabs` and a constant, and their
  slow path is cold and never returns (a non-finite result always fails), with its failure blocks cold too, so the
  result stays in a float register; float→int converts with a bare saturating instruction after its range proof.
  Micro A/B against 0.6.6 (A1 B1 B2 A2, two layout seeds): float 9.09 → 3.40 ns (−63%); over 56 cells geomean
  −1.9% (−0.4% without float), no cell worse than +1.0%; 03-float steady 13.6 → 10.6 ms (−22%, Docker).

## [0.6.6] — 2026-11-27

0.6.6 brings Okkama to the browser: a playground on okkama-lang.github.io/playground/ checks, formats, explains
and runs programs with no server, on the compiler and the Sparrow runtime built for WebAssembly. Sparrow gains a
second executor, an interpreter, which also checks the JIT in every test run. Nothing in the language or the
public std changes.
- **The playground.** The compiler in wasm (`okkama-wasm`, #1078) answers `check`, `fmt`, tokens, AST, IR with
  pass selection and Sparrow assembly exactly as the CLI prints them, with hover, completion (std paths included),
  go to definition and signature help (#1115–#1119, #1128). The runtime in wasm (`sparrow-wasm`, #1125) runs
  programs and module tests on the interpreter under a playground profile: no files, sockets, processes or
  environment; clocks, randomness, digests and HMAC yes; workers emulated in the instance (#1127); output streamed
  in batches with its moments on a virtual timeline (#1134, #1136); requirements by reachability (#1135). 170 of
  the Bible's examples run there, giving the book's output.
- **Sparrow's interpreter.** A second executor behind one engine seam (`SPARROW_CORE_INTERPRET=1`): synchronous
  code (#1120), failure handlers (#1121), async bodies (#1122); conformance passes 1075/1075 on both engines.
  It is an oracle in the Wave, the gate, t/, okgen and fuzz (#1123), and found a JIT trace defect (#1132).
- **Sparrow without the JIT and the host.** Features `jit` and `host`, a clock module and a wasm32-clean build
  (#1124); a 32-bit run on i686 (#1131); map keys walked without recursion (#1130); one rule for budget polling
  across engines (#1129); pure natives classified as pure (#1133).
- **Speed.** The JIT path is unchanged by the interpreter: per-change micro A/B −0.2% (#1120), +0.3% on async
  cells (#1122), −0.6% on map cells (#1130); no release-wide A/B was run for this release.

### Added
- **Workers run in the playground (#1127, the owner's decision).** Without the host (and so in sparrow-wasm),
  `spawn` of a synchronous action and std's `ParallelMapped` run the worker in the same instance, on a runtime of
  its own: the same program with fresh globals, only values crossing by the process workers' codec, its output
  passed on whole before its result, its failure as text, budgets per worker; one valid order where process
  workers are nondeterministic (each finishes at its spawn). `system_cpu_count` is 1 there. The playground's
  refusal of workers is gone. Programs with two workers, worker output, a failing worker, a bound action and a
  parallel map give the CLI's output (whose workers are processes, unchanged).
- **The playground's output comes in batches, handed over at the budget polls (#1136).** A streamed run joins a
  stream's writes within a 16 ms window into one chunk (`window` in the request; 0 keeps a chunk per write) and
  hands it over at the next budget poll, every 65 536 steps (a few milliseconds in wasm), so nothing waits while a
  program computes: 60 000 lines arrive in 11 chunks instead of 120 000, the run three times faster. `version()`
  carries a `stopped` text for a run the user stops ("Execution stopped", wording awaiting the owner); `interrupted`
  stays the watchdog's.
- **The playground runs a module's tests (#1127).** sparrow-wasm's `test` runs an SPB built with tests as `okkama run
  -t` does, on the interpreter under the playground's profile, the report streamed a line at a time through the
  same output sink, with the CLI's exit status (0, 1, or 4 when the tests cannot run). The Bible's 13 test examples
  and 25 std modules' tests give `okkama run -t`'s report byte for byte (its documentation-example lines aside).
  Digests, HMAC, HKDF, named UUIDs and checksums are checked in the profile, against the CLI and in wasm (Node
  smoke test). CLDR on demand was done in #1125; workers and the resumable scheduler await the owner.
- **The playground streams a run's output, and warns only about what a run can reach (#1134, #1135).**
  sparrow-wasm's `run` takes an optional output sink: every write reaches it as a chunk `{stream, text, t}` while
  the program runs, so the page shows output as it comes and keeps what a run it stops had printed (a Node smoke
  test stops a spinning worker and finds its line). `version()` carries the profile's texts (`interrupted`, the
  budget lines) for the page to print. `requirements` names the refused natives a run can reach from `main` (or
  the tests of a test build) over the call graph (`sparrow_core::reach`: direct calls, closures, constants, cap
  fields, built objects and the role methods that can be called on them), not every native the imports declare,
  which stay in `declared`; over examples/ every run that stopped at a refused native stopped at a named one.
- **The playground runs programs (#1125, sixth part of #1079).** A new crate `sparrow-wasm` (cdylib, wasm-bindgen)
  is Sparrow without the JIT and the host: it runs the SPB that okkama-wasm's new `build` makes on the interpreter
  under `Limits::playground()`, with standard input from the request and every write to stdout and stderr marked
  with its moment on the virtual timeline (a sleep shows as time between pieces and is not waited for). The
  playground's profile (`sparrow_core::budget::PLAYGROUND`) is data, not a build flag: clocks and secure
  randomness are allowed, standard input reads the buffer, files, sockets, processes, workers, the environment and
  the terminal are refused as "Native X is not available in the playground" (natively too under the same limits),
  and so are collation and X.509, whose providers are not in the module; budgets 5·10⁷ steps, 256 MiB of the
  runtime's heap, 1 MiB of output. `requirements(spb)` names before a run what the profile refuses and the data
  files to `provide`: the CLDR tables leave the module (okkama-runtime-core feature `cldr`, on in every native
  build) and come only to a program that reads CLDR. okkama-wasm's `failureText` draws an uncaught failure's place
  and stack in the sources as `okkama run` does: the stack renderer moved from the CLI to
  `okkama_compiler::commands::trace`, `Uncaught` and the exit-status rule (`main_outcome`) to
  okkama-runtime-core. The `secure_*` randomness natives moved into a pure provider of their own.
  `okkama-cli/tests/playground_run.rs` runs the Bible's and the Book's examples on both sides: the 160 the profile
  admits (8 of them failing, with stacks) give the CLI's stdout, stderr and exit status byte for byte. CI builds
  the module alone, checks it within 2.0 MB gzip (1,854,972 bytes gzip of 3,749,216) and runs a Node smoke test of the two modules.
- **The compiler builds for WebAssembly, for the playground (#1078).** A new crate `okkama-wasm` (cdylib,
  wasm-bindgen) answers `check`, `fmt`, `tokens`, `ast`, `ir` (with `passes`/`after`), `spa` (the Sparrow
  assembly of the built SPB), `hover`, `complete`, `definition` and `signature` as JSON, over the repository's
  std embedded read-only (499 modules, 6.0 MB); nothing runs. Each command answers the CLI's own standard
  output, standard error and exit status, and each diagnostic its file, kind, message, text, byte span and
  editor range. The text comes from a new `okkama_compiler::commands` module that the CLI and its conformance
  adapter now use too, so a diagnostic is rendered in one place. okkama-runtime-core's native providers and
  the libraries only they need (libc, the C zstd, Brotli, miniz, host cryptography) are behind its default
  feature `native`, which the compiler leaves off. The release wasm after `wasm-bindgen` is 9.6 MB, 2.4 MB
  gzip, 1.7 MB brotli. `okkama-cli/tests/playground.rs` compares `okkama check` and `okkama fmt` with the
  playground on t/, the Bible's rejected examples and std modules, byte for byte. The CLI's output and the SPB
  it builds are unchanged (2220 corpus files; 1549 SPB byte-identical).
- **The playground completes `std.…` paths like the language server (#1115).** Completion of std paths reads a
  std tree (`okkama_compiler::ide::StdTree`): the std directory for `okkama lsp` (`DiskStd`, with the editor's
  unsaved texts) and the bundled std for the playground, whose page files under `std/` come first. The index of
  whole paths is cached by the tree's stamp. `okkama-cli/tests/playground.rs` compares the playground's
  completion with `okkama lsp`'s, item for item and in the editor's order.
- **The playground keeps a panic's message and lists the IR passes (#1118).** okkama-wasm keeps the message and
  location of a compiler panic, which a wasm trap loses, for a new export `lastPanic()`; `version()` names the IR
  passes in their order (`lowering::PASSES`), so the page no longer reads them from an error.
- **Sparrow's interpreter runs async bodies (#1122, third part of #1079).** An async body's registers are its
  Future's heap frame: a suspension writes the resume point and leaves, a resumption executes the suspending
  instruction again, and `await`, `await.take`, `region.settle*` and `resource.settle*` call the JIT's helpers;
  every resumption is a step, as every entry of the JIT's body. The interpreter's runtime loads without the
  pointer-free proofs, so a suspended frame traces every register of a traced kind, and entries from Rust nest
  at most 200 deep on wasm32 (a stack overflow, not a trap). The tests that waited for it (tasks, async destroys,
  selection, all_futures, future inputs, timers, payloads) run on the interpreter in the build without the JIT,
  and `tests/mnemonics/async.spa` makes the coverage test hold every one of the 142 mnemonics. The design's §6.4
  hypothesis was confirmed: the JIT recorded an async body twice in a trace when a failure unwound through a
  suspended `region.settle_unwind`, because it keyed the activation by its machine frame pointer, which differs
  after a resumption; it now keys an async body by its heap frame, as the interpreter does. With nothing left
  unexplained, the async line leaves `interp-exceptions.txt` and the Wave's `sparrow-interp` branch and the gate's
  interpreter step are blocking. `differ.py` runs the programs of one directory one after another (examples/fs
  share files).
- **The interpreter is an oracle in the test runs (#1123, fourth part of #1079).** t/ has the configurations
  `sparrow-interp` and `sparrow-interp-gc-stress` (four times the timeout); the Wave's conformance-and-corpora
  matrix has a `sparrow-interp` branch (conformance with `SPARROW_CORE_INTERPRET=1`, t/ on the JIT and both
  interpreter configurations, bench/micro, examples, the Bible's examples, and `differ.py` on examples), report-only
  until its first green run; the gate has an informative "interpreter" step with the same three. A difference
  from the JIT is a defect unless `okkama-rs/tools/engines/interp-exceptions.txt` explains it, each line with
  its reason and ticket: async bodies (#1122), a stack overflow reached on both, a memory budget run out on either
  side, the JIT's compile limits (design §6.3). `okkama-rs/tools/engines/differ.py` compares programs without
  expectations byte for byte (`run`) and explains an interpreter conformance run (`ocs`); t/run.py reports an
  explained interpreter run as skipped with its reason. `tools/gen/okgen.py --engines sparrow,sparrow-interp`
  compares generated programs on both engines, and `tools/gen/mutants.sh` has a seeded JIT defect (the inline
  multiplication) that the mutated build's own interpreter finds. The fuzz `exec` target has a differential
  mode, `OKKAMA_FUZZ_DIFFERENTIAL=1`. LLM-GUIDE §9 has the three runs (interpreter, plain unoptimized JIT,
  JIT) that locate a disagreement. Local results: conformance on the interpreter 986 of 1075 cases pass, the 89
  others async refusals, none unexplained; t/ (142 files, 50972 checks) identical on the JIT and both
  interpreter configurations but 3 async files; examples 211 identical, 52 async, none different.
- **Sparrow's interpreter runs failure handlers (#1121, second part of #1079).** A failure follows the JIT's
  status protocol: each activation it reaches is recorded once, at the instruction it reached, and the first
  handler covering that instruction takes it (the activations above it left, the handler's edge moves taken,
  a step when the edge goes back, the failure in the handler's register); `catch` matches through `rt_catch`.
  Cleanups on the failure path (`region.unwind`, `resource.unwind`, destroys) are the program's own code, as
  under the JIT. `sparrow_core::observe` runs one SPB on either engine (`Engine::Jit`, `Engine::Interpreter`)
  with standard output and, now, standard error captured apart (`okkama_runtime_core::stdout::capture_streams`;
  `stderr_write` goes through `stdout::write_error`). `okkama-cli/tests/differential.rs` compares the two engines
  in one process on t/, sixteen examples of the Bible and the Book, conformance's run-time failures and five step
  budgets: result, uncaught report as a structure, both streams. `sparrow-core/tests/mnemonics/` and the
  SparrowBook's programs execute every synchronous mnemonic on both engines (checked by a test). Results: t/
  139 of 142, examples 211 of 263, conformance failures 55 of 58 give the JIT's output (the rest async,
  refused), also under GC stress; bench/micro `check.py` passes 621 of 773 programs on the interpreter (128
  async, 24 failing in the cage on both).
- **Sparrow runs synchronous programs without the JIT: `SPARROW_CORE_INTERPRET=1` (#1120, first part of #1079).**
  The interpreter (`sparrow-core/src/interp.rs`) is a mode of the same runtime: heap, collector, `ops`, failures,
  regions, natives, intrinsics and budgets are shared, and every instruction the JIT runs through a helper calls
  that helper (the `SPARROW_CORE_PLAIN` path without Cranelift); 48 instructions have branches of their own
  (scalars, objects, variants, arrays, calls of every kind, closures, roles, caps, control) with the emitter's
  failure texts, now in one place (`texts.rs`). Frames live on a register stack, not the Rust stack, and the
  collector roots every register by its kind. Every entry from Rust into Okkama code (a synchronous entry, a
  closure's helper, an async body, an intrinsic's callback, a destroy, `Error.text`) goes through one seam,
  `Runtime::invoke`/`Runtime::resume`, which reads the published code first as before. Steps, the stack limit
  and traces follow the JIT's rules, so a budget stops both at the same point and a failure reports the same
  sites. Failure handlers (#1121) and async bodies (#1122) are not run yet: a failure a handler would catch, or
  an async body, stops the run with "… is not supported by the interpreter yet". Results: t/ 135 of 142 files
  and examples 133 of 263 give the JIT's output and exit code (the rest refused, none different), under
  `SPARROW_CORE_GC_STRESS=1` too; bench/micro `check.py` passes 560 of 773 programs on the interpreter (the others
  refused, or failing in the cage on both). With the switch off, the output of every corpus is unchanged.
- **Sparrow builds without the JIT and the host, for WebAssembly (#1124, part of #1079).** sparrow-core has two
  default features: `jit` (Cranelift, `jit.rs`, `code_memory.rs`) and `host` (Tokio, files, sockets, DNS, TLS,
  SQLite, processes and process workers, the environment). Without them Sparrow is its interpreter and the pure
  native providers, and `cargo check -p sparrow-core --no-default-features --target wasm32-unknown-unknown`
  passes (Wave part `wasm`, CI job "Playground wasm"). okkama-runtime-core's `native` is now `providers`
  (text, numbers, Unicode, formats, JSON splitting, time zones, CLDR, DEFLATE, UUIDs), `crypto` (digests),
  `host`, `zstd` and `brotli`; okkama-native keeps aws-lc (RSA, X.509, the ECDSA verification fast path)
  behind its default feature `aws-lc`, and on wasm32 takes randomness from the JavaScript host. A new module
  `sparrow_core::clock` gives the timers and the time natives their clocks: the system's natively, a virtual
  timeline on wasm32, where the scheduler moves time to the next timer instead of waiting for it. The
  scheduler's wait has three bodies: Tokio with the host, a sleep on a condition variable natively without it,
  that skip on wasm32. Without the host a native neither runtime provides is unsupported rather than routed to a
  refusal, a zstd or Brotli codec is refused as unsupported, and a worker spawn is refused as without a worker
  command; where a panic aborts, a sort that a budget stops is a merge sort that can stop; budget arithmetic is in
  `i64` on every target. `cargo test -p sparrow-core --no-default-features` passes natively, with the interpreter
  as the only engine (the tests that need an async body or a failure handler wait for #1122/#1121). The default
  build is unchanged: `cargo tree -e features` of okkama-cli and sparrow-cli differs only by the new feature
  names, and every corpus gives the same exit status, standard output and standard error byte for byte as before (t/ 142 programs, examples 333, std -t 125 modules, conformance 1075 cases, in the cage), with byte-identical SPB (2121 files, 1380 built).

### Changed
- **The polling of a runtime is fixed at its first run, for both engines (#1129).** Whether code polls the fuel
  cell (a step, memory or interrupt budget is set) was compiled into each function by the JIT when it compiled
  it, and read at every step by the interpreter, so an embedder that set a budget on a runtime after its first run
  (a session's later cell) got two answers. Now the runtime fixes it at its first run (`Budget::polled`), the
  JIT compiles it and the interpreter and the sorting intrinsics read it, and a later run that would turn polling
  on or off is refused ("… set the budgets before the first run"); other budget values may change. No command
  line path changes budgets between runs. `bench/micro/toolchain.sh` fetches the lock's crates into the
  `okkama-cargo-registry` volume (`cargo fetch --locked`) before its offline build, and names the step that
  failed (exit 3 for the fetch, 4 for the build).
- **Diagnostics name an imported file relative to the current directory (#1119).** `okkama check`, `build`,
  `run`, `ir` and every other command that loads imports named a file they found through an import by its absolute path, while the
  file given on the command line kept its spelling: `okkama check 19-cycle-rejected.ok` in the Bible's examples
  printed `/…/examples/cycle/customers.ok:3:1: …`. A found file is now named relative to the current directory
  when it is under it, and by its path otherwise (`cycle/customers.ok:3:1: …`), the rule run-time traces already
  followed; one function, `okkama_compiler::source::display_name`, serves both. The language server's copy of an
  imported file's error on the importer names the file the same way from the importer's directory
  (`sub/lib.ok:7: …`; it printed the bare file name). The playground's names are already relative to its root.
  No expected output changes: the Bible's build script, t/ and conformance did not compare absolute paths.
- **No compiler path reaches a file system or a clock on wasm32 (#1116).** The standard-library documentation
  gate takes file identity from the loader (`ModuleLoader::identity`; the CLI's resolves the file system's)
  instead of canonicalizing, the development switches `OKKAMA_PROFILE_REGISTERS`, `OKKAMA_DUMP_INVALID_IR` and
  `OKKAMA_OWNERSHIP_REPORT` use the clock and file writes of a new `okkama_compiler::host` module, which a wasm32
  build compiles inert, `ModuleDoc::load` (a file read) moved into `okkama man`, and okkama-devtrace compiles out
  on wasm32 as in a release build. A test holds every other source file of the compiler off file-system, clock
  and process calls.

### Fixed
- **A deny flag refuses only real host access (#1133).** The natives that compute without the host were counted as
  host access, so `--deny env`, `--deny net` or a restricted embedding refused them: standard input's line buffers
  (`input_state`, was Terminal), IP address text (`net` `ip_*`, was Net), PostgreSQL result pages (`pg_page*`, was
  Net), the date-times of a named zone (`timezone_local_*`, was Env) and what the build is (`system_platform`,
  `system_architecture`, `system_byte_order`, was Env). They are pure in Sparrow's permission groups and in the
  compiler's companion catalogue alike (23 natives), and the playground profile no longer lists them as exceptions.
- **The editor keeps its answers while an import or a std path is being typed (#1128).** The language server and
  the playground answered hover, completion and definition from the last text that parsed, so a text that parsed
  but did not resolve (`std.coll` half typed) cost every symbol in the language server: completion after `bottle.`
  offered nothing. Both now answer from the last inspection that was analysed (`ide::Answering`, one rule for both);
  the unresolved text's diagnostics are still shown. The Bible's example check compares the CLI's own names of
  imported files, without rewriting them.
- **Completion showed a successor action's result with two carets (#1117).** After `bottle.`, `open` had the
  detail `() is ^^Bottle` in the language server and the playground; it is `() is ^Bottle`, as declared.
- **A session on the interpreter refused every extension (#1122).** The interpreter's runtime loads without the
  pointer-free proofs, its extension loaded with them, and the published-prefix check saw every function's
  metadata changed ("the extension changes published function metadata"): the REPL with
  `SPARROW_CORE_INTERPRET=1` and the session tests of the build without the JIT failed. An extension now loads as
  its runtime did. The interpreter's t/ run under GC stress gets ten times the timeout instead of four:
  t/gen/persistence/04–07 ran out of it on the Wave's debug adapter.
- **A map key's depth no longer uses the machine stack (#1130).** Checking that a value object can key a map,
  building its key, comparing two keys, sizing one and dropping it each recursed once per level of nested value
  objects; a key nested deeper than the stack (about 1 MiB on wasm32) would have crashed the run. Each now walks
  the levels on a stack of its own, with the same results (checked against the recursive definitions on keys of
  every kind), and a key 100 000 levels deep works on a 1 MiB stack, also without the JIT. The 14 map cells of the micro A/B are within noise (geomean −0.6%, every cell within ±7%).
- **Sparrow on 32-bit targets (#1131).** Sparrow's suite without default features runs on i686, the pointer width
  of wasm32 (in the Wave's `wasm` part, a static musl build on the x86_64 runner). It found that the VM thread
  reserved 1 GiB of stack on every target, so a second run at once could not start in a 32-bit address space:
  32-bit targets reserve 128 MiB. A session runtime on the interpreter refused every extension ("the extension
  changes published function metadata"): the extension's functions kept the pointer-free proofs its runtime had
  dropped (#1122); they drop them too now.

## [0.6.5] — 2026-11-27

0.6.5 closes the findings of the three internals books (Codex Gigas, Malleus, Clavicula) and of fuzzing, moves
the project to trunk-based branches, and makes the micro A/B trustworthy. Nothing in the language or the public
std changes.
- **Crashes and wrong results fixed in Sparrow.** A verified program could read the stub of `undef`, from a
  register (#1069) or from an object field (#1076); a closure over more than 8 parameters died at `call.fn`
  (#1074); a function holding `unreachable` could not be compiled (#1072); crafted SPB could raise an intrinsic
  error with its payload mixed up (#1090).
- **Leaks fixed in lowering.** A resource returned through nested scopes could be lost by a failing outer cleanup
  (#1073); a discarded closure or cap-field result that is a new resource was never destroyed (#1099); a
  discarded Future of a bound async action never released its argument (#1102).
- **The compiler refuses earlier and says why.** A damaged runtime intrinsic (#1088) and a native declaration
  unlike the runtime's table (#1098) are diagnostics instead of internal errors or codegen failures; the IR
  verifier checks caps, `worker.bind` and `worker.spawn` (#1071); codegen is deterministic for nested anonymous
  actions (#1077); the ownership check agrees with lowering's model in debug builds (#1093).
- **Blade.** `blade run` rebuilds when the sources, the toolchain, its std, the import directories or the
  compiler switches change (#1040, #1080, #1087); `blade new` no longer overwrites a project (#1039); a lock
  change is reported (#1096); `blade install` is gone (#1040).
- **Format.** SPB 18 (#1061); the IR text header is `oir 2 high` (#1043).
- **Tooling and CI.** One environment-switch rule and implementation (#1067, #1095); fuzz coverage for every
  target and fuzzing of programs importing std (#1050, #1091); debug tests and the tooling's Python tests in
  CI and the Wave (#1100, #1092); micro toolchains built as the packages are, with the runtime binary's own
  layout measured (#1025, #1085, #1086, #933).
- **Branches.** `main` is the source of releases and changes only through pull requests; a merge into `develop`
  publishes the nightly `okkama-nightly-YYYY-MM-DD`.
- **Speed.** Micro A/B against 0.6.4 (`okkama-docs/benchmarks/reports/2026-11-27-v0.6.5/micro.html`): −1.0% over
  all 75 programs, every reliable pair within the noise band; the async "slowdown" of 0.6.4's report was devtrace
  in its candidate toolchain (#1025).

### Fixed
- **A discarded Future of a bound async action's call never released the fresh argument it owned (#1102).** A
  Future is lazy, so a discarded one runs nothing (Bible §20.1), but it owns the fresh arguments of its call
  (#587). For a direct call (`job.take(Res(n: 1));`) lowering tracks the Future in its scope, which releases them
  when the scope ends. A call of a bound async action (`let t is async (Res) is int = job.take; t(Res(n: 2));`)
  returned a Future no region tracked, so `Res(n: 2)` was never destroyed. Async cap fields and async anonymous
  closures do not exist, so this was the only case. That Future is now tracked like a direct call's. Awaited at
  once, it follows #932: no track on the normal path, the await's landing block tracks it on failure or
  cancellation. When the bound action's closure is not visible in the function (a parameter of type
  `async (…) is R`), it counts as a runtime driver, and the track follows the take. Corpus SPB changes in 34 of
  2279 programs (std net/mail/http/web/fs and the examples and micro programs using them). Un-awaited Futures,
  spawned ones mostly, are now tracked, and awaited ones gain the landing block.
- **CI: the debug-only checks ran only in the nightly gate, after the merge (#1100).** The Wave and CI test in the
  `gate` profile, where `debug_assertions` are off, so the ownership linearity check that always runs in debug
  builds first failed on #1093 in the nightly after the merge into develop. The Wave's test matrix has a `debug`
  part and CI a job "Tests (debug)": `cargo test --locked --no-fail-fast -p okkama-compiler -p okkama-cli` in
  the dev profile, each with its own cache (`wave-debug`, `tests-debug`), with line tables only for debug info
  (some seventy linked test binaries would fill the runner's disk otherwise).
- **okkama-cli tests ran std-importing programs against whatever std the binary found (#1101).** `okkama` finds
  the repository's std by itself only when it runs from `okkama-rs/target`; built into another
  `CARGO_TARGET_DIR`, `tests/traces.rs` failed with `Import "async/event" not found`, and five other files
  (handlers, helpers, jit_accessors, jit_inline, nested) ran against an installed std, if any. Every okkama-cli
  test file now starts the binary through one helper, `tests/tree/mod.rs` (`tree::okkama()` sets
  `OKKAMA_STDLIB_DIR` to the tree's std; `tree::OKKAMA` and `tree::std_dir()` for a test that starts it from
  another program) instead of a std path spelled in each file; a test in `cli.rs` refuses a file that names
  the binary otherwise. The Bible's §19 "The lock and sync" (EN, RU) shows the `… in blade.lock` report line of
  #1096 and what "dependencies are up to date" means.
- **A discarded closure or cap-field result that is a new resource was never destroyed (#1099).** Lowering
  tracked the result of a method, function or role call in its scope, but not of a closure call (`f()`) or a cap
  field (`view::fresh`). When such a call made a resource and nothing took it (no `let`, no action adopting it,
  not returned), its `destroy` never ran. The ownership linearity check refused such programs in debug builds.
  Such a result is now tracked like any call's and destroyed when its scope ends, sync or async. A result the
  ownership census finds is no new identity stays untracked, as before: a cap field reading its owner's field, or
  a closure returning its argument. A Future from an async closure call keeps its own rules. Corpus SPB changes
  only in the HTTP/web stack (14 of 2279 programs): `ClientResponse::Exchange.history` wraps the hops array in a
  new `Sequencing` adapter on each read, so its 34 call sites now track that adapter.
- **Compiler: a native declaration unlike the runtime's native table passed lowering and failed codegen
  (#1098).** The fuzzer mutated `std/runtime/time_zone.ok` so that `timezone_local_candidates` took a `bool` and
  returned `rat` where the table has `int`. Lowering gave it the table's symbol
  (`runtime/time_zone@1::timezone_local_candidates/8`). Codegen then refused its own SPB, because the verifier
  checks every native against the table. Lowering now checks the same at the declaration (`lowering/natives.rs`):
  parameters, result and `native async` must match. Example: `Native "timezone_local_candidates" does not match
  runtime/time_zone@1::timezone_local_candidates/8 of the runtime, which is (string, int, int, int, int, int, int,
  int) -> int`. A symbol the table does not name (another module, major version or arity) is still left to the
  runtime, as the verifier leaves it, and the run refuses it. std is unchanged: every `std/runtime` module
  generates. Two sweeps checked the result. Of 16656 type and `async` mutants of std/runtime's natives, without the
  check 14751 failed codegen and now none do. The fuzz run's exec and analyze corpora (5581 inputs), linked
  against std, all link and generate or are refused before codegen. The crash input is a regression in
  `okkama-rs/fuzz/regressions/exec/`.
- **devtrace: `OKKAMA_DEV` of whitespace only turned devtrace on with no categories (#1094).** Since the
  environment switches share one rule (#1067), `OKKAMA_DEV=" "` was a set, non-off value, so `finish` wrote
  `summary.txt`, `counters.json` and a stderr summary of nothing. A category list that is empty after trimming
  (`" "`, `" , "`, a value that is not UTF-8) is off again, as in 0.6.4; the off words of the switch rule stay off.
- **Six copies of the environment-switch rule (#1095).** `env_switch.rs` lived in okkama-cli, okkama-compiler,
  okkama-devtrace, okkama-runtime-core, sparrow-cli and sparrow-core, and nothing checked that they agreed. There
  is one implementation now, `okkama_devtrace::env_switch` (`enabled`, `enabled_or`, `bytes`, `no_color` and their
  `value_*` forms): devtrace is the one crate below all six and has no dependencies, and the module is the same in
  a release build. okkama-compiler and sparrow-core re-export it under their old paths; okkama-runtime-core, whose
  only switch is read by a test, takes it as a dev-dependency. Every call site reads its switch as before; the
  default-on ones are pinned by tests: `OKKAMA_TRACE` under `okkama run`, `okkama exec` and `sparrow run`, and
  `SPARROW_CORE_POINTER_FREE` and `SPARROW_CORE_INT_RANGE` at load.
- **Blade: `blade update` said "dependencies are up to date" when only `blade.lock` changed (#1096).** The report
  compared the new lock with `pkg/` only. When `pkg/` already held a moved tag's new commit and the lock still had
  the old one (a checkout of `blade.lock`), the update rewrote the lock silently. A change of the lock that `pkg/`
  already has is now reported as the same change `in blade.lock`, for example
  `~ json 1.0.0 (tag moved: b91931b56b -> 479dd466b6) in blade.lock`, or `+ json 1.0.0 in blade.lock` for a lock
  written again; "up to date" means that neither `pkg/` nor the lock changes.
- **Messages (#1097).** The SPB verifier refuses `bits rotl`/`rotr` without a count with "a rotation needs a
  count", as the OIR verifier does (#1070), instead of the text for the opposite mistake. The analysis-budget
  refusal prints the bytes it computed (`N blocks × M registers need B bytes for three register sets per block,
  over 67108864`): since #1069 the bytes do not follow from the two counts. A runtime that cannot be built before
  `main` runs (a malformed `SPARROW_CORE_CODE_SHIFT`, an intrinsic's contract) is a load error with the launcher's
  prefix (`okkama:` under `okkama run` and `okkama exec`, `sparrow:` under `sparrow run`); the exit code stays 1.
  okkama-native's comments name the one test that uses `unsafe` (#1026's `drop_in_place`).
- **Debug builds refused correct programs with "ownership linearity … may be in no region" (#1093, a regression
  of #1073).** The check took every call result of a type with its own `destroy` for a new resource. A cap field
  that returns its owner's field, or a closure that returns its argument, hands back an identity someone else
  owns, and a worker entry hands the receiver it rebuilds to the action, which adopts it. The check now asks the
  ownership census which call results are new identities, as the census and the `statics` pass do. A call whose
  callee adopts a parameter owns the fresh argument, on the call's failure path too, and a resource passed to a
  block parameter moves there. Packaged releases never run the check, so only debug builds and
  `OKKAMA_VERIFY_OWNERSHIP=1` were affected. What #1073 refuses is still refused: a resource no region owns, one
  a loop makes again while the one before is unowned, a region entered while open.
- **`OKKAMA_IR_PASSES=statics` left an emptied region open on a failure path (#1093).** Without the `regions`
  pass after it, the `statics` pass left the region of the resources it made static in place, and a failing
  `destroy` went to the outer handler past that region's close. The region was empty, so nothing leaked, but the
  check refused the module. The pass now removes the regions it empties. The default passes (`all`) build the
  same code as before.
- **An internal compiler error said "internal compiler error: internal compiler error:" (#1093).** The message of
  a `LoweringError::Internal` is now the bare text. The CLI, `okkama check` and doctests name the kind once.
- **Sparrow: an intrinsic's error case in the layout before #290 loaded and was raised with its fields mixed up
  (#1090).** The load-time contract still accepted an error enum written as one `[$tag, $0_x: array…]` object.
  The runtime raised such an object by filling the payload arrays, and with a payload the runtime does not have,
  the arrays stayed empty. The compiler has not emitted that layout since #290, so only crafted SPB had it. A
  crafted `Atomic.value` whose `AtomicClosed.closed` declares `x is int` loaded, and the program then read `x` as
  0: the tag, not a payload. The verifier still types every field read, so the run read the tag word and no
  foreign memory. An error case is now only the object of its own
  payload, with exactly the fields the runtime raises it with, in count and kinds. Anything else is refused at
  load with the intrinsic and both payloads named: `Sparrow @Atomic<int>.value (okkama.atomic.Atomic.value):
  intrinsic contract: related object 0 throws AtomicClosed with payload [], but it declares [x I]`. The legacy
  raise paths are gone (`intrinsics::raised`, runtime-core's unused `raised_fields`). Compiled programs load as
  before: source with such a case was already refused, with a vaguer message.
- **Fuzz `exec` ran no program that imports std (#1091).** The target now links against the repository's std
  tree. Each module is read and parsed once per process (`support/linking.rs`, `StdTree`), and only plain std
  module names resolve: no `..`, absolute or empty segments. std's async intrinsics (Atomic, Channel, Barrier …)
  now run under the unchanged budgets: 1M steps, 64 MiB, 4 KiB of output, no host natives. A program that reaches
  the environment, files, the network, processes or the clocks fails at that native. The target's whole logic
  (`linking::run`) is shared with `tests/fuzz_lowering.rs`, which runs an Atomic and a Channel program to 42 and
  checks that the environment stays refused.
- **CI: the tooling's Python tests ran in no workflow (#1092).** `tools/test-python.sh` runs every tracked
  `test_*.py` as a script from the repository root: the fuzz orchestration, the t/ generator, the ownership
  oracle, the micro harness and the conformance runner (9 files, about 17 s, no toolchain). It runs in the CI job
  "Tool tests" on every push and pull request, and in the Wave's maps job. A new `test_*.py` needs no workflow
  edit.
- **Compiler: a module whose runtime intrinsic it could not lower ended in an internal compiler error (#1088).**
  The module of a runtime intrinsic (`async/barrier`, `async/channel`, `async/timeout` …) is source like any
  other, and the fuzzer found `std/async/barrier.ok` with its `BrokenBarrier` enum commented out. Lowering assumed
  the shape the runtime needs. Each mismatch is now a semantic error at the intrinsic's declaration. The error
  enum the intrinsic throws must exist, be an error enum without type parameters and have the thrown case first.
  A result object (`Sending<T>`) must exist with the receiver's number of type parameters; before, a mismatch
  lowered silently into another instance. A runtime helper's field, cap field and action (`Within.outcome` reads
  `limit::Span::seconds` and calls `clock.wait`) must exist. Example: `Runtime intrinsic "Barrier.wait" throws
  BrokenBarrier.broken: its module must declare BrokenBarrier as an error enum without type parameters whose first
  case is broken`. The eleven intrinsic modules of std lower as before. A sweep over them made 653 mutants, each
  lowered in production and in test mode. It deleted each declaration and member, rotated enum cases, dropped
  `is Error`, and changed payloads, field types and type parameters. None ends in an internal error.
- **Fuzz `exec`: codegen was handed unlinked OIR (#1089).** `lowering::lower_program` keeps a module's imports
  unresolved by contract, and codegen refuses such a module ("imports must be resolved before codegen", pinned by
  `codegen.rs`). So an import nothing used (`import "b";`) verified and then failed the target's `expect`. The
  target now links the source as `okkama build` does, with no module to import (`support/linking.rs`). An import
  is refused by the loader, and whatever linking accepts, codegen must generate.
- **Fuzz: no coverage report for `spb` and `exec` (#1050).** Their coverage replay aborted at start-up with an
  AddressSanitizer odr-violation on SQLite's `aiOff`. Nothing is linked twice. The amalgamation that sparrow-core
  bundles has two function-local `static const aiOff[]` tables, FTS3's and FTS5's copies of one case-folding
  routine. Their contents are identical, so they sit at one address, and ASan reports that one global as
  registered twice. `cargo fuzz run` starts every target with `detect_odr_violation=0`, but cargo-fuzz leaves it
  out of the coverage replay. `tools/fuzz/coverage.sh` now replays the same way and keeps the caller's other
  `ASAN_OPTIONS`.
- **Fuzz: past findings are kept as regressions.** `okkama-rs/fuzz/regressions/<target>/` holds the crash inputs
  of #1088 and #1089. `run.sh` adds them to the target's corpus, and okkama-compiler's `tests/fuzz_lowering.rs`
  replays them through the `analyze` and `exec` logic.
- **Micro A/B: the layout of the runtime binary itself was not measured (#1086).** `bench/micro/toolchain.sh` builds a
  micro toolchain as the packages are and, with a `LAYOUT_SEED`, links it with rust-lld `--shuffle-sections` (the
  same code, another function order). `report.py` gives every cell of a version run on several builds the spread of
  the per-binary medians and widens its noise band to twice that; a campaign whose toolchain has devtrace is
  incompatible in the report too (#1025).
- **Micro harness: the first clock read of `finish` was compiled inside the timed interval (#1085).** The interval
  ends in `Measurement.elapsed_since`, which `start()` now runs once before it reads the start instant. The constant
  left in the interval falls from 1.25 to 0.38 ms on baseline without inlining and from 1.40 to 0.51 ms on
  async-await (N=25k/100k slopes). The suite hash changes, so earlier campaigns compare with no later one.
- **Micro A/B: a toolchain built without `--cfg okkama_release` was compared as a release one (#1025).** The
  0.6.4 report's async slowdown (4–6%) was not a commit between 7fb98e01f and 29c3dc84a: the rc2 micro toolchain
  kept devtrace, whose gates in the Future, await and allocation helpers cost async programs 2–5%; release builds
  of both commits are within ±1.6%. `bench/micro/run.py` now records `toolchain.devtrace`, warns, and refuses to
  compare a campaign whose toolchain has it; the README says how to build a micro toolchain.
- **Sparrow: a verified function holding `unreachable` could not be compiled (#1072).** `unreachable` (opcode
  145) assembles, verifies and is what codegen maps `TermKind::Unreachable` to, but the JIT had no arm for it,
  so any function containing it failed with "unreachable is not supported by sparrow-core yet", reached or not.
  It now compiles as a trap: if control does get there, the program fails with "Unreachable code reached", a
  program error as `trap` makes, which a handler catches. The compiler does not emit it (`ir/cfg.rs` removes
  unreachable blocks): no SPB of std, t/, examples, conformance or bench/micro contains it.
- **Sparrow: a closure over a function with more than 8 parameters verified, then `call.fn` died with an
  uncatchable fatal error (#1074).** Rust calls compiled code through signatures it names, and the runtime's
  closure helper (and so `SPARROW_CORE_PLAIN`, more than two captures, async closures) stopped at 8 words with
  "closure with more than 8 parameters". A wider call now goes through a small adapter compiled once per arity
  (`Jit::spread`: it loads the words and calls the code, holding nothing across the call, and the collector
  passes over its frame as over a Rust one); machine code calls such closures directly as it does narrower
  ones. Any number of parameters works, as for static calls. No program of std, t/, examples, conformance or
  bench/micro has such a closure or a `call.fn` with 7 or more arguments, so their code is unchanged.
- **Sparrow: a stub of `undef` stored in an object field and read back crashed Sparrow (#1076).** #1069 left the
  heap open: `obj.new`/`obj.init` may store a stub (a constructor's field not bound yet when `self` leaves
  early, #271), and `obj.get` handed its word 0 to machine code (`undef r0; obj.new r1, obj0, [r0]; obj.get
  r2, r1, 0; str.len`, SIGSEGV). `Program::stub_fields` now lists, per object type, the fields some
  `obj.new`/`obj.init` may store a stub in (a linear pass at load), and Sparrow checks only reads of those:
  `obj.get`, `variant.get` and the accessors it would inline (those stay calls) fail the program with "Field
  `x` of `T` is read before it is bound", a program error a handler catches; the stub of a `bool` field reads
  as `true`, which the compiler's construction check relies on (an unbound `$pending` means "still under
  construction"). Map keys refuse an object with such a field, and `data_items` refuses to box one;
  `data_kind`/`data_dump` take it as undefined. Every other field is a bare load as before: 0 of 774
  bench/micro programs but two (`http2-server-lifecycle`, `http-form-read`) have such a field; std, t/,
  examples and the Bible's examples run as before.
- **Codegen was not deterministic for nested anonymous actions (#1077).** An anonymous action that held
  another captured every name of its own enclosing body, in hash-map order, when the inner one was checked:
  the same source gave different SPB from build to build (`L03.anonymous.lexical-scope`), and the outer action
  kept values it never used. Now each action captures only the names it or an action inside it uses, in the
  order of first use, as the Bible states (§18.2); builds of one source are byte-identical.
- **IR verifier: caps, `worker.bind` and `worker.spawn` (#1071).** A cap declaration is checked where it is
  declared: its owner exists, its field names are distinct and each field is a synchronous `[method Owner]`
  function of the owner alone that returns a value (before, a broken field surfaced only at a `call.cap` of it,
  or never). `worker.bind` requires its entry to take the receiver's fields and then the action's parameters,
  with the action's result; `worker.spawn` refuses an entry that returns a Future. Lowering never produced such
  modules; they matter for hand-written passes and IR producers.
- **A resource returned through nested scopes could be lost by a failing outer cleanup (#1073).** A `return`
  from inside nested blocks closed each block's region keeping the result, which frees it, and tracked it in no
  outer region, so a defer or a destroy of an outer scope that failed on the way out left the returned resource
  with no owner (never destroyed). Each next region the return closes now tracks it. The ownership linearity
  check (debug builds and `OKKAMA_VERIFY_OWNERSHIP=1`, which it found this with) now refuses a resource that may
  be in no region when a function leaves, other than the value it returns or throws, and reports a
  `region.enter` of a region that may still be open at that enter instead of at the function's exit.
- **IR documentation and messages (#1070, #1075).** The pass driver says loop constants go to the nearest block
  outside the loop that dominates it, not the entry block (#239); `char` comparison takes every operator; `float`
  and `rat` `%` keep the sign of the dividend (`-2.5 % 2.0` is `-0.5`), as `int`'s; `rat` parts are `int`; the
  SPB `Move` doc names `future.handoff`. The IR verifier says "a rotation needs a count" for a rotation without
  one; the ownership linearity check calls a resource open on every path "open" (a second `resource.pin` said
  "not opened on some paths"). The unused `IntBinaryOp::traps()` and the IR trap code `unreachable`, which
  lowering never produced, are removed.
- **IR verifier: a successor passed to a plain parameter on a `catch` handler or lookup `found` edge lost its
  obligation (#1063).** The `^C`/`C` relaxation of cleanup paths applied to every edge that fills an implicit
  last parameter, so `^C` could reach a `C` parameter of the handler of `catch` or the `found` block of
  `array.lookup`/`map.lookup`, normal paths where nobody took it. It now applies only to `unwind` targets; on
  the other edges the types must match, and a `^C` parameter there is checked as any other ("successor value
  reaches `ret` without succ.take"). Not reachable from Okkama source (analysis checks the obligation first);
  every program of the corpus lowers as before.
- **Sparrow (#1033).** `builder.finish` (the array of a `map` or `filter`) and an int's decimal text check the
  length limit before they allocate, in machine code as in the generic path: past 2^32 − 1 elements or 4 GiB
  they fail the program instead of aborting the process.
- **Sparrow (#1034).** A failure trace cut at its million activations keeps the outermost ones too, so a stack
  overflow's report ends with `main` again; a cause whose trace was cut says how many activations it left out, as
  the root does ("... and N more activations in the middle, not recorded").
- **IR printer: a role slot the role lacks panicked (#1064).** `Role::slot_name` indexed the role's methods,
  so printing a damaged module (`OKKAMA_DUMP_INVALID_IR`) with `call.role` on a missing slot, or an object's
  `does` list longer than its role, panicked and lost the dump. `slot_name` is `None` for a missing slot; the
  printer writes `call.role %0, R.<invalid>()` and `<invalid> = @…`, as it does for other damaged references
  (#1003).
- **`blade new` overwrote an existing project (#1039).** It made its directories with `create_dir_all` and its
  files with `File::create`, so `blade new keep` over the project `keep` replaced its `src/main.ok` and
  `blade.toml` (dependencies and settings lost), exit 0. Now an existing `NAME` (directory or file) is refused,
  "blade: keep already exists; `blade new` makes a new project", and every directory and file is created new.
  `blade new` without NAME panicked and `blade new first second` made `second`: both are usage errors (exit 2).
  A NAME its own manifest check rejects (`my-app`) is refused before anything is written; `blade new acme/web`
  writes the default `output = "target/web.spb"` (it wrote `target/acme/web.spb`); the unused empty `bin/` is
  gone, and the generated `src/main.ok` is fmt-clean. Bible §19.7.
- **`blade run` ran a stale program (#1040).** It rebuilt only when some `.ok` file, `blade.toml` or `blade.lock`
  was newer than the output, so a deleted module (the program still ran, exit 0, while `blade build` failed with
  `Import "greet" not found`) or a module replaced by an older file (`cp -p`, an unpacked archive, `rsync -t`) ran
  the old program. A build now writes `OUTPUT.blade-stamp`: a SHA-256 of the input files (which ones and the bytes
  of each) and of the output it made; `blade run` builds unless both match now. Times play no part, so a `touch`
  alone builds nothing; a failed build leaves no stamp. Bible §19.7.
- **`blade run` reused an output built by another `okkama` (#1080).** The #1040 stamp covered the project's
  files only, so after installing a new `okkama` (with the same SPB version) or editing its std, `blade run` ran
  the program the old compiler had built. The stamp now also records the toolchain, as the `okkama` Blade runs
  names it in `okkama env`: its version line and a SHA-256 of its binary and of its std tree (which files, the
  bytes of each; `OKKAMA_STDLIB_DIR` or the bundled std); any of them changed builds again, and a stamp written
  before this change (no `blade-stamp 2` header) builds once. The digests are cached per file in
  `OUTPUT.blade-cache`, keyed by size, modification time and, on Unix, device, inode and status-change time, so
  a run that builds nothing reads no toolchain file; a key that changed (a `touch`) rereads that file and builds
  only if its bytes differ. `okkama env` starts while Blade fingerprints the project. A run that builds nothing
  costs about 4 ms more (8.4 → 12.3 ms on an M-series Mac, nearly all of it starting `okkama env`); the first
  run after a toolchain change reads it whole (about 30 ms for a 22 MB binary and a 7 MB std). Bible §19.7.
- **`blade run` reused an output built with other import directories or compiler switches (#1087).** The #1080
  stamp left out two things that change what `okkama build` makes: the trees of `OKKAMA_IMPORT_DIRS` (sources
  imported from outside the project) and the environment that changes compilation (`OKKAMA_IR_PASSES`,
  `OKKAMA_OWNERSHIP_PROTOTYPE`). `okkama env` now names them, after its other lines: `import    DIR` per
  directory in search order (empty parts skipped, ` (missing)` for one that is not there) and
  `build     NAME="VALUE"` per such variable that is set; the list lives beside the passes that read it
  (`lowering::BUILD_ENVIRONMENT`), and a test fails when the compiler reads a variable that is in neither it nor
  the list of checks, reports and dumps (`OKKAMA_VERIFY_OWNERSHIP`, `OKKAMA_CHECK_REGISTERS`, …), which change no
  output and so build nothing. Blade records each import directory by content (with the digest cache of #1080)
  and each build variable as written; a relative import directory is taken from the project root, where the
  build runs, and `okkama env` runs there too. A file of an import directory edited or added, a directory added,
  removed or reordered, a build variable set, changed or unset builds again; with neither in use the stamp is the
  one #1080 wrote. A no-op run costs the same without import directories, and about 1.6 ms more per 500 imported
  files. The digest cache format is `blade-cache 2` (one of #1080 is read again once). Bible §19.7.
- **Blade and local packages (#1040).** `blade.lock` recorded a `path` dependency by its absolute directory
  (`path+/home/me/proj/util`), so a project moved or checked out elsewhere with its packages could not
  `blade sync`; it records the path from the project now (`path+../util`; a lock of 0.6.4 or older asks for
  `blade update NAME` once, which reports `~ util 2.1.0 (source path+/… -> path+../util)`). `blade sync` after a
  local package's version changed added a false `util: no longer required` (and one for each package below it):
  a walk stopped at a disagreement no longer reports what it did not reach. `blade update` after a local package's
  files changed said `dependencies are up to date`; `sync`, `update`, `add` and `remove` now report from the same
  comparison with what `pkg/` holds, `~ util 2.1.0 (files changed)` included. `blade build`/`run` while another
  blade works on the project said "an earlier blade was interrupted"; it says another blade is working.
  `blade --help` printed an extra blank line, and `-V` was a usage error (now `--version`, `-V`, `-v`, `version`,
  as the help lists).
- **`Count < a >> 2` compares again (#1032).** After #1004 the parser read `Name<…>` as a type whenever the
  text after `<` parsed as type arguments closed by `>`, and the type parser splits `>>` and `>>>` into `>`
  tokens, so a shift on the right of `<` after a capitalised binding closed "type arguments" and the program
  failed with "A type is not a value". A `>` that is the first half of a shift no longer closes them:
  `Count < a >> 2` is `Count < (a >> 2)`, as for `count`; `Maybe<Maybe<int>>.none` stays a type. A trial that
  backtracks now also puts the split tokens back together. Conformance
  `L01.gram.precedence.shift-after-capitalised-binding`; Bible appendix A.
- **Sparrow: a verified program could read the stub of `undef` and crash (#1069).** The verifier counted
  `undef rN` as a write and nothing checked the reads after it, so `undef r0; int.add r2, r0, r1` or
  `str.len` of a stub passed `sparrow --assemble`, `check` and decoding, and machine code used the stub's word 0
  as a pointer (SIGSEGV). The initialization analysis now tracks stubs: one may be carried (`move`, edge moves,
  the fields of `obj.new`/`obj.init`) and read only under a binding check, a `bool` register that is `false`
  wherever the stub may still be there, on the `true` side of `br` (the shape the compiler emits for a field
  bound on some arms and for a `for` in value position). Anything else is "register rN may hold the stub of
  `undef`: no binding check proves it bound". Every program of std, t/, examples, conformance, the Bible and
  bench/micro compiles as before. A stub stored in a field and read back with `obj.get` is not tracked
  through the heap yet (`docs/security-model.md` §2).
- **Compiler: an awaited result is tracked and adopted once (#1044).** `let a = await self.make(1)` lowered to
  `await.take`, `region.track R, %a` and the binding's `region.adopt R, %a`, and the take-extraction pass did the
  same for the `await` of a fresh Future from a plain factory; #999 had removed only the repeated adopt of a bound
  Future's result. The binding's adopt now takes the track's place (an adopt takes everything the track would
  follow). Programs behave as before; with the passes on, 90 of 2382 corpus files (std -t, t/, examples,
  conformance, the Bible's examples) compile with 1106 fewer `region.track` and nothing else changed, 102 files
  and 1230 with `OKKAMA_IR_PASSES=none`.
- **`okkama ir --passes` refuses a name that is not a pass (#1044)**, as `--after` does: "unknown pass `hoistt`
  (passes: all, none, statics, …)", exit 2. It ran with exit 0 and warned "OKKAMA_IR_PASSES: unknown pass …"
  although the variable was not set. The warning for the variable, or for a pass list a library caller selects,
  names where the list came from.
- **Compiler messages (#1044).** A conversion lowering does not support says "IR lowering of `char` to `float`
  conversion is not implemented yet." (it said "conversion of char to Float", one notation per type and "of"
  twice).
- **Codegen: the register check covers edge values (#1043).** The independent check of register allocation
  (debug builds, `OKKAMA_CHECK_REGISTERS`) now refuses an instruction's result or a terminator's edge value (the
  found value of a lookup, the value `catch` gives its handler) in the register of an operand the same
  instruction or terminator reads: the allocator's rule since #1007, which the check did not model. Every
  corpus file compiles with it. `TermKind`'s targets and operands come from one description each, like
  `InstKind`'s; tests for #1007's `FutureGroup` plainness and the linearity check's refusal of region block
  parameters.
### Security
- **Native crypto (#1026).** Argon2 (`argon2`, `argon2-phc`, `argon2-verify`) runs in memory blocks the provider
  owns and zeroes before freeing them (the crate's own `zeroize` feature leaves them; about +0.6 ms, +4.5%, at
  std's default 19 MiB, t=2); the Ed25519 seed copy in `KeypairBytes` (PKCS#8 in and out) is zeroed on drop
  (`ed25519/zeroize`, which ed25519-dalek does not forward).
- **Sparrow verifier (#1062).** A NaN or an infinity in a module constant's data (a scalar, an array element, a map
  key or value) is refused as it is in `const` ("float 0x7ff8000000000000 in the data of global g0 is not finite");
  it used to verify and run.
- **JIT (#1066).** The compile-cost refusal names its limit in KiB under a memory budget below 1 MiB (bytes below
  1 KiB); it said "more than 0 MiB".
- **Sparrow assembler (#1056).** An error found after its token was read (an unsupported version, an unknown type,
  instruction, constant kind or comparison, a bad or too large number, a non-canonical `int`, `byte` over 255, an
  invalid `char`, a wrong table index or instruction number, data nested too deep) names that token's line, not
  the next token's; a backslash before a raw newline in a string is reported as "`\` followed by U+000A" instead
  of breaking the message.
- **Session merge (#1057).** A REPL session that changes a published module constant names it by its init's symbol
  ("the session changes the published constant const.LIMIT"), as the other tables name their items; it said
  `FuncRef(1)`.
### Changed
- **Branches: trunk-based.** `main` is the source of releases and changes only through pull requests; `develop` is
  the sandbox, and a merge into it publishes the nightly pre-release `okkama-nightly-YYYY-MM-DD` (one per day, the
  last 14 kept) instead of a single rolling `nightly`. CI and the audit also run on pushes to `main`.
- **Sparrow: machine-code placement and the micro A/B's layout spread (#933).** Every compiled function starts on
  a page of its own at a fixed offset, so the alignment of its code does not depend on compile order (unit tests
  for the rule); `SPARROW_CORE_CODE_SHIFT=N` (bytes, 0–65536, a bad value is refused) moves every function N bytes
  past its page. `bench/micro/run.py --placements 0,64,1024` runs each cell under those shifts, every placement in
  every round, and records each cell's layout spread; `report.py` shows it. Measured on Apple silicon (macOS and
  the Linux container): moving JIT code (other pages, shifts, 16/64 KiB granules) does not move array-plus, float
  or map-replace beyond run noise; the v0.6.1 array-plus gap (77 vs 60 ns) follows the runtime binary's own
  layout, and `SPARROW_CORE_NO_INLINE=main` adds the lazy compile of `Measurement.finish` (~1.4 ms) to the timed
  interval (bench/micro README, "Code layout"). The container has no hardware counters, so there is no
  instruction-count mode.
- **IR text (#1043).** `okkama ir` prints `oir 2 high` (it said `oir 1 high`), and the compiler's documentation
  names the current IR OIR-2.
- **SPB 18 (#1061).** `resource.settle` and `resource.settle_unwind` (opcodes 161, 162, since 0.6.2) came without a
  format version, so a 0.6.0 or 0.6.1 runtime refused such a program with "unknown opcode 161". SPB is now version
  18 (17 was Champ's, retired), the assembly header `sparrow 18`; a program built by 0.6.0–0.6.4 is refused with
  "unsupported SPB version 16 …; rebuild the program". Every new instruction or operation code bumps the version:
  a test pins the instruction set to it. The Sparrow assembly book is rebuilt (it described SPB 16 and 12).
- **`blade install` is gone (#1040).** `blade install` and `blade install SOURCE`, kept "for one release" in 0.5.3
  as `blade sync` and `blade add`, are usage errors (exit 2). A local directory is declared by hand in
  `[dependencies]`, `util = { path = "../util", version = "2.1.0" }`, as before. Dead code of the command line
  removed (`Cli::execute`, the commented-out dispatcher).

## [0.6.4] — 2026-11-23

0.6.4 is a hotfix release: every finding of reading the 0.6.3 source end to end (the milestone "Hotfixes TBD",
#973–#1024) is fixed, tested with a mutation check, and measured over std, t/, examples and conformance. Two
owner decisions change the language and std: one overload identity (#1005) and one `Duration` constructor (#1018).
- **Silent wrong results fixed.** A rebind nested in an expression was lost after a loop or in a `catch`
  (#1001); `Sample.quantiles` gave unordered cut points for sparse samples (#990); a time zone name that was a
  bundle metadata file was accepted (#990).
- **Crashes fixed.** A float literal past the float range printed as infinity and crashed Sparrow (#986);
  `any`/`all`/`find` over an untyped `[]` (#1002), `return;` in a constant initializer (#987), and a damaged
  module in the IR printer (#1003) were internal errors; `test.is(1, "x")` aborted at run time and is now
  "Cannot compare int and string" at compile time (#991); a string longer than 4 GiB wrapped its length (#985).
- **A rule the owner settled.** A rebind takes a successor of the bound object itself, not of a constructor
  (#984).
- Release report: micro A/B 0.6.3 → 0.6.4 (Linux containers, both built as the packages, one session,
  interleaved candidate, base, candidate, base; candidate 29c3dc84a): Sparrow +0.6% over 55 reliable pairs, no
  program outside the noise band (−11.0% … +6.3%). The async programs are 4–6% slower in both rounds, below the
  significance rule but consistent; #1025 bisects it.

### Changed
- **Breaking: one overload identity (#1005, owner decision).** An overload is its name, parameter count, resolved
  parameter types and variadic shape, for object actions, role signatures, fake actions and constructors alike;
  a shorthand constructor's types are those of its fields. Parameter names, results, `async`, `hidden` and the
  successor mark no longer tell two declarations apart: `size(width is int)` beside `size(height is int)`, or
  `P(:x, :y)` beside `P(a is int, b is int)`, is an error at the later one with a note at the first. Two roles
  whose same-typed actions differ in results could be implemented through name-only overloads and crashed the
  role conformance check; that is now this declaration error. A constructor with an inferred field (#967) is
  checked too. The six system type names `Error`, `Maybe`, `Presence`, `Future`, `NativeFailure` and `Cancelled`
  are reserved for every object, role, enum, native object and type parameter; a user type named `Future` no
  longer silently replaced the system one. Audit: over std, t/, examples, conformance and the Bible's examples
  only `Duration`'s unit constructors broke the rule (#1018). Conformance `L03.overloads.named-shape` is now an
  invalid case; `L04.ctor.shorthand-full-duplicate` is new. Spec §11.3/§11.8, Bible §12.5, §13.3, §14.1 and
  appendix A.
- **Breaking (std): one `Duration` constructor, `Duration(seconds is rat)` (#1018, part of #1005).** The value
  is exact seconds and must be a whole number of nanoseconds, otherwise `InvalidDuration`; nothing is rounded
  and an int is not converted. `Duration(value:, unit:)`, the seven unit constructors (`days:` … `nanoseconds:`)
  and `DurationUnit` are removed: other units are arithmetic at the call site, `Duration(seconds: (5 *
  60).rat())`, `Duration(seconds: rat(250, 1000))`, `Duration(seconds: 30.rat())`. std, t/, examples,
  conformance, the Bible and bench/micro follow.
- **A rebind takes only a successor of the bound object itself (#984, owner decision).** `x = C().inc();` where
  `x` holds another `C` is a compile-time error; std's MIME part, tar archive and IMAP data code follow the rule.
- **`defer` counts on every exit that runs it (#997).** `return`, `next` and `last` run the defers of the scopes
  they leave, inner first, each once; a defer that consumes a successor no longer reports a false "can leave
  scope without consumption" on an early return, and lowers to valid IR on the failure path.
- **`Name<` opens type arguments only when they parse and close with `>` (#1004).** `let Count = 2; Count < 3`
  compares; `Maybe<int>.none` and every other type application read as before (Bible, appendix A).
- **Parser (#977, #978, #987).** `try?`/`try!` count against the nesting limit; `return if`/`throw if` decide
  value-or-condition once per position (linear); "Too many syntax errors." is reported; a `match` `else` before
  a `case` is an error (fmt refused such programs); `spawn (f())` is the spawn operator; a variadic parameter
  takes any element type, action types too; a native's variadic parameter is named as such at any position.
- **Analysis (#982, #983, #987, #992–#996, #998).** An overload without defaults beats one that needs them;
  constant enum patterns count toward match coverage; loop
  exits meet like branch values; `find` coerces to an expected `Maybe` element; one wording for wrong arguments
  of the functional operations; `once let` treats locale, signal, snapshot and input-state natives as effects;
  `Error`, `Maybe` and `Presence` as role or enum names say they are reserved; a fake's constructor advice can be
  followed; no conformance cascade from a type that already failed; natives refuse action values at any depth.
- **SPB verifier (#974).** Out-of-range global types, non-finite float constants, ordered `val.cmp`, sync
  `resource.settle` and destroys with a result are errors.
- **Breaking: dead natives removed (#1006, #1020).** `random_sample_accepted`, `random_integer_from_sample`,
  `random_float_from_sample`, `signal_wait`, fs `chown`, directory streams, `FileHandle` locks,
  `file_state_create`, `environment_get/set/remove/all` and `pg_page_rows` had no caller; their declarations,
  providers and ABI entries are gone (555 natives).
- **runtime-core keeps no provider twins (#1016, owner decision).** `native::execute` serves exactly the natives
  routed to ORIGIN; the copies Sparrow never reached (about 15 000 lines) are removed, and a test keeps the routes
  and the providers equal.
- **Unicode 17.0 behind every text surface (#1019).** Character properties come from ICU4C 78 (Unicode 17.0), so
  grapheme clusters and terminal widths agree; normalization follows Unicode 18.0. Each surface states its version,
  and tests pin it.
- **SQLite refusals carry SQLite's message and a precise kind (#1006).** A plain `SQLITE_ERROR` is `syntax`,
  `resource`, `data` or `unexpected` by what failed, as PostgreSQL's classes; the provider's own refusals keep
  their text.
- **CLI (#1017).** Budgets bound tests under `run -t`, in workers and for `exec` of a test SPB (`--timeout` with
  `--workers` is refused); a syntax error under `run -t` exits 4, `check --format` 2, an unreadable `fmt -` 3;
  `help` covers every command; `run --stdlib` is gone. The REPL carries variables of imported types, knows raw
  strings and block comments, takes `const` and `hidden` declarations; the LSP keeps an open file's own
  diagnostics; `okkama man` wraps to the window.
- **okkama fmt (#1006).** A comment between a declaration header and `{` stays on the header line (`//` opens the
  body); lines over 100 columns break at lists, operator and call chains, roles and case patterns; a body under a
  broken header keeps the statement's indent. std is formatted, and `okkama fmt --check` over std runs in the gate,
  Wave and CI; the generators of std files emit formatted text.
- **IR (#1006).** A switchable `dce` pass after `fold` and `hoist` drops the constants nobody reads (`1 + 1` is one
  `const 2`); one dominator implementation; `operands` and `operands_mut` come from one match.

### Performance
- **fmt measures each list item's one-line width once (#979)**; `confirm` no longer recounts the whole output
  (#988). Both were quadratic on large files.
- **One `region.adopt` after a bound `await` (#999)** instead of two.

### Fixed
- **Providers keep their contract (#986, #990).** Float parsing saturates at the float range instead of giving
  infinity; ASCII/Latin-1 encode refuse unrepresentable characters instead of truncating; binary32 refuses values
  it cannot hold; a bad regex range is an argument error; mean/median of an empty sample and an overflowing `exp`
  are refused; JSON numbers with extreme exponents; JRE hex floats reach the subnormals; gzip checks FHCRC and
  the header limit; the allocation counter counts only memory handed out.
- **IDNA (#981)**: the prefix check works on bytes and every ContextJ joiner is justified.
- **Sparrow (#975, #976, #985).** A session merge refuses a name the fresh program repeats; heap header lengths
  are checked; devtrace prints its summary and warns about unknown categories; ABI handles are unambiguous.
- **fmt keeps comments inside empty role, cap, object and fake bodies (#988)** and a version written with a space
  inside (#980).
- **Sparrow core (#1009).** The REPL runs on the VM's stack, so deep recursion is a stack-overflow failure, not an
  abort; a panic inside `rt_exec` stops the run, not the process; `repeat` and `replace_first` are measured before
  they are built; a failure trace keeps a million activations and says how many it omitted.
- **Sparrow host (#1010, #1011, #1012).** File locks belong to the open file description and a refused lock leaves
  the table as it was; appending files use `O_APPEND`; a cancelled process stream read or write gives the stream
  back; TLS abort wakes every pending operation; the TCP listen queue takes the program's backlog; IPv6 sockets
  are dual stack only when asked; DNS tells temporary failures from unknown names; test workers write stdout
  through, so a test that `--test-timeout` kills keeps what it printed; JUnit counts crashed workers as errors;
  legacy SQLite floating text is refused instead of becoming 0.0; `Regex.all` and JSON member lookup are linear.
- **runtime-core system (#1013).** Group members are read unaligned (undefined behaviour before); closing a
  terminal stops its reader first and input after a cancelled read stays in the terminal; a cancelled resize wait
  leaves its thread; `unwatch` under a waiting arrival refuses it; `NUMBER_OF_PROCESSORS` no longer overrides the
  CPU count; `read_line` is linear.
- **X.509 and crypto (#1014, #1015).** The snapshot reader bounds its nesting; NameConstraints compare URIs by
  host; HKDF checks its length before allocating; `argon2-verify` bounds the stored cost; secrets are zeroed after
  use; the unsound persistent `Frontier` prototype is removed.
- **OCS (#1017).** A high surrogate pairs only with a low one; an unpaired one no longer panics.
- **Compiler (#1007, #1008).** A lookup's found value and a catch value never share a register with the
  terminator's operands; the IR verifier checks role results and the types inside fn and future values; IDE
  rename refuses reserved words and keeps closures' captured locals one symbol; same-named types keep their
  members in completion; a module constant hovers with its type and docs; codegen errors name their file, line
  and column (#1006).
- **Smaller fixes**: `sparrow help` names the current SPB format (#973); `OKKAMA_IR_PASSES` warns about unknown
  names (#999); stale documentation and dead code across the compiler, Sparrow and runtime-core (#989, #1003);
  tests for four untested lowering diagnostics (#999).

## [0.6.3] — 2026-11-22

0.6.3 is the release of the Bible: every finding of checking the Okkama Bible and the Book against the source
became a fix, and a security pass closed the audit's findings.
- **The Bible's findings (#952–#971).** Three compiler crashes are diagnostics; runtime-held objects compare by
  identity (#956); a map literal names each key once (#954); a field's type comes from its initializer and batched
  `for` bindings are gone (#967); clearer diagnostics across the board.
- **A `Cell` stays synchronous (#957).** A local, per-body rule closes every path by which a `Cell` reached async
  code — closures, bound actions, `any`, roles, generics, enum payloads, `once let` — at no cost to `okkama check`.
- **Security (#960–#963).** Both Cargo lockfiles audited, the nightly fuzz job building for the first time,
  bounded regex input preparation, the trust model rewritten for Sparrow 0.6.3.
- **`parallel/map` reuses its workers (#946)**: small parallel maps 1.7× faster.
- **The Okkama Bible** in the repository, Markdown, HTML and PDF, 246 checked examples.
- Release report: micro A/B 0.6.2 → 0.6.3 (Linux containers, both built as the packages, one session), Sparrow
  −4.1% over 47 reliable pairs, all within the noise band; the first candidate was 6–18% slower on map
  programs (#954's error text inside `execute`); the report found it, and it was fixed before the release. The
  final candidate interleaved with 0.6.2 (A, B, A, B) on 14 programs: −0.5%, every program within ±2.7%.

### Changed
- **A field's type can come from its initializer (#967, owner decision).** `has value = 1;` is an `int` field:
  the type is inferred at compile time from the initializer, checked like a written one, and must be a type an
  annotation could write (an untyped `[]` or `[:]`, or a range, needs its type written). A field with neither
  type nor initializer is an error at its name.
- **Batched `for` bindings are not part of Okkama (#967).** `for xs -> b[2]` is a syntax error that points to
  sources that do `Batching<T>`; it used to parse and then fail as "not implemented yet".
- **A `Cell` stays in its synchronous frame, also through a closure (#957, owner decision).** A closure that
  captures a `Cell` (or a bound action on one, `c.value`) may be called, kept in a local or captured by another
  closure, and nothing else: returning it, passing it to any action (synchronous ones too — a parameter promises
  nothing about where the value goes), storing it in a field, collection, enum payload or `once let`, `await`
  and `spawn` are compile-time errors. A `Cell` itself can no longer hide in a type that does not show it: no
  coercion to `any` or a role, no generic type argument, no enum payload, no `once let` value. The six functional
  operations take a block, not an action, so a `Cell` inside `xs.map() -> x { … }` stays legal. A local check per
  body: `okkama check` time unchanged (+0.5–1.4%, against +33–40% for the whole-program analysis it replaces).
- **A map literal names each key once (#954, owner decision).** Keys the compiler can compute (literals,
  operators over them, `rat(…)`, constants) that are one map key are a compile-time error at the repeat, with a
  note at the first: `["a": 1, "a": 2]`, `[rat(1, 2): 1, 2 / 4: 2]`. Other keys are checked when the literal is
  built, after every key and value was evaluated once, left to right: equal keys (by the map's key equality,
  so `0.0` and `-0.0` or two equal value objects) fail with "Duplicate key in map literal". The later entry no
  longer silently wins. `m + [k: v]` still replaces. The runtime's key text for an object key no longer reads
  the object as an integer (it crashed "Map key not found" for object keys).

### Performance
- **`parallel/map` reuses its worker processes within one run (#946).** A `results()` call keeps up to `workers`
  Unix processes for its items instead of starting one per item: 4 items on 2 workers take 5.7 ms instead of
  9.5 ms. Each item still gets a fresh VM and a receiver rebuilt from its fields (once slots, globals, virtual
  environment and working directory are fresh); the OS process itself — its PID, native statics, foreign
  process-global state — is shared between items of one run, and nothing is kept across `results()` calls.
  Programs that launch native processes, and non-Unix hosts, keep one process per item. A worker's receiver no
  longer carries `once` slots it cannot rebuild (they were encoded and broke the transfer).

### Fixed
- **The ownership linearity check settles on large functions (#972).** With `OKKAMA_VERIFY_OWNERSHIP=1` (and in
  debug builds) `http/redirect`, `http/cache` and `http/http2_server` — and every program importing them — stopped
  with "internal compiler error: … the data flow does not settle": the check gave up after a fixed 64 visits per
  block, but a function with many resources legitimately needs more. The bound is now the lattice's own (three
  states per value), and the states are dense vectors: `okkama check` of `http/redirect` in a debug build takes
  4.8 s instead of failing after 22 s (the check alone 46.8 s → 1.4 s once it runs to the end).
- **`order()` and `cursor()` name the import they need (#952).** Without `Order` (or an array's `Cursor`)
  loaded, the compiler said the action did not exist; it now says which module to import.
- **Three compiler crashes are diagnostics now.** An enum with no cases is rejected at its name (#966);
  `[].join(",")` joins an untyped empty array as an empty `@string` instead of producing invalid IR (#969); a
  `...any` (or other) spread into a `...string` constructor is rejected at the spread (#970). All three used
  to stop the compiler with "internal compiler error: lowering produced invalid IR".
- **`data_dump` says what it cannot dump (#965).** `runtime/debug`'s `data_dump` of an object, an action, a
  future or another value it does not format, alone or inside an array or a map, failed with a bare "Native
  invocation … failed". It now fails with a `core.debug`/`unsupported_type` native failure that names the
  kind and the type and points to `debug/dumper`'s `Dumper`. Supported values print as before.
- **An object the runtime holds compares by identity (#956).** `==` on two `Atomic`s, two channels or
  channel ends, two events, locks or other async primitives was always `true`: their state lives in the
  runtime, not in fields, so structural equality compared nothing. They are now equal only to themselves,
  and so is a `Cell`, which holds an `Atomic`. Such an object cannot key a map any more ("is held by the
  runtime and compares by identity").
- **`[].ordering()` is `[]` (#971)** instead of a run that stopped with "invalid array ordering signature".
- **Clearer diagnostics.** A `match` over a non-enum value used as a value without `else` names the missing
  `else` (#955), and `for` over a map says to walk `keys()` or `values()`; a default on an anonymous action
  parameter is a syntax error instead of being ignored (#958); no-match and ambiguity messages list a spread
  argument as `@T...` (#959); the variadic-native message no longer names an internal phase (#964); `0o17` is
  one lexical error, "octal literals are not supported", instead of `0` followed by a name (#968).

### Security
- **Regex input preparation is bounded (#961).** Sparrow counted a regex input against its scalar limit only
  after copying it whole; it now stops at the limit and stores an admitted input at its exact size.
- **Both Cargo lockfiles are audited (#960).** The fuzz workspace's lockfile is regenerated from the current
  manifests (it no longer resolved under `--locked`, and its old SQLite and RSA versions matched RustSec
  advisories). The Audit workflow checks `okkama-rs/Cargo.lock` and `okkama-rs/fuzz/Cargo.lock` with the same
  `--deny warnings` policy, and the fuzz job builds, runs and measures coverage on the checked-in graph.

### Documentation
- **The Okkama Bible (EN/RU)** moves into `docs/OkkamaBible`: 27 chapters and appendices A–E (grammar,
  builtin actions, std index, glossary, references), as Markdown and as PDF with listings coloured from the
  compiler's tokens. Every chapter was checked against the 0.6.2 source, and its 246 examples run with
  `build.py --check`. The defects and doubts found are in the milestone "Bible findings" (#952–#959,
  #964–#970).
- **The security model** (`docs/security-model.md`) describes Sparrow 0.6.3, each boundary with the code and
  the test that hold it (#962): exact payload agreement of channel endpoints and its scope, the permissive
  native default and an explicitly restricted configuration, process- and runtime-scoped memory budgets, and
  why cancellation inside a native call is cooperative. OS isolation stays the boundary for hostile code.
- **Six std doc comments** wrote literal brackets (`[section]`, `[index]`, `[[replica]]`, …) that `okkama man` read
  as unresolved links; they are code spans now, and the reference builds without warnings (#951).
- **The Okkama Book (EN/RU)** checked against the 0.6.2 source as well: the Rust implementation and Sparrow
  instead of the retired Perl interpreter, static errors no longer called runtime errors, removed modules and
  natives replaced by the current std (`math/decimal`, `regex/pattern`, `debug/dumper`, `testing/check`),
  `Iterating`/`item`/`successor`, and the roadmap's delivered items marked as delivered.

## [0.6.2] — 2026-11-22

0.6.2 moves the format parsers into Okkama, gives every std action that does real work a benchmark, makes an
`async destroy` guard as cheap as a deferred close, and speeds up the std where those benchmarks pointed.
- **Formats in Okkama (#13).** CSV, TOML, XML (with plist), HTML (with entities) and time patterns read and write
  in Okkama at 0.7–1.3× the native time; 52 natives retired. Natives stay where the numbers say so.
- **Benchmarks for the std (#244).** 2 773 of the 3 158 work actions measured by 709 programs with independent
  oracles; the rest need a server, a socket, a terminal or host resources and are listed with their reasons.
- **Cheap `async destroy` (#329).** A guard alone in its scope settles without a region; nine HTTP and TCP guards
  use it.
- **Faster std (#939, #943, #944, #948, #950).** Cookie dates ×17, PEM ×3, zstd ×9, ECDSA ×3, SQLite ×1.8,
  HPACK ×8, locales ×5–8, JUnit reports ×7; no more `df` or `hostname` processes.
- **Runtime and tools.** Ctrl-C and SIGTERM stop a program cleanly (#638); tests run in process workers with
  captured output and deadlines (#938), named sub-cases (#809) and JSON/JUnit reports (#339); the std reference
  as man pages, HTML and JSON (#515).
- Release report: micro A/B 0.6.1 → 0.6.2 (Linux containers, both built as the packages, one session), Sparrow
  −4.1% over 39 reliable pairs; nothing slower beyond the noise band.

### Added

- **Std micro-benchmarks (#244).** Every std action that does real work has a benchmark: `bench/micro/std` grows
  from 11 to 709 programs, which measure 2 773 of the 3 158 work actions; the other 385 need a server, a socket,
  a terminal, the test context or a host resource and are listed with their reasons in `bench/micro/excluded.json`.
  Accessors, one-call wrappers and signatures without a body (3 512 targets) are covered through their callers.
  Each program measures at most a few actions of one object and has an independent Python oracle.
  `bench/micro/actions.py` classifies every public action from its AST, keeps STD-ACTIONS.md current (`--check`),
  lists what is left (`--todo`) and writes a protocol-v2 skeleton for a missing action.
- **Tests in process workers, with captured output and deadlines (#938).** `okkama run -t --workers N` runs each
  test in its own process, at most N at a time; each test's stdout and stderr are captured up to 64 KiB (cut and
  marked beyond) and reported with it (human, JSON `stdout`/`stderr`/`truncated`, JUnit `system-out`/
  `system-err`). `--test-timeout SECS` (with `--workers`) stops a test past its monotonic deadline (`timed_out`); a
  worker that dies without a result is `crashed`. Reports keep declaration order; plain `run -t` stays in-process.
- **Filesystem faults can be injected in tests, and atomic replace is tested under them (#934).**
  `SPARROW_CORE_FS_FAULTS=write:ENOSPC,file_sync:EIO,rename:EXDEV,directory_sync:EIO` makes those steps fail (a
  failed write after half its bytes); `File.replace` is shown to keep the old file and leave no temporary file when
  the write, the file fsync or the rename fails, and to report `not_durable` with the new content when only the
  directory fsync fails. `bench/io/replace.ok` compares write, write + sync and replace on the machine at hand.
- **The std reference as man pages, HTML and JSON (#515).** `okkama man --format man|html|json` renders a module from
  the same documentation model as `okkama man`, the editor and doctests; `okkama man --all --format FORMAT --output
  DIR` exports the whole std (section `3ok` man pages, a self-contained HTML site with relative links, versioned
  JSON with schema 1). `make install MAN_PAGES=1` (or `install.sh --man-pages`) also installs the man pages, and
  `make reference` builds the HTML site.
- **A program stops cleanly on Ctrl-C or SIGTERM (#638).** `Interruption()` (`os/signal`) takes SIGINT and SIGTERM
  from when it is made; `check()` throws `Interrupted.signal(signal)` once one came, so a loop unwinds through its
  `defer` and `catch`; `status()` is 130, 143 or 129; `await arrival()` serves asynchronous programs, and a second
  signal ends the process at once. Without an Interruption a signal ends the process by the system's default action
  and no `defer` or `destroy` runs (now tested on real signals). `ManualSignals` (`testing/signal`) raises signals
  in tests. `web/app` stops through an Interruption instead of the internal `runtime/signal`.
- **Named sub-cases in tests (#809).** `test.case(name) { … }` inside a test runs one row of a table as its own
  case, like `test.throws`: a failed check or a thrown error fails that sub-case and the next ones still run; a
  repeated name, a nested sub-case and `test.skip` inside one are defined. `--filter "TEST/CASE"` runs only the
  matching sub-cases (a test selected with none matching is skipped). Reports show them: indented in the human
  stream, `cases` in JSON, one JUnit testcase each.
- **Test reports and a seed for `okkama run -t` (#339, stage A).** `--report json` and `--report junit` write one
  report of the run on stdout (tests in declaration order, totals, failures and skip reasons), the tests' own
  output going to stderr; `--report human` is the familiar stream. `--seed N` runs the tests in a reproducible
  shuffled order (Fisher-Yates on SplitMix64), printed and recorded. Exit 0 when nothing failed, 1 for failed
  tests (and, as before, for a filter that selects none), 2 for a bad command line, 4 when the run reached no
  verdict (a source error, nothing to run).
- **Responses are composed like requests (#937).** `ResponseHead(status:, headers:, version:)` is a response's head;
  `Response(head:, content:)` takes the content's Content-Type (or a compatible declared one;
  `ConflictingContentType` otherwise) and known Content-Length, and `Response(head:, body:)` keeps the fields as
  given. `Response::Head` shows the one head; the existing constructors keep their behaviour.
- **Selecting across channels without losing a message (#509).** `SelectedReceiving(receivers: [a, b])` and
  `await selected.item()` take one message from whichever receiver is ready, as a `SelectedItem` with `source()`
  and `value()`. Exactly one receive commits per selection, in the runtime: the other registrations are withdrawn
  without consuming anything, a cancellation before the commit withdraws them all, and a committed message wins
  over a cancellation or a `Within`/`Before` timeout. Ready receivers take turns from after the last winner;
  closed ones are drained, and `ChannelClosed` comes when all are exhausted. Duplicate receivers, an empty set
  and a second concurrent `item()` are typed errors (`examples/async/channel_selection.ok`).
- **Case by the language's rules (#261).** `LocalizedCase(text:, locale:)` in `locale/case` answers `lower()`,
  `upper()` and `title()`. Turkish and Azeri pair dotted and dotless i (`"istanbul"` → `"İSTANBUL"`,
  `"DİYARBAKIR"` → `"diyarbakır"`), Lithuanian keeps the dot above i and j under an accent and drops it in
  capitals, as Unicode's SpecialCasing.txt says; other languages take the default of `string.lower()` and
  `upper()`. `title()` starts each word with its title case (`"ǆemal"` → `"ǅemal"`, `"ßa"` → `"Ssa"`,
  Georgian unchanged), a word joined across an apostrophe or a full stop (`"don't"`).
- **HTTP requests are composed from a head and a content (#120).** `RequestHead(url:, method:, headers:, version:)`
  is the method, target, fields and version; `Request(head:, content:)` adds the content's Content-Type and known
  Content-Length (a contradicting Content-Type is `ConflictingContentType`), `Request(head:, body:)` keeps the
  fields as given, and `Request(url:, method:, content:)` is the short form. `FormBody(parameters)` sends a form,
  `UrlParts.query_appended(parameters)` adds query parameters, and HTTP/1.1 frames an unframed body itself
  (Content-Length or chunked). `post`, `put` and `patch` build the same `Request`. No fluent builder, as the
  owner decided (`examples/http/client/compose_request.ok`).
- **Sending e-mail: an SMTP submission client (#499).** `SmtpConnecting(host:, credentials:).session()` opens a
  session (STARTTLS on 587 by default, implicit TLS or explicit plaintext, never a fallback; certificate checked
  against the host; AUTH PLAIN only after TLS, the password in `SecretBytes`), and
  `session.submission(message:, sender:, recipients:)` sends one message with an envelope separate from the
  headers. Recipients are offered one by one; `complete()` and `refusals()` tell partial acceptance; a failure
  after the data started is `SmtpFailure.uncertain`, never retried. Every step has a monotonic timeout
  (`examples/mail/send.ok`).
- **Asynchronous stream decorators (#131).** `io/decorators` gets `LimitedAsyncReading` (an allowance shared by
  reads that take turns, so overlapping reads cannot pass it; a zero limit never reads), `CountingAsyncReading`
  (delivered bytes only, once per read, into its own or a given `Atomic<int>`), `TimedAsyncReading` (a limit per
  read from when it runs, or one shared monotonic deadline; time cancels the read and awaits its cleanup through
  `Within`/`Before`, then `TimedOut`) and `BufferedAsyncWriting` (bounded, ordered, explicit `flush()`; a failed
  or cancelled send breaks it with `BrokenAsyncWriting` and never resends). The HTTP server counts with
  `CountingAsyncReading` and times bodies with `TimedAsyncReading`; `100 Continue` and the head deadlines stay
  HTTP's own. A body pausing past the idle timeout is answered with 408, now under test.
- **Doctests and the `missing-docs` lint (#514).** Fenced `okkama` examples in doc comments are compile-checked
  with the file's imports and exact positions; `okkama,ignore` is illustrative; `okkama,run` with an `output` fence
  runs in a bounded child (no host capabilities, 3 s, memory and output limits) and compares stdout. `run -t`
  checks a file's doctests before its tests. `missing-docs` warns for user modules and fails for std modules of a
  completed documentation wave; the pilots io/stdout, collections/sequence, fs/file and json are fully documented.
- **Month and year arithmetic, today and now (#198).** `date.plus_months(n)` and `date.plus_years(n)` keep the day
  where the target month has it and take the month's last day otherwise (2024-01-31 plus one month is
  2024-02-29; February 29 plus a year is February 28). `Today(zone: z).date()` is the date in a zone now and
  `Now().instant()` the current instant; both take `clock:` (a `Timing`), so tests can pass a `ManualClock`.
- **URLs are built and changed without string concatenation (#133).** `UrlParts` gets immutable transformations,
  each returning new validated parts: `path_replaced(path:)` (an encoded path, escapes canonicalized),
  `joined("a", "b")` (plain segments, each encoded once: `/`, `?` and `#` stay data), `query_replaced(parameters:)`
  (ordered `QueryParameters`, repeated names and empty values kept), `query_removed()`, and `port_replaced(port:)`
  (add, replace or remove; no scheme default is invented). The structured `UrlParts(...)` constructor takes
  defaults. The HTTP client examples build their URLs this way (`examples/http/client/build_url.ok`).
- **XML-RPC values read themselves (#517).** Every `XmlRpcValue` answers `text()`, `int()`, `bool()`, `decimal()`,
  `local_date_time()` and `bytes()` for its own kind, `item(index)` for an array and `member(name)` for a struct,
  and throws `WrongXmlRpcValue` (`kind(expected, actual)`, `member(name)`, `position(position)`) otherwise;
  `XmlRpcCall.parameter(position)` reads a call's parameters. A program no longer writes an `XmlRpcWriting` to
  read a string: `call.parameter(0).text()`, `result.value().text()` (`examples/http/xmlrpc/greet.ok`).
- **`WebTestClient` sends headers on every method and can keep cookies (#650).** `get`, `head`, `options` and
  `delete` take `headers:` like `post`, `put` and `patch`. `WebTestClient(routes:, cookies: MemoryCookieJar())`
  keeps the cookies replies set (site http://127.0.0.1) and sends them with later requests; a caller's own
  `Cookie` field goes instead. A guarded `DELETE` with `Authorization`, a session login-to-logout flow and
  `Accept` on `GET` are testable through the convenience methods.
- **Files are replaced atomically and made durable (#122).** `file.text().replace(...)` and `file.binary().replace(bytes)`
  write a temporary file beside the target, synchronize it, rename it over the old file and synchronize the
  directory: a reader or a crash sees the whole old file or the whole new one. The new file keeps the old one's
  permission bits (a new file is owner-only); a symbolic link at the path is itself replaced, a directory is
  refused, and a rename whose directory could not be synchronized is `FileError.failed("not_durable", ...)`.
  `sync()` on `FileText`, `FileBytes` and `TemporaryFile` is fsync (F_FULLFSYNC on macOS), and
  `TemporaryFile.replace(destination)` is the pair of `preserve()`. A binary write now finishes a short write
  instead of reporting it (`examples/fs/file/replace.ok`).
- **Documentation links, hover from the doc model and `okkama man -k` (#513).** A doc comment links a declaration
  as `[Stdout]`, `[Stdout.writeln]` or `[io/stream.Writing]`, resolved through the compiler's modules and scopes,
  same-module and cross-module, with every public overload and without hidden declarations; code is never read
  as a link. An unresolved link is an `unresolved-doc-link` warning in `man`, `lint` and the editor. LSP hover
  and completion now come from the same model as `okkama man`, with the selected overload and unsaved buffers.
  `okkama man -k QUERY` searches module paths, declaration names and summaries.

### Fixed

- **A mail text with a line over 998 octets is sent quoted-printable (#936).** Such ASCII text was left 7bit and
  failed to render; a line of exactly 998 octets stays 7bit.
- **A UTF-8 mail text is sent quoted-printable (#935).** `MailMessage(text:)` with characters beyond ASCII
  failed with `InvalidTransferEncoding` (the body was declared 7bit); it now carries
  `Content-Transfer-Encoding: quoted-printable`, which every transport takes, and reads back whole. ASCII text
  stays 7bit.
- **Five defects from the 0.6.2 runtime audit (#940).** A `Within` or `Before` cancelled while it waited for
  its timer could lose a selection already taken from the channel; the taken message now wins. A signal that arrived while a
  watch was being created was counted but never seen by that watch; the watch is now recorded under the same
  lock that installs the handlers. A cancelled `signal_arrival` left a thread blocked until the signal came;
  it now stops waiting. `okkama run -t --workers` no longer stalls the pool when a process the test started
  holds the worker's output open: the parent reads for 500 ms more, then marks the stream cut. A parent test's
  own skip next to a failing sub-case now survives the worker report, so totals keep the skip.
- **Cookie dates parse 17 times faster, PEM blocks 3 times, a small zstd round trip 9 times (#939).** `ParsedCookieDate` compiled five regular
  expressions per parse; it now scans tokens once (2.8 µs instead of 62 µs, the cost of `ParsedHttpDate`), with
  the same results on a 20 008-line differential. `PemBlock` checks its text once for `kind()` and `bytes()`, and
  the Base64 check no longer searches the alphabet per character (4.3 µs instead of 14 µs on 40 bytes).
  `ZstdCompressed` tells zstd the size of its whole input, so the codec no longer prepares tables for an
  unbounded stream: compressing and decompressing 8 bytes at level 3 takes 10 µs instead of 95 µs. The frame
  now records its content size, as the zstd tool writes it.
- **`LookedUpLocale` follows RFC 4647 Lookup (#941).** A truncated range now has to equal an available tag;
  before, any tag extending it matched and won even over an exact one (`en` chose `en-US` where only the
  fallback is right, `de` chose `de-DE` although `de` was available). `FilteredLocales` still matches by prefix.
- **`Response(status:, content:)` frames its content like the other content overloads (#942).** It now adds
  the known Content-Length and refuses a Content-Type that contradicts the content (`ConflictingContentType`),
  as the documentation says and as `Response(head:, content:)` and `Request` already did; fields that frame the
  body themselves are kept.

- **`Storage.usage()` asks the file system instead of running `df` (#944).** It took about 1.2 ms per call and
  failed with `unsupported` where no `df` was installed; it now calls `statvfs` and reports exact bytes.

- **A TOML date-time with both `Z` and a numeric offset is refused (#947).** `1979-05-27T07:32:00Z12:30` was read as
  +12:30; RFC 3339 allows one or the other, so it is now `InvalidToml` ("invalid fixed offset").

- **Reading an XML plist no longer scans character by character for its delimiters (#948).**
  `PlistXmlSource.until` compared codes at every position after building the text's character array; one
  substring search replaces it (20 000 searches in 600 characters: 0.24 s → 0.03 s).

- **An HTTP/2 server session ends cleanly when its input ends early (#949).** Input that stopped right after the
  preface failed with `FinishedFutureGroup`: the reader reached the end and sealed the session's loops before the
  writer joined them. The reader and the idle timer now wait until every loop is registered, the writer last, so
  a queued GOAWAY is also delivered.

- **`Host().name()` asks the system instead of running `hostname` (#950).** It took about 1.4 ms per call and
  failed where no `hostname` tool was installed; it now calls `gethostname` (2 000 calls: 2.8 s → under 0.01 s).

### Changed

- **An `async destroy` guard costs what a deferred close costs (#329).** A guard with its own async destroy,
  created and ending in one scope of an async action, is now destroyed directly at the scope's exits, awaited
  shielded as before, without a cleanup region: 2 million guarded calls take 0.186 s instead of 0.333 s, against
  0.181 s for `defer await guard.close()`. Cancellation, failure linking and destroys that suspend behave as
  before; guards that share a scope keep the region. Nine cleanup guards of the HTTP client and server, HTTP/1
  bodies and sessions, HTTP/2 serving and TCP connection attempts now use `async destroy` instead of a deferred
  close (throughput unchanged within 1%); the TCP race guard keeps its deferred close, since it reaches the
  connection its action returns. A region holding a single async-destroy object also closes on a faster path.
- **Slow std actions found by the benchmarks, sped up (#943).** ECDSA verifies on aws-lc and signs from the
  secret scalar alone, still with RFC 6979 deterministic nonces: a P-256 signature plus two verifications takes
  178 µs instead of 550 µs, and verifying a certificate chain 178 µs instead of 503 µs. Locale tags no longer
  rebuild the IANA alias tables or change case through string splitting per call (`Locale("ru")` 7.1 → 1.3 µs,
  `LikelyLocale` 47 → 5.6 µs, `LocaleFallbacks` 29 → 6.7 µs, `LocalizedDate` 73 → 33 µs); gettext tokenizes
  plural formulas and lexes PO strings and directives without regex (`ParsedPo` 47 → 10 µs per entry,
  `GettextCatalog` 131 → 48 µs in the benchmark); regex match cursors ask the runtime once per match; one-shot
  DEFLATE, zlib and gzip reuse pooled miniz engines and small buffers (round trip of 8 bytes 26 → 8 µs); tar pads
  and checks zero blocks in bulk (round trip 78 → 62 µs). `UrlParts` keeps the host it validated and its
  canonical text, so cookies, proxies, WebSocket origins, HTTP/2 fields and redirects stop re-parsing it (cookie
  jar store 110 → 46 µs, HTTP/2 request fields 31 → 17 µs); the HPACK static table builds only the row asked for
  (28 → 3.7 µs per decoded block); XML-RPC, IMAP responses and X.509 names lose repeated scans and per-call
  regexes. `LocalizedDate` reads the few CLDR fields a format uses instead of all 179 of its profile (35 → 27 µs).
  `JUnitTestReport` writes its fixed XML directly instead of building and re-checking an XML tree
  (250 → 33 µs for two cases). SQLite reuses idle worker threads for new connections, sets foreign keys in
  one call, and its replies no longer make the waiting scheduler turn the event loop: an INSERT takes 7.5 µs
  instead of 19.6 µs, opening and closing an in-memory database 27 µs instead of 41 µs.
- **Format natives: rewritten where the numbers allow, measured where not (#13).** Dot-segment removal in URLs,
  most of `uuid` (parsing, printing, version, variant, v4/v8 layout), text indentation, CSV reading (whole and
  streaming; 0.7–1.3× the native time, 8 natives retired), TOML reading (0.7–1.2×, 16 natives retired), the
  XML tokenizer under xml and plist (1.0–1.1×, 11 natives retired) , the HTML tokenizer with entity decoding
  (0.7–1.3×, 12 natives retired) and time patterns (`FormattedDate`, `FormattedLocalDateTime`; 0.7–1.2×, 5 natives
  retired) are now Okkama; the
  native `wrap` and `shorten` became linear on long lines (75 KB on one line: 44 ms → 0.16 ms); 30 dead natives
  (template, json, bigint) are gone. `diff`, hex, base32/64/85, quoted-printable, `dedent`, `wrap`, `shorten` and
  `uuid_named` stay native on measured evidence (2–30× slower in Okkama). `docs/format-natives-13.md` records every
  module's disposition and numbers.
- **std uses `contains` and `find` instead of reduce and split tricks (#260, part 2).** Equality membership through
  `reduce` is `contains` in 16 modules; a digit's value read through `split(...)[0].length()` (plist) and a
  position through `split(...)[0].length()` (server-sent events) are `find`; locale tags and mail check single
  characters with `contains`.
- **std checks text with the builtins (#260, part 1).** Containment written as `text.split(part).size() > 1` (or
  `== 1` for absence) is `contains`, prefixes and suffixes compared through `slice` are `starts_with` and
  `ends_with`, across 54 modules (156 sites); the gettext `contains` helper is gone. Behaviour is unchanged, except
  that a few unguarded checks of an empty text answer false instead of failing on the slice.
- **Mailboxes and saved cookie jars are written atomically and durably (#934).** `mail/mbox_store` and
  `SavedCookieJar` replace their files with `TemporaryFile.replace` / `File.replace` (fsync, rename, directory
  fsync) instead of a temporary file moved without fsync.
- **std speaks `int`, not `BigInt` (#511).** The language's `int` is arbitrary precision, so 125 std signatures that
  took or returned `BigInt` (JSON and plist integers, database values, sizes, HTTP lengths, counters, durations, …)
  take and return `int`. Quotients still truncate toward zero and remainders keep the dividend's sign; every
  bounded power over untrusted input keeps its bit budget through `BoundedPower`. `BigInt` stays as a type.
  Migration: `Json(BigInt(n))` → `Json(n)`, `DbInteger(BigInt(n))` → `DbInteger(n)`,
  `duration.nanoseconds().int()` → `duration.nanoseconds()`; `docs/std-int-511/inventory.md` lists every change.
- **std template: one engine over Json (#178).** `template/engine` adds `Template(source:, escaping:, partials:,
  limits:)`, compiled once and reused (`string(data)`, `write(data:, destination:)`), with `TemplateEscaping` (text,
  html), `TemplatePartials`, `TemplateLimits` and `TemplateError`. The language stays small (values, dotted paths,
  `{{.}}`, sections, inverted sections, partials, comments; no expressions), and every JSON kind has defined value
  and section semantics.
  - **HTML fails closed.** Values are escaped in text and in quoted ordinary attributes (id, class, title, alt,
    role, lang, dir, aria-*, data-*); every other place is refused before writing. Sections, inverted sections and
    partials must leave the HTML context as they found it; partials are analysed in each context they are
    included in. There is no raw-output bypass.
  - **Partials.** Only reachable partials compile, each once; a missing or broken one fails before output;
    recursion is bounded by partial depth, iterations and output.
  - **Legacy types are adapters.** `SectionTemplate` and `HtmlTemplate` render through the engine with their API
    and error types (`HtmlTemplate` now accepts sections and refuses partials). `TemplateBindings` keeps its values
    in one Json document (no linear lookup, no quadratic duplicate check; a path that is both a value and a prefix
    is `DuplicateTemplateValue`, found on first lookup); the libraries look names up through a map; `TextTemplate`
    stays the flat loop over the shared scanner.
  - **Speed.** Rendering is 3–9× faster than before (one-off release measurement).

## [0.6.1] — 2026-11-22

0.6.1 makes Sparrow faster where 0.6.0 paid for its rebuild, and brings the REPL back.
- **JIT.** Small static methods are inlined into their callers (#926, #927), and closure calls go straight to
  the body (#928). Role devirtualization was measured and not adopted.
- **Async ownership costs less** (#932): Futures join regions without graph walks, frames without resources are
  0.5.8's size, and a temporary Future awaited at once belongs to the awaiting frame (owner's decisions).
- **Collector.** It waits for 4 MB (#920), skips idle pages (#538), counts statistics without distorting (#918)
  and caches return addresses in the root scan. A generational collector is no-go (#919).
- **`okkama repl`** is back (#588): one live session with real ownership lifetimes and line editing.
- **Language:** the compact `if c: a else: b` (#921).
- **Speed.** Micro-benchmarks against 0.6.0: −10.8% by geometric mean over 35 reliable pairs (closure-call −50%,
  closure-create −31%, method-call −30%, recursion −29%, role-call −23%); async-await, spawn and
  cancel-async-cleanup −14…41%, inconclusive pairs. The ladder: 02-calls −26%, 09-closures 73 → 31 ms.
- **Fixed before the release:** a callee with a loop is no longer inlined (micro `float` +55% on Linux).

### Added

- **The collector's benchmark set, `bench/gc` (#917).** Six workloads (a large long-lived heap, big-integer
  churn, a tiny live heap with resources, the same by deep recursion, a burst and reuse, payload maps) and
  `run.py`, which A/Bs builds on them: steady time (median and IQR over shuffled processes), peak RSS,
  instructions, and from `OKKAMA_DEV=gc` collections with root, mark and sweep times. The v0.6.0 baseline is in
  `okkama-docs/benchmarks/gc`; it shows the root scan growing with stack depth (65.7 of 108.6 ms collecting at
  ~100 000 frames).

- **Compact `if`: `if condition: a else: b` (#921).** The same `if` with one expression per branch, built by the
  parser as the block form (each branch a block holding its expression), so analysis, lowering and the runtime
  are unchanged. Both branches are required; a branch is an expression, never a block; the forms do not mix.
  `else:` goes to the nearest `if`, and `else` followed by `:` never starts a fallback, so a branch's own
  fallback takes parentheses: `if ready: (cache else 0) else: 1`. `okkama fmt` keeps the compact spelling. Book
  11.6, spec 8.11 and the grammar, conformance `L03.if.compact`/`L03.if.compact-without-else`, VS Code 0.11.0.

- **`okkama repl` is back, on Sparrow (#588).** One live session: statements, expressions, declarations and
  imports.
  - Variables keep their values in the heap, and only the new input runs.
  - Resources follow their variables: destroyed once when a variable is rebound or dropped, and on `:reset` or
    exit, in reverse creation order.
  - Async cells work. Closures and Futures are not kept.
  - A declaration that would change how earlier values are owned is rejected.
  - On a terminal, input is line-edited: the arrows move the cursor and walk the history (`~/.okkama_history`),
    and Ctrl-R searches it.
  - Under it:
    - `Runtime::session` and `Runtime::extend`: append-only growth of a live runtime, prepared and then committed
      by steps that cannot fail;
    - `okkama_sparrow::session::extend`: a recompiled session merged into the published numbering.

### Changed

- **The root scan resolves each return address once per collection (#916).** A deep stack repeats a few return
  addresses; a 64-entry cache in the frame walk spares the two binary searches (code ranges, stack maps) per
  frame. `bench/gc` deep: roots 14.6 → 6.0 ms, steady 10.3 → 9.3 ms.
- **Small methods are compiled into their callers (#926, #927).** The JIT inlines a small static callee (a
  synchronous Okkama function of up to 24 instructions, without handlers) into a synchronous caller, one level
  deep, so a recursive function inlines itself once. The program cannot tell: an inlined entry is still a step,
  and a failure in it has the callee's frame in its trace and reaches the caller's handler, as a call would.
  `SPARROW_CORE_NO_INLINE=*` turns it off. Steady state: 02-calls −26%, 01-arith −7%, 10-app −5%; compile time
  +1–2 ms, machine code +4–8%.
- **Async ownership costs less (#932).** None of the ownership rules change.
  - A Future whose retained inputs reach no free identity joins a region without the resource walk.
  - A failure without cause or secondary skips the payload walk.
  - An async body without inputs publishes its outcome as it completes.
  - `await` and the consuming `await` share one runtime body.
  - Programs without resources keep no retained-argument tail in their frames.
  - A closing region sorts its slots in place and reuses its queues.
  - Owner's decisions (2026-11-21):
    - An async frame keeps its ownership regions behind the registers, and only in programs with resources: a frame
      without resources is 0.5.8's size again (−25% heap per Future).
    - A temporary Future awaited at once belongs to the awaiting frame, as in Rust, Kotlin and Swift. It joins the
      scope's region only on the await's unwind edge, so the normal path tracks nothing (`t/lang/awaited.ok`).

  Instructions per iteration against 0.6.0: cancel-async-cleanup 14234 → 9901 (0.5.8: 7130);
  async-await 824 → 788, spawn 860 → 832, channel 1672 → 1651 (0.5.8: 716, 760, 1420).
- **A closure call goes straight to its body (#928, part 1).** Every call of a function value went through the
  runtime's helper (arguments spilled, a call into Rust, an arity trampoline). Machine code now reads the
  function from the closure, and for a synchronous body with up to two captures calls it directly with the
  captures from the closure's fields; async bodies, more captures, statistics and `SPARROW_CORE_PLAIN` keep the
  helper. 09-closures in steady state 73.1 → 31.4 ms (Java: 8.6), closure-call 8.4 → 4.7 ns, closure-create
  26.6 → 18.7 ns, filter-map −8%.
- **The collector waits for 4 MB of allocation, not 1 MB (#920, owner's approval).** After a collection the next
  one comes when max(live, 4 MB) has been allocated. `bench/gc`: steady time −11% on ownership, −17% on
  payload, −28% on deep, −9% on burst, unchanged on bigint and tiny; peak RSS +1–4 MB (+12.6 MB on burst), the
  same at 10 and at 100 iterations. An adaptive floor (by survival rate) was measured and rejected: never better,
  more memory on burst.
- **The sweep keeps idle empty pages without walking them (#538).** A page that held no live cell at the last
  sweep, and whose free chain no allocation has taken since, is empty again by construction; the sweep keeps
  its chain instead of visiting every cell. A page's chain taken by the allocator marks the page for the next
  walk. `bench/gc` against release/061: sweep −8 to −12% on ownership, bigint, burst and payload; steady time
  −3 to −4% on ownership, burst and payload.
- **Statistics no longer slow the sweep (#918).** `SPARROW_CORE_STATS` counted every live cell into a sorted map
  during the sweep (14.1 ms of sweep against 2.8 ms without, ownership.ok); it now adds into an array per kind and
  object descriptor and builds the report once per collection. Sweep and mark times with and without statistics
  agree within noise.

## [0.6.0] — 2026-11-21

0.6.0 is the rebuild ("Tweed"). Ownership is tracked per instance on Tomato's pipeline: a resource is destroyed
by the scope that owns it, directly when it never leaves that scope (#909) and through a region otherwise, and its
identity lives in the object (#528) or the Future's frame (#931). Futures own their fresh inputs and channels own
the messages they buffer (#587, #915). Sparrow is the only engine: the IR interpreter (#584), the JVM backend (#585)
and the experimental Champ runtime with OIR-2 (#911) are gone, and `okkama build`/`okkama run` take no target or
engine.
- **Language.** `match` gets compact cases (`case P: value;`) and the `?? … !!` selection is removed (#893); a case
  that can never run is an error (#286); a successor Future can be handed on as a plain one (#790); `LockGuard` and
  `Permit` are resources (#846); arrays played as `Sequencing`/`Cursor` throw the roles' errors (#769).
- **Speed.** Micro-benchmarks against 0.5.8: −18.7% by geometric mean over 49 reliable pairs (destroy −81%,
  float −72%, match −32%, try-catch −30%, rat −20…27%); the language ladder −15% (11-ownership −75%). Async code
  pays for ownership: async-await +27%, channel +17% (#932, next release). The hardening audit's performance
  tickets are done (#432): handles 184 → 48 bytes (#439), tokens 88 → 56 (#471), JSON parse and write without
  extra copies (#468, #466), regex scratch and spans (#463, #464), field accessors inlined by the JIT (#541).
- **Fixed before the release:** the collector's sweep loop (#922), frame pointers in Linux release builds (#930).
- **Tooling.** The Wave CI runs every test target and fails on a failing conformance case; development
  instrumentation (`OKKAMA_DEV`) is compiled out of release builds.

### Changed

- **A Future keeps its ownership identity in its frame (#931).** Since #581 every Future of a program with
  resources got its serial and owner through two hash tables (the identity map and the collector's watch list),
  and every ownership step on it hashed. They are two words at the end of the frame now, as #528 did for
  objects; only a Future a group lists keeps a side entry for its groups. `cancel-async-cleanup` 17.9k → 14.1k
  instructions per iteration (1056 → 730 ns); async-await, spawn and channel pay the two words (+1–1.5%).
  Programs without resources keep 0.5.8's frame size.
- **Linux release builds keep their frame pointers (#930).** The collector finds its roots by walking frame
  records, so `okkama-rs/.cargo/config.toml` forces frame pointers on every non-Apple target; the release
  builds' `RUSTFLAGS="--cfg okkama_release"` (packages, `tools/package.sh`, `make build`) replaced that
  setting since the development instrumentation came in. Each of them now passes
  `-C force-frame-pointers=yes` too.
- **The collector's sweep is back to its 0.5.8 speed (#922).** The cell loop of #538 phase A (per-cell counters
  and an extra kind test per cell) cost ~5% of all instructions on allocation-heavy programs; the ladder's
  04-bigint and 07-objects ran 7% and 6% slower than 0.5.8. The loop has its old shape again, and the sweep
  counters of `OKKAMA_DEV=gc` are per page (cells visited, in full pages, in empty pages). 04-bigint 2180M →
  2075M instructions (225 → 210 ms), 07-objects 259M → 251M (20 → 17 ms).
- **The JIT compiles a call of a field accessor as the load itself (#541).** A method whose whole body returns a
  field (`x() is int { x; }`) costs no call; its entry still counts as a step, so step budgets see the same
  program. Two accessor calls per loop round: 96 → 50 instructions, ~9.9 → ~6.0 ns. A general inliner (methods
  that compute and can fail) is deferred until failures can name inlined frames; see `docs/inliner-541.md`.
- **Worker values are serialized with one frame per open container (#452).** A map is read through its
  iterator instead of a copied entry list, and an array's elements are not pushed onto a work list; the
  traversal's scratch is bounded by depth. The wire format is unchanged.
- **The language server shares document text and parses a file once per check (#472).** Open documents'
  text and their last good inspection are shared (`Rc`) with the loaders' overlays instead of copied on every
  check, and the full parse that decides test mode is the first pass's parse (without test items it is also
  the production parse). Diagnostics unchanged.
- **Tokens take 56 bytes instead of 88 (#471).** A token's literal payload was sized by the float literal
  (three strings); it is boxed now. About 165 000 tokens per MiB of source: 14.6 → 9.3 MB of tokens per MiB;
  parsing all of std (499 files, 5.3 MB) unchanged at ~73 ms.
- **Native handles take 48 bytes instead of 184 (#439).** Every slot of the handle arena paid for the largest
  provider state; the three large ones (an open rooted file, a directory listing, a temporary directory) now
  live behind a box, allocated once per open. 100 000 live parsed JSON documents: peak RSS 92.6 → 71.0 MB,
  time unchanged.
- **Enum case duplicates are found with a set (#475).** Registration kept a growing list and searched it
  for every case, quadratic in the number of cases; the ordered list still gives the ordinals, a set answers
  "declared already?". Checking an enum of 16 000 cases: ~425 → ~115 ms (≈100 ms of it start-up); the same
  diagnostics, in the same order.
- **Base85 and quoted-printable encoders reserve their output (#467)**, as base32/base64 already did: five
  characters per started 4-octet group, and the input size. Pre-sizing UTF-16/32 output was measured and
  rejected: counting the units costs more than the reallocations it saves (UTF-16 +15–30%, UTF-32 even), and
  the buffer is transient either way.
- **JSON writing keeps scratch to the depth of the tree (#466).** `string()`, `pretty()` and `pointer()` walk
  one frame per open container instead of queueing every child of a wide container, write escapes, numbers and
  pointer tokens straight into the output (no `format!` per control character or per number) and copy unescaped
  runs whole. A 2000-element document written compact and indented: about 19% faster; output is byte-identical.
- **JSON parsing reads the UTF-8 text directly (#468).** The parser walks the source bytes instead of a
  `Vec<char>` copy (4 bytes per character, kept alongside the text), so a parse state holds a quarter of the
  memory for ASCII input, and a 100 KB document parses about 6% faster. Error offsets, lines and columns still
  count characters.
- **Regex results are shared, not copied (#464).** A query's spans and a parsed replacement template are cached
  behind `Rc`: repeated readers and the match a query produces share them, and only the strings handed to the
  program are copied.
- **Regex search reuses its scratch (#463).** The NFA simulation keeps two state frontiers and swaps them, stamps
  its visited marks with a generation (cleared in O(1)) and reuses one ε-traversal stack, instead of allocating
  all three for every input character: a search over 900 characters is 24% faster without captures and 15% with
  them (host, `\d+x` and `(\w)(\d+)x`).

- **`match` gets compact cases; `?? … !!` is removed (#893).** A case body is a block or `case pattern: value;`, and
  the two forms mix in one `match`; `case _` is the remainder (another spelling of `else`). Nothing else about
  `match` changes: one evaluation of the subject, only the chosen case runs, bindings stay in their case, the
  usual exhaustiveness, repeated-case and typing rules. The experimental `?? … !!` selection is gone from the
  lexer, parser, AST, checker, formatter and the VS Code grammar (0.10.0); `??` is now a syntax error that points
  to the compact form. A two-way choice on a `bool` is an `if` expression. 190 uses in std, examples, t/ and
  conformance were migrated with the compiler's own spans and enum names; the t/ generator writes compact
  cases and now also nests them. Book EN/RU 24.3 and spec §15.1 describe `match` as one construct with two case
  forms.

- **A `match` case that can never run is an error (#286).** A repeated enum case (`Duplicate variant pattern`), a
  repeated literal (`Duplicate case pattern`) and an `else` after cases that cover every value of an enum or `bool`
  (`Unreachable else: the cases already cover every value`). Thirteen dead `else` branches in std were removed.
- **More resources are destroyed directly, without a region (#909).** The `statics` pass no longer follows the
  unwind edge of a block that cannot fail (a deferred action's `fail.secondary`), which kept every resource of a
  scope with a `defer` inside a `try` dynamic: static resources over the corpora 129 → 198. Its reach is now judged
  from the code after the creation, not the creating block, whose own failure path never has the value.
  `OKKAMA_DEV=lower` names each rejection reason in detail.

- **A channel message never outlives the resource it carries (#915).** Book 20.2's pins: an accepted message pins
  the resources another owner keeps until delivery and the end of the receiving scope. An owner that ends first
  (an async helper's input, a sender's local, any outer scope) hands the resource to the channel, the receiving
  Future or the scope that took it, instead of destroying it under the receiver. A receiver that is done first
  leaves the resource with its owner, so source aliases keep working. New corpus program `channel-pins`.

- **A successor Future can be handed on as a plain Future (#790).** `Future<^C>` (an async successor's Future)
  is accepted where `Future<C>` is expected: an argument, a field, a declared result; a generic holder infers
  `T = C`. That handoff uses the obligation. A typed local is not a handoff, the conversion goes one way only,
  and there is no `Future<^C>` syntax. OIR gets `future.handoff`, verified for exactly that pair of types (a
  Sparrow `move`). A failed call or initialization no longer adds a must-use error for what it was given.
  Roles with async successor actions now lower: their witness awaits and wraps the result.

- **Arrays played as `Sequencing` or `Cursor` throw the roles' typed errors (#769).** `Sequencing.item(index)`
  outside `0..size()` throws `OutOfRange.because(...)`, `first()`/`last()` of an empty sequence throw
  `EmptySequence.empty`, and `Cursor.item()`/`successor()` at the end throw `IterationEnded.ended`: catchable by
  type or as `Error`, even when the program does not import them. They were program errors before. Indexing an
  array directly (`values[i]`) and the array's own actions are unchanged; `collections/sequence` now imports
  `error`.

- **`LockGuard` and `Permit` are resources (#846).** A guard or permit nobody closed is released when its owner
  goes: scope exit, early return or unwinding, like any object with a `destroy`. `close()` still releases it
  earlier, and the capacity comes back once. A granted guard is an identity before its Future publishes it, so a
  returned guard follows its taker and a cached one stays held across borrowed awaits.

- **A Future owns its fresh inputs; an async action releases the unused ones when it completes (#587, OIR-2
  §10.1).** Fresh call arguments belong to the Future (its INPUTS) instead of the caller's scope. When an async
  body's action completes, what its result does not keep is destroyed before the Future publishes the result
  (async destroys are awaited, shielded from cancellation; a destroy failure becomes the Future's failure).
  Runtime drivers (collectors, channel operations) keep their inputs until the Future itself closes (#845).
- **Channels own the messages they buffer (#587, OIR-2 §7.3).** An accepted fresh message belongs to the channel
  until it is delivered, then to the receiving Future; a rendezvous hands it straight over. Unread messages are
  destroyed when the channel's last capability (the channel or one of its endpoints) goes; a cancelled blocked
  send destroys its own message. Before, the sender's scope destroyed a message even while it was still buffered.

- **Ownership gate on 2026-11-21 (release/0.6.0 at 9f3740325).** In the container, 11-ownership takes 7.8 ms against
  CPython's 27.5 and Go's 5.1; micro `destroy` takes 20.6 ns (Tomato 114.6, CPython 213.8). bench/ownership/README.md.
- **Ownership on par with CPython, measured against Go too (#903).** The container gate (`bench/ownership/run.py`,
  1 CPU, now with a Go 1.23 column) after #528 and #909 2b:

  | | Tomato | Tweed | CPython | Go |
  |---|---:|---:|---:|---:|
  | 11-ownership, ms | 116.3 | 24.4 | 29.8 | 5.0 |
  | micro `destroy`, ns | 118.5 | 47.1 | 212.2 | 3.2 |

  The plain twin runs in 5.2 ms against Go's 5.0, so what separates Tweed from Go was the ownership tax, which
  #529 then cut by more than half (11-ownership on the host: 21.7 → 9.5 ms).
- **Fast paths and inherited summaries (#529).** Machine code decides `region.track`/`adopt` and the
  per-instance identity of `obj.new` from the object header, and calls the runtime only when the value may
  reach a free identity (per 11-ownership round: 604k region-add calls → 2.8k, 100.7k identity calls → 801). An
  adopted big array is summarized at once, and slices, concatenations and map merges of summarized parts are
  summarized at birth, so the versions of a map grown by `reduce` are not walked again (walk steps 111k → 15k).
  `SPARROW_CORE_PLAIN` keeps the helper path. #526 (fusing track and adopt) is closed as not needed.
- **Static resources (#909 2b).** A resource created, used and dying in one scope of one function is destroyed
  directly at the scope's exits, with no region. The new pass `statics` (in `OKKAMA_IR_PASSES`) reuses the
  ownership census (`ir/ownership.rs`) for the escape question and adds only type, region and dominance
  conditions. New Sparrow instructions `resource.pin`, `resource.leave` and `resource.unwind` (opcodes 158–160,
  SPB 16). micro `destroy`: 117 → 47 ns.
- **Resource identity inside the object (#528, layout chosen by the owner: +16 bytes).** An object with a
  destroy of its own keeps its serial and owner in two hidden words after its fields, instead of a hash map with
  a watched entry per resource. Frames and objects without a destroy of their own keep the map. micro `destroy`
  −24%, peak memory with 100 000 live resources 158 → 106 MB. The +8-byte packed layout was measured and
  rejected (okkama-docs/runtime/identity-layout-528.md).
- **Static resources reach further (#909 2b).**
  - **Scope.** A resource from a factory (not only a constructor), in an async body, or as the oldest member of
    a region whose newer members close first is static too.
  - **Machine code.** It numbers inline identities, pins and calls a static resource's destroy directly. Stats,
    devtrace and a destroy trace keep the runtime path.
  - **Measured.** Static resources over t/, examples and bench: 13 → 35. micro `destroy` on the host: 50 → 31 ns.
  - **Devtrace.** `OKKAMA_DEV=lower` counts why a value stays dynamic.
- **Regions are made when they first hold something (#530).** Machine code enters a scope's region as nothing; the
  first add with something to own, or a transfer into it, makes it. Most regions stay empty and cost nothing:
  11-ownership allocates 20 MB instead of 51 MB per three rounds, collects 9 times instead of 24, and a round
  takes 7.5 ms instead of 9.5 ms on the host.
- **One ownership linearity check (#910).** After the IR passes, every region and static resource is opened once,
  used only while open and closed exactly once on every path, failure paths included. It runs in debug builds and
  with `OKKAMA_VERIFY_OWNERSHIP=1`, never in release.
- **Big async bodies keep their registers in their frame (#552).** No copy per `await`: compiling an action with
  300 awaits goes from 2.8 s to 0.22 s.
- **Devtrace by site (#912).** `OKKAMA_DEV=runtime` counts identity requests and region adds by `function:pc`; the
  lowering counts ownership operations per function. `OKKAMA_DEV=jit` reports machine-code memory: bytes requested
  and pages finalized (#457).
- **Late edges (#907).** Each value that gains a reference after it is built (`Atomic.replace`, a Future's
  outcome, in-place payloads, `obj.init`, `once` slots) is accounted for, so a container summary stays true
  (docs/map/ownership.md). An adopted array holding Futures is not summarized.

### Fixed

- **A fresh value made by a `defer` on an early return.** It was tracked in a nested scope the return had already
  closed, so it was never destroyed. The linearity check (#910) found it.
- **Futures that outlive their owners (#817).** A Future still running when its owner closes detaches to a root
  region instead of being lost, and a member started into a group whose owner already closed settles on its
  own: closed at the call if it finished, detached otherwise. After shutdown, a root closer destroys the
  detached outcomes. Before, those outcomes were never destroyed.
- **Futures a collector's sequence makes (#845).** The fresh Futures a user `Sequencing`'s `item` returns to
  `Raced`, `Settled` and the other collectors belong to the collector's driver. Their outcomes are destroyed
  once, newest first, when the awaiting scope ends; before, never.
- **#797:** a driver's program failure reaching the caller through `await` passes a `catch e is Error`, as the
  language spec says (9.5). It already did; a test now pins it.

- **Tweed 2a, fast paths of the ownership runtime (#909).**
  - **Identity bit.** An object with a resource identity carries a header bit (`IDENTITY`). Region adds,
    resource walks and structure indexes test it before looking the identity up, so values that are not
    resources (12 of every 13 region adds in `examples/`) skip the hash map.
  - **Small closes.** A region that fits its inline slots sorts its entries on the stack.
  - **Measured on the host, same build A/B:**

    | Benchmark | Before | After |
    |---|---|---|
    | micro `destroy` | 130 ns | 112 ns |
    | `destroy-observed` | 124 ns | 103 ns |
    | 11-ownership | 26.1 ms | 24.7 ms |

  - **What remains** is the identity map itself. Moving the identity into the object is #528 (OH-04), a
    representation for the owner to approve.
- **`okkama build` has no target selection, and Blade has no engine (owner, 2026-11-20).**
  - **CLI.** `--target` and `--backend` are gone: `okkama build FILE -o OUT.spb` always writes Sparrow
    bytecode, and either flag is now an unknown option.
  - **Blade.** `blade.toml` loses `[build] target` and `[run] engine`. Blade answers an old key with
    "[build] target is gone: Sparrow is the only engine; remove the key". `blade new` no longer writes them,
    and `blade build` calls `okkama build … -o`.
  - **Docs.** The README, LLM-GUIDE, the Book, the Sparrow Book and the Bible (ch. 23) follow.
- **Champ is removed (#911, owner's decision).** Tweed is built on Tomato's pipeline, so the static-ownership
  attempt goes, about 355k lines including fixtures:
  - **OIR-2:** the `okkama-oir` crate, `lowering/oir2` and `codegen/sparrow_oir2`.
  - **SPB 17:** the loader and its proofs, `okkama-sparrow/src/spb17`. The word representation it shared with
    Tomato (`Repr`, `TraceSlot`, `OBJECT_KIND`) is now `okkama_sparrow::layout`.
  - **The Champ runtime and JIT** (`sparrow-core/src/champ`, `jit/champ`), and the `champ-abi` feature with
    every block it gated.
  - **Tools and tests:** the Champ tests and harnesses; the conformance adapter's `champ` engine, its blocker
    ranking and container script; the verifier differential; the P1 two-toolchain ownership oracle; the OIR-2
    reference model. The corpus runners lose `--pipeline oir2` and the `champ` configuration.

  The code maps now describe Tomato's pipeline. No rule is implemented in more than one ownership layer any more
  (`docs/map/rules.md`).
- **One engine, no `--engine` (owner, 2026-11-20).** Sparrow is the only engine: the IR interpreter (#584) and
  the JVM backend (#585) are gone.
  - **CLI.** `okkama run` no longer takes `--engine`, which is now an unknown option and a usage error.
    `OKKAMA_ENGINE` and `OCS_RUST_ENGINE` are ignored; the OCS capabilities always report `sparrow`.
  - **Callers.** The scripts (t/, the micro check, examples, the Bible's examples, std tests, okgen, PGO,
    packages, the ownership oracle, persistence A/B), the tests and the docs no longer pass it.
  - **Old toolchains.** `bench/micro/run.py` passes `--engine` only to a toolchain that still knows it: before
    #584 its default was IR.
- **Ownership gate against CPython (#908).** `bench/ownership/run.py` runs Linux builds of Okkama and CPython 3.13 in
  the same container: the 11-ownership program and its plain twin, plus the micro pairs. On 2026-11-20:

  | | 11-ownership |
  |---|---|
  | Tomato | 100.5 ms |
  | Tweed after #905/#906 | 23.0 ms |
  | CPython | 28.2 ms |

  The owner's target (ownership on par with Python) is met on this program. A resource still costs ~100 ns per
  call (micro destroy): phase 2, #909.
- **Tweed: a resource walk goes through a container's structure index (#906).**
  - **The index.** An immutable container (array version, closure, persistent map, box) keeps the children
    that may hold an identity. It is found once and dropped when the collector reclaims the container.
  - **No more resets.** Objects that are not identities stay leaves (#905), so the index is structure, not
    ownership, and never goes stale. The ownership summary, by contrast, is reset whenever an old identity
    becomes free.
  - **Not indexed:** buffers past their frontier and mutable payloads.
  - **11-ownership:** walk steps 1.7M → 111k, 29 → 26 ms on the host. Most of the remaining tax is rebuilding
    the indexes of the intermediate maps of a `reduce` accumulator. Region tracking of those versions is
    phase 2 (#909).
- **Tweed, step 1: an object is tracked per instance, not per type (#905).** Tomato gave a resource identity
  to every object whose *type* could reach a `destroy`. On 11-ownership that is all 100 000 `Record`s, through
  a `Ledger`-role field that one implementation, `Vault`, closes. An object without a destroy of its own is
  now an identity only when its fields, as built, may reach one: an identity, a container, or a reference
  field not yet initialized. Objects are immutable, so a leaf stays a leaf.
  - **11-ownership:** 84 ms → 27 ms (host, gate build; Python 30 ms). 99 900 identities are skipped, region
    closes drop from 100k to 503, and walk steps from 2.9M to 1.7M.
  - **Scope of the rule.** It applies only to objects the program builds (`obj.new`, `obj.next`,
    `variant.new`) whose type is not a builtin, has no destroy and no `once let` slot. Runtime objects such as
    groups and driver results, whose contents arrive later, stay per type. In the first version the Wave CI
    caught a FutureGroup judged a leaf: the Bible's 20-keeps never closed its lent lamp.
  - **Tests:** behaviour tests with a mutation check (`tests/tweed_ownership.rs`).
- **Development instrumentation across the pipeline and the runtime (owner, 2026-11-20).** The new crate
  `okkama-devtrace` adds events, counters, timers and dumps, switched on by `OKKAMA_DEV` (categories, function
  filters, `dump`) and written to `OKKAMA_DEV_OUT`.
  - **Compiler.** Every OIR-2 stage is timed and sized, with per-function dumps (a new
    `text::print_one_function`). own records why each scope settles dynamically, the operations it emits and
    the work and memory of each function's analysis, including budget exhaustion. Verifiers record their steps
    and rejections. SPB 17 records codegen and each load check's time, plus the rejecting check with its
    function and a listing.
  - **Runtime.** The calls of every Champ helper and Tomato region helper, allocation, GC and JIT.
  - **Release.** Release builds compile it out with `--cfg okkama_release`: make, PGO, packages.
- **More code runs on Champ, in the Wave CI (#894, owner's decision).** The conformance job also runs, on the
  binary it built: the t/ suite (50 668 checks; `tools/t/run.py` has a `champ` configuration, `--champ-okkama`), the
  micro-benchmark programs against their oracles (moved from okkama-docs into `bench/micro`; `check.py` checks
  N=17 and N=31 without timing), `examples/` and the Bible's 240 examples (copied into `examples/bible`, with
  `check.py`). On Sparrow a failure fails the job; on Champ the failures are ranked by reason in the summary.
- **`rat.numerator()` and `rat.denominator()` return `int` (#743, owner's
  decision).** They returned decimal strings because a part could exceed the
  old `int`; since `int` is exact and unbounded (#189) every part fits. The
  denominator of the canonical form is positive. Migration: code that joined
  a part as text writes `.string()` (`r.numerator().string() + "/" + ...`),
  and a check such as `r.denominator() == "1"` becomes `r.denominator() == 1`.
  The compiler, Tomato, Champ (OIR-2 `rat.numerator`/`rat.denominator` and
  SPB 17 `rat.ext` now yield `int`), the IDE completion, the Book, the
  standard library (ten call sites), `L02.rat.constructor` and `t/op` follow.

### Fixed

- **A child started into the caller's group as a temporary keeps what it borrows (#914).** `group.start(
  Reader().later(lamp, gate))` closed `lamp` when the starting action returned, and the child read it after its
  destroy; `let child = …; group.start(child)` was right. `FutureGroup.start` adopted a fresh Future into the
  group, so the closing scope no longer handed the group the values the Future borrows. Now the group only lists
  the Future, the scope that made it keeps it, and its close hands both to the group, as for a bound child. The
  Bible's 20.9 states the rule for both forms.
- **A scope's close envelope covers what settling the function's Futures may release (L13, #847).** On Champ,
  `L13.migration-and-restart` (awaits in a branch, over SQLite) stopped at `D18_EXECUTOR: merge envelope omits
  destroy failures`. A close that settles a Future's duty, or entries admitted at run time, may release the outcome
  or the unstarted inputs of any Future the function creates; own now adds their destroy failures to every scope's
  envelope of such a function, as the loader assumes.
- **std's TCP race gets through B9 and codegen on Champ (#847).** B9 no longer carries a binding across an edge that
  leaves the binding's scope (Fable's ruling), and codegen admits a static split of an object that holds a resource
  without a destroy of its own; the loader reconstructs it. The TCP cases stop next at `SPB_SCHEDULE`.
- **The Champ conformance adapter builds with the `gate` profile** (owner, 2026-11-20): release optimizations without
  LTO, as the Wave CI's crate tests. A debug build compiled the SQLite cases in about 90 s, over their 60 s budget.
- **Async tests run on Champ (#570).** A test profile with an `async test` stopped before lowering with
  "async test … (#570)", although the async lowering already took test bodies as fixed roots. The gate is gone:
  `L04.fakes.typed-state` and `L07.test-runner.all-pass-async` pass on Champ (Structural). A silent exit status 4
  from `main` is no longer read by the Champ adapter as an unsupported program (`L01.gram.test.inner-grammar-not-parsed`).
- **An array of Events, or of objects that hold one, compiles on Champ (#891).** Example: `has events is @Event`,
  or std's `@TcpRaceAttempt`, whose attempts keep their gates. own keeps such an array as a
  managed collection of capabilities (references with deps), the loader as closed plain data, and codegen refused it.
  `L08.collect.completions-consumers` and `L08.collect.settlement-order` now print their expected output on Champ.
- **Compiling large async bodies on Champ is about twice as fast (#889).** `L11.sqlite.round-trip` took about
  180 s to compile in a debug build. Now: coro 55 → 4.7 s (one use index per repair series, worklists), low
  52 → 17 s (a close's inventory finds only the blocks it asks for), codegen and the load check 104 → 52 s
  (the composite table is built once for the sunk module, block and root indexes in the evidence pass, a running
  union of failure masks). Register allocation and SPB 17 verification remain the largest parts.
- **An async defer that awaits a method of a captured binding compiles on Champ (#890).** Example:
  `defer await connection.settled()`, in every SQLite program. The defer call's summary kept the capture's
  retention while the async entry's contract retains nothing, and the SPB 17 load check refused the program. With
  this, #806, #888 and the low budget (#889), `L11.sqlite.round-trip` runs on Champ (Structural).
- **An async method that returns a field of `self` compiles on Champ (#888).** Example:
  `async view() is Res { inner; }`. After coro, the body's only parameter is its frame, and `verify_coro` checked
  the summary's field against the frame type: T4 "summary field does not belong to its parameter type". It now reads
  the language signature (continuation 0's slots). std's `Query.rows` and `DbPreparedTransaction.rows` have this
  shape.
- **coro no longer spends its budget on several loops that each suspend (#806).** The reaching-version fixed point
  of SSA repair oscillated (`join` is not monotone), so a `main` with three suspending loops ended at
  `coro: LimitExceeded("steps")`. A block that has merged now keeps its merge until the trivial merges are removed,
  and the program prints Tomato's output (also under GC stress). The coro budget per module rises from 10 000 000
  to 100 000 000 steps: repair scans a body once per value saved across a suspension, and the SQLite programs'
  module needs about 15 000 000. Full on the loops program ends at its step limit (#887).
- **A defer that reads only `self` survives a caught failure on Champ (#798).** Example: std's `QueryRows.next`,
  `defer busy.replace(false)` with a `try` around `await origin.row()`. Closing the `try` scope on the failure path
  kept only what the catch handler reads, so `self` was dropped and `own` stopped at "missing incoming SSA slot".
  The close now also keeps what the enclosing scopes' registered defers capture. `L08.db.query-lifetime` passes on
  Champ (Structural); the SQLite cases now stop at the coro step limit (#806).
- **SQLite programs get past the native signatures and the timeout helpers on Champ (#824).**
  - `runtime/database`'s natives take `@DbCellState`, which `runtime/db` declares. The compiler and the SPB 17
    loader now resolve a table handle in the native's own module first, then as the only runtime module's handle
    of that name, as Tomato matches it by name.
  - A timeout over a clock role that no object implements (std's `SqliteConnection.backup`) synthesizes
    unreachable helpers, as an ordinary role call does (#757). Before, its empty dispatch stopped `own`.
  - The next blocker of the L11 SQLite cases is #798. Full still rejects the uninhabited clock role (#885).
- **A Future that leaves an inner scope or its starter no longer reads a destroyed resource of an enclosing scope
  (#882, Champ).** Example: `{ let f = Reader().read(r, gate); group.start(f); }` with `r` from the enclosing
  scope, or a temporary `group.start(Reader().later(lamp, gate))`. #881 kept only what the closing owner owned, so
  the enclosing scope destroyed `r` while `f` still ran. Changes:
  - A Future detached at a close, or started into the group of another owner, is registered as a borrower of
    every other open owner whose identities it reaches.
  - That owner's close walks its borrowers like its own detached Futures, and keeps what they reach for the root,
    which closes it at shutdown.

  Tomato still destroys first; that is a separate defect of the reference.
- **Full ownership verification no longer rebuilds the whole function's aliases on every edge (#883).**
  An ordinary `main` with 40 calls ran out of the verifier's step budget (Incomplete), and 20 calls
  took 47 s in a debug build. Changes:
  - `define` takes a result's source from its members' current alias classes, so two results of one
    operation share one class. The alias directory stays a partition, and no verdict changes.
  - An edge renames only the classes of the target's parameters and of the forwarded values.
  - `OKKAMA_803_EDGE_CHECK=1`, set by `tools/verifier-differential.sh`, checks the partition and
    compares the class remap with the full remap on every edge.

  Now 20 calls take 19 s and 40 calls complete in 81 s. Full stays quadratic; the remaining scan of
  contained sets is #884, postponed by the owner because Full is a test and CI gate.
- **A function that returns a Future over its own parameter no longer destroys that parameter
  first (#862, #864).** For example, `start(r is Res) is Future<int> { Feeder().feed(r); }`.
  Champ destroyed `r` when `start` returned, and the Future later read it, yet Full
  verification accepted the program. Changes:
  - A binding, whether a parameter or a `let`, is never moved into a Future. The Future borrows
    it and depends on it.
  - A Future now carries the dependencies its `fut.new` names. An await's managed outcome
    inherits them, and its deps say so; a plain outcome inherits nothing.
  - A parameter that a returned Future depends on leaves beside the Future in the result
    packet. The exit's selection names it (ruling (a)), and the caller destroys it at its own
    close.
  - The verifier refuses a result that depends on a parameter declared taken into the result
    while the callee closes that parameter's part (V2).
  - A split's ExternalDeps keeps the selected values' requirements as references.

  Both the ticket's program and two Futures over one parameter now print Tomato's order under
  Structural and Full verification. A Future over a local binding that is returned (#865)
  stays refused until its ruling.
- **A direct creation after a call that returned a Future no longer stops at load (#862,
  ruling (b)).** Example: `await Feeder().feed(Res(name: "direct"))` after
  `let f = Starter().start(…)`, and also after an async role call. The returned duty made
  `main`'s inventory unknown. The `own.split` that `create_future` made of the offered
  packet only to compute its deps then stopped at
  `SPB_STRUCTURE: unknown static packet inventory`. Changes:
  - The operand of `fut.new` is now `deps.of` of each input, combined with `deps.join`, and
    no packet is split. This also applies to a fresh input.
  - An await's outcome does not inherit what the Future owns (its inputs). The body owns those inputs and
    destroys them, and an outcome that refers to one takes it along.
  - Two more partition fixes from the review (#862):
    - a selection that names a Future no longer moves a bound duty;
    - only an admissible selection leaves a returned Future entry behind without a check.
- **A Future with a parameter beside it can be returned a second time (#871).** Example:
  `pass(r is Res) is Future<int> { Starter().start(r); }`, where `start(r)` leaves `r` beside its Future. Structural
  destroyed `r` at `pass`'s close before the Future read it, and since #865 both modes refused the escape.
  - In the model the owner kept with #868, `r` is `pass`'s own parameter, so `pass` carries it beside the Future too,
    as a creation over a bound parameter does (#862). Its caller settles it at its close.
  - A creation or a local beside a returned Future still has no name in the caller and stays refused.
- **A running Future detached at its owner's close keeps what it borrows (#881).** A Future that `go` starts in its
  caller's group and that borrows `go`'s locals (a bound Future, a resource) kept running after `go` closed, while
  that close destroyed what it borrowed, and the body read it afterwards. Tomato keeps them alive until shutdown.
  - Following Fable's ruling, agreed by the owner, a running Future that detaches at its owner's close takes with it
    to the root everything of that owner it can still reach. A cache detaches with it, and an identity goes to a
    kept packet of the root. The root closer releases them at shutdown, in Tomato's order.
  - A close releases its Futures' duties only once it knows which of them detach: before its dynamic step or its
    first plan. The walk starts from the detached bodies' language slots and follows what the collector traces.
  - Known limit: something a detached body reads later from a shared holder (an Atomic, a channel) is not kept.
- **A function can return a new object that stores a FutureGroup it made (#820).** Champ refused it at load
  (`FRESH_ORIGIN`). The group's entry was an identity of the constructor's family that no site of the function
  showed, so the function looked like it returned one fresh identity. Its relation now says `several` (#879).
  Also pinned: a timeout on a fresh temporary receiver (`await Within(…).outcome()`, #840) runs under Full.
- **A function that takes a FutureGroup keeps its precise failures (#877).** Since #875, a function whose entry
  can carry a Future assumes every destroy failure. Own counted a FutureGroup's members among those Futures, and the
  loader did not. A group starts every member it registers and holds no cold Future, so own now skips its members
  as the loader does. A Future stored in any other object, a collector's included, still counts.
- **A function can return a Future over its bound local Future (#874).** Example:
  `chain() is Future<int> { let g = M().make("x"); U().take(g); }`. Structural refused the caller
  (`D18_EXECUTOR`) and Full refused `chain` (B51).
  - Following Fable's ruling (§6.3d with a Future as the local), `g` goes back beside the returned Future by a
    rehome of its own. The relation declares each of its creations beside, typed by what its site creates, so
    what `g`'s cache holds reaches the caller's envelope too.
  - Returning such a Future further stays refused, as for a local resource (#871).
- **A function can return a call's fresh object that holds another fresh one (#879).** Example:
  `relay() is Box { Mk().make(); }` where `make` returns `Box(r: Res(...))`. Champ refused it at load
  (`FRESH_ORIGIN`): own collapses a callee's fresh family into the one site of the call, so `relay` looked like it
  returned one fresh identity, and codegen marked it a fresh singleton.
  - Following Fable's ruling, a result relation now says `several` when its one site stands for a family of more
    than one identity. Codegen marks no fresh singleton then.
  - The #876 example returned further (`relay` over a `Box` that stores a cold Future) now runs end to end.
- **A Future returned by a call can be stored in an object the function returns (#880).** Example:
  `wrap() is Box { Box(f: P().pass("x")); }`. The loader refused it (`SPB_REHOME`): own stored the Future in the
  `Box`, which moves its entry into the `Box`'s packet, and then still rehomed it at the exit.
  - Following Fable's analysis, own drops the rehome of a stored Future that a call returned, as it already did for
    one created here (D25.2 revision). A bound Future is borrowed by the object and keeps its rehome (PR-B1).
- **A function can return an object that stores a cold Future (#876).** Example:
  `make() is Box { Box(f: U().use(Res(l: "boxed"))); }`. The loader refused the caller (`D18_EXECUTOR`): its close
  may settle the Future's cache, but the envelope came from `Box` alone.
  - Following Fable's ruling, the `held` entries of #873 describe the caches reachable from any result that can
    hold a Future, not only a bare Future's. The admitting scope counts their types.
  - The verifier checks them at the exit, by type, against what the result's caches hold.
  - Found along the way, both refused before this change too: returning a call's fresh aggregate fails
    `FRESH_ORIGIN` (#879), and storing a Future returned by a call into a returned object fails `SPB_REHOME` (#880).
- **A function can bind the outcome of a bound Future and return it (#870).** Example:
  `let f = Wrapper().wrap(…); let r = await f; r;`. Full refused it with B91.
  - Following Fable's analysis, a shared await's outcome stays in the Future's cache, and the value is a view that
    borrows it. Binding the view now takes nothing; before, a split extracted the cache's holder graph.
  - A call that borrows the view is offered nothing.
  - Returned, the view leaves with the cache's rehome to the caller, as `await f;` already did.
  - The verifier no longer reads what a cache holds as an input of a call whose arguments cannot hold a Future.
  - A callee that takes the view, such as a constructor storing it (`Box(r: r)`), borrows it too (#878, Fable's
    ruling). Nothing leaves the cache, which destroys the outcome once, when its owner closes, and a later `await f`
    stays legal. Own never offers a view, and the verifier lets an admissible selection of values that cannot hold
    a Future reach a cache's holder graph without taking it, as a cache-owned duty piece already did. An explicit
    selection through a view is still refused (B91).
- **A Future that arrives in an entry packet no longer crashes Champ when its input fails to destroy (#875).**
  A synchronous function given a cold Future over a resource, bare (`drop(f is Future<int>)`) or stored in an
  aggregate (`drop(h is Holder)`), settles that Future's cache at its close. If the resource's destroy failed,
  Champ stopped with "invalid machine outcome". Tomato reports the failure, and now Champ does too.
  - Following Fable's ruling, the rule goes by route, not by type: a function whose entry packet can carry a Future
    it neither created nor has a relation for assumes every destroy failure. Its scopes that own anything declare
    them, and so does its summary.
  - The loader demands the same by the same route (`entry_carries_future`). An async body's bare Future parameter
    is borrowed (PR-N2), and a creation thunk forwards its entry, so neither widens.
  - Not covered: a call that returns an aggregate storing a cold Future is refused at load (`D18_EXECUTOR`),
    which is fail-closed (#876).
- **A returned Future's relation types what its cache holds (#873).** A function that returned the Future of
  an async role slot over a fresh resource was refused by the loader (`D18_EXECUTOR`): the caller's close may
  settle that cache, but its envelope came from `Future<int>` and missed the resource's destroy failures.
  - Following Fable's ruling, a bare Future result's relation lists each creation its cache holds with its type
    (`held=[site(site=3, ty=app.Res)]`). A function that returns such a Future further brings the same types
    through the one site of its call. A parameter the cache holds needs no entry.
  - The scope that admits the Future counts the destroy effects of those types, as it does for what comes
    beside the Future (#865).
  - The verifier checks the entries at the exit, by type, against the pieces the Future holds. It refuses a
    `held` entry on any other result.
  - Not covered yet: a Future that reaches a callee inside its entry packet (a bare Future parameter, or an
    aggregate that stores one) has no relation; #875 covers it.
- **A function can return a Future over its Future parameter (#866).** Example:
  `chain(f is Future<Res>) is Future<int> { U().take(f); }`. Full refused it with B31 and B94.
  - Following Fable's ruling, this is §6.3c for a parameter that happens to be a Future: `f`
    goes back to the caller beside the returned Future (`beside=[parameter(1)]`), and the exit
    names it. The caller's model counts it as returned.
  - The creation itself borrows the bare Future (PR-B2): a creation summary declares such a
    parameter borrowed, with a dependency on it.
  - With a fresh argument, the caller offers the entry, gets it back beside the Future, and
    settles it at its own close, as Tomato does. Before, an intermediate fix made Structural
    print `Cancelled`.
- **The verifier checks the `beside` marker; a thunk's input travels with its Future (#872).**
  At a returned bare Future's exit, what the packet exports and the Future does not hold must be
  exactly what the relation declares beside it:
  - creations, as a multiset of types;
  - parameters, by key (a beside parameter is exported and not held);
  - nothing undeclared.

  On the caller's side, a parameter taken into such a Future without being marked beside (a
  creation thunk forwards it) is held by the Future's cache. So it now travels with the Future
  when that Future is passed on, where before Full refused that with B31.
- **No more silent use of a destroyed resource when such a Future is passed on (#871,
  fail-closed).** Example: `pass(r) { Starter().start(r); }`. It returns a Future whose callee
  left a resource beside it (#865). The default build compiled it and destroyed `r` at `pass`'s
  close, before the Future read it.

  Own now refuses, in both modes, any escape of such a Future from the scope that owns what came
  beside it: the call's scope for a creation, or the binding's scope for a bound argument. A
  Future that moves only out of an inner block, while the binding lives in the enclosing scope,
  is unaffected. Carrying the beside part along is #871.
- **A function can return a Future over its local resource (#865).** Example:
  `make() is Future<int> { let r = Res(…); U().use(r); }`. It stopped at load with
  `D18_EXECUTOR`, and Full refused it with B101.

  Following Fable's §6.3d, `r` is a binding. It stays beside the Future in the result packet,
  and the caller destroys it at its own close, as Tomato does.
  - A result relation gets a `beside` list: what a returned bare Future's packet holds without
    the Future's cache holding it. An entry is a fresh site with its type, or a taken parameter.
    Own infers the list from the bound inputs a creation borrows.
  - The caller treats a beside entry as an ordinary piece of the admitted packet. The Future
    depends on it, and the receiving scope's close envelope gets its destroy effects.
  - The callee may carry a beside creation in the returned Future's exit selection.
  - A `beside` entry on a result that is not a bare Future is refused.
  - A caller that returns such a Future again has no name for what came beside it, so Full
    refuses that (fail-closed).
- **An async action can return the awaited outcome of a temporary Future (#867).** Examples:
  - `async relay() is Res { await Wrapper().wrap(Res(…)); }`;
  - the same through `let r = await …; r;`.

  Full refused both with B92. Own rehomed the taken cache to the caller, which broke the
  temporary's unique-cache proof. The verifier also treated the taken outcome as a view of the
  cache.

  Changes (Fable's ruling):
  - A taken outcome belongs to the awaiting scope. Own does not rehome it.
  - In the verifier, the outcome has an identity of its own, with a piece in the outcome packet.
  - The outcome does not inherit what the Future owned. In coro that also covers the holder
    graph saved across the suspension.

  The bound form `let f = …; let r = await f; r;` is a view of a bound Future's outcome. It is
  still refused (B91) and tracked separately.
- **Full no longer refuses an async body that returns a resource after an await, or beside a
  local resource (#869).** Two examples:
  - `async relay() is Res { let n = await W().wait(); Res(…); }`;
  - an async function that destroys a local resource and returns another.

  Full stopped these in `verify_low` with B105 ("cleanup root map refers to an unavailable or
  duplicate SSA holder"). Own carried the returned value through the final close as an SSA edge
  value, though only `exit.commit` needs it. If a destroy in the close plan failed, the reserve
  went into the plan and the value was destroyed, while a root of the next plan still named it.

  Changes:
  - The returned value is no longer carried through the action root's close. The commit's value
    and deps come from the commit itself.
  - The verifier defines all results of an instruction before it checks their facts.
  - `cleanup.deliver_cancel` is modelled as the runtime does it: it delivers nothing (ruling
    #601 K2).
- **The verifier checks a Future's deps against its inputs (#864, first part).** Nothing
  compared `fut.new`'s deps operand with its arguments, unlike a call, where B32 does. Now
  the operand's full deps must cover two things. First, the external keys of what each argument
  the target's creation summary takes, and a bare Future argument, refers to, except what the
  Future's inputs packet owns. Second, those arguments' requirements, the dependencies they hold
  without a key. A split's ExternalDeps now carries the selected values' requirements too. A
  Future created from managed inputs beside a borrowed Future now also depends on that Future. A creation thunk takes its deps from exactly those
  inputs. With none, the deps are the empty `deps.join []`, never those of a receiver that a
  witness entry declares managed only for transport.
- **An async role slot takes several fresh arguments (#863).** A creation thunk with more
  than one owning input stopped with an unsupported-async error. Its Future now depends on the
  union of their deps through a new read-only operation, `deps.join` (OIR) and opcode 89
  `deps.join` (SPB 17). A thunk still never restructures its entry packet before `fut.new`
  (ruling PR-N2, third amendment). The loader requires the union to retain every value it
  joins. Two fresh resources passed through an async slot now print Tomato's order under
  Structural and Full verification.
- **An async role slot takes a fresh argument as a direct async call does (#860).** A call
  through an async role slot (or a bound async action, or an async capability field) reaches
  a creation thunk, which own and the verifier treated as an ordinary call. A fresh resource
  argument failed Full verification, and a fresh Future argument was offered to the thunk. Now
  such a call is a creation (ruling PR-N2): the thunk passes its entry packet whole to
  `fut.new`, so the fresh resource leaves with the Future and is destroyed in the callee's
  body, and a bare Future argument is borrowed and stays with the scope that created it, as on
  a direct call. The verifier lets a creation thunk export its entry only when every owning
  argument is taken whole into its result (B5.1), and refuses a call of an async callee that
  consumes a bare Future or offers its duty in the call packet (B9.1). The loader reads a
  thunk's entry as its created body's
  (`entry_carries`) and checks what its callers give it (`SPB_CALL_INPUT`). Role methods in
  OIR text carry `async`. A fresh Future argument keeps PR-B2's order on both paths: its
  outcome is destroyed at the close of the scope that created it, where Tomato destroys it
  when the callee ends (owner's decision on #861).
- **A fresh Future started through a role is registered with the group (#818).** A Future
  passed to `FutureGroup.start` through the `Supervising` role was retained by the role's
  adapter and settled when the adapter returned, so a member's outcome was destroyed at the
  call, or detached to the root, instead of at the group owner's close. A compiler-built
  adapter now carries an `adapter` attribute, which the verifier checks against its body (one
  call of its target), and an adapter whose call owns its inputs passes its entry packet to
  that call as is (ruling PR-M). The destroy order matches Tomato under Structural and Full
  verification. Source functions keep their rule: they accept their inputs.
- **Coro makes a Future's duty a slot where it reaches a close on some paths only (#853, S3
  #857).** A Future created in one branch of its owner, or a failure handler shared by a call
  before and after a creation, no longer stops coro with "a cache duty that reaches its
  owner's close on some paths only": the owner's duties become slots (`duty.empty` after each
  `scope.begin` and each consumer, the slot operand at the creation), and each close settles
  the version that reaches it, full or empty. Other scopes keep their output exactly. Three
  new coro goldens run end to end on Champ with both branch outcomes.
- **A loop that awaits a Future created outside it runs on Champ (#805).** The coro verifier
  and Low kept the old name of a duty token that an edge passed into a loop header's
  parameter, so Low saw "two tokens of one duty reach a close" and the Full verifier asked
  the await to save the old name. Both now move an edge argument into the parameter. The
  program of the issue prints Tomato's output under Structural and Full verification and
  under collector stress.
- **Duty slots in OIR-2, the verifier and Low (#853, S2 #856).** OIR-2 gains `duty.empty`
  and the slot operands of `fut.new` and `fut.spawn` (coro and low only). The verifier
  checks single occupancy (`d26-slot-occupied`), that no consumer moves an empty slot
  (`d26-empty-duty-moved`) and that a close settles every slot; an empty slot adds no
  effect to its close. Low settles every slot of a scope with slots at each close, by
  schedule position. Hand-written coro bodies with branches, shared handlers, nested
  scopes and a suspension run end to end on Champ with the slot full and empty. Nothing
  emits the forms yet (S3).
- **Duty slots, groundwork (#853, S1 #855).** SPB 17 gains `duty.empty` (opcode 88): the
  empty version of a Future's duty slot. `fut.new` takes it as an optional last operand.
  The load gate enforces single occupancy and that a duty leaves only a full slot
  (`SPB_DUTY_SLOT`). It accepts a close that settles a slot that may be empty, or is
  empty, and the Champ runtime settles a zero duty to nothing in schedule order. Nothing
  emits the new forms yet: coro does from S3 on, which lifts the "on some paths only"
  refusals (#805). Loader and runtime tests, each rule mutation-checked; the codecs
  round-trip the new forms; ABI text D26.
- **An async helper can bind and await a borrowed Future in a nested scope (#848).** A
  helper whose parameter holds Futures (an array of them, a completion stream) was refused
  at load (SPB_SCHEDULE) when it bound an element with `let` inside a block, an `if` or a
  loop and awaited it. The load gate's carrier analysis now tells entries a scope admitted
  from those it only accepted or bound: an admissible split never selects a bound entry
  (Fable's ruling), so the nested scope that admits its selection need not settle entries
  dynamically. Loader unit test with the three cases, mutation-checked; end-to-end tests
  with Tomato's output (block and `if` under Full too; the stream drain Structural, #796).
- **A Future whose outcome has a `destroy` runs on Champ in a loop body (#851).** The load
  gate stopped such programs at D18_EXECUTOR ("merge envelope omits destroy failures"):
  every close of a function that creates such a Future was taken to release its outcome,
  and a scope state carried around a loop across an await could not be proved empty. Now
  only a close that settles a duty (or the entries admitted at run time) releases an
  outcome, and the emptiness proof follows a `frame.resume` back to what its `frame.save`
  stored. A compiler-level load test on an own fixture, mutation-checked both ways, and
  end-to-end tests with Tomato's output (`for` and `map` bodies, awaited, abandoned, and a
  throw after the await).
- **A Future in the body of a `map`, `reduce` or `filter` runs on Champ (#849).** OIR-2
  coro refused such a body ("a cache duty that reaches its owner's close on some paths
  only"): the builder's unwind cleanup was shared by every failing site of the body, so the
  failure of a call before the Future and the failure of its await reached the body's close
  through one block, with the duty on one path only. A cleanup made before a Future is no
  longer reused after it. Two layers below needed the same shape: a builder that lives
  across an await moves through the frame, which coro marks linear and SPB 17 stores as a
  value slot, and the loader's builder rule now lets `frame.save` consume a builder and
  `frame.resume` give it back. Coro goldens for an awaited and an abandoned Future in a
  `map` body; lowering, codegen and loader unit tests, mutation-checked; end-to-end tests
  with Tomato's output. Found on the way: #851 (a Future whose outcome has a `destroy`, in
  any loop body, stops at D18_EXECUTOR).
- **Champ: `FutureCompletions` (#810, G1 step 4).** `remaining_count` and `completion` now
  run on Champ through Tomato's stream driver. The stream lives in the object's runtime
  cell, after its source fields, and holds references only: the origins' duties stay with
  their owners. It is made at the first `remaining_count` or at the first step of the
  first request, and the origins are read through the sequence's own `size` and `item`. A
  sequence whose `item` returns a Future with a duty of its own (a user sequence that makes
  a fresh Future) is refused with a named program failure, after that Future is closed;
  Tomato streams such Futures and never destroys them (#845). The loader ties a
  completion's result to the origins' own Future type. A request that started the stream
  keeps its receiver after its release: it is what hears the waiting origins settle, so a
  stream first read inside a helper still hands its later origins to the next request. The
  refusal closes the returned packet under its own failure, so a failing destroy is linked to
  it and a stop during the close stays a stop (review of steps 3–4). `AllFutures` over byte
  outcomes is covered by a test. The conformance cases that consume the stream in a `map`
  body wait for #849; a helper that binds a completion with `let` inside a loop or a branch
  waits for #848, and the same loop over a local stream in `main` for #805.
- **Champ: `AllFutures` (#810, G1 step 3).** `AllFutures.results` now runs on Champ. Its
  `Sequencing<T>` result is made by a helper that the compiler generates, `Wrap`. `Wrap`
  turns the array of the members' outcomes into the role through the program's own array
  adapter, which the compiler declares when no conversion in the program needed it. The
  entry retains its receiver, since the elements are views into the members' outcomes. The
  loader checks `Wrap`'s shape and ties its element to the origins' outcome. Conformance
  `all-futures-order`, `wake.transitive` and `concurrent-cas-and-dedup` pass.
- **Champ: `Raced` and `FirstSuccessful` (#810, G1 step 3).** Both collectors now run on
  Champ through Tomato's driver. The driver reads the origins through their `Sequencing`
  role, calling the sequence's own `size` and `item` through the driver call bridge, so a
  Future that `item` makes fresh joins the driver's inputs. Losers are cancelled and waited
  for. The new loader rule `HOLDER_ORIGINS` ties the origins' outcome type to the entry's
  result. Conformance `race-empty` passes. The programs are checked under Structural
  verification only: Full verification still refuses the array adapter over Futures (#796).
  Found on the way: #845 (Tomato never destroys the outcomes of Futures that a user
  sequence makes).
- **Champ: persistent arrays (#826).** On Champ, `+`, `slice`, `removed_at` and
  `replaced` copied the whole array, so building an array by appends in a loop was
  quadratic. They now take Tomato's persistent forms: a chain of appends or prepends
  shares a buffer, a large slice is a view, and a chain of replacements becomes a trie.
  Machine code reads every form. 10⁴ appends allocate linearly.
- **Champ: a `reduce` accumulator grows in place (#831).** Tomato's rule #243 now
  applies to Champ. When a `reduce` block names its accumulator only as `acc` or as the
  left end of `acc + parts`, the accumulator lives in a builder, and each step appends
  what the block adds. A map accumulator from `[:]` grows by literal entries. An
  accumulator the block reads in any other way is copied, as before. OIR-1 and OIR-2
  share the analysis (`thir::linear_accumulator`).
- **Champ: inline small-int arithmetic (#827).** Champ's machine code now computes
  `+ - * %`, negation, the comparisons, `& | ^ << >>` and `~` of two inline integers
  inline, as Tomato's does. A BigInt operand, an overflow, `%` by 0 or -1, or a shift
  out of range takes the exact helper, whose failure or stop now always leaves the
  function. Before, `+`, `-` and negation did not check the helper's status.
- **Champ: string and scalar fast paths (#829).** Champ's machine code now reads the length
  of an ASCII string from its header. For `==` and `!=` on strings, the same string or a
  different byte length decides without comparing bytes. Scalars compare by word: floats
  numerically, so NaN differs from itself, and ints by value, with a BigInt operand going
  through the structural helper. All three match Tomato.
- **Champ: Atomic without per-call name matching (#830).** Champ now resolves each Atomic
  entry's operation once, when the program loads, instead of matching the entry's name on
  every call. Machine code computes `value`, `closed` and `close` inline over the cell, as
  Tomato does. A closed cell's `value` still throws `AtomicClosed`.
- **Champ: inline object allocation (#828).** Champ's machine code now takes a new
  object's cell from the free list of its size class inline, as Tomato's does. An empty
  list, a large object, a collection or a refusal takes the `allocate` helper. Array
  literals still go through the `array` helper on both engines.
- **Champ: data helpers stop decoding per call (#832).** Champ's collection, lookup and
  builder helpers read a site computed once when the program loads, instead of decoding the
  verified instruction at `(function, pc)` and collecting its operand types on every call.
  They also read their argument words in place, without copying them. This matches
  Tomato's #449.
- **Champ: role dispatch calls a compiled target directly (#838).** Calls through a role
  slot and calls of anonymous actions, which Champ runs as role dispatch, now jump straight
  to the selected implementation once it is compiled. They read its invocation record, as
  a static call does. Before, every such call went through `rt_machine_external`. This is
  the direct entry that #536's phase B left to Champ.

- **Champ: `Within` and `Before` timeouts (#810, G1 step 2).**
  - A timed-out origin is cancelled, and its cleanup finishes before `TimedOut`.
  - A winning origin's outcome stays with its owner.
  - A losing timer is cancelled.
  - A deadline that has already passed counts as expired.

  The timeout driver reads the clock and the limit through helper functions the compiler generates; the loader checks their shapes. The output matches Tomato built from the current tree, and conformance `timeout.before-and-within` passes. The sqlite cases now stop at #824.

- **Champ: FutureGroup (#810, G1 step 1).** `async/scope`'s FutureGroup runs on Champ.
  - `start` registers a fresh Future and only retains a bound one, then starts it.
  - `wait`, `active` and `cancel` behave as on Tomato.
  - The group travels with the value that holds it.
  - When the group's owner closes, the group seals. Its members' outcomes are destroyed in the owner's cleanup, and a member that still runs is left to shutdown, as on Tomato built from the current tree.

  Two compiler fixes came with it and apply to any program:
  - A fresh Future passed from a nested scope (inside a `try`, say) together with a value from an enclosing scope no longer stops the build with SPB_SCHEDULE.
  - An async action that waits on a group stored in one of its fields compiles.

  Not yet supported:
  - Futures whose inputs hold a resource (#735);
  - a Future started through the `Supervising` role is settled when that call returns, not when the group's owner closes (#818);
  - a few group shapes that the build refuses: #819–#822;
  - the collectors, timeouts and FutureScope (the next G1 steps).

- **Champ: an Atomic holds Futures as borrowed views (PR-A, D25 tail).** Std keeps
  optional Futures in `Atomic<@Future<T>>` slots (sqlite, tcp, http, logging). The
  Atomic never holds a Future's duty: writing one offers nothing, reading gives a
  view to await or cancel, and the scope that owns the Future settles it once. A
  new loader rule, `ATOMIC_BORROW`, keeps the Atomic's value word out of every
  selection; `compare_and_replace` over Futures is refused by name (Futures do not
  compare). The L11 sqlite and tcp cases now stop later, at slice G1 (#810).

- **Champ: Futures in array literals of eight or more parts (#802).** A literal of
  8+ parts is built through a builder, and fresh Futures in it stopped the build
  ("a cache duty that reaches its owner's close on some paths only"). A pushed
  fresh Future is now stored in the builder's journal, its owner settles entries at
  run time, and a failed store moves the Future to that dynamic step too. The
  literal, the same with a bound Future, the array returned by a synchronous
  action, and a part that throws now run as on Tomato.

- **Champ: resources lent to an async action (#732, #742).** An async action with a
  resource receiver and a resource argument, a bound resource borrowed by an awaited
  async action, and resources that keep the caller's Atomic now compile and run on
  Champ with Tomato's output. SPB 17 codegen emitted a static relocation for every
  resource a split names, while the split of a lent resource moves nothing; the
  emitted proof is now the loader's own reconstruction.

- **A result may keep a lent field of a parameter (PR-P, #749, #789).** A step or
  a cursor that keeps its receiver's log (an object over an Atomic, or any value
  that reaches no obligation and no Future) declares that field as an alias of its
  result, and the Full ownership verifier admits it without taking it: the field is
  lent, and the caller gets its dependencies through the alias. Own now infers
  these declarations (also for a borrowed receiver and through branches), the
  verifier's B5.1 admits a fresh result's own keys beside its take retention, and a
  caller no longer ties a lent field to a temporary its callee settles. Under Full,
  `L07.traversal.escaping` and the cursor-step program of #789 have no diagnostics
  left (they still end Incomplete on the gate budget, #634).
- **Wave CI: the verifier differential runs in two parallel parts on the gate
  profile.** It ran unoptimized and sequentially, ~30 of a Wave run's minutes.

- **Wave 18 review (Fable) follow-ups (#601).** The loader's refusal of a rehome
  that names the task duty of another Future (#765 b) has its SPB negative. A
  synchronous relay of a freshly created Future is checked end to end under the
  Full verifier against Tomato's output (#801). A test that passed on the known
  #732 gap is now an ignored test of the intended behaviour. `L08.collect.race-empty`
  passed only because the std placeholder of `Raced.winner` throws `NoFutures`; it
  waits for slice G1 (#810) like the other holder members (Q2: #811).

- **A spawned Future's task and cache duties leave together (#765).** The
  SPB 17 loader admitted a `cache.rehome` that took a spawned Future's cache
  duty without its task duty, or with the task duty of another Future; the
  runtime then stopped. `SPB_REHOME` now refuses both shapes, and the full
  OIR-2 verifier refuses a rehome that leaves a spawned Future's task duty
  behind (B94).

- **A Future returned through a getter or a relay runs on Champ (#801).**
  Own took every Future result of a call as one that brings its cache duty,
  so a caller that let a getter's result escape emitted a `cache.rehome` of
  an entry its state never held, which the SPB 17 loader refused
  (`SPB_REHOME`). A result whose callee relation names only aliases of its
  parameters is now a borrowed alias: no rehome takes it, and the exit's
  selection names it, which takes its entry wherever the scope keeps it.
  The full verifier still refuses the getter case from the storing scope
  (#808).

- **A Future stored on some paths only runs on Champ (#783).** Checked
  after PR-B1: a bound Future stored on one path is an alias whose duty stays
  with its binding, and a fresh Future reaches a store on some paths only
  only as a branch's value, which leaves the branch scope by `cache.rehome`;
  the store after the join then takes an admitted entry. Both programs are
  now end-to-end tests with Tomato's output.

- **A Future created in a `for` body runs on Champ, spawned or not (#759).**
  OIR-2 coro refused such a body ("a cache duty that reaches its owner's
  close on some paths only"): its duty token flowed along the loop's back
  edge into the next iteration, where the unwind close before the creation
  saw a token of an earlier iteration. The close of a duty's owner now
  consumes its token, so each iteration settles its own Futures at its own
  close, and spawn in a loop body (the server and worker pattern) compiles.
  Two neighbouring defects found on the way are #805 (awaiting in a loop a
  Future created outside it) and #806 (coro's step budget on three loops
  that each suspend).

- **The full OIR-2 verifier checks that a Future leaves with the Futures it
  reads (#776).** A cold Future borrows the cache of each Future argument of
  its creation. New rule `b9-borrowed-future-left`: a `cache.rehome` that
  moves such a Future out of a scope which still keeps the cache duty of an
  argument created there, and which closes before the destination, is
  refused; that argument would be settled (a cold one Cancelled) before the
  Future that awaits it runs. Own already rehomes the argument first, since
  its analysis deps name every argument; the `deps` operand of `fut.new`
  has no consumer, so leaving the Future argument out of it beside a managed
  input admitted nothing.

- **A synchronous action may pass a thrown Cancelled on Champ (#775, PR-F).**
  An action that calls `check()` on a `Cancelling` throws `Cancelled` once
  stopping is requested, and its caller catches it as on Tomato. OIR-2 low
  and SPB 17 code generation refused every synchronous body or call whose
  failures included Cancelled, confusing a thrown Cancelled with a delivered
  cancellation. Now they refuse only a body or call that suspends or runs an
  async destroy; delivery of a cancellation still needs a suspending
  operation, which a synchronous body cannot hold.
- **A covariant successor result of an async role slot is a named refusal
  (#791 D1).** An async action that narrows its role slot's successor result
  (`async step() is ^Walker` for `async step() is ^Stepping`) made the
  producer wrap the creation thunk's Future in `role.wrap`, which the High
  verifier refused with an internal error. A Future's outcome type is fixed
  at its creation, so the producer now refuses it as `unsupported`
  ("covariant successor result of an async role slot").

- **SPB 17: `verify` types `fut.spawn.bound` itself (#791 N1).** Opcode 87
  has the operand shape `l` and the Future check of `fut.cancel`, so the
  structural verifier refuses a service operand (`SPB_STRUCTURE`) or a
  register that is not a Future (`SPB_FUTURE_TYPES`) without the load check.

- **SPB 17: a witness table never names an external (#791 N3, I-F2).** The
  load check refuses an implementation table whose slot is a catalogue
  external (`ROLE_IMPL`); the producer reaches an async action, an intrinsic
  or a native through an adapter with code (rulings PR-D, #773), so every
  dispatch target checks its own packet on entry, and the dispatch rule no
  longer has a branch for external targets.

- **A synchronous function that returns an async intrinsic's or native's
  Future passes own's Full verifier (#791 W3).** Own's summary inference gave
  the Future of an async body's call a fresh family (its cache duty), but not
  the Future of an async intrinsic or native (D22). The creation thunk of
  `CancellationToken.wait` for `Cancelling.wait` (ruling PR-D) was then
  refused with `B51` ("body returns a fresh identity absent from its declared
  summary") in every program that imports the cancellation token.

- **Every SPB 17 catalogue row is pinned end to end (#799).** One test
  compiles programs that reach every row of the std async primitives'
  catalogue and loads them against the trusted catalogue, checking each
  declaration's ABI, failures and deps against its row; a row that no
  program reaches fails it. It replaces a test that compared the producer's
  formula with itself. The cancellation token's rows stop in low on #775
  until it lands.

- **The producer's catalogue objects and native failures come from SPB 17
  (#799).** The std objects whose members are runtime intrinsics are now the
  declarations the SPB 17 rows name (`drivers::has_members`), and a native's
  failure kinds are read from `p1::NATIVE_FAILURES` through one mask
  conversion; the producer's own copies (`OBJECTS`, `[Program, Native]`) are
  gone.

- **A std member of channels, groups, collectors or timeouts is refused by
  its catalogue row on Champ (#601 B3).** Members whose std body is a
  placeholder that does not say "VM intrinsic" (`Raced.winner`,
  `FirstSuccessful.outcome`, `FutureCompletions.completion`,
  `Within`/`Before.outcome`, `FutureGroup.start`) and the holders'
  constructors were lowered as ordinary code: `await Raced(origins:
  [...]).winner()` threw `NoFutures` where Tomato returns the winner. The
  producer now refuses each of them as `unsupported` with its row and slice
  ("std async intrinsic okkama.collect.Raced.winner (P2.5 slice G1, D23)")
  until the runtime slices land.

- **An accepted holder of closures binds their dictionary (#786, part).** An
  explicit entry that accepts a holder of action values (`Wrapped.value`)
  now binds the function type's dictionary even when the closures can own
  nothing: the full verifier counts the accepted input's cleanup through it
  and no longer rejects the envelope (`B104`, `B112`). The `B51` summary
  rejections of the same program remain open.

- **A constructor that binds a role parameter passes the load check (#785).**
  When a constructor binds a parameter whose role may reach a resource (the
  parent of `TemporaryDirectory`), the binding's checked split asked for the
  parameter's identity, which lies in the opaque accepted input run. The
  loader then had no inventory for the scope and refused the fresh return
  (`FRESH_PACKET`). A checked split selects only from the admission, and an
  empty admission yields nothing whatever the selected values are; an
  unchecked split of an entry parameter still proves nothing.

- **Large functions compile and load faster on Champ (#779).** The SPB 17
  load check computed dominance with bitsets of blocks² / 64 words per pass
  and closed dependency sets by walking every record until nothing changed;
  it now uses a dominator tree (Cooper, Harvey and Kennedy) and the
  obligations table, as the codegen's root anchors do. The OIR-2 construction
  check and codegen's dead-alias pruning propagate along a worklist instead
  of repeated passes, and the pipeline no longer verifies the Low module a
  second time inside codegen. In a debug build `L09.ini.native-equivalence`
  takes about 11 s of CPU instead of 14 s (codegen and the load check 2.3 s
  instead of 4.2 s), `L09.db.row-readers` 25 s, and
  `L04.once.generic-std-instantiation` 18 s.

- **A holder of a closure that captures a resource passes full verification
  (#777).** Since #723 a holder's function type is resolved by the closures
  the module creates, so its classification no longer carried the type's
  dictionary, and own bound no `type.of` in the function that owns the
  holder. The verifier cleans a `fn` value up only through a dictionary
  bound in that function (P2.4 §5.1), took the unknown branch and rejected
  the scope's envelope (`B104`, `B112`). The classification now keeps these
  closure types with their dictionaries: own binds them where it owns the
  holder, and the scope's envelope counts their cleanup effects.

- **Large std instantiations and row readers build on Champ (#781).** An
  observation entry that returned a managed value which cannot own from a
  retained inner scope committed a reserve and returned its packet, beyond
  its one declared result (`T2`); own now closes those scopes without a
  reserve. The SPB 17 allocation checker kept every dead alias that edge
  copies coalesced into a slot, so its stored states grew with PCs times
  aliases (about 1 400 entries per PC in `main` of `L09.db.row-readers`, past
  the 8 Mi bound); with the function's liveness it now forgets the
  locations that are not live (22 entries per PC at most there, 60 611 in
  all), which can only make it reject, never accept.
  `L04.once.generic-std-instantiation` and `L09.db.row-readers` pass on
  Champ.

- **An early-self constructor that fails after handing out `self` builds on
  Champ (#780).** A pending check, and the check that a valued `for` ran,
  inside `try` continued from the trap block's carried locals instead of the
  values that reached the check, which broke SSA (`SSA2`). An early self now
  takes each field that is still unbound as an `undef` defined next to its
  allocation, so own's split at a resource binding between the prologue and
  the allocation no longer turns the later `obj.init` into a second binding
  (`A2`). `L04.invariant.escaped-self-failed-constructor` and
  `L04.invariant.escaped-self-in-block-failed-constructor` pass on Champ.

- **A role call that reaches a std primitive's intrinsic member runs on
  Champ (#773, ruling PR-D).** LockGuard and Permit do `Closing`, and the
  cancellation token does `Cancelling`, with catalogue externals as their
  members; a witness table named the external, whose trusted entry ABI is
  not the slot's, so generation stopped ("dynamic call packet differs from
  its ABI"). A slot now reaches a catalogue external through an adapter of
  the slot's signature, as an async implementation does, and the catalogue
  rule that gave such a member's receiver a deps proof (in the producer and
  in SPB 17) is gone with it.
- **SPB 17 generation takes an async body with descriptor bindings (#747).**
  A generic async body keeps the descriptors of its inputs in continuation 0
  and reloads them at each resume (async ABI C-2); a binding of plain data
  needs nothing more, so the descriptor-start golden now compiles and loads.
  A binding that manages values through its descriptor, or one in a
  synchronous body, is still refused by name. The OIR-2 producer specializes
  generic actions, so source programs did not reach this path.
- **Async bodies with an unreachable handler load on Champ (#741, ruling
  PR-M).** Codegen lowers some operations as total and drops their unwind
  edge; it removed the handler behind such an edge only in synchronous
  functions, so an async body's dead handler, which reads the frame, failed
  the loader's dominance check (`SPB_STRUCTURE`). Async bodies are now pruned
  too: the continuation sites of the D21 frame layout follow the code, and a
  continuation whose suspension was unreachable goes with it. The loader stays
  strict. A `try` with a payload `catch` over a throwing constructor in
  `async main` runs as on Tomato. With the loader's successor rule fixed for
  `cleanup.deliver_cancel` (it gives the cleanup state back with the
  successor it holds), `L12.future-successor-obligation` runs too.
- **A successor Future must be awaited or handed on (#754).** The checker
  rejected only an awaited successor whose result was dropped. Now a call of
  an async successor gives its `Future<^C>` the successor's obligation, as the
  Book says: a binding that can leave its scope without awaiting it, or reads
  it only for `done()`, gets the synchronous must-use error at the binding; a
  dropped call and `spawn` of one are rejected too. Awaiting it, aliasing it,
  storing it in an aggregate, giving it as a block value, spawning and
  awaiting the task, or cancelling it explicitly consumes or transfers it.
  New case `L12.future-successor-bound-dropped`. Handing it on through a typed
  parameter, field or result is not expressible yet (#790).
- **`buffer_state_append` is documented as returning the bytes appended
  (#674).** Its doc comment in `std/runtime/buffer` said "the new size";
  Tomato, the reference, returns how many bytes were appended, and
  `io/buffer` relies on that (`written == bytes.size()`). The Champ handle
  test now checks the returned count too.
- **A failed `test.is` shows objects by value (#756).** Unequal objects in
  a test report printed heap identities (`Duration@52e44f14340`). Tomato and
  Champ now show an object as its source writes it: `Duration(origin: 2)`,
  `Point(x: 1, label: "a\"b")`, a variant case as `Shape.rect(1, 2)` or
  `Maybe.none`, an Error as `Down.unavailable(3)`, nested values and arrays
  of objects likewise; `once let` slots stay out, as in `==`. Both engines
  give the same text: type names drop their module and the engines'
  internal spellings (`okkama_runtime_core::testing::display_name`).
  Showing an object by its `string()` needs compiler support (#793); Champ's
  case texts of generic variant instances are wrong (#792).
- **The outcome of a spawned task that nobody awaits is released at its
  owner's close, on both engines (#768).** 0.5.8's Tomato never destroyed it;
  since #581 (a Future owns its cached outcome) Tomato releases it when the
  scope that owns the Future closes, once, in reverse creation order, which
  is Champ's moment (ABI D24.2). New case
  `L08.spawn.unawaited-outcome-released` and a Tomato test pin it.
- **`tally --help` reads on a command with subcommands (#637).** A branch
  command refused every invocation without a child ("child command
  required"), so its own `--help` could not be asked for. Now a branch stops
  at one of its own flags and is the selected command, so the program can
  print `usage()`. Without arguments, with only an option, or with only a
  parent's flag before a child branch, it still refuses.
- **A holder of a closure that captures a resource builds on Champ (#777,
  structural build).** An action value's role is implemented by the
  closure layouts the backend adds, not by module declarations, so the
  object layouts missed that a holder of such a value reaches the captured
  resource and the loader refused it (`OBJECT_RETENTION`). The layouts now
  count, for each action type, what its closures capture. The program runs
  as on Tomato; the full ownership verifier still reports B104 for it (see
  #777).
- **Cell and Atomic over other closed plain data run on Champ (#778).**
  After #764 the producer still refused Atomic/Cell over maps, variants of
  plain objects, arrays of native handles or of plain roles and generic role
  instances. Such a value now registers `async.atomic.Atomic_t_<type>`: its
  operations name the value type, the storage holds it and the closed
  flag, and an array of role values carries its deps as own elaborates it.
  The SPB 17 loader admits it only as closed plain data by its whole graph
  (`ATOMIC_PLAIN`); the producer refuses a value that may reach a resource
  by name. Futures stay out (D25). `L04.fakes.failing-assertion` runs; the
  other cases stop next on #780, #781, the allocation checker
  (`L09.db.row-readers`), `spawn` (`L08.db.query-lifetime`) and Futures in
  arrays (`L11.sqlite.prepared-pool-query`).
- **A holder of action values is no identity when their closures own
  nothing (#723).** Own classified a function type by the runtime-managed
  dictionary of its open calls, so any object that held an action value
  (`OrderedSet` through `Filtered`'s condition) counted as owning a
  resource. It got a fresh creation summary that the SPB 17 layout, which
  gives an identity only to an object with a destroy, has no identity for
  (`FRESH_ORIGIN`, `L09.collections.ordered-sets`). Now a function type
  inside another type's graph counts by the closed set of closures the
  module creates of it, as a role counts by its implementations (P2.4 §4.1:
  a closure owns a captured resource only when it captured a fresh one);
  a function type a value from outside the module may have (an entry
  parameter, a bodyless function's result) keeps its dictionary, and so
  does the function type itself. The full verifier's obligation formula
  counts function types the same way. The case runs; #777 is the
  remaining defect of holders whose closures capture a resource.
- **Cell and Atomic over a plain role run on Champ (#764).** The OIR-2
  specializer registered Atomic/Cell only for plain scalars and arrays, so
  `std/config/ini.ok`'s `Cell<List<string>>` stopped `L09.ini.native-
  equivalence` ("std object cell.Cell<[Role(..)]>"). Per the decision in
  P2.4 §4.8, a role value is admitted when the role is plain: every
  implementation in the program (object witnesses and the builtin adapters
  of #757) is closed plain data without destroy and without a resource in
  its graph. The registered `async.atomic.Atomic_role_<role>` holds a traced
  role reference and its closed flag; its operations are the registered P1
  entries, with the role value's deps as for an object. The SPB 17 loader
  checks the closure by the witness tables (`ATOMIC_ROLE`); the producer
  refuses a role with a resource implementation by name ("Atomic/Cell over
  the role … plain roles only"). The case runs (220 cases, 0 mismatches).
- **A loop scope of a resource holder closes on Champ (#753).** The SPB 17
  loader (`D18_EXECUTOR`) checks a merge close's envelope against the
  destroys its inventory may see. When it cannot reconstruct the inventory
  it assumes every destroy the function's inputs and callees reach. A
  packet carried around a loop (a `map` or `for` that builds an array,
  through builder journals) is a cycle, which has no finite inventory, so a
  method of an object holding a resource with a failing destroy was refused
  ("fs.file.FileBytes.bytes#2 close 4: merge envelope 0 omits destroy
  failures 11"), though own's empty envelope was right. Neither own nor
  codegen was wrong: the loader's evidence was too weak. It now proves
  emptiness flow-insensitively: a location may hold a key only when a
  definition introduces one (a fresh call result, a committed resource, an
  opaque input or an unrecognised producer) or passes one on, so cycles of
  copies and journals stay empty. The proof never names a key, so it cannot
  certify a direct plan. `L10.fs.missing-file` and
  `L12.malformed-boundary-inputs` run on Champ.
- **An Error payload of a plain variant runs on Champ (#763).** The SPB 17
  P1 contract admitted an Error enum's payload of a variant type only when
  every case of the variant was an Error case, and its test refused "a plain
  variant", so `L05.variants.case-layouts` stopped at load with "invalid P1
  plain Error layout". The language spec admits payload enums whose payloads
  satisfy the same rule and shows a nested variant by its own text, as
  Tomato does: `Fault.major(1, Shape.rect(2, 3))`. A plain variant now names
  its cases in SPB 17 (`enum_names`, one per case; `ENUM_NAMES` admits it),
  the P1 contract admits a named plain variant whose cases show their
  payloads (recursively, a recursive variant included), and Champ's
  `Error.text` writes the case and its payload. A plain variant without
  names, with names that miss a case, or with a payload the text cannot
  show (a `char`) is still refused.
- **The bound-flag check of a constructor field is linked to the field by
  its flag, not by its message (#770).** The verifier's construction rule
  (A2) and the producer's construction self-check took a field as
  initialized behind any `cond` whose failing edge trapped with that field's
  `not initialized` message, so a check of another flag passed. Both now
  compute each field's bound flags: values whose every definition is
  `const false`, a `const true` that follows a write of the field in its
  block (`obj.init` on the early self; also `stage` for the producer), or a
  block parameter whose every incoming argument is such a flag; unwind edges
  pass their leading parameters. The `cond` must read the field's flag; the
  trap must still be `TrapCode::Unbound`. The producer's undef propagation
  now follows unwind and catch edges too, so a field bound inside a `try`
  whose body fails first gets its check and fails as on Tomato instead of
  completing with an undef field. Verifier fixtures: a check of another
  field's flag and a check of an ordinary bool are refused.
- **OIR verifier: no selection names a bound Future (review of D25, F4,
  #784).** `b9-bound-future-named` covered admissible selections only, and
  the Full model kept a bound created Future's duty with its owner only in
  an admissible partition. Both now hold for every selection: a plain
  `scope.split` or a held transfer that names a bound Future is refused,
  and no partition moves the holder graph of a bound Future it names. The
  negative `invalid/B9-own-split-steals-shared-cache` is back, now with
  `fut.new … binding b0`.
- **SPB 17: a map value is never a Future (review of D25, F2).** The
  leaf rule that admits arrays of Futures (#758) also admitted
  `Map<K, Future<V>>`, but a map selection's runtime walk does not enter
  Future values: the entries of its Futures would stay in the closing scope
  while the static model believed the selection took them. `MAP_PLAIN` now
  refuses a Future map value; maps of Futures get their own design
  (#800).
- **OIR own: an alias of a Future in a nested scope no longer unbinds it
  (review of D25, F1, #784).** Whether a binding holds a Future is now the
  flow-sensitive bound bit of its cache-duty atoms in the own analysis,
  which follows the value through the block parameters High passes into a
  branch and survives the alias's scope. Before, own kept one binding per
  value and missed the branch's parameter: `let f = work(); if c { let g =
  f; } helper(Wrapper(pending: f)); await f;` named `f` in the store's
  admissible split and own stopped with an internal error ("a split names a
  bound Future"). `fut.new … binding` names the first binding of the value
  in the Future's owner.
- **Champ: a bound Future stays with its binding when an aggregate stores it
  (#784, PR-B1).** A binding marks a Future's duty bound and moves nothing:
  `fut.new` gains the optional attribute `binding bN` for a Future that its
  owner scope binds (SPB 17 does not carry it); an admitted Future (a call
  result, a rehome from a nested scope) is bound by `scope.split admissible`
  and `own.bind`. Own never names a bound Future in an offer or a store, coro
  absorbs only a fresh Future's tokens, and the loader keeps the admission
  filter of a split whose root can reach a Future holder. New verifier rules
  `b9-binding-attribute`, `b9-bound-future-named` and
  `b9-bound-future-absorbed`. `let f = work(); helper(Wrapper(pending: f));
  await f;` now runs as on Tomato instead of ending Cancelled. A Done Future
  stored in a bound holder now settles at the binding's close (#794).
- **SPB 17: entry packets that can carry Future entries (#782, PR-B2).** An
  aggregate input of an async body that reaches a Future holder makes the
  body's inputs non-plain and its start packet a carrier; a bare `Future<T>`
  input stays plain. The may-admit analysis seeds entry packets that can
  carry entries (a synchronous entry's packet parameter, an async body's
  start packet), so their closes settle dynamically; own ends those scopes'
  schedules with the dynamic step and names a returned borrowed Future in
  the exit selection. New loader rule `SPB_FUTURE_INPUT`: `fut.new` passes a
  packet that carries entries only to a body whose inputs can bring them.
- **Champ: Futures in object fields and in arrays (#771, #758).** Async
  ABI D25.2, revision of 2026-11-16, and the ruling "How a stored Future
  leaves". A Future created in a function and stored by a constructor
  moves its duty with the constructor's packet: coro absorbs its cache
  token (and the task token of a spawned Future, task first) into the
  selected packet, own emits no `cache.rehome` for it, and the entry leaves
  with its holder through the exit selection. SPB 17: a selected Future
  field, or a field of an array of Futures (`ArrayLeaf::Future`, wire tag
  23), in an object that reaches what its packet carries
  (`SPB_FUTURE_TYPES`); a Future input of a call is no plain input
  (`CALL_PLAIN_PACKET`); an object that reaches no identity takes no
  static position; a dynamic split moves the entries it reaches; an exit
  that returns a value reaching a holder takes that value's selection
  (`SPB_EXIT_SELECTION`). The Champ selection walk treats a Champ Future,
  as a root, a field or an array element, as a holder. The Full verifier
  models `service.absorb` and a selection of Future holders. On Champ,
  `L08.cancel.after-await-settled`, `late-after-last-await`,
  `shared-awaited-survives`, `nested-frame-next-await`,
  `final-exit-window` and `L08.collect.race-empty` print Tomato's output
  (`okkama-cli/tests/champ_cases_d25.rs`, also under GC stress). Open:
  a bound Future must not be absorbed (PR-B, #784), entry packets of async
  bodies (#782), a store on some paths only (#783).

- **Tomato: `e.text()` on a cancellation caught as `Error` no longer
  crashes (#744).** A catch of the Error role binds a `Cancelled` value,
  which Sparrow builds from the system `Cancelled` object; the OIR-1
  lowering brought that object into the program only when a body named
  `Cancelled`, so `rt_catch` bound an unbound word and the role call
  `text()` read through it (SIGSEGV; 0.5.8's `sparrow` crashes on its own
  bytecode of the program too). Every catch of the Error role now brings the
  system object along, and the program prints `error: Operation was
  cancelled`. Without the object (only a crafted SPB lacks it) the Error
  catch no longer matches a cancellation, which keeps unwinding, instead of
  binding the unbound word.
- **An early-self constructor that may leave a field unbound runs on Champ
  (#746).** #708 checks a maybe-unbound field's flag before a complete
  `obj.new`; a constructor that hands out `self` first (language §12.10)
  completes through `obj.init $pending = false` instead, and both the
  producer's construction self-check and the verifier's construction rule
  (A2) joined the field's state over paths and refused the completion
  ("completion before field initialization"). Both now take the field as
  initialized on the passing edge of its bound-flag check: a `cond` whose
  failing target traps with `TrapCode::Unbound` and Tomato's message for
  that field, directly or through empty `br` blocks (own splits the edges).
  The program fails as on Tomato, `Object "Gate" field "a" was not
  initialized`. Verifier fixtures: two valid (direct and split check) and
  four invalid (another field's check, a non-Unbound trap, completion on the
  failing edge, an instruction on the split edge).
- **Builtin values behind roles on Champ (#757).** The OIR-2 producer
  adapted an array only to `Iterating<T>` and refused the other forms, so
  nine conformance cases stopped with "builtin role adapter outside the C3
  ByteSource bridge" or "role has no reachable implementation". An array
  now gets one adapter object per array type and role element, as Tomato's
  `ArraySequence<S, T>`: it witnesses every `Sequencing<T>`, `Iterating<T>`
  and `Sizing` of the module, with `size`, `item`, `first`, `last` (an
  empty array fails with Tomato's "Cannot read first item of an empty
  sequence") and `cursor`. An element crosses into the role element as on
  Tomato: an object or variant is wrapped into its role, and an inner array
  goes through its own adapter, at any depth (#488). Wraps inside closure
  bodies get their adapters too. A call or walk of a role that no object or
  adapter witnesses joins an empty set of implementations and lowers as
  `unreachable`: no value of such a role can exist. The SPB 17 backend
  admits an array or map of objects that hold role, cap, action or `any`
  values as a view of closed plain data (own tracks those as references;
  the loader keeps checking `ARRAY_PLAIN`). Eight cases pass;
  `L08.collect.race-empty` stops next on an array of futures in an object
  field (#758). The Champ case harness passes a case's `args`.
- **Champ: the Event cell's runtime word and Tomato's tracking (#601 Q1
  audit A1, A2).** The waiters word of the Event cell was typed `any` in SPB
  17: `==` of two Events read the runtime list of waiters as an any box
  (unsound), and an `any` holding a resource made the cell reach resources,
  which dropped every `okkama.event.*` catalogue entry. SPB 17 gains
  `Type::RuntimeCell` (wire tag 43), a traced hidden storage word that is no
  value type, no source field, never selected and never compared (loader
  rule `SPB_RUNTIME_CELL`); the Event cell is `[Bool, Bool, RuntimeCell]`
  and keeps its source field `initial`, which `==` compares, as on Tomato.
  Champ's equality reads only objects. A Champ runtime also never runs
  Tomato's resource tracking: in a program with a destroy, a driver
  Future's settle took its cache record word for an outcome region.
- **A Future creation offers only its managed inputs (#601 Q1).** Own
  offered every input of an async call when one of them was managed, a
  Future argument included, though a Future input only borrows its cache
  and no selection may name it (OIR-2 §10.2, D12). On Champ the creation
  then walked the Future's frame and stopped with "unsupported selection
  root", for example `spawn Worker(event).run(child)`.

- **Collections of native handles on Champ (#751).** SPB 17 had no array
  leaf for a native handle and no builder of handles, so OIR-2 code
  generation stopped on json's parsed nodes (`Array(Handle(_))`,
  `Builder(Handle(_))`) in seven conformance cases. `ArrayLeaf::Handle(decl)`
  (wire tag 22) is the new leaf, so arrays, builders and maps of handles
  translate. A native handle is plain data without an Okkama destroy (P2.4
  §4.7, #717): its collections are plain and, like a handle, not compared.
  The loader checks that the leaf names a native handle declaration
  (`HANDLE_TYPE`), and `test.is` now compares arrays only when `val.eq`
  would (`TEST_OPERAND`). Table natives over arrays of their module's
  handles (`json_node_items`, `json_array_node`, `json_object_node`) get
  their trusted entries. Champ keeps handle elements as references to their
  registry cells, which the collector traces as it traces a handle field.
  Six of the cases pass; `L12.malformed-boundary-inputs` stops next on #753.
- **Natives with map parameters or results on Champ (#752).** The SPB 17
  loader built trusted native entries only from scalar and array
  signatures, so `regex_state_prepare` (`%string:int`) and
  `environment_normalize` (`%string:string`) had neither an entry nor an
  adapter. A data adapter now rebuilds the table's signature over the
  program's map composites: each map must have exactly the table's key and
  value types, plain data the adapter carries. The unresolved-provider
  adapter accepts such maps too. Champ hands its maps to Tomato's native
  bridge and takes them back in key order, as Tomato does. The four regex
  and environment cases pass.
- **Debug builds optimize Cranelift (#761).** Champ's JIT runs in every debug
  build: unit tests, the end-to-end harnesses and the conformance adapter,
  which builds with plain `cargo build`. Unoptimized Cranelift code
  generation took most of a case's run time, and cases near the 30 s
  conformance budget timed out depending on the runner. The dev profile now
  optimizes the Cranelift crates and `regalloc2` (`opt-level = 2`), and
  Okkama's own crates stay debug. CPU time on a debug champ-abi build, on
  top of #755: L07.traversal.escaping 16.4 s → 8.9 s,
  L09.digest.md5-sha1-vectors 16.5 s → 6.2 s, L09.csv.rows-and-round-trip
  13.0 s → 5.0 s.
- **SPB 17 liveness and allocation checks are fast (#755).** Liveness swept
  every PC until nothing changed, kept a `BTreeSet` per PC and re-closed all
  dependency records at every PC; one load computed it up to four times per
  function, and the allocation checker and root maps re-closed dependencies
  per use. Liveness is now a postorder worklist over predecessors with sparse
  per-PC lists, closing obligations only from locations that just became
  live; the loader solves it once without roots and reuses that result when
  the roots add nothing live; the allocator, its checker and the JIT share an
  obligation table, and the checker keeps each state in one buffer. Results
  are unchanged: the algorithms before #755 stay as a test-only reference
  that every liveness and allocation in the `okkama-sparrow` and compiler
  tests is checked against (feature `liveness-reference`). The work budget
  now counts entries read per visit, so a long backward chain is no longer
  rejected and a wide fan-out is. In debug Champ builds `L07.traversal.escaping`
  takes 17 s instead of 24 s, and `L07.traversal.early-exits` 16 s instead
  of 24 s; Cranelift codegen is now most of what remains.
- **Champ closes detached Futures' outcomes at shutdown and keeps their
  records until then (#699, draft 3 §7.3, KL-1).** A detached Future whose
  outcome packet holds identities stays in the root registry through every
  collection; at shutdown the root closer destroys those identities once, in
  one serial plan, after settling the packets' own service entries. A
  shielded root closer frame for async destroys follows D1 (#760).

- **Cancellation at the final exit: Tomato re-run and conformance cases
  (#739).** The four K2 probes are now conformance cases with Tomato's
  output (`L08.cancel.final-exit-window`,
  `L08.cancel.final-async-destroy-shielded`,
  `L08.cancel.final-defer-await-interrupted`,
  `L08.cancel.late-after-last-await`). Tomato 0.5.8 and the current tree
  agree with the K2 ruling as written (`direct 42 cancelled false`); Champ
  runs them once `Event` (Q1) and async destroy (D1) lower.

- **SPB 17 load is fast again (#750).** D25's scope analysis for state-form
  rehomes ran on every function and cloned a dense map of all locations at
  every instruction. Debug builds spent 50 s of a 53 s compile of
  `L10.stdin.lines` there, and nine Champ conformance cases timed out. The
  analysis now runs only for functions with a state-form `cache.rehome` and
  keeps only the locations that hold scopes; `L10.stdin.lines` compiles and
  runs in 10 s instead of 104 s.

- **Elements a cursor step owns live as long as the collection on Champ (#697).**
  `Owned(...).map() -> res { res; }` collects the resource each cursor step
  owns; the step is bound in the iteration scope, so the admissible rehome of
  the builder left that resource behind and Champ destroyed it with the
  iteration while the array still held it (`L07.traversal.escaping`). The
  rehome is now a `held(...)` transfer: it moves what the inner scope admitted
  or bound among the identities the element reaches; staged identities and
  identities outside the source stay with their owners without a failure.
  OIR-2 gains `SelectionExpr::Held` (text `held(...)`, only the whole
  selection of a `scope.transfer` between non-action scopes, verifier rule
  T1); SPB 17 carries it as a `false` flag after the transfer's selection
  (`TRANSFER_ADMISSION`), and Champ runs it with `champ_scope_transfer_held`.
- **Async tests load on Champ (#725).** The SPB 17 loader took only a
  synchronous `() -> void` observation body as a test (`TEST_ENTRY`), so the
  program of an async test, a void async body that starts with an empty
  continuation 0 (async ABI C-2, #691), was refused. `TEST_ENTRY` now also
  takes a void async body; as a fixed root its start must stay empty
  (`SPB_ASYNC_ENTRY`).
- **A constructor that may leave a field unbound runs on Champ and fails as on Tomato (#708).** The
  OIR-2 producer gives each constructor field that its body may leave unbound (no default, not given,
  no top-level write) a bound flag that crosses joins as the fields do, and checks it before the complete
  self with Tomato's failure, `Object "Gate" field "a" was not initialized`. The producer's construction
  self-check takes a field that may be unbound into a complete self only behind that check.
  `L04.ctor.unbound-field-dies-after-body` and `L12.constructor-nested-resource-failure` (bound fields
  destroyed once when the body or a nested construction fails) run on Champ against their case.json;
  `L09.csv.rows-and-round-trip` already ran after #702. The early-self form is #746.
- **An async defer with owned inputs never starts when a cancellation is pending, as on Tomato
  (#728).** Ruling #601 K2: a `defer await` is an unshielded await of the deferred call, and Tomato
  raises a pending cancellation before the call starts. Champ did so only for an empty input packet;
  with owned arguments it started the child, whose code ran up to its first await. Now the step closes
  the inputs itself through the common cleanup executor, each destroyed once with the cancellation as
  the primary failure (a failing destroy is its secondary), as a body that cannot start closes its
  continuation-0 inputs, and unwinds with it. Inputs with an async destroy or a service entry still
  start the child (#745).
- **`catch e is Error` takes a cancellation on Champ, as on Tomato (#738).** Language spec 9.5: the
  system `Cancelled` does the role `Error`. Champ's catch binds a new `Cancelled` object for a catch of
  the Error role too, and its `text()` through the role is "Operation was cancelled". The OIR-2 → SPB 17
  codegen adds the system `Cancelled` descriptor, after every other one, to a program that catches the
  Error role without declaring it, and the SPB 17 loader admits such a catch only in a program that
  declares `Cancelled` (`CATCH_TYPE`). A provider's `NativeFailure` already matched `catch e is Error`
  on both engines; a test now holds it. Tomato's debug build crashes on this program when it does not
  name `Cancelled` (#744).
- **A native's program failure passes every catch on Champ, as on Tomato (#719).** Language spec 9.5:
  only a native's own `NativeFailure` takes part in matching. Champ no longer rewrites a synchronous
  native's program failure (a missing provider, a refused permission group) into a catchable
  `NativeFailure`; it ends the run with Tomato's report and exit 1. The OIR-2 native contract and the
  SPB 17 native entry mask (`NATIVE_FAILURES`, `EXTERNAL_SIGNATURE`) now declare Program besides Native;
  a thrown value or a `Panic` failure from a provider stops the machine as a broken entry contract.
- **`once let` keeps plain closures, plain role values and native handles on the OIR-2 path (#717).**
  Bible §13.13: a once value must not retain a resource, and a closure or role value is allowed when it
  cannot retain one in this program; P2.4 §4.7: a native handle has no Okkama destroy. The OIR-2
  producer gate, own and the verifier rule B11.1 now count a function type by the closures the module
  creates (a lambda's captures, a bound action's receiver) and a role by its implementations; caps,
  `any`, Futures, builtin capabilities and anything with destroy stay refused. A summary path may step
  into a variant case's payload (T4), and SPB 17 treats a native handle as plain data, still not
  comparable. `L04.once.keeps-plain-closure-and-role` runs on Champ; the two regex cases stop on #702.
- **Low cleanup inference is linear in its chains (#687).** The inventory of a scope state indexes the
  incoming edges once and shares the witness sequences it extends instead of copying them;
  `L09.collections.ordered-sets` needs 1.8M low steps instead of 14.5M and now stops on #723.
- **Full verification of large async bodies (#693).** The linearity verifier recorded a value slot once
  per mutable access between clones; it now keeps each slot once, which takes the low verification of
  `L08.order.lazy-branches` from 114M to 79M steps. The full verifier (the gate profile) gets a measured
  limit of 120M steps; structural builds keep 50M.
- **Closure-dense programs compile and load on Champ in seconds (#701).**
  The SPB 17 allocation checker kept one `BTreeSet` per frame slot, cloned
  it at every visit and rebuilt every slot on every edge; a 940-instruction
  `main` with 69 slots and nested loops took 2 s per check in a debug build,
  and one `okkama run` checked each function five or six times (the
  producer, the pipeline, the decoder, the runtime, its cleanup-plan load,
  the JIT). The checker now keeps sorted vectors, runs an edge's copies by
  reference and visits in reverse postorder (same verdicts, same budgets),
  and a program passes `verify_load` once in the compiler and once in the
  runtime. `L05.reduce.accumulator-in-place`, `L05.variants.search`,
  `L04.roles.contextual-wrap`, `L07.destroy.branch-scope` and
  `L04.invariant.early-self-in-blocks` no longer time out on Champ (debug
  build: 19–73 s before, 5.6–11.4 s after). `L09.compare.failing-order-stops-the-sort`
  still waits for an O(n log n) sort (#678).
  `OKKAMA_PROFILE_PIPELINE=1` prints the OIR-2 pipeline's per-stage wall
  times on stderr.
- **Module constants on Champ (#709).** A `const` whose value is an array or a
  map (an OIR-2 global with an init function) had no SPB 17 layout ("unsupported
  declaration app.const.PRIMES"). SPB 17 gains a globals table: each constant
  is closed plain data written as data (constants, enum cases, arrays and maps
  of earlier data, children first), read by the new data operation
  `global.get` (wire 95, `Immediate::Global`). The loader checks the table with
  the new rules `GLOBAL_TYPE` (closed plain data, last datum is the value),
  `GLOBAL_DATA` (each datum builds its declared type from earlier data) and
  `GLOBAL_GET` (an existing constant, read as its type). Champ builds every
  constant once before the program runs and keeps it as a runtime constant;
  a read is the word itself. `L06.const.values` and
  `L05.literal.empty-collections` pass on Champ.

- **Champ indexes byte arrays (#703).** `bytes[i]` on an `@byte` value stopped
  SPB 17 generation ("array.get requires a certified plain array"): `array.get`
  took only the plain array shape. The loader now admits a byte array receiver
  under `ARRAY_GET_OPERANDS` (its element is a byte, from the receiver's
  declared type), and Champ reads the packed byte in place, with Tomato's
  "Array index out of bounds" outside it. Two further gaps behind the same
  cases are closed: `variant.tag` and `variant.get` of a one-case Error
  variant (which SPB 17 represents by its case object) become a constant 0 and
  a field read, and own's summaries declare the program failure of the
  `scope.split` it emits for a deps-carrying reference offered to an owning
  call or bound (a role value with plain implementers or an object holding
  one, not only an Atomic), which `ENTRY_FAILURE_MASK` required. `L05.array.replaced`, `L09.encoding.hex`,
  `.quoted-printable`, `.utf-codecs`, `L09.random.pcg32-reproducible`,
  `L09.uuid.values`, `L10.stdin.chunks`, `.for-lines` and `.lines` pass on
  Champ.
- **Champ runs Error enums with payloads (#705).** The P1 contract of
  `Error.text` admitted only Error enums and single-case payloads of strings,
  ints and bools, while codegen emits a case without payload as a case object
  with no storage, and payloads may be any scalar, a plain enum or another
  Error variant: `L07.catch-pattern.cases-and-types`,
  `L07.error-enum.text-escaping` and `L07.error-enum.uncaught` stopped at load
  with `invalid P1 plain Error layout`. The contract now admits exactly the
  layouts the text can show, a plain enum carries its case texts
  (`enum_names`, rule `ENUM_NAMES`), and `Error.text` writes strings as Okkama
  literals and enums and nested errors by their texts, as Tomato does. Every
  Error variant is an SPB 17 variant of its case objects: `catch` of the
  variant takes each of its cases, and its values are thrown and widened to
  `Error` (`CATCH_TYPE`, `FAIL_OPERAND`, `move`). `L09.csv.rows-and-round-trip`
  now passes these rules and stops later, at a dead unwind landing of a total
  construction (see the ticket).
- **`catch e is NativeFailure` on the OIR-2 → SPB 17 → Champ path (#673).**
  The language spec (9.5) admits `Error`, an error enum or the system
  `NativeFailure` as a catch type, but the OIR-2 lowering, the OIR verifier
  (T1), the SPB 17 loader (`CATCH_TYPE`) and Champ's private descriptor all
  refused the system object. The lowering now declares it (four `str`
  fields; its readers are methods, `text()` is the message as in Tomato),
  the verifier and the loader admit exactly that declaration, and Champ
  gives native failure payloads the declared descriptor.
  `L10.random.secure-invariants` passes on Champ; the json, regex and pcg32
  natives cases now stop on #705, #707, #717 and #703.
- **Champ compares unbound raw scalar fields as Tomato does (#713).** The
  undef placeholder of a float, bool, byte or char field is Tomato's
  `UNBOUND_RAW` marker instead of the zero word, so comparing an object
  with such an unbound field fails with "cannot compare unbound object
  fields" instead of reading it as bound.
- **Four single blockers of the wave-4 Champ run (#710).** An `Atomic` of a
  float, char or rat array has its registered specialization (P2.4 §4.8);
  a literal `if` whose other arm holds a collection the join's empty type
  cannot take passes an empty collection of that type (the arm never runs);
  natives take and return float arrays; an awaited role value carries the
  await's deps in own. The loader admits `val.eq` of two values of one
  scalar type (OIR-1 §16.3) and never-level empty arrays retagged to a
  deeper shape. `L02.equality.signed-zero-composite`,
  `L05.choice.empty-collections` and `L09.statistics.exact-samples` pass on
  Champ; the other four cases stop on #706, #687, #717 and #718.
- **Own's flow analysis is linear in the plain values of a function (#707).**
  Each program point kept a state for every SSA value of the function, and
  every instruction charged (and walked) the whole state, so a large `main`
  with thousands of plain values cost work quadratic in its size and
  exhausted own's work budget (`own_rewrite: Incomplete`) in
  `L05.variants.case-layouts`, `L07.try-mark.diverging-operand` and
  `L09.digest.md5-sha1-vectors`, whose largest functions have 0 to 20
  values that may own among 700 to 4 800. A point now keeps states only for
  the values that may own (the only ones with dependencies; no consumer
  reads the masks of plain values). The budgets are unchanged.

- **Own declares the program failure of every split it elaborates (#706).**
  Elaboration gives deps to, and so splits, any deps-carrying reference
  without an obligation (a cap value, a role, a function value), not only
  owned values and Atomic. Summary inference counted only the latter, so a
  lambda own entry binding a cap parameter, a witness entry returning a role
  field and a generic method staging a role value declared no failure while
  their bodies held a `scope.split`, and the loader refused them with
  `ENTRY_FAILURE_MASK`. Inference now declares the failure wherever the
  driver may split such a reference: at a binding, a staged value or an exit
  inside a scope that keeps a state, and at a call that offers it (not where
  the scope is elided or the offer is dropped, so plain functions stay
  infallible). `L09.collections.heap-and-deque`,
  `L09.collections.persistent-list`, `L09.math.aggregates` and
  `L12.caps-in-collections-and-closures` pass on Champ. The loader rules are
  unchanged.

- **The SPB 17 emitter drops the code it disconnects (#702).** A Low
  invocation that SPB 17 computes totally (a total scalar operation, a plain
  construction such as `throw E.case(x)`) becomes data and a branch, and its
  unwind edge is dropped; the cleanup chain behind that edge stayed in the
  function, still reading by Low dominance a local carried to a catch
  handler, so the loader refused it with `SPB_STRUCTURE` "definition does not
  dominate use" (`L05.batching.functional`, the `L07.traversal.*` cases,
  `strings.parse.Number.rat`, `time.rfc3339.Rfc3339.parsed`). The emitter now
  removes unreachable blocks with their closes, plans, envelopes and records
  and renumbers the rest. Low was valid; the loader rules are unchanged.
- **Single-case Error variants on Champ (#704).** SPB 17 holds an Error
  enum with one payload case as that case's object, but `variant.tag` and
  `variant.get` were emitted on it as on a variant (`VARIANT_TAG` in
  `confirm … else throw`, `xs[i] else v` and case patterns). Its tag is now
  the constant 0 and its payload read a field read that cannot fail. A
  failure raised from an owning entry (a closure that throws into its
  caller's `catch`) now clears the entry's input packet as `ret.own` does,
  instead of stopping Champ with "owning entry did not consume input". The
  loader rules are unchanged.
- **Own never indexes a missing scope state (#672).** A constructor that
  stores a field which carries deps but holds no obligation (a role whose
  implementers are plain, as in `L09.math.aggregates` and `L09.time.zones`)
  sits in an elided action scope; own panicked on `scopes[&action]` before
  wave 2 stopped staging such values. Every remaining lookup of a scope
  state or of scope facts in the own driver now reports an `InvalidFlow`
  diagnostic naming the function and site instead of panicking.

- **Champ constructs objects with an Atomic field, and every Cell (#671,
  #686).** Own classified a builtin capability without `destroy` (Atomic) as
  a service obligation, so a holder such as `Cell` or an object with an
  `Atomic` field got a fresh creation summary, while the SPB 17 layout (in
  line with P2.4 §4.8: close is explicit, a read returns a reference with
  deps) gives such a holder no identity; the loader then refused the
  constructor with `FRESH_PACKET`. Own now treats the capability as a
  deps-carrying reference with no obligation, and a function that
  partitions one declares the program failure of its `scope.split`
  (`ENTRY_FAILURE_MASK`). The loader rules are unchanged.
- **`ordering()` on Champ is Tomato's runtime sort (#678).** The OIR-2
  producer synthesized an O(n²) insertion sort, so sorting 10⁵ ints ran out of
  the step budget. Following the lead's ruling (a synthesized merge sort took
  the Full High verifier past its step budget, 470afc9cf), `ordering()` now
  lowers to one operation, as Tomato's `ordering` intrinsic. Scalars and text
  (int, float, rat, byte, char, str) use OIR-2 `array.order` (total) and
  SPB 17 `array.order` (`array.op` sub-code 6, rule `ARRAY_ORDER_TYPE`); Champ
  runs Tomato's sort with the same comparators and interrupt/memory polling,
  and a byte array stays bytes. Elements ordered by `Comparing<T>.order` use
  OIR-2 `call.order` (the failures of `order`, inferred by own like a role
  dispatch) and the SPB 17 operation `array.order.dispatch` (Champ opcode 99,
  rule `ORDER_DISPATCH`, with the dispatch's `DISPATCH_SITE`/`DISPATCH_TARGET`
  and failure mask); its re-entrant Champ helper `champ_machine_order` runs
  Tomato's bottom-up merge (now shared, `merge_order`) and calls `order`
  through the dispatch once per comparison, so the comparisons and their
  effects come in Tomato's order; the first failure stops the sort and
  propagates, and the source array stays rooted. Each comparison borrows its
  elements, so elements that own resources sort too (each destroyed once, as
  in Tomato); an owning `order` slot gets an empty packet per comparison and
  must return one.
  `L09.compare.failing-order-stops-the-sort` passes on Champ.
- **Char conversions on the OIR-2 → SPB 17 → Champ path (#679).** `c.code()`,
  `char(n)`, `string(c)` and `c.string()` stopped the OIR-2 producer: `cvt`
  had no char kind. OIR-2 `cvt` now takes char (char → int and char → str
  total; int → char fails outside 0..0x10FFFF and on surrogates with Tomato's
  message "char needs a Unicode scalar value (0..0x10FFFF, not a
  surrogate)"); SPB 17 `Convert` admits the same three pairs, and Champ and
  its JIT run them with Tomato's semantics. `s.characters()` reaches SPB 17
  as `str.ext` sub-code 16 (`StrCharacters`, appended; no existing id
  changed). Cases `L01.lex.crlf.raw-string-keeps-cr`,
  `L02.char.code-round-trip`, `L02.char.string-cast` and
  `L02.char.surrogate-rejected` pass on Champ; `L06.const.values` now passes
  own and low and stops in the SPB 17 layout on its collection constants.
- **The OIR-2 High verifier admits `fut.done`, `fut.cancel` and `fut.cancelled`
  (#688).** Rule H6 rejected them although plan P2.5 §3.1 lowers
  `f.done()`, `f.cancel()` and `f.cancelled()` to these operations in High
  (spec §10.1); a program using them stopped in `verify_high`. H6 still
  rejects every other Future ownership or state operation in High.
- **The SPB 17 loader tracks a successor's must-use permission through calls
  and the exit protocol (#680).** A successor result of a call that cannot
  fail (`invoke.observe` with a plain next flow) could be dropped, and taking
  it was rejected as "already taken"; a produced successor that an outcome
  edge left unassigned was dropped silently; `ret.own` and `ret.defer`
  checked nothing. Now `exit.prepare` (and `exit.replace`) move the value's
  permission into the pending exit, cleanup and `exit.dispatch` carry it, and
  `exit.commit` hands it only to a successor-typed result; `ret.own`/`ret.defer`
  return live successors and leave none behind. On a failure path (`raise`,
  an unwind dispatch, `exit.abort`) the permission may lapse: must-use is a
  normal-path promise. The successor rules report stable codes
  `SUCCESSOR_TAKEN`, `SUCCESSOR_DROPPED`, `SUCCESSOR_FORGED` and
  `SUCCESSOR_JOIN` instead of `SPB_STRUCTURE`. The SPB 17 code generator no
  longer discharges a permission it already moved into a pending exit.

- **Tomato delivers a cancellation to a nested frame resumed by the scheduler
  (#670).** A task awaiting its own async call, whose frame's awaited future
  had settled and queued it, ignored a cancellation requested before that
  frame ran: the request stayed on the task, the frame's next `await`
  suspended, a second `cancel()` did nothing, and the task hung (or the run
  stopped with "no task can make progress"). The frame's next `await` now
  raises `Cancelled`, once, and it unwinds through the frame and the task.
  New case `L08.cancel.nested-frame-next-await`.
- **Champ correctness, ten conformance cases (#677).** On the OIR-2 → SPB 17
  → Champ path: a `raise` inside a try reaches the enclosing catch (a
  non-matching catch or a bare rethrow in a nested try no longer escapes);
  a match on a catch payload and on payload-free Error enums lowers; a
  multi-file root keeps every file and `std.…` paths resolve; integer
  literals beyond 63 bits load; a program without `main` fails with
  `RuntimeError: Program requires main() declaration`; a constructor may
  branch before binding its fields; compiled callees are called directly and
  self tail calls run as loops, so a million-level recursion and ten million
  tail calls fit the stack (#664). `okkama run` and `okkama build` no longer
  parse `test` bodies outside test mode (§14), as imports and OCS already
  did.

- **Tomato keeps an await's outcome when the cancellation comes after it
  (#663).** A task whose awaited future had settled, and which was only
  waiting for its turn, raised `Cancelled` at that finished `await` when it was
  cancelled meanwhile, and the outcome was lost. It now runs on with the
  outcome, and the cancellation is raised at its next `await` (#546). A
  cancellation requested before the future settled still raises at that
  `await`. New case `L08.cancel.after-await-settled`.
  `L08.collect.settlement-order` had relied on the old behaviour for an
  incidental loser, so that loser now waits on a chain that never starts. The
  expected output is the same.

- **`okkama check` checks test code too (#649).** It used to strip `test` and
  `fake` blocks before analysis, so their errors showed up only on
  `okkama run -t`. It now also analyses the test profile of files that have
  tests and reports each diagnostic once. `okkama lint` and the language
  server had the reverse gap: in a file with tests they missed errors that
  only production code can have, such as `Role.fake()` in `main`.

- **Cause stacks in failure reports (#74).** Each `Caused by:` entry shows the
  place and stack of its own raise, not only the outermost failure. Rethrowing
  the caught value itself (`throw e;`) keeps the original origin, stack and
  causes and prints once instead of naming itself as its cause.

- **Group-owned Futures and safe suspension snapshots on Sparrow (#581).**
  FutureGroup retains registered Futures, their caches and transferred fresh
  dependencies after a registering call or lexical binding exits. Duplicate
  registration, multiple groups and surviving lexical owners release the cache
  once at its final owner; internal FutureScope groups settle their children
  before cleanup and preserve the body result. Lowering and region elision
  account for these hidden ownership edges, including async destroys. This
  prevents accepted HTTP connections from closing before dispatch. Suspended
  frames now save live registers and clear dead ones instead of resurrecting
  reclaimed pointers, fixing the SQLite throughput lifetime GC-stress crash.

- **Unique await and escaping cache results on Sparrow (#581).** In addition to
  direct async calls, `await.take` now accepts proven fresh results of plain
  Future factories, fresh Future outcomes returned by async actions, and exclusive
  local bindings. The proof rejects publication, aliases, repeated observations
  and loop reuse; bound extraction preserves the original cleanup boundary and
  never gains fresh argument admission. Scope `keep` also carries escaping views
  out of dying local caches, including nested Futures, while external borrows
  retain their owners. Rehomed cache resources keep scope ownership instead of
  becoming fresh call arguments. This fixes pooled SQLite leases and early
  body/connection cleanup in the HTTP/web stack.

- **CLI tests follow the removed IR engine (#584).** Help expectations use the
  Sparrow/JVM engine list and current JIT wording; the obsolete REPL test is gone.

- **Future-owned cached outcomes (#581).** On IR and Sparrow, ordinary await borrows
  a Future's result. Repeated awaits and duplicate collector inputs keep one
  owner; destroying that Future releases its fresh outcome exactly once in
  reverse creation order. Retained inputs still follow escaping Futures (#578),
  and tracking awaited values remains safe (#579). The ownership corpus restores
  the #579–#581 checks and makes returned await aliases explicit borrows.

### Removed

Removed the JVM backend (#585): the `codegen/jvm` generator, the embedded Java
runtime `okkama.rt` with its committed classes, JAR output, the `okkama-native`
C ABI that served it through FFM, `tools/jvm-runtime`, the JDK in CI and the
Docker image, and the `jvm` configurations of the gate, `t/`, okgen and the
mutation check. Measured before the decision: OIR-2 would remove up to 87% of
its time on resource-heavy code, but it would stay about 8× slower than
Sparrow. `--engine jvm`, `OKKAMA_ENGINE=jvm` and `--target jvm` report an
error; `okkama build` makes Sparrow bytecode without `--target`, and
`--budgeted` is gone. Unicode, IDNA and time-zone tables that Sparrow's
natives read moved to `okkama-runtime-core/data` unchanged. The last release
with the JVM backend is 0.5.8.

Removed the IR engine and the `okkama-runtime` crate, its interpreter, host,
ownership state, destroy tracing and tests, plus IR-only support in
`okkama-runtime-core` (#584). Sparrow is the only Okkama engine; `--engine ir`
and `OKKAMA_ENGINE=ir` now report an error, and the IR-dependent REPL is
removed. Tools, CI and the gate use Sparrow, including passes-off and GC-stress
coverage; the JVM backend followed later in this release (#585). Shared native providers,
values and scheduler support used by Sparrow remain available.

Removed hidden fake storage from the test profile, including its six operations,
compiler checks and runtime support on IR, Sparrow and JVM (#583). Use `Cell`
for mutable synchronous test values and `Atomic` for async code or object and
fake fields; role fakes and their ordinary typed fields remain available.

### Added

- **SPB 17 catalogue rows of channels (Q2) and groups, collectors and
  timeouts (G1) (#601 B3, memo §§5.2, 6.2).** The 22 members Tomato runs as
  intrinsics (`Channel.new_capacity`, `sending`, `receiving`, the endpoints'
  constructors, `send`, `item` and `close`; `FutureGroup.new`, `start`,
  `active`, `cancel`, `wait`, `FutureScope.outcome`, the collectors'
  `results`, `winner`, `outcome`, `remaining_count`, `completion`, and
  `Within`/`Before.outcome`) are rows of `spb17::drivers::HOLDERS`, each
  instantiated per specialization as the Atomic entries are
  (`okkama.channel.Sending.send$int` over `async.channel.Sending_int`). A
  holder's hidden word is a `RuntimeCell` (ruling PR-C); a Channel and a
  FutureGroup hold duties. The rows wait for their runtime (lane A, A3/A4):
  the loader does not admit them yet (`HOLDERS_READY`).

- **Async natives on Champ (#601 N1, OIR-2 async ABI D22, ruling PR-N).**
  The 51 `native async` declarations of std `runtime/` (database, network,
  process, application, TLS, time, signal, fs, fs_root) have a contract in
  the companion catalogue: each takes and publishes plain data or native
  handles only, so the asynchronous ABI admits them. The producer declares
  an async native `[async, extern]` with the High creation envelope and the
  catalogue's body summary (`suspends`, `cancelled`); its call is an
  ordinary async call, and own creates its Future in the `external`
  environment. SPB 17 makes it a trusted driver of the table
  (`EntryAbi::AsyncExternal`, a map result through the #752 adapter), and
  the Champ declaration view runs it with Tomato's `drivers::native`. Loader
  rules under `SPB_EXTERNAL_ASYNC`: the inputs packet of a native driver's
  `fut.new` is statically empty (PR-N), and the program entry is never a
  driver (#774). The SPB 17 catalogue rows of the std async primitives are
  now the one source of the producer's members, failures and deps (#774 D3).
  `L10.clock.monotonic-order`, `L08.deadlock.after-timer` and
  `L10.env.process-snapshot` run on Champ.

- **`spawn` of any Future on Champ: `fut.spawn.bound`, SPB 17 opcode 87
  (#601 F1, ruling PR-E; closes #766).** A spawn of a Future that its
  creating call did not just give (a synchronous action that returns a
  Future, a bound async action value's call) starts the Future if it is cold
  and registers it, as Tomato's `spawn` does; it moves no duty, and the
  Future's cache duty stays where it is. The duty form of D24.1 stays for
  the Future a creating call just gave. New helper
  `champ_future_spawn_bound` (class X); loader rule `SPB_SPAWN` gains: the
  bound form takes its Future and names no service.

- **Async role slots and bound async action values on Champ (#601 F1,
  ruling PR-D).** An async action of a role (`role Loader { async load() is
  int; }`) is a synchronous slot that returns the Future of its outcome. Each
  implementation is reached through a creation thunk: a synchronous function
  with the slot's signature that calls the async action, whose cold Future
  own returns through `cache.rehome … target caller`. An implementation by an
  async intrinsic (`Cancelling.wait` by the cancellation token) gets the same
  thunk. An async action type `async (A) is T` is a synchronous `Fn` that
  returns the Future; binding an async method binds its thunk, and calling the
  value creates the cold Future. No new ABI. `L08.role-shape.async-dispatch`
  runs; the other cases of the slice stop next on N1, G1, #775, #759 and
  #735.

- **Variadic role slots on Champ (#601 F1, ruling PR-D item 5).** A role
  action with a variadic tail (`WritingText.write(values is ...string)`) is an
  ordinary slot whose last parameter is the array the checker packs at every
  call site; the producer refused it ("async or variadic role slot"). Std's
  P1 direct-call objects (Stdout, Utf8Encoded) now get their witnesses when a
  value of them becomes a role value, as `fs/temp` does with `ByteSource`.
  `L00.stderr.basic` and five `L10.fs` cases run; the two temporary-directory
  cases stop next on #785.

- **Champ runs the std async primitives (#601 Q1, OIR-2 async ABI D22).**
  Event, Lock, Semaphore, Barrier and the cancellation token are a trusted
  catalogue of the producer (`lowering/oir2/drivers`) and of SPB 17
  (`spb17::drivers`): a member whose std body is a VM intrinsic, and the
  constructors Tomato overrides, is a bodyless `[intrinsic]` named as Tomato
  names it. An async member is an async external: its call is
  `fut.new … environment external`, and SPB 17 declares it
  `EntryAbi::AsyncExternal` (wire tag 5), a driver whose parameters are its
  registers. New loader rule `SPB_EXTERNAL_ASYNC`: an async external is a
  bodyless external that resolves only to a catalogue driver, a catalogue
  driver is never declared synchronous, and `fut.new` passes it its
  registers' types. Champ links the catalogue to Tomato's intrinsics in its
  declaration view, so Tomato's drivers run a driver Future (Tomato's driver
  frame with the Champ tail) through the same scheduler as `spawn`, with an
  empty outcome packet committed before the waiters wake; the synchronous
  members run as Tomato's intrinsics. Payloads are plain; the Event cell
  keeps Tomato's layout `[initial, set, waiters]`. Eleven conformance cases
  pass on Champ (`L08.wake.event-set`, `wake.already-settled`,
  `wake.multiple-waiters`, `wake.cancel-defers-cleanup`,
  `spawn.event-barrier`, `deadlock.two-tasks`,
  `shutdown.outstanding-task-cleanup`, `cancel.awaited-cleanup-settles`,
  `cancel.awaited-spawned`, `cancel.final-defer-await-interrupted`,
  `L12.cancellation-runs-cleanup`; `champ_cases_q1`). The other std async
  intrinsics name their slice in the refusal: channels Q2, groups,
  collectors and timeouts G1.

- **Champ runs `spawn` of an async action (#601 P1, OIR-2 async ABI D24).**
  `spawn R(…).a(…)` lowers to the creating call followed by `fut.spawn` of
  the fresh Future (own forwards the owner state; coro adds the spawned
  task's duty beside the cache duty and schedules it first; low settles both).
  SPB 17 assigns opcode 65 (class X, helper `champ_future_spawn`), and the
  token `cache.rehome` carries a returned spawned Future's task duty. Champ
  starts the task at once on the spawner's stack until its first suspension
  and registers it in the root registry; at its owner's close a running task
  detaches with its cache to the root (not cancelled) and a settled one
  closes; shutdown cancels the running registered tasks, waits for them,
  closes the detached outcomes and reports the first unobserved failure that
  is not a cancellation, in spawn order. New verifier rules
  `d24-spawn-not-fresh` and `d24-schedule-task-first`; new loader rule
  `SPB_SPAWN`, with `SPB_TASK_RECEIPT` and `SPB_SCHEDULE` extended to spawned
  task duties. `L08.wake.spawn-and-cold-start`,
  `L08.failure.spawned-task-observed` and `L08.shutdown.unobserved-failure`
  pass on Champ (`champ_cases_spawn`); the other spawn cases now stop on
  `Event`/channels (Q1), async destroy (D1) or async role slots (F1).
  Futures created in a `for` body still stop in coro (#759).

- **OIR-2 low settles the dynamic transfers of open calls and `any` (#683).**
  `lower_cleanup` and the Low verifier now accept `own.dynamic` with the
  registered open Closure protocol (reason `closure`) and with the
  synchronous `any` protocol (reason `any`), not only the storage merge
  protocol. Their entries join the scope inventory and the common cleanup
  executor releases them in serial order through their runtime descriptors
  (`oir.sync_closure.cleanup`, `oir.any.cleanup`). Reserve and failure
  dispatch follow the storage merge entries, and no plan is direct without
  order evidence. The dynamic site stays counted (B7.1). Eleven C3b
  open-call cases now pass own and Low and stop in SPB 17, which has no
  `fn` values, `fn.call`, `own.dynamic` or protocol table yet (#676).
  `L09.collections.ordered-sets` hits the low step budget (#687).

- **Champ: int, byte, float, rat and str operations in SPB 17 (#675).**
  SPB 17 now has five operation families, one wire code each with a
  sub-code: `int.ext` (14), `byte.ext` (15), `float.ext` (16), `rat.ext`
  (17) and `str.ext` (18). They cover the bit operations, shifts and
  rotations, the bit actions, `abs`/`sign`, float arithmetic, `pow` and
  `sqrt`, exact rat arithmetic with numerator/denominator, and slice, split,
  replace, trim, chomp, case, repeat, find, starts/ends and utf8. Ints stay
  exact beyond 64 bits, constants included, and rat constants have their own
  form. The operations that can fail (shift and rotation counts, ints outside
  signed 64 bits in bit operations, non-finite floats, zero divisors, slice
  bounds, a negative repeat count) go through S2 with explicit outcomes and
  the program-failure mask. The new loader rules are `SCALAR_OP_TYPE` and
  `CONST_RAT`. Champ runs the operations with Tomato's semantics, which are
  now shared functions in `sparrow-core::ops`, through one JIT helper,
  `champ_machine_scalar`; float neg/abs and byte and/or/xor/not are inline.
  The producer lowers `byte >>> int` as `byte.shr`, which takes the int count,
  and lowers an `any` coercion to `any.box`. Of the 47 cases blocked on these
  operations, 38 now pass on Champ (`champ_cases_scalars`). Four pass own and
  low and then stop on collection operations. Five wait on char conversions
  in OIR-2 (#679).
- **OIR-2: open action invocation and `any` in the producer (#569 C3b, C6).**
  An invocation of an action value is open exactly where own sees no finite
  origin in the invoking body (a parameter, a produced result, a field read,
  the block parameters they reach); the producer now gives each such call the
  registered open sync callable ABI (the Closure protocol, one cleanup
  intrinsic per `fn` type and a `type.of` runtime descriptor) instead of a
  diagnostic, and known invocations stay precise. The runtime catalogue keys
  its cleanup intrinsics by type, so a module can invoke several open `fn`
  types, and registers `oir.any.cleanup`. `any` boundaries lower to `any.box`
  (element by element in heterogeneous literals, never a box of a box), and
  every function whose values reach `any` binds a checked runtime descriptor.
  An untagged `[]`/`[:]` arm of an `if`/`match` takes the join's collection
  type. Eleven `any` cases reach Low; the open-call cases reach own and stop in
  Low, which does not yet take the Closure transfer of an open call result.

- **OIR-2 core (#563).** A new crate, `okkama-oir` (std only, re-exported by
  the compiler as `oir2`), holds the 0.6.0 intermediate representation with
  ownership in SSA:
  - a data model with typed arenas and four profiles (`high`, `own`, `coro`, `low`);
  - 268 operations, each with an ownership contract and normal/unwind outcome schemas;
  - builders and an editing API;
  - a canonical text codec (`oir 2 <profile>`) on the OIR-1 grammar, with
    `oir 1` rejected.

  It is backed by 113 fixtures covering every example of the specification,
  the M1–M9 pairs and negative cases, plus round-trip and property tests.
  Nothing in the pipeline uses it yet: the verifier (#564) and ownership
  elaboration (#565) build on it.

- **OIR-2 verifier (#564).** `okkama-oir::verify` checks a module
  independently at each of four boundaries: `verify_high`, `verify_own`,
  `verify_coro` and `verify_low`. It covers:
  - structure, types, SSA and dominance;
  - edge contracts and authority;
  - the high-profile contract H1–H9;
  - ownership conservation and lexical lifetimes;
  - provenance and call conventions;
  - builders and successor must-use;
  - dynamic protocols, async (Future inputs, caches, frames, unique-cache
    proofs) and the lowered cleanup automaton;
  - profile limits.

  Each of 63 rule IDs has a canonical valid and invalid fixture. Rules
  that stay structural until producers supply metadata are listed in
  `docs/phases.md`. The verifier never repairs a module and never infers
  ownership.

- **OIR-2 high lowering, first slice (#566, #567).** A new lowering
  produces OIR-2 `high` directly from the analysed program. It is not
  derived from OIR-1, and nothing yet routes production builds through it.
  The slice covers:
  - declarations, the lexical scope tree, bindings and rebinds;
  - scalars, control flow and loops;
  - objects, constructors with early self, calls and successors;
  - temporaries and discarded results (#308);
  - defer registration, throw, try/catch, rethrow and destroy bodies;
  - resource returns;
  - the std the first P1 programs call: Stdout and writeln, Cell and
    UTF-8 encoding as ordinary std code, Atomic and `Error.text` as
    intrinsics, encoding and stdout writes as natives with compiler
    summaries.

  Constructs outside the slice get an explicit "unsupported" diagnostic
  rather than a fallback. Every lowering golden passes `verify_high`.

- **OIR-2 lowering of collections, roles and generics, first part (#568).**
  - **Generics.** A demand-driven specializer turns generic declarations
    into concrete ones before lowering, so OIR-2 never sees an open
    generic. It has growth limits and reports the request chain.
  - **Roles.** Static and dynamic calls, narrowing, return adapters, and
    a successor of a role (`^Package`), which keeps its must-use
    obligation.
  - **Collections.** Literals and operations on arrays, maps and ranges.
    Every read names its projection (index, slice, map entry, keys,
    values, removal, path), so ownership follows exactly what is taken.
  - **Builders.** Streaming builders for large literals.
  - **Traversal.** `for` over arrays, ranges, maps, `Iterating` and
    `Batching`, with the cursor protocol and per-iteration lifetimes.
  - **Functional blocks.** `map`, `filter`, `reduce`, `any`, `all` and
    `find` lower as code inside the enclosing action, never as lambda calls.
  - **Plain `once let`.** A failed computation publishes nothing. The std
    collections List, Frequencies, Heap and Deque lower from their own
    source.
  - **Object map keys** that the language allows (no destroy, no caps,
    key fields) are accepted by the verifier (#635).

  A coverage manifest classifies the 145 conformance and corpus cases it
  answers for. `return` from a `defer` now lowers as a replacement of the
  enclosing result (#609).

- **First end-to-end wiring of the new pipeline (#593, #648).** Under the
  feature `champ-abi`, `OKKAMA_PIPELINE=oir2` runs a program through the
  OIR-2 pipeline into Champ: high, own, low, SPB 17 and the JIT. Builds run
  the structural checks; the full ownership verifier is a test and CI
  gate, and runs in a build only with `--verify-ownership`. `Atomic.replace`
  is now a call-boundary entry (#606).

- **All 25 P1 programs run in Champ and match the oracle (#633).** Stdout,
  checkpoints, exit code, stderr and the destroy trace all agree with the
  current Sparrow, through high, own, low, SPB 17, the loader and the JIT. To
  get there:
  - SPB 17 and Champ gained plain arrays (`array.new/len/get`, with a
    bounds unwind), completed plain construction, `obj.next` with a
    successor packet, and explicit outcomes for what low leaves as block
    unwind;
  - an admission fix stopped bound resources from reaching calls early.

  The full ownership gate stays red (19 Incomplete, one B51).

  An `okkama` built with `champ-abi` now runs Champ when
  `OKKAMA_PIPELINE=oir2` is set. It refuses SPB 16, because that build
  compiles Tomato's resource tracking out.
- **Champ loader rules from two independent audits (#652).**
  - `RETURN_PACKET_NOT_FLAT`: a returned packet must hold only admission.
  - `ENTRY_BLOCK_TARGET`: no edge may enter the entry block.
  - `FALLIBLE_DATA_OUTCOMES`: a fallible data operation in a function that
    holds services must have explicit outcomes. In plain functions the JIT
    now checks the status after it instead of using a zero.
  - `CREATION_UNCOMMITTED`: an object that may reach a resource must be
    committed before any other use.

  Selection walks treat arrays and ranges as leaves.
- **Conformance on Champ (#593).** `adapters/rust/adapter-champ.json` runs the
  suite on Champ. `tools/champ_blockers.py` ranks the Champ-only failures by
  normalised cause, and `tools/run_champ.sh` runs both engines. The first
  run passed 534 of 1038 cases on Champ, with no case failing on both
  engines.

- **Champ coverage, wave 2 (#660, #661, #569, #657).** On Champ the
  conformance suite rose from 534 to 665 of 1039 cases, and no case
  fails on both engines.
  - **Backend.**
    - A conversion is fallible only where its types make it so: `int.string()`
      is total, so code with a live resource no longer needs an unwind for it
      (#658).
    - SPB 17 carries `byte`, `float`, `rat`, `char` and enum variants, with
      comparisons, structural equality and variant access. The loader checks
      each new form, keeps float constants finite and restricts structural
      equality to plain values.
  - **Own and low.**
    - Collections, maps and variants keep their elements' obligations with
      their owners.
    - A builder carries an explicit journal of its elements.
    - A `catch` landing has a deps recipe, and `m[k] else …` lowers.
  - **Producer.**
    - Arithmetic and bit operations on `float`, `rat` and `byte`, and the
      string builtins.
    - `catch case`, `try?`, stream writes, module constants and spread
      arguments.
  - **Open calls (O1).** A call of an action value whose target is unknown
    follows one registered contract, checked against a catalogue:
    - the environment is borrowed, so one action value can be called many
      times;
    - the result may be fresh or alias the environment or an argument.

    The verifier treats two filters with the same keys as one cell, so
    repeated calls of one callable no longer leave phantom fresh inputs.

  Independent audits found no unsound acceptance; their findings are fixed
  or ticketed (#653–#656, #666–#670).

- **Champ coverage, wave 4 (#601, #622, #676, #689, #692, #695–#700, #711, #712).**
  On Champ the conformance suite rose from 673 to 908 of 1040 cases (CI on
  616048635), and no case fails on either engine.
  - **Async, wave 1, end to end.** `async main` awaiting plain async actions
    runs high → own → coro → low → SPB 17 → Champ JIT: the coro pass with
    D21 frame layouts and continuations, low with the D18 cancel envelope and
    conditional delivery, SPB 17 opcodes 64–77 and their loader rules, the
    Champ Future record (a Tomato frame with cache, slots and scope area),
    the root driver, and the JIT for async bodies (resume dispatch, frame
    slots, S-class helpers). All eight W1 cases pass, normally and under GC
    stress (V1–V10).
  - **Async, wave 2.** Cold Futures take their fresh resource inputs and own
    their outcomes; a Future or a view escapes through `cache.rehome` to a
    scope or to the caller; a temporary await takes the cached outcome
    (`await.take` with its unique-cache proof); resources, defers and pending
    exits cross suspension points; cancellation is delivered at awaits, and a
    nested close keeps it for the next one (R1, R2, R4, R5, K1).
  - **Roles, closures and `any`.** Dispatch tables, action values as layouts,
    open calls through the Closure protocol and `any` boxes run on Champ;
    managed collections of roles and `any` values that reach resources
    (#676, #689, #711).
  - **Rules.** Two audits of wave 4 and of the async verifiers were fixed
    (#692, #695); async bodies need their D21 layout in coro and low (#696);
    a scope close takes only its own service duties (#684); the full
    verifier models which creations can hold an obligation (#700);
    `scope.transfer` moves only admitted identities (#697); shielding is a
    property of every close, and `cleanup.shield` is gone (#690).
  - **Parity.** Champ's failure messages match Tomato's (#698, #712, #713);
    `catch e is Cancelled` works on Champ (#724); and, as on Tomato, a
    cancellation still pending at a task's final exit keeps the result, while
    a `defer await` of the final cleanup is interrupted by it.
- **Champ coverage, wave 3 (#569, #601, #645, #654, #666–#668).** On
  Champ the conformance suite rose from 665 to 673 of 1040 cases, and no
  case fails on both engines.
  - **Test mode.** `okkama run -t` runs through OIR-2 on Champ: SPB 17 carries
    a tests table and a `test.check` operation, and `skip`, `close`, `text` and
    `bytes` are test intrinsics with plain operands (C8b).
  - **Natives.** A catalogue beside the runtime ABI table classifies every
    native by ABI kind, transport, handle role and effect; 594 synchronous
    natives are admitted, and none is trusted by name alone. `native object`
    declarations are handles without a destroy token, and a canonical symbol
    that no provider registers fails at run time after the program has run up
    to it (C7, #645).
  - **Own.** A builder's elements live in the journal of the scope that made
    the builder, so they are destroyed with that scope, not at function exit
    (#666). Test functions are fixed observation roots, like `main` (#667). A
    handler that own routes a failure past must abandon its buffers and
    re-raise; a callee with no language parameters receives an empty packet
    (#668).
  - **Loader.** Every rule of the load gate now has a positive and a negative
    test (#654). The tests found two defects. An exhausted evidence budget was
    reported under another rule's code; that is fixed. An owned return can drop
    a live successor's must-use permission, because the successor check does
    not follow the exit protocol yet; that is #680.
  - **Async.** The OIR-2 data model for suspension, frame layouts and the
    await-unwind adapter (#601 V1).
- **OIR-2 ownership elaboration, synchronous part (#565).** A pass from
  `high` to `own` makes ownership explicit for synchronous code. It covers:
  - scope ends, call conventions and per-scope exits with the reserve;
  - defer registration and replacement;
  - successors and construction stages;
  - partitions of accepted inputs.

  Seventeen own goldens verify with `verify_own`. The pass changed some
  verifier rules, so an independent audit checked them. It found three
  rules that accepted a borrow outliving its owner. Each is now rejected,
  and each has an invalid fixture that the earlier verifier accepted.
  A later part covers closures (captures snapshotted, only fresh parts
  transferred), bound and open invocation, caps with their owner graph,
  `any` boxes, opaque values, roles and dynamic protocols. The first P1
  run then showed four own defects, all fixed: plain arrays on the
  `Stdout` path, real memory accounting, call packets that must still be
  consumed when their scope is elided, and terminator liveness after a
  staging split. Every P1 fixture now passes the own rewrite. Async is
  still to come.

- **OIR-2 verifier: memory and work (#634).** The ownership verifier ran
  out of its 256 MiB budget on the P1 programs: every flow state held dense
  vectors over every SSA value. Flow relations are now stored per value,
  sparsely, and shared between states through a persistent tree of 64-value
  pages, so a change copies only its path. Work is charged by the
  operations actually made, a dirty-state worklist runs each state once with
  its final input, and history that no observer can read (dead scalar
  constants) is dropped. The limits stay 50M work and 256 MiB.

  Verdicts do not change. A differential mode runs the previous dense
  solver beside the new one (`okkama-rs/tools/verifier-differential.sh`,
  feature `verifier-differential`) and reports every disagreement; on the
  whole corpus it compares 19,560 runs with 0 mismatches. An independent
  audit found no unsound acceptance; its findings (a false B105 when dropped
  history was named by a cleanup root map, an unchecked fast path in alias
  remapping, too broad differential exclusions) are fixed.

- **OIR-2 cleanup specialization (#591).** A pass from `own` to `low`
  expands scope closes into an explicit cleanup automaton: one plan in
  serial order across static, journal and protocol entries, the reserve
  merged whole on failure, typed failure and exit dispatch, and root
  requirements at every boundary. A compiled direct plan is used only
  with checked order evidence, and only when cleanup cannot fail or the
  reserve is empty; otherwise the common runtime merge runs.

- **Sparrow Champ: the new runtime, behind the cargo feature `champ-abi`
  (#571, #572, #573).** Champ destroys every object exactly once without
  identity tables. It is built as a candidate toolchain; the default build
  and the CLI are unchanged.
  - **Bytecode and loader (#571).** SPB 17 bytecode is emitted from OIR-2
    `low`. Before anything runs, a load-time verifier checks:
    - types, including pending values;
    - linear services and cleanup phases;
    - serial order and the direct-plan restriction;
    - failure masks computed from bodies;
    - root maps before and after helpers.

    It compares the compiler's evidence and never repairs it. Every rule
    has a negative test with a stable code.
  - **Runtime (#572).** Object layouts with an identity tail only for
    objects that have their own destroy. Packets, scopes, journals and
    owned calls with one outcome channel. A common cleanup executor runs
    the reserve and suffix merge and keeps failure links.
  - **JIT (#573).** Cranelift lowering of every P1 operation with a shared
    helper registry, precise stack maps, and the rule that a helper's
    result words are written last and never kept in the map. Owning-entry
    rejection settles the input exactly once. All cleanup runs within the
    stack headroom.

  All eleven reference programs run under the JIT, also with a collection
  at every safepoint, and give the expected destroy order.

- **Register-colouring diagnostics (#540).** `OKKAMA_PROFILE_REGISTERS=1`
  reports compiler phase times, busy-set cloning work, conflict-list capacity,
  edge moves and assigned registers. Bounded, opt-in large-function fixtures
  support baseline measurement before changing the allocator; no speedup is claimed.

- **Ownership tools for the 0.6.0 rebuild (#553, #555, #560).** Three
  developer-only aids that measure how much of ownership the compiler can
  decide statically and check every later change against today's runtime:
  - `OKKAMA_OWNERSHIP_REPORT=FILE` writes a census of where the owner of
    every value with a `destroy` is: its scope, the result, an aggregate, or
    unknown with a reason (#553);
  - `OKKAMA_OWNERSHIP_PROTOTYPE=1` removes callee-root adopts of parameters
    that every caller already owns (OH-09), and `SPARROW_TRACE_DESTROY=FILE`
    traces every destroyed identity (#555). Over 1 030 programs the traces
    are identical; std loses 12.9% of its static region operations and 20.5%
    of executed adopts, 11-ownership 11% of its time;
  - `tests/ownership-corpus`: 96 programs and 427 checks of Book chapter 20
    with identical results on both engines; pending checks wait on #578–#581
    (#560);
  - `OKKAMA_TRACE_DESTROY=FILE` gives the IR engine the same destroy trace
    as Sparrow, numbered the same way, so one program can be compared across
    engines (#561).

### Changed

- **Enum declarations accept a trailing comma after the last case (#594).**
  Parameter, argument and literal lists already accepted one. The case list
  now follows the same rule (`enum_cases … trailing_comma?`), so an enum
  written one case per line can end with a comma. `okkama fmt` treats the
  case list like any other list:
  - it stays on one line when it fits;
  - it goes one case per line when the author broke it, wrote a trailing
    comma, or it does not fit;
  - a payload keeps its own trailing comma (before, the formatter dropped
    it).

  Anonymous action parameters still reject a trailing comma, as the
  specification requires (§8.10.2).

- **Faster Sparrow: the 0.6.0 perf wave.** Micro A/B against the previous
  0.6.0 state: geometric mean −7.0% over 69 benchmarks (Docker, fat LTO, five
  runs). `float` −70%, `rat` operations −13…−26%, `try-catch` −24%, and calls,
  arrays, constructors and maps −3…−5%. Ten changes are significant, all
  faster; `json-parse` +2.7% and `map-keys` +3.8% stay within the noise band. Contents:
  - payload objects lose their extra box (#436);
  - the GC walks precomputed pointer-bearing field indices (#437);
  - SPB is decoded and verified once on the CLI path, and CLIF diagnostics are
    collected only when profiling (#480, #481);
  - one invocation record per function for closure and direct calls (#536,
    phase A);
  - direct helpers for builder, rational and map-length operations, and
    guarded scalar conversions (#537, phase A);
  - range proofs keep more integers out of GC root maps (#539);
  - register-colouring profile and fixtures (#540, stage 1);
  - direct calls to already compiled static callees (#542);
  - region entries are borrowed once per pass, and size classes come from a
    table (#543).
- **Format versions bumped (#586).** SPB 16, worker frames `OKW2`,
  conformance schemas `/2`. Old versions are rejected with a message that
  names the expected one; no old readers remain. The OIR-1 text dump keeps
  `oir 1`: version 2 belongs to the OIR-2 text format (#563), and the OIR-1
  dump is deleted with OIR-1 (#576).

- **Sparrow payload ownership prototype (#436).** PAYLOAD cells keep the
  typed owning box inline, removing the extra thin-pointer allocation.
  Tracing, downcasts, drop, builder reuse and external-memory estimates use
  the same owner. The 64-bit cell grows from 16 to 24 bytes; performance
  acceptance awaits the bounded Docker A/B and release gate.

### Fixed

- **Sparrow CLI loading (#480, #481).** Normal `sparrow` execution and
  `okkama exec` decode and verify SPB once on the VM stack, rendering uncaught
  traces before releasing the program. Test-profile execution also avoids
  the launcher's extra decode. CLIF diagnostic counts are collected only
  with compile profiling enabled, at the same pre-codegen sampling point.
  Startup and allocation improvements await bounded Docker A/B measurements.

- **Compiler CFG traversal (#469).** Dominator DFS keeps a fixed-size
  successor iterator in each frame instead of rebuilding temporary vectors
  on every edge. Unwind order, RPO and dominator intervals are unchanged.

- **Sparrow keeps AllFutures results until the awaiting scope ends (#580).**
  The results sequence had no identity, so the awaiting scope did not adopt
  the resources in it and later calls destroyed them early, in creation
  order. They now live as long as the scope and are destroyed in reverse
  order, as on the IR engine. Found by the ownership corpus.

## [0.5.8] — 2026-11-14

0.5.8 removes allocations that grow with the input from the encodings, the
regex engine and Sparrow's standard output. It also rebuilds the JIT's
liveness analysis, and makes case-insensitive regexes match whole case
folding classes. It changes no public API.
- **Encodings.** Quoted-printable encodes in one pass (#460): one 64 KiB
  line takes 0.30 ms instead of 1.18 s. base32, base64 (#461) and base85
  (#551) look symbols up in tables. Validity checks build no output (#459).
- **Regex.** Character matching allocates nothing per character (#462). A
  case-insensitive class search takes 11.9 µs instead of 34 µs.
- **Behaviour change.** With `ignore_case`, a letter now matches its whole
  simple case folding class (#550). `K`, `k` and the Kelvin sign match each
  other. Turkish `ı` and `İ` match only themselves, so `i` no longer
  matches `ı`.
- **Sparrow.** stdout and stderr write without copying the bytes (#458).
  The JIT's liveness analysis keeps one slab per function (#455, #456),
  with identical results and unchanged compile time.
- **Declined with numbers.** #454 (sort maps in the JIT) gave no gain.
  #450 (event statistics) was tried twice and taxed the default path: the
  regex benchmark rose 10% in the first attempt, and constructor and
  successor rose 3.5% in the second.
- **Release report.** The micro-benchmark A/B
  (`okkama-docs/benchmarks/reports/2026-11-14-v0.5.8/micro.html`) shows no
  regression. Sparrow is −2.1% by geometric mean over 69 reliable pairs,
  with no pair past the noise band; the IR engine is +0.1%. Conformance is
  1035/1035 on six configurations.

### Changed

- **Quoted-printable encodes in one pass (#460).** The encoder made a
  `String` per input byte and folded lines by removing tokens from the
  front of a vector, so a long line cost quadratic moves. Both engines now
  write each token straight into the output and fold by column; the output
  is byte-for-byte the same. One 64 KiB line: 1.18 s → 0.30 ms; 60 bytes:
  1.96 → 0.36 µs. Implemented by Codex, reviewed and verified by Claude.

- **base32 and base64 look symbols up in a table, in one pass (#461).**
  Decoding 64 base64 characters: 4.17 → 0.37 µs; 87 KiB: 7.1 → 0.37 ms.
  Accepted inputs, error offsets and their order are unchanged.
  Implemented by Codex, reviewed and verified by Claude.

- **Regex character matching allocates nothing per character (#462).**
  Case variants come from the character case iterators instead of three
  `String`s and a `Vec` per character. A case-insensitive class search:
  34.0 → 11.9 µs; a case-insensitive literal: 12.7 → 6.3 µs. The set of
  case variants is unchanged. Implemented by Codex, reviewed and verified
  by Claude.

- **Encoding validity checks no longer build output they discard (#459).**
  UTF valid-prefix checks, and base85 and quoted-printable invalid-offset
  checks, scan without collecting text or bytes. UTF-16 decoding of 64k
  characters: 405 → 311 µs. Implemented by Codex, reviewed and verified by
  Claude.

- **Writing to standard output no longer copies the bytes (#458).** Sparrow
  wrote stdout and stderr from an owned copy of every byte array. It now
  writes from the array itself. Writing 64 bytes: 37 → 28 ns; 64 KiB:
  6.4 → 4.7 µs; a `writeln` of a short line: 188 → 162 ns.

- **base85 looks symbols up in a table, in one pass (#551).** Decoding
  64 KiB: 3.37 → 0.29 ms. Accepted inputs, offsets and the canonical-tail
  rule are unchanged. Implemented by Codex, reviewed and verified by
  Claude.

- **The JIT's liveness analysis keeps one slab per function (#455, #456).**
  Blocks are revisited from a worklist, scratch sets are reused, and the
  sets per instruction live in one allocation whose size the
  `MAX_LIVENESS_BYTES` cap now bounds in full. Results are identical (the
  old analysis checks 1 536 generated functions in the tests); compile time
  is unchanged, since Cranelift dominates it. Implemented by Codex, reviewed
  and verified by Claude.

- **Case-insensitive regexes match whole case folding classes (#550).**
  With `ignore_case`, a letter now matches every member of its simple case
  folding class, in both directions: `K`, `k` and the Kelvin sign `K`
  match each other, as do `Å`/`å`/`Å`, `Ω`/`ω`/`Ω`, `S`/`s`/`ſ`,
  `Σ`/`σ`/`ς` and `ß`/`ẞ`. Before, the Kelvin sign matched `k` but not
  `K`. Turkish dotless `ı` and dotted `İ` now match only themselves, so
  `i` no longer matches `ı`. ASCII mode is unchanged. Implemented by
  Codex, reviewed and verified by Claude.

### Fixed

- **CI tests take minutes, not an hour (#557).** The Tests job linked each of
  the ~90 test binaries with fat LTO: 35 min on Ubuntu, 55 on macOS. It now
  builds under the gate profile (release optimisations, no LTO) and runs the
  tests with cargo-nextest in parallel, every failure in one report and a
  flaky test retried once and marked: 6.5 and 4.4 min. CI also runs on
  release branches, so each merged ticket is tested while work goes on. The
  fat-LTO binaries are still exercised by the conformance and std jobs.

- **The SIGTERM drain test waits for the slow request instead of a second
  (#556).** It slept a fixed second before signalling; on a loaded runner
  the server had not taken `/slow` yet and the test read an empty answer.
  `/slow` now says `slow started` on stderr and the test signals after it.

- **The large-function compile-time test tolerates a slow CI sample (#554).**
  It failed on every macOS CI run since 0.5.6 with `lets` growing ×8.1–9.0
  against a ×8 bound. A probe on the same runner showed every compiler phase
  growing linearly (×4–5); the failures were single slow samples on a shared
  3-vCPU machine. The pair is now measured up to three times; a quadratic
  phase (×16) still fails.

- **The quoted-printable docs say what the encoder does with tabs (#549).**
  They promised that a tab stays literal inside a line; the encoder always
  writes `=09`, which is valid RFC 2045. The docs now say so and a test
  pins it; the output is unchanged.

## [0.5.7] — 2026-11-13

0.5.7 removes the quadratic paths that the hardening audit found in
Sparrow's async collections and in the runtime's handling of values, and
makes the engines agree on two cancellation rules the owner decided. It
changes no public API.
- **Async.** `AllFutures`, `Raced`, `FirstSuccessful` and `Before`/`Within`
  listen to each input once (#443), `FutureCompletions` serves its
  requests as inputs settle (#444), and failures are ordered in one pass
  (#445): 40 000 sleeping tasks collected in 0.20 s instead of 1.52 s,
  32 000 completions drained in 0.03 s instead of 5.4 s. A request of a
  stream with a duplicated pending input no longer deadlocks (#547).
- **Values and natives.** `join` builds its string in place (#447), ranges
  in array literals push inline integers (#448), map literals read their
  operands by position (#449), and natives no longer copy big integers'
  digits (#451) or widen byte arrays to check a length (#446).
- **Engines agree.** A cancellation that arrives after an `await` has
  finished is raised at the next `await` on every engine (#546), and a
  cancelled `FutureCompletions` cancels its stream on IR and the JVM too
  (#548).
- **Release report.** The micro-benchmark A/B
  (`okkama-docs/benchmarks/reports/2026-11-13-v0.5.7/micro.html`) has no
  regression: Sparrow −3.5% by geometric mean over 72 reliable pairs, with
  `map-literal-12` −13% and `channel` −11% past the noise band; the IR
  engine −0.1%. It caught one regression before the release:
  `regex-first-match` +8–13% from #450, which was reverted and goes back to
  0.5.8. Conformance is 1035/1035 on six configurations.

### Changed

- **Sparrow's future collections no longer rescan every input (#443).**
  `AllFutures`, `Raced`, `FirstSuccessful` and `Before`/`Within` listened
  to every unfinished input again on each wake-up and picked each settled
  input with a full scan, so n inputs cost O(n²). A collection now listens
  to each input once and is told which inputs settled, in settlement order.
  On Linux, 1 CPU: 20 000 inputs settling one after another take 0.017 s of
  CPU instead of 2.48 s; 40 000 sleeping tasks collected with `AllFutures`
  take 0.20 s instead of 1.52 s. The order is unchanged: inputs settled at
  the start by position, the rest by settlement. Async micro-benchmarks are
  within ±1.5%, the run-to-run spread of the baseline.

- **`AllFutures` orders its failures in one pass (#445).** It kept each
  failure once by searching the list of failures, then sorted the
  secondaries by searching the inputs inside the sort key. Both were
  O(n²). A set and a single table of first positions replace them; the
  order stays the same: the first failure observed is primary, the others
  follow by input position. 32 000 inputs that all fail: 952 ms → 9 ms.

- **`FutureCompletions` hands out settled inputs as they settle (#444).**
  Each `completion()` request removed itself from every input, scanned and
  sorted all of them, and listened to every unfinished input again: O(n)
  per request, O(n²) to drain a stream. The stream now listens to each
  input once and serves waiting requests at the moment an input settles.
  32 000 inputs settling one after another drain in 0.028 s of CPU
  instead of 5.39 s; 32 000 already-settled inputs in 0.017 s instead of
  2.08 s. Futures no longer carry a completion-order stamp; notifications
  give the order. Async micro-benchmarks are within ±2%.

- **`join` builds its string in place (#447).** It cloned the separator,
  grew a temporary `String` part by part and copied it into the heap. Now
  the lengths are summed first and the parts copied once into a string of
  the right size; the ASCII flag comes from the parts' flags. Three short
  parts: 65 → 32 ns; one part: 33 → 18 ns; Cyrillic: 82 → 54 ns; 1 000
  parts: 7.2–7.7 → 5.9 µs. A result past the 4 GiB a string can hold is
  now an error instead of a truncated length.

- **Natives read big integers without copying their digits (#451).** A
  native that only inspected an integer argument copied a big one's digits
  into a new `Rc`, and several then copied them again into a `BigInt`. The
  host now lends the heap's integer (`integer_view`, `int64`, `bigint`);
  a copy is made only for a value the native keeps. `IntegerBytes` of a
  200-bit value: 242 → 175 ns; of a 4 000-bit value: 1 460 → 1 350 ns.

- **A map literal finds its operands at once (#449).** The generic helper
  looked up each operand by searching the instruction's uses, so a map
  literal of k entries made O(k²) comparisons. A map literal now reads its
  entries by position, with the search as fallback; instructions with a
  few operands keep the search, which costs them nothing. A 64-entry
  literal: 6.25 → 2.98 µs; `map-literal-12` −12%, `map-literal-8` −8%.

- **Ranges in array literals and accumulators skip the staging copies
  (#448).** A range part such as `[i..i + 1000]` built a vector of
  `BigInt`s, one per element, and copied it into the builder; appending an
  array copied it to a temporary first. Ranges between inline integers now
  push the words directly, a bounded chunk at a time, and an append extends
  from the source. `[i..i + 1000]`: 11.7 → 0.91 µs; `[i..i + 8]`: 166 →
  53 ns; a reduce from a 1 000-element initial array: 1 145 → 938 ns.

- **Natives no longer widen byte arrays to check their length (#446).**
  `SecretBytes` and database byte values checked a payload's length by
  turning every byte into a word and every word into a slot — about
  24 bytes of temporaries per byte. The length is now read from the array,
  and natives that take an array walk it in place instead of flattening a
  trie or widening bytes first. 1 MiB: a database byte value 943 → 125 µs,
  a `SecretBytes` 1 128 → 335 µs (the rest is the copy and the zeroing).

### Fixed

- **IR and Sparrow agree on a cancellation that comes after an `await` has
  completed (#546).** When a task's awaited future had already settled and
  the task was waiting only for its turn to run on, the IR engine turned
  that finished `await` into `Cancelled`; Sparrow let it finish and raised
  the cancellation at the next `await`. The owner chose Sparrow's rule, and
  IR now follows it: a pending cancellation is raised at the task's next
  `await`, before that future starts. `AllFutures` therefore reports the
  same secondary failures on both engines.
- **A cancelled `FutureCompletions` request cancels the stream on IR too
  (#548).** On IR, cancelling a waiting `completion()` left the stream's
  inputs running and a later request got `NoFutures`. Now, as on Sparrow,
  the request cancels the unfinished inputs, waits for their cleanup and
  fails with the cancellation, and every later request fails the same way.
  The JVM backend's runtime follows the same rule.
- **A `FutureCompletions` request no longer hangs when another request
  polls first (#547).** A request woken by a settled input was dropped
  from the waiting requests if another request served the stream before it
  ran, and nothing served it again. Two requests on a stream with one
  pending input given twice deadlocked. Only a request that is being
  cancelled leaves the queue now.

## [0.5.6] — 2026-11-13

0.5.6 fixes the language bugs found while documenting std and writing the
Bible, makes the Linux packages build again, and makes five changes to
Sparrow's collector and scheduler. Each change was measured before it was
kept.
- **Language.** An index at the end of a `confirm` condition no longer
  takes the confirm's `else` (#521). A generic library may keep a closure
  or a role value in a `once let` (#520).
- **Sparrow.**
  - The pages of a past burst are no longer swept again and again (#435):
    a program that once held a million objects runs its steady phase 2.8×
    faster.
  - Objects are marked when they are queued (#438): marking takes 23–34%
    less time on shared graphs.
  - Fewer allocations when Futures settle and sockets wake (#434, #440,
    #442): `cancel` and `event-wake` are 4–6% faster, and new connections
    to the hello server 3–7% faster.
- **Measured and declined.**
  - A larger collection floor (#544) made `sha256` 52% slower.
  - A deadline heap for timers (#441) gave parity.
- **Release report.** The micro-benchmark A/B
  (`okkama-docs/benchmarks/reports/2026-11-13-v0.5.6/micro.html`) has every
  pair within the noise band: Sparrow −2.5% by geometric mean, the IR
  engine +1.0%. Conformance is 1032/1032 on six configurations.

### Changed

- **Fewer allocations in Sparrow's scheduler (#434, #440, #442).** A Future with
  one waiter, the common `await`, wakes it without building a vector. The
  collector visits the scheduler's roots in place instead of copying them.
  Micro-benchmarks on Linux: `cancel` 268 → 256 ns, `event-wake` 214 → 205,
  `event-many-waiters` 1275 → 1217; the other async programs are unchanged.
  A poll of the reactor keeps its buffer of woken frames and wakes each
  frame once (#442). On new connections the hello server answers in
  0.112 ms instead of 0.115–0.121 ms, 8 350 requests/s instead of
  7 650–8 200; keep-alive is unchanged.

- **Sparrow stops sweeping the pages of a past burst (#435).** A program
  that once held many objects kept every small-object page for good, and
  each later collection swept them all. A sweep now keeps the empty pages
  the next cycle can fill and frees the rest. A program that held a million
  objects and then ran a long steady phase takes 0.70 s instead of 1.95 s.
  Resident memory stays where it was, because mimalloc keeps the freed
  pages for reuse.

- **Sparrow marks an object when it queues it (#438).** An object shared
  by many references entered the mark worklist once per reference. Now it
  enters once. Marking takes 23–34% less time on `11-ownership`, whose
  records sit in an array and a map at once, and 26% less after a burst.

### Fixed

- **The `else` of `confirm` after an index is the confirm's (#521).**
  `confirm size >= pair[1] else panic "short";` took the `else` as the
  index's fallback. The panic handler was lost: a false condition failed
  with a generic "confirm failed". With `else throw` it was a syntax error.
  An `else` at the top level of a confirm condition now belongs to
  `confirm`, with or without a line break before it. An index or `Maybe`
  fallback inside the condition is written in parentheses. Book §14.1;
  conformance `L01.gram.confirm.index-else`, `L07.confirm.index-else-panic`.

- **A generic library may keep a closure in a `once let` (#520).**
  `FilteredGeneration` from `testing/generation` did not compile:
  `SortedBy.ranked` keeps its sorted entries in a `once let`, and the
  entries held a closure. The rule had counted every function value and
  every role value as a possible resource. Now the compiler decides over
  the whole program:
  - a function type is a resource only when some closure of that type
    captures one;
  - a role is a resource only when some object that does it is one.

  A `once let` that would keep a resource is still refused, now with the
  type it keeps (`Cache keeps () is string, which reaches one through a
  function value or a role`). Book §18.6; conformance `L04.once.*` (five new
  cases).

## [0.5.5] — 2026-11-13

0.5.5 is the library release: the web stack, data formats, the platform, and
documentation for all of std.
- **Web.** The HTTP server beats Python's `http.server` on keep-alive and on
  new connections. The release adds route tables with the most specific
  pattern first, sessions and CSRF, HTTPS servers, compressed replies, server
  events, WebSockets walked with `for await`, and a test client for route
  tables.
- **Data.** ZIP, XML, zstd, Brotli, gzip/deflate/zlib. JSON and CSV can be read
  from a stream with `for await`. TOML and plist read like json, CSV records
  read by column name, and JWT is in `crypto/jwt` (#194).
- **Platform.** Path parts, `copy` and `move(overwrite:)`,
  `create(parents: true)`, `Run`, asynchronous processes, standard input by
  lines, buffered standard output, PostgreSQL by URL.
- **Documentation.** Every std module carries a synopsis, a description,
  errors and a comment on each public name, and `okkama man` reads them
  (#512). The examples were brought to the 0.5.5 API.
- **Language.** `test.close`, `test.text` and `test.bytes`; elementary
  functions, `min`, `max` and `clamp`.
- **Measured.** From this release the release report is the micro-benchmark
  A/B: v0.5.4 rebuilt against the candidate, 75 programs, protocol v2 in
  limited Linux containers (`okkama-docs/benchmarks/reports/2026-11-13-v0.5.5/micro.html`).
  - Sparrow is 7.5% faster by geometric mean, with 8 programs faster beyond
    the noise band and 1 slower: `try-catch` is 24% slower with peak memory
    535 → 76 MB, which is #544 and the owner's call. The IR engine is at
    parity.
  - The ladder is at parity. It caught #522 before the release, and 10-app
    runs in 95 ms and 12.5 MB.
  - Conformance passes 1025/1025 on six configurations.

### Added

- **`fs/path` takes paths apart (#124).** `Path` gains `parts()`, `stem()`,
  `extension()`, `extension_replaced(…)`, `relative_to(base)` and
  `normalized()`, for POSIX and Windows paths alike. The native
  `runtime/fs.path_parts` splits a path the same way in the IR engine,
  Sparrow and the JVM.

- **`Directory.create(parents: true)` makes the missing parents (#125).**

- **`crypto/jwt`: JSON Web Tokens (#194).** Tokens are signed and checked
  as compact JWS with HS256/384/512, RS256/384/512, ES256/384 and EdDSA:

      let key = JwtHmacKey(algorithm: JwtAlgorithm.hs256, secret: secret);
      let token = JwtToken(claims: claims, key: key, expires: Duration(minutes: 15)).string();
      JwtVerified(token: token, key: key, audience: "orders").claims().text("sub");

  The key determines the algorithm. `alg: none` and algorithm swaps are
  refused, `exp`/`nbf`/`iat` are checked with a leeway, and `aud`/`iss` are
  checked when the verifier names them. `JwtKeys` picks the key by `kid`. A
  key built from a public key only verifies. The module carries the RFC 7515
  and RFC 8037 test vectors. `examples/crypto/jwt.ok` signs a session token
  and an Ed25519 access token.

- **An XML-RPC server can answer with the standard results (#516).**
  `XmlRpcSuccess` and `XmlRpcFailure` are public, so an `XmlRpcCalling`
  written outside std returns them:

      XmlRpcSuccess(XmlRpcText("Hello"))
      XmlRpcFailure(XmlRpcFault(code: -32601, message: "Unknown method"))

  `examples/http/xmlrpc/greet.ok` serves one through `XmlRpcHandling` and
  calls it with `XmlRpcClient`.

- **`FileEntry.copy(destination)` copies a file with its permission bits
  (#126).** `copy` and `move` take `overwrite`; see Changed for `move`.

- **`TextBuffer` builds text piece by piece (#139).** `strings/buffer` keeps
  the text in the runtime, as `ByteBuffer` keeps bytes: a write appends
  without copying what is there.

      let page = TextBuffer();
      page.write("<li>", name, "</li>");
      page.writeln();
      let html = page.string();

  It is a `WritingText`, so it goes wherever text is written.

- **CSV records read their fields by column name (#202).** `CsvRecords(text)`
  takes the first row as the header:

      for CsvRecords(text) -> record {
          record.text("name");
          record.int("age");
          record.maybe("note").text() else "";
      }

  A failure names the row and the column: `MissingCsvColumn`,
  `MissingCsvValue`, `InvalidCsvValue`. `CsvRecord(fields:)` prints as before.

- **A regex answers the common questions itself (#217).** `Regex` gains
  `found(text)`, `first(text)` (a `Maybe<RegexMatch>`), `all(text)`,
  `replaced(origin:, by:)` and `parts(text)`. They walk matches as
  `RegexMatches` does; tests check them against `RegexMatches`,
  `FirstRegexMatch`, `RegexSubstitution` and `RegexParts`. The replacement
  is literal (`with` is a reserved word, hence `by`); `$1` and `${name}`
  stay with `ExpandedRegexReplacement`. Matches read named groups like json
  values: `match.int("year")`, `match.text("month")`,
  `match.maybe("day").text() else ""`.

- **`ParsedJson` reads UTF-8 bytes (#135).** `ParsedJson(bytes)` hands the
  bytes to the parser, which checks the UTF-8 itself: no Okkama string in
  between. Bytes that are not UTF-8 are `JsonError.invalid` where the valid
  prefix ends. `WebRequest.json(limit)` and `ClientResponse.json()` parse
  bodies this way: a 10 KB body takes Sparrow 146 → 134 µs and the IR engine
  181 → 141 µs (release builds). New native
  `runtime/json.json_parse_bytes_state`.

- **`Logger("shop")` writes text to standard error at info (#181).**

      let log = Logger("shop");
      log.info("started");
      log.debug("query", JsonField("ms", 9));
      log.error("payment failed", failure);

  `Logger(name:, destination:, level:)` for another destination or level;
  `debug`, `info`, `warning`, `error` and `critical` take fields, and the
  last three also the error that caused it (as the second argument: a call
  cannot mix positional and named arguments). `log.enabled(level)` asks
  before costly fields are built; `child("db")` is the logger of a part.
  `NamedLogging` stays.

- **`Decimal` does arithmetic (#191).** `plus`, `minus` and `times` are
  exact; `divided(by:, scale:, rounding:)` and `rounded(scale:, rounding:)`
  take every `math/rounding` mode; `Decimal(int)`, `rat()` and `float()`.
  The arithmetic is Okkama on the coefficient and the exponent. Lining
  exponents up may shift a coefficient by at most 4 096 digits
  (`DecimalLimitExceeded`), so a far exponent in a document cannot ask for
  millions of digits; dividing by zero is `DecimalDivisionByZero`.

- **A channel receiver is walked with `for await` (#199).**
  `Receiving.next()` answers the next value, or none once the channel is
  closed and drained. Selecting over several receivers is #509, postponed.

- **`Run` a tool and read its text (#197).**
  `await Run("git", ["status", "--short"]).text()`: the program is found on
  PATH and runs with this process's environment and directory, without a
  shell; output and errors are kept up to 1 MiB each. A non-zero exit is
  `CommandFailed.exited(code, errors)`; `completion()` takes any exit.

- **`PostgresDatabase` connects by URL (#218).**
  `PostgresDatabase("postgres://app:secret@db:5432/shop?sslmode=require")` or
  `PostgresDatabase(url:, password:)`. The host is looked up by DNS;
  `sslmode=disable` (the default) is plaintext, `require`, `verify-ca` and
  `verify-full` verify the certificate against the system trust store and
  the host, and `prefer` and `allow` are refused, since they fall back to
  plaintext without a word. Checked against a Postgres service by name on
  IR, Sparrow and the JVM.

- **CSV is read from an upload as it comes (#204).**

      for await CsvStream(origin: upload) -> row { … }
      for await CsvRecords(origin: upload) -> record { record.text("name"); }

  `CsvStream` and `CsvRecords` take an `AsyncReading` and give rows or
  records to `for await`, with `CsvStream`'s limits unless given. Walking
  such a source with `for`, or `row()`, is `AsyncCsvOrigin.walked`.

- **Language: `test.close`, `test.text` and `test.bytes` (#187).**
  `test.close(actual, expected, tolerance)` compares floats;
  `test.text(actual, expected)` names the scalar where two strings part, with
  its line and column; `test.bytes(actual, expected)` names the first
  differing offset or the sizes. IR, Sparrow and the JVM write the same
  reports. Book and spec §14, Bible §15.2; the editor grammar highlights
  them (vscode-okkama 0.9.0); conformance `L04.test.close-text-bytes-pass`
  and `-fail`.

- **Language: elementary functions, `min`, `max` and `clamp` (#192).**
  `float` gains `floor()`, `ceil()`, `round()` (half away from zero),
  `trunc()`, `exp()`, `ln()`, `log2()`, `log10()`, `sin()`, `cos()`, `tan()`,
  `atan2(y)` (`x.atan2(y)` is the angle of the point (x, y)), `finite()` and
  `nan()`; `int` and `float` gain `min(other)`, `max(other)` and
  `clamp(low, high)`. A result that is not finite is an error, as for every
  float. They are intrinsics of every engine; the Sparrow image format is
  unchanged. Book, spec §6.6, Bible §5; `t/op/float-functions.ok`.

- **ZIP archives are read and written (#185).**

      for ZipArchive(bytes).entries() -> entry {
          entry.name();
          await entry.bytes(limit: 10485760);
      }
      let zip = ZipWriting(destination: output);
      zip.add(name: "a.txt", bytes: data);
      zip.close();

  Stored and deflated members, ZIP64. Reading trusts nothing: names pass
  `ArchivePath` (no absolute names, `..`, backslashes or drives) and may not
  repeat, `ArchiveLimits` bound entries, sizes and names, members may not
  overlap, and `bytes(limit)` checks the declared size and the CRC-32, so a
  member that expands beyond what it declares is `InvalidZip`. Python's
  `zipfile` reads what Okkama writes on all three engines, and the other way
  round.

- **JSON is read from a stream and written as lines (#136).**
  `for await JsonItems(origin: upload) -> item` reads the elements of one
  top-level array, or NDJSON, one item at a time:
  210 MB of NDJSON stays at 43 MB on Sparrow.
  `await JsonLines(destination: output).write(item)` writes one compact value
  per line.

- **An XML parser (#144).**

      let feed = ParsedXml(text).document();
      feed.root().attribute("version");
      for feed.root().children("item") -> item { item.text("title"); }

  A bounded, non-validating tokenizer in the runtime checks that a document
  is well formed; there is no DTD (an internal subset is refused, an
  external one never fetched), and depth and size are bounded. `xml/parse`
  builds the `XmlElement` tree and resolves namespaces, so what a tree writes
  reads back equal. `XmlElement` reads like json: `attribute(name)`,
  `children(name)`, `text(name)`, `text()`.

- **A child process is talked to asynchronously (#196).**

      let child = Process(command);
      await child.streams().input().write("query\n");
      for await child.streams().output().lines() -> line { … }

  `Process.streams()` sits next to the blocking `input()`, `output()` and
  `errors()`:
  - its input does `AsyncWriting` and `Closing`;
  - its outputs do `AsyncReading`, with `lines()` for `for await` and
    `text(limit)`.

  A slow child no longer holds up other tasks on the IR engine, Sparrow or
  the JVM (new async natives, ABI 669–671).

- **zstd and Brotli (#184).** `compression/zstd` and `compression/brotli`
  have gzip's shape:

      let packed = ZstdCompressed(data).bytes();
      let data = BrotliDecompressed(origin: packed, limit: 10485760).bytes();

  - zstd takes levels 1–22 (3 unless told) and writes one frame with a
    checksum.
  - Brotli takes levels 0–11 (11 unless told).
  - `Compression()` in the web sends `br` to clients that take it at least as
    gladly as gzip.
  - The HTTP client asks for `br, gzip` and decodes both.
  - The JVM has neither codec: it throws the new `UnsupportedCompression` and
    the web stays with gzip there.
  - Output reads with the zstd and brotli CLIs, and the other way round.

- **`ReadUntilEnd` and `Copy` (#130).** `io/transfer` ends the hand-written
  read loop:

      let body = await ReadUntilEnd(origin: reader, limit: 1048576).bytes();
      let count = await Copy(from: reader, to: writer).count();

  - Both take sync and async sources; `Copy` takes sync and async
    destinations too.
  - A source over the limit throws `ReadLimitExceeded` after limit + 1 bytes
    and is not read further.
  - `Request.bytes(limit:)`, `ClientResponse.bytes()` and
    `ProcessStreamOutput.text(limit)` are built on them.

- **Standard input by lines (#221).**

      for Stdin() -> line { … }
      for Stdin(decoding: InputDecoding.lenient) -> line { … }
      for Stdin().chunks(size: 65536) -> chunk { … }

  - `Stdin().line()` gives one line.
  - A line loses its LF and one CR before it.
  - Lenient decoding puts U+FFFD for each bad sequence, as browsers do.
  - Every `Stdin()` reads through the runtime's one buffer, so lines and
    bytes mix.

- **`BigInt(7)` and `int()` (#190).** `BigInt` gains `plus`, `minus`,
  `times`, `divided` and `remainder` as methods next to the operators.

- **TOML and plist read like json (#140, #141).**

      let config = ParsedToml(text).root();
      config.get("server").int("port");
      config.maybe("debug").boolean() else false;
      for config.tables("replica") -> replica { replica.text("host"); }

      let info = ParsedPlist(bytes).dictionary();
      info.text("CFBundleIdentifier");
      info.date("Built");

  - `TomlTable` reads `text`, `int`, `float`, `boolean`, `get`, `tables`,
    arrays (`texts`, `ints`, `floats`, `booleans`), the four TOML dates and
    `maybe(name)`.
  - `PlistDictionary` reads `text`, `int`, `float`, `boolean`, `data`,
    `date`, `get`, `dictionaries`, `texts`, `ints` and `maybe(name)`.
  - A value of another kind is `TomlKindMismatch` or `PlistKindMismatch`,
    with the key and both kinds.
  - Nothing is converted, and there is no Json in between; the visitors stay
    for walking a whole tree.
  - Both now look keys up in a map of names instead of comparing every pair.

- **`okkama man`: reference pages from doc comments (#512, phase A).**

      okkama man                          the index of std, by area
      okkama man io/stdout                a module (std/io/stdout: std only)
      okkama man io/stdout Stdout         one declaration
      okkama man io/stdout Stdout.write   one action, every overload
      okkama man ./src/app.ok             a file of your own
      okkama man --format markdown json

  - **Comments:** a module documents itself in ordinary `//` comments whose
    text is a CommonMark subset.
    - The comment right after `module` is the overview; one after the imports
      counts too.
    - The comment right above a declaration is its documentation.
  - **Pages** have NAME, VERSION, SYNOPSIS, DESCRIPTION, PUBLIC API, ERRORS,
    ENGINE NOTES and SEE ALSO.
    - Signatures come from the declarations.
    - Hidden ones never show.
  - **One model:** `okkama_compiler::doc` is the one documentation model; the
    editor's hover reads the same comments.
  - **Terminal:** the page wraps to the width and is bold unless `NO_COLOR`;
    `$PAGER` shows it when set.
  - Book §28.4.
  - Links and hover from the model (#513), doctests and the `missing-docs`
    lint (#514), and roff, HTML and JSON (#515) follow.

- **All of std is documented (#512).** Every one of the 498 modules has an
  overview, and every public declaration and member has a doc comment, so
  `okkama man` gives a page for each. The overviews of the modules programs use
  start with a working example: each was run, or type-checked when it needs a
  network.
  Writing them corrected comments that had drifted from the code.
  - Overviews that sat after the imports moved right after `module`.
  - The generated `locale/internal` modules carry their doc comments in
    their generators, so regeneration keeps them.
  - `okkama man` notes a long comment glued to the first declaration after
    the imports (the old place of overviews): it stays that declaration's,
    and a blank line makes it the overview. The text under an Errors heading
    no longer runs into the error list.

### Fixed

- **Linux packages link against glibc 2.17 (#545).** `preadv2` (#121) and
  `renameat2` (#126) are called as system calls, not through glibc, which
  has them only since 2.26 and 2.28; the first build of the v0.5.5 packages
  failed on manylinux2014 for that reason.

- **Sparrow's heap no longer grows when a program recycles its garbage
  (#522).** The collector counted only new pages, but machine code reuses
  swept cells without telling it. A program could use up every swept cell
  before a collection came, then grow by new pages on every cycle. #503 had
  hidden this until it stopped charging every array builder: the ladder's
  `10-app` doubled its memory on Sparrow (13 → 25 MB). Swept cells now count
  as they are handed out, a page's worth at a time: `10-app` uses 12.5 MB,
  and the hello server 76 MB instead of 87.

- **`MailMessage(from:, to:, subject:, text:)` works with the system clock
  (#518).** It threw `InvalidMail` whenever the clock had a fraction of a
  second, which the system clock always has. The Date field now takes the
  whole second.

- **Parsed JSON grew Sparrow's memory (#510).** Sparrow keeps JSON nodes and
  a parse's source outside the Okkama heap, which saw only tiny handles, so
  nothing brought a collection closer: a million `ParsedJson` calls reached
  391 MB, against 28 MB on the IR engine. They now count toward the next
  collection: 42 MB, and 2.0 → 1.4 s.

- **A server's memory grew with every request (#503).** `examples/web/hello.ok`
  on Sparrow reached 483 MB after 7 400 requests; Python's `http.server`
  stays at 17 MB. Each request kept its peer, connection, request, response,
  groups and async frames forever. There were two causes in Tomato:
  - Every task started with `spawn` or `FutureGroup.start` stayed in the
    runtime's spawned list until the program ended, and that list is a root
    of every collection. Finished tasks that shutdown no longer needs are now
    dropped before each collection: it still cancels running tasks and
    reports unobserved failures.
  - The intrinsic state of a FutureGroup was traced as a root even after the
    group itself was unreachable. A group's tasks now count only while the
    group is reachable (ephemerons), so a group and its tasks no longer keep
    each other alive.

  On the IR engine every `clock.wait` slept in a thread of its own until its
  deadline, even when a timeout was cancelled. Three timeouts per request
  piled up thousands of threads, and the server died after about 4 500
  connections with "failed to spawn thread". Timers are now a deadline heap
  on the event loop, and a cancelled timer drops its continuation at once.

  The JVM runtime had the same defect (#504): every wait slept in a thread
  of its own until its deadline, so the hello server built with
  `--target jvm` ran out of threads after about 8 seconds of load. Waits now
  run on one timer thread, and a cancelled one is dropped at once.

  Now the hello server stays at 59 MB on Sparrow and 52 MB on the IR engine
  over 6 000 connections. It also answers 1 930 requests per second instead
  of 1 350. `sparrow --stats` prints a census of the objects alive after the
  last collection, by type.

- **An HTTP/2 server's drain failed when the client had left first (#502).**
  A draining HTTP/2 session sends GOAWAY and waits for it to go out. When the
  client had already closed the connection, the output stopped first, and
  the wait failed with `Http2OutputStopped` in a background task that nobody
  awaited, so the run reported it at the end. Under CPU contention the
  http/server tests failed this way in 91 runs of 240 (IR, 12 at once on 6
  CPUs); the CI runner saw it once. A GOAWAY that cannot go out now ends the
  drain quietly, and a session that closed before sending one no longer
  indexes an empty list. 0 failures in 240 runs on IR, 120 on Sparrow and 48
  on the JVM.

- **A failure could become its own secondary failure (IR, JVM).** A cleanup
  that rethrew the failure in flight, as when a task group is awaited while
  unwinding, linked the failure to itself. Matching a `catch` then walked
  the failure graph without end: the IR engine spun at 100% CPU and the JVM
  overflowed its stack. It showed with HTTP/2 over TLS when a client left.
  A failure is no longer its own or a repeated secondary, and the walks
  remember what they have seen, as Sparrow's did.

- **`PcgRandom.integer` returns for ranges wider than 2^64 (#507).** Before,
  it looped forever on every engine, because no 64-bit sample could pass
  the rejection threshold.
  - A sample takes one pair of outputs per 64-bit word that
    `stop - start - 1` needs, the first pair most significant.
  - A range up to 2^64 still takes one pair, so every sequence that worked
    before is unchanged; a test pins this on all three engines.
  - Ranges below 2^63 are sampled in 64-bit arithmetic: `integer(0, 1000000)`
    takes Sparrow 353 → 140 ns and IR 850 → 602 ns (release builds).

- **`debug/dumper` shows rats on Sparrow (#508).** Sparrow printed a rat as
  `<native>` and an array of rats as `@native`, while the IR engine printed
  `1/2 (rat)`. The debug bridge now converts a rat like other values.

- **The Russian Book's stdin example compiles (#221).** It imported
  `EndOfInput` from `io/input` and `Stderr` from a missing `io/stderr`. It
  also named `StdinBytes` and `StdoutBytes`, which are gone.

### Changed

- **The examples use the 0.5.5 API.** Fourteen examples that still did things
  the old way now use the new calls: nested directories with
  `create(parents: true)`, the parts of a `Path`, `copy` and
  `move(overwrite:)`, `Run`, environment variables read like json, CSV
  records by column name, the `Regex` shortcuts, TOML read like json, and
  `for await` over a channel and a WebSocket.

- **`BigInt` holds an `int` (#189).** Okkama's `int` already has any size,
  so BigInt arithmetic is the int's, and digits are written only when asked
  for. The product of 300 factors plus their sum takes Sparrow
  2.37 ms → 34 µs and the IR engine 2.75 → 0.34 ms (release builds).
  Signatures do not change. Moving std APIs from `BigInt` to `int` is #511.

- **`Param` is gone; the typed values bind instead (#188).** Migration:

      Param(7)                   → DbInteger(7)
      Param("Ada")               → DbText("Ada")
      Param(true)                → DbBoolean(true)
      Param(nickname)            → DbText(nickname)   // Maybe<string>: none is NULL
      Param()                    → DbNull()

  - `DbInteger` keeps the int, so an integer parameter no longer goes
    through text. An SQLite INSERT of three integers takes Sparrow
    7.6 → 6.4 µs.
  - `DbInteger`, `DbBoolean`, `DbFloating`, `DbDecimal`, `DbText` and
    `DbBytes` each take a `Maybe` of their type.
  - A `let` holding an array of different typed values needs its type:
    `let values is @DbValue = […]`.

- **A streamed body is joined once (#130).** `Request.bytes(limit:)` used to
  join the pieces one by one. A 1 MiB body in 64 KiB pieces now takes
  Sparrow 1.22 → 0.19 ms and IR 15.9 → 14.1 ms.

- **Plist reads its XML form through the XML tokenizer (#144).** Every
  document that parsed before parses to the same value; structural errors
  are worded by the tokenizer. A small dictionary takes Sparrow 82 → 32 µs
  and the IR engine 1 862 → 299 µs (release builds).

- **Gettext plural formulas evaluate in `int` (#205).** The Russian formula
  takes Sparrow 9 581 → 460 ns per lookup and the IR engine
  45 879 → 12 138 ns (release builds). Characterization tests pin the forms,
  64-bit wrap-around and every refusal.

- **A disabled log level costs almost nothing (#180).** `LogWriting` gains
  `enabled(name, level)`, and `NamedLogging` asks it before it builds
  fields, reads the clock or the process id, or makes a record. A debug
  call on a logger at info, release builds: Sparrow 1 787 → 74 ns, the IR
  engine 10 118 → 2 088 ns. Writers of one's own implement `enabled`; a
  writer that cannot tell answers `true`.

- **Standard output is buffered (#132).** The IR engine flushed after every
  write and Sparrow after every line. Now a terminal gets each line as it
  ends and a pipe or a file gets blocks of 64 KiB; `Stdout().flush()` writes
  out what is pending. The runtimes flush before standard error is written,
  before standard input is read from a terminal, before a child process
  starts, before the terminal is written and when the program ends, so the
  order holds. 200 000 lines into a pipe: Sparrow 155 → 56 ms, the IR engine
  1 084 → 590 ms (release builds, wall time). The JVM keeps flushing each
  write.

- **`move` refuses an occupied destination (#126).** It used a plain rename,
  which silently replaced an existing file. Now an existing destination is
  `FileError.already_exists`, which names it, unless the call says
  `overwrite: true`. A move with `overwrite: true` replaces in one step; a
  copy is written beside the destination and renamed over it. New natives
  `runtime/fs.copy_file` and `runtime/fs.rename_noreplace`.

- **Writers take bytes directly (#129).** `Writing.write(bytes is @byte)` and
  `AsyncWriting.write(bytes is @byte)`: `output.write(bytes)` instead of
  `output.write(ByteSnapshot(bytes))`. Every writer in std has it, and 107
  calls in std lost their wrapper.

- **Query parameters and environment variables read like json values (#134,
  #143).** `QueryParameters.first` and `values` and `Environment.variable`
  give way to `text`, `int`, `boolean`, `list` and `maybe`:
  `query.int("page")`, `env.maybe("PORT").int() else 8080`,
  `env.list("PATH")`. A value of the wrong kind is `InvalidQueryValue` or
  `InvalidEnvironmentValue`, naming the name, the value and what was
  expected.

- **The HTTP server is faster than Python's `http.server` (#75, #76, #81,
  #83, #100, #101, #108, #110, #112–#117, #503).** The hello server
  (`examples/web/hello.ok`) on Sparrow, against Python's
  `ThreadingHTTPServer` with the same client in the same container (medians
  of three rounds):

  | | 0.5.4 | 0.5.5 | Python |
  |---|---|---|---|
  | request on a kept-alive connection | 44 ms | 0.082 ms | 0.091 ms |
  | requests/s on one kept-alive connection | — | 11 300 | 10 800 |
  | new connection per request | 0.45 ms | 0.125 ms | 0.181 ms |
  | `ab -n 10000 -c 10`, requests/s | fails | 9 060 | 6 610 |

  Most of the gain is work the server no longer does:
  - TCP connections and listeners set `TCP_NODELAY`; listeners reuse their
    address. A small response goes out in one write, a large one in 64 KiB
    writes.
  - The request target was canonicalised three times a request, every
    character through an encoder, a byte buffer and a decoder: 18 µs each
    time, 1.5 µs now. Strings are no longer split to find one character;
    the head and the Host field are parsed in one pass each.
  - Header values are checked without regular expressions, chunk sizes
    without a regex compiled per chunk (19 µs → 0.8 µs), and the framing
    fields without making field names per lookup.
  - The HTTP/1 limits were rebuilt five times a request, a response was
    framed three times, a GET built a request-body reader and drained it,
    and a kept-alive connection read the next request one byte first.
  - A web endpoint's query is decoded once; headers and reply headers are
    built in linear time; in-memory bodies are read without a lock; a
    declared body over the limit is refused with 413 before it is read.
  - Static files: one open and one stat per GET instead of three stats.
  - Server peers are kept in linear time (1000 connections at once).
  - Tomato: a collection no longer looks up every dead cell in the set of
    watched objects (sweep 55% shorter), and array builders are reused
    instead of allocating Rust memory for every `map` or `filter`.
  - A 1 MiB streamed response takes 0.4 ms instead of 42 ms; a 1 MiB upload
    1.8 ms instead of 51 ms.
- **Web replies build a Response; headers are fields (#82, #207, #220).**
  The owner, 2026-11-12: «базовый объект Response, который собирается
  максимально подробно, а Text, Json, Html — надстройки-декораторы с
  понятными дефолтами»; «куки это часть заголовка, а не метод тела ответа».
  - An endpoint answers anything `Responding` (a new role in http/message):
    a `Response` built in full, or a reply that builds one with the defaults
    of its kind and takes `status:` and `headers:` for what differs.
  - The replies carry a `Reply` suffix: `TextReply("ok")`, `HtmlReply`,
    `JsonReply`, `CreatedReply`, `RedirectReply("/notes")` (303 unless told),
    `NoContentReply()`, `ProblemReply(status:, detail:)`. Statuses are
    `Status` values. The `.header(name, value)` successors are gone.
  - Headers are fields one by one: `Headers(Header(name: "Cache-Control",
    value: "no-store"), SetCookie(name: "sid", value: token),
    ExpiredCookie("old"))`. `Header` takes its name as a string; a
    `SetCookie` defaults to Path=/, Secure, HttpOnly and SameSite=Lax and
    takes `max_age:`.
  - `WebSocket(path:, application:)` routes a WebSocket; a `WebApplication`
    server knows its own URL to check the Origin of an upgrade.

  | Before | After |
  |---|---|
  | `async show(r is WebRequest) is HandlingResult` | `async show(r is WebRequest) is Responding` |
  | `Text(status: 200, text: "ok")` | `TextReply("ok")` |
  | `JsonReply(status: 201, value: v)` | `JsonReply(value: v, status: Status.created)` |
  | `Problem(401, "expired").header("WWW-Authenticate", "Bearer")` | `ProblemReply(status: Status.unauthorized, detail: "expired", headers: Headers(Header(name: "WWW-Authenticate", value: "Bearer")))` |
  | `.header("Set-Cookie", "sid=…; Path=/; HttpOnly")` | `headers: Headers(SetCookie(name: "sid", value: token))` |

- **A route table takes the most specific pattern and any number of routes
  (#103, #104).** Patterns of one method may now overlap: segment by
  segment, a literal wins over a parameter and a parameter over a final
  wildcard, so `GET /users/me` sits beside `GET /users/:id` and
  `GET /files/index` beside `GET /files/*path`. When the most specific
  pattern has no route for the method, the next one is tried. Only two
  routes of one method with the same shape (`/users/:id` and
  `/users/:name`) are refused. The 256-route limit is gone: the table is a
  segment tree, and finding a route no longer filters every route twice.

  | routes in the table | 10 | 100 | 250 | 1000 |
  |---|---|---|---|---|
  | dispatch before, µs | 4.9 | 12.6 | 24.2 | refused |
  | dispatch now, µs | 2.9 | 3.0 | 2.9 | 3.0 |

- **Routes for any method, a path written once, and code around routes
  (#77, #78).** In `web/routing`:
  - `Resource("/notes", Get(notes.list), Post(notes.add))` gives several
    methods one path; the routes in it take no path of their own (`Get(f)`).
  - `Route(method: Method.options, path:, endpoint:)` routes any one method,
    `Any(path: "/proxy/*rest", endpoint:)` every method. On one pattern a
    route of the request's own method wins over `Any`. Underneath,
    `http/routing` has `Route(pattern:, handling:)` for every method and
    `route.method_token()`.
  - `Around(x)` in a table, a `Scope` or a `Resource` puts `x` around its
    routes; `x` does the new role `Surrounding`
    (`async around(request, inner) is Responding`). It may answer by itself
    (401) or call `inner` and work with the reply; a thrown `Exception`
    reaches it as its problem reply. Arounds run outer before inner, and a
    WebSocket upgrade passes them too.
  - New module `web/around`: `AccessLog(out)` writes one line per request,
    `BearerAuth(token:)` lets through only `Authorization: Bearer <token>`.

  ```typescript
  WebRoutes(
      Around(AccessLog(Stdout())),
      Resource("/notes", Get(notes.list), Post(notes.add)),
      Scope("/admin", Around(BearerAuth(token: secret)), Get(path: "/stats", endpoint: admin.stats)),
      Any(path: "/proxy/*rest", endpoint: proxy.forward),
  )
  ```

  `WebRouting` gained `around()`; an application's own routing element
  answers `Maybe<Surrounding>.none`.

- **Request values read in the json style (#79, #111, #206).** A web
  endpoint reads route parameters, query parameters, header fields and
  cookies by name and type; a missing or malformed value is a 400 that names
  it ("query parameter page must be an integer"):

  ```typescript
  let id = request.path().int("id");
  let page = request.query().maybe("page").int() else 1;
  let trace = request.header().maybe("X-Request-Id").text() else "";
  let session = request.cookies().text("sid");
  ```

  Each of `path()`, `query()`, `header()` and `cookies()` is a
  `RequestValues` with `text`, `int`, `boolean`, `list` and `maybe`.
  Underneath, `Headers` reads the same way with http errors
  (`headers.int("Content-Length")`, `headers.list("Accept")` splits list
  fields outside quoted strings, `headers.maybe(name)`), and the new
  `RequestCookies(request)` parses the Cookie fields on the server.

  | Before | After |
  |---|---|
  | `Number(request.path("id")).int()` | `request.path().int("id")` |
  | `Number(request.query("limit") else "10").int()` | `request.query().maybe("limit").int() else 10` |
  | `headers.first(HeaderName("Content-Type"))` | `headers.text("Content-Type")` |

- **A test client for route tables (#85).** `web/testing`'s
  `WebTestClient(routes)` sends requests through a table, its arounds and
  exception scopes without a network, with `get`, `head`, `options`,
  `delete`, `post`, `put`, `patch` and `response(request)` like
  `HttpClient`, and answers the same `ClientResponse`:

  ```typescript
  let page = await WebTestClient(routes).get("/notes/7");
  test.is(page::Head::code, 200);
  test.is((await page.json()).text("title"), "Tea");
  ```

  `examples/web/testing.ok` tests a table this way.

- **Replies of bytes, streams and server-sent events (#82).**
  `BytesReply(bytes: png, media_type: "image/png")`,
  `StreamReply(body: opening, media_type: "text/csv")` (Content-Length when
  the body knows it, chunks otherwise) and `EventsReply(channel.receiving())`,
  which streams `ServerEvent`s as `text/event-stream` until the channel
  closes. `examples/web/events.ok` streams three events to the std client.

- **A WebSocket connection is walked with `for await` (#220).**
  `WebSocketConnection` gained `next()` (none once the connection has
  closed), `send_text`, `send_bytes` and `send_json`, and a message `json()`:

  ```typescript
  for await connection -> message {
      await connection.send_json(Json(JsonField("text", "you said: " + message.json().text("text"))));
  }
  ```

  `examples/web/chat.ok` holds a JSON conversation this way. An
  application's own `WebSocketConnection` or `WebSocketMessage` must add the
  new actions.

- **Trailing slashes, links to named routes, CORS (#105, #106, #77).**
  - A `WebRoutes` table answers a path that differs from a route only by its
    final slash with 308 to the declared form (`/notes/` → `/notes`);
    `WebRoutes(Slashes(SlashPolicy.strict), …)` turns it off. Underneath,
    `http/routing.Routes` takes `slashes: SlashPolicy.redirect` and stays
    strict by default.
  - A route takes `name:` (`Get(path: "/users/:id", endpoint: users.show,
    name: "user")`), and an endpoint builds its path with
    `request.link("user", RouteParameter(name: "id", value: "7"))`, percent-encoded.
  - `Cors(origin: "https://app.example")` in a table or a scope answers
    preflight requests and marks replies to that origin.
- **The old WebRequest readers are gone.** `request.path(name)`,
  `query(name)`, `header(name)` and `header(name, fallback)` did what the
  json-style readers do; the owner, 2026-11-12, approved removing them.

  | Before | After |
  |---|---|
  | `request.path("id")` | `request.path().text("id")` |
  | `request.query("q") else ""` | `request.query().maybe("q").text() else ""` |
  | `request.header("X-Id")` | `request.header().text("X-Id")` |
  | `request.header("X-Id", "")` | `request.header().maybe("X-Id").text() else ""` |

- **Files under a path, cache rules, content ETags, a file reply (#107,
  #109, #82).**
  - `Files(path: "/assets", root: assets, cache: "public, max-age=31536000,
    immutable", tags: FileTags.content)` serves `root/<name>` for
    `/assets/<name>` in a `WebRoutes` table, through its arounds.
  - `cache:` is the Cache-Control of every file. `FileTags.content` makes a
    strong ETag from the file's SHA-256, the same on every replica and
    computed once per version of a file; `FileTags.metadata` stays the default.
  - `FileReply(request: request, root: reports, path: "2026/q3.pdf")` answers
    one file from an endpoint, with ranges and validators.
  - Underneath, `http/static` has `StaticPolicy(…, cache:, tags:)`,
    `StaticFiles(…, parameter: "file")` taking the file from a wildcard route
    parameter, and `files.file_response(request, path)`.

- **Sessions and CSRF protection (#208).** New module `web/session`:
  - `Sessions(key: secret, store: MemorySessions())` keeps sessions on the
    server, found by a cookie holding a random 256-bit id signed with
    HMAC-SHA256.
  - `await sessions.started(SessionValue(name: "user", value: name))` gives a
    session whose `cookie()` goes into the reply. `await
    sessions.session(request)` is 401 without a valid one. `session.text("user")`
    reads a value, and `await sessions.ended(request)` gives the field that
    removes the cookie.
  - `Around(CsrfProtection(sessions))` makes POST, PUT, PATCH and DELETE with
    a session carry `session.csrf()` as `X-CSRF-Token` or as a form field
    `csrf`.
  - A web request now keeps its body once read, so an Around and the endpoint
    can both read it.
  - `examples/web/login.ok` logs in, reads, posts with the token and logs out.

- **gzip, deflate and zlib (#183).**
  - New modules `compression/gzip`, `compression/deflate` and
    `compression/zlib`. Each has whole-value objects,
    `GzipCompressed(data).bytes()` and `GzipDecompressed(origin: packed,
    limit: n).bytes()`, and stream codecs, `GzipCompressor(level:)` and
    `GzipDecompressor(limit:)`, for the existing `Compressing` and
    `Decompressing` roles, so `CompressedReading` and `DecompressedReading`
    work with them.
  - Decompression is bounded by `limit` (`CompressionLimitExceeded`).
    Damaged data, a wrong checksum, a cut stream or bytes after the end are
    `InvalidCompressedData`.
  - The runtime has a streaming DEFLATE: miniz_oxide in the Rust engines
    (Sparrow through the bridge of synchronous natives) and java.util.zip on
    the JVM. The gzip header, CRC-32 and length are written and checked on
    all three.
  - What one engine writes, Python's gzip and zlib read, and the other way
    round.

- **Compressed replies and transparent decoding in the client (#186).**
  - `WebRoutes(Around(Compression()), …)` gzips text, JSON, JavaScript, XML
    and SVG replies of 1 KiB and more for clients that accept gzip. A reply in
    memory keeps a Content-Length, and a stream is compressed as it goes. The
    reply says `Vary: Accept-Encoding`, its strong ETag becomes weak and it
    stops offering ranges.
  - `HttpClient` sends `Accept-Encoding: gzip` on a request without its own
    and decodes a gzip answer as it is read, up to the client's body limit;
    `page.text()` is the decoded text. A request with its own
    `Accept-Encoding` gets the bytes as sent.
  - New module `http/body_coding`: `GzipEncodedBody(origin:)` and
    `GzipDecodedBody(origin:, limit:)`, bodies coded as they are read.

- **HTTPS servers (#209).**
  - `net/tls` has `TlsIdentity(certificates:, key:)`: PEM, the server's own
    certificate first, a PKCS #8 key. It also has
    `TlsServerPolicy(identity:, versions:)` and `TlsServerHandshake`.
  - `HttpServer(listener:, handling:, tls: TlsServerPolicy(identity:
    identity))` speaks HTTPS and offers the protocols of its policy by ALPN,
    h2 first.
  - The runtimes do the server side as they do the client: rustls in the IR
    engine and Sparrow, an `SSLEngine` with a key manager on the JVM.
  - No client certificate is asked for; `TlsDetails.peer()` of such a
    connection says the peer presented none.
- **A web application speaks HTTPS and stops on a signal (#80).**
  - `WebApplication(routes).listen(address:, port:, tls: identity)` serves
    HTTPS and offers HTTP/2 and HTTP/1.1 by ALPN. `server(address, port,
    tls)` binds such a server without serving it; its own URL is https.
  - `listen()` serves until SIGTERM or SIGINT. Then the server stops
    accepting, the requests in flight get 10 seconds to finish, the server
    closes and `listen()` returns, so the program goes on and can end with
    code 0. A second signal during the drain ends the process at once.
  - Underneath is a new runtime boundary, `runtime/signal`:
    `signal_wait(["TERM", "INT"])` waits for one of the named signals and
    answers its name. A signal is handled only
    while some wait wants it; when the wait ends, by the signal or by
    cancellation, the signal gets its earlier action back. The IR engine uses
    a self-pipe and a dispatcher thread, Sparrow takes it through the bridge,
    and the JVM uses `sun.misc.Signal`.
  - The wait begins before the port is bound, so a signal that comes as soon
    as the port accepts already finds its handler.
  - `okkama-cli/tests/signals.rs` runs a real application on every engine:
    a request in flight is answered after SIGTERM, new connections are
    refused, and the program ends with code 0; an HTTPS application stops the
    same way. `examples/web/https.ok` serves HTTPS and answers an HTTP/2 and
    an HTTP/1.1 client.
- **Static files do not stall the server on a slow disk (#121).**
  - `fs/root`: `await entry.piece(offset:, limit:)` reads a rooted file off
    the program's thread. `http/static` reads file bodies with it, so
    `Files(…)` and `FileReply` do too.
  - Only a read that would wait for the disk goes to a worker. When the page
    cache holds the range, the runtime reads at once: Linux asks `preadv2`
    with `RWF_NOWAIT`; where the file system cannot tell (overlayfs, tmpfs)
    and on macOS, `mincore` over a 1 MiB window ahead of the read, which the
    entry keeps.
  - Workers: an elastic pool of up to 64 threads in the IR engine and on the
    JVM, Tokio's blocking pool with 64 slots in Sparrow.
  - With the disk limited to 8 MB/s and four cold downloads in flight, a warm
    1 KiB file now comes back as if alone: p99 0.24 ms on Sparrow instead of
    543 ms, 4.0 ms on the IR engine instead of 537 ms, 4.3 ms on the JVM
    instead of 559 ms.
  - On a warm cache, 1 MiB files cost 7–10% on Sparrow and 8% on the JVM,
    about half of it for awaiting a ready Future; the IR engine is unchanged.
  - Opening, `stat` and the content digest of `tags: FileTags.content` stay
    synchronous. Report: `okkama-docs/benchmarks/fs-121/REPORT.md`.
- **The server frames every response.** A response of known length without a
  Content-Length gets one, and one of unknown length (`StreamReply`,
  `EventsReply`, compressed streams) is chunked for an HTTP/1.1 client.
  Before, both were sent to the end of the connection, which closed after
  each. A TLS connection now ends with close_notify.

- **The server answers HTTP/1.0 (#102).** `ab` works: no Host is required,
  responses are not chunked, and keep-alive applies only when asked for.
- **RequestJson readers share one translation of reading failures (#84).**
- **The gate prints the output tail of a new std failure (#502).**
- **std hot paths without a string per character (#161, #170, #234).**
  Release builds, nanoseconds per operation (median of 5):

  | operation | Sparrow before → after | IR before → after |
  |---|---|---|
  | `MediaType("multipart/form-data; charset=utf-8; boundary=\"…\"")` | 25 426 → 5 923 | 338 750 → 272 642 |
  | the same with an extended parameter decoding to Cyrillic | 34 156 → 11 093 | 422 202 → 383 787 |
  | `Number("12345.6789").float()` and two more readings | 2 276 → 620 | 19 637 → 2 995 |

  - `mime/media_type` encodes the field body once and compares byte codes;
    token characters are one code class, quoted strings are copied in runs.
  - `strings/parse`: a dotted `float()` is read by the new native
    `runtime/number_text::float_parse`, rounded to the nearest float (before
    it rounded twice); `byte()` uses the integer reader.
  - About 60 places in std that joined arrays through a copying `map` now
    write `a + b`, `old + [item]` or `[item] + old`; the hello server's
    throughput is unchanged (18 200 requests/s on Sparrow).
  - 17 module comments told readers to run the removed Perl tool; they say
    `okkama run -t` now (#179).
- **Compiled patterns and logger thresholds are kept (#138, #182); more
  parsers compare codes (#166, #167, #168, #172).** Release builds,
  nanoseconds per operation:

  | operation | Sparrow before → after | IR before → after |
  |---|---|---|
  | `Regex(…)` built afresh and searched, as inside a method | 3 710 → 2 336 | 8 343 → 6 994 |
  | `LevelThresholds.allowed()` with 100 overrides | 4 080 → 165 | 221 712 → 2 044 |

  - The regex providers keep compiled patterns by expression and flags:
    256 in the IR engine and Sparrow, a 256-entry LRU on the JVM.
  - `LevelThresholds` resolves a logger name's threshold once and keeps
    up to 4096 names.
  - `http/sse` decodes a line from its bytes in place; `http/conditional`
    scans entity tag lists by octet; `http/form` and `logging/line` walk
    code points instead of slicing a string per character. Each has a
    characterization test that passes before and after.
- **Checksums by the runtime, CSV read once, POD gone (#193, #203, #200).**

  | operation | Sparrow before → after | IR before → after |
  |---|---|---|
  | CRC-32 and Adler-32 of 1 MiB | 90.0 → 12.8 ms | 1 930 → 8.4 ms |
  | `CsvRows` of 20 000 rows, per row | 3.83 → 2.14 µs | 67.7 → 4.1 µs |

  - `checksum/crc` and `checksum/adler32` keep their objects and call the
    new `runtime/checksum` natives (CRC-32, CRC-16/CCITT, Adler-32 from a
    seed).
  - `CsvRows` reads its text once (`once let`); the default dialect goes
    to the native scanner of `csv/stream`. Its default limits are now 64 Mi
    characters, fields of 1 Mi, a million rows and 1024 columns: the text
    is already in memory, and a 2 MB file no longer fails by default.
  - `cell` and the `async/*` modules document themselves in `//` comments
    like the rest of std; no POD is left.
- **Templates, localized digits and encoded words compare codes (#169,
  #176, #162).** Compiling and rendering a 4 KB text template with 42 tags:
  Sparrow 307 → 105 µs, IR 3.37 → 2.48 ms (release builds).
  - `template/compile` finds `{{` and `}}`, spaces and indentation by
    character code over one array of the source's characters.
  - `locale/number` maps digits by code and localizes a grouped number
    once; Latin digits leave the text unchanged; reading localized digits
    back compares codes.
  - `mime/word` sizes, splits, validates and Q-decodes encoded words by
    code.
  - Each change has a characterization test that passes before and after.
- **MIME parts, property lists, IMAP names, mailbox names and mail dates
  compare codes (#163, #171, #173, #174, #175).** Release builds, Sparrow
  and IR, before → after:

  | operation | Sparrow | IR |
  |---|---|---|
  | XML property list, ASCII strings | 204 → 89 µs | 2.33 → 1.99 ms |
  | XML property list, Cyrillic strings | 214 → 94 µs | 2.38 → 2.02 ms |
  | IMAP name to modified UTF-7 and back, Cyrillic | 34.3 → 23.6 µs | 374 → 285 µs |
  | IMAP keyword flag | 1.26 → 0.36 µs | 10.3 → 8.8 µs |
  | mail date with a comment, plus a Message-ID | 54.6 → 9.1 µs | 429 → 201 µs |
  | two-part MIME message | 269 → 257 µs | 7.38 → 7.37 ms |

  - `mime/part` finds a header's colon with `find` and checks boundary
    characters by code ranges.
  - `plist/parse` scans XML text, checks characters and decodes entities
    by code; text without `&` or `\r` is taken as it is.
  - `mail/imap_name` encodes and parses modified UTF-7 by code.
  - `mail/mailbox` checks keywords, storage identifiers and Maildir names
    by code and matches Maildir flag letters by code.
  - `mail/message` takes each date token with one slice instead of writing
    a buffer byte by byte, and checks Message-ID characters by code.
  - Each change has a characterization test that passes before and after.
- **`SecureRandom` numbers take one runtime call (#195).** Before, an
  integer cost three runtime calls (eight bytes, then two
  arbitrary-precision sampling steps) and a float cost two. Release builds
  on Linux, before → after:

  | operation | Sparrow | IR |
  |---|---|---|
  | `integer(0, 1000000)` | 1278 → 163 ns | 2190 → 604 ns |
  | `float()` | 412 → 123 ns | 1179 → 555 ns |
  | `bytes(16)` | 321 → 299 ns | 1109 → 1068 ns |

  - New runtime natives `secure_integer` and `secure_float` sample in the
    runtime, on all three engines.
  - On Apple systems the bytes come from `arc4random_buf`, a user-space
    ChaCha20 generator that the kernel seeds and reseeds. Before, each
    request was a `getentropy` system call, about a microsecond.
  - Elsewhere the bytes still come from `getrandom`. glibc 2.41 on Linux
    6.11 and later serves it from the vDSO with a generator of the same
    kind. The runtime keeps no generator state of its own.
  - `SecureRandom.integer` accepts ranges wider than 2^64; before, it
    never returned for them (#507).
- **CLDR tables are runtime data (#223, #222).** `std/locale/internal` was
  4.8 MB of generated Okkama. Every program that formatted a number compiled
  it, and every formatted value split thousands of cells of string literals
  again. The generators now write the tables to `cldr-*.dat` files, 944 KB
  of gzip in all, next to the other runtime data. A runtime reads a file the
  first time one of its tables is asked for, and the generated modules look
  records up through the new native `runtime/cldr::cldr_fields`.

  Release builds, before → after:

  | operation | Sparrow | IR |
  |---|---|---|
  | decimal number | 175 → 35 µs | 303 → 116 µs |
  | long date | 266 → 67 µs | 442 → 158 µs |
  | currency with its name | 548 → 114 µs | 808 → 261 µs |
  | full date and time with the zone name | 644 → 84 µs | 798 → 260 µs |

  - Start of a program that formats one full date and time (compile, start,
    one value): Sparrow 345 → 140 ms, IR 78 → 49 ms, JVM 292 → 166 ms.
  - The 57 shard modules of zone and currency names are gone; the objects of
    `locale/internal` keep their actions.
  - All 725 CLDR locales format numbers, currencies, dates with zone names,
    lists and likely subtags exactly as before on all three engines.
  - The std inventory and coverage matrix of the conformance suite are
    rewritten for 0.5.5.
- **Sparrow carries module constants as data (#506).** A constant's value
  used to be built by its init function, one instruction per element, and
  Cranelift compiled that function at the first read. The Sparrow image now
  carries plain constants as data: scalars, arrays and maps of them. Tomato
  builds the value at the first read without running code.

  Release builds, before → after:

  | constant | Sparrow build | start |
  |---|---|---|
  | 1 000 strings | 32 → 7 ms | 12 → 8 ms |
  | 2 000 strings | 166 → 8 ms | 14 → 8 ms |
  | 8 000 strings | 54 → 11 ms | 28 → 9 ms |
  | the CLDR tables as constants, one date | 2 105 → 177 ms | 324 → 77 ms |

  An empty program builds in 8 ms. Of the 177 ms for the CLDR tables, the
  front end takes 168, parsing and evaluating 3 MB of literals.
  - The image format is SPB 15: programs built by earlier releases must be
    rebuilt.
  - Constants with enum cases or rationals keep their init functions.
  - The IR engine and the JVM are unchanged.

## [0.5.4] — 2026-11-12

0.5.4 is the review of the standard library (#352).
- **Method.** Every module of `std/` was read against
  `docs/std-principles.md` and kept, simplified or rewritten in place.
  Nothing left std (the owner, 2026-11-11). Three exemplars set the shape:
  json, fs/file and the HTTP client. Six waves then applied it bottom-up:
  core, formats, network, platform, web and mail.
- **The surface.** Answers have nouns instead of `value()`. Records show
  themselves through caps, machinery is `hidden`, and constructors take named
  arguments with defaults.
- **The examples pass.** A last reading of the 61 programs in `examples/`
  with the owner made objects answer in the form people use:
  - a capture answers text, a digest its hex, an instant its RFC 3339 form,
    a server its port and a date its days;
  - whole durations read `Duration(seconds: 5)`;
  - parts of one kind are passed one by one.
- **The language.** It gained `once let` (#491), `hidden` actions (#365),
  `for` over `Batching<T>` sources (#465), and `...string` tails that turn
  values into text: `out.writeln("count: ", 5)` and `Formatted("{} of {}",
  done, total)`.
- **Fixed.**
  - http: the server drain (#496) and HTTP/2 targets (#497);
  - JSON numbers in templates (#494), Windows roots (#492) and
    `CounterNonce` (#493);
  - the compiler: overloads with collection literals (#501) and nested
    arrays as roles of roles (#488);
  - the PGO training programs (#500).
- **Tests.** Conformance has 1021 mandatory cases, and the t/ suite 50 646
  checks per configuration.
- **Speed.** The ladder report is
  okkama-docs/benchmarks/reports/2026-11-12-v0.5.4. It is the first to
  compare against Go, Java, Kotlin and Python (#363). Against v0.5.3, rebuilt
  and measured the same morning:
  - Tomato is 4.1% faster by geometric mean and faster on every program;
    `11-ownership` is 16% faster (#473, #483, #484);
  - the JVM backend is 2.0% faster.

### Added

- **Language: a `...string` tail turns values into text (#352).** The owner,
  2026-11-12: `Formatted("foo: {}, bar: {}", foo, bar)`. A value that is not
  a string reaches a `...string` tail through its own `string()`: `int`,
  `float`, `rat`, `byte`, `bool`, `char`, and objects and role values whose
  type answers `string() is string`.
  - `out.writeln("count: ", 5, ", ready: ", true)` prints `count: 5, ready:
    true`, and `out.writeln(Formatted("{} version {}", id, id.version()))`
    fills the slots. `strings/format` gains `Formatted(pattern, values...)`.
  - The checker inserts the call, so IR, Sparrow and the JVM run the same code.
    The conversion is the last resort: a signature that fits as written wins,
    so `kind(1, "a")` still picks `...any`. A value without `string()` is a
    compile error; a spread `values...` is not converted.
  - Book §18.4 and Bible §13.4 (EN, RU); conformance cases
    `L03.variadic.string-tail-converts` and `…-rejects-textless`.

- **Language: `for`, `map`, `filter`, `reduce` and `find` walk `Batching<T>`
  sources (#465).** `collections/iteration` gains `role Batching<T> {
  batch() is @T; }` for sources consumed as they are read.
  - `for source -> item` calls `batch()` once per batch and walks each batch
    with the array loop. The first empty batch ends it.
  - `next`, `last`, `return` and `defer` work as in any `for`, and `last`
    asks for no further batch.
  - A source that does both `Iterating<T>` and `Batching<T>` is walked in
    batches.
  - Why: a cursor costs an object and three role calls per item.
    Reading 100 000 lines of a file with `for` over a batching source takes
    0.09 µs per line on Tomato, against 0.76 µs for a `line()` loop and
    1.46 µs for a cursor, and memory stays at one batch. IR and the JVM are
    about four times faster than with `line()`.
  - The runtime native `runtime/fs.file_state_read_lines(state, limit)`
    cuts the next batch of whole lines in Rust (IR, Sparrow) and Java (the
    JVM).
  - Conformance contract `COLL.BATCHING` has six cases.
  - Book §12.5 and §13, spec §9.9 and Bible §8.6 describe the protocol.

- **Examples for the modules people use directly (#352).** 22 new programs
  in `examples/`, each with its `.expected` output, run by
  `examples/check.py` on IR, Sparrow and the JVM (the owner: «примеров бы
  еще накинуть на нужные модули. fs/directory, например»):
  - `fs/directory`: list, walk a tree, create/rename/remove, errors;
  - `strings/parse`, `time` (dates, durations, zones, formats), `regex`
    (search, replace and split), `encoding` (text and bytes, a binary
    record), `collections` (sort and search, lazy views), `random`
    (seeded), `text/layout`;
  - `async` (a channel between a producer and a consumer; timeouts, races
    and waiting for all), checked in a container like the async tests.

- **Language: `once let` keeps a value computed once per object (#491).**
  The owner, 2026-11-11: a mark on the value, not on the method. The word
  is `once`, «ближе к истине». It was `memo let` before the release.
  Acceptance replaced it, so no released code needs a migration.
  `once let kept = source.items();` in an object's action computes the value
  the first time and reads a hidden slot of `self` afterwards.
  - The compiler refuses a value that reads a parameter or a local, one that
    reaches an effect (natives of the clock, files, network, processes,
    randomness or environment; `Cell`, `async` objects, `await`, `spawn`,
    followed through concrete objects' actions), a resource, and a `once let`
    outside an action body's own statements. Calls through a role or a
    function value are trusted.
  - Slots are left out of `==`, map keys and `Dumper`. A successor starts
    with empty slots, and a value that throws leaves its slot empty.
  - IR: hidden `$onceN` fields of `Maybe<T>` marked `once`, and the
    instructions `once.load` and `once.store`. Each engine keeps the slot its
    own way: the IR runtime beside the fields, Sparrow and the JVM in the
    field itself, skipped by equality, keys and dumps.
  - Conformance contract `OBJ.ONCE-LET` with five cases; `t/lang/once.ok`
    runs in every configuration. Book §18.6, Bible §13.13, VS Code
    highlighting.

### Changed

- **Examples pass: objects answer in the form people use (#352).** The
  owner, 2026-11-12: «любой объект сам знает, какую информацию и в каком виде
  он должен предоставить… а не городи вокруг заборы из декодеров,
  форматтеров». `docs/std-principles.md` §1 records the rule. The 61 programs
  in `examples/` were read with the owner, and the std behind them changed:

  | Before | After |
  |---|---|
  | `Duration(value: 5.rat(), unit: DurationUnit.second)` | `Duration(seconds: 5)` |
  | `Json([JsonField("id", 7)])` | `Json(JsonField("id", 7))` |
  | `Headers([a, b])`, `LogFields([…])`, `SettingKey(["server", "port"])` | `Headers(a, b)`, `LogFields(…)`, `SettingKey("server", "port")` (32 objects) |
  | `HttpClient(resolver: FixedResolution([]), endpoints: ListedNetworks([IpNetwork(…)]))` | `HttpClient(endpoints: LoopbackEndpoints())` |
  | `FutureGroup` + `serving.start(server.serve())` + `serving.wait()` | `server.started()`; `drain(limit:)` waits |
  | a loop over `request.body().reading()` | `await request.text(limit: 4096)` |
  | `StatusCode(page::Head::status).number()` | `page::Head::code` |
  | `server.local_endpoint()::Parts::port` | `server::Local::port` |
  | `WebRoutes(routings: [Scope(prefix: "/api", routings: […])], fallback: f)` | `WebRoutes(Scope("/api", Get(…), Post(…)), Fallback(f))` |
  | `Rfc3339(origin: instant, offset: utc).string()` | `instant.string()` |
  | `IsoDate(origin: date).string()`, `DaysBetween(left:, right:).count()` | `date.string()`, `release.days_until(deadline)` |
  | `GregorianDay(GregorianDay(d).number()).date()` | `Date(day_number: d.day_number())` |
  | `Zoned(local:, zone:, fold:).instant()` | `berlin.instant(local)` (`Fold.earlier` by default) |
  | `TemplateBindings(TemplateBinding(path: TemplatePath(…), value: …))` | `template.string(["user.name": "Ada"])` |
  | `Utf8Decoded(origin: done::Captured::output).string()` | `done::Captured::output` (text; `::Bytes` keeps bytes) |
  | `ProcessInput(origin: p).write(ByteSnapshot(Utf8Encoded(…).bytes()))` | `p.input().write("text\n")`; `p.output().text(limit:)` |
  | `InheritedCommand(program:, arguments: [])` | `InheritedCommand(program:)` |
  | `client.output().write(ByteSnapshot(Utf8Encoded(…).bytes()))` | `client.output().write("hello")` |
  | `FixedResolution(HostAddresses(host: HostName(…), addresses: […]))` | `FixedResolution(["api.example.test": ["192.0.2.10"]])` |
  | `Utf8Decoded(message.bytes()).string().split("\r\n").join("\n")` | `message.string()` |
  | `headers().first(MessageHeaderName("Subject"))` | `headers().first("Subject")` |
  | `AllowedLogs(origin:, allowing: LevelThresholds(fallback:, overrides: [LevelOverride(name: LogName("shop", "db"), level:)]))` | `AllowedLogs(origin:, level: LogLevel.info, overrides: ["shop.db": LogLevel.debug])` |
  | `TextStreamLogs(origin:, zone: FixedZone(name: "UTC", …))`, `RedactedLogs(…, replacement: Json(…))` | `TextStreamLogs(origin:)` (UTC), `RedactedLogs(origin:, names:)` (`"[redacted]"`) |
  | `TemporaryDirectory(parent: Directory(path: Path(".")), prefix:)` | `TemporaryDirectory(prefix:)`, in `Environment().temporary()` |
  | `TemporaryFile(directory: Directory(path: root), prefix:)` | `scratch.file(prefix:)`; `file.write([…])`, `file.write("text")`, `file.size()` |
  | `entry.path().string().slice(root.string().length() + 1, …)` | `entry.path().name()` |
  | `out.writeln("lowest " + scores.first().string())` | `out.writeln("lowest ", scores.first())` (159 lines in `examples/`) |
  | `HexEncoded(Sha256(Utf8Encoded("x").bytes()).bytes()).string()` | `Sha256("x").hex()`; `Sha256().state("hello ").state("world")` (every digest and `Hmac`; `Digesting` has `hex()`) |
  | `add.execution([Param("tea"), Param(1)])`, `db.execution(sql, [])` | `add.execution(Param("tea"), Param(1))`, `db.execution(sql)` (roles `DbExecuting`, `DbConnection`, `Transaction`, `PreparedStatement`) |
  | `CsvStream(ByteBuffer(Utf8Encoded(text).bytes()).reading())` | `CsvStream(text: …)`; `ByteBuffer("text")` |
  | `SecretBytes(Utf8Encoded("key").bytes())` | `SecretBytes("key")` |
  | `cipher.sealed(nonce, Utf8Encoded("h").bytes(), Utf8Encoded("t").bytes())`, `Utf8Decoded(cipher.opened(…))` | `cipher.sealed(nonce, "h", "t")`, `cipher.opened_text(nonce, "h", sealed)` (role `Sealing`) |
  | `ArchiveFile(…, data: Utf8Encoded("…").bytes())` | `ArchiveFile(…, text: "…")` |

  The older forms stay; nothing leaves std. `Utf8Encoded` is a `ByteSource`.
  Book §26.5 (EN, RU) shows the new forms.

- **Language: `hidden` marks an action (#365).** An action that only its own
  object calls is written `hidden secret() is int { … }`, one by one, and
  `hidden async` marks an async one. The rules are unchanged: such an action is
  callable only through `self` from the same object's actions, cannot be bound
  as a value, and cannot implement a role action. `hidden` now means one thing
  everywhere: not part of the public contract (a module for declarations, an
  object for actions).
  - Only actions take `hidden` inside an object. `hidden Name(...)` is "A
    constructor cannot be hidden", and `hidden` before a field, cap, `destroy`
    or test is a syntax error.
  - `private` is no longer a keyword, and the section it began is gone.
    Migration: delete the `private:` line and write `hidden ` before each
    action that followed it.
  - Every program in std, conformance, t/, the tests and the examples was
    rewritten this way: 166 sections, 310 actions, 113 files. For each file,
    the syntax tree was checked to be the old one with each action marked
    hidden.
  - The CLDR generators emit `hidden` too.
- Diagnostics follow: `Action "secret" on object "Cash" is hidden`, `Hidden
  action "secret" cannot be used as a value`. The lint rule `unused-private`
  is now `unused-hidden`, and IR prints the attribute as `hidden`.
- Conformance:
  - `GRAM.PRIVATE-SECTION` and `OBJ.PRIVATE-ACTIONS` are now
    `GRAM.HIDDEN-ACTION` and `OBJ.HIDDEN-ACTIONS`, with their cases renamed
    to `*.hidden*`.
  - New cases reject a hidden constructor and a hidden field.
  - `tools/inventory_std.py` leaves hidden objects, roles, enums and actions
    out of the std contracts.
- VS Code extension 0.8.0:
  - `hidden` is highlighted before actions and `const`; `private` is no
    longer a keyword.
  - `make install` and `make install-pgo` now install the extension too,
    when VS Code and npm are present. The installed 0.6.0 had never
    highlighted `hidden`.
  - The tokenizer test checks std modules instead of the removed `examples/`.

- Every std module is formatted by `okkama fmt` (#352): 437 of 468 modules
  (the generated locale data aside) were not, 57 of them written as a few
  very long lines. Only whitespace changed; each file's syntax tree was
  compared before and after, and `okkama fmt --check` over std is clean.
- `json` is the first module reviewed (#352), the exemplar for the others.
  Its public API changes; the owner approved each change:
  - One error enum, `JsonError`, replaces seven. Migration: `WrongJsonKind.detailed`
    → `JsonError.wrong_kind`, `MissingJsonValue.pointer` → `missing`,
    `InvalidJsonNumber.detailed` → `invalid_number`, `InvalidJson.located` →
    `invalid`, `DuplicateJsonMember.named` / `.located` → `duplicate_member` /
    `duplicate_member_at`, `InvalidJsonIndentation` → `invalid_indentation`.
    `MissingJsonLocation` is gone, since nothing could throw it. A
    `catch JsonError.wrong_kind(pointer, expected, actual)` binds the fields.
  - One way to read an optional member. `optional(name)` and `JsonOptional`
    are removed. `optional(n).text(x)` becomes `maybe(n).text() else x`,
    `optional(n).items()` becomes `maybe(n).list() else []`, and
    `optional(a).optional(b)` becomes `maybe(a).maybe(b)`. `JsonMaybeReader`
    gained `maybe(name)`, `present()` and `pointer()`.
  - Objects are walked by name with `for`, not with closures:
    `for doc.names() -> name { doc.get(name) }`. An object built from
    another is `Json(doc.names().map() -> name { JsonField(name, …) })`, and
    `merged(other)` joins two. This replaces `fields()`, and `JsonField` no
    longer has `name()` and `value()`. Lookup by name is indexed (see
    Performance), so the walk is linear.
  - The readers of `maybe(name)` and `presence(name)` give the member as a
    node of any kind with `node()`, which was `value()`:
    `order.maybe("meta").node() else Json()`.
  - `JsonInteger` and `JsonInt` were helpers of `integer()` and `int()`. They
    are one hidden `ExactJsonNumber` now.
  - `web/request` follows. `RequestJson.fields()` is gone, since its objects
    are walked with `names()` and `get(name)`. The body parse catches
    `JsonError`. `RequestJsonOptional` is built on `JsonMaybeReader`, and its
    `value()` is `node()`.
  - `logging/field` follows. `LogFields(values is Json)` is a new
    constructor; `CombinedLogFields` is `merged`, and redaction rebuilds the
    fields by name.
    For a list with both an empty and a repeated name, the error is now
    "duplicate field name", not "invalid field name"; both are still
    `InvalidLogField`.
  - `config/document` walks JSON objects with `for … names()`.
  - New characterization tests pin `config/document`, `logging/field` and
    `logging/redact`, which had none.

- **`fs/file` is reviewed (#352), the second exemplar, with the fs layering
  fixed.** The owner approved each change.
  - A file is a resource read and written through two symmetric views. The
    first view used picks the mode (the runtime gains `file_state_open`), so
    `binary: true` and the four constructors go: `File(path: …, mode: …,
    encoding: …)` with defaults (reading, UTF-8).
    - `file.text()`: `for … -> line` (in batches, #465), `line()`, `lines()`,
      `content()`, `write`, `writeln`, `rewrite` (empty and write anew).
    - `file.binary()`: `for … -> b`, `byte()`, `bytes(n)`, `bytes()`,
      `offset()`, `seek(…)`, `truncate(…)`, `write`, `<-`.
  - `file.lock(mode) is Maybe<FileLock>` does not wait, and a lock in the
    way is `Maybe.none`. `file.locked(mode)` tells whether the file is locked
    in that mode now, by this process or another (new runtime native).
  - One `FileError` for the whole fs domain, in the new module `fs/error`:
    `not_found(path)`, `already_exists(path)`, `permission_denied(path)`,
    `not_empty(path)`, `not_symbolic_link(path)`,
    `invalid_hard_link_source(path)`, `invalid_text(path)`,
    `invalid_operation(message)`, `unsupported_encoding(name)`,
    `failed(code, message)`. `FileFailure(failure, path).error()` maps a
    runtime failure for the fs modules.
  - The layering is fixed. `FileEntry` moves to the new module `fs/entry`.
    `fs/lock` sits below `fs/file` and no longer imports it, and the
    `locking(int, int)` hook goes. fs/directory, glob, root, watch, link,
    temp and os/directory import `fs/error`, not `fs/file`.
  - The role `ReadingText` names its whole read `content()` (was `text()`);
    `io/stdin`'s `Utf8Input` follows.
  - Migration:

    | Before | After |
    |---|---|
    | `File(mode: m, path: p, binary: true)` | `File(path: p, mode: m)`, then `file.binary()` |
    | `FileContent(origin: FileEntry(path: p)).bytes()` | `File(path: p).binary().bytes()` |
    | `file.read_text()` | `file.text().content()` |
    | `FilePosition(origin: file).seek(…)` | `file.binary().seek(…)` |
    | `FileLock(origin: f, mode: m, waiting: …)` | `f.lock(m) else …` |
    | `FileSystemFailure.detailed(code, _)` with `code == "not_found"` | `catch FileError.not_found(path)` |
    | `DirectoryNotEmpty`, `NotSymbolicLink`, `InvalidHardLinkSource` | `FileError` cases |
    | `import "fs/file" take FileEntry` | `import "fs/entry" take FileEntry` |

  - Callers follow: mail (a busy mailbox is `InvalidState`), http/cookie_jar,
    http/static, mime/types and logging.
  - `fs/file` has inline tests at last, for text, bytes, errors and locks, in
    a temporary directory.
  - New `examples/fs/file/` shows each task as a program with its expected
    output, and `examples/check.py` runs them.
- The benchmark ladder compares Okkama with Go, Java, Kotlin and Python
  instead of Perl and Ruby (#363). The twelve programs have ports in each
  language with the same output. README and LLM-GUIDE quote the 0.5.3
  numbers. Cold runs: Sparrow is 2.2× slower than Go, 1.5× faster than Java,
  1.85× faster than Kotlin and 6.3× faster than Python. Warmed up, Go and
  HotSpot are 2.4–2.6× faster than Sparrow.
- Book, both languages: §26.5 starts from the std principles and the review
  (#367). The 187 links to `std/*.md`, which were never in this repository,
  now name the okkama-docs guide (`docs/std/…`) instead. The legacy `stdlib/`
  passages go as the review finishes each area.

- **`http`: statuses and methods are enums (#352).** This starts the review
  of the HTTP client, the third exemplar.
  - `Status` has a case for each code of the IANA registry (`Status.ok`,
    `Status.not_found`, `Status.continue`, …), and `other(code)` for a code it
    does not name. `StatusCode` maps both ways and classifies:
    `StatusCode(404).status()`, `StatusCode(Status.not_found).number()`,
    `class()`, `phrase()`. `Status.other(404)` is refused
    (`InvalidStatus.named`), so every status has one spelling.
  - `Method` is `get, head, post, put, patch, delete, options, trace,
    connect, other(name)`. `MethodName` maps a method to its token and back.
    `Method.other("GET")` is refused (`InvalidMethod.standard`).
  - New `http/token`: `HttpToken` checks the token grammar of RFC 9110. Field
    names, codings, media types, cookie names and WebSocket tokens used to
    borrow `Method` for that check.
  - Status checks inside `http` read as cases and classes:
    `status == Status.not_modified`,
    `StatusCode(status).class() == StatusClass.successful`.

    | before | now |
    |---|---|
    | `Status(404)` | `Status.not_found` |
    | `Status(code)` | `StatusCode(code).status()` |
    | `status.code()`, `.class()`, `.phrase()` | `StatusCode(status).number()`, `.class()`, `.phrase()` |
    | `Method("GET")` | `Method.get` |
    | `Method(token)` | `MethodName(token).method()` |
    | `method.string()` | `MethodName(method).string()` |
    | `Method(text).string()` as a token check | `HttpToken(text).string()` |
    | `ProxyConnectRejected.status(int)` | `ProxyConnectRejected.status(Status)` |
- **`http`: messages show themselves through caps (#352).** The owner: an
  object reveals itself through a public cap, in the way it chooses, not
  through accessors.
  - `Request` and `Response` take named arguments with defaults:
    `Request(url: "https://example.com/")` is a GET with no fields and an
    empty body, and `Request(target: …)` takes any request target.
    `Response(status: Status.not_found)` has no fields and an empty body.
  - Their heads are the cap `Head`: `request::Head::method`, `::target`,
    `::headers`, `::version`, and `response::Head::status`, `::headers`,
    `::version`. `body()` stays an action: it is the opening to read.
  - `ClientResponse`, what a client gets back, is a mechanism:
    - its cap `Head` has `status`, `class`, `headers` and `version`;
    - its cap `Exchange` has `request`, `response`, `history` and `details`;
    - `await page.text()` decodes the whole body by its charset (UTF-8,
      US-ASCII or ISO-8859-1, else `UnsupportedBodyCharset`);
    - `bytes()` and `json()` read the whole body, and `reading()` reads it
      piece by piece.
  - `ExchangeHop` has the cap `Exchange` (`request`, `response`).

    | before | now |
    |---|---|
    | `Request(Method("GET"), AbsoluteTarget(ParsedUrl(text).value()), Headers([]))` | `Request(url: text)` |
    | `request.method()`, `.target()`, `.headers()`, `.version()` | `request::Head::method`, … |
    | `response.status()`, `.headers()`, `.version()` | `response::Head::status`, … |
    | `result.response().status().code() == 200` | `result::Head::status == Status.ok` |
    | `result.response().body().reading()` | `result.reading()` |
    | `result.request()`, `.response()`, `.history()`, `.details()` | `result::Exchange::request`, … |
- **`http`: `HttpClient()` works out of the box (#352).**
  - Its parts are named arguments, each with a default:
    - `resolver` (system DNS), `trust` (system roots);
    - `endpoints` (public only), `protocols` (HTTP/1.1);
    - `limits`, `timeouts`, `connections` (8), `clock`;
    - `redirects` (none followed) and `cookies` (none kept).

    The TLS policy follows from `trust` and `protocols`.

    ```typescript
    let client = HttpClient();
    let page = await client.get("https://example.com/");
    let created = await client.post(url: "https://api.example.com/orders", body: JsonBody(order));
    let browser = HttpClient(cookies: MemoryCookieJar(), redirects: Redirects(limit: 5));
    ```
  - Shortcuts for every REST method: `get`, `head`, `options` and `delete`
    take a URL; `post`, `put` and `patch` take a URL, a `Content` and
    optional fields. The content's media type becomes Content-Type and its
    length Content-Length, unless the fields already set them.
  - New role `Content` in `http/body`, with `JsonBody(json)`,
    `TextBody(text)` and `BytesBody(bytes)`.
  - The connection-owning engine is now `HttpTransport`. Proxies use it, and
    `HttpClient` builds on it. The role `Exchanging` and `HttpClientKey`
    moved to `http/exchange`, so that the client can use the redirect and
    cookie decorators without an import cycle.
  - `RedirectPolicy(maximum, https_downgrade)` is
    `Redirects(limit: 10, https_downgrade: false)`, read through its cap
    `Rules`.
  - `SystemTrustStore` does `TrustStore`: `trust: SystemTrustStore()`.
    `SystemTrustStore().result()` is gone.
  - `MemoryCookieJar()` defaults its clock and limits.
  - The client's tests talk to a loopback server: shortcuts, the default
    endpoint refusal, and a redirect that carries a cookie.
  - `examples/http/client/` shows a GET as text, a POST of JSON and the
    reading of a status, each against a stand-in local server. The Book
    (§26.5) and the okkama-docs guide describe the client.
- **std review, wave 1: core (#352).** Answers get their nouns and objects
  become the subject they are about (`docs/std-principles.md` §2).
  - `strings/parse`: one `Number(text)` reads every number type, and
    `Truth(text)` reads a truth value. The base belongs to the reading
    (`Number("ff").int(16)`). The errors (`InvalidInteger`, …) are unchanged.

    | before | now |
    |---|---|
    | `ParsedInt(t).value()`, `ParsedInt(t, 16).value()` | `Number(t).int()`, `Number(t).int(16)` |
    | `ParsedFloat(t).value()`, `ParsedRat(t).value()` | `Number(t).float()`, `Number(t).rat()` |
    | `ParsedByte(t, 2).value()` | `Number(t).byte(2)` |
    | `ParsedBool(t).value()` | `Truth(t).bool()` |
  - `checksum`: the role `Checksumming` answers `checksum()`, so
    `Crc32(bytes).checksum()`.
  - `math/constants`: `PI`, `TAU` and `E` are module constants.
  - `math/aggregate`: aggregates are grouped by what they are about.
    - `Extremes(xs)`: `minimum()`, `maximum()`.
    - `Numbers(xs)`: `sum()`, `accurate_sum()`, `product()`, `hypotenuse()`.
    - `Vectors(left:, right:)`: `dot()`, `distance()`.

    The module has inline tests now.
  - `numbers/bigrational`: `a.plus(b)`, `a.minus(b)`, `a.times(b)` and
    `a.divided(b)` replace the four operation objects.
  - `numbers/float`: `ShortestFloat(x).decimal()`. Its helpers became
    hidden; `BinaryPowerRatio`, a function dressed as an object, is now an
    action of the rounding interval.
  - `encoding/binary`: `Binary(bytes:, order:)` reads `.int(signedness)` or
    `.float(width)`. `IntegerBytes` and `FloatBytes` still write.

    | before | now |
    |---|---|
    | `Crc32(b).value()` | `Crc32(b).checksum()` |
    | `Pi().value()`, `Tau().value()`, `Euler().value()` | `PI`, `TAU`, `E` |
    | `Minimum(xs).value()`, `Maximum(xs).value()` | `Extremes(xs).minimum()`, `.maximum()` |
    | `Sum`, `AccurateSum`, `Product`, `Hypotenuse` `(xs).value()` | `Numbers(xs).sum()`, `.accurate_sum()`, `.product()`, `.hypotenuse()` |
    | `SumOfProducts(a, b).value()`, `Distance(a, b).value()` | `Vectors(left: a, right: b).dot()`, `.distance()` |
    | `BigRationalSum(left: a, right: b).value()`, … | `a.plus(b)`, `a.minus(b)`, `a.times(b)`, `a.divided(b)` |
    | `ShortestFloat(x).value()` | `ShortestFloat(x).decimal()` |
    | `IntegerFromBytes(b, s, o).value()` | `Binary(bytes: b, order: o).int(s)` |
    | `FloatFromBytes(b, w, o).value()` | `Binary(bytes: b, order: o).float(w)` |
  - `collections`: functions dressed as objects fold into the objects whose
    data they read.
    - `Deque` reads and changes its own ends: `first()`, `last()`,
      `prefix(x)`, `suffix(x)`, `tail()` and `body()`. The end views
      `DequeFront` and `DequeBack`, which copied the whole deque, are gone.
    - `SetMembership` and `SetSize` became each set's own `membership` and
      `size`.
    - The binary searches became a hidden action of `LowerBound` and
      `UpperBound`, so no object is allocated per step. The answer is
      `index()`, also for `PositionOf`.
    - `Reduced` answers `total()`.
    - In combinatorics there is one hidden `…Positions` per family:
      `valid()`, `pivot()`, and for permutations `candidate()` and
      `available()`. These replace eight helper objects.
    - The cursor searches of the views are hidden.
    - `combinatorics` and `deque` have inline tests now.

    | before | now |
    |---|---|
    | `deque.front().value()`, `deque.back().value()` | `deque.first()`, `deque.last()` |
    | `deque.front().addition(x)`, `deque.back().addition(x)` | `deque.prefix(x)`, `deque.suffix(x)` |
    | `deque.front().remainder()`, `deque.back().remainder()` | `deque.tail()`, `deque.body()` |
    | `LowerBound(xs, x).value()`, `UpperBound`, `PositionOf` | `.index()` |
    | `Reduced(…).value()` | `Reduced(…).total()` |
  - `async`: the awaited answer is `outcome()`, and a race answers
    `winner()`. These five actions are runtime intrinsics, so their keys are
    renamed in the compiler, IR, Sparrow, the IR runtime and the JVM runtime
    (`okkama.timeout.Within.outcome`, …, `okkama.collect.Raced.winner`).
    Programs compiled before must be compiled again.

    | before | now |
    |---|---|
    | `await Within(f, limit, clock).result()`, `Before`, `FutureScope`, `FirstSuccessful` | `.outcome()` |
    | `await Raced(futures).result()` | `await Raced(futures).winner()` |
  - `time`: readers answer with what they read, and each formatter reads its
    own text back.
    - `IsoText(t).date()` and `.local_date_time()`.
    - `Rfc3339(t).instant()`; its `.string()` keeps the offset that was
      read.
    - `FormattedDate(text:, pattern:).date()` and
      `FormattedLocalDateTime(text:, pattern:).local_date_time()`.
    - `Zoned(local:, zone:, fold:).instant()`.
    - `date.shifted(days)` and `DaysBetween(left:, right:).count()`.
    - `duration.times(factor)`.
    - `GregorianDay` converts a date to its day number and back. It counts
      from 0001-01-01, not from 1970. `date`, `iso`, `format`, `rfc3339` and
      `duration` have inline tests now.

    | before | now |
    |---|---|
    | `DateFromIso(t).value()`, `LocalDateTimeFromIso(t).value()` | `IsoText(t).date()`, `.local_date_time()` |
    | `InstantFromRfc3339(t).value()` | `Rfc3339(t).instant()` |
    | `DateFromFormat(t, p).value()`, `LocalDateTimeFromFormat` | `FormattedDate(text: t, pattern: p).date()`, `FormattedLocalDateTime(…).local_date_time()` |
    | `InstantFromLocal(dt, zone, fold).value()` | `Zoned(local: dt, zone: zone, fold: fold).instant()` |
    | `ShiftedDate(d, n).value()` | `d.shifted(n)` |
    | `DaysBetween(a, b).value()` | `DaysBetween(left: a, right: b).count()` |
    | `DateOrdinal(d).value()`, `OrdinalDate(n).value()` | `GregorianDay(d).number()`, `GregorianDay(n).date()` |
    | `ScaledDuration(d, f).value()` | `d.times(f)` |
  - `random`: the samplers that several distributions share are hidden and
    answer `sample()`. `SecureInteger` is now a hidden action of
    `SecureRandom`. `random/distribution` has inline tests now: seeded
    shapes, weights and distinct samples.
  - `regex/replace`: the substitution accumulator is hidden and answers
    `substitution()`.
  - The machinery behind the public objects is hidden (the owner,
    2026-11-11: «да»): 53 cursors, tree nodes and building steps that no
    caller names. Among them are every `…Cursor` of collections, regex and
    pem, `CursorStep`/`CursorSteps`, the heap's `HeapTreeNode`,
    `EmptyHeapTree`, `HeapChildren` and `HeapBuilding`, frequencies'
    `FrequencyTally`/`Building`/`Revision`, and the replacement tokens of
    regex. The objects people use return them as roles (`Cursor<T>`,
    `Iterating<T>`), so no call changes.
  - Stored parts are read through caps (the owner, 2026-11-11: «date
    calendar делаем. Идеально»). A cap holds ready scalars only; anything
    that needs work stays an action. 308 reads in std, conformance and the
    examples were rewritten, and the accessors are gone:

    | before | now |
    |---|---|
    | `date.year()`, `.month()`, `.day()` | `date::Calendar::year`, `::month`, `::day` |
    | `time.hour()`, `.minute()`, `.second()`, `.nanosecond()` | `time::Clock::hour`, … |
    | `duration.seconds()` | `duration::Span::seconds` |
    | `range.start()`, `.end()`, `.length()` | `range::Bounds::start`, `::end`, `::length` |
    | `regex.expression()`, `.flags()` | `regex::Source::expression`, `::flags` |
    | `capture.index()`, `.name()` | `capture::Group::index`, `::name` |

    The compiler's runtime helpers for `Within` and `Before` read
    `Duration::Span::seconds`; a helper entry `Cap::field` now names a cap
    field.
  - Objects that build a representation take their input in the constructor
    and build it on the first question, kept with `once let` (#491):
    `Sorted`, `SortedBy`, `Heap`, `Deque`, `OrderedSet`, `Frequencies`,
    `KeyedFrequencies`. Their API is unchanged. As views they now compare by
    their input: `Sorted([2, 1]) == Sorted([1, 2])` is `false`, where it was
    `true`. Nothing in std, the tests or conformance relied on it.
    `BigRational` still reduces in its constructor, with the runtime's
    integer natives over the digits, so `2/4 == 1/2` holds. `BigInt` shows
    its digits through the cap `Digits`.
    - Measured: 100 000 binary searches over a `Sorted` of 100 000 values
      take 0.15 s on Tomato and 0.36 s on the JVM before and after, and 1.68 s
      → 1.84 s on the IR engine (one more call per `item()`).
  - More constructors only bind (the owner: «максимальное количество
    конструкторов очистить от различных вычислений»).
    `FormattedDate(text:, pattern:)` and `FormattedLocalDateTime` keep the
    text and read it in `date()` and `local_date_time()`. `GregorianDay(date)`
    counts in `number()`. `RegexMatchObservation`, and with it every search,
    prepares its query on the first question. Each answer is kept with
    `once let`. Still computed when made: `confirm` checks, own runtime state
    (`Regex`, buffers, PRNG), and the canonical forms equality depends on.
  - Constructors no longer call other objects (the owner's rule, see
    `docs/std-principles.md` §2). `Rfc3339(text)` keeps the text and reads
    it in `instant()` and `string()`. `Joined` walks its values in
    `string()`. `ShortestFloat` takes the float's bits in its actions.
    `Permutations` and `SetWith`/`SetWithout` ask their origin when walked.
    `LinkedList` is hidden; `prefix()` gives each node its size.
  - Constructors of several values are called with named arguments
    everywhere (the owner, 2026-11-11: «да»; `docs/std-principles.md` §2):
    341 calls in std, conformance and the Book, and 46 in the okkama-docs
    examples, such as `FirstRegexMatch(origin: text, regex: pattern)`,
    `RegexRange(start: 1, end: 4)`, `Joined(separator: ", ", values: xs)`,
    `Duration(value: 5.rat(), unit: DurationUnit.second)` and
    `Pair(first: a, second: b)`. A call is renamed only when exactly one
    constructor takes that many arguments, so the constructor chosen is
    the one chosen before. Positional calls still compile; std no longer
    uses them for these objects.
  - Every public object of the wave's modules has an inline test now
    (`regex/match` through `regex/search`, which alone can make a match),
    and the async selectors no case used (`FirstSuccessful`,
    `FutureCompletions`, `FutureScope`) have L08 cases.
  - Characterization tests cover the changed modules that had none:
    `collections/ordering`, `views` and `combining`, `encoding/binary`,
    `random/source` (the PCG32 sequence, checked against an independent
    implementation), `regex/replace` and `time/zone`. `Reduced.total()`
    folds with `reduce` instead of walking `Accumulated`.
  - Book §26.5 describes each wave-1 area in its "current std" part
    (strings/parse, encoding, collections, math and numbers, time, async,
    random, regex, io/text/unicode). The legacy-stdlib passages of those
    areas are gone, and so are those of the finished exemplars (json,
    fs/file, the http client side): 1 375 lines that described APIs no
    longer in the tree. §17.6 shows a plain call after a constructor
    instead of the removed `#projected` (#367).
- **std review, wave 2: formats and system (#352).** The card is
  `okkama-docs/std-review/cards/wave-2-formats.md`, and the owner's decision
  is at its end. This entry grows as each area is done.
  - `fs`:
    - Records show their data through caps (the owner: a cap holds ready
      fields, not work):
      - `FileStat::Shape` holds `kind` and `size`;
      - `FileIdentity::Identity` holds `device`;
      - `Permissions::Access` holds `readable`, `writable` and `executable`;
      - `FileEvent::Change` holds `kind`;
      - `Path::Grammar` holds `style`.

      `mode()`, `times()`, `identity()` and `path()` stay actions, because
      they answer objects.
    - Helpers answer with their nouns: `FileStatFromMap(...).stat()` and
      `NativePathStyle().style()`. `EpochInstant`, `PermissionBits`,
      `FileKindFromCode`, `PathStyleCode`, the directory and glob cursors
      and `ExhaustedDescendantCursor` are hidden, and the unused
      `TemporaryFilePath` is gone.
    - Constructors bind:
      - `FileEvent` keeps its previous path as a `Maybe<Path>`;
      - `Path` keeps the host grammar it reads (`==` depends on it).

      Resource handles (`File`, `FileWatch`, `TemporaryFile`,
      `TemporaryDirectory`, `FileRoot`) still open in their constructor.
      That is a question for the owner.
    - Constructors of several values are called with named arguments: 49
      calls in std and the examples.
    - Inline tests for every fs module that had none: `path`, `entry`,
      `directory`, `glob`, `link`, `temp` and `watch`. That includes an
      async watch test, run in a container. `error` and `lock` are tested
      through `entry` and `file`.
  - `os`:
    - Caps for records:
      - `Exit::Status` holds `kind`; `code()` still refuses an exit
        without one, so it stays an action.
      - `CompletedCommand::Captured` and `CompletedPipeline::Captured`
        hold `output` and `errors`.
    - `env.home()` replaces `HomeDirectory(environment: env).value()`, as
      the card proposed.
    - `GroupUsers` and the group and search-path cursors are hidden.
    - `Platform()` and `Host()` read the system when asked, not when made.
      `SearchPath` reads PATH in its actions.
    - Inline tests for all nine modules. They run commands, pipelines,
      signals and account lookups, in a container. There are examples for
      `os/command`, `os/process` and `os/environment`.
    - The Book drops the legacy `os`, `env/var`, `env/cwd` and `proc/cmd`
      passages and describes the current `os` in §26.5.
  - `toml`:
    - `ParsedToml(text).root()` replaces `.value()`, as `json` does.
      `TomlNode` is hidden.
    - Caps show what was written:
      - `TomlLocalDate::Calendar` holds `year`, `month` and `day`;
      - `TomlLocalTime::Clock` holds `hour` through `nanosecond`;
      - `TomlOffset::Offset` holds `minutes` and `known`.
    - `TomlArray` and `TomlTable` still take their snapshot when made.
      `==` depends on it, and `once let` cannot keep a role-typed value,
      which might be a resource.
    - Named arguments in 35 calls. There is an example, `examples/toml/`.
  - `plist`:
    - `ParsedPlist(bytes).root()` replaces `.value()`.
    - Each scalar answers with its type's noun, as json's readers do:
      `bool()`, `integer()`, `float()`, `string()`, `bytes()`, `instant()`
      and `number()` (a UID).
    - Sixteen parser and writer internals are hidden. `PlistXmlSource`,
      `PlistXmlToken` and `PlistXmlText` stay public, because
      `http/xmlrpc` reads XML with them.
    - Named arguments in 50 calls.
  - `xml` and `html`:
    - `XmlText`, `XmlComment`, `HtmlText`, `HtmlComment` and
      `HtmlDeclaration` answer `text()`. So do the roles
      `ContainingHtmlText`, `ContainingHtmlComment` and `DeclaringHtml`.
    - Constructors still refuse bad names and characters. They no longer
      write: `XmlText`, `XmlAttribute`, `XmlElement` and `XmlDocument`
      escape and serialize on the first `xml()`, and keep the text with
      `once let`. A tree deeper than 64 or larger than 32 Mi scalars is
      now refused by `xml()`/`depth()`, not when the element is made.
    - `XmlChildren`, `XmlAttributes`, `XmlElementContent` and
      `HtmlEventCursor` are hidden.
    - New inline tests for `xml/name`, `xml/write`, `xml/node` and
      `html/events`.
    - Named arguments in 20 calls.
  - `csv`:
    - `CsvString` binds its rows and limits. It takes and checks the
      snapshot in `string()` and keeps the text with `once let`, so a limit
      is now refused by `string()`, not when the object is made.
    - `CsvPrefix`, `CsvSnapshot`, `CsvPrintPrefix`, `CsvPrintRecord` and
      `CsvMode` are hidden.
    - `csv/stream` has inline tests.
    - Named arguments in 47 calls. There is an example, `examples/csv/`.
  - `archive` and `compression`:
    - 31 TAR parser and writer internals are hidden, among them the entry
      sequence and cursor. `TarArchive`, `TarWriting`, `ParsedTar` and
      `TarReading` stay public.
    - `CompressionReading` and the two flows are hidden.
    - `ArchiveLimits::Limits` holds `entries`, `entry_size`, `total_size`
      and `path_length`.
    - `ArchiveModificationFromEpoch(seconds).local_date_time()` replaces
      `.value()`. The constructor keeps the seconds, so a value that cannot
      be represented is refused when it is converted.
    - Named arguments in 103 calls in std, and 26 in the okkama-docs
      examples. There is an example, `examples/archive/`.
  - `statistics` (B2, approved). One object per kind of data, with its
    answers as actions:

    | before | now |
    |---|---|
    | `Mean(values: xs).value()`, `Median`, `MedianLow`, `MedianHigh`, `GeometricMean`, `HarmonicMean` | `Sample(values: xs).mean()`, `.median()`, `.median_low()`, `.median_high()`, `.geometric_mean()`, `.harmonic_mean()` |
    | `SampleVariance(…).value()`, `SampleDeviation` | `Sample(…).variance()`, `.deviation()` |
    | `Quantiles(values:, count:, method:).values()` | `Sample(…).quantiles(count)`, `.quantiles(count:, method:)` |
    | `PopulationVariance(…).value()`, `PopulationDeviation` | `Population(values:).variance()`, `.deviation()` |
    | `Covariance(left:, right:).value()`, `Correlation`, `FittedLine(left:, right:)` | `Pairs(left:, right:).covariance()`, `.correlation()`, `.line()` |
    | `Mode(values:).value()` | `Modes(values:).first()` |
    | `fit.slope()`, `fit.intercept()` | `fit::Line::slope`, `fit::Line::intercept` |

    - `FloatSample` is now `Sample`.
    - `FittedLine(slope:, intercept:)` is the line itself.
    - Constructors bind. `Sample` takes its values on first use and keeps
      them with `once let`, and so does `Modes` with its counts.
      `ModesCursor` is hidden.
    - The module has inline tests now. There is an example,
      `examples/statistics/`.
  - `diff` (B2, approved). One object for one comparison:

    | before | now |
    |---|---|
    | `DiffScript(left, right).edits()` | `Diff(left:, right:).edits()` |
    | `UnifiedDiff(left, right, context).string()` | `Diff(left:, right:).unified(context)` |
    | `ContextDiff(left, right).string()` | `Diff(…).contextual()` |
    | `MatchingRatio(left, right).value()` | `Diff(…).ratio()` |
    | `edit.kind()`, `text()`, `left()`, `right()` | `edit::Line::kind`, `::text`, `::left`, `::right` |

    - `Diff` compares on the first question and keeps the script with
      `once let`.
    - Hunks, ranges, spans, matching blocks, printers and the search are
      hidden.
    - New inline tests check the output against Python's difflib. There is
      an example, `examples/diff/`.
  - `uuid` (B1, revised by the owner). The object is the UUID:

    | before | now |
    |---|---|
    | `Uuid(origin: text)` | `UuidText(origin: text)` |
    | `UuidFromBytes(origin: b).value()` | `UuidBytes(origin: b)` |
    | `Uuid3(namespace:, name:).value()`, `Uuid5` | `Uuid3(namespace:, name:)`, `Uuid5` |
    | `Uuid8(high:, middle:, low:).value()` | `Uuid8(high:, middle:, low:)` |

    - `role Uuid` holds `string()`, `bytes()`, `version()`, `variant()` and
      `order()`. All five makers implement it, and `Uuid4s(…).sample()`
      answers a `Uuid`.
    - `Uuid3` and `Uuid5` hash on the first question, with `once let`.
    - UUIDs made differently are different types:
      - `UuidText(…) == UuidBytes(…)` does not compile;
      - as `Uuid` values they compare false (the owner: role values compare,
        and different implementations are not equal).

      To ask whether two are the same UUID, compare `bytes()`, `string()`
      or `order()`.
    - Inline tests, with the RFC 4122 v3/v5 vectors. There is an example,
      `examples/uuid/`.
  - `calendar`:
    - `Year(2028).leap()` replaces `LeapYear(2028).value()`.
    - `YearMonth::Calendar` holds `year` and `month`, and
      `IsoWeek::Calendar` holds `year` and `week`, like wave 1's
      `date::Calendar`.
    - `IsoWeek` checks its week with its own arithmetic. It matches Python's
      `isocalendar` on the edge years, and keeps the day number of its
      Monday.
    - `CalendarWeek` and `CalendarMonth` bind. A grid that would leave
      years 1..9999 is refused when it is walked or measured.
    - Cursors, the layout and `WeekdayIndex` are hidden.
    - The module has inline tests now. There is an example,
      `examples/calendar/`.
  - `message` and `parallel`:
    - `MessageHeaderName` folds its case-insensitive key on the first
      comparison (`once let`), not when made.
    - The header folding, unfolding, snapshot and output helpers are hidden.
      `MessageHeader` keeps `value()`, as a name/value pair.
    - `ParallelMapped(origins:, action:)` reads the processor count when a
      run starts, not when made. Its run and progress objects are hidden.
    - `parallel/map` has inline tests now; they need no worker process.
  - `url` (variant B, the owner: «вариант B, мне нравится»). One parser
    and one value:

    | before | now |
    |---|---|
    | `ParsedUrl(t).value()` (a `Url`), `ParsedUrlReference(t).value()` | `ParsedUrl(t).parts()`, one `UrlParts` for both; `parts.absolute()` tells a URL from a reference |
    | `url.parts().scheme()`, `.authority().host()`, `.query()` | `parts::Parts::scheme`, `::host`, `::port`, `::path`, `::query`, `::fragment`, `::userinfo` |
    | `base.url(reference)`, `UrlResolution(...).value()` | `base.resolved(reference)` |
    | `UrlDotSegments(path).value()` | `parts.normalized()` |
    | `authority.host().kind()`, `.name()`, `.address()` | `parts.host_kind()`, `.host_name()`, `.host_address()` |
    | `ParsedQueryParameters(UrlQuery(t)).value()` | `ParsedQuery(t).parameters()` |
    | `Url(UrlParts(scheme, authority, …))` | `UrlParts(scheme:, userinfo:, host:, port:, path:, query:, fragment:)` |

    - The cap holds ready, canonical scalars:
      - optional parts are `Maybe`, so `?` alone is `Maybe.some("")`;
      - scheme and host are lowercase, and escapes are normalized;
      - an empty port delimiter is dropped, as RFC 3986 allows.
    - `Url`, `UrlReference` and `ParsedUrlReference` are gone. The authority,
      host, query, fragment, port and userinfo objects, the resolution and
      the dot-segment helper are hidden. `UrlComponentText` stays public: it
      canonicalizes one component, which origin-form `//a/b` needs.
    - http follows. Request targets answer `url()` and `authority()` as
      `UrlParts`, and `query()` as `Maybe<string>`. An authority (`Host`,
      `:authority`, CONNECT, `no_proxy`) is parsed as `ParsedUrl("//" +
      text)`.
    - The url, http and web inline tests pass in a container (73 modules on
      IR and Sparrow). The two url conformance cases use the new names.
      There is an example, `examples/url/`.
  - `cli` (its own card, `cards/cli.md`, approved by the owner). One module,
    `cli/command`, replaces `cli/spec`, `cli/parse` and `cli/help`, so that
    a command can read its own arguments.

    | before | now |
    |---|---|
    | `CliCommand("greet", "…", CommandSyntax([Option(key, ["--name", "-n"], OptionValue("NAME", false), "…")], [Flag(key, ["--help", "-h"], "true", "…")], []), [])` | `CliCommand(name: "greet", summary: "…", options: [Option(name: "name", short: "n", value: "NAME", help: "…")], flags: [Flag(name: "help", short: "h", help: "…")])` |
    | `ParsedCommand(command, Utf8Arguments(ProcessArguments())).value()` | `command.invocation(ProcessArguments().strings())` |
    | `ScalarSetting(invocation.settings(), key).value()` | `call.text("name") else "world"`, `call.int("count")`, `call.texts("tag")` |
    | `invocation.settings().membership(help)` | `call.flag("help")` |
    | `invocation.path()` and comparing names | `call.command() == add` (the declared object) |
    | `Usage(command, "greet", 80).string()`, `ShellCompletion(…)` | `command.usage(program: "greet")`, `command.completion(program:, shell:)` |
    | `OperandCardinality` | `OperandCount` |

    - Absent values are `Maybe` (the owner's answer 1).
    - Typed readers delegate to `strings/parse`. A malformed value is a
      `CliFailure` naming the option (answer 2, «по аналогии с json»).
    - The selected subcommand is the declared object, and there are no
      callbacks (answer 3).
    - A `SettingKey` is optional, given as `key:` and defaulting to
      `SettingKey([name])`.
    - Reading an undeclared name throws `UndeclaredCliName`.
    - `Option`, `Flag`, `Operand` and `CliCommand` show their declaration
      through the cap `Spec`. 17 parser, validation and completion helpers
      are hidden, and so is `Utf8Arguments`.
    - Inline tests cover reading, typed values, subcommands, errors,
      declaration checks, usage and completion. There is an example,
      `examples/cli/`.

- **std review, wave 3: security and network, the part without a decision
  (#352).** The card is `okkama-docs/std-review/cards/wave-3-network.md`.
  Its public shapes (B1–B4) wait for the owner.
  - **Hidden machinery.** 33 objects that no caller names are hidden:
    - net: tickets, wire encoders, unpublished handles, racing internals,
      cursors, DNS snapshots;
    - digest: padding and compression;
    - crypto: name and identifier helpers.
  - **Answers with nouns:**
    - `ParsedCertificate(der).certificate()`;
    - `VerifiedCertificateChain(…).leaf()`;
    - `CertificateFailureCode(…).failure()`;
    - `ReadDigest(…).digest()`;
    - `NetworkError(…).error()`, `StreamFailure(…).error()` and
      `UnixError(…).error()`;
    - and the hidden helpers.
  - **Caps for ready fields:**
    - `IpEndpoint::Parts` holds `port` and `zone`;
    - `HostEndpoint::Parts` holds `port`;
    - `IpNetwork::Mask` holds `prefix`;
    - `Datagram::Received` holds `truncated`;
    - `TlsDetails::Session` holds `version`, `cipher` and `protocol`.
  - **Named arguments** in 371 constructor calls.
  - **Examples:** `examples/digest/hash.ok`, `examples/crypto/secrets.ok`,
    `examples/net/addresses.ok` and `examples/net/echo.ok`.
  - The Book drops the legacy `crypto/*`, `socket/*` and `net/address`
    passages (371 lines) and describes digest, crypto and net in §26.5.
- **std review, wave 4: platform, the part without a decision (#352).** The
  areas are config, db, i18n, locale, template, terminal, testing and
  logging. The card is `okkama-docs/std-review/cards/wave-4-platform.md`.
  Its public questions wait for the owner.
  - **Hidden machinery.** 183 objects that no caller names are hidden,
    among them `LogArchive`, `TerminalFallback`, `RecordedTestResult` and
    `RecordedTestCause`.
  - **Answers with nouns** (82), for example:
    - db values answer `bool()`, `integer()`, `float()`, `decimal()`,
      `string()` and `bytes()`, and readers answer `cell()`;
    - `ParsedIni(…).document()`, `ParsedPo(…).document()` and
      `ScalarSetting(…).text()`;
    - `LookedUpLocale(…).locale()`, `PluralCategoryOf(…).category()` and
      `DisplayWidth(…).columns()`;
    - `SqliteBackup(…).report()`, and `TemplateLibrary.template(name)` and
      `HtmlTemplateLibrary.template(name)` for a lookup by name.

    Name/value pairs (`IniEntry`, `GettextHeader`) keep `value()`.
  - **Caps for ready scalar fields**, while actions that answer objects stay
    actions:
    - db: `TransactionOptions::Mode`, `SqliteOptions::Settings`,
      `DbLimits::Limits`, `Column::Parts`, `PoolOptions::Size`,
      `PoolSnapshot::Counts`, `PostgresOptions::Settings` and
      `PostgresCredentials::Credentials`;
    - logging: `LogRecord::Entry` (`level`, `message`),
      `LogQueueOptions::Limits`, `SyslogOptions::Settings` and
      `FileLogOptions::Writes`;
    - config: `SettingSource::Source` and `EnvironmentBinding::Binding`;
    - terminal: `TerminalSize::Size`, `TerminalCapabilities::Support` and
      `RgbColor::Channels`;
    - i18n and locale: `MessageKey::Key`, `PluralForm::Form`,
      `PoEntry::Entry`, `PoComment::Comment`, `NumberPrecision::Digits`,
      `NumberFormat::Style`, `CurrencyFormat::Settings`,
      `CollationOptions::Settings` and `DateTimeStyle::Styles`;
    - testing: `TestResult::Outcome`, `TestCounts::Counts`,
      `TestFailure::Failure`, `TestPosition::Position` and
      `TestOutput::Captured`.
  - **Constructors bind.** `SyslogMessage` encodes in `bytes()`.
    `FilteredLocales` selects on first use. `LocalizedDate`, `LocalizedTime`
    and `LocalizedLocalDateTime` render in `string()`. Each keeps its result
    with `once let`. `PreferredLocales` and `SystemLanguagePreferences` still
    read the system when made, as `Environment()` does, because `once let`
    refuses an effect.
  - **Named arguments** in about 600 constructor calls.
  - **Tests** for every module that had none:
    - logging: name, record, write, named, enrichment, filter, line,
      stream, queue (async), file, rotation and syslog;
    - db: param, row, read, error, transaction, backup, blob and script, and
      SQLite queries, prepared statements, transactions, blobs, scripts and an
      online backup;
    - config: key, value and environment;
    - terminal: capability, style and screen;
    - `testing/runner`.

    `db/acquisition`, `prepared` and `query` are tested through
    `db/sqlite`, because an inline test there would import sqlite and make a
    cycle. Terminal sessions, modes and prompts need a real terminal, and the
    CLI's PTY tests cover them.
  - **Examples:** `examples/logging/app.ok`, `config/layers.ok`,
    `template/pages.ok`, `terminal/colors.ok`, `db/notes.ok`,
    `locale/formats.ok` and `i18n/messages.ok`. They agree on IR, Sparrow and
    the JVM.
  - The Book drops the legacy log, sql, db, template and test passages (480
    lines) and describes the wave-4 areas in §26.5.
- **std review, wave 6: mail, the part without a decision (#352).** The card
  is `okkama-docs/std-review/cards/wave-6-mail.md`.
  - **Hidden machinery: 102 objects.** These are the IMAP, POP3 and SMTP
    wire readers, UTF-7 coders, date parsers and mbox and Maildir
    internals. The operations stay public although nothing calls them yet:
    `CopiedMail`, `MovedMail`, `ExpungedMail`, `AppendedMail`, the mailbox
    creation, deletion, renaming and subscription, `ChangedMailFlags`,
    `MailboxEvents`, `PreviewedPopMail`, and the search keys `UnseenMail`,
    `SinceMail`, `AndMail`, `OrMail` and `NotMail`.
  - **Answers with nouns (27):** `ParsedMailDate(…).date_time()`,
    `ImapUid.number()`, `PopNumber.number()`, `CreatedImapMailbox(…).mailbox()`,
    `ChangedMaildirFlags(…).mail()` and the readers' `read()`.
    `ImapFetchAttribute`, a name/value pair, keeps `value()`.
  - **Caps:**
    - the mail limits (`::Limits`);
    - `PopReply::Reply` (`successful`, `text`, `body`, `lines`,
      `multiline`);
    - `PopMailboxState::Mailbox` (`count`);
    - `StoredMail::Mail` (`identifier`).
  - **Named arguments** in 241 calls.
  - **Example:** `examples/mail/compose.ok` agrees on IR, Sparrow and the JVM.
  - std has no SMTP client, only its wire pieces (#499, postponed).
- **std review, the owner's decisions for waves 5 and 6 (#352, 2026-11-12:
  «везде да»).**
  - **Request targets read the same over every protocol (#497).** An HTTP/2
    request reaches the handler in origin form, with its authority in
    `Host`. `AbsoluteTarget.path()` and `query()` answer the URL's path and
    query instead of throwing. The HTTP/1.1 server accepts absolute-form
    requests, as RFC 9112 §3.2.2 asks. Before, `target.path()` worked over
    HTTP/1.1 and answered 500 over HTTP/2.
  - **`HttpServer(listener:, handling:)`**: `policy:` and `clock:` have
    defaults, and `url:` turns on WebSocket upgrades. An upgrade without
    `url:` gets a 500 that says so. The `origin:`/`destination:` constructors
    are gone.
  - **`await server.drain(limit:)`** replaces `ServerDrain(server:, limit:,
    clock:).drain()`, which stays.
  - **`Response(status:, content: TextBody(…))`** sets the body and its
    Content-Type.
  - **`WebSocketConnecting(url:)`** has `HttpClient`'s defaults: system DNS
    and trust, no subprotocols and no extra headers.
  - **`request.query("limit") else "10"`**: `WebRequest.query(name)` answers a
    `Maybe`, `query(name, fallback)` is gone, and `method()` answers the
    `Method` enum.
  - **`MailMessage(from:, to:, subject:, text:)`** adds the Date, a fresh
    Message-ID, MIME-Version and the Content-Type, and encodes a non-ASCII
    subject. Tests can fix the date and identifier with `clock:` and
    `random:`.
  - **`Maildir(path).created()`** makes the directory with `new/`, `cur/` and
    `tmp/`.
  - **Mailbox operations are actions:** `await box.copied(uids, to:)`,
    `moved` and `expunged`, and `session.created(name)`, `renamed(name, to:)`,
    `deleted(name)` and `appended(mailbox, message:, flags:)`. The
    operation objects move from `mail/imap_changes` into `mail/imap_session`,
    beside the mailbox they act on.
- **std review, the owner's decisions for waves 3 and 4 (#352, 2026-11-12:
  «да» to every recommendation).**
  - **TCP and UDP without matryoshkas.**
    - `TcpListening(port: 0).listener()` listens on loopback unless
      `address:` is given. `backlog:`, `address_reuse:`, `dual_stack:`,
      `keep_alive:` and `no_delay:` are named arguments, and
      `listener::Local::port` is the port it got.
    - `TcpConnecting(address:, port:, no_delay:)` connects to one address.
      `TcpConnecting(host: "example.com", port: 443)` resolves the name (the
      system's DNS unless `resolver:` is given) and races the addresses as
      RFC 8305 asks.
    - `UdpBinding(port:, broadcast:).socket()`.
    - The answer is `listener()`, and its type is `TcpListener`.
      `acceptance()` and `TcpAcceptance` are gone, and `UnixListener`
      follows for local sockets.
    - The endpoint-and-options constructors stay.

    | before | after |
    |---|---|
    | `await TcpListening(IpEndpoint(IpAddress("127.0.0.1"), 0)).acceptance()` | `await TcpListening(port: 0).listener()` |
    | `TcpConnecting(IpEndpoint(IpAddress(a), p), TcpOptions(false, true))` | `TcpConnecting(address: IpAddress(a), port: p, no_delay: true)` |
  - **`stored.matches(supplied)`** compares a `SecretBytes` in constant time.
    `ConstantTimeEqual(left:, right:)` answers `matches()`.
  - **`certificate.extensions()`** answers one `CertificateExtensions` with
    `items()`, `extension(id)`, `critical()`, `constraints()`,
    `key_usages()` and `purposes()`. Before, these were six `extensions_*`
    actions of the certificate.
  - **Key generation stays in constructors** (`RsaPrivateKey(bits:,
    entropy:)`): a key is the object's own state, like an open file.
  - **Settings by name:** `settings.int("server.port") else 8080`, `text`,
    `float`, `bool`, `texts(name)` and `source(name)`, on `Settings` and
    `LayeredSettings`. A malformed value throws `MalformedSetting` naming the
    key.
  - **SQL from the connection:** `await db.execution(sql, [Param(…)])` and
    `db.query(sql, values).one()`, `maybe()` and `all(limit)`. Connections and
    transactions answer them through the role `DbQuery`.
  - **`NamedLogging(name: "shop", destination: logs)`** uses the system's clock
    and adds no fields unless told.
  - **`GettextCatalog` does `Translating`** itself, and `GettextTranslation` is
    hidden.
  - **`RowReader` is hidden**, because `Row` reads the same way.
  - **`TemporaryDirectory` is a `DirectoryLocating`**, so
    `TemporaryFile(directory: scratch, …)` takes it directly.
- **std review, wave 5: web, the part without a decision (#352).** The areas
  are mime, http and web. The card is
  `okkama-docs/std-review/cards/wave-5-web.md`.
  - **Hidden machinery.** 369 objects are hidden: HTTP/1 and HTTP/2 wire
    pieces, HPACK internals, cache selections, cookie-store rows, routing
    tables and MIME scanners. Objects that do a public role or open a
    feature stay public even without callers. Examples are `BytesBody`,
    `AsteriskTarget`, `EnvironmentProxy`, `ParsedUrlEncodedForm`,
    `DigestAuthorization`, `SystemMediaTypes`, `ParsedEncodedWord`, the
    XML-RPC values, `XmlRpcClient` and `XmlRpcHandling`.
  - **Answers with nouns** (115), for example `ParsedHttpDate(…).instant()`,
    `ParsedRequestTarget(…).target()`, `ParsedSetCookie(…).cookie()`,
    `EntityTag.opaque()`, `Quality.weight()`, `RequestJson.root()`,
    `SavedCookieJar(…).file()` and `LoadedCookieJar(…).jar()`. Name/value
    pairs (`Header`, `Cookie`, `MimeParameter`, `HpackField`) and the XML-RPC
    result's `value()` keep `value()`.
  - **Caps for ready scalar fields** in 36 records: limits, credentials and
    challenges, cookie attributes and origins, `Http1RequestHead::Head`
    (`method`, `version`), HTTP/2 settings, media types and ranges, route
    segments, server events, the static policy, `WebSocketClose::Close`,
    XML-RPC faults, content disposition, multipart bodies and problems.
  - **Named arguments** in 1028 constructor calls.
  - **Tests.** The server had no test at all, and neither did HTTP/2,
    WebSocket, caching or proxies. Now these run over loopback, in a
    container, on IR and Sparrow:
    - the server over HTTP/1.1 (GET, POST with a body, 404, drain);
    - the server over HTTP/2 by prior knowledge, with two requests
      multiplexed on one connection;
    - a web application with a scope, a path parameter, a body and the
      fallback;
    - a WebSocket echo of text and binary messages, with a clean close;
    - a cache that serves a fresh response without reaching the origin;
    - a forward proxy that receives the absolute target, `Host` and
      `Proxy-Authorization`;
    - retries of a stale connection;
    - HPACK tables, HTTP/2 frames, WebSocket message assembly, trailers,
      server policy, protocol agreement, WebSocket origins and proxy
      requests.

    Modules without an inline test went from 40 to 23. The rest are HTTP/2
    and WebSocket internals that these end-to-end tests exercise.
  - **Examples:** `examples/web/notes.ok` (a JSON service) and
    `examples/http/websocket/echo.ok`. They agree on IR, Sparrow and the JVM.
  - The Book's legacy stdlib section is gone, and §26.5 describes the
    server, web routes, WebSocket, caching, proxies and mime.

### Fixed

- **An array of arrays could not be passed as a role of roles (#488).**
  `CartesianProduct(origins: [["a", "b"], ["x", "y"]])` failed on every engine
  with "IR lowering of builtin role adapters … is not implemented yet". The
  checker accepts `@@T` as `Sequencing<Sequencing<T>>`, but lowering wrapped
  only objects and variants at a role element. An inner array now gets the
  same builtin array adapter as a top-level one, at any depth. Case
  `L05.boundary.nested-array-as-role-of-roles`; `collections/combinatorics`
  tests products of literals.
- **An overloaded constructor or action lost the expected type of an array
  or map literal (#501).** `Pair([A(), B()])` beside `Pair(name is string)`
  was "Array elements have incompatible types A and B", and so was
  `Doc(items: [A(), B()])` beside `Doc(items is ...Part)`. A named call no
  longer counts variadic signatures, and a collection literal picks the only
  parameter that takes a collection. Case `L03.overload.collection-literal-argument`.
- **`make install-pgo` stopped in training (#500).** `tools/pgo/json.ok` and
  workload `05-strings` used removed json and `strings/parse` APIs.

- **http/server: draining and closing hung (#496).** `ServerDrain(…).drain()`
  never returned, even with no request served and with a limit, and
  `Within` around `server.drained()` did not time out. `stop_accepting()` and
  `close()` set the server's shared event without replacing it. The waiters
  then spun without yielding, the closing connection never ran, and neither
  did the timer. A hidden `signal()` now wakes the waiters and installs a
  fresh event. No test had ever shut the server down.
- **template: a JSON number is written as JSON writes it (#494).**
  `SectionTemplate("Order {{id}}")` with `{"id": 17}` gave `Order 1.7e1`,
  and `12.5` gave `1.25e1`. `JsonTemplateStrings` printed numbers through
  the canonical form of `Decimal`, while `HtmlTemplate` printed `17`. Both
  now print `17`, `4.5`, `1000` and `-0.25`, as `config/document` does
  since #366.
- **Book: links to example programs (#495).** 57 links in the two Books
  pointed at `../examples/…` programs that live in okkama-docs, not in this
  repository. They are now okkama-docs references.
- **crypto/nonce: `CounterNonce` with a counter of 8 bytes or more (#493).**
  The usual AEAD nonce, a 4-byte prefix and an 8-byte counter in 12 bytes,
  failed with "Shift count must be in 0..63". A counter field of 8 bytes or
  more now holds any non-negative `int`, and wider fields are zero-padded.
- **fs/path: a Windows root is its own parent (#492).**
  `Path("C:\\", PathStyle.windows).parent()` gave `C:`, which is the
  current directory of drive C, not its root. All three engines had the bug,
  because they carry the same port of `File::Spec`. The fs/path comment now
  says what joining really does: it tidies `.` segments and repeated
  separators and keeps `..`. Conformance case `L09.path.lexical-grammar`
  covers both.
- **Temporary paths are tidy on every engine.** `TemporaryDirectory(parent:
  Directory(path: Path(".")), …).path()` was `./ocs-…` on IR and the JVM,
  and `/cwd/./ocs-…` on Sparrow. So `file.path().parent()` did not equal
  the directory it was made in. All three now join the parent as the program
  spelled it and tidy the result, as `child()` does. Case
  `L10.fs.temporary-paths-are-tidy` covers it.
- Traversals own what they walk, and keep no record of what they walked
  (#483, #484). This was fixed as one lifetime model.
  - The scope of the loop adopts the source once, as a `let` would.
  - Each step has a region of its own. It takes the current cursor before
    `available()` and closes keeping the cursor `successor()` made. That
    destroys the superseded cursor, and what only it reached, exactly once.
  - A batch belongs to its own region while it is walked.
  - `last`, `return` and failures close the step first, then the scope.
  - What a `map` or `filter` result reaches is handed to the scope of the
    operation.
  - Before: a temporary source, or a resource of a cursor, was destroyed by
    the first action called on the cursor (`for Resource().view()`,
    `File(path: p).binary().map(…)`), and a failing `item()` leaked the
    cursor's resource.
  - Before: every cursor that reached a `destroy` stayed tracked by the
    scope, about 200 bytes per step. A loop of 10⁶ steps over a
    resource-backed cursor now runs as follows:

    | engine | memory, release → now | time, release → now |
    |---|---|---|
    | IR | 238 MB → 9 MB | 2.8 s → 2.4 s |
    | Tomato (live, GC stress) | 29 MB → 14 MB at 10⁵ steps | 0.60 s → 0.43 s |
    | JVM | out of memory at `-Xmx48m` → runs | 1.13 s → 0.71 s |

  - Range, array and plain-cursor loops are unchanged.
  - Conformance contract `LIFE.TRAVERSAL` has five cases with exact
    destroy-event sequences on every engine.
- `config/document` turned a JSON number into a setting in the canonical form
  of `Decimal`, so `"port": 5432` became `"5.432e3"` while INI and the
  environment gave `5432` (#366). Numbers are now written as JSON writes
  them: `5432`, `0.5`, `1200`.
- The Linux `.deb` and `.rpm` did not install on distributions older than
  glibc 2.35: Rocky/RHEL 8 and 9, Amazon Linux 2 and 2023, Debian 11 and 12,
  Ubuntu 20.04 (#485). The binaries were built on Ubuntu 22.04. They are now
  built in manylinux2014 against glibc 2.17, and the packages require
  `glibc >= 2.17` (`libc6 (>= 2.17)`). glibc stays the system's own: the
  packages do not ship it.
  - The build step prints the newest glibc symbol the binaries need. It is
    `GLIBC_2.17` for `okkama`, `sparrow`, `blade` and `libokkama_native.so`
    on arm64, and `GLIBC_2.16` on x86_64.
  - The `.deb` had a second fault: Ubuntu's `dpkg-deb` compresses its
    members with zstd, and dpkg before Debian 12 cannot read zstd, so
    Debian 10 and 11 rejected the package. The members are xz now.
  - CI installs the `.rpm` on Rocky Linux 8 and 9, Amazon Linux 2 and 2023
    and Fedora 41, and the `.deb` on Debian 11 and 12 and Ubuntu 20.04 and
    24.04. On each it runs `okkama env`, a program on the default engine and
    on Sparrow, `sparrow --version` and `blade --version`.
  - Checked locally with an arm64 build: CentOS 7 (glibc 2.17), Rocky
    Linux 8, Amazon Linux 2, Ubuntu 18.04 and 20.04, Debian 10 and 11.

- IR: a TLS read that a timeout or a cancelled task abandoned could make the
  next read return no bytes (#486). The abandoned read's worker took the
  received plaintext out of the shared buffer and put it back, so a read
  finishing in between found the buffer empty. Workers now only append to
  the buffer, all at once; only the reading program takes from it. Seen once
  in the gate under load (`L11.tls.cancelled-read-keeps-data`). A stress run
  (240 runs, 12 at a time) passes before and after, so the race was found by
  reading the code, not reproduced.

- A constant before `<` parsed as a generic type, so `PI < 3.2` and
  `LIMIT <= size` were syntax errors (#487). In expressions, `<` after a type
  name now starts type arguments only when the name has a lower-case letter
  (`List<int>`, `Maybe<int>.none`). A name in capitals is a constant and is
  compared. Conformance case `L06.const.compared`.

- Sparrow: named time zones failed, because `rat` did not cross the bridge
  to origin natives (#489). `Zone.offset`, `abbreviation`,
  `daylight_saving` and `instant` stopped with `native argument type is not
  bridged`, and `Zoned(…).instant()` with `native result Rat(…) does not
  match Rat`. A Tomato rat is a payload around the origin's own `Rat`, so the
  bridge now clones it each way. No conformance case used a named zone; the
  new `L09.time.zones` and the `time/zone` inline tests do.

- The gate skipped every `async test` and every test declared inside an
  object (#490). `tools/gate/std-tests.py` took a module only when a line
  began with `test "`, so 19 of the 306 std modules with tests never ran
  there, among them the http client's loopback tests, `http1_session`,
  `net/dns`, `io/input`, `strings/parse` and `collections/set`. A test
  declaration is now `\s*(async\s+)?test "`. All 19 pass on IR and Sparrow.

### Performance

- A JSON object of 16 members or more finds a member by name through an
  index, which every engine builds on the first lookup (#352). Before, every
  `get(name)`, `has(name)`, `maybe(name)` and `presence(name)` scanned the
  names, so walking an object with `for doc.names() -> name { doc.get(name) }`
  was quadratic. For 50 000 members:

  | engine | before | now |
  |---|---|---|
  | Tomato | 2170 ms | 42 ms |
  | IR | 2189 ms | 100 ms |
  | JVM | 2098 ms | 224 ms |

  - Smaller objects still scan, which is faster for them.
  - Each node is 8 bytes larger (about 2.5% more peak memory for an array of
    100 000 three-member objects), and the time is unchanged.
  - Conformance case `L09.json.large-objects` covers parsed, built and merged
    objects past the indexed size.
- Tomato: ownership bookkeeping costs less (#473). A cursor that reaches a
  `destroy` costs 236 ns per step instead of 418 (−43%), and 11-ownership
  runs 9.5% faster. Plain cursors cost 9–14 ns per step and are unchanged.
  - A region that keeps everything it holds, which is how a constructor or an
    action returning what it made closes, releases its entries without
    walking what they reach.
  - Adding a lone free identity, such as a new cursor whose fields reach no
    other free identity, skips the graph walk.
  - `region.leave` has its own helper. Before, it went through the shared
    failure path, which decoded the instruction on every close.

## [0.5.3] — 2026-11-11

0.5.3 brings the persistent collections Tomato has had since 0.4.3 to the IR
engine and the JVM, makes Tomato compile faster, and rebuilds Blade around
packages that are plain git repositories. On the IR engine chains of `+`,
slices, chains of `replaced` and versions of large maps share their storage
instead of copying it (#335): an append at 100 000 elements costs 200–400 ns
instead of a copy, a map version 1–5 µs instead of 11 ms. On the JVM chains
of `+` and slices share buffers and large maps are persistent B+ trees
(#336): appends 125–190 times faster at 100 000 elements, `drop` loops 239
times, map versions 6 µs instead of 0.86 ms. Tomato no longer runs
Cranelift's verifier in release builds (#345), keeps its own GC roots for
async bodies (#354, #362) and looks maps up by string without building a key
(#343): the #328 HTTP load runs in 413 ms instead of 757, and the ladder 5%
faster than 0.5.1 by geometric mean, with every program faster. Blade
selects the lowest version that satisfies everyone (#347), installs packages
without `blade.toml` (#348), syncs by locked commit and offline when `pkg/`
matches (#349), never overwrites work done in `pkg/` (#350, #353), and
gains `add`, `update` and `remove` (#351). Diagnostics tell two same-named
types apart (#338). Fixed: a Tomato crash with role fakes under collection
(#355), cancelled process workers on the IR engine and the JVM, which
settled before their child exited (#359), native groups that failed open
(#361), and the Book's account of process workers (#358). The gate runs
Sparrow under GC stress (#356). Conformance has 992 mandatory cases, the t/
suite 50 630 checks per configuration (68 new).

### Added

- `blade sync` installs exactly what `blade.lock` records (#349). A package
  already in `pkg/` with its locked checksum is kept, so a project with a
  committed `pkg/` syncs with no network and starts no git. Any other package
  is fetched by its locked commit, not its tag, so deleted or moved tags change
  nothing; its files must have the locked checksum, and a commit that is gone
  is an error that names it. What the lock does not have leaves `pkg/`.
  Without `blade.lock`, `sync` resolves, installs and writes it. A lock that
  does not match the manifests changes nothing: `sync` lists each
  disagreement (a minimum above the locked version, a dependency added or
  removed by hand, a changed URL) with the `blade update` to run. A sync never
  picks a version. `blade build` and `blade run` point to `blade sync` for a
  missing dependency. A commit id from `blade.lock` reaches git only if it is
  hex.
- Blade never loses work done in `pkg/` (#350). It records what it installed
  in `pkg/.blade-installed`. A package whose files differ from that record (a
  file edited, added or removed) stops every operation that would replace or
  remove it, `blade sync` included, naming the first file that differs, and
  an entry of `pkg/` that Blade did not install is never deleted: the
  operation stops and names it. Nothing changes before the check. A pulled
  `blade.lock` with new versions is not a local change, so `blade sync`
  installs it. Deleting the package is how one accepts a reinstall. The files
  an operating system leaves in folders it shows (`.DS_Store`, `._*`,
  `Thumbs.db`, `desktop.ini`) are neither local changes nor unknown entries,
  and stay where they are (#353).

### Changed

- Blade's commands follow the package model (#351):
  - `blade add NAME GIT [MIN]` declares a git dependency and installs it.
    Without `MIN` the minimum is the newest tag; adding the name again moves
    its minimum, up or down, and another URL is refused;
  - `blade update NAME…` resolves the named packages again with every other
    one at its locked version unless they must move, and reports each move;
    a moved tag it accepts is reported as `(tag moved: … -> …)`; an unknown
    name is an error;
  - `blade remove NAME` keeps what another package still needs.

  **Migration:** `blade install` is now `blade sync` and `blade install SOURCE
  [VERSION]` is now `blade add NAME SOURCE [MIN]`; the old spellings still
  work for one release and print their replacement.
- Blade changes only what changes in `pkg/` (#350): packages that stay are not
  touched, so their files keep their inodes and times, and an install that
  changes nothing writes nothing. `blade remove` leaves `blade.toml` as it was
  when it fails.
- Blade selects versions by minimum version selection (#347). A dependency's
  `version` is a minimum, `"1.2.0"`: that version or a later one of the same
  major. Blade installs, for each package, the lowest version that meets every
  minimum in the project and its dependencies, so a new release changes
  nothing until some `blade.toml` raises a minimum, and the same manifests
  always give the same versions. Only the requirements of the versions
  selected count: what a superseded version needed, even a package of another
  major or one that cannot be fetched, is pruned and causes no error. Two
  majors or two sources of one package are reported with the chain of each
  requirement. `blade.lock` still holds each version until `blade update`.
  **Migration:** the forms `*`, `=1.2.3`, `1.*` and `1.2.*` are refused with a
  hint; write the lowest version that works, `1.0.0` for `1.*`, and give every
  dependency a version.
- A Blade package is an ordinary git repository with its modules in `src/`
  (#348), imported as `pkg/<name>/src/<path>`. Its name is the key it is
  declared under and its version is its tag, so a library needs `blade.toml`
  only for dependencies of its own; a `[module]` there must agree with the key
  and the tag. Blade checks only `src/**/*.ok`, so examples and tests beside it
  may be anything, and installs a library without `blade.toml` with a
  generated one (`[module] name` and `version`), the same bytes every time.
  Every refusal names the package and its tag. `blade install SOURCE` names a
  package without `[module] name` by the last part of its URL or directory.
  **Migration:** move a package's modules into `src/`, and its importers'
  paths from `pkg/<name>/x` to `pkg/<name>/src/x`.

### Tests

- The gate runs Sparrow under GC stress too (#356): conformance and the t/
  suite with `SPARROW_CORE_GC_STRESS=1`, a collection at every safepoint with
  freed cells poisoned, so a lost or wrong root fails at once. Run by hand, it
  found #355.

### Fixed

- Native groups fail closed (#361). `Limits::natives` sorted a native into a
  group by its module and counted every module it did not name as pure, so
  two host facts, the preferred language tags (`runtime/locale`) and the
  system's trusted certificates (`runtime/x509`), passed a host that had
  denied `Env`, and so would any module added later. Every module is now
  named, in a group or among the pure ones; a native in neither is refused
  while the groups are restricted, and a test fails the build when a module
  is left out. Both need `Env` now.

- The Book describes process workers as the engines run them (#358): its
  §31.5.1 spoke of "the current Perl runtime" sending TERM and then KILL
  after 250 ms, of a versioned JSON protocol, and of embedded and multi-file
  programs kept on a local executor. It now says what cancellation does on
  each engine (#359), what the worker process is on each, that an embedder
  gives Tomato the worker command, and that the wire format is binary.
  The specification's §18.1, which still listed cancellation as outside the
  first contract, says the same.

- A cancelled process worker stops before its Future settles on the IR
  engine and the JVM too (#359), as on Tomato and as the Book says: `await`
  of a cancelled `spawn` returns `Cancelled` only once the child has been
  killed and reaped, so what follows never runs beside the worker. The IR
  engine kills the worker's process group (its descendants with it), the JVM
  the worker and its descendants; both used to send TERM and settle at once.
  A worker cancelled before its process started never starts: it used to
  start anyway, run to its end and print after the cancel. The IR engine also
  reads a worker's output beside waiting for it, so a descendant that keeps
  the pipe open no longer hangs the parent.

- Tomato no longer crashes in a collection while a role fake keeps an integer
  key in `fake.storage` (#355): the key was reported to the collector as a
  pointer, so a small integer such as `1` (the word 3) was read as an object.
  Two conformance cases failed under `SPARROW_CORE_GC_STRESS=1`.

- Diagnostics tell apart two types of one name (#338). A nominal type whose
  name another declaration of the program also has is written as the module
  of the diagnostic can name it: `shop.Money` through its namespace, `Money`
  when that is the `Money` in scope, otherwise `Money from "bank/money"`;
  inside composite types too (`@bank.Money`, `Box<shop.Money>`,
  `(shop.Money) is int`). Other names stay short. A call or construction that
  fits no candidate lists the candidates: `No action "count" on object "Till"
  accepts (bank.Money)` is followed by `Available: count(amount is
  shop.Money)`, up to four of them. Names in the IR and messages at run time
  do not change.

### Performance

- Tomato keeps its GC roots itself instead of in Cranelift's frontend (#354).
  The heap does not move, so a pointer never has to be reloaded after a
  collection: every traced register has a word in one frame slot, written at
  each definition, and a call reports the words of the registers live at its
  instruction. Cranelift's scheme reloaded a value at every use after any
  call, more than half of the code of large async functions. The small HTTP
  server and client of #328 runs in 404 ms instead of 572, and compiles in
  675 ms instead of 838; its largest function shrinks from 65 749 CLIF
  instructions to 21 842 and from 252 KB of machine code to 134 KB, its frame
  from 21 KB to 5.6 KB. The liveness of Sparrow code now lets the value an
  edge writes (`map.lookup`) die on that edge only. `SPARROW_CORE_FRONTEND_MAPS`
  brings the old scheme back for chosen functions.

- The IR engine keeps arrays as Tomato has since 0.4.3 (#335, arrays): a
  chain of appends or prepends (`xs = xs + [x]`, `[x] + xs`, both ends in
  turn) writes into a shared buffer in place instead of copying the array at
  every step, and a slice that keeps at least half of its array shares its
  storage (`take`, `drop`, `slice`). On the persistence stand these steps cost
  200–400 ns at 100 000 elements, where each was a copy of the whole array
  before (27 µs at 16 000, 60–250 times more); reads, branches off old
  versions and one-off copies cost what they did. Every version still sees
  only its own elements. An array of plain values (numbers, strings) is no
  longer a node of the cycle collector. `OKKAMA_ARRAYS=flat` keeps every
  append and slice a copy.
- The IR engine makes a chain of `replaced` in a large array of plain values
  a trie, as Tomato has since 0.4.3 (#335, tries): a replacement copies one
  path of the trie instead of the array. A chain of replacements runs 7
  times faster at 1 000 elements and 20 times at 16 000 and 100 000, one that
  keeps every version 5–10 times. A trie is read by its path, and flattens
  itself after a pass of reads; sequential reads of a replaced array cost 9%
  more, random ones what they did. Arrays that hold objects are copied as
  before. `OKKAMA_ARRAYS=flat` turns tries off too.
- The JVM keeps chains of `+` on arrays in shared buffers, as Tomato has
  since 0.4.3 (#336, arrays): `xs = xs + [x]`, `[x] + xs` and both ends in
  turn write in place at the buffer's frontier instead of copying the array,
  so a step costs 45–70 ns at 100 000 elements where it cost 9 µs (125–190
  times less), and keeping every version of a chain finishes where it timed
  out. One-off concatenations, branches off one array, reads and builders
  cost what they did once the JIT has compiled the new path (in the first
  few hundred concatenations of a program they cost up to half more).
  Builders and literals stay `ArrayList`; only steps of a chain become
  `okkama.rt.Vec`. A slice (`slice`, `take`, `drop`) of 32 elements or more
  that keeps at least half of such an array shares it, and one of any other
  list is copied once into a `Vec` that its own slices then share: a loop of
  `drop(1)` costs 69 ns a step at 100 000 instead of 16.6 µs, and a slice of
  half an array 20 µs instead of 36. `OKKAMA_ARRAYS=flat` keeps every result
  a copy. Tries for chains of `replaced` are built but off by default on the
  JVM (`OKKAMA_ARRAYS=trie` turns them on): they replace 3.4 times faster at
  100 000 elements, but the JIT takes some fifteen passes to read a flattened
  trie as fast as before.
- The JVM makes large maps persistent, as Tomato has since 0.4.3 (#336,
  maps): a write that versions a map of more than 64 entries makes a
  persistent B+ tree (`okkama.rt.PMap`) whose versions share every node off
  the path the write copied, and branches off one `TreeMap` share its
  persistent form. `m + [k: v]` and `m - [k: v]` at 100 000 entries cost
  6–8 µs instead of 0.77–0.89 ms, a merge of a small map into a large one 11 µs
  instead of 9 ms, and chains of puts and removals at 100 000 finish where
  they did not. Merges that add much (two maps of equal size) are copied as
  before, and lookups, iteration, builders and literals cost what they did.
  `OKKAMA_MAPS=btree` keeps every version a copy.
- The IR engine makes a map persistent, as Tomato has since 0.4.3 (#335,
  maps): a write that makes a version of a map of more than 64 entries turns
  that map into a persistent B+ tree in place, and it and its versions share
  nodes from then on, so `m + [k: v]` and `m - [k: v]` copy one path instead
  of the map. Chains of puts and removals, branches off one map, merges of a
  small map into a large one from either side, and versions kept all run in
  0.7–4 µs per step at 1 000 to 100 000 entries, where each step was a copy
  of the whole map (1.8 ms at 16 000, 11 ms at 100 000); merges of two equal
  maps run 18–29% faster. Lookups, `keys`, `values`, equality and maps built
  by a builder or a literal cost what they did. Only maps of plain keys and
  values become persistent; maps that hold objects are copied as before, and
  a map of plain values is no longer a node of the cycle collector. Versions
  nested in versions, of maps and of tries, drop without recursion.
  `OKKAMA_MAPS=btree` keeps every version a copy.

- Tomato keeps Cranelift's stack maps for synchronous functions (#362) and
  its own GC roots (#354) for async bodies only, where Cranelift's reloads
  after every call made more than half of the code. In call-heavy code the
  own roots cost a third more: the ladder's recursive `02-calls` iterates in
  16.4 ms instead of 20.8 (15.7 with Cranelift's maps everywhere), while the
  #328 HTTP load runs in 413 ms instead of 404 (572 before #354).
  `SPARROW_CORE_FRONTEND_MAPS` now chooses among async bodies.
- Tomato compiles a quarter faster (#345): release builds no longer run
  Cranelift's IR verifier, which checks the JIT's own output and took a
  quarter of the compile time. A small HTTP server and client (a loopback
  server and 50 requests, #328) runs in 582 ms instead of 757; its 601
  functions compile in 595 ms instead of 792, to the same machine code.
  Debug builds, and the gate's debug tests, keep the verifier;
  `SPARROW_CORE_VERIFY=1` turns it on in a release build.
  `SPARROW_CORE_PROFILE_COMPILE=1` prints where compilation spends its time:
  a line per function and Cranelift's passes.

- Tomato looks a map up by a string key without making the key (#343). The
  text is compared where it lies against the stored keys, in the order of
  keys exactly, in both kinds of map entries: the standard B-tree through a
  borrowed view and the persistent map through a search by comparison.
  Before, each lookup copied the text into a key of its own and freed it.
  In-process, a lookup by a short string key costs 22.8 ns instead of 47.8
  in a map of 8 entries, 55 instead of 75 in a map of 1 000 and 190 instead
  of 225 in a persistent map of 100 000; keys sharing their first 8 bytes
  gain as much. In programs, `m[key]` by a string key runs 5–9% faster on
  the persistence stand (80 -> 73 ns at 1 000 entries, 180 -> 167 at
  100 000) and 4–10% faster in the micro programs; integer keys do not
  change. The key's type is borrowed instead of copied on every map
  instruction.

## [0.5.1] — 2026-11-10

0.5.1 makes Sparrow and the JVM faster where 0.5.0 left them slowest, and
lets an embedder give each runtime a memory budget of its own. On Sparrow
(Tomato) exact rationals are the engines' shared fraction with machine-integer
parts: a small `rat` expression costs 312 ns instead of 1 954, level with the
IR engine, and the ladder's 10-app runs 15% faster (#326). Instructions that
machine code runs through the shared slow path read their operands from the
call site, so map literals, lookups and `+` are 15–24% faster (#325), and a
payload's Rust memory is charged once (#332). On the JVM a task hands control
to the next through a baton that spins before it parks: an `await` costs
0.77 µs instead of 6.9, a channel round trip 1.15 µs instead of 13.3, and
10-app runs 29% faster (#327). The compiler settles a scope only where it may
own an object with an `async destroy`, so one async cleanup guard no longer
slows the compilation of every async action (#328). `Limits::memory_scope`
gives each runtime of a process its own memory budget (#269). A deadlock is
reported the same way on every engine (#342), and a dependency's git source
can no longer inject options into Blade's git commands (#346). Conformance has
992 mandatory cases (2 new), the t/ suite 50 562 checks per configuration
(38 new).

### Added

- Memory budgets per runtime (#269). `Limits::memory_scope` chooses what
  `memory` measures: `MemoryScope::Process`, the default and what the CLIs
  use, is the process allocator through the embedder's probe, as before;
  `MemoryScope::Runtime` is one runtime's own memory, so an embedder can run
  several runtimes in one process with budgets of their own. On Tomato it is
  the heap's pages and large objects plus the Rust memory its objects own
  (`Heap::held_bytes`), and needs no probe; on the IR engine it is what the
  run's thread holds through `budget::Counted`, which now counts per thread
  as well and moved to `okkama-runtime-core` (re-exported where it was).
  Tested: two Tomato runtimes on two threads, one past a 64 MiB budget and
  one running three times within 16 MiB; two IR runs on two threads, where a
  budget of the runtime ignores the neighbour's 16 MiB and a budget of the
  process does not.

### Changed

- Compiler: an `async destroy` anywhere in a program no longer makes every
  scope of every async body close with `region.settle` (#328). Each body
  records the types of the values its regions take; once every body is
  lowered, a body settles only if one of them may reach an object with an
  async destroy: the object itself, an object with such a field, an array,
  map, variant or successor of one, a role such an object does, a generic
  instance over one. `any`, function values and capabilities count when some
  such value is boxed, captured or made a capability's owner anywhere in the
  program (a needless settle costs a suspension point, a missing one would
  skip a destroy). Other bodies close with `region.leave` and
  `region.unwind`. With one `async destroy` guard in the HTTP server, the
  HTTP stack's settles fall from 314 to 12, all in `HttpServerState.run`.

- JVM: a task hands control to another through a baton that spins for up
  to 20 µs before parking its thread, instead of a `Semaphore` that parked
  at once (#327). Control usually comes back within microseconds, and
  parking and waking a thread cost a few on every hand-off; the order of
  hand-offs is unchanged. At most two threads spin at a time: with more,
  eight tasks woken by one `Event` shared the cores with spinning
  neighbours and got slower. Micro benchmarks, release build, median of 10,
  net per operation: `await` of an async action 6.9 → 0.77 µs, `spawn` and
  `await` 6.5 → 0.87 µs, a channel round trip 13.3 → 1.15 µs, a wake through
  an `Event` 22.4 → 7.4 µs, eight waiters woken 162 → 136 µs, a cancelled
  task awaited 25.3 → 20.4 µs (with an `async destroy` 39.9 → 32.3 µs); a
  synchronous method call is unchanged.

- Sparrow (Tomato): `rat` values are the engines' shared exact fraction
  (`okkama_runtime_core::rat::Rat`, the IR engine's), whose parts are machine
  integers while they fit, instead of `num-rational`'s `BigRational`, which
  normalized every result through big-integer gcd (#326). Arithmetic borrows
  its operands instead of cloning them. Micro benchmarks, release build,
  median of 10: the `rat` expression 1 954 → 312 ns (the IR engine 303),
  `+` −79%, `*` −83%, `/` −84%, `%` −59%, comparison −72%, `rat(n, d)` −82%,
  beyond 64 bits −48%; the ladder's 10-app −15%. Results are unchanged: 38 new
  checks in `t/op/rat-edges.ok` (signs, 64-bit boundaries, promotion and
  reduction back, conversions, keys, aliases) pass on every engine.

- Sparrow (Tomato): an instruction that machine code runs through the shared
  slow path (`rt_exec`) no longer visits the instruction on every call to
  find its operands; the call site passes the list it computed when it was
  compiled. A map literal also counts what its keys own as it is built
  instead of walking them again when it is allocated (#325). Micro
  benchmarks, median of 10 against release/0.5.1: map literal −24%, map
  lookup −20%, `keys()` −21%, map `+` −18%, string slice −22%, string length
  −17%, SHA-256 −16%, JSON round trip −14%; nothing slower beyond noise.
  A small map kept as one sorted vector was measured against this and not
  adopted: in the release build it gains 6–28% on maps of up to 8 entries
  but costs 15–21% where a map grows past them (report:
  `okkama-docs/benchmarks/maps-325/REPORT.md`).

### Fixed

- Blade: the git source of a dependency, from any `blade.toml` including a
  transitive dependency's, reached git as a plain argument, so
  `git = "--upload-pack=…"` ran a command during `blade install` (#346).
  Sources now follow `--`, are refused when they start with `-`, hold
  control characters or name a transport helper (`ext::…`), and git runs
  with `GIT_ALLOW_PROTOCOL=file:git:https:ssh`.

- Sparrow (Tomato) reported a deadlock — no task ready and nothing outside
  the runtime able to wake one — as an engine stop worded differently from
  the IR engine and the JVM. It is now the same runtime failure on every
  engine: `RuntimeError: async main cannot complete: no task can make
  progress`, status 1, the output written before it kept (#342). The
  contract ASYNC.NO-PROGRESS and the cases `L08.deadlock.two-tasks` and
  `L08.deadlock.after-timer` (a pending timer is still progress) pin it on
  every engine; the spec (section 18) and the async guide (6.4) describe it.

- Sparrow (Tomato): a payload's Rust memory was charged twice toward the
  next collection, its boxes once in each of two functions, and a payload
  that took over a map builder's entries was not charged for its own struct
  (#332). Every part is now charged once: `allocate_payload` charges what the
  payload owns, `allocate_payload_moved` the payload and its boxes. Measured
  on the persistence stand (8 map scenarios × 3 sizes, 10 repetitions):
  no change beyond noise. Letting the next collection wait for 1.5× or 2×
  the live memory gave no consistent gain and raised peak memory by up to
  85% (map-build-reduce, 100 000 entries), so the threshold stays at the
  live memory. 5 000 versions of a map sharing long string keys, of which
  every hundredth is kept, stay at 11 MB resident with 28 collections.

## [0.5.0] — 2026-11-10

0.5.0 makes async scheduling cooperative on every engine and removes the
previous Sparrow VM. On the IR engine and the JVM a woken task now runs after
the task that woke it suspends, as it always did on Sparrow, so the code of a
task between two `await`s is never interleaved with another task's (#340); on
the JVM a stopping task hands control straight to the next ready one, and
wake-ups and cancellations are 7–22% faster than before. The previous VM
(`sparrow-origin`, crates `sparrow-vm` and `sparrow-runtime`, about 37 000
lines) is gone (#14). Tests gain `test.skip`, `okkama run -t --filter` and
tests among private actions (#277). Diagnostics name the enum cases a `match`
leaves out in an action's tail and in compact choices (#291), report an
unconsumed successor at its binding (#272) and a fake's mistakes in terms of
its role (#276). A map value may start with a parenthesis (#263). The channel
documentation describes the std that exists, with examples checked on three
engines (#341), and role plainness per instance is verified and measured
(#268). Conformance has 990 mandatory cases (10 new), the t/ suite 50 524
checks per configuration.

### Added

- Tests: `test.skip("reason")` ends a test and reports it as skipped
  (`--- SKIP: name` and the reason) on every engine (#277). The code after
  it does not run, no `catch` takes it, and cleanup runs as for any failure.
  A skipped test does not fail the run unless an assertion failed before the
  skip. Conformance cases `L07.test-runner.skip` and
  `L07.test-runner.skip-after-failure`.
- `okkama run -t --filter TEXT` runs only the tests whose names contain TEXT,
  literally; repeated, those that contain any of the texts. A filter that
  selects no test is an error (#277).

### Fixed

- Diagnostics: "Successor action result must be used; binding \"done\" can
  leave scope without consumption" pointed at the first line of the
  enclosing action; it points at the binding (#272), also when the path that
  loses the value is a `catch`.
- Diagnostics: mistakes in a role's `fake` named the generated object
  `Counter$fake` and a constructor nobody wrote (#276). A fake field without
  a default now reads `Fake field "value" of role "Counter" needs a default:
  a fake takes no constructor arguments`, at the field; a fake action that
  does not match the role reads `Action "count" of the fake of role
  "Counter" must return int, got string`, at the action; a missing one reads
  `The fake of role "Counter" does not implement action "reset"`, at the
  `fake` block. Objects the programmer wrote keep their messages.
- Documentation: the channel API in the Okkama Book (RU; the EN Book had no
  section and now has one), spec §18.2, the channel guide and the LLM
  context described `Sender<T>`/`Receiver<T>`, `sender()`/`receiver()`,
  `receive()` and a positive-only capacity (#341). They now describe
  `Sending<T>`/`Receiving<T>`, `sending()`/`receiving()`, `item()`, the
  capacity-0 rendezvous and `InvalidChannelCapacity` for a negative
  capacity. Five executable examples in `okkama-rs/examples/channels`
  (buffered, rendezvous, closing, lifecycle, state owner) are checked against
  their `.expected` output on the IR engine, Sparrow and the JVM.
- Async: on the IR engine and the JVM, waking a task ran it inside the
  waking call (#340). `Event.set()`, `cancel()`, a channel handoff or a
  returned permit resumed the woken task at once, so another task's code ran
  in the middle of the caller's, between two of its suspension points; on
  Sparrow it ran only when the caller suspended. Both schedulers now keep a
  queue of ready tasks, as Sparrow does: a wake makes a task ready, and the
  launch loop runs ready tasks in wake order when the current task suspends
  or ends. `cancel()` no longer runs the cancelled task's cleanup inside the
  call. `spawn` and the first `await` of a cold future still start the body
  at once. On the JVM, where a task is a thread, a task that the launch loop
  resumed hands control straight to the next ready task when it suspends or
  ends, in the same order, instead of switching threads through the loop:
  waking a task is 12% faster than before the fix (an event wake-up
  22.5 µs, eight waiters −22%, a cancellation −12%); on the IR engine the
  queue costs 0–5%, on Sparrow nothing changed. Contract `ASYNC.COOPERATIVE-WAKE` with nine conformance cases
  (`L08.wake.*`); spec §18 and the Book state the rule.
- Parser: a test block after `private:` was taken for an action ("Expect
  \"(\" before action parameters"). It is a test of the object like any
  other and does not become private; the formatter keeps it in its place
  (#277, conformance case `L01.gram.private.test-among-actions`).
- Diagnostics: a `match` over an enum that leaves cases out names them also
  as the last value of an action (#291). `weight(p is Priority) is int {
  match p { case Priority.low { 1; } case Priority.normal { 2; } } }` said
  `Action "weight" must produce a return value of type int`; it now says
  ``match over enum `Priority` does not cover urgent, so it has no value
  here; add the cases or an `else` branch``, at the match. A compact choice
  that misses a case (`p ?? .urgent: 1 !! .low: 2`) reported two messages
  about its form; it reports one that names `normal` and suggests a `_:`
  branch.

- Parser: a map value may start with a parenthesis (#263). `["b": (2 + 3) *
  2]`, `[1: (2) + 1]`, `["x": (-1)]` and `[x: (2)]` were rejected with the
  migration error of the removed `Type:(args)` projection. That error now
  applies only to a bare type name before `:(` (`ParsedInt:(answer)`), and
  a constant key such as `LIMIT` is all capitals, so it is not taken for one.
  Parser and formatter tests, and the t/ suite writes negative numbers in
  parentheses again: 543 checks that were skipped now run (50 524 on each
  configuration). Parsing all of std takes the same time.

### Changed

- Compiler: role plainness per instance, asked for by #268, is what the
  regions pass of #292 already does; verified and measured, no new
  lowering. A test checks that `Source<int>` with only plain implementers is
  not tracked while `Source<string>` with one that owns a resource is, and
  conformance case `L07.regions.role-instances` checks the cleanup of such
  values in arrays, maps, returned values and closures on every engine, with
  IR passes on and off.

- Removed: the previous Sparrow VM (#14). The crates `sparrow-vm` and
  `sparrow-runtime`, the `sparrow-origin` binary, `okkama run --engine
  sparrow-origin`, the OCS engine of that name and the comparison tools
  `core-compare.py` and `std-compare.py` are gone; Sparrow is `sparrow-core`
  (version Tomato) alone. The IR engine's tests that also ran each program
  on the previous VM now run it on Sparrow (`okkama-runtime/tests/support`):
  the same result, or a failure of the same category and message. Checks of
  the previous VM's own error types are dropped; Sparrow's reports are
  covered by the CLI tests and conformance. The benchmark ladder loses the
  engines `sparrow` and `sparrow-interp`.

- The Okkama Book (EN/RU): the section «Completed test execution and
  snapshots» described the runner of the Perl implementation (`--workers`,
  `--seed`, `--report`, deadlines, `fake.reading`/`fake.writing`) and links
  to contracts that do not exist. It now describes what the runner has; the
  rest is planned with the new std in 0.7.0 (#339). The tests chapter runs
  `okkama run -t` instead of `perl bin/okkama -t`.
- Documentation names the virtual machine Sparrow; Tomato is the name of
  its current version, as Tahoe is a version of macOS. This covers the
  README, the Okkama Book (EN/RU), the Sparrow Book (EN/RU) and the guide
  for agents. Release notes before this entry keep their wording. Crates,
  binaries, flags and the benchmark engine id `tomato` keep their names.

## [0.4.3] — 2026-11-10

0.4.3 is a Tomato performance release: immutable collections stop copying
themselves. Each of these chains costs O(1) or O(log n) per step instead of
a copy of the whole value, and every older version stays as it was:
- appends, prepends, `drop` and `take` on an array, and `replaced`;
- puts and removals on a large map;
- `+` on a string.

Reads, builds, short strings and maps are unchanged or faster. The engine
ladder is 1.3% faster on Apple M2 Max and unchanged on an x86-64 CI runner,
where reads and builds also stay within 1%. The representations were
measured one by one before they were kept (#246–#255); `OKKAMA_ARRAYS`,
`OKKAMA_MAPS` and `OKKAMA_STRINGS` turn them off. The IR engine and the JVM keep flat copies
until 0.5.2 (#335, #336). Also new: `@T.replaced` and `@T.removed_at`.
Map keys compare faster, and maps no longer pile up in memory (#331).

### Added

- `tools/perf/persistence_ab.py` and the workflow `Perf x86-64`
  (`.github/workflows/perf-x86.yml`). They measure the persistent
  representations on and off on one binary, on a machine the persistence
  stand does not run on: 41 of the stand's programs (110 points) and the
  ladder workloads, in ABBA order. Run it by hand or by pushing a `perf/*`
  branch. Two runs before this release: the averages of reads and builds
  are within ±1%, while single points on the shared runner swing by up to
  ±25%. The check found one regression, fixed before the release: each
  version made from the same long string took a buffer twice its size
  (+80…375% on x86-64).
- `@T.replaced(index, value)` (#250, owner's spelling): a new array equal to
  the receiver except at `index`, which holds `value`; the receiver keeps
  its elements. `value` meets the element type by the boundary rules of an
  action parameter (a role wraps its implementer, `@any` boxes) and by no
  other conversion; an index outside the array is the runtime error of
  indexing (`Array index out of bounds`); an untyped `[]` has no element type
  and is rejected at compile time. Programs rebuilt the array with a `map`
  over the indices before. One new OIR instruction, `array.replace`, and one
  SPB instruction, `arr.replace` (opcode 155, SPB format version 14), so
  that an engine can later replace an element without copying everything
  (#250 part 2); today every engine copies the array once (`@byte` arrays
  stay packed on Tomato), and `sparrow-origin` reports it unsupported (#14).
  OCS: contract `COLL.ARRAY-REPLACED`, cases `L05.array.replaced`,
  `…-past-end`, `…-negative`, `…-type-rejected`,
  `…-untyped-empty-rejected`; Book 10 (EN/RU), spec 6.6, Sparrow Book
  (EN/RU), LSP completion, t/op/array.
- `@T.removed_at(index)` (#251, owner's spelling): a new array of the
  receiver's elements except the one at `index`, the others in their order;
  the receiver keeps its elements. It removes by position, where `-`
  removes by value. An index outside the array (an empty array has none) is
  the runtime error of indexing. Programs wrote `a.slice(0, i) + a.slice(i +
  1, a.size())` before. One OIR instruction, `array.remove`, and one SPB
  instruction, `arr.remove` (opcode 156, still SPB format 14, which 0.4.3
  introduces); every engine copies the array once, `sparrow-origin` reports
  it unsupported. OCS: contract `COLL.ARRAY-REMOVED-AT`, cases
  `L05.array.removed-at`, `…-past-end`, `…-empty`, `…-type-rejected`; Book 10
  (EN/RU), spec 6.6, Sparrow Book (EN/RU), LSP completion, t/op/array.

### Changed

- Tomato: a chain of appends no longer copies the array at every step
  (#246). `items + [x]` on an array of 32 elements or more that
  was itself made by an append writes into a shared buffer with room to
  grow, when `items` ends at the buffer's frontier; the new version is a
  three-word view (the buffer, where it starts, its own length), and the old
  one keeps its elements. A second version appended to the same one copies,
  as before. One-shot arrays (literals, builders, `map`, `filter`, slices)
  stay flat, so reads do not change: machine code takes one branch on a
  header bit before the element load. `OKKAMA_ARRAYS=flat` turns it off.
  Persistence stand (`okkama-docs/benchmarks/persistence`, same binary both
  ways, 10 repetitions after a warm-up, M2 Max): building n elements one
  append at a time costs 55–66 ns per append at every n (flat: 6.1 µs at
  n = 16 000, 48 µs at 100 000, no repetition within 20 s at 10⁶); reads —
  random and sequential indexing, a 2-D matrix, `reduce`, `map`, `filter`,
  `==`, `contains` — move by −0.4% on geometric mean (−1.3…+1.0% per size,
  noise); one write and R random reads per step: 10–80× faster. A native
  prototype of the 32-way trie with a tail (`crates/okkama-persistent`)
  reads 3–6× slower than a flat array in index loops and takes 22% more
  memory, which is why reads stay flat. New t/ family `persistence` (3 102
  checks: chains, pairs, successor fields, cells, prepends, branching
  versions, at sizes around 32, 64, 128, 1 024 and 2 048).

- Tomato: a chain of `replaced` calls on a large array no longer copies the
  array at every step (#250, part 2). From the second
  replacement in an array of 64 elements or more, the array is a 32-way trie
  with a tail — a four-word object whose nodes are ordinary heap arrays — and
  a replacement copies one path from the root to a leaf. A trie that is
  only read flattens itself: after as many reads as two passes it rewrites
  itself in place as a shared view of a flat copy, which machine code reads
  inline, and the next replacement makes it a trie again. Machine code keeps
  the plain load for flat arrays (one branch on two header bits); a view now
  keeps its first element's address, so reading it costs one load more than
  a flat array (reading a view was 11% slower; now it is on par).
  `OKKAMA_ARRAYS=flat|shared|trie` selects the representations for
  comparisons (the default is all of them, with flattening). Persistence
  stand, same binary in four modes: a chain of replacements 6–82× faster
  (n = 10³…10⁶), every version kept alive at n = 10⁶ 1.27 ms → 73 µs per
  version and 365 → 103 MB; reading an array after replacements: +45…75%
  when a trie stays a trie, −3% on geometric mean with flattening; arrays
  nobody replaced in read the same in every mode. t/ family `persistence`
  gains replacement chains up to 33 000 elements with branches from older
  versions (3 481 checks), also under GC stress.

- Tomato: a chain of prepends (`[x] + items`) no longer copies the array at
  every step either (#247). A shared buffer keeps room at both
  ends; its free slots hold a word no element can be (0 for `int` and
  reference elements, the unbound raw word for the others), which the
  collector does not take for a pointer. `[x] + items`, where `items` has at
  least 32 elements and was made by an append or a prepend, writes right
  before `items` when it starts at its buffer's lowest written slot and
  there is room, else into a new buffer twice the size with three quarters
  of its room in front; a chain that alternates ends is recognised from
  either end, and a buffer that has grown at the front keeps a quarter of
  its room there when an append outgrows it. Persistence stand, same binary:
  a chain of prepends 61–92 ns per step at every n (flat: 4.6 µs at 16 000,
  32 µs at 100 000), alternating ends 63–82 ns (flat: the same O(n)); reading
  an array after prepends is as fast as a flat one. t/ family `persistence`:
  prepends to one version from two sides, both ends at once, alternating
  ends.

- Tomato: slices share their origin when they keep at least half of it
  (#249). `slice`, and `take` and `drop`, which lower to it,
  return a view of the origin's storage — the flat array itself or the
  buffer of a view — when the slice has 32 elements or more and keeps at
  least half of that storage; smaller and shorter slices, and slices of
  tries, are copied as before. A slice therefore never keeps alive more
  than twice what it holds, and a view never points at another view, as
  the owner asked (trimming rather than permanent views). A loop of
  `rest = items.drop(1)` shares until half is left, copies that half once
  and so on: O(n) in all. Concatenating a slice is a one-off, not the start
  of an append chain, and copies once. Persistence stand, same binary:
  half-slices 38–48 ns at every n (flat: 0.4 µs at 1 000, 0.44 ms at 10⁶),
  `drop(1)` and `take(size − 1)` loops 31–55 ns per step (flat: 0.56 µs at
  1 000, 46 µs at 100 000), removing an element with two slices and `+`
  −36…−40%; tiny slices of large arrays kept alive retain no more memory
  than before; keeping a half of each of many arrays costs up to twice
  their memory (192 → 276 MB at 10⁶), the price of the rule. t/ family
  `persistence`: drop and take loops, middle slices, slices of slices, both
  ends and `replaced` on a slice.

- Tomato: map keys compare inline when they can. Two small integers, and two
  strings whose first 8 bytes differ, are compared in place. A string key
  now carries those bytes as a big-endian number, zeros past the end, so
  that most string comparisons read neither text. Every other key compares
  out of line, as before, and the order is unchanged. Both map
  representations below gain. Persistence stand, today's maps: random
  lookups −15…−21% and lookups by string key −28…−41% (n = 10³…10⁵).

- Tomato: versions of large maps share their nodes (#252–#254).
  A map of more than 64 entries turns into a persistent B+ tree the first
  time a new version is made from it: `m + [k: v]`, `m - [k: _]`, a merge.
  From then on, putting, replacing and removing a key cost O(log n) instead
  of a copy of the whole map, and old versions keep their entries.
  - **What stays as it was.** A map that is only built and read stays the
    standard B-tree. That covers a builder, a `reduce`, a literal, and a
    version of a small map. Building and reading therefore cost what they
    did. The first version of a large map costs the copy it did before; the
    tree is built full from the ordered entries, and the map turns in place,
    so it and its later versions share the nodes.
  - **Tree.** Up to 16 keys and values per node, inline. A lookup scans a
    node from the left: one comparison per key for small integers,
    three-way for other keys. The collector counts node memory exactly,
    shared nodes once, and visits a shared node once per collection.
  - **Merges.** A much smaller part is inserted into the larger one; parts
    of comparable size are merged in one ordered pass. The left key word
    stays.
  - `OKKAMA_MAPS=btree` turns it off.
  - This is the revision decided on 2026-11-10. The first cut turned maps
    persistent as they grew, which made builds 9–11% slower and raised the
    peak memory of packing unordered string-keyed maps by 35–50%; both
    costs are gone.

  Persistence stand, same binary both ways (M2 Max, 2 processes):
  - **Writes:** −98.3% on geometric mean. A version put on a shared map
    takes 0.85 µs at n = 10³ (standard: 13.2 µs) and 0.79 µs at 10⁵
    (standard: 2.5 ms). Merging two equal maps is −44…−56%.
  - **Every version kept** at 10⁵: 4.1 ms → 0.9 µs per version, and
    353 → 23 MB.
  - **No change:** building in `reduce` (−0.1…+0.5%), reads (−0.1%), and
    small maps made and dropped (±0).
  - **One cost:** merging two equal maps of 10⁵ entries peaks at 106 MB
    instead of 97.

  t/ family `persistence`: chains of puts and removals, branching
  versions, merges of every relative size with float keys (the left key
  word stays), sizes across the 64-entry turn, in both modes and under GC
  stress.

- Tomato: a chain of `+` on strings no longer copies the string at every
  step (#255).
  - **Buffer.** A string of 256 bytes or more made by `+` starts a chain.
    The next `+` puts both parts into a text buffer twice the size. From
    then on, a version that ends at the buffer's high end appends in place,
    and one that starts at its low end prepends in place.
  - **When it copies instead.** A chain moves to a buffer twice the size
    only when the part added is at most half the other. `s + s`, a version
    made from an older one, and short strings are copied, as before.
  - **Reads unchanged.** A version is a three-word string: its first byte's
    address and the buffer. So every string operation still reads one
    contiguous text, and machine code still reads the header alone.
  - `OKKAMA_STRINGS=flat` turns it off.
  - A native prototype (`okkama-persistent/examples/sbench`) also measured
    a rope of 1 KB chunks. It appends at 80–186 ns per piece against 5–9 ns
    for the buffer, and reads twice as slow wherever a string must be one
    text. It wins only on branches of huge texts.

  Persistence stand, same binary both ways, 2 processes:
  - **Appends.** Building a string one `+` at a time costs 20–48 ns per
    piece of 1–13 bytes at every n (flat: 0.8 µs at n = 16 000, 3.5 µs at
    100 000). Pieces of 128 bytes cost 41–122 ns. Prepending costs the
    same.
  - **Every version kept** at 100 000: 3.6 µs → 112 ns per version, and
    1 166 → 15 MB.
  - **No change:** branches, `s + s` and short strings (49.1 vs 48.7 ns,
    4 processes).
  - **Reads:** `length`, slices, `find`, `split`, `==`, `less`,
    `characters` and `replace` on strings built by `+` move by −0.7% on
    geometric mean.

  t/ family `persistence`: strings appended, prepended and alternated
  0–4 097 times, in 1-, 2- and 4-byte, combining and 600-byte pieces, with
  every version kept and branches. They are checked against `repeat()` by
  equality, order, map keys, `length`, `slice`, `find`, `find_last`,
  `replace`, `split`, `trim` and `chomp`, also under GC stress.

### Fixed

- Release gate: it no longer runs on binaries built from another tree
  (#333). Its build volumes are shared by every gate run, and the tree was
  copied in with its files' times, so a tree edited before another one was
  gated looked older than that tree's artifacts: cargo reused them, and the
  OCS adapter's cache of "built" per source hash then kept the stale binary
  for good (conformance of `removed_at` failed on every engine while the
  t/ suite on the release build passed). `tools/gate/stamp_sources.py` gives
  each source the time a gate first saw its present content and drops the
  adapter's cache when anything changed.
- Release gate: a gate run from a tree older than #333 no longer leaves
  the next gate on stale binaries (#334). Such a run builds into the shared
  volumes without stamping, and the next gate took its newer artifacts for
  its own. Every gate now seals its record when it ends, failed or not. The
  next one rebuilds everything once when a build output changed after the
  seal, or when there is no seal (a killed gate, a #333 manifest).

- Tomato: maps no longer pile up in memory (#331). A map's entries live in
  Rust memory that the collector did not count, so a program that made many
  maps and few other objects never reached a collection: making 4 000
  versions of a 1 000-key map took 2.3 GB, a put loop of 16 000 keys was
  killed at 8 GB. The heap now counts what its objects own outside their
  cells: pressure since the last collection (a payload as it is made, a
  builder as it grows — O(1) per step —, big integer digits) and, apart from
  it, an estimate of what the live objects own after the sweep, which sets
  the next threshold together with the live cells, so large live maps do not
  make every safepoint collect. A map's estimate is two entries' size per
  entry (a counting allocator measured 1.5–1.95) plus its keys' data, the
  `Rc` shares divided among their owners, computed once per map.
  `--stats` reports the bytes charged and live and the collections they
  triggered. Integer map keys that fit in 64 bits are no longer `BigInt`s:
  making, copying, comparing and freeing them allocates nothing. Persistence
  stand, before → after, n = 1 000 and 16 000: peak RSS 0.5–6.8 GB → 13–23 MB
  on every map-writing scenario; lookups by `int` key −30…−46%, all map reads
  −23.5%, writes −25.6% (put and merge −41…−46%), a `reduce`-built map
  −32%. One scenario costs more: 4 000 versions `base - [k: 0]` thrown away
  at once (+28…40%), which the old heap did not pay because it never freed
  them.

## [0.4.2] — 2026-11-09

0.4.2 is a correctness and infrastructure release. Variants — enums with
payloads, `Maybe`, `Presence` and error enums — keep their payload in place
instead of one array per field (#290): a value with many payload fields is
built up to 14× faster on Tomato. `rat` becomes a map key type,
heterogeneous literals need an explicit `any` boundary, and
`string.less` compares lexicographically (breaking). Anonymous actions now
behave as the Book says: a captured successor is used when the closure is
called or handed on (#322), a bound action carries its receiver (#324), a
captured name cannot be rebound (#321), and an anonymous action does not
recurse through its `let` (#318). Every engine prints the same uncaught
failure report (#270), and `okkama check` also reports errors found while
lowering (#317). The std drops 102 settlement wrappers around single
awaits and hides its cleanup helpers (#264), which makes an HTTP/1 exchange
up to 17% faster on Tomato. New tooling: the t/ suite (44 757 self-checking
assertions on five engine configurations in the gate), micro-benchmarks for
50 language constructs and std actions, an `.rpm` package and a 15-minute
release gate. The current Sparrow runtime is now called Tomato, and the
bundled SQLite is updated for CVE-2026-119375 (#330).

### Added

- Micro-benchmarks (#244), next to the ladder in `okkama-docs/benchmarks/micro`:
  29 programs of one language construct each (numeric categories,
  comparisons, strings, constructors plain, generic and with defaults,
  successors, method and role calls, closures, array and map literals,
  indexing and `+`, `map`/`filter`/`reduce`, an in-place `reduce` build,
  `match`, `try`/`catch`, `destroy`) and 11 of one std action (JSON, base64,
  hex, SHA-256, regex, UTF-8, split, replace, `Sorted`, `ParsedInt`). Each
  times N repetitions in-process after a warm-up; `run.py` reports net ns/op
  over the empty loop on Tomato, the IR engine and the JVM, checks that the
  engines agree on a checksum, and flags changes beyond the noise band
  against a saved release; `coverage.py` lists the std modules that have no
  benchmark yet (12 of 473 have one).

- The t/ suite (#245): self-checking Okkama programs that print TAP —
  hand-written basics, operators and language features (`t/base`, `t/op`,
  `t/lang`) and generated families (`tools/t/gen.py`: strings, collections,
  nesting, control, structures, value-object keys, casts, lexical forms,
  enums, …) whose expected values come from a Python oracle, not from
  running Okkama. 44 757 checks in 125 files; every configuration (ir,
  sparrow, jvm, ir-passes-off, ir-gc-stress) must print the same stream.
  `tools/t/run.py` runs it (`--cage` locally), and it is a mandatory step of
  the release gate. It found #294–#310; checks blocked by an open issue
  are held back by name (#263 now).
- Packages: an `.rpm` for Linux next to the `.deb` (#313), built by
  `tools/package.sh --installer` from the same tree with `rpmbuild`
  (`GPL-3.0-only`, `Requires: glibc >= 2.35`, a nightly version written with
  `~`), with its `.sha256`, in releases and nightlies. CI installs it on
  Fedora 41 and runs the smoke programs. The binaries need glibc 2.35, so
  the RPM targets Fedora 36+, RHEL 10 and openSUSE Tumbleweed; RHEL 8/9 need
  an older-glibc build (noted in #313).
- `rat` is a map key type (#296): `%rat:V`, rat-key literals, indexing,
  `has()`, `keys()`/`values()`, `+`/`-` and generic maps work on every
  engine. A key is the reduced value, so `rat(1, 2)`, `rat(2, 4)` and `2 / 4`
  are one key, and keys sort by value. Numeric categories stay apart:
  `%rat:int` takes no `int` key. A missing rat key reads `Map key not found:
  1/2` on Sparrow and the IR engine (it printed a debug form or failed). The
  specification (8.8), the Book (EN/RU), the Bible (ch. 8) and the LLM
  context say so. Conformance: case `L05.map.rat-keys`.

### Changed

- std API: cleanup and settlement helpers are no longer public (#264, wave
  D). Twelve that nothing constructs any more are removed —
  `DigestSettlement`, `HttpResolutionCleanup`, `HttpObservationSettlement`,
  `Http2InputSettlement`, `Http1LeaseSettlement`, both `HttpProxySettlement`s,
  `DnsAnswerCleanup`, `DnsNameCleanup`, `StreamReadCleanup`,
  `TcpConnectCleanup`, `TlsTaskCleanup` — and 49 that are used only inside
  their own module are `hidden` (the `Sqlite*`, `Http1*`, `Http2*`,
  `HttpClient*`, `Form*`, `Event*`, `Imap*`, `Pop*`, `TcpRace*` guards and
  the others). Five that other std modules import stay public:
  `HttpAcquisitionCleanup`, `WebSocketOutputSettlement`,
  `WebSocketOpeningCleanup`, `RedirectResponseCleanup`, `StreamWriteCleanup`.
  A program that took one of the removed or hidden names now fails to
  import it; nothing in the repository did. Unused `FutureGroup` imports
  left behind are gone.

- std: `Http1BodyReading.bytes` awaits its read directly (#264, wave B). Its
  `Http1BodyOperationCleanup` watched a group with one child awaited at once,
  which structured await already cancels and settles. Wave B also tried
  turning the remaining per-operation guards into `async destroy` guards and
  stopped there: an `async destroy` costs more than `defer await
  guard.close()` (243 against 130 ns per call on Tomato, 1 101 against 889 on
  the IR engine), and as the server's run guard it delayed every Tomato
  server run by about 0.8 s (#328). The guards keep their deferred close.

- std: 33 more single-child settlement wrappers are gone (#264, wave A of the
  second part). Each read, connect, accept, TLS handshake, read and shutdown,
  DNS lookup, HTTP/2 server and session step and WebSocket output step built a
  `FutureGroup`, a settlement object and a deferred `await close()` around one
  future it awaited at once; under structured await (#147) a cancelled task
  cancels and settles the future it awaits, so these are plain `await`s now
  (`net/stream`, `net/tcp`, `net/tls`, `net/dns`, `http/http2_server`,
  `http/http2_session`, `http/server`, `http/websocket_session`,
  `http/internal/websocket_output`, `http/transport_observation`,
  `http/robots`, `http/digest`, `http/endpoint`). Left as they are: groups
  with several children, and 11 places that await a memoized future other
  tasks may share (a frame or header reading, the HTTP/2 preface, a stored
  ticket, a cached operation), where a group cancels it for everyone and
  structured await would not; they need their own lifecycle review. No
  public name changes: the settlement objects stay until the visibility wave.
  New OCS case `L11.tcp.cancelled-read-keeps-data`. Docker, 4 CPUs, median
  of 10 alternating runs: an HTTP/1 loopback load of 150 requests takes 17%
  less on Tomato (1 744 → 1 446 ms) and 2% less on the IR engine, with ~400
  fewer Rust allocations per request; 200 TCP connections × 50 round trips
  take 6.6% less on Tomato and 1.2% less on the IR engine (−51 allocations
  per round trip there).

- The Sparrow core is now called Tomato: the current Sparrow runtime (crate `sparrow-core`, binary `sparrow`) in the docs, the Book and benchmark reports; entries below still say "Sparrow core".

- std: a single await no longer needs a `FutureGroup` and a settlement
  object (#264, first part). With structured await (#147), cancelling a task
  already cancels the future it awaits and waits for it, so 68 places in 25
  `http/` modules that started one future in a group, deferred an
  `await settlement.close()` and awaited the future at once now just await
  it: `let exchange = await waiting;` instead of a group, a settlement
  object, a deferred close and `group.start`. That is two objects and a
  deferred await fewer per occurrence on every HTTP/1, HTTP/2, WebSocket,
  form, proxy, XML-RPC and SSE exchange. Six settlement objects that nothing
  uses any more are removed (`HttpConversationSettlement`,
  `HttpRetrySettlement`, `RouteSettlement`, `XmlRpcSettlement`,
  `Http2OutputSettlement`, `Http2SendingSettlement`). Groups with several
  children, races and timeouts stay.

- Release gate: about 15 minutes instead of 30–40. Its optimized Rust tests
  build with a new cargo profile `gate` (release optimizations, no fat LTO,
  16 codegen units): the step took 20.6 minutes, of which 28 seconds were
  tests and the rest was a full LTO link of each of ~90 test binaries. The
  release binaries the gate builds keep fat LTO, and conformance, std and
  the t/ suite run on them. The informative conformance run on the previous
  VM (`sparrow-origin`) is no longer part of the gate.

- Heterogeneous collection literals need an explicit `any` boundary (#315,
  owner's option 2): `let a = [1, "two"];`, `let b = [1, 2.0];` and
  `let m = ["x": 1, "y": "two"];` are compile-time errors at the literal —
  "Array elements have incompatible types int and string; declare an explicit
  @any boundary to allow heterogeneous values", and for maps "Map values have
  incompatible types int and string; declare an explicit %string:any
  boundary …". The compiler used to infer `@any`/`%K:any`, which the Book,
  the spec and `COLL.LITERAL-IDENTITY` ruled out. Accepted where the expected
  type has `any` elements: a typed binding (`let a is @any = [1, "two"];`), a
  declared parameter or result, and nested positions under one
  (`@@any`, `%string:@any`); an untyped local is not a boundary, and an
  `any` element is not a collection boundary (`let x is @any = [[1, "a"]];`
  is rejected). Homogeneous literals, `[[1], []]` (#297) and boxing at
  explicit boundaries are unchanged. Impact audit with `okkama check`: std
  (537 files), examples (8), the Bible examples (77), the Book's checkable
  examples (171) and the generated t/ files (82) — no change; the only
  programs that relied on the inferred `any` were tests of that rule itself
  and one JVM test that passed an untyped mixed local to an `@any` parameter:
  2 conformance cases, 2 compiler tests, one JVM test and one t/ check,
  rewritten.
  Conformance: `L05.literal.heterogeneous-boundaries` and five
  `…-rejected` cases; spec 6.2/6.6.2, Book 9 and 31 (EN/RU), Bible 4.5.
- A fenced raw string keeps every character between its delimiters,
  carriage returns included (#310): ```` ```a<CR><LF>b``` ```` is `a\r\nb`
  (length 4) and ```` ```a<CR>b``` ```` is `a\rb`. The lexer dropped every CR
  (D-030, "as in Go"), while the specification and the Book said every
  character is kept; the owner superseded D-030 for raw strings. A CR between
  tokens is still whitespace, and nothing normalizes line endings. Conformance
  case `L01.lex.crlf.raw-string-keeps-cr` replaces
  `L01.lex.crlf.raw-string-discards-cr`; DEF-006 is withdrawn. Lexing a
  3.5 MB raw literal is about 35 % faster (median of 10, LF, CRLF and mixed
  endings alike): the per-character filter is gone.
- **Breaking:** `string.less(other)` and `string.less_or_equal(other)`
  compare lexicographically by Unicode code point, the order of
  `string.order()` and `ordering()`. They compared lengths, so code that
  mixed the two orders — a binary search with `less` over an array sorted by
  `ordering()` — was silently wrong (#281). Compare lengths with `length()`.
  Conformance: contract VAL.STRING-ORDER, case `L02.string.order-consistent`
  (prefixes, equal strings, the empty string, no case folding, code points
  past the BMP, agreement with `order()` on every pair, the binary search).
- Variants — enums with payloads, `Maybe`, `Presence` and error enums — have
  a representation of their own (#290). OIR gains the variant type and
  `variant.new`, `variant.tag`, `variant.get` and `variant.of`; each case is
  an object holding only its own payload, so a value is one allocation, and
  building or reading one no longer depends on the fields of the other
  cases. Before, a variant was one object with a one-element array per
  payload field of every case. Sparrow (bytecode version 13: a variant table,
  four instructions, `catch … variant`), the IR engine and the JVM (an
  abstract class per variant, a subclass per case) store a value as the
  object of its case; the Sparrow verifier rejects a case or a field outside
  the layout, and reading the payload of an inactive case traps. Sparrow,
  10 M steps that build and match a value: `value`/`pair` 1.46 → 0.53 s and
  30 M → 0 arrays; a 13-case variant 7.58 → 0.64 s and 260 M → 0 arrays.
  Conformance case `L05.variants.case-layouts`; the Sparrow Book documents
  the instructions.

### Fixed

- Compiler: a bound action (`later.count` without a call) carries the
  obligation of its successor receiver, like a closure since #322 (#324).
  Creating it used the receiver at once, so `let read = later.count; 0;` hid
  an unused successor. The receiver's `Take` now only adapts the type: the
  action value carries the obligation, a call uses it, and passing,
  returning or storing it transfers it. A direct call `later.count()` and
  successor chains such as `c.inc().inc().value()` use the receiver at once,
  as before. An action value that leaves its scope unused is reported with
  the successor it carries: `"later" is carried by action value "read",
  which can leave scope without being called, returned, passed or stored`.

- Compiler: rebinding a captured name inside an anonymous action is an error,
  as the Book always said (#321). `let bump = () is int { counter =
  counter.bumped(); counter.count(); };` was accepted and rebound a copy that
  lived for one call (`bump()` twice printed `2 2`, `counter` stayed 1). It
  now fails at the rebind: `Cannot rebind captured variable "counter" inside
  an anonymous action: captured bindings are snapshots; return the successor
  instead`. The check is by binding identity: the action's parameters and
  locals, including ones that shadow a captured name, stay rebindable, and a
  nested action cannot rebind what it captured from the enclosing one.

- Compiler: a successor captured by an anonymous action is used when the
  closure is (#322). `let later = c.bumped(); let show = () is int {
  later.count(); }; show();` was rejected (`binding "later" can leave scope
  without consumption`) because the flow check did not follow captures. A closure now carries the obligations of the successors its body
  uses on every normal path (spec 11.1; found by a second, silent pass over
  the body, run only when a capture holds one), transitively through
  captured closures. Creating it and binding it to locals or aliases keep
  them; calling it uses them; passing it as an argument, returning it and
  storing it in an array, map, `Maybe` or field transfer them. A closure
  that is never used is still an error, now naming it and the successor it
  carries (the message is quoted under #324). A body that uses the capture on
  one branch only does not carry it. Bound actions follow in #324.

- Parser: `async` in front of an anonymous action says what is wrong (#323).
  `let later = async () is int { 1; };` read as a call of a name `async`
  and failed at `is` with `Expect ";" after let declaration`. It now fails
  at `async`: `Anonymous actions cannot be async; declare a named async
  action instead.` The check needs the anonymous action's signature
  (`(…)` followed by `is`), so `async()`, `async(1)` and `receiver.async()`
  stay calls of an action labelled `async`; nothing else in the grammar
  changes, and a recovering parse (editors) reports the one error and goes
  on.

- Conformance: `L11.tls.cancelled-read-keeps-data` no longer fails on a
  loaded machine (#312). The `tls-late-echo` fixture sent `late!` 0.8 s after
  the handshake; when the client took longer than that to reach its timed
  read (a dozen cases sharing two CPUs; one failing run took 50 s), that
  read got the data instead of timing out,
  the last read waited for a record already taken, and the fixture's socket
  timeout closed the connection, which the client saw as `TLS peer truncated
  input`. Not an engine race. A pause counted from a byte the client sends
  before its timed read did not help either (342 failures in 1000): the
  client can be slow between that byte and the read as well. The fixture now stays silent
  until the client's byte, which the client sends after both interrupted
  reads, so the record arrives after them at any speed. In Docker (2 CPUs,
  12 cases at once) the case failed 506 of 1000 times before and 0 of 1000
  after.

- Sparrow core: a failed file operation reports the same message as on the
  IR engine and the JVM (#319). Opening a missing file gave
  `FileSystemFailure.detailed("not_found", "No such file or directory (os
  error 2)")` on the core and `… "Cannot open file")` elsewhere; the core's
  file providers now use the phrase of the operation (open, read, write,
  seek, truncate, lock, the directory and path operations, temporary files),
  with the reason in the code (`not_found`, `permission_denied`, …), and a
  file opened lazily by a read says "Cannot open file" like the others.
  Conformance `L10.fs.missing-file-message`.

- `okkama check` reports every compile-time error, also those that only
  lowering finds (#317): a chain of generic specializations that never ends
  (polymorphic recursion, H-15), recursion that cannot complete, constructs
  IR lowering does not support yet, and an internal error in lowering. They
  passed `check` with exit 0 and failed only at `okkama run` or `build`.
  After a clean analysis `check` now lowers the program, without the OIR
  passes, and verifies the IR: 59 sample programs check in 1.56 s instead of
  0.66 s (about 26 ms each instead of 11). `okkama lint` and the language
  server keep the analysis-only path, for editor latency.
- IR engine: reading length-prefixed records from a large byte buffer is
  linear again (#280). The `runtime/bytes` natives behind `ByteRange`
  (`integer`, `text`, `decimal`, `equal`) and `ByteSearch` converted the
  whole source array to bytes on every call, so `PgInput.data_rows`, which
  reads one 4-byte length per DataRow, cost the size of the buffer per row:
  draining 10⁶ PostgreSQL rows took 78 s on the IR engine against 0.18 s on
  the core. They now read only the range (or, for a search and a join, the
  rest from the start offset). 20 000 records in one buffer: 16.0 s → 0.36 s
  on the IR engine; the core is unchanged.

- Conformance: the std inventory (`contracts/stdlib.json`) is current again
  and cannot go stale (#282). Regenerated from `std/`: 32 new `STD.*`
  contracts for modules that existed but were missing (`STD.CELL`,
  `STD.JSON`, `STD.DB.POSTGRES`, the crypto and digest modules, …; 28
  mandatory, now coverage gaps until cases observe them) and 4 removed for
  modules that no longer exist (`STD.JSON.PARSE/READ/VALUE/WRITE`; their six
  cases now map to `STD.JSON`). `std/json.ok` declared `module local/json`
  although it is imported as `"json"`; it is `module json` now.
  `tools/inventory_std.py --check` fails on a stale file, the release gate
  runs it, and `conformance/CONTRIBUTING.md` says to regenerate the file in
  the change that adds, removes or renames a std module.

- Diagnostics: `reduce` from an untyped `[]` or `[:]` says what to write
  (#295, also #267). `(0..3).reduce([]) -> acc, i { acc + [i * i]; }` gave
  "Reduce accumulator must be [], got @int", as if `[]` were a type the block
  had to return; it now reads "Reduce starts from [], which has no element
  type, and its block gives @int: start from @int() or declare the result
  type (let name is @int = …)", at the initial value; for `[:]` it suggests
  the declared map type. Inference is unchanged.
- Diagnostics: an ambiguous overloaded call names the argument types and the
  tied candidates (#273), as the Book promises (§18.3, rule 5): "Ambiguous
  call of action "joined" on object "Pairing" with (int, int): joined(int,
  any) and joined(any, int) fit equally well"; the same for roles and for
  constructors. Resolution is unchanged; the candidates are recomputed only
  on the error path.
- Uncaught failures: every engine prints the report of the Sparrow core,
  byte for byte (#270) — the failure, its secondary cleanup failures and its
  causes (`Caused by:`), the place with its source line, and the Okkama
  stack. The IR engine left out the causes; the JVM printed only the first
  line. A shared renderer walks the failure graph (cycles print
  `[failure #N already shown]`, at most 64 failures); a native failure is
  `NativeFailure: message` with `code`, `domain` and `operation` on all
  three (the IR engine and the JVM said `NativeError`, the core gave no
  details), and the core no longer reports "program has no NativeFailure"
  for a native failure in a program that never names the type. On the JVM,
  `okkama.rt.Failure` keeps the JVM stack from where it is created; each
  method's LineNumberTable numbers its source places and `okkama-debug.tsv`
  (next to the classes, ~2% of a jar) maps them back to files, lines and
  columns, so the stack shows Okkama frames only, outlined `$part` methods
  merged into their function, and `await` adds the awaiting task's frames.
  The success path is unchanged; a throw on the JVM now costs about as much
  as on the core (a loop of 500 000 throws twelve calls deep: 0.27 → 0.48 s;
  the core takes 0.47 s). The JVM keeps at most 1 024 frames and says so
  when older ones are missing; `OKKAMA_TRACE=off` leaves the place and the
  stack out on every engine. Tests compare the full report of eight
  programs across the engines (`tests/traces`).

- Constructors: the first `self` value inside a `map`, `filter` or `reduce`
  block, a nested block or one branch of an `if` no longer crashes lowering
  with "definition does not dominate" (#279). The early object is built
  once, just before the constructor statement that holds that first use, so
  it dominates the rest of the constructor; fields bound after it are set
  with `obj.init` on every path, which also lifts the "field assignment
  after `self` escaped" limitation for fields bound in branches. Bound
  fields, `$pending` (#271), identity and cyclic equality (#278) are kept;
  a constructor that never uses `self` as a value still builds its object
  at the end. Conformance `L04.invariant.early-self-in-blocks` and
  `invariant.escaped-self-in-block-failed-constructor`; Bible 12 (EN/RU).

- Equality: a `float` inside a composite compares numerically, as scalar `==`
  does (#314). `[-0.0] == [0.0]`, `Point(x: -0.0) == Point(x: 0.0)`,
  `[Reading.value(-0.0)] == [Reading.value(0.0)]` and map values with `-0.0`
  were `false` because deep equality compared float bits on the IR engine and
  the Sparrow core and went through `Double.equals` on the JVM; `contains`,
  `index_of`, array `-` and `Atomic.compare_and_replace` now agree with `==`,
  and the core and the IR engine no longer disagree on `[-0.0, 2.0] - [0.0]`.
  Stored values keep their sign. On the JVM, `==` over floats, lists, maps
  and `any` and the generated `equals`/`hashCode` of objects go through
  `Rt.equal`/`Rt.hash`: scalars in place, nested lists and maps on a pair
  stack instead of Java recursion, one hash for `-0.0` and `0.0`. Scalar
  array elements and map values now compare in place on the core and the
  JVM, and a float array `-` uses keys: on the core 1000-float array `==`
  takes 72% fewer instructions, float `-` 94% fewer and map `==` 21% fewer;
  on the JVM array `==` is 22% faster, `-` 26% and map `==` 81%; other
  comparison paths are unchanged (within 0.5% of instructions). Conformance
  `L02.equality.signed-zero-composite`; spec 8.4, Book 8.5 (EN/RU), OIR-1.
- Roles: `contains` and `index_of` on a `@Role` take an implementer, wrapped
  with `role.wrap` as an action parameter takes it (#299):
  `shapes.contains(Square(side: 2))` was rejected with "Cannot pass Square to
  builtin action". As decided, a role wraps an implementer only where it is
  already the expected type — typed bindings, fields, parameters, results,
  `Maybe<Role>` and `find()` fallbacks, branches with a declared role type —
  and `role == implementer` and branches with no declared type stay rejected.
  Conformance: `L04.roles.contextual-wrap`, `roles.compare-implementer-rejected`,
  `roles.branches-no-common-role`; Book 22.1 and Bible 14.3 (EN/RU).
- Inference: a generic enum case no longer passes its uninferred `T` as the
  expected type of a payload (#304), so `Maybe.some(loop { last 42; })`,
  `Maybe.some(Maybe.some(42) else 0)`, `Maybe.some(xs.reduce(0) -> …)` and
  `Slot.full(…)` with such payloads compile; `T` comes from the payload and
  every payload is then checked against the solved specialization. Explicit
  and contextual specializations still guide the payloads; real conflicts
  read `cannot be both int and string`. Conformance case
  `L05.variants.inferred-payloads`.
- Inference: an untagged `[]` or `[:]` takes the collection type of its
  siblings, of the other branch or the other operand, at any depth and in
  either order (#297): `[[1], []]` and `[[], [1]]` are `@@int` (they were
  `@any`), `["a": [1], "b": []]` is `%string:@int`, `[[1]] == [[]]` and
  `if c { [[]]; } else { [[2, 3]]; }` type-check. The value is retagged at
  no cost: `retag`/`map.retag` (OIR) and `move` (Sparrow) now accept a
  source that differs from the target only by `never` parts. Concrete
  differences still need `any` (`[[1], ["s"]]`). Conformance case
  `L05.literal.empty-collections`.
- Lifetimes: a resource bound in an `if`, `match`, `try` or `catch` branch
  is destroyed when the branch ends, the last `let` included, unless the
  branch's value is used (#308). A branch passed its last value (a `let` or
  an unused expression) to the enclosing scope even as a statement, so
  `if true { let a = Res(); let b = Res(); }` destroyed `a` at once and `b`
  only at the end of the action — out of order, and after resources its
  `destroy` needed could be closed. A value that is used (`let r = if … {
  Res(); } else { Res(); };`) still moves out. Same on every engine;
  conformance case `L07.destroy.branch-scope` (constant and dynamic
  conditions, nested blocks, match, try, a throw, a kept value).
- `try?` recovers from operands whose paths throw (#307). A throwing branch
  selected by a literal condition no longer erases the type of the other
  branch: `try? (if true { throw E.a; } else { 2; }) else 7` is `7` (it was
  rejected with "Optional fallback requires Maybe<T>"). An operand with no
  successful path takes `T` from its `Maybe<T>` boundary or its fallback;
  with neither, an inference error replaces the silent poison that ended in
  "internal compiler error: unreachable expression reached lowering". A caught
  error leaves `none`, so `try?` no longer diverges with its operand (`try!`
  still does), and a compact choice with a literal condition diverges only
  when its selected branch does, as lowering already assumed. Conformance case
  `L07.try-mark.diverging-operand`; Book 14.5.
- `contains` and `index_of` work on arrays of enums with payloads —
  `@Maybe<T>`, `@Presence<T>`, user enums, generic or not (#300). They use
  the deep equality of array `==` and `-`: the case, then the payload. A
  `±0.0` payload is the one corner where that differs from the variant's own
  `==` (#314). A builtin missing on a collection names its full type
  (`Type "@any" has no builtin action "contains"`, not `"array"`).
  Conformance case `L05.variants.search`.
- `text()` of an error enum writes string payloads as Okkama string literals
  (#306): quotes, backslashes, `\n`, `\t`, `\r` and other control characters
  (`\u{1b}`) are escaped, printable Unicode is kept, nested error enums
  follow the same rules. `Ferr.text("a \"q\"\n")` printed a bare quote and a
  line break, so one payload could look like two arguments and an uncaught
  report could span lines. One shared lowering helper does it for every
  engine; the Book (14.2) gives the rules. Conformance case
  `L07.error-enum.text-escaping`.
- Sparrow core: a map lookup with `else` on a `float` key failed JIT
  verification (`arg has type f64, expected i64`): the key went to the
  runtime helper as a float register instead of its word (#301). The other
  helper calls were checked for the same mistake; none takes a float.
  Conformance case `L05.map.float-key-fallback`.
- Parser: a statement `match` and `try … catch` take one optional `;`, like
  `if` and `loop` (#302); the formatter keeps the chosen spelling (it refused
  to format such files before). `last if a { 1; } else { 2; };` leaves the
  loop with the `if` expression instead of reading `a` as a condition; `last`
  now parses its value like `return` and `throw` (#303). Compile time of the
  t/ nesting and control files is unchanged (median of 10: 0.247 → 0.246 s).
- Diagnostics: a positional call that only a field-shorthand constructor
  could take now says so before generic inference and before the arguments
  are checked (#311): `Box(5)` for `Box(:v)` reads `Constructor of "Box"
  takes named arguments only: write Box(v: …)` instead of `Cannot infer
  generic parameter "T"`, and `let b is Box<int> = Box(5)` no longer reports
  a mismatch with `Box<int>`. Positional overloads, variadic constructors and
  real inference failures are unchanged; compile time is unchanged (median of
  10 over constructor-heavy t/ files: 0.153 → 0.154 s).
- A boolean choice or `if` with a literal condition whose selected branch is
  an untagged `[]` or `[:]` (`(false ?? [1] !! []) == []`) no longer stops
  the compiler with invalid IR (#298). The lowered value takes the analyzed
  type of the whole expression (retagging the empty collection), for literal
  and variable conditions alike; a literal condition still emits only the
  selected branch. Conformance case `L05.choice.empty-collections`; compile
  time of branch-heavy t/ files is unchanged (median of 10: 0.386 → 0.388 s).
- Packages: the publish job downloads only the package artifacts
  (`okkama-*`). Since 0.4.1 the release gate uploads its report as an
  artifact too, and `gh release create dist/*` failed on that directory, so
  neither the v0.4.1 release nor the nightly was published.
- CI: the Miri job (the IR heap and cycle collector, #43) never finished:
  its tests built chains of up to a million nodes, which Miri interprets for
  hours, and every push to develop cancelled the run. Under Miri the tests
  take a thousandth of the nodes and the collector's threshold is 64; the
  job is a workflow of its own (`miri.yml`) with a 30-minute limit, run when
  the runtime core changes, every night and by hand.

### Security

- SQLite: the bundled C SQLite is the one of `libsqlite3-sys` 0.39.1 instead
  of 0.35.0, which carried CVE-2026-119375 (RUSTSEC-2026-0459, severity 6.8;
  `cargo audit` failed CI) (#330). `rusqlite` goes from 0.37 to 0.41 in the
  IR engine's runtime, Tomato and the previous VM; two API changes followed
  (`Error::Utf8Error` has two fields, `Statement::columns()` is an
  iterator).

### Documentation

- The Book no longer promises recursive anonymous actions (#318). A `let`
  binding becomes visible only after its initializer is checked, so an
  anonymous action cannot call itself through the `let` that holds it (the
  compiler always rejected that as an undefined action); recursion goes
  through named object actions. Book 18.5 EN/RU and spec 9.2 say so, and
  OCS pins it: recursive `let`, parenthesized and typed forms and a later
  local are rejected, a shadowing `let` reaches the outer binding.

- `int(...)` keeps arbitrary precision (#309): casts of `int`, `byte` and
  `rat` sources are exact at any size (a `rat` truncates toward zero); only a
  `float` source is checked against the signed-64 range. The specification
  (6.6.1) and the Book (5.1.1, EN/RU) said every source was range-checked;
  the engines never did. Conformance case `L02.cast.int-arbitrary-precision`.
- `byte` no longer mixes with other numbers in the documents either (#294,
  decision #230): the Book (5.3, 8.1, 8.4, the builtin rules; EN/RU), the
  specification (8.3, 8.4, ranges, 8.7) and the LLM context said that
  arithmetic and ordering accept `byte` with `int`/`rat`/`float`, that the
  ordering operators are broader than equality, and that a `byte` is an array
  index and a range bound. The compiler rejects all of these; the documents
  now say so: `byte op byte` gives `int` (`/` gives `rat`), conversions are
  explicit (`b.int()`), and indexes and range bounds are `int`.

## [0.4.1] — 2026-11-09

0.4.1 completes the language proof of concept and the first hardening
roadmap. The language gains `async destroy`, module constants (`const`),
operator roles (`+ - * / %` and unary `-` on objects through the std
`operators` module), structured `await`, `Cell<T>`, value objects as map
keys, checked generic map keys, default parameters, string and array
builtins, `else if` expressions and postfix conditions on `return` and
`throw`. `more`/`more_or_equal` became `greater`/`greater_or_equal`, and
`bool.string()` prints `true`/`false`. Hardening:01 is done: budgets on every
engine, bounded verification, decoding and region walks, constant-time RSA,
linear compilation of very large functions, and a containerized release gate
over five engine configurations. `config/ini` is the first std module
rewritten in Okkama. The benchmarks now also measure steady state. Tail
calls and closures no longer pay for a `destroy` elsewhere in the program
(#285, #292).

### Added

- Benchmarks: steady state is measured (#236). `run.py --steady N` runs every
  configuration once more, and the program repeats its work N times in one
  process (an Okkama program gets N as its first argument, a reference port
  as `BENCH_REPEAT=N`; the ladder first read it through `os/environment`,
  which brought a `destroy` into every measured program and made 09-closures
  6× slower on the JVM, #292), timing each repetition with its own
  monotonic clock (`iteration <ns>` on stderr; stdout must still match the
  cold runs). The ladder's Okkama programs repeat through a `Repeat` object
  (`10-app` through a loop in its async `main`). The Python, Perl and Ruby
  ports are unchanged; `steady/repeat.{py,pl,rb}` drive them. Results carry
  the first repetition and the median of the second half for each pair.
  `export.py` writes `steady.csv` and a REPORT.md section, and the HTML
  report has a "steady state" table. On `02-calls` the JVM's warm-up shows:
  cold 0.201 s, first repetition 0.121 s, steady 0.075 s. The ladder
  programs changed (sha256 of inputs), so a release report needs a new
  baseline. Docs: `okkama-docs/benchmarks/README.md`, LLM guide §6
  ([#236](https://github.com/Okkama-lang/okkama/issues/236)).

- Language: operator roles (#215). The std module `operators` declares
  `Adding<T, R>` (`plus`), `Subtracting<T, R>` (`minus`), `Multiplying<T, R>`
  (`times`), `Dividing<T, R>` (`divided`), `Remaindering<T, R>` (`remainder`)
  and `Negating<R>` (`negated`). An object that names one of them in `does`
  can be an operand of `+ - * / %` or of unary `-`: `a + b` calls
  `a.plus(b)`, chosen by the type of `b` among the role instances the object
  declares; `< <= > >=` call `Comparing.order`. Roles are nominal — an action
  named `plus` without `does Adding<…>` does not make `+` work (`Operator +
  cannot be applied to Money and Money: Money does not do Adding`). The checker rewrites the operator into an
  ordinary call, so no engine changes. `BigInt` does all six and `Comparing`;
  `Duration` does `Adding`, `Subtracting`, `Negating`; `Instant` and
  `MonotonicInstant` add or subtract a `Duration` and subtract each other.
  The runtime helpers of `async/timeout.Before` now pick an overload by
  argument type (`deadline.minus(now)` is the `Duration` one), with OCS
  `L08.timeout.before-and-within`.
  OCS contract `OBJ.OPERATOR-ROLES` with `L04.operators.*` and
  `L09.time.operators`, std contract `STD.OPERATORS`; Book §22.3, spec §12.2,
  LLM context, BigInt guide (EN/RU)
  ([#215](https://github.com/Okkama-lang/okkama/issues/215)).

- Language: `async destroy { … }` (#154). The block may await; it is awaited
  where its owner's scope ends — normal end, `return`, `last`, a failure or a
  cancellation — in reverse construction order, and a cancellation that
  arrives meanwhile waits for it and reaches the task's next await. An object
  with an async destroy, or one holding it in a field, an array or a map, can
  be owned only in async code: constructing it in a synchronous body is a
  compile error (`Conn has an async destroy; own it in an async action`); an
  engine that meets one in a synchronous scope through a role value reports a
  failure. In async functions of a program with an async destroy, scope exits
  lower to `region.settle` / `region.settle_unwind` (OIR, and Sparrow
  instructions 138/139, SPB format 11; the core re-enters the instruction
  while each destroy runs, the IR engine and the JVM await it in place);
  sparrow-origin reports it unsupported. OCS contract `LIFE.ASYNC-DESTROY`
  with five `L07.destroy.async-*` cases; Book §20.1.1, spec §11.5.1, grammar,
  async guide §7.2, LLM context, Sparrow book (EN/RU)
  ([#154](https://github.com/Okkama-lang/okkama/issues/154)).

- Language: module constants (#153). `const NAME = value;` (optionally
  `is Type`) at module scope names a value the compiler computes from
  literals, payload-free enum cases, `rat(n, d)`, casts, operators, other
  constants (any declaration order) and arrays and maps of such values, with
  the semantics of the running program (a big integer stays exact, `1 / 2` is
  a `rat`); a call, a constructor, an object or a local is an error, and so is
  a failing computation (`1 % 0`) or a cycle. Constants are public (`take
  LANG`, `settings.LANG`) unless `hidden const`; upper-case names work. A
  scalar is inlined where it is used; an array or a map is a module global
  built once per run by an init function and shared: IR `global gN`, Sparrow
  `global.get` (SPB format 10: the program lists its globals), a static field
  of the JVM main class set in `<clinit>`; sparrow-origin reports it
  unsupported (#14). OCS `L06.const.*` and contract `MOD.CONST`; Book §26.3.2,
  spec §5.1.2, grammar, LLM context, Sparrow book (also `str.fn`), VS Code
  highlighting (EN/RU) ([#153](https://github.com/Okkama-lang/okkama/issues/153)).

- Language: generic map keys are checked (#242). A type parameter used as a
  map key — `%T:V` in a field, a signature or a body, or a literal `[item: 1]`
  keyed by a `T` — takes only key types: `Index<@int>` is a compile error
  `Generic parameter "T" for object "Index" is a map key: Map key type @int
  is not a scalar key type`, also through a parameter passed on
  (`Wrap<U> { has inner is Index<U>; }`). The check runs once all bodies are
  typed, so declaration order does not matter. The core and the JVM refuse a
  non-key value under a key parameter at run time instead of comparing it by
  identity. New std `KeyedSet<T>` (`collections/set`) and
  `KeyedFrequencies<T>` (`collections/frequencies`): map-backed, O(log n)
  membership and counting, traversal in key order. OCS contract
  `GEN.KEY-PARAMS` with `L05.generic.key-param-values` and three rejected
  forms; Book §8.2, spec §6.5, LLM context (EN/RU)
  ([#242](https://github.com/Okkama-lang/okkama/issues/242)).

- Language: string builtins (#210) — `contains`, `starts_with`, `ends_with`,
  `find` and `find_last` (a `Maybe<int>` code point index; an empty part is
  found at the start, respectively the end), `trim_start`, `trim_end`,
  `lower` and `upper` (full Unicode case mapping without a locale: `"ß"` →
  `"SS"`, a final sigma → `ς`) and `repeat(count)` (a negative count or a
  result over 1 GiB is a runtime error). Array builtins (#211) — `contains`
  and `index_of` (equality as `==`; element types `==` rejects are rejected),
  `reversed`, `take(count)` and `drop(count)` (at most `count`; a negative
  count is an error); they are loops in lowering, so every engine runs them
  unchanged. `char` becomes usable (#231): `c.code()`, `c.string()` and
  `string(c)`, `char(code)` and `code.char()` (a Unicode scalar value, else a
  runtime error), and `text.characters()`, the `@char` of a string. The new
  string functions are one Sparrow instruction, `str.fn` (opcode 86, the
  function as an operand), on the core; sparrow-origin reports it as
  unsupported (#14). OCS `L02.string.search`, `L02.string.case-and-repeat`,
  `L02.char.code-round-trip`, `L05.array.search-and-shape` and their invalid
  forms; `L02.char.string-cast` now expects the text. Book chapters 6 and 10,
  spec §6.6/§6.6.1, LSP completion (EN/RU)
  ([#210](https://github.com/Okkama-lang/okkama/issues/210),
  [#211](https://github.com/Okkama-lang/okkama/issues/211),
  [#231](https://github.com/Okkama-lang/okkama/issues/231)).

- Language: `else if` chains in an `if` expression (#257): `let size = if n
  > 5 { "large" } else if n > 2 { "medium" } else { "small" };`, as an
  argument or a value anywhere. Every link has its `else` and all branches
  one type; a chain was a syntax error outside statement position. OCS
  `L03.if.expression-else-if` now expects the value (it expected the
  rejection); Book §11.6, spec §8.11, grammar `if_expr` (EN/RU)
  ([#257](https://github.com/Okkama-lang/okkama/issues/257)).

- Language: a postfix condition on `return` and `throw` (#258): `return x if
  found;`, `return if done;` in a void action, `throw Empty.list if
  items.size() == 0;`. The condition is evaluated first and the value only
  when it holds, as for `last value if`. Right after the keyword, `if c;` is
  the bare form, while `return if a { 1; } else { 2; };` still returns an
  `if` expression. OCS `L03.return.postfix-if`; Book §12.7, spec, grammar
  (EN/RU); `okkama fmt` keeps the form
  ([#258](https://github.com/Okkama-lang/okkama/issues/258)).

- Diagnostics (#256): `while` and `do … while`, compound assignments (`+=`,
  `-=`, `<<=`, …), `++`/`--`, `break` and `continue` name what Okkama writes
  instead (`loop` with `last if`, a new name, `reduce` or a successor, `last`,
  `next`) instead of "Expect expression" or "Undefined variable"
  ([#256](https://github.com/Okkama-lang/okkama/issues/256)).

- Language: default values for trailing parameters of object actions and
  constructors (#149): `greet(name is string, mark is string = "!", times is
  int = 1)`. A call may leave them out positionally from the end or by name;
  each left-out value is the declared expression, evaluated at that call in
  the declaring module (the caller's locals and `self` are not visible), and
  its errors are reported once, at the declaration. A parameter after a
  defaulted one needs a default; variadic actions, role signatures, natives
  and enum payloads cannot have any. Overload selection treats a left-out
  parameter as neutral. OCS `L03.args.default-values`; Book §11.4 (EN/RU);
  `okkama fmt` prints the defaults ([#149](https://github.com/Okkama-lang/okkama/issues/149)).

- Language: an anonymous action's declared result (`(job is Job) is int {
  … }`) fixes its type and supplies generic arguments, so
  `SortedBy(origin: jobs, key: (job is Job) is int { job.priority(); })` needs
  no `SortedBy<Job,int>` at the binding (#214). The checker already did this;
  a test now pins it, and `collections/ordering`'s documentation no longer
  asks for the annotation ([#214](https://github.com/Okkama-lang/okkama/issues/214)).

- Language: `any`, `all` and `find` with early exit (#150), in the block
  syntax of `map`/`filter`/`reduce`: `orders.any() -> order { order.overdue();
  }`, `items.all() -> x { … }`, `users.find() -> user { … }` (a `Maybe<T>`).
  The loop leaves at the first decisive item — later items are not visited —
  and an empty source gives `false`, `true` and `Maybe.none`; `any`/`all`
  work on maps with `key, value`. Lowering reuses the value-mode loop of `for`
  with a `last`-like exit, so every engine runs it unchanged. OCS
  `L05.functional.early-exit`; Book (EN/RU); LSP completion
  ([#150](https://github.com/Okkama-lang/okkama/issues/150)).

- Language: `test.throws(Type) { … }` (#216) asserts that a block throws a
  `Type` and yields the caught error: `let refused = test.throws(Refused) {
  Gate().check(0); };`. It is parsed as the `try` it means — the block, a
  panic that fails the test when nothing was thrown, and `catch e is Type`
  yielding `e` — so checking and every engine treat it as one; `okkama fmt`
  keeps the written form. 64 std assertions of the form
  `test.ok(try { …; false; } catch e is T { true; })` in 28 modules now read
  `test.throws(T) { …; };`; the ones that match an enum case keep their `try`.
  Book §14 (EN/RU) ([#216](https://github.com/Okkama-lang/okkama/issues/216)).

- std `cell`: `Cell<T>`, the mutable value of synchronous code (#152) —
  `Cell(value)`, `value()`, `replace(value)`, no `close()`. The compiler keeps
  a cell in synchronous code: an async action cannot create, receive or use
  one, and a field cannot hold one (`@Cell<T>` and other containers included),
  so every operation is whole with respect to tasks; a sync action using a
  cell may be called from async code. `Atomic` stays for state shared between
  tasks. Thirteen local accumulators in std (`diff`, `db/postgres`,
  `db/postgres/wire`) moved from `Atomic` with `defer close()` to `Cell`; the
  four that live in async actions stay `Atomic`, as the new check requires.
  Book §19.1 (EN/RU) ([#152](https://github.com/Okkama-lang/okkama/issues/152)).

- JVM: `--max-steps` and `--max-memory` (#237), so every budget now works on
  every engine with the same reports. Steps are counted alike on the IR
  engine, the core and the JVM — a function entry and a branch back to the
  same or an earlier block — and a test checks the exact count on all three.
  The JVM counts them in generated code (`okkama.rt.Rt.step`) emitted only
  when a step limit is requested: without one the program classes are
  byte-for-byte the same as before, and with one the ladder's 02-calls and
  07-objects run within noise of the unlimited run. The
  memory budget is the Java heap (`-Xmx`, which includes the runtime's own
  objects) and the bound of every thread stack; running out of either is the
  core's `Execution budget exhausted: memory`. Running out stops the JVM at
  once: `catch` does not see it and cleanup does not run, as on the core.
  `okkama build --target jvm --budgeted` writes classes that count steps; the
  limit comes from `java -Dokkama.steps=N` (no property, no limit), and
  `-Xmx` with `-Dokkama.memory=N` gives any JAR the memory report
  ([#237](https://github.com/Okkama-lang/okkama/issues/237)).

- Language: exponent literals are floats (#57): `1e5`, `1.5e-3`, `2E+10`,
  `1_000e1_0` — `e` or `E`, an optional sign, digits that `_` may separate,
  with or without a fraction; an exponent never makes an `int`. The value is
  the nearest binary64, and a literal must be one: `1e400` (not finite) and a
  literal that is not zero but would round to `0.0` (`1e-400`, also
  `0.000…1` with hundreds of zeros) are compile errors; subnormals such as
  `4.9e-324` are kept. The lexer error of #45 is gone. The grammar, spec §4.2,
  the Book (EN/RU), the LLM context and the VS Code highlighting follow;
  `okkama fmt` keeps the spelling. OCS: `L01.lex.float.exponent` runs the forms
  on every engine and `L01.lex.float.exponent-out-of-range` (was
  `exponent-rejected`) rejects `1e400`
  ([#57](https://github.com/Okkama-lang/okkama/issues/57)).

- Language: value objects are map keys (#212). An object whose fields are all
  scalars (`byte` and `rat` included), enums or such objects, with no `destroy`
  and no capabilities, can key a map: `%Card:int`. Objects are immutable, so a
  key compares by its fields exactly like `==` — `Card(10, Suit.hearts)` built
  twice is one key — and `keys()` orders object keys field by field in
  declaration order, identically on the IR engine, the core and the JVM (maps
  are ordered, so the structural identity is an order, not a hash). A type
  that cannot be a key is named with its reason, also through nested objects
  and generic arguments (`Map key type Outer cannot be a key: field "inner"
  (Tagged): field "tags" is @string`); a key type in a field declaration is
  checked once every object's fields are known. OCS: `L05.map.object-key` now
  runs object keys (it asserted the old refusal) and
  `L05.map.resource-key-rejected` rejects a `destroy` object. Book (EN/RU),
  spec §6.3/§8.8 and the LLM context follow. A map keyed by a type parameter
  is still checked only at run time (#242)
  ([#212](https://github.com/Okkama-lang/okkama/issues/212)).

- Language: names before one type share it in every parameter list, as they
  already do in field declarations — `full(separator, suffix is string)`,
  `Person(given, family is string, age is int)`, enum case payloads
  `declined(id, line is int)`, role signatures, natives and anonymous actions
  `(a, b is int) is int { … }`. A group cannot be variadic ("give the
  variadic parameter its own type"). `okkama fmt` keeps the grouping the
  author wrote. Two OCS cases run the forms on every engine and reject a
  variadic group ([#232](https://github.com/Okkama-lang/okkama/issues/232)).

- LSP: every syntax error at once (H-24). The editor's check parses in a
  recovering mode (`syntax::parse_recovering`): after an error in a statement
  it resumes after that statement, after an error in a declaration at the
  next one, and an unindented line inside an unclosed block counts as the
  next declaration, so a missing `}` costs one declaration instead of the
  rest of the file. Up to 50 errors are reported, lexical and syntax errors
  together, with codes (`lexical`, `syntax`) separate from the text, and the
  outline shows the declarations that parsed. A declaration with an error is
  left out of the tree, so nothing damaged reaches analysis; the CLI keeps
  the strict parse that stops at the first error. Tests cover two
  independent errors, statement errors in one body, a missing and a stray
  `}`, the cap, and 500 damaged copies of the all-syntax file
  ([#47](https://github.com/Okkama-lang/okkama/issues/47)).

- Benchmarks, method (H-31): the runner (`okkama-docs/benchmarks/run.py`)
  builds every program first, warms each configuration up once and then runs
  all samples in a shuffled order (the seed is recorded), so drift does not
  bias the last configurations. Results carry the raw samples with their
  order, median, extremes, quartiles, σ and the interquartile range relative
  to the median; versions (`okkama --version`, rustc, JDK, interpreters),
  build parameters (release profile, RUSTFLAGS, the pinned toolchain, JVM
  flags), sha256 of every program's sources and of the binaries, and timer
  bounds. `sparrow-core-compile` measures compile+run in one process next to
  the prebuilt `sparrow-core`, and the start-up cost (`00-hello`) of each
  configuration is reported. Reference interpreters older than the current
  stable line (here Python 3.9, Ruby 2.6) are listed and the report says so.
  The report shows each time's spread and the start-up line; steady-state
  timing is #236 ([#54](https://github.com/Okkama-lang/okkama/issues/54)).

- Sparrow core, profiling (H-32, O01): `--stats` attributes allocations —
  each inline allocation site in machine code counts its allocations and
  bytes (`alloc site Point.moved:3 obj.new Point`), and the runtime counts
  its own by kind (objects by type, strings, arrays, byte arrays, closures,
  big integers, payloads, async frames) — and reports the time spent
  collecting and the run's wall time, so machine-code time is the run less
  compile and collection time. `tools/profile/ab.py` compares two core
  binaries on one workload: shuffled runs, identical output required,
  median and interquartile range, peak memory and the `--stats`
  differences, with a verdict (faster beyond the spread, memory within 5 %)
  and a JSON record of commit, hashes, seed and settings
  ([#55](https://github.com/Okkama-lang/okkama/issues/55)).

- Execution budgets on the IR engine and the JVM: `okkama run --engine ir`
  takes `--max-steps`, `--max-memory`, `--max-output` and `--timeout` with
  the Sparrow core's reports and exit status — steps are function entries
  and backward branches, memory what the allocator holds beyond the start
  of the run, output the bytes of stdout and stderr; running out is not a
  failure any handler catches, and a run blocked in a native is stopped a
  second after its timeout. `--engine jvm` takes `--max-output` and
  `--timeout`: `java` runs as a child whose output passes through counters
  and which is killed with the same report; steps and memory there wait for
  #237. A test runs every budget on ir and sparrow, and output and timeout on
  the JVM, expecting identical reports
  ([#71](https://github.com/Okkama-lang/okkama/issues/71)).

- Compiler, OIR pass `fold` (H-36): `int.add`, `int.sub`, `int.mul`,
  `int.mod` by a nonzero constant, `int.neg` and integer comparisons of
  constants become constants, computed with the language's exact `int`:
  `9223372036854775807 + 1` is the big integer every engine would promote
  to. Nothing that can fail is folded (`7 % 0` stays and fails at run
  time), nor word-level bitwise operations, and a result longer than 1024
  digits stays a computation. It runs after `tail-calls`, before `hoist`;
  the gate's run with the passes off checks it like every pass
  ([#56](https://github.com/Okkama-lang/okkama/issues/56)).

- Language: `+` and `-` on arrays and maps. `a + b + c` concatenates arrays
  (or merges maps, the rightmost value winning a repeated key); `a - b`
  removes from an array every element equal to an element of `b` (or from a
  map every key of `b`). Both operands must have exactly the same type —
  `@int + @@int` is a compile error — and an untagged `[]`/`[:]` takes the
  other's. A chain is one operation: `a + b + c` and `a + (b + c)` lower to
  one OIR instruction (`array.concat`, `map.merge`; `array.difference`,
  `map.difference` for `(a - b) - c`), and every engine allocates the result
  once for the sum of the parts. New SPB instructions `arr.concat`,
  `arr.diff`, `map.merge`, `map.diff` (96–99) with verifier rules; the IR
  engine, the JVM backend (`Rt.concat/difference/merge/without`), the
  Sparrow core and the previous VM implement them; seven OCS cases
  ([#145](https://github.com/Okkama-lang/okkama/issues/145)).

- Sparrow core, debugging (H-21): a wrong result can be narrowed to one
  compiled function without rebuilding. `SPARROW_CORE_UNOPTIMIZED=symbols`
  compiles the chosen functions (`*`: all) without Cranelift's passes and
  `SPARROW_CORE_PLAIN=symbols` without the core's inline fast paths (those
  instructions take the shared slow path); bisecting the list finds the
  function, and `SPARROW_CORE_DUMP=symbols` prints its CLIF before the passes
  (with the helpers and functions it calls by name) and its machine code.
  `--stats` adds the compile time and machine-code size of each function and
  their totals ([#44](https://github.com/Okkama-lang/okkama/issues/44)).

- Docs: the trust model is back in the repository (`docs/security-model.md`,
  H-01): for source, bytecode on the Sparrow core, programs, packages and
  embedding it says what is guaranteed, what is not (each with its open
  issue) and how to run untrusted input today
  ([#37](https://github.com/Okkama-lang/okkama/issues/37)).

- Tools: `tools/gen/okgen.py` generates well-defined programs from a seed
  (BigInt promotion, strings, arrays, objects, a role, closures, try/catch,
  bounded recursion), runs them on the IR engine, the Sparrow core and the
  JVM, minimizes a disagreement by delta debugging over the statements of
  `main` and keeps seed, program, minimized program and every engine's
  output. `tools/gen/mutants.sh` seeds one defect per engine in a scratch
  copy and checks that the generator finds and minimizes it: with 30 seeds
  the IR defect is found by 2 programs, the core's by 6 and the JVM's by 8,
  each minimized to one statement
  ([#35](https://github.com/Okkama-lang/okkama/issues/35)).

- Docs: the Sparrow Book (`docs/SparrowBook/SparrowBook.md`, Russian
  `SparrowBook-RU.md`) — a textbook of Sparrow assembly: the file layout,
  types, registers, edges, objects and roles, arrays and maps, calls and
  closures, failures and handlers, regions, async functions, tests, what the
  verifier guarantees and how the core runs it, and a reference of all 121
  instructions generated from `okkama-sparrow`. `build.py --check`
  assembles, verifies and runs the ten examples and compares their output
  with the book.

- Sparrow core, embedding: native permissions by group — `Limits::natives`
  lists the groups a program may use (`Fs`, `Net`, `Process`, `Env`, `Clock`,
  `Random`, `Terminal`; `None`, the CLIs' default, allows all; pure natives and
  stdout/stderr are always allowed). A native outside them fails the program
  ("Native … needs the Clock permission"), and process workers need
  `Process`. A panic inside a native provider no longer aborts the host: it
  stops the run with "internal error in native …", and the runtime refuses
  further runs; a fresh one works. `run_worker` is marked as the CLIs'
  worker entry, not an embedding API. No cost without restrictions
  ([#31](https://github.com/Okkama-lang/okkama/issues/31)).

- Compiler: an independent check of Sparrow register allocation (H-10). The
  core trusts the allocation for its stack maps, and the SPB verifier checks
  only that registers are written before they are read. The check follows
  each register's definite value through the original function — reads,
  parallel block-parameter writes on edges, unwind edges from every point of
  a protected block — in debug builds and with `OKKAMA_CHECK_REGISTERS=1`.
  It passes on every function of the repository's 1509 programs and catches a
  live value overwritten, a value an unwind handler needs overwritten, and
  block parameters written in the wrong order
  ([#30](https://github.com/Okkama-lang/okkama/issues/30)).

- Compiler: phase contracts (`docs/phases.md`) — what the lexer, parser,
  analysis, lowering, IR passes, both code generators and SPB loading take,
  guarantee and are checked by. `okkama ir --passes LIST` and
  `--after PASS` print the IR before or between passes. Tests show that every
  public consumer of OIR (both code generators, `execute`, `run_tests`)
  rejects a corrupted module, and that failures in short-circuit operands,
  `throw`, closures and region cleanup point at their source operation with
  every pass selection ([#36](https://github.com/Okkama-lang/okkama/issues/36)).

- Compiler: `OKKAMA_IR_PASSES=none|all|tail-calls,hoist,regions,jumps,undef`
  selects the IR passes. Every engine runs the passed OIR, so engine
  comparisons cannot see a pass that changes meaning; the release gate now
  also runs the IR conformance suite with the passes off, and a test checks
  that programs (i64 edges, BigInt promotion, division by zero, failures with
  cleanup order, deep tail recursion) print the same under every selection
  and that a deliberately wrong pass (`sabotage-int-add`) is caught
  ([#29](https://github.com/Okkama-lang/okkama/issues/29)).

- Sparrow core: runtime helpers called from machine code are described once
  (H-06): each entry names the helper's Rust signature, which is checked at
  compile time — a helper with another parameter or result type, or another
  arity, does not compile — the Cranelift signature is derived from it, and
  its effects (allocates, collects, re-enters machine code, may fail) are
  listed in `jit::HELPERS`. `--stats` counts calls of every helper, and a
  test runs programs that reach all 28. A panic in a helper aborts with its
  message at the `extern "C"` boundary; turning it into a failure status
  would cost every helper call. No cost: ±0.2% instructions
  ([#23](https://github.com/Okkama-lang/okkama/issues/23)).

- Sparrow core: collector stress mode, `SPARROW_CORE_GC_STRESS=1` — every
  safepoint collects and reclaimed cells are poisoned, so a value kept alive
  by mistake fails at once. Exceptional edges are tested under it: the
  audit's handler-liveness program and variants (an allocating callee, a
  failing instruction that overwrites its operand, nested calls) keep the old
  register value, and a source program with handlers, cleanup regions and
  nested failing calls prints what the IR engine prints. The core needed no
  fix; with stack-map roots disabled the stressed tests fail
  ([#22](https://github.com/Okkama-lang/okkama/issues/22)).

- Sparrow core: execution budgets for untrusted programs and services.
  `okkama exec`, `okkama run --engine sparrow` and `sparrow run` take
  `--max-steps N` (function entries and loop iterations), `--max-memory SIZE`
  (memory the process holds beyond the start of the run: heap, BigInt,
  strings, collections; it also bounds the machine stack), `--max-output SIZE`
  and `--timeout SECONDS` (also while awaiting); embedders set
  `sparrow_core::budget::Limits`, including an interrupt flag. Running out
  exits 1 with `Execution budget exhausted: steps|memory|output` or
  `Execution interrupted`; `catch` does not see it and a later run in the same
  process starts from the base memory. Machine code polls only when a budget
  is set: unbudgeted runs are unchanged (±0.1% instructions); with a step
  budget, +7–15%. IR/JVM: [#71](https://github.com/Okkama-lang/okkama/issues/71);
  native operations and per-runtime memory:
  [#72](https://github.com/Okkama-lang/okkama/issues/72)
  ([#21](https://github.com/Okkama-lang/okkama/issues/21)).

- Blade: `blade build` and `blade run`. Every setting is in `blade.toml`:
  `[build] entry/target/output` (sparrow or jvm; default
  `target/<name>.spb`) and `[run] engine/args/env` (sparrow, ir or jvm;
  `blade run -- ARGS` appends arguments). `run` builds only when sources,
  `blade.toml` or `blade.lock` are newer than the output and returns the
  program's exit status; both refuse a project whose dependencies are not
  installed. `blade new` writes the sections with their defaults
  ([#68](https://github.com/Okkama-lang/okkama/issues/68)).

### Changed

- std: `config/ini` is written in Okkama (#13, first module). The parser and
  the writer no longer use natives; `runtime/ini` and its 17 natives are gone
  from the IR engine, the Sparrow core and the JVM (ABI IDs 242–258 retired).
  The public API and the behaviour are unchanged. A differential test against
  the native codec, run on 3 000 generated documents and 2 000 emissions,
  found no difference. 220 of the native results, 10 per failure class and
  30 valid documents, stay as OCS `L09.ini.native-equivalence`, which passes
  on all three engines. Parsing is two passes: lines classified on their own,
  then the document rules in line order, with duplicates found by sorting.
  On 10 × 1 000 entries it takes 15 ms on the core instead of 3.3 s, 344 ms
  on the IR engine instead of 4.8 s, and 38 ms on the JVM instead of 117 ms.
  The old time went into copying the parsed document on every entry read and
  into the O(n²) duplicate check of `IniSection`, which now sorts as well.
  Rendering is slower than the native writer: 37 ms instead of 4 on the core,
  203 instead of 9 on the IR engine, 36 instead of 8 on the JVM. Benchmark:
  `okkama-docs/benchmarks/ini/bench.ok`; guide: `docs/std/ini-guide.md`
  ([#13](https://github.com/Okkama-lang/okkama/issues/13)).

- Language: overloads may differ in their results (#215). Two actions with
  the same name and arity are compatible when their parameter types differ;
  their result types no longer have to match (`plus(int) is Duration` beside
  `plus(Duration) is Instant`). Calls that the parameter types cannot tell
  apart are still rejected. A role may also appear in `does` more than once
  with different type arguments (`does Subtracting<Duration, Instant>,
  Subtracting<Instant, Duration>`); the same instance twice is an error. OCS
  `L03.overloads.results-differ-by-parameter-types` replaces
  `overloads.incompatible-returns`; Book §11 rule 8, spec §11.8 (EN/RU)
  ([#215](https://github.com/Okkama-lang/okkama/issues/215)).

- Std: `BigInt` arithmetic is operators (#215). The expression objects
  `BigSum`, `BigDifference`, `BigProduct`, `BigQuotient`, `BigRemainder`,
  `BigGcd`, `BigLcm` and `BigPower` are removed: write `a + b`, `a - b`,
  `a * b`, `a / b` (truncates toward zero), `a % b` (sign of the dividend),
  `-a`, and the actions `a.gcd(b)`, `a.lcm(b)`, `a.power(exponent)` and
  `a.power(exponent, maximum_bits)`. The errors (`BigDivisionByZero`,
  `InvalidBigExponent`, `InvalidBigPowerLimit`, `BigPowerLimitExceeded`) are
  unchanged and are thrown by the call. Std modules and OCS cases that used
  the objects are rewritten ([#215](https://github.com/Okkama-lang/okkama/issues/215)).

- Language: the builtin comparisons `more` and `more_or_equal` are renamed
  `greater` and `greater_or_equal` (#284), the pair to `less` that `Order`
  already uses (`less, equal, greater`): `3.greater(1)`,
  `2.greater_or_equal(2)`. The old names are gone, with no alias. LSP
  completion, OCS `VAL.NUMERIC-METHODS`, Book §10 (EN/RU), spec, LLM context
  and OASM follow ([#284](https://github.com/Okkama-lang/okkama/issues/284)).

- Async: await is structured (#147). Cancelling a task cancels the future it
  awaits — a lazy future its `await` started, a spawned task, a runtime
  request — unless another task also awaits it, and the task resumes with
  `Cancelled` only after that future has settled, deferred async cleanup
  included. Before, a spawned task survived the cancellation of its only
  awaiter, and on the IR engine and the JVM the awaiter resumed while the
  awaited future was still cleaning up; the IR engine could even crash
  (`a resumed task is suspended`) when that cleanup awaited. One rule on the
  IR engine, the Sparrow core and the JVM; OCS contract
  `ASYNC.STRUCTURED-AWAIT` with `L08.cancel.awaited-cleanup-settles`,
  `.awaited-spawned` and `.shared-awaited-survives`; scheduler tests; Book
  §31.5, spec §18, async guide §4.6, LLM context (EN/RU)
  ([#147](https://github.com/Okkama-lang/okkama/issues/147)).

- Language: `bool.string()` (and `string(flag)`, `@string(..., flag)`) is
  `"true"` or `"false"`, no longer the `"1"`/`"0"` inherited from the Perl
  implementation; map keys in error messages read the same way, on every
  engine. No std module printed a boolean; OCS cases that did now
  expect the words. Book §5.1.1 and chapter 10, spec §6.6/§6.6.1, LLM context,
  LSP completion (EN/RU) ([#262](https://github.com/Okkama-lang/okkama/issues/262)).

- JVM: the runtime (`okkama.rt`) is built for Java 22 as one source tree
  (the FFM natives in `src22` joined the rest), so the JVM engine needs JDK
  22+ — which the FFM natives already required in practice. `okkama run
  --engine jvm` with an older `java` stops with a message instead of an
  `UnsupportedClassVersionError`, and `okkama env` says the `java` is too
  old. The Java 8 workarounds are gone: `Process.pid()` and TLS ALPN are
  called directly, `repeat` uses `String.repeat`. Generated classes keep
  class-file version 52.

- Language: `int.pow(int)` is exact (#228): `(2).pow(100)` is
  `1267650600228229401496703205376`, not `1.2676506002282294e+30`. A negative
  exponent of an `int` is an error ("a rat base takes a negative one"); new
  `rat.pow(int)` is the exact rational, and a negative exponent inverts it
  (`(2.rat()).pow(-3)` is `1/8`); `float.pow(float)` is unchanged. The static
  type cannot depend on the exponent's sign, so the issue's "a negative
  exponent gives a rat" became `rat.pow`. Lowering raises by squaring with
  the exact `int`/`rat` products every engine already has. OCS
  `L02.int.pow-exact`; Book chapter 10 (EN/RU)
  ([#228](https://github.com/Okkama-lang/okkama/issues/228)).

- `db/postgres`: a query is one round trip. Bind, Execute without a row limit
  and Sync go out together and the server streams the whole answer; the row
  reader decodes it `batch` rows at a time as it is read from the socket (TCP
  flow control bounds the buffer), instead of asking for each page with
  Execute+Flush and settling the portal with a second Sync. A reader closed
  early leaves the rest of the answer to be read and discarded by the next
  operation on the connection. An implicit commit's failure (a deferred
  constraint in autocommit) is still reported by the query it belongs to.
  Docker arm64, 500 lookups against psycopg2: a prepared point query 114 →
  68 µs (psycopg2 73 µs), a statement lookup 114 → 75 µs, streamed scans
  18–20% faster, the rest unchanged. A new live-server check
  (`okkama-docs/examples/std-v4/db-postgres-stream-check.ok`) covers paging,
  page boundaries, early close, failures mid-stream and in parsing, COPY
  refusal, transactions with a reader closed early, rollback and the implicit
  commit failure, on the core and the IR engine
  ([#11](https://github.com/Okkama-lang/okkama/issues/11)).

- Compiler: building an array or map with `reduce` is linear (#243). When the
  block uses its accumulator only as its value — alone, or as the left end of
  `acc + ...` — the accumulator lives in a builder (the one `map` and `filter`
  already use on every engine): `acc + [x]` appends in place, amortized O(1),
  instead of copying everything gathered so far; a map accumulator grows the
  same way from `[:]` by literal entries. Nothing else can hold an
  intermediate accumulator, so results are unchanged; any other use of `acc`
  (a read, a call, a capture, a merge with a map value) keeps the copy.
  Building n integers, before → after: n = 100000 takes 8.5 s → 0.16 s on the
  core, 44 s → 0.25 s on the IR engine, 2.9 s → 0.28 s on the JVM; n = 10^6
  now takes 0.18 / 0.67 / 0.35 s. OCS `L05.reduce.accumulator-in-place`
  checks both paths on every engine; the Book (EN/RU) describes the rule
  ([#243](https://github.com/Okkama-lang/okkama/issues/243)).

### Security

- RSA private operations are constant-time and blinded on every Rust engine:
  key generation, PSS and PKCS#1 v1.5 signing and OAEP decryption run in
  aws-lc (`aws-lc-rs` 1.18.2) instead of the `rsa` crate, which has no fix for
  the Marvin timing attack (RUSTSEC-2023-0071). Signature checks of `crypto/rsa`
  and X.509 go through aws-lc's own RSA verification, so certificates keep
  what the JDK accepts: SHA-224, PSS with any salt and the default SHA-1
  parameters, keys from 1024 to 16384 bits. The `rsa` crate and its advisory
  exception are gone (`cargo audit --deny warnings` passes with no
  exceptions). Generated keys and PSS/OAEP randomness now come from aws-lc's
  CSPRNG: the `entropy` arguments of `crypto/rsa` stay for the API but no
  longer make these outputs reproducible. Imported PKCS#8 private keys must
  be 2048 to 8192 bits (a smaller one is InvalidCryptoInput). Every
  operation got faster (2048-bit key on the core, M2 Max): PSS verification
  239 → 75 µs, OAEP decryption 5.5 → 3.5 ms, PKCS#1 v1.5 signing 4.6 → 3.3 ms,
  PSS signing 4.2 → 3.8 ms. OpenSSL vectors cover SHA-384/512 signatures,
  OAEP-SHA384 and the X.509 legacy forms
  ([#70](https://github.com/Okkama-lang/okkama/issues/70)).

### Fixed

- Sparrow core: a TLS read that completed and was then cancelled before its
  result reached the program lost the plaintext it had taken (the core's
  part of the abandoned-read fix below; `L11.tls.cancelled-read-keeps-data`
  failed on CI). The read's result now puts undelivered bytes back in front
  of the plaintext buffer when it is dropped unpublished.

- JVM: splitting a large function no longer panics (`unwind targets take a
  failure`, #305). When the moved part of a function over the method limit
  held the handler of its own root — a `try` handler is dominated by the
  block that enters the `try` — the remaining call kept an unwind edge into
  the moved code, which the renumbering turned into the entry block. The
  call now keeps its handler only when the handler stays outside. Exposed in
  0.4.1 by block merging (#292); found by the generated t/ suite (#245).

- Gate: the `ir-passes-off` and `ir-gc-stress` conformance runs get four
  times the case budgets. Without the IR passes tail calls are real calls,
  and `L03.recursion.tail-constant-stack` (10^7 of them in the adapter's
  debug build) timed out on the CI runner.

- IR: closures paid region tracking in any program with a `destroy` (#292).
  Lowering judges plainness per type and treats every function value as
  possibly owning a resource, since a closure's captures are not in its
  type. So in a program that merely reads an environment variable
  (`os/environment` imports `fs/directory`), every `fn.closure` was
  tracked, every function parameter adopted, and every call of a composed
  closure entered and left a region. `benchmarks/09-closures` with that
  import ran 2× slower on the IR engine, 1.5× on the Sparrow core and 6× on
  the JVM. The `regions` pass now recomputes plainness over the finished
  module: an object is plain without a `destroy` and with plain fields, a
  role when only plain objects do it, a function value when no closure
  captures a non-plain value. It drops `adopt`/`track`/`transfer`/`keep` of
  plain values before removing empty regions. The `jumps` pass now runs
  after `undef`, and it also merges a block into its single predecessor, so
  the scope blocks of removed regions no longer cost a jump each. The pass
  order is `regions, tail-calls, fold, hoist, undef, jumps`. 09-closures
  with `os/environment` now runs as fast as without it on every engine.
  Tests in `lowering_ownership.rs`, including a closure that captures a
  resource and stays tracked; LLM guide and phases.md updated
  ([#292](https://github.com/Okkama-lang/okkama/issues/292)).

- IR engine and JVM: a TLS read abandoned by a timeout or a cancellation
  could lose the record it received (#12 follow-up). The abandoned read's
  worker kept waiting on the socket, and what it got was put back into the
  plaintext buffer only by the completion on the main thread, after the
  reader lock was free. A next read that took the lock first found the
  buffer empty, read on, and met the end of the stream: `TlsFailure`
  `invalid_data`. Under the gate's load it failed
  `L11.tls.cancelled-read-keeps-data` once (IR engine, passes off). The
  worker now puts what it received into the buffer under the reader lock,
  and a live read takes it from there. The Sparrow core reads in the task
  itself and was not affected.

- IR: a self tail call stayed a call in any program with a `destroy`
  anywhere, even in an imported std module (#285). Lowering then opens a
  region in every scope, and the `tail-calls` pass, which ran first, saw the
  empty `region.leave` after the call and gave up; the `regions` pass removed
  the region only later. A 3 000 000-step tail recursion that imported
  `os/environment` took 241 MB on the Sparrow core and 1.9 GB on the IR
  engine instead of 10 MB. The passes now run `regions, tail-calls, fold,
  hoist, jumps, undef`, and the tail-position check follows empty
  trampoline blocks the result reaches `ret` through. A call before an owned
  object's destroy is still not a tail call. LLM guide and phases.md updated
  ([#285](https://github.com/Okkama-lang/okkama/issues/285)).

- Sort: a stopped or failing `ordering()` no longer crashes the engine
  (#283). Since #238 a budget that fired in the middle of a sort made the
  remaining comparisons answer `Equal`, and the IR engine answered `Equal`
  after a `Comparing.order()` of the program threw. Both contradict earlier
  answers; Rust's sort may detect that and panic, and on the Sparrow core the
  panic happens inside an intrinsic and aborts the process (seen once in the
  wave-17 gate, `budgets::a_long_sort_stops_for_the_timeout`). The stop now
  leaves the sort by unwinding with a private marker, caught inside the
  intrinsic, and the sort stays Rust's stable sort. Unit tests stop it at
  several fixed comparisons. OCS `L09.compare.failing-order-stops-the-sort`
  ([#283](https://github.com/Okkama-lang/okkama/issues/283)).

- JVM: `==` on objects that refer to each other no longer overflows the
  stack (#278). A constructor that hands its `self` to a collaborator makes a
  cycle; the generated `equals` and `hashCode` recursed around it until
  `StackOverflowError`, while the IR engine and the Sparrow core returned the
  answer. Classes of such objects (those with the hidden `$pending` field,
  #271) now compare through `Obj.cyclicEquals`, which assumes a pair already
  being compared further up the stack equal, as the other engines do, and
  hash through `Obj.cyclicHash`; other classes are unchanged. OCS
  `L04.equality.cyclic-graphs`
  ([#278](https://github.com/Okkama-lang/okkama/issues/278)).

- Objects: an action called on an object whose constructor has not returned
  is rejected on every engine (#271, spec §11.4). A constructor may hand its
  `self` to a collaborator; a call through that reference read fields the
  constructor had not bound yet, and the result depended on the engine: an
  invalid-state error on the IR engine, a `NullPointerException` on the JVM,
  and a segmentation fault on the Sparrow core. Now it is
  `Action "describe" on object "Tree" was called before its construction
  completed`, through a collaborator, a role or a bound action. A direct
  call is rejected before its arguments are evaluated. An object whose
  constructor failed after `self` escaped never completes. Lowering gives
  only objects whose constructor uses `self` as a value a hidden last field
  `$pending` (unbound until the constructor returns) and checks it with the
  new OIR instruction `obj.pending` and trap code `pending` (Sparrow trap
  code 5, SPB format 12); other objects are unchanged. In std this concerns
  `Http2ServerStream` and `MultipartFormPart`. OCS: five
  `L04.invariant.escaped-self-*` cases. Book §18.2 (EN/RU), OIR-1 §16.1,
  Sparrow book ([#271](https://github.com/Okkama-lang/okkama/issues/271)).

- Tests: a successor passed to `test.is` or `test.isnt` is an ordinary
  argument (#275). Passed directly it crashed the compiler (`lowering
  produced invalid IR: … parameter %0 cannot have a successor type`), and
  passed through a binding it did not count as used. The checker now
  consumes the argument as every call argument does. The Book's own example
  `test.is(bottle.open().close(), bottle)` works. OCS
  `L07.test-runner.successor-assertions`
  ([#275](https://github.com/Okkama-lang/okkama/issues/275)).

- Docs: map keys follow decision D-007 everywhere (#274). The spec (§6.3),
  the LLM context and the Book (§5.3, §8.2, §31.1, EN/RU) no longer say that
  `byte` values are map keys; `%byte:V` stays a compile error, as the OCS
  case `L05.map.byte-keys-rejected` requires. Book §31.1 also no longer says
  that objects are not keys: value objects are keys since #212
  ([#274](https://github.com/Okkama-lang/okkama/issues/274)).

- db/postgres: closing a reader early no longer costs the rest of a long
  answer (#240). Since #11 a query streams its whole answer, so a reader
  closed after a few rows of millions left the rest for the next operation to
  read and discard. The session now keeps the backend's `BackendKeyData`.
  Past 8192 discarded rows or 1 MiB, a connection with a cancel route sends a
  CancelRequest over a separate plain TCP connection and waits until the
  server closes it, so the signal reaches the backend before anything new is
  sent. It then drops the short remainder and its `57014`. New public API,
  additive: role `PgCancelRoute`, `PgCancelTcp(endpoint)` (passed by
  `PostgresTcp` and `PostgresTls`) and
  `PgTransport(input, output, origin, cancel)`; the three-argument
  constructor means no route, and the answer is read through as before.
  Checked against PostgreSQL in Docker
  (`okkama-docs/examples/std-v4/db-postgres-cancel-check.ok`): 10⁷ rows
  closed after the first one settle in 18 ms on the core, where reading 10⁶
  through takes 182 ms. The IR engine's drain itself is slow (#280).
  std guide `db-postgres.md`
  ([#240](https://github.com/Okkama-lang/okkama/issues/240)).

- Terminal: input typed after a read was interrupted reaches the next read
  (#12). A terminal read that a timeout or a cancelled task gave up still
  had its blocking `read(2)` waiting on the reader thread, and every later
  read queued another one behind it. The cancelled one took the input and
  kept it, while the new read waited on an empty terminal: the program hung.
  The IR engine and the Sparrow core (`runtime-core`) and the JVM now keep
  one `read(2)` in flight, and its bytes go to whichever read is waiting
  (at most its limit, the rest kept). A pseudo-terminal test
  (`terminal_pty`, Python driver under `okkama-cli/tests/terminal`) covers
  this and the resize stream on all three engines: the first observation
  is the geometry the source opened with, the next waits for a change
  (now said in `terminal/screen`). OCS `L11.tls.cancelled-read-keeps-data`
  with the `tls-late-echo` fixture shows that a TLS read interrupted the
  same two ways loses nothing
  ([#12](https://github.com/Okkama-lang/okkama/issues/12)).

- Runtime: cleanup regions no longer walk a large structure again for every
  value that points into it (#9). A region learns which resources to destroy
  by walking what a value reaches; the walk stopped at objects owned
  elsewhere, but arrays, maps and closures have no owner, so a fresh value
  pointing at 100 000 owned records cost a walk over all of them, on every
  track and every close: a loop that builds such values was quadratic. Arrays,
  maps, closures and `any` boxes are immutable, so what one reaches is at
  most as old as itself: a container whose walk meets no free resource is now
  remembered with the identity counter of that moment and skipped by later
  walks, until a resource at least as old becomes free again (a scope returns
  it), which forgets all of them; a walk through a closing region skips it
  only while every entry of that region is newer. The same rule on the Sparrow
  core (a header bit and a side table, dropped by the collector), the IR
  engine and the JVM (weak side tables); the JVM walk is no longer recursive.
  The #9 probe (40 000 records, 2 000 rounds) on the core: 1.40 s → 0.03 s.
  New benchmark `11-ownership` (100 000 records in an array and a map, 300
  rounds); OCS `L07.ownership.shared-structure-returned` and
  `.shared-structure-loop`
  ([#9](https://github.com/Okkama-lang/okkama/issues/9)).

- IR engine: calls are as fast as before #153 again (#265). The `const`
  globals were built lazily from inside the instruction loop, which called
  the interpreter back from the instruction evaluator; that one call edge
  changed how the whole loop was compiled, and every call-heavy program lost
  8–15% (`fib`, role calls, closures) while executing the same instructions.
  Constants are now built when the engine starts, like the JVM's `<clinit>`
  (an init is pure and reads no other global, so the order is not visible),
  and `global gN` only reads. Two smaller causes went with it: the frame's
  register file is filled by a closure of its own (a second `vec![None; n]`
  had pushed `from_elem` out of line on every call), and awaiting an
  `async destroy` (#154) moved out of the loop into a cold function. PGO
  build against wave 10: calls +0.6%, roles +2.2%, arithmetic −0.6%,
  objects −1.1%, closures +5.6% (PGO compiles that path differently;
  without PGO both versions run the same instructions)
  ([#265](https://github.com/Okkama-lang/okkama/issues/265)).

- Compiler: a `reduce` into an array or a map (#243) whose elements reach a
  `destroy` compiles (#266). It was an internal error (`region.track …:
  builder<Res> has no identities to own`): lowering tracked the builder
  itself, and closed each step keeping it. A builder is never walked, so
  each value pushed onto it is now handed to the scope of the `reduce` (the
  step's regions transfer what they own, that scope adopts what is free),
  and a builder is never tracked, adopted or kept. What the block gathers —
  made there or bound with `let` — lives as long as the result, as with
  `map`. Lowering test and OCS `L07.ownership.reduce-builder`
  ([#266](https://github.com/Okkama-lang/okkama/issues/266)).

- Budgets: a long host operation no longer outlives `--timeout` (#238). On
  the Sparrow core a PBKDF2 derivation of 10⁹ rounds ran on after the time
  was up (the IR engine's command line already stopped it a second later).
  PBKDF2 now counts its rounds itself and looks at the run's interrupt flag
  every 4096 of them, on every engine (`okkama_native::interruptible`; RFC
  7914 vectors), and the run then ends interrupted, unseen by `catch`.
  Argon2 cannot look at the flag, so `okkama run --engine sparrow` and
  `sparrow run` now also end the run a second after the deadline, as the
  IR engine's run did; SQLite queries already stopped (they run on the
  connection's thread while the scheduler waits). CLI test
  `long_host_operations_stop_for_the_timeout`; Book, toolchain commands (EN/RU)
  ([#238](https://github.com/Okkama-lang/okkama/issues/238)).

- Compiler: one function of many sequential loops compiles in linear time
  (#239). Three phases were quadratic on it. Lowering copied the value of
  every local at every branch; it now snapshots only the variables that can
  change (fields, staged fields, rebindable locals and `^C` values). Loop
  constants were hoisted to the function's entry block, so thousands of them
  lived at once and register liveness and colouring went quadratic — the
  Sparrow verifier even refused 25 000 loops (45 001 blocks × 97 503
  registers); they now go to the nearest block before their loop. And the
  successor flow check scanned every outer local at each scope exit; it now
  looks outside only when the scope's bindings hold an obligation. 25 000
  `reduce` blocks (10⁵ instructions): codegen 4.1 s at 2 500 blocks before,
  0.15 s at 25 000 now; the whole pipeline is about 0.5 s and grows linearly.
  `tests/large_functions.rs` gains the `loops` shape
  ([#239](https://github.com/Okkama-lang/okkama/issues/239)).

- Docs and LSP: chapter 10 of the Book listed `less`/`more` for `char`, which
  has only `order`; LSP completion offered `int.pow` as a `float` (it is the
  exact `int` since #228) and described `bool.string()` as `"true"`/`"false"`
  (it is `"1"`/`"0"`).

- Docs: the Book (EN/RU) said that ordering accepts mixed numeric operands;
  it needs one category on both sides, like equality — `1 < 2.5` is an error
  (OCS `L02.ordering.int-float-rejected`), written `1.float() < 2.5` — and it
  now also says that `&&`/`||` short-circuit. Chapter 10 listed `bool` among
  receivers without builtins; it has `string()` (`"1"`/`"0"`). Found while
  checking the Okkama Bible, chapter 9.

- A long sort no longer outlasts `--timeout` (#238, first part). Sorting
  scalars or text ran to its end inside one native operation: three million
  strings took 3 s on the core and 8 s on the IR engine after a one-second
  timeout. The comparisons now look at the interrupt flag and the memory
  budget every 4096 steps and stop at once (1.25 s with `--timeout 1` on
  both); the program's `catch` does not see the stop and its cleanup does not
  run, as for every budget. A sort through `Comparing` was already
  interruptible: each comparison is a call. Unlimited runs are unchanged
  ([#238](https://github.com/Okkama-lang/okkama/issues/238)).

- `db/postgres`: `COPY … FROM STDIN` no longer hangs the connection. The
  server ignores a Sync that arrives in copy-in mode, so after the driver's
  CopyFail it waited for another Sync that never came; the refusal now sends
  one ([#11](https://github.com/Okkama-lang/okkama/issues/11)).

- Deep recursion no longer looks like a hang (#241). A failure thousands or
  millions of frames deep rendered one trace line per frame, each with a
  `getcwd` call, before collapsing them — tens of seconds after the run had
  ended, past `--timeout`. The trace is now built once per distinct place and
  only for the lines it shows (`stack_text_by`), and not at all with
  `OKKAMA_TRACE=off`: a failure 300000 frames deep prints in 0.17 s instead of
  12.6 s on the core. On the core, a stack overflow under `--max-memory`
  (which caps the machine stack) is now `Execution budget exhausted: memory`,
  as on the IR engine and the JVM, instead of `RuntimeError: Stack overflow`
  ([#241](https://github.com/Okkama-lang/okkama/issues/241)).

- Book: chapter 10 (EN/RU) lists every builtin action the compiler has —
  string `empty`, `trim`, `chomp`; array `item`, `first`, `last`, `cursor`,
  `ordering`; numeric `abs`, `sign`, `pow`, `sqrt`, bit actions; rat
  `numerator`, `denominator`; Future `cancel`, `done`, `cancelled` — and a
  test reads the compiler's table from `analysis/check/builtin.rs`, so a new
  builtin fails until the Book names it
  ([#224](https://github.com/Okkama-lang/okkama/issues/224)).

- Diagnostics say what the rule is and what to write instead: assigning a
  field after construction ("objects are immutable; return a successor",
  [#226](https://github.com/Okkama-lang/okkama/issues/226)); `class`,
  `interface`, `extends`, `implements` and `static` from other languages
  name the Okkama construct — `object`, `role`, fields and `does`
  ([#227](https://github.com/Okkama-lang/okkama/issues/227)); a `match` used as a
  value that leaves enum cases out names them instead of "Expression does
  not produce a value" ([#229](https://github.com/Okkama-lang/okkama/issues/229));
  `ordering()` without the `Comparing` role loaded says which import is
  missing ([#233](https://github.com/Okkama-lang/okkama/issues/233)). The words
  stay ordinary identifiers: only code that failed to parse before gets the
  new messages.

- LSP: completion after a dot follows every link of a chain. Besides calls
  on names, calls and literals, it now resolves a field reached through
  `self` (`self.total.`), an element after indexing (`all[0].`), the
  element type in generic builtin results (`all.first().`, `m.values().`),
  the bindings of functional blocks (`list.map() -> m { m. }`, `reduce`'s
  accumulator from its initial value) and locals declared since the last
  successful check (`let c = sum.cents();` then `c.`, or `let d is Money`)
  ([#225](https://github.com/Okkama-lang/okkama/issues/225)).

- Compiler, imports (O06): a module imported from many modules is read and
  parsed once. Loaders now name a module's identity (`ModuleLoader::resolve`,
  the canonical path for files) before reading it, and the import walk
  reuses a module it has loaded, or reports a cycle, from that alone. `check`
  of 256 modules that all import one shared module took 2.9× the time of the
  same project with one such import; it now takes 1.3× (the remaining cost is
  path lookup and the import edges themselves). Loop constants are hoisted
  with one linear pass over the strongly connected components instead of a
  search per block, so functions of any size get it (the 4096-block cap is
  gone); the pass shares that routine with the recursion analysis
  ([#51](https://github.com/Okkama-lang/okkama/issues/51)).

- Runtimes, strings (O07): slicing a non-ASCII string one code point at a
  time, and `length()` in a loop, are linear on every engine instead of
  quadratic. Each engine remembers, for its four most recently indexed long
  strings, the code point count and the byte (on the JVM, `char`) offset of
  the last position reached, and walks from the nearest of the start, the end
  and that position; strings stay code point indexed. Random access costs the
  distance from the nearest of those three points. Slicing 16 384 Cyrillic
  letters one by one took 0.84 s on the IR engine, 0.44 s on the Sparrow core
  and 0.68 s on the JVM; it now takes 0.13 s, 0.05 s and 0.12 s, and 65 536
  letters take 0.49 s, 0.13 s and 0.20 s (a debug build against the 0.4.0
  release). The core's cache is cleared at each collection, the only time a
  string's memory is freed; the IR engine and the JVM hold weak references
  ([#52](https://github.com/Okkama-lang/okkama/issues/52)).

- Compiler, anonymous actions (H-33): an anonymous action written in an
  action captures `self` only when its body reads the receiver — `self`, a
  field, an action of `self`, `fake.storage`, or a nested anonymous action
  that does — as the Book (§18.5) already said: unreferenced values are not
  retained. Before, every such action captured `self` and kept its whole
  graph alive, and with it postponed the receiver's `destroy`. Twenty
  objects holding 200 000 integers each, of which only the returned adders
  are kept, peaked at 111 MB on the IR engine and 46 MB on the Sparrow core;
  now 33 MB and 31 MB. The walk over the body names every expression and
  statement form, so a new form must decide whether it reads the receiver.
  An OCS case shows the receiver destroyed at once when its action does not
  read it, and kept while it does
  ([#53](https://github.com/Okkama-lang/okkama/issues/53)).

- Sparrow core, load-time contracts of generic intrinsics: payloads are
  checked by type, not only by representation. The object types a channel's
  state passes through (`sending`/`receiving`) form a class, and every
  `send` value and `item` result of a class must be one type, so a crafted
  SPB pairing `Sending<string>` with `Receiving<SomeObject>` is refused by
  `sparrow check`. `FutureScope.result` requires its receiver's action to
  take the group and yield the result type; raced, first-successful and
  timed results and `AllFutures` results must be the type of the futures
  they wait for; `fake.storage` reads compare stored and requested types
  structurally. Tests pair crafted copies of these intrinsics with compiler
  output ([#69](https://github.com/Okkama-lang/okkama/issues/69)).

- Compiler, types (H-26): a local's type may be at most 64 levels deep. A
  chain of `let`s can deepen a generic type one level per step
  (`deeper() is Box<@T>`), and lowering keeps a full copy of each value's
  type: 2 000 levels took 4.7 s and 840 MB to build, 20 000 more than
  16 GB. Now the first local past the limit is one error. Interning types
  was measured and is not worth it: checking `std/web/app.ok` with its
  imports spends about 3 % of its working time on types, against lexing,
  parsing and allocation ([#49](https://github.com/Okkama-lang/okkama/issues/49)).

- Compiler, very large functions (H-28, H-39): three phases were quadratic
  in the size of one function and are linear now. The ownership flow of the
  analysis copied the obligations of every local at every branch (now only
  the locals that hold any); register allocation copied and scanned a
  bitset as wide as the function at every instruction (now a set of the
  live values); the OIR verifier climbed the dominator tree for every use
  (now one interval comparison). A function of 100 000 `let`s builds to
  Sparrow in 0.2 s instead of 13 s, 100 000 `if`s in 0.5 s instead of
  62 s, and `check` of 25 000 `reduce` blocks takes 0.4 s instead of 9 s.
  `tools/gen/large.py` generates such functions and reports each phase's
  growth; a release test requires the whole pipeline to grow linearly. The
  lowering of very many branches over very many locals is still
  superlinear (0.6 s at 10⁵ instructions): #239
  ([#50](https://github.com/Okkama-lang/okkama/issues/50)).

- Sparrow core, budgets: one operation whose result can be much larger than
  its operands is measured against the memory budget before it is built —
  string concatenation, `join`, `replace` (an empty pattern included) and
  the BigInt power native, next to the BigInt product checked already. A
  join of 200 copies of a 1 MiB string under `--max-memory 64M` used to
  finish with a 589 MB peak and exit 0, because no poll followed it; it now
  stops with "Execution budget exhausted: memory" before allocating. Long
  natives that cannot be interrupted (sorting, provider calls) and
  per-runtime memory accounting remain open in #238
  ([#72](https://github.com/Okkama-lang/okkama/issues/72)).

- Runtimes: host state belongs to one run, not to a thread (Q03). Every
  engine entry (IR program and test runs, the previous Sparrow VM, each
  Sparrow core run) opens a host session — a copy of the process's working
  directory and environment plus the launcher's defaults — and the program's
  `chdir` and environment changes live and die with it, so a second program
  on the same thread no longer inherits them; the process is never changed.
  On the Sparrow core the session is also the single source of truth: its
  own natives and the bridged origin natives (SQLite paths, x509 files,
  collation) now see the same directory and environment after `chdir` or
  `env.set`, a spawned worker starts in the program's directory rather than
  the process's, and a core worker no longer changes its process's
  directory. A later `default_environment` for the same name replaces the
  earlier one ([#40](https://github.com/Okkama-lang/okkama/issues/40)).

- Build: the declared MSRV is true again — `rust-version` is 1.97 (Cranelift
  0.137 needs it; it said 1.85), and a CI job *MSRV* checks every target on
  exactly that version. Releases no longer build on a moving `stable`: the
  gate image (`make gate`), the CI gate and the package builds install the
  toolchain pinned in
  `tools/release-toolchain.txt` (1.97.1), each package records its compiler
  in `lib/okkama/TOOLCHAIN`, and `gate.json` records `rustc -V`
  ([#41](https://github.com/Okkama-lang/okkama/issues/41)).

- Build: debug tests and clippy are green and part of the release gate (Q05).
  The gate runs the whole workspace's tests unoptimized too (stack depth and
  debug assertions show only there; it replaces the debug drop-test subset)
  and `cargo clippy --workspace --all-targets -- -D warnings`. Clippy's one
  error (`approx_constant`: a literal τ that is bit-for-bit
  `std::f64::consts::TAU`) and its warnings are fixed or allowed where they
  are by design, each with its reason: `transmute` of `dlsym` addresses to
  their function-table types, the legacy VM's large public error, recursive
  regex and pattern helpers with many arguments
  ([#42](https://github.com/Okkama-lang/okkama/issues/42)).

- IR runtime, cycle collector (H-13): `OKKAMA_GC=stress` collects at every
  new candidate, and the gate runs the IR conformance suite that way, so an
  edge the collector miscounts frees a live value at once. Debug builds check
  that every node found garbage is really freed once its late edges are
  broken (an enumerated edge that is not a strong reference fails there).
  Tests close a cycle through every kind of late edge — object field, Future
  value and failure, thrown object, failure cause and secondary, closure
  capture, array and map builder, intrinsic state, `any` box and array —
  collect it after its last holder goes, keep it while held, and check that
  the count of live objects returns to its base after repeated cycles, with
  and without stress. A CI job runs the heap and collector tests under Miri
  ([#43](https://github.com/Okkama-lang/okkama/issues/43)).

- Compiler, lexer (H-22): malformed number literals are one error over the
  whole literal instead of a number followed by a stray identifier that
  failed somewhere later — `1__0` and `1_` ("`_` may only separate two
  digits"), `1.5_`, and exponent notation `1e5`, `1.5E-3`, `2e+10` (Okkama has
  none). A token table pins numbers next to `.`, `..`, `..=`, `...`, `_` and
  the 64-bit bounds with exact spans; two OCS cases reject `1__0` and `1e5`.
  The `INT64_MAX` limit of `0x…`/`0b…` literals stays as documented; whether
  to lift it is #235 ([#45](https://github.com/Okkama-lang/okkama/issues/45)).

- Compiler, parser (H-23): binary operators live in one table — token, AST
  operation, precedence level and chaining (`LEVELS` in `parser/expr.rs`) —
  instead of a precedence enum, its successor function and a token match
  written separately; the range level's "at most one operator" is a property
  of its row. A test parses every pair of adjacent levels both ways and every
  level chained with itself ([#46](https://github.com/Okkama-lang/okkama/issues/46)).

- LSP and diagnostics, positions (H-25): the language server negotiates the
  position encoding — UTF-8 when the client offers it (byte offsets, no
  conversion), else UTF-32, else the protocol's UTF-16 — and every position
  it sends or reads uses it. A column past the end of a CRLF line now stops
  before the `\r`, and diagnostics are published with the version of the
  text they were computed from, so an editor can drop stale ones. Terminal
  carets follow display width: an East Asian wide character or an emoji
  takes two cells, a combining mark none. Tests round-trip every character
  boundary of Cyrillic, emoji, combining marks, tabs, LF/CRLF and the end of
  the file through all three encodings
  ([#48](https://github.com/Okkama-lang/okkama/issues/48)).

- Book: numeric operands never mix (owner decision, #230). The Book said that
  `rat` mixes with `int`/`byte` and that ordering promotes; the compiler has
  always rejected both (`1 + 1 / 2`, `1 / 2 < 1`, `byte(2) + 3`). §5 and the
  operator table now state the rule: same category on both sides, explicit
  conversion otherwise ([#230](https://github.com/Okkama-lang/okkama/issues/230)).

- Sparrow core: compiling a function with k values live across k fallible
  instructions took about 0.3 KiB × k² before it ran (476 MiB at k = 1000,
  1.8 GiB at 2000), so a small crafted SPB could exhaust memory at its first
  call. Every fallible instruction emits several Cranelift blocks and the
  frontend's stack-map liveness and register allocation keep a set per block.
  The core now counts registers live at each instruction × blocks it emits
  while it generates the function (live registers come from a leader-based
  analysis, `okkama_sparrow::live_counts`, run only for functions large
  enough to matter) and refuses the function before finalization once the
  estimate passes 256 MiB, or the run's memory budget when it is lower:
  "deep: compiling it would take more than 256 MiB ...". Probes from 1000
  live values up are refused within a 200 MiB cap; the heaviest functions of
  the repository (CLDR tables, ~722k live-register instructions but few
  blocks) compile as before. Straight-line instructions now share one
  Cranelift block; only jump, handler and resume targets start one. Benchmarks
  on the core: instructions −2.4…+0.6% (most −1%), time within noise
  ([#73](https://github.com/Okkama-lang/okkama/issues/73)).

- Fuzzing: `tools/fuzz/run.sh` reported a target as a finding when its build
  was killed for memory (an ASan build of cranelift-codegen with one codegen
  unit needs several gigabytes). Targets are now built first, retried with
  one job, and a failed build exits with status 2 and `logs/build.log`
  instead of a finding. A 20-second smoke run of all six targets in a 6 GB
  container has no findings
  ([#34](https://github.com/Okkama-lang/okkama/issues/34)).

- Sparrow core: an uncaught failure printed only its report; the IR engine and
  the previous VM also print the place in the source and the call stack. The
  core already recorded the activations a failure unwinds through; they are
  now in `Uncaught::trace` (`run_described` returns them), `okkama run
  --engine sparrow` maps them to source like the other engines, and
  `okkama exec` and `sparrow` print them in Sparrow terms (function,
  instruction number and text); `OKKAMA_TRACE=off` leaves them out. Every OCS
  case that fails at run time, and every failing case of the cleanup and
  async levels, prints the same place and stack on the core and on the IR
  engine. Only the failure path
  changed ([#10](https://github.com/Okkama-lang/okkama/issues/10)).

- IR runtime: dropping a value graph with repeated edges recursed through
  destructors — the release queue took only references whose count was
  already 1, so in `[child.clone(), child]` the second copy freed `child`
  recursively; a DAG 20 000 levels deep overflowed the stack in debug. A
  container now lets go of its shared references in order, so the last copy
  joins the queue, and `any` is never boxed twice, so boxes do not nest.
  Chains and DAGs of 200 000 levels through objects, arrays, maps, `any`,
  builders and closures drop on a 2 MiB stack in debug and release
  ([#28](https://github.com/Okkama-lang/okkama/issues/28)).

- Compiler: a name conflict now names both sources — two `take` of one name
  (`Object "Thing" is already declared by module "lib/a"; this import takes
  another from module "lib/b"`), a `take` of a name the module declares, an
  `as` namespace bound twice, and a name declared in two files of one module
  (reported in both files). The files of a multi-file module are taken in
  name order, so `okkama check a.ok b.ok` and `okkama check b.ok a.ok` print
  the same bytes; every conformance case and std module checks identically
  run to run and with its files reversed
  ([#33](https://github.com/Okkama-lang/okkama/issues/33)).

- Sparrow core on x86_64: the macOS x86_64 package now has a smoke test (run
  under Rosetta 2 on the arm64 runner: a program, the core under a stressed
  collector and with budget polls), and CI runs the std inline tests on the IR
  engine and the core on x86_64 Linux next to conformance. Checked locally
  under Rosetta: the handler-liveness programs under collector stress, budget
  polls and interruption, and all benchmarks print what arm64 prints
  ([#27](https://github.com/Okkama-lang/okkama/issues/27)).

- Releases: packages were published without the release gate, which ran only
  by hand, judged steps by the last line of their logs and carried on after a
  failed build. A reusable `gate.yml` now runs the gate on the exact commit,
  and `packages.yml` publishes a release or a nightly only after it passes.
  Every step's status comes from its exit code (`ocs` exits 0 only when all
  mandatory cases pass); a failed build stops the gate; `gate.json` lists the
  commit, the steps with their status and time, and the known std failures,
  shown in the run summary ([#26](https://github.com/Okkama-lang/okkama/issues/26)).

- Compiler: generic code that asks for ever deeper specializations —
  `Grow<T>` constructing `Grow<Box<T>>`, or a method returning `Node<Box<T>>`
  and calling itself on it — monomorphized without end and took over 1 GiB in
  17 seconds. A chain of requests deeper than 256, or more than 262 144
  specializations, is now a diagnostic naming the newest requests of the chain
  (`Grow<Box<…>>.deep <- Grow<Box<…>>.deep <- …`). The repository's programs
  stay at depth 20 and 2 416 specializations
  ([#32](https://github.com/Okkama-lang/okkama/issues/32)).

- Sparrow core: a function's machine frame grew with the number of its helper
  calls — every call with arguments took its own stack slot — so a long
  function could reserve more than the stack headroom and reach the guard
  page before the prologue's stack check. All calls of a function now share
  one argument area, and a frame above 256 KiB (a quarter of the 1 MiB
  headroom) is refused when the function compiles. Recursion through Rust
  (`destroy`, closures) is tested to end as `Stack overflow` with the process
  usable afterwards. `--stats` reports the largest machine frame. Compile
  memory for functions with thousands of live values:
  [#73](https://github.com/Okkama-lang/okkama/issues/73)
  ([#25](https://github.com/Okkama-lang/okkama/issues/25)).

- SPB: decoding and verification are bounded in memory. The verifier kept a
  register set per instruction, so a 234 KiB file of 32 000 registers needed
  132 MiB to check; it now keeps one per block leader (6 MiB for that file)
  and refuses a function whose sets would exceed 64 MiB before allocating
  them. The decoder charges every count at its element size against a 512 MiB
  budget before allocating, so a small file cannot expand into a huge
  program. A corrupted byte could make the verifier panic (a call checked
  against a callee whose signature was not yet verified); every signature is
  now checked before any body. Tests truncate a program at every byte and
  corrupt every byte with every value; all 2035 SPB of the repository
  round-trip byte for byte ([#24](https://github.com/Okkama-lang/okkama/issues/24)).

- Compiler: loading imports recursed once per nested import, so a chain of
  16 000 small modules overflowed the stack (SIGABRT). The import graph is now
  walked with an explicit stack and cycle membership is a set lookup; cycles
  keep their diagnostic. A program's import graph is bounded — 1024 nested
  imports, 16384 modules, 256 MiB of module sources — and the import that
  crosses a bound is a compile-time error
  ([#20](https://github.com/Okkama-lang/okkama/issues/20)).

- Dependencies: `crypto-bigint` 0.7.5 → 0.7.10 (RUSTSEC-2026-0387) and
  `ctutils` 0.4.2 → 0.4.8 (RUSTSEC-2026-0385) — their constant-time
  operations were not constant-time. CI now runs `cargo audit` on every
  change and weekly and fails on any new advisory. The one exception is
  RUSTSEC-2023-0071 (Marvin, `rsa`): no version of the crate fixes it; private
  RSA operations on the Rust engines are not constant-time until a provider is
  chosen ([#70](https://github.com/Okkama-lang/okkama/issues/70))
  ([#19](https://github.com/Okkama-lang/okkama/issues/19)). The conformance
  adapter no longer caches a failed build: a gate run without a new crate in
  its offline registry kept reporting every case unsupported.

- SQLite on the JVM: a cancelled query read the connection pointer without
  synchronization and called `sqlite3_interrupt` on it while the worker could
  be closing the connection — a possible use of a freed connection. The pointer
  is now published and withdrawn under a lifetime lock that `sqlite3_close`
  holds, and interrupt checks it under the same lock, as rusqlite's
  `InterruptHandle` does for the IR runtime and the core. Tests: a handle
  loaded before close, interrupts racing close and worker exit, and a
  conformance case cancelling running queries around `close`
  ([#18](https://github.com/Okkama-lang/okkama/issues/18)).

- X.509: building a certificate path had no work bound — ambiguous issuers
  (same name and key identifier) made the search exponential, 10 supplied
  intermediates took 5 s and 11 did not finish, synchronously in TLS
  `authorize`. The path builder now skips issuers from which no trust anchor
  is reachable and links whose signature does not verify (each signature is
  checked once), and spends at most 1024 steps (a considered issuer, or a link
  of a path validated at an anchor); past that, verification fails with
  `resource_exhausted` (`CertificateLimitExceeded`). The JVM runtime runs the
  same search instead of JDK `CertPathBuilder`, so every engine finds the
  same path and stops at the same point
  ([#17](https://github.com/Okkama-lang/okkama/issues/17)).

- Sparrow: a crafted `.spb` could make the core read an integer as a pointer —
  the core takes each register's machine representation from the declared
  types, and the verifier checked only structure. The SPB verifier now checks
  types: the operands and result of every instruction, call arity and argument
  and result types (`call`, `call.fn`, `call.role`, `call.cap`, `fn.closure`,
  `worker.spawn`), edge moves, handler failure registers, `ret`, role slots,
  cap fields, `destroy`, the entry (`int`, no parameters) and tests, and
  natives against the ABI signatures. The core checks intrinsic contracts at
  load (arity, kinds, Atomic/Event cell receivers, related objects, timeout
  helpers; `sparrow check` runs them), recognizes Atomic and Event cells by
  their constructor intrinsics instead of by name, and keeps every channel's
  messages to one representation. Generic payloads checked by type:
  [#69](https://github.com/Okkama-lang/okkama/issues/69)
  ([#16](https://github.com/Okkama-lang/okkama/issues/16)).

- Blade: a package name is checked as a module path (identifiers separated by `/`)
  before it becomes a directory of `pkg/`; `../../victim` as a name of a package
  without `.ok` files replaced files outside the project. Names differing only in
  letter case are refused, and a nested package cannot land on its parent's files
  ([#15](https://github.com/Okkama-lang/okkama/issues/15)).

- Blade: `pkg/` and `blade.lock` change together. Both are prepared next to
  the old ones and a marker is written before the renames; a blade
  interrupted at any step is finished (marker present) or rolled back by the
  next `blade install`, and `blade build`/`run` refuse a half-committed
  project. `blade install SOURCE` holds the project for the manifest edit as
  well as the install ([#39](https://github.com/Okkama-lang/okkama/issues/39)).

## [0.4.0] — 2026-11-07

Sparrow runs on a new core: every function is compiled to machine code
(Cranelift) before it runs, calls are direct, async frames are stackless and the
collector is precise — on the engine benchmarks about twice the previous Sparrow
and 4–6× Python, Perl and Ruby. Errors are enums everywhere (language and std),
`Maybe`/`Presence`, compact choices and hidden declarations arrive in the
language, and wave A of the hardening roadmap is done (0.3.3 and 0.3.4 were not
released separately; their changes are here). The repository now holds the code,
the conformance suite and the Book; other documents, benchmarks and examples
moved out.

### Added

- Optional semicolons on the last expression before `}`, preserving its value;
  `if true { 1 } else { 0 };` is accepted. Other statement terminators remain required.

- Non-nested compact choices: `condition ?? yes !! no` and
  `value ?? .some(v): v !! .none: fallback`. Branches are lazy and typed;
  enum patterns are exhaustive, with an optional final `_:` wildcard.
  Parentheses cannot bypass the nesting prohibition. Presence conversion is
  named `fold()` (replacing the initial `collapse()` spelling).

- Nominal generic enum variants with positional typed payloads, exhaustive payload
  patterns, scoped bindings and `_` wildcards. Enum type arguments can be inferred
  or supplied explicitly. Variant equality includes the active payload.
- Standard `Maybe<T>` (`some`, `none`) and `Presence<T>` (`some`, `none`, `missing`),
  available without imports. `Maybe<T> else fallback` is lazy and accepts throwing
  or panicking branches. Presence requires explicit `.fold()`; Maybe supports
  `.as_presence()`. Empty strings, zero and false remain present values.
- IR, Sparrow/JIT and JVM execution and conformance coverage for variant payloads,
  generic inference, absence, errors, module boundaries and resource lifetimes.

- [Trust model](docs/security-model.md): what Okkama handles safely today for source
  code, `.spb` bytecode, natives and embedding, what it does not, and which roadmap
  tasks move each boundary (H-01).
- JIT debugging switches (H-21): `OKKAMA_JIT_THRESHOLD=N` sets the hotness threshold,
  `OKKAMA_JIT_ONLY` / `OKKAMA_JIT_SKIP` (comma-separated symbols) limit which functions
  are compiled — for bisecting which compiled function changes a result —, and
  `OKKAMA_JIT_DUMP` prints their Cranelift IR. `OKKAMA_JIT_STATS` now also prints how
  many functions were compiled and refused, and how many times machine code was entered,
  in the middle of a function (OSR) among them.
- Release gate (H-08): `make gate` (`tools/gate/gate.sh`) builds, runs the Rust tests
  in release, conformance on IR, JVM and Sparrow and on Sparrow again with JIT `eager`
  and hotness thresholds 2 and 10 (mixed execution and OSR), checks that machine code
  and OSR actually ran, and runs the inline tests of every std module on IR and Sparrow
  against a list of known failures (`tools/gate/known-failures.txt`).
- The Book ([EN](docs/OkkamaBook.md), [RU](docs/OkkamaBook-RU.md)) covers the new language:
  absence as `Maybe`/`Presence` (ch. 7, 24), compact choices and the optional `;`
  (ch. 11, 24), exhaustive matches (ch. 12), error enums, catch patterns and
  `try?`/`try!` (ch. 14), successor rules and private successors (ch. 19), access
  through roles and state views (ch. 22, 30.6), role arguments of bounded generics
  (ch. 25), `hidden` declarations (ch. 26.3.1), lint rules (ch. 28.3) and updated
  appendices.
- VS Code extension 0.7.0: highlighting for enum cases and variants (`Shape.circle`,
  `Maybe<int>.none`, `.paid(amount):` in compact choices, catch patterns), built-in
  `Maybe`/`Presence`/`Error`, `try?`/`try!` and the contextual `hidden`; 76 tokenization
  checks.
- **Hidden declarations** ([design](docs/POC/private-objects.md)): `hidden object`,
  `hidden role` and `hidden enum` are visible only inside their module. `take` and
  namespaces reject them (`Type "payments.Payment" is hidden in module "payments"`);
  public signatures, constructors, role signatures, enum payloads, generic bounds and
  cap fields cannot name hidden types, and a public object cannot do a hidden role.
  Values leave the module only as a role, `Error` or `any`, so a hidden class behind
  public state roles cannot be bypassed from other modules. `hidden` is a contextual
  keyword. New lint `hidden-error`: a public action throws a hidden error enum.
  Front end only (spec §5.1.1).
- **Error enums** (error handling phase 1, [proposal](docs/POC/error-handling.md)):
  `enum DatabaseError is Error = (connection(message is string), closed);`. Values are
  thrown with `throw DatabaseError.connection("refused")`, caught with
  `catch e is DatabaseError` (then inspected with an exhaustive `match`) or with
  `catch e is Error`, and rethrown with their type intact. `text()` is generated from
  the case and payload: `DatabaseError.connection("refused")`. Payloads are limited to
  strings, numbers, `bool` and enums with such payloads (an error enum can be the
  cause of another); error enums are not generic. Error objects keep working
  alongside. Implemented in the front end and lowering only: an error enum value is
  the variant object, which now does `Error` with a generated `text()`, so the IR
  interpreter, Sparrow and JVM needed no changes (spec §9.5.1).
- **`try?` and `try!`** (error handling phase 4): `let rows = try? db.query(sql) else 0;`
  yields `Maybe<T>` (`none` when an error is thrown, nested `Maybe` is kept);
  `try! value` turns a thrown error into the panic `Unexpected error: <text>`. They
  cover the expression to their right up to `else`/`??`; `try?` rejects void calls and
  successor results. Desugared to `try`/`catch Error` in the checker (spec §9.6.1).
- **Catch patterns and type lists**: `catch DbError.failed(code, _) { }`,
  `catch DbError.closed, NetError.reset, Denied { }` and `catch e is DbError, NetError { }`
  (`e` is `Error`). A thrown value of a matching type but another case continues with
  the next clause of the same `try` instead of leaving it (spec §9.6).
- **Private successor actions.** A successor declared after `private:` is an internal
  transition: callable only as `self.name(...)` inside its object, with the usual
  must-use obligation; it cannot implement a role action. Previously both the checker
  and the IR verifier rejected it without a stated reason (spec §11.7).
- `okkama lint` rule `non-exhaustive-match`: a `match` over a payload-free enum without
  `else` that misses cases is reported as a warning (payload enums already make it an
  error). It reports nothing in `std`, `examples` or the conformance cases.
- Research report [Role-oriented typestate](docs/research/role-oriented-typestate.md)
  ("state views": roles per state, successors as transitions, payload ADTs for
  outcomes) and its experiments in `experiments/role-typestate/`, run by
  `make experiments` (`EXPERIMENT_ENGINES="ir jvm sparrow"` for every engine).

- `encoding/bytes`: parsing primitives that read byte values in place.
  `ByteSearch(source, pattern).from(start)` finds a delimiter (-1 if absent);
  `ByteRange(source, start, end)` reads a range as strict UTF-8 (`text()`, failing
  with `InvalidUtf8.at(offset)`), an ASCII decimal (`decimal()`, failing with the
  new `InvalidByteDecimal.at(offset)`), a fixed-width integer of 1 to 8 bytes
  (`integer(signedness, order)`, as `IntegerFromBytes` reads it), compares it (`equals`) or copies it
  (`bytes()`). Bounds outside the source fail with `OutOfRange`. Backed by the new
  `runtime/bytes` natives (sparrow-core only for now). The memcached-style parser
  on them takes 0.94 ms per 2000-record reply: 3.4× faster than the slice-based
  version on the new core, 4.8× faster than the same loop in Python (4.5 ms).
- `io/input`: `ByteInput(source is AsyncReading)` buffers an asynchronous byte stream
  for protocol parsers: `await ensure(count)` reads until `count` bytes are buffered
  (false at the end of the stream), `available()`, `peek(at)`, `take(count)`,
  `skip(count)`, `range(start, end)` (an `encoding/bytes` view of the buffer, no copy)
  and `await line(terminator, limit)` (`Maybe.none` at the end of the stream, the new
  `LineTooLong.after(limit)` beyond the limit). Refills append to the unconsumed bytes
  in one copy (`runtime/bytes` `bytes_join`).

### Fixed

- The IR interpreter, the JVM backend and `--engine sparrow-origin` lacked the natives
  the new `std/db` and `encoding/bytes` use (byte ranges, SQLite and PostgreSQL result
  pages): SQLite and PostgreSQL programs and byte parsing failed with "native provider
  is not implemented" there. IR and JVM now implement them; the previous VM does not
  (it is removed in 0.5, [#14](https://github.com/Okkama-lang/okkama/issues/14)).
- JVM: errors the runtime raises for async intrinsics (`ChannelClosed`,
  `InvalidChannelCapacity`, …) are built as error enums; since they became enums the
  task constructing them died and the program waited forever.
- IR and JVM: cancelling a task cancels the native request it awaits when no other
  task awaits it, as on the Sparrow core, so a SQLite cursor opened by a cancelled
  query is released instead of keeping the connection busy (`SQLITE_READER_ACTIVE`).
- Sparrow core: an external request (SQLite, network, files) always suspends its
  caller once, even when its reply is already there; a fast worker (seen on Linux
  x86_64) let a spawned fetch finish before `cancel` right after `spawn`.
- Sparrow core: failure reports read like the other engines' (`RuntimeError: …`,
  `Panic: …`, the error type without its module, "Modulo by zero", missing natives,
  a program without an entry function).
- Sparrow core: capturing a command's output (`os/command_capture`) aborted the VM
  (`spawn_local` outside a `LocalSet`); provider tasks now run in the core's reactor.
- Calling an action through a cap (`customer.wtf()` on a `Customer::Public` value)
  reported "Can only call actions on objects"; the error now names the cap, says that
  an owner's action is not available through it and lists the cap's computed fields
  (`::name`) ([#8](https://github.com/Okkama-lang/okkama/issues/8)).
- **An object successor declared `is ^Role` is rejected with a clear error** instead of
  passing the checker and crashing in IR verification with an internal compiler error;
  the checker also accepted a role the object does not do. An object successor returns
  `^Self`; `^Role` results belong to role signatures (spec §11.9).
- **A successor body can no longer end with a replacement value.** A final expression of
  the successor's own type (`self`, `Box()`) was silently discarded, unlike
  `return value;`, which was already an error. Final values of other types are still
  evaluated and discarded, as in void actions (spec §11.9).
- **Role-bounded generics accept role arguments at runtime.** `object Tagged<T: Named>`
  with `T` inferred as another role (`Counted`) type-checked, but lowering a bound call
  failed with "builtin role adapters … not implemented yet"; the value now narrows to
  the bound like an ordinary role-to-role assignment, on IR, JVM and Sparrow.
- Rebinding a role-typed variable now says that role-typed locals cannot be rebound,
  instead of claiming the role has no successor actions.

- **Long expression chains no longer crash the compiler** (H-03). The parser bounds
  its own recursion, but builds left-associative chains (`a + a + … + a`, `x.a.b.c…`,
  `x.f().f()…`, `x[0][0]…`) by a loop, so the tree was as deep as the chain was long and
  the recursive phases overflowed the stack: `okkama check` at about 6 000 links,
  `okkama ast` at 100 000. The tree is now measured right after parsing, by a walk with
  an explicit stack: deeper than 128 levels (`ParseOptions::max_tree_depth`; the
  deepest file in the repository has 37) or larger than 2^20 nodes (`max_nodes`) is a
  syntax error at the offending expression. A file with more than four tokens per
  allowed node is rejected before the tree is built. A chain of a million links is
  rejected in 0.2 s by every command.
- Syntax trees are freed without recursion: `Expr` moves its sub-expressions to a
  queue, so dropping a deep tree (on an error path, or one built in code) no longer
  overflows the stack (H-03).
- **JIT address arithmetic and machine frames are bounded** (H-02). A register slot
  offset was `register × 24` in `i32` without a check, so a hand-made `.spb` function
  with more than about 89 million registers made machine code write outside its frame.
  The JIT now refuses functions with more than 2^14 registers before generating code,
  calls functions with more than 512 registers through the helper instead of an area in
  the caller's frame, and publishes code only when Cranelift's frame for it is at most
  1 MiB, a quarter of the stack margin checked before every call. A function over a
  limit stays with the interpreter (`OKKAMA_JIT_DEBUG` prints why).
- **Building Sparrow bytecode for a function with thousands of values live at once no
  longer takes minutes and gigabytes** (regression of 0.3.2, H-28). 20 000 such values
  made the register allocator's conflict graph hundreds of millions of edges: 132 s and
  10.6 GB for one 20 000-line method. Above 2^22 edges a function now keeps one register
  per value, as before 0.3.2.
- The IR verifier checked the linearity of every array builder version by walking the
  whole function again: quadratic in a function with many `builder.push` (an array
  literal of 20 000 elements took 6.5 s in `okkama ir`). Builder uses are now collected
  in one pass; the same program builds in 1 s instead of 132 s (H-39).

- New Sparrow runtime (`sparrow-next`): garbage collection ran a full mark/sweep every
  128 allocations regardless of the live heap, so programs holding many values were
  quadratic (300 000 live role objects: 3.6 s). The trigger now follows the work traced
  by the previous collection, and pinned constants are no longer rescanned: the same
  program runs in 0.32 s, string and collection benchmarks 2–2.5× faster, with peak
  memory no higher than the reference Sparrow. `--stats` prints JIT exits, served
  operations, calls and collections; `tools/new-runtime/overhead-bench.py` compares
  timings with sparrow-origin and checks that outputs match. Integer `%` on machine
  integers now runs in JIT code instead of leaving it for every operation: the
  arithmetic benchmark went from 0.18 s to 0.07 s. Object, array, map, text and
  equality instructions are executed from JIT code through one heap call instead
  of leaving it for the interpreter loop (objects benchmark 0.25 s → 0.19 s).
- New Sparrow runtime: SQLite provider (`runtime/database`) on rusqlite with bundled
  SQLite, one worker thread per connection, cancellation that interrupts SQLite and
  releases what a cancelled operation still acquired; rows reach programs as DB
  cells. The SQLite conformance cases pass on it. Syntax errors reported by SQLite
  while preparing a statement now have kind `syntax`; the previous runtime reported
  them as `unexpected`. On the DB benchmark it is 2–3× faster than at the start of
  this work (point lookups 155 ms → 52 ms) but still slower than the previous
  runtime: a collector that rescanned large post-peak arenas, a system call on
  every 4096-instruction slice, and per-task scans of the whole program were removed.

- New Sparrow execution core (`crates/sparrow-core`, in progress): synchronous
  functions compiled whole with direct calls, one-word values, a precise collector
  on Cranelift stack maps, roles through dispatch tables, errors and `destroy`
  regions. It runs the language-core conformance programs (L01–L07) with the same
  output as the previous Sparrow and is 1.5–7× faster on most benchmarks. Async is
  stackless: the heap frame of an async call is its Future, `spawn` starts eagerly,
  cancellation reaches the innermost waiting frame. The async primitives run on it
  (Atomic, Event, Cancellation, Lock, Semaphore, Barrier, Channel, FutureGroup and
  FutureScope, AllFutures/Raced/FirstSuccessful, FutureCompletions, Before/Within,
  timers), and the async conformance programs (L08) give the same output as the
  previous Sparrow; a spawn-heavy benchmark runs in 0.3 s instead of 10.5 s. All
  native providers of the previous engine (JSON, regex, encodings, numbers, crypto,
  SQLite and DB cells, files, environment, input, processes, networking) run on it,
  as do `--test` and the test assertions.

### Changed

- **The core is the Sparrow runtime.** `sparrow`, `okkama run --engine sparrow`,
  `okkama exec` and the conformance adapter (`OCS_RUST_ENGINE=sparrow`) run on
  `sparrow-core`; process workers of the core run `okkama --worker FILE.spb` or
  `sparrow --worker FILE.spb`. The previous VM stays for one release as
  `sparrow-origin` and `--engine sparrow-origin` (removed in 0.5,
  [#14](https://github.com/Okkama-lang/okkama/issues/14)). Known limitation: an uncaught
  failure on the core prints its report without the source line and call stack
  ([#10](https://github.com/Okkama-lang/okkama/issues/10)). `make gate` runs the release
  gate in a container (`tools/gate/docker.sh`, `tools/docker/Dockerfile`; `make
  gate-local` without it): conformance on ir, jvm, sparrow and sparrow-origin, std
  tests on ir and sparrow.
- **The repository keeps the code, the conformance suite and the Book.** The
  specification, grammar, std reference, guides, roadmap, audits, runtime documents,
  benchmarks with their reports, examples and experiments moved to a documents folder
  outside the repository; `docs/` holds the Book (EN/RU) and `docs/LLM-GUIDE.md`, a
  guide for LLM agents working on the code. PGO trains on
  `okkama-rs/tools/pgo/workloads`; the allocation counter is
  `okkama-rs/tools/allocation-counter`.
- **SQLite rows without per-value native calls.** A fetched batch reaches `std/db`
  as one page of plain values (cell kinds, integers, floats, texts, bytes) instead
  of a native cell object per value; `Row.int`, `Row.text` and `Row.maybe` read the
  page directly. On the DB benchmark the new core with this `std/db` reads a row
  2–2.5× faster than the previous Sparrow (projection 6.6 ms vs 16 ms, streaming
  scan 50–56 ms vs 95 ms). Rows built by hand (`Row(columns, values)`) and other
  drivers keep native cells. New natives: `sqlite_reply_kinds`, `_values`,
  `_floats`, `_texts`, `_blobs`, `_row_bytes`.
- Native calls on the new core cost about 40 ns of boundary overhead (natives are
  resolved once per function, providers by table, handles hashed cheaply).
- **Fast byte and text processing on the new core** — the base for protocol drivers
  and parsers written in Okkama (the PostgreSQL client, future network modules):
  `@byte` arrays are stored one byte per element (they took eight), element reads
  compile to single-byte loads, and UTF-8 encoding/decoding copies once; `Atomic`
  is a heap cell whose `value`/`replace` compile inline; integer `&`, `|`, `^`, `~`,
  negation, shifts and `byte()` conversion have inline paths; ASCII strings have
  constant-time length and slicing; `slice` no longer copies the whole array;
  decimal integers up to 18 digits parse without BigInt. A memcached-style reply
  parser runs 10× faster than on the previous Sparrow (159 ms vs 1619 ms).
- `AsyncReading` and `AsyncWriting` moved from `net/stream` to `io/stream`, so byte
  input does not depend on the network stack: import them from `io/stream`.
- `async/atomic`: `AtomicClosed` is an error enum, `AtomicClosed.closed`; its text is
  `AtomicClosed.closed` (was `atomic state is closed`). Errors that the runtime raises
  for intrinsics may now be error enums (the runtime raises their first case) on every
  engine, so the remaining `async/*` errors can migrate the same way.
- Cleanup regions no longer walk the resource graph when they hold nothing; the
  walk marks visited objects in place instead of hashing them. Regions, `Event`,
  enum construction and comparison compile inline; native handles need no Rust
  allocation; the scheduler and SQLite workers spin briefly before sleeping on a
  reply. The SQLite driver awaits replies without a task group per request and
  reuses result columns while a session repeats a query shape. On the DB
  benchmark the new core is 3–6× faster than the previous Sparrow; against
  Python's `sqlite3` it reads rows within 1.5–2.6× and runs point queries about
  12× slower (they still cross to a worker thread).
- Database values are captured from their printers without native calls (the
  same one-event protocol and errors), and cleanup regions keep their first
  entries inline: inserts on the DB benchmark take 8.4 ms instead of 19 ms.
- The new core runs the embedded tests of the standard library like the previous
  engine (198 modules with identical reports; 8 more pass only on the new core),
  supports test fakes' storage, and `sparrow-next --stats`. Fixed on the way:
  map and array literals with more than eight entries failed on the new core.
- Big integers count their digits towards garbage collection, so programs that
  produce many large intermediate integers no longer grow without bound.
- `SPARROW_CORE_STATS=1` makes the new core print counts of its runtime events
  (natives, intrinsics, slow-path instructions, regions, awaits) at exit.
- `sparrow-next` now runs on the new core. The previous engine's binary is renamed
  `sparrow-engine` and stays until its removal. Process workers, `--stats` and fake
  storage work on the new core too.
- **The new core collects correctly on Linux/AArch64.** The collector found the
  stack slots of a machine frame from the frame record of the helper it had called,
  which only matches where Apple targets put that record; on Linux (Graviton, Docker
  on Apple silicon) a collection read wrong slots and crashed (the PostgreSQL client
  crashed after connecting). It now takes the frame's SP from its own FP and the
  frame size Cranelift reports. Rust code is built with frame pointers on non-Apple
  targets (`okkama-rs/.cargo/config.toml`, also in the PGO build), so the walk can pass
  over Rust frames. std tests pass on the core in Docker (239 of 240; the last needs
  ICU).
- **Large async frames no longer allocate separately**: heap size classes of the new
  core reach 128 words (were 32), so a call of an async function with more than 24
  registers takes its frame from a free list instead of a separate allocation per
  call. The migrated `std/db` crossed that edge in `QueryRows.next` (row scans allocated
  50% more and inserts ran twice as slow in the full DB benchmark); now both
  allocate 28 MB instead of 63–95 MB. `--stats` also reports the heap bytes allocated
  and the mean live heap after collection.
- `benchmarks/run.py`: the `sparrow-core` configuration (new core), `--okkama`,
  `--sparrow`, `--sparrow-core` binary paths, and per-run limits of CPU seconds and
  wall time (`--cpu-seconds`, `--timeout`); `export.py` compares the new core with the
  Sparrow VM of the earlier report.
- **The new core runs the natives it had not ported** through the origin runtime's
  implementations (`okkama-runtime-core`): arguments and results cross as its
  values by the ABI types, `any` arguments through their program types, and an origin
  `native object` lives in a core handle. 182 natives (INI, TOML, templates, HTML,
  X.509, PEM, time zones, Unicode data, random, statistics, UUID, …) and
  `runtime/debug` (its parts stay core values) now work there; 238 std modules pass
  their tests on the core (the other two need ICU and a network). Not yet available:
  TLS and the terminal (async, over core sockets).
- **Process workers on the new core**: `spawn Worker(...).sync_action(...)` runs the
  action in a child `sparrow-next --worker FILE.spb`, with the previous engine's
  OKW1 transfer format, output limit, cancellation (the child's process group is
  killed and reaped) and failure texts; a child started for a worker refuses to run
  `main`. Programs, outputs and failures match `sparrow-engine` (Linux, Docker).
- **Machine code without cross-core barriers**: the new core allocates machine code
  in one reserved region and no longer follows every lazily compiled function with
  a `membarrier` IPI on AArch64 Linux (Graviton, Docker on Apple silicon); code runs
  only on the VM thread that wrote it. Start-up there: 7.9 → 1.4 ms; a program with
  two workers: 21 → 6 ms (the previous engine: 10 ms).
- **PostgreSQL rows as result pages.** The client reads DataRow messages on
  `io/input` byte primitives, keeps each run of them raw, and turns a result portion
  into one `db/read.DbPage` in a single native call (`runtime/postgres.pg_page`), the
  same flat columns SQLite rows use; `Row.int`, `Row.text` and `Row.maybe` read the
  page. No per-column objects remain; `DbPage` now also holds boolean and decimal
  cells.
- **Network replies are noticed at once on the new core.** While waiting for a native
  reply the scheduler spun for 50 µs before sleeping, but sockets only make progress
  when the VM thread turns its (single-threaded) Tokio reactor, so every network wait
  cost the whole spin. The spin now polls the reactor without blocking. PostgreSQL
  point queries: 275 → 94 µs; inserts in a transaction: 130 → 48 µs. Against Python's
  `psycopg2` (5000 rows, Docker): scans take 1.3–1.7× as long (streaming scan 9.9 ms
  vs 6.0 ms, `Query.all` 7.6 ms vs 6.0 ms), point queries 1.4–1.6× (94 µs vs 69 µs),
  inserts are faster (24 ms vs 29 ms). A point query still takes two round trips
  (the portal is synced after its end); SQLite is unchanged.
- **`Query.all` is linear on the new core.** Collecting rows was quadratic in the
  PostgreSQL program (5000 rows: about 5 s; 20000 rows ran out of memory): every list
  cursor of the collected rows got a resource identity and a cleanup-region walk over
  the rest of the list. The core now knows a role value is one of the objects doing
  that role and a native handle holds no objects, so such data gets no identity:
  20000 rows take 46 ms. The general cost of region tracking over large data is
  [#9](https://github.com/Okkama-lang/okkama/issues/9).
- **TLS and the terminal on the new core**, the last natives it lacked (all 621 ABI
  natives now run there). `runtime/tls_transport` is a rustls client over the core's
  TCP sockets, driven by its own reactor like the sockets (no I/O threads), with the
  origin provider's suites, limits, deferred chain verification (`authorize`) and
  failure texts; received records and plaintext are buffered as they arrive, so a
  cancelled read loses nothing. The terminal (`runtime/application`) runs the origin
  implementation: its promises are settled by origin worker threads that now wake the
  core, which pumps their deliveries (`sched::pump`, `sched::set_wake`). Checked
  against `sparrow` in Docker: TLS 1.3/1.2 with ALPN, 100 KB echo, two-way shutdown,
  refused host names and trust; a pty session with a line, raw mode and a resize.

### Removed

- `sparrow-engine` and `sparrow-proto`, the intermediate runtimes of the core rebuild,
  and the `sparrow-next` binary (the core is `sparrow`).
- **Objects can no longer do `Error`** (error handling phase 2, compiler part): errors
  are error enums. `object X does Error` is a semantic error that suggests
  `enum X is Error = (...)`; `throw` accepts error
  enum values, `Error` references and `NativeFailure`; catch types are error enums,
  `Error` and the system failures. This closes the last way to recover a concrete
  object from a role (a concrete `catch` of a value thrown through a role). The base
  `std` used by `io/stdout` is migrated (`error`: `InvalidArgument.because(reason)`
  and siblings; `io/stream`: `IncompleteWrite.after(written)`,
  `InvalidReadLimit.limit(value)`; `encoding/utf`: `InvalidUtf8.at(offset)` and
  siblings).
- **All of `std` uses error enums** (error handling phase 2, std part): about 550
  error objects became error enums, so every `std` module compiles again. Each keeps its
  type name; each constructor form is a case named after its meaning
  (`InvalidDuration.because(reason)`, `InvalidCsv.at(offset)`, `EndOfInput.reached`,
  `ChannelClosed.closed`, `TimedOut.elapsed`), payloads are the public field names.
  Code that read fields of a caught error uses patterns
  (`catch FileSystemFailure.detailed(code, _)`) or `match`. Diagnostics are the
  generated texts (`EndOfArchive.reached`, `InvalidCsv.at(1)`) instead of hand-written
  sentences. Fields that error payloads cannot hold travel as text: value objects
  (`Path`, `HostName`, `TemplatePath`, …) as `.string()`, causes typed as `Error`
  (`QueryCleanupFailure`, `RowValueFailure`) as `.text()`; `HttpPeerGoneBeforeResponse`
  keeps its typed cause in three cases (`reset`, `closed`, `truncated`), so the HTTP
  client still rethrows the original failure. Constructor checks that enums cannot
  run were dropped (`InvalidCsv` offset, `DbFailure` diagnostic length,
  `LogDeliveryFailure` destination count, `DatagramTooLarge` size).
  `http/internal/http2_frame.Http2FaultView` reads the fields of an `Http2Fault`.
  The 10-app benchmark, examples and conformance cases are migrated with it.
- `web/exception`: `Exception` is an error enum, `throw Exception.status(404, "user 7
  not found")`; the reply is the new `Problem(status, detail)` (RFC 9457 body,
  `.header(name, value)`), which endpoints return and into which the framework turns a
  thrown `Exception`. Headers go on a returned `Problem`. 422 details of request JSON
  stay readable sentences (`JSON value at /age must be number, found string`).
- Action directives and constructor projections, including `#projected`. Use
  `Object(arguments).method()`; stdlib and positive conformance examples are migrated.
  Method signatures state the complete result type, with no implicit unwrapping.

## [0.3.2] — 2026-11-01

### Changed

- **One JSON module.** `import "json"` replaces `json/value`, `json/parse`, `json/read`,
  `json/write` and `json/codec` (removed). A value is one immutable `Json` over a node of
  the runtime's tree, parsed (`ParsedJson(text).value()`) or built in code (`Json(42)`,
  `Json([JsonField("id", 42)])`, `Json(items: [...])`, `Json()` for null, also from
  `BigInt` and `float`). Reads are one native call each: `text/int/number/boolean(name)`,
  `get`, `list`, `at`, `items`, `names`, `values`, `fields`, `has`, `optional(name)` with
  fallbacks; errors keep their RFC 6901 pointer, which the runtime computes only when
  asked. `string()` and `pretty(n)` write the whole tree in one native call, with the
  same text as before. A codec is a plain object with `value(Json)` and `json(T)`; the
  `JsonValue`/`JsonWriting`/`JsonReading` roles, `JsonView`, `JsonOption`, `CompactJson`,
  `PrettyJson` and `JsonCodec` are gone. See `docs/std/json.md` and the migration table in
  `docs/std/stdlib-v4-migration.md`.
- `web/reply.Json` is now `JsonReply(status, value)`; `web/request.RequestJson` wraps a
  `Json` (`value()` gives it) and gains `RequestJsonOptional`. `logging`, `testing`,
  `template/json`, `template/sections`, `template/html` and `config/document` take `Json`.
  `template/json` lost `InvalidTemplateJsonSize` and `InvalidTemplateJsonProtocol`, which
  only a custom `print()` could trigger.
- Imports: a std module resolves imports from the std root first, so `"json"` from
  `std/template/json.ok` is `std/json`; a file never imports itself, so `app/json.ok`
  importing `"json"` finds `std/json`.

### Added

- Natives `runtime/json.json_text_node`, `json_number_node`, `json_boolean_node`,
  `json_null_node`, `json_array_node`, `json_object_node`, `json_node_write`,
  `json_node_pointer`, `json_member_values`, `json_node_items`, `json_member_text`,
  `json_member_spelling`, `json_member_boolean`, `json_member_int` (Rust and JVM).
- `benchmarks/json`: parse, walk and write six document shapes (many small records, a
  few wide objects, deep nesting, long strings, numbers, orders) in Okkama on Sparrow
  and on the JVM, Python `json` and Perl `JSON::PP`, with a checksum check.

### Fixed

- Internal compiler error "block is unreachable" when both branches of an `if` end in a
  self tail call (`value Next(...)` in a `#projected` action, a recursive binary search):
  tail-call elimination now drops the join block it leaves without entries. It broke
  `collections/ordering` searches (`config/document`, `http/media`, `locale`), so seven
  cookbook labs failed to compile.

### Performance

- Parsing and writing JSON run in the runtime: on the six shapes Okkama parses at
  0.7–1.7× Python's time and writes at 0.3–1.3×, and is 7–1000× faster than JSON::PP.
  Walking a parsed document in Okkama code takes 2–7× Python's time on Sparrow and
  0.5–3× on the JVM.
- **Sparrow registers are shared.** Sparrow codegen gives SSA values whose lifetimes
  never overlap one register of their type, instead of one register per value: a
  `match` over six cases no longer keeps the registers of all six, and every call
  clears and releases fewer callee registers (`Sums.plus` of the JSON benchmark: 102
  registers before). A result never shares a register with its own operands.
- Sparrow JIT: `enum.case` and `enum.cmp` (enum constants, `match` and `==` on enums)
  run in machine code, `str.len` calls a direct helper; before, all three went through
  the generic interpreter step.
- Sparrow JIT code is smaller: registers of types without references (`bool`, `float`,
  `byte`, `char`, enums) are written without a release check, and the callee's
  registers after a call are released by a helper loop instead of inline checks.
  `Sums.plus` of the JSON benchmark compiles to 3618 Cranelift instructions instead of
  9333 (5 ms instead of 13).
- IR: unwind handlers that only pass a failure on (left by elided regions) are skipped,
  so calls carry no empty handler path, and `undef` values nobody reads (left by
  elided regions and removed blocks) are dropped instead of being executed on every
  call.
- Sparrow JIT: native calls pass their arguments as plain copies of the registers,
  without reference counting (natives only read them); the callee's registers after a
  call are released by a bitmask of its registers of reference types.
- JSON nodes keep text, numbers and member names as shared strings: `text()`, member
  names and number spellings no longer copy the string on every read, and the parser
  builds each string once. Duplicate member names of small objects are found without
  a hash set. Parsing is 10–25% faster (records 110 → 90 ms, orders 21 → 16).
- Release checks in Sparrow JIT code follow the register type: an `int` register is
  released only when it holds a long integer, a register of a reference type only when
  it is not empty.
- IR: empty jump blocks are skipped (an empty block with arguments only behind a
  single jump, so a linear array builder is never passed on two branches), and
  Sparrow codegen prefers one register for a jump argument and the parameter it
  becomes, so most edge moves disappear.
- `Json.names()` reads all member names in one native call (new native
  `runtime/json.json_member_names`, Rust and JVM) instead of one call per name.
- Walking JSON documents on Sparrow is about twice as fast as in 0.3.1: records 867 →
  405 ms, deep 301 → 145, numbers 161 → 81, orders 189 → 85, wide 85 → 36, strings
  35 → 16 (Python 3.9: 299, 94, 69, 56, 28, 5).

## [0.3.1] — 2026-10-31

### Added

- **PGO builds**: `make pgo` (and `make install-pgo`) builds the release binaries with
  profile-guided optimization (`okkama-rs/tools/pgo/build.sh`): an instrumented build, a
  training run of `tools/pgo/json.ok`, the benchmarks on Sparrow and IR and std inline
  tests, then the final build with the merged profile. Needs `rustup component add
  llvm-tools`. Against the plain release build: JSON 14–18% faster, the benchmarks 6%.
  `-C target-cpu`, thin LTO and `panic = "abort"` were measured too: no gain from the first
  two, and abort (5% on JSON) would turn internal errors into aborts while the JIT still
  catches panics as a fallback, so the profile keeps unwinding.
- **`\u{H}` escapes** in string and char literals: one to six hexadecimal digits name a
  Unicode scalar value, `"\u{1b}[1m"`, `"\u{e9}"`, `'\u{0}'`. Surrogates, values above
  `10FFFF`, missing braces and empty or overlong digit runs are lexer errors (spec §4.2).
  Until now control characters other than `\n`, `\r`, `\t` could not be written in source.
- **`json/codec`**: `role JsonCodec<T>` maps a domain type to JSON and back with a
  hand-written object, both directions side by side. `JsonList(item:)` handles arrays and
  nests, `JsonDecoded(codec:, source:)` and `JsonEncoded(codec:, origin:)` read and write
  text, and `JsonTextCodec`, `JsonIntCodec`, `JsonBooleanCodec`, `JsonDecimalCodec` cover
  arrays of scalars (`docs/std/json-codec.md`, case `L09.json.codec`).
- **Optional JSON members**: `JsonView.optional(name)` is a `JsonOption`; each reader takes
  the value for an absent or `null` member — `view.optional("nick").text("anonymous")`,
  `view.optional("address").optional("city").text("")`, `view.optional("tags").items()`.
  A present member of another kind is still `WrongJsonKind`. `JsonView.required(name)` is
  `member(name)`. There is no null-like value: a `JsonOption` holds zero or one view.
- **Scalar JSON members**: `JsonMember("id", 42)`, `JsonMember("name", "Ada")`,
  `JsonMember("vip", true)` and `Decimal` values wrap themselves by declared type;
  `JsonNumber(value is int)`.
- `json/parse.JsonNode` reads its own kind directly: `text()`, `spelling()`, `number()`,
  `boolean()`, `size()`, `item(index)`, `name(index)`, `names()`, `members()`,
  `membership(name)`, `member(name)`, `optional(name)`; `ParsedJson.node()` is the root node.
- Natives `runtime/json.json_member_position` (a member's index by name, one call),
  `runtime/json.json_quote` (a JSON string literal), `runtime/json.json_number_text`
  (the JSON spelling of a decimal), `runtime/json.json_repeated_name` (the first repeated
  name) and a native JSON output (`json_output`, `json_output_raw`, `json_output_text`,
  `json_output_number`, `json_output_member`, `json_output_string`; each append answers
  the UTF-8 size so far), in the Rust and JVM providers.
- `role json/value.JsonReading`: how `JsonView` reaches a value. `json/read` reads any
  `JsonValue` through `print()`, `json/parse` reads parsed nodes directly
  (`ParsedJson.reading()`, `JsonNode.reading()`). Readings report `JsonKindMismatch`,
  `MissingJsonMember` and `JsonNumberMismatch` without a position; `JsonView` reports
  them as `WrongJsonKind`, `MissingJsonValue` and `InvalidJsonNumber` at its pointer,
  with the same texts as before.
- `JsonObject(members is @JsonMember)`: a builtin array of members is kept as it is,
  without the defensive copy that `Sequencing<JsonMember>` still gets.

### Changed

- **Functional suffixes are postfix forms.** `-> bindings { … }` belongs to its
  `map`/`filter`/`reduce` call like a further member call, so it can stand inside any
  operator, argument or condition: `total + xs.reduce(0) -> s, x { s + x; }`,
  `ready && xs.filter() -> x { x > 3; }.size() > 0`. Before, it was accepted only as a
  whole expression. The top level of a `for` source still gives the arrow to the loop.
- `json/read.JsonView` of a value declared as `ParsedJson` or `JsonNode` reads the parsed
  tree directly instead of through `print()`, with the same values, pointers and errors
  (case `L09.json.parsed-reading`). Views of other `JsonValue`s are unchanged.

### Performance

Measured on an Apple M2 Max; all runs and tables are in
[benchmarks/reports/2026-10-31-v0.3.1](benchmarks/reports/2026-10-31-v0.3.1/README.md).
Reading 10 000 orders (2.7 MB) into domain objects and writing them back (1.5 MB), Sparrow:
7.0 s → 0.33 s (0.27 s with PGO); Python 3.9 with its C `json` takes 55 ms. For 50 000
orders (14 MB) 1.15 s (0.98 s with PGO) against Python's 0.38 s; parsing is faster than
Python's. The general benchmarks are unchanged except `05-strings` (1.23×); Sparrow with
the JIT is 2.36× faster than Python 3.9 on average over benchmarks 01–10.

| Stage, 10 000 orders | 0.3.0 | 0.3.1 | 0.3.1 PGO | Python 3.9 |
|---|---|---|---|---|
| parse | 21 ms | 21 ms | 17 ms | 19 ms |
| decode into objects | 1 934 ms | 156 ms | 128 ms | 12 ms |
| build the `JsonValue` tree and write the text | 5 030 ms | 150 ms | 125 ms | 24 ms |

- **Empty ownership regions are elided.** When a program has any `destroy`, every scope
  opened a region, and every call created one and walked its result on exit. A new OIR
  pass drops regions that nothing is ever adopted, tracked or transferred into (they
  can own nothing); `region.enter` and `region.unwind` become `undef`, and readers of
  the unwind result read the failure it passed on. All engines run the same OIR. Regions
  that are opened but stay empty at run time close without walking `keep`.
- **Native calls** cost about 46 ns instead of 200 ns on Sparrow: the provider of a
  native is resolved and checked against the ABI once per function, not per call;
  signatures, module and function names come from tables indexed by the native's
  number instead of a SipHash map and symbol splitting; providers are routed by a
  table, `runtime/json` by `match` on the native itself; and JIT code calls a native
  with arguments copied from its registers into an array on the stack, instead of a
  generic interpreter step and a vector per call.
- `JsonView` reads of parsed documents find a member by one native call, check scalar
  kinds in the native read itself, and spell their RFC 6901 pointer only when a
  failure or `pointer()` needs it.
- `CompactJson.string()` writes the whole document into one native JSON output, one
  native call per scalar or member name, instead of a byte buffer, a regex split per
  string and several `Decimal` natives per number. The output is byte-for-byte that of
  0.3.0.
- `JsonView` reads a parsed node with one object per value read: the node reading holds
  the native node itself, and a view is its children's link to the pointer.
- `JsonObject` finds a repeated member name by one native call instead of sorting names.
- The general benchmarks (`benchmarks/run.py`) are unchanged within noise; `05-strings`
  is 1.16× faster.

### Known limitations

- An array literal of values of different concrete types that share a role
  (`[JsonText("a"), JsonNull()]`) gets its element type from a single matching overload;
  when a constructor is overloaded for both `@T` and `Sequencing<Role>`, it is typed
  `@any` and matches neither. `JsonArray` therefore keeps its one `Sequencing<JsonValue>`
  constructor.

### Removed

- `conformance/contracts/stdlib-inventory.json`: the snapshot of the std public surface had
  fallen far behind `std/` and nothing read it. `tools/inventory_std.py` now writes only
  the per-module coverage contracts in `contracts/stdlib.json`.

## [0.3.0] — 2026-10-31

### Added

- **`std.` paths**: a standard library declaration can be named in place, without an
  import — `std.io.stdout.Stdout()`, `let p is std.fs.path.Path = …`,
  `std.compare.Order.less`, `std.runtime.debug.data_dump(v)`. A path is a hidden
  namespace import of that module (looked up in the bundled std only), so the module is
  loaded once per program and shares its types with explicit imports. `std` is reserved
  (spec §5.2.1).
- **Editor completion for `std.` paths** (`okkama lsp`, VS Code): after `std.` and each
  folder, the folders and modules of the bundled std at that level; after a module, its
  objects, roles, enums and native actions with their doc comments; after an enum, its
  cases. Whole paths (`io.stdout`, and `io.stdout.Stdout` once a letter is typed) are
  offered from anywhere in std.
- **Editor support for named arguments** (`okkama lsp`, VS Code): at the start of an
  argument (right after `(` or `,`, or while typing a name) the parameters not yet named
  are offered as `name:`, first in the list. This happens only where a named call is
  allowed: not after a positional argument, and not for variadic actions, builtin actions
  or action values. Signature help highlights the parameter by its name in a named call
  (`obj.action(zip: 1, name: …)`) and picks the overload by the names already given.
- **Optional module version**: `module app;` is valid. A module without a version has
  ABI major `0`. Files of one multi-file module declare the same version, or none in
  every file.
- **Blade projects** (spec §5.2.2). A directory with `blade.toml` is a package root.
  Its `[dependencies]` are installed in `pkg/<name>/` of the project root and are
  imported as `import "pkg/web/router" take Router;`.
  - Only dependencies declared by the importing package are importable this way;
    transitive dependencies are not.
  - Module files of a project declare no version, because it is set in `blade.toml`.
  - The compiler, `okkama lsp` and the REPL find the project from the file, so a
    program resolves the same way from any working directory.
- **blade manages dependencies** (`docs/blade.md`).
  - Commands: `blade install`, `blade install SOURCE [VERSION]`, `blade remove NAME`
    and `blade update [NAME...]`.
  - Sources: git repositories (`vX.Y.Z` tags) and local package directories
    (`path = "…"`).
  - Requirements: `12.3.0` (compatible), `12.*`, `=12.3.1`, `*`. Each package has one
    version per project, and a conflict names every requirement and who made it.
  - `blade.lock` records the version, git commit and SHA-256 of every package. A moved
    tag or changed files stop `install` until `update`.
  - Installation is all or nothing.
  - Packages with natives, module versions in files, foreign module names or symbolic
    links are refused.
- **Editor completion for dependency imports** (`okkama lsp`, VS Code). The completion
  list opens right after the quote and after each `/`:
  - `import "` offers `pkg/`;
  - `pkg/` offers the direct dependencies of the file's package, with their version
    requirement and source, and marks the ones not installed yet;
  - `pkg/web/` offers the folders and modules of the installed package.

  `"` and `/` open completion only inside import paths, so division does not.
- `blade new` writes `blade.toml` (it was `NAME.toml`), creates `pkg/` (it was `lib/`)
  and starts `src/main.ok` with `module NAME;`.
- **Variadic and typed overloads** (spec §11.3, §11.8).
  - An action or constructor may have several variadic overloads that differ in
    parameter types (`kind(values is ...int)`, `kind(values is ...string)`), next to
    fixed ones.
  - A variadic tail counts as one parameter of the arity, and `...int` differs from
    `int`.
  - A call that fits a fixed signature never selects a variadic one: next to
    `total(values is ...int)`, `total(a is int)` takes `total(1)`, while `total()`
    and `total(1, 2)` take the tail.
  - Constructors of one arity are selected by parameter types, like actions:
    `Duration(ms is int)` and `Duration(text is string)`.
  - A variadic constructor no longer has to be the only constructor:
    `Path(origin is string)` and `Path(parts is ...string)` can coexist.
  - A generic object infers its arguments from each constructor that fits the call.
  - Two variadic signatures with the same types are a declaration error, because names
    cannot tell them apart in a positional call. So are two constructors with identical
    signatures.
- Benchmarks compare Sparrow and the JVM with the same programs in Python, Perl and Ruby
  (`benchmarks/NN-*/main.{py,pl,rb}`, engines `python`, `perl`, `ruby` in
  `benchmarks/run.py`). The outputs of all engines must agree. `run.py` also records the
  install sizes of every engine.
- `benchmarks/export.py` turns a run into a release report: every run as CSV, statistics
  per benchmark and engine (mean, median, quartiles, min, max, standard deviation, CV, CPU,
  memory, instructions, IPC), speed ratios per engine and `REPORT.md`. Reports are kept
  in `benchmarks/reports/<date>-v<version>/`; the first one is for 0.3.0.

### Changed

- **Import lookup is local-first.** The order is now:
  1. the importing file's directory;
  2. its package root;
  3. `OKKAMA_IMPORT_DIRS`;
  4. the standard library.

  Previously `OKKAMA_IMPORT_DIRS` came first. The standard library resolves its own
  imports only inside itself, so a file such as `io/stream.ok` in a program or in
  `OKKAMA_IMPORT_DIRS` no longer breaks std.

- Overloads of one name and arity declare the same result also when one of them is
  variadic. An object's action that breaks a role signature shows a variadic tail as
  `...int` in the error (it was `@int`).
- Conformance: `L03.variadic.overloaded` and `L04.variadic-ctor.with-other-constructor`
  now expect success under the new overload rules, and DEF-002 is withdrawn.
- A program that would load two different files declaring the same module path (for
  example a local module shadowing std next to a `std.` path to it) is now rejected with a
  clear error instead of an internal compiler error.

### Removed

- **`fs/path`: `JoinedPath` is removed.** Its join is the variadic constructor
  `Path(parts is ...string)`: write `Path("etc", "okkama", "config.toml")` in place of
  `value JoinedPath("etc", "okkama", "config.toml")`. The rules are unchanged: the current
  platform's style, `InvalidPath` for an empty part list or an empty part, and a later
  absolute part replaces the parts before it. `Path(text)` and `Path(text, style)` keep
  their meaning.

### Performance

Results, measured by `benchmarks/run.py --runs 10` on an Apple M2 Max; all runs and
tables are in [benchmarks/reports/2026-10-31-v0.3.0](benchmarks/reports/2026-10-31-v0.3.0/README.md):

- Sparrow with the JIT is on average (geometric mean over benchmarks 01–10) 2.31× faster
  than Python 3.9, 2.34× faster than Perl 5.42, 1.72× faster than Ruby 2.6 and 1.81×
  faster than the JVM build of Okkama.
- Sparrow without the JIT went from 0.33× to 0.76× of Python.
- Biggest gains: `06-collections` is 4.0× faster with the JIT and 6.6× without it;
  `05-strings` is 2.4× and 4.3× faster; the interpreter is 3.9× faster on `01-arith`
  and 2.3× on `02-calls`.
- Still slower than the best of the other languages: `05-strings` (Perl is 1.9× faster),
  `06-collections` (Perl 1.8×) and `09-closures` (the JVM build 1.4×).
- Start-up of `00-hello` grew from 5.1 to 5.7 ms.

Changes:

- **Sparrow interpreter** (`OKKAMA_JIT=off`, and cold code under the JIT): constants,
  copies, small-integer arithmetic and comparisons, jumps, direct calls and returns run
  in the dispatch loop itself instead of the generic instruction step. Frame registers
  come from a pool instead of a new allocation per call. Branch moves of up to eight
  values snapshot on the stack, and plain values are copied and overwritten without
  `clone`/`drop` calls.
- **Loop constants are computed once.** A new OIR pass moves the `const` instructions of
  blocks that lie on a loop into the entry block of the function. Constants of
  branches outside loops stay in place. All engines run the same OIR, so error
  locations stay exact.
- **Sparrow JIT.**
  - Value equality of two small integers (generic `==` over `T = int`) is compiled
    inline.
  - A role call finds its target in a per-slot table indexed by the object
    declaration, without a helper call.
  - `builder.push` no longer copies the builder.
- **Freeing objects, arrays, maps and closures** queues only the last references to
  containers. Scalars and shared references are released in place, and an object
  without such fields frees no queue.
- **`collections/frequencies`** counts without rebuilding the frequency list for every
  input value (it was O(n·d) list rebuilds, now O(n·d) comparisons only).
- **`strings/parse::ParsedInt`** parses natively (`runtime/number_text`:
  `int_parse_valid`, `int_parse`) with the same accepted spellings and errors.
- Release builds use fat LTO with one codegen unit: `okkama` shrinks from 18.2 to
  14.3 MiB, `sparrow` from 12.3 to 10.2 MiB, and JIT code is faster.

### Fixed

- Editor: a name typed where the checked text had a different name with the same first
  letters (`out.` in place of `obj.action(…)`) was resolved as the old one, so completion
  showed the wrong members and signature help went missing.
- Editor: signatures of variadic actions show the tail as `values is ...string` (it was
  `@string`).

### Known limitations

- A `for` used as a value (`for xs -> x { last … if …; fallback; }` as the result of an
  action) over an empty array passes the checker but fails at run time with "A void
  result cannot be used as a value"; guard it with `if xs.size() == 0`.
- Calling a closure from JIT code still copies its captures; `09-closures` is slower on
  Sparrow than on the JVM build.

## [0.2.0] — 2026-10-30

### Added

- **Location and call stack of an uncaught failure** on the IR and Sparrow engines
  (JIT included): the source line with the failing span underlined, then the stack from
  the failure to `main`. Recursion collapses (`(×500)`); a long stack shows its start and
  end. `sparrow` and `okkama exec`, which have no sources, print the stack in Sparrow
  terms (function, instruction number and text). `OKKAMA_TRACE=off` prints the failure alone.
- **`debug/dumper`** — a dump of any value after Perl's Data::Printer:
  `Dumper(value).type()`, `.kind()`, `.size()`, `.fields()`, `.all()`, `.max_depth(n)`,
  `.max_items(n)`. Shows object fields (private ones too), array elements and map pairs;
  IR, Sparrow and JVM print the same text. New `runtime/debug` natives: `data_kind`,
  `data_type`, `data_size`, `data_leaf`, `data_names`, `data_keys`, `data_items`.
- **`okkama repl`** — interactive checks on the IR interpreter: statements, expressions
  (their value is printed with `Dumper`), declarations and imports. Variables live on
  between inputs; side effects of earlier inputs are not replayed. Commands: `:vars`,
  `:decls`, `:reset`, `:help`, `:quit`.
- Example `examples/debug-dumper.ok`.

### Changed

- Spec §6.7 describes `debug/dumper`, which, unlike `Dump`, shows object fields.
- An OIR module carries debug info (`DebugInfo`): the source of every function.
- `tools/engines/parity.py` compares engines with `OKKAMA_TRACE=off`.

### Known limitations

- The JVM engine still reports a failure without its location and stack.
- In the REPL, closures and futures are not kept between inputs, top-level `await` is not
  supported, and there is no line history.

## 0.1.0

First release of the Rust implementation: the compiler (lexer, parser, analysis, OIR), the
IR, Sparrow (VM with JIT) and JVM engines, the standard library, LSP, `fmt`, `lint`, the
`blade` project manager, and packages for macOS and Linux.

[Unreleased]: https://github.com/Okkama-lang/okkama/compare/v0.12.6...HEAD
[0.12.6]: https://github.com/Okkama-lang/okkama/compare/v0.12.5...v0.12.6
[0.12.5]: https://github.com/Okkama-lang/okkama/compare/v0.12.4...v0.12.5
[0.12.4]: https://github.com/Okkama-lang/okkama/compare/v0.12.3...v0.12.4
[0.12.3]: https://github.com/Okkama-lang/okkama/compare/v0.12.2...v0.12.3
[0.12.2]: https://github.com/Okkama-lang/okkama/compare/v0.12.1...v0.12.2
[0.12.1]: https://github.com/Okkama-lang/okkama/compare/v0.12.0...v0.12.1
[0.12.0]: https://github.com/Okkama-lang/okkama/compare/v0.10.0...v0.12.0
[0.10.0]: https://github.com/Okkama-lang/okkama/compare/v0.8.3...v0.10.0
[0.8.3]: https://github.com/Okkama-lang/okkama/compare/v0.8.2...v0.8.3
[0.8.2]: https://github.com/Okkama-lang/okkama/compare/v0.8.1...v0.8.2
[0.8.1]: https://github.com/Okkama-lang/okkama/compare/v0.8.0...v0.8.1
[0.8.0]: https://github.com/Okkama-lang/okkama/compare/v0.7.10...v0.8.0
[0.7.10]: https://github.com/Okkama-lang/okkama/compare/v0.7.9...v0.7.10
[0.7.9]: https://github.com/Okkama-lang/okkama/compare/v0.7.8...v0.7.9
[0.7.8]: https://github.com/Okkama-lang/okkama/compare/v0.7.7...v0.7.8
[0.7.7]: https://github.com/Okkama-lang/okkama/compare/v0.7.6...v0.7.7
[0.7.6]: https://github.com/Okkama-lang/okkama/compare/v0.7.5...v0.7.6
[0.7.5]: https://github.com/Okkama-lang/okkama/compare/v0.7.4...v0.7.5
[0.7.4]: https://github.com/Okkama-lang/okkama/compare/v0.7.3...v0.7.4
[0.7.3]: https://github.com/Okkama-lang/okkama/compare/v0.7.2...v0.7.3
[0.7.2]: https://github.com/Okkama-lang/okkama/compare/v0.7.1...v0.7.2
[0.7.1]: https://github.com/Okkama-lang/okkama/compare/v0.7.0...v0.7.1
[0.7.0]: https://github.com/Okkama-lang/okkama/compare/v0.6.11...v0.7.0
[0.6.11]: https://github.com/Okkama-lang/okkama/compare/v0.6.10...v0.6.11
[0.6.10]: https://github.com/Okkama-lang/okkama/compare/v0.6.9...v0.6.10
[0.6.9]: https://github.com/Okkama-lang/okkama/compare/v0.6.8...v0.6.9
[0.6.8]: https://github.com/Okkama-lang/okkama/compare/v0.6.7...v0.6.8
[0.6.7]: https://github.com/Okkama-lang/okkama/compare/v0.6.6...v0.6.7
[0.6.6]: https://github.com/Okkama-lang/okkama/compare/v0.6.5...v0.6.6
[0.6.5]: https://github.com/Okkama-lang/okkama/compare/v0.6.4...v0.6.5
[0.6.4]: https://github.com/Okkama-lang/okkama/compare/v0.6.3...v0.6.4
[0.6.3]: https://github.com/Okkama-lang/okkama/compare/v0.6.2...v0.6.3
[0.6.2]: https://github.com/Okkama-lang/okkama/compare/v0.6.1...v0.6.2
[0.6.1]: https://github.com/Okkama-lang/okkama/compare/v0.6.0...v0.6.1
[0.6.0]: https://github.com/Okkama-lang/okkama/compare/v0.5.8...v0.6.0
[0.5.8]: https://github.com/Okkama-lang/okkama/compare/v0.5.7...v0.5.8
[0.5.7]: https://github.com/Okkama-lang/okkama/compare/v0.5.6...v0.5.7
[0.5.6]: https://github.com/Okkama-lang/okkama/compare/v0.5.5...v0.5.6
[0.5.5]: https://github.com/Okkama-lang/okkama/compare/v0.5.4...v0.5.5
[0.5.4]: https://github.com/Okkama-lang/okkama/compare/v0.5.3...v0.5.4
[0.5.3]: https://github.com/Okkama-lang/okkama/compare/v0.5.1...v0.5.3
[0.5.1]: https://github.com/Okkama-lang/okkama/compare/v0.5.0...v0.5.1
[0.5.0]: https://github.com/Okkama-lang/okkama/compare/v0.4.3...v0.5.0
[0.4.3]: https://github.com/Okkama-lang/okkama/compare/v0.4.2...v0.4.3
[0.4.2]: https://github.com/Okkama-lang/okkama/compare/v0.4.1...v0.4.2
[0.4.1]: https://github.com/Okkama-lang/okkama/compare/v0.4.0...v0.4.1
[0.4.0]: https://github.com/Okkama-lang/okkama/compare/v0.3.2...v0.4.0
[0.3.2]: https://github.com/Okkama-lang/okkama/compare/v0.3.1...v0.3.2
[0.3.1]: https://github.com/Okkama-lang/okkama/compare/v0.3.0...v0.3.1
[0.3.0]: https://github.com/Okkama-lang/okkama/compare/v0.2.0...v0.3.0
[0.2.0]: https://github.com/Okkama-lang/okkama/releases/tag/v0.2.0
