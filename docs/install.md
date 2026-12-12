# Installing Okkama

Prebuilt packages for **macOS 12 Monterey or newer (Apple Silicon and Intel)** and **Linux x86_64**
are on the [Releases](https://github.com/Okkama-lang/okkama/releases) page:
tagged versions and a rolling `nightly` built from `develop`. Each package
contains `okkama`, `sparrow`, `blade`, the standard library and the host
crypto library.

| Platform | Installer | Archive |
|---|---|---|
| macOS, Apple Silicon | `okkama-<version>-macos-aarch64.pkg` | `okkama-<version>-macos-aarch64.tar.gz` |
| macOS, Intel | `okkama-<version>-macos-x86_64.pkg` | `okkama-<version>-macos-x86_64.tar.gz` |
| Linux x86_64 (glibc 2.35+) | `okkama-<version>-linux-x86_64.deb`, `okkama-<version>-linux-x86_64.rpm` | `okkama-<version>-linux-x86_64.tar.gz` |

```sh
# Debian / Ubuntu
sudo apt install ./okkama-<version>-linux-x86_64.deb

# Fedora 36+, RHEL 10, openSUSE Tumbleweed (glibc 2.35+)
sudo dnf install ./okkama-<version>-linux-x86_64.rpm

# macOS: the .pkg installs into /usr/local; or, without root, from the archive:
tar -xzf okkama-<version>-macos-aarch64.tar.gz
./okkama-<version>-macos-aarch64/install.sh        # into ~/.local (--prefix DIR)
```

Every file has a `.sha256` next to it. The macOS packages are not signed yet:
open the `.pkg` with right-click → *Open*, and for an archive downloaded in a
browser run `xattr -dr com.apple.quarantine okkama-*` once.

**From source** (Rust 1.97+; macOS requires 12.0 or newer):

```sh
git clone https://github.com/Okkama-lang/okkama.git && cd okkama
make install                      # into ~/.local; PREFIX=/opt/okkama make install
```

`okkama` finds the standard library and ICU next to itself; host cryptography
is built into Sparrow. `okkama env` shows the installed locations.

## Your first program

```sh
blade new hello && cd hello       # project skeleton: src/main.ok
okkama src/main.ok                # run it
```

`main() is int` is the entry point; its result is the process exit status.

```okkama
module hello v1.0.0;

import "io/stdout" take Stdout;

main() is int {
    Stdout().writeln("Hello, Okkama!");
    0;
}
```

```sh
okkama hello.ok                   # run (Sparrow JIT)
okkama -t hello.ok                # run the file's `test` blocks
okkama fmt -w hello.ok            # format in place
okkama lint hello.ok              # errors, warnings, lint findings
okkama build hello.ok -o hello.spb && sparrow hello.spb
```

## Editor support

The [`vscode-okkama`](../vscode-okkama/) extension provides highlighting and the
`okkama lsp` language server — diagnostics, completion, signatures,
references, rename and formatting. Each GitHub release carries it as
`okkama-vscode-<version>.vsix` (**Extensions: Install from VSIX…**, or
`code --install-extension <file> --force`); it does not include Okkama, which
the release's packages install. From a checkout, `make vscode` packages and
installs it. Any TextMate-compatible editor can use
[`okkama.tmLanguage.json`](../vscode-okkama/syntaxes/okkama.tmLanguage.json).
