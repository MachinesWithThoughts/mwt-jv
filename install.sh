#!/usr/bin/env bash
set -euo pipefail

script_dir="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
install_dir="${HOME:?HOME must be set}/.local/bin"
build_dir="$script_dir/target"
host_target="$(rustc -vV | sed -n 's/^host: //p')"
if [[ -z "$host_target" ]]; then
    printf 'Could not determine the native Rust target.\n' >&2
    exit 1
fi

# Build for this machine, independently of Cargo's optional cross-compile config.
cargo build --release --locked --target "$host_target" \
    --target-dir "$build_dir" --manifest-path "$script_dir/Cargo.toml"
mkdir -p "$install_dir"
install -m 755 "$build_dir/$host_target/release/mwt-jv" "$install_dir/mwt-jv"
ln -sfn "$install_dir/mwt-jv" "$install_dir/jv"
"$install_dir/mwt-jv" --init-config
printf 'Installed %s\n' "$install_dir/mwt-jv"
case ":${PATH}:" in
    *":${install_dir}:"*) ;;
    *) printf 'Add to your shell profile: export PATH="$HOME/.local/bin:$PATH"\n' ;;
esac
