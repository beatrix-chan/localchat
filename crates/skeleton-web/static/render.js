// DOM rendering for the browser shell.
//
// Rendering reads the view model and the shell's local UI state and only
// sets text, `hidden`, ARIA attributes, and presentation classes. All user
// and server text is written with textContent, never parsed as HTML.
// Lists are updated in place by key, so focus on a list control and the
// chat scroll position survive updates.

import { featureStatus, isHost, participantName } from "./reducer.js";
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
    "game-panel", "game-status", "game-board", "action-game", "action-files",
    "action-end",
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

function createParticipant() {
  const item = element("li", "lc-participant");
  item.append(
    element("span", "lc-participant-name font-semibold"),
    element("span", "lc-participant-role badge badge-sm badge-primary"),
    element("span", "lc-participant-self badge badge-sm badge-ghost", "you"),
    element("span", "lc-participant-connection text-sm"),
  );
  return item;
}

function updateParticipant(state) {
  return (item, participant) => {
    const [name, role, self, connection] = item.children;
    setText(name, participant.displayName);
    setText(role, "host");
    role.hidden = participant.role !== "host";
    self.hidden = participant.participantId !== state.session.participantId;
    item.dataset.connection = participant.connection;
    setText(
      connection,
      participant.connection === "connected" ? "Connected" : "Disconnected, may reconnect",
    );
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

function gameStatusText(state, game) {
  if (!game) {
    return "No game in progress.";
  }
  const players = game.players
    .map((player) => `${participantName(state, player.participantId) ?? "A participant"} (${player.mark})`)
    .join(" vs ");
  if (game.status === "active") {
    const turn = game.turn === state.session.participantId
      ? "your turn"
      : `${participantName(state, game.turn) ?? "A participant"}'s turn`;
    return `${players}. Active, ${turn}.`;
  }
  return `${players}. ${game.status === "won" ? "Won" : game.status === "drawn" ? "Draw" : "Ended"}.`;
}

function renderGame(view, state, ui) {
  const open = ui.gameOpen && featureStatus(state, "tic-tac-toe") === "available";
  view.gamePanel.hidden = !open;
  if (!open) {
    return;
  }
  const game = state.game;
  setText(view.gameStatus, gameStatusText(state, game));
  if (view.gameBoard.children.length !== 9) {
    view.gameBoard.replaceChildren();
    for (let cell = 0; cell < 9; cell += 1) {
      const button = element("button", "lc-cell btn btn-square btn-lg");
      button.type = "button";
      button.dataset.action = "game-move";
      button.dataset.cell = String(cell);
      view.gameBoard.append(button);
    }
  }
  [...view.gameBoard.children].forEach((button, cell) => {
    const mark = game?.board[cell] ?? null;
    setText(button, mark ?? "");
    const row = Math.floor(cell / 3) + 1;
    const column = (cell % 3) + 1;
    button.setAttribute("aria-label", `Row ${row}, column ${column}: ${mark ?? "empty"}`);
    button.disabled = !game || game.status !== "active";
  });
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
