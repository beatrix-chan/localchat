---
inclusion: auto
name: localchat-testing
description: Required LocalChat unit and integration test coverage for identity, sessions, protocol, chat, games, file transfer, TUI, web, and realm isolation.
---

# Testing

Load this guidance when planning, writing, reviewing, or repairing tests and when deciding whether behavior has sufficient coverage.

## Testing

Write tests for behavior that must remain correct across applications:

- Display-name generation format, randomness, validation, and sanitization
- Display-name changes and consistent propagation across connected clients
- Duplicate display-name handling and participant-ID disambiguation
- Session creation, joining, PIN validation, and expiry
- Participant join/leave and presence updates
- Chat ordering, message limits, and disconnect handling
- Tic-tac-toe move validation, turn enforcement, wins, and draws
- Protocol serialization round trips
- Rate limits and rejection of malformed or unauthorized actions
- File-transfer consent, size limits, and hash verification
- TUI layout behavior at narrow and wide terminal sizes
- Web client rendering and interaction against the same protocol events
- Correct distinction between local network sessions and hosted web sessions
- File-transfer request, acceptance, rejection, cancellation, expiration, and completion
- Upload-token binding, expiration, single-use enforcement, and participant authorization
- File-size limits, upload timeouts, and hash mismatch rejection
- Temporary-file cleanup after completion, failure, rejection, expiration, and session close
- Prevention of access to another participant’s transfer state, upload token, or temporary file

Use unit tests for `skeleton-core` and integration tests for both applications. Prefer deterministic tests over tests dependent on real LAN discovery or timing.
