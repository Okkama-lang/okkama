// What the debugger is asked to run. Nothing here needs VS Code, so t/debug.cjs runs it alone.

const fs = require("fs");
const path = require("path");

const BASE = { type: "okkama", request: "launch" };

/**
 * The nearest directory from `directory` up with a blade.toml. A package in pkg/ belongs to the project it is installed in, as
 * Blade has it (`manifest::project_root`).
 */
function projectOf(directory) {
  const is = at => fs.existsSync(path.join(at, "blade.toml"));
  let root = directory;
  while (!is(root)) {
    if (path.dirname(root) === root) {
      return undefined;
    }
    root = path.dirname(root);
  }
  for (;;) {
    const pkg = path.dirname(root);
    if (path.basename(pkg) !== "pkg" || !is(path.dirname(pkg))) {
      return root;
    }
    root = path.dirname(pkg);
  }
}

/** The names of `[apps.NAME]` in a manifest. */
function appsOf(manifest) {
  const names = manifest.split("\n").map(line => /^\s*\[apps\.(?:"([^"]+)"|([\w-]+))\]\s*(?:#.*)?$/.exec(line));
  return names.filter(Boolean).map(name => name[1] || name[2]);
}

/**
 * The launch of the file in the editor: its program, its tests, or the project of a file that has neither. `what` asks for one
 * of them. Throws what to tell the user when there is nothing to launch.
 */
function launchOf(file, text, folder, what) {
  const project = projectOf(path.dirname(file));
  const place = project ? { project } : { cwd: folder || path.dirname(file) };
  const name = path.basename(file);
  const hasMain = /^(?:async\s+)?main\s*\(/m.test(text);
  const hasTests = /^test\s+"/m.test(text);
  if (what === "tests" ? hasTests : !hasMain && hasTests && what !== "program") {
    return { ...BASE, name: `Tests of ${name}`, program: file, tests: true, ...place };
  }
  if (what === "tests") {
    throw new Error(`${name} has no tests.`);
  }
  if (hasMain) {
    return { ...BASE, name, program: file, ...place };
  }
  if (project) {
    return { ...BASE, name: path.basename(project), project };
  }
  throw new Error(`${name} has no main() and no tests. Open a program, or name one in launch.json.`);
}

/** The programs of the Blade project in `folder`. */
function projectLaunches(folder) {
  const manifest = path.join(folder, "blade.toml");
  if (!fs.existsSync(manifest)) {
    return [];
  }
  const apps = appsOf(fs.readFileSync(manifest, "utf8"));
  if (apps.length === 0) {
    return [{ ...BASE, name: `Debug ${path.basename(folder)}`, project: folder }];
  }
  return apps.map(app => ({ ...BASE, name: `Debug ${app}`, project: folder, app }));
}

/** The programs that `okkama debug --list` names, one on a line: its process and its path. */
function programsOf(list) {
  const lines = list.split("\n").map(line => /^(\d+) (.*)$/.exec(line));
  return lines.filter(Boolean).map(([, process, program]) => ({ process: Number(process), program }));
}

module.exports = { launchOf, projectLaunches, projectOf, appsOf, programsOf };
