# Rust toolchain environment, by absolute path. Source it (don't execute it):
#
#   . /workspace/game-project/crates/world/env.sh
#
# Puts the installed stable toolchain first on PATH:
#   /home/model/.rustup/toolchains/stable-x86_64-unknown-linux-gnu/bin   rustc, cargo, cargo-clippy, clippy-driver, rustdoc
#   /home/model/.cargo/bin                                               rustup (and its proxies)
# and pins RUSTUP_HOME, CARGO_HOME and RUSTUP_TOOLCHAIN so every tool agrees on
# the same toolchain. Sourcing it twice does not add the paths twice.

WORLD_RUSTUP_HOME=/home/model/.rustup
WORLD_CARGO_HOME=/home/model/.cargo
WORLD_TOOLCHAIN=stable-x86_64-unknown-linux-gnu
WORLD_TOOLCHAIN_BIN=/home/model/.rustup/toolchains/stable-x86_64-unknown-linux-gnu/bin
WORLD_CARGO_BIN=/home/model/.cargo/bin

# Executed instead of sourced: the exports would be lost with this process.
if [ -n "${BASH_VERSION:-}" ] && [ "${BASH_SOURCE[0]}" = "$0" ]; then
  echo "env.sh: source this file instead: . $0" >&2
  exit 1
fi

world_env_ok=1
for tool in "$WORLD_TOOLCHAIN_BIN/rustc" "$WORLD_TOOLCHAIN_BIN/cargo" "$WORLD_TOOLCHAIN_BIN/cargo-clippy" "$WORLD_CARGO_BIN/rustup"; do
  if [ ! -x "$tool" ]; then
    echo "env.sh: missing $tool (is the toolchain installed in $WORLD_RUSTUP_HOME?)" >&2
    world_env_ok=0
  fi
done

if [ "$world_env_ok" = 1 ]; then
  export RUSTUP_HOME="$WORLD_RUSTUP_HOME"
  export CARGO_HOME="$WORLD_CARGO_HOME"
  export RUSTUP_TOOLCHAIN="$WORLD_TOOLCHAIN"
  case ":$PATH:" in *":$WORLD_CARGO_BIN:"*) ;; *) PATH="$WORLD_CARGO_BIN:$PATH" ;; esac
  case ":$PATH:" in *":$WORLD_TOOLCHAIN_BIN:"*) ;; *) PATH="$WORLD_TOOLCHAIN_BIN:$PATH" ;; esac
  export PATH
fi
unset world_env_ok tool
# Return status of `. env.sh`: 0 when the toolchain is usable.
[ -x "$WORLD_TOOLCHAIN_BIN/cargo" ]
