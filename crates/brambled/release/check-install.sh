#!/bin/sh
# Checks the installer, `install.sh` at the public repository's root (`public/install.sh` in the
# development tree), against releases served over the loopback address as GitHub would serve
# them (decision 0066). Linux, with python3 (its http.server) and dash.
#
#   check-install.sh <install.sh> <archive dir> <tag 1> <tag 2> <work dir>
#
# <archive dir> holds the archives `pack.sh archive` made for <tag 1> and <tag 2> (one target:
# this machine's) and their .sha256 files. <work dir> is made afresh. Every case runs the script
# with dash; one runs it piped, as the one-liner does.
set -eu

[ $# -eq 5 ] || { echo "usage: check-install.sh <install.sh> <archive dir> <tag 1> <tag 2> <work dir>" >&2; exit 2; }
script=$(cd "$(dirname "$1")" && pwd)/$(basename "$1")
archives=$(cd "$2" && pwd)
one=$3
two=$4
work=$5
case $(uname -m) in
    x86_64) target=x86_64-unknown-linux-musl ;;
    aarch64) target=aarch64-unknown-linux-musl ;;
    *) echo "check-install: no release target for $(uname -m)" >&2; exit 2 ;;
esac

rm -rf "$work"
mkdir -p "$work"
work=$(cd "$work" && pwd)
srv="$work/srv"
failures=0
pass() { echo "PASS: $*"; }
fail() { echo "FAIL: $*"; failures=$((failures + 1)); }

# The release tree: download/<tag>/<archive>, its .sha256, and the API's answer.
for tag in "$one" "$two"; do
    mkdir -p "$srv/releases/download/$tag"
    cp "$archives/brambled-$tag-$target.tar.gz" "$archives/brambled-$tag-$target.tar.gz.sha256" \
        "$srv/releases/download/$tag/"
done
mkdir -p "$srv/api" "$srv/bad-api"
printf '[{"url": "x", "tag_name": "%s", "prerelease": true}, {"tag_name": "%s"}]\n' "$two" "$one" > "$srv/api/releases"
printf '{"message": "API rate limit exceeded"}\n' > "$srv/bad-api/releases"
# A damaged download: the first release's archive under another tag, with a checksum of zeros.
bad=v0.0.0-damaged
mkdir -p "$srv/releases/download/$bad"
cp "$archives/brambled-$one-$target.tar.gz" "$srv/releases/download/$bad/brambled-$bad-$target.tar.gz"
printf '%064d  brambled-%s-%s.tar.gz\n' 0 "$bad" "$target" > "$srv/releases/download/$bad/brambled-$bad-$target.tar.gz.sha256"
# An archive of another shape, whole: its checksum is right, its contents are not a release's.
shape=v0.0.0-shape
mkdir -p "$srv/releases/download/$shape" "$work/shape/brambled-$shape-$target"
echo "not a release" > "$work/shape/brambled-$shape-$target/README.md"
(cd "$work/shape" && tar -czf "$srv/releases/download/$shape/brambled-$shape-$target.tar.gz" "brambled-$shape-$target")
(cd "$srv/releases/download/$shape" && sha256sum "brambled-$shape-$target.tar.gz" > "brambled-$shape-$target.tar.gz.sha256")

port=$(python3 -c 'import socket; s = socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])')
python3 -m http.server --bind 127.0.0.1 --directory "$srv" "$port" > "$work/http.log" 2>&1 &
server=$!
trap 'kill "$server" 2>/dev/null || true' EXIT
i=0
until python3 -c "import urllib.request; urllib.request.urlopen('http://127.0.0.1:$port/api/releases')" 2>/dev/null; do
    i=$((i + 1)); [ "$i" -le 50 ] || { echo "the server did not start" >&2; exit 1; }; sleep 0.1
done
base="http://127.0.0.1:$port"
home="$work/home"

# Runs the installer with dash; $1 names the case's output file; the rest are VAR=value.
run_installer() {
    out="$work/$1.out"
    shift
    env BRAMBLE_HOME="$home" BRAMBLE_RELEASES="$base/releases" BRAMBLE_API="$base/api" "$@" \
        dash "$script" > "$out" 2>&1
}

# 1. A named release into a new home, piped to the shell as the one-liner does.
if env BRAMBLE_HOME="$home" BRAMBLE_RELEASES="$base/releases" BRAMBLE_API="$base/api" BRAMBLE_VERSION="$one" \
    sh -c "cat '$script' | dash" > "$work/1.out" 2>&1 &&
    "$home/bin/brambled" --version | grep -q "^brambled $one " &&
    [ -f "$home/bin/components/SHA256SUMS" ] &&
    grep -q "export PATH=\"$home/bin:\\\$PATH\"" "$work/1.out"; then
    pass "1. $one installed into a new home through a pipe; the PATH line printed"
else
    fail "1. named release"; cat "$work/1.out"
fi
mkdir -p "$home/try" && echo kept > "$home/try/marker"

# 2. Run again with no version: the newest (the API's first) replaces bin/, the rest is left.
if run_installer 2 && "$home/bin/brambled" --version | grep -q "^brambled $two " &&
    grep -q "replaced: brambled $one " "$work/2.out" && [ "$(cat "$home/try/marker")" = kept ]; then
    pass "2. run again: $two replaced $one; $home/try left alone"
else
    fail "2. update"; cat "$work/2.out"
fi

# 3. A checksum that does not match: refused in words, nothing changed.
if ! run_installer 3 BRAMBLE_VERSION="$bad" && grep -q "refused: the download's SHA-256 is" "$work/3.out" &&
    "$home/bin/brambled" --version | grep -q "^brambled $two "; then
    pass "3. wrong checksum refused: $(grep refused "$work/3.out")"
else
    fail "3. wrong checksum"; cat "$work/3.out"
fi

# 4. An archive of another shape: refused in words, nothing changed.
if ! run_installer 4 BRAMBLE_VERSION="$shape" && grep -q "does not hold" "$work/4.out" &&
    "$home/bin/brambled" --version | grep -q "^brambled $two "; then
    pass "4. an archive of another shape refused: $(grep refused "$work/4.out")"
else
    fail "4. shape"; cat "$work/4.out"
fi

# 5. A platform with no release: refused in words. uname is faked on PATH.
mkdir -p "$work/fake"
# shellcheck disable=SC2016 # the fake's $1 is its own, not this script's
printf '#!/bin/sh\ncase $1 in -s) echo FreeBSD ;; -m) echo riscv64 ;; esac\n' > "$work/fake/uname"
chmod +x "$work/fake/uname"
if ! run_installer 5 PATH="$work/fake:$PATH" && grep -q "no brambled release for FreeBSD on riscv64" "$work/5.out"; then
    pass "5. unknown platform refused: $(cat "$work/5.out")"
else
    fail "5. unknown platform"; cat "$work/5.out"
fi

# 6. The API answers something without a release, or does not answer: refused, BRAMBLE_VERSION named.
if ! run_installer 6 BRAMBLE_API="$base/bad-api" && grep -q "BRAMBLE_VERSION" "$work/6.out" &&
    ! run_installer 6b BRAMBLE_API="http://127.0.0.1:1" && grep -q "BRAMBLE_VERSION" "$work/6b.out"; then
    pass "6. no newest release readable: $(cat "$work/6.out") / $(cat "$work/6b.out")"
else
    fail "6. API"; cat "$work/6.out" "$work/6b.out"
fi

# 7. A download cut short runs nothing: the first half of the script, piped.
rm -rf "$work/home7"
half=$(($(wc -c < "$script") / 2))
head -c "$half" "$script" | env BRAMBLE_HOME="$work/home7" BRAMBLE_RELEASES="$base/releases" BRAMBLE_API="$base/api" dash > "$work/7.out" 2>&1 || true
if [ ! -e "$work/home7" ]; then
    pass "7. half the script, piped, did nothing"
else
    fail "7. half the script ran"; cat "$work/7.out"
fi

# 8. Nothing left behind in the home but bin/ and the person's own files.
left=$(cd "$home" && find . -mindepth 1 -maxdepth 1 | sort | tr '\n' ' ')
if [ "$left" = "./bin ./try " ]; then pass "8. the home holds: $left"; else fail "8. the home holds: $left"; fi

echo "requests the server saw:"
sed -n 's/.*"GET \([^ ]*\) .*/  \1/p' "$work/http.log"
if [ "$failures" -ne 0 ]; then
    echo "check-install: $failures failed"
    exit 1
fi
echo "check-install: all passed"
