// Mounts the browser shell and performs the reducer's effects.
//
// mountShell(root, hooks) reads the configuration rendered into the
// #localchat element, derives endpoints from window.location.origin, wires
// the controls, and owns the WebSocket. The application supplies product
// behavior through hooks; every hook is optional:
//
//   generateName(): string | null      suggest a display name
//   validateName(name): string | null  an error message, or null if valid
//   loadName(): string | null          a preserved display name
//   saveName(name)                     preserve a confirmed display name
//
// Reconnect credentials, upload tokens, chosen files, and downloaded bytes
// stay in memory for the life of the page.

import { openConnection } from "./connection.js";
import { deriveEndpoints } from "./endpoints.js";
import { commands } from "./protocol.js";
import {
  featureStatus,
  incomingInvitation,
  initialState,
  isHost,
  isTransferEnded,
  reduce,
} from "./reducer.js";
import { bindView, render } from "./render.js";
import { postWithBearer } from "./transfers.js";

const RECONNECT_DELAYS_MS = [1000, 2000, 4000, 8000, 16000];

// Reads the shell configuration from the root element's data attributes.
export function readConfig(root) {
  const data = root.dataset;
  const positive = (value, fallback) => {
    const number = Number.parseInt(value ?? "", 10);
    return Number.isSafeInteger(number) && number > 0 ? number : fallback;
  };
  return Object.freeze({
    realm: data.realm,
    realmLabel: data.realmLabel,
    paths: Object.freeze({ events: data.eventsPath, sessionEvents: data.sessionEventsPath }),
    wideMinWidthPx: positive(data.wideMinWidthPx, 768),
    nameMaxBytes: positive(data.nameMaxBytes, 32),
    chatLimit: positive(data.chatLimit, 500),
    features: Object.freeze({
      ticTacToe: data.featureTicTacToe === "available" ? "available" : "planned",
      fileTransfer: data.featureFileTransfer === "available" ? "available" : "planned",
    }),
    messages: Object.freeze({
      malformed: data.messageMalformed,
      realmMismatch: data.messageRealmMismatch,
      sessionUnavailable: data.messageSessionUnavailable,
      featureUnavailable: data.messageFeatureUnavailable,
      unrecognized: data.messageUnrecognized,
    }),
  });
}

const FOCUS_TARGETS = {
  name: "#use-name",
  home: "#create-session",
  waiting: "#cancel-waiting",
  session: "#composer-input",
};

// Mounts the shell on `root` and returns a small handle for tests and
// applications.
export function mountShell(root, hooks = {}) {
  const config = readConfig(root);
  const endpoints = deriveEndpoints(window.location.origin, config.paths);
  const view = bindView(root);
  const wideQuery = window.matchMedia(`(min-width: ${config.wideMinWidthPx}px)`);
  const ui = {
    suggestedName: hooks.loadName?.() ?? hooks.generateName?.() ?? "",
    canGenerate: typeof hooks.generateName === "function",
    editingName: false,
    participantsExpanded: false,
    gameOpen: false,
    filesOpen: false,
    wide: wideQuery.matches,
  };
  let state = initialState(config);
  let connection = null;
  let credential = null;
  let reconnectAttempt = 0;
  let reconnectTimer = null;
  // Set after Leave session or End session, so a server-side close is not
  // treated as a lost connection.
  let leaving = false;
  const drafts = new Map();
  // Chosen files by request ID until the server names the transfer, then by
  // transfer ID until the receiver accepts.
  const requestedFiles = new Map();
  const outgoingFiles = new Map();
  // Running uploads and downloads by transfer ID.
  const requests = new Map();
  let receiverId = null;

  const $ = (selector) => root.querySelector(selector);

  function focus(selector) {
    const target = $(selector);
    target?.focus();
  }

  // Where focus goes when the control that had it disappears, such as an
  // answered join request or invitation.
  let focusFallback = null;

  function update() {
    render(view, state, ui);
    const active = document.activeElement;
    const lost = !active || active === document.body || active.closest("[hidden]") !== null;
    if (focusFallback && lost && state.screen === "session") {
      let target = focusFallback;
      if (target === "#game-heading" && !ui.gameOpen) {
        target = "#action-game";
      } else if (target === "#files-heading" && !ui.filesOpen) {
        target = "#action-files";
      }
      focus(target);
      focusFallback = null;
    }
  }

  // Opens the board for a new invitation to the local participant or a new
  // game they play. Focus stays where it is; the status region announces
  // the change.
  function openGameFor(previous) {
    if (featureStatus(state, "tic-tac-toe") !== "available" || !state.session) {
      return;
    }
    const invited = incomingInvitation(state);
    const newInvitation = invited && invited.invitationId !== incomingInvitation(previous)?.invitationId;
    const newGame = state.game && state.game.gameId !== previous.game?.gameId;
    if (newInvitation || newGame) {
      ui.gameOpen = true;
    }
  }

  const findTransfer = (transferId) =>
    state.transfers.find((item) => item.transferId === transferId);

  // Opens Files for a new incoming request, and stops work, forgets files,
  // and revokes blob URLs for transfers that ended or were removed.
  function syncTransfers(previous) {
    if (previous.transfers === state.transfers) {
      return;
    }
    const known = new Set(previous.transfers.map((item) => item.key));
    if (state.transfers.some((item) => item.direction === "in" && !known.has(item.key))) {
      ui.filesOpen = true;
    }
    const urls = new Set(state.transfers.map((item) => item.saveUrl));
    for (const { saveUrl } of previous.transfers) {
      if (saveUrl !== null && !urls.has(saveUrl)) {
        URL.revokeObjectURL(saveUrl);
      }
    }
    for (const [transferId, request] of requests) {
      const transfer = findTransfer(transferId);
      if (!transfer || transfer.status === "failed" || transfer.status === "expired") {
        requests.delete(transferId);
        request.abort();
      }
    }
    for (const transferId of outgoingFiles.keys()) {
      const transfer = findTransfer(transferId);
      if (!transfer || isTransferEnded(transfer)) {
        outgoingFiles.delete(transferId);
      }
    }
    for (const requestId of requestedFiles.keys()) {
      if (!state.transfers.some((item) => item.requestId === requestId)) {
        requestedFiles.delete(requestId);
      }
    }
  }

  function post(transferId, path, bearer, { body, size, onDone }) {
    const request = postWithBearer(endpoints.httpUrl(path), bearer, {
      body,
      size,
      onProgress: (percent) => dispatch({ kind: "file_progress", transferId, percent }),
      onDone: (status, blob) => {
        requests.delete(transferId);
        onDone(status, blob);
      },
    });
    requests.set(transferId, request);
  }

  function startUpload({ transferId, path, token }) {
    const file = outgoingFiles.get(transferId);
    if (!file) {
      return;
    }
    outgoingFiles.delete(transferId);
    post(transferId, path, token, {
      body: file,
      size: file.size,
      onDone: (status) => {
        if (status === 202) {
          dispatch({ kind: "file_uploaded", transferId });
          return;
        }
        const transfer = findTransfer(transferId);
        const open = transfer && !isTransferEnded(transfer);
        dispatch({
          kind: "file_upload_failed",
          transferId,
          text: `The upload failed (${status || "network error"}).`,
        });
        // A refused or throttled upload leaves the transfer open on the server.
        if (open && (status === 403 || status === 429) && state.session) {
          send(commands.cancelFile(state.session.id, transferId));
        }
      },
    });
  }

  function startDownload({ transferId, downloadPath, size }) {
    if (!credential) {
      return;
    }
    dispatch({ kind: "file_download_started", transferId });
    post(transferId, downloadPath, credential.value, {
      body: null,
      size,
      onDone: (status, blob) => {
        if (status !== 200 || blob.size !== size) {
          dispatch({
            kind: "file_download_failed",
            transferId,
            text: `The download failed (${status || "network error"}). Try again.`,
          });
        } else if (findTransfer(transferId)) {
          // A generic type, so the browser saves the bytes and never renders them.
          const url = URL.createObjectURL(new Blob([blob], { type: "application/octet-stream" }));
          dispatch({ kind: "file_downloaded", transferId, url });
        }
      },
    });
  }

  function dispatch(input) {
    const previous = state;
    const previousScreen = state.screen;
    const result = reduce(state, input);
    state = result.state;
    for (const effect of result.effects) {
      perform(effect);
    }
    openGameFor(previous);
    syncTransfers(previous);
    if (state.screen !== "session") {
      ui.gameOpen = false;
      ui.filesOpen = false;
      ui.participantsExpanded = false;
      focusFallback = null;
    }
    if (state.screen !== "name") {
      ui.editingName = false;
    }
    update();
    if (state.screen !== previousScreen) {
      focus(FOCUS_TARGETS[state.screen]);
    }
  }

  function perform(effect) {
    switch (effect.kind) {
      case "close_connection":
        closeConnection();
        break;
      case "credential":
        credential = { sessionId: effect.sessionId, value: effect.credential };
        reconnectAttempt = 0;
        break;
      case "forget_credential":
        credential = null;
        leaving = false;
        break;
      case "preserve_name":
        hooks.saveName?.(effect.name);
        break;
      case "answered":
        clearDraft(effect.requestId);
        break;
      case "file_requested": {
        const file = requestedFiles.get(effect.requestId);
        requestedFiles.delete(effect.requestId);
        if (file) {
          outgoingFiles.set(effect.transferId, file);
        }
        break;
      }
      case "upload":
        startUpload(effect);
        break;
      case "rejected":
        drafts.delete(effect.requestId);
        requestedFiles.delete(effect.requestId);
        if (effect.command === "session.leave" || effect.command === "session.close") {
          leaving = false;
        }
        break;
      default:
        break;
    }
  }

  function clearDraft(requestId) {
    const draft = drafts.get(requestId);
    drafts.delete(requestId);
    const input = $("#composer-input");
    if (draft !== undefined && input.value === draft) {
      input.value = "";
    }
  }

  function closeConnection() {
    clearTimeout(reconnectTimer);
    reconnectTimer = null;
    const current = connection;
    connection = null;
    current?.close();
  }

  function connect(url, onOpen, connectingState) {
    closeConnection();
    dispatch({ kind: "connection", state: connectingState });
    let handle = null;
    try {
      handle = openConnection(url, {
        onOpen: () => {
          if (connection === handle) {
            dispatch({ kind: "connection", state: "connected" });
            onOpen();
          }
        },
        onEnvelope: (envelope) => {
          if (connection === handle) {
            dispatch({ kind: "server", envelope });
          }
        },
        onMalformed: () => {
          if (connection === handle) {
            dispatch({ kind: "malformed" });
          }
        },
        onClose: (intentional) => {
          if (connection !== handle || intentional) {
            return;
          }
          connection = null;
          connectionLost();
        },
      });
    } catch {
      dispatch({ kind: "connection", state: "disconnected" });
      return;
    }
    connection = handle;
  }

  function connectionLost() {
    if (leaving) {
      dispatch({ kind: "left_locally" });
      return;
    }
    if (state.session && credential && reconnectAttempt < RECONNECT_DELAYS_MS.length) {
      dispatch({ kind: "connection", state: "reconnecting" });
      const delay = RECONNECT_DELAYS_MS[reconnectAttempt];
      reconnectAttempt += 1;
      reconnectTimer = setTimeout(reconnect, delay);
      return;
    }
    dispatch({ kind: "connection", state: "disconnected" });
  }

  function reconnect() {
    reconnectTimer = null;
    if (!state.session || !credential) {
      return;
    }
    const { sessionId, value } = credential;
    connect(
      endpoints.sessionEventsUrl(sessionId),
      () => send(commands.reconnect(sessionId, config.realm, value)),
      "reconnecting",
    );
  }

  function send(envelope) {
    if (!connection?.send(envelope)) {
      dispatch({ kind: "notice", level: "error", text: "Not connected to the server." });
      return false;
    }
    dispatch({ kind: "command", envelope });
    return true;
  }

  function startSession(build) {
    leaving = false;
    connect(endpoints.eventsUrl, () => send(build()), "connecting");
  }

  function confirmName(name) {
    const problem = hooks.validateName?.(name) ?? null;
    if (problem) {
      dispatch({ kind: "notice", level: "error", text: problem });
      return false;
    }
    hooks.saveName?.(name);
    ui.suggestedName = name;
    dispatch({ kind: "name_confirmed", name });
    return true;
  }

  function unavailableNotice(feature, label) {
    const status = featureStatus(state, feature);
    if (status === "available") {
      return false;
    }
    const text =
      status === "planned"
        ? `${label} is not available in this version.`
        : config.messages.featureUnavailable;
    dispatch({ kind: "notice", level: "info", text });
    return true;
  }

  // First-run name screen.
  $("#use-name").addEventListener("click", () => {
    if (ui.suggestedName) {
      confirmName(ui.suggestedName);
    } else {
      ui.editingName = true;
      update();
      focus("#name-input");
    }
  });
  $("#generate-name").addEventListener("click", () => {
    ui.suggestedName = hooks.generateName?.() ?? ui.suggestedName;
    update();
  });
  $("#edit-name").addEventListener("click", () => {
    ui.editingName = true;
    $("#name-input").value = ui.suggestedName;
    update();
    focus("#name-input");
  });
  $("#cancel-name").addEventListener("click", () => {
    ui.editingName = false;
    update();
    focus("#edit-name");
  });
  $("#name-form").addEventListener("submit", (event) => {
    event.preventDefault();
    confirmName($("#name-input").value);
  });

  // Create or join.
  $("#change-name").addEventListener("click", () => dispatch({ kind: "edit_name" }));
  $("#create-session").addEventListener("click", () =>
    startSession(() => commands.createSession(config.realm, state.displayName)),
  );
  $("#join-form").addEventListener("submit", (event) => {
    event.preventDefault();
    const pin = $("#pin-input").value.trim();
    startSession(() => commands.joinSession(config.realm, pin, state.displayName));
  });
  $("#cancel-waiting").addEventListener("click", () => dispatch({ kind: "cancel_waiting" }));

  // Session screen.
  $("#composer").addEventListener("submit", (event) => {
    event.preventDefault();
    if (!state.session) {
      return;
    }
    const content = $("#composer-input").value;
    const envelope = commands.sendChat(state.session.id, content);
    drafts.set(envelope.request_id, content);
    if (!send(envelope)) {
      drafts.delete(envelope.request_id);
    }
  });
  $("#participants-toggle").addEventListener("click", () => {
    ui.participantsExpanded = !ui.participantsExpanded;
    update();
  });
  $("#pending-list").addEventListener("click", (event) => {
    const button = event.target.closest("button[data-action]");
    if (!button || !state.session) {
      return;
    }
    const id = button.dataset.joinRequestId;
    focusFallback = "#participants-heading";
    send(
      button.dataset.action === "approve-join"
        ? commands.approveJoin(state.session.id, id)
        : commands.rejectJoin(state.session.id, id),
    );
  });
  $("#action-game").addEventListener("click", () => {
    if (unavailableNotice("tic-tac-toe", "Tic-tac-toe")) {
      return;
    }
    ui.gameOpen = !ui.gameOpen;
    update();
    focus(ui.gameOpen ? "#game-heading" : "#action-game");
  });
  $("#close-game").addEventListener("click", () => {
    ui.gameOpen = false;
    update();
    focus("#action-game");
  });
  $("#participant-list").addEventListener("click", (event) => {
    const button = event.target.closest("button[data-action='invite-game']");
    if (!button || !state.session || unavailableNotice("tic-tac-toe", "Tic-tac-toe")) {
      return;
    }
    // The server decides whether this participant can be invited.
    focusFallback = "#participants-heading";
    send(commands.inviteTicTacToe(state.session.id, button.dataset.participantId));
  });
  $("#invitation-list").addEventListener("click", (event) => {
    const button = event.target.closest("button[data-action]");
    if (!button || !state.session) {
      return;
    }
    const id = button.dataset.invitationId;
    focusFallback = "#game-heading";
    send(
      button.dataset.action === "accept-invitation"
        ? commands.acceptInvitation(state.session.id, id)
        : commands.declineInvitation(state.session.id, id),
    );
  });
  $("#game-board").addEventListener("click", (event) => {
    const button = event.target.closest("button[data-action='game-move']");
    if (!button || button.getAttribute("aria-disabled") === "true" || !state.session || !state.game) {
      return;
    }
    send(commands.moveTicTacToe(state.session.id, state.game.gameId, Number(button.dataset.cell)));
  });
  // Arrow keys move focus between board cells; Enter or Space places a mark.
  $("#game-board").addEventListener("keydown", (event) => {
    const steps = { ArrowLeft: -1, ArrowRight: 1, ArrowUp: -3, ArrowDown: 3 };
    const button = event.target.closest("button[data-cell]");
    if (!button || !Object.hasOwn(steps, event.key)) {
      return;
    }
    const cell = Number(button.dataset.cell);
    const step = steps[event.key];
    const target = cell + step;
    const sameRow = Math.abs(step) !== 1 || Math.floor(target / 3) === Math.floor(cell / 3);
    if (target >= 0 && target < 9 && sameRow) {
      event.preventDefault();
      $(`#game-board button[data-cell='${target}']`)?.focus();
    }
  });
  $("#action-files").addEventListener("click", () => {
    if (unavailableNotice("file-transfer", "File transfer")) {
      return;
    }
    ui.filesOpen = !ui.filesOpen;
    update();
    focus(ui.filesOpen ? "#files-heading" : "#action-files");
  });
  $("#close-files").addEventListener("click", () => {
    ui.filesOpen = false;
    update();
    focus("#action-files");
  });
  $("#participant-list").addEventListener("click", (event) => {
    const button = event.target.closest("button[data-action='send-file']");
    if (!button || !state.session || unavailableNotice("file-transfer", "File transfer")) {
      return;
    }
    receiverId = button.dataset.participantId;
    $("#file-input").click();
  });
  $("#file-input").addEventListener("change", (event) => {
    const file = event.target.files[0];
    event.target.value = "";
    if (!file || !state.session || !receiverId) {
      return;
    }
    const envelope = commands.requestFile(state.session.id, receiverId, file);
    requestedFiles.set(envelope.request_id, file);
    ui.filesOpen = true;
    if (!send(envelope)) {
      requestedFiles.delete(envelope.request_id);
    }
  });
  $("#transfer-list").addEventListener("click", (event) => {
    const button = event.target.closest("button[data-action]");
    const transfer = state.transfers.find((item) => item.key === button?.dataset.key);
    if (!transfer || !state.session) {
      return;
    }
    const { id } = state.session;
    const { transferId, direction, key } = transfer;
    focusFallback = "#files-heading";
    switch (button.dataset.action) {
      case "accept-file":
        send(commands.acceptFile(id, transferId));
        break;
      case "reject-file":
        send(commands.rejectFile(id, transferId));
        break;
      case "download-file":
        startDownload(transfer);
        break;
      case "cancel-file":
        // A receiver who already accepted cancels with file.reject.
        send(
          direction === "out"
            ? commands.cancelFile(id, transferId)
            : commands.rejectFile(id, transferId),
        );
        break;
      case "dismiss-file":
        dispatch({ kind: "file_dismiss", key });
        break;
      default:
        break;
    }
  });
  $("#action-leave").addEventListener("click", () => {
    if (!state.session) {
      return;
    }
    leaving = true;
    if (!send(commands.leaveSession(state.session.id))) {
      dispatch({ kind: "left_locally" });
    }
  });
  $("#action-end").addEventListener("click", () => {
    if (state.session && isHost(state) && window.confirm("End the session for everyone?")) {
      leaving = send(commands.closeSession(state.session.id));
    }
  });
  root.addEventListener("keydown", (event) => {
    if (event.key === "Escape" && ui.gameOpen) {
      ui.gameOpen = false;
      update();
      focus("#action-game");
    } else if (event.key === "Escape" && ui.filesOpen) {
      ui.filesOpen = false;
      update();
      focus("#action-files");
    }
  });
  wideQuery.addEventListener("change", (event) => {
    ui.wide = event.matches;
    update();
  });

  update();
  return Object.freeze({
    state: () => state,
    endpoints,
    dispatch,
  });
}
