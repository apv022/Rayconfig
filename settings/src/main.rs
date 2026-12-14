//! rayconfig: Rayconfig's settings app and engine.
//!
//! Every setting lives in ~/.local/state/rayconfig/settings (key=value, the
//! file the shell menus always used). Changes are staged, previewed exactly,
//! applied as one transaction with backups, and can be undone per category.

mod apply;
mod diff;
mod dynsrc;
mod env;
mod fsx;
mod parity;
mod plan;
mod schema;
mod store;
mod tui;

use apply::Opts;
use env::Env;
use schema::{Cat, Def, Kind, Scope};
use std::io::{self, BufRead, Write};
use std::process::ExitCode;

const USAGE: &str = "rayconfig — Rayconfig settings

  rayconfig                     open the settings app (terminal)
  rayconfig list [CATEGORY]     every setting with its value
  rayconfig search WORDS        find settings by name, help or KDE page
  rayconfig show KEY            one setting: help, choices, scope, KDE page
  rayconfig get KEY             the value (exit 1 when unset)
  rayconfig set KEY=VALUE…      stage changes (nothing changes yet)
  rayconfig unset KEY…          stage going back to the default
  rayconfig pending             what is staged
  rayconfig discard [KEY…]      drop staged changes
  rayconfig preview [--all]     exactly what apply would write and run
  rayconfig apply [--admin] [--keep-going] [--all] [--yes]
  rayconfig now KEY=VALUE…      set and apply at once (used by ray menus)
  rayconfig undo CATEGORY       put a category back as it was before its last change
  rayconfig undo --last | --list
  rayconfig inventory           read-only: every setting, its value and what this machine has
  rayconfig import FILE [--machine]   stage a profile (only portable settings without --machine)
  rayconfig export [--machine]  print a profile
  rayconfig check               settings are valid and the system matches them (exit 1 if not)
  rayconfig render              re-apply every user-level setting (ray _render)
  rayconfig parity [--markdown] the KDE parity matrix
  rayconfig menu                fuzzel search over all settings
  rayconfig plain               line-by-line settings (screen readers, no terminal tricks)

Categories: appearance fonts windows workspaces panel shortcuts displays keyboard
pointer accessibility sound power locking notifications apps startup behavior
region network bluetooth users";

extern "C" {
    fn signal(sig: i32, handler: usize) -> usize;
}

fn main() -> ExitCode {
    // SAFETY: restoring the default SIGPIPE action (SIG_DFL = 0) so `rayconfig list | head` exits quietly.
    unsafe { signal(13, 0) };
    let args: Vec<String> = std::env::args().skip(1).collect();
    let env = Env::from_process();
    match run(&env, &args) {
        Ok(code) => ExitCode::from(code),
        Err(e) => {
            eprintln!("rayconfig: {}", e);
            ExitCode::from(1)
        }
    }
}

fn sample_text(r: schema::Rule) -> Option<&'static str> {
    use schema::Rule as R;
    Some(match r {
        R::Line => "sample text",
        R::Font => "Monospace",
        R::Path => "/tmp/rayconfig-sample.jpg",
        R::Command => "true",
        R::DesktopId => "org.example.Sample.desktop",
        R::Hostname => "sample-box",
        R::Dns => "1.1.1.1",
        R::LocaleList => "en_US.UTF-8",
        R::Url => "http://proxy.example:3128",
        R::HostList => "localhost",
        R::Email => "someone@example.com",
        R::Clock => "%H:%M",
        R::OutputName => "eDP-1",
        R::RelDir => "Downloads",
    })
}

fn flags(args: &[String]) -> (Vec<String>, Vec<String>) {
    args.iter().cloned().partition(|a| a.starts_with("--"))
}

fn run(env: &Env, args: &[String]) -> Result<u8, String> {
    let cmd = args.first().map(String::as_str).unwrap_or("");
    let rest = if args.is_empty() { &[][..] } else { &args[1..] };
    let (fl, pos) = flags(rest);
    let has = |f: &str| fl.iter().any(|x| x == f);
    match cmd {
        "" => {
            if tui::is_tty() {
                tui::run(env)
            } else {
                plain(env)
            }
        }
        "-h" | "--help" | "help" => {
            println!("{}", USAGE);
            Ok(0)
        }
        "list" => {
            let cat = match pos.first() {
                Some(c) => Some(Cat::from_id(c).ok_or_else(|| format!("no category {}", c))?),
                None => None,
            };
            list(env, cat, has("--tsv"));
            Ok(0)
        }
        "search" => {
            let q = pos.join(" ");
            for (key, cat, title, val) in search(env, &q) {
                println!("{:<14} {:<40} {:<24} {}", cat.id(), title, val, key);
            }
            Ok(0)
        }
        "show" => {
            let k = pos.first().ok_or("show KEY")?;
            show(env, k)?;
            Ok(0)
        }
        "get" => {
            let k = pos.first().ok_or("get KEY")?;
            let v = store::load(env);
            match v.val(k) {
                Some(x) => {
                    println!("{}", x);
                    Ok(0)
                }
                None => Ok(1),
            }
        }
        "set" => {
            stage_pairs(env, &pos)?;
            println!("Staged. `rayconfig preview` shows the change, `rayconfig apply` makes it.");
            Ok(0)
        }
        "unset" => {
            let mut p = store::load_pending(env);
            for k in &pos {
                if schema::lookup(k).is_none() && store::load(env).get(k).is_none() {
                    return Err(format!("unknown setting: {}", k));
                }
                p.stage(k, None);
            }
            p.prune(&store::load(env));
            store::save_pending(env, &p).map_err(|e| e.to_string())?;
            Ok(0)
        }
        "pending" => {
            let p = store::load_pending(env);
            let cur = store::load(env);
            if p.is_empty() {
                println!("Nothing staged.");
            }
            for (k, v) in &p.ops {
                println!(
                    "{}: {} → {}",
                    k,
                    cur.val(k).unwrap_or("(default)"),
                    v.as_deref().filter(|s| !s.is_empty()).unwrap_or("(default)")
                );
            }
            Ok(0)
        }
        "discard" => {
            let mut p = store::load_pending(env);
            if pos.is_empty() {
                p.ops.clear();
            }
            for k in &pos {
                p.unstage(k);
            }
            store::save_pending(env, &p).map_err(|e| e.to_string())?;
            Ok(0)
        }
        "preview" => {
            let (old, new, _) = apply::current_and_target(env, None);
            let plan = apply::make_plan(env, &old, &new, has("--all"));
            print!("{}", apply::render_preview(env, &plan));
            Ok(0)
        }
        "apply" => {
            let o = Opts {
                admin: has("--admin"),
                all: has("--all"),
                keep_going: has("--keep-going"),
                quiet: has("--quiet"),
                no_hooks: has("--no-reload"),
            };
            let (old, new, _) = apply::current_and_target(env, None);
            let plan = apply::make_plan(env, &old, &new, o.all);
            if plan.is_noop() {
                println!("Nothing to change: the system already matches.");
                apply::clear_pending(env, &plan.keys).map_err(|e| e.to_string())?;
                return Ok(0);
            }
            if !has("--yes") && tui::is_tty() {
                print!("{}", apply::render_preview(env, &plan));
                if !confirm("Apply these changes?") {
                    println!("Nothing changed.");
                    return Ok(1);
                }
            }
            let rep = apply::apply(env, &plan, &o)?;
            apply::clear_pending(env, &rep.applied).map_err(|e| e.to_string())?;
            apply::print_report(&rep, o.quiet);
            Ok(if rep.failed.is_empty() && rep.skipped_admin.is_empty() {
                0
            } else {
                2
            })
        }
        "now" => {
            let keys = stage_pairs(env, &pos)?;
            let o = Opts {
                admin: has("--admin"),
                quiet: true,
                keep_going: has("--keep-going"),
                ..Default::default()
            };
            let (old, new, _) = apply::current_and_target(env, Some(&keys));
            let plan = apply::make_plan(env, &old, &new, false);
            let rep = apply::apply(env, &plan, &o);
            match rep {
                Ok(rep) => {
                    apply::clear_pending(env, &keys).map_err(|e| e.to_string())?;
                    apply::print_report(&rep, true);
                    Ok(if rep.failed.is_empty() && rep.skipped_admin.is_empty() {
                        0
                    } else {
                        2
                    })
                }
                Err(e) => {
                    // a failed `now` leaves nothing staged behind
                    let _ = apply::clear_pending(env, &keys);
                    Err(e)
                }
            }
        }
        "undo" => undo(env, &pos, &fl),
        "inventory" => {
            inventory(env);
            Ok(0)
        }
        "import" => {
            let f = pos.first().ok_or("import FILE")?;
            import(env, f, has("--machine"))
        }
        "export" => {
            print!("{}", export(env, has("--machine")));
            Ok(0)
        }
        "check" => check(env),
        "render" => {
            let old = store::load(env);
            let plan = apply::make_plan(env, &old, &old, true);
            if plan.is_noop() {
                return Ok(0);
            }
            let o = Opts {
                keep_going: true,
                quiet: true,
                ..Default::default()
            };
            let rep = apply::apply(env, &plan, &o)?;
            apply::print_report(&rep, true);
            Ok(if rep.failed.is_empty() { 0 } else { 2 })
        }
        "parity" => {
            if has("--markdown") {
                print!("{}", parity::markdown());
            } else {
                let n = schema::settings().len();
                println!(
                    "{} settings, {} families, {} other KDE pages explained. --markdown for the matrix.",
                    n,
                    schema::families().len(),
                    parity::OTHER.len()
                );
            }
            Ok(0)
        }
        "menu" => tui::fuzzel_menu(env),
        "plain" => plain(env),
        "_sample" => {
            // one valid, non-default value for every setting plus one key per
            // family: the kitchen-sink profile the tests feed to sway --validate
            for d in schema::settings() {
                let v = match d.kind {
                    Kind::Choice(o) => o
                        .iter()
                        .rev()
                        .map(|(v, _)| *v)
                        .find(|v| !v.is_empty() && *v != d.default)
                        .map(String::from),
                    Kind::Int { min, max } => Some(if d.default == max.to_string() { min } else { max }.to_string()),
                    Kind::Text(r) => sample_text(r).map(String::from),
                    Kind::Dyn(_) => None,
                };
                if let Some(v) = v.filter(|v| schema::validate(d.key, v, env).is_ok()) {
                    println!("{}={}", d.key, v);
                }
            }
            for kv in [
                "output_eDP-1__scale=1.5",
                "output_eDP-1__mode=1920x1080@60Hz",
                "output_HDMI-A-1__position=1920 0",
                "output_HDMI-A-1__transform=90",
                "ws_output_1=eDP-1",
                "bind_$mod+b=exec firefox",
                "bind_$mod+q=none",
                "rule_mpv=app_id=\"mpv\"|floating enable",
                "autostart_nm=nm-applet",
            ] {
                println!("{}", kv);
            }
            Ok(0)
        }
        "_sway" => {
            // print the sway file for the current settings (tests, debugging)
            print!("{}", plan::render_sway(env, &store::load(env)));
            Ok(0)
        }
        _ => Err(format!("unknown command {} (rayconfig --help)", cmd)),
    }
}

fn d_priv(p: schema::Priv) -> bool {
    p == schema::Priv::Admin
}

pub fn confirm(q: &str) -> bool {
    print!("{} [y/N] ", q);
    let _ = io::stdout().flush();
    let mut s = String::new();
    io::stdin().lock().read_line(&mut s).ok();
    matches!(s.trim(), "y" | "Y" | "yes")
}

/// Validate and stage KEY=VALUE pairs; returns the keys.
pub fn stage_pairs(env: &Env, pairs: &[String]) -> Result<Vec<String>, String> {
    if pairs.is_empty() {
        return Err("give KEY=VALUE".into());
    }
    let mut p = store::load_pending(env);
    let mut keys = Vec::new();
    for pair in pairs {
        let (k, v) = pair.split_once('=').ok_or_else(|| format!("{}: give KEY=VALUE", pair))?;
        schema::validate(k, v, env).map_err(|e| format!("{}: {}", k, e))?;
        if let Some(w) = schema::advisory(k, v, env) {
            eprintln!("note: {}: {}", k, w);
        }
        p.stage(k, if v.is_empty() { None } else { Some(v.to_string()) });
        keys.push(k.to_string());
    }
    store::save_pending(env, &p).map_err(|e| e.to_string())?;
    Ok(keys)
}

pub fn display_value(env: &Env, key: &str) -> (String, bool) {
    let cur = store::load(env);
    let p = store::load_pending(env);
    let def = match schema::lookup(key) {
        Some(Def::One(s)) => s.default,
        _ => "",
    };
    let label = |v: &str| match schema::lookup(key) {
        Some(Def::One(s)) => schema::label_of(s, v),
        _ => v.to_string(),
    };
    if let Some(v) = p.get(key) {
        let shown = match v.as_deref().filter(|s| !s.is_empty()) {
            Some(x) => label(x),
            None if def.is_empty() => "(app default)".into(),
            None => format!("{} (default)", label(def)),
        };
        return (shown, true);
    }
    let shown = match cur.val(key) {
        Some(x) => label(x),
        None if def.is_empty() => "(app default)".into(),
        None => format!("{} (default)", label(def)),
    };
    (shown, false)
}

fn list(env: &Env, cat: Option<Cat>, tsv: bool) {
    let cur = store::load(env);
    for c in Cat::ALL {
        if cat.is_some_and(|x| x != c) {
            continue;
        }
        if !tsv {
            println!("{}", c.title());
        }
        for s in schema::settings().iter().filter(|s| s.cat == c) {
            let (v, pend) = display_value(env, s.key);
            if tsv {
                println!("{}\t{}\t{}\t{}", c.id(), s.key, s.title, v);
            } else {
                println!("  {:<44} {}{}   [{}]", s.title, v, if pend { " (staged)" } else { "" }, s.key);
            }
        }
        for f in schema::families().iter().filter(|f| f.cat == c) {
            for (k, v) in cur.with_prefix(f.prefix) {
                if tsv {
                    println!("{}\t{}\t{}: {}\t{}", c.id(), k, f.title, &k[f.prefix.len()..], v);
                } else {
                    println!("  {:<44} {}   [{}]", format!("{}: {}", f.title, &k[f.prefix.len()..]), v, k);
                }
            }
        }
    }
}

pub fn search(env: &Env, q: &str) -> Vec<(String, Cat, String, String)> {
    let words: Vec<String> = q.to_lowercase().split_whitespace().map(str::to_string).collect();
    let mut out = Vec::new();
    for s in schema::settings() {
        let hay = format!("{} {} {} {} {} {}", s.key, s.title, s.help, s.kde, s.page, s.cat.title()).to_lowercase();
        if words.iter().all(|w| hay.contains(w)) {
            out.push((s.key.to_string(), s.cat, s.title.to_string(), display_value(env, s.key).0));
        }
    }
    for f in schema::families() {
        let hay = format!("{} {} {} {} {}", f.prefix, f.title, f.help, f.kde, f.cat.title()).to_lowercase();
        if words.iter().all(|w| hay.contains(w)) {
            out.push((format!("{}…", f.prefix), f.cat, f.title.to_string(), format!("({})", f.key_help)));
        }
    }
    out
}

fn show(env: &Env, k: &str) -> Result<(), String> {
    match schema::lookup(k).or_else(|| {
        schema::families()
            .iter()
            .find(|f| f.prefix == k)
            .map(|f| Def::Many(f, String::new()))
    }) {
        None => Err(format!("unknown setting: {}", k)),
        Some(Def::One(s)) => {
            let (v, pend) = display_value(env, k);
            println!("{} [{}]", s.title, s.key);
            println!("  {} › {}", s.cat.title(), s.page);
            if !s.help.is_empty() {
                println!("  {}", s.help);
            }
            println!("  value: {}{}", v, if pend { " (staged)" } else { "" });
            match s.kind {
                Kind::Choice(opts) => {
                    for (val, l) in opts {
                        println!("    {:<28} {}", if val.is_empty() { "\"\"" } else { val }, l);
                    }
                }
                Kind::Int { min, max } => println!("  a whole number, {}–{}", min, max),
                Kind::Dyn(src) => {
                    let l = dynsrc::list(src, env);
                    if !l.is_empty() && l.len() <= 40 {
                        println!("  installed: {}", l.join(", "));
                    } else if !l.is_empty() {
                        println!("  {} installed choices", l.len());
                    }
                }
                Kind::Text(_) => {}
            }
            println!(
                "  {} · {} · takes effect {} · applied by {}",
                if s.scope == Scope::Portable {
                    "portable (in profiles)"
                } else {
                    "this machine only"
                },
                if s.privilege == schema::Priv::Admin {
                    "needs administrator"
                } else {
                    "your account"
                },
                s.effect.text(),
                s.adapters.iter().map(|a| a.id()).collect::<Vec<_>>().join(", ")
            );
            if let Some(r) = tui::unavailable(env, s.requires, s.hardware) {
                println!("  unavailable here: {}", r);
            }
            println!("  KDE: {}", s.kde);
            Ok(())
        }
        Some(Def::Many(f, _)) => {
            println!("{} [{}…]", f.title, f.prefix);
            println!("  {} › {}", f.cat.title(), f.page);
            println!("  {}", f.help);
            println!("  key: {}{}", f.prefix, f.key_help);
            println!("  value: {}", f.value_help);
            println!(
                "  {} · {} · takes effect {}",
                if f.scope == Scope::Portable {
                    "portable (in profiles)"
                } else {
                    "this machine only"
                },
                if d_priv(f.privilege) {
                    "needs administrator"
                } else {
                    "your account"
                },
                f.effect.text()
            );
            if let Some(r) = tui::unavailable(env, f.requires, f.hardware) {
                println!("  unavailable here: {}", r);
            }
            println!("  KDE: {}", f.kde);
            Ok(())
        }
    }
}

fn undo(env: &Env, pos: &[String], fl: &[String]) -> Result<u8, String> {
    let has = |f: &str| fl.iter().any(|x| x == f);
    if has("--list") {
        let j = apply::read_journal(env);
        let mut ids: Vec<&str> = j.iter().map(|e| e.id.as_str()).collect();
        ids.dedup();
        for id in ids.iter().rev().take(20) {
            let ks: Vec<String> = j
                .iter()
                .filter(|e| e.id == *id)
                .map(|e| {
                    format!(
                        "{} {} → {}",
                        e.key,
                        e.old.as_deref().unwrap_or("(default)"),
                        e.new.as_deref().unwrap_or("(default)")
                    )
                })
                .collect();
            let when = match (id.get(0..4), id.get(4..6), id.get(6..8), id.get(9..11), id.get(11..13)) {
                (Some(y), Some(m), Some(d), Some(h), Some(mi)) => format!("{}-{}-{} {}:{}", y, m, d, h, mi),
                _ => id.to_string(),
            };
            println!("{}  {} change(s): {}", when, ks.len(), ks.join(", "));
        }
        return Ok(0);
    }
    let cat = if has("--last") {
        None
    } else {
        let c = pos.first().ok_or("undo CATEGORY, or undo --last")?;
        Some(Cat::from_id(c).ok_or_else(|| format!("no category {}", c))?)
    };
    let (id, ops) = apply::undo_values(env, cat).ok_or("nothing to undo")?;
    let old = store::load(env);
    let mut new = old.clone();
    for (k, v) in &ops {
        match v {
            Some(x) => new.set(k, x),
            None => {
                new.remove(k);
            }
        }
    }
    let plan = apply::make_plan(env, &old, &new, false);
    if !has("--yes") && tui::is_tty() {
        print!("{}", apply::render_preview(env, &plan));
        if !confirm(&format!("Undo the change from {}?", id)) {
            return Ok(1);
        }
    }
    let o = Opts {
        admin: has("--admin"),
        ..Default::default()
    };
    let rep = apply::apply(env, &plan, &o)?;
    apply::print_report(&rep, false);
    Ok(0)
}

fn inventory(env: &Env) {
    let cur = store::load(env);
    println!("# rayconfig inventory (read only): category, key, Rayconfig value, what this machine has, availability");
    for s in schema::settings() {
        let v = cur.val(s.key).unwrap_or("-");
        let sys = plan::probe(env, s.key).unwrap_or_else(|| "-".into());
        let av = tui::unavailable(env, s.requires, s.hardware).unwrap_or_else(|| "ok".into());
        println!("{}\t{}\t{}\t{}\t{}", s.cat.id(), s.key, v, sys, av);
    }
    for f in schema::families() {
        for (k, v) in cur.with_prefix(f.prefix) {
            println!("{}\t{}\t{}\t-\tok", f.cat.id(), k, v);
        }
    }
    for (k, v) in cur.iter() {
        if schema::lookup(k).is_none() {
            println!("unknown\t{}\t{}\t-\tkept as is", k, v);
        }
    }
}

fn import(env: &Env, file: &str, machine: bool) -> Result<u8, String> {
    let text = std::fs::read_to_string(file).map_err(|e| format!("{}: {}", file, e))?;
    let v = store::Values::parse(&text);
    let mut p = store::load_pending(env);
    let (mut n, mut skipped) = (0, 0);
    for (k, val) in v.iter() {
        match schema::lookup(k) {
            None => {
                eprintln!("skipped {}: not a Rayconfig setting", k);
                skipped += 1;
            }
            Some(d) => {
                if d.scope() == Scope::Machine && !machine {
                    let _ = d.privilege();
                    eprintln!("skipped {}: belongs to the machine (import --machine to take it)", k);
                    skipped += 1;
                    continue;
                }
                if let Err(e) = schema::validate(k, val, env) {
                    eprintln!("skipped {}: {}", k, e);
                    skipped += 1;
                    continue;
                }
                if let Some(w) = schema::advisory(k, val, env) {
                    eprintln!("note: {}: {}", k, w);
                }
                p.stage(k, if val.is_empty() { None } else { Some(val.to_string()) });
                n += 1;
            }
        }
    }
    p.prune(&store::load(env));
    let changes = p.ops.len();
    store::save_pending(env, &p).map_err(|e| e.to_string())?;
    println!(
        "Read {} settings ({} skipped); {} change something here. `rayconfig preview`, then `rayconfig apply`.",
        n, skipped, changes
    );
    Ok(0)
}

fn export(env: &Env, machine: bool) -> String {
    let cur = store::load(env);
    let mut s = String::from("# Rayconfig profile — `rayconfig import FILE` on another machine\n");
    for (k, v) in cur.iter() {
        let Some(d) = schema::lookup(k) else { continue };
        if d.scope() == Scope::Machine && !machine {
            continue;
        }
        s.push_str(&format!("{}={}\n", k, v));
    }
    s
}

fn check(env: &Env) -> Result<u8, String> {
    let cur = store::load(env);
    let mut bad = 0;
    for (k, v) in cur.iter() {
        if schema::lookup(k).is_none() {
            println!("unknown key (kept): {}", k);
            continue;
        }
        if let Err(e) = schema::validate(k, v, env) {
            println!("invalid {}={}: {}", k, v, e);
            bad += 1;
        }
    }
    let plan = apply::make_plan(env, &cur, &cur, true);
    let drift: Vec<String> = plan
        .groups
        .iter()
        .flat_map(|g| g.steps.iter())
        .filter_map(|s| match s {
            plan::Step::File { path, .. } | plan::Step::Link { path, .. } => Some(path.display().to_string()),
            _ => None,
        })
        .collect();
    for d in &drift {
        println!("out of date: {} (rayconfig render)", d);
    }
    if bad == 0 && drift.is_empty() {
        println!("settings ok");
        Ok(0)
    } else {
        Ok(1)
    }
}

/// Line mode: one prompt per line, no screen drawing. For screen readers,
/// serial consoles and pipes.
fn plain(env: &Env) -> Result<u8, String> {
    let stdin = io::stdin();
    let mut out = io::stdout();
    let help = "Commands: categories · list CATEGORY · search WORDS · show KEY · set KEY=VALUE · unset KEY · pending · preview · apply · undo CATEGORY · quit";
    writeln!(out, "Rayconfig settings. {}", help).ok();
    loop {
        write!(out, "settings> ").ok();
        out.flush().ok();
        let mut line = String::new();
        if stdin.lock().read_line(&mut line).unwrap_or(0) == 0 {
            return Ok(0);
        }
        let words: Vec<String> = line.split_whitespace().map(str::to_string).collect();
        let Some(first) = words.first() else { continue };
        let r = match first.as_str() {
            "quit" | "q" | "exit" => return Ok(0),
            "help" | "?" => {
                writeln!(out, "{}", help).ok();
                Ok(0)
            }
            "categories" => {
                for c in Cat::ALL {
                    writeln!(out, "{}: {}", c.id(), c.title()).ok();
                }
                Ok(0)
            }
            "set" | "now" | "unset" | "list" | "search" | "show" | "pending" | "preview" | "undo" | "discard" | "inventory" => {
                let mut a = words.clone();
                if a[0] == "apply" || a[0] == "undo" {
                    a.push("--yes".into());
                }
                run(env, &a)
            }
            "apply" => {
                let (old, new, _) = apply::current_and_target(env, None);
                let plan = apply::make_plan(env, &old, &new, false);
                print!("{}", apply::render_preview(env, &plan));
                if !plan.is_noop() && confirm("Apply these changes?") {
                    let mut a = words.clone();
                    a.push("--yes".into());
                    run(env, &a)
                } else {
                    Ok(0)
                }
            }
            _ => Err(format!("unknown command {}. {}", first, help)),
        };
        if let Err(e) = r {
            writeln!(out, "{}", e).ok();
        }
    }
}

#[cfg(test)]
mod golden {
    use crate::env::Env;
    use crate::plan::render_sway;
    use crate::store::Values;
    use std::path::PathBuf;

    #[test]
    fn sway_render_matches_the_shell_renderer() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
        let mut env = Env::from_process();
        env.state = PathBuf::from("/nonexistent/state");
        for name in ["empty", "partial", "full", "legacy-all"] {
            let settings = std::fs::read_to_string(dir.join(format!("{}.settings", name))).unwrap();
            let want = std::fs::read_to_string(dir.join(format!("{}.conf", name))).unwrap();
            let got = render_sway(&env, &Values::parse(&settings)).replace(&env.settings_file().display().to_string(), "SETTINGS");
            assert_eq!(got, want, "golden {}", name);
        }
    }
}
