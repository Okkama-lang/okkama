## VS Code extension

[`okkama-vscode-@VERSION@.vsix`](https://github.com/@REPOSITORY@/releases/download/@TAG@/okkama-vscode-@VERSION@.vsix)
([SHA-256](https://github.com/@REPOSITORY@/releases/download/@TAG@/okkama-vscode-@VERSION@.vsix.sha256)) is the
Okkama extension for Visual Studio Code, `Okkama-lang.okkama-vscode` @EXTENSION@: highlighting for `.ok` files and the
client of the language server in the Okkama CLI (`okkama lsp`). The extension has its own version; this one was
built and tested with Okkama @VERSION@.

- **It does not include Okkama.** Install Okkama @VERSION@ from the packages of this release first. The `.pkg`,
  `.deb`, `.rpm` and `.tar.gz` installers do not install the extension or change VS Code settings.
- **Install or update:** in VS Code run **Extensions: Install from VSIX…** and pick the file, or run
  `code --install-extension okkama-vscode-@VERSION@.vsix --force`. Your settings stay. If
  `local.okkama-vscode` from a release up to 0.8.3 is installed, remove it: `code --uninstall-extension
  local.okkama-vscode`. Then run **Developer: Reload Window**.
- **Check the download:** `shasum -a 256 -c okkama-vscode-@VERSION@.vsix.sha256` (or `sha256sum -c`) in the
  folder that holds both files.
- **Which Okkama runs the server:** `okkama.serverPath` when set; otherwise a workspace build
  (`okkama-rs/target/release/okkama`), `~/.local/bin/okkama`, `/usr/local/bin/okkama`, `/opt/homebrew/bin/okkama`,
  then `okkama` on `PATH`. If a local build comes first, set `okkama.serverPath` to the packaged executable
  (`/usr/local/bin/okkama` after the `.pkg`, `/usr/bin/okkama` after the `.deb` or `.rpm`) and run
  **Okkama: Restart Language Server**.
