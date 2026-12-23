//! Pi extensions bundled into the binary: the access guard, workflow modes and auto titles.
//! [`install`] writes them under the state directory before pi starts; they are passed to pi
//! with `--extension`.

use std::{
    fs,
    path::{Path, PathBuf},
};

use crate::{Error, Result};

struct BundledExtension {
    name: &'static str,
    files: &'static [(&'static str, &'static str)],
}

const EXTENSIONS: &[BundledExtension] = &[
    BundledExtension {
        name: "guard",
        files: &[
            ("index.js", include_str!("../extensions/guard/index.js")),
            ("policy.js", include_str!("../extensions/guard/policy.js")),
            (
                "package.json",
                include_str!("../extensions/guard/package.json"),
            ),
        ],
    },
    BundledExtension {
        name: "workflow",
        files: &[
            ("index.js", include_str!("../extensions/workflow/index.js")),
            (
                "policy.js",
                include_str!("../extensions/workflow/policy.js"),
            ),
            (
                "package.json",
                include_str!("../extensions/workflow/package.json"),
            ),
        ],
    },
    BundledExtension {
        name: "title",
        files: &[
            ("index.js", include_str!("../extensions/title/index.js")),
            ("title.js", include_str!("../extensions/title/title.js")),
            (
                "package.json",
                include_str!("../extensions/title/package.json"),
            ),
        ],
    },
];

/// Title prefix the guard extension puts on its confirmation `select`.
pub const GUARD_TITLE_PREFIX: &str = "[pi-chat-guard] ";

/// Writes the bundled extensions (only files whose content changed) and returns their entry points.
pub fn install(state_dir: &Path) -> Result<Vec<PathBuf>> {
    let root = state_dir.join("extensions");
    let mut entries = Vec::new();
    for extension in EXTENSIONS {
        let dir = root.join(extension.name);
        fs::create_dir_all(&dir)
            .map_err(|error| Error::new(format!("creating {}: {error}", dir.display())))?;
        for (file, contents) in extension.files {
            let path = dir.join(file);
            if fs::read_to_string(&path).is_ok_and(|current| current == *contents) {
                continue;
            }
            fs::write(&path, contents)
                .map_err(|error| Error::new(format!("writing {}: {error}", path.display())))?;
        }
        entries.push(dir.join("index.js"));
    }
    Ok(entries)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guard_prefix_matches_the_extension() {
        assert!(
            include_str!("../extensions/guard/policy.js")
                .contains(&format!("\"{GUARD_TITLE_PREFIX}\""))
        );
    }
}
