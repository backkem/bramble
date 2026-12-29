#!/bin/sh
# Packs `brambled` releases (decision 0066). The release workflow runs it, and so do the checks
# made by hand, so the two cannot drift. Run from the root of the tree, in POSIX sh (Git Bash on
# Windows).
#
#   pack.sh components <out dir> [<built dir>]
#       Builds the components with `cargo run -p xtask -- build --without-image` (nothing
#       downloaded but crates: no terminal image, which a release does not hold), copies the
#       components a box reads (release/components.txt) from the build's components directory
#       into <out dir>, writes their manifest, <out dir>/SHA256SUMS, and prints the manifest's
#       SHA-256 (the build's own output goes to stderr). With <built dir>, it builds nothing and
#       copies from there instead: from a full build's target/components, the manifest is the
#       same bytes.
#
#   pack.sh archive <tag> <target> <components dir> <out dir>
#       Checks <components dir> against its manifest (and against BRAMBLE_COMPONENTS_SHA256, if
#       set: the manifest hash the components job published), builds brambled for <target> with
#       the tag, the commit and the manifest's hash compiled in, and writes
#       <out dir>/brambled-<tag>-<target>.tar.gz (.zip for Windows) and its .sha256. In it is
#       THIRD-PARTY-LICENCES: the licences of all that others wrote and it holds, the components
#       too (`cargo run -p xtask -- licences`, which fails at a crate whose licence it does not know).
#
#   pack.sh kit <tag> <built dir> <components dir> <out dir>
#       The app kit of that release (decision 0068): what building and composing an app needs and
#       nothing of the system's source. From <built dir>, the full build <components dir> was
#       copied from (checked: each of its components is there, the same bytes): wasmnet's
#       netstack (the visitor, `node-bramble-client.wasm`, is in the release itself: decision
#       0070), with its THIRD-PARTY-LICENCES; from the tree: `wit/` and the apps' recipes
#       (compositions/bramble-app-*.wac);
#       `RELEASE`, naming the tag, the commit and the SHA-256 of <components dir>/SHA256SUMS (the
#       release it goes with); and `SHA256SUMS` of every other file. Writes
#       <out dir>/bramble-app-kit-<tag>.tar.gz and its .sha256.
set -eu

here=$(cd "$(dirname "$0")" && pwd)

die() {
    echo "pack.sh: $*" >&2
    exit 1
}

# The SHA-256 of a file, in hexadecimal: sha256sum on Linux and Git Bash, shasum on macOS.
sha256() {
    if command -v sha256sum >/dev/null 2>&1; then
        sha256sum "$1" | cut -d' ' -f1
    else
        shasum -a 256 "$1" | cut -d' ' -f1
    fi
}

components() {
    out=$1
    from=${2:-}
    if [ -z "$from" ]; then
        cargo run -p xtask -- build --without-image >&2
        from="${CARGO_TARGET_DIR:-target}/components"
    fi
    mkdir -p "$out"
    : > "$out/SHA256SUMS"
    # The list is sorted by name already, so the manifest is (the binary refuses it otherwise).
    grep -v -e '^#' -e '^$' "$here/components.txt" | while read -r file; do
        [ -f "$from/$file" ] || die "$from/$file is missing: not built"
        cp "$from/$file" "$out/$file"
        printf '%s  %s\n' "$(sha256 "$out/$file")" "$file" >> "$out/SHA256SUMS"
    done
    sha256 "$out/SHA256SUMS"
}

# Checks every component of a directory against its manifest, and the manifest against the list.
check_components() {
    dir=$1
    [ -f "$dir/SHA256SUMS" ] || die "$dir has no SHA256SUMS"
    listed=$(grep -v -e '^#' -e '^$' "$here/components.txt")
    named=$(cut -c67- "$dir/SHA256SUMS")
    [ "$listed" = "$named" ] || die "$dir/SHA256SUMS does not name the components release/components.txt lists"
    while read -r hash file; do
        [ "$(sha256 "$dir/$file")" = "$hash" ] || die "$dir/$file does not match its line in SHA256SUMS"
    done < "$dir/SHA256SUMS"
}

archive() {
    tag=$1
    target=$2
    from=$3
    out=$4
    case $tag in
        v[0-9]*.[0-9]*.[0-9]* | dev-*) ;;
        *) die "a tag is v<major>.<minor>.<patch>[-<pre-release>] (or dev-<commit> for a manual run): $tag" ;;
    esac
    check_components "$from"
    manifest=$(sha256 "$from/SHA256SUMS")
    if [ -n "${BRAMBLE_COMPONENTS_SHA256:-}" ] && [ "$BRAMBLE_COMPONENTS_SHA256" != "$manifest" ]; then
        die "the components' manifest is $manifest, not the $BRAMBLE_COMPONENTS_SHA256 the components job published"
    fi
    commit=${GITHUB_SHA:-$(git rev-parse HEAD)}

    name="brambled-$tag-$target"
    stage="$out/$name"
    rm -rf "$stage"
    mkdir -p "$stage/components"
    # Before what the target asks of cargo below: this is a program for the machine that builds.
    cargo run --locked -p xtask -- licences "$stage/THIRD-PARTY-LICENCES" brambled "$target" >&2

    case $target in
        *-windows-msvc)
            exe=brambled.exe
            # The C runtime linked in: no Visual C++ redistributable needed on a fresh system.
            export RUSTFLAGS="${RUSTFLAGS:-} -C target-feature=+crt-static"
            ;;
        *-linux-musl)
            exe=brambled
            # wasmtime's build compiles a little C, which for musl needs musl's compiler
            # (`musl-gcc`, Debian's and Ubuntu's `musl-tools`), not the system's.
            cc_var=CC_$(echo "$target" | tr - _)
            export "$cc_var=${MUSL_CC:-musl-gcc}"
            ;;
        *) exe=brambled ;;
    esac
    BRAMBLE_RELEASE=$tag BRAMBLE_COMMIT=$commit BRAMBLE_COMPONENTS_SHA256=$manifest \
        cargo build --release --locked -p brambled --target "$target"

    cp "${CARGO_TARGET_DIR:-target}/$target/release/$exe" "$stage/$exe"
    cut -c67- "$from/SHA256SUMS" | while read -r file; do
        cp "$from/$file" "$stage/components/$file"
    done
    cp "$from/SHA256SUMS" "$stage/components/"
    cp "$here/README.md" "$stage/README.md"
    cp "$here/UPGRADING.md" "$stage/UPGRADING.md"
    cp LICENSE-APACHE LICENSE-MIT "$stage/"
    (
        cd "$out"
        case $target in
            *-windows-*)
                file="$name.zip"
                rm -f "$file"
                if command -v 7z > /dev/null 2>&1; then
                    7z a -tzip "$file" "$name" > /dev/null
                else
                    # Windows' own tar (bsdtar, in Windows since 10, version 1803) writes a zip
                    # when the name says so.
                    "${SYSTEMROOT:-/c/Windows}/System32/tar.exe" -a -cf "$file" "$name"
                fi
                ;;
            *)
                file="$name.tar.gz"
                tar -czf "$file" "$name"
                ;;
        esac
        printf '%s  %s\n' "$(sha256 "$file")" "$file" > "$file.sha256"
        rm -rf "$name"
        echo "$out/$file"
    )
}

kit() {
    tag=$1
    built=$2
    from=$3
    out=$4
    case $tag in
        v[0-9]*.[0-9]*.[0-9]* | dev-*) ;;
        *) die "a tag is v<major>.<minor>.<patch>[-<pre-release>] (or dev-<commit> for a manual run): $tag" ;;
    esac
    check_components "$from"
    # The same build: the release's components are the built directory's, byte for byte.
    while read -r hash file; do
        [ "$(sha256 "$built/$file")" = "$hash" ] || die "$built/$file is not the release's: not the build $from was copied from"
    done < "$from/SHA256SUMS"
    manifest=$(sha256 "$from/SHA256SUMS")
    commit=${GITHUB_SHA:-$(git rev-parse HEAD)}

    name="bramble-app-kit-$tag"
    stage="$out/$name"
    rm -rf "$stage"
    mkdir -p "$stage/compositions"
    [ -f "$built/netstack.wasm" ] || die "$built/netstack.wasm is missing: not built"
    cp "$built/netstack.wasm" "$stage/netstack.wasm"
    cp -R wit "$stage/wit"
    cp compositions/bramble-app-*.wac "$stage/compositions/"
    cp "$here/kit-README.md" "$stage/README.md"
    cp LICENSE-APACHE LICENSE-MIT "$stage/"
    cargo run --locked -p xtask -- licences "$stage/THIRD-PARTY-LICENCES" kit >&2
    printf 'release=%s commit=%s components=%s\n' "$tag" "$commit" "$manifest" > "$stage/RELEASE"
    (
        cd "$stage"
        # Written beside the stage, then moved in: the list is of every other file.
        find . -type f | sed 's|^\./||' | LC_ALL=C sort | while read -r file; do
            printf '%s  %s\n' "$(sha256 "$file")" "$file"
        done > ../SHA256SUMS.kit
        mv ../SHA256SUMS.kit SHA256SUMS
    )
    (
        cd "$out"
        file="$name.tar.gz"
        tar -czf "$file" "$name"
        printf '%s  %s\n' "$(sha256 "$file")" "$file" > "$file.sha256"
        rm -rf "$name"
        echo "$out/$file"
    )
}

case ${1:-} in
    components)
        [ $# -eq 2 ] || [ $# -eq 3 ] || die "usage: pack.sh components <out dir> [<built dir>]"
        components "$2" "${3:-}"
        ;;
    archive)
        [ $# -eq 5 ] || die "usage: pack.sh archive <tag> <target> <components dir> <out dir>"
        archive "$2" "$3" "$4" "$5"
        ;;
    kit)
        [ $# -eq 5 ] || die "usage: pack.sh kit <tag> <built dir> <components dir> <out dir>"
        kit "$2" "$3" "$4" "$5"
        ;;
    *) die "usage: pack.sh components ... | pack.sh archive ... | pack.sh kit ..." ;;
esac
