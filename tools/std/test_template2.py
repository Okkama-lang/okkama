#!/usr/bin/env python3
"""End-to-end template2 checks, compiler refusals, source maps and Blade hooks.

Run with OKKAMA=/path/to/release/okkama python3 tools/std/test_template2.py.
Only this feature's programs are compiled and run; no network is used.
"""
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]
OKKAMA = os.environ.get('OKKAMA', str(ROOT / 'okkama-rs/target/release/okkama'))
ENV = dict(os.environ, OKKAMA_STDLIB_DIR=str(ROOT / 'std'))


def command(*args, cwd=ROOT):
    return subprocess.run(list(map(str, args)), cwd=cwd, env=ENV,
                          text=True, capture_output=True, timeout=60)


# tools/test-python.sh runs every test_*.py without built binaries; the blade crate's template2_example test runs
# this file with OKKAMA set and TEMPLATE2_REQUIRED=1, so there a missing binary fails instead of skipping.
BUILT = Path(OKKAMA).is_file() and Path(OKKAMA).with_name('blade').is_file()
if os.environ.get('TEMPLATE2_REQUIRED') and not BUILT:
    raise SystemExit(f'template2 tests need built okkama and blade next to it: {OKKAMA}')


@unittest.skipUnless(BUILT, 'needs built okkama and blade (set OKKAMA)')
class Template2(unittest.TestCase):
    def generate(self, folder, source):
        (folder / 'blade.toml').write_text('[module]\nname = "test"\n')
        (folder / 'target/generated').mkdir(parents=True, exist_ok=True)
        (folder / 'page.tok').write_text(source)
        return command(OKKAMA, 'run', ROOT / 'std/template2/generate.ok', '--',
                       folder, 'page.tok', 'target/generated/page.ok',
                       *(['panel.tok', 'target/generated/panel.ok'] if (folder / 'panel.tok').exists() else []))

    def test_compile_and_render(self):
        cases = [
            ('<%== value %>', 'int', '42', '42'),
            ('<%== value %>', 'Html', 'Html.trusted("<b>ok</b>")', '<b>ok</b>'),
            ('<%== \n value\n =%>', 'string', '"🦀<&"', '🦀<&'),
            ('<%== value %>', 'string', '"<b>raw</b>"', '<b>raw</b>'),
            ('%= value\n%== value\n', 'string', '"<&"', '&lt;&amp;<&'),
            ('%% <%= value %>\n', 'string', '"<&"', '% &lt;&amp;\n'),
            ('  %% <%= value %>\r\n', 'string', '"<&"', '  % &lt;&amp;\n'),
            ('a\\\r\nb', 'string', '"unused"', 'ab'),
            ('%% literal\n', 'string', '"unused"', '% literal\n'),
            ('a \\' + '\nb', 'string', '"unused"', 'a b'),
            ('a\\\\\nb', 'string', '"unused"', 'a\\\nb'),
            ('a\\\\\\\nb', 'string', '"unused"', 'a\\b'),
            ('a \n <%# trimmed =%> \n b', 'string', '"unused"', 'ab'),
            ('a \n <%= value =%> \n b', 'string', '"<&"', 'a&lt;&amp;b'),
            ('a \n <% let x = 1; =%> \n b', 'string', '"unused"', 'ab'),
            ('% let x = 1; // begin\n<%= value // begin\n%>', 'int', '42', '42'),
            ('%# comment\n<%# ignored %><%= value %>', 'int', '42', '42'),
            ('% let captured = begin\n<b><%= value %></b>\n% end\n<%= captured %>',
             'string', '"<&"', '<b>&lt;&amp;</b>\n'),
            ('<% let captured = begin %><b><%= value %></b><% end %><%= captured %>',
             'string', '"<&"', '<b>&lt;&amp;</b>'),
            ('<p title="<%= value %>"><%= value %></p>', 'string', '"<&\\\""',
             '<p title="&lt;&amp;&quot;">&lt;&amp;&quot;</p>'),
            ('<title><%= value %></title>', 'string', '"</title>"', '<title>&lt;/title&gt;</title>'),
            ('<p><%= value %></p>', 'int', '42', '<p>42</p>'),
            ('<p><%= value %></p>', 'Html', 'Html.trusted("<b>ok</b>")', '<p><b>ok</b></p>'),
            ('<a href="ht<%= value %>://x?a=1&amp;b=2">x</a>', 'string', '"tps"',
             '<a href="https://x?a=1&amp;b=2">x</a>'),
            ('<p><%= \n value\n %></p>', 'string', '"😀"', '<p>😀</p>'),
            ('% if value {\n<b>yes</b>\n% } else {\n<i>no</i>\n% }', 'bool', 'false', '<i>no</i>\n'),
            ('% if "{" =~ m/[{]/ {\n<b>regex</b>\n% }', 'bool', 'true', '<b>regex</b>\n'),
            ('<p><%= "x" =~ s{x}{%>} %></p>', 'string', '"unused"', '<p>%&gt;</p>'),
            ('<p><%%</p>', 'string', '"unused"', '<p><%</p>'),
        ]

        cases += [
            ('<p onclick="<%= value %>" style="<%= value %>" a=<%= value %>><script><%= value %></script></p>',
             'string', '"<&\\\""', '<p onclick="&lt;&amp;&quot;" style="&lt;&amp;&quot;" a=&lt;&amp;&quot;><script>&lt;&amp;&quot;</script></p>'),
            ('<p title="<%== value %>"><title><%== value %></title><textarea><%== value %></textarea></p>',
             'string', '"<&"', '<p title="<&"><title><&</title><textarea><&</textarea></p>'),
            ('<a href="<%= value %>">x</a>', 'string', '"javascript:x"', '<a href="javascript:x">x</a>'),
            ('<a href="<%= value | safe_url %>">x</a>', 'string', '"javascript:x"', '<a href="about:invalid#unsafe">x</a>'),
            ('<%== value | html %>', 'string', '"<&\\\"\'"', '&lt;&amp;&quot;&#39;'),
            ('<%= value | html %>', 'string', '"<"', '&amp;lt;'),
            ('<%= value | url %>', 'string', '"a&é /"', 'a%26%C3%A9%20%2F'),
            ('<%== value | json %>', 'string', '"<>&\'"', '"\\u003c\\u003e\\u0026\\u0027"'),
            ('<%= value | json %>', 'string', '"x"', '&quot;x&quot;'),
            ('<%= value | js %>', 'string', '"a <é"', 'a\\x20\\x3c\\xe9'),
            ('<%== value | html | url %>', 'string', '"<"', '%26lt%3B'),
            ('%= value | url\n%== value | html\n', 'string', '"<"', '%3C&lt;'),
            ('<%= value | json %>', 'int', '42', '&quot;42&quot;'),
            ('<%= value | json %>', 'float', '1.5', '&quot;1.5&quot;'),
            ('<%= value | json %>', 'rat', '1 / 2', '&quot;1/2&quot;'),
            ('<%= value | json %>', 'bool', 'true', '&quot;true&quot;'),
            ('<%= value | json %>', 'char', "'<'", '&quot;\\u003c&quot;'),
            ('<%= (value | 2) %>', 'int', '1', '3'),
            ('<%= (value | 2) | json %>', 'int', '1', '&quot;3&quot;'),
            ('<%= value || false | json %>', 'bool', 'true', '&quot;true&quot;'),
            ('<%= "a|b" | url %><%= \'|\' | url %><%= ```a|%>``` | url %>',
             'string', '"unused"', 'a%7Cb%7Ca%7C%25%3E'),
            ('<p a="<%= value %>">', 'Html', 'Html.trusted("trusted")', '<p a="trusted">'),
            ('% let captured = begin\nx\n% end\n<p a="<%= captured %>">',
             'string', '"unused"', '<p a="x\n">'),
            ('% if value {\n<b>\n% } else {\n<i>\n% }', 'bool', 'true', '<b>\n'),
            ('<%= value /* | comment */ | json %>', 'string', '"x"', '&quot;x&quot;'),
            ('% for [1, 2] -> n {\n<%= n | json %>\n% }', 'string', '"unused"', '&quot;1&quot;\n&quot;2&quot;\n'),
            ('% let captured = begin\n<%= value | json %>\n% end\n<%= captured %>',
             'string', '"x"', '&quot;x&quot;\n'),
            ('% if false {\n<%= value | html %>\n% }\n<%= value | url %>', 'string', '"<"', '%3C'),
            ('<%= value // | comment\n | json %>', 'string', '"x"', '&quot;x&quot;'),
            ('<%= value =~ s{a|b}{c|d} | url %>', 'string', '"a"', 'c%7Cd'),
        ]
        for body, typ, value, expected in cases:
            with self.subTest(body=body), tempfile.TemporaryDirectory() as temp:
                folder = Path(temp)
                source = f'% params (value is {typ});\n{body}'
                result = self.generate(folder, source)
                self.assertEqual(result.returncode, 0, result.stderr)
                (folder / 'main.ok').write_text('module main;\nimport "template2" take Template2;\n'
                    'import "template2/html" take Html;\nimport "io/stdout" take Stdout;\n'
                    f'main() is int {{ Template2().render(=> "page", value: {value}).write(Stdout()); 0; }}\n')
                run = command(OKKAMA, 'run', folder / 'main.ok')
                self.assertEqual(run.returncode, 0, run.stderr)
                self.assertEqual(run.stdout, expected)
                generated = (folder / 'target/generated/page.ok').read_text()
                self.assertIn('\nmodule page;\n', generated)
                lines = generated.splitlines()
                mapping = lines[-1].split(' v1 ', 1)[1]
                # Source paths are JSON strings, followed by scalar spans.
                filename, end = json.JSONDecoder().raw_decode(mapping)
                self.assertEqual(filename, 'page.tok')
                for span in mapping[end:].split():
                    g, c, n, line, col = map(int, span.split(':'))
                    self.assertEqual(lines[g-1][c-1:c-1+n], source.splitlines()[line-1][col-1:col-1+n])

    def assert_source_map(self, generated, source):
        lines = generated.splitlines()
        mapping = lines[-1].split(' v1 ', 1)[1]
        _, end = json.JSONDecoder().raw_decode(mapping)
        for span in mapping[end:].split():
            g, c, n, line, col = map(int, span.split(':'))
            self.assertEqual(lines[g-1][c-1:c-1+n], source.splitlines()[line-1][col-1:col-1+n])

    def test_review_compile_regressions(self):
        cases = [
            ('% import "strings" take TextBuffer;\n% params ();\n'
             '% let destination = TextBuffer();\n% let out = "middle";\nbefore<%= out %>after',
             'Template2().render(=> "page")', 'beforemiddleafter'),
            ('% params (out, destination is string);\n<%= out %><%= destination %>',
             'Template2().render(=> "page", out: "a", destination: "b")', 'ab'),
            ('% params (a is bool = 1 < 2, b is string = "ok");\n<%= a %><%= b %>',
             'Template2().render(=> "page")', 'trueok'),
            ('% params (a is bool = 2 > 1, b is string = "ok");\n<%= a %><%= b %>',
             'Template2().render(=> "page")', 'trueok'),
            ('% params (a is string = ```a,b%>"```, b is string = "ok" /* , { %> */);\n'
             '% let s = "x"; /* { */\n% let c = \'{\';\n<%= a %><%= b %><%= s %>',
             'Template2().render(=> "page")', 'a,b%&gt;&quot;okx'),
            ('% params ();\n<%= ```%>``` %><%= ```"``` %><%= "ok" /* %> { , */ %>',
             'Template2().render(=> "page")', '%&gt;&quot;ok'),
            ('% params (a is string);\n<%= a %>', 'Template2().render(=> "page", a: "ok")', 'ok'),
            ('% params ();\n<a href="<%= "https://x" %>">x</a>',
             'Template2().render(=> "page")', '<a href="https://x">x</a>'),
            ('% params ();\n% if true {\n    % if true {\nyes\n% }\n% }',
             'Template2().render(=> "page")', 'yes\n'),
            ('% params ();\n<%= ```a\n  b\n c``` %>', 'Template2().render(=> "page")', 'a\n  b\n c'),
        ]
        for source, call, expected in cases:
            with self.subTest(source=source), tempfile.TemporaryDirectory() as temp:
                folder = Path(temp)
                result = self.generate(folder, source)
                self.assertEqual(result.returncode, 0, result.stderr)
                generated = (folder / 'target/generated/page.ok').read_text()
                self.assert_source_map(generated, source)
                (folder / 'main.ok').write_text('module main; import "template2" take Template2; '
                    'import "io/stdout" take Stdout; '
                    f'main() is int {{ {call}.write(Stdout()); 0; }}')
                result = command(OKKAMA, 'run', folder / 'main.ok')
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertEqual(result.stdout, expected)
                if 'if true' in source:
                    self.assertRegex(generated, r'\n        if true \{.*\n            if true \{.*\n                template2_destination.write')

    def test_review_positioned_refusals(self):
        cases = [
            ('% params x;', '1:10: expected parenthesized parameters'),
            ('% params (;', '1:10: expected parenthesized parameters'),
            ('<%= 1 } %>', '1:7: unmatched closing brace'),
            ('% filter f = 1; }', '1:17: unmatched closing brace'),
            ('% filter f = };', '1:14: unmatched closing brace'),
            ('% params (a is string,, b is string);', '1:23: expected parameter name'),
            ('% params ();\n<p>hello</p>\n% import "io/stdout" take Stdout;',
             '3:2: imports must precede template'),
            ('% params ();\n% layout ;\n% layout ;\nhello', '2:10: layout requires a call'),
            ('% params ();\n% layout ', '2:2: layout requires a call'),
            ('% params ();\n% layout Panel();\n% layout Panel();',
             '3:2: layout must follow template'),
            ('% params (template2_slot0 is string);',
             '1:11: identifier prefix template2_ is reserved'),
            ('% params ();\n% let template2_out = "bad";',
             '2:7: identifier prefix template2_ is reserved'),
            ('% params ();\n% if true {\n<%= Panel() begin %>\n% }\n% if false {\n<% end %>\n% }',
             '4:3: user brace cannot close wrapper'),
            ('% params ();\n<%= Panel() begin %>\n% if true {\n<% end %>\n% }',
             '4:3: wrapper changes code context'),
        ]
        for source, error in cases:
            with self.subTest(source=source), tempfile.TemporaryDirectory() as temp:
                result = self.generate(Path(temp), source)
                self.assertNotEqual(result.returncode, 0)
                self.assertIn('page.tok:' + error, result.stderr)

    def test_layout_whitespace_source_map(self):
        with tempfile.TemporaryDirectory() as temp:
            folder = Path(temp)
            (folder / 'target/generated').mkdir(parents=True, exist_ok=True)
            (folder / 'panel.tok').write_text('% params (content is Html);\n<%= content %>')
            result = command(OKKAMA, 'run', ROOT / 'std/template2/generate.ok', '--',
                             folder, 'panel.tok', 'target/generated/panel.ok')
            self.assertEqual(result.returncode, 0, result.stderr)
            source = '% params ();\n% layout "panel";\nhello'
            result = self.generate(folder, source)
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assert_source_map((folder / 'target/generated/page.ok').read_text(), source)
            result = command(OKKAMA, 'check', folder / 'target/generated/page.ok')
            self.assertEqual(result.returncode, 0, result.stderr)

    def test_compiler_refuses_unsupported_types_and_typo(self):
        for typ, expression in [('string', 'value::typo'), ('@int', 'value'),
                                ('Html', 'value | html'), ('HtmlRendering', 'value | html')]:
            with self.subTest(typ=typ), tempfile.TemporaryDirectory() as temp:
                folder = Path(temp)
                body = f'<p title="<%= {expression} %>"></p>'
                result = self.generate(folder, f'% params (value is {typ});\n{body}')
                self.assertEqual(result.returncode, 0, result.stderr)
                checked = command(OKKAMA, 'check', folder / 'target/generated/page.ok')
                self.assertNotEqual(checked.returncode, 0)
                self.assertIn('page.ok:', checked.stderr)

    def test_custom_filters_validate_once_and_map_each_argument(self):
        with tempfile.TemporaryDirectory() as temp:
            folder = Path(temp)
            (folder / 'filters.ok').write_text('''module filters;
import "template/filter" take TemplateFilter;
import "io/stdout" take Stdout;
import "error" take InvalidArgument;
object Slug does TemplateFilter {
    Slug();
    name() is string { "unrelated_runtime_name"; }
    validate(arguments is @string) is void {
        Stdout().write("validate;");
        confirm arguments == ["a|%>😀", "003"] else throw InvalidArgument.because("bad arguments");
    }
    apply(value is string, arguments is @string) is string { value + arguments.join(":"); }
}
''')
            source = '% import "filters" as filters;\n% filter slug = filters.Slug();\n% params (value is string);\n<%= value | slug("a|%>😀", 003) | url %>'
            result = self.generate(folder, source)
            self.assertEqual(result.returncode, 0, result.stderr)
            generated = (folder / 'target/generated/page.ok').read_text()
            self.assert_source_map(generated, source)
            mapping = generated.split('// okkama-source-map v1 ', 1)[1]
            _, end = json.JSONDecoder().raw_decode(mapping)
            spans = [tuple(map(int, span.split(':'))) for span in mapping[end:].split()]
            for code in ['value | slug', '"a|%>😀"', '003) | url']:
                col = source.splitlines()[3].index(code) + 1
                self.assertTrue(any(line == 4 and column == col for _, _, _, line, column in spans), (code, spans))
            (folder / 'main.ok').write_text('module main; import "template2" take Template2; '
                'import "io/stdout" take Stdout; main() is int { '
                'let page = Template2().render(=> "page", value: "X"); '
                'page.write(Stdout()); page.write(Stdout()); 0; }')
            result = command(OKKAMA, 'run', folder / 'main.ok')
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual(result.stdout, 'validate;Xa%7C%25%3E%F0%9F%98%80%3A003Xa%7C%25%3E%F0%9F%98%80%3A003')
            source = source.replace('"a|%>😀", 003', '"bad"')
            result = self.generate(folder, source)
            self.assertEqual(result.returncode, 0, result.stderr)
            result = command(OKKAMA, 'run', folder / 'main.ok')
            self.assertNotEqual(result.returncode, 0)
            self.assertIn('bad arguments', result.stderr)

            # Custom arguments are checked on the first render even in an unused branch.
            source = source.replace('<%= value | slug("bad") | url %>',
                                    '% if false {\n<%= value | slug("bad") %>\n% }')
            result = self.generate(folder, source)
            self.assertEqual(result.returncode, 0, result.stderr)
            result = command(OKKAMA, 'run', folder / 'main.ok')
            self.assertNotEqual(result.returncode, 0)
            self.assertIn('bad arguments', result.stderr)

    def test_unknown_filter_suggests_parenthesized_or(self):
        with tempfile.TemporaryDirectory() as temp:
            result = self.generate(Path(temp), '% params (a, mask is int);\n<%= a | mask %>')
            self.assertNotEqual(result.returncode, 0)
            self.assertIn('page.tok:2:9:', result.stderr)
            self.assertIn('parenthesize bitwise OR: (a | b)', result.stderr)

    def test_cap_field_typo(self):
        with tempfile.TemporaryDirectory() as temp:
            folder = Path(temp)
            (folder / 'blog.ok').write_text('module blog; object Post { Post(); shows Card { title is string { "Title"; } } }')
            result = self.generate(folder, '% import "blog" take Post;\n% params (post is Post::Card);\n<%= post::titel %>')
            self.assertEqual(result.returncode, 0, result.stderr)
            result = command(OKKAMA, 'check', folder / 'target/generated/page.ok')
            self.assertNotEqual(result.returncode, 0)
            self.assertIn('page.ok:', result.stderr)
            self.assertIn('titel', result.stderr)

    def test_generation_positions(self):
        for body in ['<% end %>', '<%= W() begin %>', '% if true {', '% }',
                     '<%= W() begin %><% } %>', '<%= W() begin %><% if true { %><% end %>',
                     '<%= x', '<%# unclosed', '<%= x | missing %>', '<%= x | html(1) %>']:
            with self.subTest(body=body), tempfile.TemporaryDirectory() as temp:
                result = self.generate(Path(temp), '% params ();\n' + body)
                self.assertNotEqual(result.returncode, 0)
                self.assertRegex(result.stderr, r'page\.tok:\d+:\d+: ')

    def test_split_url_is_unchecked_at_render(self):
        with tempfile.TemporaryDirectory() as temp:
            folder = Path(temp)
            result = self.generate(folder, '% params ();\n<a href="java<%= "script" %>:x">x</a>')
            self.assertEqual(result.returncode, 0, result.stderr)
            (folder / 'main.ok').write_text('module main; import "template2" take Template2; '
                'import "io/stdout" take Stdout; main() is int { Template2().render(=> "page").write(Stdout()); 0; }')
            result = command(OKKAMA, 'run', folder / 'main.ok')
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual(result.stdout, '<a href="javascript:x">x</a>')

    def test_nested_and_sequential_wrappers(self):
        with tempfile.TemporaryDirectory() as temp:
            folder = Path(temp)
            (folder / 'target/generated').mkdir(parents=True, exist_ok=True)
            (folder / 'panel.tok').write_text('% params (content is Html);\n<section><%= content %></section>')
            result = command(OKKAMA, 'run', ROOT / 'std/template2/generate.ok', '--', folder, 'panel.tok', 'target/generated/panel.ok')
            self.assertEqual(result.returncode, 0, result.stderr)
            result = self.generate(folder, '% params ();\n'
                '<%= include "panel" begin %>a<%= include "panel" begin %>b<% end %><% end %>'
                '<%= include "panel" begin %><% if true { %>c<% } %><% end %>'
                '\n%= include "panel" begin\nd\n% end')
            self.assertEqual(result.returncode, 0, result.stderr)
            (folder / 'main.ok').write_text('module main; import "template2" take Template2; import "io/stdout" take Stdout; '
                'main() is int { Template2().render(=> "page").write(Stdout()); 0; }')
            result = command(OKKAMA, 'run', folder / 'main.ok')
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual(result.stdout, '<section>a<section>b</section></section><section>c</section>\n<section>d\n</section>')

    def test_recursive_include_and_positional_wrapper(self):
        with tempfile.TemporaryDirectory() as temp:
            folder = Path(temp)
            (folder / 'wrap.ok').write_text('module wrap; import "template2/html" take Html; '
                'object Wrap { Wrap(); box(a, b is string, content is Html) is Html { match content { '
                'case Html.trusted(text): Html.trusted(a + b + text); }; } }')
            # A template may include itself, and a string may be the last argument before the content.
            source = ('% import "wrap" take Wrap;\n% params (n is int);\n'
                      '<%= Wrap().box("<", ">") begin %><%= n %><% end %>'
                      '<% if n > 0 { %><%= include "page", n: n - 1 %><% } %>')
            result = self.generate(folder, source)
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assert_source_map((folder / 'target/generated/page.ok').read_text(), source)
            (folder / 'main.ok').write_text('module main; import "template2" take Template2; import "io/stdout" take Stdout; '
                'main() is int { Template2().render(=> "page", n: 2).write(Stdout()); 0; }')
            result = command(OKKAMA, 'run', folder / 'main.ok')
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual(result.stdout, '<>2<>1<>0')

    def test_own_layout_call_has_a_source_map(self):
        with tempfile.TemporaryDirectory() as temp:
            folder = Path(temp)
            (folder / 'layout.ok').write_text('module layout; import "template2/html" take Html, HtmlRendering; import "io/stream" take WritingText; '
                'object Plain does HtmlRendering { has title is string; has content is Html; Plain(title is string, content is Html) { '
                'self.title = title; self.content = content; } write(destination is WritingText) is void { '
                'match content { case Html.trusted(text): destination.write(title, text); }; } html() is Html { content; } }')
            source = '% import "layout" take Plain;\n% layout Plain("t:") ;\nbody'
            result = self.generate(folder, source)
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assert_source_map((folder / 'target/generated/page.ok').read_text(), source)
            (folder / 'main.ok').write_text('module main; import "template2" take Template2; import "io/stdout" take Stdout; '
                'main() is int { Template2().render(=> "page").write(Stdout()); 0; }')
            result = command(OKKAMA, 'run', folder / 'main.ok')
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual(result.stdout, 't:body')

    def test_keyed_four_real_templates_and_reply(self):
        import shutil
        fixture = ROOT / 'okkama-rs/crates/blade/tests/fixtures/template2-keyed'
        with tempfile.TemporaryDirectory() as temp:
            folder = Path(temp) / 'project'
            shutil.copytree(fixture, folder)
            blade = Path(OKKAMA).with_name('blade')
            result = command(blade, 'generate', cwd=folder)
            self.assertEqual(result.returncode, 0, result.stderr)
            registry = (folder / 'target/generated/template2.ok').read_text()
            self.assertEqual(registry.count('render(=> '), 4)
            self.assertNotIn('match ', registry)
            self.assertNotIn('UnknownTemplate', registry)
            result = command(OKKAMA, 'run', folder / 'main.ok')
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual(result.stdout.encode(), (fixture / 'main.expected').read_bytes())
            self.assertNotIn('example', result.stdout)
            result = command(OKKAMA, 'run', '-t', folder / 'main.ok')
            self.assertEqual(result.returncode, 0, result.stderr)
            # A rename must remove the old key and generated page; additions and
            # deletions must update the registry even without editing existing files.
            (folder / 'views/about.tok').rename(folder / 'views/company.tok')
            (folder / 'views/new.tok').write_text('<p>new</p>')
            result = command(blade, 'generate', cwd=folder)
            self.assertEqual(result.returncode, 0, result.stderr)
            registry = (folder / 'target/generated/template2.ok').read_text()
            self.assertNotIn('render(=> "about")', registry)
            self.assertIn('render(=> "company")', registry)
            self.assertIn('render(=> "new")', registry)
            self.assertFalse((folder / 'target/generated/views/about.ok').exists())
            (folder / 'views/new.tok').unlink()
            result = command(blade, 'generate', cwd=folder)
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertNotIn('render(=> "new")', (folder / 'target/generated/template2.ok').read_text())

    def test_review_signatures_and_reserved_defaults(self):
        cases = [
            ('% import "blog" take Post;', 'vals is %string:Post', 'vals: [:]'),
            ('% import "blog.ok";', 'post is blog.Post::Card', 'post: Post()::Card'),
            ('', 'title is string, content is Html,', 'title: "Hi", content: Html.trusted("")'),
            ('', 'title is string, /* body */ content is Html', 'title: "Hi", content: Html.trusted("")'),
            ('% import "blog" take Template2Defaults;', 'x is string = Template2Defaults().name()', ''),
            ('% import "blog" take Post; % import "async/atomic" take Atomic;', 'items is @Atomic<Post>', 'items: []'),
            ('% import "blog" take Post; % import "async/atomic" take Atomic;', 'vals is %string:@Atomic<@Post::Card>', 'vals: [:]'),
        ]
        for imports, params, args in cases:
            with self.subTest(params=params), tempfile.TemporaryDirectory() as temp:
                folder = Path(temp)
                (folder / 'blog.ok').write_text('module blog; object Post { Post(); shows Card {} } object Template2Defaults { Template2Defaults(); name() is string { "ok"; } }')
                result = self.generate(folder, imports.replace('; %', ';\n%') + '\n% params (' + params + ');\nOK')
                self.assertEqual(result.returncode, 0, result.stderr)
                (folder / 'main.ok').write_text('module main; import "template2" take Template2; import "template2/html" take Html; import "blog" take Post; main() is int { Template2().render(=> "page"' + (', ' + args if args else '') + ').html(); 0; }')
                result = command(OKKAMA, 'check', folder / 'main.ok')
                self.assertEqual(result.returncode, 0, result.stderr)

    def test_encoded_file_keys_and_last_deletion(self):
        with tempfile.TemporaryDirectory() as temp:
            folder = Path(temp)
            (folder / 'views').mkdir()
            (folder / 'blade.toml').write_text('[module]\nname = "test"\n[[generate]]\ninputs = ["views/**/*.tok"]\ngenerator = "std:template2/generate"\n')
            (folder / 'views/sibling.ok').write_text('module views/sibling; object Rendering { Rendering(value is int) {} }')
            keys = ['new-post', '404', 'страница', 'a_b', 'a-b', 'Card', 'template2_97_45_98', 'card.tok', 'card.ok', 'a.b', 'a*b', 'a?b', 'a[b]', 'quote"name', 'sibling.ok', 'd.ok/child.tok', 'template2']
            for key in keys:
                template = folder / 'views' / (key + '.tok')
                template.parent.mkdir(parents=True, exist_ok=True)
                template.write_text('<%= include "sibling.ok" %>' if key == 'a.b' else 'OK')
            blade = Path(OKKAMA).with_name('blade')
            result = command(blade, 'generate', cwd=folder)
            self.assertEqual(result.returncode, 0, result.stderr)
            # A project generated before path encoding must retire its recorded outputs.
            record_path = folder / 'target/blade-generate.json'
            record = json.loads(record_path.read_text())
            outputs = record['steps'][0]['outputs']
            old = 'target/generated/views/404.ok'
            encoded = 'target/generated/views/template2_52_48_52.ok'
            (folder / encoded).rename(folder / old)
            outputs[outputs.index(encoded)] = old
            record_path.write_text(json.dumps(record))
            result = command(blade, 'generate', cwd=folder)
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertFalse((folder / old).exists())
            (folder / 'main.ok').write_text('module main; import "template2" take Template2; main() is int { let t = Template2(); ' + ''.join('t.render(=> ' + json.dumps(k, ensure_ascii=False) + ').html();' for k in keys) + '0; }')
            result = command(OKKAMA, 'check', folder / 'main.ok')
            self.assertEqual(result.returncode, 0, result.stderr)
            for key in keys:
                (folder / 'views' / (key + '.tok')).unlink()
            result = command(blade, 'generate', cwd=folder)
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertFalse((folder / 'target/generated/template2.ok').exists())

    def test_default_evaluated_once_in_source_scope(self):
        with tempfile.TemporaryDirectory() as temp:
            folder = Path(temp)
            (folder / 'defaults.ok').write_text('module defaults; import "io/stdout" take Stdout; object Defaults { Defaults(); value() is string { Stdout().write("default;"); "value"; } }')
            result = self.generate(folder, '% import "defaults" take Defaults;\n% params (path is string = Defaults().value());\n<%= path %><%= path %>')
            self.assertEqual(result.returncode, 0, result.stderr)
            (folder / 'main.ok').write_text('module main; import "template2" take Template2; import "io/stdout" take Stdout; main() is int { Template2().render(=> "page").write(Stdout()); 0; }')
            result = command(OKKAMA, 'run', folder / 'main.ok')
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual(result.stdout, 'default;valuevalue')

    def test_ten_defaults_source_import_and_path_parameter(self):
        with tempfile.TemporaryDirectory() as temp:
            folder = Path(temp)
            (folder / 'defaults.ok').write_text('module defaults; const DEFAULT = "source";')
            params = ', '.join(f'p{i} is string = DEFAULT' for i in range(10))
            source = '% import "defaults" take DEFAULT;\n% params (path is string, ' + params + ');\n<%= path %><%= p9 %>'
            result = self.generate(folder, source)
            self.assertEqual(result.returncode, 0, result.stderr)
            registry = (folder / 'target/generated/template2.ok').read_text()
            self.assertEqual(registry.count('render(=> '), 1)
            generated = (folder / 'target/generated/page.ok').read_text()
            self.assertIn(params, generated)
            self.assertEqual(registry.count(" is string = "), 10)
            (folder / 'main.ok').write_text('module main; import "template2" take Template2; import "io/stdout" take Stdout; main() is int { Template2().render(=> "page", path: "ok").write(Stdout()); 0; }')
            result = command(OKKAMA, 'run', folder / 'main.ok')
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual(result.stdout, 'oksource')

    def test_import_aliases_and_bare_names_keep_each_source_scope(self):
        with tempfile.TemporaryDirectory() as temp:
            folder = Path(temp)
            (folder / 'views').mkdir()
            (folder / 'blade.toml').write_text('[module]\nname = "test"\n'
                '[[generate]]\ninputs = ["views/**/*.tok"]\ngenerator = "std:template2/generate"\n')
            for module in ('one', 'two'):
                (folder / f'{module}.ok').write_text(f'module {module}; const VALUE = "{module}"; '
                    f'object Value {{ Value(); text() is string {{ "{module}"; }} }}')
            sources = {
                'a': '% import "one" as source;\n% params (value is source.Value = source.Value());\n<%= value.text() %>',
                'b': '% import "two" as source;\n% params (value is source.Value = source.Value());\n<%= value.text() %>',
                'c': '% import "one" take VALUE;\n% params (value is string = VALUE);\n<%= value %>',
                'd': '% import "two" take VALUE;\n% params (value is string = VALUE);\n<%= value %>',
                'typed': '% import "one" take Value;\n% params (value is Value = Value());\n<%= value.text() %>',
                'member': '% import "one" as source;\n% import "two" take Value;\n% params (value is source . /* member */ Value = source.Value());\n<%= value.text() %>',
                # The local lambda binding must not be rewritten to the import.
                'e': '% import "one" as source;\n% params (value is string = ((source is string) is string { source; })("local"));\n<%= value %>',
            }
            for name, source in sources.items():
                (folder / f'views/{name}.tok').write_text(source)
            result = command(Path(OKKAMA).with_name('blade'), 'generate', cwd=folder)
            self.assertEqual(result.returncode, 0, result.stderr)
            calls = ''.join(f'Template2().render(=> "{name}").write(Stdout());' for name in sources)
            (folder / 'main.ok').write_text('module main; import "template2" take Template2; '
                'import "io/stdout" take Stdout; main() is int { ' + calls + '0; }')
            result = command(OKKAMA, 'run', folder / 'main.ok')
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual(result.stdout, 'onetwoonetwooneonelocal')
            registry = (folder / 'target/generated/template2.ok').read_text()
            self.assertEqual(registry.count('render(=> '), len(sources))
            for name, source in sources.items():
                self.assert_source_map((folder / f'target/generated/views/{name}.ok').read_text(), source)

    def test_blade_example(self):
        import shutil
        with tempfile.TemporaryDirectory() as temp:
            folder = Path(temp) / 'blog'
            shutil.copytree(ROOT / 'examples/blog-template2', folder,
                            ignore=shutil.ignore_patterns('target', '*.spb'))
            blade = Path(OKKAMA).with_name('blade')
            for action in ['generate', 'check', 'run']:
                result = command(blade, action, cwd=folder)
                self.assertEqual(result.returncode, 0, result.stderr)
                if action == 'generate':
                    outputs = list(folder.glob('target/generated/views/**/*.ok'))
                    self.assertEqual(len(outputs), len(list(folder.glob('views/**/*.tok'))))
                    self.assertEqual(list(folder.glob('views/**/*.ok')), [])
                    for generated in outputs:
                        source = (folder / generated.relative_to(folder / 'target/generated')).with_suffix('.tok').read_text()
                        lines = generated.read_text().splitlines()
                        mapping = lines[-1].split(' v1 ', 1)[1]
                        _, end = json.JSONDecoder().raw_decode(mapping)
                        for span in mapping[end:].split():
                            g, c, n, line, col = map(int, span.split(':'))
                            self.assertEqual(lines[g-1][c-1:c-1+n], source.splitlines()[line-1][col-1:col-1+n])
                if action == 'run':
                    self.assertEqual(result.stdout, (folder / 'main.expected').read_text())
            for args in [('check', 'main.ok'), ('build', 'main.ok', '-o', 'target/direct.spb'),
                         ('run', 'main.ok')]:
                result = command(OKKAMA, *args, cwd=folder)
                self.assertEqual(result.returncode, 0, result.stderr)
                if args[0] == 'run':
                    self.assertEqual(result.stdout, (folder / 'main.expected').read_text())
            (folder / 'views/posts.ok').write_text('module handwritten;\n')
            result = command(OKKAMA, 'check', 'main.ok', cwd=folder)
            self.assertNotEqual(result.returncode, 0)
            self.assertIn('and its generated module', result.stderr)

    def test_lexer_islands_and_multiline_tokens(self):
        cases = [
            ('<%= "x" /* | %> } literal /* */ | url %>', 'x'),
            ('% let x = "x" /* | %> } literal /* */;\n<%= x | url %>', 'x'),
            ('<%= "a" =~ /* literal /* */ s/a|b/c/ | url %>', 'c'),
            ('<%= "a" =~ // | %> }\n s/a|b/c/ | url %>', 'c'),
            ('<%= "a" =~ m/a|%>/ | html %>', 'true'),
            ('<%= "a" =~ s/a|%>/b|c/ | url %>', 'b%7Cc'),
            ('<%= "a" =~ s{a} {b|%>} | url %>', 'b%7C%25%3E'),
            ('<p a="<%= "a" =~ /* | %> */ s{a} {b|%>} | url %>">', '<p a="b%7C%25%3E">'),
            ('literal \"\n%= "a" =~ s{a} {b|%>} | url\n', 'literal \"\nb%7C%25%3E'),
            ('<%= "a" =~ s{a}\n {b|%>}x | url %>', 'b%7C%25%3E'),
            ('<%= "a" =~ /* | %> } */ s{a} {b|c} | url %>', 'b%7Cc'),
            ('<%= qw/a|b c/.join(",") | url %>', 'a%7Cb%2Cc'),
            ('<%= qw{a %> b}.join(",") | url %>', 'a%2C%25%3E%2Cb'),
            ('<%= qw/} a/.join(",") %>', '},a'),
            ('% let xs = qw/} a|b/;\n<%= xs.join(",") %>', '},a|b'),
            ('<% let xs = qw{a %> b}; %><%= xs.join(",") %>', 'a,%&gt;,b'),
            ("<%= '|' | url %>", '%7C'),
            ('<%= qr{a|%>}.found("a") | url %>', 'true'),
        ]
        for literal in ['"a\n\n  b\n\tc"', '```a\n\n  b\n\tc```']:
            for source in [
                f'<%= {literal} %>', f'<%== {literal} %>',
                f'<% let value = {literal}; %><%= value %>',
                f'% let value = {literal};\n<%= value %>',
                f'%= {literal}\n', f'%== {literal}\n',
                f'<%= {literal} | url %>',
            ]:
                cases.append((source, 'a%0A%0A%20%20b%0A%09c' if '| url' in source else 'a\n\n  b\n\tc'))
        for source, expected in cases:
            with self.subTest(source=source), tempfile.TemporaryDirectory() as temp:
                folder = Path(temp)
                result = self.generate(folder, source)
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assert_source_map((folder / 'target/generated/page.ok').read_text(), source)
                (folder / 'main.ok').write_text('module main; import "template2" take Template2; '
                    'import "io/stdout" take Stdout; '
                    'main() is int { Template2().render(=> "page").write(Stdout()); 0; }')
                result = command(OKKAMA, 'run', folder / 'main.ok')
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertEqual(result.stdout, expected)

    def test_multiline_filter_arguments_and_empty_wrappers(self):
        support = '''module filters;
import "template/filter" take TemplateFilter;
import "template2/html" take Html;
object Append does TemplateFilter {
    Append();
    name() is string { "append"; }
    validate(arguments is @string) is void {}
    apply(value is string, arguments is @string) is string { value + arguments.join(""); }
}
object Wrap {
    Wrap();
    render(content is Html) is Html { content; }
}
object WrapText {
    WrapText();
    render(content is Html) is string { "<b>"; }
}
'''
        head = '% import "filters" as filters;\n% filter append = filters.Append();\n% let w = filters.Wrap();\n'
        cases = [
            ('<%= "a" | append("b\n\nc") %>', 'ab\n\nc'),
            ('%= "a" | append("b\n\nc")\n', 'ab\n\nc'),
            ('<%= "a" | append(```b\n\nc```) %>', 'ab\n\nc'),
            ('%= "a" | append(```b\n\nc```)\n', 'ab\n\nc'),
            ('<%= "a" | append(```b\n\n\\q|%>}```) | url %>', 'ab%0A%0A%5Cq%7C%25%3E%7D'),
            ('<%= w.render() begin %>abc<% end %>', 'abc'),
            ('<%== w.render() begin %>abc<% end %>', 'abc'),
            ('%== w.render() begin\nabc\n% end', 'abc\n'),
            ('<p a="<%= w.render() begin %>abc<% end %>">', '<p a="abc">'),
            ('<p a="<%== w.render() begin %>abc<% end %>">', '<p a="abc">'),
            ('<%= filters.Wrap().render() begin %>abc<% end %>', 'abc'),
            ('<%= w.render( /* empty */ ) begin %>abc<% end %>', 'abc'),
            ('<%= filters.WrapText().render() begin %>abc<% end %>', '&lt;b&gt;'),
            ('<%== filters.WrapText().render() begin %>abc<% end %>', '<b>'),
            ('%== filters.WrapText().render() begin\nabc\n% end', '<b>'),
            ('<p a="<%== filters.WrapText().render() begin %>abc<% end %>">', '<p a="<b>">'),
        ]
        for body, expected in cases:
            with self.subTest(body=body), tempfile.TemporaryDirectory() as temp:
                folder = Path(temp)
                (folder / 'filters.ok').write_text(support)
                source = head + body
                result = self.generate(folder, source)
                self.assertEqual(result.returncode, 0, result.stderr)
                generated = (folder / 'target/generated/page.ok').read_text()
                self.assert_source_map(generated, source)
                self.assertNotIn('render(,', generated)
                (folder / 'main.ok').write_text('module main; import "template2" take Template2; '
                    'import "io/stdout" take Stdout; '
                    'main() is int { Template2().render(=> "page").write(Stdout()); 0; }')
                result = command(OKKAMA, 'run', folder / 'main.ok')
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertEqual(result.stdout, expected)


if __name__ == '__main__':
    unittest.main()
