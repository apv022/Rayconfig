//! Preview and apply. A run is one transaction: the settings file and every
//! file it touches are backed up first, steps run in order, and any failure
//! puts everything back (or, with --keep-going, just that adapter's group).
//! The journal records each key's old and new value, so a category can be
//! undone later by applying its old values again.

use crate::diff;
use crate::env::{which, Env};
use crate::fsx;
use crate::plan::{self, Cx, Group, Step};
use crate::schema::{self, Adapter, Cat};
use crate::store::{self, Pending, Values};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[derive(Default, Clone)]
pub struct Opts {
    pub admin: bool,
    pub all: bool,
    pub keep_going: bool,
    pub quiet: bool,
    /// do not run live reload hooks
    pub no_hooks: bool,
}

pub struct Plan {
    pub old: Values,
    pub new: Values,
    pub keys: Vec<String>,
    pub groups: Vec<Group>,
    pub errors: Vec<(Adapter, String)>,
}

impl Plan {
    pub fn is_noop(&self) -> bool {
        self.groups.iter().all(|g| g.steps.is_empty()) && self.keys.is_empty()
    }
    pub fn needs_admin(&self) -> Vec<Adapter> {
        self.groups
            .iter()
            .filter(|g| g.steps.iter().any(Step::admin))
            .map(|g| g.adapter)
            .collect()
    }
}

fn order(a: Adapter) -> u8 {
    // the palette first: gen-theme then renders over it with the new fonts
    match a {
        Adapter::Theme => 0,
        Adapter::GenTheme => 2,
        _ => 1,
    }
}

pub fn make_plan(env: &Env, old: &Values, new: &Values, all: bool) -> Plan {
    let (mut set, keys) = plan::touched(old, new);
    if all {
        set.extend(plan::all_user_adapters());
    }
    let mut ads: Vec<Adapter> = set.into_iter().collect();
    ads.sort_by_key(|a| (order(*a), *a));
    let cx = Cx { env, old, new, all };
    let mut groups = Vec::new();
    let mut errors = Vec::new();
    for a in ads {
        match plan::plan_adapter(a, &cx) {
            Ok(mut g) => {
                g.steps.retain(|s| !step_is_noop(s));
                g.keys = keys
                    .iter()
                    .filter(|k| schema::lookup(k).is_some_and(|d| d.adapters().contains(&a)))
                    .cloned()
                    .collect();
                groups.push(g);
            }
            Err(e) => errors.push((a, e)),
        }
    }
    Plan {
        old: old.clone(),
        new: new.clone(),
        keys,
        groups,
        errors,
    }
}

fn step_is_noop(s: &Step) -> bool {
    match s {
        Step::File { path, content, .. } => {
            let cur = fs::read(path).ok();
            match content {
                Some(c) => cur.as_deref() == Some(c.as_slice()),
                None => cur.is_none() && fs::symlink_metadata(path).is_err(),
            }
        }
        Step::Link { path, target, .. } => {
            let cur = fs::read_link(path).ok();
            match target {
                Some(t) => cur.as_deref() == Some(t.as_path()),
                None => fs::symlink_metadata(path).is_err(),
            }
        }
        Step::Run { .. } => false,
    }
}

// ------------------------------------------------------------------ preview

pub fn render_preview(env: &Env, p: &Plan) -> String {
    let mut o = String::new();
    if !p.keys.is_empty() {
        o.push_str("Settings that change:\n");
        for k in &p.keys {
            let title = schema::lookup(k).map(|d| d.title()).unwrap_or_else(|| k.clone());
            let a = p.old.val(k).unwrap_or("(default)");
            let b = p.new.val(k).unwrap_or("(default)");
            o.push_str(&format!("  {}: {} → {}   [{}]\n", title, a, b, k));
        }
        o.push('\n');
    }
    for (a, e) in &p.errors {
        o.push_str(&format!("! {}: {}\n", a.id(), e));
    }
    for g in &p.groups {
        if g.steps.is_empty() && g.notes.is_empty() {
            continue;
        }
        let cats: Vec<&str> = plan::cats_of(&g.keys).iter().map(|c| c.title()).collect();
        o.push_str(&format!(
            "── {}{}{}\n",
            g.adapter.id(),
            if cats.is_empty() {
                String::new()
            } else {
                format!(" ({})", cats.join(", "))
            },
            if g.steps.iter().any(Step::admin) {
                "  [needs administrator]"
            } else {
                ""
            }
        ));
        for s in &g.steps {
            match s {
                Step::File { path, content, direct, .. } => {
                    let old = fs::read(path)
                        .ok()
                        .map(|b| String::from_utf8_lossy(&b).into_owned())
                        .unwrap_or_default();
                    let label = path.display().to_string();
                    match content {
                        None => {
                            o.push_str(&format!("delete {}\n", label));
                            o.push_str(&diff::unified(&old, "", &label, 3));
                        }
                        Some(c) => {
                            let new = String::from_utf8_lossy(c);
                            if *direct {
                                o.push_str(&format!("write {}: {} → {}\n", label, old.trim(), new.trim()));
                            } else {
                                o.push_str(&diff::unified(&old, &new, &label, 3));
                            }
                        }
                    }
                }
                Step::Link { path, target, .. } => {
                    let cur = fs::read_link(path)
                        .map(|t| t.display().to_string())
                        .unwrap_or_else(|_| "nothing".into());
                    match target {
                        Some(t) => o.push_str(&format!("link {} → {} (was {})\n", path.display(), t.display(), cur)),
                        None => o.push_str(&format!("remove link {} (was {})\n", path.display(), cur)),
                    }
                }
                Step::Run {
                    argv, why, soft, admin, ..
                } => {
                    let shown = if *admin && env.sysroot_is_live() {
                        format!("sudo {}", argv.join(" "))
                    } else {
                        argv.join(" ")
                    };
                    o.push_str(&format!(
                        "run {}{}   # {}\n",
                        shown,
                        if *soft { " (reload, may fail)" } else { "" },
                        why
                    ));
                }
            }
        }
        for n in &g.notes {
            o.push_str(&format!("note: {}\n", n));
        }
        if !g.hooks.is_empty() && env.sway_live() && !g.steps.is_empty() {
            let hs: Vec<String> = g.hooks.iter().map(|h| h.join(" ")).collect();
            o.push_str(&format!("then reload: {}\n", hs.join("; ")));
        }
    }
    if p.is_noop() {
        o.push_str("Nothing to change: the system already matches.\n");
    }
    o
}

// ------------------------------------------------------------------ apply

enum Done {
    File {
        path: PathBuf,
        backup: Option<PathBuf>,
        admin: bool,
        direct: bool,
        mode: Option<u32>,
    },
    Link {
        path: PathBuf,
        old: Option<PathBuf>,
        admin: bool,
    },
    Run {
        undo: Option<Vec<String>>,
        admin: bool,
    },
}

pub struct Report {
    pub applied: Vec<String>,
    pub failed: Vec<(Adapter, String)>,
    pub warnings: Vec<String>,
    pub backup: Option<PathBuf>,
    pub skipped_admin: Vec<Adapter>,
}

struct Tx {
    dir: PathBuf,
    n: usize,
    manifest: fs::File,
}

impl Tx {
    fn note(&mut self, line: &str) {
        let _ = writeln!(self.manifest, "{}", line);
    }
    fn backup_file(&mut self, p: &Path) -> io::Result<Option<PathBuf>> {
        match fs::read(p) {
            Ok(b) => {
                self.n += 1;
                let dst = self.dir.join("files").join(self.n.to_string());
                fs::create_dir_all(dst.parent().unwrap())?;
                fs::write(&dst, b)?;
                self.note(&format!("file\t{}\t{}", self.n, p.display()));
                Ok(Some(dst))
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                self.note(&format!("file\t-\t{}", p.display()));
                Ok(None)
            }
            Err(e) => Err(e),
        }
    }
}

fn sudo_needed(env: &Env, admin: bool) -> bool {
    admin && env.sysroot_is_live() && !env.is_root
}

fn run_cmd(env: &Env, argv: &[String], admin: bool, stdin: Option<&[u8]>) -> Result<(), String> {
    if argv.is_empty() {
        return Ok(());
    }
    if admin && !env.sysroot_is_live() {
        // a fixture system root: record instead of touching this machine
        let log = env.sysroot.join(".rayconfig-commands");
        let mut f = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&log)
            .map_err(|e| e.to_string())?;
        let _ = writeln!(f, "{}", argv.join(" "));
        return Ok(());
    }
    let mut cmd = if sudo_needed(env, admin) {
        let mut c = Command::new("sudo");
        c.args(argv);
        c
    } else {
        let mut c = Command::new(&argv[0]);
        c.args(&argv[1..]);
        c
    };
    cmd.stdout(Stdio::null()).stderr(Stdio::piped());
    if stdin.is_some() {
        cmd.stdin(Stdio::piped());
    }
    let mut child = cmd.spawn().map_err(|e| format!("{}: {}", argv[0], e))?;
    if let (Some(data), Some(mut si)) = (stdin, child.stdin.take()) {
        si.write_all(data).map_err(|e| e.to_string())?;
    }
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(())
    } else {
        let err = String::from_utf8_lossy(&out.stderr);
        let last = err.lines().rfind(|l| !l.trim().is_empty()).unwrap_or("").to_string();
        Err(format!(
            "{} failed{}",
            argv.join(" "),
            if last.is_empty() { String::new() } else { format!(": {}", last) }
        ))
    }
}

fn write_file(env: &Env, path: &Path, data: Option<&[u8]>, admin: bool, direct: bool, mode: u32) -> Result<(), String> {
    let e = |x: io::Error| format!("{}: {}", path.display(), x);
    if sudo_needed(env, admin) {
        let s = |x: &str| x.to_string();
        let p = path.display().to_string();
        return match data {
            None => run_cmd(env, &[s("rm"), s("-f"), p], true, None),
            Some(d) if direct => run_cmd(env, &[s("tee"), p], true, Some(d)),
            Some(d) => {
                let tmp = env.state.join(format!(".admin-{}", std::process::id()));
                fs::write(&tmp, d).map_err(e)?;
                let r = run_cmd(
                    env,
                    &[s("install"), s("-D"), s("-m"), format!("{:o}", mode), tmp.display().to_string(), p],
                    true,
                    None,
                );
                let _ = fs::remove_file(&tmp);
                r
            }
        };
    }
    match data {
        None => match fs::remove_file(path) {
            Err(x) if x.kind() != io::ErrorKind::NotFound => Err(e(x)),
            _ => Ok(()),
        },
        Some(d) if direct => fs::write(path, d).map_err(e),
        Some(d) => {
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent).map_err(e)?;
            }
            let keep = fsx::mode_of(path);
            fsx::write_atomic(path, d, Some(keep.unwrap_or(mode))).map_err(e)
        }
    }
}

fn set_link(env: &Env, path: &Path, target: Option<&Path>, admin: bool) -> Result<(), String> {
    if sudo_needed(env, admin) {
        let p = path.display().to_string();
        return match target {
            Some(t) => run_cmd(env, &["ln".into(), "-sfn".into(), t.display().to_string(), p], true, None),
            None => run_cmd(env, &["rm".into(), "-f".into(), p], true, None),
        };
    }
    let e = |x: io::Error| format!("{}: {}", path.display(), x);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(e)?;
    }
    let tmp = path.with_extension(format!("rayconfig-{}", std::process::id()));
    match target {
        Some(t) => {
            let _ = fs::remove_file(&tmp);
            std::os::unix::fs::symlink(t, &tmp).map_err(e)?;
            fs::rename(&tmp, path).map_err(e)
        }
        None => match fs::remove_file(path) {
            Err(x) if x.kind() != io::ErrorKind::NotFound => Err(e(x)),
            _ => Ok(()),
        },
    }
}

fn undo_done(env: &Env, done: Vec<Done>, warnings: &mut Vec<String>) {
    for d in done.into_iter().rev() {
        let r = match d {
            Done::File {
                path,
                backup,
                admin,
                direct,
                mode,
            } => match backup {
                Some(b) => fs::read(&b)
                    .map_err(|e| e.to_string())
                    .and_then(|data| write_file(env, &path, Some(&data), admin, direct, mode.unwrap_or(0o644))),
                None => write_file(env, &path, None, admin, direct, 0o644),
            },
            Done::Link { path, old, admin } => set_link(env, &path, old.as_deref(), admin),
            Done::Run { undo, admin } => match undo {
                Some(u) => run_cmd(env, &u, admin, None),
                None => Ok(()),
            },
        };
        if let Err(e) = r {
            warnings.push(format!("could not put back: {}", e));
        }
    }
}

fn exec_step(env: &Env, tx: &mut Tx, s: &Step, done: &mut Vec<Done>, warnings: &mut Vec<String>) -> Result<(), String> {
    match s {
        Step::File {
            path,
            content,
            admin,
            mode,
            direct,
        } => {
            let backup = tx.backup_file(path).map_err(|e| format!("backup of {}: {}", path.display(), e))?;
            let keep = fsx::mode_of(path);
            write_file(env, path, content.as_deref(), *admin, *direct, *mode)?;
            done.push(Done::File {
                path: path.clone(),
                backup,
                admin: *admin,
                direct: *direct,
                mode: keep,
            });
        }
        Step::Link { path, target, admin } => {
            let old = fs::read_link(path).ok();
            if old.is_none() && path.exists() {
                // a plain file where the link goes: keep it as a file backup
                let backup = tx.backup_file(path).map_err(|e| e.to_string())?;
                set_link(env, path, target.as_deref(), *admin)?;
                done.push(Done::File {
                    path: path.clone(),
                    backup,
                    admin: *admin,
                    direct: false,
                    mode: None,
                });
                return Ok(());
            }
            tx.note(&format!(
                "link\t{}\t{}",
                old.as_ref().map(|p| p.display().to_string()).unwrap_or("-".into()),
                path.display()
            ));
            set_link(env, path, target.as_deref(), *admin)?;
            done.push(Done::Link {
                path: path.clone(),
                old,
                admin: *admin,
            });
        }
        Step::Run {
            argv, admin, undo, soft, ..
        } => {
            if let Some(u) = undo {
                tx.note(&format!("run\t{}", u.join("\x1f")));
            }
            match run_cmd(env, argv, *admin, None) {
                Ok(()) => done.push(Done::Run {
                    undo: undo.clone(),
                    admin: *admin,
                }),
                Err(e) if *soft => warnings.push(e),
                Err(e) => return Err(e),
            }
        }
    }
    Ok(())
}

/// `sway --validate` on the installed config, when sway is here. A config
/// that was already invalid before this run is not held against it.
fn sway_validate(env: &Env) -> Option<Result<(), String>> {
    if std::env::var("RAYCONFIG_VALIDATE").as_deref() == Ok("0") || !which("sway") {
        return None;
    }
    let cfg = env.config.join("sway/config");
    if !cfg.is_file() {
        return None;
    }
    let mut c = Command::new("sway");
    c.args(["--validate", "-c"])
        .arg(&cfg)
        .env("WLR_BACKENDS", "headless")
        .env("WLR_RENDERER", "pixman");
    if std::env::var_os("XDG_RUNTIME_DIR").is_none() {
        c.env("XDG_RUNTIME_DIR", env.state.join(".run"));
        let _ = fs::create_dir_all(env.state.join(".run"));
    }
    let out = c.output().ok()?;
    if out.status.success() {
        Some(Ok(()))
    } else {
        let all = String::from_utf8_lossy(&out.stderr).into_owned() + &String::from_utf8_lossy(&out.stdout);
        let errs: Vec<&str> = all
            .lines()
            .filter(|l| l.contains("[ERROR]") || l.contains("Error"))
            .take(3)
            .collect();
        Some(Err(format!(
            "sway rejected the new settings: {}",
            if errs.is_empty() {
                all.trim().to_string()
            } else {
                errs.join(" / ")
            }
        )))
    }
}

fn now_stamp() -> (u64, String) {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    // civil-from-days (UTC)
    let days = (secs / 86400) as i64;
    let rem = secs % 86400;
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z.rem_euclid(146097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    (
        secs,
        format!("{:04}{:02}{:02}-{:02}{:02}{:02}", y, m, d, rem / 3600, rem % 3600 / 60, rem % 60),
    )
}

struct Lock(PathBuf);
impl Drop for Lock {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

fn lock(env: &Env) -> Result<Lock, String> {
    fs::create_dir_all(&env.state).map_err(|e| e.to_string())?;
    let p = env.state.join("lock");
    for _ in 0..2 {
        match fs::OpenOptions::new().write(true).create_new(true).open(&p) {
            Ok(mut f) => {
                let _ = write!(f, "{}", std::process::id());
                return Ok(Lock(p));
            }
            Err(_) => {
                let pid = fs::read_to_string(&p).unwrap_or_default();
                let alive = !pid.trim().is_empty() && Path::new(&format!("/proc/{}", pid.trim())).exists();
                if alive {
                    return Err(format!("another rayconfig (pid {}) is applying settings", pid.trim()));
                }
                let _ = fs::remove_file(&p);
            }
        }
    }
    Err("could not take the settings lock".into())
}

/// Apply `new` over the current settings. The settings file is part of the
/// transaction: written first (so scripts run during apply read the new
/// values) and put back on failure.
pub fn apply(env: &Env, plan: &Plan, o: &Opts) -> Result<Report, String> {
    let _l = lock(env)?;
    let mut rep = Report {
        applied: Vec::new(),
        failed: Vec::new(),
        warnings: Vec::new(),
        backup: None,
        skipped_admin: Vec::new(),
    };
    if !plan.errors.is_empty() && !o.keep_going {
        return Err(plan
            .errors
            .iter()
            .map(|(a, e)| format!("{}: {}", a.id(), e))
            .collect::<Vec<_>>()
            .join("\n"));
    }
    let admin_groups = plan.needs_admin();
    if !admin_groups.is_empty() && !o.admin {
        if !o.keep_going {
            return Err(format!(
                "{} need{} an administrator; run again with --admin{}",
                admin_groups.iter().map(|a| a.id()).collect::<Vec<_>>().join(", "),
                if admin_groups.len() == 1 { "s" } else { "" },
                if env.sysroot_is_live() && !env.is_root {
                    " (sudo asks for your password)"
                } else {
                    ""
                }
            ));
        }
        rep.skipped_admin = admin_groups.clone();
    }
    // keys whose groups will not run keep their old values
    let mut held: BTreeSet<String> = BTreeSet::new();
    for (a, _) in &plan.errors {
        held.extend(keys_of(plan, *a));
    }
    for a in &rep.skipped_admin {
        held.extend(keys_of(plan, *a));
    }

    // A system setting Rayconfig did not manage before has no "unset" to go
    // back to: remember what the machine had, so undo can put it back.
    let first_time: BTreeMap<String, String> = plan
        .keys
        .iter()
        .filter(|k| plan.old.val(k).is_none())
        .filter(|k| schema::lookup(k).is_some_and(|d| d.adapters().iter().any(|a| plan::sticky(*a))))
        .filter_map(|k| plan::probe(env, k).map(|v| (k.clone(), v)))
        .collect();

    let (secs, stamp) = now_stamp();
    let id = format!("{}-{}", stamp, std::process::id());
    let dir = env.state.join("backups").join(&id);
    fs::create_dir_all(&dir).map_err(|e| format!("{}: {}", dir.display(), e))?;
    let manifest = fs::File::create(dir.join("manifest")).map_err(|e| e.to_string())?;
    let mut tx = Tx {
        dir: dir.clone(),
        n: 0,
        manifest,
    };
    tx.note(&format!("# rayconfig backup {} ({})", id, secs));
    rep.backup = Some(dir.clone());

    // 0. the settings file (and the theme file the theme step owns)
    let settings_text = fsx::read_string(&env.settings_file()).unwrap_or_default();
    let target = with_held(&plan.new, &plan.old, &held);
    let mut base_done = Vec::new();
    let mut warns = Vec::new();
    let st = Step::File {
        path: env.settings_file(),
        content: Some(store::render_settings(&settings_text, &target).into_bytes()),
        admin: false,
        mode: 0o644,
        direct: false,
    };
    if !step_is_noop(&st) {
        exec_step(env, &mut tx, &st, &mut base_done, &mut warns)?;
    }

    let mut all_done: Vec<Done> = Vec::new();
    for g in &plan.groups {
        if rep.skipped_admin.contains(&g.adapter) {
            continue;
        }
        let mut done = Vec::new();
        let mut err = None;
        for s in &g.steps {
            if let Err(e) = exec_step(env, &mut tx, s, &mut done, &mut rep.warnings) {
                err = Some(e);
                break;
            }
        }
        if err.is_none() && g.adapter == Adapter::Sway && !g.steps.is_empty() {
            // validate against the old file first: only new breakage counts
            if let Some(Err(e)) = sway_validate(env) {
                let mut probe = Vec::new();
                undo_done(env, std::mem::take(&mut done), &mut probe);
                let was_ok = !matches!(sway_validate(env), Some(Err(_)));
                // redo the steps we just reverted
                for s in &g.steps {
                    if let Err(e2) = exec_step(env, &mut tx, s, &mut done, &mut rep.warnings) {
                        err = Some(e2);
                        break;
                    }
                }
                if was_ok && err.is_none() {
                    err = Some(e);
                } else if !was_ok {
                    rep.warnings
                        .push("sway's config was already invalid before this change, so it was not checked".into());
                }
            }
        }
        match err {
            None => {
                all_done.extend(done);
                rep.applied.extend(g.keys.iter().filter(|k| !held.contains(*k)).cloned());
            }
            Some(e) => {
                tx.note(&format!("# failed {}: {}", g.adapter.id(), e));
                undo_done(env, done, &mut rep.warnings);
                rep.failed.push((g.adapter, e));
                if !o.keep_going {
                    undo_done(env, all_done, &mut rep.warnings);
                    undo_done(env, base_done, &mut rep.warnings);
                    let (a, e) = rep.failed.last().unwrap();
                    return Err(format!(
                        "{}: {}\nNothing was changed: every file is back as it was (backup kept in {}).",
                        a.id(),
                        e,
                        dir.display()
                    ));
                }
                held.extend(g.keys.iter().cloned());
            }
        }
    }
    // with --keep-going, failed groups' keys go back to their old values
    if !rep.failed.is_empty() {
        let fixed = with_held(&plan.new, &plan.old, &held);
        let text = fsx::read_string(&env.settings_file()).unwrap_or_default();
        write_file(
            env,
            &env.settings_file(),
            Some(store::render_settings(&text, &fixed).as_bytes()),
            false,
            false,
            0o644,
        )?;
    }
    // keys with no adapter of their own (unknown, or theme handled above)
    for k in &plan.keys {
        if !held.contains(k) && !rep.applied.contains(k) {
            rep.applied.push(k.clone());
        }
    }
    rep.applied.sort();
    rep.applied.dedup();
    journal(env, &id, secs, plan, &first_time, &rep.applied).map_err(|e| format!("journal: {}", e))?;
    if !o.no_hooks && env.sway_live() {
        let mut seen = BTreeSet::new();
        for g in &plan.groups {
            if g.steps.is_empty() || rep.failed.iter().any(|(a, _)| *a == g.adapter) || rep.skipped_admin.contains(&g.adapter) {
                continue;
            }
            for h in &g.hooks {
                if seen.insert(h.clone()) {
                    if let Err(e) = run_cmd(env, h, false, None) {
                        rep.warnings.push(format!("reload: {}", e));
                    }
                }
            }
        }
    }
    prune_backups(env, 30);
    Ok(rep)
}

fn keys_of(plan: &Plan, a: Adapter) -> Vec<String> {
    plan.groups.iter().filter(|g| g.adapter == a).flat_map(|g| g.keys.clone()).collect()
}

fn with_held(new: &Values, old: &Values, held: &BTreeSet<String>) -> Values {
    let mut v = new.clone();
    for k in held {
        match old.get(k) {
            Some(x) => v.set(k, x),
            None => {
                v.remove(k);
            }
        }
    }
    v
}

fn prune_backups(env: &Env, keep: usize) {
    let dir = env.state.join("backups");
    let Ok(rd) = fs::read_dir(&dir) else { return };
    let mut v: Vec<PathBuf> = rd.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
    v.sort();
    if v.len() > keep {
        for p in &v[..v.len() - keep] {
            let _ = fs::remove_dir_all(p);
        }
    }
}

// ------------------------------------------------------------------ journal

fn enc(v: Option<&str>) -> String {
    match v {
        Some(x) => format!("={}", x),
        None => "-".into(),
    }
}
fn dec(s: &str) -> Option<String> {
    s.strip_prefix('=').map(str::to_string)
}

fn journal(env: &Env, id: &str, secs: u64, plan: &Plan, first_time: &BTreeMap<String, String>, keys: &[String]) -> io::Result<()> {
    if keys.is_empty() {
        return Ok(());
    }
    let mut f = fs::OpenOptions::new().create(true).append(true).open(env.state.join("journal"))?;
    for k in keys {
        let old = plan.old.get(k).filter(|v| !v.is_empty()).or(first_time.get(k).map(String::as_str));
        writeln!(f, "{}\t{}\t{}\t{}\t{}", id, secs, k, enc(old), enc(plan.new.get(k)))?;
    }
    Ok(())
}

#[derive(Debug, Clone)]
pub struct Entry {
    pub id: String,
    pub key: String,
    pub old: Option<String>,
    pub new: Option<String>,
}

pub fn read_journal(env: &Env) -> Vec<Entry> {
    let t = fsx::read_string(&env.state.join("journal")).unwrap_or_default();
    t.lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.splitn(5, '\t').collect();
            if f.len() != 5 {
                return None;
            }
            Some(Entry {
                id: f[0].into(),
                key: f[2].into(),
                old: dec(f[3]),
                new: dec(f[4]),
            })
        })
        .collect()
}

/// The values that undo the most recent change to a category (or, with
/// `cat` None, the whole most recent run).
pub type Ops = Vec<(String, Option<String>)>;

pub fn undo_values(env: &Env, cat: Option<Cat>) -> Option<(String, Ops)> {
    let j = read_journal(env);
    let matches = |e: &Entry| cat.is_none_or(|c| schema::lookup(&e.key).is_some_and(|d| d.cat() == c));
    let last = j.iter().rev().find(|e| matches(e))?.id.clone();
    let ops = j
        .iter()
        .filter(|e| e.id == last && matches(e))
        .map(|e| (e.key.clone(), e.old.clone()))
        .collect();
    Some((last, ops))
}

// ------------------------------------------------------------------ entry points

/// Current settings, and settings with pending changes (optionally only some
/// keys of them).
pub fn current_and_target(env: &Env, only: Option<&[String]>) -> (Values, Values, Pending) {
    let old = store::load(env);
    let pending = store::load_pending(env);
    let sel = match only {
        None => pending.clone(),
        Some(keys) => Pending {
            ops: pending.ops.iter().filter(|(k, _)| keys.contains(k)).cloned().collect(),
        },
    };
    let new = sel.over(&old);
    (old, new, pending)
}

/// Drop applied keys from the pending file.
pub fn clear_pending(env: &Env, keys: &[String]) -> io::Result<()> {
    let mut p = store::load_pending(env);
    for k in keys {
        p.unstage(k);
    }
    p.prune(&store::load(env));
    store::save_pending(env, &p)
}

pub fn print_report(rep: &Report, quiet: bool) {
    if !quiet {
        if rep.applied.is_empty() && rep.failed.is_empty() && rep.skipped_admin.is_empty() {
            println!("Already up to date.");
        } else if !rep.applied.is_empty() {
            println!(
                "Applied {} setting{}.",
                rep.applied.len(),
                if rep.applied.len() == 1 { "" } else { "s" }
            );
        }
        if let Some(b) = &rep.backup {
            if !rep.applied.is_empty() {
                println!("Backup: {}", b.display());
            }
        }
    }
    for a in &rep.skipped_admin {
        eprintln!("held back (needs --admin): {}", a.id());
    }
    for (a, e) in &rep.failed {
        eprintln!("failed and put back: {}: {}", a.id(), e);
    }
    for w in &rep.warnings {
        eprintln!("warning: {}", w);
    }
}
