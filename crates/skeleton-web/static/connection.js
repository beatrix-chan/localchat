// One WebSocket connection carrying protocol envelopes as JSON text.
//
// The connection reports frames and lifecycle changes to its handlers and
// never interprets events itself.

// Opens a connection to `url`.
//
// handlers.onOpen(): the socket is open.
// handlers.onEnvelope(value): a text frame parsed as JSON.
// handlers.onMalformed(): a frame that is not JSON text.
// handlers.onClose(intentional): the socket closed; `intentional` is true
//   only after close() was called.
export function openConnection(url, handlers) {
  let intentional = false;
  const socket = new WebSocket(url);

  socket.addEventListener("open", () => handlers.onOpen());
  socket.addEventListener("message", (event) => {
    if (typeof event.data !== "string") {
      handlers.onMalformed();
      return;
    }
    let value;
    try {
      value = JSON.parse(event.data);
    } catch {
      handlers.onMalformed();
      return;
    }
    handlers.onEnvelope(value);
  });
  socket.addEventListener("close", () => handlers.onClose(intentional));

  return Object.freeze({
    // Sends `envelope` and returns whether the socket was open.
    send(envelope) {
      if (socket.readyState !== WebSocket.OPEN) {
        return false;
      }
      socket.send(JSON.stringify(envelope));
      return true;
    },
    close() {
      intentional = true;
      if (socket.readyState === WebSocket.CONNECTING || socket.readyState === WebSocket.OPEN) {
        socket.close(1000);
      }
    },
  });
}
