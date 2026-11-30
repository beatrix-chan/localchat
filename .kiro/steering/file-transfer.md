---
inclusion: auto
name: localchat-file-transfer
description: Consent-based ephemeral file-transfer protocol, upload authorization, temporary storage, validation, cleanup, and security requirements for LocalChat.
---

# File transfer

Load this guidance for any work involving file requests, uploads, downloads, transfer metadata, upload tokens, temporary files, hashes, transfer cleanup, or file-sharing UI.

## File-transfer rules

File transfer is available only between participants connected to the same LocalChat server instance. In LocalChat TUI, transfer may use direct local-network transfer where supported. In LocalChat Web, transfer uses the hosted LocalChat Web service and is subject to hosted upload limits.

File sharing must be explicit, consent-based, ephemeral, and tightly limited. A file transfer is a temporary exchange; it is not persistent shared storage.

#### Transfer states

Maintain a short-lived in-memory transfer state for each proposed transfer.

A transfer state contains only coordination metadata:

- `transfer_id`: server-generated unique transfer identifier
- `session_id`: the session in which the transfer was requested
- `sender_participant_id`: stable participant ID of the sender
- `receiver_participant_id`: stable participant ID of the intended receiver
- `proposed_file_name`: sanitized original filename
- `declared_content_type`: client-declared MIME type; treat as untrusted metadata
- `declared_size_bytes`: client-declared file size
- `sha256_hash`: optional expected SHA-256 digest
- `status`: `requested`, `accepted`, `rejected`, `uploading`, `completed`, `failed`, or `expired`
- `created_at`: server timestamp
- `expires_at`: server-defined expiration time
- `upload_token`: short-lived, single-use authorization token for the upload request

Do not store user profiles, message history, permanent file records, or analytics data in the transfer state.

#### Transfer lifecycle

1. The sender sends `file.request` with sanitized metadata
2. The receiver receives a transfer request and explicitly accepts or rejects it
3. If accepted, the server creates a short-lived upload authorization and returns a one-time upload token
4. The sender uploads the file bytes over HTTP using that token
5. The server validates the upload against the authorized transfer state
6. After successful validation, the receiver downloads or receives the file
7. The server marks the transfer complete, notifies both participants, and deletes the transfer state and any temporary file
8. If the receiver rejects, the sender cancels, the transfer expires, validation fails, or the session ends, the server deletes the transfer state and any temporary file

#### Temporary file storage

Temporary file bytes may be stored only while a transfer is actively in progress.

Rules:

- Store temporary files outside the web-served application directory
- Use a server-generated random storage name; never use the client-supplied filename as a filesystem path
- Do not place temporary files in a publicly readable or directly downloadable directory
- Enforce a maximum file size before and during upload
- Enforce an upload timeout and an overall transfer expiration time
- Limit the number of concurrent transfers per participant and per session
- Verify the SHA-256 hash when the sender provides one
- Treat the filename, MIME type, extension, and declared size as untrusted metadata
- Do not execute, open, preview, convert, or automatically trust received files
- Serve downloads with conservative headers and do not allow direct path-based access to stored files
- Delete temporary files immediately after successful delivery, rejection, cancellation, validation failure, expiration, or session close

OWASP recommends storing uploads outside the web root, using application-mapped identifiers rather than user-controlled filenames, and validating filename and content type as untrusted metadata.

#### Session-end cleanup

When a session ends, the server must immediately:

- Mark every active transfer as `failed` or `expired`.
- Notify affected participants where practical.
- Revoke all outstanding upload tokens.
- Delete every temporary file associated with that session.
- Remove every transfer-state record associated with that session.

“Delete temporary transfer state” means deleting both:

1. The in-memory transfer metadata record
2. Any temporary file bytes stored during an active transfer

It does **not** mean retaining files “for later” or moving them into persistent storage.

#### Protocol events

Use these events:

| Event | Direction | Purpose |
|---|---|---|
| `file.request` | Sender &rarr; server | Request permission to send a file |
| `file.request_received` | Server &rarr; receiver | Ask the receiver to accept or reject |
| `file.accept` | Receiver &rarr; server | Accept the transfer |
| `file.reject` | Receiver &rarr; server | Reject the transfer |
| `file.authorized` | Server &rarr; sender | Provide a short-lived upload token and upload URL |
| `file.progress` | Server &rarr; participants | Report optional upload or download progress |
| `file.complete` | Server &rarr; participants | Confirm successful transfer and integrity verification |
| `file.failed` | Server &rarr; participants | Report rejection, cancellation, timeout, size violation, or hash mismatch |
| `file.expired` | Server &rarr; participants | Report that the transfer request or authorization expired |

#### Example request

```json
{
  "v": 1,
  "type": "file.request",
  "session": "a1b2c3",
  "request_id": "req_31",
  "payload": {
    "file_name": "holiday-photo.jpg",
    "content_type": "image/jpeg",
    "size_bytes": 2457600,
    "sha256": "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
  }
}
```

#### Example authorization

```json
{
  "v": 1,
  "type": "file.authorized",
  "session": "a1b2c3",
  "request_id": "req_31",
  "payload": {
    "transfer_id": "t_9",
    "upload_url": "/api/sessions/a1b2c3/files/t_9/upload",
    "upload_token": "short-lived-one-time-token",
    "expires_at": 1764420000
  }
}
```

#### Example completion

```json
{
  "v": 1,
  "type": "file.complete",
  "session": "a1b2c3",
  "payload": {
    "transfer_id": "t_9",
    "file_name": "holiday-photo.jpg",
    "size_bytes": 2457600,
    "sha256": "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
  }
}
```

#### Security rules

- Require explicit receiver consent before any file bytes are transferred
- Use a one-time, short-lived upload token bound to the transfer ID, session ID, sender participant ID, and receiver participant ID
- Reject upload requests with missing, expired, reused, or mismatched tokens
- Reject uploads that exceed the declared or configured maximum size
- Reject uploads after the transfer expires
- Reject uploads from a participant other than the authorized sender
- Reject hash mismatches with a clear `file.failed` event
- Do not trust client-supplied MIME types, extensions, or filenames for security decisions
- Do not allow one participant to access another participant’s transfer state, upload token, or temporary file
- Do not allow a transfer to continue after either participant leaves the session
- Do not retain file bytes or transfer metadata after the transfer completes, fails, expires, or the session ends

LocalSend’s protocol similarly separates transfer preparation from binary upload and uses a file-specific token; it also verifies an optional SHA-256 digest and returns an error on mismatch. Use this as design context, not as a reason to copy its protocol text or implementation.
