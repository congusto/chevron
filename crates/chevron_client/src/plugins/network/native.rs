use std::sync::mpsc;

use chevron_core::protocol::{ClientMessage, ServerMessage};
use tokio_tungstenite::tungstenite::Message;

pub fn connect(
    url: String,
    player_name: String,
) -> (mpsc::Sender<ClientMessage>, mpsc::Receiver<ServerMessage>) {
    let (to_net_tx, to_net_rx) = mpsc::channel::<ClientMessage>();
    let (from_net_tx, from_net_rx) = mpsc::channel::<ServerMessage>();

    std::thread::spawn(move || {
        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(async move {
            run_ws(url, player_name, to_net_rx, from_net_tx).await;
        });
    });

    (to_net_tx, from_net_rx)
}

async fn run_ws(
    url: String,
    player_name: String,
    to_net_rx: mpsc::Receiver<ClientMessage>,
    from_net_tx: mpsc::Sender<ServerMessage>,
) {
    use futures_util::{SinkExt, StreamExt};

    let ws_result = tokio_tungstenite::connect_async(&url).await;
    let (ws_stream, _response) = match ws_result {
        Ok(pair) => pair,
        Err(e) => {
            let _ = from_net_tx.send(ServerMessage::Error {
                message: format!("WebSocket connect failed: {e}"),
            });
            return;
        }
    };

    let (mut ws_sink, mut ws_read) = ws_stream.split();

    // Send JoinLobby immediately
    let join_msg = ClientMessage::JoinLobby { player_name };
    let bytes = match bincode::serde::encode_to_vec(&join_msg, bincode::config::standard()) {
        Ok(b) => b,
        Err(e) => {
            let _ = from_net_tx.send(ServerMessage::Error {
                message: format!("encode error: {e}"),
            });
            return;
        }
    };
    if ws_sink.send(Message::Binary(bytes.into())).await.is_err() {
        return;
    }

    // Bridge the std::sync::mpsc receiver to a tokio channel so we can select on it
    let (outgoing_tx, mut outgoing_rx) = tokio::sync::mpsc::channel::<ClientMessage>(32);
    std::thread::spawn(move || {
        while let Ok(msg) = to_net_rx.recv() {
            if outgoing_tx.blocking_send(msg).is_err() {
                break;
            }
        }
    });

    // Main loop: select between incoming WS messages and outgoing client messages
    loop {
        tokio::select! {
            ws_msg = ws_read.next() => {
                match ws_msg {
                    Some(Ok(Message::Binary(bytes))) => {
                        match bincode::serde::decode_from_slice::<ServerMessage, _>(
                            &bytes,
                            bincode::config::standard(),
                        ) {
                            Ok((server_msg, _)) => {
                                if from_net_tx.send(server_msg).is_err() {
                                    break;
                                }
                            }
                            Err(_) => continue,
                        }
                    }
                    Some(Ok(Message::Close(_))) | None => break,
                    Some(Err(_)) => break,
                    _ => continue,
                }
            }
            outgoing = outgoing_rx.recv() => {
                match outgoing {
                    Some(msg) => {
                        match bincode::serde::encode_to_vec(&msg, bincode::config::standard()) {
                            Ok(bytes) => {
                                if ws_sink.send(Message::Binary(bytes.into())).await.is_err() {
                                    break;
                                }
                            }
                            Err(_) => break,
                        }
                    }
                    None => break,
                }
            }
        }
    }
}
