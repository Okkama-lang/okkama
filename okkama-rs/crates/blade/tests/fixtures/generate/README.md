A minimal package using a trusted local generator (#1621).

Each `data/**/*.txt` contains one integer, such as `42`. `generate.ok` reads
all input/output pairs, writes an ordinary module exposing `Value().number()`,
and appends one line to `runs.txt` per invocation so tests can observe skips.
Run `blade generate` or `blade run`; the latter prints the generated number.
The generator writes the ownership header itself. Generated `.ok` files and
build stamps are created in temporary copies by the integration tests.
