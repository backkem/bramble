# Made-up certificates for checks

Made with OpenSSL for the checks of the box's HTTP client and of `brambled --way-out`
(decision 0067), and for nothing else. They protect nothing: no one should trust them.

- `ca.pem`: a certificate authority, `CN=Bramble checks made-up CA`, ECDSA P-256. Its private
  key was not kept.
- `server.pem`: a server's certificate signed by it, for `198.51.100.1` (the inside address that
  stands for the host's loopback, `bramble_box::HOST_LOOPBACK`) and `relay.test`, ECDSA P-256.
- `server.key.der`: that server's private key, PKCS #8 in DER. It is published on purpose, as
  the key of a check's loopback responder.

Both certificates are valid for twenty years from 2026-12-07 (made again that day when the
inside address of the loopback moved out of `198.18.0.0/15`; decision 0067, section 11.9). A
check that adds `ca.pem` to the client's roots (`brambled --roots`, `app.bramble-http-client.roots`)
reaches a responder that holds `server.pem` and its key; one that does not add it is refused.
