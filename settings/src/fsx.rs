//! Small file helpers: atomic writes through symlinks, and the line editors
//! adapters use to change only their own keys in files other programs share.

use std::fs;
use std::io::{self, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

/// If `p` is a symlink, the file it points to (so a write keeps the link,
/// e.g. ~/.config/sway -> the repo). Relative links resolve from p's dir.
pub fn resolve(p: &Path) -> PathBuf {
    let mut cur = p.to_path_buf();
    for _ in 0..16 {
        match fs::read_link(&cur) {
            Ok(t) => {
                cur = if t.is_absolute() {
                    t
                } else {
                    cur.parent().unwrap_or(Path::new("/")).join(t)
                };
            }
            Err(_) => break,
        }
    }
    cur
}

/// Write via a temp file and rename, keeping the old mode unless one is given.
pub fn write_atomic(p: &Path, data: &[u8], mode: Option<u32>) -> io::Result<()> {
    let target = resolve(p);
    if let Some(dir) = target.parent() {
        fs::create_dir_all(dir)?;
    }
    let old_mode = fs::metadata(&target).ok().map(|m| m.permissions().mode() & 0o7777);
    let tmp = target.with_file_name(format!(
        ".{}.rayconfig-tmp",
        target.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
    ));
    {
        let mut f = fs::File::create(&tmp)?;
        f.write_all(data)?;
        f.sync_all().ok();
    }
    let m = mode.or(old_mode).unwrap_or(0o644);
    fs::set_permissions(&tmp, fs::Permissions::from_mode(m))?;
    match fs::rename(&tmp, &target) {
        Ok(()) => Ok(()),
        // A file bind-mounted over (containers mount /etc/hostname, /etc/hosts
        // this way) cannot be replaced, only rewritten in place.
        Err(e) if matches!(e.raw_os_error(), Some(16) | Some(18)) && target.is_file() => {
            let _ = fs::remove_file(&tmp);
            let mut f = fs::OpenOptions::new().write(true).truncate(true).open(&target)?;
            f.write_all(data)?;
            f.sync_all().ok();
            Ok(())
        }
        Err(e) => {
            let _ = fs::remove_file(&tmp);
            Err(e)
        }
    }
}

pub fn read_opt(p: &Path) -> io::Result<Option<Vec<u8>>> {
    match fs::read(resolve(p)) {
        Ok(b) => Ok(Some(b)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

pub fn read_string(p: &Path) -> Option<String> {
    read_opt(p).ok().flatten().map(|b| String::from_utf8_lossy(&b).into_owned())
}

pub fn mode_of(p: &Path) -> Option<u32> {
    fs::metadata(resolve(p)).ok().map(|m| m.permissions().mode() & 0o7777)
}

/// Set `key=value` lines inside `[section]` of an ini file, leaving every
/// other line exactly as it was. `None` removes the key. The section is
/// created at the end when missing; an empty `section` means "before any
/// section header". `sep` is "=" or " = ".
pub fn ini_edit(text: &str, section: &str, edits: &[(String, Option<String>)], sep: &str) -> String {
    let mut lines: Vec<String> = text.lines().map(|s| s.to_string()).collect();
    for (key, val) in edits {
        let (start, end) = section_range(&lines, section);
        let mut found = None;
        if let Some(s) = start {
            for (i, line) in lines.iter().enumerate().take(end).skip(s) {
                if ini_key(line).as_deref() == Some(key.as_str()) {
                    found = Some(i);
                }
            }
        }
        match (found, val) {
            (Some(i), Some(v)) => lines[i] = format!("{}{}{}", key, sep, v),
            (Some(i), None) => {
                lines.remove(i);
            }
            (None, Some(v)) => match start {
                Some(s) => {
                    // after the last non-blank line of the section
                    let mut at = end;
                    while at > s && lines[at - 1].trim().is_empty() {
                        at -= 1;
                    }
                    lines.insert(at, format!("{}{}{}", key, sep, v));
                }
                None => {
                    if !section.is_empty() {
                        if lines.last().is_some_and(|l| !l.trim().is_empty()) {
                            lines.push(String::new());
                        }
                        lines.push(format!("[{}]", section));
                    }
                    lines.push(format!("{}{}{}", key, sep, v));
                }
            },
            (None, None) => {}
        }
    }
    let mut s = lines.join("\n");
    if !s.is_empty() {
        s.push('\n');
    }
    s
}

/// The value of `key` in `[section]`, if present.
pub fn ini_get(text: &str, section: &str, key: &str) -> Option<String> {
    let lines: Vec<String> = text.lines().map(|s| s.to_string()).collect();
    let (start, end) = section_range(&lines, section);
    let s = start?;
    let mut v = None;
    for line in &lines[s..end] {
        if ini_key(line).as_deref() == Some(key) {
            v = line.split_once('=').map(|x| x.1.trim().to_string());
        }
    }
    v
}

fn ini_key(line: &str) -> Option<String> {
    let t = line.trim();
    if t.starts_with('#') || t.starts_with(';') || t.starts_with('[') {
        return None;
    }
    t.split_once('=').map(|(k, _)| k.trim().to_string())
}

/// (first line after the header, end exclusive). Empty section = preamble.
fn section_range(lines: &[String], section: &str) -> (Option<usize>, usize) {
    if section.is_empty() {
        let end = lines.iter().position(|l| l.trim().starts_with('[')).unwrap_or(lines.len());
        return (Some(0), end);
    }
    let hdr = format!("[{}]", section);
    let mut start = None;
    for (i, l) in lines.iter().enumerate() {
        if l.trim() == hdr {
            start = Some(i + 1); // last occurrence wins, like most ini readers
        }
    }
    let end = match start {
        Some(s) => lines[s..]
            .iter()
            .position(|l| l.trim().starts_with('['))
            .map(|p| s + p)
            .unwrap_or(lines.len()),
        None => lines.len(),
    };
    (start, end)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ini_edit_touches_only_its_keys() {
        let t = "# top\n[Settings]\ngtk-theme-name=Adwaita\ngtk-icon-theme-name=Old\n\n[Other]\nx=1\n";
        let out = ini_edit(
            t,
            "Settings",
            &[
                ("gtk-icon-theme-name".into(), Some("Papirus".into())),
                ("gtk-cursor-theme-size".into(), Some("32".into())),
            ],
            "=",
        );
        assert_eq!(
            out,
            "# top\n[Settings]\ngtk-theme-name=Adwaita\ngtk-icon-theme-name=Papirus\ngtk-cursor-theme-size=32\n\n[Other]\nx=1\n"
        );
        let back = ini_edit(&out, "Settings", &[("gtk-cursor-theme-size".into(), None)], "=");
        assert!(!back.contains("cursor"));
        assert_eq!(ini_get(&back, "Settings", "gtk-icon-theme-name").as_deref(), Some("Papirus"));
    }

    #[test]
    fn ini_edit_creates_section() {
        let out = ini_edit("", "Policy", &[("AutoEnable".into(), Some("true".into()))], "=");
        assert_eq!(out, "[Policy]\nAutoEnable=true\n");
        let out = ini_edit("x=1\n", "", &[("y".into(), Some("2".into()))], "=");
        assert_eq!(out, "x=1\ny=2\n");
    }
}
