//! Composer helpers: attaching images and text files, building the prompt, and listing
//! project files for `@path` mentions.

use std::{
    fs,
    path::{Path, PathBuf},
};

use crate::{Error, Result, session::ImageAttachment};

/// Files attached as text are capped so one huge file cannot blow the context window.
pub const MAX_TEXT_FILE_BYTES: usize = 256 * 1024;

const SKIPPED_DIRS: [&str; 8] = [
    ".git",
    "node_modules",
    "target",
    ".svelte-kit",
    "dist",
    "build",
    ".next",
    ".venv",
];

/// A text file attached to the next prompt.
#[derive(Debug, Clone, PartialEq)]
pub struct FileAttachment {
    pub path: PathBuf,
    pub name: String,
    pub content: String,
}

pub fn image_mime_type(path: &Path) -> Option<&'static str> {
    let extension = path.extension()?.to_str()?.to_ascii_lowercase();
    Some(match extension.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        _ => return None,
    })
}

pub fn load_image(path: &Path) -> Result<ImageAttachment> {
    let name = file_name(path);
    let mime_type = image_mime_type(path)
        .ok_or_else(|| Error::new(format!("{name} is not a PNG, JPEG, GIF or WebP image")))?;
    let bytes =
        fs::read(path).map_err(|error| Error::new(format!("{}: {error}", path.display())))?;
    Ok(ImageAttachment {
        name,
        mime_type: mime_type.to_string(),
        data: base64(&bytes),
    })
}

pub fn load_text_file(path: &Path) -> Result<FileAttachment> {
    let name = file_name(path);
    let bytes =
        fs::read(path).map_err(|error| Error::new(format!("{}: {error}", path.display())))?;
    if bytes.len() > MAX_TEXT_FILE_BYTES {
        return Err(Error::new(format!(
            "{name} is larger than {} KB",
            MAX_TEXT_FILE_BYTES / 1024
        )));
    }
    let content =
        String::from_utf8(bytes).map_err(|_| Error::new(format!("{name} is not a text file")))?;
    Ok(FileAttachment {
        path: path.to_path_buf(),
        name,
        content,
    })
}

/// The prompt text with attached files appended as `<file path="…">` blocks.
pub fn build_prompt(text: &str, files: &[FileAttachment]) -> String {
    let mut message = text.to_string();
    for file in files {
        message.push_str(&format!(
            "\n\n<file path=\"{}\">\n{}\n</file>",
            file.path.display(),
            file.content
        ));
    }
    message
}

/// Project-relative paths of files under `root`, skipping VCS, dependency and build folders.
pub fn list_project_files(root: &Path, limit: usize) -> Vec<String> {
    let mut files = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        let mut entries: Vec<_> = entries.flatten().collect();
        entries.sort_by_key(|entry| entry.file_name());
        for entry in entries {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            if file_type.is_dir() {
                if !SKIPPED_DIRS.contains(&name.as_str()) {
                    stack.push(path);
                }
            } else if file_type.is_file()
                && let Ok(relative) = path.strip_prefix(root)
            {
                files.push(relative.to_string_lossy().replace('\\', "/"));
                if files.len() >= limit {
                    return files;
                }
            }
        }
    }
    files.sort();
    files
}

/// Case-insensitive subsequence match, e.g. "chpnl" matches "chat_panel.rs". Best matches first.
pub fn fuzzy_filter<'a>(candidates: &'a [String], query: &str, limit: usize) -> Vec<&'a String> {
    let query: Vec<char> = query
        .to_lowercase()
        .chars()
        .filter(|ch| !ch.is_whitespace())
        .collect();
    if query.is_empty() {
        return candidates.iter().take(limit).collect();
    }
    let mut scored: Vec<(usize, &String)> = candidates
        .iter()
        .filter_map(|candidate| {
            let lower = candidate.to_lowercase();
            let mut chars = lower.char_indices();
            let mut first = None;
            let mut last = 0;
            for wanted in &query {
                let (ix, _) = chars.find(|(_, ch)| ch == wanted)?;
                first.get_or_insert(ix);
                last = ix;
            }
            Some((last - first.unwrap_or(0) + candidate.len() / 8, candidate))
        })
        .collect();
    scored.sort_by_key(|(score, _)| *score);
    scored
        .into_iter()
        .take(limit)
        .map(|(_, candidate)| candidate)
        .collect()
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Standard base64 with padding.
pub fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = (chunk[0] as u32) << 16
            | (*chunk.get(1).unwrap_or(&0) as u32) << 8
            | *chunk.get(2).unwrap_or(&0) as u32;
        out.push(ALPHABET[(n >> 18) as usize & 63] as char);
        out.push(ALPHABET[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 {
            ALPHABET[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            ALPHABET[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_matches_known_vectors() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn fuzzy_filter_prefers_tight_matches() {
        let files = vec![
            "src/chat_panel.rs".to_string(),
            "src/c/h/a/t.rs".to_string(),
            "README.md".to_string(),
        ];
        let matches = fuzzy_filter(&files, "chat", 10);
        assert_eq!(matches, vec![&files[0], &files[1]]);
    }

    #[test]
    fn prompt_appends_files_and_project_listing_skips_build_dirs() {
        let root = std::env::temp_dir().join(format!("pi-chat-attach-{}", std::process::id()));
        fs::create_dir_all(root.join("src")).unwrap();
        fs::create_dir_all(root.join("node_modules/x")).unwrap();
        fs::write(root.join("src/a.rs"), "fn a() {}").unwrap();
        fs::write(root.join("node_modules/x/index.js"), "").unwrap();
        assert_eq!(list_project_files(&root, 100), vec!["src/a.rs".to_string()]);
        let file = load_text_file(&root.join("src/a.rs")).unwrap();
        assert_eq!(
            build_prompt("look", &[file]),
            format!(
                "look\n\n<file path=\"{}\">\nfn a() {{}}\n</file>",
                root.join("src/a.rs").display()
            )
        );
        fs::remove_dir_all(root).ok();
    }
}
