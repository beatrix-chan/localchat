// DOM rendering for the browser shell.
//
// Rendering reads the view model and the shell's local UI state and only
// sets text, `hidden`, ARIA attributes, and presentation classes. All user
// and server text is written with textContent, never parsed as HTML.
// Lists are updated in place by key, so focus on a list control and the
// chat scroll position survive updates.

import {
  canInvite,
  featureStatus,
  incomingInvitation,
  isHost,
  outgoingInvitation,
  ownMark,
  participantName,
} from "./reducer.js";
import { captureViewport, restoreViewport } from "./viewport.js";

const STATUS_CLASSES = {
  info: "alert-info",
  success: "alert-success",
  warning: "alert-warning",
  error: "alert-error",
};

const CONNECTION_TEXT = {
  connecting: "Connecting\u2026",
  connected: "Connected",
  reconnecting: "Reconnecting\u2026",
  disconnected: "Disconnected",
};

const CONNECTION_CLASSES = {
  connecting: "badge-warning",
  connected: "badge-success",
  reconnecting: "badge-warning",
  disconnected: "badge-neutral",
};

function element(tag, className, text) {
  const node = document.createElement(tag);
  if (className) {
    node.className = className;
  }
  if (text !== undefined) {
    node.textContent = text;
  }
  return node;
}

function setText(node, text) {
  if (node.textContent !== text) {
    node.textContent = text;
  }
}

// Updates `list` so its children match `items` in order, reusing children
// whose data-key matches.
function reconcile(list, items, key, create, update) {
  const existing = new Map([...list.children].map((child) => [child.dataset.key, child]));
  let cursor = list.firstElementChild;
  for (const item of items) {
    const id = key(item);
    let child = existing.get(id);
    existing.delete(id);
    if (!child) {
      child = create(item);
      child.dataset.key = id;
    }
    update(child, item);
    if (child === cursor) {
      cursor = cursor.nextElementSibling;
    } else {
      list.insertBefore(child, cursor);
    }
  }
  for (const stale of existing.values()) {
    stale.remove();
  }
}

// Collects the shell elements `render` updates.
export function bindView(root) {
  const byId = (id) => {
    const node = root.querySelector(`#${id}`);
    if (!node) {
      throw new Error(`the LocalChat shell is missing #${id}`);
    }
    return node;
  };
  const ids = [
    "name-screen", "home-screen", "waiting-screen", "session-screen",
    "status-message", "error-message", "connection-status", "connection-text",
    "connection-dot", "session-pin", "session-pin-value", "suggested-name",
    "generate-name", "name-form", "name-input", "current-name", "waiting-message",
    "participants-toggle", "participant-count", "participants-region",
    "participant-list", "pending-section", "pending-list", "chat-log", "chat-empty",
    "game-panel", "game-status", "game-invitations", "invitation-list", "game-hint",
    "game-board", "action-game", "action-files", "action-end",
  ];
  const view = { root, lastStatus: 0 };
  for (const id of ids) {
    view[id.replace(/-(\w)/g, (_, letter) => letter.toUpperCase())] = byId(id);
  }
  return view;
}

function renderStatus(view, status) {
  const serial = status?.serial ?? 0;
  if (serial === view.lastStatus) {
    return;
  }
  view.lastStatus = serial;
  view.statusMessage.replaceChildren();
  view.errorMessage.replaceChildren();
  if (!status) {
    return;
  }
  const region = status.level === "error" ? view.errorMessage : view.statusMessage;
  region.append(element("p", `alert ${STATUS_CLASSES[status.level] ?? "alert-info"}`, status.text));
}

function renderHeader(view, state) {
  const connection = state.connection;
  setText(view.connectionText, CONNECTION_TEXT[connection] ?? CONNECTION_TEXT.disconnected);
  setText(view.connectionDot, connection === "connected" ? "\u25cf" : "\u25cb");
  view.connectionStatus.dataset.state = connection;
  for (const className of Object.values(CONNECTION_CLASSES)) {
    view.connectionStatus.classList.toggle(className, CONNECTION_CLASSES[connection] === className);
  }
  const pin = state.session?.pin ?? null;
  view.sessionPin.hidden = pin === null;
  setText(view.sessionPinValue, pin ?? "");
}

function waitingText(state) {
  switch (state.waiting) {
    case "creating":
      return `Creating a ${state.config.realmLabel.toLowerCase()}\u2026`;
    case "approval":
      return "Waiting for the host to approve your join request\u2026";
    default:
      return "Sending your join request\u2026";
  }
}

function createParticipant(participant) {
  const item = element("li", "lc-participant");
  const invite = element("button", "btn btn-xs", "Invite");
  invite.type = "button";
  invite.dataset.action = "invite-game";
  invite.dataset.participantId = participant.participantId;
  item.append(
    element("span", "lc-participant-name font-semibold"),
    element("span", "lc-participant-role badge badge-sm badge-primary"),
    element("span", "lc-participant-self badge badge-sm badge-ghost", "you"),
    element("span", "lc-participant-connection text-sm"),
    invite,
  );
  return item;
}

function updateParticipant(state) {
  return (item, participant) => {
    const [name, role, self, connection, invite] = item.children;
    setText(name, participant.displayName);
    setText(role, "host");
    role.hidden = participant.role !== "host";
    self.hidden = participant.participantId !== state.session.participantId;
    item.dataset.connection = participant.connection;
    setText(
      connection,
      participant.connection === "connected" ? "Connected" : "Disconnected, may reconnect",
    );
    invite.hidden = !canInvite(state, participant.participantId);
    invite.setAttribute("aria-label", `Invite ${participant.displayName} to Tic-tac-toe`);
  };
}

function createPendingJoin(item) {
  const row = element("li", "lc-pending");
  const approve = element("button", "btn btn-sm btn-primary", "Approve");
  const reject = element("button", "btn btn-sm", "Reject");
  for (const [button, action] of [[approve, "approve-join"], [reject, "reject-join"]]) {
    button.type = "button";
    button.dataset.action = action;
    button.dataset.joinRequestId = item.joinRequestId;
  }
  row.append(element("span", "lc-pending-name"), approve, reject);
  return row;
}

function updatePendingJoin(row, item) {
  const [name, approve, reject] = row.children;
  setText(name, `${item.displayName} (waiting for approval)`);
  approve.setAttribute("aria-label", `Approve ${item.displayName}`);
  reject.setAttribute("aria-label", `Reject ${item.displayName}`);
}

function formatTime(milliseconds) {
  return new Date(milliseconds).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
}

function createMessage() {
  const item = element("li", "lc-message");
  item.append(
    element("time", "lc-message-time text-sm"),
    document.createTextNode(" "),
    element("span", "lc-message-sender font-semibold"),
    document.createTextNode(": "),
    element("span", "lc-message-content"),
  );
  return item;
}

function updateMessage(item, message) {
  const [time, , sender, , content] = item.childNodes;
  item.dataset.messageId = message.messageId;
  time.dateTime = new Date(message.serverTimestamp).toISOString();
  setText(time, formatTime(message.serverTimestamp));
  setText(sender, message.senderName);
  setText(content, message.content);
}

function renderSession(view, state, ui) {
  const session = state.session;
  const participants = session?.participants ?? [];
  view.participantsToggle.hidden = ui.wide;
  view.participantsToggle.setAttribute("aria-expanded", String(ui.wide || ui.participantsExpanded));
  setText(view.participantCount, `(${participants.length})`);
  view.participantsRegion.hidden = !ui.wide && !ui.participantsExpanded;
  reconcile(
    view.participantList,
    participants,
    (participant) => participant.participantId,
    createParticipant,
    updateParticipant(state),
  );
  const pending = session?.pendingJoins ?? [];
  view.pendingSection.hidden = pending.length === 0;
  reconcile(view.pendingList, pending, (item) => item.joinRequestId, createPendingJoin, updatePendingJoin);

  const anchor = captureViewport(view.chatLog);
  reconcile(view.chatLog, state.chat, (message) => message.messageId, createMessage, updateMessage);
  restoreViewport(view.chatLog, anchor);
  view.chatEmpty.hidden = state.chat.length > 0;

  for (const [button, feature] of [[view.actionGame, "tic-tac-toe"], [view.actionFiles, "file-transfer"]]) {
    if (featureStatus(state, feature) === "available") {
      button.removeAttribute("aria-disabled");
    } else {
      button.setAttribute("aria-disabled", "true");
    }
  }
  view.actionEnd.hidden = !isHost(state);
  renderGame(view, state, ui);
}

function playerName(state, participantId) {
  return participantId === state.session?.participantId
    ? "you"
    : participantName(state, participantId) ?? "A participant";
}

const RESULT_TEXT = {
  drawn: "Draw.",
  timed_out: "The game timed out.",
};

// Describes the canonical game: players and marks, then whose turn it is
// or how the game ended.
export function gameStatusText(state, game) {
  if (!game) {
    return "No game in progress.";
  }
  const players = game.players
    .map((player) => `${playerName(state, player.participantId)} (${player.mark})`)
    .join(" vs ");
  switch (game.status) {
    case "active":
      return game.turn === state.session.participantId
        ? `${players}. Your turn, you play ${ownMark(state, game)}.`
        : `${players}. ${participantName(state, game.turn) ?? "A participant"}'s turn.`;
    case "won":
      return game.winnerId === state.session.participantId
        ? `${players}. You won.`
        : `${players}. ${participantName(state, game.winnerId) ?? "A participant"} won.`;
    case "abandoned":
      return `${players}. Ended: ${playerName(state, game.abandonedBy)} left the game.`;
    default:
      return `${players}. ${RESULT_TEXT[game.status] ?? "Ended."}`;
  }
}

function createInvitation(invitation) {
  const row = element("li", "lc-invitation");
  row.append(element("span", "lc-invitation-text"));
  for (const [label, action, className] of [
    ["Accept", "accept-invitation", "btn btn-sm btn-primary"],
    ["Decline", "decline-invitation", "btn btn-sm"],
  ]) {
    const button = element("button", className, label);
    button.type = "button";
    button.dataset.action = action;
    button.dataset.invitationId = invitation.invitationId;
    row.append(button);
  }
  return row;
}

function updateInvitation(state) {
  return (row, invitation) => {
    const [text, accept, decline] = row.children;
    const incoming = invitation.inviteeId === state.session.participantId;
    const inviter = participantName(state, invitation.inviterId) ?? "A participant";
    const invitee = participantName(state, invitation.inviteeId) ?? "a participant";
    setText(text, incoming ? `${inviter} invited you.` : `Waiting for ${invitee} to answer.`);
    accept.hidden = !incoming;
    decline.hidden = !incoming;
    accept.setAttribute("aria-label", `Accept the Tic-tac-toe invitation from ${inviter}`);
    decline.setAttribute("aria-label", `Decline the Tic-tac-toe invitation from ${inviter}`);
  };
}

function gameHint(state) {
  if (state.game?.status === "active") {
    return "Choose an empty cell to place your mark. The server checks every move.";
  }
  if (incomingInvitation(state) || outgoingInvitation(state)) {
    return "";
  }
  return "To play, choose Invite next to a participant in Participants.";
}

const CELL_COUNT = 9;

function renderBoard(view, state) {
  const game = state.game;
  view.gameBoard.hidden = !game;
  if (view.gameBoard.children.length !== CELL_COUNT) {
    view.gameBoard.replaceChildren();
    for (let cell = 0; cell < CELL_COUNT; cell += 1) {
      const button = element("button", "lc-cell btn btn-square btn-lg");
      button.type = "button";
      button.dataset.action = "game-move";
      button.dataset.cell = String(cell);
      view.gameBoard.append(button);
    }
  }
  const winning = new Set(game?.line ?? []);
  // Cells stay focusable so the board can be reviewed. They are marked
  // aria-disabled only when no move can be sent at all: the game ended or
  // the local participant does not play it. Turn and occupancy are left to
  // the server, which answers an illegal move with a typed error.
  const playable = game?.status === "active" && ownMark(state, game) !== null;
  [...view.gameBoard.children].forEach((button, cell) => {
    const mark = game?.board[cell] ?? null;
    setText(button, mark ?? "");
    const row = Math.floor(cell / 3) + 1;
    const column = (cell % 3) + 1;
    const suffix = winning.has(cell) ? ", winning line" : "";
    button.setAttribute("aria-label", `Row ${row}, column ${column}: ${mark ?? "empty"}${suffix}`);
    button.classList.toggle("lc-cell-win", winning.has(cell));
    if (playable) {
      button.removeAttribute("aria-disabled");
    } else {
      button.setAttribute("aria-disabled", "true");
    }
  });
}

function renderGame(view, state, ui) {
  const open = ui.gameOpen && featureStatus(state, "tic-tac-toe") === "available";
  view.gamePanel.hidden = !open;
  // Lets the narrow layout keep Chat history in its own region beside the
  // open board.
  view.sessionScreen.toggleAttribute("data-game-open", open);
  if (!open) {
    return;
  }
  setText(view.gameStatus, gameStatusText(state, state.game));
  view.gameInvitations.hidden = state.invitations.length === 0;
  reconcile(
    view.invitationList,
    state.invitations,
    (item) => item.invitationId,
    createInvitation,
    updateInvitation(state),
  );
  const hint = gameHint(state);
  setText(view.gameHint, hint);
  view.gameHint.hidden = hint === "";
  renderBoard(view, state);
}

// Renders the view model and local UI state.
export function render(view, state, ui) {
  view.nameScreen.hidden = state.screen !== "name";
  view.homeScreen.hidden = state.screen !== "home";
  view.waitingScreen.hidden = state.screen !== "waiting";
  view.sessionScreen.hidden = state.screen !== "session";
  renderStatus(view, state.status);
  renderHeader(view, state);
  setText(view.suggestedName, ui.suggestedName);
  view.nameForm.hidden = !ui.editingName;
  view.generateName.hidden = !ui.canGenerate;
  setText(view.currentName, state.displayName ?? "");
  setText(view.waitingMessage, state.screen === "waiting" ? waitingText(state) : "");
  renderSession(view, state, ui);
}
