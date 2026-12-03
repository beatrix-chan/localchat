+++
title = "Troubleshooting"
+++

These answers are for LocalChat TUI.

## Others cannot join my session

- The status line after Create session says "Only this device can join": your server listens on `127.0.0.1`. Quit and start with `localchat-tui --bind 0.0.0.0` or with your LAN address.
- Check that both devices are on the same network and that the joining person typed your address and port, such as `192.168.1.20:8787`.
- A firewall may block the port. Allow LocalChat TUI, or the port you chose with `--port`, on private networks.

## "Port 8787 is already in use"

Another program, or another LocalChat TUI that is hosting, uses the port. Close it or start with another port, such as `--port 8788`. Joining people then type that port.

## "Could not connect to …"

The address is wrong, the host is not running LocalChat TUI, or the network blocks the connection. Check the address and ask the host whether their status line shows who can join.

## "The connection to the host was lost."

The app tried to reconnect for about 30 seconds and could not. Press **Ctrl+L** to leave, then join again. The host may have quit, which ends the session.

## "The terminal is too small."

Resize the terminal to at least 40 columns by 12 rows.

## My name is not remembered

The status line says "Your display name could not be saved on this device for next time." when the settings folder cannot be written, or when neither `APPDATA` (Windows) nor `XDG_CONFIG_HOME` or `HOME` is set. The app still works; you choose a name each time. See [Display names](@/user-manual/display-names.md).

## The app will not start

A startup message such as `invalid configuration value for LOCALCHAT_ENV` names an environment variable with a value the app does not accept. Fix or remove that variable. `LOCALCHAT_ENV=demo` is for LocalChat Web only.

## Building from source

Run `cargo build --workspace`. Check that Rust is installed with `rustc --version`.

Nearby-session discovery and file transfer are not available yet, so there is nothing to troubleshoot for them *(planned)*.
