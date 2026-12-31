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

Names use only lowercase letters, digits, and hyphens, at most 32 characters by default. The server checks every name again. Your browser saves the confirmed name for next time (in `localStorage` for this site). Apart from received files you choose to save, it is the only thing LocalChat Web saves. Clear this site's data in your browser to forget it. To change your name later, choose **Edit name** on the start screen.

## Create session

Choose **Create session**. You become the host, and the header shows the six-digit PIN. Share it only with the people you invite. They open the same LocalChat Web address.

The server must allow new sessions. Under **Server** in the Participants area, **New sessions** says `Allowed` or `Turned off on this server`. When it is off, Create session shows `FEATURE_UNAVAILABLE`.

## Join session

Type the PIN and choose **Join session**. The page says it is waiting for the host to approve your join request. **Cancel** stops waiting.

If the join fails, you return to the start screen and the error area shows the message with its code, for example `(SESSION_UNAVAILABLE)`, `(JOIN_REJECTED)`, `(SESSION_FULL)`, or `(RATE_LIMITED)` with the number of seconds to wait. A wrong or expired PIN gets the same message as a PIN with no session, so the message never says whether a session exists. The codes are explained in [Creating and joining](@/user-manual/creating-and-joining.md).

The host sees each request under **Join requests** in Participants, and the status area announces it. **Approve** admits the person and **Reject** turns them away. If the session is full when you approve, the error area shows `SESSION_FULL` and the request stays in the list.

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

## Tic-tac-toe

**Tic-tac-toe** in the action bar opens and closes the board. See [Tic-tac-toe](@/user-manual/tic-tac-toe.md) for inviting, answering, and playing.

## Files

File transfer is off unless the person running the server turns it on with `LOCALCHAT_FILE_TRANSFER_ENABLED=true` and sets `LOCALCHAT_TRANSFER_DIR` to an absolute directory outside the web files. While it is off, **Files** says the feature is not available on this server.

To send a file:

1. Choose **Send file** next to the person in Participants and pick one file.
2. Wait for them to accept. The upload then starts by itself.
3. The **Files** panel shows upload progress, then **Delivered** once they have downloaded it.

To receive a file:

1. The **Files** panel opens with the file name, size, and sender. Choose **Accept** or **Reject**.
2. When it is ready, choose **Download**.
3. Choose **Save file** to save it with your browser. LocalChat never opens or previews a received file.

The sender can **Cancel** an unfinished transfer, and the receiver can **Cancel** after accepting. An interrupted download can be tried again until the transfer expires. **Dismiss** removes a finished entry, so save a downloaded file before you dismiss it, leave the session, or close the page.

Files are not checked for safety, so save only files you trust. By default the server allows up to 25 MiB per file, or 5 MiB in hosted mode (`LOCALCHAT_ENV=demo`), and a transfer expires 10 minutes after the request, or 5 in hosted mode. The server keeps the file only while the transfer is active.

LAN discovery is never available in LocalChat Web.
