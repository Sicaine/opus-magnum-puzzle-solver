# Source this file (`source local-sim/env.sh`) to use the project-local toolchain.
# Everything the project installs lives under local-sim/: Rust (rustup + cargo), uv, a standalone
# Python, the venv with PyTorch, all caches, the leaderboard data and the training runs. Nothing is
# written to $HOME or system directories, so the whole project can live on its own partition.
# Only the NVIDIA driver and a C linker (build-essential) come from the system.

OML_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]:-$0}")" && pwd)"
export OML_ROOT
export OML_TOOLCHAIN="$OML_ROOT/.toolchain"
export OML_VENV="$OML_ROOT/.venv"
export OML_DATA="$OML_ROOT/data"
export OML_RUNS="$OML_ROOT/runs"

# Rust
export RUSTUP_HOME="$OML_TOOLCHAIN/rustup"
export CARGO_HOME="$OML_TOOLCHAIN/cargo"
export CARGO_TARGET_DIR="$OML_ROOT/target"
# uv + standalone Python
export UV_INSTALL_DIR="$OML_TOOLCHAIN/bin"
export UV_PYTHON_INSTALL_DIR="$OML_TOOLCHAIN/python"
export UV_CACHE_DIR="$OML_ROOT/.cache/uv"
export UV_PYTHON_PREFERENCE=only-managed
# ignore machine-wide package-index settings (e.g. an extra pypi.nvidia.com index on NVIDIA images):
# PyTorch's own index serves torch and every nvidia-* wheel it needs
export UV_NO_CONFIG=1
unset UV_INDEX UV_INDEX_URL UV_DEFAULT_INDEX UV_EXTRA_INDEX_URL PIP_INDEX_URL PIP_EXTRA_INDEX_URL PIP_CONFIG_FILE
# the CUDA wheels are large (torch ~900 MB, cuDNN/cuBLAS several hundred MB): long timeouts, retries,
# few parallel downloads so each one gets bandwidth. Finished wheels stay in .cache/uv, so a rerun
# only downloads what is still missing.
export UV_HTTP_TIMEOUT=900
export UV_HTTP_RETRIES=10
export UV_CONCURRENT_DOWNLOADS=2
# caches that would otherwise land in ~/.cache
export XDG_CACHE_HOME="$OML_ROOT/.cache"
export PIP_CACHE_DIR="$OML_ROOT/.cache/pip"
export TORCH_HOME="$OML_ROOT/.cache/torch"
export TRITON_CACHE_DIR="$OML_ROOT/.cache/triton"
export TORCHINDUCTOR_CACHE_DIR="$OML_ROOT/.cache/inductor"
export CUDA_CACHE_PATH="$OML_ROOT/.cache/nv"
export MPLCONFIGDIR="$OML_ROOT/.cache/matplotlib"
export PYTHONPYCACHEPREFIX="$OML_ROOT/.cache/pycache"
export TMPDIR="$OML_ROOT/.cache/tmp"
mkdir -p "$TMPDIR"

export VIRTUAL_ENV="$OML_VENV"
export PATH="$OML_VENV/bin:$CARGO_HOME/bin:$UV_INSTALL_DIR:$PATH"
