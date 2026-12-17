//! The six hands. Reduction takes in (read, list, grep) and runs freely.
//! Oxidation gives out (write, edit, shell) and must pass the gate.

use serde_json::{json, Value};
use std::collections::VecDeque;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

const MAX_OUTPUT: usize = 20_000;
const MAX_GREP_HITS: usize = 200;
const MAX_GREP_FILE: u64 = 2 * 1024 * 1024;
const SKIP_DIRS: &[&str] = &[".git", "target", "node_modules", "__pycache__"];
/// A search of the whole root can mean hundreds of thousands of files. Past this, say so and stop.
const GREP_BUDGET: Duration = Duration::from_secs(20);
/// Where her own runs are kept (answers she gave before, right or wrong). An earlier answer is not
/// evidence, so a search from above leaves this out; she can still name it as the path.
const OWN_RECORD: &str = "data/hands";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Redox {
    Reduce,
    Oxidize,
}

pub struct Spec {
    pub name: &'static str,
    pub redox: Redox,
    pub description: &'static str,
    pub schema: Value,
}

pub fn specs() -> Vec<Spec> {
    vec![
        Spec {
            name: "read_file",
            redox: Redox::Reduce,
            description: "Read a text file. Returns numbered lines.",
            schema: json!({"type": "object", "properties": {
                "path": {"type": "string", "description": "File path, relative to the root."},
                "offset": {"type": "integer", "description": "First line (1-based). Default 1."},
                "limit": {"type": "integer", "description": "Max lines. Default 400, max 2000."}
            }, "required": ["path"]}),
        },
        Spec {
            name: "list_dir",
            redox: Redox::Reduce,
            description: "List a directory. Directories end with '/'.",
            schema: json!({"type": "object", "properties": {
                "path": {"type": "string", "description": "Directory, relative to the root. Default '.'."}
            }}),
        },
        Spec {
            name: "grep",
            redox: Redox::Reduce,
            description: "Search files recursively for a literal substring. Returns path:line: text. \
                          Your own run record (data/hands) is left out unless you give it as the path.",
            schema: json!({"type": "object", "properties": {
                "pattern": {"type": "string", "description": "Literal text to find."},
                "path": {"type": "string", "description": "File or directory to search. Default '.'."},
                "ignore_case": {"type": "boolean", "description": "Default false."}
            }, "required": ["pattern"]}),
        },
        Spec {
            name: "write_file",
            redox: Redox::Oxidize,
            description: "Create or overwrite a file with the given content.",
            schema: json!({"type": "object", "properties": {
                "path": {"type": "string"},
                "content": {"type": "string"}
            }, "required": ["path", "content"]}),
        },
        Spec {
            name: "edit_file",
            redox: Redox::Oxidize,
            description: "Replace old_string with new_string in a file. old_string must match exactly once unless replace_all is true.",
            schema: json!({"type": "object", "properties": {
                "path": {"type": "string"},
                "old_string": {"type": "string"},
                "new_string": {"type": "string"},
                "replace_all": {"type": "boolean", "description": "Default false."}
            }, "required": ["path", "old_string", "new_string"]}),
        },
        Spec {
            name: "run_shell",
            redox: Redox::Oxidize,
            description: "Run python3 -m unittest on a relative path inside an authorized workspace. \
                          Pipes, python -c, and paths outside the workspace are refused. This is not a host shell.",
            schema: json!({"type": "object", "properties": {
                "command": {"type": "string"},
                "timeout_secs": {"type": "integer", "description": "Default 60, max 600."}
            }, "required": ["command"]}),
        },
    ]
}

pub fn redox_of(name: &str) -> Option<Redox> {
    specs().into_iter().find(|s| s.name == name).map(|s| s.redox)
}

pub struct Hands {
    root: PathBuf,
    isolated: bool,
}

impl Hands {
    pub fn new(root: &Path) -> Result<Self, String> {
        let root = canonicalize_root(root)?;
        let isolated = std::env::var("GAIA_HANDS_WORKSPACE")
            .ok()
            .and_then(|raw| Path::new(&raw).canonicalize().ok())
            .is_some_and(|got| got == root);
        Ok(Self { root, isolated })
    }

    /// `isolated` is the explicit workspace authorization. A root path alone is not it.
    pub fn open(root: &Path, isolated: bool) -> Result<Self, String> {
        Ok(Self { root: canonicalize_root(root)?, isolated })
    }

    pub fn isolated(&self) -> bool {
        self.isolated
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn root_display(&self) -> String {
        let s = self.root.display().to_string();
        s.strip_prefix(r"\\?\").map(str::to_string).unwrap_or(s)
    }

    pub fn call(&self, name: &str, args: &Value) -> Result<String, String> {
        let s = |k: &str| args[k].as_str().unwrap_or("");
        match name {
            "read_file" => self.read_file(
                s("path"),
                args["offset"].as_u64().unwrap_or(1),
                args["limit"].as_u64().unwrap_or(400),
            ),
            "list_dir" => self.list_dir(args["path"].as_str().unwrap_or(".")),
            "grep" => self.grep(
                s("pattern"),
                args["path"].as_str().unwrap_or("."),
                args["ignore_case"].as_bool().unwrap_or(false),
            ),
            "write_file" => self.write_file(s("path"), s("content")),
            "edit_file" => self.edit_file(
                s("path"),
                s("old_string"),
                s("new_string"),
                args["replace_all"].as_bool().unwrap_or(false),
            ),
            "run_shell" => self.run_shell(s("command"), args["timeout_secs"].as_u64().unwrap_or(60)),
            _ => Err(format!("unknown tool: {name}")),
        }
    }

    /// Resolve a path inside the root. Paths that don't exist yet are allowed
    /// (for write_file), but every existing ancestor is canonicalized so `..`
    /// and symlinks can't escape the root.
    fn resolve(&self, p: &str) -> Result<PathBuf, String> {
        if p.is_empty() {
            return Err("path is required".into());
        }
        let raw = Path::new(p);
        let joined = if raw.is_absolute() { raw.to_path_buf() } else { self.root.join(raw) };
        let mut existing = joined.as_path();
        let mut tail = Vec::new();
        while !existing.exists() {
            let name = existing.file_name().ok_or_else(|| format!("bad path: {p}"))?;
            tail.push(name.to_owned());
            existing = existing.parent().ok_or_else(|| format!("bad path: {p}"))?;
        }
        let mut full = existing.canonicalize().map_err(|e| format!("{p}: {e}"))?;
        for part in tail.iter().rev() {
            full.push(part);
        }
        if !full.starts_with(&self.root) {
            return Err(format!("{p} is outside the root {}", self.root_display()));
        }
        Ok(full)
    }

    fn rel(&self, p: &Path) -> String {
        p.strip_prefix(&self.root).unwrap_or(p).display().to_string()
    }

    fn read_file(&self, path: &str, offset: u64, limit: u64) -> Result<String, String> {
        let full = self.resolve(path)?;
        let text = fs::read_to_string(&full).map_err(|e| format!("{path}: {e}"))?;
        let lines: Vec<&str> = text.lines().collect();
        if lines.is_empty() {
            return Ok("(empty file)".into());
        }
        let start = offset.max(1) as usize - 1;
        let limit = limit.clamp(1, 2000) as usize;
        let mut out = String::new();
        for (i, line) in lines.iter().enumerate().skip(start).take(limit) {
            out.push_str(&format!("{:>6}|{line}\n", i + 1));
        }
        let shown_to = (start + limit).min(lines.len());
        if shown_to < lines.len() {
            out.push_str(&format!("... {} more lines (total {})\n", lines.len() - shown_to, lines.len()));
        }
        Ok(clip(&out))
    }

    fn list_dir(&self, path: &str) -> Result<String, String> {
        let full = self.resolve(path)?;
        let mut names: Vec<String> = fs::read_dir(&full)
            .map_err(|e| format!("{path}: {e}"))?
            .filter_map(Result::ok)
            .map(|e| {
                let name = e.file_name().to_string_lossy().into_owned();
                if e.path().is_dir() { format!("{name}/") } else { name }
            })
            .collect();
        names.sort();
        let total = names.len();
        names.truncate(500);
        let mut out = names.join("\n");
        if total > 500 {
            out.push_str(&format!("\n... {} more entries", total - 500));
        }
        Ok(if out.is_empty() { "(empty directory)".into() } else { out })
    }

    fn grep(&self, pattern: &str, path: &str, ignore_case: bool) -> Result<String, String> {
        self.grep_within(pattern, path, ignore_case, GREP_BUDGET)
    }

    /// Shallow files are read before deep ones, so the source at the top of a tree is searched
    /// before the data under it. When the time runs out the answer says the search did not finish.
    fn grep_within(&self, pattern: &str, path: &str, ignore_case: bool, budget: Duration) -> Result<String, String> {
        if pattern.is_empty() {
            return Err("pattern is required".into());
        }
        let needle = if ignore_case { pattern.to_lowercase() } else { pattern.to_string() };
        let start = Instant::now();
        let mut hits = Vec::new();
        let mut files_read = 0usize;
        let mut ran_out = false;
        let from = self.resolve(path)?;
        let own_record = self.root.join(OWN_RECORD);
        let leave_out_own = !from.starts_with(&own_record);
        let mut queue = VecDeque::from([from]);
        while let Some(p) = queue.pop_front() {
            if hits.len() >= MAX_GREP_HITS {
                break;
            }
            if start.elapsed() >= budget {
                ran_out = true;
                break;
            }
            if p.is_dir() {
                let skip = p.file_name().map_or(false, |n| SKIP_DIRS.contains(&n.to_string_lossy().as_ref()));
                if skip || (leave_out_own && p == own_record) {
                    continue;
                }
                if let Ok(rd) = fs::read_dir(&p) {
                    let mut entries: Vec<PathBuf> = rd.filter_map(Result::ok).map(|e| e.path()).collect();
                    entries.sort();
                    queue.extend(entries);
                }
                continue;
            }
            if fs::metadata(&p).map_or(true, |m| m.len() > MAX_GREP_FILE) {
                continue;
            }
            let Ok(text) = fs::read_to_string(&p) else { continue };
            files_read += 1;
            for (i, line) in text.lines().enumerate() {
                let found = if ignore_case { line.to_lowercase().contains(&needle) } else { line.contains(&needle) };
                if found {
                    hits.push(format!("{}:{}: {}", self.rel(&p), i + 1, line.trim()));
                    if hits.len() >= MAX_GREP_HITS {
                        break;
                    }
                }
            }
        }
        let unfinished = format!(
            "THE SEARCH DID NOT FINISH: it stopped at the {} s limit after reading {files_read} files, \
             shallow ones first. The rest of {path:?} was not searched. Give a narrower path to search it.",
            budget.as_secs()
        );
        if hits.is_empty() {
            return Ok(if ran_out {
                format!("no matches for {pattern:?} so far. {unfinished}")
            } else {
                format!("no matches for {pattern:?} in {files_read} files")
            });
        }
        let mut out = hits.join("\n");
        if hits.len() >= MAX_GREP_HITS {
            out.push_str(&format!("\n... stopped at {MAX_GREP_HITS} matches"));
        } else if ran_out {
            out.push_str(&format!("\n... {unfinished}"));
        }
        Ok(clip(&out))
    }

    fn write_file(&self, path: &str, content: &str) -> Result<String, String> {
        let full = self.resolve(path)?;
        if let Some(parent) = full.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("{path}: {e}"))?;
        }
        fs::write(&full, content).map_err(|e| format!("{path}: {e}"))?;
        Ok(format!("wrote {} bytes to {}", content.len(), self.rel(&full)))
    }

    fn edit_file(&self, path: &str, old: &str, new: &str, all: bool) -> Result<String, String> {
        if old.is_empty() {
            return Err("old_string is required".into());
        }
        let full = self.resolve(path)?;
        let text = fs::read_to_string(&full).map_err(|e| format!("{path}: {e}"))?;
        let count = text.matches(old).count();
        if count == 0 {
            return Err(format!("old_string not found in {path}"));
        }
        if count > 1 && !all {
            return Err(format!("old_string matches {count} times in {path}; add context or set replace_all"));
        }
        let updated = if all { text.replace(old, new) } else { text.replacen(old, new, 1) };
        fs::write(&full, updated).map_err(|e| format!("{path}: {e}"))?;
        Ok(format!("replaced {} occurrence(s) in {}", if all { count } else { 1 }, self.rel(&full)))
    }

    /// On Linux, unittest runs inside bubblewrap with only this workspace writable.
    /// A path check cannot stop `python` from opening a host file. The sandbox can.
    fn command_for(&self, args: &[String]) -> Command {
        if cfg!(windows) || !Path::new("/usr/bin/bwrap").is_file() {
            let mut cmd = Command::new(&args[0]);
            cmd.args(&args[1..]);
            cmd.current_dir(&self.root);
            return cmd;
        }
        let root = self.root.display().to_string();
        let mut cmd = Command::new("bwrap");
        cmd.arg("--ro-bind").arg("/usr").arg("/usr");
        if Path::new("/lib").is_dir() {
            cmd.arg("--ro-bind").arg("/lib").arg("/lib");
        }
        if Path::new("/lib64").is_dir() {
            cmd.arg("--ro-bind").arg("/lib64").arg("/lib64");
        }
        cmd.arg("--symlink").arg("usr/bin").arg("/bin");
        cmd.arg("--proc").arg("/proc");
        cmd.arg("--dev").arg("/dev");
        cmd.arg("--bind").arg(&root).arg("/work");
        cmd.arg("--chdir").arg("/work");
        cmd.arg("--die-with-parent");
        cmd.arg("--");
        cmd.args(args);
        cmd
    }

    fn reject_escaping_arg(&self, arg: &str) -> Result<(), String> {
        let absolute = arg.starts_with('/') || arg.starts_with('\\') || (arg.len() >= 3 && arg.as_bytes().get(1) == Some(&b':'));
        let nested = arg.contains('/') || arg.contains('\\');
        if absolute || nested {
            self.resolve(arg)?;
        }
        Ok(())
    }

    fn run_shell(&self, command: &str, timeout_secs: u64) -> Result<String, String> {
        if !self.isolated {
            return Err("shell refused: this root is not an authorized workspace. Set GAIA_HANDS_WORKSPACE to this root. A root path is not shell isolation.".into());
        }
        let args = shell_argv(command)?;
        for arg in args.iter().skip(3) {
            self.reject_escaping_arg(arg)?;
        }
        let timeout = Duration::from_secs(timeout_secs.clamp(1, 600));
        let mut child = self
            .command_for(&args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("spawn failed: {e}"))?;
        let out_rx = drain(child.stdout.take());
        let err_rx = drain(child.stderr.take());

        let start = Instant::now();
        let status = loop {
            if let Some(s) = child.try_wait().map_err(|e| e.to_string())? {
                break Some(s);
            }
            if start.elapsed() > timeout {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
            std::thread::sleep(Duration::from_millis(50));
        };
        // A grandchild can keep the pipe open after a kill, so don't wait forever.
        let grace = Duration::from_secs(2);
        let stdout = out_rx.recv_timeout(grace).unwrap_or_default();
        let stderr = err_rx.recv_timeout(grace).unwrap_or_default();

        let head = match status {
            Some(s) => format!("exit: {}", s.code().map_or("signal".into(), |c| c.to_string())),
            None => format!("timed out after {}s (killed)", timeout.as_secs()),
        };
        let mut out = head;
        if !stdout.trim().is_empty() {
            out.push_str("\n--- stdout\n");
            out.push_str(stdout.trim_end());
        }
        if !stderr.trim().is_empty() {
            out.push_str("\n--- stderr\n");
            out.push_str(stderr.trim_end());
        }
        Ok(clip(&out))
    }
}

fn canonicalize_root(root: &Path) -> Result<PathBuf, String> {
    root.canonicalize().map_err(|e| format!("root {}: {e}", root.display()))
}

/// The only oxidation command: `python` or `python3 -m unittest`, no shell.
fn shell_argv(command: &str) -> Result<Vec<String>, String> {
    if command.trim().is_empty() {
        return Err("command is required".into());
    }
    if command.chars().any(|c| "|;&<>`$()\n{}*?\"'".contains(c)) {
        return Err("shell metacharacters are refused".into());
    }
    if command.contains("..") {
        return Err("path traversal is refused".into());
    }
    let args: Vec<String> = command.split_whitespace().map(str::to_string).collect();
    let exe = args.first().map(String::as_str).unwrap_or("");
    if exe != "python3" && exe != "python" {
        return Err("shell only runs python3 -m unittest inside the workspace".into());
    }
    if args.iter().any(|a| a == "-c" || a == "-") {
        return Err("python -c is refused".into());
    }
    if args.get(1).map(String::as_str) != Some("-m") || args.get(2).map(String::as_str) != Some("unittest") {
        return Err("shell only runs python3 -m unittest".into());
    }
    Ok(args)
}

fn drain<R: Read + Send + 'static>(pipe: Option<R>) -> mpsc::Receiver<String> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(mut p) = pipe {
            let _ = p.read_to_end(&mut buf);
        }
        let _ = tx.send(String::from_utf8_lossy(&buf).into_owned());
    });
    rx
}

/// Keep the head and tail of long output so the model sees both the start and the error at the end.
fn clip(s: &str) -> String {
    let n = s.chars().count();
    if n <= MAX_OUTPUT {
        return s.to_string();
    }
    let half = MAX_OUTPUT / 2;
    let head: String = s.chars().take(half).collect();
    let tail: String = s.chars().skip(n - half).collect();
    format!("{head}\n... [{} chars clipped] ...\n{tail}", n - MAX_OUTPUT)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A small tree of its own under the temp directory, removed when the test ends.
    struct Tree(PathBuf);

    impl Tree {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("gaia-hands-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(dir.join("deep/deeper")).unwrap();
            fs::write(dir.join("top.txt"), "nothing here\nthe needle at the top\n").unwrap();
            fs::write(dir.join("deep/deeper/low.txt"), "the needle far down\n").unwrap();
            Tree(dir)
        }
    }

    impl Drop for Tree {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn grep_reads_shallow_files_before_deep_ones() {
        let tree = Tree::new("order");
        let hands = Hands::new(&tree.0).unwrap();
        let out = hands.grep("needle", ".", false).unwrap();
        let lines: Vec<&str> = out.lines().collect();
        assert_eq!(lines.len(), 2, "{out}");
        assert!(lines[0].starts_with("top.txt:2:"), "{out}");
        assert!(lines[1].contains("low.txt:1:"), "{out}");
    }

    #[test]
    fn grep_that_runs_out_of_time_says_it_did_not_finish() {
        let tree = Tree::new("limit");
        let hands = Hands::new(&tree.0).unwrap();
        let out = hands.grep_within("needle", ".", false, Duration::ZERO).unwrap();
        assert!(out.contains("no matches for \"needle\" so far"), "{out}");
        assert!(out.contains("DID NOT FINISH"), "{out}");
    }

    #[test]
    fn grep_from_above_leaves_her_own_record_out() {
        let tree = Tree::new("own");
        fs::create_dir_all(tree.0.join("data/hands")).unwrap();
        fs::write(tree.0.join("data/hands/runs.jsonl"), "an earlier answer about the needle\n").unwrap();
        let hands = Hands::new(&tree.0).unwrap();
        let from_root = hands.grep("needle", ".", false).unwrap();
        assert_eq!(from_root.lines().count(), 2, "{from_root}");
        assert!(!from_root.contains("runs.jsonl"), "{from_root}");
        let named = hands.grep("needle", "data/hands", false).unwrap();
        assert!(named.contains("runs.jsonl:1:"), "{named}");
    }

    #[test]
    fn shell_refuses_a_host_command_inside_an_isolate() {
        let tree = Tree::new("host");
        let hands = Hands::open(&tree.0, true).unwrap();
        let err = hands.run_shell("cat /etc/hostname", 5).unwrap_err();
        assert!(err.contains("only runs"), "{err}");
    }

    #[test]
    fn shell_refuses_python_inline_code() {
        let tree = Tree::new("pyc");
        let hands = Hands::open(&tree.0, true).unwrap();
        let err = hands.run_shell("python3 -c print(1)", 5).unwrap_err();
        assert!(err.contains("refused"), "{err}");
    }

    #[test]
    fn shell_refuses_when_the_workspace_is_not_authorized() {
        let tree = Tree::new("noauth");
        let hands = Hands::open(&tree.0, false).unwrap();
        let err = hands.run_shell("python3 -m unittest test_one.py", 5).unwrap_err();
        assert!(err.contains("not an authorized"), "{err}");
    }

    #[test]
    fn shell_runs_unittest_inside_the_isolate() {
        let tree = Tree::new("unit");
        fs::write(
            tree.0.join("test_one.py"),
            "import unittest\nclass T(unittest.TestCase):\n    def test_ok(self):\n        self.assertEqual(1, 1)\n",
        )
        .unwrap();
        let hands = Hands::open(&tree.0, true).unwrap();
        let exe = if cfg!(windows) { "python" } else { "python3" };
        let out = hands.run_shell(&format!("{exe} -m unittest test_one.py"), 30).unwrap();
        assert!(out.contains("exit: 0"), "{out}");
    }

    #[test]
    fn grep_that_finishes_empty_says_how_much_it_read() {
        let tree = Tree::new("empty");
        let hands = Hands::new(&tree.0).unwrap();
        let out = hands.grep("not in any file", ".", false).unwrap();
        assert_eq!(out, "no matches for \"not in any file\" in 2 files");
    }
}
