// What F5 launches for a file (debug.js), without VS Code.

const assert = require("assert");
const fs = require("fs");
const os = require("os");
const path = require("path");
const { launchOf, projectLaunches, appsOf, programsOf } = require("../debug");

const root = fs.mkdtempSync(path.join(os.tmpdir(), "okkama-debug-"));
function file(name, text = "") {
  const at = path.join(root, name);
  fs.mkdirSync(path.dirname(at), { recursive: true });
  fs.writeFileSync(at, text);
  return at;
}

try {
  const base = { type: "okkama", request: "launch" };
  const main = "module a;\n\nasync main() is int {\n    0;\n}\n";
  const tests = 'module a;\n\ntest "x" {\n}\n';
  const neither = "module a;\n\nobject Domain {\n    main() is int { 0; }\n}\n";

  const lone = file("lone/a.ok");
  const cwd = path.dirname(lone);
  assert.deepStrictEqual(launchOf(lone, main), { ...base, name: "a.ok", program: lone, cwd });
  assert.deepStrictEqual(launchOf(lone, main + tests, root), { ...base, name: "a.ok", program: lone, cwd: root });
  assert.deepStrictEqual(launchOf(lone, tests), { ...base, name: "Tests of a.ok", program: lone, tests: true, cwd });
  assert.strictEqual(launchOf(lone, main + tests, root, "tests").tests, true);
  assert.throws(() => launchOf(lone, neither), /no main\(\) and no tests/);
  assert.throws(() => launchOf(lone, tests, root, "program"), /no main/);
  assert.throws(() => launchOf(lone, main, root, "tests"), /no tests/);

  const manifest = file("shop/blade.toml", '[module]\nname = "shop"\n[apps.web]\n[apps."cmd/cli"] # the other\n[apps.web.dependencies]\n');
  const shop = path.dirname(manifest);
  const model = file("shop/src/shop/model.ok");
  assert.deepStrictEqual(launchOf(model, main), { ...base, name: "model.ok", program: model, project: shop });
  assert.deepStrictEqual(launchOf(model, neither), { ...base, name: "shop", project: shop });
  file("shop/pkg/money/blade.toml");
  assert.strictEqual(launchOf(file("shop/pkg/money/src/money.ok"), tests).project, shop, "a package has the packages of its project");
  assert.deepStrictEqual(projectLaunches(shop).map(launch => [launch.name, launch.project, launch.app]), [
    ["Debug web", shop, "web"],
    ["Debug cmd/cli", shop, "cmd/cli"],
  ]);
  file("one/blade.toml", "[build]\n");
  assert.deepStrictEqual(projectLaunches(path.join(root, "one")), [{ ...base, name: "Debug one", project: path.join(root, "one") }]);
  assert.deepStrictEqual(projectLaunches(cwd), []);
  assert.deepStrictEqual(appsOf("[apps]\n[appsx.a]\n"), []);
  assert.deepStrictEqual(programsOf("12 /a b/shop.ok\n7 /x.ok\n"), [{ process: 12, program: "/a b/shop.ok" }, { process: 7, program: "/x.ok" }]);
  assert.deepStrictEqual(programsOf(""), []);
  console.log("debug: ok");
} finally {
  fs.rmSync(root, { recursive: true, force: true });
}
