# Installing Okkama

Prebuilt packages for **macOS 12 Monterey or newer (Apple Silicon and Intel; since 0.7.10)** and **Linux x86_64 and
arm64** are on the [Releases](https://github.com/Okkama-lang/okkama/releases) page:
tagged versions and nightly pre-releases built from `develop`
(`okkama-nightly-20270102-1`, the first build of that day; its version is
`0.13-20270102-1`). Each package
contains `okkama`, `sparrow`, `blade`, the standard library and host
cryptography built into Sparrow.

| Platform | Installer | Archive |
|---|---|---|
| macOS, Apple Silicon | `okkama-<version>-macos-aarch64.pkg` | `okkama-<version>-macos-aarch64.tar.gz` |
| macOS, Intel | `okkama-<version>-macos-x86_64.pkg` | `okkama-<version>-macos-x86_64.tar.gz` |
| Linux x86_64 (glibc 2.17+) | `okkama-<version>-linux-x86_64.deb`, `okkama-<version>-linux-x86_64.rpm` | `okkama-<version>-linux-x86_64.tar.gz` |
| Linux arm64 (glibc 2.17+; after 0.10) | `okkama-<version>-linux-aarch64.deb`, `okkama-<version>-linux-aarch64.rpm` | `okkama-<version>-linux-aarch64.tar.gz` |

Replace `<version>` with the downloaded release version in the command templates below, and `x86_64` with `aarch64` on
Linux arm64 (`uname -m` prints `aarch64` there). Linux containers and virtual machines on a Mac with Apple silicon are
arm64.

```sh
# Debian / Ubuntu
sudo apt install "./okkama-<version>-linux-x86_64.deb"

# RPM-based distributions (glibc 2.17+)
sudo dnf install "./okkama-<version>-linux-x86_64.rpm"

# macOS: the .pkg installs into /usr/local; or, without root, from the archive:
tar -xzf "okkama-<version>-macos-aarch64.tar.gz"
"./okkama-<version>-macos-aarch64/install.sh"        # into ~/.local (--prefix DIR)
```

Each package and archive has a `.sha256` file next to it. Check it with
`shasum -a 256 -c FILE.sha256` (replace `FILE` with the asset filename).
The macOS packages are not signed yet:
open the `.pkg` with right-click → *Open*, and for an archive downloaded in a
browser run `xattr -dr com.apple.quarantine okkama-*` once.

**From source** requires Rust 1.100+, Cargo, Git, Make, Bash, `rsync`, and a
C/C++ build toolchain. On macOS 12.0+, install Xcode Command Line Tools.
On Linux, install your distribution's compiler/linker tools; if aws-lc selects
its CMake backend, CMake is needed too. From a terminal:

```sh
git clone https://github.com/Okkama-lang/okkama.git && cd okkama
make install                      # into ~/.local; PREFIX=/opt/okkama make install
```

**Upgrading** is installing again over the same prefix. `lib/okkama` belongs to Okkama:

- The archive's `install.sh` replaces `lib/okkama` as a whole. The `.deb` and `.rpm` packages are upgraded by the
  package manager, which removes the files a new version no longer has.
- `make install` (the repository's `install.sh`) replaces the binaries, the standard library and ICU, and removes by
  name the files older versions installed and nothing uses now: `lib/okkama/native/<os>-<arch>/libokkama_native.*`
  of 0.5.8 and older. Other files there stay. A file that cannot be removed is named in a warning, and the installation
  goes on.

Nothing outside `bin/okkama`, `bin/sparrow`, `bin/blade`, `lib/okkama` and the installed manual pages is touched.
`lib/okkama/uninstall.sh` removes the installation.

Add `~/.local/bin` (or your prefix's `bin`) to `PATH`:

```sh
export PATH="$HOME/.local/bin:$PATH"
okkama --version
okkama env
```

`make install` also tries to install the VS Code extension when VS Code and
npm are available. ICU 76.1 is optional: build it with
`tools/build-icu-collation.sh` before installation to enable `locale/sorting`;
otherwise those natives report `unsupported`. `okkama` finds the standard
library and any installed ICU relative to its executable. `okkama env` shows
the installed locations.

## What is installed

`okkama -v`, `sparrow -v` and `blade -v` print the version. `--version` also says what the program was built from:

```text
$ okkama --version
okkama 0.12.9
commit    af2b86d2f728ba2003fc9df2fa73c4887fa99f4c
tree      clean
profile   release
rustc     1.100.1 (LLVM 23.1.5)
platform  linux-x86_64
std       /usr/lib/okkama/std
          506 files, sha256 4c1f09d2e7ab3381
```

- `commit` is the commit of the source. A build from a source archive has no Git metadata and says `unknown`.
- `tree` is `modified` when the sources of the program differed from that commit.
- `profile` is the build's cargo profile. `release, PGO` is a build optimized with a profile of runs (`make install-pgo`).
- `std` is the standard library this `okkama` uses, and a digest of its modules. Two machines with the same digest have
  the same standard library.

To report a problem, add the output of `okkama --version` and `okkama env`, and the checksum of the program:
`sha256sum "$(command -v okkama)"`, or `shasum -a 256 "$(command -v okkama)"` on macOS. Two builds of one commit can
have different checksums.

## Your first program

```sh
blade new hello && cd hello       # project skeleton: src/main.ok
okkama src/main.ok                # run it
```

The generated skeleton prints `hello from okkama`.

Replace `src/main.ok` with the following complete program. The module has no
version here: Blade takes it from `blade.toml`.
`main() is int` is the entry point; its result is the process exit status.

```typescript
module hello;

import "io/stdout" take Stdout;

main() is int {
    Stdout().writeln("Hello, Okkama!");
    0;
}

test "a greeting can be assembled" {
    test.ok("Hello, " + "Okkama!" == "Hello, Okkama!");
}
```

```sh
okkama src/main.ok                   # run (Sparrow JIT)
okkama -t src/main.ok                # run the file's `test` blocks
okkama fmt -w src/main.ok            # format in place
okkama lint src/main.ok              # errors, warnings, lint findings
okkama build src/main.ok -o hello.spb && sparrow hello.spb
```

The program prints `Hello, Okkama!` and exits with status 0. `-t` runs inline
`test` blocks instead of `main`; this file has one. With no tests, `-t` exits
with `okkama: Test run requires at least one test` (status 4).

## Editor support

The [`vscode-okkama`](../vscode-okkama/) extension (VS Code 1.91+)
provides highlighting and the
`okkama lsp` language server — diagnostics, completion, signatures,
references, rename and formatting — and a debugger: **F5** runs a program, its
tests or a Blade project with breakpoints, steps and variables, and can attach
to a program started with `okkama debug --listen`. Install it from the
[Marketplace](https://marketplace.visualstudio.com/items?itemName=Okkama-lang.okkama-vscode)
(`code --install-extension Okkama-lang.okkama-vscode`). Each GitHub release also
carries it as `okkama-vscode-<version>.vsix` (**Extensions: Install from
VSIX…**, or `code --install-extension FILE.vsix --force`). It does not include
Okkama, which the release's packages install. From a checkout, `make vscode` packages and
installs it when the VS Code CLI is available (requires Node.js 22.12+ and npm);
otherwise install the generated VSIX manually. Set `okkama.serverPath` to the
executable if automatic discovery selects another installation, and `okkama.stdlibPath` to
the matching std directory if needed. Any TextMate-compatible editor can use
[`okkama.tmLanguage.json`](../vscode-okkama/syntaxes/okkama.tmLanguage.json).
