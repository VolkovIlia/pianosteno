#!/usr/bin/env bash
# Install the PianoSteno IME service, Fcitx 5 addon and configs under a user
# prefix. No root, no system paths, and no placeholder artifacts: the addon
# must have been built by scripts/build-fcitx5-addon.sh first.
set -euo pipefail

script_dir="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
root="$(cd -- "$script_dir/.." && pwd)"

usage() {
    cat >&2 <<'EOF'
usage: scripts/install-ime-user.sh --prefix DIR [--write-env]

  --prefix DIR   install under DIR (for example ~/.local)
  --write-env    additionally write ~/.config/environment.d/90-pianosteno.conf
EOF
}

prefix=""
write_env=0
while (($#)); do
    case "$1" in
    --prefix)
        (($# >= 2)) || { usage; exit 2; }
        prefix="$2"
        shift 2
        ;;
    --prefix=*)
        prefix="${1#*=}"
        shift
        ;;
    --write-env)
        write_env=1
        shift
        ;;
    -h | --help)
        usage
        exit 0
        ;;
    *)
        echo "error: unknown argument: $1" >&2
        usage
        exit 2
        ;;
    esac
done

if [[ -z "$prefix" ]]; then
    echo "error: --prefix is required" >&2
    usage
    exit 2
fi
case "$prefix" in
    "~") prefix="$HOME" ;;
    "~/"*) prefix="$HOME/${prefix#\~/}" ;;
esac
case "$prefix" in
    / | /usr | /usr/local | /etc)
        echo "error: refusing system prefix $prefix; use a user prefix such as ~/.local" >&2
        exit 2
        ;;
esac
mkdir -p "$prefix"
prefix="$(cd -- "$prefix" && pwd -P)"

service_bin="${PIANOSTENO_IME_SERVICE_BIN:-}"
if [[ -z "$service_bin" ]]; then
    for candidate in \
        "$root/target/release/pianosteno-ime-service" \
        "$root/target/debug/pianosteno-ime-service" \
        "$root/dist/pianosteno-ime-service" \
        "$root/.deps/pianosteno-ime-service"; do
        if [[ -x "$candidate" ]]; then
            service_bin="$candidate"
            break
        fi
    done
fi
if [[ -z "$service_bin" || ! -x "$service_bin" ]]; then
    echo "error: pianosteno-ime-service not found." >&2
    echo "       Build it with: cargo build --release -p pianosteno-ime-service" >&2
    echo "       or set PIANOSTENO_IME_SERVICE_BIN to the binary path." >&2
    exit 1
fi

addon_so="${PIANOSTENO_FCITX_ADDON:-$root/.deps/build-fcitx5/libpianosteno.so}"
if [[ ! -f "$addon_so" ]]; then
    echo "error: $addon_so not found." >&2
    echo "       Build it first: scripts/build-fcitx5-addon.sh" >&2
    exit 1
fi

addon_conf="$root/.deps/build-fcitx5/pianosteno.conf"
im_conf="$root/.deps/build-fcitx5/pianosteno-inputmethod.conf"
if [[ ! -f "$addon_conf" ]]; then
    addon_conf="$root/packaging/fcitx5/pianosteno-addon.conf.in"
fi
if [[ ! -f "$im_conf" ]]; then
    im_conf="$root/packaging/fcitx5/pianosteno.conf.in"
fi
icon="$root/packaging/fcitx5/fcitx-pianosteno.svg"
if [[ ! -f "$addon_conf" || ! -f "$im_conf" || ! -f "$icon" ]]; then
    echo "error: addon config or icon is missing from the checkout" >&2
    exit 1
fi

install -d "$prefix/bin" "$prefix/lib/fcitx5" \
    "$prefix/share/fcitx5/addon" "$prefix/share/fcitx5/inputmethod" \
    "$prefix/share/icons/hicolor/scalable/apps"
install -m 0755 "$service_bin" "$prefix/bin/pianosteno-ime-service"
install -m 0755 "$addon_so" "$prefix/lib/fcitx5/libpianosteno.so"
install -m 0644 "$addon_conf" "$prefix/share/fcitx5/addon/pianosteno.conf"
install -m 0644 "$im_conf" "$prefix/share/fcitx5/inputmethod/pianosteno.conf"
install -m 0644 "$icon" \
    "$prefix/share/icons/hicolor/scalable/apps/fcitx-pianosteno.svg"

addon_dir="$prefix/lib/fcitx5"
echo "FCITX_ADDON_DIRS=$addon_dir"
echo "installed:"
echo "  $prefix/bin/pianosteno-ime-service"
echo "  $addon_dir/libpianosteno.so"
echo "  $prefix/share/fcitx5/addon/pianosteno.conf"
echo "  $prefix/share/fcitx5/inputmethod/pianosteno.conf"
echo "  $prefix/share/icons/hicolor/scalable/apps/fcitx-pianosteno.svg"

if ((write_env)); then
    env_dir="$HOME/.config/environment.d"
    env_file="$env_dir/90-pianosteno.conf"
    if [[ -e "$env_file" && ! -f "$env_file" ]]; then
        echo "error: $env_file exists and is not a regular file" >&2
        exit 1
    fi
    mkdir -p "$env_dir"
    content="# Written by scripts/install-ime-user.sh
FCITX_ADDON_DIRS=$addon_dir
"
    if [[ -f "$env_file" ]] && printf '%s' "$content" | cmp -s - "$env_file"; then
        echo "unchanged $env_file"
    else
        printf '%s' "$content" >"$env_file"
        echo "wrote $env_file"
    fi
else
    echo "Add this to your session environment:"
    echo "  FCITX_ADDON_DIRS=$addon_dir"
    echo "or re-run with --write-env to write ~/.config/environment.d/90-pianosteno.conf."
fi
