# Run a mesh

[Bramble](../README.md) · [Make an app](make-an-app.md) · [Security](security.md)

## Install

The two lines are [in the README](../README.md#brambled-on-your-machine). The installer finds your platform, downloads the newest release with its
SHA-256, refuses it if the two disagree, checks that it starts, and puts it in `~/.bramble/bin`. It prints the line that puts `brambled` on your
`PATH` and changes no profile and no setting. Run it again to update. `BRAMBLE_VERSION` names a release, `BRAMBLE_HOME` another directory. To remove
everything, delete `~/.bramble`.

To read the script before it runs:

```sh
curl -fsSLO https://raw.githubusercontent.com/backkem/bramble/main/install.sh
less install.sh
sh install.sh
```

```powershell
irm https://raw.githubusercontent.com/backkem/bramble/main/install.ps1 -OutFile install.ps1
notepad install.ps1
powershell -ExecutionPolicy Bypass -File install.ps1    # this run only; no setting changes
```

By hand: download `brambled-<version>-<platform>.tar.gz` (`.zip` on Windows) from [Releases](https://github.com/backkem/bramble/releases), compare it with the
`.sha256` beside it, and unpack it anywhere; `brambled` reads the components next to it. The checksum proves that the download is whole.
`gh attestation verify <archive> --repo backkem/bramble` proves that this repository's workflow built it, and from which commit.

If a browser fetched the archive, your system asks about a program it does not know: on macOS run
`xattr -dr com.apple.quarantine <unpacked directory>`, on Windows press **More info**, **Run anyway**.

## Three boxes, one mesh

The first five minutes: a key, three boxes on this machine, a value put on one and read on another. On Linux or macOS:

```sh
mkdir -p ~/.bramble/try && cd ~/.bramble/try
brambled key new owner.key                         # key written file=owner.key mesh=<8 hex>
for n in 1 2 3; do brambled --dir box$n --box $n --daemon > box$n.log 2>&1 & done
for n in 1 2 3; do until grep -q '^host ready' box$n.log; do sleep 1; done; done  # a few seconds
for n in 1 2 3; do brambled ctl box$n enter owner.key; done   # reply command=enter mesh=...
echo "put hello world" | brambled ctl box1
echo "get hello" | brambled ctl box3               # reply command=get key=hello ... value=world
for n in 1 2 3; do echo "host quit" | brambled ctl box$n; done
```

In PowerShell:

```powershell
New-Item -ItemType Directory -Force "$HOME\.bramble\try" | Out-Null; Set-Location "$HOME\.bramble\try"
brambled key new owner.key
foreach ($n in 1..3) { Start-Process brambled "--dir box$n --box $n --daemon" -NoNewWindow -RedirectStandardOutput "box$n.log" }
foreach ($n in 1..3) { while (-not (Select-String -Quiet '^host ready' "box$n.log" -ErrorAction SilentlyContinue)) { Start-Sleep 1 } }
foreach ($n in 1..3) { brambled ctl "box$n" enter owner.key }
"put hello world" | brambled ctl box1
"get hello" | brambled ctl box3
foreach ($n in 1..3) { "host quit" | brambled ctl "box$n" }
```

They found each other with no address typed. A box is its directory: start it again with the same `--dir` and `--box`, and it is the same box, still in the
mesh. `owner.key` is the mesh: keep it as you would a password, or delete it if this was only a try.

`brambled ctl <dir>` is a box's console: `map`, `put`, `get`, `id` and more. [`crates/brambled`](../crates/brambled) has all of it.

## Boxes that meet across machines

Boxes meet at a relay and then talk directly. `--meet` names the relay, `--way-out` what the box may reach:

```sh
brambled --dir box --box 1 --meet https://siggy.backkem.me --way-out 'any,loopback'
```

A box joins in one of two ways:

- **By a code.** Any tab or app that holds the mesh's key shows one: **Expand mesh**, **Add a device**. `brambled ctl <dir> join` takes it. Both sides show the same
  short code, and the box is in when you say yes. A code works once.
- **By the key.** `brambled ctl <dir> enter <key file>`.

## Tabs

A tab makes a new mesh, with a key of its own, each time it opens. To make two tabs one mesh, choose **Expand mesh** in the first and **Copy key**, then paste it under
**Bring in a key** in the second; or log in to both with the same passkey. The mark beside **Expand mesh** says **replicated** once every note is also
somewhere else, and the tab can close.

## Your apps in your browser

With `--localhost 47080`, a box opens every app of its mesh at `http://<name>.localhost:47080/` on its own machine, whichever box runs it. The noticeboard of
your tab is at `http://noticeboard.localhost:47080/`. A phone does the same by itself: press **Open** on the app's card.

`--name "the attic"` gives a box a name for people.

## The phone

Install `bramble-<version>-android.apk` from [Releases](https://github.com/backkem/bramble/releases); Android asks once whether your browser may install apps. A newer file
goes over the older one, and your box stays. The app asks for each thing when it is first needed: the camera to scan, nearby devices to meet your mesh,
notifications to keep running, the microphone when an app wants to hear. Uninstalling removes the phone's box; copies on your other boxes stay.

`apksigner verify --print-certs <file>` prints who signed it. The SHA-256 of the certificate is

```text
84347eb6d7914f24650d1f2addd81059dc5b988dba7a979263332fe3957ff763
```

## Update and remove

Install the new version on one box at a time, with nothing to type. [`UPGRADING.md`](../crates/brambled/release/UPGRADING.md) has the way from v0.1.0-preview.3 and
earlier.

The mesh’s key takes a box out: `brambled ctl <any box> remove <node id> owner.key`. A box takes itself out with
`brambled ctl <dir> leave --for-good`. What it held is copied elsewhere, and its apps start on another box.
