#!/usr/bin/env bash
set -euo pipefail

repo_dir="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
fixture="$(mktemp -d)"
trap 'rm -rf "$fixture"' EXIT
mkdir -p "$fixture/repo" "$fixture/bin"
cp "$repo_dir/install.sh" "$repo_dir/build.sh" "$fixture/repo/"
cat > "$fixture/bin/rustc" <<'STUB'
#!/usr/bin/env bash
printf 'host: fixture-host\n'
STUB
cat > "$fixture/bin/cargo" <<'STUB'
#!/usr/bin/env bash
set -euo pipefail
printf '%s\n' "$@" > "$CARGO_ARGUMENTS"
build_dir=''
while [[ $# -gt 0 ]]; do
    case "$1" in
        --target-dir) build_dir="$2"; shift 2 ;;
        *) shift ;;
    esac
done
if [[ -n "$build_dir" ]]; then
    mkdir -p "$build_dir/fixture-host/release"
    printf '#!/usr/bin/env bash\n[[ "$1" == "--init-config" ]]\n' > "$build_dir/fixture-host/release/mwt-jv"
    chmod +x "$build_dir/fixture-host/release/mwt-jv"
fi
STUB
chmod +x "$fixture/bin/cargo" "$fixture/bin/rustc"
export PATH="$fixture/bin:$PATH"
export CARGO_ARGUMENTS="$fixture/cargo-arguments"

for scenario in absent owned regular symlink dangling directory; do
    export HOME="$fixture/home-$scenario"
    bin="$HOME/.local/bin"
    mkdir -p "$bin"
    case "$scenario" in
        owned) ln -s "$bin/mwt-jv" "$bin/jv" ;;
        regular) printf 'unrelated executable\n' > "$bin/jv"; chmod +x "$bin/jv" ;;
        symlink) printf 'unrelated target\n' > "$HOME/other"; ln -s "$HOME/other" "$bin/jv" ;;
        dangling) ln -s "$HOME/missing" "$bin/jv" ;;
        directory) mkdir "$bin/jv"; printf 'keep\n' > "$bin/jv/content" ;;
    esac
    bash "$fixture/repo/install.sh" > "$fixture/output" 2>&1
    case "$scenario" in
        absent|owned) [[ -L "$bin/jv" && "$(readlink "$bin/jv")" == "$bin/mwt-jv" ]] ;;
        regular) [[ ! -L "$bin/jv" && -x "$bin/jv" && "$(cat "$bin/jv")" == 'unrelated executable' ]] ;;
        symlink) [[ "$(readlink "$bin/jv")" == "$HOME/other" && "$(cat "$HOME/other")" == 'unrelated target' ]] ;;
        dangling) [[ -L "$bin/jv" && "$(readlink "$bin/jv")" == "$HOME/missing" ]] ;;
        directory) [[ -d "$bin/jv" && "$(cat "$bin/jv/content")" == 'keep' ]] ;;
    esac
    if [[ "$scenario" != absent && "$scenario" != owned ]]; then
        grep -q 'Preserved existing' "$fixture/output"
    fi
    printf 'PASS installer alias: %s\n' "$scenario"
done

bash "$fixture/repo/build.sh" --offline --target fixture-host
expected=(build --release --locked --manifest-path "$fixture/repo/Cargo.toml" --offline --target fixture-host)
printf '%s\n' "${expected[@]}" > "$fixture/expected-arguments"
cmp "$fixture/expected-arguments" "$CARGO_ARGUMENTS"
printf 'PASS build wrapper forwards Cargo options\n'
