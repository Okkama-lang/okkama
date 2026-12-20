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


class Template2(unittest.TestCase):
    def generate(self, folder, source):
        (folder / 'page.tok').write_text(source)
        return command(OKKAMA, 'run', ROOT / 'std/template2/generate.ok', '--',
                       folder, 'page.tok', 'page.ok')

    def test_compile_and_render(self):
        cases = [
            ('<p title="<%= value %>"><%= value %></p>', 'string', '"<&\\\""',
             '<p title="&lt;&amp;&quot;">&lt;&amp;"</p>'),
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
        for body, typ, value, expected in cases:
            with self.subTest(body=body), tempfile.TemporaryDirectory() as temp:
                folder = Path(temp)
                source = f'% template Page (value is {typ});\n{body}'
                result = self.generate(folder, source)
                self.assertEqual(result.returncode, 0, result.stderr)
                (folder / 'main.ok').write_text('module main;\nimport "page" take Page;\n'
                    'import "template2/html" take Html;\nimport "io/stdout" take Stdout;\n'
                    f'main() is int {{ Page(value: {value}).write(Stdout()); 0; }}\n')
                run = command(OKKAMA, 'run', folder / 'main.ok')
                self.assertEqual(run.returncode, 0, run.stderr)
                self.assertEqual(run.stdout, expected)
                generated = (folder / 'page.ok').read_text()
                lines = generated.splitlines()
                mapping = lines[-1].split(' v1 ', 1)[1]
                # Source paths are JSON strings, followed by scalar spans.
                filename, end = json.JSONDecoder().raw_decode(mapping)
                self.assertEqual(filename, 'page.tok')
                for span in mapping[end:].split():
                    g, c, n, line, col = map(int, span.split(':'))
                    self.assertEqual(lines[g-1][c-1:c-1+n], source.splitlines()[line-1][col-1:col-1+n])

    def test_compiler_refuses_unsupported_types_and_typo(self):
        for typ, expression in [('string', 'value::typo'), ('@int', 'value'),
                                ('Html', 'value'), ('HtmlRendering', 'value')]:
            with self.subTest(typ=typ), tempfile.TemporaryDirectory() as temp:
                folder = Path(temp)
                body = f'<p title="<%= {expression} %>"></p>'
                result = self.generate(folder, f'% template Page (value is {typ});\n{body}')
                self.assertEqual(result.returncode, 0, result.stderr)
                checked = command(OKKAMA, 'check', folder / 'page.ok')
                self.assertNotEqual(checked.returncode, 0)
                self.assertIn('page.ok:', checked.stderr)

    def test_cap_field_typo(self):
        with tempfile.TemporaryDirectory() as temp:
            folder = Path(temp)
            (folder / 'blog.ok').write_text('module blog; object Post { Post(); cap Card { title is string { "Title"; } } }')
            result = self.generate(folder, '% import "blog" take Post;\n% template Page (post is Post::Card);\n<%= post::titel %>')
            self.assertEqual(result.returncode, 0, result.stderr)
            result = command(OKKAMA, 'check', folder / 'page.ok')
            self.assertNotEqual(result.returncode, 0)
            self.assertIn('page.ok:', result.stderr)
            self.assertIn('titel', result.stderr)

    def test_generation_positions(self):
        for body in ['<script><%= x %></script>', '<p onclick="<%= x %>"></p>',
                     '<p title=<%= x %>></p>', '<!-- <%= x %> -->', '<style><%= x %></style>',
                     '<%= W() begin %><b><% end %>', '<% end %>', '<%= W() begin %>',
                     '% for [1] -> n {\n<b>\n% }\n</b>',
                     '% if true {\n<b>\n% } else {\n</b>\n% }']:
            with self.subTest(body=body), tempfile.TemporaryDirectory() as temp:
                result = self.generate(Path(temp), '% template Page ();\n' + body)
                self.assertNotEqual(result.returncode, 0)
                self.assertRegex(result.stderr, r'page\.tok:\d+:\d+: ')

    def test_split_url_refused_at_render(self):
        with tempfile.TemporaryDirectory() as temp:
            folder = Path(temp)
            result = self.generate(folder, '% template Page ();\n<a href="java<%= "script" %>:x">x</a>')
            self.assertEqual(result.returncode, 0, result.stderr)
            (folder / 'main.ok').write_text('module main; import "page" take Page; '
                'main() is int { Page().html(); 0; }')
            result = command(OKKAMA, 'run', folder / 'main.ok')
            self.assertNotEqual(result.returncode, 0)
            self.assertIn('unsafe_url', result.stderr)

    def test_nested_and_sequential_wrappers(self):
        with tempfile.TemporaryDirectory() as temp:
            folder = Path(temp)
            (folder / 'panel.tok').write_text('% template Panel (content is Html);\n<section><%= content %></section>')
            result = command(OKKAMA, 'run', ROOT / 'std/template2/generate.ok', '--', folder, 'panel.tok', 'panel.ok')
            self.assertEqual(result.returncode, 0, result.stderr)
            result = self.generate(folder, '% import "panel" take Panel;\n% template Page ();\n'
                '<%= Panel() begin %>a<%= Panel() begin %>b<% end %><% end %><%= Panel() begin %>c<% end %>')
            self.assertEqual(result.returncode, 0, result.stderr)
            (folder / 'main.ok').write_text('module main; import "page" take Page; import "io/stdout" take Stdout; '
                'main() is int { Page().write(Stdout()); 0; }')
            result = command(OKKAMA, 'run', folder / 'main.ok')
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual(result.stdout, '<section>a<section>b</section></section><section>c</section>')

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
                    # The committed outputs are what the generator makes today.
                    for generated in folder.glob('views/**/*.ok'):
                        committed = ROOT / 'examples/blog-template2' / generated.relative_to(folder)
                        self.assertEqual(generated.read_text(), committed.read_text(), committed)
                    for generated in folder.glob('views/**/*.ok'):
                        source = generated.with_suffix('.tok').read_text()
                        lines = generated.read_text().splitlines()
                        mapping = lines[-1].split(' v1 ', 1)[1]
                        _, end = json.JSONDecoder().raw_decode(mapping)
                        for span in mapping[end:].split():
                            g, c, n, line, col = map(int, span.split(':'))
                            self.assertEqual(lines[g-1][c-1:c-1+n], source.splitlines()[line-1][col-1:col-1+n])
                if action == 'run':
                    self.assertEqual(result.stdout, (folder / 'main.expected').read_text())


if __name__ == '__main__':
    unittest.main()
