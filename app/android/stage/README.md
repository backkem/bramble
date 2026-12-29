# bramble-android-stage

Shows a view on the screen of an Android app: the glue between two parts that do not know each other.

| Part | Knows | Does not know |
|---|---|---|
| oxidroid's `-layer`, `-xilem`, `-typing`, `-sound` | Android: a layer on a window, touches, frames, the way back, a keyboard, a speaker, a microphone | that a view is drawn on it |
| `bramble-screen-host` (`app/screen-host`) | a view: a component that draws by `wasi:webgpu` and speaks `bramble:screen` | Android |
| this | both | the app: whoever shows a view hears of it by `Said`, and has the bar beside it |

- `src/android.rs`, `src/writes.rs` (where a view takes text) and `src/sounds.rs` (its sound) are all that is Android's.
- `src/kept.rs` keeps the views that are added while the app runs, and the machine code this phone made of them, in a directory of the app's
  own. Of a view that is lent, whose file lies elsewhere, it keeps the code alone, while it is lent. Whatever is opened is compiled;
  code is run from that directory and from the library alone.
- `src/keeps.rs` hands a view, when it is opened, what the one before it at the same place kept, and has what it keeps written there.
- `src/count.rs` counts a view's pictures, for whoever is to say how it did.
- `build.rs` builds in the views that were compiled beforehand (`../make`), from the directory that `BRAMBLE_VIEWS` names. Without one the
  crate holds none, and says so.
