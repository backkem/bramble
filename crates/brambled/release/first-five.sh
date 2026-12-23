#!/bin/sh
# The first five minutes with a released `brambled` (decision 0066), as the README gives them,
# with waits and checks: a key, three boxes on this machine, one mesh, a value put on one box
# and read on another, each box stopped. The release workflow runs it against every archive, as
# unpacked, on that archive's own platform; the checks made by hand run it too.
#
#   first-five.sh <bin dir> <work dir>
#
# <bin dir> holds brambled (brambled.exe) and its components/, as the installer leaves them.
# <work dir> is made afresh. HELLO_PORT, if set, is given as --hello (to keep a run apart from
# other boxes on a shared machine); the README's commands use the default.
set -eu

[ $# -eq 2 ] || { echo "usage: first-five.sh <bin dir> <work dir>" >&2; exit 2; }
bin=$(cd "$1" && pwd)
work=$2
exe="$bin/brambled"
[ -f "$bin/brambled.exe" ] && exe="$bin/brambled.exe"

fail() {
    echo "first-five: FAIL: $*" >&2
    for n in 1 2 3; do
        [ -f "box$n.log" ] && { echo "--- box$n.log (last lines)" >&2; tail -n 20 "box$n.log" >&2; }
    done
    exit 1
}

# Waits up to $3 seconds for a line matching $1 in the file $2.
wait_for() {
    i=0
    until grep -q -e "$1" "$2" 2>/dev/null; do
        i=$((i + 1))
        [ "$i" -le "$3" ] || fail "no '$1' in $2 after $3 s"
        sleep 1
    done
}

rm -rf "$work"
mkdir -p "$work"
cd "$work"

"$exe" --version | tee version.txt
manifest=$(cut -d' ' -f4 version.txt | sed 's/^components=//')

"$exe" key new owner.key | tee key.txt
grep -q '^key written file=owner.key mesh=[0-9a-f]\{8\}$' key.txt || fail "key new said: $(cat key.txt)"
grep -q 'BRAMBLE-OWNER-SECRET' key.txt && fail "key new printed the key"
if "$exe" key new owner.key 2>/dev/null; then fail "key new overwrote a key"; fi

hello=
[ -n "${HELLO_PORT:-}" ] && hello="--hello $HELLO_PORT"
pids=
for n in 1 2 3; do
    # shellcheck disable=SC2086 # $hello is two words or none
    "$exe" --dir "box$n" --box "$n" --daemon $hello > "box$n.log" 2>&1 &
    pids="$pids $!"
done
for n in 1 2 3; do wait_for '^host ready' "box$n.log" 240; done
# A release's box checks its components against the manifest it was built with.
case $manifest in
    unchecked) ;;
    *) grep -q -E "^host ready .* manifest=$manifest( |\$)" box1.log || fail "box 1 did not check its components' manifest $manifest" ;;
esac

for n in 1 2 3; do
    "$exe" ctl "box$n" enter owner.key > "enter$n.txt" || fail "ctl box$n enter: $(cat "enter$n.txt")"
    cat "enter$n.txt"
done
meshes=$(sed -n 's/^reply command=enter .*mesh=\([0-9a-f]*\).*/\1/p' enter1.txt enter2.txt enter3.txt | sort -u | wc -l)
[ "$meshes" -eq 1 ] || fail "the three boxes are not in one mesh"

echo "put hello world" | "$exe" ctl box1 | grep '^reply command=put' || fail "put on box 1"
i=0
until echo "get hello" | "$exe" ctl box3 | grep 'value=world'; do
    i=$((i + 1))
    [ "$i" -le 30 ] || fail "box 3 did not read hello=world within 30 tries"
done

for n in 1 2 3; do echo "host quit" | "$exe" ctl "box$n" > /dev/null || true; done
for pid in $pids; do wait "$pid" || fail "a box did not exit 0"; done
grep -rl 'BRAMBLE-OWNER-SECRET' box1 box2 box3 box1.log box2.log box3.log && fail "the key is in a box's output or files"
echo "first-five: PASS: three boxes, one mesh, hello=world read on box 3, each stopped"
