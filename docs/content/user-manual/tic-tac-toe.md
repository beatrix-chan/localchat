+++
title = "Tic-tac-toe"
weight = 7
+++

You can play Tic-tac-toe with another participant in the same session: in a local network session in LocalChat TUI, or in a hosted web session in LocalChat Web.

The server that hosts the session runs every game. It checks every move and decides whose turn it is, wins, and draws. Your app only shows the board the server sends.

## LocalChat TUI

### Invite someone

1. Press <kbd>&#11134;</kbd> to move to **Participants** (or <kbd>F2</kbd> / **Ctrl+P** when Participants is folded away).
2. Select the participant with <kbd>&uarr;</kbd>/<kbd>&darr;</kbd>.
3. Press <kbd>^ Ctrl</kbd> <kbd>G</kbd>. The status line says "Invitation sent", and the board shows that you are waiting for an answer.

If they decline, the status line tells you. An invitation that is not answered in time expires.

### Answer an invitation

The status line says who invited you. Press <kbd>^ Ctrl</kbd> <kbd>G</kbd> to open the board, then <kbd>Y</kbd> to accept or <kbd>N</kbd> to decline.

### Play

When a game starts, the board opens beside or below Chat. Chat stays visible the whole time.

- The top of the board shows each player's mark (X or O), whose turn it is, and the result once the game ends.
- Empty cells show their number, `0` to `8`, from the top left.
- Use the arrow keys and <kbd>Enter</kbd> to place your mark, or press a cell number.
- If a move is not allowed, such as when it is not your turn or the cell is taken, the status line shows the error, such as `NOT_YOUR_TURN` or `CELL_OCCUPIED`.
- <kbd>Esc</kbd> closes the board; <kbd>^ Ctrl</kbd> <kbd>G</kbd> opens it again. <kbd>&#11134;</kbd> moves between the board, the message field, and Participants.

## LocalChat Web

### Invite someone

In **Participants**, choose **Invite** next to the participant. Below 768 pixels wide, open Participants with the **Participants** button first. The status area says "Invitation sent", and the Tic-tac-toe board lists the invitation as waiting for an answer. **Invite** is hidden while you are playing or waiting for an answer.

If they decline, the status area tells you. An invitation that is not answered in time expires.

### Answer an invitation

When someone invites you, the status area says who, and the Tic-tac-toe board opens with the invitation under **Invitations**. Choose **Accept** or **Decline**.

### Play

When a game you play starts, the board opens next to Chat. On narrow screens the board sits below a shorter Chat history, so recent messages stay on screen in their own region.

- The line above the board shows each player's mark (X or O), whose turn it is, and the result once the game ends. Screen readers announce it when it changes.
- Each cell is a button named by its row, column, and mark, for example "Row 1, column 3: O". Cells on a winning line are outlined and say "winning line".
- Choose a cell, or move between cells with <kbd>Tab</kbd> or the arrow keys and press <kbd>Enter</kbd> or <kbd>Space</kbd>, to place your mark.
- If a move is not allowed, such as when it is not your turn or the cell is taken, the error area shows the message and code, such as `NOT_YOUR_TURN` or `CELL_OCCUPIED`.
- **Close board** or <kbd>Esc</kbd> closes the board; **Tic-tac-toe** in the action bar opens it again.

## When a game ends

A game ends with a win, a draw, or when a player leaves the session or the game times out. After a game ends, the final board stays visible, and you can invite someone again from Participants.
