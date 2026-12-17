// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 ecoPrimals Contributors

//! File tools on the MCP hub: `read`, `glob`, and `grep`.
//!
//! These are the three looks an agent takes before it describes a folder.
//! They stay on this machine, inside one workspace root, and they never
//! write. A path that leaves the root, or a file that holds a secret, is
//! refused.

use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::{Component, Path, PathBuf};

use regex::Regex;
use serde_json::{Value, json};

/// Default page of a `read`, in lines.
const READ_LINES: usize = 300;
/// Largest page of a `read`.
const READ_CAP: usize = 2_000;
/// Default number of paths `glob` returns.
const GLOB_LIMIT: usize = 100;
/// Largest number of paths `glob` may return.
const GLOB_CAP: usize = 200;
/// Default number of `grep` hits.
const GREP_HITS: usize = 80;
/// Largest number of `grep` hits.
const GREP_CAP: usize = 200;
/// Directories entered while walking, so a nest cannot be scanned forever.
const WALK_CAP: usize = 20_000;

const SKIP_DIRS: &[&str] = &[
    ".git",
    "target",
    "node_modules",
    "ingested",
    "depot",
    "dist",
    ".cursor",
];

/// Run `read`, `glob`, or `grep`. The caller has already checked the name.
///
/// # Errors
///
/// A missing argument, a path outside the workspace, a closed file, or a
/// pattern the matcher cannot use.
pub fn call(name: &str, args: &Value) -> Result<String, String> {
    match name {
        "read" => read(args),
        "glob" => glob_paths(args),
        "grep" => grep(args),
        other => Err(format!("There is no file tool called {other:?}.")),
    }
}

fn read(args: &Value) -> Result<String, String> {
    let root = root_of(args)?;
    let raw = text_arg(args, "path").ok_or_else(|| "This tool needs \"path\".".to_string())?;
    let place = place(&root, raw)?;
    if closed_name(&place) {
        return Err("That file stays closed.".to_string());
    }
    let meta = std::fs::metadata(&place).map_err(|_| format!("Not found: {raw}"))?;
    if meta.is_dir() {
        return list_dir(&place, &root, limit_of(args, READ_LINES, READ_CAP)?);
    }
    let offset = offset_of(args)?;
    let limit = limit_of(args, READ_LINES, READ_CAP)?;
    read_file(&place, offset, limit)
}

fn list_dir(dir: &Path, root: &Path, limit: usize) -> Result<String, String> {
    let mut names = Vec::new();
    let read = std::fs::read_dir(dir).map_err(|e| format!("Cannot list {}: {e}", show(root, dir)))?;
    for entry in read.flatten() {
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_symlink() {
            continue;
        }
        let mut name = entry.file_name().to_string_lossy().into_owned();
        if closed_file_name(&name) {
            continue;
        }
        if kind.is_dir() {
            name.push('/');
        }
        names.push(name);
    }
    names.sort();
    if names.is_empty() {
        return Ok("Empty directory".to_string());
    }
    let shown = names.len().min(limit);
    let mut out = names[..shown].join("\n");
    if names.len() > shown {
        out.push_str(&format!(
            "\n\n(showing {shown} of {}. Pass a larger limit, or read a deeper path.)",
            names.len()
        ));
    }
    Ok(out)
}

fn read_file(path: &Path, offset: usize, limit: usize) -> Result<String, String> {
    let file = File::open(path).map_err(|e| format!("Cannot read {}: {e}", path.display()))?;
    let mut reader = BufReader::new(file);
    let mut header = [0_u8; 512];
    let n = {
        use std::io::Read;
        reader.read(&mut header).unwrap_or(0)
    };
    if header[..n].contains(&0) {
        let len = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
        return Ok(format!("Binary file, {len} bytes. It was not opened as text."));
    }
    let file = File::open(path).map_err(|e| format!("Cannot read {}: {e}", path.display()))?;
    let reader = BufReader::new(file);
    let mut out = String::new();
    let mut next = 0_usize;
    let end = offset + limit;
    for (i, line) in reader.lines().enumerate() {
        let number = i + 1;
        if number < offset {
            continue;
        }
        if number >= end {
            next = number;
            break;
        }
        let line = line.map_err(|e| format!("Cannot read {}: {e}", path.display()))?;
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(&format!("{number}: {line}"));
    }
    if out.is_empty() {
        return Ok("Empty file".to_string());
    }
    if next > 0 {
        out.push_str(&format!("\n\n(next offset: {next})"));
    }
    Ok(out)
}

fn glob_paths(args: &Value) -> Result<String, String> {
    let root = root_of(args)?;
    let pattern = text_arg(args, "pattern").ok_or_else(|| "This tool needs \"pattern\".".to_string())?;
    let start = match text_arg(args, "path") {
        Some(path) => place(&root, path)?,
        None => root.clone(),
    };
    if !start.is_dir() {
        return Err(format!("Search path is not a directory: {}", show(&root, &start)));
    }
    let limit = limit_of(args, GLOB_LIMIT, GLOB_CAP)?;
    let matcher = glob_regex(pattern)?;
    let mut hits = Vec::new();
    let mut more = false;
    walk(&start, &root, &mut |path, rel| {
        if !matcher.is_match(rel) && !matcher.is_match(rel.rsplit('/').next().unwrap_or(rel)) {
            return true;
        }
        // A pattern with a slash matches the relative path only.
        if pattern.contains('/') && !matcher.is_match(rel) {
            return true;
        }
        if hits.len() >= limit {
            more = true;
            return false;
        }
        let _ = path;
        hits.push(rel.to_string());
        true
    });
    if hits.is_empty() {
        return Ok("No files found".to_string());
    }
    let mut out = hits.join("\n");
    if more {
        out.push_str(&format!(
            "\n\n(Results are truncated: showing first {limit}. Use a more specific pattern or path.)"
        ));
    }
    Ok(out)
}

fn grep(args: &Value) -> Result<String, String> {
    let root = root_of(args)?;
    let pattern = text_arg(args, "pattern").ok_or_else(|| "This tool needs \"pattern\".".to_string())?;
    if pattern.len() > 200 {
        return Err("pattern is too long.".to_string());
    }
    let matcher = Regex::new(pattern).map_err(|e| format!("pattern is not a regular expression: {e}"))?;
    let start = match text_arg(args, "path") {
        Some(path) => place(&root, path)?,
        None => root.clone(),
    };
    let limit = limit_of(args, GREP_HITS, GREP_CAP)?;
    let mut hits = Vec::new();
    let mut more = false;
    let mut scan = |path: &Path, rel: &str| -> bool {
        if closed_name(path) {
            return true;
        }
        let Ok(file) = File::open(path) else {
            return true;
        };
        let reader = BufReader::new(file);
        for (i, line) in reader.lines().enumerate() {
            let Ok(line) = line else {
                return true;
            };
            if line.contains('\0') {
                return true;
            }
            if !matcher.is_match(&line) {
                continue;
            }
            if hits.len() >= limit {
                more = true;
                return false;
            }
            let shown: String = line.chars().take(240).collect();
            hits.push(format!("{rel}:{}: {shown}", i + 1));
        }
        true
    };
    if start.is_file() {
        scan(&start, &show(&root, &start));
    } else if start.is_dir() {
        walk(&start, &root, &mut scan);
    } else {
        return Err(format!("Not found: {}", show(&root, &start)));
    }
    if hits.is_empty() {
        return Ok("No matches".to_string());
    }
    let mut out = hits.join("\n");
    if more {
        out.push_str(&format!(
            "\n\n(Results are truncated: showing first {limit}. Narrow the pattern or the path.)"
        ));
    }
    Ok(out)
}

/// The workspace these tools may touch.
fn root_of(args: &Value) -> Result<PathBuf, String> {
    let given = text_arg(args, "root")
        .map(PathBuf::from)
        .or_else(|| std::env::var("GAIA_ROOT").ok().map(PathBuf::from))
        .or_else(|| std::env::current_dir().ok());
    let Some(raw) = given else {
        return Err("No workspace root.".to_string());
    };
    let canon = raw
        .canonicalize()
        .map_err(|_| format!("Workspace does not exist: {}", raw.display()))?;
    if !canon.is_dir() {
        return Err(format!("Workspace is not a folder: {}", canon.display()));
    }
    Ok(canon)
}

/// A path kept inside `root`. Absolute paths are allowed only when they
/// already sit inside the root.
fn place(root: &Path, raw: &str) -> Result<PathBuf, String> {
    if raw.len() > 4_000 {
        return Err("path is too long.".to_string());
    }
    let asked = Path::new(raw);
    let joined = if asked.is_absolute() {
        asked.to_path_buf()
    } else {
        root.join(asked)
    };
    let normalized = normalize(&joined);
    let root_plain = plain(root);
    if !normalized.starts_with(&root_plain) && !joined.starts_with(root) {
        return Err(format!("{raw} is outside the workspace."));
    }
    if joined.exists() {
        let canon = joined
            .canonicalize()
            .map_err(|_| format!("Not found: {raw}"))?;
        if !canon.starts_with(root) {
            return Err(format!("{raw} is outside the workspace."));
        }
        return Ok(canon);
    }
    if !normalized.starts_with(&root_plain) {
        return Err(format!("{raw} is outside the workspace."));
    }
    Err(format!("Not found: {raw}"))
}

fn normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            Component::Prefix(prefix) => out.push(prefix.as_os_str()),
            Component::RootDir => out.push(part.as_os_str()),
            Component::Normal(piece) => out.push(piece),
        }
    }
    out
}

/// Drop the `\\?\` prefix Windows adds, so a relative join can be compared.
fn plain(path: &Path) -> PathBuf {
    let text = path.to_string_lossy();
    let stripped = text
        .strip_prefix("\\\\?\\")
        .or_else(|| text.strip_prefix("//?/"))
        .unwrap_or(text.as_ref());
    PathBuf::from(stripped)
}

fn show(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

fn closed_name(path: &Path) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(closed_file_name)
}

fn closed_file_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower == ".env"
        || lower.starts_with(".env.")
        || lower == ".family.seed"
        || lower == "portal-keys.json"
        || lower == "credentials.json"
        || lower == "id_ed25519"
        || lower == "id_ed25519.pub"
        || lower == "id_rsa"
        || lower == "id_rsa.pub"
        || lower.ends_with(".pem")
        || lower == "secret"
        || lower.starts_with("secret.")
        || lower.ends_with(".secret")
        || lower.contains("credential")
}

fn text_arg<'a>(args: &'a Value, name: &str) -> Option<&'a str> {
    args.get(name)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn offset_of(args: &Value) -> Result<usize, String> {
    match args.get("offset").and_then(Value::as_u64) {
        None => Ok(1),
        Some(0) => Err("offset starts at 1.".to_string()),
        Some(n) => usize::try_from(n).map_err(|_| "offset is too large.".to_string()),
    }
}

fn limit_of(args: &Value, default: usize, cap: usize) -> Result<usize, String> {
    match args.get("limit").and_then(Value::as_u64) {
        None => Ok(default),
        Some(0) => Err("limit must be a positive integer.".to_string()),
        Some(n) => {
            let n = usize::try_from(n).unwrap_or(cap);
            Ok(n.min(cap))
        }
    }
}

fn glob_regex(pattern: &str) -> Result<Regex, String> {
    if pattern.len() > 200 {
        return Err("pattern is too long.".to_string());
    }
    let mut out = String::from("(?i)^");
    let flat = pattern.replace('\\', "/");
    let mut chars = flat.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '*' => {
                if chars.peek() == Some(&'*') {
                    chars.next();
                    if chars.peek() == Some(&'/') {
                        chars.next();
                    }
                    out.push_str(".*");
                } else {
                    out.push_str("[^/]*");
                }
            }
            '?' => out.push_str("[^/]"),
            '.' | '+' | '(' | ')' | '|' | '^' | '$' | '{' | '}' | '[' | ']' | '\\' => {
                out.push('\\');
                out.push(c);
            }
            other => out.push(other),
        }
    }
    out.push('$');
    Regex::new(&out).map_err(|e| format!("pattern cannot be used: {e}"))
}

/// Walk files under `start`. `visit` returns false to stop.
/// `rel` is relative to `root`, with `/` separators.
fn walk(start: &Path, root: &Path, visit: &mut dyn FnMut(&Path, &str) -> bool) {
    let mut stack = vec![start.to_path_buf()];
    let mut seen = 0_usize;
    while let Some(dir) = stack.pop() {
        let Ok(read) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in read.flatten() {
            seen += 1;
            if seen > WALK_CAP {
                return;
            }
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_symlink() {
                continue;
            }
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if kind.is_dir() {
                if SKIP_DIRS.contains(&name.as_str()) {
                    continue;
                }
                stack.push(path);
                continue;
            }
            if closed_file_name(&name) {
                continue;
            }
            let rel = show(root, &path);
            if !visit(&path, &rel) {
                return;
            }
        }
    }
}

/// Schemas for `tools/list`.
#[must_use]
pub fn definitions() -> Value {
    json!([
        {
            "name": "read",
            "description": "Read a file or list a directory inside the workspace. \
                Each text line is prefixed by its 1-based line number as '<line>: <content>'. \
                The prefix is for reference and is not part of the file. \
                Use offset and limit to read a large file in pages. \
                Prefer one larger read over many small slices, and use grep to find a line in a large file. \
                Nothing is written, and nothing leaves this machine.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "File or directory to read, relative to the workspace. '.' is the workspace root." },
                    "offset": { "type": "integer", "description": "Line or directory entry to start at (1-based)." },
                    "limit": { "type": "integer", "description": "How many lines or entries to return. Default 300, at most 2000." },
                    "root": { "type": "string", "description": "Workspace root. Leave out to use GAIA_ROOT or the current directory." }
                },
                "required": ["path"]
            }
        },
        {
            "name": "glob",
            "description": "Search file paths with a glob (examples: \"**/*.rs\", \"src/**/*.toml\"). \
                Returns relative paths, one per line. Hidden build folders are skipped. \
                Nothing leaves this machine.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "pattern": { "type": "string", "description": "Glob to match. ** crosses directories. * stays inside one directory name." },
                    "path": { "type": "string", "description": "Directory to search. Defaults to the workspace root." },
                    "limit": { "type": "integer", "description": "Most paths to return. Default 100, at most 200." },
                    "root": { "type": "string", "description": "Workspace root. Leave out to use GAIA_ROOT or the current directory." }
                },
                "required": ["pattern"]
            }
        },
        {
            "name": "grep",
            "description": "Search file contents with a regular expression. \
                Each hit is 'path:line: text'. Hidden build folders are skipped. \
                Nothing leaves this machine.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "pattern": { "type": "string", "description": "Regular expression to find in file contents." },
                    "path": { "type": "string", "description": "File or directory to search. Defaults to the workspace root." },
                    "limit": { "type": "integer", "description": "Most hits to return. Default 80, at most 200." },
                    "root": { "type": "string", "description": "Workspace root. Leave out to use GAIA_ROOT or the current directory." }
                },
                "required": ["pattern"]
            }
        }
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Scratch(PathBuf);

    impl Scratch {
        fn new() -> Self {
            let dir = std::env::temp_dir().join(format!(
                "squirrel-mcp-files-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_nanos())
                    .unwrap_or(0)
            ));
            std::fs::create_dir_all(dir.join("src")).unwrap();
            std::fs::create_dir_all(dir.join("outside")).unwrap();
            std::fs::write(dir.join("src/lib.rs"), "fn a() {}\nfn b() {}\n").unwrap();
            std::fs::write(dir.join("README.md"), "Run the tests.\n").unwrap();
            std::fs::write(dir.join(".env"), "TOKEN=no\n").unwrap();
            std::fs::write(dir.join("outside/secret.txt"), "no\n").unwrap();
            Self(dir.canonicalize().unwrap())
        }

        fn args(&self, extra: Value) -> Value {
            let mut args = json!({ "root": self.0.display().to_string() });
            if let Value::Object(map) = extra {
                for (k, v) in map {
                    args[k] = v;
                }
            }
            args
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn read_numbers_lines_and_lists_a_directory() {
        let scratch = Scratch::new();
        let text = call("read", &scratch.args(json!({ "path": "src/lib.rs" }))).unwrap();
        assert!(text.contains("1: fn a() {}"), "{text}");
        assert!(text.contains("2: fn b() {}"), "{text}");
        let page = call(
            "read",
            &scratch.args(json!({ "path": "src/lib.rs", "offset": 2, "limit": 1 })),
        )
        .unwrap();
        assert!(page.starts_with("2: fn b() {}"), "{page}");
        assert!(!page.contains("fn a()"), "{page}");
        let listed = call("read", &scratch.args(json!({ "path": "." }))).unwrap();
        assert!(listed.contains("README.md"), "{listed}");
        assert!(listed.contains("src/"), "{listed}");
        assert!(!listed.contains(".env"), "{listed}");
    }

    #[test]
    fn glob_and_grep_stay_inside_and_skip_closed_files() {
        let scratch = Scratch::new();
        let found = call(
            "glob",
            &scratch.args(json!({ "pattern": "**/*.rs" })),
        )
        .unwrap();
        assert!(found.contains("src/lib.rs"), "{found}");
        let hits = call("grep", &scratch.args(json!({ "pattern": "fn b" }))).unwrap();
        assert!(hits.contains("src/lib.rs:2:"), "{hits}");
        let closed = call("read", &scratch.args(json!({ "path": ".env" }))).unwrap_err();
        assert!(closed.contains("stays closed"), "{closed}");
        let outside = call(
            "read",
            &scratch.args(json!({ "path": "../outside/secret.txt" })),
        )
        .unwrap_err();
        assert!(outside.contains("outside"), "{outside}");
        let missing = call("glob", &scratch.args(json!({}))).unwrap_err();
        assert!(missing.contains("pattern"), "{missing}");
    }
}
