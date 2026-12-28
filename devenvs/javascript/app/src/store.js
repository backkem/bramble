// store: this app's own bucket, and nothing else.
globalThis.store = (() => {
  class StoreMiss extends Error {
    constructor() {
      super("store: read before the next run");
      this.name = "StoreMiss";
    }
  }
  const call = (method, text) => {
    try {
      return JSON.parse(host.callRaw(method, text));
    } catch (e) {
      if (e instanceof host.HostError && e.code === "miss") throw new StoreMiss();
      throw e;
    }
  };
  const store = {
    get: async (key) => call("store.get", String(key)),
    getMany: async (keys) => (keys.length === 0 ? [] : call("store.getMany", keys.map(String).join("\n"))),
    list: async (prefix = "") => call("store.list", String(prefix)),
    put: async (key, text, type = "text/plain; charset=utf-8") => {
      host.callRaw("store.put", `${key}\n${type}\n${text}`);
    },
    remove: async (key) => {
      host.callRaw("store.remove", String(key));
    },
    getJSON: async (key) => {
      const text = await store.get(key);
      return text === null ? null : JSON.parse(text);
    },
    putJSON: async (key, value) => store.put(key, JSON.stringify(value), "application/json"),
    StoreMiss,
  };
  return Object.freeze(store);
})();
