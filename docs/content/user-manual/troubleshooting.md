+++
title = "Troubleshooting"
weight = 9
+++

These answers are for LocalChat TUI.

## Others cannot join my session

- The status line after Create session says "Only this device can join": your server listens on `127.0.0.1`. Quit and start with `localchat-tui --bind 0.0.0.0` or with your LAN address.
- Check that both devices are on the same network and that the joining person typed your address and port, such as `192.168.1.20:8787`.
- A firewall may block the port. Allow LocalChat TUI, or the port you chose with `--port`, on private networks.

## Joining by device name fails

If joining with an address such as `laptop.local:8787` reports "… did not answer as a LocalChat TUI server." while joining with the host's IP address works, the host's server refused the name. It accepts IP addresses and `localhost`, and other names only when they are listed, which protects it from web pages that try to reach it through a look-alike name. Either type the host's IP address, or have the host quit and start again with the name listed:

```sh
LOCALCHAT_ALLOWED_HOSTS=laptop.local localchat-tui --bind 0.0.0.0 create
```

On Windows PowerShell, run `$env:LOCALCHAT_ALLOWED_HOSTS = "laptop.local"` first. Separate several names with commas. Ports, `http://`, and IP addresses are not allowed in the list.

## "Port 8787 is already in use"

Another program, or another LocalChat TUI that is hosting, uses the port. Close it or start with another port, such as `--port 8788`. Joining people then type that port.

## "Could not connect to …"

The address is wrong, the host is not running LocalChat TUI, or the network blocks the connection. Check the address and ask the host whether their status line shows who can join.

## "The connection to the host was lost."

The app tried to reconnect for about 30 seconds and could not. Press <kbd>^ Ctrl</kbd> <kbd>L</kbd> to leave, then join again. The host may have quit, which ends the session.

## "The terminal is too small."

Resize the terminal to at least 40 columns by 12 rows.

## My name is not remembered

The status line says "Your display name could not be saved on this device for next time." when the settings folder cannot be written, or when neither `APPDATA` (Windows) nor `XDG_CONFIG_HOME` or `HOME` is set. The app still works; you choose a name each time. See [Display names](@/user-manual/display-names.md).

## The app will not start

A startup message such as `invalid configuration value for LOCALCHAT_ENV` names an environment variable with a value the app does not accept. Fix or remove that variable. `LOCALCHAT_ENV=demo` is for LocalChat Web only.

## Building from source

Run `cargo build --workspace`. Check that Rust is installed with `rustc --version`.

## "Nearby sessions is not available in this version."

Nearby sessions needs `LOCALCHAT_DISCOVERY_ENABLED=true` when LocalChat TUI starts, and a current-LAN interface: a network interface, other than loopback, with an IPv4 address and netmask. Quit, then start again with the variable set:

```sh
LOCALCHAT_DISCOVERY_ENABLED=true localchat-tui --bind 0.0.0.0
```

On Windows PowerShell, run `$env:LOCALCHAT_DISCOVERY_ENABLED = "true"` first. If the device is not connected to a network, connect it and start again.

## Nearby sessions is on but the list stays empty

- The other device must also have Nearby sessions turned on, be hosting a session, and be started with `--bind 0.0.0.0` or its LAN address.
- Both devices must be on the same local network. Sessions outside it are never listed.
- A firewall may block mDNS, which uses UDP port 5353. Allow LocalChat TUI on private networks.
- Press <kbd>R</kbd> to refresh. A host that quit drops out of the list within about 30 seconds.

## File transfer says it is not available

File transfer is off by default. The person who runs the server must start it with `LOCALCHAT_FILE_TRANSFER_ENABLED=true` and `LOCALCHAT_TRANSFER_DIR` set to an absolute folder, then you create a new session. See [File sharing](@/user-manual/file-sharing.md).

## A file transfer is stuck after reconnecting

Events missed while you were disconnected are not replayed. Cancel the transfer and send the file again.
