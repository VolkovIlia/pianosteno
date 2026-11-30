#!/usr/bin/env bash
# Build the PianoSteno Fcitx 5 addon without root and without touching system
# paths. The Fcitx SDK is taken from FCITX5_SDK_DIR, from pkg-config, or from
# Fedora RPMs downloaded and extracted into .deps/fcitx5.
set -euo pipefail

script_dir="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
root="$(cd -- "$script_dir/.." && pwd)"
cd "$root"

deps="$root/.deps"
rpm_dir="$deps/rpms"
sdk_root="$deps/fcitx5"
build_dir="$deps/build-fcitx5"
sdk_prefix=""
sdk_source=""

relocate_extracted_sdk() {
    local sdk_prefix_dir="$1"
    local cmake_file
    # The generated Fcitx5 target files embed absolute /usr/include paths.
    # Rewrite only those include paths so a relocated SDK works. Idempotent:
    # the rewritten value no longer matches the pattern.
    while IFS= read -r -d '' cmake_file; do
        sed -i "s|\"/usr/include/Fcitx5|\"$sdk_prefix_dir/include/Fcitx5|g" \
            "$cmake_file"
    done < <(find "$sdk_prefix_dir" -path '*/cmake/*' \
                  -name 'Fcitx5*Targets.cmake' -print0 2>/dev/null)
}

download_and_extract_sdk() {
    mkdir -p "$rpm_dir"
    if [[ ! -f "$sdk_root/usr/lib64/cmake/Fcitx5Core/Fcitx5CoreConfig.cmake" &&
          ! -f "$sdk_root/usr/lib/cmake/Fcitx5Core/Fcitx5CoreConfig.cmake" ]]; then
        local arch
        arch="$(uname -m)"
        if ! compgen -G "$rpm_dir/fcitx5-devel-*.$arch.rpm" >/dev/null ||
           ! compgen -G "$rpm_dir/fcitx5-libs-*.$arch.rpm" >/dev/null ||
           ! compgen -G "$rpm_dir/fcitx5-[0-9]*.$arch.rpm" >/dev/null; then
            echo "Fetching fcitx5-devel, fcitx5 and fcitx5-libs into $rpm_dir" >&2
            if ! dnf -y download --destdir "$rpm_dir" \
                    fcitx5-devel fcitx5 fcitx5-libs; then
                echo "error: cannot download the Fcitx 5 SDK. Install fcitx5-devel" >&2
                echo "       or set FCITX5_SDK_DIR to a prefix containing" >&2
                echo "       lib64/cmake/Fcitx5Core and lib64/libFcitx5*.so." >&2
                exit 1
            fi
        fi

        mkdir -p "$sdk_root"
        local rpm
        for rpm in "$rpm_dir"/*"$arch".rpm; do
            [[ -f "$rpm" ]] || continue
            ( cd "$sdk_root" && rpm2cpio "$rpm" | cpio -idmu --quiet )
        done
    fi
    relocate_extracted_sdk "$sdk_root/usr"
    sdk_prefix="$sdk_root/usr"
    sdk_source="extracted RPMs"
}

if [[ -n "${FCITX5_SDK_DIR:-}" ]]; then
    sdk_prefix="$FCITX5_SDK_DIR"
    if [[ -d "$FCITX5_SDK_DIR/usr/lib64/cmake/Fcitx5Core" ||
          -d "$FCITX5_SDK_DIR/usr/lib/cmake/Fcitx5Core" ]]; then
        sdk_prefix="$FCITX5_SDK_DIR/usr"
    fi
    if [[ ! -f "$sdk_prefix/lib64/cmake/Fcitx5Core/Fcitx5CoreConfig.cmake" &&
          ! -f "$sdk_prefix/lib/cmake/Fcitx5Core/Fcitx5CoreConfig.cmake" ]]; then
        echo "error: FCITX5_SDK_DIR=$FCITX5_SDK_DIR has no Fcitx5Core cmake package" >&2
        exit 1
    fi
    case "$sdk_prefix" in
        /usr | /usr/local) ;;
        *)
            if [[ -w "$sdk_prefix" ]]; then
                relocate_extracted_sdk "$sdk_prefix"
            fi
            ;;
    esac
    sdk_source="FCITX5_SDK_DIR=$FCITX5_SDK_DIR"
elif pkg-config --exists Fcitx5Core 2>/dev/null &&
     pkg-config --exists Fcitx5Utils 2>/dev/null; then
    sdk_source="pkg-config channels"
else
    download_and_extract_sdk
fi

if [[ -z "$sdk_source" ]]; then
    echo "error: no Fcitx 5 SDK source selected" >&2
    exit 1
fi
echo "Using Fcitx 5 SDK: $sdk_source" >&2

cmake_args=(
    -S "$root/packaging/fcitx5"
    -B "$build_dir"
    -DCMAKE_BUILD_TYPE=Release
    -DCMAKE_INSTALL_PREFIX="$HOME/.local"
    -DFCITX_INSTALL_ADDONDIR="$HOME/.local/lib/fcitx5"
    -DFCITX_INSTALL_PKGDATADIR="$HOME/.local/share/fcitx5"
)
if [[ -n "$sdk_prefix" ]]; then
    cmake_args+=("-DCMAKE_PREFIX_PATH=$sdk_prefix")
fi

cmake "${cmake_args[@]}"
cmake --build "$build_dir" --parallel

addon_so="$build_dir/libpianosteno.so"
if [[ ! -f "$addon_so" ]]; then
    echo "error: build completed but $addon_so does not exist" >&2
    exit 1
fi
if ! nm -D "$addon_so" | grep -q 'fcitx_addon_factory'; then
    echo "error: $addon_so does not export the fcitx_addon_factory symbol" >&2
    nm -D "$addon_so" >&2 || true
    exit 1
fi

echo "PASS: built $addon_so"
echo "Install for the current user with: scripts/install-ime-user.sh --prefix \"$HOME/.local\""
