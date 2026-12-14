#!/usr/bin/env bash
# sway-validate — render the sway config from an empty profile and from a
# kitchen-sink profile (a non-default value for every setting, `rayconfig
# _sample`) and have sway itself check both. Works in a scratch HOME and a
# scratch copy of the repo; needs sway and a built rayconfig (cargo).
set -uo pipefail

ROOT=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)
command -v sway >/dev/null 2>&1 || { echo "sway-validate: sway is not installed; skipped"; exit 0; }
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
cargo build --quiet --release --locked --manifest-path "$ROOT/settings/Cargo.toml" --target-dir "$tmp/target" || exit 1
RC=$tmp/target/release/rayconfig
FAIL=0

mkdir -p "$tmp/repo"
git -C "$ROOT" ls-files -z | (cd "$ROOT" && xargs -0 tar -cf -) | tar -xf - -C "$tmp/repo"
mkdir -m 700 "$tmp/run"
for profile in empty kitchen-sink; do
	h=$tmp/home-$profile
	mkdir -p "$h/.config"
	ln -sfn "$tmp/repo/dots/sway" "$h/.config/sway"
	export HOME=$h RAYCONFIG_DIR=$tmp/repo XDG_RUNTIME_DIR=$tmp/run WLR_BACKENDS=headless WLR_RENDERER=pixman
	unset XDG_CONFIG_HOME XDG_STATE_HOME XDG_DATA_HOME
	rm -f "$tmp/repo/dots/sway/config.d/85-settings.conf"
	"$tmp/repo/bin/gen-theme" sunset >/dev/null 2>&1 || { echo "  FAIL gen-theme"; FAIL=1; continue; }
	if [ "$profile" = kitchen-sink ]; then
		"$RC" _sample >"$tmp/sample"
		"$RC" import "$tmp/sample" --machine >/dev/null 2>&1
	fi
	"$RC" apply --yes --keep-going --no-reload >"$tmp/apply.log" 2>&1
	"$RC" render >>"$tmp/apply.log" 2>&1
	n=$(grep -c . "$tmp/repo/dots/sway/config.d/85-settings.conf")
	[ "$profile" = kitchen-sink ] && cp "$tmp/repo/dots/sway/config.d/85-settings.conf" "${KEEP:-/dev/null}" 2>/dev/null
	if out=$(sway --validate -c "$h/.config/sway/config" 2>&1); then
		printf '  ok   sway --validate: %s profile (%s settings lines)\n' "$profile" "$n"
	else
		printf '  FAIL sway --validate: %s profile\n%s\n' "$profile" "$(printf '%s' "$out" | grep -E 'ERROR' | head -n8)"
		FAIL=1
	fi
done
exit "$FAIL"
