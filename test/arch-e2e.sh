#!/usr/bin/env bash
# arch-e2e — end-to-end test of the settings engine inside a DISPOSABLE Arch
# container. It creates a user, writes /etc and fakes system tools, so it
# refuses to run anywhere but a container. Run it from the host with:
#
#   test/arch-container.sh            # builds rayconfig, runs this in archlinux:latest
#
# Phases: install (link, rayconfig, theme stages), profile import, preview,
# apply, repeat apply, check, partial failure + rollback, keep-going, undo,
# untouched unrelated files, administrator settings against the container's
# real /etc (as root), and — with a second run — persistence after restart.
#
# Hardware the container lacks (battery, lid, screens, Bluetooth, sway) is a
# fixture or a fake command; those results print as "fixture".
set -uo pipefail

[ -e /.dockerenv ] || [ -e /run/.containerenv ] || {
	echo "arch-e2e: refusing to run outside a disposable container" >&2
	exit 2
}

PHASE=${1:-all}
U=apv
H=/home/$U
SRC=/src # the repo, mounted read-only
BIN=/rayconfig-bin/rayconfig
FAIL=0
pass() { printf '  ok      %s\n' "$*"; }
fixture() { printf '  fixture %s\n' "$*"; }
fail() {
	printf '  FAIL    %s\n' "$*"
	FAIL=$((FAIL + 1))
}
as_user() { runuser -u "$U" -- env HOME="$H" USER="$U" PATH="$H/.local/bin:/fakebin:/usr/bin" RAYCONFIG_VALIDATE=0 "$@"; }
# the base image has no diffutils: compare and list differences with coreutils
same() { [ "$(md5sum <"$1")" = "$(md5sum <"$2")" ]; }
changes() { comm -3 "$1" "$2" | sed 's/^\t//' | head -n "${3:-6}"; }
unrelated() { grep -E 'unrelated|Documents|gtk\.css|/etc/(passwd|fstab|pacman\.conf)' "$1"; }
sums() { # checksums of everything a run could touch, minus rayconfig's own bookkeeping
	find "$H" /etc -xdev -type f 2>/dev/null |
		grep -vE '/\.local/state/rayconfig/(backups|journal|pending|set\.err|\.lock|lock)|/etc/(ld\.so\.cache|mtab)' |
		sort | xargs -d '\n' md5sum 2>/dev/null | sort
}

setup() {
	printf 'setup\n'
	id "$U" >/dev/null 2>&1 || useradd -m "$U"
	mkdir -p /fakebin
	# systemd is not running in the container: these log and succeed, except for
	# a unit called broken.service, which is how the partial-failure test fails.
	cat >/fakebin/systemctl <<'EOF'
#!/bin/sh
echo "systemctl $*" >>/tmp/fake.log
case "$*" in *broken.service*) echo "Failed to enable unit: broken.service" >&2; exit 1 ;; esac
exit 0
EOF
	for c in timedatectl powerprofilesctl makoctl gsettings; do
		printf '#!/bin/sh\necho "%s $*" >>/tmp/fake.log\n[ "$1" = get ] && echo balanced\nexit 0\n' "$c" >"/fakebin/$c"
	done
	chmod 755 /fakebin/*
	chmod 666 /tmp/fake.log 2>/dev/null || { : >/tmp/fake.log && chmod 666 /tmp/fake.log; }
	mkdir -p "$H/.local/share"
	cp -a "$SRC" "$H/.local/share/rayconfig"
	rm -rf "$H/.local/share/rayconfig/settings/target"
	# unrelated files that must survive every phase byte for byte
	mkdir -p "$H/.config/unrelated" "$H/.config/gtk-3.0" "$H/Documents"
	echo "keep me" >"$H/.config/unrelated/notes.txt"
	printf '[Settings]\n# mine\ngtk-menu-images=1\ngtk-application-prefer-dark-theme=1\n' >"$H/.config/gtk-3.0/settings.ini"
	echo "@define-color mine red;" >"$H/.config/gtk-3.0/gtk.css"
	echo "report" >"$H/Documents/report.txt"
	chown -R "$U:$U" "$H"
	pass "user $U, repo at ~/.local/share/rayconfig, fake systemctl/timedatectl/powerprofilesctl"
}

install_phase() {
	printf '\ninstall (link, rayconfig, theme stages)\n'
	local out
	out=$(as_user "$H/.local/share/rayconfig/bootstrap/install.sh" --only rayconfig --yes 2>&1)
	case $out in *"cargo is not installed"*) pass "rayconfig stage without cargo warns and carries on" ;; *) fail "rayconfig stage: $out" ;; esac
	# cargo cannot be installed here (see TASKS.md): use the binary built on the host
	runuser -u "$U" -- mkdir -p "$H/.local/bin"
	install -m 755 -o "$U" -g "$U" "$BIN" "$H/.local/bin/rayconfig"
	if out=$(as_user "$H/.local/share/rayconfig/bootstrap/install.sh" --only link,theme --yes 2>&1); then
		pass "install.sh --only link,theme"
	else
		fail "install.sh --only link,theme: $(printf '%s' "$out" | tail -n3)"
	fi
	[ -L "$H/.config/sway" ] && pass "the sway config links into the repo" || fail "sway not linked"
	[ -f "$H/.local/share/rayconfig/dots/sway/config.d/85-settings.conf" ] && pass "85-settings.conf rendered by rayconfig render" || fail "no 85-settings.conf"
	grep -q 'gtk-menu-images=1' "$H/.config/gtk-3.0/settings.ini" && [ "$(cat "$H/.config/unrelated/notes.txt")" = "keep me" ] &&
		pass "install left unrelated user files alone" || fail "install changed unrelated files"
}

import_phase() {
	printf '\nprofile import, preview, apply, repeat apply\n'
	local p=/tmp/profile out
	cp "$SRC/settings/tests/golden/legacy-all.settings" "$p"
	cat >>"$p" <<'EOF'
gtk_buttons=close:
ui_font=Noto Sans
ui_font_size=11
font_hinting=slight
cursor_size=32
lang=en_GB.UTF-8
lc_time=de_DE.UTF-8
default_browser=firefox.desktop
assoc_image/png=imv.desktop
dir_downloads=Downloads
proxy_https=http://proxy.example:3128
git_name=APV
rule_mpv=app_id="mpv"|floating enable
bind_$mod+b=exec firefox
autostart_nm=nm-applet
service_ssh-agent.service=enabled
reduce_motion=on
notify_anchor=bottom-right
theme=nord
EOF
	chmod 644 "$p"
	out=$(as_user rayconfig import "$p" 2>&1)
	case $out in *machine*) pass "portable import skips per-machine keys (screens)" ;; *) fail "portable import: $out" ;; esac
	as_user rayconfig discard >/dev/null
	as_user rayconfig import "$p" --machine >/dev/null 2>&1 && pass "import --machine stages the whole profile" || fail "import --machine"
	out=$(as_user rayconfig preview 2>&1)
	printf '%s' "$out" | grep -q '^+.*gaps inner 14' && printf '%s' "$out" | grep -q 'mimeapps.list' &&
		pass "preview shows exact diffs (sway, mimeapps, …)" || fail "preview: $(printf '%s' "$out" | head -n5)"
	sums >/tmp/before-apply
	if out=$(as_user rayconfig apply --yes 2>&1); then pass "apply: $(printf '%s' "$out" | head -n1)"; else fail "apply: $out"; fi
	out=$(as_user rayconfig apply --yes 2>&1)
	case $out in *"Nothing to change"*) pass "repeat apply is a no-op" ;; *) fail "repeat apply: $out" ;; esac
	sums >/tmp/after-1
	as_user rayconfig render >/dev/null 2>&1
	sums >/tmp/after-2
	same /tmp/after-1 /tmp/after-2 && pass "render after apply changes nothing" || fail "render changed: $(changes /tmp/after-1 /tmp/after-2)"
	as_user rayconfig check >/dev/null 2>&1 && pass "rayconfig check: settings match disk" || fail "check after apply"
	grep -q 'gtk-menu-images=1' "$H/.config/gtk-3.0/settings.ini" && grep -q '^# mine' "$H/.config/gtk-3.0/settings.ini" &&
		grep -q 'gtk-decoration-layout=close:' "$H/.config/gtk-3.0/settings.ini" &&
		pass "gtk settings.ini: our keys added, the user's own keys and comments kept" || fail "gtk settings.ini: $(cat "$H/.config/gtk-3.0/settings.ini")"
	grep -q '^text/html=firefox.desktop' "$H/.config/mimeapps.list" && grep -q '^image/png=imv.desktop' "$H/.config/mimeapps.list" &&
		pass "mimeapps.list defaults written" || fail "mimeapps.list"
	grep -q 'ssh-agent' /tmp/fake.log && fixture "user service enabled through (fake) systemctl --user"
	[ "$(cat "$H/.local/state/rayconfig/theme")" = nord ] && grep -q '^anchor=bottom-right' "$H/.local/share/rayconfig/dots/mako/config" &&
		pass "theme switched by the real bin/theme; mako rendered with the notification settings" || fail "theme/mako: $(cat "$H/.local/state/rayconfig/theme")"
	comm -3 /tmp/before-apply /tmp/after-1 | awk '{print $2}' | sort -u >/tmp/changed
	if grep -vE '/\.local/share/rayconfig/|/\.config/(gtk-[34]\.0/settings\.ini|fontconfig/|environment\.d/|locale\.conf|mimeapps\.list|user-dirs\.dirs|xdg-terminals\.list|git/|pipewire/|btop/themes/)|/\.gitconfig$|/\.local/state/rayconfig/|/\.icons/' /tmp/changed; then
		fail "apply touched files outside what the preview listed (above)"
	else
		pass "apply touched only the files the preview listed ($(wc -l </tmp/changed) files)"
	fi
	[ "$(unrelated /tmp/before-apply)" = "$(unrelated /tmp/after-1)" ] &&
		pass "unrelated files untouched (checksums)" || fail "unrelated files changed"
}

failure_phase() {
	printf '\npartial failure, rollback, keep-going, undo\n'
	local out rc
	as_user rayconfig set gaps=22 default_browser=chromium.desktop service_broken.service=enabled >/dev/null
	sums >/tmp/before-fail
	out=$(as_user rayconfig apply --yes 2>&1)
	rc=$?
	sums >/tmp/after-fail
	[ "$rc" = 1 ] && printf '%s' "$out" | grep -q 'Nothing was changed' && pass "a failing step aborts the run (exit 1)" || fail "failure run: rc=$rc $out"
	same /tmp/before-fail /tmp/after-fail && pass "rollback: every file byte-identical to before" ||
		fail "rollback left changes: $(changes /tmp/before-fail /tmp/after-fail)"
	as_user rayconfig pending | grep -q 'gaps: 14 → 22' && pass "staged changes kept for another try" || fail "pending lost"
	out=$(as_user rayconfig apply --yes --keep-going 2>&1)
	rc=$?
	[ "$rc" = 2 ] && printf '%s' "$out" | grep -q 'failed and put back: user-services' && pass "--keep-going applies the rest, puts back the failed group (exit 2)" ||
		fail "keep-going: rc=$rc $out"
	grep -q 'gaps inner 22' "$H/.local/share/rayconfig/dots/sway/config.d/85-settings.conf" && grep -q '^text/html=chromium.desktop' "$H/.config/mimeapps.list" &&
		pass "the groups that worked are applied" || fail "keep-going did not apply the working groups"
	as_user rayconfig pending | grep -q 'service_broken.service' && pass "the failed key stays staged" || fail "failed key not staged"
	as_user rayconfig discard >/dev/null
	as_user rayconfig undo windows --yes >/dev/null 2>&1
	[ "$(as_user rayconfig get gaps)" = 14 ] && grep -q 'gaps inner 14' "$H/.local/share/rayconfig/dots/sway/config.d/85-settings.conf" &&
		pass "undo windows: gaps back to 14, default browser not touched" || fail "undo windows: gaps=$(as_user rayconfig get gaps)"
	[ "$(as_user rayconfig get default_browser)" = chromium.desktop ] || fail "undo windows changed another category"
	as_user rayconfig undo apps --yes >/dev/null 2>&1
	grep -q '^text/html=firefox.desktop' "$H/.config/mimeapps.list" && pass "undo apps: browser back to firefox" || fail "undo apps"
	as_user rayconfig check >/dev/null 2>&1 && pass "check after undo" || fail "check after undo"
	sums >/tmp/now
	[ "$(unrelated /tmp/before-apply)" = "$(unrelated /tmp/now)" ] &&
		pass "unrelated files still untouched" || fail "unrelated files changed"
}

admin_phase() {
	printf '\nadministrator settings (as root, the container'"'"'s real /etc)\n'
	local out
	out=$(as_user rayconfig now hostname=raybox 2>&1)
	case $out in *dministrator*) pass "a user run refuses admin settings without --admin" ;; *) fail "admin refusal: $out" ;; esac
	as_user rayconfig discard >/dev/null
	mkdir -p /fixture-sys/class/power_supply/BAT0
	echo 100 >/fixture-sys/class/power_supply/BAT0/charge_control_end_threshold
	echo Battery >/fixture-sys/class/power_supply/BAT0/type
	TZ0=$(readlink /etc/localtime) HOST0=$(cat /etc/hostname)
	sums >/tmp/before-admin
	local R=(env HOME=/root PATH=/fakebin:/usr/bin RAYCONFIG_DIR="$H/.local/share/rayconfig" RAYCONFIG_SYSFS=/fixture-sys RAYCONFIG_VALIDATE=0)
	"${R[@]}" "$BIN" set hostname=raybox timezone=Europe/Berlin system_locale=de_DE.UTF-8 lid_action=lock power_key=suspend \
		ntp=on dns=1.1.1.1,9.9.9.9 bt_service=enabled bt_auto_enable=on bt_name=raybt charge_limit=80 >/dev/null
	if out=$("${R[@]}" "$BIN" apply --admin --yes 2>&1); then pass "apply --admin: $(printf '%s' "$out" | head -n1)"; else fail "admin apply: $out"; fi
	[ "$(cat /etc/hostname)" = raybox ] && pass "/etc/hostname" || fail "/etc/hostname"
	[ "$(readlink /etc/localtime)" = /usr/share/zoneinfo/Europe/Berlin ] && pass "/etc/localtime -> Europe/Berlin" || fail "localtime: $(readlink /etc/localtime)"
	grep -q '^LANG=de_DE.UTF-8' /etc/locale.conf && grep -q '^de_DE.UTF-8 UTF-8' /etc/locale.gen && pass "/etc/locale.conf and locale.gen" || fail "locale"
	if [ -e /usr/share/i18n/locales/de_DE ]; then
		locale -a 2>/dev/null | grep -qi '^de_DE.utf8' && pass "locale-gen generated de_DE.UTF-8" || fail "locale-gen did not run"
	else
		fixture "locale-gen ran, but the base image strips locale sources, so nothing was generated"
	fi
	grep -q '^HandleLidSwitch=lock' /etc/systemd/logind.conf.d/60-rayconfig.conf && pass "logind drop-in" || fail "logind drop-in"
	grep -q '^servers=1.1.1.1,9.9.9.9' /etc/NetworkManager/conf.d/60-rayconfig.conf 2>/dev/null && pass "NetworkManager DNS drop-in" || fail "NM drop-in"
	grep -q '^AutoEnable = true' /etc/bluetooth/main.conf && grep -q '^Name = raybt' /etc/bluetooth/main.conf && pass "BlueZ main.conf" || fail "bluez: $(cat /etc/bluetooth/main.conf 2>&1 | head -n3)"
	[ "$(cat /fixture-sys/class/power_supply/BAT0/charge_control_end_threshold)" = 80 ] && fixture "battery charge limit written to a sysfs fixture (no battery here)" || fail "battery fixture"
	grep -q 'charge_control_end_threshold' /etc/udev/rules.d/60-rayconfig-battery.rules && pass "udev rule keeps the limit across boots" || fail "udev rule"
	grep -q 'timedatectl set-ntp true' /tmp/fake.log && fixture "timedatectl set-ntp (fake: no systemd running)"
	grep -q 'systemctl enable --now bluetooth.service' /tmp/fake.log && fixture "bluetooth.service enabled through (fake) systemctl"
	"${R[@]}" "$BIN" apply --admin --yes 2>&1 | grep -q 'Nothing to change' && pass "repeat admin apply is a no-op" || fail "repeat admin apply"
	local tz0=$TZ0 host0=$HOST0
	"${R[@]}" "$BIN" undo region --admin --yes >/dev/null 2>&1
	if [ -n "$tz0" ]; then
		[ "$(readlink /etc/localtime)" = "$tz0" ] && pass "undo region puts back the machine's own time zone ($tz0)" || fail "undo region: $(readlink /etc/localtime)"
	else
		pass "undo region: the image had no /etc/localtime, so the zone stays (the run says so)"
	fi
	! grep -q '^LANG=de_DE' /etc/locale.conf 2>/dev/null && pass "undo region puts back the machine's own language" || fail "undo region: $(cat /etc/locale.conf)"
	"${R[@]}" "$BIN" undo network --admin --yes >/dev/null 2>&1
	[ "$(cat /etc/hostname)" = "$host0" ] && pass "undo network puts back the machine's own hostname" || fail "undo network: $(cat /etc/hostname)"
	"${R[@]}" "$BIN" undo network --admin --yes >/dev/null 2>&1
	[ "$(cat /etc/hostname)" = raybox ] && pass "undo again redoes it" || fail "redo: $(cat /etc/hostname)"
	sums >/tmp/now
	[ "$(unrelated /tmp/before-admin)" = "$(unrelated /tmp/now)" ] &&
		pass "unrelated user and system files untouched" || fail "unrelated files changed by admin apply"
}

after_restart() {
	printf '\nafter a container restart\n'
	as_user rayconfig check >/dev/null 2>&1 && pass "settings still match disk" || fail "check after restart"
	as_user rayconfig apply --yes 2>&1 | grep -q 'Nothing to change' && pass "apply after restart is a no-op" || fail "apply after restart"
	# (docker rewrites its bind-mounted /etc/hostname on restart, so check files it leaves alone)
	grep -q '^HandleLidSwitch=lock' /etc/systemd/logind.conf.d/60-rayconfig.conf && grep -q '^Name = raybt' /etc/bluetooth/main.conf &&
		pass "system files persisted (logind, BlueZ)" || fail "system files lost"
	[ "$(cat "$H/.config/unrelated/notes.txt")" = "keep me" ] && pass "unrelated files persisted" || fail "unrelated lost"
	as_user rayconfig undo --list | grep -q 'gaps' && pass "undo history survives" || fail "journal lost"
}

case $PHASE in
all)
	setup
	install_phase
	import_phase
	failure_phase
	admin_phase
	;;
restart) after_restart ;;
esac
printf '\n'
if [ "$FAIL" -gt 0 ]; then
	printf 'arch-e2e: %d failure(s)\n' "$FAIL"
	exit 1
fi
printf 'arch-e2e: clean\n'
