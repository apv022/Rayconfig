//! Every setting Rayconfig owns: its key, page, type, default, whether it is
//! portable or per-machine, whether it needs an administrator, which adapter
//! applies it, and the KDE System Settings page it answers to.
//!
//! KDE is the checklist, not a dependency: `kde` only names the page a KDE
//! user would look for. Defaults are Rayconfig's own. An empty default means
//! "not managed": the app's own default stays until you choose something.

use crate::env::Env;
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Cat {
    Appearance,
    Fonts,
    Windows,
    Workspaces,
    Panel,
    Shortcuts,
    Displays,
    Keyboard,
    Pointer,
    Accessibility,
    Sound,
    Power,
    Locking,
    Notifications,
    Apps,
    Startup,
    Behavior,
    Region,
    Network,
    Bluetooth,
    Users,
}

impl Cat {
    pub const ALL: [Cat; 21] = [
        Cat::Appearance,
        Cat::Fonts,
        Cat::Windows,
        Cat::Workspaces,
        Cat::Panel,
        Cat::Shortcuts,
        Cat::Displays,
        Cat::Keyboard,
        Cat::Pointer,
        Cat::Accessibility,
        Cat::Sound,
        Cat::Power,
        Cat::Locking,
        Cat::Notifications,
        Cat::Apps,
        Cat::Startup,
        Cat::Behavior,
        Cat::Region,
        Cat::Network,
        Cat::Bluetooth,
        Cat::Users,
    ];
    pub fn id(self) -> &'static str {
        match self {
            Cat::Appearance => "appearance",
            Cat::Fonts => "fonts",
            Cat::Windows => "windows",
            Cat::Workspaces => "workspaces",
            Cat::Panel => "panel",
            Cat::Shortcuts => "shortcuts",
            Cat::Displays => "displays",
            Cat::Keyboard => "keyboard",
            Cat::Pointer => "pointer",
            Cat::Accessibility => "accessibility",
            Cat::Sound => "sound",
            Cat::Power => "power",
            Cat::Locking => "locking",
            Cat::Notifications => "notifications",
            Cat::Apps => "apps",
            Cat::Startup => "startup",
            Cat::Behavior => "behavior",
            Cat::Region => "region",
            Cat::Network => "network",
            Cat::Bluetooth => "bluetooth",
            Cat::Users => "users",
        }
    }
    pub fn title(self) -> &'static str {
        match self {
            Cat::Appearance => "Appearance",
            Cat::Fonts => "Fonts",
            Cat::Windows => "Windows",
            Cat::Workspaces => "Workspaces",
            Cat::Panel => "Bar",
            Cat::Shortcuts => "Shortcuts",
            Cat::Displays => "Displays",
            Cat::Keyboard => "Keyboard",
            Cat::Pointer => "Mouse, touchpad & tablet",
            Cat::Accessibility => "Accessibility",
            Cat::Sound => "Sound",
            Cat::Power => "Power",
            Cat::Locking => "Idle & lock",
            Cat::Notifications => "Notifications",
            Cat::Apps => "Default apps & files",
            Cat::Startup => "Startup & services",
            Cat::Behavior => "General behaviour & privacy",
            Cat::Region => "Region, language & time",
            Cat::Network => "Network",
            Cat::Bluetooth => "Bluetooth",
            Cat::Users => "Users & identity",
        }
    }
    pub fn from_id(s: &str) -> Option<Cat> {
        Cat::ALL.iter().copied().find(|c| c.id() == s)
    }
}

/// How a value is checked and offered.
#[derive(Clone, Copy, Debug)]
pub enum Kind {
    /// fixed list of (value, label)
    Choice(&'static [(&'static str, &'static str)]),
    Int {
        min: i64,
        max: i64,
    },
    Text(Rule),
    /// a list read from the machine (themes, fonts…); free text if unreadable
    Dyn(Source),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Rule {
    Line,
    Font,
    Path,
    Command,
    DesktopId,
    Hostname,
    Dns,
    LocaleList,
    Url,
    HostList,
    Email,
    Clock,
    OutputName,
    RelDir,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Source {
    Themes,
    Icons,
    Cursors,
    Fonts,
    Locales,
    Timezones,
    PowerProfiles,
    SoundThemes,
    KbLayouts,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    /// travels with a profile to another machine
    Portable,
    /// belongs to this machine (screens, hardware, host name)
    Machine,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Priv {
    User,
    /// writes under /etc or runs a system command: needs --admin (sudo)
    Admin,
}

/// The component that makes a value real.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Adapter {
    /// dots/sway/config.d/85-settings.conf, then `swaymsg reload`
    Sway,
    /// ~/.config/gtk-{3,4}.0/settings.ini (+ gsettings when present)
    Gtk,
    /// ~/.config/fontconfig/conf.d/60-rayconfig.conf
    Fontconfig,
    /// ~/.local/share/icons/default/index.theme
    Cursor,
    /// ~/.config/environment.d/60-rayconfig*.conf
    Env,
    /// ~/.config/locale.conf (read by Arch's /etc/profile.d/locale.sh)
    Locale,
    /// ~/.config/mimeapps.list and ~/.config/xdg-terminals.list
    Mime,
    /// ~/.config/user-dirs.dirs
    UserDirs,
    /// files rendered from templates by bin/gen-theme (font, notifications)
    GenTheme,
    /// bin/theme NAME
    Theme,
    /// read from the state file by bin/ray, bin/status, bin/vol, rc.sh;
    /// a live hook restarts what reads it once
    State,
    /// /etc/systemd/logind.conf.d/60-rayconfig.conf
    Logind,
    /// battery charge limit: udev rule + sysfs
    Battery,
    /// /etc/hostname, /etc/localtime, /etc/locale.conf, autologin drop-in
    System,
    /// timedatectl set-ntp
    Ntp,
    /// /etc/NetworkManager/conf.d/60-rayconfig.conf
    NetMgr,
    /// /etc/bluetooth/main.conf
    Bluez,
    /// systemctl enable/disable bluetooth
    BtService,
    /// ~/.config/pipewire/pipewire-pulse.conf.d/60-rayconfig.conf
    Pipewire,
    /// systemctl --user enable/disable
    Services,
    /// git config --global
    Git,
    /// powerprofilesctl set
    PowerProfile,
}

impl Adapter {
    pub fn id(self) -> &'static str {
        match self {
            Adapter::Sway => "sway",
            Adapter::Gtk => "gtk",
            Adapter::Fontconfig => "fontconfig",
            Adapter::Cursor => "cursor",
            Adapter::Env => "environment",
            Adapter::Locale => "locale",
            Adapter::Mime => "mime",
            Adapter::UserDirs => "user-dirs",
            Adapter::GenTheme => "gen-theme",
            Adapter::Theme => "theme",
            Adapter::State => "state",
            Adapter::Logind => "logind",
            Adapter::Battery => "battery",
            Adapter::System => "system",
            Adapter::Ntp => "ntp",
            Adapter::NetMgr => "networkmanager",
            Adapter::Bluez => "bluez",
            Adapter::BtService => "bluetooth-service",
            Adapter::Pipewire => "pipewire",
            Adapter::Services => "user-services",
            Adapter::Git => "git",
            Adapter::PowerProfile => "power-profile",
        }
    }
}

/// When a change is seen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    Now,
    NewWindows,
    NextLogin,
    Reboot,
}

impl Effect {
    pub fn text(self) -> &'static str {
        match self {
            Effect::Now => "at once",
            Effect::NewWindows => "new windows",
            Effect::NextLogin => "next login",
            Effect::Reboot => "next boot",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Setting {
    pub key: &'static str,
    pub cat: Cat,
    pub page: &'static str,
    pub title: &'static str,
    pub help: &'static str,
    pub kind: Kind,
    pub default: &'static str,
    pub scope: Scope,
    pub privilege: Priv,
    pub adapters: &'static [Adapter],
    /// KDE System Settings page this answers to
    pub kde: &'static str,
    pub effect: Effect,
    /// binaries that must exist for the setting to do anything
    pub requires: &'static [&'static str],
    /// hardware it acts on (tests use fixtures when absent)
    pub hardware: &'static str,
}

/// A family of keys sharing a prefix: per-output display settings, custom
/// shortcuts, window rules, autostart entries, file associations…
#[derive(Clone, Debug)]
pub struct Family {
    pub prefix: &'static str,
    pub cat: Cat,
    pub page: &'static str,
    pub title: &'static str,
    pub help: &'static str,
    /// what goes after the prefix, for prompts
    pub key_help: &'static str,
    pub value_help: &'static str,
    pub scope: Scope,
    pub privilege: Priv,
    pub adapters: &'static [Adapter],
    pub kde: &'static str,
    pub effect: Effect,
    pub requires: &'static [&'static str],
    pub hardware: &'static str,
}

pub enum Def<'a> {
    One(&'a Setting),
    Many(&'a Family, String),
}

impl Def<'_> {
    pub fn cat(&self) -> Cat {
        match self {
            Def::One(s) => s.cat,
            Def::Many(f, _) => f.cat,
        }
    }
    pub fn adapters(&self) -> &'static [Adapter] {
        match self {
            Def::One(s) => s.adapters,
            Def::Many(f, _) => f.adapters,
        }
    }
    pub fn scope(&self) -> Scope {
        match self {
            Def::One(s) => s.scope,
            Def::Many(f, _) => f.scope,
        }
    }
    pub fn privilege(&self) -> Priv {
        match self {
            Def::One(s) => s.privilege,
            Def::Many(f, _) => f.privilege,
        }
    }
    pub fn title(&self) -> String {
        match self {
            Def::One(s) => s.title.to_string(),
            Def::Many(f, rest) => match rest.split_once("__") {
                Some((name, prop)) => format!("{} {}: {}", f.title, name, prop.replace('_', " ")),
                None => format!("{}: {}", f.title, rest),
            },
        }
    }
}

const ON_OFF: &[(&str, &str)] = &[("on", "on"), ("off", "off")];
const ENABLED: &[(&str, &str)] = &[("enabled", "on"), ("disabled", "off")];
const YES_NO: &[(&str, &str)] = &[("yes", "yes"), ("no", "no")];
const SPEEDS: &[(&str, &str)] = &[
    ("-0.6", "slowest"),
    ("-0.3", "slower"),
    ("0", "normal"),
    ("0.3", "faster"),
    ("0.6", "fastest"),
];
const CURSOR_SIZES: &[(&str, &str)] = &[
    ("16", "small"),
    ("24", "normal"),
    ("32", "large"),
    ("48", "larger"),
    ("64", "huge"),
    ("96", "giant"),
];
const LID: &[(&str, &str)] = &[
    ("suspend", "sleep"),
    ("hibernate", "hibernate"),
    ("suspend-then-hibernate", "sleep, then hibernate"),
    ("lock", "lock the screen"),
    ("poweroff", "shut down"),
    ("ignore", "do nothing"),
];
const SCALE: &[(&str, &str)] = &[
    ("1.0", "100%"),
    ("1.25", "125%"),
    ("1.5", "150%"),
    ("1.75", "175%"),
    ("2.0", "200%"),
];

use Adapter as A;
use Cat as C;

#[allow(clippy::too_many_arguments)]
const fn s(
    key: &'static str,
    cat: Cat,
    page: &'static str,
    title: &'static str,
    kind: Kind,
    default: &'static str,
    adapters: &'static [Adapter],
    kde: &'static str,
    help: &'static str,
) -> Setting {
    Setting {
        key,
        cat,
        page,
        title,
        help,
        kind,
        default,
        scope: Scope::Portable,
        privilege: Priv::User,
        adapters,
        kde,
        effect: Effect::Now,
        requires: &[],
        hardware: "",
    }
}

impl Setting {
    const fn machine(mut self) -> Self {
        self.scope = Scope::Machine;
        self
    }
    const fn admin(mut self) -> Self {
        self.privilege = Priv::Admin;
        self
    }
    const fn effect(mut self, e: Effect) -> Self {
        self.effect = e;
        self
    }
    const fn needs(mut self, r: &'static [&'static str]) -> Self {
        self.requires = r;
        self
    }
    const fn hw(mut self, h: &'static str) -> Self {
        self.hardware = h;
        self
    }
}

pub fn settings() -> &'static [Setting] {
    static S: OnceLock<Vec<Setting>> = OnceLock::new();
    S.get_or_init(build)
}

fn build() -> Vec<Setting> {
    use Kind::*;
    vec![
        // ------------------------------------------------------------ appearance
        s("theme", C::Appearance, "Theme", "Theme", Dyn(Source::Themes), "sunset", &[A::Theme],
          "Colors & Themes › Global Theme, Colors, Plasma Style",
          "One palette restyles terminal, bar, borders, launcher, notifications, lock screen, files, GTK light/dark, wallpaper and the editor."),
        s("icons", C::Appearance, "Icons & cursor", "Icon theme", Dyn(Source::Icons), "", &[A::Gtk],
          "Colors & Themes › Icons", "GTK icon theme (also set through gsettings when it is installed).").effect(Effect::NewWindows),
        s("cursor_theme", C::Appearance, "Icons & cursor", "Cursor theme", Dyn(Source::Cursors), "",
          &[A::Cursor, A::Sway, A::Gtk, A::Env], "Colors & Themes › Cursors",
          "Pointer theme for sway, GTK, Xwayland and every app that reads XCURSOR_THEME."),
        s("cursor_size", C::Appearance, "Icons & cursor", "Cursor size", Choice(CURSOR_SIZES), "",
          &[A::Sway, A::Gtk, A::Env, A::Cursor], "Colors & Themes › Cursors › Size; Accessibility",
          "Bigger pointers for high-resolution screens or low vision."),
        s("wallpaper", C::Appearance, "Wallpaper", "Wallpaper", Text(Rule::Path), "", &[A::Sway],
          "Wallpaper (desktop context menu)", "An image file. Empty = the theme's own Sun."),
        s("wallpaper_mode", C::Appearance, "Wallpaper", "Wallpaper positioning",
          Choice(&[("fill", "fill (crop)"), ("fit", "fit (letterbox)"), ("stretch", "stretch"), ("center", "centre"), ("tile", "tile")]),
          "fill", &[A::Sway], "Wallpaper › Positioning", "How the image covers each screen."),
        s("term_alpha", C::Appearance, "Terminal", "Terminal transparency",
          Choice(&[("1.0", "opaque"), ("0.96", "a touch"), ("0.9", "light"), ("0.8", "strong")]), "0.96",
          &[A::GenTheme], "Desktop Effects › Translucency (terminal only)", "Background opacity of foot.").effect(Effect::NewWindows),
        s("gtk_buttons", C::Appearance, "Window decorations", "Title bar buttons (GTK apps)",
          Choice(&[(":close", "close on the right"), ("close:", "close on the left"),
                   (":minimize,maximize,close", "all three on the right"), ("close,minimize,maximize:", "all three on the left"),
                   ("menu:close", "menu left, close right")]),
          "", &[A::Gtk], "Window Decorations › Titlebar Buttons",
          "Buttons in apps that draw their own title bar. Sway's own title bars have no buttons.").effect(Effect::NewWindows),
        // ------------------------------------------------------------ fonts
        s("font", C::Fonts, "Fonts", "Font (terminal, bar, launcher, notifications)", Dyn(Source::Fonts), "JetBrains Mono",
          &[A::GenTheme], "Text & Fonts › Fonts › Fixed width", "Rayconfig's one font: a monospace family reads best in the bar and terminal.").effect(Effect::NewWindows),
        s("font_size", C::Fonts, "Fonts", "Font size",
          Choice(&[("9", "small"), ("10", "compact"), ("11", "normal"), ("12", "large"), ("14", "larger"), ("16", "huge")]),
          "11", &[A::GenTheme], "Text & Fonts › Fonts › size; Accessibility", "Terminal, launcher, bar and notification text.").effect(Effect::NewWindows),
        s("ui_font", C::Fonts, "Fonts", "Interface font (GTK apps)", Dyn(Source::Fonts), "", &[A::Gtk],
          "Text & Fonts › Fonts › General", "The font GTK apps use for menus and labels.").effect(Effect::NewWindows),
        s("ui_font_size", C::Fonts, "Fonts", "Interface font size", Int { min: 6, max: 32 }, "", &[A::Gtk],
          "Text & Fonts › Fonts › General (size)", "Point size for the interface font.").effect(Effect::NewWindows),
        s("font_sans", C::Fonts, "Families", "Default sans-serif family", Dyn(Source::Fonts), "", &[A::Fontconfig],
          "Text & Fonts › Fonts", "What apps get when they ask for 'sans-serif'.").effect(Effect::NewWindows),
        s("font_serif", C::Fonts, "Families", "Default serif family", Dyn(Source::Fonts), "", &[A::Fontconfig],
          "Text & Fonts › Fonts", "What apps get when they ask for 'serif'.").effect(Effect::NewWindows),
        s("font_mono", C::Fonts, "Families", "Default monospace family", Dyn(Source::Fonts), "", &[A::Fontconfig],
          "Text & Fonts › Fonts › Fixed width", "What apps get when they ask for 'monospace'.").effect(Effect::NewWindows),
        s("font_antialias", C::Fonts, "Rendering", "Anti-aliasing", Choice(ON_OFF), "", &[A::Fontconfig],
          "Text & Fonts › Fonts › Anti-Aliasing", "Smooth font edges.").effect(Effect::NewWindows),
        s("font_hinting", C::Fonts, "Rendering", "Hinting",
          Choice(&[("none", "none"), ("slight", "slight"), ("medium", "medium"), ("full", "full")]), "", &[A::Fontconfig],
          "Text & Fonts › Fonts › Hinting style", "Snap glyphs to the pixel grid.").effect(Effect::NewWindows),
        s("font_subpixel", C::Fonts, "Rendering", "Sub-pixel rendering",
          Choice(&[("none", "none (greyscale)"), ("rgb", "RGB"), ("bgr", "BGR"), ("vrgb", "vertical RGB"), ("vbgr", "vertical BGR")]),
          "", &[A::Fontconfig], "Text & Fonts › Fonts › Sub-pixel rendering", "Colour fringes that sharpen text on LCD panels.").effect(Effect::NewWindows),
        // ------------------------------------------------------------ windows
        s("gaps", C::Windows, "Layout", "Gaps between windows",
          Choice(&[("0", "none"), ("4", "small"), ("8", "medium"), ("14", "large"), ("22", "huge")]), "8", &[A::Sway],
          "Window Management (no KDE equivalent: tiling gaps)", "Inner gap; the outer gap is half of it."),
        s("border", C::Windows, "Decorations", "Window borders",
          Choice(&[("0", "none"), ("1", "thin"), ("2", "normal"), ("3", "thick"), ("title", "title bars")]), "2", &[A::Sway],
          "Window Decorations › Border size / title bars", "Border width, or full title bars."),
        s("title_align", C::Windows, "Decorations", "Title alignment",
          Choice(&[("left", "left"), ("center", "centre"), ("right", "right")]), "", &[A::Sway],
          "Window Decorations › Title alignment", "Where the window title sits in title bars and tabs."),
        s("hide_edge_borders", C::Windows, "Decorations", "Hide borders at screen edges",
          Choice(&[("smart", "when only one window"), ("smart_no_gaps", "when one window and no gaps"), ("both", "always at edges"), ("none", "never")]),
          "smart", &[A::Sway], "Window Decorations › Border size: no side borders", ""),
        s("smart_gaps", C::Windows, "Layout", "No gaps with a single window", Choice(ON_OFF), "", &[A::Sway],
          "Window Management (tiling)", "A lone window fills the screen."),
        s("focus_follows_mouse", C::Windows, "Focus", "Focus follows the mouse",
          Choice(&[("yes", "yes"), ("no", "no, click to focus"), ("always", "always, even across screens")]), "yes", &[A::Sway],
          "Window Behavior › Focus › Window activation policy", ""),
        s("mouse_warping", C::Windows, "Focus", "Move the pointer with keyboard focus",
          Choice(&[("output", "to the other screen"), ("container", "to the focused window"), ("none", "never")]), "output", &[A::Sway],
          "Window Behavior › Focus (pointer follows focus)", ""),
        s("focus_on_activation", C::Windows, "Focus", "When an app asks for attention",
          Choice(&[("smart", "focus if on this workspace, else mark urgent"), ("urgent", "only mark it urgent"), ("focus", "always focus it"), ("none", "ignore")]),
          "", &[A::Sway], "Window Behavior › Focus stealing prevention", ""),
        s("focus_wrapping", C::Windows, "Focus", "Moving focus past the edge",
          Choice(&[("yes", "wraps around"), ("no", "stops"), ("workspace", "moves to the next screen"), ("force", "always wraps")]),
          "", &[A::Sway], "Window Behavior › Focus (wrap around)", ""),
        s("popup_during_fullscreen", C::Windows, "Focus", "Pop-ups during full screen",
          Choice(&[("smart", "show if from the full-screen app"), ("ignore", "never show"), ("leave_fullscreen", "leave full screen")]),
          "", &[A::Sway], "Window Behavior › Advanced (focus stealing during full screen)", ""),
        s("floating_modifier", C::Windows, "Moving windows", "Drag windows with",
          Choice(&[("Mod4 normal", "Super + left button (right resizes)"), ("Mod4 inverse", "Super + right button (left resizes)"),
                   ("Mod1 normal", "Alt + left button"), ("none", "nothing")]),
          "", &[A::Sway], "Window Behavior › Window Actions › Modifier key", ""),
        s("tiling_drag", C::Windows, "Moving windows", "Drag tiled windows by the title", Choice(&[("enable", "on"), ("disable", "off")]),
          "", &[A::Sway], "Window Behavior › Movement", ""),
        s("workspace_layout", C::Windows, "Layout", "New workspaces open as",
          Choice(&[("default", "tiles"), ("tabbed", "tabs"), ("stacking", "a stack")]), "default", &[A::Sway],
          "Window Behavior › Advanced › Placement (tiling layout)", ""),
        s("xwayland", C::Windows, "X11 apps", "Run X11 apps (Xwayland)",
          Choice(&[("enable", "on, when an app needs it"), ("force", "always running"), ("disable", "off")]), "", &[A::Sway],
          "Display & Monitor › Legacy X11 App Support", "Turning it off saves memory; X11-only apps stop opening.").effect(Effect::NextLogin),
        // ------------------------------------------------------------ workspaces
        s("workspace_auto_back_and_forth", C::Workspaces, "Workspaces", "Pressing the current workspace's key goes back", Choice(YES_NO), "",
          &[A::Sway], "Virtual Desktops › Navigation", "Super+3 twice returns to where you were."),
        s("gestures", C::Workspaces, "Workspaces", "Three-finger swipe switches workspaces", Choice(ON_OFF), "", &[A::Sway],
          "Touchpad › Gestures; Virtual Desktops › Switching", "Left and right on the touchpad.").needs(&[]).hw("touchpad"),
        // ------------------------------------------------------------ bar
        s("bar_position", C::Panel, "Bar", "Bar position", Choice(&[("top", "top"), ("bottom", "bottom")]), "top", &[A::Sway],
          "Panel › Position", ""),
        s("bar_background", C::Panel, "Bar", "Bar background", Choice(&[("opaque", "solid"), ("clear", "clear (wallpaper shows through)")]),
          "opaque", &[A::Sway], "Panel › Opacity", ""),
        s("bar_mode", C::Panel, "Bar", "Bar visibility",
          Choice(&[("dock", "always visible"), ("hide", "show while Super is held"), ("invisible", "hidden")]), "", &[A::Sway],
          "Panel › Visibility (auto-hide)", ""),
        s("bar_tray", C::Panel, "Bar", "Tray icons", Choice(ON_OFF), "", &[A::Sway], "System Tray settings", "Icons of apps that live in the tray."),
        s("bar_height", C::Panel, "Bar", "Bar height (pixels, 0 = automatic)", Int { min: 0, max: 80 }, "", &[A::Sway], "Panel › Height", ""),
        s("clock_format", C::Panel, "Widgets", "Clock format", Text(Rule::Clock), "%a %d %b  %H:%M", &[A::State],
          "Digital Clock widget › Time display; Region › Time (12/24h)", "strftime format, e.g. %H:%M or %I:%M %p."),
        s("bar_battery", C::Panel, "Widgets", "Battery in the bar", Choice(&[("on", "percentage"), ("off", "only when low")]), "on", &[A::State],
          "Battery and Brightness widget", "").hw("battery"),
        s("bar_cpu", C::Panel, "Widgets", "CPU load in the bar", Choice(&[("on", "show"), ("off", "hide")]), "on", &[A::State],
          "System Monitor widgets", ""),
        // ------------------------------------------------------------ displays
        s("nightlight", C::Displays, "Night light", "Night light", Choice(ON_OFF), "off", &[A::State],
          "Display & Monitor › Night Light › Activate", "Warmer colours in the evening (wlsunset).").needs(&["wlsunset"]),
        s("nl_temp", C::Displays, "Night light", "Night light warmth",
          Choice(&[("4500", "subtle"), ("3800", "warm"), ("3200", "warmer"), ("2700", "candle")]), "3800", &[A::State],
          "Night Light › Night colour temperature", "").needs(&["wlsunset"]),
        s("nl_schedule", C::Displays, "Night light", "Night light schedule (on-off)",
          Choice(&[("18:00-07:00", "18:00 to 07:00"), ("19:30-07:00", "19:30 to 07:00"), ("21:00-06:30", "21:00 to 06:30"), ("22:30-07:30", "22:30 to 07:30")]),
          "19:30-07:00", &[A::State], "Night Light › Custom times", "").needs(&["wlsunset"]),
        // ------------------------------------------------------------ keyboard
        s("kb_layout", C::Keyboard, "Layouts", "Layouts (comma separated)", Dyn(Source::KbLayouts), "us", &[A::Sway],
          "Keyboard › Layouts", "e.g. us,de. With two or more, the switch key below cycles them."),
        s("kb_variant", C::Keyboard, "Layouts", "Variant",
          Choice(&[("", "standard"), ("intl", "international (dead keys)"), ("altgr-intl", "international, AltGr dead keys"),
                   ("dvorak", "Dvorak"), ("colemak", "Colemak"), ("colemak_dh", "Colemak-DH"), ("nodeadkeys", "no dead keys")]),
          "", &[A::Sway], "Keyboard › Layouts › Variant", ""),
        s("kb_switch", C::Keyboard, "Layouts", "Switch layouts with",
          Choice(&[("grp:alt_shift_toggle", "Alt+Shift"), ("grp:ctrl_shift_toggle", "Ctrl+Shift"), ("grp:alts_toggle", "both Alt keys"),
                   ("grp:caps_toggle", "Caps Lock"), ("grp:win_space_toggle", "Super+Space")]),
          "grp:alt_shift_toggle", &[A::Sway], "Keyboard › Layouts › Shortcuts for switching layout", ""),
        s("kb_caps", C::Keyboard, "Keys", "Caps Lock key",
          Choice(&[("", "Caps Lock"), ("ctrl:nocaps", "another Ctrl"), ("caps:escape", "Escape"), ("caps:swapescape", "swap with Escape"),
                   ("caps:backspace", "Backspace"), ("caps:none", "nothing")]),
          "", &[A::Sway], "Keyboard › Key Bindings › Caps Lock behaviour", ""),
        s("kb_compose", C::Keyboard, "Keys", "Compose key",
          Choice(&[("", "none"), ("compose:ralt", "Right Alt"), ("compose:menu", "Menu key"), ("compose:rctrl", "Right Ctrl"), ("compose:caps", "Caps Lock")]),
          "", &[A::Sway], "Keyboard › Key Bindings › Position of Compose key", "é = Compose ' e"),
        s("repeat_rate", C::Keyboard, "Repeat", "Key repeat speed",
          Choice(&[("25", "slow"), ("40", "normal"), ("55", "fast"), ("70", "very fast")]), "40", &[A::Sway],
          "Keyboard › Key Repeat › Rate", ""),
        s("repeat_delay", C::Keyboard, "Repeat", "Key repeat delay",
          Choice(&[("180", "short"), ("250", "normal"), ("400", "long"), ("600", "very long")]), "250", &[A::Sway],
          "Keyboard › Key Repeat › Delay", ""),
        s("numlock", C::Keyboard, "Keys", "Num Lock at start", Choice(&[("enabled", "on"), ("disabled", "off")]), "disabled", &[A::Sway],
          "Keyboard › NumLock on Plasma Startup", ""),
        // ------------------------------------------------------------ pointer
        s("mouse_speed", C::Pointer, "Mouse", "Mouse speed", Choice(SPEEDS), "0", &[A::Sway], "Mouse › Pointer speed", "").hw("mouse"),
        s("mouse_accel", C::Pointer, "Mouse", "Mouse acceleration",
          Choice(&[("adaptive", "on (faster moves go further)"), ("flat", "off (1:1)")]), "adaptive", &[A::Sway],
          "Mouse › Pointer acceleration", "").hw("mouse"),
        s("mouse_natural", C::Pointer, "Mouse", "Mouse wheel direction",
          Choice(&[("disabled", "classic"), ("enabled", "natural (content follows the wheel)")]), "disabled", &[A::Sway],
          "Mouse › Invert scroll direction", "").hw("mouse"),
        s("mouse_left_handed", C::Pointer, "Mouse", "Left-handed mouse", Choice(ENABLED), "", &[A::Sway], "Mouse › Left handed mode", "").hw("mouse"),
        s("mouse_middle_emulation", C::Pointer, "Mouse", "Left+right press is a middle click", Choice(ENABLED), "", &[A::Sway],
          "Mouse › Press left and right buttons for middle-click", "").hw("mouse"),
        s("mouse_scroll_factor", C::Pointer, "Mouse", "Mouse wheel speed",
          Choice(&[("0.5", "slow"), ("1", "normal"), ("1.5", "fast"), ("2", "very fast"), ("3", "fastest")]), "", &[A::Sway],
          "Mouse › Scrolling speed", "").hw("mouse"),
        s("touchpad", C::Pointer, "Touchpad", "Touchpad",
          Choice(&[("enabled", "on"), ("disabled_on_external_mouse", "off while a mouse is plugged in"), ("disabled", "off")]), "enabled",
          &[A::Sway], "Touchpad › Device enabled; Disable when mouse is plugged in", "").hw("touchpad"),
        s("touchpad_speed", C::Pointer, "Touchpad", "Touchpad speed", Choice(SPEEDS), "0", &[A::Sway], "Touchpad › Pointer speed", "").hw("touchpad"),
        s("natural_scroll", C::Pointer, "Touchpad", "Touchpad scrolling",
          Choice(&[("enabled", "natural (like a phone)"), ("disabled", "classic")]), "enabled", &[A::Sway], "Touchpad › Invert scroll direction", "").hw("touchpad"),
        s("tap", C::Pointer, "Touchpad", "Tap to click", Choice(ENABLED), "enabled", &[A::Sway], "Touchpad › Tapping › Tap-to-click", "").hw("touchpad"),
        s("tap_button_map", C::Pointer, "Touchpad", "Two- and three-finger taps",
          Choice(&[("lrm", "two = right, three = middle"), ("lmr", "two = middle, three = right")]), "", &[A::Sway],
          "Touchpad › Two-finger tap", "").hw("touchpad"),
        s("drag", C::Pointer, "Touchpad", "Tap and drag", Choice(ENABLED), "", &[A::Sway], "Touchpad › Tap-and-drag", "").hw("touchpad"),
        s("drag_lock", C::Pointer, "Touchpad", "Drag lock (lift without dropping)", Choice(ENABLED), "", &[A::Sway],
          "Touchpad › Tap-and-drag lock", "").hw("touchpad"),
        s("scroll_factor", C::Pointer, "Touchpad", "Touchpad scroll speed",
          Choice(&[("0.4", "slow"), ("0.7", "calm"), ("1", "normal"), ("1.5", "fast"), ("2", "very fast")]), "1", &[A::Sway],
          "Touchpad › Scrolling speed", "").hw("touchpad"),
        s("scroll_method", C::Pointer, "Touchpad", "Scroll with",
          Choice(&[("two_finger", "two fingers"), ("edge", "the right edge"), ("on_button_down", "a held button"), ("none", "nothing")]),
          "", &[A::Sway], "Touchpad › Scrolling › Two fingers / Touchpad edges", "").hw("touchpad"),
        s("click_method", C::Pointer, "Touchpad", "Right click on the touchpad",
          Choice(&[("clickfinger", "two-finger click"), ("button_areas", "bottom-right corner")]), "clickfinger", &[A::Sway],
          "Touchpad › Right-click › Press anywhere with two fingers / bottom right", "").hw("touchpad"),
        s("dwt", C::Pointer, "Touchpad", "Ignore the touchpad while typing", Choice(ENABLED), "enabled", &[A::Sway],
          "Touchpad › Disable while typing", "").hw("touchpad"),
        s("touchpad_left_handed", C::Pointer, "Touchpad", "Left-handed touchpad", Choice(ENABLED), "", &[A::Sway], "Touchpad › Left handed mode", "").hw("touchpad"),
        s("touchpad_middle_emulation", C::Pointer, "Touchpad", "Two-button press is a middle click", Choice(ENABLED), "", &[A::Sway],
          "Touchpad › Middle-click emulation", "").hw("touchpad"),
        s("touchscreen", C::Pointer, "Touchscreen", "Touchscreen", Choice(ENABLED), "enabled", &[A::Sway], "Touchscreen › Enabled", "").hw("touchscreen"),
        s("touchscreen_output", C::Pointer, "Touchscreen", "Touchscreen belongs to screen", Text(Rule::OutputName), "", &[A::Sway],
          "Touchscreen › Target display", "Output name, e.g. eDP-1.").machine().hw("touchscreen"),
        s("tablet_output", C::Pointer, "Drawing tablet", "Tablet maps to screen", Text(Rule::OutputName), "", &[A::Sway],
          "Drawing Tablet › Map to screen", "Output name, e.g. DP-1. Empty = all screens.").machine().hw("tablet"),
        s("tablet_mode", C::Pointer, "Drawing tablet", "Pen mode", Choice(&[("absolute", "absolute (like paper)"), ("relative", "relative (like a mouse)")]),
          "", &[A::Sway], "Drawing Tablet › Pen mode", "").hw("tablet"),
        // ------------------------------------------------------------ accessibility
        s("reduce_motion", C::Accessibility, "Seeing", "Reduce motion (no animations)", Choice(ON_OFF), "", &[A::Gtk],
          "General Behavior › Animation speed; Accessibility", "Turns off GTK animations. Sway itself never animates.").effect(Effect::NewWindows),
        s("text_scale", C::Accessibility, "Seeing", "Text scaling in apps", Choice(SCALE), "", &[A::Gtk],
          "Accessibility / Fonts › Force font DPI", "GTK apps scale their text; Rayconfig's own text uses Font size.").effect(Effect::NewWindows),
        s("hide_cursor", C::Accessibility, "Pointer", "Hide the pointer when idle",
          Choice(&[("0", "never"), ("3000", "after 3 seconds"), ("10000", "after 10 seconds"), ("when-typing", "while typing")]), "",
          &[A::Sway], "Accessibility › Mouse (hide cursor)", ""),
        s("screen_reader", C::Accessibility, "Screen reader", "Screen reader (Orca)", Choice(ON_OFF), "", &[A::Sway],
          "Accessibility › Screen Reader", "Starts Orca with the session and turns on app accessibility.").needs(&["orca"]).effect(Effect::NextLogin),
        // ------------------------------------------------------------ sound
        s("vol_step", C::Sound, "Volume", "Volume keys step (%)", Int { min: 1, max: 20 }, "5", &[A::State],
          "Audio › Configure Volume Controls › Volume change step", ""),
        s("vol_max", C::Sound, "Volume", "Maximum volume",
          Choice(&[("100", "100%"), ("125", "125%"), ("150", "150% (may distort)")]), "100", &[A::State],
          "Audio › Raise maximum volume", ""),
        s("audio_autoswitch", C::Sound, "Devices", "Switch to a device when it is plugged in", Choice(ON_OFF), "", &[A::Pipewire],
          "Audio › Configure › Automatically switch all running streams", "Headphones, USB and Bluetooth audio take over when they appear.").needs(&["pipewire-pulse"]).effect(Effect::NextLogin),
        s("event_sounds", C::Sound, "Sounds", "Event sounds in apps", Choice(ON_OFF), "", &[A::Gtk],
          "Colors & Themes › System Sounds (on/off)", "Clicks and alerts in GTK apps (needs a sound theme).").effect(Effect::NewWindows),
        s("sound_theme", C::Sound, "Sounds", "Sound theme", Dyn(Source::SoundThemes), "", &[A::Gtk],
          "Colors & Themes › System Sounds", "").effect(Effect::NewWindows),
        // ------------------------------------------------------------ power
        s("power_profile", C::Power, "Performance", "Power profile", Dyn(Source::PowerProfiles), "", &[A::PowerProfile],
          "Power Management › Energy Saving › Switch to power profile", "").machine().needs(&["powerprofilesctl"]),
        s("idle_suspend", C::Power, "Energy saving", "Sleep when idle for",
          Choice(&[("0", "never"), ("900", "15 minutes"), ("1800", "30 minutes"), ("3600", "1 hour")]), "0", &[A::State],
          "Power Management › Energy Saving › Suspend session", "").needs(&["swayidle"]),
        s("lid_action", C::Power, "Buttons & lid", "Closing the lid on battery", Choice(LID), "", &[A::Logind],
          "Power Management › When laptop lid closed", "").machine().admin().hw("lid"),
        s("lid_action_ac", C::Power, "Buttons & lid", "Closing the lid while charging", Choice(LID), "", &[A::Logind],
          "Power Management › When laptop lid closed (AC profile)", "").machine().admin().hw("lid"),
        s("lid_action_docked", C::Power, "Buttons & lid", "Closing the lid with another screen", Choice(LID), "", &[A::Logind],
          "Power Management › Even when an external monitor is connected", "").machine().admin().hw("lid"),
        s("power_key", C::Power, "Buttons & lid", "Pressing the power button", Choice(LID), "", &[A::Logind],
          "Power Management › When power button pressed", "").machine().admin(),
        s("battery_warn", C::Power, "Battery", "Warn at battery level (%)", Int { min: 3, max: 40 }, "10", &[A::State],
          "Power Management › Advanced › Low battery level", "").hw("battery"),
        s("charge_limit", C::Power, "Battery", "Stop charging at (%)", Int { min: 50, max: 100 }, "", &[A::Battery],
          "Power Management › Battery Charge Limit", "Keeps a laptop battery healthier when it is mostly plugged in.").machine().admin().hw("battery with charge_control_end_threshold"),
        // ------------------------------------------------------------ idle & lock
        s("idle_saver", C::Locking, "Idle", "Screensaver after",
          Choice(&[("120", "2 minutes"), ("240", "4 minutes"), ("600", "10 minutes"), ("0", "never")]), "240", &[A::State],
          "Screen Locking (no Plasma screensaver; Rayconfig's sun)", "").needs(&["swayidle"]),
        s("screensaver", C::Locking, "Idle", "Screensaver", Choice(ON_OFF), "on", &[A::State], "", "").needs(&["swayidle"]),
        s("saver_text", C::Locking, "Idle", "Screensaver text", Text(Rule::Line), "", &[A::State], "", "Empty = rayconfig."),
        s("idle_lock", C::Locking, "Lock", "Lock after",
          Choice(&[("180", "3 minutes"), ("300", "5 minutes"), ("600", "10 minutes"), ("1800", "30 minutes"), ("0", "never")]), "300", &[A::State],
          "Screen Locking › Lock screen automatically", "").needs(&["swayidle"]),
        s("idle_off", C::Locking, "Idle", "Screen off after",
          Choice(&[("300", "5 minutes"), ("600", "10 minutes"), ("1200", "20 minutes"), ("0", "never")]), "600", &[A::State],
          "Power Management › Turn off screen", "").needs(&["swayidle"]),
        s("lock_before_sleep", C::Locking, "Lock", "Lock before sleeping", Choice(ON_OFF), "on", &[A::State],
          "Screen Locking › Lock after waking from sleep", "").needs(&["swayidle"]),
        // ------------------------------------------------------------ notifications
        s("notify_anchor", C::Notifications, "Pop-ups", "Pop-up position",
          Choice(&[("top-right", "top right"), ("top-center", "top centre"), ("top-left", "top left"), ("bottom-right", "bottom right"),
                   ("bottom-center", "bottom centre"), ("bottom-left", "bottom left")]),
          "top-right", &[A::GenTheme], "Notifications › Popup › Location", ""),
        s("notify_timeout", C::Notifications, "Pop-ups", "Hide pop-ups after",
          Choice(&[("3000", "3 seconds"), ("6000", "6 seconds"), ("10000", "10 seconds"), ("0", "never")]), "6000", &[A::GenTheme],
          "Notifications › Popup › Hide after", ""),
        s("notify_max", C::Notifications, "Pop-ups", "Most pop-ups at once", Int { min: 1, max: 10 }, "4", &[A::GenTheme],
          "Notifications (popup stacking)", ""),
        s("notify_critical", C::Notifications, "Pop-ups", "Critical notifications",
          Choice(&[("0", "stay until dismissed"), ("15000", "hide after 15 seconds")]), "0", &[A::GenTheme],
          "Notifications › Critical notifications", ""),
        // ------------------------------------------------------------ apps
        s("editor", C::Apps, "Default apps", "Editor",
          Choice(&[("env NVIM_APPNAME=solarvim nvim", "solarvim"), ("nvim", "neovim"), ("helix", "helix"), ("vim", "vim"), ("nano", "nano"), ("emacs -nw", "emacs")]),
          "", &[A::Env, A::State], "Default Applications › Text editor ($EDITOR)", "For shells, muhfm, git and ray edit.").effect(Effect::NextLogin),
        s("default_browser", C::Apps, "Default apps", "Web browser", Text(Rule::DesktopId), "", &[A::Mime],
          "Default Applications › Web browser", "A .desktop id, e.g. firefox.desktop."),
        s("default_mail", C::Apps, "Default apps", "Email client", Text(Rule::DesktopId), "", &[A::Mime], "Default Applications › Email client", ""),
        s("default_files", C::Apps, "Default apps", "File manager", Text(Rule::DesktopId), "", &[A::Mime], "Default Applications › File manager", "Rayconfig ships muhfm.desktop."),
        s("default_text", C::Apps, "Default apps", "Text files", Text(Rule::DesktopId), "", &[A::Mime], "Default Applications › Text editor", ""),
        s("default_image", C::Apps, "Default apps", "Images", Text(Rule::DesktopId), "", &[A::Mime], "Default Applications › Image viewer", ""),
        s("default_video", C::Apps, "Default apps", "Video", Text(Rule::DesktopId), "", &[A::Mime], "Default Applications › Video player", ""),
        s("default_audio", C::Apps, "Default apps", "Music", Text(Rule::DesktopId), "", &[A::Mime], "Default Applications › Music player", ""),
        s("default_pdf", C::Apps, "Default apps", "PDF and e-books", Text(Rule::DesktopId), "", &[A::Mime], "Default Applications › PDF viewer", ""),
        s("default_terminal", C::Apps, "Default apps", "Terminal", Text(Rule::DesktopId), "", &[A::Mime, A::Sway],
          "Default Applications › Terminal emulator", "Super+Enter and apps that open a terminal. Rayconfig's own pop-ups stay in foot."),
        s("dir_desktop", C::Apps, "Folders", "Desktop folder", Text(Rule::RelDir), "", &[A::UserDirs], "Locations (XDG user dirs)", "Relative to home, e.g. Desktop."),
        s("dir_documents", C::Apps, "Folders", "Documents folder", Text(Rule::RelDir), "", &[A::UserDirs], "Locations", ""),
        s("dir_downloads", C::Apps, "Folders", "Downloads folder", Text(Rule::RelDir), "", &[A::UserDirs], "Locations", ""),
        s("dir_music", C::Apps, "Folders", "Music folder", Text(Rule::RelDir), "", &[A::UserDirs], "Locations", ""),
        s("dir_pictures", C::Apps, "Folders", "Pictures folder", Text(Rule::RelDir), "", &[A::UserDirs], "Locations", ""),
        s("dir_videos", C::Apps, "Folders", "Videos folder", Text(Rule::RelDir), "", &[A::UserDirs], "Locations", ""),
        s("dir_templates", C::Apps, "Folders", "Templates folder", Text(Rule::RelDir), "", &[A::UserDirs], "Locations", ""),
        s("dir_public", C::Apps, "Folders", "Public folder", Text(Rule::RelDir), "", &[A::UserDirs], "Locations", ""),
        // ------------------------------------------------------------ behaviour & privacy
        s("double_click_ms", C::Behavior, "Clicking", "Double-click speed (ms)", Int { min: 100, max: 1000 }, "", &[A::Gtk],
          "General Behavior / Mouse › Double-click interval", "").effect(Effect::NewWindows),
        s("scrollbar_click", C::Behavior, "Clicking", "Clicking in a scroll bar",
          Choice(&[("jump", "jumps to the spot"), ("page", "scrolls one page")]), "", &[A::Gtk],
          "General Behavior › Clicking in scrollbar track", "").effect(Effect::NewWindows),
        s("cursor_blink", C::Behavior, "Typing", "Blinking text cursor", Choice(ON_OFF), "", &[A::Gtk], "Application Style / Accessibility (cursor blink)", "").effect(Effect::NewWindows),
        s("clip_max", C::Behavior, "Clipboard", "Clipboard history size", Int { min: 0, max: 5000 }, "750", &[A::State],
          "Clipboard › History size", "0 keeps no history.").needs(&["cliphist"]).effect(Effect::NextLogin),
        s("automount", C::Behavior, "Removable drives", "Mount USB drives and discs when plugged in", Choice(ON_OFF), "off", &[A::State],
          "Removable Storage › Device Actions, Automount",
          "udiskie mounts them under /run/media as you, with a notification; muhfm and Super+E show them.").needs(&["udiskie"]),
        s("recent_files", C::Behavior, "Privacy", "Remember recently opened files", Choice(ON_OFF), "", &[A::Gtk],
          "Recent Files › Remember opened documents", "").effect(Effect::NewWindows),
        s("recent_days", C::Behavior, "Privacy", "Forget recent files after (days, -1 = never)", Int { min: -1, max: 365 }, "", &[A::Gtk],
          "Recent Files › Keep history", "").effect(Effect::NewWindows),
        // ------------------------------------------------------------ region
        s("lang", C::Region, "Language", "Language (your account)", Dyn(Source::Locales), "", &[A::Locale],
          "Region & Language › Language", "Installed locales only. Your account only; no administrator needed.").effect(Effect::NextLogin),
        s("language_list", C::Region, "Language", "Fallback languages", Text(Rule::LocaleList), "", &[A::Locale],
          "Region & Language › Language (fallback order)", "e.g. en_GB:fr").effect(Effect::NextLogin),
        s("lc_time", C::Region, "Formats", "Dates and times", Dyn(Source::Locales), "", &[A::Locale], "Region & Language › Time", "").effect(Effect::NextLogin),
        s("lc_numeric", C::Region, "Formats", "Numbers", Dyn(Source::Locales), "", &[A::Locale], "Region & Language › Numbers", "").effect(Effect::NextLogin),
        s("lc_monetary", C::Region, "Formats", "Currency", Dyn(Source::Locales), "", &[A::Locale], "Region & Language › Currency", "").effect(Effect::NextLogin),
        s("lc_measurement", C::Region, "Formats", "Measurement units", Dyn(Source::Locales), "", &[A::Locale], "Region & Language › Measurement units", "").effect(Effect::NextLogin),
        s("lc_paper", C::Region, "Formats", "Paper size", Dyn(Source::Locales), "", &[A::Locale], "Region & Language › Paper size", "").effect(Effect::NextLogin),
        s("lc_collate", C::Region, "Formats", "Sort order", Dyn(Source::Locales), "", &[A::Locale], "Region & Language (collation)", "").effect(Effect::NextLogin),
        s("system_locale", C::Region, "System", "System language (login screen, services)", Dyn(Source::Locales), "", &[A::System],
          "Region & Language › Apply Plasma settings to Login Screen", "Writes /etc/locale.conf and generates the locale.").machine().admin().effect(Effect::Reboot),
        s("timezone", C::Region, "Date & time", "Time zone", Dyn(Source::Timezones), "", &[A::System],
          "Date & Time › Time Zone", "").machine().admin(),
        s("ntp", C::Region, "Date & time", "Set the time automatically", Choice(ON_OFF), "", &[A::Ntp],
          "Date & Time › Set date and time automatically", "").machine().admin().needs(&["timedatectl"]),
        // ------------------------------------------------------------ network
        s("hostname", C::Network, "This computer", "Computer name", Text(Rule::Hostname), "", &[A::System],
          "About this System / Network (hostname)", "").machine().admin(),
        s("dns", C::Network, "DNS", "DNS servers (empty = from the network)", Text(Rule::Dns), "", &[A::NetMgr],
          "Wi-Fi & Networking › IPv4 › DNS servers", "e.g. 1.1.1.1,1.0.0.1 or 9.9.9.9. Applies to every connection.").admin().needs(&["NetworkManager"]),
        s("wifi_mac", C::Network, "Privacy", "Wi-Fi hardware address",
          Choice(&[("random", "random for every connection"), ("stable", "stable per network"), ("permanent", "the real one")]), "",
          &[A::NetMgr], "Wi-Fi & Networking › Wi-Fi › Cloned MAC address (randomise)", "").admin().needs(&["NetworkManager"]),
        s("wifi_powersave", C::Network, "Wi-Fi", "Wi-Fi power saving", Choice(ON_OFF), "", &[A::NetMgr],
          "Wi-Fi & Networking (power saving)", "Off fixes lag on some cards.").machine().admin().needs(&["NetworkManager"]).hw("wifi"),
        s("proxy_http", C::Network, "Proxy", "HTTP proxy", Text(Rule::Url), "", &[A::Env], "Proxy › HTTP proxy", "http://host:port").effect(Effect::NextLogin),
        s("proxy_https", C::Network, "Proxy", "HTTPS proxy", Text(Rule::Url), "", &[A::Env], "Proxy › SSL proxy", "").effect(Effect::NextLogin),
        s("no_proxy", C::Network, "Proxy", "No proxy for", Text(Rule::HostList), "", &[A::Env], "Proxy › Exceptions", "localhost,.lan").effect(Effect::NextLogin),
        // ------------------------------------------------------------ bluetooth
        s("bt_service", C::Bluetooth, "Bluetooth", "Bluetooth service", Choice(ENABLED), "", &[A::BtService],
          "Bluetooth › Enabled", "").machine().admin().needs(&["bluetoothctl"]).hw("bluetooth adapter"),
        s("bt_auto_enable", C::Bluetooth, "Bluetooth", "Turn the adapter on at start", Choice(ON_OFF), "", &[A::Bluez],
          "Bluetooth › When logging in: enable Bluetooth", "").machine().admin().needs(&["bluetoothctl"]).hw("bluetooth adapter").effect(Effect::Reboot),
        s("bt_name", C::Bluetooth, "Bluetooth", "Name other devices see", Text(Rule::Line), "", &[A::Bluez],
          "Bluetooth › Adapter name", "Empty = the computer name.").machine().admin().needs(&["bluetoothctl"]).hw("bluetooth adapter").effect(Effect::Reboot),
        s("bt_discoverable_timeout", C::Bluetooth, "Bluetooth", "Stay discoverable for (seconds, 0 = until turned off)",
          Int { min: 0, max: 3600 }, "", &[A::Bluez], "Bluetooth › Discoverable", "").machine().admin().needs(&["bluetoothctl"]).hw("bluetooth adapter").effect(Effect::Reboot),
        // ------------------------------------------------------------ users
        s("git_name", C::Users, "Identity", "Name for git commits", Text(Rule::Line), "", &[A::Git], "Users › Name (used by git)", "").needs(&["git"]),
        s("git_email", C::Users, "Identity", "Email for git commits", Text(Rule::Email), "", &[A::Git], "Users › Email (used by git)", "").needs(&["git"]),
        s("autologin", C::Users, "Login", "Log in automatically on tty1", Choice(ON_OFF), "", &[A::System],
          "Users › Automatic login; Login Screen (SDDM) › Auto-login", "Disk encryption, if any, still asks first.").machine().admin().effect(Effect::Reboot),
    ]
}

macro_rules! fam {
    ($prefix:expr, $cat:expr, $page:expr, $title:expr, $kh:expr, $vh:expr, $ad:expr, $kde:expr, $help:expr) => {
        Family {
            prefix: $prefix,
            cat: $cat,
            page: $page,
            title: $title,
            help: $help,
            key_help: $kh,
            value_help: $vh,
            scope: Scope::Portable,
            privilege: Priv::User,
            adapters: $ad,
            kde: $kde,
            effect: Effect::Now,
            requires: &[],
            hardware: "",
        }
    };
}

pub fn families() -> &'static [Family] {
    static F: OnceLock<Vec<Family>> = OnceLock::new();
    F.get_or_init(|| {
        let mut out = vec![
            fam!("output_", C::Displays, "Screens", "Screen", "NAME__property (scale, mode, position, transform, adaptive_sync, subpixel, scale_filter, max_render_time, allow_tearing, state)",
                 "value for that property", &[A::Sway], "Display Configuration (resolution, refresh, scale, orientation, position, adaptive sync, enable)",
                 "Per screen, named by sway (eDP-1, DP-2…)."),
            fam!("ws_output_", C::Workspaces, "Workspaces", "Workspace on screen", "workspace number 1–10", "output name, e.g. DP-1",
                 &[A::Sway], "Virtual Desktops (per screen)", "Pins a workspace to a screen."),
            fam!("bind_", C::Shortcuts, "Custom shortcuts", "Shortcut", "keys, e.g. $mod+b or Ctrl+Alt+t", "a sway command (exec firefox), or none to remove a default",
                 &[A::Sway], "Shortcuts › Global shortcuts; Custom Shortcuts",
                 "Your own keys, and remapping or removing Rayconfig's defaults."),
            fam!("rule_", C::Windows, "Window rules", "Window rule", "a short name", "criteria|commands, e.g. app_id=\"pavucontrol\"|floating enable",
                 &[A::Sway], "Window Management › Window Rules", "Per-app size, floating, workspace, opacity, borders."),
            fam!("autostart_", C::Startup, "Autostart", "Start with the session", "a short name", "a command, e.g. nm-applet --indicator",
                 &[A::Sway], "Startup & Shutdown › Autostart (applications and login scripts)", "Runs once when sway starts."),
            fam!("service_", C::Startup, "Background services", "User service", "unit, e.g. ssh-agent.service", "enabled or disabled",
                 &[A::Services], "Startup & Shutdown › Background Services", "systemd --user units for your account."),
            fam!("assoc_", C::Apps, "File associations", "Open files of type", "a MIME type, e.g. image/png or x-scheme-handler/magnet",
                 "a .desktop id, e.g. imv.desktop", &[A::Mime], "File Associations", "Overrides for single file types."),
        ];
        for f in out.iter_mut() {
            if f.prefix == "output_" || f.prefix == "ws_output_" {
                f.scope = Scope::Machine;
                f.hardware = "screens";
            }
        }
        out
    })
}

pub fn lookup(key: &str) -> Option<Def<'static>> {
    if let Some(s) = settings().iter().find(|s| s.key == key) {
        return Some(Def::One(s));
    }
    families()
        .iter()
        .find(|f| key.len() > f.prefix.len() && key.starts_with(f.prefix))
        .map(|f| Def::Many(f, key[f.prefix.len()..].to_string()))
}

pub const OUTPUT_PROPS: &[&str] = &[
    "scale",
    "mode",
    "position",
    "transform",
    "adaptive_sync",
    "subpixel",
    "scale_filter",
    "max_render_time",
    "allow_tearing",
    "state",
];

/// Check a value before it is staged. Errors are plain sentences.
pub fn validate(key: &str, value: &str, env: &Env) -> Result<(), String> {
    if value.contains('\n') || value.contains('\r') || value.chars().any(|c| c.is_control() && c != '\t') {
        return Err("values are one line, without control characters".into());
    }
    if key.contains(char::is_whitespace) || key.contains('=') || key.starts_with('-') || key.starts_with('#') {
        return Err(format!("not a valid key: {:?}", key));
    }
    match lookup(key) {
        None => Err(format!("unknown setting: {} (try: rayconfig search WORD)", key)),
        Some(Def::One(s)) => {
            if value.is_empty() {
                return Ok(()); // empty = back to default / unmanaged
            }
            check_kind(&s.kind, value, env)
        }
        Some(Def::Many(f, rest)) => check_family(f, &rest, value),
    }
}

fn check_kind(kind: &Kind, value: &str, env: &Env) -> Result<(), String> {
    match kind {
        Kind::Choice(opts) => {
            if opts.iter().any(|(v, _)| *v == value) {
                Ok(())
            } else {
                Err(format!(
                    "choose one of: {}",
                    opts.iter()
                        .map(|(v, l)| if v.is_empty() { format!("\"\" ({})", l) } else { v.to_string() })
                        .collect::<Vec<_>>()
                        .join(", ")
                ))
            }
        }
        Kind::Int { min, max } => match value.parse::<i64>() {
            Ok(n) if n >= *min && n <= *max => Ok(()),
            _ => Err(format!("a whole number from {} to {}", min, max)),
        },
        Kind::Text(rule) => check_rule(*rule, value),
        Kind::Dyn(src) => {
            let list = crate::dynsrc::list(*src, env);
            match src {
                Source::KbLayouts => {
                    for l in value.split(',') {
                        if !ok_chars(l, "_-()") || l.is_empty() {
                            return Err(format!("not a layout: {:?}", l));
                        }
                    }
                    Ok(())
                }
                Source::Locales => {
                    check_locale(value)?;
                    if !list.is_empty() && !list.iter().any(|l| l == value) {
                        return Err(format!("{} is not in /etc/locale.gen or /usr/share/i18n/SUPPORTED", value));
                    }
                    Ok(())
                }
                Source::Timezones => {
                    if value.contains("..") || !ok_chars(value, "/_+-") {
                        return Err("not a time zone".into());
                    }
                    if !list.is_empty() && !list.iter().any(|l| l == value) {
                        return Err(format!("no time zone {} in /usr/share/zoneinfo", value));
                    }
                    Ok(())
                }
                Source::Fonts => check_rule(Rule::Font, value),
                _ => {
                    if !ok_chars(value, " _.+-") {
                        return Err("letters, digits, space, . _ + - only".into());
                    }
                    if *src == Source::Themes && !list.is_empty() && !list.iter().any(|l| l == value) {
                        return Err(format!("no theme {} (have: {})", value, list.join(", ")));
                    }
                    Ok(())
                }
            }
        }
    }
}

fn ok_chars(v: &str, extra: &str) -> bool {
    v.chars().all(|c| c.is_ascii_alphanumeric() || extra.contains(c))
}

fn check_locale(v: &str) -> Result<(), String> {
    if v == "C.UTF-8" || v == "C" {
        return Ok(());
    }
    let ok = ok_chars(v, "_.@-") && v.chars().next().is_some_and(|c| c.is_ascii_lowercase());
    if ok {
        Ok(())
    } else {
        Err(format!("not a locale name: {:?} (e.g. en_GB.UTF-8)", v))
    }
}

fn is_ip(s: &str) -> bool {
    s.parse::<std::net::IpAddr>().is_ok()
}

pub fn check_rule(rule: Rule, v: &str) -> Result<(), String> {
    let ok = match rule {
        Rule::Line => v.len() <= 200,
        Rule::Font => v.len() <= 80 && ok_chars(v, " _.+-&"),
        Rule::Path => (v.starts_with('/') || v.starts_with("~/")) && !v.contains('"') && !v.contains("..") && v.len() < 4096,
        Rule::Command => v.len() <= 1000 && !v.trim().is_empty(),
        Rule::DesktopId => v.ends_with(".desktop") && ok_chars(v, "._-") && v.len() > 8,
        Rule::Hostname => v.len() <= 63 && ok_chars(v, "-") && !v.starts_with('-') && !v.ends_with('-'),
        Rule::Dns => v.split([',', ' ']).filter(|s| !s.is_empty()).all(is_ip),
        Rule::LocaleList => v.split(':').all(|l| !l.is_empty() && ok_chars(l, "_@")),
        Rule::Url => {
            (v.starts_with("http://") || v.starts_with("https://") || v.starts_with("socks5://"))
                && !v.contains(char::is_whitespace)
                && !v.contains(['"', '\'', '`', '$', '\\'])
        }
        Rule::HostList => ok_chars(v, ".,*-_:/"),
        Rule::Email => v.contains('@') && !v.contains(char::is_whitespace) && !v.contains(['"', '\'', '`', '$', '\\', '<', '>']),
        Rule::Clock => v.len() <= 60 && !v.contains(['"', '\\', '`', '$']),
        Rule::OutputName => ok_chars(v, "-_."),
        Rule::RelDir => !v.starts_with('/') && !v.contains("..") && !v.contains(['"', '$', '\\', '`']) && !v.is_empty(),
    };
    if ok {
        Ok(())
    } else {
        Err(match rule {
            Rule::Path => "an absolute path (or ~/…) without quotes or ..".into(),
            Rule::DesktopId => "a desktop id like firefox.desktop".into(),
            Rule::Hostname => "letters, digits and -, at most 63".into(),
            Rule::Dns => "IP addresses separated by commas".into(),
            Rule::Url => "a proxy URL like http://host:3128".into(),
            Rule::Email => "an email address".into(),
            Rule::OutputName => "an output name like eDP-1".into(),
            Rule::RelDir => "a folder inside your home, like Downloads".into(),
            Rule::Font => "a font family name".into(),
            _ => format!("not valid here: {:?}", v),
        })
    }
}

fn check_family(f: &Family, rest: &str, value: &str) -> Result<(), String> {
    let word = |s: &str| ok_chars(s, "_-.") && !s.is_empty();
    match f.prefix {
        "output_" => {
            let (name, prop) = rest.split_once("__").ok_or("key is output_NAME__property")?;
            if name.is_empty() || !(ok_chars(name, "-_.") || name == "*") {
                return Err(format!("not an output name: {:?}", name));
            }
            if !OUTPUT_PROPS.contains(&prop) {
                return Err(format!("unknown screen property {}; one of {}", prop, OUTPUT_PROPS.join(", ")));
            }
            check_output_value(prop, value)
        }
        "ws_output_" => {
            let n: u32 = rest.parse().map_err(|_| "workspace number 1–10")?;
            if !(1..=10).contains(&n) {
                return Err("workspace number 1–10".into());
            }
            check_rule(Rule::OutputName, value)
        }
        "bind_" => {
            if rest.is_empty() || !ok_chars(rest, "+$_-") {
                return Err("keys like $mod+b, Mod4+Shift+x or XF86AudioPlay".into());
            }
            check_rule(Rule::Command, value)
        }
        "rule_" => {
            if !word(rest) {
                return Err("rule names: letters, digits, _ - .".into());
            }
            let (crit, cmds) = value.split_once('|').ok_or("criteria|commands")?;
            if crit.trim().is_empty() || cmds.trim().is_empty() || crit.contains(['[', ']']) {
                return Err("criteria|commands, e.g. app_id=\"mpv\"|floating enable (no brackets)".into());
            }
            Ok(())
        }
        "autostart_" => {
            if !word(rest) {
                return Err("names: letters, digits, _ - .".into());
            }
            check_rule(Rule::Command, value)
        }
        "service_" => {
            let unit_ok = ok_chars(rest, "@._:-") && [".service", ".timer", ".socket", ".path"].iter().any(|s| rest.ends_with(s));
            if !unit_ok {
                return Err("a unit name like ssh-agent.service".into());
            }
            if value == "enabled" || value == "disabled" {
                Ok(())
            } else {
                Err("enabled or disabled".into())
            }
        }
        "assoc_" => {
            let (a, b) = rest.split_once('/').ok_or("a MIME type like image/png")?;
            if !word(a) || b.is_empty() || !ok_chars(b, "._+-") {
                return Err("a MIME type like image/png".into());
            }
            check_rule(Rule::DesktopId, value)
        }
        _ => Ok(()),
    }
}

fn check_output_value(prop: &str, v: &str) -> Result<(), String> {
    let num = |s: &str| s.parse::<f64>().is_ok();
    let ok = match prop {
        "scale" => v.parse::<f64>().is_ok_and(|x| (0.5..=4.0).contains(&x)),
        "mode" => {
            // WxH or WxH@RHz
            let (res, rate) = v.split_once('@').unwrap_or((v, ""));
            let res_ok = res
                .split_once('x')
                .is_some_and(|(w, h)| w.parse::<u32>().is_ok() && h.parse::<u32>().is_ok());
            res_ok && (rate.is_empty() || rate.strip_suffix("Hz").is_some_and(num))
        }
        "position" => {
            let p: Vec<&str> = v.split([' ', ',']).filter(|s| !s.is_empty()).collect();
            p.len() == 2 && p.iter().all(|s| s.parse::<i32>().is_ok())
        }
        "transform" => ["normal", "90", "180", "270", "flipped", "flipped-90", "flipped-180", "flipped-270"].contains(&v),
        "adaptive_sync" | "allow_tearing" => ["on", "off", "yes", "no"].contains(&v),
        "subpixel" => ["rgb", "bgr", "vrgb", "vbgr", "none"].contains(&v),
        "scale_filter" => ["linear", "nearest", "smart"].contains(&v),
        "max_render_time" => v == "off" || v.parse::<u32>().is_ok_and(|n| n <= 100),
        "state" => ["enable", "disable"].contains(&v),
        _ => false,
    };
    if ok {
        Ok(())
    } else {
        Err(format!("not a valid {} value: {:?}", prop, v))
    }
}

/// A warning for a valid value that will not do anything yet on this machine.
pub fn advisory(key: &str, value: &str, env: &Env) -> Option<String> {
    let Some(Def::One(s)) = lookup(key) else { return None };
    let Kind::Dyn(src) = s.kind else { return None };
    if value.is_empty() || matches!(src, Source::Themes | Source::KbLayouts | Source::Locales | Source::Timezones) {
        return None;
    }
    let list = crate::dynsrc::list(src, env);
    (!list.is_empty() && !list.iter().any(|l| l == value))
        .then(|| format!("{} is not installed here yet; it takes effect once it is", value))
}

/// The label shown for a value (choice label, or the value itself).
pub fn label_of(s: &Setting, v: &str) -> String {
    if let Kind::Choice(opts) = s.kind {
        if let Some((_, l)) = opts.iter().find(|(x, _)| *x == v) {
            return l.to_string();
        }
    }
    v.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env() -> Env {
        let mut e = Env::from_process();
        e.root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
        e
    }

    #[test]
    fn keys_are_unique_and_described() {
        let mut seen = std::collections::HashSet::new();
        for s in settings() {
            assert!(seen.insert(s.key), "duplicate key {}", s.key);
            assert!(!s.title.is_empty());
            assert!(!s.adapters.is_empty(), "{} has no adapter", s.key);
            assert!(
                families().iter().all(|f| !s.key.starts_with(f.prefix)),
                "{} collides with a family prefix",
                s.key
            );
            if !s.default.is_empty() {
                if let Kind::Choice(_) | Kind::Int { .. } = s.kind {
                    assert!(validate(s.key, s.default, &env()).is_ok(), "default of {} is invalid", s.key);
                }
            }
        }
    }

    #[test]
    fn validates() {
        let e = env();
        assert!(validate("gaps", "8", &e).is_ok());
        assert!(validate("gaps", "7", &e).is_err());
        assert!(validate("gaps", "8\nexec rm -rf ~", &e).is_err());
        assert!(validate("output_eDP-1__scale", "1.5", &e).is_ok());
        assert!(validate("output_eDP-1__scale", "x", &e).is_err());
        assert!(validate("output_eDP-1__nope", "1", &e).is_err());
        assert!(validate("output_HDMI-A-1__position", "1920 0", &e).is_ok());
        assert!(validate("bind_$mod+b", "exec firefox", &e).is_ok());
        assert!(validate("rule_mpv", "app_id=\"mpv\"|floating enable", &e).is_ok());
        assert!(validate("rule_mpv", "floating enable", &e).is_err());
        assert!(validate("assoc_image/png", "imv.desktop", &e).is_ok());
        assert!(validate("service_ssh-agent.service", "enabled", &e).is_ok());
        assert!(validate("hostname", "my-box", &e).is_ok());
        assert!(validate("hostname", "-bad", &e).is_err());
        assert!(validate("dns", "1.1.1.1,2606:4700:4700::1111", &e).is_ok());
        assert!(validate("dns", "1.1.1.1; rm", &e).is_err());
        assert!(validate("nosuchkey", "1", &e).is_err());
        assert!(validate("theme", "sunny", &e).is_ok());
        assert!(validate("theme", "nosuch", &e).is_err());
    }
}
