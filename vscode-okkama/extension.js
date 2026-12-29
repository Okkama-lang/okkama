// Launches the Rust Okkama language server and connects it to VS Code.

const childProcess = require("child_process");
const fs = require("fs");
const os = require("os");
const path = require("path");
const vscode = require("vscode");
const { LanguageClient } = require("vscode-languageclient/node");

let client;

// Copies installed from an Okkama release or from source had this ID up to 0.13.0 (#1540). VS Code keeps such a copy
// beside this one, but only one of them can register the command and run the server: this one leaves that to the
// older copy and offers to remove it.
const FORMER_ID = "local.okkama-vscode";

async function offerToRemoveFormerCopy() {
  const uninstall = "Uninstall the Older Copy";
  const answer = await vscode.window.showWarningMessage(
    `Okkama: An older copy of this extension (${FORMER_ID}) is installed and runs instead of this one.`,
    uninstall
  );
  if (answer !== uninstall) {
    return;
  }
  try {
    await vscode.commands.executeCommand("workbench.extensions.uninstallExtension", FORMER_ID);
  } catch (error) {
    vscode.window.showErrorMessage(`Okkama: Could not uninstall ${FORMER_ID}: ${error.message}`);
    return;
  }
  const reload = "Reload Window";
  if ((await vscode.window.showInformationMessage("Okkama: The older copy was uninstalled.", reload)) === reload) {
    await vscode.commands.executeCommand("workbench.action.reloadWindow");
  }
}

/** The Rust CLI supports okkama env; the legacy Perl launcher does not. */
function isRustOkkama(candidate) {
  try {
    const out = childProcess.execFileSync(candidate, ["env"], { timeout: 3000, encoding: "utf8" });
    return out.startsWith("okkama ");
  } catch (error) {
    return false;
  }
}

function serverPath(config) {
  const configured = config.get("serverPath");
  if (configured) {
    return configured;
  }
  const candidates = [];
  for (const folder of vscode.workspace.workspaceFolders || []) {
    candidates.push(path.join(folder.uri.fsPath, "okkama-rs", "target", "release", "okkama"));
  }
  // VS Code launched from the Dock may have a different PATH than the terminal.
  candidates.push(
    path.join(os.homedir(), ".local", "bin", "okkama"),
    "/usr/local/bin/okkama",
    "/opt/homebrew/bin/okkama",
    "okkama"
  );
  for (const candidate of candidates) {
    if ((candidate === "okkama" || fs.existsSync(candidate)) && isRustOkkama(candidate)) {
      return candidate;
    }
  }
  return "okkama";
}

function stdlibPath(config) {
  const configured = config.get("stdlibPath");
  if (configured) {
    return configured;
  }
  for (const folder of vscode.workspace.workspaceFolders || []) {
    const candidate = path.join(folder.uri.fsPath, "std");
    if (fs.existsSync(path.join(candidate, "io", "stdout.ok"))) {
      return candidate;
    }
  }
  return "";
}

async function start() {
  const config = vscode.workspace.getConfiguration("okkama");
  const command = serverPath(config);
  const serverOptions = {
    run: { command, args: ["lsp"] },
    debug: { command, args: ["lsp"] },
  };
  const clientOptions = {
    documentSelector: ["okkama", "okkama-template"].map(language => ({ scheme: "file", language })),
    initializationOptions: {
      stdlibPath: stdlibPath(config),
      importDirs: config.get("importDirs") || [],
    },
  };
  client = new LanguageClient("okkama", "Okkama", serverOptions, clientOptions);
  try {
    await client.start();
  } catch (error) {
    vscode.window.showErrorMessage(
      `Okkama: Could not start the language server (${command} lsp): ${error.message}. ` +
        "Set okkama.serverPath to the Okkama executable that provides the language server."
    );
  }
}

async function activate(context) {
  if (vscode.extensions.getExtension(FORMER_ID)) {
    offerToRemoveFormerCopy();
    return;
  }
  context.subscriptions.push(
    vscode.commands.registerCommand("okkama.restartServer", async () => {
      if (client) {
        await client.stop();
      }
      await start();
    })
  );
  await start();
}

function deactivate() {
  return client ? client.stop() : undefined;
}

module.exports = { activate, deactivate };
