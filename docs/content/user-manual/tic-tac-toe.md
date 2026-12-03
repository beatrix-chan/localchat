+++
title = "Tic-tac-toe"
weight = 7
+++

You can play Tic-tac-toe with another participant in a local network session in LocalChat TUI. LocalChat Web does not offer it yet *(planned)*; there, **Tic-tac-toe** is in the action bar but not available in this version.

The server that hosts the session runs every game. It checks every move and decides whose turn it is, wins, and draws. Your app only shows the board the server sends.

## Invite someone

1. Press <kbd>&#11134;</kbd> to move to **Participants** (or <kbd>F2</kbd> / **Ctrl+P** when Participants is folded away).
2. Select the participant with <kbd>&uarr;</kbd>/<kbd>&darr;</kbd>.
3. Press <kbd>^ Ctrl</kbd> <kbd>G</kbd>. The status line says "Invitation sent", and the board shows that you are waiting for an answer.

If they decline, the status line tells you. An invitation that is not answered in time expires.

## Answer an invitation

The status line says who invited you. Press <kbd>^ Ctrl</kbd> <kbd>G</kbd> to open the board, then <kbd>Y</kbd> to accept or <kbd>N</kbd> to decline.

## Play

When a game starts, the board opens beside or below Chat. Chat stays visible the whole time.

- The top of the board shows each player's mark (X or O), whose turn it is, and the result once the game ends.
- Empty cells show their number, `0` to `8`, from the top left.
- Use the arrow keys and <kbd>Enter</kbd> to place your mark, or press a cell number.
- If a move is not allowed, such as when it is not your turn or the cell is taken, the status line shows the error, such as `NOT_YOUR_TURN` or `CELL_OCCUPIED`.
- <kbd>Esc</kbd> closes the board; <kbd>^ Ctrl</kbd> <kbd>G</kbd> opens it again. <kbd>&#11134;</kbd> moves between the board, the message field, and Participants.

A game ends with a win, a draw, or when a player leaves the session or the game times out. After a game ends, you can invite someone again from Participants.
