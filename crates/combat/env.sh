# Puts the Rust toolchain on PATH, by absolute path. Source it, don't run it:
#
#   . crates/combat/env.sh        (or: source crates/combat/env.sh)
#
# The toolchain was installed with rustup (stable, minimal profile + clippy +
# rustfmt) into /home/model/.rustup and /home/model/.cargo.

export RUSTUP_HOME=/home/model/.rustup
export CARGO_HOME=/home/model/.cargo

case ":$PATH:" in
  *":/home/model/.cargo/bin:"*) ;;
  *) export PATH="/home/model/.cargo/bin:$PATH" ;;
esac

if [ ! -x /home/model/.cargo/bin/cargo ]; then
  echo "env.sh: /home/model/.cargo/bin/cargo not found; install rustup first" >&2
fi
