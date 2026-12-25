use anyhow::Result;
use serde::Deserialize;
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
};

const GRAPH_INPUTS: &[&str] = &[
    "BUILD.bazel",
    "BUILD",
    "MODULE.bazel",
    "MODULE.bazel.lock",
    "WORKSPACE.bazel",
    "WORKSPACE",
    ".bazelrc",
    "Cargo.toml",
    "Cargo.lock",
];

#[derive(Deserialize)]
struct Project {
    crates: Vec<Crate>,
}

#[derive(Deserialize)]
struct Crate {
    root_module: PathBuf,
    source: Option<Source>,
}

#[derive(Default, Deserialize)]
struct Source {
    include_dirs: Option<Vec<PathBuf>>,
    #[serde(default)]
    exclude_dirs: Vec<PathBuf>,
}

fn owning_build(root: &Path, source: &Path) -> Option<PathBuf> {
    source
        .parent()?
        .ancestors()
        .take_while(|dir| dir.starts_with(root))
        .flat_map(|dir| [dir.join("BUILD.bazel"), dir.join("BUILD")])
        .find(|p| p.is_file())
}

// A missing, stale or incomplete graph needs a refresh, not a failed review.
fn covers(root: &Path, mut sources: Vec<PathBuf>, inputs: BTreeSet<PathBuf>) -> Result<bool> {
    let project = root.join("rust-project.json");
    let generated = project.metadata()?.modified()?;
    for path in inputs {
        let input = if path.exists() {
            path.as_path()
        } else {
            path.parent().unwrap_or(root)
        };
        if input.metadata()?.modified()? > generated {
            return Ok(false);
        }
    }
    let graph: Project = serde_json::from_slice(&fs::read(project)?)?;
    for krate in graph.crates {
        let module = root.join(krate.root_module);
        if !module.is_file() {
            continue;
        }
        let source = krate.source.unwrap_or_default();
        let includes = source
            .include_dirs
            .unwrap_or_else(|| vec![module.parent().unwrap_or(root).to_owned()]);
        sources.retain(|path| {
            let matches = |dir: &PathBuf| path.starts_with(root.join(dir));
            *path != module
                && (!includes.iter().any(matches) || source.exclude_dirs.iter().any(matches))
        });
        if sources.is_empty() {
            return Ok(true);
        }
    }
    Ok(false)
}

pub fn targets(root: &Path, base: &str, head: &str, paths: &[String]) -> Result<()> {
    let mut args = vec!["diff", "--name-only", "-z", base, head, "--"];
    args.extend(paths.iter().map(String::as_str));
    let diff = super::git(root, &args)?;
    let mut sources = Vec::new();
    let mut inputs = BTreeSet::new();
    let mut packages = BTreeSet::new();
    for name in diff.split_terminator('\0') {
        let path = root.join(name);
        let extension = path.extension().and_then(|e| e.to_str());
        if extension == Some("rs") && path.is_file() {
            if let Some(build) = owning_build(root, &path) {
                packages.insert(build.parent().unwrap().strip_prefix(root)?.to_owned());
                inputs.insert(build);
                sources.push(path);
            }
        } else if matches!(extension, Some("bzl" | "bazelrc"))
            || path
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| GRAPH_INPUTS.contains(&n))
        {
            inputs.insert(path);
        }
    }
    if sources.is_empty() {
        return Ok(());
    }
    inputs.extend(
        GRAPH_INPUTS
            .iter()
            .map(|p| root.join(p))
            .filter(|p| p.is_file()),
    );
    if !covers(root, sources, inputs).unwrap_or(false) {
        for package in packages {
            println!("//{}:all", package.display());
        }
    }
    Ok(())
}
