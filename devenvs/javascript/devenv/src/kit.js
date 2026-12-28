// What checks and tests an app: evaluated before each run, told the files as `host.input`. Its words go to the
// console; what it returns is how many things are wrong.
globalThis.kit = (() => {
  const { files, word } = host.input;
  const kinds = { html: "text/html", js: "text/javascript", css: "text/css", json: "application/json", svg: "image/svg+xml" };
  const lines = (text) => String(text).split("\n");

  // The file as a function of what it is given, in a block of its own, so that it may name things as it likes.
  const load = (name, given) =>
    (0, eval)(`(async (${given}) => {{${files[name]}\n}})\n//# sourceURL=${name}`);

  // An error in words, with where in the project it was.
  const words = (e) => {
    if (!(e instanceof Error)) return String(e);
    const at = lines(e.stack ?? "").map((l) => l.replace(/^.*?@/, "")).filter((l) => l.split(":")[0] in files);
    if (e instanceof SyntaxError && e.lineNumber && at.length === 0) at.push(`line ${e.lineNumber}`);
    return `${e.name}: ${e.message}${at.length ? `\n    at ${at.slice(0, 3).join(", ")}` : ""}`;
  };

  const kept = () => {
    const held = new Map();
    const store = {
      get: async (key) => held.get(String(key)) ?? null,
      getMany: async (keys) => Promise.all(keys.map(store.get)),
      list: async (prefix = "") => [...held.keys()].filter((k) => k.startsWith(prefix)).sort(),
      put: async (key, text) => void held.set(name(key), String(text)),
      remove: async (key) => void held.delete(name(key)),
      getJSON: async (key) => JSON.parse((await store.get(key)) ?? "null"),
      putJSON: async (key, value) => store.put(key, JSON.stringify(value)),
    };
    // As the store on a box has it.
    const name = (key) => {
      key = String(key);
      if (key === "" || key.length > 512 || key.split("/").some((p) => p === "" || p === "." || p === "..")) {
        throw new Error(`store: ${JSON.stringify(key)} is no key`);
      }
      return key;
    };
    return Object.freeze(store);
  };

  // The app as a visitor meets it, with nothing kept yet.
  const app = async () => {
    const store = kept();
    let handler = null;
    if ("server.js" in files) {
      const its = Object.freeze({
        input: {},
        serve: (given) => {
          const f = typeof given === "function" ? given : given?.fetch;
          if (typeof f !== "function") throw new TypeError("host.serve: a function is needed");
          if (handler) throw new Error("host.serve: once");
          handler = f;
        },
      });
      await load("server.js", "host, store")(its, store);
    }
    const visit = async (path, init = {}) => {
      const url = new URL(path, "http://app.localhost");
      const request = new Request(url, init);
      let file = `public${decodeURIComponent(url.pathname)}`;
      if (file.endsWith("/")) file += "index.html";
      if (["GET", "HEAD"].includes(request.method) && file in files) {
        const type = kinds[file.split(".").pop()] ?? "application/octet-stream";
        return new Response(files[file], { headers: { "content-type": type } });
      }
      if (!handler) return new Response("nothing here has that name\n", { status: 404 });
      const response = await handler(request);
      if (!(response instanceof Response)) throw new TypeError("the handler returned no Response");
      return response;
    };
    return { store, visit, handler };
  };

  const same = (a, b) => {
    if (Object.is(a, b)) return true;
    if (typeof a !== "object" || typeof b !== "object" || !a || !b) return false;
    if (Array.isArray(a) !== Array.isArray(b)) return false;
    const [x, y] = [Object.keys(a), Object.keys(b)];
    return x.length === y.length && x.every((k) => k in b && same(a[k], b[k]));
  };
  const shown = (v) => (typeof v === "object" ? JSON.stringify(v) : typeof v === "string" ? JSON.stringify(v) : String(v));

  const check = async () => {
    let wrong = 0;
    const no = (why) => {
      wrong += 1;
      console.log(why);
    };
    try {
      if (typeof JSON.parse(files["app.json"])?.name !== "string") no('app.json: it says no "name"');
    } catch (e) {
      no(`app.json: ${e.message}`);
    }
    for (const name of Object.keys(files).sort()) {
      if (!name.endsWith(".js") && !name.endsWith(".mjs")) continue;
      // A module of the page's is none that can be read here.
      if (name.startsWith("public/") && /^\s*(import|export)\b/m.test(files[name])) continue;
      try {
        load(name, "");
      } catch (e) {
        no(`${name}: ${words(e)}`);
      }
    }
    if (wrong === 0) {
      if ("server.js" in files) {
        try {
          if (!(await app()).handler) no("server.js: it answers nobody: host.serve(async (request) => ...)");
        } catch (e) {
          no(`server.js: ${words(e)}`);
        }
      } else if (!("public/index.html" in files)) {
        no("there is neither public/index.html nor server.js, so nothing to open");
      }
    }
    if (wrong === 0) console.log("nothing wrong");
    return wrong;
  };

  const test = async () => {
    let [failed, passed] = [0, 0];
    const names = Object.keys(files).filter((n) => n.endsWith(".test.js") && !n.startsWith("public/"));
    for (const name of names.filter((n) => n.includes(word)).sort()) {
      const tests = [];
      let now = null;
      const store = new Proxy({}, { get: (_, key) => now.store[key] });
      const given = {
        test: (words, run) => tests.push([words, run]),
        visit: (path, init) => now.visit(path, init),
        store,
        equal: (got, expected) => {
          if (!same(got, expected)) throw new Error(`expected ${shown(expected)}, got ${shown(got)}`);
        },
        ok: (value, why = "it is not so") => {
          if (!value) throw new Error(why);
        },
      };
      const tried = async (what, run) => {
        try {
          await run();
          return true;
        } catch (e) {
          failed += 1;
          console.log(`FAILED  ${name}: ${what}\n    ${words(e)}`);
          return false;
        }
      };
      await tried("it does not load", () => load(name, Object.keys(given).join(", "))(...Object.values(given)));
      for (const [what, run] of tests) {
        const done = await tried(what, async () => {
          now = await app();
          await run();
        });
        if (done) {
          passed += 1;
          console.log(`ok      ${name}: ${what}`);
        }
      }
    }
    if (passed + failed === 0) console.log("no tests: a file whose name ends in .test.js holds some");
    else console.log(`${passed} passed, ${failed} failed`);
    return failed;
  };
  return { check, test };
})();
