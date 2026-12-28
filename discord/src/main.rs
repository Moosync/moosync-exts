use std::sync::Mutex;

use moosync_edk::{
    MoosyncResult,
    api::{
        self, PlayerEvents, register_user_preference, text_input_pref,
    },
    config,
    handler::register_extension,
    impl_default_traits, info,
    socket::SocketClient,
    types::{
        GetCurrentSongRequest, GetPlayerStateRequest, GetTimeRequest, PlayerState,
        PlayerStateChangedRequest, RegisterUserPreferenceRequest, SeekedRequest, Song,
        SongChangedRequest,
    },
};

mod cover_art;
mod ipc;
mod presence;

use ipc::{HandshakeRequest, HandshakeResponse, Operation, Sock};
use presence::{Activity, SetActivityRequest, build_activity};

const CLIENT_ID: &str = "867757838679670784";

struct DiscordRPC {
    sock: Mutex<Option<Sock>>,
}

impl DiscordRPC {
    pub fn new() -> Self {
        Self {
            sock: Mutex::new(None),
        }
    }

    fn connect_rpc(&self) -> MoosyncResult<()> {
        let mut sock_mutex = self.sock.lock().unwrap();
        if sock_mutex.is_some() {
            return Ok(());
        }

        let client = SocketClient::connect("/discord-ipc-0")?;
        info!("Connected to sock {}", client.sock_id);
        let sock = Sock::new(client);

        let handshake = sock
            .write(
                Operation::Handshake,
                HandshakeRequest {
                    v: 1,
                    client_id: CLIENT_ID.to_string(),
                },
            )
            .and_then(|_| sock.read_and_decode::<HandshakeResponse>())?;

        info!("Got res {:?}", handshake.data);
        if handshake.op != Operation::Close {
            *sock_mutex = Some(sock);
        }
        Ok(())
    }

    pub fn set_activity(
        &self,
        song: Option<Song>,
        state: PlayerState,
        start_time: u64,
    ) -> MoosyncResult<()> {
        self.connect_rpc()?;

        let mut sock_mutex = self.sock.lock().unwrap();
        if let Some(sock) = sock_mutex.as_ref() {
            let pid = config::get("pid")?
                .and_then(|p| p.parse::<u64>().ok())
                .unwrap_or(0);
            let activity = match song {
                Some(song) => build_activity(song, state, start_time),
                None => Activity::default(),
            };
            if let Err(err) = sock.request("SET_ACTIVITY", SetActivityRequest { pid, activity }) {
                *sock_mutex = None;
                return Err(err);
            }
        }
        Ok(())
    }

    fn update_presence(&self) -> MoosyncResult<()> {
        let current_song = api::get_current_song(GetCurrentSongRequest {})?.song;
        let player_state = api::get_player_state(GetPlayerStateRequest {})?.state();
        let time = api::get_time(GetTimeRequest {})?.time as u64;
        self.set_activity(current_song, player_state, time)
    }
}

impl PlayerEvents for DiscordRPC {
    fn song_changed(&self, _: SongChangedRequest) -> MoosyncResult<()> {
        self.update_presence()
    }

    fn seeked(&self, _: SeekedRequest) -> MoosyncResult<()> {
        self.update_presence()
    }

    fn player_state_changed(&self, _: PlayerStateChangedRequest) -> MoosyncResult<()> {
        self.update_presence()
    }
}

impl_default_traits!(
    DiscordRPC: Provider,
    PlayerProvider,
    DatabaseEvents,
    PreferenceEvents,
    ContextMenu,
    Accounts,
);

#[unsafe(no_mangle)]
pub extern "C" fn init() {
    info!("Initializing discord rpc");
    let extension = DiscordRPC::new();
    if let Err(e) = extension.set_activity(Some(Song::default()), PlayerState::Paused, 0) {
        info!("error connecting to rpc {e:?}");
    }
    register_extension(Box::new(extension)).unwrap();
    let _ = register_user_preference(RegisterUserPreferenceRequest {
        prefs: vec![text_input_pref(
            "imgbb_api_key",
            "ImgBB API Key",
            "Optional ImgBB API key for uploading local cover art (falls back to 24h Litterbox upload if empty)",
            None,
        )],
    });
    info!("Initialized discord rpc");
}

pub fn main() {}
