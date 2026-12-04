+++
title = "Event catalog"
weight = 8
+++

<!-- Generated from crates/skeleton-core. Do not edit by hand. Regenerate with: LOCALCHAT_BLESS_DOCS=1 cargo test -p skeleton-core event_catalog -->

This page is generated from the protocol types in `skeleton-core`. Every JSON example is serialized from a real protocol value. See [Protocol](@/developer-guide/protocol.md) for the envelope rules.

Any client command can also receive these error codes: `MALFORMED_MESSAGE`, `UNSUPPORTED_VERSION`, `WRONG_DIRECTION`, `MESSAGE_TOO_LARGE`, `RATE_LIMITED`, `INTERNAL_ERROR`.

The fields table lists the payload fields present in the example. Fields that are omitted when empty may not appear. Check the payload type in `crates/skeleton-core/src/protocol` for exact constraints.

## `identity.get`

- Direction: client → server
- Family: identity
- `request_id`: required
- `session`: session identifier
- Errors: `SESSION_UNAVAILABLE`

The payload is an empty object.

```json
{
  "payload": {},
  "request_id": "req_101112131415161718191a1b1c1d1e1f",
  "session": "ses_000102030405060708090a0b0c0d0e0f",
  "type": "identity.get",
  "v": 1
}
```

## `identity.set`

- Direction: client → server
- Family: identity
- `request_id`: required
- `session`: session identifier
- Errors: `INVALID_DISPLAY_NAME`, `NAME_CHANGE_LIMITED`, `SESSION_UNAVAILABLE`

| Field | JSON type |
| --- | --- |
| `display_name` | string |

```json
{
  "payload": {
    "display_name": "calm-otter-07"
  },
  "request_id": "req_101112131415161718191a1b1c1d1e1f",
  "session": "ses_000102030405060708090a0b0c0d0e0f",
  "type": "identity.set",
  "v": 1
}
```

## `session.create`

- Direction: client → server
- Family: session
- `request_id`: required
- `session`: `null`
- Errors: `INVALID_DISPLAY_NAME`, `CAPACITY_EXCEEDED`

| Field | JSON type |
| --- | --- |
| `display_name` | string |
| `realm` | string |

```json
{
  "payload": {
    "display_name": "calm-otter-07",
    "realm": "local_network"
  },
  "request_id": "req_101112131415161718191a1b1c1d1e1f",
  "session": null,
  "type": "session.create",
  "v": 1
}
```

## `session.join`

- Direction: client → server
- Family: session
- `request_id`: required
- `session`: `null`
- Errors: `INVALID_DISPLAY_NAME`, `SESSION_UNAVAILABLE`, `SESSION_FULL`, `JOIN_REJECTED`

| Field | JSON type |
| --- | --- |
| `display_name` | string |
| `pin` | string |
| `realm` | string |

```json
{
  "payload": {
    "display_name": "calm-otter-07",
    "pin": "004217",
    "realm": "hosted_web"
  },
  "request_id": "req_101112131415161718191a1b1c1d1e1f",
  "session": null,
  "type": "session.join",
  "v": 1
}
```

## `session.reconnect`

- Direction: client → server
- Family: session
- `request_id`: required
- `session`: session identifier
- Errors: `INVALID_RECONNECT_STATE`, `SESSION_UNAVAILABLE`

| Field | JSON type |
| --- | --- |
| `realm` | string |
| `reconnect_credential` | string |

```json
{
  "payload": {
    "realm": "local_network",
    "reconnect_credential": "reconnect-credential-sentinel"
  },
  "request_id": "req_101112131415161718191a1b1c1d1e1f",
  "session": "ses_000102030405060708090a0b0c0d0e0f",
  "type": "session.reconnect",
  "v": 1
}
```

## `session.join_approve`

- Direction: client → server
- Family: session
- `request_id`: required
- `session`: session identifier
- Errors: `HOST_REQUIRED`, `SESSION_UNAVAILABLE`, `SESSION_FULL`

| Field | JSON type |
| --- | --- |
| `join_request_id` | string |

```json
{
  "payload": {
    "join_request_id": "jrq_505152535455565758595a5b5c5d5e5f"
  },
  "request_id": "req_101112131415161718191a1b1c1d1e1f",
  "session": "ses_000102030405060708090a0b0c0d0e0f",
  "type": "session.join_approve",
  "v": 1
}
```

## `session.join_reject`

- Direction: client → server
- Family: session
- `request_id`: required
- `session`: session identifier
- Errors: `HOST_REQUIRED`, `SESSION_UNAVAILABLE`

| Field | JSON type |
| --- | --- |
| `join_request_id` | string |

```json
{
  "payload": {
    "join_request_id": "jrq_505152535455565758595a5b5c5d5e5f"
  },
  "request_id": "req_101112131415161718191a1b1c1d1e1f",
  "session": "ses_000102030405060708090a0b0c0d0e0f",
  "type": "session.join_reject",
  "v": 1
}
```

## `session.leave`

- Direction: client → server
- Family: session
- `request_id`: required
- `session`: session identifier
- Errors: `SESSION_UNAVAILABLE`

The payload is an empty object.

```json
{
  "payload": {},
  "request_id": "req_101112131415161718191a1b1c1d1e1f",
  "session": "ses_000102030405060708090a0b0c0d0e0f",
  "type": "session.leave",
  "v": 1
}
```

## `session.close`

- Direction: client → server
- Family: session
- `request_id`: required
- `session`: session identifier
- Errors: `HOST_REQUIRED`, `SESSION_UNAVAILABLE`

The payload is an empty object.

```json
{
  "payload": {},
  "request_id": "req_101112131415161718191a1b1c1d1e1f",
  "session": "ses_000102030405060708090a0b0c0d0e0f",
  "type": "session.close",
  "v": 1
}
```

## `chat.send`

- Direction: client → server
- Family: chat
- `request_id`: required
- `session`: session identifier
- Errors: `EMPTY_MESSAGE`, `MESSAGE_TOO_LONG`, `SESSION_CLOSED`

| Field | JSON type |
| --- | --- |
| `content` | string |

```json
{
  "payload": {
    "content": "hello, nearby friends"
  },
  "request_id": "req_101112131415161718191a1b1c1d1e1f",
  "session": "ses_000102030405060708090a0b0c0d0e0f",
  "type": "chat.send",
  "v": 1
}
```

## `game.invite`

- Direction: client → server
- Family: game
- `request_id`: required
- `session`: session identifier
- Errors: `INVITEE_UNAVAILABLE`, `FEATURE_UNAVAILABLE`

| Field | JSON type |
| --- | --- |
| `game` | string |
| `invitee_id` | string |

```json
{
  "payload": {
    "game": "tic_tac_toe",
    "invitee_id": "par_303132333435363738393a3b3c3d3e3f"
  },
  "request_id": "req_101112131415161718191a1b1c1d1e1f",
  "session": "ses_000102030405060708090a0b0c0d0e0f",
  "type": "game.invite",
  "v": 1
}
```

## `game.accept`

- Direction: client → server
- Family: game
- `request_id`: required
- `session`: session identifier
- Errors: `INACTIVE_GAME`

| Field | JSON type |
| --- | --- |
| `invitation_id` | string |

```json
{
  "payload": {
    "invitation_id": "inv_606162636465666768696a6b6c6d6e6f"
  },
  "request_id": "req_101112131415161718191a1b1c1d1e1f",
  "session": "ses_000102030405060708090a0b0c0d0e0f",
  "type": "game.accept",
  "v": 1
}
```

## `game.decline`

- Direction: client → server
- Family: game
- `request_id`: required
- `session`: session identifier
- Errors: `INACTIVE_GAME`

| Field | JSON type |
| --- | --- |
| `invitation_id` | string |

```json
{
  "payload": {
    "invitation_id": "inv_606162636465666768696a6b6c6d6e6f"
  },
  "request_id": "req_101112131415161718191a1b1c1d1e1f",
  "session": "ses_000102030405060708090a0b0c0d0e0f",
  "type": "game.decline",
  "v": 1
}
```

## `game.move`

- Direction: client → server
- Family: game
- `request_id`: required
- `session`: session identifier
- Errors: `INACTIVE_GAME`, `NOT_A_PLAYER`, `NOT_YOUR_TURN`, `CELL_OCCUPIED`, `CELL_OUT_OF_RANGE`

| Field | JSON type |
| --- | --- |
| `cell` | number |
| `game` | string |
| `game_id` | string |

```json
{
  "payload": {
    "cell": 4,
    "game": "tic_tac_toe",
    "game_id": "gam_404142434445464748494a4b4c4d4e4f"
  },
  "request_id": "req_101112131415161718191a1b1c1d1e1f",
  "session": "ses_000102030405060708090a0b0c0d0e0f",
  "type": "game.move",
  "v": 1
}
```

## `game.leave`

- Direction: client → server
- Family: game
- `request_id`: required
- `session`: session identifier
- Errors: `INACTIVE_GAME`, `NOT_A_PLAYER`

| Field | JSON type |
| --- | --- |
| `game_id` | string |

```json
{
  "payload": {
    "game_id": "gam_404142434445464748494a4b4c4d4e4f"
  },
  "request_id": "req_101112131415161718191a1b1c1d1e1f",
  "session": "ses_000102030405060708090a0b0c0d0e0f",
  "type": "game.leave",
  "v": 1
}
```

## `file.request`

- Direction: client → server
- Family: transfer
- `request_id`: required
- `session`: session identifier
- Errors: `FEATURE_UNAVAILABLE`, `UPLOAD_LIMIT_EXCEEDED`, `TRANSFER_UNAVAILABLE`

| Field | JSON type |
| --- | --- |
| `content_type` | string |
| `file_name` | string |
| `receiver_id` | string |
| `sha256` | string |
| `size_bytes` | number |

```json
{
  "payload": {
    "content_type": "image/jpeg",
    "file_name": "holiday-photo.jpg",
    "receiver_id": "par_303132333435363738393a3b3c3d3e3f",
    "sha256": "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
    "size_bytes": 2457600
  },
  "request_id": "req_101112131415161718191a1b1c1d1e1f",
  "session": "ses_000102030405060708090a0b0c0d0e0f",
  "type": "file.request",
  "v": 1
}
```

## `file.accept`

- Direction: client → server
- Family: transfer
- `request_id`: required
- `session`: session identifier
- Errors: `TRANSFER_UNAVAILABLE`, `TRANSFER_NOT_AUTHORIZED`, `TRANSFER_EXPIRED`

| Field | JSON type |
| --- | --- |
| `transfer_id` | string |

```json
{
  "payload": {
    "transfer_id": "trn_707172737475767778797a7b7c7d7e7f"
  },
  "request_id": "req_101112131415161718191a1b1c1d1e1f",
  "session": "ses_000102030405060708090a0b0c0d0e0f",
  "type": "file.accept",
  "v": 1
}
```

## `file.reject`

- Direction: client → server
- Family: transfer
- `request_id`: required
- `session`: session identifier
- Errors: `TRANSFER_UNAVAILABLE`, `TRANSFER_NOT_AUTHORIZED`, `TRANSFER_EXPIRED`

| Field | JSON type |
| --- | --- |
| `transfer_id` | string |

```json
{
  "payload": {
    "transfer_id": "trn_707172737475767778797a7b7c7d7e7f"
  },
  "request_id": "req_101112131415161718191a1b1c1d1e1f",
  "session": "ses_000102030405060708090a0b0c0d0e0f",
  "type": "file.reject",
  "v": 1
}
```

## `file.cancel`

- Direction: client → server
- Family: transfer
- `request_id`: required
- `session`: session identifier
- Errors: `TRANSFER_UNAVAILABLE`, `TRANSFER_NOT_AUTHORIZED`

| Field | JSON type |
| --- | --- |
| `transfer_id` | string |

```json
{
  "payload": {
    "transfer_id": "trn_707172737475767778797a7b7c7d7e7f"
  },
  "request_id": "req_101112131415161718191a1b1c1d1e1f",
  "session": "ses_000102030405060708090a0b0c0d0e0f",
  "type": "file.cancel",
  "v": 1
}
```

## `identity.current`

- Direction: server → client
- Family: identity
- `request_id`: required
- `session`: session identifier
- Errors: none (server events receive no response)

| Field | JSON type |
| --- | --- |
| `display_name` | string |
| `participant_id` | string |

```json
{
  "payload": {
    "display_name": "calm-otter-07",
    "participant_id": "par_202122232425262728292a2b2c2d2e2f"
  },
  "request_id": "req_101112131415161718191a1b1c1d1e1f",
  "session": "ses_000102030405060708090a0b0c0d0e0f",
  "type": "identity.current",
  "v": 1
}
```

## `identity.updated`

- Direction: server → client
- Family: identity
- `request_id`: optional
- `session`: session identifier
- Errors: none (server events receive no response)

| Field | JSON type |
| --- | --- |
| `display_name` | string |
| `participant_id` | string |

```json
{
  "payload": {
    "display_name": "quiet-lynx-99",
    "participant_id": "par_303132333435363738393a3b3c3d3e3f"
  },
  "session": "ses_000102030405060708090a0b0c0d0e0f",
  "type": "identity.updated",
  "v": 1
}
```

## `session.created`

- Direction: server → client
- Family: session
- `request_id`: required
- `session`: session identifier
- Errors: none (server events receive no response)

| Field | JSON type |
| --- | --- |
| `participant_id` | string |
| `pin` | string |
| `reconnect_credential` | string |
| `session` | object |

```json
{
  "payload": {
    "participant_id": "par_202122232425262728292a2b2c2d2e2f",
    "pin": "004217",
    "reconnect_credential": "reconnect-credential-sentinel",
    "session": {
      "capabilities": {
        "file_transfer": false
      },
      "presence": {
        "participants": [
          {
            "connection": "connected",
            "display_name": "calm-otter-07",
            "participant_id": "par_202122232425262728292a2b2c2d2e2f",
            "role": "host"
          },
          {
            "connection": "grace_period",
            "display_name": "calm-otter-07",
            "participant_id": "par_303132333435363738393a3b3c3d3e3f",
            "role": "member"
          }
        ],
        "pending_joins": [
          {
            "display_name": "brisk-heron-42",
            "join_request_id": "jrq_505152535455565758595a5b5c5d5e5f"
          }
        ]
      },
      "realm": "local_network"
    }
  },
  "request_id": "req_101112131415161718191a1b1c1d1e1f",
  "session": "ses_000102030405060708090a0b0c0d0e0f",
  "type": "session.created",
  "v": 1
}
```

## `session.join_pending`

- Direction: server → client
- Family: session
- `request_id`: required
- `session`: `null`
- Errors: none (server events receive no response)

| Field | JSON type |
| --- | --- |
| `join_request_id` | string |

```json
{
  "payload": {
    "join_request_id": "jrq_505152535455565758595a5b5c5d5e5f"
  },
  "request_id": "req_101112131415161718191a1b1c1d1e1f",
  "session": null,
  "type": "session.join_pending",
  "v": 1
}
```

## `session.join_request`

- Direction: server → client
- Family: session
- `request_id`: optional
- `session`: session identifier
- Errors: none (server events receive no response)

| Field | JSON type |
| --- | --- |
| `display_name` | string |
| `join_request_id` | string |

```json
{
  "payload": {
    "display_name": "brisk-heron-42",
    "join_request_id": "jrq_505152535455565758595a5b5c5d5e5f"
  },
  "session": "ses_000102030405060708090a0b0c0d0e0f",
  "type": "session.join_request",
  "v": 1
}
```

## `session.joined`

- Direction: server → client
- Family: session
- `request_id`: required
- `session`: session identifier
- Errors: none (server events receive no response)

| Field | JSON type |
| --- | --- |
| `participant_id` | string |
| `reconnect_credential` | string |
| `restored` | boolean |
| `session` | object |

```json
{
  "payload": {
    "participant_id": "par_303132333435363738393a3b3c3d3e3f",
    "reconnect_credential": "reconnect-credential-sentinel",
    "restored": true,
    "session": {
      "capabilities": {
        "file_transfer": true
      },
      "presence": {
        "participants": [
          {
            "connection": "connected",
            "display_name": "calm-otter-07",
            "participant_id": "par_202122232425262728292a2b2c2d2e2f",
            "role": "host"
          }
        ]
      },
      "realm": "hosted_web"
    }
  },
  "request_id": "req_101112131415161718191a1b1c1d1e1f",
  "session": "ses_000102030405060708090a0b0c0d0e0f",
  "type": "session.joined",
  "v": 1
}
```

## `session.snapshot`

- Direction: server → client
- Family: session
- `request_id`: optional
- `session`: session identifier
- Errors: none (server events receive no response)

| Field | JSON type |
| --- | --- |
| `capabilities` | object |
| `presence` | object |
| `realm` | string |

```json
{
  "payload": {
    "capabilities": {
      "file_transfer": false
    },
    "presence": {
      "participants": [
        {
          "connection": "connected",
          "display_name": "calm-otter-07",
          "participant_id": "par_202122232425262728292a2b2c2d2e2f",
          "role": "host"
        },
        {
          "connection": "grace_period",
          "display_name": "calm-otter-07",
          "participant_id": "par_303132333435363738393a3b3c3d3e3f",
          "role": "member"
        }
      ],
      "pending_joins": [
        {
          "display_name": "brisk-heron-42",
          "join_request_id": "jrq_505152535455565758595a5b5c5d5e5f"
        }
      ]
    },
    "realm": "local_network"
  },
  "session": "ses_000102030405060708090a0b0c0d0e0f",
  "type": "session.snapshot",
  "v": 1
}
```

## `session.closed`

- Direction: server → client
- Family: session
- `request_id`: optional
- `session`: session identifier
- Errors: none (server events receive no response)

The payload is an empty object.

```json
{
  "payload": {},
  "session": "ses_000102030405060708090a0b0c0d0e0f",
  "type": "session.closed",
  "v": 1
}
```

## `presence.update`

- Direction: server → client
- Family: presence
- `request_id`: optional
- `session`: session identifier
- Errors: none (server events receive no response)

| Field | JSON type |
| --- | --- |
| `participants` | array |
| `pending_joins` | array |

```json
{
  "payload": {
    "participants": [
      {
        "connection": "connected",
        "display_name": "calm-otter-07",
        "participant_id": "par_202122232425262728292a2b2c2d2e2f",
        "role": "host"
      },
      {
        "connection": "grace_period",
        "display_name": "calm-otter-07",
        "participant_id": "par_303132333435363738393a3b3c3d3e3f",
        "role": "member"
      }
    ],
    "pending_joins": [
      {
        "display_name": "brisk-heron-42",
        "join_request_id": "jrq_505152535455565758595a5b5c5d5e5f"
      }
    ]
  },
  "session": "ses_000102030405060708090a0b0c0d0e0f",
  "type": "presence.update",
  "v": 1
}
```

## `participant.joined`

- Direction: server → client
- Family: presence
- `request_id`: optional
- `session`: session identifier
- Errors: none (server events receive no response)

| Field | JSON type |
| --- | --- |
| `connection` | string |
| `display_name` | string |
| `participant_id` | string |
| `role` | string |

```json
{
  "payload": {
    "connection": "connected",
    "display_name": "calm-otter-07",
    "participant_id": "par_202122232425262728292a2b2c2d2e2f",
    "role": "host"
  },
  "session": "ses_000102030405060708090a0b0c0d0e0f",
  "type": "participant.joined",
  "v": 1
}
```

## `participant.left`

- Direction: server → client
- Family: presence
- `request_id`: optional
- `session`: session identifier
- Errors: none (server events receive no response)

| Field | JSON type |
| --- | --- |
| `participant_id` | string |

```json
{
  "payload": {
    "participant_id": "par_303132333435363738393a3b3c3d3e3f"
  },
  "session": "ses_000102030405060708090a0b0c0d0e0f",
  "type": "participant.left",
  "v": 1
}
```

## `chat.sent`

- Direction: server → client
- Family: chat
- `request_id`: optional
- `session`: session identifier
- Errors: none (server events receive no response)

| Field | JSON type |
| --- | --- |
| `content` | string |
| `message_id` | string |
| `sender_id` | string |
| `sender_name` | string |
| `sequence` | number |
| `server_timestamp` | number |

```json
{
  "payload": {
    "content": "hello, nearby friends",
    "message_id": "msg_808182838485868788898a8b8c8d8e8f",
    "sender_id": "par_202122232425262728292a2b2c2d2e2f",
    "sender_name": "calm-otter-07",
    "sequence": 7,
    "server_timestamp": 1764420000000
  },
  "session": "ses_000102030405060708090a0b0c0d0e0f",
  "type": "chat.sent",
  "v": 1
}
```

## `chat.history`

- Direction: server → client
- Family: chat
- `request_id`: optional
- `session`: session identifier
- Errors: none (server events receive no response)

| Field | JSON type |
| --- | --- |
| `messages` | array |

```json
{
  "payload": {
    "messages": [
      {
        "content": "hello, nearby friends",
        "message_id": "msg_808182838485868788898a8b8c8d8e8f",
        "sender_id": "par_202122232425262728292a2b2c2d2e2f",
        "sender_name": "calm-otter-07",
        "sequence": 7,
        "server_timestamp": 1764420000000
      }
    ]
  },
  "session": "ses_000102030405060708090a0b0c0d0e0f",
  "type": "chat.history",
  "v": 1
}
```

## `chat.deleted`

- Direction: server → client
- Family: chat
- `request_id`: optional
- `session`: session identifier
- Errors: none (server events receive no response)

| Field | JSON type |
| --- | --- |
| `message_ids` | array |

```json
{
  "payload": {
    "message_ids": [
      "msg_808182838485868788898a8b8c8d8e8f"
    ]
  },
  "session": "ses_000102030405060708090a0b0c0d0e0f",
  "type": "chat.deleted",
  "v": 1
}
```

## `game.invited`

- Direction: server → client
- Family: game
- `request_id`: optional
- `session`: session identifier
- Errors: none (server events receive no response)

| Field | JSON type |
| --- | --- |
| `expires_at` | number |
| `game` | string |
| `invitation_id` | string |
| `invitee_id` | string |
| `inviter_id` | string |

```json
{
  "payload": {
    "expires_at": 1764420300000,
    "game": "tic_tac_toe",
    "invitation_id": "inv_606162636465666768696a6b6c6d6e6f",
    "invitee_id": "par_303132333435363738393a3b3c3d3e3f",
    "inviter_id": "par_202122232425262728292a2b2c2d2e2f"
  },
  "session": "ses_000102030405060708090a0b0c0d0e0f",
  "type": "game.invited",
  "v": 1
}
```

## `game.declined`

- Direction: server → client
- Family: game
- `request_id`: optional
- `session`: session identifier
- Errors: none (server events receive no response)

| Field | JSON type |
| --- | --- |
| `invitation_id` | string |

```json
{
  "payload": {
    "invitation_id": "inv_606162636465666768696a6b6c6d6e6f"
  },
  "session": "ses_000102030405060708090a0b0c0d0e0f",
  "type": "game.declined",
  "v": 1
}
```

## `game.invite_expired`

- Direction: server → client
- Family: game
- `request_id`: optional
- `session`: session identifier
- Errors: none (server events receive no response)

| Field | JSON type |
| --- | --- |
| `invitation_id` | string |

```json
{
  "payload": {
    "invitation_id": "inv_606162636465666768696a6b6c6d6e6f"
  },
  "session": "ses_000102030405060708090a0b0c0d0e0f",
  "type": "game.invite_expired",
  "v": 1
}
```

## `game.state`

- Direction: server → client
- Family: game
- `request_id`: optional
- `session`: session identifier
- Errors: none (server events receive no response)

| Field | JSON type |
| --- | --- |
| `board` | array |
| `game` | string |
| `game_id` | string |
| `players` | array |
| `status` | string |
| `timeout_at` | number |
| `turn` | string |
| `updated_at` | number |

```json
{
  "payload": {
    "board": [
      "X",
      null,
      "O",
      null,
      "X",
      null,
      null,
      null,
      null
    ],
    "game": "tic_tac_toe",
    "game_id": "gam_404142434445464748494a4b4c4d4e4f",
    "players": [
      {
        "mark": "X",
        "participant_id": "par_202122232425262728292a2b2c2d2e2f"
      },
      {
        "mark": "O",
        "participant_id": "par_303132333435363738393a3b3c3d3e3f"
      }
    ],
    "status": "active",
    "timeout_at": 1764420061000,
    "turn": "par_303132333435363738393a3b3c3d3e3f",
    "updated_at": 1764420001000
  },
  "session": "ses_000102030405060708090a0b0c0d0e0f",
  "type": "game.state",
  "v": 1
}
```

## `game.finished`

- Direction: server → client
- Family: game
- `request_id`: optional
- `session`: session identifier
- Errors: none (server events receive no response)

| Field | JSON type |
| --- | --- |
| `board` | array |
| `game` | string |
| `game_id` | string |
| `line` | array |
| `players` | array |
| `status` | string |
| `timeout_at` | number |
| `turn` | string |
| `updated_at` | number |
| `winner_id` | string |

```json
{
  "payload": {
    "board": [
      "X",
      null,
      "O",
      null,
      "X",
      null,
      null,
      null,
      null
    ],
    "game": "tic_tac_toe",
    "game_id": "gam_404142434445464748494a4b4c4d4e4f",
    "line": [
      0,
      4,
      8
    ],
    "players": [
      {
        "mark": "X",
        "participant_id": "par_202122232425262728292a2b2c2d2e2f"
      },
      {
        "mark": "O",
        "participant_id": "par_303132333435363738393a3b3c3d3e3f"
      }
    ],
    "status": "won",
    "timeout_at": 1764420061000,
    "turn": "par_303132333435363738393a3b3c3d3e3f",
    "updated_at": 1764420001000,
    "winner_id": "par_202122232425262728292a2b2c2d2e2f"
  },
  "session": "ses_000102030405060708090a0b0c0d0e0f",
  "type": "game.finished",
  "v": 1
}
```

## `file.requested`

- Direction: server → client
- Family: transfer
- `request_id`: required
- `session`: session identifier
- Errors: none (server events receive no response)

| Field | JSON type |
| --- | --- |
| `expires_at` | number |
| `receiver_id` | string |
| `transfer_id` | string |

```json
{
  "payload": {
    "expires_at": 1764420300000,
    "receiver_id": "par_303132333435363738393a3b3c3d3e3f",
    "transfer_id": "trn_707172737475767778797a7b7c7d7e7f"
  },
  "request_id": "req_101112131415161718191a1b1c1d1e1f",
  "session": "ses_000102030405060708090a0b0c0d0e0f",
  "type": "file.requested",
  "v": 1
}
```

## `file.request_received`

- Direction: server → client
- Family: transfer
- `request_id`: optional
- `session`: session identifier
- Errors: none (server events receive no response)

| Field | JSON type |
| --- | --- |
| `content_type` | string |
| `expires_at` | number |
| `file_name` | string |
| `sender_id` | string |
| `sha256` | string |
| `size_bytes` | number |
| `transfer_id` | string |

```json
{
  "payload": {
    "content_type": "image/jpeg",
    "expires_at": 1764420300000,
    "file_name": "holiday-photo.jpg",
    "sender_id": "par_202122232425262728292a2b2c2d2e2f",
    "sha256": "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
    "size_bytes": 2457600,
    "transfer_id": "trn_707172737475767778797a7b7c7d7e7f"
  },
  "session": "ses_000102030405060708090a0b0c0d0e0f",
  "type": "file.request_received",
  "v": 1
}
```

## `file.authorized`

- Direction: server → client
- Family: transfer
- `request_id`: optional
- `session`: session identifier
- Errors: none (server events receive no response)

| Field | JSON type |
| --- | --- |
| `expires_at` | number |
| `transfer_id` | string |
| `upload_token` | string |
| `upload_url` | string |

```json
{
  "payload": {
    "expires_at": 1764420300000,
    "transfer_id": "trn_707172737475767778797a7b7c7d7e7f",
    "upload_token": "upload-token-sentinel",
    "upload_url": "/api/transfers/trn_707172737475767778797a7b7c7d7e7f/upload"
  },
  "session": "ses_000102030405060708090a0b0c0d0e0f",
  "type": "file.authorized",
  "v": 1
}
```

## `file.progress`

- Direction: server → client
- Family: transfer
- `request_id`: optional
- `session`: session identifier
- Errors: none (server events receive no response)

| Field | JSON type |
| --- | --- |
| `total_bytes` | number |
| `transfer_id` | string |
| `transferred_bytes` | number |

```json
{
  "payload": {
    "total_bytes": 2457600,
    "transfer_id": "trn_707172737475767778797a7b7c7d7e7f",
    "transferred_bytes": 1024
  },
  "session": "ses_000102030405060708090a0b0c0d0e0f",
  "type": "file.progress",
  "v": 1
}
```

## `file.ready`

- Direction: server → client
- Family: transfer
- `request_id`: optional
- `session`: session identifier
- Errors: none (server events receive no response)

| Field | JSON type |
| --- | --- |
| `content_type` | string |
| `download_url` | string |
| `file_name` | string |
| `size_bytes` | number |
| `transfer_id` | string |

```json
{
  "payload": {
    "content_type": "image/jpeg",
    "download_url": "/api/transfers/trn_707172737475767778797a7b7c7d7e7f/download",
    "file_name": "holiday-photo.jpg",
    "size_bytes": 2457600,
    "transfer_id": "trn_707172737475767778797a7b7c7d7e7f"
  },
  "session": "ses_000102030405060708090a0b0c0d0e0f",
  "type": "file.ready",
  "v": 1
}
```

## `file.complete`

- Direction: server → client
- Family: transfer
- `request_id`: optional
- `session`: session identifier
- Errors: none (server events receive no response)

| Field | JSON type |
| --- | --- |
| `file_name` | string |
| `sha256` | string |
| `size_bytes` | number |
| `transfer_id` | string |

```json
{
  "payload": {
    "file_name": "holiday-photo.jpg",
    "sha256": "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
    "size_bytes": 2457600,
    "transfer_id": "trn_707172737475767778797a7b7c7d7e7f"
  },
  "session": "ses_000102030405060708090a0b0c0d0e0f",
  "type": "file.complete",
  "v": 1
}
```

## `file.failed`

- Direction: server → client
- Family: transfer
- `request_id`: optional
- `session`: session identifier
- Errors: none (server events receive no response)

| Field | JSON type |
| --- | --- |
| `reason` | string |
| `transfer_id` | string |

```json
{
  "payload": {
    "reason": "hash_mismatch",
    "transfer_id": "trn_707172737475767778797a7b7c7d7e7f"
  },
  "session": "ses_000102030405060708090a0b0c0d0e0f",
  "type": "file.failed",
  "v": 1
}
```

## `file.expired`

- Direction: server → client
- Family: transfer
- `request_id`: optional
- `session`: session identifier
- Errors: none (server events receive no response)

| Field | JSON type |
| --- | --- |
| `transfer_id` | string |

```json
{
  "payload": {
    "transfer_id": "trn_707172737475767778797a7b7c7d7e7f"
  },
  "session": "ses_000102030405060708090a0b0c0d0e0f",
  "type": "file.expired",
  "v": 1
}
```

## `system.error`

- Direction: server → client
- Family: system
- `request_id`: optional
- `session`: session identifier or `null`
- Errors: carries any error code

| Field | JSON type |
| --- | --- |
| `code` | string |
| `message` | string |

```json
{
  "payload": {
    "code": "SESSION_FULL",
    "message": "The session has reached its participant limit."
  },
  "session": "ses_000102030405060708090a0b0c0d0e0f",
  "type": "system.error",
  "v": 1
}
```

## `server.shutdown`

- Direction: server → client
- Family: system
- `request_id`: optional
- `session`: session identifier or `null`
- Errors: none (server events receive no response)

The payload is an empty object.

```json
{
  "payload": {},
  "session": "ses_000102030405060708090a0b0c0d0e0f",
  "type": "server.shutdown",
  "v": 1
}
```

## `session.expired`

- Direction: server → client
- Family: system
- `request_id`: optional
- `session`: session identifier
- Errors: none (server events receive no response)

The payload is an empty object.

```json
{
  "payload": {},
  "session": "ses_000102030405060708090a0b0c0d0e0f",
  "type": "session.expired",
  "v": 1
}
```
