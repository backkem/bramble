#!/bin/sh
# Installs brambled, the native host of a Bramble box, from the releases of
# https://github.com/backkem/bramble, on Linux and macOS (decision 0066):
#
#   curl -fsSL https://raw.githubusercontent.com/backkem/bramble/main/install.sh | sh
#
# It works out this machine's build, downloads it and its SHA-256 from the release, refuses it
# unless the two agree, checks that it starts here, and only then puts it in ~/.bramble/bin. It
# asks for no privileges, changes no profile, PATH or setting, and sends nothing but the requests
# for the release's files. Run again, it replaces ~/.bramble/bin with the newest release and
# leaves everything else in ~/.bramble alone. To remove everything: rm -rf ~/.bramble.
#
#   BRAMBLE_VERSION=v0.1.0-preview.1   that release instead of the newest
#   BRAMBLE_HOME=<dir>                 instead of ~/.bramble
#   BRAMBLE_RELEASES, BRAMBLE_API      where the releases' files are, and where to ask for the
#                                      newest (for mirrors and tests)
#
# The whole script is one function, called on its last line: a download cut short runs nothing.

main() {
    set -eu
    repo=backkem/bramble
    releases=${BRAMBLE_RELEASES:-https://github.com/$repo/releases}
    api=${BRAMBLE_API:-https://api.github.com/repos/$repo}
    home=${BRAMBLE_HOME:-$HOME/.bramble}

    target=$(target)
    mkdir -p "$home"
    tmp=$(mktemp -d "$home/.install.XXXXXX")
    trap 'rm -rf "$tmp"' EXIT

    tag=${BRAMBLE_VERSION:-}
    if [ -z "$tag" ]; then
        # The newest release, pre-releases included (GitHub's "latest" skips them).
        fetch "$api/releases?per_page=1" "$tmp/releases.json" ||
            die "GitHub's API did not say which release is the newest: it limits requests without a login per address, and a shared network may have used them up. Name a release instead, from https://github.com/$repo/releases: BRAMBLE_VERSION=<tag>"
        tag=$(grep -o '"tag_name": *"[^"]*"' "$tmp/releases.json" | head -n 1 | sed 's/.*"\([^"]*\)"$/\1/')
        [ -n "$tag" ] || die "could not read the newest release from GitHub's answer. Name one instead, from https://github.com/$repo/releases: BRAMBLE_VERSION=<tag>"
    fi
    case $tag in
        v[0-9]*) case $tag in *[!A-Za-z0-9.-]*) die "not a release tag: $tag" ;; esac ;;
        *) die "not a release tag: $tag (a tag is like v0.1.0-preview.1)" ;;
    esac

    name="brambled-$tag-$target"
    url="$releases/download/$tag/$name.tar.gz"
    say "downloading $url"
    fetch "$url" "$tmp/$name.tar.gz" || die "could not download $url"
    fetch "$url.sha256" "$tmp/$name.tar.gz.sha256" || die "could not download $url.sha256"
    want=$(cut -d' ' -f1 < "$tmp/$name.tar.gz.sha256")
    got=$(sha256 "$tmp/$name.tar.gz")
    [ "$got" = "$want" ] ||
        die "refused: the download's SHA-256 is $got, and $name.tar.gz.sha256 says $want. It was damaged or changed on the way; nothing was installed. Try again."

    mkdir "$tmp/unpacked"
    tar -xzf "$tmp/$name.tar.gz" -C "$tmp/unpacked"
    new="$tmp/unpacked/$name"
    if [ ! -f "$new/brambled" ] || [ ! -f "$new/components/SHA256SUMS" ]; then
        die "refused: $name.tar.gz does not hold $name/brambled and $name/components/SHA256SUMS, as this installer expects; nothing was installed. The archive can be unpacked by hand: $url"
    fi
    version=$("$new/brambled" --version 2>&1) || die "the new brambled does not start on this machine: $version"
    case $version in
        "brambled $tag "*) ;;
        *) die "refused: the new brambled says \"$version\", not $tag; nothing was installed" ;;
    esac

    old=
    if [ -d "$home/bin" ]; then
        old=$("$home/bin/brambled" --version 2>/dev/null || echo "an older brambled")
        mv "$home/bin" "$tmp/old"
    fi
    mv "$new" "$home/bin"

    [ -n "$old" ] && say "replaced: $old"
    say "installed: $version"
    say "in $home/bin: brambled, and the components it checks in components/"
    say "to use it in this shell, run:"
    echo
    echo "    export PATH=\"$home/bin:\$PATH\""
    echo
    say "(put that line in your shell's profile to keep it). To remove everything: rm -rf \"$home\""
    say "the first five minutes: https://github.com/$repo/blob/main/docs/running-bramble.md#three-boxes-one-mesh"
}

say() {
    printf 'bramble: %s\n' "$*"
}

die() {
    printf 'bramble: %s\n' "$*" >&2
    exit 1
}

# This machine's build, or a refusal in words.
target() {
    os=$(uname -s)
    arch=$(uname -m)
    # An Intel shell on Apple silicon runs under Rosetta: the Apple silicon build is the one.
    if [ "$os" = Darwin ] && [ "$arch" = x86_64 ] && [ "$(sysctl -n hw.optional.arm64 2>/dev/null)" = 1 ]; then
        arch=arm64
    fi
    case "$os/$arch" in
        Linux/x86_64 | Linux/amd64) echo x86_64-unknown-linux-musl ;;
        Linux/aarch64 | Linux/arm64) echo aarch64-unknown-linux-musl ;;
        Darwin/x86_64) echo x86_64-apple-darwin ;;
        Darwin/arm64) echo aarch64-apple-darwin ;;
        *) die "there is no brambled release for $os on $arch yet (there are for Linux and macOS on x86_64 and arm64, and Windows on x86_64). It can be built from the sources: https://github.com/backkem/bramble#build-and-check" ;;
    esac
}

# Downloads $1 to $2, with curl or wget; redirects only to https.
fetch() {
    if command -v curl > /dev/null 2>&1; then
        curl -fsSL --proto-redir =https -o "$2" "$1"
    elif command -v wget > /dev/null 2>&1; then
        wget -q -O "$2" "$1"
    else
        die "needs curl or wget to download"
    fi
}

# The SHA-256 of a file in hexadecimal: sha256sum on Linux, shasum on macOS.
sha256() {
    if command -v sha256sum > /dev/null 2>&1; then
        sha256sum "$1" | cut -d' ' -f1
    elif command -v shasum > /dev/null 2>&1; then
        shasum -a 256 "$1" | cut -d' ' -f1
    else
        die "needs sha256sum or shasum to check the download"
    fi
}

main "$@"
