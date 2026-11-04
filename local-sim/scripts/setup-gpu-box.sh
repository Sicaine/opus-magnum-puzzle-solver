#!/usr/bin/env bash
# One-time setup of the training machine (Linux, NVIDIA driver installed, two RTX 4090s).
#
# Everything is installed INSIDE local-sim/ (see env.sh): Rust toolchain, uv, a standalone Python,
# the venv with CUDA PyTorch, caches, the leaderboard data (demonstrations), omsim (record verifier)
# and training runs. Only the NVIDIA driver and a C toolchain (build-essential, git, curl) are taken
# from the system.
#
#   bash local-sim/scripts/setup-gpu-box.sh               # CUDA wheels cu128 by default
#   CUDA=cu126 PYVER=3.12 bash local-sim/scripts/setup-gpu-box.sh
set -euo pipefail

LS="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
# shellcheck disable=SC1091
source "$LS/env.sh"
CUDA="${CUDA:-cu128}"     # PyTorch wheel index: cu126, cu128, … (see pytorch.org)
PYVER="${PYVER:-3.12}"

say() { printf '\n\033[1m== %s\033[0m\n' "$*"; }

say "system"
nvidia-smi --query-gpu=index,name,memory.total,driver_version --format=csv || { echo "nvidia-smi not found: install the NVIDIA driver first"; exit 1; }
echo "cores: $(nproc)   RAM: $(free -g | awk '/Mem:/ {print $2}') GB   project: $OML_ROOT ($(df -h "$OML_ROOT" | awk 'NR==2 {print $4}') free)"
for tool in git curl cc make; do command -v "$tool" >/dev/null || MISSING="${MISSING:-} $tool"; done
if [ -n "${MISSING:-}" ]; then
  echo "missing system tools:${MISSING}  ->  sudo apt-get install -y build-essential git curl"; exit 1
fi

say "rust (in $RUSTUP_HOME)"
if [ ! -x "$CARGO_HOME/bin/cargo" ]; then
  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --no-modify-path
fi
cargo --version

say "uv + python $PYVER (in $OML_TOOLCHAIN)"
if [ ! -x "$UV_INSTALL_DIR/uv" ]; then
  curl -LsSf https://astral.sh/uv/install.sh | env UV_UNMANAGED_INSTALL="$UV_INSTALL_DIR" sh
fi
uv --version
uv python install "$PYVER"
[ -x "$OML_VENV/bin/python" ] || uv venv --python "$PYVER" "$OML_VENV"

say "python packages (in $OML_VENV)"
uv pip install --python "$OML_VENV/bin/python" torch --index-url "https://download.pytorch.org/whl/$CUDA"
uv pip install --python "$OML_VENV/bin/python" -r "$LS/trainer/requirements.txt"
python - <<'PY'
import sys, torch
print("python", sys.version.split()[0], "at", sys.executable)
print("torch", torch.__version__, "CUDA", torch.version.cuda, "GPUs:", [torch.cuda.get_device_name(i) for i in range(torch.cuda.device_count())])
assert torch.cuda.is_available(), "CUDA is not available to PyTorch"
PY

say "build: server + om extension"
(cd "$LS" && cargo build --release)
bash "$LS/scripts/build-om.sh"
(cd "$LS" && cargo test --release -q 2>&1 | tail -3)

say "data (in $OML_DATA)"
mkdir -p "$OML_DATA" "$OML_RUNS"
[ -d "$OML_DATA/om-leaderboard" ] || git clone --depth 1 https://github.com/zachtronics-leaderboards/om-leaderboard "$OML_DATA/om-leaderboard"
if [ ! -d "$OML_DATA/omsim" ]; then
  git clone --depth 1 https://github.com/ianh/omsim "$OML_DATA/omsim"
  (cd "$OML_DATA/omsim" && make -j"$(nproc)" omsim >/dev/null 2>&1) || echo "omsim build failed (only needed to verify records)"
fi
"$CARGO_TARGET_DIR/release/opus-lab" verify --repo "$OML_DATA/om-leaderboard" | sed -n '/^records/,/^area/p'

say "smoke test"
bash "$LS/scripts/smoke-test.sh"

cat <<MSG

Setup done; everything lives in $OML_ROOT. Start training:
  source $LS/env.sh
  cd $LS && ./target/release/opus-lab serve --port 8765 &     # UI: http://<host>:8765/#training
  cd $LS/trainer && python -m oml.train --server http://localhost:8765 --profile 2x4090 \\
      --leaderboard-repo \$OML_DATA/om-leaderboard
MSG
