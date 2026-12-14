# TASKS.md

Open work for this repo. Canonical with AGENTS.md: read both first. Work on the default branch,
keep this list current in the same commit as the work, and delete a task when it is done.
Report on finishing: final SHA, checks run with counts, remaining risks, manual phone steps,
and anything Sol (Codex) must pin or provide.

## Polish pass (Dec 14): what was done, what is left

Ran the real config in a headless sway 1.9 session (scratch HOME, `install.sh --only
link,rayconfig,theme`) and pressed every exec binding; compared against Omarchy 4.x.
**Added:** polkit agent (`polkit-gnome`), `xdg-desktop-portal-gtk` (websites follow light/dark,
file chooser), clamshell lid handling (`ray _lid`), USB automount setting (`automount`,
udiskie, off by default), terminal in the focused terminal's folder (Super+Shift+Return; OSC 7
for foot's Ctrl+Shift+N), update stops under 2 GiB free and prunes the package cache.
**Fixed:** Alt-Tab (`winlist`) listed nothing on real sway; reload hooks for state-only
settings (idle, night light, clipboard, automount) never ran; Next background died without
~/Pictures/wallpapers; see-through toggle did nothing on first press; gaps toggle forgot your
size; settings app overlapped after sway resized its window; install summary ran a backtick.
**How tested:** live headless sway (term-here with a space in the path, winlist pick and
focus, automount on/off/undo/repeat apply with a stand-in udiskie, opacity mark, recording,
screenshots), pty test of the settings app resize, lid logic against recorded swaymsg output
(docked, alone, laptop only, desktop), plus every check listed below.

Left, in order:
1. **On the VM session below, also check:** a GUI admin prompt (e.g. `pkexec true` from a
   launcher), a website following light/dark after `ray theme`, a USB stick with automount on,
   and closing the lid on an external screen (needs real hardware; fixture-tested only).
2. **Not mapped yet, deliberately:** btrfs snapshots (the installer formats ext4, so this
   means an installer change; ask APV first) and universal Super+C/V copy-paste (sway can
   only fake it with a key injector, which misfires in terminals).
3. foot uses `dpi-aware=yes` (APV's original choice): on a screen whose EDID reports no size
   text renders tiny. Leave as is unless APV wants foot to follow the Display scale instead.

## Rust settings app: what is left

Rayconfig is APV's own alternative to Omarchy: a configurable Arch desktop with owner-chosen
defaults, not a KDE frontend or an Omarchy fork. KDE System Settings is only the checklist of
what a person should be able to configure; Rayconfig never reads KDE config or uses KDE services.

**Where it stands (Dec 14):** `settings/` (`rayconfig`, Rust, no crates) owns the schema, the
profile format, preview, apply, backups, rollback, per-category undo, import/export, inventory
and the settings UI (terminal app, fuzzel search, plain line mode). The `ray` menus call it.
Parity matrix: [docs/parity.md](docs/parity.md) — 152 settings in 21 categories and 7 families
(screens, workspace-to-screen, keybindings, window rules, autostart, user services, file
associations); of 42 other KDE pages, 18 are explained gaps, 8 are actions done elsewhere, 16 are
KDE-only machinery. Every row says scope (portable/machine), privilege and how it was tested.

**Checks that pass:** `./test/smoke.sh`; `shellcheck -S warning -x install.sh bootstrap/*.sh bin/*
test/*.sh`; `cd settings && cargo fmt --check && cargo clippy -- -D warnings && cargo test` (14,
incl. byte-exact sway goldens); `test/sway-validate.sh` (sway 1.9 accepts the empty and the
kitchen-sink profile); `test/arch-container.sh` (archlinux:latest: install stages, legacy
profile import, preview, apply, repeat apply no-op, failure rollback byte-identical, keep-going,
undo, admin settings against the container's /etc, unrelated files by checksum, container
restart — 48 ok). **Fixture results** (no such hardware or service in a container): battery
charge limit (fake sysfs), timedatectl, systemctl --user and system units, powerprofilesctl,
locale-gen output (the image strips locale sources). Arch mirrors are blocked from the build
machine, so the container ran the host-built binary instead of building with Arch's rust.

1. **Next: one real session in an Arch VM** (with the polish checks above). Boot a disposable Arch VM (virt-manager) with
   sway, run `install.sh` on it, log in, then: Super+I → All settings; change one setting per
   category and watch it take effect live (reload hooks: sway, mako, swayidle, wlsunset,
   cliphist); `rayconfig apply --admin` through sudo; reboot and check persistence; build with
   Arch's `rust` via the `rayconfig` install stage. This is the part a container cannot show.
2. **Later: read-only parity audit on APV's actual Arch/KDE machine** (APV runs it or says
   yes first). Record what APV actually relies on (theme, panel, shortcuts, window rules,
   displays, input, power, notifications, default apps, startup) and turn it into a
   Rayconfig profile (`rayconfig import`), owner-chosen defaults, not KDE's. No secrets,
   sessions, network passwords or raw home folders.
3. **Gaps worth revisiting** (details in docs/parity.md): accessibility (sticky/slow/bounce
   keys, mouse keys, zoom, colour filters) needs compositor support sway lacks; HDR/ICC
   colour; session restore; automount; on-screen keyboard; Thunderbolt; remote desktop.
   Bring a gap back only with a real implementation, never a control that does nothing.
No GitHub issues.
