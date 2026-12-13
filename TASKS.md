# TASKS.md

Open work for this repo. Canonical with AGENTS.md: read both first. Work on the default branch,
keep this list current in the same commit as the work, and delete a task when it is done.
Report on finishing: final SHA, checks run with counts, remaining risks, manual phone steps,
and anything Sol (Codex) must pin or provide.

## Design an independent Arch setup and Rust settings app

Rayconfig is APV's own alternative to Omarchy: a configurable Arch desktop setup with
owner-chosen defaults, not a KDE frontend or an Omarchy fork. The KDE audit is only a
feature and workflow parity checklist. Rayconfig must not depend on KDE settings,
configuration files or services for its own settings to work.

1. **Later: read-only parity audit on the actual Arch/KDE machine.** Record Plasma/KDE versions and the
   current theme (global theme, colors, dark/light behavior, icons, cursor, fonts and wallpaper);
   panel layouts, widgets and shortcuts; window rules, virtual desktops, scaling/displays, input,
   power and notifications; default apps, file associations, startup/tray behavior, and the GUI
   apps and routines APV actually relies on. Distinguish intentional choices from KDE defaults,
   per-device settings and unknowns. Include a few approved screenshots if helpful, omitting
   personal content. Do not copy secrets, browser sessions, network passwords or raw home folders.
2. **Turn the audit into a parity checklist.** For each item record the behavior APV
   needs, the owner-chosen default, whether it is portable or per-machine, any privilege needed,
   and what can wait. Choose a minimum working desktop stack independently of KDE. Do not bring
   over other projects' theme, keybindings, package choices, or defaults as requirements.
3. **Build a Rust settings app and profile engine.** Rayconfig owns the schema, profile format
   and settings UI. Apply profiles via explicit adapters for the components Rayconfig ships or
   the owner chooses (compositor, launcher, panel, apps and system configuration), not KDE.
   Start with appearance, panel/shortcuts and default apps; distinguish user settings from
   administrator changes. Add a read-only inventory command and a dry run showing exact
   before/after values. Explicit apply and per-group rollback; back up only the settings touched.
   Keep secrets out of profiles. Reuse UI Kit guidance selectively; don't add a mandatory framework.
4. **Test on a disposable Arch VM without KDE first.** Verify import, planned changes, apply, a no-op
   second run, recovery from a failed change, rollback and persistence after reboot. Confirm
   unrelated settings stay unchanged. No reinstalls, disk writes beyond scoped test settings,
   system service changes or rollout to the live machine without an explicit next step.

No GitHub issues.
