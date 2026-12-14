//! The settings state: the same plain `key=value` file the shell menus have
//! always written (~/.local/state/rayconfig/settings). Last line wins, order
//! is kept, comments survive, unknown keys are kept untouched.
//!
//! The theme is the one exception: bin/theme owns $STATE/theme, so the key
//! `theme` is read from and applied through that file.

use crate::env::Env;
use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::Path;

/// An ordered map with set-moves-to-end semantics, like `ray`'s set_.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Values {
    items: Vec<(String, String)>,
}

impl Values {
    pub fn get(&self, k: &str) -> Option<&str> {
        self.items.iter().find(|(a, _)| a == k).map(|(_, v)| v.as_str())
    }
    /// The value, or None when unset or empty (an empty value means "unset"
    /// to the shell menus too: `get` fails on it).
    pub fn val(&self, k: &str) -> Option<&str> {
        self.get(k).filter(|v| !v.is_empty())
    }
    pub fn set(&mut self, k: &str, v: &str) {
        self.items.retain(|(a, _)| a != k);
        self.items.push((k.to_string(), v.to_string()));
    }
    pub fn remove(&mut self, k: &str) -> bool {
        let n = self.items.len();
        self.items.retain(|(a, _)| a != k);
        n != self.items.len()
    }
    pub fn iter(&self) -> impl Iterator<Item = (&str, &str)> {
        self.items.iter().map(|(a, b)| (a.as_str(), b.as_str()))
    }
    pub fn keys(&self) -> Vec<String> {
        self.items.iter().map(|(a, _)| a.clone()).collect()
    }
    pub fn with_prefix<'a>(&'a self, p: &'a str) -> impl Iterator<Item = (&'a str, &'a str)> + 'a {
        self.iter().filter(move |(k, _)| k.starts_with(p))
    }

    /// Parse `key=value` lines; comments and blank lines are skipped here
    /// (the file writer keeps them).
    pub fn parse(text: &str) -> Values {
        let mut v = Values::default();
        for line in text.lines() {
            let l = line.trim_end_matches('\r');
            if l.trim().is_empty() || l.trim_start().starts_with('#') {
                continue;
            }
            if let Some((k, val)) = l.split_once('=') {
                let k = k.trim();
                if !k.is_empty() {
                    v.set(k, val);
                }
            }
        }
        v
    }
}

pub fn read_file(p: &Path) -> io::Result<Option<String>> {
    match fs::read_to_string(p) {
        Ok(s) => Ok(Some(s)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

/// The stored settings, plus `theme` from $STATE/theme.
pub fn load(env: &Env) -> Values {
    let mut v = Values::parse(&read_file(&env.settings_file()).ok().flatten().unwrap_or_default());
    v.remove("theme"); // never stored here; see module docs
    if let Ok(Some(t)) = read_file(&env.theme_file()) {
        let t = t.trim();
        if !t.is_empty() {
            v.set("theme", t);
        }
    }
    v
}

/// Render the settings file: the old file's comments and order are kept,
/// changed keys are rewritten in place of their last line, removed keys
/// dropped, new keys appended. `theme` is never written here.
pub fn render_settings(old_text: &str, new: &Values) -> String {
    let mut out = String::new();
    let mut seen: Vec<String> = Vec::new();
    // which line index holds the last occurrence of each key
    let lines: Vec<&str> = old_text.lines().collect();
    let mut last: BTreeMap<String, usize> = BTreeMap::new();
    for (i, l) in lines.iter().enumerate() {
        if let Some((k, _)) = l.split_once('=') {
            if !l.trim_start().starts_with('#') {
                last.insert(k.trim().to_string(), i);
            }
        }
    }
    for (i, l) in lines.iter().enumerate() {
        let is_kv = !l.trim_start().starts_with('#') && l.contains('=');
        if !is_kv {
            out.push_str(l);
            out.push('\n');
            continue;
        }
        let k = l.split_once('=').map(|x| x.0.trim()).unwrap_or("").to_string();
        if last.get(&k) != Some(&i) || k == "theme" {
            continue; // superseded duplicate, or theme (lives elsewhere)
        }
        if let Some(v) = new.get(&k) {
            out.push_str(&format!("{}={}\n", k, v));
            seen.push(k);
        }
    }
    for (k, v) in new.iter() {
        if k != "theme" && !seen.iter().any(|s| s == k) {
            out.push_str(&format!("{}={}\n", k, v));
        }
    }
    out
}

/// Staged, not yet applied changes: `key=value` to set, `-key` to reset.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pending {
    pub ops: Vec<(String, Option<String>)>,
}

impl Pending {
    pub fn parse(text: &str) -> Pending {
        let mut p = Pending::default();
        for l in text.lines() {
            if l.trim().is_empty() || l.starts_with('#') {
                continue;
            }
            if let Some(k) = l.strip_prefix('-') {
                p.stage(k.trim(), None);
            } else if let Some((k, v)) = l.split_once('=') {
                p.stage(k.trim(), Some(v.to_string()));
            }
        }
        p
    }
    pub fn render(&self) -> String {
        let mut s = String::from("# staged by rayconfig; `rayconfig apply` or `rayconfig discard`\n");
        for (k, v) in &self.ops {
            match v {
                Some(v) => s.push_str(&format!("{}={}\n", k, v)),
                None => s.push_str(&format!("-{}\n", k)),
            }
        }
        s
    }
    pub fn stage(&mut self, k: &str, v: Option<String>) {
        self.ops.retain(|(a, _)| a != k);
        self.ops.push((k.to_string(), v));
    }
    pub fn unstage(&mut self, k: &str) {
        self.ops.retain(|(a, _)| a != k);
    }
    pub fn get(&self, k: &str) -> Option<&Option<String>> {
        self.ops.iter().find(|(a, _)| a == k).map(|(_, v)| v)
    }
    pub fn is_empty(&self) -> bool {
        self.ops.is_empty()
    }
    /// The values after these changes.
    pub fn over(&self, base: &Values) -> Values {
        let mut v = base.clone();
        for (k, val) in &self.ops {
            match val {
                Some(x) => v.set(k, x),
                None => {
                    v.remove(k);
                }
            }
        }
        v
    }
    /// Drop ops that would change nothing.
    pub fn prune(&mut self, base: &Values) {
        self.ops.retain(|(k, v)| match v {
            Some(x) => base.get(k) != Some(x.as_str()),
            None => base.get(k).is_some(),
        });
    }
}

pub fn load_pending(env: &Env) -> Pending {
    Pending::parse(&read_file(&env.pending_file()).ok().flatten().unwrap_or_default())
}

pub fn save_pending(env: &Env, p: &Pending) -> io::Result<()> {
    fs::create_dir_all(&env.state)?;
    if p.is_empty() {
        match fs::remove_file(env.pending_file()) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => return Ok(()),
        }
    }
    crate::fsx::write_atomic(&env.pending_file(), p.render().as_bytes(), None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn last_wins_and_order() {
        let v = Values::parse("a=1\n# c\nb=2\na=3\n");
        assert_eq!(v.get("a"), Some("3"));
        assert_eq!(v.keys(), vec!["b", "a"]);
    }

    #[test]
    fn render_keeps_comments_and_unknown_keys() {
        let old = "# mine\nzz_unknown=keep\ngaps=8\ngaps=10\nborder=2\n";
        let mut v = Values::parse(old);
        v.set("gaps", "12");
        v.remove("border");
        v.set("tap", "enabled");
        let out = render_settings(old, &v);
        assert_eq!(out, "# mine\nzz_unknown=keep\ngaps=12\ntap=enabled\n");
    }

    #[test]
    fn empty_value_is_unset_for_val() {
        let v = Values::parse("wallpaper=\n");
        assert_eq!(v.get("wallpaper"), Some(""));
        assert_eq!(v.val("wallpaper"), None);
    }

    #[test]
    fn pending_roundtrip_and_prune() {
        let mut p = Pending::parse("gaps=4\n-border\n");
        assert_eq!(Pending::parse(&p.render()), p);
        let base = Values::parse("gaps=4\n");
        p.prune(&base);
        assert!(p.is_empty());
    }
}
