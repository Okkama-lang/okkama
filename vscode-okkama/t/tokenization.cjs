// Real TextMate tokenization of the grammar; `npm ci` installs vscode-textmate and vscode-oniguruma (dev).
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const textmate = require('vscode-textmate');
const onig = require('vscode-oniguruma');
const root = path.resolve(__dirname, '..');
const failures = [];
let checks = 0;
(async () => {
  const wasm = fs.readFileSync(path.join(path.dirname(require.resolve('vscode-oniguruma/package.json')), 'release/onig.wasm'));
  await onig.loadWASM(wasm.buffer.slice(wasm.byteOffset, wasm.byteOffset + wasm.byteLength));
  const registry = new textmate.Registry({
    onigLib: Promise.resolve({createOnigScanner: p => new onig.OnigScanner(p), createOnigString: s => new onig.OnigString(s)}),
    loadGrammar: async scope => {
      const files = {'source.okkama': 'okkama', 'text.html.okkama-tok': 'okkama-template'};
      if (files[scope]) return textmate.parseRawGrammar(fs.readFileSync(path.join(root, `syntaxes/${files[scope]}.tmLanguage.json`), 'utf8'), 'grammar.json');
      // VS Code's actual HTML grammar, pinned locally for offline tests.
      if (scope === 'text.html.basic') return textmate.parseRawGrammar(fs.readFileSync(path.join(__dirname, 'fixtures/html.tmLanguage.json'), 'utf8'), 'html.json');
      return null;
    },
  });
  let grammar = await registry.loadGrammar('source.okkama');
  function tokenize(source) {
    let stack = textmate.INITIAL;
    return source.split('\n').map(line => {
      const result = grammar.tokenizeLine(line, stack);
      stack = result.ruleStack;
      return {line, tokens: result.tokens};
    });
  }
  function check(source, line, word, scope, absent = false) {
    checks++;
    const row = tokenize(source)[line];
    let offset = row.line.indexOf(word);
    while (offset >= 0 && ((/\w/.test(word[0]) && /\w/.test(row.line[offset - 1] || ' ')) ||
      (/\w/.test(word.at(-1)) && /\w/.test(row.line[offset + word.length] || ' ')))) {
      offset = row.line.indexOf(word, offset + 1);
    }
    const token = row.tokens.find(t => t.startIndex <= offset && t.endIndex >= offset + word.length);
    const found = offset >= 0 && token && token.scopes.includes(scope);
    try { assert.equal(Boolean(found), !absent, `${JSON.stringify(word)}: ${scope} in ${JSON.stringify(row.line)}; got ${JSON.stringify(token?.scopes)}`); }
    catch (error) { failures.push(error.message); }
  }
  check('by store { count() is int; }', 0, 'by', 'keyword.declaration.by.okkama');
  // #1586: contextual by, including an action whose ordinary name is uses.
  check('closed() is bool by origin;', 0, 'by', 'keyword.declaration.by.okkama');
  check('async f(x is int) is Box<int> by lease;', 0, 'by', 'keyword.declaration.by.okkama');
  check('async f(x is int) is Box<int>\n    by lease;', 1, 'by', 'keyword.declaration.by.okkama');
  check('by() is int { let by = 1; by; }', 0, 'by', 'keyword.declaration.by.okkama', true);
  check('uses() is int { let uses = 1; uses; }', 0, 'uses', 'keyword.declaration.by.okkama', true);
  // #1568: membership is contextual.
  for (const source of ['let found = value in items;', 'value in (items)', 'value in[1, 2]', 'value in -1..5']) {
    check(source, 0, 'in', 'keyword.operator.membership.okkama');
  }
  for (const source of ['let in = 3;', 'has in is int;', 'f(in is int)', 'x.in', 'in + 1', 'in (1)']) {
    check(source, 0, 'in', 'keyword.operator.membership.okkama', true);
  }
  check('let name = match p { case Maybe.some(v): v; case Maybe.none: "none"; };', 0, 'some', 'constant.other.enum.okkama');
  check('let name = p ?? 1;', 0, '??', 'invalid.illegal.removed-operator.okkama');
  check('let name = Presence<string>.none;', 0, 'none', 'invalid.illegal.reserved-word.okkama', true);
  check('let name = Presence<string>.none;', 0, 'none', 'constant.other.enum.okkama');
  check('let result = spawn Worker().run();', 0, 'spawn', 'keyword.control.async.okkama');
  check('return Customer(7);', 0, 'return', 'keyword.control.exception.okkama');
  check('let ratio is rat = 1.rat();', 0, 'rat', 'storage.type.primitive.okkama');
  check('save() is void {}', 0, 'void', 'storage.type.primitive.okkama');
  check('object Box<T: Reading> {}', 0, 'Reading', 'entity.name.type.okkama');
  check('object C { C(:name); renamed() is ^C { ^name="New"; } }', 0, '^', 'keyword.operator.successor.okkama');
  check('^name = "New";', 0, '^', 'keyword.operator.successor.okkama');
  check('let flags = a ^ b;', 0, '^', 'keyword.operator.bitwise.okkama');
  // #1599: a last index is scoped to postfix brackets; regex parsing stays separate.
  check('let x = xs[0, # - 1..];', 0, '#', 'variable.language.last-index.okkama');
  check('let x = matrix[#][#];', 0, '#', 'variable.language.last-index.okkama');
  check('let x = #;', 0, '#', 'invalid.illegal.unknown-character.okkama');
  // #1661: a bracketed metaoperator is one token with the scope of its operator.
  const metaoperators = {
    'keyword.operator.arithmetic.okkama': ['+', '-', '*', '/', '%'],
    'keyword.operator.bitwise.okkama': ['&', '|', '^'],
    'keyword.operator.comparison.okkama': ['<', '<=', '>', '>='],
  };
  for (const [scope, ops] of Object.entries(metaoperators)) for (const op of ops) {
    for (const source of [`let n = [${op}] xs else 0;`, `if ![${op}] xs {}`, `f([${op}] [1, 2], [[${op}] ys]);`, `xs[[${op}] ys]`]) {
      check(source, 0, `[${op}]`, scope);
      check(source, 0, `[${op}]`, 'meta.metaoperator.okkama');
    }
    check(`let n = xs[${op}];`, 0, `${op}]`.slice(0, -1), 'meta.metaoperator.okkama', true);
    check(`let n = @${op} xs;`, 0, op, 'meta.metaoperator.okkama', true);
  }
  for (const source of ['let a = [-1, -2];', 'let a = [-x];', 'let a = xs[-1];', 'let a = [];', 'let a = xs[0, #];']) {
    check(source, 0, '[', 'meta.metaoperator.okkama', true);
  }
  check('let a = [+] [1, 2];', 0, '1', 'constant.numeric.integer.okkama');
  check('let a = [+] matrix[#];', 0, '#', 'variable.language.last-index.okkama');
  check('let a = [/] xs; let b = t =~ m/a/;', 0, 'xs', 'string.regexp.okkama', true);
  for (const source of ['let xs is @int = [];', 'let xs is @@int = [];', 'let xs = @int(1, 2);', 'let xs is @Type = [];']) {
    check(source, 0, '@', 'storage.modifier.collection.okkama');
  }
  check('let n = 1_000;', 0, '1_000', 'constant.numeric.integer.okkama');
  check('let n = 1_000.25_5;', 0, '1_000.25_5', 'constant.numeric.float.okkama');
  check('let n = 0x7FFF_FFFF;', 0, '0x7FFF_FFFF', 'constant.numeric.integer.okkama');
  check('of Max(1,2)', 0, 'of', 'support.function.projection.okkama', true);
  check('view()', 0, 'view', 'keyword.declaration.okkama', true);
  check('shows()', 0, 'shows', 'keyword.declaration.cap.okkama', true);
  check('test.skip("later")', 0, 'skip', 'support.function.assertion.okkama');
  check('test.close(a, b, 0.001)', 0, 'close', 'support.function.assertion.okkama');
  check('test.text(a, b)', 0, 'text', 'support.function.assertion.okkama');
  check('test.bytes(a, b)', 0, 'bytes', 'support.function.assertion.okkama');
  // A named sub-case (#809): `case` after `test.` is the capability's action, not a match case.
  check('test.case("empty") {\n  test.ok(true);\n}', 0, 'case', 'support.function.assertion.okkama');
  check('test.case("empty") {\n  test.ok(true);\n}', 0, 'test', 'variable.language.test.okkama');
  check('test.case("empty") {\n  test.ok(true);\n}', 0, 'case', 'keyword.control.conditional.okkama', true);
  check('match s { case Shape.dot: 0; }', 0, 'case', 'keyword.control.conditional.okkama');
  // A case guard (#1242): `if` after the patterns is the conditional keyword, the patterns keep their scopes.
  check('match o { case Order.paid(amount) if amount > 1000: review(o); }', 0, 'if', 'keyword.control.conditional.okkama');
  check('match o { case Order.paid(amount) if amount > 1000 { review(o); } }', 0, 'paid', 'constant.other.enum.okkama');
  // #1807: a line break after a local must not start a capability header.
  const continued = 'let shows = 7;\nlet x = shows\n    + 1;\nlet next_value = x;';
  check(continued, 1, 'shows', 'keyword.declaration.cap.okkama', true);
  check(continued, 3, 'let', 'keyword.declaration.okkama');
  check(continued, 3, 'next_value', 'entity.name.type.cap.okkama', true);
  check('shows\n    + 1;\nlet next_value = 2;', 2, 'let', 'keyword.declaration.okkama');
  check('object C { shows\n  Card {\n    n is int { 1; }\n  }\n}', 2, 'n', 'variable.other.property.cap.okkama');
  for (const declaration of ['shows Card {', 'shows Customer::Card {', 'shows Box::lowercase {', 'shows\nCustomer::Card\n{']) {
    const source = declaration + '\n label is string { "}"; }\n}';
    check(source, 0, 'shows', 'keyword.declaration.cap.okkama');
    const fieldLine = declaration.split('\n').length;
    check(source, fieldLine, 'label', 'variable.other.property.cap.okkama');
  }
  const nested = 'shows Customer::Card {\n name is string {\n  if true { "}"; } else { "{ }"; }\n }\n callback is () is string { () is string { Customer::name; }; }\n}\nlet after is int = 1;';
  check(nested, 4, 'callback', 'variable.other.property.cap.okkama');
  check(nested, 6, 'after', 'meta.declaration.cap.okkama', true);
  check(nested, 4, 'name', 'variable.other.member.cap.okkama');
  check('let card is domain.Box<int>::lowercase = owner::lowercase;', 0, 'lowercase', 'entity.name.type.cap.okkama');
  check('let state is @Customer::Card = [customer::Card];', 0, 'Card', 'entity.name.type.cap.okkama');
  check('let state is %string:Box<@int>::Card;', 0, 'Card', 'entity.name.type.cap.okkama');
  check('let card is\n Box<int>::lowercase;', 1, 'lowercase', 'entity.name.type.cap.okkama');
  check('accept(operation is async (Customer::Card, @Box<int>::Named) is string) is void {}', 0, 'Named', 'entity.name.type.cap.okkama');
  check('shows Card {\n values is %string:Box<@int>::Named { source; }\n}', 1, 'Named', 'entity.name.type.cap.okkama');
  check('object C { C(:name); shows Card { label is string {name;} } nextMethod() is int {1;} }', 0, 'nextMethod', 'entity.name.function.okkama');
  check('shows Customer::Card { x is int {1;} }', 0, 'Customer', 'entity.name.type.okkama');
  check('shows Customer::Card { x is int {1;} }', 0, 'Card', 'entity.name.type.cap.okkama');
  check('repo.save(customer::Persistence);', 0, 'Persistence', 'variable.other.member.cap.okkama');
  check('customer::Public::email', 0, 'email', 'variable.other.member.cap.okkama');
  check('// shows Card {', 0, 'shows', 'keyword.declaration.cap.okkama', true);
  check('"shows Card {"', 0, 'shows', 'keyword.declaration.cap.okkama', true);
  check('```\nshows Card {\n```\nlet after is int = 1;', 1, 'shows', 'string.quoted.other.raw.fenced.okkama');
  check('shows Card {\n text is string { ```\n } shows Fake {\n ```; }\n nextValue is int { 1; }\n}', 4, 'nextValue', 'variable.other.property.cap.okkama');
  // #1811: nested blocks, quotes and interpolation all own their closing delimiter.
  const template = 'let row = `plain {{quoted}} \\``;';
  check(template, 0, 'plain', 'string.quoted.other.interpolated.okkama');
  check(template, 0, '{{', 'constant.character.escape.okkama');
  check(template, 0, '}}', 'constant.character.escape.okkama');
  check(template, 0, '\\`', 'constant.character.escape.okkama');
  check('`` + `{1 + 2}`', 0, '2', 'constant.numeric.integer.okkama');
  check('```{1 + 2}```', 0, '+', 'string.quoted.other.raw.fenced.okkama');
  check('"{1 + 2}"', 0, '+', 'string.quoted.double.okkama');
  const multiline = '`start\n{if ready { "}"; } else { `{customer::Public::name}`; }:^20}\nend`; return 0;';
  check(multiline, 1, 'if', 'keyword.control.conditional.okkama');
  check(multiline, 1, '}', 'string.quoted.double.okkama');
  check(multiline, 1, 'name', 'variable.other.member.cap.okkama');
  check(multiline, 1, ':^20', 'constant.other.format-specifier.okkama');
  check(multiline, 2, 'end', 'string.quoted.other.interpolated.okkama');
  check(multiline, 2, 'return', 'keyword.control.exception.okkama');
  for (const spec of ['<10', '>8.2f', '06', '.2f', '.2%', 'x', '08x']) {
    check('`{price(amount: 2):' + spec + '}`', 0, ':' + spec, 'constant.other.format-specifier.okkama');
  }
  // hidden declarations: contextual modifier only
  check('hidden object Payment does Created {', 0, 'hidden', 'storage.modifier.hidden.okkama');
  check('hidden enum Stage = (created, done);', 0, 'hidden', 'storage.modifier.hidden.okkama');
  check('object Tag { has hidden is int; }', 0, 'hidden', 'storage.modifier.hidden.okkama', true);
  check('hidden const LIMIT is int = 3;', 0, 'hidden', 'storage.modifier.hidden.okkama');
  // once let (#491): `once` is a modifier only right before `let`.
  check('        once let kept = source.items();', 0, 'once', 'storage.modifier.once.okkama');
  check('    let once = 1;', 0, 'once', 'storage.modifier.once.okkama', true);
  // hidden actions (#365): the modifier, and the action name stays a function
  check('    hidden secret() is int {', 0, 'hidden', 'storage.modifier.hidden.okkama');
  check('    hidden secret() is int {', 0, 'secret', 'entity.name.function.okkama');
  check('    hidden async later() is int {', 0, 'hidden', 'storage.modifier.hidden.okkama');
  check('    hidden() is int {', 0, 'hidden', 'storage.modifier.hidden.okkama', true);
  check('    let hidden = 1;', 0, 'hidden', 'storage.modifier.hidden.okkama', true);
  check('    let private = 1;', 0, 'private', 'keyword.declaration.okkama', true);
  // try? / try!
  check('let rows = try? db.query(sql) else 0;', 0, 'try', 'keyword.control.exception.okkama');
  check('let rows = try? db.query(sql) else 0;', 0, '?', 'keyword.operator.try-mark.okkama');
  check('let rows = try? db.query(sql) else 0;', 0, '?', 'invalid.illegal.removed-operator.okkama', true);
  check('try! config.parse(text);', 0, '!', 'keyword.operator.try-mark.okkama');
  check('let bad = a ? b;', 0, '?', 'invalid.illegal.removed-operator.okkama');
  // compact if (#921): keywords, colon separators, nothing taken for a label
  check('let x = if ready: 1 else: 0;', 0, 'if', 'keyword.control.conditional.okkama');
  check('let x = if ready: 1 else: 0;', 0, 'else', 'keyword.control.conditional.okkama');
  check('let x = if ready: 1 else: 0;', 0, ':', 'punctuation.separator.okkama');
  check('let x = if ready: 1 else: 0;', 0, 'ready', 'entity.name.function.okkama', true);
  check('let y = if a: (o else 10) else: 0;', 0, '10', 'constant.numeric.integer.okkama');
  // built-in types
  check('enum DbError is Error = (closed);', 0, 'Error', 'support.type.builtin.okkama');
  check('let m is Maybe<int> = Maybe<int>.none;', 0, 'Maybe', 'support.type.builtin.okkama');
  check('let p is Presence<string> = Presence<string>.missing;', 0, 'missing', 'constant.other.enum.okkama');
  // enum cases and variants
  check('throw DbError.query("select", 42);', 0, 'query', 'constant.other.enum.okkama');
  check('throw DbError.query("select", 42);', 0, 'DbError', 'entity.name.type.okkama');
  check('catch DbError.closed, NetError.reset {', 0, 'closed', 'constant.other.enum.okkama');
  check('catch DbError.closed, NetError.reset {', 0, 'reset', 'constant.other.enum.okkama');
  check('case Shape.circle(radius) { radius; }', 0, 'circle', 'constant.other.enum.okkama');
  check('let r = Reading<int>.empty;', 0, 'empty', 'constant.other.enum.okkama');
  check('let s = match order.status() { case Status.paid(amount): "paid"; case _: "other"; };', 0, 'paid', 'constant.other.enum.okkama');
  check('let s = match order.status() { case Status.paid(amount): "paid"; case _: "other"; };', 0, 'status', 'constant.other.enum.okkama', true);
  check('let package is Package = Package.fake();', 0, 'fake', 'constant.other.enum.okkama', true);
  check('Stdout().writeln(text);', 0, 'writeln', 'constant.other.enum.okkama', true);
  check('for 1..10 -> i { i; }', 0, '10', 'constant.numeric.integer.okkama');
  // #1402: a `...` stub statement, alone in a body or before `;`; variadic `...` and ranges keep their scopes.
  check('book() is void {\n    ...\n}', 1, '...', 'keyword.control.unimplemented.okkama');
  check('available() is bool { ...; }', 0, '...', 'keyword.control.unimplemented.okkama');
  check('if ready { return 1; } ...;', 0, '...', 'keyword.control.unimplemented.okkama');
  check('take(xs...);', 0, '...', 'keyword.operator.variadic.okkama');
  check('take(xs...);', 0, '...', 'keyword.control.unimplemented.okkama', true);
  check('for 0..3 -> i { i; }', 0, '..', 'keyword.operator.range.okkama');
  check('let s = 0..=3;', 0, '..=', 'keyword.operator.range.okkama');
  // #1562: after a dot `is` is an action, not the start of a type.
  check('t = t.is(\n  (a).string(), "b", "c");\nlet after = 1;', 0, 'is', 'entity.name.function.okkama');
  check('t = t.is(\n  (a).string(), "b", "c");\nlet after = 1;', 1, 'b', 'string.quoted.double.okkama');
  // Regexes (#1546): a command after `=~` or `!~`, and `qr/` anywhere.
  const year = String.raw`if line =~ m/^(?<year>\d{4})-[^\]x]+?|(?:a)$/i && year == "2026" { a / b; }`;
  check(year, 0, '=~', 'keyword.operator.match.okkama');
  check(year, 0, 'm', 'keyword.other.regexp.okkama');
  check(year, 0, 'i', 'keyword.other.regexp.okkama');
  check(year, 0, 'year', 'variable.other.group.regexp.okkama');
  check(year, 0, String.raw`\d`, 'constant.character.escape.regexp.okkama');
  check(year, 0, '{4}', 'keyword.operator.quantifier.regexp.okkama');
  check(year, 0, String.raw`\]`, 'constant.other.character-class.regexp.okkama');
  check(year, 0, '+?', 'keyword.operator.quantifier.regexp.okkama');
  check(year, 0, '|', 'keyword.operator.or.regexp.okkama');
  check(year, 0, '(?:', 'punctuation.definition.group.regexp.okkama');
  check(year, 0, '&&', 'keyword.operator.logical.okkama');
  check(year, 0, '"2026"', 'string.regexp.okkama', true);
  check(year, 0, '{ a', 'string.regexp.okkama', true);
  const swap = 'let t = text =~ s/(\\w+)=(?<v>\\w+)/$2 is ${v} $$ \\t/g;';
  check(swap, 0, 's', 'keyword.other.regexp.okkama');
  check(swap, 0, '$2', 'variable.other.group.regexp.okkama');
  check(swap, 0, '${v}', 'variable.other.group.regexp.okkama');
  check(swap, 0, '$$', 'constant.character.escape.regexp.okkama');
  check(swap, 0, 'is', 'string.regexp.okkama');
  check(swap, 0, 'g', 'keyword.other.regexp.okkama');
  check(swap, 0, ';', 'punctuation.separator.okkama');
  check('let a = b =~ s/x// =~ s/y/z/g; let n = 1;', 0, 'z', 'string.regexp.okkama');
  check('let a = b =~ s/x// =~ s/y/z/g; let n = 1;', 0, 'n', 'string.regexp.okkama', true);
  check(String.raw`let a = b =~ s{/(\d{2})}{<$1>}g; let n = 1;`, 0, '$1', 'variable.other.group.regexp.okkama');
  check(String.raw`let a = b =~ s{/(\d{2})}{<$1>}g; let n = 1;`, 0, 'let n', 'string.regexp.okkama', true);
  check('let a = qr{^/usr/}i; let b = qr/x/; let n = 1;', 0, '/usr/', 'string.regexp.okkama');
  check('let a = qr{^/usr/}i; let b = qr/x/; let n = 1;', 0, 'x', 'string.regexp.okkama');
  check('let a = qr{^/usr/}i; let b = qr/x/; let n = 1;', 0, 'n', 'string.regexp.okkama', true);
  // Regex cases (#1580): `m/` and `m{` right after `case`; a guard and a body after them are ordinary code.
  const routed = String.raw`match p { case m{^/users/(?<id>\d+)$} if id != "0": id; }`;
  check(routed, 0, 'case', 'keyword.control.conditional.okkama');
  check(routed, 0, 'm', 'keyword.other.regexp.okkama');
  check(routed, 0, 'id', 'variable.other.group.regexp.okkama');
  check(routed, 0, String.raw`\d`, 'constant.character.escape.regexp.okkama');
  check(routed, 0, 'if', 'keyword.control.conditional.okkama');
  check(routed, 0, '"0"', 'string.regexp.okkama', true);
  check('match p { case m/^#/i: "c"; }', 0, '#', 'string.regexp.okkama');
  check('match p { case m/^#/i: "c"; }', 0, 'i', 'keyword.other.regexp.okkama');
  check('match p { case m/^#/i: "c"; }', 0, '"c"', 'string.regexp.okkama', true);
  check('match p { case m / 2: 0; }', 0, '/ 2', 'string.regexp.okkama', true);
  const laid = 'if d !~ m{\n  ^ (\\d{4})  # the year\n  - \\d\\d\n}x { year; }\nlet n = 1;';
  check(laid, 1, '# the year', 'comment.line.number-sign.regexp.okkama');
  check(laid, 2, '\\d\\d', 'string.regexp.okkama', true);
  check(laid, 2, '-', 'string.regexp.okkama');
  check(laid, 3, 'x', 'keyword.other.regexp.okkama');
  check(laid, 4, 'let', 'keyword.declaration.okkama');
  // A slash divides where no regex can stand, and an unfinished literal ends with its line.
  check('let r = m/s; let q = m /g;', 0, '/', 'keyword.operator.arithmetic.okkama');
  check('let r = m/s; let q = m /g;', 0, 's', 'string.regexp.okkama', true);
  for (const broken of ['if a =~ m/(x { 1; }', 'if a =~ m/[/] { 1; }', 'let b = a =~ s/x/y;', 'let b = a =~ s/x;', 'let b = qr/x;']) {
    check(broken + '\nlet after = 1;', 1, 'let', 'keyword.declaration.okkama');
  }
  // Case shorthand (#1607): after `case`, `(` and `,` in a pattern; a method chain stays a member.
  check('match d { case .north: 1; case .south, .east: 2; }', 0, 'north', 'constant.other.enum.okkama');
  check('match d { case .north: 1; case .south, .east: 2; }', 0, 'east', 'constant.other.enum.okkama');
  check('match e { case .received(.cash(amount)) { pay(amount); } }', 0, 'cash', 'constant.other.enum.okkama');
  check('let n = items.size();', 0, 'size', 'constant.other.enum.okkama', true);
  // Word lists (#1566): `qw/…/` and `qw{…}`, over several lines too; a name `qw` with a space divides.
  check('let m = qw/GET POST/; let n = 1;', 0, 'qw', 'keyword.other.wordlist.okkama');
  check('let m = qw/GET POST/; let n = 1;', 0, 'GET POST', 'string.other.wordlist.okkama');
  check('let m = qw/GET POST/; let n = 1;', 0, 'n', 'string.other.wordlist.okkama', true);
  check('let m = qw{/a {b} \\} c}; let n = 1;', 0, 'b', 'string.other.wordlist.okkama');
  check('let m = qw{/a {b} \\} c}; let n = 1;', 0, 'c', 'string.other.wordlist.okkama');
  check('let m = qw{/a {b} \\} c}; let n = 1;', 0, 'n', 'string.other.wordlist.okkama', true);
  check('let m = qw{\n  text/plain\n  image/png\n};\nlet n = 1;', 2, 'image/png', 'string.other.wordlist.okkama');
  check('let m = qw{\n  text/plain\n  image/png\n};\nlet n = 1;', 4, 'let', 'keyword.declaration.okkama');
  check('let h = qw / 2;', 0, '/', 'keyword.operator.arithmetic.okkama');
  check('let b = qw/x;\nlet after = 1;', 1, 'let', 'keyword.declaration.okkama');
  // Whole std modules close every context they open: caps, catch patterns,
  // hidden objects and actions, raw strings, choices.
  for (const file of ['std/json.ok', 'std/web/request.ok', 'std/config/ini.ok',
    'std/config/document.ok', 'std/logging/record.ok', 'std/net/tcp_racing.ok',
    'std/regex/pattern.ok', 't/lang/regex.ok', 'examples/bible/06-patterns.ok',
    't/op/bits.ok', 'std/time/iso.ok', 'std/template.ok', 'std/url/query.ok']) {
    const source = fs.readFileSync(path.join(root, '..', file), 'utf8');
    const rows = tokenize(source + '\n__okkama_end__');
    checks++;
    const last = rows.at(-1).tokens[0];
    try { assert.deepEqual(last.scopes, ['source.okkama'], `unclosed highlighting context in ${file}`); }
    catch (error) { failures.push(error.message); }
  }
  // #1624: templates embed Okkama both at the HTML root and inside attributes.
  grammar = await registry.loadGrammar('text.html.okkama-tok');
  for (const form of ['<%= name =%>', '<%== name %>', '%= name', '%== name']) {
    check(form, 0, 'name', 'source.okkama');
  }
  check('<%= name =%>after', 0, '=%>', 'punctuation.section.embedded.end.okkama-tok');
  check('<%# ignored =%>after', 0, 'after', 'comment.block.okkama-tok', true);
  check('%% literal', 0, '%%', 'constant.character.escape.okkama-tok');
  check('text\\\nnext', 0, '\\', 'constant.character.escape.okkama-tok');
  check('text\\\\\nnext', 0, '\\\\', 'constant.character.escape.okkama-tok');
  check('% let x = begin\nbody\n% end', 0, 'begin', 'keyword.control.template.okkama-tok');
  check('% let x = begin\nbody\n% end', 2, 'end', 'keyword.control.template.okkama-tok');
  check('% params (name is string);', 0, 'params', 'keyword.declaration.template.okkama-tok');
  check('% params (name is string);', 0, 'string', 'storage.type.primitive.okkama');
  check('% template Card (name is string);', 0, 'template', 'keyword.declaration.template.okkama-tok', true);
  check('% layout "layouts/main", title: name;', 0, 'layout', 'keyword.declaration.template.okkama-tok');
  check('<%= include "panel", title: name %>', 0, 'include', 'keyword.declaration.template.okkama-tok');
  check('% let count = 42;\n<p>after</p>', 0, '42', 'constant.numeric.integer.okkama');
  check('% let count = 42;\n<p>after</p>', 1, 'after', 'source.okkama', true);
  check('% if true {\n<p>inside</p>\n% }\n<p>after</p>', 1, 'inside', 'source.okkama', true);
  check('% if true {\n<p>inside</p>\n% }\n<p>after</p>', 3, 'after', 'source.okkama', true);
  check('<!-- <%= post::title %> -->', 0, 'title', 'variable.other.member.cap.okkama');
  check('<!-- <%# post::title %> -->', 0, 'title', 'comment.block.okkama-tok');
  check('<p><%= post::title %></p>', 0, 'title', 'variable.other.member.cap.okkama');
  check('<a href="<%= post::url %>">link</a>', 0, 'url', 'variable.other.member.cap.okkama');
  check('<a href="<%= post::url %>">link</a>', 0, 'href', 'entity.other.attribute-name.html');
  check('<%= Panel(title: "text") begin %>body<% end %>', 0, 'begin', 'keyword.control.template.okkama-tok');
  check('<%= Panel(title: "text") begin %>body<% end %>', 0, 'end', 'keyword.control.template.okkama-tok');
  check('<% let x = 1; %>after', 0, 'let', 'keyword.declaration.okkama');
  check('<% if true { %><p>inside</p><% } %>after', 0, 'inside', 'source.okkama', true);
  check('<% let x = "%>"; %>after', 0, '%>', 'string.quoted.double.okkama');
  check('<% let x = "%>"; %>after', 0, 'after', 'source.okkama', true);
  check('%# let comment = 42;', 0, 'let', 'comment.line.percentage.okkama-tok');
  check('<%# multi\nlet x = 1; %>after', 1, 'let', 'comment.block.okkama-tok');
  check('<%# multi\nlet x = 1; %>after', 1, 'after', 'comment.block.okkama-tok', true);
  check('<%%= escaped', 0, '<%%', 'constant.character.escape.okkama-tok');
  check('<%%= escaped', 0, 'escaped', 'source.okkama', true);
  check('template layout begin end', 0, 'template', 'keyword.declaration.template.okkama-tok', true);
  console.log(JSON.stringify({checks, passed: checks - failures.length, failed: failures.length, failures}, null, 2));
  registry.dispose();
  if (failures.length) process.exitCode = 1;
})().catch(error => { console.error(error); process.exitCode = 1; });
