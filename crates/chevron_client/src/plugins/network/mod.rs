#[cfg(not(target_arch = "wasm32"))]
mod native;

use std::sync::Mutex;

use bevy::prelude::*;

use chevron_core::protocol::{ClientMessage, ServerMessage};

pub struct NetworkPlugin;

impl Plugin for NetworkPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<NetworkChannel>()
            .add_systems(Update, poll_network);
    }
}

#[derive(Event)]
pub struct ServerMessageReceived(pub ServerMessage);

#[derive(Resource, Default)]
pub struct NetworkChannel {
    inner: Mutex<Option<NetworkChannelInner>>,
}

struct NetworkChannelInner {
    tx: std::sync::mpsc::Sender<ClientMessage>,
    rx: std::sync::mpsc::Receiver<ServerMessage>,
}

impl NetworkChannel {
    pub fn connect(&self, url: &str, player_name: &str) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let (tx, rx) = native::connect(url.to_string(), player_name.to_string());
            *self.inner.lock().unwrap() = Some(NetworkChannelInner { tx, rx });
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = (url, player_name);
            bevy::log::warn!("WASM networking not yet implemented");
        }
    }

    pub fn send(&self, msg: ClientMessage) {
        if let Some(inner) = self.inner.lock().unwrap().as_ref() {
            let _ = inner.tx.send(msg);
        }
    }

    pub fn is_connected(&self) -> bool {
        self.inner.lock().unwrap().is_some()
    }

    pub fn disconnect(&self) {
        *self.inner.lock().unwrap() = None;
    }
}

fn poll_network(channel: Res<NetworkChannel>, mut commands: Commands) {
    let mut guard = channel.inner.lock().unwrap();
    let Some(inner) = guard.as_ref() else {
        return;
    };
    let mut disconnected = false;
    loop {
        match inner.rx.try_recv() {
            Ok(msg) => {
                commands.trigger(ServerMessageReceived(msg));
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => break,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                disconnected = true;
                break;
            }
        }
    }
    if disconnected {
        *guard = None;
    }
}
