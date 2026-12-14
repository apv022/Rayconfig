//! Lists read from the machine: installed themes, fonts, locales, zones.
//! Every list is best effort: an empty list means "could not read", and the
//! value is then checked only for its shape.

use crate::env::Env;
use crate::schema::Source;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn dirs_with(bases: &[PathBuf], test: impl Fn(&Path) -> bool) -> Vec<String> {
    let mut out = Vec::new();
    for b in bases {
        if let Ok(rd) = fs::read_dir(b) {
            for e in rd.flatten() {
                let p = e.path();
                if test(&p) {
                    if let Some(n) = p.file_name().and_then(|s| s.to_str()) {
                        out.push(n.to_string());
                    }
                }
            }
        }
    }
    out.sort();
    out.dedup();
    out
}

fn data_dirs(env: &Env) -> Vec<PathBuf> {
    let mut v = vec![env.data.clone()];
    let sys = std::env::var("XDG_DATA_DIRS").unwrap_or_else(|_| "/usr/local/share:/usr/share".into());
    for d in sys.split(':').filter(|s| !s.is_empty()) {
        v.push(PathBuf::from(d));
    }
    v
}

fn icon_bases(env: &Env) -> Vec<PathBuf> {
    let mut v = vec![env.home.join(".icons")];
    v.extend(data_dirs(env).into_iter().map(|d| d.join("icons")));
    v
}

pub fn list(src: Source, env: &Env) -> Vec<String> {
    match src {
        Source::Themes => dirs_with(&[env.root.join("themes")], |p| p.join("palette").is_file()),
        Source::Icons => dirs_with(&icon_bases(env), |p| {
            p.join("index.theme").is_file()
                && !p.join("cursors").is_dir()
                && p.file_name().is_some_and(|n| n != "default" && n != "hicolor")
        }),
        Source::Cursors => dirs_with(&icon_bases(env), |p| p.join("cursors").is_dir()),
        Source::SoundThemes => dirs_with(&data_dirs(env).into_iter().map(|d| d.join("sounds")).collect::<Vec<_>>(), |p| {
            p.join("index.theme").is_file()
        }),
        Source::Fonts => {
            let out = Command::new("fc-list").args([":", "family"]).output();
            match out {
                Ok(o) if o.status.success() => {
                    let mut v: Vec<String> = String::from_utf8_lossy(&o.stdout)
                        .lines()
                        .filter_map(|l| l.split(',').next())
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                        .collect();
                    v.sort();
                    v.dedup();
                    v
                }
                _ => Vec::new(),
            }
        }
        Source::Locales => locales(env),
        Source::Timezones => {
            let base = env.sys_path("usr/share/zoneinfo");
            let mut v = Vec::new();
            walk_zones(&base, &base, &mut v);
            v.sort();
            v
        }
        Source::PowerProfiles => {
            let out = Command::new("powerprofilesctl").arg("list").output();
            match out {
                Ok(o) if o.status.success() => String::from_utf8_lossy(&o.stdout)
                    .lines()
                    .filter_map(|l| {
                        let t = l.trim().trim_start_matches('*').trim();
                        t.strip_suffix(':').map(|s| s.to_string())
                    })
                    .collect(),
                _ => vec!["power-saver".into(), "balanced".into(), "performance".into()],
            }
        }
        Source::KbLayouts => {
            let lst = fs::read_to_string(env.sys_path("usr/share/X11/xkb/rules/base.lst")).unwrap_or_default();
            let mut v = Vec::new();
            let mut on = false;
            for l in lst.lines() {
                if l.starts_with('!') {
                    on = l.trim() == "! layout";
                    continue;
                }
                if on {
                    if let Some(w) = l.split_whitespace().next() {
                        v.push(w.to_string());
                    }
                }
            }
            v
        }
    }
}

fn walk_zones(base: &Path, dir: &Path, out: &mut Vec<String>) {
    let Ok(rd) = fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        let name = e.file_name().to_string_lossy().into_owned();
        if name.starts_with(|c: char| c.is_ascii_lowercase()) || name.contains('.') || name == "posix" || name == "right" {
            continue; // posixrules, zone.tab, tzdata.zi…
        }
        if p.is_dir() {
            walk_zones(base, &p, out);
        } else if let Ok(rel) = p.strip_prefix(base) {
            out.push(rel.to_string_lossy().into_owned());
        }
    }
}

/// Locales that can be generated: /etc/locale.gen (commented or not), then
/// glibc's SUPPORTED list. "C.UTF-8" is always there.
pub fn locales(env: &Env) -> Vec<String> {
    let mut v = vec!["C.UTF-8".to_string()];
    for f in ["etc/locale.gen", "usr/share/i18n/SUPPORTED"] {
        if let Ok(t) = fs::read_to_string(env.sys_path(f)) {
            for l in t.lines() {
                let l = l.trim_start_matches('#').trim();
                let mut it = l.split_whitespace();
                if let (Some(name), Some(cs)) = (it.next(), it.next()) {
                    if cs.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '-') && name.contains('_') {
                        v.push(name.to_string());
                    }
                }
            }
        }
    }
    v.sort();
    v.dedup();
    v
}

/// Locales generated on this machine (`locale -a`, normalised to .UTF-8).
pub fn generated_locales() -> Vec<String> {
    match Command::new("locale").arg("-a").output() {
        Ok(o) if o.status.success() => String::from_utf8_lossy(&o.stdout)
            .lines()
            .map(|l| l.replace(".utf8", ".UTF-8"))
            .collect(),
        _ => Vec::new(),
    }
}
