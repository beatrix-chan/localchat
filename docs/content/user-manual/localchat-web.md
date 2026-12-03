+++
title = "LocalChat Web"
weight = 4
+++

LocalChat Web is a browser app for hosted web sessions. It is meant to run as a limited public demo on Render. That deployment is not set up yet *(planned)*; today you run it yourself, see [Development setup](@/developer-guide/development-setup.md).

> Hosted web sessions are separate from local network sessions. This service does not discover, connect to, or relay messages to sessions running on your local network.

The header shows **Hosted web session** and **Public demo**, your connection state, and, for the host, the PIN.

## Choose a name

Before your first session, the page suggests a display name such as `brave-otter-42`. Your browser draws it with its secure random source.

- **Use this name** keeps it.
- **Generate a new name** draws another.
- **Edit name** opens a field. **Save name** checks the name and keeps it; **Cancel** closes the field.

Names use only lowercase letters, digits, and hyphens, at most 32 characters by default. The server checks every name again. Your browser saves the confirmed name for next time (in `localStorage` for this site). It is the only thing LocalChat Web saves. Clear this site's data in your browser to forget it. To change your name later, choose **Edit name** on the start screen.

## Create session

Choose **Create session**. You become the host, and the header shows the six-digit PIN. Share it only with the people you invite. They open the same LocalChat Web address.

The server must allow new sessions. Under **Server** in the Participants area, **New sessions** says `Allowed` or `Turned off on this server`. When it is off, Create session shows `FEATURE_UNAVAILABLE`.

## Join session

Type the PIN and choose **Join session**. Wait for the host to approve you. **Cancel** stops waiting. A wrong PIN, a full session, or a rejected request shows a typed error. The message never says whether a session exists.

The host sees each request under **Join requests** in Participants, with **Approve** and **Reject** buttons.

## Chat and participants

- Type in the message field and press <kbd>Enter</kbd> or choose **Send**. A rejected message stays in the field.
- When you join, you see the recent messages the session still holds: up to 200 by default, or 100 in hosted mode (`LOCALCHAT_ENV=demo`).
- If you scroll up, new messages do not move your view.
- Participants shows who is connected, who is the host, and who may reconnect after their connection dropped. Below 768 pixels wide, Participants is behind a **Participants** button.
- If the connection drops, the page tries to reconnect for about 30 seconds.

## If the page cannot connect

The server accepts a live connection only from its own page. Open LocalChat Web at the address the server runs on, for example `http://127.0.0.1:8787/` or `http://192.168.1.42:8787/` when you run it yourself. When you run it yourself, open it by IP address or `localhost`; a device name such as `http://laptop.local:8787/` connects only if that name is in `LOCALCHAT_ALLOWED_HOSTS` on the server. A page copied to another site, opened from a file, or embedded elsewhere cannot connect. In hosted mode (`LOCALCHAT_ENV=demo`) the server accepts only its configured public address, `LOCALCHAT_PUBLIC_URL`, so open that exact address.

## Leave or end

**Leave session** takes you back to the start screen. The host also sees **End session**, which ends the session for everyone after a confirmation. When a session ends, the server deletes its chat, participants, and PIN.

**Tic-tac-toe** and **Files** are in the action bar but not available in this version *(planned)*. LAN discovery is never available in LocalChat Web.
