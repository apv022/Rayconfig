# TASKS.md

Open work for this repo. Canonical with AGENTS.md: read both first. Work on the default branch,
keep this list current in the same commit as the work, and delete a task when it is done.
Report on finishing: final SHA, checks run with counts, remaining risks, manual phone steps,
and anything Sol (Codex) must pin or provide.

## Audit APV's current KDE setup, then build the Rayconfig settings app in Rust

1. **Read-only audit on the actual Arch/KDE machine.** Record Plasma/KDE versions and the
   current theme (global theme, colors, dark/light behavior, icons, cursor, fonts and wallpaper);
   panel layouts, widgets and shortcuts; window rules, virtual desktops, scaling/displays, input,
   power and notifications; default apps, file associations, startup/tray behavior, and the GUI
   apps and routines APV actually relies on. Distinguish intentional choices from KDE defaults,
   per-device settings and unknowns. Include a few approved screenshots if helpful, omitting
   personal content. Do not copy secrets, browser sessions, network passwords or raw home folders.
2. **Turn that inventory into a settings map.** For each item record the current GUI location,
   actual behavior/desired default, safe KDE or system interface, required privilege, whether it
   needs reload/log-out, and how to undo it. Choose which settings Rayconfig should manage, what
   should follow a portable profile versus stay per machine, and what stays in KDE for v1.
3. **Build a Rust settings app and profile engine.** Rayconfig owns its settings UI and portable
   profile, but uses supported KDE/Arch interfaces where available instead of replacing Plasma
   services. Start with appearance, panel/shortcuts and default apps; distinguish user settings
   from administrator changes. Add a read-only inventory command and a dry run showing exact
   before/after values. Explicit apply and per-group rollback; back up only the settings touched.
   Keep secrets out of profiles. Reuse UI Kit guidance selectively; don't add a mandatory framework.
4. **Test on a disposable Arch/Plasma VM first.** Verify import, planned changes, apply, a no-op
   second run, recovery from a failed change, rollback and persistence after reboot. Confirm
   unrelated settings stay unchanged. No reinstalls, disk writes beyond scoped test settings,
   system service changes or rollout to the live machine without an explicit next step.

No GitHub issues.
