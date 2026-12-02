//! Example tests for the game interface and the tic-tac-toe rules.

use super::{GameDefinition, GameInstance, GameStart, MoveTiming, TicTacToe, TurnBasedGame};
use crate::protocol::game::{
    GameKind, GameMove, GamePlayer, GameSnapshot, GameStatus, Mark, TicTacToeMove,
    TicTacToeSnapshot, WinningLine,
};
use crate::{GameError, GameId, IdentifierError, ParticipantId, Timestamp};
use std::error::Error;

type TestResult = Result<(), Box<dyn Error>>;

const STARTED: Timestamp = Timestamp::from_unix_millis(1_700_000_000_000);
const TIMEOUT: Timestamp = Timestamp::from_unix_millis(1_700_000_060_000);
const MOVED: Timestamp = Timestamp::from_unix_millis(1_700_000_010_000);
const NEXT_TIMEOUT: Timestamp = Timestamp::from_unix_millis(1_700_000_070_000);
const TIMING: MoveTiming = MoveTiming {
    moved_at: MOVED,
    timeout_at: NEXT_TIMEOUT,
};

fn participant(n: u8) -> Result<ParticipantId, IdentifierError> {
    ParticipantId::parse(format!("par_{n:032x}"))
}

fn game_id() -> Result<GameId, IdentifierError> {
    GameId::parse(format!("gam_{:032x}", 9))
}

fn start(inviter: &ParticipantId, invitee: &ParticipantId) -> Result<GameStart, Box<dyn Error>> {
    GameStart::new(
        game_id()?,
        [inviter.clone(), invitee.clone()],
        STARTED,
        TIMEOUT,
    )
    .ok_or_else(|| "distinct players should start a game".into())
}

#[test]
fn a_game_needs_two_distinct_players() -> TestResult {
    let (inviter, invitee) = (participant(1)?, participant(2)?);
    assert_eq!(
        GameStart::new(
            game_id()?,
            [inviter.clone(), inviter.clone()],
            STARTED,
            TIMEOUT
        ),
        None
    );
    let start = start(&inviter, &invitee)?;
    assert_eq!(start.game_id(), &game_id()?);
    assert_eq!(start.players(), &[inviter, invitee]);
    assert_eq!(start.started_at(), STARTED);
    assert_eq!(start.timeout_at(), TIMEOUT);
    Ok(())
}

#[test]
fn tic_tac_toe_starts_empty_with_distinct_marks_and_the_inviter_to_move() -> TestResult {
    let (inviter, invitee) = (participant(1)?, participant(2)?);
    let state = TicTacToe.start(start(&inviter, &invitee)?);

    assert_eq!(
        state,
        TicTacToeSnapshot {
            game_id: game_id()?,
            players: [
                GamePlayer {
                    participant_id: inviter.clone(),
                    mark: Mark::X,
                },
                GamePlayer {
                    participant_id: invitee.clone(),
                    mark: Mark::O,
                },
            ],
            board: [None; 9],
            turn: inviter.clone(),
            status: GameStatus::Active,
            updated_at: STARTED,
            timeout_at: TIMEOUT,
        }
    );
    let [first, second] = &state.players;
    assert_ne!(first.mark, second.mark);
    assert_eq!(TicTacToe.players(&state), [&inviter, &invitee]);
    assert!(TicTacToe.is_active(&state));
    assert_eq!(TicTacToe.snapshot(&state), GameSnapshot::TicTacToe(state));
    Ok(())
}

#[test]
fn a_game_instance_reports_its_kind_players_and_snapshot() -> TestResult {
    let (inviter, invitee, other) = (participant(1)?, participant(2)?, participant(3)?);
    let instance = GameInstance::start(GameKind::TicTacToe, start(&inviter, &invitee)?);

    assert_eq!(instance.kind(), GameKind::TicTacToe);
    assert_eq!(instance.players(), [&inviter, &invitee]);
    assert!(instance.is_active());
    assert!(instance.is_between(&inviter, &invitee));
    assert!(instance.is_between(&invitee, &inviter));
    assert!(!instance.is_between(&inviter, &other));
    assert_eq!(
        instance.snapshot(),
        GameSnapshot::TicTacToe(TicTacToe.start(start(&inviter, &invitee)?))
    );

    // A concluded game is no longer active.
    let GameInstance::TicTacToe(mut state) = instance;
    state.status = GameStatus::Drawn;
    assert!(!GameInstance::TicTacToe(state).is_active());
    Ok(())
}

/// The inviter (`X`), the invitee (`O`), and a participant who plays neither.
fn cast() -> Result<[ParticipantId; 3], IdentifierError> {
    Ok([participant(1)?, participant(2)?, participant(3)?])
}

fn move_to(cell: i64) -> Result<TicTacToeMove, IdentifierError> {
    Ok(TicTacToeMove {
        game_id: game_id()?,
        cell,
    })
}

/// An active game with `x` and `o` on the board and `turn` to move.
fn position(
    [inviter, invitee, _]: &[ParticipantId; 3],
    x: &[usize],
    o: &[usize],
    turn: &ParticipantId,
) -> Result<TicTacToeSnapshot, Box<dyn Error>> {
    let mut state = TicTacToe.start(start(inviter, invitee)?);
    for (cells, mark) in [(x, Mark::X), (o, Mark::O)] {
        for cell in cells {
            *state.board.get_mut(*cell).ok_or("cell outside the board")? = Some(mark);
        }
    }
    state.turn = turn.clone();
    Ok(state)
}

fn play(
    state: &TicTacToeSnapshot,
    actor: &ParticipantId,
    cell: i64,
) -> Result<Result<TicTacToeSnapshot, GameError>, IdentifierError> {
    Ok(TicTacToe.apply_move(state, actor, move_to(cell)?, TIMING))
}

#[test]
fn a_legal_move_places_the_mark_and_passes_the_turn() -> TestResult {
    let [inviter, invitee, _] = cast()?;
    let state = TicTacToe.start(start(&inviter, &invitee)?);

    let after_x = play(&state, &inviter, 4)??;
    let mut expected = state.clone();
    expected.board[4] = Some(Mark::X);
    expected.turn = invitee.clone();
    expected.updated_at = MOVED;
    expected.timeout_at = NEXT_TIMEOUT;
    assert_eq!(after_x, expected);

    // The invitee places O and the turn returns to the inviter.
    let after_o = play(&after_x, &invitee, 0)??;
    assert_eq!(after_o.board[0], Some(Mark::O));
    assert_eq!(after_o.turn, inviter);
    assert_eq!(after_o.status, GameStatus::Active);
    Ok(())
}

#[test]
fn move_errors_follow_the_fixed_precedence() -> TestResult {
    let cast = cast()?;
    let [inviter, invitee, outsider] = &cast;
    // X on 0 and O on 4, with the inviter to move.
    let active = position(&cast, &[0], &[4], inviter)?;
    let mut concluded = active.clone();
    concluded.status = GameStatus::Drawn;

    let cases: [(&TicTacToeSnapshot, &ParticipantId, i64, GameError); 17] = [
        // A non-player gets the same error whatever the state or cell.
        (&active, outsider, 8, GameError::NotAPlayer),
        (&active, outsider, 0, GameError::NotAPlayer),
        (&active, outsider, 9, GameError::NotAPlayer),
        (&active, outsider, i64::MIN, GameError::NotAPlayer),
        (&concluded, outsider, 8, GameError::NotAPlayer),
        (&concluded, outsider, 0, GameError::NotAPlayer),
        (&concluded, outsider, -1, GameError::NotAPlayer),
        // A concluded game is refused to its players before the cell and
        // turn rules.
        (&concluded, invitee, 9, GameError::InactiveGame),
        (&concluded, inviter, 8, GameError::InactiveGame),
        (&concluded, inviter, 0, GameError::InactiveGame),
        // A cell outside the board is refused before occupancy and turn.
        (&active, invitee, -1, GameError::CellOutOfRange),
        (&active, invitee, 9, GameError::CellOutOfRange),
        (&active, inviter, i64::MAX, GameError::CellOutOfRange),
        (&active, inviter, i64::MIN, GameError::CellOutOfRange),
        // An occupied cell is refused before the turn.
        (&active, invitee, 4, GameError::CellOccupied),
        (&active, inviter, 0, GameError::CellOccupied),
        // The turn is checked last.
        (&active, invitee, 8, GameError::NotYourTurn),
    ];
    for (state, actor, cell, expected) in cases {
        assert_eq!(play(state, actor, cell)?, Err(expected), "cell {cell}");
    }

    // A move that names another game is refused like a concluded one.
    let elsewhere = TicTacToeMove {
        game_id: GameId::parse(format!("gam_{:032x}", 10))?,
        cell: 8,
    };
    assert_eq!(
        TicTacToe.apply_move(&active, inviter, elsewhere, TIMING),
        Err(GameError::InactiveGame)
    );
    Ok(())
}

#[test]
fn completing_any_line_wins_for_the_mover() -> TestResult {
    let cast = cast()?;
    let [inviter, ..] = &cast;
    for line in WinningLine::ALL {
        let cells = line.cells().map(usize::from);
        let [first, second, last] = cells;
        // O holds the first two cells off the line, so it has no line.
        let o: Vec<usize> = (0..9)
            .filter(|cell| !cells.contains(cell))
            .take(2)
            .collect();
        let state = position(&cast, &[first, second], &o, inviter)?;

        let won = play(&state, inviter, i64::try_from(last)?)??;
        assert_eq!(
            won.status,
            GameStatus::Won {
                winner_id: inviter.clone(),
                line,
            },
            "{line:?}"
        );
        // A concluded game keeps the mover's turn and the old deadline.
        assert_eq!(won.turn, *inviter);
        assert_eq!(won.timeout_at, TIMEOUT);
        assert_eq!(won.updated_at, MOVED);
    }
    Ok(())
}

#[test]
fn a_win_on_the_ninth_move_is_a_win_and_a_full_board_without_one_is_a_draw() -> TestResult {
    let cast = cast()?;
    let [inviter, ..] = &cast;

    // X O X / O X O / O X _ : X fills the last cell and completes 0-4-8.
    let state = position(&cast, &[0, 2, 4, 7], &[1, 3, 5, 6], inviter)?;
    let won = play(&state, inviter, 8)??;
    assert!(won.board.iter().all(Option::is_some));
    assert_eq!(
        won.status,
        GameStatus::Won {
            winner_id: inviter.clone(),
            line: WinningLine::new([0, 4, 8]).ok_or("not a line")?,
        }
    );

    // X O X / X O O / O X _ : X fills the last cell without a line.
    let state = position(&cast, &[0, 2, 3, 7], &[1, 4, 5, 6], inviter)?;
    let drawn = play(&state, inviter, 8)??;
    assert_eq!(drawn.status, GameStatus::Drawn);
    assert_eq!(drawn.turn, *inviter);
    assert_eq!(drawn.timeout_at, TIMEOUT);
    Ok(())
}

#[test]
fn departure_and_timeout_conclude_only_active_games() -> TestResult {
    let [inviter, invitee, outsider] = cast()?;
    let state = TicTacToe.start(start(&inviter, &invitee)?);

    // Either player's departure abandons the game.
    for player in [&inviter, &invitee] {
        let abandoned = TicTacToe.conclude_for_departure(&state, player, MOVED);
        let mut expected = state.clone();
        expected.status = GameStatus::Abandoned {
            participant_id: player.clone(),
        };
        expected.updated_at = MOVED;
        assert_eq!(abandoned, expected);
    }
    // A participant who does not play cannot abandon it.
    assert_eq!(
        TicTacToe.conclude_for_departure(&state, &outsider, MOVED),
        state
    );

    // The game times out at its deadline and not before.
    assert_eq!(TicTacToe.conclude_for_timeout(&state, MOVED), state);
    let timed_out = TicTacToe.conclude_for_timeout(&state, TIMEOUT);
    assert_eq!(timed_out.status, GameStatus::TimedOut);
    assert_eq!(timed_out.updated_at, TIMEOUT);
    Ok(())
}

#[test]
fn a_concluded_game_never_changes() -> TestResult {
    let cast = cast()?;
    let [inviter, invitee, _] = &cast;
    let state = position(&cast, &[0, 1], &[3, 4], inviter)?;
    let won = play(&state, inviter, 2)??;

    for cell in 0..9 {
        for actor in [inviter, invitee] {
            assert_eq!(play(&won, actor, cell)?, Err(GameError::InactiveGame));
        }
    }
    assert_eq!(
        TicTacToe.conclude_for_departure(&won, invitee, NEXT_TIMEOUT),
        won
    );
    assert_eq!(TicTacToe.conclude_for_timeout(&won, NEXT_TIMEOUT), won);

    let abandoned = TicTacToe.conclude_for_departure(&state, invitee, MOVED);
    assert_eq!(
        TicTacToe.conclude_for_timeout(&abandoned, TIMEOUT),
        abandoned
    );
    assert_eq!(
        TicTacToe.conclude_for_departure(&abandoned, inviter, MOVED),
        abandoned
    );
    Ok(())
}

#[test]
fn a_game_instance_treats_a_passed_deadline_as_concluded() -> TestResult {
    let [inviter, invitee, _] = cast()?;
    let instance = GameInstance::start(GameKind::TicTacToe, start(&inviter, &invitee)?);
    let opening = GameMove::TicTacToe(move_to(4)?);
    let late = MoveTiming {
        moved_at: TIMEOUT,
        timeout_at: NEXT_TIMEOUT,
    };

    assert!(instance.is_player(&inviter) && instance.is_player(&invitee));
    assert_eq!(instance.timeout_at(), TIMEOUT);
    assert!(instance.is_active_at(MOVED));
    assert!(!instance.is_active_at(TIMEOUT));

    // A legal move at the deadline is refused before any rule is checked.
    assert_eq!(
        instance.apply_move(&inviter, &opening, late),
        Err(GameError::InactiveGame)
    );
    let GameInstance::TicTacToe(moved) = instance.apply_move(&inviter, &opening, TIMING)?;
    assert_eq!(moved.board[4], Some(Mark::X));

    // Departing before the deadline abandons; at the deadline it times out.
    let GameInstance::TicTacToe(abandoned) = instance.conclude_for_departure(&invitee, MOVED);
    assert_eq!(
        abandoned.status,
        GameStatus::Abandoned {
            participant_id: invitee.clone(),
        }
    );
    let GameInstance::TicTacToe(timed_out) = instance.conclude_for_departure(&invitee, TIMEOUT);
    assert_eq!(timed_out.status, GameStatus::TimedOut);
    let GameInstance::TicTacToe(swept) = instance.conclude_for_timeout(TIMEOUT);
    assert_eq!(swept, timed_out);
    Ok(())
}
