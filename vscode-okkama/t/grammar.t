use v5.42;
use utf8;

use FindBin;
use JSON::PP qw(decode_json);
use Test::More;

sub read_json($path) {
    open my $fh, '<:encoding(UTF-8)', $path
        or die "Cannot read $path: $!";
    local $/;
    return decode_json(<$fh>);
}

my $root = "$FindBin::Bin/..";
my $package = read_json("$root/package.json");
my $configuration = read_json("$root/language-configuration.json");
my $grammar = read_json("$root/syntaxes/okkama.tmLanguage.json");

is($package->{name}, 'okkama-vscode',
    'package keeps the installed extension identity');
is($package->{contributes}{languages}[0]{id}, 'okkama',
    'package contributes the Okkama language');
is($grammar->{scopeName}, 'source.okkama',
    'TextMate grammar uses the contributed source scope');
is_deeply($configuration->{comments}{blockComment}, ['/*', '*/'],
    'editor configuration declares Okkama block comments');

my $repository = $grammar->{repository};
for my $name (
    qw(
        rawStrings comments strings regexes numbers declarations
        optionalVariants enumCases keywords types functions
        invalidSyntax operators punctuation
    )
) {
    ok(exists $repository->{$name}, "grammar contains $name rules");
}

sub compile_patterns($value, $path = 'grammar') {
    if (ref $value eq 'HASH') {
        for my $key (sort keys $value->%*) {
            my $child = $value->{$key};
            if (($key eq 'match' || $key eq 'begin' || $key eq 'end' || $key eq 'while')
                && !ref $child) {
                my $compiled = eval { qr/$child/ };
                ok(defined $compiled, "$path.$key compiles as a regular expression")
                    or diag($@);
            }
            else {
                compile_patterns($child, "$path.$key");
            }
        }
    }
    elsif (ref $value eq 'ARRAY') {
        for my $index (0 .. $value->$#*) {
            compile_patterns($value->[$index], "$path\[$index\]");
        }
    }
}

compile_patterns($grammar);
my $template = read_json("$root/syntaxes/okkama-template.tmLanguage.json");
my $template_configuration = read_json("$root/template-language-configuration.json");
is($template->{scopeName}, 'text.html.okkama-tok', 'template scope');
is($package->{contributes}{languages}[1]{id}, 'okkama-template', 'template language registered');
is_deeply($package->{contributes}{languages}[1]{extensions}, ['.tok'], 'template file association');
ok(grep($_ eq 'onLanguage:okkama-template', $package->{activationEvents}->@*), 'templates activate the language client');
is_deeply($template_configuration->{comments}{blockComment}, ['<%#', '%>'], 'template block comments');
ok(grep($_->{open} eq '<%' && $_->{close} eq '%>', $template_configuration->{autoClosingPairs}->@*), 'template tag auto-closing');
ok(grep(($_->{include} // '') eq 'text.html.basic', $template->{patterns}->@*), 'HTML grammar embedded');
my @template_rules = $template->{repository}{template}{patterns}->@*;
for my $literal ('%%', '<%%', "\\") {
    ok(grep(exists($_->{match}) && $literal =~ /$_->{match}/,
        grep(($_->{name} // '') eq 'constant.character.escape.okkama-tok', @template_rules)),
        "template escape $literal is highlighted");
}
my $template_declaration = $template->{repository}{keywords}{patterns}[1]{match};
for my $word (qw(params layout include)) {
    like($word, qr/$template_declaration/, "$word is a template keyword");
}
unlike('template', qr/$template_declaration/, 'removed template declaration is not a keyword');
my $filter_declaration = $template->{repository}{keywords}{patterns}[2]{match};
like('filter slug = filters.Slug();', qr/$filter_declaration/, 'filter declaration is a template keyword');
unlike('xs.filter() -> x { x; }', qr/$filter_declaration/, 'the filter action is not a template keyword');
unlike('filter == other', qr/$filter_declaration/, 'a comparison with filter is not a declaration');
compile_patterns($template, 'template');

sub section_matches($section, $source) {
    for my $pattern ($repository->{$section}{patterns}->@*) {
        my $expression = $pattern->{match} // $pattern->{begin};
        next unless defined $expression;
        my $regex = qr/$expression/;
        return 1 if $source =~ $regex;
    }
    return 0;
}

for my $keyword (
    qw(
        module import take as native object role does enum has is return
        test fake destroy let async await spawn if else match case for loop
        next last try catch confirm throw panic defer self true false
    )
) {
    ok(section_matches('keywords', $keyword),
        qq{current keyword "$keyword" is highlighted});
}

my ($stub_rule) = grep { ($_->{captures}{1}{name} // '') eq 'keyword.control.unimplemented.okkama' }
    $repository->{keywords}{patterns}->@*;
my $stub = qr/$stub_rule->{match}/;
for my $statement ('...', '    ...;', '{ ... }', 'x = 1; ...', '    ... // later', 'if a { 1; } ...;') {
    like($statement, $stub, qq{a stub statement "$statement" is highlighted (#1402)});
}
for my $other ('take(xs...);', 'let r = 0..3;', 'let s = 0..=3;', 'f(xs...)') {
    unlike($other, $stub, qq{"$other" is not a stub statement});
}

ok(!section_matches('keywords', 'allow'), 'removed grant word is an ordinary identifier');
ok(!section_matches('keywords', 'private'), 'private is an ordinary identifier (#365)');

for my $type (qw(int float rat decimal string char bool byte number any void NativeFailure)) {
    ok(section_matches('types', $type),
        qq{builtin type "$type" is highlighted});
}

for my $operator (
    qw(... .. ..= -> <- && || ! == != < <= > >= + - * / % = ^ & | ~ << >> >>>)
) {
    ok(section_matches('operators', $operator),
        qq{current operator "$operator" is highlighted});
}

ok(!section_matches('operators', 'xor'), 'xor remains an ordinary identifier');
ok(!section_matches('keywords', 'view Presentation'), 'removed view is not a keyword');
ok(!section_matches('declarations', 'view Presentation('), 'removed view declaration has no highlighting');
ok(section_matches('keywords', 'shows BusinessCard {'), 'contextual cap keyword');
ok(section_matches('declarations', 'shows BusinessCard {'), 'cap declaration');
ok(section_matches('declarations', 'shows Customer::BusinessCard {'), 'external cap declaration');
ok(section_matches('keywords', 'shows Customer::BusinessCard {'), 'external contextual cap keyword');
ok(section_matches('capAccess', 'Customer::first_name'), 'qualified owner field');
ok(section_matches('declarations', 'shows lowercase {'), 'cap names do not require case-based dispatch');
ok(section_matches('capAccess', '::BusinessCard'), 'cap selection');
ok(section_matches('capAccess', '::full_name'), 'computed field selection');
ok(section_matches('capAccess', '::UPPER'), 'uppercase computed field');
ok(section_matches('punctuation', '::'), 'cap separator');
for my $call ('test.skip("reason")','test.fail("message")','test.close(a, b, 0.001)',
    'test.text(actual, expected)','test.bytes(actual, expected)','test.throws(Refused)',
    'test.case("empty input")') {
    ok(exists($repository->{contextualCapabilities}) && section_matches('contextualCapabilities',$call),
        "$call has contextual capability highlighting");
}
my @includes=map{$_->{include}//''}$grammar->{patterns}->@*;
my ($capability_index)=grep{$includes[$_] eq '#contextualCapabilities'}0..$#includes;
my ($keyword_index)=grep{$includes[$_] eq '#keywords'}0..$#includes;
ok(defined($capability_index) && $capability_index<$keyword_index,
    'contextual call scopes take priority over the test/fake keyword token');

for my $reserved (qw(isa super abstract protected null none nil with finally)) {
    ok(section_matches('invalidSyntax', $reserved),
        qq{reserved word "$reserved" is marked invalid});
}

ok(!exists($repository->{directives}), 'removed directives have no highlighting');
ok(!exists($repository->{namedConstructorProjections}), 'removed projections have no highlighting');
ok(section_matches('invalidSyntax', '??'), 'the removed ?? selection is marked invalid (#893)');
ok(section_matches('optionalVariants', '.none'), 'qualified none is a variant');
ok(!section_matches('invalidSyntax', '&'),
    'binary ampersand is valid; the parser rejects prefix projections');
ok(!section_matches('invalidSyntax', '~'), 'bitwise inversion is valid');
my ($bitwise_rule) = grep { $_->{name} eq 'keyword.operator.bitwise.okkama' }
    $repository->{operators}{patterns}->@*;
my $bitwise_regex = qr/$bitwise_rule->{match}/;
ok('&&' !~ $bitwise_regex && '||' !~ $bitwise_regex,
    'bitwise highlighting does not consume logical operators');
for my $literal ('0b1010_0011', '0X7FFF_FFFF_FFFF_FFFF', '1_000', '1_000.25_5') {
    my $matched = 0;
    for my $pattern ($repository->{numbers}{patterns}->@*) {
        my $regex = qr/$pattern->{match}/;
        $matched = 1 if $literal =~ /\A(?:$regex)\z/;
    }
    ok($matched, "$literal is highlighted as a whole number");
}
ok(section_matches('invalidSyntax', '?.'),
    'reserved optional access operator is marked invalid');
ok(section_matches('invalidSyntax', '**'),
    'reserved power operator is marked invalid');

my $raw_string = $repository->{rawStrings}{patterns}[0];
is($raw_string->{begin}, '```',
    'fenced raw string begins with exactly three backticks');
is($raw_string->{end}, '```',
    'fenced raw string ends with exactly three backticks');
is($raw_string->{name}, 'string.quoted.other.raw.fenced.okkama',
    'fenced raw string receives a raw string scope');
ok(section_matches('strings', '`') && !section_matches('invalidSyntax', '`'),
    'a single backtick begins an interpolated string (#1811)');
ok(
    grep(
        $_->{open} eq '```' && $_->{close} eq '```',
        $configuration->{autoClosingPairs}->@*,
    ),
    'editor configuration auto-closes fenced raw strings',
);
ok(
    grep(
        $_->[0] eq '```' && $_->[1] eq '```',
        $configuration->{surroundingPairs}->@*,
    ),
    'editor configuration can surround text with a raw string fence',
);

for my $ordinary_identifier (qw(while in constructor adjust view mask cap shows)) {
    ok(!section_matches('keywords', $ordinary_identifier),
        qq{bare word "$ordinary_identifier" is not highlighted as a keyword});
}

ok(!section_matches('declarations', 'cap Card {'), 'old declaration has no highlighting');
ok(!section_matches('declarations', 'mask Card {'), 'former mask declaration has no cap highlighting');

# #1570: strings and regexes precede operators in the grammar.
ok(section_matches('operators', '$'), 'standalone dollar is an element');
ok(!section_matches('invalidSyntax', '$'), 'standalone dollar is valid');
ok(section_matches('invalidSyntax', '$name'), 'dollar-prefixed names stay invalid');

# #1568: contextual membership leaves declarations and member names alone.
my ($membership_rule) = grep { $_->{name} eq 'keyword.operator.membership.okkama' }
    $repository->{operators}{patterns}->@*;
my $membership_regex = qr/$membership_rule->{match}/;
for my $expression ('value in items', 'value in (items)', 'value in[1, 2]', 'value in -1..5', 'value in in') {
    ok($expression =~ $membership_regex, "membership expression is highlighted: $expression (#1568)");
}
for my $identifier ('in', 'let in = 3;', 'has in is int;', 'f(in is int)', 'x.in', 'in + 1', 'in (1)', 'inside') {
    ok($identifier !~ $membership_regex, "ordinary identifier stays ordinary: $identifier (#1568)");
}

my $key_arrow = $repository->{operators}{patterns};
ok((scalar grep { ($_->{match} // '') eq '=>|->' } @$key_arrow),
    'static key arrow is highlighted as one operator');

for my $declaration ('status(=> 404 as code) is int { code; }',
    q{apply(=> '+' as sign, a, b is int) is int { a + b; }},
    'render(=> Format.markdown as format, text is string) is string { text; }') {
    ok(section_matches('declarations', $declaration), "flat keyed declaration binding: $declaration");
}

done_testing;
