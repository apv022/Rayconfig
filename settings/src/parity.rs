//! The KDE parity matrix: every KDE System Settings page relevant to a full
//! desktop, what Rayconfig does for it, and how that was tested. Generated
//! from the schema, so it cannot drift from the code (docs/parity.md).

use crate::schema::{self, Adapter, Priv, Scope};

/// KDE pages with no setting in Rayconfig, and why. Status is one of:
/// "gap" (platform or hardware cannot do it here), "action" (a task, not a
/// setting: Rayconfig does it elsewhere), "not needed" (KDE-only machinery).
pub const OTHER: &[(&str, &str, &str, &str)] = &[
    // (KDE page, status, Rayconfig, why)
    ("Accessibility › Sticky keys, Slow keys, Bounce keys", "gap", "-",
     "sway and libinput have no AccessX; wlroots compositors cannot do them without a compositor patch. Not shown, because a control would do nothing."),
    ("Accessibility › Mouse navigation (mouse keys)", "gap", "-", "no mouse-keys support in sway/wlroots."),
    ("Accessibility › Zoom / Magnifier", "gap", "-", "sway has no zoom; a screen magnifier needs a compositor effect that sway does not have."),
    ("Accessibility › Color blindness correction / Invert / Shake cursor", "gap", "-", "these are KWin effects; sway has no shader effects."),
    ("Accessibility › Visual bell, system bell", "gap", "-", "no bell handling in sway; terminals set their own (foot: bell=)."),
    ("Workspace Behavior › Desktop Effects", "not needed", "-", "KWin effects. Sway does not animate; Reduce motion covers GTK apps."),
    ("Workspace Behavior › Screen Edges / Hot corners", "gap", "-", "sway has no screen-edge actions."),
    ("Workspace Behavior › Activities", "not needed", "Workspaces", "Plasma activities; workspaces and per-screen pinning cover the use."),
    ("Workspace Behavior › Virtual Desktops › names, rows", "gap", "-", "sway names workspaces by what you type and has no grid; Rayconfig keeps 1–10."),
    ("Window Management › KWin Scripts", "not needed", "-", "Rayconfig has no plugins on purpose (AGENTS.md)."),
    ("Window Management › Task Switcher", "not needed", "Shortcuts", "Rayconfig switches with Super+Tab and its own window picker; rebind with a custom shortcut."),
    ("Launch Feedback (bouncing cursor)", "gap", "-", "needs a compositor busy cursor; sway has none."),
    ("Keyboard › per-window layout", "gap", "-", "sway keeps one layout state per keyboard, not per window."),
    ("Virtual Keyboard", "gap", "-", "Rayconfig ships no on-screen keyboard yet; one needs choosing and testing on a touch screen."),
    ("Search › File Search (Baloo), KRunner plugins, Web Search Keywords", "not needed", "fuzzel", "fuzzel is the launcher; Rayconfig does not index files."),
    ("Regional Settings › Spell Check", "not needed", "-", "per-app (hunspell dictionaries are packages, not settings)."),
    ("KDE Wallet", "action", "ray network/security", "Rayconfig uses the keyring each app brings; secrets never go in profiles."),
    ("Online Accounts", "not needed", "-", "KDE/GNOME account plumbing; no equivalent service without their stacks."),
    ("KDE Connect", "gap", "-", "needs kdeconnect, which pulls in Qt and KDE frameworks."),
    ("Printers", "action", "-", "CUPS web UI (localhost:631) once cups is installed; not a desktop setting here."),
    ("Firewall", "action", "ray security", "ufw/nftables are system policy; Rayconfig shows status but does not edit rules from settings."),
    ("Remote Desktop", "gap", "-", "wayvnc works with sway, but sharing the session over the network is not set up by Rayconfig; a deliberate choice for APV."),
    ("Windows Shares (Samba)", "not needed", "-", "file-manager feature."),
    ("Game Controller", "gap", "-", "no calibration tool in the official repos for Wayland."),
    ("Removable Storage › Device Actions, Automount", "gap", "-", "no udisks automounter ships with Rayconfig; muhfm mounts on demand."),
    ("Digital Camera, Audio CDs, CDDB", "not needed", "-", "app features in KDE."),
    ("Display › HDR, ICC colour profiles", "gap", "-", "sway 1.9/1.10 cannot apply ICC profiles or HDR; it can on newer sway only experimentally."),
    ("Display › Gamma", "gap", "-", "an X11 page; Night light covers colour temperature."),
    ("Display › Primary screen", "not needed", "-", "Wayland has no primary screen; pin workspaces to screens instead."),
    ("Display › Compositor (backend, vsync)", "not needed", "Screens › max_render_time, allow_tearing", "sway is the compositor; per-screen latency and tearing are settings."),
    ("Startup and Shutdown › Desktop Session (restore)", "gap", "-", "sway does not save sessions."),
    ("Startup and Shutdown › Login Screen (SDDM)", "not needed", "Users › autologin", "Rayconfig logs in on tty1; no display manager."),
    ("Users › Avatar, password, fingerprint, FIDO2", "action", "passwd, fprintd-enroll", "account security is done by you, not stored in profiles."),
    ("Text & Fonts › Force font DPI", "not needed", "Accessibility › Text scaling", "Wayland scales per screen; text scaling covers GTK."),
    ("Wi-Fi & Networking › connections, VPN", "action", "ray network (nmtui)", "connections hold passwords: edited with nmtui, never stored in profiles."),
    ("Bluetooth › pairing", "action", "ray bluetooth (bluetui)", "pairing is an action with a device, not a setting."),
    ("Boot Splash (Plymouth)", "action", "ray splash", "installed with sudo by ray splash from the theme."),
    ("Software Update", "action", "ray update", "pacman and the repo; not a setting."),
    ("Flatpak Permissions", "not needed", "-", "Rayconfig uses official repos only, no Flatpak."),
    ("Thunderbolt", "gap", "-", "bolt is in the repos but has no settings worth showing without hardware to test; boltctl authorises devices."),
    ("User Feedback (telemetry)", "not needed", "-", "Rayconfig sends nothing."),
    ("Settings › Cookies, Cache, SSL, Browser identification", "not needed", "-", "browser settings in Konqueror."),
];

fn tested(a: Adapter) -> &'static str {
    // what test/arch-e2e.sh, test/sway-validate.sh and cargo test actually ran
    match a {
        Adapter::Sway => "golden render, sway 1.9 --validate (kitchen sink), Arch e2e",
        Adapter::Gtk | Adapter::Mime => "Arch e2e (file checked, rollback, undo)",
        Adapter::Fontconfig | Adapter::Cursor | Adapter::Env | Adapter::Locale | Adapter::UserDirs | Adapter::Pipewire => {
            "Arch e2e (written, rollback)"
        }
        Adapter::GenTheme => "Arch e2e (real gen-theme)",
        Adapter::Theme => "Arch e2e (real bin/theme)",
        Adapter::State => "Arch e2e (state file); the reload needs a session",
        Adapter::Logind | Adapter::System | Adapter::NetMgr | Adapter::Bluez => "Arch e2e as root (container /etc), undo",
        Adapter::Battery => "fixture sysfs (no battery in the container)",
        Adapter::Ntp | Adapter::BtService | Adapter::Services => "Arch e2e, fake systemctl/timedatectl (fixture)",
        Adapter::PowerProfile => "scratch home, fake powerprofilesctl (fixture)",
        Adapter::Git => "scratch home (real git); skipped with a note without git",
    }
}

fn row(cells: &[String]) -> String {
    format!(
        "| {} |\n",
        cells.iter().map(|c| c.replace('|', "\\|")).collect::<Vec<_>>().join(" | ")
    )
}

pub fn markdown() -> String {
    let mut o = String::new();
    o.push_str("# KDE System Settings parity\n\n");
    o.push_str(
        "Generated by `rayconfig parity --markdown` from `settings/src/schema.rs` and `settings/src/parity.rs`; do not edit by hand.\n\n",
    );
    o.push_str("KDE is the checklist of what a person should be able to configure. Rayconfig does not use KDE, read its config or copy its defaults. ");
    o.push_str("Scope: *portable* travels in a profile, *machine* stays on this computer. Privilege: *admin* writes under /etc or runs a system command and needs `rayconfig apply --admin`. ");
    o.push_str("Tests labelled *fixture* ran against fake hardware or commands, not the real thing.\n\n");
    let n_set = schema::settings().len();
    let n_fam = schema::families().len();
    let gaps = OTHER.iter().filter(|o| o.1 == "gap").count();
    let actions = OTHER.iter().filter(|o| o.1 == "action").count();
    let nn = OTHER.iter().filter(|o| o.1 == "not needed").count();
    o.push_str(&format!(
        "Totals: {} settings and {} families implemented; {} KDE pages are real gaps, {} are actions handled elsewhere, {} are KDE-only machinery.\n\n",
        n_set, n_fam, gaps, actions, nn
    ));
    for c in schema::Cat::ALL {
        o.push_str(&format!("## {}\n\n", c.title()));
        o.push_str(&row(&[
            "KDE page".into(),
            "Rayconfig".into(),
            "Status".into(),
            "Scope".into(),
            "Privilege".into(),
            "Applied by".into(),
            "Tested".into(),
        ]));
        o.push_str("|---|---|---|---|---|---|---|\n");
        for s in schema::settings().iter().filter(|s| s.cat == c) {
            let status = if s.hardware.is_empty() {
                "implemented".to_string()
            } else {
                format!("implemented (needs {})", s.hardware)
            };
            o.push_str(&row(&[
                s.kde.to_string(),
                format!("{} `{}`", s.title, s.key),
                status,
                scope(s.scope).into(),
                privilege(s.privilege).into(),
                s.adapters.iter().map(|a| a.id()).collect::<Vec<_>>().join(", "),
                s.adapters.iter().map(|a| tested(*a)).next().unwrap_or("").into(),
            ]));
        }
        for f in schema::families().iter().filter(|f| f.cat == c) {
            o.push_str(&row(&[
                f.kde.to_string(),
                format!("{} `{}…`", f.title, f.prefix),
                "implemented".into(),
                scope(f.scope).into(),
                privilege(f.privilege).into(),
                f.adapters.iter().map(|a| a.id()).collect::<Vec<_>>().join(", "),
                f.adapters.iter().map(|a| tested(*a)).next().unwrap_or("").into(),
            ]));
        }
        o.push('\n');
    }
    o.push_str("## KDE pages without a Rayconfig setting\n\n");
    o.push_str(&row(&["KDE page".into(), "Status".into(), "In Rayconfig".into(), "Why".into()]));
    o.push_str("|---|---|---|---|\n");
    for (p, st, r, why) in OTHER {
        o.push_str(&row(&[p.to_string(), st.to_string(), r.to_string(), why.to_string()]));
    }
    o
}

fn scope(s: Scope) -> &'static str {
    match s {
        Scope::Portable => "portable",
        Scope::Machine => "machine",
    }
}
fn privilege(p: Priv) -> &'static str {
    match p {
        Priv::User => "user",
        Priv::Admin => "admin",
    }
}
