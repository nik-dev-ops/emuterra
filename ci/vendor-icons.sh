#!/usr/bin/env bash
# Re-download the vendored icon set.
#
# Usage: bash ci/vendor-icons.sh

set -euo pipefail

if [[ "${1:-}" != "--check" ]]; then
    echo "Usage: bash ci/vendor-icons.sh --check" >&2
    echo "Icons are original source assets; this check does not download or overwrite them." >&2
    exit 2
fi

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
python -c 'import pathlib, sys, tomllib; d=pathlib.Path(sys.argv[1]); m=tomllib.loads((d/"MANIFEST.toml").read_text(encoding="utf-8")); used={v["file"] for v in m["icons"].values()}; actual={p.name for p in d.glob("*.svg")}; license_text=(d/"LICENSE").read_text(encoding="utf-8"); missing=used-actual; unused=actual-used; assert not missing and not unused, f"manifest/source mismatch: missing={sorted(missing)}, unused={sorted(unused)}"; assert "Copyright (c) 2026 Emuterra contributors" in license_text, "original icon copyright notice missing"; print(f"ICONS {len(actual)}  MANIFEST MATCHES")' "$ROOT/assets/icons"
