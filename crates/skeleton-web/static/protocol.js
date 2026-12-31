// Version 1 command envelopes.
//
// Event names and payload fields follow the skeleton-core protocol catalog.
// Every command carries a fresh request_id so the server can correlate its
// response. The client never sends a participant ID, role, or turn claim;
// the server derives those from the connection.

export const PROTOCOL_VERSION = 1;

// Returns a request identifier: "req_" and 32 lowercase hex digits from the
// browser's cryptographic random source.
export function newRequestId() {
  const bytes = new Uint8Array(16);
  crypto.getRandomValues(bytes);
  let hex = "";
  for (const byte of bytes) {
    hex += byte.toString(16).padStart(2, "0");
  }
  return `req_${hex}`;
}

function command(type, session, payload) {
  return {
    v: PROTOCOL_VERSION,
    type,
    session: session ?? null,
    request_id: newRequestId(),
    payload,
  };
}

export const commands = Object.freeze({
  createSession: (realm, displayName) =>
    command("session.create", null, { realm, display_name: displayName }),
  joinSession: (realm, pin, displayName) =>
    command("session.join", null, { realm, pin, display_name: displayName }),
  reconnect: (session, realm, credential) =>
    command("session.reconnect", session, { realm, reconnect_credential: credential }),
  approveJoin: (session, joinRequestId) =>
    command("session.join_approve", session, { join_request_id: joinRequestId }),
  rejectJoin: (session, joinRequestId) =>
    command("session.join_reject", session, { join_request_id: joinRequestId }),
  leaveSession: (session) => command("session.leave", session, {}),
  closeSession: (session) => command("session.close", session, {}),
  sendChat: (session, content) => command("chat.send", session, { content }),
  setDisplayName: (session, displayName) =>
    command("identity.set", session, { display_name: displayName }),
  inviteTicTacToe: (session, inviteeId) =>
    command("game.invite", session, { game: "tic_tac_toe", invitee_id: inviteeId }),
  acceptInvitation: (session, invitationId) =>
    command("game.accept", session, { invitation_id: invitationId }),
  declineInvitation: (session, invitationId) =>
    command("game.decline", session, { invitation_id: invitationId }),
  moveTicTacToe: (session, gameId, cell) =>
    command("game.move", session, { game: "tic_tac_toe", game_id: gameId, cell }),
  // `file` is a browser File. Only its metadata goes in the command.
  requestFile: (session, receiverId, file) =>
    command("file.request", session, {
      receiver_id: receiverId,
      file_name: file.name,
      content_type: file.type,
      size_bytes: file.size,
    }),
  acceptFile: (session, transferId) =>
    command("file.accept", session, { transfer_id: transferId }),
  rejectFile: (session, transferId) =>
    command("file.reject", session, { transfer_id: transferId }),
  cancelFile: (session, transferId) =>
    command("file.cancel", session, { transfer_id: transferId }),
});
