"""Print the Bazel package labels needed to refresh a review's Rust graph."""

import json
import os
from pathlib import Path
import subprocess
import sys

BUILD_FILES = ("BUILD.bazel", "BUILD")
GRAPH_INPUTS = {
    *BUILD_FILES,
    "MODULE.bazel",
    "MODULE.bazel.lock",
    "WORKSPACE.bazel",
    "WORKSPACE",
    ".bazelrc",
    "Cargo.toml",
    "Cargo.lock",
}


def owning_build(root, source):
    for directory in source.parents:
        for name in BUILD_FILES:
            build = directory / name
            if build.is_file():
                return build
        if directory == root:
            break
    return None


def graph_covers(project, sources, inputs):
    try:
        generated_at = project.stat().st_mtime_ns
        if any((path if path.exists() else path.parent).stat().st_mtime_ns > generated_at for path in inputs):
            return False
        graph = json.loads(project.read_text())
        unlisted = set(sources)
        for crate in graph["crates"]:
            module = project.parent / crate["root_module"]
            if not module.is_file():
                continue
            source = crate.get("source") or {}
            includes = [project.parent / path for path in source.get("include_dirs", [module.parent])]
            excludes = [project.parent / path for path in source.get("exclude_dirs", [])]
            unlisted = {
                path for path in unlisted
                if path != module and not (
                    any(path.is_relative_to(directory) for directory in includes)
                    and not any(path.is_relative_to(directory) for directory in excludes)
                )
            }
            if not unlisted:
                return True
    except (OSError, KeyError, TypeError, AttributeError, ValueError):
        return False
    return False


def main(root, base, head, *paths):
    root = Path(root)
    result = subprocess.check_output([
        "git", "-C", str(root), "diff", "--name-only", "-z", base, head, "--", *paths,
    ])
    changed = {root / os.fsdecode(name) for name in result.split(b"\0") if name}
    sources = {}
    for path in changed:
        if path.suffix == ".rs" and path.is_file():
            if build := owning_build(root, path):
                sources[path] = build
    if not sources:
        return
    inputs = set(sources.values())
    inputs.update(root / name for name in GRAPH_INPUTS if (root / name).is_file())
    inputs.update(path for path in changed if path.name in GRAPH_INPUTS or path.suffix in {".bzl", ".bazelrc"})
    if not graph_covers(root / "rust-project.json", sources, inputs):
        packages = {build.parent.relative_to(root).as_posix() for build in sources.values()}
        for package in sorted(packages):
            print(f"//{'' if package == '.' else package}:all")


if __name__ == "__main__":
    try:
        main(*sys.argv[1:])
    except subprocess.CalledProcessError:
        sys.exit("review: could not inspect the Rust files in the pinned diff")
