#!/usr/bin/env bash
# Build the `om` Python extension (om-py, PyO3) and install it into the project venv.
set -euo pipefail
LS="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
# shellcheck disable=SC1091
source "$LS/env.sh"
WHEELS="$OML_ROOT/.cache/wheels"
rm -rf "$WHEELS"; mkdir -p "$WHEELS"
(cd "$LS/om-py" && maturin build --release --interpreter "$OML_VENV/bin/python" -o "$WHEELS")
if command -v uv >/dev/null; then
  uv pip install --python "$OML_VENV/bin/python" --reinstall "$WHEELS"/om-*.whl
else
  "$OML_VENV/bin/python" -m pip install --force-reinstall "$WHEELS"/om-*.whl
fi
"$OML_VENV/bin/python" -c "import om, json; print('om', om.__version__, 'actions', json.loads(om.constants())['actions'])"
