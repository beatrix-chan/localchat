// The browser view model and its reducer.
//
// reduce(state, input) returns { state, effects } and never mutates its
// arguments. Session, presence, chat, and game state change only through
// canonical server events. A command the user sends changes only pending
// and waiting state; a rejected command changes only status and pending
// state. The reducer does not decide whether the server should have
// accepted anything.
//
// Inputs:
//   { kind: "server", envelope }       a parsed server frame
//   { kind: "malformed" }              a frame that could not be parsed
//   { kind: "connection", state }      "connecting" | "connected" |
//                                      "reconnecting" | "disconnected"
//   { kind: "command", envelope }      a command about to be sent
//   { kind: "name_confirmed", name }   the user accepted a display name
//   { kind: "edit_name" }              return to the name screen
//   { kind: "cancel_waiting" }         stop creating or joining
//   { kind: "left_locally" }           leave while the server is unreachable
//   { kind: "notice", level, text }    a local status message
//
// Effects:
//   { kind: "close_connection" }
//   { kind: "credential", sessionId, credential }   keep for reconnection
//   { kind: "forget_credential" }
//   { kind: "preserve_name", name }
//   { kind: "answered", requestId, command }        a correlated response
//   { kind: "rejected", requestId, command, code }  a correlated error

const SESSION_ENDING_ERRORS = new Set(["SESSION_CLOSED", "INVALID_RECONNECT_STATE"]);
const MAX_STATUS_CHARS = 300;

class PayloadError extends Error {}

function object(value) {
  if (value === null || typeof value !== "object" || Array.isArray(value)) {
    throw new PayloadError("expected an object");
  }
  return value;
}

function string(value) {
  if (typeof value !== "string") {
    throw new PayloadError("expected a string");
  }
  return value;
}

function array(value) {
  if (!Array.isArray(value)) {
    throw new PayloadError("expected an array");
  }
  return value;
}

function count(value) {
  if (!Number.isSafeInteger(value) || value < 0) {
    throw new PayloadError("expected a non-negative integer");
  }
  return value;
}

function oneOf(value, allowed) {
  if (!allowed.includes(value)) {
    throw new PayloadError("unexpected value");
  }
  return value;
}

function parseParticipant(value) {
  const item = object(value);
  return Object.freeze({
    participantId: string(item.participant_id),
    displayName: string(item.display_name),
    role: oneOf(item.role, ["host", "member"]),
    connection: oneOf(item.connection, ["connected", "grace_period"]),
  });
}

function parsePendingJoin(value) {
  const item = object(value);
  return Object.freeze({
    joinRequestId: string(item.join_request_id),
    displayName: string(item.display_name),
  });
}

function parseMessage(value) {
  const item = object(value);
  return Object.freeze({
    messageId: string(item.message_id),
    senderId: string(item.sender_id),
    senderName: string(item.sender_name),
    content: string(item.content),
    serverTimestamp: count(item.server_timestamp),
    sequence: count(item.sequence),
  });
}

function parseSnapshot(value) {
  const snapshot = object(value);
  const presence = object(snapshot.presence);
  return {
    realm: string(snapshot.realm),
    fileTransfer: object(snapshot.capabilities).file_transfer === true,
    participants: array(presence.participants).map(parseParticipant),
    pendingJoins: array(presence.pending_joins ?? []).map(parsePendingJoin),
  };
}

function parseInvitation(value) {
  const item = object(value);
  return Object.freeze({
    invitationId: string(item.invitation_id),
    game: string(item.game),
    inviterId: string(item.inviter_id),
    inviteeId: string(item.invitee_id),
    expiresAt: count(item.expires_at),
  });
}

function parseGame(value) {
  const game = object(value);
  oneOf(game.game, ["tic_tac_toe"]);
  const board = array(game.board).map((cell) => (cell === null ? null : oneOf(cell, ["X", "O"])));
  if (board.length !== 9) {
    throw new PayloadError("a board has nine cells");
  }
  const status = oneOf(game.status, ["active", "won", "drawn", "abandoned", "timed_out"]);
  return Object.freeze({
    game: "tic_tac_toe",
    gameId: string(game.game_id),
    players: array(game.players).map((player) => ({
      participantId: string(object(player).participant_id),
      mark: oneOf(player.mark, ["X", "O"]),
    })),
    board,
    turn: string(game.turn),
    status,
    winnerId: status === "won" ? string(game.winner_id) : null,
    line: status === "won" ? array(game.line).map(count) : null,
    abandonedBy: status === "abandoned" ? string(game.participant_id) : null,
  });
}

function compareMessages(left, right) {
  return left.serverTimestamp - right.serverTimestamp || left.sequence - right.sequence;
}

function boundedChat(messages, limit) {
  const unique = new Map(messages.map((message) => [message.messageId, message]));
  const sorted = [...unique.values()].sort(compareMessages);
  return sorted.length > limit ? sorted.slice(sorted.length - limit) : sorted;
}

function withStatus(state, level, text) {
  const serial = (state.status?.serial ?? 0) + 1;
  return { ...state, status: Object.freeze({ level, text: text.slice(0, MAX_STATUS_CHARS), serial }) };
}

function without(record, key) {
  const copy = { ...record };
  delete copy[key];
  return copy;
}

// Returns the initial view model for a shell configuration.
export function initialState(config) {
  return Object.freeze({
    config,
    screen: "name",
    waiting: null,
    displayName: null,
    connection: "disconnected",
    session: null,
    chat: [],
    game: null,
    invitations: [],
    pending: {},
    status: null,
  });
}

// Returns whether the local participant is the session host.
export function isHost(state) {
  const self = state.session?.participants.find(
    (participant) => participant.participantId === state.session.participantId,
  );
  return self?.role === "host";
}

// Returns the current display name of a participant, if present.
export function participantName(state, participantId) {
  return state.session?.participants.find((participant) => participant.participantId === participantId)
    ?.displayName;
}

// Returns "available", "planned", or "disabled_by_server" for
// "tic-tac-toe" or "file-transfer".
export function featureStatus(state, feature) {
  if (feature === "tic-tac-toe") {
    return state.config.features.ticTacToe;
  }
  if (state.config.features.fileTransfer !== "available") {
    return "planned";
  }
  return state.session?.fileTransfer ? "available" : "disabled_by_server";
}

function endSession(state, level, text, effects) {
  effects.push({ kind: "close_connection" }, { kind: "forget_credential" });
  return withStatus(
    {
      ...state,
      screen: "home",
      waiting: null,
      session: null,
      chat: [],
      game: null,
      invitations: [],
      pending: {},
    },
    level,
    text,
  );
}

function leaveWaiting(state, level, text, effects) {
  if (state.screen !== "waiting") {
    return withStatus(state, level, text);
  }
  effects.push({ kind: "close_connection" });
  return withStatus({ ...state, screen: "home", waiting: null, pending: {} }, level, text);
}

function acceptRealm(state, snapshot, effects) {
  if (snapshot.realm === state.config.realm) {
    return null;
  }
  const text = state.config.messages.realmMismatch;
  return state.session ? withStatus(state, "error", text) : leaveWaiting(state, "error", text, effects);
}

function enterSession(state, envelope, entry, effects) {
  const snapshot = parseSnapshot(entry.snapshot);
  const rejected = acceptRealm(state, snapshot, effects);
  if (rejected) {
    return rejected;
  }
  const sessionId = string(envelope.session);
  const participantId = string(entry.participantId);
  const credential = string(entry.credential);
  const restoring =
    state.session?.id === sessionId && state.session.participantId === participantId;
  const session = Object.freeze({
    id: sessionId,
    participantId,
    pin: entry.pin ?? (restoring ? state.session.pin : null),
    fileTransfer: snapshot.fileTransfer,
    participants: snapshot.participants,
    pendingJoins: snapshot.pendingJoins,
  });
  effects.push({ kind: "credential", sessionId, credential });
  return withStatus(
    {
      ...state,
      screen: "session",
      waiting: null,
      connection: "connected",
      session,
      chat: restoring ? state.chat : [],
      game: restoring ? state.game : null,
      invitations: restoring ? state.invitations : [],
    },
    "success",
    entry.status,
  );
}

function updateSession(state, changes) {
  return { ...state, session: Object.freeze({ ...state.session, ...changes }) };
}

function rename(state, payload, effects) {
  const participantId = string(payload.participant_id);
  const displayName = string(payload.display_name);
  const participants = state.session.participants.map((participant) =>
    participant.participantId === participantId
      ? Object.freeze({ ...participant, displayName })
      : participant,
  );
  let next = updateSession(state, { participants });
  if (participantId === state.session.participantId && displayName !== state.displayName) {
    next = { ...next, displayName };
    effects.push({ kind: "preserve_name", name: displayName });
  }
  return next;
}

function nameOrFallback(state, participantId) {
  return participantName(state, participantId) ?? "A participant";
}

const ERROR_CODE_PATTERN = /^[A-Z][A-Z0-9_]*$/;

// Returns the visible text of a `system.error` payload: the safe message,
// the typed code, and the retry delay for limit errors. The message is the
// server's fixed safe text, so it never says whether a session exists.
export function errorText(state, payload) {
  const code = string(payload.code);
  if (!ERROR_CODE_PATTERN.test(code)) {
    return state.config.messages.unrecognized;
  }
  const retry = payload.retry_after_ms;
  const wait =
    Number.isSafeInteger(retry) && retry >= 0
      ? ` Try again in ${Math.max(1, Math.ceil(retry / 1000))} s.`
      : "";
  return `${string(payload.message)}${wait} (${code})`;
}

// Returns the local participant's mark in `game`, or null when the local
// participant is not one of its players.
export function ownMark(state, game) {
  const self = state.session?.participantId;
  return game?.players.find((player) => player.participantId === self)?.mark ?? null;
}

// Returns whether the latest game involving the local participant is
// still active.
export function isPlaying(state) {
  return state.game?.status === "active";
}

// Returns the oldest invitation addressed to the local participant.
export function incomingInvitation(state) {
  const self = state.session?.participantId;
  return state.invitations.find((item) => item.inviteeId === self) ?? null;
}

// Returns the oldest invitation the local participant sent.
export function outgoingInvitation(state) {
  const self = state.session?.participantId;
  return state.invitations.find((item) => item.inviterId === self) ?? null;
}

// Returns whether the shell offers an Invite control for `participantId`.
// This only hides controls that cannot help; the server decides whether
// the participant can be invited.
export function canInvite(state, participantId) {
  return (
    featureStatus(state, "tic-tac-toe") === "available" &&
    state.session !== null &&
    participantId !== state.session.participantId &&
    !isPlaying(state) &&
    outgoingInvitation(state) === null
  );
}

// Stores a canonical game involving the local participant and drops the
// invitations between its two players. Returns null for a game the local
// participant does not play.
function storeGame(state, game) {
  if (ownMark(state, game) === null) {
    return null;
  }
  const players = new Set(game.players.map((player) => player.participantId));
  const invitations = state.invitations.filter(
    (item) => !(players.has(item.inviterId) && players.has(item.inviteeId)),
  );
  return { ...state, game, invitations };
}

function gameOutcome(state, game) {
  switch (game.status) {
    case "won":
      return game.winnerId === state.session.participantId
        ? "Tic-tac-toe: you won."
        : `Tic-tac-toe: ${nameOrFallback(state, game.winnerId)} won.`;
    case "drawn":
      return "Tic-tac-toe: draw.";
    case "abandoned":
      return game.abandonedBy === state.session.participantId
        ? "Tic-tac-toe: you left the game."
        : `Tic-tac-toe: ${nameOrFallback(state, game.abandonedBy)} left the game.`;
    case "timed_out":
      return "Tic-tac-toe: the game timed out.";
    default:
      return "Tic-tac-toe updated.";
  }
}

function ignore(state) {
  return state;
}

// Handlers for every server-to-client event in the version 1 catalog.
// Events for a session other than the current one are ignored before a
// handler runs, except where `sessionless` marks the handler.
const SERVER_EVENTS = {
  "session.created": (state, payload, envelope, effects) =>
    enterSession(
      state,
      envelope,
      {
        participantId: payload.participant_id,
        pin: string(payload.pin),
        credential: payload.reconnect_credential,
        snapshot: payload.session,
        status: `${state.config.realmLabel} created. Share the PIN only with people you invite.`,
      },
      effects,
    ),
  "session.joined": (state, payload, envelope, effects) =>
    enterSession(
      state,
      envelope,
      {
        participantId: payload.participant_id,
        pin: null,
        credential: payload.reconnect_credential,
        snapshot: payload.session,
        status:
          payload.restored === true
            ? "Reconnected to the session."
            : `You joined the ${state.config.realmLabel.toLowerCase()}.`,
      },
      effects,
    ),
  "session.join_pending": (state, payload) => {
    string(payload.join_request_id);
    return state.screen === "waiting" ? { ...state, waiting: "approval" } : state;
  },
  "session.join_request": (state, payload) => {
    const request = parsePendingJoin(payload);
    if (!isHost(state)) {
      return state;
    }
    const pendingJoins = [
      ...state.session.pendingJoins.filter((item) => item.joinRequestId !== request.joinRequestId),
      request,
    ];
    return withStatus(
      updateSession(state, { pendingJoins }),
      "info",
      `${request.displayName} asked to join. Approve or reject the request in Participants.`,
    );
  },
  "session.snapshot": (state, payload, _envelope, effects) => {
    const snapshot = parseSnapshot(payload);
    return (
      acceptRealm(state, snapshot, effects) ??
      updateSession(state, {
        fileTransfer: snapshot.fileTransfer,
        participants: snapshot.participants,
        pendingJoins: snapshot.pendingJoins,
      })
    );
  },
  "session.closed": (state, _payload, _envelope, effects) =>
    endSession(
      state,
      "info",
      isHost(state) ? "You ended the session." : "The host ended the session.",
      effects,
    ),
  "presence.update": (state, payload) => {
    const participants = array(payload.participants).map(parseParticipant);
    const pendingJoins = array(payload.pending_joins ?? []).map(parsePendingJoin);
    const next = updateSession(state, { participants });
    return updateSession(next, { pendingJoins: isHost(next) ? pendingJoins : [] });
  },
  "participant.joined": (state, payload) => {
    const joined = parseParticipant(payload);
    const others = state.session.participants.filter(
      (participant) => participant.participantId !== joined.participantId,
    );
    return updateSession(state, { participants: [...others, joined] });
  },
  "participant.left": (state, payload, _envelope, effects) => {
    const participantId = string(payload.participant_id);
    if (participantId === state.session.participantId) {
      return endSession(state, "info", "You left the session.", effects);
    }
    return updateSession(state, {
      participants: state.session.participants.filter(
        (participant) => participant.participantId !== participantId,
      ),
    });
  },
  "identity.current": (state, payload, _envelope, effects) => rename(state, payload, effects),
  "identity.updated": (state, payload, _envelope, effects) => rename(state, payload, effects),
  "chat.sent": (state, payload) => ({
    ...state,
    chat: boundedChat([...state.chat, parseMessage(payload)], state.config.chatLimit),
  }),
  "chat.history": (state, payload) => ({
    ...state,
    chat: boundedChat(array(payload.messages).map(parseMessage), state.config.chatLimit),
  }),
  "chat.deleted": (state, payload) => {
    const removed = new Set(array(payload.message_ids).map(string));
    return { ...state, chat: state.chat.filter((message) => !removed.has(message.messageId)) };
  },
  "game.invited": (state, payload) => {
    const invitation = parseInvitation(payload);
    const self = state.session.participantId;
    const known = state.invitations.some((item) => item.invitationId === invitation.invitationId);
    if (known || (invitation.inviteeId !== self && invitation.inviterId !== self)) {
      return state;
    }
    const next = { ...state, invitations: [...state.invitations, invitation] };
    if (invitation.inviteeId === self) {
      const suffix =
        featureStatus(state, "tic-tac-toe") === "available"
          ? ". Accept or decline it in Tic-tac-toe"
          : ", which is not available in this version";
      return withStatus(
        next,
        "info",
        `${nameOrFallback(state, invitation.inviterId)} invited you to Tic-tac-toe${suffix}.`,
      );
    }
    return withStatus(next, "info", `Invitation sent to ${nameOrFallback(state, invitation.inviteeId)}.`);
  },
  "game.declined": (state, payload) => {
    const invitationId = string(payload.invitation_id);
    const invitation = state.invitations.find((item) => item.invitationId === invitationId);
    const next = {
      ...state,
      invitations: state.invitations.filter((item) => item.invitationId !== invitationId),
    };
    return invitation?.inviterId === state.session.participantId
      ? withStatus(
          next,
          "info",
          `${nameOrFallback(state, invitation.inviteeId)} declined your Tic-tac-toe invitation.`,
        )
      : next;
  },
  "game.invite_expired": (state, payload) => {
    const invitationId = string(payload.invitation_id);
    if (!state.invitations.some((item) => item.invitationId === invitationId)) {
      return state;
    }
    return withStatus(
      { ...state, invitations: state.invitations.filter((item) => item.invitationId !== invitationId) },
      "info",
      "A Tic-tac-toe invitation expired.",
    );
  },
  "game.state": (state, payload) => storeGame(state, parseGame(payload)) ?? state,
  "game.finished": (state, payload) => {
    const game = parseGame(payload);
    const next = storeGame(state, game);
    return next ? withStatus(next, "info", gameOutcome(state, game)) : state;
  },
  // File transfer is reduced by an application that enables it.
  "file.requested": ignore,
  "file.request_received": ignore,
  "file.authorized": ignore,
  "file.progress": ignore,
  "file.ready": ignore,
  "file.complete": ignore,
  "file.failed": ignore,
  "file.expired": ignore,
  "system.error": (state, payload, _envelope, effects) => {
    const code = string(payload.code);
    const text = errorText(state, payload);
    if (!state.session) {
      return leaveWaiting(state, "error", text, effects);
    }
    return SESSION_ENDING_ERRORS.has(code)
      ? endSession(state, "error", text, effects)
      : withStatus(state, "error", text);
  },
  "server.shutdown": (state, _payload, _envelope, effects) => {
    const text = "The server is shutting down.";
    const next = state.session
      ? endSession(state, "warning", text, effects)
      : leaveWaiting(state, "warning", text, effects);
    return { ...next, connection: "disconnected" };
  },
  "session.expired": (state, _payload, _envelope, effects) =>
    endSession(state, "info", "The session expired.", effects),
};

const SESSIONLESS_EVENTS = new Set([
  "session.created",
  "session.joined",
  "session.join_pending",
  "system.error",
  "server.shutdown",
]);

function applyEnvelope(state, value, effects) {
  const envelope = object(value);
  if (envelope.v !== 1) {
    throw new PayloadError("unsupported protocol version");
  }
  const type = string(envelope.type);
  const payload = object(envelope.payload);
  const handler = Object.hasOwn(SERVER_EVENTS, type) ? SERVER_EVENTS[type] : null;
  let next = state;
  const requestId = typeof envelope.request_id === "string" ? envelope.request_id : null;
  if (requestId !== null && Object.hasOwn(state.pending, requestId)) {
    const command = state.pending[requestId];
    next = { ...state, pending: without(state.pending, requestId) };
    effects.push(
      type === "system.error"
        ? { kind: "rejected", requestId, command, code: string(payload.code) }
        : { kind: "answered", requestId, command },
    );
  }
  if (handler === null) {
    // An unknown event under version 1 is ignored and the connection stays open.
    return next;
  }
  if (!SESSIONLESS_EVENTS.has(type) && (!next.session || envelope.session !== next.session.id)) {
    return next;
  }
  return handler(next, payload, envelope, effects);
}

function applyConnection(state, connection) {
  const next = { ...state, connection };
  if (connection === "disconnected" && state.screen === "waiting") {
    return withStatus(
      { ...next, screen: "home", waiting: null, pending: {} },
      "error",
      state.config.messages.sessionUnavailable,
    );
  }
  if (connection === "disconnected" && state.session) {
    return withStatus(next, "warning", "The connection to the server was lost.");
  }
  if (connection === "reconnecting") {
    return withStatus(next, "warning", "Reconnecting to the server\u2026");
  }
  return next;
}

function applyCommand(state, envelope) {
  const next = { ...state, pending: { ...state.pending, [envelope.request_id]: envelope.type } };
  if (envelope.type === "session.create" || envelope.type === "session.join") {
    return {
      ...next,
      screen: "waiting",
      waiting: envelope.type === "session.create" ? "creating" : "joining",
      status: null,
    };
  }
  return next;
}

function reduceInput(state, input, effects) {
  switch (input.kind) {
    case "server":
      return applyEnvelope(state, input.envelope, effects);
    case "malformed":
      return withStatus(state, "error", state.config.messages.malformed);
    case "connection":
      return applyConnection(state, input.state);
    case "command":
      return applyCommand(state, input.envelope);
    case "name_confirmed":
      return state.session || state.screen === "waiting"
        ? state
        : { ...state, displayName: input.name, screen: "home", status: null };
    case "edit_name":
      return state.session || state.screen === "waiting" ? state : { ...state, screen: "name" };
    case "cancel_waiting":
      if (state.screen !== "waiting") {
        return state;
      }
      effects.push({ kind: "close_connection" });
      return { ...state, screen: "home", waiting: null, pending: {}, connection: "disconnected" };
    case "left_locally":
      return state.session ? endSession(state, "info", "You left the session.", effects) : state;
    case "notice":
      return withStatus(state, input.level, input.text);
    default:
      return state;
  }
}

// Applies one input. A server frame whose payload does not match the
// protocol leaves the state unchanged apart from a malformed-message status.
export function reduce(state, input) {
  const effects = [];
  try {
    return { state: Object.freeze(reduceInput(state, input, effects)), effects };
  } catch (error) {
    if (error instanceof PayloadError) {
      return { state: Object.freeze(withStatus(state, "error", state.config.messages.malformed)), effects: [] };
    }
    throw error;
  }
}
