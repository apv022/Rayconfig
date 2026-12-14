//! The settings app in a terminal: categories on the left, settings on the
//! right, search with /, exact preview before apply. No toolkit: raw termios
//! and ANSI, coloured from the active Rayconfig palette (NO_COLOR respected).
//! The cursor always sits on the selected line, so screen readers that follow
//! the cursor read the selection; `rayconfig plain` is the line-mode fallback.

use crate::apply::{self, Opts};
use crate::dynsrc;
use crate::env::{which, Env};
use crate::schema::{self, Cat, Def, Family, Kind, Setting};
use crate::store;
use std::io::{self, Read, Write};
use std::process::{Command, Stdio};

extern "C" {
    fn isatty(fd: i32) -> i32;
    fn tcgetattr(fd: i32, t: *mut u8) -> i32;
    fn tcsetattr(fd: i32, act: i32, t: *const u8) -> i32;
    fn cfmakeraw(t: *mut u8);
    fn ioctl(fd: i32, req: u64, ...) -> i32;
    fn poll(fds: *mut PollFd, n: u64, timeout: i32) -> i32;
}

#[repr(C)]
struct PollFd {
    fd: i32,
    events: i16,
    revents: i16,
}

pub fn is_tty() -> bool {
    // SAFETY: isatty only inspects the descriptor.
    unsafe { isatty(0) == 1 && isatty(1) == 1 }
}

/// Why a setting cannot do anything here, if so.
pub fn unavailable(env: &Env, requires: &[&str], hardware: &str) -> Option<String> {
    for r in requires {
        if !which(r) {
            return Some(format!("{} is not installed", r));
        }
    }
    let devices = std::fs::read_to_string("/proc/bus/input/devices")
        .unwrap_or_default()
        .to_lowercase();
    let missing = match hardware {
        "" | "screens" | "mouse" => false,
        "touchpad" => !devices.is_empty() && !devices.contains("touchpad"),
        "touchscreen" => !devices.is_empty() && !devices.contains("touchscreen"),
        "tablet" => !devices.is_empty() && !(devices.contains("wacom") || devices.contains("tablet") || devices.contains("pen")),
        "battery" | "lid" => !env
            .sys
            .join("class/power_supply")
            .read_dir()
            .is_ok_and(|mut d| d.any(|e| e.is_ok_and(|e| e.file_name().to_string_lossy().starts_with("BAT")))),
        "battery with charge_control_end_threshold" => crate::plan::batteries(env).is_empty(),
        "bluetooth adapter" => !env.sys.join("class/bluetooth").read_dir().is_ok_and(|mut d| d.next().is_some()),
        "wifi" => !env
            .sys
            .join("class/net")
            .read_dir()
            .is_ok_and(|d| d.flatten().any(|e| e.path().join("wireless").exists())),
        _ => false,
    };
    missing.then(|| format!("no {} found", hardware))
}

// ------------------------------------------------------------------ terminal

struct Raw {
    saved: [u8; 128],
}

impl Raw {
    fn on() -> io::Result<Raw> {
        let mut saved = [0u8; 128];
        // SAFETY: the buffer is larger than struct termios on every Linux ABI.
        unsafe {
            if tcgetattr(0, saved.as_mut_ptr()) != 0 {
                return Err(io::Error::last_os_error());
            }
            let mut raw = saved;
            cfmakeraw(raw.as_mut_ptr());
            tcsetattr(0, 2, raw.as_ptr());
        }
        print!("\x1b[?1049h\x1b[?25l");
        Ok(Raw { saved })
    }
    fn off(&self) {
        print!("\x1b[0m\x1b[2J\x1b[H\x1b[?1049l\x1b[?25h");
        let _ = io::stdout().flush();
        // SAFETY: restoring the attributes read in on().
        unsafe {
            tcsetattr(0, 2, self.saved.as_ptr());
        }
    }
}

impl Drop for Raw {
    fn drop(&mut self) {
        self.off();
    }
}

fn size() -> (usize, usize) {
    let mut ws = [0u16; 4];
    // SAFETY: TIOCGWINSZ fills a struct winsize (four u16).
    let r = unsafe { ioctl(1, 0x5413, ws.as_mut_ptr()) };
    if r == 0 && ws[0] > 0 && ws[1] > 0 {
        (ws[1] as usize, ws[0] as usize)
    } else {
        (80, 24)
    }
}

#[derive(Debug, PartialEq)]
enum Key {
    Up,
    Down,
    Left,
    Right,
    PageUp,
    PageDown,
    Home,
    End,
    Enter,
    Esc,
    Tab,
    Back,
    Char(char),
}

fn ready(ms: i32) -> bool {
    let mut p = PollFd {
        fd: 0,
        events: 1,
        revents: 0,
    };
    // SAFETY: one valid pollfd.
    unsafe { poll(&mut p, 1, ms) > 0 }
}

fn read_key() -> io::Result<Key> {
    let mut b = [0u8; 1];
    let mut stdin = io::stdin();
    stdin.read_exact(&mut b)?;
    Ok(match b[0] {
        b'\r' | b'\n' => Key::Enter,
        b'\t' => Key::Tab,
        127 | 8 => Key::Back,
        27 => {
            if !ready(40) {
                return Ok(Key::Esc);
            }
            let mut s = [0u8; 1];
            stdin.read_exact(&mut s)?;
            if s[0] != b'[' && s[0] != b'O' {
                return Ok(Key::Esc);
            }
            let mut seq = Vec::new();
            loop {
                stdin.read_exact(&mut s)?;
                seq.push(s[0]);
                if s[0].is_ascii_alphabetic() || s[0] == b'~' || seq.len() > 6 {
                    break;
                }
            }
            match seq.as_slice() {
                b"A" => Key::Up,
                b"B" => Key::Down,
                b"C" => Key::Right,
                b"D" => Key::Left,
                b"H" | b"1~" => Key::Home,
                b"F" | b"4~" => Key::End,
                b"5~" => Key::PageUp,
                b"6~" => Key::PageDown,
                _ => Key::Esc,
            }
        }
        c if c < 32 => Key::Char((b'@' + c) as char).lower_ctrl(),
        c => {
            // UTF-8: read the continuation bytes
            let n = if c >= 0xF0 {
                3
            } else if c >= 0xE0 {
                2
            } else if c >= 0xC0 {
                1
            } else {
                0
            };
            let mut buf = vec![c];
            for _ in 0..n {
                stdin.read_exact(&mut b)?;
                buf.push(b[0]);
            }
            Key::Char(String::from_utf8_lossy(&buf).chars().next().unwrap_or('?'))
        }
    })
}

impl Key {
    fn lower_ctrl(self) -> Key {
        match self {
            Key::Char('C') | Key::Char('D') => Key::Char('q'),
            k => k,
        }
    }
}

// ------------------------------------------------------------------ colours

struct Pal {
    on: bool,
    fg: String,
    dim: String,
    accent: String,
    sel_bg: String,
    warn: String,
    good: String,
}

fn rgb(hex: &str) -> Option<(u8, u8, u8)> {
    let h = hex.trim().trim_matches('\'').trim_start_matches('#');
    if h.len() != 6 {
        return None;
    }
    Some((
        u8::from_str_radix(&h[0..2], 16).ok()?,
        u8::from_str_radix(&h[2..4], 16).ok()?,
        u8::from_str_radix(&h[4..6], 16).ok()?,
    ))
}

fn palette(env: &Env) -> Pal {
    let on = std::env::var_os("NO_COLOR").is_none();
    let sh = std::fs::read_to_string(env.state.join("theme.sh")).unwrap_or_default();
    let get = |k: &str, def: &str| -> String {
        let v = sh
            .lines()
            .find_map(|l| l.strip_prefix(&format!("RAY_{}=", k)))
            .unwrap_or(def)
            .to_string();
        rgb(&v)
            .or_else(|| rgb(def))
            .map(|(r, g, b)| format!("{};{};{}", r, g, b))
            .unwrap_or_default()
    };
    let fg = get("FG", "#e8dfd0");
    let dim = get("DIM", "#8c8174");
    let accent = get("ACCENT", "#d4a05a");
    let bg3 = get("BG3", "#2e2925");
    let red = get("RED", "#d0605e");
    let green = get("GREEN", "#a9b665");
    Pal {
        on,
        fg: format!("\x1b[38;2;{}m", fg),
        dim: format!("\x1b[38;2;{}m", dim),
        accent: format!("\x1b[38;2;{}m", accent),
        sel_bg: format!("\x1b[48;2;{}m", bg3),
        warn: format!("\x1b[38;2;{}m", red),
        good: format!("\x1b[38;2;{}m", green),
    }
}

impl Pal {
    fn c<'a>(&'a self, s: &'a str) -> &'a str {
        if self.on {
            s
        } else {
            ""
        }
    }
}

// ------------------------------------------------------------------ model

#[derive(Clone)]
enum Item {
    One(&'static Setting),
    Member(&'static Family, String),
    Add(&'static Family),
}

impl Item {
    fn key(&self) -> String {
        match self {
            Item::One(s) => s.key.to_string(),
            Item::Member(_, k) => k.clone(),
            Item::Add(f) => format!("{}…", f.prefix),
        }
    }
    fn title(&self) -> String {
        match self {
            Item::One(s) => s.title.to_string(),
            Item::Member(f, k) => format!("{}: {}", f.title, &k[f.prefix.len()..]),
            Item::Add(f) => format!("+ Add {}", f.title.to_lowercase()),
        }
    }
    fn cat(&self) -> Cat {
        match self {
            Item::One(s) => s.cat,
            Item::Member(f, _) | Item::Add(f) => f.cat,
        }
    }
}

fn items_for(env: &Env, cat: Cat) -> Vec<Item> {
    let cur = store::load(env).clone();
    let pend = store::load_pending(env);
    let vals = pend.over(&cur);
    let mut v: Vec<Item> = schema::settings().iter().filter(|s| s.cat == cat).map(Item::One).collect();
    for f in schema::families().iter().filter(|f| f.cat == cat) {
        let mut keys: Vec<String> = vals.with_prefix(f.prefix).map(|(k, _)| k.to_string()).collect();
        for (k, op) in &pend.ops {
            if k.starts_with(f.prefix) && op.is_none() && cur.get(k).is_some() && !keys.contains(k) {
                keys.push(k.clone());
            }
        }
        v.extend(keys.into_iter().map(|k| Item::Member(f, k)));
        v.push(Item::Add(f));
    }
    v
}

fn search_items(env: &Env, q: &str) -> Vec<Item> {
    crate::search(env, q)
        .into_iter()
        .filter_map(|(k, _, _, _)| {
            if let Some(p) = k.strip_suffix('…') {
                schema::families().iter().find(|f| f.prefix == p).map(Item::Add)
            } else {
                schema::settings().iter().find(|s| s.key == k).map(Item::One)
            }
        })
        .collect()
}

struct App<'a> {
    env: &'a Env,
    pal: Pal,
    cat: usize,
    sel: usize,
    scroll: usize,
    right: bool,
    query: Option<String>,
    msg: String,
}

fn trunc(s: &str, w: usize) -> String {
    let n = s.chars().count();
    if n <= w {
        format!("{}{}", s, " ".repeat(w - n))
    } else if w > 1 {
        format!("{}…", s.chars().take(w - 1).collect::<String>())
    } else {
        String::new()
    }
}

impl App<'_> {
    fn items(&self) -> Vec<Item> {
        match &self.query {
            Some(q) if !q.is_empty() => search_items(self.env, q),
            _ => items_for(self.env, Cat::ALL[self.cat]),
        }
    }

    fn draw(&mut self) {
        let (w, h) = size();
        let p = &self.pal;
        let mut o = String::from("\x1b[H\x1b[2J");
        let leftw = 28.min(w / 3);
        let rightw = w.saturating_sub(leftw + 1);
        let pending = store::load_pending(self.env);
        let title = match &self.query {
            Some(q) => format!(" Search: {}▏", q),
            None => " Rayconfig settings".into(),
        };
        o.push_str(&format!("{}{}{}\x1b[0m\r\n", p.c(&p.accent), trunc(&title, w), p.c("")));
        let items = self.items();
        let body = h.saturating_sub(4);
        if self.sel >= items.len() {
            self.sel = items.len().saturating_sub(1);
        }
        if self.sel < self.scroll {
            self.scroll = self.sel;
        }
        if self.sel >= self.scroll + body {
            self.scroll = self.sel + 1 - body;
        }
        let mut cursor = (1, 2);
        for row in 0..body {
            // left: categories
            if let Some(c) = Cat::ALL.get(row) {
                let staged = pending.ops.iter().any(|(k, _)| schema::lookup(k).is_some_and(|d| d.cat() == *c));
                let label = format!(" {}{}", c.title(), if staged { " •" } else { "" });
                let selected = row == self.cat && self.query.is_none();
                if selected {
                    o.push_str(p.c(&p.sel_bg));
                    o.push_str(p.c(if self.right { &p.fg } else { &p.accent }));
                    if !self.right {
                        cursor = (1, row + 2);
                    }
                } else {
                    o.push_str(p.c(&p.dim));
                }
                o.push_str(&trunc(&label, leftw));
                o.push_str("\x1b[0m");
            } else {
                o.push_str(&" ".repeat(leftw));
            }
            o.push_str(p.c(&p.dim));
            o.push('│');
            o.push_str("\x1b[0m");
            // right: settings
            if let Some(it) = items.get(self.scroll + row) {
                let idx = self.scroll + row;
                let key = it.key();
                let (val, staged) = match it {
                    Item::Add(_) => (String::new(), false),
                    _ => crate::display_value(self.env, &key),
                };
                let avail = match it {
                    Item::One(s) => unavailable(self.env, s.requires, s.hardware),
                    _ => None,
                };
                let tw = rightw * 11 / 20;
                let vw = rightw.saturating_sub(tw + 2);
                let sel = idx == self.sel && (self.right || self.query.is_some());
                if sel {
                    o.push_str(p.c(&p.sel_bg));
                    cursor = (leftw + 2, row + 2);
                }
                let tcol = if avail.is_some() { &p.dim } else { &p.fg };
                o.push_str(p.c(tcol));
                let t = if self.query.is_some() {
                    format!(" {} › {}", it.cat().title(), it.title())
                } else {
                    format!(" {}", it.title())
                };
                o.push_str(&trunc(&t, tw));
                o.push_str(p.c(if staged {
                    &p.good
                } else if avail.is_some() {
                    &p.dim
                } else {
                    &p.accent
                }));
                let v = match &avail {
                    Some(r) => format!("{}  ({})", val, r),
                    None if staged => format!("{} •", val),
                    None => val,
                };
                o.push_str(&trunc(&format!("  {}", v), vw + 2));
                o.push_str("\x1b[0m");
            }
            o.push_str("\r\n");
        }
        // detail line: help of the selection
        let detail = items.get(self.sel).map(|it| match it {
            Item::One(s) => format!("{} · KDE: {}", if s.help.is_empty() { s.page } else { s.help }, s.kde),
            Item::Member(f, _) | Item::Add(f) => format!("{} · KDE: {}", f.help, f.kde),
        });
        o.push_str(p.c(&p.dim));
        o.push_str(&trunc(&format!(" {}", detail.unwrap_or_default()), w));
        o.push_str("\x1b[0m\r\n");
        let keys = format!(
            " {} staged · Enter change · x default · / search · p preview · a apply · u undo · r revert · ? help · q quit",
            pending.ops.len()
        );
        let line = if self.msg.is_empty() { keys } else { format!(" {}", self.msg) };
        o.push_str(p.c(if self.msg.is_empty() { &p.dim } else { &p.warn }));
        o.push_str(&trunc(&line, w.saturating_sub(1)));
        o.push_str("\x1b[0m");
        o.push_str(&format!("\x1b[{};{}H", cursor.1, cursor.0));
        print!("{}", o);
        let _ = io::stdout().flush();
    }

    /// Pick from a list in place. Returns the index.
    fn pick(&mut self, title: &str, opts: &[String], start: usize) -> io::Result<Option<usize>> {
        let mut i = start.min(opts.len().saturating_sub(1));
        loop {
            let (w, h) = size();
            let p = &self.pal;
            let mut o = String::from("\x1b[H\x1b[2J");
            o.push_str(&format!("{}{}\x1b[0m\r\n\r\n", p.c(&p.accent), trunc(&format!(" {}", title), w)));
            let body = h.saturating_sub(4);
            let top = i.saturating_sub(body.saturating_sub(1));
            let mut cur = 3;
            for (n, opt) in opts.iter().enumerate().skip(top).take(body) {
                if n == i {
                    o.push_str(p.c(&p.sel_bg));
                    o.push_str(p.c(&p.accent));
                    cur = n - top + 3;
                } else {
                    o.push_str(p.c(&p.fg));
                }
                o.push_str(&trunc(&format!("  {}", opt), w));
                o.push_str("\x1b[0m\r\n");
            }
            o.push_str(&format!("\x1b[{};1H{} ↑↓ choose · Enter set · Esc back\x1b[0m", h, p.c(&p.dim)));
            o.push_str(&format!("\x1b[{};3H", cur));
            print!("{}", o);
            io::stdout().flush()?;
            match read_key()? {
                Key::Up | Key::Char('k') => i = i.saturating_sub(1),
                Key::Down | Key::Char('j') => i = (i + 1).min(opts.len().saturating_sub(1)),
                Key::PageUp => i = i.saturating_sub(10),
                Key::PageDown => i = (i + 10).min(opts.len().saturating_sub(1)),
                Key::Home => i = 0,
                Key::End => i = opts.len().saturating_sub(1),
                Key::Enter => return Ok(Some(i)),
                Key::Esc | Key::Char('q') | Key::Left => return Ok(None),
                _ => {}
            }
        }
    }

    /// A one-line text box with suggestions.
    fn input(&mut self, title: &str, init: &str, hint: &str, sugg: &[String]) -> io::Result<Option<String>> {
        let mut s = init.to_string();
        let mut si = 0usize;
        loop {
            let (w, h) = size();
            let p = &self.pal;
            let mut o = String::from("\x1b[H\x1b[2J");
            o.push_str(&format!("{}{}\x1b[0m\r\n", p.c(&p.accent), trunc(&format!(" {}", title), w)));
            o.push_str(&format!("{}{}\x1b[0m\r\n\r\n", p.c(&p.dim), trunc(&format!(" {}", hint), w)));
            o.push_str(&format!(" > {}\r\n\r\n", s));
            let low = s.to_lowercase();
            let matches: Vec<&String> = sugg
                .iter()
                .filter(|x| x.to_lowercase().contains(&low))
                .take(h.saturating_sub(8))
                .collect();
            if si >= matches.len() {
                si = 0;
            }
            for (n, m) in matches.iter().enumerate() {
                o.push_str(p.c(if n == si { &p.accent } else { &p.dim }));
                o.push_str(&trunc(&format!("   {}", m), w));
                o.push_str("\x1b[0m\r\n");
            }
            o.push_str(&format!(
                "\x1b[{};1H{} Enter set · Tab take suggestion · ↑↓ suggestions · Esc back\x1b[0m",
                h,
                p.c(&p.dim)
            ));
            o.push_str(&format!("\x1b[4;{}H", 4 + s.chars().count()));
            print!("{}", o);
            io::stdout().flush()?;
            match read_key()? {
                Key::Enter => return Ok(Some(s)),
                Key::Esc => return Ok(None),
                Key::Back => {
                    s.pop();
                }
                Key::Tab => {
                    if let Some(m) = matches.get(si) {
                        s = (*m).clone();
                    }
                }
                Key::Down => si += 1,
                Key::Up => si = si.saturating_sub(1),
                Key::Char(c) if !c.is_control() => s.push(c),
                _ => {}
            }
        }
    }

    fn stage(&mut self, key: &str, v: &str) {
        match crate::stage_pairs(self.env, &[format!("{}={}", key, v)]) {
            Ok(_) => {
                let mut p = store::load_pending(self.env);
                p.prune(&store::load(self.env));
                let _ = store::save_pending(self.env, &p);
                self.msg = format!("staged {} — p to preview, a to apply", key);
            }
            Err(e) => self.msg = e,
        }
    }

    fn change(&mut self, it: &Item) -> io::Result<()> {
        let cur = store::load_pending(self.env).over(&store::load(self.env));
        match it {
            Item::One(s) => {
                let curv = cur.val(s.key).unwrap_or(s.default).to_string();
                match s.kind {
                    Kind::Choice(opts) => {
                        let mut labels: Vec<String> = opts
                            .iter()
                            .map(|(v, l)| {
                                format!(
                                    "{}{}",
                                    if *v == curv { "● " } else { "  " },
                                    if v == l {
                                        v.to_string()
                                    } else {
                                        format!("{}  ({})", l, if v.is_empty() { "unset" } else { v })
                                    }
                                )
                            })
                            .collect();
                        labels.push(format!(
                            "  default{}",
                            if s.default.is_empty() {
                                " (app decides)".into()
                            } else {
                                format!(": {}", schema::label_of(s, s.default))
                            }
                        ));
                        let start = opts.iter().position(|(v, _)| *v == curv).unwrap_or(0);
                        if let Some(i) = self.pick(s.title, &labels, start)? {
                            let v = opts.get(i).map(|(v, _)| *v).unwrap_or("");
                            self.stage(s.key, v);
                        }
                    }
                    Kind::Dyn(src) => {
                        let list = dynsrc::list(src, self.env);
                        if !list.is_empty() && list.len() <= 300 && !matches!(src, schema::Source::KbLayouts) {
                            let start = list.iter().position(|x| *x == curv).unwrap_or(0);
                            let mut l: Vec<String> = list
                                .iter()
                                .map(|x| format!("{}{}", if *x == curv { "● " } else { "  " }, x))
                                .collect();
                            l.push("  default".into());
                            if let Some(i) = self.pick(s.title, &l, start)? {
                                let v = list.get(i).cloned().unwrap_or_default();
                                self.stage(s.key, &v);
                            }
                        } else if let Some(v) = self.input(s.title, &curv, s.help, &list)? {
                            self.stage(s.key, &v);
                        }
                    }
                    _ => {
                        let hint = match s.kind {
                            Kind::Int { min, max } => format!("{} — a whole number {}–{}; empty = default", s.help, min, max),
                            _ => format!("{} — empty = default", s.help),
                        };
                        if let Some(v) = self.input(s.title, &curv, &hint, &[])? {
                            self.stage(s.key, &v);
                        }
                    }
                }
            }
            Item::Member(f, k) => {
                let curv = cur.val(k).unwrap_or("").to_string();
                if let Some(v) = self.input(&format!("{}: {}", f.title, &k[f.prefix.len()..]), &curv, f.value_help, &[])? {
                    self.stage(k, &v);
                }
            }
            Item::Add(f) => {
                let sugg: Vec<String> = if f.prefix == "output_" { outputs() } else { Vec::new() };
                if let Some(name) = self.input(&format!("New {}", f.title.to_lowercase()), "", f.key_help, &sugg)? {
                    if name.is_empty() {
                        return Ok(());
                    }
                    let key = format!("{}{}", f.prefix, name);
                    if let Some(v) = self.input(&format!("{}: {}", f.title, name), "", f.value_help, &[])? {
                        self.stage(&key, &v);
                    }
                }
            }
        }
        Ok(())
    }

    /// Leave the screen for preview / apply / undo so sudo can ask.
    fn outside<T>(&mut self, raw: &Raw, f: impl FnOnce() -> T) -> io::Result<T> {
        raw.off();
        let r = f();
        print!("\nPress Enter to go back ");
        let _ = io::stdout().flush();
        let mut s = String::new();
        let _ = io::stdin().read_line(&mut s);
        // SAFETY: same raw attributes as Raw::on.
        unsafe {
            let mut t = raw.saved;
            cfmakeraw(t.as_mut_ptr());
            tcsetattr(0, 2, t.as_ptr());
        }
        print!("\x1b[?1049h\x1b[?25l");
        Ok(r)
    }
}

fn outputs() -> Vec<String> {
    let o = Command::new("swaymsg")
        .args(["-t", "get_outputs", "-r"])
        .stderr(Stdio::null())
        .output();
    let Ok(o) = o else { return Vec::new() };
    let s = String::from_utf8_lossy(&o.stdout);
    let mut v = Vec::new();
    for part in s.split("\"name\":").skip(1) {
        if let Some(n) = part.trim_start().strip_prefix('"').and_then(|r| r.split('"').next()) {
            v.push(format!("{}__scale", n));
        }
    }
    v
}

const HELP: &str = "Rayconfig settings

  ↑ ↓ / j k     move            ← → / Tab   categories ↔ settings
  Enter         change the selected setting
  x             back to the default (staged)
  /             search every setting (Esc ends the search)
  p             preview: the exact files and commands apply would change
  a             apply staged changes (asks first; sudo for administrator settings)
  u             undo this category's last applied change
  r             revert staged changes in this category
  q             quit (staged changes are kept for later)

Nothing changes until you apply. Every apply is backed up, and a failed
apply puts every file back. Settings marked unavailable show why (a
missing program or hardware) instead of a control that would do nothing.";

pub fn run(env: &Env) -> Result<u8, String> {
    let raw = Raw::on().map_err(|e| e.to_string())?;
    let mut app = App {
        env,
        pal: palette(env),
        cat: 0,
        sel: 0,
        scroll: 0,
        right: false,
        query: None,
        msg: String::new(),
    };
    let r = (|| -> io::Result<()> {
        loop {
            app.draw();
            // the window manager may resize the terminal right after it opens
            // (floating rules), and a resize sends no key: redraw on a change
            let drawn = size();
            while !ready(200) {
                if size() != drawn {
                    break;
                }
            }
            if !ready(0) {
                continue;
            }
            let k = read_key()?;
            let searching = app.query.is_some();
            if searching {
                match &k {
                    Key::Char(c) if !c.is_control() => {
                        if let Some(q) = app.query.as_mut() {
                            q.push(*c);
                        }
                        app.sel = 0;
                        continue;
                    }
                    Key::Back => {
                        if let Some(q) = app.query.as_mut() {
                            if q.pop().is_none() {
                                app.query = None;
                            }
                        }
                        app.sel = 0;
                        continue;
                    }
                    Key::Esc => {
                        app.query = None;
                        app.sel = 0;
                        continue;
                    }
                    _ => {}
                }
            }
            app.msg.clear();
            let items = app.items();
            match k {
                Key::Char('q') => return Ok(()),
                Key::Up | Key::Char('k') => {
                    if app.right || searching {
                        app.sel = app.sel.saturating_sub(1);
                    } else {
                        app.cat = app.cat.saturating_sub(1);
                        app.sel = 0;
                        app.scroll = 0;
                    }
                }
                Key::Down | Key::Char('j') => {
                    if app.right || searching {
                        app.sel = (app.sel + 1).min(items.len().saturating_sub(1));
                    } else {
                        app.cat = (app.cat + 1).min(Cat::ALL.len() - 1);
                        app.sel = 0;
                        app.scroll = 0;
                    }
                }
                Key::PageDown => app.sel = (app.sel + 10).min(items.len().saturating_sub(1)),
                Key::PageUp => app.sel = app.sel.saturating_sub(10),
                Key::Right | Key::Char('l') | Key::Tab if !app.right => app.right = true,
                Key::Left | Key::Char('h') | Key::Tab | Key::Esc => app.right = false,
                Key::Char('/') => {
                    app.query = Some(String::new());
                    app.sel = 0;
                }
                Key::Enter => {
                    if !app.right && !searching {
                        app.right = true;
                    } else if let Some(it) = items.get(app.sel).cloned() {
                        app.change(&it)?;
                    }
                }
                Key::Char('x') => {
                    if let Some(it) = items.get(app.sel) {
                        let key = it.key();
                        if !matches!(it, Item::Add(_)) {
                            app.stage(&key, "");
                        }
                    }
                }
                Key::Char('r') => {
                    let cat = Cat::ALL[app.cat];
                    let mut p = store::load_pending(env);
                    p.ops.retain(|(k, _)| schema::lookup(k).is_none_or(|d| d.cat() != cat));
                    let _ = store::save_pending(env, &p);
                    app.msg = format!("reverted staged changes in {}", cat.title());
                }
                Key::Char('?') => {
                    app.outside(&raw, || {
                        println!("{}", HELP);
                    })?;
                }
                Key::Char('p') => {
                    app.outside(&raw, || {
                        let (old, new, _) = apply::current_and_target(env, None);
                        let plan = apply::make_plan(env, &old, &new, false);
                        page(&apply::render_preview(env, &plan));
                    })?;
                }
                Key::Char('a') => {
                    let msg = app.outside(&raw, || apply_interactive(env))?;
                    app.msg = msg;
                }
                Key::Char('u') => {
                    let cat = Cat::ALL[app.cat];
                    let msg = app.outside(&raw, || match crate::run(env, &["undo".into(), cat.id().into()]) {
                        Ok(0) => format!("undid the last change to {}", cat.title()),
                        Ok(_) => "undo cancelled".into(),
                        Err(e) => e,
                    })?;
                    app.msg = msg;
                }
                _ => {}
            }
        }
    })();
    drop(raw);
    r.map_err(|e| e.to_string())?;
    let p = store::load_pending(env);
    if !p.is_empty() {
        println!(
            "{} change{} staged, not applied: `rayconfig apply` makes them, `rayconfig discard` drops them.",
            p.ops.len(),
            if p.ops.len() == 1 { "" } else { "s" }
        );
    }
    Ok(0)
}

fn page(text: &str) {
    if which("less") {
        if let Ok(mut c) = Command::new("less").args(["-R", "-F", "-X"]).stdin(Stdio::piped()).spawn() {
            if let Some(mut si) = c.stdin.take() {
                let _ = si.write_all(text.as_bytes());
            }
            let _ = c.wait();
            return;
        }
    }
    print!("{}", text);
}

fn apply_interactive(env: &Env) -> String {
    let (old, new, _) = apply::current_and_target(env, None);
    let plan = apply::make_plan(env, &old, &new, false);
    if plan.is_noop() {
        let _ = apply::clear_pending(env, &plan.keys);
        return "nothing to apply".into();
    }
    page(&apply::render_preview(env, &plan));
    let admin = !plan.needs_admin().is_empty();
    let q = if admin {
        "Apply? Administrator settings are included; sudo will ask for your password."
    } else {
        "Apply these changes?"
    };
    if !crate::confirm(q) {
        return "nothing changed".into();
    }
    let o = Opts {
        admin,
        ..Default::default()
    };
    match apply::apply(env, &plan, &o) {
        Ok(rep) => {
            let _ = apply::clear_pending(env, &rep.applied);
            apply::print_report(&rep, false);
            if rep.failed.is_empty() {
                format!("applied {} setting(s)", rep.applied.len())
            } else {
                "some changes failed and were put back".into()
            }
        }
        Err(e) => {
            println!("{}", e);
            "apply failed; nothing changed".into()
        }
    }
}

// ------------------------------------------------------------------ fuzzel

fn fuzzel(prompt: &str, lines: &[String], n: usize) -> Option<String> {
    let mut c = Command::new("fuzzel")
        .args([
            "--dmenu",
            "--prompt",
            &format!("{}  ", prompt),
            "--lines",
            &n.clamp(0, 15).to_string(),
            "--width",
            "60",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    if let Some(mut si) = c.stdin.take() {
        let _ = si.write_all(lines.join("\n").as_bytes());
    }
    let o = c.wait_with_output().ok()?;
    if !o.status.success() {
        return None;
    }
    let s = String::from_utf8_lossy(&o.stdout).trim_end_matches('\n').to_string();
    (!s.is_empty()).then_some(s)
}

fn notify(title: &str, body: &str) {
    let _ = Command::new("notify-send")
        .args(["-a", "ray", title, body])
        .stderr(Stdio::null())
        .status();
}

/// Super+I › Search all settings: one fuzzel list of every setting; picking
/// one offers its choices and applies at once, like the other ray menus.
pub fn fuzzel_menu(env: &Env) -> Result<u8, String> {
    if !which("fuzzel") {
        return Err("fuzzel is not installed".into());
    }
    let mut rows: Vec<(String, String)> = Vec::new();
    for s in schema::settings() {
        let (v, _) = crate::display_value(env, s.key);
        rows.push((format!("{} › {} — {}", s.cat.title(), s.title, v), s.key.to_string()));
    }
    let lines: Vec<String> = rows.iter().map(|r| r.0.clone()).collect();
    let Some(pick) = fuzzel("Settings", &lines, 15) else {
        return Ok(0);
    };
    let Some((_, key)) = rows.iter().find(|r| r.0 == pick) else {
        return Ok(0);
    };
    let Some(Def::One(s)) = schema::lookup(key) else {
        return Ok(0);
    };
    if let Some(r) = unavailable(env, s.requires, s.hardware) {
        notify(s.title, &format!("Not available here: {}", r));
        return Ok(0);
    }
    let cur = store::load(env).val(s.key).unwrap_or(s.default).to_string();
    let value = match s.kind {
        Kind::Choice(opts) => {
            let ls: Vec<String> = opts
                .iter()
                .map(|(v, l)| format!("{} {}", if *v == cur { "●" } else { " " }, l))
                .chain(["  default".to_string()])
                .collect();
            let Some(c) = fuzzel(s.title, &ls, ls.len()) else {
                return Ok(0);
            };
            let c = c.chars().skip(2).collect::<String>();
            opts.iter().find(|(_, l)| *l == c).map(|(v, _)| v.to_string()).unwrap_or_default()
        }
        Kind::Dyn(src) => {
            let ls = dynsrc::list(src, env);
            match fuzzel(s.title, &ls, ls.len()) {
                Some(v) => v,
                None => return Ok(0),
            }
        }
        _ => match fuzzel(&format!("{} ({})", s.title, cur), &[], 0) {
            Some(v) => v,
            None => return Ok(0),
        },
    };
    let mut args = vec!["now".to_string(), format!("{}={}", s.key, value)];
    if s.privilege == schema::Priv::Admin {
        notify(
            s.title,
            "Needs an administrator: open Settings in a terminal (rayconfig) to apply it with sudo.",
        );
        args[0] = "set".into();
        crate::run(env, &args)?;
        return Ok(0);
    }
    args.push("--keep-going".into());
    match crate::run(env, &args) {
        Ok(_) => {
            notify(
                s.title,
                &if value.is_empty() {
                    "default".into()
                } else {
                    schema::label_of(s, &value)
                },
            );
            Ok(0)
        }
        Err(e) => {
            notify(s.title, &e);
            Ok(1)
        }
    }
}
