use anyhow::{bail, Result};
use std::fs;
use std::path::{Path, PathBuf};

/// Hard limit from `.agents/rules/01-file-size.md`.
const MAX_LINES: usize = 500;

/// Extensions of hand-written source files subject to the line limit.
const SOURCE_EXTENSIONS: &[&str] = &["rs", "c", "h", "def", "toml"];
/// Directories that contain generated build output and are never linted.
const SKIPPED_DIRS: &[&str] = &["target", "target-userland", ".git"];

fn is_source(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    if name == "Cargo.lock" {
        return false;
    }
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return false;
    };
    SOURCE_EXTENSIONS.iter().any(|allowed| *allowed == ext)
}

fn collect(dir: &Path, out: &mut Vec<PathBuf>) -> Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if path.is_dir() {
            if SKIPPED_DIRS.contains(&name.as_ref()) {
                continue;
            }
            collect(&path, out)?;
        } else if is_source(&path) {
            out.push(path);
        }
    }
    Ok(())
}

/// Check whether a line contains an actual `syscall` instruction string in
/// assembly, which is only allowed in ntdll (user mode) and the kernel's
/// syscall entry module. Mentions in comments and identifiers do not match.
fn has_syscall_instruction(line: &str) -> bool {
    let trimmed = line.trim();
    if trimmed.starts_with("//") || trimmed.starts_with('#') {
        return false;
    }
    trimmed.contains("\"syscall\"") || trimmed.contains("\"syscall,")
        || trimmed.contains("\"syscall\\n")
}

fn is_syscall_instruction_allowed(relative: &str) -> bool {
    relative == "crates/wincompat/ntdll/src/lib.rs" || relative == "kernel/src/arch/syscall.rs"
}

/// Paths where `unwrap`/`expect` are forbidden: kernel, PE parser and the
/// Windows-compatibility userland. Boot-only invariants must return errors or
/// call the kernel failure path instead.
fn unwrap_is_forbidden(relative: &str) -> bool {
    if relative.ends_with("/build.rs") || relative == "build.rs" {
        return false;
    }
    relative.starts_with("kernel/")
        || relative.starts_with("crates/pe/")
        || relative.starts_with("crates/abi/")
        || relative.starts_with("crates/wincompat/ntdll/")
        || relative.starts_with("crates/wincompat/kernel32/")
}

fn has_unwrap_or_expect(line: &str) -> bool {
    let trimmed = line.trim_start();
    if trimmed.starts_with("//") || trimmed.starts_with("///") || trimmed.starts_with('*') {
        return false;
    }
    trimmed.contains(".unwrap()") || trimmed.contains(".expect(")
}

/// Scan hand-written sources for the 500-line limit and instruction-boundary
/// hygiene. Returns an error listing every violation.
pub fn run() -> Result<()> {
    let root = super::build::workspace_root();
    let mut files = Vec::new();
    for sub in ["kernel", "crates", "userland", "xtask"] {
        let dir = root.join(sub);
        if dir.is_dir() {
            collect(&dir, &mut files)?;
        }
    }
    files.sort();

    let mut violations: Vec<String> = Vec::new();
    for path in &files {
        let relative = path
            .strip_prefix(&root)
            .unwrap_or(path)
            .to_string_lossy()
            .replace('\\', "/");
        let content = match fs::read_to_string(path) {
            Ok(text) => text,
            Err(_) => {
                violations.push(format!("{relative}: not valid UTF-8"));
                continue;
            }
        };
        let lines = content.lines().count();
        if lines > MAX_LINES {
            violations.push(format!(
                "{relative}: {lines} lines exceeds the {MAX_LINES}-line limit"
            ));
        }
        let os_code = relative.starts_with("kernel/") || relative.starts_with("userland/");
        if os_code && has_syscall_instruction(&content) && !is_syscall_instruction_allowed(&relative) {
            for (index, line) in content.lines().enumerate() {
                if has_syscall_instruction(line) {
                    violations.push(format!(
                        "{relative}:{}: syscall instruction outside ntdll/kernel syscall entry",
                        index + 1
                    ));
                }
            }
        }
        if relative.ends_with(".rs") && content.contains('\t') {
            violations.push(format!("{relative}: contains tab indentation"));
        }
        if relative.ends_with(".rs") && unwrap_is_forbidden(&relative) {
            for (index, line) in content.lines().enumerate() {
                if has_unwrap_or_expect(line) {
                    violations.push(format!(
                        "{relative}:{}: unwrap/expect is forbidden in kernel and compatibility code",
                        index + 1
                    ));
                }
            }
        }
    }

    if !violations.is_empty() {
        for violation in &violations {
            eprintln!("lint: {violation}");
        }
        bail!("lint found {} violation(s)", violations.len());
    }
    println!("[lint] checked {} source files: OK", files.len());
    Ok(())
}
