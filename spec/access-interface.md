# The access interface

Status: settled, on question 10's answer (the core in system components, in the node). `bramble:access`, what an app
imports to ask about its own objects and to reach other services ([enforcement.md](enforcement.md),
section 5): its WIT, the component that serves it, the bytes it sends its node, and the script
runner's module. Rung W10 builds it; until then an app decides alone, as today.

## 1. The WIT

```wit
package bramble:access@0.1.0;

interface types {
  /// A refusal, as the core made it (enforcement.md, section 6).
  record refusal {
    code: string,
    words: string,
    missing: string,
    status: u16,
    /// The RFC 9457 body (hook.md, section 4), for an app that answers with it as it is.
    problem: list<u8>,
  }

  /// A resource as the app names it: one of its own kinds by its word ("note") and its own id
  /// for it, or a resource of the system by a reference (model.md, section 3) in `id`, `kind`
  /// then being "reference".
  record resource {
    kind: string,
    id: string,
    subresource: option<string>,
  }
}

interface identity {
  use types.{refusal};

  /// The context the layer 7 router handed a request. Only the host makes one: an app builds it
  /// from the value of the request's `bramble-context` field and cannot make one otherwise.
  resource context {
    from-field: static func(value: list<u8>) -> result<context, refusal>;
    /// Who the request is for, by the name the core holds now, for showing; none for a visitor.
    user: func() -> option<string>;
    /// Who acts: this app's service, or the service that called it.
    caller: func() -> string;
  }
}

interface access {
  use types.{refusal, resource};
  use identity.{context};

  record answer {
    allowed: bool,
    refusal: option<refusal>,
    /// The app may keep a yes until then, and no longer.
    valid-until-ms: option<u64>,
  }

  /// May the context's principal do `action` on `target`?
  check: func(ctx: borrow<context>, action: string, target: resource) -> answer;

  /// The same; a no comes back as the refusal to answer the request with.
  require: func(ctx: borrow<context>, action: string, target: resource) -> result<_, refusal>;

  /// Asks the context's user to let `audience` act for them, as a delegation they sign
  /// (model.md, section 7). Resolves when they answer, or with a refusal after at most 60 s.
  delegate: async func(ctx: borrow<context>, audience: string, actions: list<string>,
                       target: resource, until-ms: u64) -> result<string, refusal>;
}

interface services {
  use types.{refusal};

  record endpoint { address: string, port: u16 }

  /// `discover` on a service: its endpoints, if this app may know them.
  resolve: func(reference: string) -> result<list<endpoint>, refusal>;

  /// `connect` on a service: an endpoint this app may now reach, its route programmed.
  connect: func(reference: string) -> result<endpoint, refusal>;
}

world app {
  import identity;
  import access;
  import services;
}
```

- **The context is the host's.** An app never makes one and never names a principal; it passes
  back the field it was given, or asks with its own authority (no context: its service alone,
  which `check` takes as a context of its own).
- **Nothing is decided here.** Every call is an ask of the node's core; the component that serves
  the interface keeps no list and has no default.
- **An app's kinds and actions** (model.md, section 4) are stated by its desired state: until rung
  W4, the Deployment's annotation `bramble/kinds` (`note:pin,archive;board`: kinds separated by
  `;`, each a word and, after `:`, its own actions separated by `,`); from W4, the service's
  statement. Whoever applies the app grants its service every action on its kinds, with `grant`,
  as a record made at the first apply (the owner's tool does it).

## 2. The component that serves it

**`bramble-access-ask`**, a system component linked into an app's image, as `bramble-http-out` is
linked into the meeting image (decision 0067). It exports the three interfaces and imports the
image's `wasi:http` and `wasi:config`; it holds nothing between calls but the answers it may keep
(`valid-until-ms`).

**How it proves which replica asks: the replica's instance key, signed as Signature Version 4.**
Each call is one HTTP request to the node's access endpoint, at the address the box's replicas
reach its store at, signed with the key the app host gave the replica
(`app.bramble.access-key-id`, `app.bramble.secret-access-key`, decision 0052) under the adapter
`sigv4` with the credential scope's service `bramble-access` ([adapters.md](adapters.md),
section 1). Why this and not an instance key of its own with RFC 9421:

- the replica already holds exactly this key, and nothing new has to be made, given or renewed;
- the node already verifies it, for the store and for the out side's second listener (decision
  0075): one verifier, no second way for an instance to prove itself;
- an Ed25519 instance key under `http-sig` would add a second secret per replica, or an instance
  statement ([credentials.md](credentials.md), section 4), for a request that never leaves the box;
- the service `bramble-access` in the credential scope keeps an ask from being replayed as a store
  request, or the reverse.

`check`, `require` and `resolve` change nothing, so they are not taken once (a replayed check
answers its asker again, about a context bound to that instance); `delegate` and `connect` are
taken once ([adapters.md](adapters.md), section 1, rule 7).

**The requests.** `POST /_access/<call>` (`check`, `delegate`, `resolve`, `connect`; `require`
is `check` with the refusal returned), `content-type: application/cbor`, the body one CBOR item in
the profile of [records.md](records.md), section 1:

```text
check     [1, context: bstr / false, action: text, kind: text, id: text]      (+ subresource: text)
delegate  [1, context: bstr, audience: text, [+ action: text], kind: text, id: text, until_ms: uint]
resolve   [1, reference: text]
connect   [1, reference: text]
```

`context` is the `bramble-context` value's bytes as the app was given them, decoded from base64url
by the component, or `false` for the app's own authority. The answer is `200` with
`[true, valid_until_ms: uint]`, `[true, delegation id: bstr]` or `[true, [+ [address, port]]]`;
or the refusal's status with the problem body (hook.md, section 4). A context an app sends
anywhere else is worth nothing there: it is taken only from the instance it names, by the box it
names ([credentials.md](credentials.md), section 3).

## 3. The script runner's module

A script app (decisions 0042 and 0046) asks through the same component: the runner links
`bramble-access-ask` and gives its scripts a module of the same calls, for when the runner is
promoted from its spike:

```js
import { context, check, require, delegate, resolve, connect } from "bramble:access";

const ctx = context(request.headers.get("bramble-context"));
const answer = check(ctx, "read", { kind: "note", id: noteId });
```

Each function is the WIT call of the same name; a refusal is thrown as an object with `code`,
`words`, `missing`, `status` and `problem`, which the runner answers with when a script lets it
go uncaught.
