# Requirements Document

## Introduction

This document defines the complete LocalChat project foundation and its two products: LocalChat TUI for temporary local-network communication and LocalChat Web for temporary browser communication on one hosted service instance. The products share protocol and domain behavior but operate in separate session realms. The scope includes identity, sessions, presence, chat, tic-tac-toe, optional consent-based file transfer, TUI-only LAN discovery, user interfaces, documentation, testing, security controls, and deployment boundaries. All session content and coordination state are ephemeral.

## Glossary

- **LocalChat**: The complete project containing the Shared_Foundation, LocalChat_TUI, LocalChat_Web, and Documentation_Site.
- **Shared_Foundation**: The application-independent Rust crates under `crates/` that provide domain, server, terminal-interface, and browser-interface components.
- **Core**: The `skeleton-core` crate that owns protocol types, identity rules, session rules, chat rules, game rules, transfer metadata, validation, and typed errors.
- **Shared_Server**: The `skeleton-server` crate that owns reusable Rocket and WebSocket server components.
- **Shared_TUI**: The `skeleton-tui` crate that owns reusable Ratatui components.
- **Shared_Web**: The `skeleton-web` crate that owns reusable semantic HTML, Tailwind CSS and daisyUI class patterns, small JavaScript modules, and Rocket static-serving components without a Node frontend toolchain.
- **LocalChat_TUI**: The terminal product that hosts or joins Local_Network_Sessions and includes both a client and a local server.
- **LocalChat_Web**: The browser product and Rocket service that hosts Hosted_Web_Sessions.
- **Local_Network_Session**: A temporary session hosted by a LocalChat_TUI process on a user device or local-area network.
- **Hosted_Web_Session**: A temporary session hosted by one LocalChat_Web service instance.
- **Session_Realm**: The product and server boundary within which a Participant can join and interact.
- **Public_Demo**: The limited LocalChat_Web deployment hosted on Render.
- **Public_Origin**: The scheme, host, and port of the configured `LOCALCHAT_PUBLIC_URL`, with any path ignored, the default port applied for the scheme (`80` for `http`, `443` for `https`), and the host compared case-insensitively.
- **Allowed_Host**: In Local_Mode, a request `Host` header host, with any port ignored, that is an IPv4 address literal, a bracketed IPv6 address literal, the exact name `localhost` compared case-insensitively (excluding subdomains such as `foo.localhost` and the trailing-dot form `localhost.`), or a host name listed in `LOCALCHAT_ALLOWED_HOSTS` compared case-insensitively.
- **Same_Server_Participants**: Participants connected to the same LocalChat server instance and Session.
- **Session**: An in-memory communication space containing Participants, bounded Chat_History, active Game_State, and active Transfer_State.
- **Session_ID**: A server-generated identifier used by the Protocol to address a Session.
- **PIN**: A cryptographically generated six-digit convenience code used to request access to a private Session.
- **Host**: The Participant authorized by the Server_Authority to approve joins and end a Session.
- **Participant**: A connected user represented by a server-generated Participant_ID and a public Display_Name.
- **Participant_ID**: A server-generated stable identifier used within a Session for authorization, ownership, and disambiguation.
- **Display_Name**: A public, non-authenticating label selected before a Participant creates or joins the first Session.
- **Generated_Display_Name**: A Display_Name in the format `<adjective>-<animal>-<two-digit-number>`.
- **Server_Authority**: The server-side domain behavior that validates commands and owns canonical Session_State and Game_State.
- **Session_State**: The canonical in-memory state for one Session.
- **Protocol**: The versioned JSON compatibility contract shared by LocalChat_TUI and LocalChat_Web.
- **Protocol_Envelope**: The JSON object containing protocol version, event type, Session_ID, optional request identifier, and event-specific payload.
- **Protocol_Codec**: The Core component that serializes and deserializes Protocol_Envelopes.
- **Command**: A client-to-server Protocol event requesting a state transition or operation.
- **Broadcast**: A server-to-client Protocol event communicating canonical state or an accepted operation.
- **Presence_State**: The Server_Authority record of connected Participants, roles, and availability.
- **Connection_Grace_Period**: The configured interval during which a disconnected Participant can reconnect with valid server-issued connection state and retain the existing Participant_ID.
- **Chat_Message**: A server-accepted message containing a server-generated message identifier, Participant_ID, Display_Name, content, and server timestamp.
- **Chat_History**: A configuration-bounded in-memory sequence of recent Chat_Messages for one Session.
- **Game**: A turn-based activity governed through the Protocol.
- **Tic_Tac_Toe**: The first Game, played by two Participants on a three-by-three board.
- **Game_State**: The Server_Authority record of Game identifier, players, board, turn, and status.
- **Concluded_Game**: A Game whose canonical status is won, drawn, abandoned, or timed out.
- **File_Transfer**: An optional, consent-based, ephemeral exchange of file bytes between two Same_Server_Participants.
- **Transfer_State**: Short-lived in-memory coordination metadata for one proposed File_Transfer.
- **Upload_Token**: A server-generated, one-time, expiring authorization bound to one File_Transfer, Session, sender, and receiver.
- **Temporary_File**: File bytes stored outside web-served directories while an authorized File_Transfer is active.
- **Nearby_Session**: A Local_Network_Session explicitly advertised on the current local-area network.
- **LAN_Discovery**: The opt-in LocalChat_TUI capability that advertises or lists Nearby_Sessions.
- **Documentation_Site**: The Zola-generated user manual and developer guide served by LocalChat_Web at `/docs/`.
- **TUI_Help**: Offline in-terminal help rendered by LocalChat_TUI.
- **Broad_Compatibility_State**: The LocalChat_TUI welcome-screen rendering state intended for terminals that require the minimalist ASCII logo.
- **Configuration**: Environment-driven limits and deployment settings validated by Shared_Server.
- **Hosted_Mode**: LocalChat_Web operation for the Public_Demo.
- **Local_Mode**: Local development or LocalChat_TUI server operation.
- **Rate_Limiter**: The server component that enforces configured operation limits.
- **Session_Expiration**: The configured inactive-session deadline after which the Server_Authority removes a Session.
- **Isolation_Notice**: The exact user-facing text: “Hosted web sessions are separate from local network sessions. This service does not discover, connect to, or relay messages to sessions running on your local network.”

## Requirements

### Requirement 1: Product and session-realm boundaries

**User Story:** As a LocalChat user, I want each product to identify its hosting context, so that I understand which participants and sessions are reachable.

#### Acceptance Criteria

1. THE LocalChat_TUI SHALL create and join only Local_Network_Sessions.
2. THE LocalChat_Web SHALL create and join only Hosted_Web_Sessions.
3. THE LocalChat SHALL keep Local_Network_Session state separate from Hosted_Web_Session state.
4. WHEN LocalChat_Web presents session information, THE LocalChat_Web SHALL display the Isolation_Notice verbatim.
5. IF a cross-realm connection or relay is requested, THEN THE Server_Authority SHALL reject the request with a typed isolation error.
6. THE LocalChat SHALL restrict Participant interaction to Same_Server_Participants within one Session.
7. THE LocalChat_Web SHALL identify the Render-hosted service as the Public_Demo.

### Requirement 2: Shared foundation ownership

**User Story:** As a contributor, I want common behavior owned by reusable crates, so that both products follow one set of domain rules.

#### Acceptance Criteria

1. THE Core SHALL own shared Protocol types, validation rules, identity rules, Session_State transitions, chat rules, Game rules, Transfer_State rules, rate-limit primitives, and typed errors.
2. THE Shared_Server SHALL own reusable HTTP, WebSocket, in-memory registry, broadcast, health-check, configuration, and graceful-shutdown components.
3. THE Shared_TUI SHALL own reusable terminal layout, input, help, connection-state, chat, participant, status, and Tic_Tac_Toe components.
4. THE Shared_Web SHALL own reusable static-serving, origin-based URL, participant, message, composer, status, and game-board components.
5. THE Shared_Foundation SHALL remain independent of LocalChat_TUI branding and LocalChat_Web branding.
6. THE Server_Authority SHALL determine the validity of Session, chat, Game, and File_Transfer actions.
7. WHEN a client receives canonical state, THE LocalChat_TUI SHALL render the received state without independently authorizing the originating action.
8. WHEN a client receives canonical state, THE LocalChat_Web SHALL render the received state without independently authorizing the originating action.

### Requirement 3: Display-name identity

**User Story:** As a user, I want a private-by-default public label that I can edit, so that I can participate without exposing device or account identity.

#### Acceptance Criteria

1. WHEN a user starts LocalChat without a preserved Display_Name, THE Core SHALL generate a Generated_Display_Name before the user creates or joins a Session.
2. THE Core SHALL generate each Generated_Display_Name from a curated adjective, a curated animal, and a cryptographically random number from `00` through `99`.
3. THE Core SHALL format each Generated_Display_Name with lowercase ASCII letters, two hyphens, and exactly two trailing digits.
4. THE LocalChat_TUI SHALL allow the user to accept, regenerate, or edit the Display_Name before the first Session action.
5. THE LocalChat_Web SHALL allow the user to accept, regenerate, or edit the Display_Name before the first Session action.
6. WHEN a user submits a Display_Name, THE Core SHALL accept only a non-empty value containing lowercase ASCII letters, hyphens, and digits within the configured maximum length.
7. IF a submitted Display_Name contains whitespace, a control character, an emoji, an ambiguous URL delimiter, or exceeds the configured maximum length, THEN THE Core SHALL return a typed name-validation error.
8. WHEN a user confirms a valid Display_Name, THE client product SHALL preserve the Display_Name in product-local storage for future Sessions.
9. WHEN a Participant requests a Display_Name change within the configured rate limit, THE Server_Authority SHALL broadcast the accepted Display_Name with the Participant_ID.
10. IF two Participants use the same Display_Name in one Session, THEN THE LocalChat SHALL display the Participant_ID alongside each duplicate Display_Name.
11. THE Server_Authority SHALL use Participant_ID rather than Display_Name for authorization, ownership, Game turns, and File_Transfer identity.

### Requirement 4: Versioned protocol and serialization

**User Story:** As a client developer, I want one stable protocol contract, so that terminal and browser clients interpret server events consistently.

#### Acceptance Criteria

1. THE Protocol SHALL use a canonical event type hierarchy owned by Core.
2. THE Protocol_Envelope SHALL contain protocol version `v`, event `type`, `session`, and `payload` fields.
3. WHEN a Command requires a correlated response, THE Protocol_Envelope SHALL contain a client-generated `request_id` field.
4. WHEN a Broadcast has no correlated Command, THE Protocol_Envelope SHALL permit omission of the `request_id` field.
5. WHEN Core receives protocol version `1`, THE Protocol_Codec SHALL process the Protocol_Envelope according to version `1` rules.
6. IF Core receives an unsupported major protocol version, THEN THE Protocol_Codec SHALL return a typed unsupported-version error.
7. IF Core receives an unknown event type under a supported major version, THEN THE Protocol_Codec SHALL report the unknown event without terminating the connection.
8. THE Protocol_Codec SHALL serialize each supported Protocol event as readable JSON with stable event names and field names.
9. THE Protocol_Codec SHALL deserialize the JSON produced for every valid supported Protocol_Envelope into an equivalent Protocol_Envelope.
10. THE Protocol SHALL define Identity, Session, Presence, Chat, Game, Transfer, and System event families.
11. WHEN a Protocol event is added, THE Documentation_Site SHALL include the event direction, fields, error outcomes, and a JSON example.

### Requirement 5: Session lifecycle and host control

**User Story:** As a Host, I want to create and control an ephemeral Session, so that invited users can communicate within a bounded lifetime.

#### Acceptance Criteria

1. WHEN a user creates a Session, THE Server_Authority SHALL generate a Session_ID, a cryptographically random six-digit PIN, and a Participant_ID for the Host.
2. WHEN a user submits a valid PIN and valid Display_Name, THE Server_Authority SHALL create a pending join request for Host approval.
3. WHEN the Host approves a pending join request within Session capacity, THE Server_Authority SHALL add the requesting Participant to the Session.
4. WHEN the Host rejects a pending join request, THE Server_Authority SHALL return a typed join-rejected result to the requester.
5. IF a user submits an incorrect, expired, or rate-limited PIN attempt, THEN THE Server_Authority SHALL reject the join with a typed error that does not disclose Session membership.
6. IF a join would exceed the configured Participant limit, THEN THE Server_Authority SHALL reject the join with a capacity error.
7. WHEN a Participant leaves a Session, THE Server_Authority SHALL remove the Participant from Presence_State and broadcast `participant.left`.
8. WHEN the Host closes a Session, THE Server_Authority SHALL notify connected Participants and remove all Session_State.
9. WHEN Session_Expiration occurs, THE Server_Authority SHALL broadcast `session.expired` and remove all Session_State.
10. WHEN the server begins graceful shutdown, THE Shared_Server SHALL broadcast `server.shutdown` before closing active connections.
11. WHILE a Session is active, THE Server_Authority SHALL keep Session_State in memory.

### Requirement 6: Presence and participant state

**User Story:** As a Participant, I want current presence information, so that I know who is connected and who controls the Session.

#### Acceptance Criteria

1. WHEN a Participant joins a Session, THE Server_Authority SHALL broadcast `participant.joined` with the Participant_ID, Display_Name, and role.
2. WHEN a Participant connection state changes, THE Server_Authority SHALL broadcast `presence.update` with the canonical Presence_State.
3. THE LocalChat_TUI SHALL distinguish the Host, connected Participants, disconnected Participants represented by active grace periods, and pending join requests.
4. THE LocalChat_Web SHALL distinguish the Host, connected Participants, disconnected Participants represented by active grace periods, and pending join requests.
5. WHEN a Participant reconnects within the Connection_Grace_Period using valid server-issued connection state, THE Server_Authority SHALL restore the existing Participant_ID.
6. WHEN a Participant reconnects after Connection_Grace_Period expiration using valid server-issued connection state, THE Server_Authority SHALL issue a new Participant_ID.
7. WHERE restoration of a prior role and Display_Name after Connection_Grace_Period expiration is enabled, WHEN a Participant reconnects after Connection_Grace_Period expiration using valid server-issued connection state, THE Server_Authority SHALL restore the prior role and Display_Name.
8. IF a client supplies a Participant_ID without valid server-issued connection state, THEN THE Server_Authority SHALL reject the claimed identity.

### Requirement 7: Ephemeral chat

**User Story:** As a Participant, I want ordered real-time messages and recent context, so that I can communicate within an active Session.

#### Acceptance Criteria

1. WHEN a Participant submits a valid `chat.send` Command, THE Server_Authority SHALL assign a unique message identifier and server timestamp.
2. WHEN the Server_Authority accepts a Chat_Message, THE Server_Authority SHALL broadcast `chat.sent` to all connected Participants in the Session.
3. THE Server_Authority SHALL order Chat_Messages by server timestamp and deterministic server sequence.
4. WHILE a Session is active, THE Server_Authority SHALL retain no more than the configured Chat_History limit in memory.
5. WHEN a Participant joins a Session, THE Server_Authority SHALL send the current Chat_History to the Participant.
6. IF Chat_Message content is empty, exceeds the configured byte limit, or violates the configured message rate, THEN THE Server_Authority SHALL reject `chat.send` with a typed error.
7. WHEN a Session closes or expires, THE Server_Authority SHALL delete the Session Chat_History.
8. WHEN a Participant scrolls above the newest Chat_Message, THE client product SHALL preserve the Participant-selected scroll position as new messages arrive.
9. WHEN a Participant is viewing the newest Chat_Message, THE client product SHALL scroll accepted Chat_Messages into view.

### Requirement 8: LocalChat TUI experience

**User Story:** As a terminal user, I want keyboard-first access to LocalChat features, so that I can use the product without a browser or mouse.

#### Acceptance Criteria

1. WHILE the LocalChat_TUI welcome screen is in Broad_Compatibility_State, THE LocalChat_TUI SHALL render the existing minimalist ASCII logo.
2. THE LocalChat_TUI SHALL provide a first-run Display_Name screen, Chat pane, message input, Participants pane, status area, action bar, and Tic_Tac_Toe view.
3. THE LocalChat_TUI SHALL show Local_Network_Session context, Host identity, PIN availability to the Host, LAN_Discovery state, and connection state.
4. WHEN terminal width cannot contain the Chat pane and Participants pane side by side, THE LocalChat_TUI SHALL collapse the Participants pane into a keyboard-accessible view.
5. WHEN the message input has focus, THE LocalChat_TUI SHALL support character insertion, cursor movement, deletion, and keyboard submission.
6. WHEN validation or connection processing fails, THE LocalChat_TUI SHALL display the typed error in an inline or dismissible status area.
7. WHEN a user presses `?` or `F1`, THE LocalChat_TUI SHALL open TUI_Help without requiring a network connection.
8. THE LocalChat_TUI SHALL make Create session, Join session, Nearby sessions, Send, Tic-tac-toe, Leave session, and End session reachable by keyboard.
9. WHEN a Game view is open, THE LocalChat_TUI SHALL keep Chat_History visible in the underlying layout or an adjacent region.

### Requirement 9: LocalChat Web experience

**User Story:** As a browser user, I want an accessible hosted chat interface, so that I can use the Public Demo without installing a terminal client.

#### Acceptance Criteria

1. THE LocalChat_Web SHALL provide a first-run Display_Name screen, header, Chat region, Participants and server region, composer, action bar, and Tic_Tac_Toe view.
2. THE LocalChat_Web SHALL use accessible form labels, keyboard submission, visible focus indicators, and status announcements for connection and validation errors.
3. WHEN viewport width cannot contain the Chat region and Participants region side by side, THE LocalChat_Web SHALL collapse the Participants region into an accessible control.
4. THE LocalChat_Web SHALL derive HTTP and WebSocket endpoints from the browser page origin.
5. THE LocalChat_Web SHALL reference and serve the existing LocalChat Web favicon and Apple touch icon assets.
6. THE LocalChat_Web SHALL use the labels Create session, Join session, Participants, Chat, Tic-tac-toe, Send, Leave session, and End session.
7. THE LocalChat_Web SHALL identify each active Session as a Hosted web session.
8. WHILE a Game view is open on a viewport that cannot display the Game view and Chat_History side by side, THE LocalChat_Web SHALL present Chat_History, distinct from the Game view, in a separate adjacent region, accessible tab, or collapsible control.
9. WHEN validation or connection processing fails, THE LocalChat_Web SHALL display the typed error in a visible status region.
10. THE LocalChat_Web SHOULD first load daisyUI 5 and the Tailwind CSS 4 browser runtime from jsDelivr by including the preferred CDN tags in the browser HTML head.
11. IF the preferred Tailwind CSS and daisyUI CDN integration is incompatible with the browser shell or custom theme, THEN THE LocalChat_Web SHALL first attempt a simpler compatible CDN integration, including Tailwind CSS without daisyUI where appropriate, and adapt `apps/localchat-web/style.css` accordingly.
12. IF a compatible CDN styling integration cannot be made reliable, THEN THE LocalChat_Web SHALL remove the CDN framework dependencies and adapt `apps/localchat-web/style.css` into plain CSS for the browser shell.
13. THE LocalChat_Web SHALL keep `apps/localchat-web/style.css` as the single application-specific styling source, include only rules used by LocalChat Web, and SHALL NOT vendor complete framework stylesheets or generated utility catalogs into it.
14. THE LocalChat_Web SHALL add no Node runtime, JavaScript package manager, bundler, or frontend build pipeline for any preferred or fallback styling approach.
15. THE LocalChat_Web SHALL retain semantic HTML, accessible names, keyboard operation, focus indicators, and live status behavior independently of visual utility or component classes.

### Requirement 10: LAN discovery boundaries

**User Story:** As a LocalChat TUI user, I want explicit control over Nearby Session discovery, so that the product does not advertise or scan without consent.

#### Acceptance Criteria

1. WHERE LAN_Discovery is supported, THE LocalChat_TUI SHALL require explicit user activation before advertising or listing Nearby_Sessions.
2. WHERE LAN_Discovery is active, THE LocalChat_TUI SHALL limit advertisements and discovery to Local_Network_Sessions on the current local-area network.
3. WHEN a user selects a Nearby_Session, THE Server_Authority SHALL require Host approval before admitting the user.
4. WHEN LAN_Discovery state changes, THE LocalChat_TUI SHALL display whether LAN_Discovery is on or off.
5. IF LocalChat_Web requests LAN_Discovery, THEN THE Shared_Server SHALL return a typed unavailable-feature error.
6. WHILE Hosted_Mode is active, THE Configuration SHALL set LAN_Discovery to disabled.
7. IF a discovery result identifies a Hosted_Web_Session or a host outside the current local-area network, THEN THE LocalChat_TUI SHALL discard the result.
8. WHEN the LocalChat_TUI advertises a Nearby_Session, THE LocalChat_TUI SHALL derive every advertised name from a random discovery identifier and exclude the device hostname, user account name, hardware identifiers, PIN, participant list, messages, and files from the advertisement.
9. WHILE LAN_Discovery is active, THE LocalChat_TUI SHALL send and receive discovery traffic only on the non-loopback network interface whose address and netmask define the current local-area network.
10. WHEN a user turns LAN_Discovery off or quits the LocalChat_TUI, THE LocalChat_TUI SHALL withdraw every advertisement and stop all discovery activity.

### Requirement 11: Tic-tac-toe lifecycle and rules

**User Story:** As a Participant, I want to invite another Participant to tic-tac-toe, so that both clients can play from one canonical game state.

#### Acceptance Criteria

1. WHEN a Participant submits `game.invite` for another Participant in the same Session, THE Server_Authority SHALL deliver the invitation to the invited Participant.
2. WHEN the invited Participant accepts an active invitation, THE Server_Authority SHALL create a unique Game identifier and assign the two players distinct marks.
3. WHEN the invited Participant declines an active invitation, THE Server_Authority SHALL notify the inviting Participant.
4. WHEN the current player selects an unoccupied cell numbered `0` through `8`, THE Server_Authority SHALL place the current player mark and advance the canonical turn.
5. IF a Game move from one of the Game's players targets a Concluded_Game, THEN THE Server_Authority SHALL return `INACTIVE_GAME` or an equivalent typed Game error.
6. WHEN the Server_Authority validates a Game move, THE Server_Authority SHALL evaluate player membership first, then Concluded_Game status, then cell range, then cell occupancy, then turn ownership.
7. IF a Game move targets an occupied cell in an active Game, THEN THE Server_Authority SHALL reject the move with a typed Game error.
8. IF a Game move targets a cell outside the range `0` through `8` in an active Game, THEN THE Server_Authority SHALL reject the move with a typed Game error.
9. IF a Game move originates from a Participant who is not one of the Game's two players, THEN THE Server_Authority SHALL reject the move with the same typed Game error regardless of the Game's status or the targeted cell.
10. IF a Game move originates from a Participant who does not own the current turn in an active Game, THEN THE Server_Authority SHALL reject the move with a typed Game error.
11. WHEN the Server_Authority accepts a Game move, THE Server_Authority SHALL broadcast the complete canonical Game_State to both players.
12. WHEN one mark occupies a winning row, column, or diagonal, THE Server_Authority SHALL mark the Game as won and identify the winning Participant_ID.
13. WHEN all nine cells are occupied without a winning line, THE Server_Authority SHALL mark the Game as drawn.
14. WHEN a player leaves, THE Server_Authority SHALL mark the active Game as abandoned.
15. WHEN a player declines continued participation, THE Server_Authority SHALL mark the active Game as abandoned.
16. WHEN the configured Game timeout occurs, THE Server_Authority SHALL mark the active Game as timed out.
17. THE Core SHALL expose Game behavior through an interface that permits additional turn-based Game implementations without changing Chat events.

### Requirement 12: File-transfer consent and authorization

**User Story:** As a Participant, I want to approve each incoming file before bytes are transferred, so that file exchange remains explicit and bounded.

#### Acceptance Criteria

1. WHERE File_Transfer is enabled, THE Server_Authority SHALL permit File_Transfer only between two Same_Server_Participants in one Session.
2. WHEN a sender submits `file.request`, THE Server_Authority SHALL validate the receiver, sanitized filename, declared size, declared content type, optional SHA-256 digest, and configured transfer limits before creating Transfer_State.
3. WHEN the Server_Authority accepts `file.request`, THE Server_Authority SHALL send `file.request_received` only to the intended receiver.
4. WHEN the receiver submits `file.accept` for active Transfer_State, THE Server_Authority SHALL issue an Upload_Token to the authorized sender.
5. WHEN the receiver submits `file.reject` for an unfinished File_Transfer, including after submitting `file.accept`, THE Server_Authority SHALL notify the sender and delete the Transfer_State, Upload_Token, and Temporary_File.
6. THE Server_Authority SHALL bind each Upload_Token to the transfer identifier, Session_ID, sender Participant_ID, receiver Participant_ID, expiration, and unused status.
7. IF an upload request has a missing, expired, reused, or mismatched Upload_Token, THEN THE Server_Authority SHALL reject that request with a typed error without changing Transfer_State, revoking the Upload_Token, deleting the Temporary_File, or emitting `file.failed`; the File_Transfer SHALL still expire normally.
8. IF a Participant requests Transfer_State, an Upload_Token, or a Temporary_File owned by another transfer, THEN THE Server_Authority SHALL reject access with an authorization error.
9. WHEN either transfer Participant leaves the Session, THE Server_Authority SHALL terminate the File_Transfer and revoke the Upload_Token.
10. WHERE File_Transfer is disabled, THE Server_Authority SHALL return a typed unavailable-feature error for Transfer Commands.

### Requirement 13: File upload, delivery, and cleanup

**User Story:** As a receiver, I want authorized files validated and removed from the server after delivery, so that file sharing does not become persistent storage.

#### Acceptance Criteria

1. WHEN an authorized upload begins, THE Shared_Server SHALL store the Temporary_File outside every web-served directory under a server-generated storage name.
2. WHILE an upload is active, THE Shared_Server SHALL enforce the declared size, configured maximum size, upload timeout, and transfer expiration.
3. IF uploaded bytes exceed the declared size or configured maximum size, THEN THE Shared_Server SHALL stop the upload and emit `file.failed`.
4. WHEN a sender provides a SHA-256 digest, THE Shared_Server SHALL compute the uploaded-file SHA-256 digest before delivery.
5. IF the computed SHA-256 digest differs from the sender-provided digest, THEN THE Shared_Server SHALL delete the Temporary_File and emit `file.failed`.
6. WHEN an upload passes authorization, size, timeout, and digest validation, THE Shared_Server SHALL make the file available only to the authorized receiver through an application-mapped identifier.
7. WHEN the authorized receiver downloads the file, THE Shared_Server SHALL use conservative download headers and the sanitized display filename.
8. WHEN delivery completes, THE Server_Authority SHALL emit `file.complete` and delete the Transfer_State, Upload_Token, and Temporary_File. Delivery completes only when the server has sent every byte; after an interrupted download the authorized receiver MAY retry until the File_Transfer expires.
9. WHEN a File_Transfer is rejected, cancelled, failed, expired, or interrupted by Session closure, THE Server_Authority SHALL delete the Transfer_State, Upload_Token, and Temporary_File.
10. WHEN a Session ends, THE Server_Authority SHALL terminate every active File_Transfer associated with the Session before removing the Session.
11. THE Shared_Server SHALL treat client-declared filename, extension, content type, and size as untrusted metadata.
12. THE LocalChat SHALL present received files for explicit user save action without executing, opening, previewing, or converting the file automatically.

### Requirement 14: Validation, limits, and security controls

**User Story:** As an operator, I want configurable limits at each trust boundary, so that one user cannot exhaust or bypass shared resources.

#### Acceptance Criteria

1. THE Configuration SHALL define limits for Participants, message bytes, Chat_History, total active Sessions, session creations, PIN attempts, joins, messages, WebSocket connections, name changes, uploads, concurrent transfers, upload duration, and Session lifetime.
2. WHEN Configuration is loaded, THE Shared_Server SHALL reject missing or invalid security-limit values with a configuration error before accepting connections.
3. THE Rate_Limiter SHALL enforce configured limits independently for session creations, PIN attempts, joins, messages, WebSocket connections, uploads, and Display_Name changes.
4. IF an operation exceeds a configured rate or capacity, THEN THE Server_Authority SHALL reject the operation with a typed limit error.
5. WHEN the Server_Authority receives client-supplied role, Game turn, message ownership, file metadata, or Participant identity data, THE Server_Authority SHALL validate the data against canonical Session_State.
6. THE Shared_Server SHALL expose administrative behavior only through authorization enforced by the Server_Authority.
7. THE LocalChat SHALL represent the PIN as a convenience access code rather than an authentication credential.
8. THE LocalChat SHALL represent the Display_Name as a public label rather than an authentication credential.
9. WHILE Local_Mode is active, WHEN a WebSocket upgrade request has no `Origin` header and has a `Host` header whose host is an Allowed_Host, THE Shared_Server SHALL accept the upgrade.
10. WHILE Local_Mode is active, WHEN a WebSocket upgrade request has a `Host` header whose host is an Allowed_Host and an `Origin` header whose host and port equal the host and port of the request `Host` header, with default ports applied by scheme (`80` for `http`, `443` for `https`) and without comparing schemes, THE Shared_Server SHALL accept the upgrade.
11. WHILE Local_Mode is active, IF a WebSocket upgrade request has an `Origin` header that is the literal `null`, is malformed, or has a host or port different from the request `Host` header, THEN THE Shared_Server SHALL reject the request with HTTP `403 Forbidden` before the upgrade completes.
12. WHILE Hosted_Mode is active, WHEN a WebSocket upgrade request has an `Origin` header equal to the Public_Origin, THE Shared_Server SHALL accept the upgrade.
13. WHILE Hosted_Mode is active, IF a WebSocket upgrade request has no `Origin` header, an `Origin` header that is the literal `null`, a malformed `Origin` header, or an `Origin` header different from the Public_Origin, THEN THE Shared_Server SHALL reject the request with HTTP `403 Forbidden` before the upgrade completes.
14. WHEN the Shared_Server rejects a WebSocket upgrade request because of its `Origin` header or its `Host` header, THE Rate_Limiter SHALL leave every rate-limit and WebSocket-connection budget unchanged.
15. WHEN the Shared_Server rejects a WebSocket upgrade request because of its `Origin` header or its `Host` header, THE Shared_Server SHALL record the rejection reason in diagnostics without the `Origin` header value or the `Host` header value.
16. WHILE Local_Mode is active, IF a WebSocket upgrade request has no `Host` header, a malformed `Host` header, more than one `Host` header, or a `Host` header whose host is not an Allowed_Host, THEN THE Shared_Server SHALL reject the request with HTTP `403 Forbidden` before the upgrade completes, whether or not the request has an `Origin` header.
17. WHILE Hosted_Mode is active, THE Shared_Server SHALL decide WebSocket upgrade acceptance from the `Origin` header under criteria 12 and 13 without applying the Allowed_Host check.

### Requirement 15: Privacy, logging, and ephemeral state

**User Story:** As a Participant, I want session content to remain temporary and absent from diagnostic logs, so that LocalChat matches its ephemeral-chat promise.

#### Acceptance Criteria

1. WHILE a Session is active, THE Server_Authority SHALL retain Session content only in memory except active Temporary_Files required by authorized File_Transfers.
2. WHEN a Session closes, expires, or is removed during shutdown, THE Server_Authority SHALL remove Participant data, Chat_History, Game_State, Transfer_State, Upload_Tokens, and Temporary_Files for the Session.
3. THE LocalChat SHALL omit telemetry, analytics, and automatic crash-report transmission.
4. THE Shared_Server SHALL record structured connection, lifecycle, and error diagnostics without recording PINs, Upload_Tokens, file bytes, or complete Chat_Message bodies.
5. WHEN a client submits a secret or content field, THE Shared_Server SHALL redact the field from structured diagnostic output.
6. WHEN the service process restarts, THE Shared_Server SHALL begin with an empty Session registry.
7. THE LocalChat SHALL derive Generated_Display_Names without using personal information, email addresses, device names, or hardware identifiers.

### Requirement 16: Documentation surfaces

**User Story:** As a user or contributor, I want documentation matched to my interface and role, so that I can operate or maintain LocalChat accurately.

#### Acceptance Criteria

1. THE TUI_Help SHALL explain shortcuts, Display_Names, Local_Network_Sessions, LAN_Discovery, Chat, Tic_Tac_Toe, File_Transfer consent, and typed error categories.
2. THE TUI_Help SHALL render as a native terminal interface without embedding Documentation_Site output.
3. THE Documentation_Site SHALL contain a task-oriented user manual for LocalChat_TUI and LocalChat_Web.
4. THE Documentation_Site SHALL contain a developer guide covering architecture, repository boundaries, setup, build commands, test commands, Protocol, debugging, deployment, security, contribution, and release processes.
5. THE Documentation_Site SHALL distinguish Local_Network_Sessions from Hosted_Web_Sessions and include the Isolation_Notice verbatim.
6. WHEN a user-facing behavior, Protocol event, setup step, security control, or deployment setting changes, THE Documentation_Site SHALL describe the implemented behavior in the same change set.
7. WHEN a feature remains unimplemented, THE Documentation_Site SHALL identify the feature as planned or omit the feature from available-feature instructions.
8. WHEN Zola builds the Documentation_Site, THE build output SHALL target `apps/localchat-web/public/docs`.
9. WHEN LocalChat_Web runs, THE LocalChat_Web SHALL serve the Documentation_Site at `/docs/`.
10. THE Documentation_Site SHALL include runnable commands for formatting, linting, testing, building, running both products, and building the documentation.
11. WHEN LocalSend material is referenced, adapted, or copied, THE LocalChat SHALL record the source, version, license, use, and modifications in synchronized root and documentation declaration files before merge.
12. WHEN no LocalSend copyrighted material is used, THE declaration files SHALL state that LocalChat uses only general conceptual inspiration.

### Requirement 17: Verification and test coverage

**User Story:** As a maintainer, I want repeatable verification of shared and product behavior, so that changes preserve security and cross-product consistency.

#### Acceptance Criteria

1. THE Core test suite SHALL verify Generated_Display_Name format, number range, validation, sanitization, and duplicate-name disambiguation.
2. THE Core test suite SHALL verify Session creation, PIN validation, Host approval, capacity, leave, close, and expiration transitions.
3. THE Core test suite SHALL verify Chat_Message ordering, byte limits, rate rejection, bounded Chat_History, and disconnect behavior.
4. THE Core test suite SHALL verify Tic_Tac_Toe turn enforcement, cell validation, wins, draws, abandonment, and timeout transitions.
5. THE Protocol_Codec test suite SHALL verify serialization and deserialization round trips for every supported Protocol event.
6. THE Core test suite SHALL verify malformed and unauthorized Command rejection across identity, Session, Chat, Game, and Transfer event families.
7. WHERE File_Transfer is enabled, THE Shared_Server test suite SHALL verify consent, authorization binding, single use, expiration, participant isolation, size limits, timeouts, hash mismatch, and cleanup outcomes.
8. WHERE File_Transfer is disabled, THE Shared_Server test suite SHALL skip the File_Transfer-specific outcome suite.
9. THE LocalChat_TUI test suite SHALL verify layout behavior at configured narrow and wide terminal dimensions.
10. THE LocalChat_Web test suite SHALL verify rendering and interaction for the same canonical Protocol events used by LocalChat_TUI.
11. THE product integration test suites SHALL verify that Local_Network_Sessions and Hosted_Web_Sessions cannot exchange Session_State or Protocol traffic.
12. WHEN a contributor validates the workspace, THE workspace SHALL pass `cargo fmt --all --check`.
13. WHEN a contributor validates the workspace, THE workspace SHALL pass `cargo clippy --workspace --all-targets -- -D warnings`.
14. WHEN a contributor validates the workspace, THE workspace SHALL pass `cargo test --workspace`.
15. THE test suites SHALL use deterministic clocks, random sources, and network abstractions for behavior affected by timing, randomness, or LAN_Discovery.
16. THE LocalChat_Web test suite SHALL verify the selected styling path, `apps/localchat-web/style.css`, the absence of vendored framework CSS, and the absence of a Node frontend build requirement.

### Requirement 18: Render Public Demo deployment

**User Story:** As a Public Demo operator, I want the hosted product constrained to one ephemeral service, so that deployment does not alter LocalChat product boundaries.

#### Acceptance Criteria

1. WHERE Hosted_Mode is active, THE LocalChat_Web SHALL read the HTTP port from `PORT` and bind to `0.0.0.0`.
2. WHERE Hosted_Mode is active, THE LocalChat_Web SHALL provide a `/healthz` endpoint.
3. WHERE Hosted_Mode is active, THE LocalChat_Web SHALL accept WebSocket connections derived from the public HTTPS page origin when that origin equals the Public_Origin.
4. WHERE Hosted_Mode is active, THE Shared_Server SHALL keep Hosted_Web_Sessions in the service process memory.
5. WHERE Hosted_Mode is active, THE Configuration SHALL require explicit enablement of public Session creation.
6. WHERE Hosted_Mode is active, THE Configuration SHALL apply hosted Participant, message, connection, name-change, Session, and upload limits.
7. WHERE Hosted_Mode is active, THE Configuration SHALL disable LAN_Discovery.
8. IF Hosted_Mode receives a request to connect to a LocalChat_TUI server or Local_Network_Session, THEN THE Shared_Server SHALL reject the request with a typed isolation error.
9. THE Render deployment SHALL build LocalChat_Web and the Documentation_Site from the repository root so that workspace crates remain available.
10. THE Render deployment SHALL start only LocalChat_Web.
11. WHEN the Render service restarts, THE LocalChat_Web SHALL restore no Hosted_Web_Sessions, Chat_History, Participant data, Game_State, or uploaded files.
12. THE Public_Demo SHALL identify hosted communication as ephemeral and separate from Local_Network_Sessions.
13. THE Public_Demo SHOULD prefer the daisyUI 5 stylesheet and Tailwind CSS 4 browser runtime from jsDelivr, but SHALL permit a simpler CDN integration or plain application CSS when required for reliable loading and compatibility, without adding Node or changing the repository-root Rust and Zola deployment build.
14. WHERE Hosted_Mode is active and `LOCALCHAT_TRUSTED_PROXY_HOPS` is set to a hop count N from 1 through 4, THE Shared_Server SHALL take the client IP address from the Nth entry, counted from the right, of the `X-Forwarded-For` entries supplied by Render's proxy, reading multiple header values as one comma-joined list in request order.
15. IF `LOCALCHAT_TRUSTED_PROXY_HOPS` is set to N greater than 0 and the `X-Forwarded-For` list has fewer than N entries or its Nth entry from the right is not a valid IP address, THEN THE Shared_Server SHALL use the socket peer address as the client IP address.
16. WHERE Local_Mode is active, or `LOCALCHAT_TRUSTED_PROXY_HOPS` is absent or `0`, THE Shared_Server SHALL use the socket peer address as the client IP address and ignore `X-Forwarded-For` and other forwarding headers; IF `LOCALCHAT_TRUSTED_PROXY_HOPS` is not an integer from 0 through 4, or is greater than 0 in Local_Mode, THEN THE Shared_Server SHALL refuse to start with a field-specific configuration error naming the key.
17. THE Rate_Limiter SHALL key requester-scoped limits by the client IP address selected under criteria 14 through 16.

### Requirement 19: Configuration and network defaults

**User Story:** As an operator, I want environment-specific settings with safe defaults, so that local and hosted operation expose only intended capabilities.

#### Acceptance Criteria

1. WHEN `PORT` is absent in Local_Mode, THE Configuration SHALL use port `8787`.
2. WHEN `LOCALCHAT_ENV` is absent, THE Configuration SHALL select Local_Mode.
3. WHEN `LOCALCHAT_DISCOVERY_ENABLED` is absent for LocalChat_Web, THE Configuration SHALL disable LAN_Discovery.
4. WHEN `LOCALCHAT_PUBLIC_SESSIONS_ENABLED` is absent, THE Configuration SHALL disable public Hosted_Web_Session creation.
5. IF `LOCALCHAT_PUBLIC_URL` is absent in Hosted_Mode, THEN THE Configuration SHALL return a field-specific error naming `LOCALCHAT_PUBLIC_URL` before network startup.
6. IF a configured bind address, port, public URL, Boolean setting, or numeric limit is malformed, THEN THE Configuration SHALL return a field-specific error before network startup.
7. THE LocalChat_Web SHALL avoid hard-coded localhost, loopback, fixed-port, Render, or custom-domain URLs in browser requests.
8. THE LocalChat SHALL keep deployment-specific values in Configuration rather than separate product implementations.
9. WHEN `LOCALCHAT_PUBLIC_URL` is absent in Local_Mode, THE Configuration SHALL complete validation without a Public_Origin.
10. WHEN `LOCALCHAT_ALLOWED_HOSTS` is absent, empty, or contains only whitespace in Local_Mode, THE Configuration SHALL complete validation with no configured Allowed_Host names.
11. WHEN `LOCALCHAT_ALLOWED_HOSTS` contains a non-whitespace character in Local_Mode, THE Configuration SHALL split the value at commas, trim whitespace surrounding each entry, and normalize each entry to lowercase.
12. IF a `LOCALCHAT_ALLOWED_HOSTS` entry is not a DNS host name made of letter, digit, and hyphen labels with no leading or trailing hyphen, at most 63 bytes per label, and at most 253 bytes in total, or the entry contains a port, scheme, path, wildcard, IP address literal, or trailing dot, THEN THE Configuration SHALL return a field-specific error naming `LOCALCHAT_ALLOWED_HOSTS` before network startup.
13. IF `LOCALCHAT_ALLOWED_HOSTS` contains more than 32 entries, THEN THE Configuration SHALL return a field-specific error naming `LOCALCHAT_ALLOWED_HOSTS` before network startup.
14. IF `LOCALCHAT_ALLOWED_HOSTS` contains a non-whitespace character in Hosted_Mode, THEN THE Configuration SHALL return a field-specific error naming `LOCALCHAT_ALLOWED_HOSTS` before network startup.
15. WHEN the Configuration returns an error for `LOCALCHAT_ALLOWED_HOSTS`, THE Configuration SHALL omit the configured value from the error.

### Requirement 20: Delivery sequencing and optional capabilities

**User Story:** As a maintainer, I want foundational behavior completed before higher-risk optional capabilities, so that later features build on verified identity, Session, and chat behavior.

#### Acceptance Criteria

1. WHEN implementation begins, THE LocalChat project SHALL initialize the Rust workspace and Shared_Foundation before product feature implementation.
2. WHEN identity, Protocol, Session, and Tic_Tac_Toe domain rules are implemented, THE Core SHALL include corresponding unit tests in the same change set.
3. WHEN Shared_Server chat and Session behavior passes its tests, THE implementation SHALL permit LocalChat_TUI and LocalChat_Web integration work.
4. WHEN both products pass identity, Session, presence, and chat integration tests, THE implementation SHALL permit PIN hardening and Tic_Tac_Toe product integration.
5. WHEN both products pass core capability integration tests, THE implementation SHALL permit LAN_Discovery work.
6. WHEN both products pass core capability integration tests, THE implementation SHALL permit File_Transfer work.
7. WHEN the local-first product capabilities pass workspace validation, THE implementation SHALL permit Public_Demo deployment configuration work.
