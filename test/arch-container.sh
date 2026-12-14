#!/usr/bin/env bash
# arch-container — run test/arch-e2e.sh in a throwaway archlinux:latest
# container, then restart that container and check that everything persisted.
# Needs docker and cargo on the host; touches nothing on the host but a build
# directory in /tmp. The container is removed at the end.
set -euo pipefail

ROOT=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)
OUT=${TMPDIR:-/tmp}/rayconfig-e2e
mkdir -p "$OUT/bin"
cargo build --quiet --release --locked --manifest-path "$ROOT/settings/Cargo.toml" --target-dir "$OUT/target"
cp "$OUT/target/release/rayconfig" "$OUT/bin/rayconfig"

name=rayconfig-e2e-$$
trap 'docker rm -f "$name" >/dev/null 2>&1 || true' EXIT
docker run -d --name "$name" -v "$ROOT:/src:ro" -v "$OUT/bin:/rayconfig-bin:ro" archlinux:latest sleep infinity >/dev/null
docker exec "$name" bash /src/test/arch-e2e.sh all
docker restart "$name" >/dev/null
docker exec "$name" bash /src/test/arch-e2e.sh restart
