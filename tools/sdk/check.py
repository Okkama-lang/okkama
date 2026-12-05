#!/usr/bin/env python3
"""Package the Rust extension SDK and use it the way a crates.io consumer will (#1238). Publishes nothing.

1. Export a commit (git archive), lift `publish = false` of okkama-ext-abi, okkama-ext-macros and okkama-ext in
   that throwaway copy only, check each package's file list against tools/sdk/package-files.txt and `cargo package`
   the three (leaves first; Cargo verifies okkama-ext against the two packaged leaves). Prints each .crate's sha256
   and checks the licence of each: `license = "MIT OR Apache-2.0"` in its normalized Cargo.toml, LICENSE-MIT and
   LICENSE-APACHE byte for byte as tools/sdk/licenses (themselves pinned to the official texts), and no other
   licence or notice file (the SDK only; the rest of Okkama is GPL-3.0-only).
2. Build a Cargo local registry with the three packages and the crates.io releases their Cargo.lock files name
   (index lines and .crate files from crates.io, checked against the index checksum).
3. In an empty CARGO_HOME whose only configuration replaces crates.io with that registry, outside the repository:
   - run each unpacked package's own tests (`cargo test --locked`);
   - build consumers that name `okkama-ext = "0.1.0"` only: the guide's extension (tools/sdk/fixtures/guide,
     edition 2024), the okkama-ext README's example (edition 2021, `unsafe_code = "deny"`, `missing_docs = "warn"`,
     no warning allowed) and the conformance extension (tools/sdk/fixtures/conformance); each Cargo.lock may hold
     no package without a registry source but the consumer itself.
4. With --okkama: `okkama ext declare` of the guide's library must give fixtures/guide/native.ok, and the
   conformance programs run with that host, plain and with OKKAMA_EXT_CHECK=1. With --blade as well: the guide's
   Blade walkthrough (blade new, sync, build, run, run --no-native) with its expected output.

It also checks that docs/extensions.md shows every file of tools/sdk/fixtures/guide verbatim.

With --minimal-versions (needs a nightly toolchain and crates.io): each unpacked package resolved with
`cargo +nightly update -Z direct-minimal-versions` (the two leaves patched in, since they are not on crates.io yet)
and built with --all-targets, so the lower bounds the manifests state are true.

usage: check.py OUT [--commit REV] [--toolchain NAME]... [--okkama PATH] [--blade PATH] [--minimal-versions]
OUT must not exist. --toolchain (repeatable) builds the consumers with each rustup toolchain (default: cargo on
PATH). The packaging side uses the caller's Cargo cache and crates.io, and works from an empty CARGO_HOME (as on
a fresh CI runner); the consumers use only the local registry.
"""
import argparse, hashlib, io, json, os, platform, shutil, subprocess, sys, tarfile, tempfile, urllib.request
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parent.parent
SDK = ["okkama-ext-abi", "okkama-ext-macros", "okkama-ext"]
CRATES_IO = "registry+https://github.com/rust-lang/crates.io-index"
SDK_LICENSE = "MIT OR Apache-2.0"
LEGAL_PREFIXES = ("LICENSE", "COPYING", "NOTICE", "COPYRIGHT", "AUTHORS")
# The official texts: Apache-2.0 as https://www.apache.org/licenses/LICENSE-2.0.txt, unchanged; MIT as the SPDX/OSI
# text with its copyright line (line 3) put back to the template's placeholder.
APACHE_SHA256 = "cfc7749b96f63bd31c3c42b5c471bf756814053e847c10f3eb003417bc523d30"
MIT_TEMPLATE_SHA256 = "24f09d6d1dc1534b8efcaca939ddec1969cac255471aae25d299ab8e81ada29f"
MIT_COPYRIGHT_LINE = 2
DYLIB = "dylib" if platform.system() == "Darwin" else "so"


def log(text):
    print(text, flush=True)


def run(args, cwd=None, env=None, want=0, quiet=False, stdout_only=False):
    """Runs a command, prints it with its output and exit status, and returns (status, output).

    With stdout_only the returned output is the command's stdout alone: Cargo's status lines ("Updating crates.io
    index", coloured when CARGO_TERM_COLOR=always) go to stderr and must not mix into data such as a file list."""
    log(f"$ {' '.join(str(a) for a in args)}" + (f"   (in {cwd})" if cwd else ""))
    done = subprocess.run([str(a) for a in args], cwd=cwd, env=env, stdout=subprocess.PIPE,
                          stderr=subprocess.PIPE if stdout_only else subprocess.STDOUT, text=True)
    shown = [l for l in done.stdout.splitlines() if not l.lstrip().startswith(("Compiling ", "Unpacking ", "Downloaded "))]
    if not quiet:
        for line in shown:
            log(line)
    log(f"[exit {done.returncode}]")
    if want is not None and done.returncode != want:
        if quiet:
            log(done.stdout)
        if stdout_only:
            log(done.stderr)
        sys.exit(f"unexpected exit status {done.returncode} (wanted {want})")
    return done.returncode, done.stdout


def fetch(url):
    request = urllib.request.Request(url, headers={"User-Agent": "okkama-sdk-check"})
    with urllib.request.urlopen(request, timeout=60) as response:
        return response.read()


def index_path(name):
    n = name.lower()
    return {1: "1", 2: "2", 3: f"3/{n[0]}"}.get(len(n), f"{n[:2]}/{n[2:4]}") + "/" + n


def unpack(crate, into):
    with tarfile.open(crate) as archive:
        archive.extractall(into)
    return Path(into) / crate.name[: -len(".crate")]


def package(commit, out):
    export = out / "export"
    export.mkdir(parents=True)
    archive = subprocess.run(["git", "-C", REPO, "archive", commit, "okkama-rs"], check=True, capture_output=True).stdout
    with tarfile.open(fileobj=io.BytesIO(archive)) as tar:
        tar.extractall(export)
    workspace = export / "okkama-rs"
    for name in SDK:
        manifest = workspace / "crates" / name / "Cargo.toml"
        text = manifest.read_text()
        if text.count("\npublish = false\n") != 1:
            sys.exit(f"{name}: expected one `publish = false` to lift")
        manifest.write_text(text.replace("\npublish = false\n", "\npublish = true\n"))
    listed = []
    for name in SDK:
        # Not --offline: on a cold Cargo cache (a fresh CI runner) listing resolves the workspace from crates.io's
        # index; the consumers' side stays isolated in its own CARGO_HOME.
        _, output = run(["cargo", "package", "-p", name, "--list"], cwd=workspace, quiet=True, stdout_only=True)
        listed += [f"{name}: {line}" for line in output.splitlines() if line]
    expected = (HERE / "package-files.txt").read_text().split("\n")
    expected = [line for line in expected if line and not line.startswith("#")]
    if listed != expected:
        log("\n".join(listed))
        sys.exit("the packages' files differ from tools/sdk/package-files.txt (above: what `cargo package --list` gives)")
    log("package files: as tools/sdk/package-files.txt")
    target = out / "target"
    run(["cargo", "package"] + sum([["-p", n] for n in SDK], []), cwd=workspace,
        env=dict(os.environ, CARGO_TARGET_DIR=str(target)))
    crates = out / "crates"
    crates.mkdir()
    for name in SDK:
        [built] = (target / "package").glob(f"{name}-[0-9]*.crate")
        shutil.copy(built, crates / built.name)
        log(f"sha256 {hashlib.sha256(built.read_bytes()).hexdigest()}  {built.name}")
    packaged = sorted(crates.glob("*.crate"))
    check_legal(packaged, sdk_licenses(commit))
    return packaged


def sdk_licenses(commit):
    """The SDK's licence texts at the commit, tools/sdk/licenses/{LICENSE-APACHE,LICENSE-MIT}, name -> bytes, each
    checked against the official text."""
    names = subprocess.run(["git", "-C", REPO, "ls-tree", "--name-only", f"{commit}:tools/sdk/licenses"], check=True,
                           capture_output=True, text=True).stdout.split()
    if names != ["LICENSE-APACHE", "LICENSE-MIT"]:
        sys.exit(f"tools/sdk/licenses at {commit} holds {names}, not LICENSE-APACHE and LICENSE-MIT")
    texts = {n: subprocess.run(["git", "-C", REPO, "show", f"{commit}:tools/sdk/licenses/{n}"], check=True,
                               capture_output=True).stdout for n in names}
    problem = license_text_problem(texts)
    if problem:
        sys.exit(f"tools/sdk/licenses at {commit}: {problem}")
    return texts


def license_text_problem(texts):
    """Why the two texts are not the official Apache-2.0 and MIT ones, or None."""
    if hashlib.sha256(texts["LICENSE-APACHE"]).hexdigest() != APACHE_SHA256:
        return "LICENSE-APACHE is not the official Apache License 2.0 text"
    lines = texts["LICENSE-MIT"].split(b"\n")
    if len(lines) <= MIT_COPYRIGHT_LINE or not lines[MIT_COPYRIGHT_LINE].startswith(b"Copyright (c) "):
        return "LICENSE-MIT has no copyright line where the MIT text has it"
    lines[MIT_COPYRIGHT_LINE] = b"Copyright (c) <year> <copyright holders>"
    if hashlib.sha256(b"\n".join(lines)).hexdigest() != MIT_TEMPLATE_SHA256:
        return "LICENSE-MIT is not the MIT License text (copyright line aside)"
    return None


def package_license(manifest):
    """`license` and `license-file` of a Cargo.toml's [package], as written (cargo's normalized manifest quotes
    them on one line each)."""
    section, found = None, {}
    for line in manifest.splitlines():
        line = line.strip()
        if line.startswith("["):
            section = line
        elif section == "[package]" and "=" in line:
            key, value = (part.strip() for part in line.split("=", 1))
            if key in ("license", "license-file", "license.workspace"):
                found[key] = value.strip('"')
    return found


def legal_problem(stem, members, read, texts):
    """Why a packaged crate does not carry the SDK's licence, or None: `members` are the archive's paths and
    `read(path)` gives a member's bytes."""
    manifest = package_license(read(f"{stem}/Cargo.toml").decode())
    if manifest != {"license": SDK_LICENSE}:
        return f"Cargo.toml's licence fields are {manifest}, not license = \"{SDK_LICENSE}\" alone"
    legal = sorted(m.split("/", 1)[1] for m in members
                   if m.count("/") == 1 and m.split("/", 1)[1].upper().startswith(LEGAL_PREFIXES))
    if legal != sorted(texts):
        return f"holds {legal} as licence and notice files, not {sorted(texts)}"
    for name, text in texts.items():
        if read(f"{stem}/{name}") != text:
            return f"{name} differs from tools/sdk/licenses/{name}"
    return None


def check_legal(crates, texts):
    """Each .crate is `MIT OR Apache-2.0` and carries both texts byte for byte (cargo packages nothing from outside a
    crate's directory, so each crate holds copies; the workspace test sdk_crates_carry_their_license keeps them equal
    to tools/sdk/licenses in the tree)."""
    for crate in crates:
        stem = crate.name[: -len(".crate")]
        with tarfile.open(crate) as archive:
            members = [m.name for m in archive.getmembers() if m.isfile()]
            problem = legal_problem(stem, members, lambda path: archive.extractfile(path).read(), texts)
        if problem:
            sys.exit(f"{crate.name}: {problem}")
    log(f"legal: license = \"{SDK_LICENSE}\", {', '.join(texts)} as tools/sdk/licenses (official texts) in every "
        f"package, no other licence file")


def registry(crates, out):
    """A local registry: the packaged crates, and the crates.io releases their own Cargo.lock files resolved."""
    root = out / "registry"
    lines = {}
    pins = set()
    with tempfile.TemporaryDirectory() as tmp:
        for crate in crates:
            data = crate.read_bytes()
            unpacked = unpack(crate, tmp)
            meta = json.loads(subprocess.run(
                ["cargo", "metadata", "--no-deps", "--format-version", "1", "--manifest-path",
                 str(unpacked / "Cargo.toml")], check=True, capture_output=True, text=True).stdout)["packages"][0]
            deps = []
            for d in meta["dependencies"]:
                if d.get("path") or d["source"] != CRATES_IO:
                    sys.exit(f"{crate.name}: dependency {d['name']} is not a crates.io one: {d}")
                deps.append({"name": d["rename"] or d["name"], "req": d["req"], "features": d["features"],
                             "optional": d["optional"], "default_features": d["uses_default_features"],
                             "target": d["target"], "kind": d["kind"] or "normal",
                             **({"package": d["name"]} if d["rename"] else {})})
            lines[meta["name"]] = [{"name": meta["name"], "vers": meta["version"], "deps": deps,
                                    "cksum": hashlib.sha256(data).hexdigest(), "features": meta["features"],
                                    "yanked": False, "links": meta["links"], "rust_version": meta["rust_version"]}]
            root.mkdir(exist_ok=True)
            shutil.copy(crate, root / crate.name)
            lock = (unpacked / "Cargo.lock").read_text()
            for block in lock.split("[[package]]")[1:]:
                fields = dict(l.split(" = ", 1) for l in block.strip().splitlines() if " = " in l)
                if fields.get("source", "").strip('"') == CRATES_IO:
                    name, version = fields["name"].strip('"'), fields["version"].strip('"')
                    if name not in SDK:
                        pins.add((name, version))
    for name, version in sorted(pins):
        published = [json.loads(l) for l in fetch(f"https://index.crates.io/{index_path(name)}").decode().splitlines() if l]
        line = next(l for l in published if l["vers"] == version)
        data = fetch(f"https://static.crates.io/crates/{name}/{name}-{version}.crate")
        if hashlib.sha256(data).hexdigest() != line["cksum"]:
            sys.exit(f"{name} {version}: the download does not match the crates.io index checksum")
        (root / f"{name}-{version}.crate").write_bytes(data)
        lines.setdefault(name, []).append(line)
        log(f"crates.io {name} {version} (checksum as index.crates.io)")
    for name, entries in lines.items():
        path = root / "index" / index_path(name)
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text("".join(json.dumps(e, separators=(",", ":")) + "\n" for e in entries))
    return root


def consumer_env(out, toolchain):
    """An empty environment: its own HOME and CARGO_HOME, whose only config replaces crates.io by the registry."""
    home = out / "home"
    cargo_home = home / ".cargo"
    cargo_home.mkdir(parents=True, exist_ok=True)
    (cargo_home / "config.toml").write_text(
        f'[source.crates-io]\nreplace-with = "okkama-sdk-local"\n\n'
        f'[source.okkama-sdk-local]\nlocal-registry = "{out / "registry"}"\n')
    cargo = Path(shutil.which("cargo")).parent
    env = {"HOME": str(home), "CARGO_HOME": str(cargo_home), "TERM": "dumb", "PATH": f"{cargo}:/usr/bin:/bin"}
    env["RUSTUP_HOME"] = os.environ.get("RUSTUP_HOME", str(Path.home() / ".rustup"))
    if toolchain:
        env["RUSTUP_TOOLCHAIN"] = toolchain
    return env


def check_lock(lock, own):
    for block in lock.read_text().split("[[package]]")[1:]:
        fields = dict(l.split(" = ", 1) for l in block.strip().splitlines() if " = " in l)
        name = fields["name"].strip('"')
        if name != own and fields.get("source", "").strip('"') != CRATES_IO:
            sys.exit(f"{lock}: {name} has no crates.io source")


def consumer(directory, name, manifest, files, env):
    directory.mkdir(parents=True)
    (directory / "Cargo.toml").write_text(manifest)
    for path, text in files.items():
        (directory / path).parent.mkdir(parents=True, exist_ok=True)
        (directory / path).write_text(text)
    run(["cargo", "generate-lockfile"], cwd=directory, env=env)
    _, output = run(["cargo", "build", "--release", "--locked"], cwd=directory, env=env)
    if "warning" in output:
        sys.exit(f"{name}: the build warns")
    check_lock(directory / "Cargo.lock", name)
    library = directory / "target" / "release" / f"lib{name.replace('-', '_')}.{DYLIB}"
    if not library.exists():
        sys.exit(f"{library} was not built")
    return library


def readme_consumer():
    """The okkama-ext README's manifest lines and example, as an edition 2021 crate with strict lints."""
    readme = (REPO / "okkama-rs/crates/okkama-ext/README.md").read_text()
    blocks = readme.split("```")
    toml = next(b for b in blocks if b.startswith("toml\n"))[5:]
    rust = next(b for b in blocks if b.startswith("rust\n"))[5:]
    manifest = ('[package]\nname = "readme-example"\nversion = "0.1.0"\nedition = "2021"\npublish = false\n\n'
                + toml + '\n[lints.rust]\nunsafe_code = "deny"\nmissing_docs = "warn"\n')
    return manifest, {"src/lib.rs": "//! The okkama-ext README's example.\n" + rust}


def conformance(library, okkama, work):
    """Every fixtures/conformance/*.ok after the library's declarations (its own imports first), plain and with
    OKKAMA_EXT_CHECK=1, against NAME.expected; then each fault of faults.txt."""
    fixtures = HERE / "fixtures" / "conformance"
    _, declared = run([okkama, "ext", "declare", library], quiet=True)
    for program in sorted(fixtures.glob("*.ok")):
        lines = program.read_text().splitlines()
        imports = ["import \"io/stdout\" take Stdout;", "import \"async/scope\" take FutureGroup;"]
        imports += [l for l in lines if l.startswith("import ")]
        body = "\n".join(l for l in lines if not l.startswith("import "))
        path = work / program.name
        path.write_text(declared.replace("module rust_sample;", "module rust_sample;\n" + "\n".join(imports), 1)
                        + "\n" + body + "\n")
        expected = program.with_suffix(".expected")
        for checked in ["0", "1"]:
            _, output = run(["env", f"OKKAMA_EXT_CHECK={checked}", okkama, "run", "--ext", library, path])
            if expected.exists() and output != expected.read_text():
                sys.exit(f"{program.name}: output differs from {expected.name}")
    head = declared.replace("module rust_sample;", "module rust_sample;\nimport \"io/stdout\" take Stdout;", 1)
    for line in (fixtures / "faults.txt").read_text().splitlines():
        name, expression, expected = line.split("\t")
        path = work / f"fault-{name}.ok"
        path.write_text(head + f"\nasync main() is int {{ {expression}; 0; }}\n")
        _, output = run([okkama, "run", "--ext", library, path], want=None, quiet=True)
        if expected not in output:
            sys.exit(f"fault {name}: {expected!r} not in {output!r}")
        log(f"fault {name}: {expected}")


def blade_walkthrough(guide_library_crate, blade, okkama, work, env):
    fixtures = HERE / "fixtures" / "guide"
    env = dict(env, PATH=f"{Path(blade).parent}:{Path(okkama).parent}:{env['PATH']}")
    run(["blade", "new", "greet"], cwd=work, env=env)
    run(["blade", "new", "hello"], cwd=work, env=env)
    greet, hello = work / "greet", work / "hello"
    (greet / "src" / "main.ok").unlink()
    shutil.copytree(guide_library_crate, greet / "native", ignore=shutil.ignore_patterns("target"))
    shutil.copy(fixtures / "greet-blade.toml", greet / "blade.toml")
    shutil.copy(fixtures / "greet.ok", greet / "src" / "greet.ok")
    shutil.copy(fixtures / "native.ok", greet / "src" / "native.ok")
    shutil.copy(fixtures / "hello-blade.toml", hello / "blade.toml")
    shutil.copy(fixtures / "hello-main.ok", hello / "src" / "main.ok")
    run(["blade", "sync"], cwd=hello, env=env)
    run(["blade", "build"], cwd=hello, env=dict(env, CARGO_NET_OFFLINE="true", CARGO_BUILD_JOBS="4"))
    expected = (fixtures / "expected.txt").read_text()
    for extra in [{}, {"OKKAMA_EXT_CHECK": "1"}]:
        _, output = run(["blade", "run"], cwd=hello, env=dict(env, **extra))
        if output != expected + "[exit 0]\n" and output != expected:
            sys.exit("blade run: output differs from fixtures/guide/expected.txt")
    _, output = run(["blade", "run", "--no-native"], cwd=hello, env=env, want=1)
    if 'Native symbol "greet/native@0::add/2" is not registered' not in output:
        sys.exit("blade run --no-native: unexpected refusal")


def minimal_versions(crates, out):
    root = out / "minimal-versions"
    root.mkdir()
    unpacked = {crate.name: unpack(crate, root) for crate in crates}
    (root / ".cargo").mkdir()
    patch = "".join(f'{path.name.rsplit("-", 1)[0]} = {{ path = "{path}" }}\n' for path in unpacked.values()
                    if not path.name.startswith("okkama-ext-0"))
    (root / ".cargo/config.toml").write_text("# The SDK's leaves are not on crates.io yet.\n[patch.crates-io]\n" + patch)
    env = dict(os.environ, CARGO_TARGET_DIR=str(root / "target"))
    for path in unpacked.values():
        run(["cargo", "+nightly", "update", "-Z", "direct-minimal-versions"], cwd=path, env=env)
        run(["cargo", "+nightly", "build", "--all-targets"], cwd=path, env=env)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("out", type=Path)
    parser.add_argument("--commit", default="HEAD")
    parser.add_argument("--toolchain", action="append", default=[])
    parser.add_argument("--okkama")
    parser.add_argument("--blade")
    parser.add_argument("--minimal-versions", action="store_true")
    args = parser.parse_args()
    out = args.out.resolve()
    if out.exists():
        sys.exit(f"{out} exists")
    commit = subprocess.run(["git", "-C", REPO, "rev-parse", args.commit], check=True, capture_output=True,
                            text=True).stdout.strip()
    log(f"# commit {commit}")
    guide = (REPO / "docs/extensions.md").read_text()
    for fixture in sorted((HERE / "fixtures/guide").iterdir()):
        if fixture.read_text().rstrip("\n") not in guide:
            sys.exit(f"docs/extensions.md does not show {fixture} as it is: the guide and its check differ")
    log("guide: docs/extensions.md shows every file of tools/sdk/fixtures/guide")
    log("# 1. package")
    crates = package(commit, out / "pkg")
    if args.minimal_versions:
        log("# 1b. direct minimal versions (nightly)")
        minimal_versions(crates, out / "pkg")
    log("# 2. local registry")
    registry(crates, out)
    fixtures = HERE / "fixtures"
    for toolchain in args.toolchain or [None]:
        tag = toolchain or "default"
        env = consumer_env(out, toolchain)
        work = out / "work" / tag
        log(f"# 3. consumers, toolchain {tag}")
        run(["cargo", "--version"], env=env)
        run(["rustc", "--version"], env=env)
        unpacked = work / "unpacked"
        unpacked.mkdir(parents=True)
        for crate in crates:
            run(["cargo", "test", "--locked"], cwd=unpack(crate, unpacked), env=env)
        guide = work / "guide"
        library = consumer(guide, "greet-native", (fixtures / "guide/native-Cargo.toml").read_text(),
                           {"src/lib.rs": (fixtures / "guide/native-lib.rs").read_text()}, env)
        manifest, files = readme_consumer()
        consumer(work / "readme", "readme-example", manifest, files, env)
        conformance_library = consumer(
            work / "conformance", "okkama-ext-conformance",
            '[package]\nname = "okkama-ext-conformance"\nversion = "0.1.0"\nedition = "2024"\npublish = false\n\n'
            '[lib]\ncrate-type = ["cdylib"]\n\n[dependencies]\nokkama-ext = "0.1.0"\n',
            {"src/lib.rs": (fixtures / "conformance/lib.rs").read_text()}, env)
        if args.okkama:
            log(f"# 4. host {args.okkama}")
            run([args.okkama, "--version"])
            _, declared = run([args.okkama, "ext", "declare", library], quiet=True)
            if declared != (fixtures / "guide/native.ok").read_text() + "\n[exit 0]\n" and \
                    declared != (fixtures / "guide/native.ok").read_text():
                log(declared)
                sys.exit("okkama ext declare differs from fixtures/guide/native.ok")
            log("ext declare: as fixtures/guide/native.ok")
            conformance(conformance_library, args.okkama, work / "conformance")
            if args.blade:
                log("# 5. Blade walkthrough")
                (work / "blade").mkdir()
                blade_walkthrough(guide, args.blade, args.okkama, work / "blade", env)
    log("# done: every check passed")


main()
