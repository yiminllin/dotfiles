use crate::{data::Task, improve::ImproveCategory, work::WorkCategory};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Category {
    pub id: &'static str,
    pub label: &'static str,
    pub key: char,
}

impl Category {
    const fn new(id: &'static str, label: &'static str, key: char) -> Self {
        Self { id, label, key }
    }

    #[cfg(test)]
    pub fn hint(self) -> String {
        let (index, letter) = self
            .label
            .char_indices()
            .find(|(_, ch)| ch.eq_ignore_ascii_case(&self.key))
            .unwrap();
        format!(
            "{}[{letter}]{}",
            &self.label[..index],
            &self.label[index + letter.len_utf8()..]
        )
    }
}

const UNCAT: Category = Category::new("uncategorized", "Uncategorized", 'u');

pub(crate) fn options(project: &str) -> &'static [Category] {
    use Category as C;
    match project {
        "work" => {
            const {
                &[
                    C::new("feature", "Features", 'f'),
                    C::new("review", "Reviews", 'r'),
                    C::new("design", "Design", 'd'),
                    C::new("learning", "Learning", 'l'),
                    C::new("administrative", "Administrative", 'a'),
                    UNCAT,
                ]
            }
        }
        "improve" => {
            const {
                &[
                    C::new("dotfiles", "dotfiles", 'd'),
                    C::new("td", "td", 't'),
                    C::new("nvim", "nvim", 'n'),
                    C::new("kitty", "kitty", 'k'),
                    C::new("tmux", "tmux", 'm'),
                    C::new("fish", "fish", 'f'),
                    C::new("review", "review", 'r'),
                    C::new("pi", "pi", 'p'),
                    C::new("system", "system", 's'),
                    UNCAT,
                ]
            }
        }
        "code" => {
            const {
                &[
                    C::new("p2de_jl", "P2DE.jl", 'p'),
                    C::new("sqbt", "sqbt", 's'),
                    C::new("winmeow", "winmeow", 'w'),
                    C::new("ventcanary", "ventcanary", 'v'),
                    C::new("gildnug", "gildnug", 'g'),
                    C::new("fallowstead", "fallowstead", 'f'),
                    C::new("yimin.page", "yimin.page", 'y'),
                    C::new("duck101", "duck101", 'd'),
                    UNCAT,
                ]
            }
        }
        "read" => {
            const {
                &[
                    C::new("sim", "Sim", 's'),
                    C::new("comp_math", "Comp Math", 'm'),
                    C::new("robotics", "Robotics", 'o'),
                    C::new("systems_perf", "Systems & Perf", 'y'),
                    C::new("software_design", "Software Design", 'w'),
                    C::new("build", "Build", 'b'),
                    C::new("dev_productivity", "Dev Productivity", 'd'),
                    C::new("tools", "Tools", 't'),
                    C::new("rust", "Rust", 'r'),
                    C::new("c", "C", 'c'),
                    C::new("cpp", "C++", '+'),
                    C::new("julia", "Julia", 'j'),
                    C::new("python", "Python", 'p'),
                    UNCAT,
                ]
            }
        }
        "opensource" => {
            const {
                &[
                    C::new("nvim", "Neovim", 'n'),
                    C::new("pi", "Pi", 'p'),
                    C::new("cli_tools", "CLI Tools", 'c'),
                    C::new("interest", "Interest", 'i'),
                    UNCAT,
                ]
            }
        }
        _ => &[UNCAT],
    }
}

pub(crate) fn find(project: &str, id: &str) -> Option<Category> {
    options(project)
        .iter()
        .copied()
        .find(|value| value.id == id)
}

pub(crate) fn shortcut(project: &str, key: char) -> Option<Category> {
    let choices = options(project);
    choices
        .iter()
        .copied()
        .find(|choice| choice.key.eq_ignore_ascii_case(&key))
        .or_else(|| {
            let index = key.to_digit(10)?.checked_sub(1)? as usize;
            match project {
                "work" => find(
                    project,
                    [
                        "feature",
                        "review",
                        "design",
                        "administrative",
                        "uncategorized",
                    ]
                    .get(index)?,
                ),
                "improve" => find(
                    project,
                    ["td", "nvim", "pi", "kitty", "system", "uncategorized"].get(index)?,
                ),
                _ => choices.get(index).copied(),
            }
        })
}

pub(crate) fn selected(
    project: &str,
    stored: Option<&String>,
    work: WorkCategory,
    improve: ImproveCategory,
) -> Category {
    let legacy = match project {
        "work" => match work {
            WorkCategory::Feature => "feature",
            WorkCategory::Review => "review",
            WorkCategory::Design => "design",
            WorkCategory::Administrative => "administrative",
            WorkCategory::Uncategorized => "uncategorized",
        },
        "improve" => match improve {
            ImproveCategory::Td => "td",
            ImproveCategory::Nvim => "nvim",
            ImproveCategory::Agents => "pi",
            ImproveCategory::System => "system",
            ImproveCategory::Terminal | ImproveCategory::Uncategorized => "uncategorized",
        },
        _ => "uncategorized",
    };
    find(project, stored.map_or(legacy, String::as_str)).unwrap_or(UNCAT)
}

pub(crate) fn for_task(task: &Task) -> Category {
    let project = task.project.as_deref().unwrap_or_default();
    selected(
        project,
        task.categories.get(project),
        task.work.category,
        task.improve_category,
    )
}

pub(crate) fn legacy_work(id: &str) -> WorkCategory {
    match id {
        "feature" => WorkCategory::Feature,
        "review" => WorkCategory::Review,
        "design" | "learning" => WorkCategory::Design,
        "administrative" => WorkCategory::Administrative,
        _ => WorkCategory::Uncategorized,
    }
}

pub(crate) fn legacy_improve(id: &str) -> ImproveCategory {
    match id {
        "td" => ImproveCategory::Td,
        "nvim" => ImproveCategory::Nvim,
        "system" => ImproveCategory::System,
        "pi" => ImproveCategory::Agents,
        "kitty" | "tmux" | "fish" => ImproveCategory::Terminal,
        _ => ImproveCategory::Uncategorized,
    }
}
