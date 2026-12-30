#!/usr/bin/env python3
"""Lists what nothing in Apollo uses. A public item of a library never counts as unused, so this makes
the app, apollo-shell and ghostty-sys one program, in target/dead-code, and lets rustc look at that.
What only tests use counts as unused too. Then the dependencies that no source file names.

    python3 scripts/dead-code.py test --locked -p apollo-app --no-run

The arguments are the cargo command whose built dependencies it takes, so a run after the tests builds
nothing. With `check --target <triple>` it looks at another system's code.
"""
import json, os, pathlib, re, subprocess, sys

# In Cargo.toml only to turn on a feature of theirs.
FEATURES_ONLY = {"gpui_linux"}

root = pathlib.Path(__file__).resolve().parent.parent
work = root / "target/dead-code"
command = sys.argv[1:] or sys.exit(__doc__)


def output(*args):
    done = subprocess.run(args, cwd=root, stdout=subprocess.PIPE)
    if done.returncode:
        sys.exit(f"dead-code: {args[0]} failed")
    return done.stdout.decode("utf-8")


host = re.search(r"^host: (\S+)", output("rustc", "-vV"), re.M)[1]
target = command[command.index("--target") + 1] if "--target" in command else host
built = [json.loads(line) for line in output("cargo", *command, "--message-format=json-render-diagnostics").splitlines()
         if line.startswith("{")]
metadata = json.loads(output("cargo", "metadata", "--locked", "--format-version", "1", "--filter-platform", target))
packages = {package["id"]: package for package in metadata["packages"]}
nodes = {packages[node["id"]]["name"]: node for node in metadata["resolve"]["nodes"] if node["id"] in metadata["workspace_members"]}
out_dirs = {packages[m["package_id"]]["name"]: pathlib.Path(m["out_dir"]).as_posix()
            for m in built if m["reason"] == "build-script-executed" and m["package_id"] in packages}


def library(package):
    """The built library of a dependency. One a build script uses as well can be there twice: ours has debug info."""
    found = [m for m in built if m["reason"] == "compiler-artifact" and m["package_id"] == package
             and not {"bin", "custom-build", "test", "example"} & set(m["target"]["kind"])]
    if len({m["filenames"][0] for m in found}) > 1:
        found = [m for m in found if m["profile"]["debuginfo"]]
    files = {next(f for f in m["filenames"] if f.endswith((".rlib", ".rmeta", ".so", ".dylib", ".dll"))) for m in found}
    if len(files) != 1:
        sys.exit(f"dead-code: {len(files)} built libraries of {package}: {sorted(files)}")
    return pathlib.Path(files.pop())


def copy(source, destination, *edits):
    """Copies a crate's sources; the files they include stay where they are."""
    for path in source.rglob("*.rs"):
        text = path.read_text(encoding="utf-8")
        text = re.sub(r'(include(?:_str|_bytes)?!\(\s*")([^"]+)', lambda m: m[1] + (path.parent / m[2]).as_posix(), text)
        for pattern, replacement in edits:
            text = re.sub(pattern, replacement, text)
        to = destination / path.relative_to(source)
        if to == destination / "lib.rs":
            to = destination / "mod.rs"
        to.parent.mkdir(parents=True, exist_ok=True)
        to.write_text(text, encoding="utf-8")


# Files of an earlier run are written over; one that is gone from the sources has no `mod` left.
# An export nobody takes counts too, and rustc never reports a public one.
private = (r"\bpub use\b", "pub(crate) use")
copy(root / "src", work / "src", private, (r"(?<![\w:])(apollo_shell|ghostty_sys)::", r"crate::\1::"))
copy(root / "crates/apollo-shell/src", work / "src/apollo_shell", private, (r"\bcrate::", "crate::apollo_shell::"))
copy(root / "crates/ghostty-sys/src", work / "src/ghostty_sys", (r'env!\("OUT_DIR"\)', f'"{out_dirs["ghostty-sys"]}"'))
with open(work / "src/main.rs", "a", encoding="utf-8") as main:
    main.write("\nmod apollo_shell;\nmod ghostty_sys;\n")

externs, unnamed = {}, []
for name, node in nodes.items():
    folder = pathlib.Path(packages[node["id"]]["manifest_path"]).parent
    files = {*folder.glob("build.rs"), *folder.glob("src/**/*.rs"), *folder.glob("tests/**/*.rs")}
    # A test may take in a vendored file by its path.
    files |= {(path.parent / other).resolve() for path in files for other in re.findall(r'#\[path = "([^"]+)"', path.read_text(encoding="utf-8"))}
    sources = re.sub(r"//.*", "", "\n".join(path.read_text(encoding="utf-8") for path in files if path.exists()))
    for dependency in node["deps"]:
        if dependency["name"] not in FEATURES_ONLY and not re.search(rf"\b{dependency['name']}\b", sources):
            unnamed.append(f"{name}: nothing names its dependency {dependency['name']}")
        if dependency["pkg"] not in metadata["workspace_members"] and any(kind["kind"] is None for kind in dependency["dep_kinds"]):
            externs[dependency["name"]] = library(dependency["pkg"])
for line in unnamed:
    print(line, file=sys.stderr)

app = packages[nodes["apollo-app"]["id"]]
env = {**os.environ, "CARGO_MANIFEST_DIR": str(root), "CARGO_PKG_VERSION": app["version"], "GHOSTTY_COMMIT": "0",
       "OUT_DIR": out_dirs["apollo-app"]}
rustc = ["rustc", "src/main.rs", "--crate-name", "apollo_app", "--edition", app["edition"], "--emit", "metadata", "--out-dir", ".",
         "--target", target, "--cfg", 'feature="quickjs"', "-A", "warnings", "-D", "dead_code", "-D", "unused_imports"]
# Each built library has a folder of its own.
for folder in sorted({str(pathlib.Path(m["filenames"][0]).parent) for m in built if m["reason"] == "compiler-artifact"}):
    rustc += ["-L", f"dependency={folder}"]
for name, path in externs.items():
    rustc += ["--extern", f"{name}={path}"]
# More than a command line on Windows may have.
(work / "arguments").write_text("\n".join(rustc[1:]), encoding="utf-8")
sys.exit(subprocess.run(["rustc", "@arguments"], cwd=work, env=env).returncode or bool(unnamed))
