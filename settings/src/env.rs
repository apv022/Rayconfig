//! Where things live. Every path the engine touches comes from here, so tests
//! can point the whole engine at a scratch home and a fixture system root.

use std::env;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct Env {
    pub home: PathBuf,
    /// XDG_CONFIG_HOME
    pub config: PathBuf,
    /// XDG_DATA_HOME
    pub data: PathBuf,
    /// $XDG_STATE_HOME/rayconfig: settings, pending, backups, journal
    pub state: PathBuf,
    /// the Rayconfig checkout (dots/, themes/, bin/)
    pub root: PathBuf,
    /// prefix for administrator files (/etc/…). "/" on a real system; a
    /// fixture directory in tests. Never written without --admin.
    pub sysroot: PathBuf,
    /// sysfs prefix for hardware probes (battery charge limit)
    pub sys: PathBuf,
    /// the login name, for files that name the user (autologin)
    pub user: String,
    /// effective uid is 0: admin writes need no sudo
    pub is_root: bool,
}

fn var(k: &str) -> Option<String> {
    env::var(k).ok().filter(|v| !v.is_empty())
}

impl Env {
    pub fn from_process() -> Env {
        let home = PathBuf::from(var("HOME").unwrap_or_else(|| "/root".into()));
        let config = var("XDG_CONFIG_HOME").map(PathBuf::from).unwrap_or_else(|| home.join(".config"));
        let data = var("XDG_DATA_HOME").map(PathBuf::from).unwrap_or_else(|| home.join(".local/share"));
        let state = var("XDG_STATE_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".local/state"))
            .join("rayconfig");
        let root = var("RAYCONFIG_DIR").map(PathBuf::from).unwrap_or_else(|| find_root(&data));
        let sysroot = PathBuf::from(var("RAYCONFIG_SYSROOT").unwrap_or_else(|| "/".into()));
        let sys = PathBuf::from(var("RAYCONFIG_SYSFS").unwrap_or_else(|| "/sys".into()));
        let user = var("USER")
            .or_else(|| var("LOGNAME"))
            .unwrap_or_else(|| home.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default());
        Env {
            home,
            config,
            data,
            state,
            root,
            sysroot,
            sys,
            user,
            is_root: is_root(),
        }
    }

    /// An administrator path under the system root: sys("etc/hostname").
    pub fn sys_path(&self, rel: &str) -> PathBuf {
        self.sysroot.join(rel.trim_start_matches('/'))
    }

    pub fn settings_file(&self) -> PathBuf {
        self.state.join("settings")
    }
    pub fn pending_file(&self) -> PathBuf {
        self.state.join("pending")
    }
    pub fn theme_file(&self) -> PathBuf {
        self.state.join("theme")
    }
    pub fn sway_generated(&self) -> PathBuf {
        self.root.join("dots/sway/config.d/85-settings.conf")
    }
    /// True when the admin side is the real machine, so writes need root.
    pub fn sysroot_is_live(&self) -> bool {
        self.sysroot == Path::new("/")
    }
    /// A sway session we can talk to right now.
    pub fn sway_live(&self) -> bool {
        var("SWAYSOCK").map(|s| Path::new(&s).exists()).unwrap_or(false) && which("swaymsg")
    }
}

/// The checkout this binary belongs to: $RAYCONFIG_DIR, then the directory
/// above settings/ when run from a build tree, then the installed location.
fn find_root(data: &Path) -> PathBuf {
    if let Ok(exe) = env::current_exe() {
        let exe = exe.canonicalize().unwrap_or(exe);
        for a in exe.ancestors() {
            if a.join("dots/sway").is_dir() && a.join("themes").is_dir() {
                return a.to_path_buf();
            }
        }
    }
    data.join("rayconfig")
}

pub fn which(cmd: &str) -> bool {
    if cmd.contains('/') {
        return Path::new(cmd).exists();
    }
    let path = env::var("PATH").unwrap_or_default();
    path.split(':').any(|d| !d.is_empty() && Path::new(d).join(cmd).is_file())
}

extern "C" {
    fn geteuid() -> u32;
}

fn is_root() -> bool {
    // SAFETY: geteuid has no preconditions and cannot fail.
    unsafe { geteuid() == 0 }
}
