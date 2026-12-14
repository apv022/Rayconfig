//! Adapters turn settings into exact steps: whole files, symlinks and
//! commands. Planning reads the disk but never writes it, so a preview shows
//! byte for byte what apply will do.

use crate::env::{which, Env};
use crate::fsx;
use crate::schema::{self, Adapter, Cat, Def};
use crate::store::Values;
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Clone, Debug)]
pub enum Step {
    /// Whole-file content. None deletes the file. `direct` writes in place
    /// (sysfs), not by rename.
    File {
        path: PathBuf,
        content: Option<Vec<u8>>,
        admin: bool,
        mode: u32,
        direct: bool,
    },
    /// A symlink. None removes it.
    Link {
        path: PathBuf,
        target: Option<PathBuf>,
        admin: bool,
    },
    /// A command that changes state. `undo` puts it back. A soft step is a
    /// reload: if it fails, apply warns and goes on.
    Run {
        argv: Vec<String>,
        admin: bool,
        undo: Option<Vec<String>>,
        soft: bool,
        why: String,
    },
}

impl Step {
    pub fn admin(&self) -> bool {
        match self {
            Step::File { admin, .. } | Step::Link { admin, .. } | Step::Run { admin, .. } => *admin,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Group {
    pub adapter: Adapter,
    pub steps: Vec<Step>,
    /// live reloads, run after a successful apply when a session is there
    pub hooks: Vec<Vec<String>>,
    pub notes: Vec<String>,
    /// keys whose change brought this adapter in
    pub keys: Vec<String>,
}

impl Group {
    /// Something to do: files or commands, or, for settings that live only in
    /// the state file (read by `ray`), the reload that makes them take effect.
    pub fn has_work(&self) -> bool {
        !self.steps.is_empty() || (self.adapter == Adapter::State && !self.hooks.is_empty())
    }
    fn new(a: Adapter) -> Group {
        Group {
            adapter: a,
            steps: Vec::new(),
            hooks: Vec::new(),
            notes: Vec::new(),
            keys: Vec::new(),
        }
    }
    fn file(&mut self, path: PathBuf, content: Option<String>, admin: bool) {
        self.steps.push(Step::File {
            path,
            content: content.map(String::into_bytes),
            admin,
            mode: 0o644,
            direct: false,
        });
    }
    fn run(&mut self, argv: &[&str], undo: Option<Vec<String>>, admin: bool, why: &str) {
        self.steps.push(Step::Run {
            argv: argv.iter().map(|s| s.to_string()).collect(),
            admin,
            undo,
            soft: false,
            why: why.into(),
        });
    }
    fn soft(&mut self, argv: &[&str], admin: bool, why: &str) {
        self.steps.push(Step::Run {
            argv: argv.iter().map(|s| s.to_string()).collect(),
            admin,
            undo: None,
            soft: true,
            why: why.into(),
        });
    }
    fn hook(&mut self, argv: &[&str]) {
        self.hooks.push(argv.iter().map(|s| s.to_string()).collect());
    }
}

pub struct Cx<'a> {
    pub env: &'a Env,
    pub old: &'a Values,
    pub new: &'a Values,
    /// re-render everything, not only what changed
    pub all: bool,
}

impl Cx<'_> {
    fn v(&self, k: &str) -> Option<&str> {
        self.new.val(k)
    }
    fn changed(&self, k: &str) -> bool {
        self.old.val(k) != self.new.val(k)
    }
    /// set before, unset now: the key's line in a shared file is removed
    fn dropped(&self, k: &str) -> bool {
        self.old.val(k).is_some() && self.new.val(k).is_none()
    }
    fn any_changed(&self, keys: &[&str]) -> bool {
        keys.iter().any(|k| self.changed(k))
    }
}

/// Adapters touched by the difference between two sets of values.
pub fn touched(old: &Values, new: &Values) -> (BTreeSet<Adapter>, Vec<String>) {
    let mut keys: BTreeSet<String> = BTreeSet::new();
    for (k, _) in old.iter().chain(new.iter()) {
        if old.val(k) != new.val(k) {
            keys.insert(k.to_string());
        }
    }
    let mut set = BTreeSet::new();
    for k in &keys {
        if let Some(d) = schema::lookup(k) {
            set.extend(d.adapters().iter().copied());
        }
    }
    (set, keys.into_iter().collect())
}

pub fn all_user_adapters() -> Vec<Adapter> {
    use Adapter::*;
    vec![Sway, Gtk, Fontconfig, Cursor, Env, Locale, Mime, UserDirs, GenTheme, Pipewire]
}

pub fn plan_adapter(a: Adapter, cx: &Cx) -> Result<Group, String> {
    let mut g = Group::new(a);
    match a {
        Adapter::Sway => sway(cx, &mut g),
        Adapter::Gtk => gtk(cx, &mut g),
        Adapter::Fontconfig => fontconfig(cx, &mut g),
        Adapter::Cursor => cursor(cx, &mut g),
        Adapter::Env => environment(cx, &mut g),
        Adapter::Locale => locale(cx, &mut g),
        Adapter::Mime => mime(cx, &mut g),
        Adapter::UserDirs => user_dirs(cx, &mut g),
        Adapter::GenTheme => gen_theme(cx, &mut g)?,
        Adapter::Theme => theme(cx, &mut g),
        Adapter::State => state_hooks(cx, &mut g),
        Adapter::Logind => logind(cx, &mut g),
        Adapter::Battery => battery(cx, &mut g),
        Adapter::System => system(cx, &mut g),
        Adapter::Ntp => ntp(cx, &mut g),
        Adapter::NetMgr => netmgr(cx, &mut g),
        Adapter::Bluez => bluez(cx, &mut g),
        Adapter::BtService => bt_service(cx, &mut g),
        Adapter::Pipewire => pipewire(cx, &mut g),
        Adapter::Services => services(cx, &mut g),
        Adapter::Git => git(cx, &mut g),
        Adapter::PowerProfile => power_profile(cx, &mut g),
    }
    Ok(g)
}

// ------------------------------------------------------------------ sway

pub const SWAY_HEADER: &str = "# generated by `ray settings` from ";

/// The sway settings file. Keys the shell menus wrote render byte for byte as
/// the shell renderer did (tests/golden); newer keys follow them.
pub fn render_sway(env: &Env, v: &Values) -> String {
    let mut o = String::new();
    let g = |k: &str| v.val(k).map(str::to_string);
    let line = |o: &mut String, s: String| {
        o.push_str(&s);
        o.push('\n');
    };
    line(
        &mut o,
        format!("{}{} — edit there or use Super+I", SWAY_HEADER, env.settings_file().display()),
    );
    line(&mut o, "input \"type:keyboard\" {".into());
    let layout = g("kb_layout");
    if let Some(l) = &layout {
        line(&mut o, format!("\txkb_layout {}", l));
    }
    if let Some(x) = g("kb_variant") {
        line(&mut o, format!("\txkb_variant {}", x));
    }
    let mut opts: Vec<String> = [
        g("kb_switch").or(Some("grp:alt_shift_toggle".into())),
        g("kb_caps"),
        g("kb_compose"),
    ]
    .into_iter()
    .flatten()
    .collect();
    let mut joined = opts.join(",");
    if !layout.as_deref().unwrap_or("").contains(',') {
        joined = strip_grp(&joined);
    }
    opts.clear();
    if !joined.is_empty() {
        line(&mut o, format!("\txkb_options {}", joined));
    }
    for (k, w) in [
        ("repeat_rate", "repeat_rate"),
        ("repeat_delay", "repeat_delay"),
        ("numlock", "xkb_numlock"),
    ] {
        if let Some(x) = g(k) {
            line(&mut o, format!("\t{} {}", w, x));
        }
    }
    line(&mut o, "}".into());
    line(&mut o, "input \"type:pointer\" {".into());
    for (k, w) in [
        ("mouse_speed", "pointer_accel"),
        ("mouse_accel", "accel_profile"),
        ("mouse_natural", "natural_scroll"),
        ("mouse_left_handed", "left_handed"),
        ("mouse_middle_emulation", "middle_emulation"),
        ("mouse_scroll_factor", "scroll_factor"),
    ] {
        if let Some(x) = g(k) {
            line(&mut o, format!("\t{} {}", w, x));
        }
    }
    line(&mut o, "}".into());
    line(&mut o, "input \"type:touchpad\" {".into());
    for (k, w) in [
        ("natural_scroll", "natural_scroll"),
        ("tap", "tap"),
        ("dwt", "dwt"),
        ("scroll_factor", "scroll_factor"),
        ("click_method", "click_method"),
        ("touchpad_speed", "pointer_accel"),
        ("touchpad", "events"),
        ("tap_button_map", "tap_button_map"),
        ("drag", "drag"),
        ("drag_lock", "drag_lock"),
        ("scroll_method", "scroll_method"),
        ("touchpad_left_handed", "left_handed"),
        ("touchpad_middle_emulation", "middle_emulation"),
    ] {
        if let Some(x) = g(k) {
            line(&mut o, format!("\t{} {}", w, x));
        }
    }
    line(&mut o, "}".into());
    if g("touchscreen").is_some() || g("touchscreen_output").is_some() {
        line(&mut o, "input \"type:touch\" {".into());
        if let Some(x) = g("touchscreen") {
            line(&mut o, format!("\tevents {}", x));
        }
        if let Some(x) = g("touchscreen_output") {
            line(&mut o, format!("\tmap_to_output {}", x));
        }
        line(&mut o, "}".into());
    }
    if let Some(x) = g("gaps") {
        let n: i64 = x.parse().unwrap_or(0);
        line(&mut o, format!("gaps inner {}", x));
        line(&mut o, format!("gaps outer {}", n / 2));
    }
    match g("border").as_deref() {
        None => {}
        Some("title") => line(&mut o, "default_border normal 2".into()),
        Some(b) => {
            line(&mut o, format!("default_border pixel {}", b));
            line(&mut o, format!("default_floating_border pixel {}", b));
        }
    }
    if let Some(x) = g("focus_follows_mouse") {
        line(&mut o, format!("focus_follows_mouse {}", x));
    }
    if let Some(x) = g("workspace_layout") {
        line(&mut o, format!("workspace_layout {}", x));
    }
    if let Some(x) = g("bar_position") {
        line(&mut o, format!("bar main position {}", x));
    }
    if g("bar_background").as_deref() == Some("clear") {
        line(&mut o, "bar main colors background #00000000".into());
    }
    for (k, val) in v.with_prefix("output_") {
        if val.is_empty() {
            continue;
        }
        let rest = &k["output_".len()..];
        let (name, prop) = rest.split_once("__").unwrap_or((rest, ""));
        if prop == "state" {
            line(&mut o, format!("output {} {}", name, val));
        } else if prop == "position" {
            line(&mut o, format!("output {} position {}", name, val.replace(',', " ")));
        } else {
            line(&mut o, format!("output {} {} {}", name, prop, val));
        }
    }
    let mode = g("wallpaper_mode");
    if let Some(w) = g("wallpaper") {
        line(&mut o, format!("output * bg \"{}\" {}", w, mode.as_deref().unwrap_or("fill")));
    } else if let Some(m) = mode.filter(|m| m != "fill") {
        line(&mut o, format!("output * bg \"{}\" {}", env.state.join("wallpaper").display(), m));
    }
    // ---- everything below is newer than the shell renderer
    for (k, w) in [
        ("title_align", "title_align"),
        ("hide_edge_borders", "hide_edge_borders"),
        ("smart_gaps", "smart_gaps"),
        ("mouse_warping", "mouse_warping"),
        ("focus_on_activation", "focus_on_window_activation"),
        ("focus_wrapping", "focus_wrapping"),
        ("popup_during_fullscreen", "popup_during_fullscreen"),
        ("floating_modifier", "floating_modifier"),
        ("tiling_drag", "tiling_drag"),
        ("xwayland", "xwayland"),
        ("workspace_auto_back_and_forth", "workspace_auto_back_and_forth"),
        ("bar_mode", "bar main mode"),
    ] {
        if let Some(x) = g(k) {
            line(&mut o, format!("{} {}", w, x));
        }
    }
    match g("bar_tray").as_deref() {
        Some("off") => line(&mut o, "bar main tray_output none".into()),
        Some("on") => line(&mut o, "bar main tray_output *".into()),
        _ => {}
    }
    if let Some(h) = g("bar_height").filter(|h| h != "0") {
        line(&mut o, format!("bar main height {}", h));
    }
    if g("cursor_theme").is_some() || g("cursor_size").is_some() {
        line(
            &mut o,
            format!(
                "seat * xcursor_theme {} {}",
                g("cursor_theme").unwrap_or("default".into()),
                g("cursor_size").unwrap_or("24".into())
            ),
        );
    }
    match g("hide_cursor").as_deref() {
        None => {}
        Some("when-typing") => line(&mut o, "seat * hide_cursor when-typing enable".into()),
        Some(ms) => line(&mut o, format!("seat * hide_cursor {}", ms)),
    }
    if g("tablet_output").is_some() || g("tablet_mode").is_some() {
        line(&mut o, "input \"type:tablet_tool\" {".into());
        if let Some(x) = g("tablet_output") {
            line(&mut o, format!("\tmap_to_output {}", x));
        }
        if let Some(x) = g("tablet_mode") {
            line(&mut o, format!("\ttool_mode * {}", x));
        }
        line(&mut o, "}".into());
    }
    if g("gestures").as_deref() == Some("on") {
        line(&mut o, "bindgesture swipe:3:right workspace prev".into());
        line(&mut o, "bindgesture swipe:3:left workspace next".into());
    }
    for (k, val) in v.with_prefix("ws_output_") {
        if !val.is_empty() {
            line(&mut o, format!("workspace {} output {}", &k["ws_output_".len()..], val));
        }
    }
    if let Some(id) = g("default_terminal") {
        match desktop_exec(env, &id) {
            Some(cmd) => line(&mut o, format!("bindsym --no-warn $mod+Return exec {}", cmd)),
            None => line(
                &mut o,
                format!("# default_terminal: {} is not installed; Super+Enter keeps foot", id),
            ),
        }
    }
    for (k, val) in v.with_prefix("bind_") {
        if val.is_empty() {
            continue;
        }
        let keys = &k["bind_".len()..];
        if val == "none" {
            line(&mut o, format!("unbindsym {}", keys));
        } else {
            line(&mut o, format!("bindsym --no-warn {} {}", keys, val));
        }
    }
    for (_, val) in v.with_prefix("rule_") {
        if let Some((crit, cmds)) = val.split_once('|') {
            line(&mut o, format!("for_window [{}] {}", crit.trim(), cmds.trim()));
        }
    }
    for (_, val) in v.with_prefix("autostart_") {
        if !val.is_empty() {
            line(&mut o, format!("exec {}", val));
        }
    }
    if g("screen_reader").as_deref() == Some("on") {
        line(&mut o, "exec orca".into());
    }
    o
}

/// `sed 's/grp:[a-z_]*//; s/,,*/,/g; s/^,//; s/,$//'`
fn strip_grp(s: &str) -> String {
    let mut out = s.to_string();
    if let Some(i) = out.find("grp:") {
        let end = out[i + 4..]
            .find(|c: char| !(c.is_ascii_lowercase() || c == '_'))
            .map(|e| i + 4 + e)
            .unwrap_or(out.len());
        out.replace_range(i..end, "");
    }
    while out.contains(",,") {
        out = out.replace(",,", ",");
    }
    let out = out.strip_prefix(',').unwrap_or(&out).to_string();
    out.strip_suffix(',').unwrap_or(&out).to_string()
}

fn data_dirs(env: &Env) -> Vec<PathBuf> {
    let mut v = vec![env.data.clone()];
    let sys = std::env::var("XDG_DATA_DIRS").unwrap_or_else(|_| "/usr/local/share:/usr/share".into());
    v.extend(sys.split(':').filter(|s| !s.is_empty()).map(PathBuf::from));
    v
}

/// The Exec line of an installed .desktop file, without field codes.
pub fn desktop_exec(env: &Env, id: &str) -> Option<String> {
    for d in data_dirs(env) {
        let Ok(t) = fs::read_to_string(d.join("applications").join(id)) else {
            continue;
        };
        let mut in_entry = false;
        for l in t.lines() {
            let l = l.trim();
            if l.starts_with('[') {
                in_entry = l == "[Desktop Entry]";
            } else if in_entry {
                if let Some(x) = l.strip_prefix("Exec=") {
                    let cmd: Vec<&str> = x.split_whitespace().filter(|w| !(w.len() == 2 && w.starts_with('%'))).collect();
                    return Some(cmd.join(" "));
                }
            }
        }
    }
    None
}

pub fn desktop_installed(env: &Env, id: &str) -> bool {
    data_dirs(env).iter().any(|d| d.join("applications").join(id).is_file())
}

fn sway(cx: &Cx, g: &mut Group) {
    let text = render_sway(cx.env, cx.new);
    g.file(cx.env.sway_generated(), Some(text), false);
    g.hook(&["swaymsg", "reload"]);
    if cx.changed("default_terminal") || cx.all {
        if let Some(id) = cx.v("default_terminal") {
            if !desktop_installed(cx.env, id) {
                g.notes.push(format!("{} is not installed, so Super+Enter keeps foot", id));
            }
        }
    }
}

// ------------------------------------------------------------------ gtk

fn gtk_pairs(cx: &Cx, gtk4: bool) -> Vec<(&'static str, String, Option<String>)> {
    // (gtk key, setting key, value)
    let v = |k: &str| cx.v(k).map(str::to_string);
    let mut out = vec![
        ("gtk-icon-theme-name", "icons".to_string(), v("icons")),
        ("gtk-cursor-theme-name", "cursor_theme".into(), v("cursor_theme")),
        ("gtk-cursor-theme-size", "cursor_size".into(), v("cursor_size")),
        ("gtk-decoration-layout", "gtk_buttons".into(), v("gtk_buttons")),
        (
            "gtk-enable-animations",
            "reduce_motion".into(),
            v("reduce_motion").map(|x| if x == "on" { "false" } else { "true" }.into()),
        ),
        (
            "gtk-xft-dpi",
            "text_scale".into(),
            v("text_scale")
                .and_then(|x| x.parse::<f64>().ok())
                .map(|s| ((96.0 * 1024.0 * s).round() as i64).to_string()),
        ),
        ("gtk-double-click-time", "double_click_ms".into(), v("double_click_ms")),
        (
            "gtk-primary-button-warps-slider",
            "scrollbar_click".into(),
            v("scrollbar_click").map(|x| if x == "jump" { "true" } else { "false" }.into()),
        ),
        (
            "gtk-cursor-blink",
            "cursor_blink".into(),
            v("cursor_blink").map(|x| (x == "on").to_string()),
        ),
        (
            "gtk-recent-files-enabled",
            "recent_files".into(),
            v("recent_files").map(|x| (x == "on").to_string()),
        ),
        (
            "gtk-enable-event-sounds",
            "event_sounds".into(),
            v("event_sounds").map(|x| (x == "on").to_string()),
        ),
        ("gtk-sound-theme-name", "sound_theme".into(), v("sound_theme")),
    ];
    if !gtk4 {
        out.push(("gtk-recent-files-max-age", "recent_days".into(), v("recent_days")));
    }
    let font = match (cx.v("ui_font"), cx.v("ui_font_size")) {
        (None, None) => None,
        (f, s) => Some(format!("{} {}", f.unwrap_or("Sans"), s.unwrap_or("10"))),
    };
    out.push(("gtk-font-name", "ui_font".into(), font));
    out
}

fn gtk(cx: &Cx, g: &mut Group) {
    for (dir, gtk4) in [("gtk-3.0", false), ("gtk-4.0", true)] {
        let path = cx.env.config.join(dir).join("settings.ini");
        let cur = fsx::read_string(&path).unwrap_or_default();
        let mut edits = Vec::new();
        for (gk, sk, val) in gtk_pairs(cx, gtk4) {
            let was = cx.old.val(&sk).is_some() || (sk == "ui_font" && cx.old.val("ui_font_size").is_some());
            match val {
                Some(x) => edits.push((gk.to_string(), Some(x))),
                None if was => edits.push((gk.to_string(), None)),
                None => {}
            }
        }
        if edits.is_empty() {
            continue;
        }
        let text = if cur.is_empty() { "[Settings]\n".to_string() } else { cur.clone() };
        let new = fsx::ini_edit(&text, "Settings", &edits, "=");
        g.file(path, Some(new), false);
    }
    if which("gsettings") {
        let gs = [
            ("icons", "icon-theme"),
            ("cursor_theme", "cursor-theme"),
            ("cursor_size", "cursor-size"),
        ];
        for (k, key) in gs {
            if cx.changed(k) {
                if let Some(x) = cx.v(k) {
                    g.hook(&["gsettings", "set", "org.gnome.desktop.interface", key, x]);
                } else {
                    g.hook(&["gsettings", "reset", "org.gnome.desktop.interface", key]);
                }
            }
        }
        if cx.changed("reduce_motion") {
            let on = cx.v("reduce_motion") == Some("on");
            g.hook(&[
                "gsettings",
                "set",
                "org.gnome.desktop.interface",
                "enable-animations",
                if on { "false" } else { "true" },
            ]);
        }
        if cx.changed("text_scale") {
            g.hook(&[
                "gsettings",
                "set",
                "org.gnome.desktop.interface",
                "text-scaling-factor",
                cx.v("text_scale").unwrap_or("1.0"),
            ]);
        }
    }
}

// ------------------------------------------------------------------ fonts

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn fontconfig(cx: &Cx, g: &mut Group) {
    let path = cx.env.config.join("fontconfig/conf.d/60-rayconfig.conf");
    let mut body = String::new();
    for (k, fam) in [("font_sans", "sans-serif"), ("font_serif", "serif"), ("font_mono", "monospace")] {
        if let Some(x) = cx.v(k) {
            body.push_str(&format!(
                "  <alias binding=\"same\">\n    <family>{}</family>\n    <prefer><family>{}</family></prefer>\n  </alias>\n",
                fam,
                xml_escape(x)
            ));
        }
    }
    let mut edits = String::new();
    if let Some(x) = cx.v("font_antialias") {
        edits.push_str(&format!(
            "    <edit name=\"antialias\" mode=\"assign\"><bool>{}</bool></edit>\n",
            x == "on"
        ));
    }
    if let Some(x) = cx.v("font_hinting") {
        if x == "none" {
            edits.push_str("    <edit name=\"hinting\" mode=\"assign\"><bool>false</bool></edit>\n");
        } else {
            edits.push_str("    <edit name=\"hinting\" mode=\"assign\"><bool>true</bool></edit>\n");
            edits.push_str(&format!(
                "    <edit name=\"hintstyle\" mode=\"assign\"><const>hint{}</const></edit>\n",
                x
            ));
        }
    }
    if let Some(x) = cx.v("font_subpixel") {
        edits.push_str(&format!("    <edit name=\"rgba\" mode=\"assign\"><const>{}</const></edit>\n", x));
        if x != "none" {
            edits.push_str("    <edit name=\"lcdfilter\" mode=\"assign\"><const>lcddefault</const></edit>\n");
        }
    }
    if !edits.is_empty() {
        body.push_str(&format!("  <match target=\"font\">\n{}  </match>\n", edits));
    }
    let content = if body.is_empty() {
        None
    } else {
        Some(format!(
            "<?xml version=\"1.0\"?>\n<!DOCTYPE fontconfig SYSTEM \"urn:fontconfig:fonts.dtd\">\n<!-- generated by rayconfig: Settings › Fonts. Edit there. -->\n<fontconfig>\n{}</fontconfig>\n",
            body
        ))
    };
    g.file(path, content, false);
}

// ------------------------------------------------------------------ cursor

const OURS: &str = "# generated by rayconfig";

fn cursor(cx: &Cx, g: &mut Group) {
    let path = cx.env.data.join("icons/default/index.theme");
    match cx.v("cursor_theme") {
        Some(t) => g.file(
            path,
            Some(format!(
                "{}: Settings › Appearance › Cursor theme\n[Icon Theme]\nName=Default\nInherits={}\n",
                OURS, t
            )),
            false,
        ),
        None => {
            // remove only our own file; someone else's stays
            if fsx::read_string(&path).is_some_and(|s| s.starts_with(OURS)) {
                g.file(path, None, false);
            }
        }
    }
}

// ------------------------------------------------------------------ environment

pub fn editor_env(e: &str) -> String {
    format!("# generated by ray: Settings → Defaults → Editor\nEDITOR={}\nVISUAL={}\n", e, e)
}

fn environment(cx: &Cx, g: &mut Group) {
    let mut s = String::new();
    if let Some(t) = cx.v("cursor_theme") {
        s.push_str(&format!("XCURSOR_THEME={}\n", t));
    }
    if let Some(t) = cx.v("cursor_size") {
        s.push_str(&format!("XCURSOR_SIZE={}\n", t));
    }
    for (k, names) in [
        ("proxy_http", ["http_proxy", "HTTP_PROXY"]),
        ("proxy_https", ["https_proxy", "HTTPS_PROXY"]),
        ("no_proxy", ["no_proxy", "NO_PROXY"]),
    ] {
        if let Some(x) = cx.v(k) {
            for n in names {
                s.push_str(&format!("{}={}\n", n, x));
            }
        }
    }
    let dir = cx.env.config.join("environment.d");
    g.file(
        dir.join("60-rayconfig.conf"),
        if s.is_empty() {
            None
        } else {
            Some(format!("{}: Settings. Edit there.\n{}", OURS, s))
        },
        false,
    );
    // the editor keeps the file the shell menu wrote
    if cx.changed("editor") || cx.all {
        let p = dir.join("60-rayconfig-editor.conf");
        match cx.v("editor") {
            Some(e) => g.file(p, Some(editor_env(e)), false),
            None if cx.dropped("editor") => g.file(p, None, false),
            None => {}
        }
    }
    if cx.any_changed(&["cursor_theme", "cursor_size", "proxy_http", "proxy_https", "no_proxy", "editor"]) {
        g.notes.push("environment variables reach apps started after the next login".into());
    }
}

// ------------------------------------------------------------------ locale

const LOCALE_KEYS: &[(&str, &str)] = &[
    ("lang", "LANG"),
    ("language_list", "LANGUAGE"),
    ("lc_time", "LC_TIME"),
    ("lc_numeric", "LC_NUMERIC"),
    ("lc_monetary", "LC_MONETARY"),
    ("lc_measurement", "LC_MEASUREMENT"),
    ("lc_paper", "LC_PAPER"),
    ("lc_collate", "LC_COLLATE"),
];

fn kv_edits(cx: &Cx, pairs: &[(&str, &str)], quote: bool) -> Vec<(String, Option<String>)> {
    let mut e = Vec::new();
    for (k, name) in pairs {
        match cx.v(k) {
            Some(x) => e.push((name.to_string(), Some(if quote { format!("\"{}\"", x) } else { x.to_string() }))),
            None if cx.dropped(k) => e.push((name.to_string(), None)),
            None => {}
        }
    }
    e
}

fn locale(cx: &Cx, g: &mut Group) {
    let path = cx.env.config.join("locale.conf");
    let edits = kv_edits(cx, LOCALE_KEYS, false);
    if edits.is_empty() {
        return;
    }
    let cur = fsx::read_string(&path).unwrap_or_default();
    let new = fsx::ini_edit(&cur, "", &edits, "=");
    g.file(path, if new.trim().is_empty() { None } else { Some(new) }, false);
    let have = crate::dynsrc::generated_locales();
    for (k, _) in LOCALE_KEYS.iter().filter(|(k, _)| *k != "language_list") {
        if let Some(x) = cx.v(k) {
            if !have.is_empty() && !have.iter().any(|h| h == x) {
                g.notes.push(format!(
                    "{} is not generated on this machine yet: set System language to it, or add it to /etc/locale.gen",
                    x
                ));
            }
        }
    }
}

// ------------------------------------------------------------------ mime

pub const MIME_GROUPS: &[(&str, &[&str])] = &[
    (
        "default_browser",
        &[
            "x-scheme-handler/http",
            "x-scheme-handler/https",
            "text/html",
            "application/xhtml+xml",
        ],
    ),
    ("default_mail", &["x-scheme-handler/mailto"]),
    ("default_files", &["inode/directory"]),
    ("default_text", &["text/plain", "text/markdown", "application/x-shellscript"]),
    (
        "default_image",
        &["image/png", "image/jpeg", "image/gif", "image/webp", "image/svg+xml"],
    ),
    ("default_video", &["video/mp4", "video/x-matroska", "video/webm", "video/quicktime"]),
    (
        "default_audio",
        &["audio/mpeg", "audio/flac", "audio/ogg", "audio/x-wav", "audio/mp4"],
    ),
    ("default_pdf", &["application/pdf", "application/epub+zip"]),
];

fn mime(cx: &Cx, g: &mut Group) {
    let path = cx.env.config.join("mimeapps.list");
    let mut edits: Vec<(String, Option<String>)> = Vec::new();
    for (k, types) in MIME_GROUPS {
        match cx.v(k) {
            Some(id) => edits.extend(types.iter().map(|t| (t.to_string(), Some(format!("{};", id))))),
            None if cx.dropped(k) => edits.extend(types.iter().map(|t| (t.to_string(), None))),
            None => {}
        }
    }
    let keys: BTreeSet<String> = cx
        .old
        .keys()
        .into_iter()
        .chain(cx.new.keys())
        .filter(|k| k.starts_with("assoc_"))
        .collect();
    for k in keys {
        let t = k["assoc_".len()..].to_string();
        match cx.v(&k) {
            Some(id) => edits.push((t, Some(format!("{};", id)))),
            None if cx.dropped(&k) => edits.push((t, None)),
            None => {}
        }
    }
    if !edits.is_empty() {
        let cur = fsx::read_string(&path).unwrap_or_default();
        g.file(path, Some(fsx::ini_edit(&cur, "Default Applications", &edits, "=")), false);
    }
    let term = cx.config_path("xdg-terminals.list");
    match cx.v("default_terminal") {
        Some(id) => g.file(term, Some(format!("{}\n", id)), false),
        None if cx.dropped("default_terminal") => g.file(term, None, false),
        None => {}
    }
    for (k, _) in MIME_GROUPS.iter().copied().chain([("default_terminal", &[][..])]) {
        if let Some(id) = cx.v(k) {
            if (cx.changed(k) || cx.all) && !desktop_installed(cx.env, id) {
                g.notes
                    .push(format!("{} is not installed; files keep opening in the old app until it is", id));
            }
        }
    }
}

impl Cx<'_> {
    fn config_path(&self, rel: &str) -> PathBuf {
        self.env.config.join(rel)
    }
}

// ------------------------------------------------------------------ user dirs

const USER_DIRS: &[(&str, &str)] = &[
    ("dir_desktop", "XDG_DESKTOP_DIR"),
    ("dir_documents", "XDG_DOCUMENTS_DIR"),
    ("dir_downloads", "XDG_DOWNLOAD_DIR"),
    ("dir_music", "XDG_MUSIC_DIR"),
    ("dir_pictures", "XDG_PICTURES_DIR"),
    ("dir_videos", "XDG_VIDEOS_DIR"),
    ("dir_templates", "XDG_TEMPLATES_DIR"),
    ("dir_public", "XDG_PUBLICSHARE_DIR"),
];

fn user_dirs(cx: &Cx, g: &mut Group) {
    let mut edits = Vec::new();
    for (k, name) in USER_DIRS {
        match cx.v(k) {
            Some(x) => {
                edits.push((name.to_string(), Some(format!("\"$HOME/{}\"", x))));
                if !cx.env.home.join(x).is_dir() {
                    g.notes.push(format!(
                        "~/{} does not exist yet; create it, or xdg-user-dirs-update puts the old folder back",
                        x
                    ));
                }
            }
            None if cx.dropped(k) => edits.push((name.to_string(), None)),
            None => {}
        }
    }
    if !edits.is_empty() {
        let path = cx.env.config.join("user-dirs.dirs");
        let cur = fsx::read_string(&path).unwrap_or_default();
        g.file(path, Some(fsx::ini_edit(&cur, "", &edits, "=")), false);
    }
}

// ------------------------------------------------------------------ gen-theme

/// Render the palette templates into a scratch copy with the new settings and
/// return each output that differs, so preview shows the exact bytes.
fn gen_theme(cx: &Cx, g: &mut Group) -> Result<(), String> {
    let env = cx.env;
    let script = env.root.join("bin/gen-theme");
    if !script.is_file() {
        g.notes
            .push("bin/gen-theme is missing; fonts and notifications were not rendered".into());
        return Ok(());
    }
    let tmp = env.state.join(format!(".render-{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    let out = (|| -> std::io::Result<Vec<(PathBuf, Vec<u8>)>> {
        let root = tmp.join("root");
        fs::create_dir_all(root.join("dots"))?;
        std::os::unix::fs::symlink(env.root.join("themes"), root.join("themes"))?;
        let mut ins = Vec::new();
        collect_in(&env.root.join("dots"), &mut ins);
        for src in &ins {
            let rel = src.strip_prefix(&env.root).unwrap();
            let dst = root.join(rel);
            fs::create_dir_all(dst.parent().unwrap())?;
            fs::copy(src, &dst)?;
        }
        let st = tmp.join("state/rayconfig");
        fs::create_dir_all(&st)?;
        let mut settings = String::new();
        for (k, v) in cx.new.iter() {
            if k != "theme" {
                settings.push_str(&format!("{}={}\n", k, v));
            }
        }
        fs::write(st.join("settings"), settings)?;
        let theme = cx.new.val("theme").unwrap_or("sunset").to_string();
        let cfg = tmp.join("cfg");
        fs::create_dir_all(&cfg)?;
        let mut cmd = Command::new(&script);
        cmd.arg(&theme)
            .env("RAY_RENDER_ROOT", &root)
            .env("XDG_STATE_HOME", tmp.join("state"))
            .env("XDG_CONFIG_HOME", &cfg)
            .env_remove("RAY_SOLARVIM");
        if env.config.join("solarvim").is_dir() {
            cmd.env("RAY_SOLARVIM", "1");
        }
        let o = cmd.output()?;
        if !o.status.success() {
            return Err(std::io::Error::other(String::from_utf8_lossy(&o.stderr).trim().to_string()));
        }
        let mut res = Vec::new();
        for src in &ins {
            let rel = src.strip_prefix(&env.root).unwrap().with_extension("");
            let rendered = root.join(&rel);
            res.push((env.root.join(&rel), fs::read(rendered)?));
        }
        res.push((env.state.join("theme.sh"), fs::read(st.join("theme.sh"))?));
        let sv = cfg.join("solarvim/colors/ray.lua");
        if sv.is_file() {
            res.push((env.config.join("solarvim/colors/ray.lua"), fs::read(sv)?));
        }
        Ok(res)
    })();
    let _ = fs::remove_dir_all(&tmp);
    let files = out.map_err(|e| format!("gen-theme preview failed: {}", e))?;
    for (p, c) in files {
        g.steps.push(Step::File {
            path: p,
            content: Some(c),
            admin: false,
            mode: 0o644,
            direct: false,
        });
    }
    g.hook(&["makoctl", "reload"]);
    g.hook(&["swaymsg", "reload"]);
    Ok(())
}

fn collect_in(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = fs::read_dir(dir) else { return };
    let mut v: Vec<_> = rd.flatten().map(|e| e.path()).collect();
    v.sort();
    for p in v {
        if p.is_dir() {
            collect_in(&p, out);
        } else if p.extension().is_some_and(|e| e == "in") {
            out.push(p);
        }
    }
}

// ------------------------------------------------------------------ theme

fn theme(cx: &Cx, g: &mut Group) {
    if !(cx.changed("theme") || cx.all) {
        return;
    }
    let Some(new) = cx.v("theme") else { return };
    let bin = cx.env.root.join("bin/theme").display().to_string();
    let old = cx.old.val("theme").unwrap_or("sunset").to_string();
    let undo = Some(vec![bin.clone(), old, "--force".into()]);
    g.run(&[&bin, new, "--force"], undo, false, &format!("switch the palette to {}", new));
}

// ------------------------------------------------------------------ state readers

fn state_hooks(cx: &Cx, g: &mut Group) {
    let ray = cx.env.root.join("bin/ray").display().to_string();
    if cx.any_changed(&[
        "idle_saver",
        "idle_lock",
        "idle_off",
        "screensaver",
        "saver_text",
        "idle_suspend",
        "lock_before_sleep",
    ]) {
        g.hook(&[&ray, "idle"]);
    }
    if cx.any_changed(&["nightlight", "nl_temp", "nl_schedule"]) {
        g.hook(&[&ray, "_nightlight"]);
    }
    if cx.changed("clip_max") {
        g.hook(&[&ray, "_clipboard"]);
    }
    if cx.changed("automount") {
        g.hook(&[&ray, "_automount"]);
    }
    if cx.any_changed(&["bar_battery", "bar_cpu", "clock_format", "battery_warn"]) {
        g.notes.push("the bar picks this up on its next tick".into());
    }
}

// ------------------------------------------------------------------ logind

fn logind(cx: &Cx, g: &mut Group) {
    let path = cx.env.sys_path("etc/systemd/logind.conf.d/60-rayconfig.conf");
    let mut s = String::new();
    for (k, name) in [
        ("lid_action", "HandleLidSwitch"),
        ("lid_action_ac", "HandleLidSwitchExternalPower"),
        ("lid_action_docked", "HandleLidSwitchDocked"),
        ("power_key", "HandlePowerKey"),
    ] {
        if let Some(x) = cx.v(k) {
            s.push_str(&format!("{}={}\n", name, x));
        }
    }
    let content = if s.is_empty() {
        None
    } else {
        Some(format!("{}: Settings › Power. Edit there.\n[Login]\n{}", OURS, s))
    };
    g.file(path, content, true);
    if cx.env.sysroot_is_live() {
        g.soft(&["systemctl", "kill", "-s", "HUP", "systemd-logind"], true, "reload logind");
    }
}

// ------------------------------------------------------------------ battery

pub fn batteries(env: &Env) -> Vec<PathBuf> {
    let mut v = Vec::new();
    if let Ok(rd) = fs::read_dir(env.sys.join("class/power_supply")) {
        for e in rd.flatten() {
            let p = e.path();
            if p.join("charge_control_end_threshold").exists() {
                v.push(p);
            }
        }
    }
    v.sort();
    v
}

fn battery(cx: &Cx, g: &mut Group) {
    let rule = cx.env.sys_path("etc/udev/rules.d/60-rayconfig-battery.rules");
    let bats = batteries(cx.env);
    match cx.v("charge_limit") {
        Some(n) => {
            g.file(
                rule,
                Some(format!(
                    "{}: Settings › Power › Stop charging at\nACTION==\"add\", SUBSYSTEM==\"power_supply\", KERNEL==\"BAT*\", ATTR{{charge_control_end_threshold}}=\"{}\"\n",
                    OURS, n
                )),
                true,
            );
            if bats.is_empty() {
                g.notes
                    .push("no battery here offers a charge limit; the rule is kept for when one does".into());
            }
            for b in bats {
                g.steps.push(Step::File {
                    path: b.join("charge_control_end_threshold"),
                    content: Some(format!("{}\n", n).into_bytes()),
                    admin: true,
                    mode: 0o644,
                    direct: true,
                });
            }
        }
        None => {
            g.file(rule, None, true);
            if cx.dropped("charge_limit") {
                for b in bats {
                    g.steps.push(Step::File {
                        path: b.join("charge_control_end_threshold"),
                        content: Some(b"100\n".to_vec()),
                        admin: true,
                        mode: 0o644,
                        direct: true,
                    });
                }
            }
        }
    }
}

// ------------------------------------------------------------------ system

fn system(cx: &Cx, g: &mut Group) {
    let e = cx.env;
    if cx.changed("hostname") || cx.all {
        if let Some(h) = cx.v("hostname") {
            g.file(e.sys_path("etc/hostname"), Some(format!("{}\n", h)), true);
            if e.sysroot_is_live() {
                g.soft(&["hostnamectl", "hostname", h], true, "rename the running system");
            }
        } else if cx.dropped("hostname") {
            g.notes
                .push("computer name: no longer set by Rayconfig; /etc/hostname stays as it is".into());
        }
    }
    if cx.changed("timezone") || cx.all {
        if let Some(tz) = cx.v("timezone") {
            g.steps.push(Step::Link {
                path: e.sys_path("etc/localtime"),
                target: Some(PathBuf::from("/usr/share/zoneinfo").join(tz)),
                admin: true,
            });
        } else if cx.dropped("timezone") {
            g.notes
                .push("time zone: no longer set by Rayconfig; /etc/localtime stays as it is".into());
        }
    }
    if cx.changed("system_locale") || cx.all {
        if let Some(l) = cx.v("system_locale") {
            let p = e.sys_path("etc/locale.conf");
            let cur = fsx::read_string(&p).unwrap_or_default();
            g.file(p, Some(fsx::ini_edit(&cur, "", &[("LANG".into(), Some(l.into()))], "=")), true);
            if l != "C.UTF-8" {
                let gen = e.sys_path("etc/locale.gen");
                if let Some(t) = fsx::read_string(&gen) {
                    let (new, found) = enable_locale(&t, l);
                    if !found {
                        g.notes.push(format!("{} is not listed in /etc/locale.gen", l));
                    }
                    if new != t {
                        g.file(gen, Some(new), true);
                    }
                    g.run(&["locale-gen"], None, true, "generate the system locale");
                }
            }
        } else if cx.dropped("system_locale") {
            let p = e.sys_path("etc/locale.conf");
            let cur = fsx::read_string(&p).unwrap_or_default();
            g.file(p, Some(fsx::ini_edit(&cur, "", &[("LANG".into(), None)], "=")), true);
        }
    }
    if cx.changed("autologin") || cx.all {
        let p = e.sys_path("etc/systemd/system/getty@tty1.service.d/60-rayconfig-autologin.conf");
        match cx.v("autologin") {
            Some("on") => g.file(
                p,
                Some(format!(
                    "{}: Settings › Users › Log in automatically\n[Service]\nExecStart=\nExecStart=-/usr/bin/agetty -o '-p -f -- \\\\u' --noclear --autologin {} %I $TERM\n",
                    OURS, e.user
                )),
                true,
            ),
            _ => g.file(p, None, true),
        }
    }
}

/// Uncomment `NAME CHARSET` in locale.gen.
pub fn enable_locale(text: &str, name: &str) -> (String, bool) {
    let mut found = false;
    let mut out = String::new();
    for l in text.lines() {
        let bare = l.trim_start_matches('#').trim_start();
        if bare.split_whitespace().next() == Some(name) && bare.split_whitespace().count() == 2 {
            found = true;
            out.push_str(bare);
        } else {
            out.push_str(l);
        }
        out.push('\n');
    }
    (out, found)
}

fn ntp(cx: &Cx, g: &mut Group) {
    if !cx.changed("ntp") {
        return;
    }
    let Some(v) = cx.v("ntp") else { return };
    let b = if v == "on" { "true" } else { "false" };
    let undo = Some(vec![
        "timedatectl".into(),
        "set-ntp".into(),
        if b == "true" { "false" } else { "true" }.into(),
    ]);
    g.run(&["timedatectl", "set-ntp", b], undo, true, "network time");
}

// ------------------------------------------------------------------ network

fn netmgr(cx: &Cx, g: &mut Group) {
    let path = cx.env.sys_path("etc/NetworkManager/conf.d/60-rayconfig.conf");
    let mut s = String::new();
    if let Some(d) = cx.v("dns") {
        let servers: Vec<&str> = d.split([',', ' ']).filter(|x| !x.is_empty()).collect();
        s.push_str(&format!("[global-dns]\n\n[global-dns-domain-*]\nservers={}\n", servers.join(",")));
    }
    let mut conn = String::new();
    if let Some(m) = cx.v("wifi_mac") {
        conn.push_str(&format!("wifi.cloned-mac-address={}\n", m));
    }
    if let Some(p) = cx.v("wifi_powersave") {
        conn.push_str(&format!("wifi.powersave={}\n", if p == "on" { 3 } else { 2 }));
    }
    if !conn.is_empty() {
        s.push_str(&format!("[connection]\n{}", conn));
    }
    let content = if s.is_empty() {
        None
    } else {
        Some(format!("{}: Settings › Network. Edit there.\n{}", OURS, s))
    };
    g.file(path, content, true);
    if cx.env.sysroot_is_live() && which("nmcli") {
        g.soft(&["nmcli", "general", "reload", "conf"], true, "reload NetworkManager");
    }
}

fn bluez(cx: &Cx, g: &mut Group) {
    let path = cx.env.sys_path("etc/bluetooth/main.conf");
    let cur = fsx::read_string(&path).unwrap_or_default();
    let mut text = cur.clone();
    let mut any = false;
    for (k, sec, name, map) in [
        ("bt_auto_enable", "Policy", "AutoEnable", true),
        ("bt_name", "General", "Name", false),
        ("bt_discoverable_timeout", "General", "DiscoverableTimeout", false),
    ] {
        let val = cx.v(k).map(|x| if map { (x == "on").to_string() } else { x.to_string() });
        let edit = match val {
            Some(x) => Some((name.to_string(), Some(x))),
            None if cx.dropped(k) => Some((name.to_string(), None)),
            None => None,
        };
        if let Some(e) = edit {
            text = fsx::ini_edit(&text, sec, &[e], " = ");
            any = true;
        }
    }
    if any && text != cur {
        g.file(path, Some(text), true);
        g.notes
            .push("Bluetooth adapter settings take effect when bluetooth restarts or at the next boot".into());
    }
}

fn bt_service(cx: &Cx, g: &mut Group) {
    if !cx.changed("bt_service") {
        return;
    }
    let Some(v) = cx.v("bt_service") else { return };
    let (on, off) = (
        vec!["systemctl", "enable", "--now", "bluetooth.service"],
        vec!["systemctl", "disable", "--now", "bluetooth.service"],
    );
    let (doit, undo) = if v == "enabled" { (on, off) } else { (off, on) };
    g.run(
        &doit,
        Some(undo.iter().map(|s| s.to_string()).collect()),
        true,
        "the Bluetooth service",
    );
}

fn pipewire(cx: &Cx, g: &mut Group) {
    let p = cx.env.config.join("pipewire/pipewire-pulse.conf.d/60-rayconfig.conf");
    let content = (cx.v("audio_autoswitch") == Some("on")).then(|| {
        format!(
            "{}: Settings › Sound › Switch to a device when it is plugged in\npulse.cmd = [\n    {{ cmd = \"load-module\" args = \"module-switch-on-connect\" flags = [ ] }}\n]\n",
            OURS
        )
    });
    g.file(p, content, false);
}

fn services(cx: &Cx, g: &mut Group) {
    let keys: BTreeSet<String> = cx
        .old
        .keys()
        .into_iter()
        .chain(cx.new.keys())
        .filter(|k| k.starts_with("service_"))
        .collect();
    for k in keys {
        if !(cx.changed(&k) || cx.all) {
            continue;
        }
        let unit = &k["service_".len()..];
        let Some(v) = cx.v(&k) else { continue };
        let (verb, back) = if v == "enabled" {
            ("enable", "disable")
        } else {
            ("disable", "enable")
        };
        let undo = Some(vec!["systemctl".into(), "--user".into(), back.into(), "--now".into(), unit.into()]);
        g.run(
            &["systemctl", "--user", verb, "--now", unit],
            undo,
            false,
            &format!("{} {}", verb, unit),
        );
    }
}

fn git(cx: &Cx, g: &mut Group) {
    if !cx.any_changed(&["git_name", "git_email"]) {
        return;
    }
    if !crate::env::which("git") {
        g.notes
            .push("git is not installed: the git name and email are kept and applied once it is".into());
        return;
    }
    for (k, name) in [("git_name", "user.name"), ("git_email", "user.email")] {
        if !cx.changed(k) {
            continue;
        }
        let old = Command::new("git")
            .args(["config", "--global", "--get", name])
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string());
        let undo = Some(match old {
            Some(o) => vec!["git".into(), "config".into(), "--global".into(), name.into(), o],
            None => vec!["git".into(), "config".into(), "--global".into(), "--unset".into(), name.into()],
        });
        match cx.v(k) {
            Some(x) => g.run(&["git", "config", "--global", name, x], undo, false, &format!("git {}", name)),
            None => g.run(
                &["git", "config", "--global", "--unset", name],
                undo,
                false,
                &format!("forget git {}", name),
            ),
        }
    }
}

fn power_profile(cx: &Cx, g: &mut Group) {
    if !(cx.changed("power_profile") || cx.all) {
        return;
    }
    let Some(v) = cx.v("power_profile") else {
        return;
    };
    let cur = Command::new("powerprofilesctl")
        .arg("get")
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string());
    if cur.as_deref() == Some(v) {
        return;
    }
    let undo = cur.map(|c| vec!["powerprofilesctl".into(), "set".into(), c]);
    g.run(&["powerprofilesctl", "set", v], undo, false, &format!("power profile {}", v));
}

/// What the machine has now for a key, where it can be read cheaply. Used by
/// `rayconfig inventory` (read only).
/// Adapters whose settings, once unset, leave the system as it is (there is
/// no file to remove): undo needs the value the machine had before.
pub fn sticky(a: Adapter) -> bool {
    matches!(a, Adapter::System | Adapter::Ntp | Adapter::Battery | Adapter::PowerProfile)
}

pub fn probe(env: &Env, key: &str) -> Option<String> {
    let ini = |p: PathBuf, sec: &str, k: &str| fsx::read_string(&p).and_then(|t| fsx::ini_get(&t, sec, k));
    let gtk = |k: &str| ini(env.config.join("gtk-3.0/settings.ini"), "Settings", k);
    match key {
        "theme" => fsx::read_string(&env.theme_file()).map(|s| s.trim().to_string()),
        "icons" => gtk("gtk-icon-theme-name"),
        "cursor_theme" => gtk("gtk-cursor-theme-name"),
        "ui_font" => gtk("gtk-font-name"),
        "gtk_buttons" => gtk("gtk-decoration-layout"),
        "editor" => ini(env.config.join("environment.d/60-rayconfig-editor.conf"), "", "EDITOR"),
        "lang" => ini(env.config.join("locale.conf"), "", "LANG"),
        "default_browser" => ini(env.config.join("mimeapps.list"), "Default Applications", "x-scheme-handler/https"),
        "default_files" => ini(env.config.join("mimeapps.list"), "Default Applications", "inode/directory"),
        "default_pdf" => ini(env.config.join("mimeapps.list"), "Default Applications", "application/pdf"),
        "default_image" => ini(env.config.join("mimeapps.list"), "Default Applications", "image/png"),
        "default_text" => ini(env.config.join("mimeapps.list"), "Default Applications", "text/plain"),
        "hostname" => fsx::read_string(&env.sys_path("etc/hostname")).map(|s| s.trim().to_string()),
        "timezone" => fs::read_link(env.sys_path("etc/localtime"))
            .ok()
            .map(|p| p.to_string_lossy().split("zoneinfo/").last().unwrap_or("").to_string()),
        "system_locale" => ini(env.sys_path("etc/locale.conf"), "", "LANG"),
        "lid_action" => ini(env.sys_path("etc/systemd/logind.conf"), "Login", "HandleLidSwitch"),
        "charge_limit" => batteries(env)
            .first()
            .and_then(|b| fsx::read_string(&b.join("charge_control_end_threshold")))
            .map(|s| s.trim().to_string()),
        "bt_auto_enable" => ini(env.sys_path("etc/bluetooth/main.conf"), "Policy", "AutoEnable"),
        _ => None,
    }
    .map(|s| s.trim_end_matches(';').trim_matches('"').to_string())
}

/// Categories a set of adapters serves, for headings.
pub fn cats_of(keys: &[String]) -> Vec<Cat> {
    let mut v: Vec<Cat> = keys.iter().filter_map(|k| schema::lookup(k).map(|d: Def| d.cat())).collect();
    v.sort();
    v.dedup();
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strip_grp_matches_sed() {
        assert_eq!(strip_grp("grp:alt_shift_toggle"), "");
        assert_eq!(
            strip_grp("grp:ctrl_shift_toggle,ctrl:nocaps,compose:ralt"),
            "ctrl:nocaps,compose:ralt"
        );
        assert_eq!(strip_grp("grp:alt_shift_toggle,compose:ralt"), "compose:ralt");
    }

    #[test]
    fn locale_gen() {
        let (t, f) = enable_locale("#en_GB.UTF-8 UTF-8\n#de_DE.UTF-8 UTF-8\nen_US.UTF-8 UTF-8\n", "de_DE.UTF-8");
        assert!(f);
        assert_eq!(t, "#en_GB.UTF-8 UTF-8\nde_DE.UTF-8 UTF-8\nen_US.UTF-8 UTF-8\n");
    }
}
