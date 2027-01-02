// Runs inside VS Code (tools/vscode/debug-smoke.py) against the installed extension: what a user does with F5.

const assert = require("assert");
const childProcess = require("child_process");
const fs = require("fs");
const path = require("path");
const vscode = require("vscode");

const LIMIT = 60000;

/** Resolves with the first of `seen` that `wanted` accepts, one that has come already or one that comes. */
class Messages {
  constructor() {
    this.all = [];
    this.waiting = [];
  }
  push(message) {
    this.all.push(message);
    this.waiting.splice(0).forEach(look => look());
  }
  async next(what, wanted) {
    const until = Date.now() + LIMIT;
    for (;;) {
      const index = this.all.findIndex(wanted);
      if (index !== -1) {
        return this.all.splice(0, index + 1)[index];
      }
      await new Promise((resolve, reject) => {
        const timer = setTimeout(() => reject(new Error(`no ${what}: ${JSON.stringify(this.all)}`)), Math.max(0, until - Date.now()));
        this.waiting.push(() => { clearTimeout(timer); resolve(); });
      });
    }
  }
}

const messages = new Messages();
const event = name => messages.next(name, message => message.type === "event" && message.event === name);

/** The program prints `text`, in as many events as it comes. */
async function printed(text) {
  let output = "";
  while (output.length < text.length) {
    output += (await messages.next(`output after ${JSON.stringify(output)}`, message => message.event === "output" && message.body.category === "stdout")).body.output;
  }
  assert.strictEqual(output, text);
}

async function open(file) {
  await vscode.window.showTextDocument(await vscode.workspace.openTextDocument(file));
}

function breakpoint(file, line) {
  vscode.debug.addBreakpoints([new vscode.SourceBreakpoint(new vscode.Location(vscode.Uri.file(file), new vscode.Position(line - 1, 0)))]);
}

async function stopped(reason, line) {
  assert.strictEqual((await event("stopped")).body.reason, reason);
  const session = vscode.debug.activeDebugSession;
  const { stackFrames } = await session.customRequest("stackTrace", { threadId: 1 });
  assert.strictEqual(stackFrames[0].line, line);
  const { scopes } = await session.customRequest("scopes", { frameId: stackFrames[0].id });
  const { variables } = await session.customRequest("variables", { variablesReference: scopes[0].variablesReference });
  return Object.fromEntries(variables.map(variable => [variable.name, variable.value]));
}

/** The editor shows the line of the stop. */
async function shown(file, line) {
  for (const until = Date.now() + LIMIT; ; await new Promise(resolve => setTimeout(resolve, 50))) {
    const item = vscode.debug.activeStackItem;
    const editor = vscode.window.activeTextEditor;
    if (item && "frameId" in item && editor.document.uri.fsPath === file && editor.selection.active.line === line - 1) {
      return;
    }
    assert(Date.now() < until, `the editor is at ${editor && editor.document.uri.fsPath}:${editor && editor.selection.active.line + 1}`);
  }
}

async function check(root) {
  const extension = vscode.extensions.getExtension("Okkama-lang.okkama-vscode");
  assert(extension, "the extension is not installed");
  vscode.debug.registerDebugAdapterTrackerFactory("okkama", { createDebugAdapterTracker: () => ({ onDidSendMessage: message => messages.push(message) }) });
  const main = path.join(root, "src", "main.ok");
  const money = path.join(root, "src", "money.ok");

  // F5 on a program of a Blade project, twice: a breakpoint in another file, steps, the variables, the output.
  await open(main);
  breakpoint(money, 6);
  for (let round = 0; round < 2; round++) {
    await vscode.commands.executeCommand("workbench.action.debug.start");
    assert.deepStrictEqual(await stopped("breakpoint", 6), { self: "Price { cents: 250 }", count: "2" });
    await shown(money, 6);
    await vscode.commands.executeCommand("workbench.action.debug.stepOver");
    assert.strictEqual((await stopped("step", 7)).all, "500");
    await vscode.commands.executeCommand("workbench.action.debug.stepOut");
    await stopped("step", 8);
    await shown(main, 8);
    await vscode.commands.executeCommand("workbench.action.debug.continue");
    await printed("500 one\n");
    assert.strictEqual((await event("exited")).body.exitCode, 0);
    await event("terminated");
    await new Promise(resolve => setTimeout(resolve, 500));
    await open(main);
  }

  // The tests of a file without main().
  await open(money);
  await vscode.commands.executeCommand("okkama.debugTests");
  assert.strictEqual((await stopped("breakpoint", 6)).count, "3");
  await vscode.commands.executeCommand("workbench.action.debug.stop");
  await event("terminated");

  // Run Without Debugging passes the breakpoint.
  await new Promise(resolve => setTimeout(resolve, 500));
  await open(main);
  await vscode.commands.executeCommand("okkama.runFile");
  assert.strictEqual((await event("exited")).body.exitCode, 0);
  await event("terminated");

  // A program of its own terminal (#1877): it waits for the editor, stops for it, and goes on when the editor leaves.
  await new Promise(resolve => setTimeout(resolve, 500));
  const config = vscode.workspace.getConfiguration("okkama");
  const env = config.get("stdlibPath") ? { ...process.env, OKKAMA_STDLIB_DIR: config.get("stdlibPath") } : process.env;
  const program = childProcess.spawn(config.get("serverPath"), ["debug", "--listen", "--wait", main, "two"], { env, stdio: ["ignore", "pipe", "pipe"] });
  try {
    let [output, errors] = ["", ""];
    program.stdout.on("data", text => (output += text));
    const waits = new Promise((resolve, reject) => {
      program.stderr.on("data", text => (errors += text).includes("waits for a debugger") && resolve());
      program.on("exit", () => reject(new Error(`the program does not wait: ${errors}`)));
    });
    const ended = new Promise(resolve => program.on("close", resolve));
    await waits;
    assert(await vscode.debug.startDebugging(undefined, { type: "okkama", request: "attach", name: "Attach", process: program.pid }));
    assert.strictEqual((await stopped("breakpoint", 6)).count, "2");
    assert.strictEqual(output, "");
    await vscode.commands.executeCommand("workbench.action.debug.disconnect");
    assert.strictEqual(await ended, 0, errors);
    assert.strictEqual(output, "500 two\n");
  } finally {
    program.kill();
  }
}

exports.run = async () => {
  const { root, result } = JSON.parse(process.env.OKKAMA_DEBUG_SMOKE);
  try {
    await check(root);
    fs.writeFileSync(result, "ok");
  } catch (error) {
    fs.writeFileSync(result, `${error.stack}\n`);
    throw error;
  }
};
