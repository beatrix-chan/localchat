// Origin-derived HTTP and WebSocket endpoints.
//
// The HTTP base is the page origin unchanged. The WebSocket base maps
// http to ws and https to wss. No host, port, or scheme is stored here; the
// root-relative routes come from the shell's data attributes.

export const SESSION_PLACEHOLDER = "{session}";

function rootRelative(path) {
  if (typeof path !== "string" || !path.startsWith("/") || path.startsWith("//")) {
    throw new TypeError("endpoint paths must be root-relative");
  }
  return path;
}

// Returns the endpoints for `origin`, normally `window.location.origin`.
export function deriveEndpoints(origin, paths) {
  if (typeof origin !== "string" || !/^https?:\/\/[A-Za-z0-9.\-:[\]]+$/.test(origin)) {
    throw new TypeError("the page origin must use http or https");
  }
  const events = rootRelative(paths.events);
  const sessionEvents = rootRelative(paths.sessionEvents);
  const httpBase = origin;
  const wsBase = httpBase.replace(/^http/, "ws");
  return Object.freeze({
    httpBase,
    wsBase,
    httpUrl: (path) => httpBase + rootRelative(path),
    eventsUrl: wsBase + events,
    sessionEventsUrl: (sessionId) =>
      wsBase + sessionEvents.replace(SESSION_PLACEHOLDER, encodeURIComponent(sessionId)),
  });
}
