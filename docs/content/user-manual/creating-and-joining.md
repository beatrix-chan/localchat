+++
title = "Creating and joining"
weight = 5
+++

These steps are for LocalChat TUI. For hosted web sessions in a browser, see [LocalChat Web](@/user-manual/localchat-web.md).

## Create session

1. On the start screen, press <kbd>C</kbd> (or start the app with `localchat-tui create`).
2. The app starts a local server on this device and makes you the host. The header shows your six-digit PIN.
3. The status line tells you who can reach the session:
   - With the default `--bind 127.0.0.1`, only this device can join. To let others join, quit and start again with `--bind 0.0.0.0` or with your LAN address, such as `--bind 192.168.1.20`.
   - With another address, it shows the address and port others should use.
4. Tell the people you invite your device's address, the port (default `8787`), and the PIN. Share the PIN only with them.

Your operating system may ask whether LocalChat TUI may accept network connections. Allow it on private networks only.

## Join session

1. On the start screen, press <kbd>J</kbd> (or start with `localchat-tui join HOST`).
2. Type the host address, such as `192.168.1.20:8787`. The port defaults to `8787`. Type only the address and port, without `ws://` or `http://`. An IP address always works. A device name such as `laptop.local` works only if the host started LocalChat TUI with that name in `LOCALCHAT_ALLOWED_HOSTS` (see [Troubleshooting](@/user-manual/troubleshooting.md)).
3. Press <kbd>&#11134;</kbd>, type the six-digit PIN, and press <kbd>Enter</kbd>.
4. Wait for the host to approve. <kbd>Esc</kbd> cancels.
5. Once approved, you see the session and its recent messages.

If the join does not go through, the app returns to Join session with the address kept and the PIN cleared, and the status line shows a typed error:

| Error | Meaning |
| --- | --- |
| `SESSION_UNAVAILABLE` | The PIN is wrong or expired, or there is no session to join. The message is the same in every case, so it never says whether a session exists. |
| `JOIN_REJECTED` | The host rejected your request, or did not answer in time. |
| `SESSION_FULL` | The session has reached its participant limit. |
| `RATE_LIMITED` | Too many attempts. The message says how many seconds to wait. |

## Approve or reject join requests (host)

Join requests appear under **Join requests** in Participants, and the status line announces each one. Press <kbd>&#11134;</kbd> to move to Participants, select the request with <kbd>&uarr;</kbd>/<kbd>&darr;</kbd>, then press <kbd>A</kbd> to approve or <kbd>R</kbd> to reject.

If the session is full when you approve, the status line shows `SESSION_FULL` and the request stays in the list. You can approve it once someone leaves, or reject it.

## Nearby sessions

Nearby sessions lists LocalChat TUI sessions on your current local network. It uses mDNS (multicast DNS service discovery) and is available only when both of these are true:

- LocalChat TUI starts with `LOCALCHAT_DISCOVERY_ENABLED=true` in its environment.
- The device has a current-LAN interface: a network interface, other than loopback, with an IPv4 address and netmask.

Otherwise pressing <kbd>N</kbd> on the start screen shows "Nearby sessions is not available in this version." LocalChat Web never offers Nearby sessions.

When it is available:

- <kbd>N</kbd> on the start screen opens the Nearby sessions screen. It stays off until you press <kbd>O</kbd>; <kbd>O</kbd> again turns it off. In a session, <kbd>^ Ctrl</kbd> <kbd>N</kbd> turns it on or off. The screen and the Participants pane show `Nearby sessions: on` or `off`.
- Nothing is advertised or searched for until you turn it on. Turning it off, or quitting, withdraws your advertisement and stops all discovery traffic.
- Discovery traffic uses only the current-LAN interface, never loopback or other networks.
- While it is on, a session you host is advertised to nearby devices with your display name. A session that only this device can join is not advertised; start LocalChat TUI with `--bind 0.0.0.0` so others can join. Advertisements hold no PIN, messages, participant list, device name, or user account name. Their names come from a random identifier that is new for each hosted session.
- The list shows only local network sessions on your current network. Hosted web sessions and sessions outside your network are never listed. Press <kbd>R</kbd> to refresh it.
- Select a session with <kbd>&uarr;</kbd>/<kbd>&darr;</kbd> and press <kbd>Enter</kbd>. The Join session form opens with the address filled in. You still enter the PIN, and the host still approves or rejects your request.

## Local network sessions and hosted web sessions

Local network sessions and hosted web sessions are separate. LocalChat TUI creates and joins only local network sessions. A TUI user cannot join a hosted web session, and a browser user cannot join a local network session.

The PIN is a convenience code for joining, not a password.
