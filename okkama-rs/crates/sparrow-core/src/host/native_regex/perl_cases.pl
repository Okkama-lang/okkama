#!/usr/bin/env perl
# Writes perl_cases.txt: random patterns and texts with the answer of this perl (recorded with 5.42.2, #1546).
#
#     perl perl_cases.pl > perl_cases.txt
#
# A line: flags, pattern, text, answer, separated by tabs; \n and \\ are escaped in the first three. The answer is the
# bounds in characters of the match and of every group (`-` for an unset one), or `no`. The end anchor is written `$` here
# and given to perl as \z (with the flag m: $), because perl's `$` also matches before a last line feed and ours does not.
use strict; use warnings; use utf8;
binmode STDOUT, ':utf8';
srand 1546;
sub pick { $_[rand @_] }
sub pattern {
    my $depth = shift;
    my $kind = int rand($depth ? 10 : 4);
    return pick('a', 'b', 'é', 'ж', '.', '\w', '\s', '\W', '[ab]', '[^a]', '[a-cж]', '\d', '\n', '\S', '1', '-') if $kind < 3;
    return pick('\b', '\B', '^', '$', 'a', 'b', 'ab', '\w+', '\w*', 'a+') if $kind == 3;
    return pattern($depth - 1) . pattern($depth - 1) if $kind < 6;
    return '(?:' . pattern($depth - 1) . '|' . pattern($depth - 1) . ')' if $kind == 6;
    return '(' . pattern($depth - 1) . ')' if $kind == 7;
    return '(?:' . pattern($depth - 1) . ')' . pick('*', '+', '?', '{2}', '{0,2}', '{1,3}', '{2,}', '{0}') . pick('', '', '?');
}
sub escaped { my $text = shift; $text =~ s/\\/\\\\/g; $text =~ s/\n/\\n/g; $text }
my $cases = 0;
while ($cases < 6000) {
    my $flags = pick('', '', '', 'm', 'i', 'mi');
    my $pattern = pattern(4);
    next if length $pattern > 60;
    my $text = join '', map { pick('a', 'b', 'a', 'b', 'é', 'ж', ' ', "\n", '1', '-', 'c', '😀') } 1 .. rand 12;
    my $perl = $pattern;
    $perl =~ s/\$/\\z/g unless $flags =~ /m/;
    no warnings 'regexp';
    my $answer = $text =~ /(?$flags)$perl/
        ? join ' ', map { defined $-[$_] && defined $+[$_] ? "$-[$_],$+[$_]" : '-' } 0 .. $#-
        : 'no';
    print join("\t", $flags, escaped($pattern), escaped($text), $answer), "\n";
    $cases++;
}
