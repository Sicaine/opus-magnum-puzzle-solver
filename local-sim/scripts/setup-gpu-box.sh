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
CPU_ONLY="${CPU_ONLY:-0}" # 1 = no GPU (testing the setup on another machine)
CUDA="${CUDA:-cu128}"     # PyTorch wheel index: cu126, cu128, … (see pytorch.org)
[ "$CPU_ONLY" = 1 ] && CUDA=cpu
PYVER="${PYVER:-3.12}"

say() { printf '\n\033[1m== %s\033[0m\n' "$*"; }

say "system"
if [ "$CPU_ONLY" != 1 ]; then
  nvidia-smi --query-gpu=index,name,memory.total,driver_version --format=csv || { echo "nvidia-smi not found: install the NVIDIA driver first (or CPU_ONLY=1)"; exit 1; }
fi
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
# PyTorch: the CUDA build of torch comes from PyTorch's index, but that index links its nvidia-*
# wheels to pypi.nvidia.com, which is slow or unreachable from many networks. The identical wheels
# are on PyPI, so: resolve the full set once against PyTorch's index (metadata only), install torch
# itself from PyTorch and every other pinned package from PyPI. Skipped when a working torch is
# already installed, so reruns of this script download nothing again.
PYB="$OML_VENV/bin/python"
if "$PYB" -c "import torch, sys; sys.exit(0 if (torch.version.cuda or '$CUDA' == 'cpu') else 1)" 2>/dev/null; then
  echo "torch already installed: $("$PYB" -c 'import torch; print(torch.__version__)')"
else
  LOCK="$OML_ROOT/.cache/torch-lock"; mkdir -p "$LOCK"
  echo torch > "$LOCK/in.txt"
  uv pip compile -q --python "$PYB" --index-url "https://download.pytorch.org/whl/$CUDA" --no-header --no-annotate -o "$LOCK/all.txt" "$LOCK/in.txt"
  grep -E '^torch==' "$LOCK/all.txt" > "$LOCK/torch.txt"
  grep -vE '^torch==' "$LOCK/all.txt" > "$LOCK/deps.txt"
  echo "torch: $(cat "$LOCK/torch.txt"); $(wc -l < "$LOCK/deps.txt") dependencies from PyPI"
  for attempt in 1 2 3 4 5; do
    uv pip install --python "$PYB" --no-deps --index-url https://pypi.org/simple -r "$LOCK/deps.txt" \
      && uv pip install --python "$PYB" --no-deps --index-url "https://download.pytorch.org/whl/$CUDA" -r "$LOCK/torch.txt" \
      && break
    [ "$attempt" = 5 ] && { echo "downloads kept failing; rerun this script (finished wheels are kept in $UV_CACHE_DIR)"; exit 1; }
    echo "download interrupted (attempt $attempt/5); retrying in 10 s, finished wheels are reused…"; sleep 10
  done
fi
uv pip install --python "$OML_VENV/bin/python" -r "$LS/trainer/requirements.txt"
CPU_ONLY="$CPU_ONLY" python - <<'PY'
import os, sys, torch
print("python", sys.version.split()[0], "at", sys.executable)
print("torch", torch.__version__, "CUDA", torch.version.cuda, "GPUs:", [torch.cuda.get_device_name(i) for i in range(torch.cuda.device_count())])
assert os.environ.get("CPU_ONLY") == "1" or torch.cuda.is_available(), "CUDA is not available to PyTorch"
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
# the leaderboard's best machines per puzzle, for the seeded puzzle set (Race tab: "Leaderboard, seeded")
(cd "$LS" && "$CARGO_TARGET_DIR/release/opus-lab" seeds --repo "$OML_DATA/om-leaderboard" --out data/record-seeds.json)

say "smoke test"
bash "$LS/scripts/smoke-test.sh"

cat <<MSG

Setup done; everything lives in $OML_ROOT. Start training:
  source $LS/env.sh
  cd $LS && ./target/release/opus-lab serve --port 8765 &     # UI: http://<host>:8765/#training
  cd $LS/trainer && python -m oml.train --server http://localhost:8765 --profile 2x4090 \\
      --leaderboard-repo \$OML_DATA/om-leaderboard
MSG
