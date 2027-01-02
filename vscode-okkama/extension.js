// Launches the Rust Okkama language server and the debugger, and connects them to VS Code.

const childProcess = require("child_process");
const fs = require("fs");
const os = require("os");
const path = require("path");
const util = require("util");
const vscode = require("vscode");
const { LanguageClient } = require("vscode-languageclient/node");
const { launchOf, programsOf, projectLaunches, projectOf } = require("./debug");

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

/** The launch of the file in the editor, as `launchOf` has it. */
function launchOfEditor(what) {
  const document = vscode.window.activeTextEditor && vscode.window.activeTextEditor.document;
  if (!document || document.languageId !== "okkama" || document.uri.scheme !== "file") {
    throw new Error("Open the .ok file to debug, or name one in launch.json.");
  }
  const folder = vscode.workspace.getWorkspaceFolder(document.uri);
  return launchOf(document.uri.fsPath, document.getText(), folder && folder.uri.fsPath, what);
}

function startDebugging(what, options) {
  return async () => {
    try {
      const configuration = launchOfEditor(what);
      const folder = vscode.workspace.getWorkspaceFolder(vscode.window.activeTextEditor.document.uri);
      await vscode.debug.startDebugging(folder, configuration, options);
    } catch (error) {
      vscode.window.showErrorMessage(`Okkama: ${error.message}`);
    }
  };
}

/** The process of a program that waits for a debugger: the only one, or the one the user picks. */
async function pickProcess() {
  const command = serverPath(vscode.workspace.getConfiguration("okkama"));
  let list;
  try {
    list = (await util.promisify(childProcess.execFile)(command, ["debug", "--list"], { timeout: 30000 })).stdout;
  } catch (error) {
    throw new Error(`${command} cannot attach to a program: update Okkama.`);
  }
  const programs = programsOf(list);
  if (programs.length === 0) {
    throw new Error("No program can be debugged now. Start one with: okkama debug --listen FILE");
  }
  if (programs.length === 1) {
    return programs[0].process;
  }
  const items = programs.map(({ process, program }) => ({ label: path.basename(program), description: `${process}`, detail: program, process }));
  const picked = await vscode.window.showQuickPick(items, { placeHolder: "Which program?", matchOnDescription: true });
  return picked && picked.process;
}

const configurations = {
  /** F5 without a launch.json comes with an empty configuration. */
  resolveDebugConfiguration(folder, configuration) {
    if (configuration.type || configuration.request) {
      return configuration;
    }
    try {
      return launchOfEditor();
    } catch (error) {
      vscode.window.showErrorMessage(`Okkama: ${error.message}`);
      return undefined;
    }
  },

  /** What a launch leaves out: the project of its program, where it runs, and which app of several. And which program to attach to. */
  async resolveDebugConfigurationWithSubstitutedVariables(folder, configuration) {
    if (configuration.request === "attach") {
      try {
        configuration.process = configuration.process || (await pickProcess());
        return configuration.process ? configuration : undefined;
      } catch (error) {
        vscode.window.showErrorMessage(`Okkama: ${error.message}`);
        return undefined;
      }
    }
    const program = [configuration.program].flat()[0];
    if (!configuration.project && typeof program === "string" && path.isAbsolute(program)) {
      configuration.project = projectOf(path.dirname(program));
    }
    if (!configuration.project) {
      if (folder && !configuration.cwd) {
        configuration.cwd = folder.uri.fsPath;
      }
      return configuration;
    }
    if (!program && !configuration.app) {
      const apps = projectLaunches(configuration.project).map(launch => launch.app).filter(Boolean);
      if (apps.length > 1) {
        configuration.app = await vscode.window.showQuickPick(apps, { placeHolder: "Which app of the project?" });
        return configuration.app && configuration;
      }
    }
    return configuration;
  },
};

/** The lists of Run and Debug. */
const launches = {
  provideDebugConfigurations(folder) {
    const found = folder ? projectLaunches(folder.uri.fsPath) : [];
    for (const what of ["program", "tests"]) {
      try {
        const launch = launchOfEditor(what);
        if (launch.program) {
          found.push(launch);
        }
      } catch (error) {
        // The file has no such thing to run.
      }
    }
    return found;
  },
};

const adapters = {
  createDebugAdapterDescriptor() {
    const config = vscode.workspace.getConfiguration("okkama");
    const command = serverPath(config);
    try {
      childProcess.execFileSync(command, ["help", "debug"], { timeout: 3000, stdio: "ignore" });
    } catch (error) {
      throw new Error(
        `${command} has no debugger: update Okkama, or set okkama.serverPath to the executable of a newer one.`
      );
    }
    const env = {};
    const stdlib = stdlibPath(config);
    if (stdlib) {
      env.OKKAMA_STDLIB_DIR = stdlib;
    }
    const dirs = [...(config.get("importDirs") || []), process.env.OKKAMA_IMPORT_DIRS].filter(Boolean);
    if (dirs.length > 0) {
      env.OKKAMA_IMPORT_DIRS = dirs.join(":");
    }
    return new vscode.DebugAdapterExecutable(command, ["debug", "--dap"], { env });
  },
};

function registerDebugger(context) {
  context.subscriptions.push(
    vscode.debug.registerDebugConfigurationProvider("okkama", configurations),
    vscode.debug.registerDebugConfigurationProvider("okkama", launches, vscode.DebugConfigurationProviderTriggerKind.Dynamic),
    vscode.debug.registerDebugAdapterDescriptorFactory("okkama", adapters),
    vscode.commands.registerCommand("okkama.debugFile", startDebugging("program")),
    vscode.commands.registerCommand("okkama.debugTests", startDebugging("tests")),
    vscode.commands.registerCommand("okkama.runFile", startDebugging("program", { noDebug: true }))
  );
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
  registerDebugger(context);
  await start();
}

function deactivate() {
  return client ? client.stop() : undefined;
}

module.exports = { activate, deactivate };
