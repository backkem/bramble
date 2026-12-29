// The phone's app in "Take it home" (decision 0066, "The phone's app"): which file the page leads to, said
// when the page is built, so that the page asks nobody. Used by scripts/build.mjs, and checked by test/home.mjs.

/** The one form of its address: a release's own file, its version in both places. */
const ADDRESS = /^https:\/\/github\.com\/[\w.-]+\/[\w.-]+\/releases\/download\/(v[\w.-]+)\/bramble-\1-android\.apk$/;

/**
 * The file from the environment the page is built in: `BRAMBLE_APK`, its address, and `BRAMBLE_APK_BYTES`,
 * its size. Answers `{ url, version, size }`, or null without an address. Throws on anything else.
 */
export function apkSettings(env) {
  const url = (env.BRAMBLE_APK ?? '').trim();
  if (!url) return null;
  const version = ADDRESS.exec(url)?.[1];
  if (!version) throw new Error(`BRAMBLE_APK takes https://github.com/<owner>/<name>/releases/download/<tag>/bramble-<tag>-android.apk: ${url}`);
  const bytes = (env.BRAMBLE_APK_BYTES ?? '').trim();
  if (!/^[1-9]\d*$/.test(bytes)) throw new Error(`BRAMBLE_APK_BYTES takes the file's size in bytes: ${bytes}`);
  return { url, version, size: `${Math.max(1, Math.round(Number(bytes) / 1e6))} MB` };
}

/** The page's HTML with the file in it, or without a word of Android. */
export function withApk(html, apk) {
  if (!apk) return html.replace(/[ \t]*<!-- android -->[\s\S]*?<!-- \/android -->\n?/g, '');
  return html.replace(/<!-- \/?android -->/g, '').replace(/\{\{apk\.(url|version|size)\}\}/g, (_, what) => apk[what]);
}
