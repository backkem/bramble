# 0126. The APK, and the key that signs it

Status: accepted, 2026-12-29 (the owner: the build for Android goes out with the next release, with no tests of Android on GitHub). Built: `app/android`,
`cargo run -p xtask -- android`, the jobs `android`, `android-sign` and `android-release` of the `release` workflow, which has not run with them yet.
Builds on 0066 (releases) and 0114 (the app).

## Context

The app for a phone was made in another repository, from a copy of this one, by a shell script, and signed on the same machine by the key that
all its updates needed. Whoever has that key can give every phone with the app an update that Android takes without a question. A build runs the
code of some hundreds of crates.

## Decision

**The app is a workspace of its own in this tree**, `app/android`: Wasmtime is patched there and nowhere else. Its APK is made by `xtask`
and by oxidroid, both Rust: no script, no SDK, no NDK, no Java. The patch keeps Wasmtime's build from compiling C for Android; it is laid over the
published crate, which is known by its SHA-256, each change exactly where the patch says or not at all.

**The key never meets the build.** The job that runs the app's crates signs with a key that it makes for itself. A second job has the real one:
it takes the APK, puts another signature in the place of the first (`oxidroid-build sign`, which gives the bytes of a build with that key), compares the
certificate's SHA-256 with the one written in the workflow, and attests. It compiles that tool, from its pinned revision and lockfile, in a step before the key
is there, and nothing of the app. The key is one secret, the PEM that `oxidroid-build key new` made, in an environment of its own, `android-signing`,
which the repository's owner binds to tags.

**What the tool is built from still runs on the machine that has the key afterwards**: some tens of crates, most of them the cryptography that signs. That is
less than the app's hundreds, and not nothing.

**A release does not wait for its APK.** The archives of `brambled` go out as they did; the APK is added to that release by a job after both.
If it fails, the release is whole without it and the run is red. A manual run ends with the APK of the run's own key.

**The app's name, its `package` and its version are said in `AndroidManifest.xml` alone**, and the certificate in the workflow alone. Android gives an app its updates by the
`package` and the key together: one of another `package` goes beside the one that is there, with a box of its own, and one of the same `package` with
another key is refused. The published app is `me.backkem.bramble`, with a key made for it: a new app, which takes nothing over from those that
were tried by hand before it.

## Not chosen

- **Signing in the job that builds**: above.
- **Signing by hand, on the owner's machine**: safer still, and one more thing to do and to forget at each release. It stays open: what the job runs can be run there too.
- **Google's key for apps** (Play App Signing): the app is not in that shop.
- **Tests on an emulated phone in the workflow**: the owner's word; the app is tried by hand before it is given away.

## Open

- The jobs that sign and add the APK run at a tag alone, and so for the first time at one.
- The licences of what others wrote are in the APK, beside oxidroid's notices for Android's sources (0066, "The licences of others"). No screen shows them:
  770 KB of text is more than these screens lay out at once.
