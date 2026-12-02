+++
title = "Security"
+++

## Built in `skeleton-core`

- PINs come from a random source and are six digits.
- `Pin`, reconnect credentials and upload tokens print as redacted.
- Rate limits for joins, messages, name changes and session creation.
- The server validates display names, game moves and transfer requests; client values are untrusted.
- Error payloads leave out internal causes and secrets.
- Transfer is disabled by default.

## Rules for later code

- Hosted web and local network realms never bridge.
- Receiver consent before any file bytes; one-time upload tokens; hash check; delete temporary files at once.
- Do not log PINs, file data or full message bodies.
- Discovery needs explicit consent and host approval.

## Known limits

No network code exists, so none of this is enforced end to end. A PIN is a join code, not strong authentication. No encryption beyond what HTTPS gives the hosted demo *(planned)*.
