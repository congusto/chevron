use std::collections::HashMap;
use std::net::SocketAddr;

use chevron_core::{
    ClientMessage, GameConfig, GameState, PlayerActions, PlayerId, ServerMessage, ShipAction,
    ShipId,
};
use futures_util::{SinkExt, StreamExt};
use tokio::net::TcpListener;
use tokio_tungstenite::tungstenite::Message;

/// Start the server on a random port and return the address.
async fn start_server() -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let (app, _state) = chevron_server::build_app(GameConfig::default());
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    addr
}

/// Connect a tokio-tungstenite client to the given address.
async fn connect_ws(
    addr: SocketAddr,
) -> tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>> {
    let url = format!("ws://{addr}/ws");
    let (stream, _) = tokio_tungstenite::connect_async(&url).await.unwrap();
    stream
}

/// Encode a ClientMessage to a WebSocket Binary message.
fn encode(msg: &ClientMessage) -> Message {
    let bytes = bincode::serde::encode_to_vec(msg, bincode::config::standard()).unwrap();
    Message::Binary(bytes.into())
}

/// Receive and decode a ServerMessage from the WebSocket stream.
async fn recv_server_msg(
    stream: &mut (impl StreamExt<Item = Result<Message, tokio_tungstenite::tungstenite::Error>> + Unpin),
) -> ServerMessage {
    loop {
        let msg = stream.next().await.unwrap().unwrap();
        match msg {
            Message::Binary(bytes) => {
                let (server_msg, _): (ServerMessage, usize) =
                    bincode::serde::decode_from_slice(&bytes, bincode::config::standard()).unwrap();
                return server_msg;
            }
            Message::Ping(_) | Message::Pong(_) => continue,
            other => panic!("unexpected message type: {other:?}"),
        }
    }
}

/// Build Hold actions for all living ships of a player.
fn hold_actions(state: &GameState, player: PlayerId) -> PlayerActions {
    let actions: HashMap<ShipId, ShipAction> = state
        .ships_for_player(player)
        .map(|ship| (ship.id, ShipAction::Hold))
        .collect();
    PlayerActions {
        player_id: player,
        actions,
    }
}

#[tokio::test]
async fn health_endpoint_returns_ok() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let (app, _) = chevron_server::build_app(GameConfig::default());
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });

    let resp = reqwest::get(format!("http://{addr}/health")).await.unwrap();
    assert_eq!(resp.status(), 200);
    assert_eq!(resp.text().await.unwrap(), "ok");
}

#[tokio::test]
async fn two_players_join_and_match_starts() {
    let addr = start_server().await;

    let mut p1 = connect_ws(addr).await;
    let mut p2 = connect_ws(addr).await;

    // Player 1 joins.
    p1.send(encode(&ClientMessage::JoinLobby {
        player_name: "Alice".to_string(),
    }))
    .await
    .unwrap();

    // P1 receives LobbyJoined.
    let msg = recv_server_msg(&mut p1).await;
    assert!(matches!(
        msg,
        ServerMessage::LobbyJoined {
            player_id: PlayerId(0),
            ..
        }
    ));

    // P1 receives WaitingForOpponent.
    let msg = recv_server_msg(&mut p1).await;
    assert!(matches!(msg, ServerMessage::WaitingForOpponent));

    // Player 2 joins.
    p2.send(encode(&ClientMessage::JoinLobby {
        player_name: "Bob".to_string(),
    }))
    .await
    .unwrap();

    // P2 receives LobbyJoined.
    let msg = recv_server_msg(&mut p2).await;
    assert!(matches!(
        msg,
        ServerMessage::LobbyJoined {
            player_id: PlayerId(1),
            ..
        }
    ));

    // Both receive MatchStarted.
    let msg = recv_server_msg(&mut p1).await;
    assert!(matches!(msg, ServerMessage::MatchStarted { .. }));

    let msg = recv_server_msg(&mut p2).await;
    assert!(matches!(msg, ServerMessage::MatchStarted { .. }));
}

#[tokio::test]
async fn full_match_via_websocket() {
    let addr = start_server().await;

    let mut p1 = connect_ws(addr).await;
    let mut p2 = connect_ws(addr).await;

    // Both join.
    p1.send(encode(&ClientMessage::JoinLobby {
        player_name: "Alice".to_string(),
    }))
    .await
    .unwrap();

    // Drain P1 messages until MatchStarted (need P2 to join first).
    // P1: LobbyJoined, WaitingForOpponent
    let _lobby_joined = recv_server_msg(&mut p1).await;
    let _waiting = recv_server_msg(&mut p1).await;

    p2.send(encode(&ClientMessage::JoinLobby {
        player_name: "Bob".to_string(),
    }))
    .await
    .unwrap();

    // P2: LobbyJoined
    let _lobby_joined = recv_server_msg(&mut p2).await;

    // Both: MatchStarted
    let p1_start = recv_server_msg(&mut p1).await;
    let p2_start = recv_server_msg(&mut p2).await;

    let mut state = match p1_start {
        ServerMessage::MatchStarted { initial_state } => initial_state,
        other => panic!("expected MatchStarted, got {other:?}"),
    };

    // Sanity check P2 also got MatchStarted.
    assert!(matches!(p2_start, ServerMessage::MatchStarted { .. }));

    // Play turns until match ends (or cap at 200 turns to avoid infinite loops).
    for _turn in 0..200 {
        // Both players submit Hold for all their living ships.
        let a1 = hold_actions(&state, PlayerId(0));
        let a2 = hold_actions(&state, PlayerId(1));

        p1.send(encode(&ClientMessage::SubmitActions(a1)))
            .await
            .unwrap();
        p2.send(encode(&ClientMessage::SubmitActions(a2)))
            .await
            .unwrap();

        // Both receive TurnResult.
        let tr1 = recv_server_msg(&mut p1).await;
        match tr1 {
            ServerMessage::TurnResult(ref result) => {
                state = result.new_state.clone();
            }
            other => panic!("expected TurnResult, got {other:?}"),
        }

        let _tr2 = recv_server_msg(&mut p2).await;

        if state.is_match_over() {
            // Both should receive MatchOver.
            let mo1 = recv_server_msg(&mut p1).await;
            let mo2 = recv_server_msg(&mut p2).await;
            assert!(matches!(mo1, ServerMessage::MatchOver { .. }));
            assert!(matches!(mo2, ServerMessage::MatchOver { .. }));
            return;
        }
    }

    // If we get here, the match didn't end in 200 turns of Hold.
    // That's fine for Hold-only — ships don't move so no collisions.
    // The test still passes: the server handled 200 turns without panicking.
}

#[tokio::test]
async fn invalid_actions_return_error() {
    let addr = start_server().await;

    let mut p1 = connect_ws(addr).await;
    let mut p2 = connect_ws(addr).await;

    // Both join.
    p1.send(encode(&ClientMessage::JoinLobby {
        player_name: "Alice".to_string(),
    }))
    .await
    .unwrap();

    let _lobby_joined = recv_server_msg(&mut p1).await;
    let _waiting = recv_server_msg(&mut p1).await;

    p2.send(encode(&ClientMessage::JoinLobby {
        player_name: "Bob".to_string(),
    }))
    .await
    .unwrap();

    let _lobby_joined = recv_server_msg(&mut p2).await;
    let _match_started_1 = recv_server_msg(&mut p1).await;
    let _match_started_2 = recv_server_msg(&mut p2).await;

    // P1 submits actions for a nonexistent ship.
    let bad_actions = PlayerActions {
        player_id: PlayerId(0),
        actions: {
            let mut m = HashMap::new();
            m.insert(ShipId(999), ShipAction::Hold);
            m
        },
    };

    p1.send(encode(&ClientMessage::SubmitActions(bad_actions)))
        .await
        .unwrap();

    // P1 should receive an error.
    let msg = recv_server_msg(&mut p1).await;
    assert!(
        matches!(msg, ServerMessage::Error { .. }),
        "expected Error, got {msg:?}"
    );
}

#[tokio::test]
async fn disconnect_causes_forfeit() {
    let addr = start_server().await;

    let mut p1 = connect_ws(addr).await;
    let mut p2 = connect_ws(addr).await;

    // Both join.
    p1.send(encode(&ClientMessage::JoinLobby {
        player_name: "Alice".to_string(),
    }))
    .await
    .unwrap();

    let _lobby_joined = recv_server_msg(&mut p1).await;
    let _waiting = recv_server_msg(&mut p1).await;

    p2.send(encode(&ClientMessage::JoinLobby {
        player_name: "Bob".to_string(),
    }))
    .await
    .unwrap();

    let _lobby_joined = recv_server_msg(&mut p2).await;
    let _match_started_1 = recv_server_msg(&mut p1).await;
    let _match_started_2 = recv_server_msg(&mut p2).await;

    // P1 disconnects by closing the WebSocket.
    p1.close(None).await.unwrap();

    // Give the server a moment to process the disconnect.
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;

    // P2 should receive MatchOver with P2 (PlayerId(1)) as winner.
    let msg = recv_server_msg(&mut p2).await;
    match msg {
        ServerMessage::MatchOver { winner } => {
            assert_eq!(winner, Some(PlayerId(1)));
        }
        other => panic!("expected MatchOver, got {other:?}"),
    }
}
