use std::sync::mpsc;

use chevron_core::protocol::{ClientMessage, ServerMessage};
use ewebsock::{WsEvent, WsMessage, WsReceiver, WsSender};

pub struct WasmNetInner {
    sender: WsSender,
    receiver: WsReceiver,
    pub to_send_rx: mpsc::Receiver<ClientMessage>,
    pub from_net_tx: mpsc::Sender<ServerMessage>,
    /// JoinLobby message held until WsEvent::Opened confirms the handshake is
    /// complete. Sending before OPEN yields "Still in CONNECTING state" errors.
    pending_join: Option<ClientMessage>,
}

pub fn connect(
    url: String,
    player_name: String,
) -> (mpsc::Sender<ClientMessage>, mpsc::Receiver<ServerMessage>) {
    let (to_net_tx, to_net_rx) = mpsc::channel::<ClientMessage>();
    let (from_net_tx, from_net_rx) = mpsc::channel::<ServerMessage>();

    match ewebsock::connect(&url, ewebsock::Options::default()) {
        Ok((sender, receiver)) => {
            WASM_NET.with(|cell| {
                *cell.borrow_mut() = Some(WasmNetInner {
                    sender,
                    receiver,
                    to_send_rx: to_net_rx,
                    from_net_tx: from_net_tx.clone(),
                    pending_join: Some(ClientMessage::JoinLobby { player_name }),
                });
            });
        }
        Err(e) => {
            let _ = from_net_tx.send(ServerMessage::Error {
                message: format!("WebSocket connect failed: {e}"),
            });
        }
    }

    (to_net_tx, from_net_rx)
}

pub fn poll() {
    WASM_NET.with(|cell| {
        let mut inner = cell.borrow_mut();
        let Some(net) = inner.as_mut() else { return };

        // Send any queued outgoing messages
        while let Ok(msg) = net.to_send_rx.try_recv() {
            if let Ok(bytes) = bincode::serde::encode_to_vec(&msg, bincode::config::standard()) {
                net.sender.send(WsMessage::Binary(bytes));
            }
        }

        // Receive incoming messages
        while let Some(event) = net.receiver.try_recv() {
            match event {
                WsEvent::Opened => {
                    // Handshake complete — now safe to send the deferred JoinLobby.
                    if let Some(msg) = net.pending_join.take() {
                        if let Ok(bytes) =
                            bincode::serde::encode_to_vec(&msg, bincode::config::standard())
                        {
                            net.sender.send(WsMessage::Binary(bytes));
                        }
                    }
                }
                WsEvent::Message(WsMessage::Binary(bytes)) => {
                    if let Ok((server_msg, _)) = bincode::serde::decode_from_slice::<
                        ServerMessage,
                        _,
                    >(
                        &bytes, bincode::config::standard()
                    ) {
                        let _ = net.from_net_tx.send(server_msg);
                    }
                }
                WsEvent::Closed | WsEvent::Error(_) => {
                    // Connection lost — will be detected by is_connected check
                }
                _ => {}
            }
        }
    });
}

pub fn disconnect() {
    WASM_NET.with(|cell| {
        *cell.borrow_mut() = None;
    });
}

thread_local! {
    static WASM_NET: std::cell::RefCell<Option<WasmNetInner>> = std::cell::RefCell::new(None);
}
