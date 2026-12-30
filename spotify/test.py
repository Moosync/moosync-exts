# pylint: disable=no-member,unused-import,too-many-locals,too-many-branches,too-many-nested-blocks,too-many-statements,protected-access,too-many-lines,too-many-arguments
import json
import os
import sys
import time
import pytest
from core.types.protos.extensions_pb2 import (
    BatchHttpRequest,
    BatchHttpResponse,
    CanPlayRequest,
    Error,
    ExtensionAccountDetail,
    ExtensionCommand,
    ExtensionCommandResponse,
    ExtensionProviderScope,
    GetCacheRequest,
    GetAnalyticsRequest,
    GetAnalyticsResponse,
    GetCacheResponse,
    GetListeningHistoryRequest,
    GetListeningHistoryResponse,
    GetNetworkStatusRequest,
    GetNetworkStatusResponse,
    GetPreferenceRequest,
    GetPreferenceResponse,
    GetProcessStatusRequest,
    GetProcessStatusResponse,
    GetSecureRequest,
    GetSecureResponse,
    GetTopArtistsRequest,
    GetTopArtistsResponse,
    HttpRequest,
    HttpResponse,
    HttpResult,
    KillProcessRequest,
    KillProcessResponse,
    LoadingEvent,
    MainCommand,
    MainCommandResponse,
    NotifyPlayerEventRequest,
    NotifyPlayerEventResponse,
    OauthCallbackRequest,
    PerformAccountLoginRequest,
    PlaybackDetailsRequestedRequest,
    PlayerEvent,
    PlayerLoadTrackRequest,
    PlayerLoadTrackResponse,
    PlayerPauseRequest,
    PlayerPauseResponse,
    PlayerPlayRequest,
    PlayerPlayResponse,
    PlayerQueueNextTrackRequest,
    PlayerQueueNextTrackResponse,
    PlayerSeekRequest,
    PlayerSeekResponse,
    PlayerSetVolumeRequest,
    PlayerSetVolumeResponse,
    PlayerStopRequest,
    PlayerStopResponse,
    PreferenceArgs,
    PreferenceChangedRequest,
    PreferenceChangedResponse,
    PreferenceData,
    ProcessEventRequest,
    ProcessOutput,
    RecommendationContext,
    RegisterOauthRequest,
    RegisterOauthResponse,
    RegisterUserPreferenceRequest,
    RegisterUserPreferenceResponse,
    RequestedAlbumSongsRequest,
    RequestedArtistSongsRequest,
    RequestedPlaylistSongsRequest,
    RequestedPlaylistsRequest,
    RequestedRecommendationsRequest,
    RequestedSearchResultRequest,
    RequestedSongFromIdRequest,
    SetAccountRequest,
    SetAccountResponse,
    SetCacheRequest,
    SetCacheResponse,
    SetSecureRequest,
    SetSecureResponse,
    SpawnProcessRequest,
    SpawnProcessResponse,
    WsClosed,
    WsConnectRequest,
    WsConnectResponse,
    WsEventRequest,
    WsSendRequest,
    WsSendResponse,
)
from core.types.protos.preferences_pb2 import (
    PreferenceItem,
    PreferenceOption,
    PreferenceType,
    PreferenceValue,
    StatusDot,
    StatusDotColor,
    StatusDotList,
)
from core.types.protos.songs_pb2 import (
    Album,
    AnalyticsQueryOptions,
    AnalyticsSortBy,
    Artist,
    ArtistAnalytics,
    InnerSong,
    ListeningHistoryEntry,
    Playlist,
    SearchResult,
    Song,
    SongAnalytics,
)
from google.protobuf.duration_pb2 import Duration
from google.protobuf.struct_pb2 import Struct, Value
from moounit import Moounit


def load_env() -> dict[str, str]:
    env_vars: dict[str, str] = {}
    candidates = [
        os.path.join(os.path.dirname(__file__), ".env"),
        os.path.join(
            os.environ.get("BUILD_WORKSPACE_DIRECTORY", ""), "spotify", ".env"
        ),
        ".env",
    ]
    for candidate in candidates:
        if candidate and os.path.isfile(candidate):
            with open(candidate, "r", encoding="utf-8") as f:
                for line in f:
                    line = line.strip()
                    if line and not line.startswith("#") and "=" in line:
                        k, v = line.split("=", 1)
                        env_vars[k.strip()] = v.strip().strip("'\"")
            break
    return env_vars


_ENV = load_env()
IS_RECORD_MODE = "--record" in sys.argv

if IS_RECORD_MODE:
    CLIENT_ID = _ENV.get("SPOTIFY_CLIENT_ID", os.environ.get("SPOTIFY_CLIENT_ID", ""))
    CLIENT_SECRET = _ENV.get(
        "SPOTIFY_CLIENT_SECRET", os.environ.get("SPOTIFY_CLIENT_SECRET", "")
    )
    ACCESS_TOKEN = _ENV.get(
        "SPOTIFY_ACCESS_TOKEN",
        os.environ.get("SPOTIFY_ACCESS_TOKEN", "dummy_spotify_access_token"),
    )
    REFRESH_TOKEN = _ENV.get(
        "SPOTIFY_REFRESH_TOKEN",
        os.environ.get("SPOTIFY_REFRESH_TOKEN", "dummy_spotify_refresh_token"),
    )
    SOLOIST_API_KEY = _ENV.get(
        "SPOTIFY_SOLOIST_API_KEY", os.environ.get("SPOTIFY_SOLOIST_API_KEY", "")
    )
else:
    CLIENT_ID = "dummy_spotify_client_id"
    CLIENT_SECRET = "dummy_spotify_client_secret"
    ACCESS_TOKEN = "dummy_spotify_access_token"
    REFRESH_TOKEN = "dummy_spotify_refresh_token"
    SOLOIST_API_KEY = "dummy_soloist_api_key"


def update_env_file(access_token: str, refresh_token: str):
    env_path = os.path.join(
        os.environ.get("BUILD_WORKSPACE_DIRECTORY", ""), "spotify", ".env"
    )
    if not os.path.exists(env_path):
        env_path = os.path.join(os.path.dirname(__file__), ".env")
    lines = []
    if os.path.exists(env_path):
        with open(env_path, "r", encoding="utf-8") as f:
            for line in f:
                if not (
                    line.startswith("SPOTIFY_ACCESS_TOKEN=")
                    or line.startswith("SPOTIFY_REFRESH_TOKEN=")
                ):
                    lines.append(line.rstrip("\n"))
    lines.append(f"SPOTIFY_ACCESS_TOKEN={access_token}")
    lines.append(f"SPOTIFY_REFRESH_TOKEN={refresh_token}")
    with open(env_path, "w", encoding="utf-8") as f:
        f.write("\n".join(lines) + "\n")


@pytest.fixture
def entry(moounit: Moounit):
    moounit.expect_command(
        MainCommand(
            get_secure=GetSecureRequest(data=PreferenceData(key="client_secret"))
        ),
        MainCommandResponse(get_secure=GetSecureResponse(data=PreferenceData())),
    )
    moounit.expect_command(
        MainCommand(get_secure=GetSecureRequest(data=PreferenceData(key="client_id"))),
        MainCommandResponse(get_secure=GetSecureResponse(data=PreferenceData())),
    )
    moounit.expect_command(
        MainCommand(get_secure=GetSecureRequest(data=PreferenceData(key="tokens"))),
        MainCommandResponse(get_secure=GetSecureResponse(data=PreferenceData())),
    )
    moounit.expect_command(
        MainCommand(
            get_preference=GetPreferenceRequest(
                data=PreferenceData(key="soloist_ws_port")
            )
        ),
        MainCommandResponse(
            get_preference=GetPreferenceResponse(data=PreferenceData())
        ),
    )
    moounit.expect_command(
        MainCommand(
            get_preference=GetPreferenceRequest(
                data=PreferenceData(key="soloist_audio_quality")
            )
        ),
        MainCommandResponse(
            get_preference=GetPreferenceResponse(data=PreferenceData())
        ),
        times=-1,
    )
    moounit.replay_ignore(
        MainCommand(register_user_preference=RegisterUserPreferenceRequest()),
        ignore_fields=["register_user_preference.prefs"],
    )
    moounit.expect_command(
        MainCommand(
            get_preference=GetPreferenceRequest(
                data=PreferenceData(key="client_secret")
            )
        ),
        MainCommandResponse(
            get_preference=GetPreferenceResponse(data=PreferenceData())
        ),
        times=-1,
    )
    moounit.expect_command(
        MainCommand(
            get_preference=GetPreferenceRequest(data=PreferenceData(key="client_id"))
        ),
        MainCommandResponse(
            get_preference=GetPreferenceResponse(data=PreferenceData())
        ),
        times=-1,
    )
    try:
        moounit.call_entry()
    except Exception as e:
        print(f"Failed to call entry: {e}")
        # Re-raise to fail the test and see logs
        raise e
    return moounit


@pytest.fixture
def configured_entry(moounit: Moounit):
    moounit.expect_command(
        MainCommand(
            get_secure=GetSecureRequest(data=PreferenceData(key="client_secret"))
        ),
        MainCommandResponse(
            get_secure=GetSecureResponse(
                data=PreferenceData(
                    key="client_secret",
                    value=Value(string_value=CLIENT_SECRET),
                )
            )
        ),
    )
    moounit.expect_command(
        MainCommand(get_secure=GetSecureRequest(data=PreferenceData(key="client_id"))),
        MainCommandResponse(
            get_secure=GetSecureResponse(
                data=PreferenceData(
                    key="client_id",
                    value=Value(string_value=CLIENT_ID),
                )
            )
        ),
    )
    moounit.expect_command(
        MainCommand(get_secure=GetSecureRequest(data=PreferenceData(key="tokens"))),
        MainCommandResponse(get_secure=GetSecureResponse(data=PreferenceData())),
    )
    moounit.expect_command(
        MainCommand(
            get_preference=GetPreferenceRequest(
                data=PreferenceData(key="soloist_ws_port")
            )
        ),
        MainCommandResponse(
            get_preference=GetPreferenceResponse(data=PreferenceData())
        ),
    )
    moounit.expect_command(
        MainCommand(
            get_preference=GetPreferenceRequest(
                data=PreferenceData(key="soloist_audio_quality")
            )
        ),
        MainCommandResponse(
            get_preference=GetPreferenceResponse(data=PreferenceData())
        ),
        times=-1,
    )
    moounit.replay_ignore(
        MainCommand(register_user_preference=RegisterUserPreferenceRequest()),
        ignore_fields=["register_user_preference.prefs"],
    )
    moounit.expect_command(
        MainCommand(
            get_preference=GetPreferenceRequest(
                data=PreferenceData(key="client_secret")
            )
        ),
        MainCommandResponse(
            get_preference=GetPreferenceResponse(data=PreferenceData())
        ),
        times=-1,
    )
    moounit.expect_command(
        MainCommand(
            get_preference=GetPreferenceRequest(data=PreferenceData(key="client_id"))
        ),
        MainCommandResponse(
            get_preference=GetPreferenceResponse(data=PreferenceData())
        ),
        times=-1,
    )
    try:
        moounit.call_entry()
    except Exception as e:
        print(f"Failed to call configured entry: {e}")
        raise e
    return moounit


@pytest.fixture
def authed_entry(moounit: Moounit, request: pytest.FixtureRequest):
    tokens_struct = Struct()
    tokens_struct["access_token"] = ACCESS_TOKEN
    tokens_struct["refresh_token"] = REFRESH_TOKEN
    tokens_struct["expires_in"] = 3600
    tokens_struct["expires_at"] = 0
    tokens_struct["scope"] = "user-read-private"

    moounit.replay_ignore(
        BatchHttpRequest(),
        ignore_fields=["requests.headers", "requests.body"],
    )
    moounit.replay_ignore(
        MainCommand(),
        ignore_fields=[
            "spawn_process.path",
            "spawn_process.env.SPOTIFY_SOLOIST_API_KEY",
            "register_user_preference.prefs.value",
        ],
    )
    moounit.replay_ignore(
        request=SetCacheRequest(),
        ignore_fields=["data", "ttl_seconds"],
    )

    moounit.expect_command(
        MainCommand(
            get_secure=GetSecureRequest(data=PreferenceData(key="client_secret"))
        ),
        MainCommandResponse(
            get_secure=GetSecureResponse(
                data=PreferenceData(
                    key="client_secret",
                    value=Value(string_value=CLIENT_SECRET),
                )
            )
        ),
    )
    moounit.expect_command(
        MainCommand(get_secure=GetSecureRequest(data=PreferenceData(key="client_id"))),
        MainCommandResponse(
            get_secure=GetSecureResponse(
                data=PreferenceData(
                    key="client_id",
                    value=Value(string_value=CLIENT_ID),
                )
            )
        ),
    )
    moounit.expect_command(
        MainCommand(get_secure=GetSecureRequest(data=PreferenceData(key="tokens"))),
        MainCommandResponse(
            get_secure=GetSecureResponse(
                data=PreferenceData(
                    key="tokens",
                    value=Value(struct_value=tokens_struct),
                )
            )
        ),
    )
    moounit.expect_command(
        MainCommand(
            get_preference=GetPreferenceRequest(
                data=PreferenceData(key="soloist_ws_port")
            )
        ),
        MainCommandResponse(
            get_preference=GetPreferenceResponse(
                data=PreferenceData(
                    key="soloist_ws_port",
                    value=Value(string_value="9090"),
                )
            )
        ),
    )
    moounit.expect_command(
        MainCommand(
            get_preference=GetPreferenceRequest(
                data=PreferenceData(key="soloist_audio_quality")
            )
        ),
        MainCommandResponse(
            get_preference=GetPreferenceResponse(data=PreferenceData())
        ),
        times=-1,
    )
    moounit.replay_ignore(
        MainCommand(register_user_preference=RegisterUserPreferenceRequest()),
        ignore_fields=["register_user_preference.prefs"],
    )
    if request.node.name in ("test_soloist_pairing", "test_soloist_playback"):
        moounit.expect_command(
            MainCommand(
                get_preference=GetPreferenceRequest(
                    data=PreferenceData(key="soloist_api_key")
                )
            ),
            MainCommandResponse(
                get_preference=GetPreferenceResponse(
                    data=PreferenceData(
                        key="soloist_api_key",
                        value=Value(string_value=SOLOIST_API_KEY),
                    )
                )
            ),
            times=-1,
        )
    if request.node.name == "test_soloist_playback":
        moounit.expect_command(
            MainCommand(get_process_status=GetProcessStatusRequest(process_id=1)),
            MainCommandResponse(
                get_process_status=GetProcessStatusResponse(is_running=True)
            ),
            times=-1,
        )
    elif request.node.name != "test_soloist_pairing":
        moounit.expect_command(
            MainCommand(
                get_preference=GetPreferenceRequest(
                    data=PreferenceData(key="soloist_api_key")
                )
            ),
            MainCommandResponse(
                get_preference=GetPreferenceResponse(
                    data=PreferenceData(
                        key="soloist_api_key",
                        value=Value(string_value=SOLOIST_API_KEY),
                    )
                )
            ),
            times=10,
        )
    moounit.expect_command(
        MainCommand(
            get_secure=GetSecureRequest(data=PreferenceData(key="soloist_api_key"))
        ),
        MainCommandResponse(get_secure=GetSecureResponse(data=PreferenceData())),
        times=-1,
    )
    soloist_url = "https://soloist-builds.spotifycdn.com/soloist_release_x86_64.tar.gz"
    if request.node.name not in ("test_soloist_pairing", "test_soloist_playback"):
        moounit.expect_command(
            MainCommand(
                batch_http_request=BatchHttpRequest(
                    requests=[HttpRequest(url=soloist_url, method="GET")]
                )
            ),
            MainCommandResponse(
                batch_http_request=BatchHttpResponse(
                    responses=[
                        HttpResult(response=HttpResponse(status_code=404, body=b""))
                    ]
                )
            ),
            times=-1,
        )
    moounit.expect_command(
        MainCommand(
            get_preference=GetPreferenceRequest(
                data=PreferenceData(key="client_secret")
            )
        ),
        MainCommandResponse(
            get_preference=GetPreferenceResponse(data=PreferenceData())
        ),
        times=-1,
    )
    moounit.expect_command(
        MainCommand(
            get_preference=GetPreferenceRequest(data=PreferenceData(key="client_id"))
        ),
        MainCommandResponse(
            get_preference=GetPreferenceResponse(data=PreferenceData())
        ),
        times=-1,
    )
    try:
        moounit.call_entry()
    except Exception as e:
        print(f"Failed to call authed entry: {e}")
        raise e
    return moounit


def test_get_provider_scopes(entry: Moounit):
    scopes = [s.scope for s in entry.manifest.scopes]
    assert len(scopes) == 10
    assert ExtensionProviderScope.PLAYBACK_DETAILS in scopes
    assert ExtensionProviderScope.PLAYER_DATA_EVENTS not in scopes
    assert ExtensionProviderScope.PLAYER_UI_EVENTS not in scopes


def test_can_play_non_spotify(entry: Moounit):
    ret = entry.send_command(
        ExtensionCommand(
            can_play=CanPlayRequest(
                src="https://www.youtube.com/watch?v=123",
                song=Song(song=InnerSong(id="youtube:123")),
            )
        )
    )
    assert ret.HasField("can_play")
    assert ret.can_play.can_play is False


def test_can_play_not_premium(entry: Moounit):
    ret = entry.send_command(
        ExtensionCommand(
            can_play=CanPlayRequest(
                src="app.moosync.spotify:4uLU6hMCjMI75M1A2tKUQC",
                song=Song(
                    song=InnerSong(id="app.moosync.spotify:4uLU6hMCjMI75M1A2tKUQC")
                ),
            )
        )
    )
    assert ret.HasField("can_play")
    assert ret.can_play.can_play is False


def test_search_cache_hit(entry: Moounit):
    cached_search_json = json.dumps(
        {
            "songs": [
                {
                    "song": {
                        "id": "spotify:cached_spotify_1",
                        "title": "Cached Spotify Song",
                        "type": 0,
                    },
                    "artists": [],
                    "genre": [],
                }
            ],
            "playlists": [],
            "artists": [],
            "albums": [],
        }
    ).encode("utf-8")
    entry.expect_command(
        command=MainCommand(get_cache=GetCacheRequest(key="search:electronic")),
        response=MainCommandResponse(
            get_cache=GetCacheResponse(data=cached_search_json)
        ),
    )

    ret = entry.send_command(
        ExtensionCommand(
            requested_search_result=RequestedSearchResultRequest(query="electronic")
        )
    )

    assert ret.HasField("requested_search_result")
    assert len(ret.requested_search_result.songs) == 1
    assert ret.requested_search_result.songs[0].song.title == "Cached Spotify Song"


def test_player_methods_unauthorized(entry: Moounit):
    entry.expect_command(
        MainCommand(
            get_secure=GetSecureRequest(data=PreferenceData(key="soloist_api_key"))
        ),
        MainCommandResponse(get_secure=GetSecureResponse(data=PreferenceData())),
    )
    entry.expect_command(
        MainCommand(
            get_preference=GetPreferenceRequest(
                data=PreferenceData(key="soloist_api_key")
            )
        ),
        MainCommandResponse(
            get_preference=GetPreferenceResponse(data=PreferenceData())
        ),
    )
    can_ret = entry.send_command(
        ExtensionCommand(
            can_play=CanPlayRequest(
                src="spotify:track:4uLU6hMCjMI75M1A2tKUQC",
                song=Song(
                    song=InnerSong(id="app.moosync.spotify:4uLU6hMCjMI75M1A2tKUQC")
                ),
            )
        )
    )
    assert can_ret.can_play.can_play is False

    with pytest.raises(Exception) as exc_info:
        entry.send_command(
            ExtensionCommand(
                player_load_track=PlayerLoadTrackRequest(
                    src="spotify:track:4uLU6hMCjMI75M1A2tKUQC",
                    song=Song(
                        song=InnerSong(id="app.moosync.spotify:4uLU6hMCjMI75M1A2tKUQC")
                    ),
                )
            )
        )
    assert "Spotify Premium is required" in str(exc_info.value)

    with pytest.raises(Exception) as exc_info:
        entry.send_command(ExtensionCommand(player_play=PlayerPlayRequest()))
    assert "Soloist WebSocket not connected" in str(exc_info.value)

    with pytest.raises(Exception) as exc_info:
        entry.send_command(ExtensionCommand(player_pause=PlayerPauseRequest()))
    assert "Soloist WebSocket not connected" in str(exc_info.value)

    with pytest.raises(Exception) as exc_info:
        entry.send_command(ExtensionCommand(player_stop=PlayerStopRequest()))
    assert "Soloist WebSocket not connected" in str(exc_info.value)

    with pytest.raises(Exception) as exc_info:
        entry.send_command(
            ExtensionCommand(
                player_seek=PlayerSeekRequest(position=Duration(seconds=15))
            )
        )
    assert "Soloist WebSocket not connected" in str(exc_info.value)

    with pytest.raises(Exception) as exc_info:
        entry.send_command(
            ExtensionCommand(player_set_volume=PlayerSetVolumeRequest(volume=50))
        )
    assert "Soloist WebSocket not connected" in str(exc_info.value)


def test_soloist_pairing(authed_entry: Moounit):
    can_ret1 = authed_entry.send_command(
        ExtensionCommand(
            can_play=CanPlayRequest(
                src="spotify:track:4uLU6hMCjMI75M1A2tKUQC",
                song=Song(
                    song=InnerSong(id="app.moosync.spotify:4uLU6hMCjMI75M1A2tKUQC")
                ),
            )
        )
    )
    assert can_ret1.HasField("can_play")
    assert can_ret1.can_play.can_play is False

    if authed_entry.recorder.record_mode:
        assert (
            authed_entry.process_manager.processes
        ), "Soloist pairing process was not spawned"
        print("\n" + "=" * 60, flush=True)
        print(">>> SOLOIST IS ACTIVE IN PAIRING MODE ('Moosync') <<<", flush=True)
        print(
            "Please open Spotify app on your phone/desktop and select "
            "'Moosync' in Connect devices to pair.",
            flush=True,
        )
        print("Waiting for Soloist pairing process to complete...", flush=True)
        print("=" * 60, flush=True)
        start_time = time.time()
        while time.time() - start_time < 300:
            time.sleep(1)
            if (
                hasattr(authed_entry, "process_manager")
                and authed_entry.process_manager
            ):
                running_procs = [
                    p
                    for p in authed_entry.process_manager.processes.values()
                    if p.poll() is None
                ]
                if not running_procs and authed_entry.process_manager.processes:
                    exit_codes = [
                        p.poll()
                        for p in authed_entry.process_manager.processes.values()
                    ]
                    print(
                        f">>> Soloist process finished with exit codes: {exit_codes}",
                        flush=True,
                    )
                    break
    else:
        data_dir = authed_entry._mapped_paths.get("/cache/soloist_data")
        if data_dir:
            os.makedirs(data_dir, exist_ok=True)
            with open(
                os.path.join(data_dir, "session.json"), "w", encoding="utf-8"
            ) as f:
                f.write("{}")

    # User paired soloist
    can_ret2 = authed_entry.send_command(
        ExtensionCommand(
            can_play=CanPlayRequest(
                src="spotify:track:4uLU6hMCjMI75M1A2tKUQC",
                song=Song(
                    song=InnerSong(id="app.moosync.spotify:4uLU6hMCjMI75M1A2tKUQC")
                ),
            )
        )
    )
    assert can_ret2.HasField("can_play")
    assert can_ret2.can_play.can_play is True


def test_login_flow(configured_entry: Moounit):
    ret = configured_entry.send_command(
        ExtensionCommand(
            perform_account_login=PerformAccountLoginRequest(login_status=True)
        )
    )
    assert ret.HasField("perform_account_login")
    login_url = ret.perform_account_login.url
    assert "https://accounts.spotify.com/authorize" in login_url
    assert "client_id=" in login_url
    assert "response_type=code" in login_url

    if configured_entry.recorder.record_mode:
        print("\n" + "=" * 60, flush=True)
        print(">>> SPOTIFY LOGIN URL <<<", flush=True)
        print(login_url, flush=True)
        print("=" * 60, flush=True)
        print(
            "Waiting for callback code or URL in 'spotify/.auth_code'...",
            flush=True,
        )

        code_file = os.path.join(
            os.environ.get("BUILD_WORKSPACE_DIRECTORY", ""), "spotify", ".auth_code"
        )
        if not os.path.exists(os.path.dirname(code_file)):
            code_file = os.path.join(os.path.dirname(__file__), ".auth_code")
        if os.path.exists(code_file):
            os.remove(code_file)

        start_time = time.time()
        code = None
        while time.time() - start_time < 600:
            if os.path.exists(code_file):
                with open(code_file, "r", encoding="utf-8") as f:
                    content = f.read().strip()
                if content:
                    code = content
                    break
            time.sleep(1)

        assert code is not None, "Timed out waiting for Spotify auth code"
        if os.path.exists(code_file):
            os.remove(code_file)

        if "code=" in code:
            code = code.split("code=")[1].split("&")[0]
        elif "&" in code:
            code = code.split("&")[0]

        cb_ret = configured_entry.send_command(
            ExtensionCommand(oauth_callback=OauthCallbackRequest(callback_uri=code))
        )
        assert cb_ret.HasField("oauth_callback")

        calls = configured_entry.recorder.recorded_test_calls.get(
            configured_entry.recorder.current_test_name, []
        )
        for call in calls:
            req = call.get("request", {})
            if "send_main_command" in req:
                cmd = req["send_main_command"]
                if "set_secure" in cmd:
                    data = cmd["set_secure"].get("data", {})
                    if data.get("key") == "tokens":
                        val = data.get("value", {})
                        acc = val.get("access_token")
                        ref = val.get("refresh_token")
                        if acc and ref:
                            update_env_file(acc, ref)
                            print(">>> Successfully saved tokens to .env!", flush=True)


def test_search(authed_entry: Moounit):
    ret = authed_entry.send_command(
        ExtensionCommand(
            requested_search_result=RequestedSearchResultRequest(
                query="Michael Jackson"
            )
        )
    )
    assert ret.HasField("requested_search_result")
    songs = ret.requested_search_result.songs
    assert len(songs) > 0
    assert songs[0].song.id.startswith("app.moosync.spotify:")


def test_playlists(authed_entry: Moounit):
    ret = authed_entry.send_command(
        ExtensionCommand(requested_playlists=RequestedPlaylistsRequest())
    )
    assert ret.HasField("requested_playlists")
    playlists = ret.requested_playlists.playlists
    assert len(playlists) > 0
    assert playlists[0].playlist_id.startswith("app.moosync.spotify:")


def test_playlist_songs(authed_entry: Moounit):
    pl_ret = authed_entry.send_command(
        ExtensionCommand(requested_playlists=RequestedPlaylistsRequest())
    )
    assert pl_ret.HasField("requested_playlists")
    assert len(pl_ret.requested_playlists.playlists) > 0
    playlist_id = pl_ret.requested_playlists.playlists[0].playlist_id

    ret = authed_entry.send_command(
        ExtensionCommand(
            requested_playlist_songs=RequestedPlaylistSongsRequest(id=playlist_id)
        )
    )
    assert ret.HasField("requested_playlist_songs")
    assert len(ret.requested_playlist_songs.songs) > 0
    assert (
        ret.requested_playlist_songs.songs[0].song.id
        == "app.moosync.spotify:spotify:track:0QMZuNKnGppi7KW9IAGHjC"
    )


def test_album_songs(authed_entry: Moounit):
    ret = authed_entry.send_command(
        ExtensionCommand(
            requested_album_songs=RequestedAlbumSongsRequest(
                album=Album(album_id="app.moosync.spotify:4aawyAB9vmqN3uQ7FjRGTy")
            )
        )
    )
    assert ret.HasField("requested_album_songs")
    songs = ret.requested_album_songs.songs
    assert len(songs) > 0
    assert songs[0].song.id.startswith("app.moosync.spotify:")


def test_artist_songs(authed_entry: Moounit):
    authed_entry.replay_ignore(
        request=SetCacheRequest(), ignore_fields=["data", "ttl_seconds"]
    )
    ret = authed_entry.send_command(
        ExtensionCommand(
            requested_artist_songs=RequestedArtistSongsRequest(
                artist=Artist(artist_id="app.moosync.spotify:06HL4z0CvFAxyc27GXpf02")
            )
        )
    )
    assert ret.HasField("requested_artist_songs")
    songs = ret.requested_artist_songs.songs
    assert len(songs) > 0
    assert songs[0].song.id.startswith("app.moosync.spotify:")
    for song in songs:
        assert any(
            "06HL4z0CvFAxyc27GXpf02" in (a.artist_id or "") for a in song.artists
        ), f"Track {song.song.title!r} missing requested artist"


def test_song_from_id(authed_entry: Moounit):
    ret = authed_entry.send_command(
        ExtensionCommand(
            requested_song_from_id=RequestedSongFromIdRequest(
                id="app.moosync.spotify:4uLU6hMCjMI75M1A2tKUQC"
            )
        )
    )
    assert ret.HasField("requested_song_from_id")
    assert ret.requested_song_from_id.song is not None
    assert (
        ret.requested_song_from_id.song.song.id
        == "app.moosync.spotify:spotify:track:4uLU6hMCjMI75M1A2tKUQC"
    )


def _stub_spotapi_unavailable(moounit: Moounit):
    moounit.expect_command(
        MainCommand(
            get_cache=GetCacheRequest(key="app.moosync.spotify.spotapi:web_session")
        ),
        MainCommandResponse(get_cache=GetCacheResponse()),
        times=-1,
    )
    moounit.expect_command(
        MainCommand(
            batch_http_request=BatchHttpRequest(
                requests=[HttpRequest(url="https://open.spotify.com/", method="GET")]
            )
        ),
        MainCommandResponse(
            batch_http_request=BatchHttpResponse(
                responses=[HttpResult(error="spotapi unavailable")]
            )
        ),
        times=-1,
    )


def test_recommendations(authed_entry: Moounit):
    authed_entry.replay_ignore(
        request=GetCacheRequest(),
        ignore_fields=["key"],
    )
    authed_entry.replay_ignore(
        request=SetCacheRequest(),
        ignore_fields=["key", "data", "ttl_seconds"],
    )
    authed_entry.expect_command(
        command=MainCommand(
            get_analytics=GetAnalyticsRequest(
                options=AnalyticsQueryOptions(
                    limit=15,
                    sort_by=AnalyticsSortBy.AFFINITY,
                    extension="app.moosync.spotify",
                    exclude_skipped=True,
                    exclude_dismissed=True,
                )
            )
        ),
        response=MainCommandResponse(get_analytics=GetAnalyticsResponse(songs=[])),
    )
    authed_entry.expect_command(
        command=MainCommand(
            get_listening_history=GetListeningHistoryRequest(
                options=AnalyticsQueryOptions(
                    limit=25,
                    exclude_skipped=True,
                    exclude_dismissed=True,
                )
            )
        ),
        response=MainCommandResponse(
            get_listening_history=GetListeningHistoryResponse(entries=[])
        ),
    )
    authed_entry.expect_command(
        command=MainCommand(
            get_analytics=GetAnalyticsRequest(
                options=AnalyticsQueryOptions(
                    limit=15,
                    sort_by=AnalyticsSortBy.AFFINITY,
                    exclude_skipped=True,
                    exclude_dismissed=True,
                )
            )
        ),
        response=MainCommandResponse(get_analytics=GetAnalyticsResponse(songs=[])),
    )
    authed_entry.expect_command(
        command=MainCommand(
            get_top_artists=GetTopArtistsRequest(
                options=AnalyticsQueryOptions(
                    limit=5,
                    sort_by=AnalyticsSortBy.AFFINITY,
                    exclude_skipped=True,
                    exclude_dismissed=True,
                )
            )
        ),
        response=MainCommandResponse(get_top_artists=GetTopArtistsResponse(artists=[])),
    )
    authed_entry.replay_ignore(
        request=SetCacheRequest(), ignore_fields=["data", "ttl_seconds"]
    )
    authed_entry.expect_command(
        MainCommand(
            set_cache=SetCacheRequest(
                key="app.moosync.spotify.recommendations:auth:explore"
            )
        ),
        MainCommandResponse(set_cache=SetCacheResponse(success=True)),
        times=1,
    )
    ret = authed_entry.send_command(
        ExtensionCommand(requested_recommendations=RequestedRecommendationsRequest())
    )
    assert ret.HasField("requested_recommendations")
    assert len(ret.requested_recommendations.songs) > 0


def test_soloist_playback(authed_entry: Moounit):
    can_ret = authed_entry.send_command(
        ExtensionCommand(
            can_play=CanPlayRequest(
                src="spotify:track:4uLU6hMCjMI75M1A2tKUQC",
                song=Song(
                    song=InnerSong(id="app.moosync.spotify:4uLU6hMCjMI75M1A2tKUQC")
                ),
            )
        )
    )
    assert can_ret.HasField("can_play")

    if not can_ret.can_play.can_play:
        if authed_entry.recorder.record_mode:
            print(
                "Please pair 'Moosync' in your Spotify app Connect devices...",
                flush=True,
            )
            start_time = time.time()
            while time.time() - start_time < 300:
                time.sleep(1)
                if (
                    hasattr(authed_entry, "process_manager")
                    and authed_entry.process_manager
                ):
                    running_procs = [
                        p
                        for p in authed_entry.process_manager.processes.values()
                        if p.poll() is None
                    ]
                    if not running_procs and authed_entry.process_manager.processes:
                        break
        else:
            data_dir = authed_entry._mapped_paths.get("/cache/soloist_data")
            if data_dir:
                os.makedirs(data_dir, exist_ok=True)
                with open(
                    os.path.join(data_dir, "session.json"), "w", encoding="utf-8"
                ) as f:
                    f.write("{}")

        can_ret2 = authed_entry.send_command(
            ExtensionCommand(
                can_play=CanPlayRequest(
                    src="spotify:track:4uLU6hMCjMI75M1A2tKUQC",
                    song=Song(
                        song=InnerSong(id="app.moosync.spotify:4uLU6hMCjMI75M1A2tKUQC")
                    ),
                )
            )
        )
        assert can_ret2.can_play.can_play is True

    load_ret = authed_entry.send_command(
        ExtensionCommand(
            player_load_track=PlayerLoadTrackRequest(
                src="spotify:track:4uLU6hMCjMI75M1A2tKUQC",
                song=Song(
                    song=InnerSong(id="app.moosync.spotify:4uLU6hMCjMI75M1A2tKUQC")
                ),
            )
        )
    )
    assert load_ret == ExtensionCommandResponse(
        player_load_track=PlayerLoadTrackResponse()
    )

    play_ret = authed_entry.send_command(
        ExtensionCommand(player_play=PlayerPlayRequest())
    )
    assert play_ret == ExtensionCommandResponse(player_play=PlayerPlayResponse())

    pause_ret = authed_entry.send_command(
        ExtensionCommand(player_pause=PlayerPauseRequest())
    )
    assert pause_ret == ExtensionCommandResponse(player_pause=PlayerPauseResponse())

    seek_ret = authed_entry.send_command(
        ExtensionCommand(player_seek=PlayerSeekRequest(position=Duration(seconds=30)))
    )
    assert seek_ret == ExtensionCommandResponse(player_seek=PlayerSeekResponse())

    vol_ret = authed_entry.send_command(
        ExtensionCommand(player_set_volume=PlayerSetVolumeRequest(volume=80))
    )
    assert vol_ret == ExtensionCommandResponse(
        player_set_volume=PlayerSetVolumeResponse()
    )

    load2_ret = authed_entry.send_command(
        ExtensionCommand(
            player_load_track=PlayerLoadTrackRequest(
                src="spotify:track:next_track_999",
                song=Song(song=InnerSong(id="app.moosync.spotify:next_track_999")),
            )
        )
    )
    assert load2_ret == ExtensionCommandResponse(
        player_load_track=PlayerLoadTrackResponse()
    )

    stop_ret = authed_entry.send_command(
        ExtensionCommand(player_stop=PlayerStopRequest())
    )
    assert stop_ret == ExtensionCommandResponse(player_stop=PlayerStopResponse())


def test_logout_clears_playlists(moounit: Moounit):
    tokens_struct = Struct()
    tokens_struct["access_token"] = ACCESS_TOKEN
    tokens_struct["refresh_token"] = REFRESH_TOKEN
    tokens_struct["expires_in"] = 3600
    tokens_struct["expires_at"] = 2500000000000
    tokens_struct["scope"] = "user-read-private"

    moounit.expect_command(
        MainCommand(
            get_secure=GetSecureRequest(data=PreferenceData(key="client_secret"))
        ),
        MainCommandResponse(
            get_secure=GetSecureResponse(
                data=PreferenceData(
                    key="client_secret", value=Value(string_value=CLIENT_SECRET)
                )
            )
        ),
        times=-1,
    )
    moounit.expect_command(
        MainCommand(get_secure=GetSecureRequest(data=PreferenceData(key="client_id"))),
        MainCommandResponse(
            get_secure=GetSecureResponse(
                data=PreferenceData(
                    key="client_id", value=Value(string_value=CLIENT_ID)
                )
            )
        ),
        times=-1,
    )
    moounit.expect_command(
        MainCommand(get_secure=GetSecureRequest(data=PreferenceData(key="tokens"))),
        MainCommandResponse(
            get_secure=GetSecureResponse(
                data=PreferenceData(
                    key="tokens", value=Value(struct_value=tokens_struct)
                )
            )
        ),
        times=-1,
    )
    moounit.expect_command(
        MainCommand(
            get_preference=GetPreferenceRequest(
                data=PreferenceData(key="soloist_ws_port")
            )
        ),
        MainCommandResponse(
            get_preference=GetPreferenceResponse(
                data=PreferenceData(
                    key="soloist_ws_port", value=Value(string_value="9090")
                )
            )
        ),
        times=-1,
    )
    moounit.expect_command(
        MainCommand(
            get_preference=GetPreferenceRequest(
                data=PreferenceData(key="soloist_audio_quality")
            )
        ),
        MainCommandResponse(
            get_preference=GetPreferenceResponse(data=PreferenceData())
        ),
        times=-1,
    )
    moounit.expect_command(
        MainCommand(
            get_preference=GetPreferenceRequest(
                data=PreferenceData(key="soloist_api_key")
            )
        ),
        MainCommandResponse(
            get_preference=GetPreferenceResponse(data=PreferenceData())
        ),
        times=-1,
    )
    moounit.expect_command(
        MainCommand(
            get_secure=GetSecureRequest(data=PreferenceData(key="soloist_api_key"))
        ),
        MainCommandResponse(get_secure=GetSecureResponse(data=PreferenceData())),
        times=-1,
    )
    moounit.expect_command(
        MainCommand(
            get_preference=GetPreferenceRequest(
                data=PreferenceData(key="client_secret")
            )
        ),
        MainCommandResponse(
            get_preference=GetPreferenceResponse(data=PreferenceData())
        ),
        times=-1,
    )
    moounit.expect_command(
        MainCommand(
            get_preference=GetPreferenceRequest(data=PreferenceData(key="client_id"))
        ),
        MainCommandResponse(
            get_preference=GetPreferenceResponse(data=PreferenceData())
        ),
        times=-1,
    )
    moounit.expect_command(
        MainCommand(
            batch_http_request=BatchHttpRequest(
                requests=[
                    HttpRequest(
                        url="https://api.spotify.com/v1/me/",
                        method="GET",
                        headers={"authorization": f"Bearer {ACCESS_TOKEN}"},
                    )
                ]
            )
        ),
        MainCommandResponse(
            batch_http_request=BatchHttpResponse(
                responses=[
                    HttpResult(
                        response=HttpResponse(
                            status_code=200,
                            body=json.dumps(
                                {
                                    "id": "u1",
                                    "display_name": "Test User",
                                    "product": "free",
                                    "type": "user",
                                    "uri": "spotify:user:u1",
                                    "href": "https://api.spotify.com/v1/users/u1",
                                    "external_urls": {
                                        "spotify": "https://open.spotify.com/user/u1"
                                    },
                                }
                            ).encode("utf-8"),
                        )
                    )
                ]
            )
        ),
        times=1,
    )
    moounit.expect_command(
        MainCommand(
            set_account=SetAccountRequest(
                account=ExtensionAccountDetail(
                    id="spotify",
                    package_name="app.moosync.spotify",
                    name="Spotify",
                    bg_color="#07C330",
                    logged_in=True,
                    username="Test User",
                )
            )
        ),
        MainCommandResponse(set_account=SetAccountResponse(success=True)),
        times=1,
    )
    moounit.expect_command(
        MainCommand(
            register_user_preference=RegisterUserPreferenceRequest(
                prefs=[
                    PreferenceItem(
                        id="soloist_status",
                        pref_type=PreferenceType.PREFERENCE_TYPE_STATUS_GROUP,
                        title="Soloist Status",
                        subtitle="Current state of the Spotify Soloist playback daemon",
                    )
                ]
            )
        ),
        MainCommandResponse(register_user_preference=RegisterUserPreferenceResponse()),
        times=-1,
    )
    moounit.expect_command(
        MainCommand(
            register_user_preference=RegisterUserPreferenceRequest(
                prefs=[
                    PreferenceItem(
                        id="soloist_status",
                        pref_type=PreferenceType.PREFERENCE_TYPE_STATUS_GROUP,
                        title="Soloist Status",
                        subtitle="Current state of the Spotify Soloist playback daemon",
                    ),
                    PreferenceItem(
                        pref_type=PreferenceType.PREFERENCE_TYPE_TEXT_INPUT_GROUP,
                        title="Client ID",
                        id="client_id",
                        subtitle="Client ID for Spotify",
                    ),
                    PreferenceItem(
                        pref_type=PreferenceType.PREFERENCE_TYPE_TEXT_INPUT_GROUP,
                        title="Client Secret",
                        id="client_secret",
                        subtitle="Client Secret for Spotify",
                    ),
                    PreferenceItem(
                        pref_type=PreferenceType.PREFERENCE_TYPE_TEXT_INPUT_GROUP,
                        title="Soloist API Key",
                        id="soloist_api_key",
                        subtitle="Spotify Soloist API Key for playback",
                    ),
                    PreferenceItem(
                        pref_type=PreferenceType.PREFERENCE_TYPE_TEXT_INPUT_GROUP,
                        title="Soloist WebSocket Port",
                        id="soloist_ws_port",
                        subtitle="WebSocket port for Spotify Soloist (default: 9090)",
                        value=PreferenceValue(string_value="9090"),
                        default=PreferenceValue(string_value="9090"),
                    ),
                    PreferenceItem(
                        pref_type=PreferenceType.PREFERENCE_TYPE_DROPDOWN_GROUP,
                        title="Soloist Audio Quality",
                        id="soloist_audio_quality",
                        subtitle=(
                            "Audio streaming quality for Spotify Soloist "
                            "(applied on next restart or track)"
                        ),
                        options=[
                            PreferenceOption(id="default", label="Default (Spotify)"),
                            PreferenceOption(id="normal", label="Normal (96 kbps)"),
                            PreferenceOption(id="high", label="High (160 kbps)"),
                            PreferenceOption(
                                id="very_high", label="Very High (320 kbps)"
                            ),
                            PreferenceOption(id="lossless", label="Lossless (FLAC)"),
                        ],
                        value=PreferenceValue(string_value="default"),
                        default=PreferenceValue(string_value="default"),
                    ),
                ]
            )
        ),
        MainCommandResponse(register_user_preference=RegisterUserPreferenceResponse()),
        times=-1,
    )
    moounit.expect_command(
        MainCommand(register_oauth=RegisterOauthRequest(url="spotifyoauthcallback")),
        MainCommandResponse(register_oauth=RegisterOauthResponse(success=True)),
        times=-1,
    )
    moounit.replay_ignore(
        MainCommand(),
        ignore_fields=["register_user_preference.prefs.value"],
    )
    moounit.call_entry()

    moounit.expect_command(
        MainCommand(set_secure=SetSecureRequest(data=PreferenceData(key="tokens"))),
        MainCommandResponse(set_secure=SetSecureResponse(success=True)),
        times=1,
    )
    moounit.expect_command(
        MainCommand(
            set_account=SetAccountRequest(
                account=ExtensionAccountDetail(
                    id="spotify",
                    package_name="app.moosync.spotify",
                    name="Spotify",
                    bg_color="#07C330",
                    logged_in=False,
                )
            )
        ),
        MainCommandResponse(set_account=SetAccountResponse(success=True)),
        times=1,
    )

    logout_ret = moounit.send_command(
        ExtensionCommand(
            perform_account_login=PerformAccountLoginRequest(login_status=False)
        )
    )
    assert logout_ret.HasField("perform_account_login")

    with pytest.raises(Exception) as exc_info:
        moounit.send_command(
            ExtensionCommand(requested_playlists=RequestedPlaylistsRequest())
        )
    assert "Not logged in" in str(exc_info.value)


def test_recommendations_from_history(authed_entry: Moounit):
    authed_entry.replay_ignore(request=GetCacheRequest(), ignore_fields=["key"])
    authed_entry.replay_ignore(
        request=SetCacheRequest(), ignore_fields=["key", "data", "ttl_seconds"]
    )
    _stub_spotapi_unavailable(authed_entry)
    history = [
        Song(
            song=InnerSong(
                id="app.moosync.spotify:4uLU6hMCjMI75M1A2tKUQC",
                title="Never Gonna Give You Up",
            ),
            artists=[Artist(artist_name="Rick Astley")],
        ),
        Song(
            song=InnerSong(
                id="app.moosync.spotify:0VjIjW4GlUZAMYd2vXMi3b",
                title="Blinding Lights",
            ),
            artists=[Artist(artist_name="The Weeknd")],
        ),
        Song(
            song=InnerSong(
                id="app.moosync.spotify:7qiZfU4dY1lWllzX7mPBI3",
                title="Shape of You",
            ),
            artists=[Artist(artist_name="Ed Sheeran")],
        ),
        Song(
            song=InnerSong(
                id="app.moosync.spotify:3n3Ppam7vgaVa1iaRUc9Lp",
                title="Mr. Brightside",
            ),
            artists=[Artist(artist_name="The Killers")],
        ),
        Song(
            song=InnerSong(
                id="local:track1",
                title="Bohemian Rhapsody",
            ),
            artists=[Artist(artist_name="Queen")],
        ),
        Song(
            song=InnerSong(
                id="app.moosync.spotify:1301WleyT98MSxVHPZCA6M",
                title="Smells Like Teen Spirit",
            ),
            artists=[Artist(artist_name="Nirvana")],
        ),
        Song(
            song=InnerSong(
                id="app.moosync.spotify:6habFhsOp2NvshLv26DqMb",
                title="Despacito",
            ),
            artists=[Artist(artist_name="Luis Fonsi")],
        ),
        Song(
            song=InnerSong(
                id="app.moosync.spotify:2takcwOaAZWiXQijPHIx7B",
                title="Time is Running Out",
            ),
            artists=[Artist(artist_name="Muse")],
        ),
        Song(
            song=InnerSong(
                id="app.moosync.spotify:3AJwUDP919kvQ9QcozQPxg",
                title="Yellow",
            ),
            artists=[Artist(artist_name="Coldplay")],
        ),
        Song(
            song=InnerSong(
                id="app.moosync.spotify:7GhIk7Il098yCjg4BQjzvb",
                title="Uptown Funk",
            ),
            artists=[Artist(artist_name="Mark Ronson")],
        ),
    ]
    ret = authed_entry.send_command(
        ExtensionCommand(
            requested_recommendations=RequestedRecommendationsRequest(
                related_songs=history
            )
        )
    )
    assert ret.HasField("requested_recommendations")
    songs = ret.requested_recommendations.songs
    assert len(songs) > 0
    history_ids = {
        "4uLU6hMCjMI75M1A2tKUQC",
        "0VjIjW4GlUZAMYd2vXMi3b",
        "7qiZfU4dY1lWllzX7mPBI3",
        "3n3Ppam7vgaVa1iaRUc9Lp",
        "1301WleyT98MSxVHPZCA6M",
        "6habFhsOp2NvshLv26DqMb",
        "2takcwOaAZWiXQijPHIx7B",
        "3AJwUDP919kvQ9QcozQPxg",
        "7GhIk7Il098yCjg4BQjzvb",
    }
    for s in songs:
        assert s.song.title
        assert not any(hid in s.song.id for hid in history_ids)


def test_recommendations_broken_network(authed_entry: Moounit):
    authed_entry.expect_command(
        MainCommand(
            get_cache=GetCacheRequest(key="app.moosync.spotify.spotapi:web_session")
        ),
        MainCommandResponse(get_cache=GetCacheResponse()),
        times=-1,
    )
    authed_entry.replay_ignore(request=BatchHttpRequest(), ignore_fields=["requests"])
    authed_entry.expect_command(
        MainCommand(batch_http_request=BatchHttpRequest()),
        MainCommandResponse(
            batch_http_request=BatchHttpResponse(
                responses=[HttpResult(error="network timeout")]
            )
        ),
        times=-1,
    )
    history = [
        Song(
            song=InnerSong(
                id="app.moosync.spotify:4uLU6hMCjMI75M1A2tKUQC",
                title="Never Gonna Give You Up",
            ),
            artists=[Artist(artist_name="Rick Astley")],
        )
    ]
    ret = authed_entry.send_command(
        ExtensionCommand(
            requested_recommendations=RequestedRecommendationsRequest(
                related_songs=history, refresh=True
            )
        )
    )
    assert ret.HasField("requested_recommendations")
    assert len(ret.requested_recommendations.songs) == 0


def test_search_broken_network(authed_entry: Moounit):
    authed_entry.expect_command(
        MainCommand(
            get_cache=GetCacheRequest(
                key="app.moosync.spotify.search:broken_network_query"
            )
        ),
        MainCommandResponse(get_cache=GetCacheResponse()),
        times=1,
    )
    authed_entry.expect_command(
        MainCommand(
            get_cache=GetCacheRequest(key="app.moosync.spotify.spotapi:web_session")
        ),
        MainCommandResponse(get_cache=GetCacheResponse()),
        times=-1,
    )
    authed_entry.replay_ignore(request=BatchHttpRequest(), ignore_fields=["requests"])
    authed_entry.expect_command(
        MainCommand(batch_http_request=BatchHttpRequest()),
        MainCommandResponse(
            batch_http_request=BatchHttpResponse(
                responses=[HttpResult(error="connection refused")]
            )
        ),
        times=-1,
    )
    ret = authed_entry.send_command(
        ExtensionCommand(
            requested_search_result=RequestedSearchResultRequest(
                query="broken_network_query"
            )
        )
    )
    assert ret.HasField("requested_search_result")
    assert len(ret.requested_search_result.songs) == 0


def _ignore_spotapi_dynamic_fields(moounit: Moounit):
    moounit.replay_ignore(
        request=BatchHttpRequest(),
        ignore_fields=["requests[0].url"],
        regex=r"totp=\d+&totpServer=\d+&totpVer=\d+|web-player\.[0-9a-f]+\.js",
    )
    moounit.replay_ignore(
        request=BatchHttpRequest(),
        ignore_fields=[
            "requests[0].headers.authorization",
            "requests[0].headers.client-token",
        ],
    )
    moounit.replay_ignore(
        request=SetCacheRequest(), ignore_fields=["data", "ttl_seconds"]
    )


def test_spotapi_unauthenticated_song_from_id(entry: Moounit):
    _ignore_spotapi_dynamic_fields(entry)
    ret = entry.send_command(
        ExtensionCommand(
            requested_song_from_id=RequestedSongFromIdRequest(
                id="app.moosync.spotify:4uLU6hMCjMI75M1A2tKUQC"
            )
        )
    )
    assert ret.HasField("requested_song_from_id")
    assert ret.requested_song_from_id.song.song.title == "Never Gonna Give You Up"


def test_spotapi_unauthenticated_album_songs(entry: Moounit):
    _ignore_spotapi_dynamic_fields(entry)
    ret = entry.send_command(
        ExtensionCommand(
            requested_album_songs=RequestedAlbumSongsRequest(
                album=Album(album_id="spotify:album:4C4LvbYS0pxXLW5sGD9EK5")
            )
        )
    )
    assert ret.HasField("requested_album_songs")
    assert len(ret.requested_album_songs.songs) > 0


def test_spotapi_unauthenticated_artist_songs(entry: Moounit):
    _ignore_spotapi_dynamic_fields(entry)
    ret = entry.send_command(
        ExtensionCommand(
            requested_artist_songs=RequestedArtistSongsRequest(
                artist=Artist(artist_id="spotify:artist:0gxyHStUsqpMadRV0Di1Qt")
            )
        )
    )
    assert ret.HasField("requested_artist_songs")
    assert len(ret.requested_artist_songs.songs) > 0


def test_spotapi_unauthenticated_playlist_songs(entry: Moounit):
    _ignore_spotapi_dynamic_fields(entry)
    ret = entry.send_command(
        ExtensionCommand(
            requested_playlist_songs=RequestedPlaylistSongsRequest(
                id="spotify:playlist:37i9dQZF1E8UJ1xRHXd2z2"
            )
        )
    )
    assert ret.HasField("requested_playlist_songs")
    assert len(ret.requested_playlist_songs.songs) > 0


def test_spotapi_unauthenticated_search(entry: Moounit):
    _ignore_spotapi_dynamic_fields(entry)
    ret = entry.send_command(
        ExtensionCommand(
            requested_search_result=RequestedSearchResultRequest(query="Rick Astley")
        )
    )
    assert ret.HasField("requested_search_result")
    assert len(ret.requested_search_result.songs) > 0


def test_unauthenticated_requested_playlists(entry: Moounit):
    with pytest.raises(Exception) as exc_info:
        entry.send_command(
            ExtensionCommand(requested_playlists=RequestedPlaylistsRequest())
        )
    assert "Not logged in" in str(exc_info.value)


def test_spotapi_unauthenticated_recommendations(entry: Moounit):
    _ignore_spotapi_dynamic_fields(entry)
    entry.replay_ignore(
        request=SetCacheRequest(), ignore_fields=["key", "data", "ttl_seconds"]
    )
    history = [
        Song(
            song=InnerSong(
                id="app.moosync.spotify:4uLU6hMCjMI75M1A2tKUQC",
                title="Never Gonna Give You Up",
            ),
            artists=[Artist(artist_name="Rick Astley")],
        )
    ]
    ret = entry.send_command(
        ExtensionCommand(
            requested_recommendations=RequestedRecommendationsRequest(
                related_songs=history, refresh=True
            )
        )
    )
    assert ret.HasField("requested_recommendations")
    assert len(ret.requested_recommendations.songs) > 0
    returned_ids = {s.song.id for s in ret.requested_recommendations.songs}
    assert "spotify:track:4uLU6hMCjMI75M1A2tKUQC" not in returned_ids


def test_official_api_failure_falls_back_to_spotapi(authed_entry: Moounit):
    authed_entry.replay_ignore(
        request=BatchHttpRequest(),
        ignore_fields=["requests[0].headers", "requests[0].body"],
    )
    # 1. SpotApi Pathfinder getTrack succeeds
    authed_entry.expect_command(
        MainCommand(
            batch_http_request=BatchHttpRequest(
                requests=[
                    HttpRequest(
                        url="https://api-partner.spotify.com/pathfinder/v2/query",
                        method="POST",
                    )
                ]
            )
        ),
        MainCommandResponse(
            batch_http_request=BatchHttpResponse(
                responses=[
                    HttpResult(
                        response=HttpResponse(
                            status_code=200,
                            body=json.dumps(
                                {
                                    "data": {
                                        "trackUnion": {
                                            "name": "Never Gonna Give You Up",
                                            "uri": "spotify:track:4uLU6hMCjMI75M1A2tKUQC",
                                            "duration": {"totalMilliseconds": 213573},
                                            "artists": {
                                                "items": [
                                                    {
                                                        "profile": {
                                                            "name": "Rick Astley"
                                                        },
                                                        "uri": (
                                                            "spotify:artist:"
                                                            "0gxyHStUsqpMadRV0Di1Qt"
                                                        ),
                                                    }
                                                ]
                                            },
                                        }
                                    }
                                }
                            ).encode("utf-8"),
                        )
                    )
                ]
            )
        ),
        times=1,
    )
    # 2. Official Web API / OAuth requests fail with 403
    authed_entry.expect_command(
        MainCommand(
            batch_http_request=BatchHttpRequest(
                requests=[
                    HttpRequest(
                        url="https://accounts.spotify.com/api/token",
                        method="POST",
                    )
                ]
            )
        ),
        MainCommandResponse(
            batch_http_request=BatchHttpResponse(
                responses=[
                    HttpResult(response=HttpResponse(status_code=403, body=b"{}"))
                ]
            )
        ),
        times=-1,
    )
    authed_entry.expect_command(
        MainCommand(
            batch_http_request=BatchHttpRequest(
                requests=[
                    HttpRequest(
                        url="https://api.spotify.com/v1/tracks/4uLU6hMCjMI75M1A2tKUQC",
                        method="GET",
                    )
                ]
            )
        ),
        MainCommandResponse(
            batch_http_request=BatchHttpResponse(
                responses=[
                    HttpResult(response=HttpResponse(status_code=403, body=b"{}"))
                ]
            )
        ),
        times=-1,
    )
    # 3. SpotApi reads cached web_session (far-future expiry so no open.spotify.com scrape needed)
    cached_session = json.dumps(
        {
            "access_token": "dummy_web_token",
            "client_id": "dummy_client_id",
            "client_token": "dummy_client_token",
            "expires_at_ms": 9999999999999,
            "hashes": {
                "getTrack": "e7b1bf4e95cb3d733d48b442f93006e9712fd504e8b88d7a82e6e3bac9306a6b"
            },
        }
    )
    authed_entry.expect_command(
        MainCommand(
            get_cache=GetCacheRequest(
                key="app.moosync.spotify.song:app.moosync.spotify:4uLU6hMCjMI75M1A2tKUQC"
            )
        ),
        MainCommandResponse(get_cache=GetCacheResponse()),
        times=1,
    )
    authed_entry.replay_ignore(request=SetCacheRequest(), ignore_fields=["data"])
    authed_entry.expect_command(
        MainCommand(
            set_cache=SetCacheRequest(
                key="app.moosync.spotify.song:app.moosync.spotify:4uLU6hMCjMI75M1A2tKUQC"
            )
        ),
        MainCommandResponse(set_cache=SetCacheResponse(success=True)),
        times=1,
    )
    authed_entry.expect_command(
        MainCommand(
            get_cache=GetCacheRequest(key="app.moosync.spotify.spotapi:web_session")
        ),
        MainCommandResponse(
            get_cache=GetCacheResponse(data=cached_session.encode("utf-8"))
        ),
        times=1,
    )

    ret = authed_entry.send_command(
        ExtensionCommand(
            requested_song_from_id=RequestedSongFromIdRequest(
                id="app.moosync.spotify:4uLU6hMCjMI75M1A2tKUQC"
            )
        )
    )
    assert ret.HasField("requested_song_from_id")
    assert ret.requested_song_from_id.song.song.title == "Never Gonna Give You Up"
    assert ret.requested_song_from_id.song.artists[0].artist_name == "Rick Astley"


def _setup_spotapi_fallback_mocks(
    authed_entry: Moounit,
    cache_key: str | None,
    spotapi_body: dict,
    hashes: dict[str, str] | None = None,
):
    spotapi_url = (
        "https://spclient.wg.spotify.com/playlistextender/extendp/"
        if "recommendedTracks" in spotapi_body
        else "https://api-partner.spotify.com/pathfinder/v2/query"
    )
    authed_entry.replay_ignore(
        request=BatchHttpRequest(),
        ignore_fields=["requests[0].headers", "requests[0].body"],
    )
    authed_entry.replay_ignore(
        request=BatchHttpRequest(),
        ignore_fields=["requests[0].url"],
        regex=r"api\.spotify\.com/.*",
    )
    # 1. SpotApi request succeeds
    authed_entry.expect_command(
        MainCommand(
            batch_http_request=BatchHttpRequest(
                requests=[HttpRequest(url=spotapi_url, method="POST")]
            )
        ),
        MainCommandResponse(
            batch_http_request=BatchHttpResponse(
                responses=[
                    HttpResult(
                        response=HttpResponse(
                            status_code=200,
                            body=json.dumps(spotapi_body).encode("utf-8"),
                        )
                    )
                ]
            )
        ),
        times=1,
    )
    # 2. Official Web API & OAuth requests fail with 403
    authed_entry.expect_command(
        MainCommand(
            batch_http_request=BatchHttpRequest(
                requests=[
                    HttpRequest(
                        url="https://accounts.spotify.com/api/token",
                        method="POST",
                    )
                ]
            )
        ),
        MainCommandResponse(
            batch_http_request=BatchHttpResponse(
                responses=[
                    HttpResult(response=HttpResponse(status_code=403, body=b"{}"))
                ]
            )
        ),
        times=-1,
    )
    authed_entry.expect_command(
        MainCommand(
            batch_http_request=BatchHttpRequest(
                requests=[HttpRequest(url="https://api.spotify.com/", method="GET")]
            )
        ),
        MainCommandResponse(
            batch_http_request=BatchHttpResponse(
                responses=[
                    HttpResult(response=HttpResponse(status_code=403, body=b"{}"))
                ]
            )
        ),
        times=-1,
    )
    if cache_key is not None:
        authed_entry.expect_command(
            MainCommand(get_cache=GetCacheRequest(key=cache_key)),
            MainCommandResponse(get_cache=GetCacheResponse()),
            times=1,
        )
        authed_entry.replay_ignore(
            request=SetCacheRequest(), ignore_fields=["data", "ttl_seconds"]
        )
        authed_entry.expect_command(
            MainCommand(set_cache=SetCacheRequest(key=cache_key)),
            MainCommandResponse(set_cache=SetCacheResponse(success=True)),
            times=1,
        )
    cached_session = json.dumps(
        {
            "access_token": "dummy_web_token",
            "client_id": "dummy_client_id",
            "client_token": "dummy_client_token",
            "expires_at_ms": 9999999999999,
            "hashes": hashes or {},
        }
    )
    authed_entry.expect_command(
        MainCommand(
            get_cache=GetCacheRequest(key="app.moosync.spotify.spotapi:web_session")
        ),
        MainCommandResponse(
            get_cache=GetCacheResponse(data=cached_session.encode("utf-8"))
        ),
        times=1,
    )


def _sample_pathfinder_track():
    return {
        "name": "Never Gonna Give You Up",
        "uri": "spotify:track:4uLU6hMCjMI75M1A2tKUQC",
        "duration": {"totalMilliseconds": 213573},
        "artists": {
            "items": [
                {
                    "profile": {"name": "Rick Astley"},
                    "uri": "spotify:artist:0gxyHStUsqpMadRV0Di1Qt",
                }
            ]
        },
    }


def test_album_songs_fallback_to_spotapi(authed_entry: Moounit):
    _setup_spotapi_fallback_mocks(
        authed_entry,
        cache_key="app.moosync.spotify.album_songs:4C4LvbYS0pxXLW5sGD9EK5:",
        spotapi_body={
            "data": {
                "albumUnion": {
                    "name": "Whenever You Need Somebody",
                    "uri": "spotify:album:4C4LvbYS0pxXLW5sGD9EK5",
                    "tracksV2": {"items": [{"track": _sample_pathfinder_track()}]},
                }
            }
        },
        hashes={
            "getAlbum": "0b6ce3511e1b02e4a40fa95440f992acbe85080eb308af9194322d708fc1914f"
        },
    )
    ret = authed_entry.send_command(
        ExtensionCommand(
            requested_album_songs=RequestedAlbumSongsRequest(
                album=Album(album_id="4C4LvbYS0pxXLW5sGD9EK5")
            )
        )
    )
    assert ret.HasField("requested_album_songs")
    assert len(ret.requested_album_songs.songs) == 1
    assert ret.requested_album_songs.songs[0].song.title == "Never Gonna Give You Up"


def test_playlist_songs_fallback_to_spotapi(authed_entry: Moounit):
    _setup_spotapi_fallback_mocks(
        authed_entry,
        cache_key="app.moosync.spotify.playlist_songs:37i9dQZF1E8UJ1xRHXd2z2:",
        spotapi_body={
            "data": {
                "playlistV2": {
                    "content": {
                        "items": [{"itemV2": {"data": _sample_pathfinder_track()}}]
                    }
                }
            }
        },
        hashes={
            "fetchPlaylistContents": (
                "21ea11a6ac75a5f3e01fd365d29c18e0a4a8b7dc09f89bbb5d73910190c6acaf"
            )
        },
    )
    ret = authed_entry.send_command(
        ExtensionCommand(
            requested_playlist_songs=RequestedPlaylistSongsRequest(
                id="37i9dQZF1E8UJ1xRHXd2z2"
            )
        )
    )
    assert ret.HasField("requested_playlist_songs")
    assert len(ret.requested_playlist_songs.songs) == 1
    assert ret.requested_playlist_songs.songs[0].song.title == "Never Gonna Give You Up"


def test_artist_songs_fallback_to_spotapi(authed_entry: Moounit):
    _setup_spotapi_fallback_mocks(
        authed_entry,
        cache_key="app.moosync.spotify.artist_songs:0gxyHStUsqpMadRV0Di1Qt:",
        spotapi_body={
            "data": {
                "artistUnion": {
                    "discography": {
                        "topTracks": {"items": [{"track": _sample_pathfinder_track()}]}
                    }
                }
            }
        },
        hashes={
            "queryArtistOverview": (
                "eafb1620d783ece118e72fbfede2b0064483e029d3c1aafafa1c2de0e25a89e7"
            )
        },
    )
    ret = authed_entry.send_command(
        ExtensionCommand(
            requested_artist_songs=RequestedArtistSongsRequest(
                artist=Artist(artist_id="0gxyHStUsqpMadRV0Di1Qt")
            )
        )
    )
    assert ret.HasField("requested_artist_songs")
    assert len(ret.requested_artist_songs.songs) == 1
    assert ret.requested_artist_songs.songs[0].song.title == "Never Gonna Give You Up"


def _setup_spotapi_artist_search_mocks(
    entry: Moounit,
    cache_key: str,
    artists: list[dict],
    overview_tracks: list[dict] | None = None,
):
    cached_session = json.dumps(
        {
            "access_token": "dummy_web_token",
            "client_id": "dummy_client_id",
            "client_token": "dummy_client_token",
            "expires_at_ms": 9999999999999,
            "hashes": {
                "searchDesktop": (
                    "49915d87d7d0e1a4c4b2390b3054f344c4452223007f02263f76c0df45a6085d"
                ),
                "queryArtistOverview": (
                    "eafb1620d783ece118e72fbfede2b0064483e029d3c1aafafa1c2de0e25a89e7"
                ),
            },
        }
    )
    entry.expect_command(
        MainCommand(get_cache=GetCacheRequest(key=cache_key)),
        MainCommandResponse(get_cache=GetCacheResponse()),
        times=1,
    )
    entry.expect_command(
        MainCommand(
            get_cache=GetCacheRequest(key="app.moosync.spotify.spotapi:web_session")
        ),
        MainCommandResponse(
            get_cache=GetCacheResponse(data=cached_session.encode("utf-8"))
        ),
        times=1,
    )
    entry.replay_ignore(request=BatchHttpRequest(), ignore_fields=["requests"])
    entry.expect_command(
        MainCommand(batch_http_request=BatchHttpRequest()),
        MainCommandResponse(
            batch_http_request=BatchHttpResponse(
                responses=[
                    HttpResult(
                        response=HttpResponse(
                            status_code=200,
                            body=json.dumps(
                                {
                                    "data": {
                                        "searchV2": {
                                            "artists": {
                                                "items": [{"data": a} for a in artists]
                                            }
                                        }
                                    }
                                }
                            ).encode("utf-8"),
                        )
                    )
                ]
            )
        ),
        times=1,
    )
    if overview_tracks is not None:
        entry.expect_command(
            MainCommand(batch_http_request=BatchHttpRequest()),
            MainCommandResponse(
                batch_http_request=BatchHttpResponse(
                    responses=[
                        HttpResult(
                            response=HttpResponse(
                                status_code=200,
                                body=json.dumps(
                                    {
                                        "data": {
                                            "artistUnion": {
                                                "discography": {
                                                    "topTracks": {
                                                        "items": [
                                                            {"track": t}
                                                            for t in overview_tracks
                                                        ]
                                                    }
                                                }
                                            }
                                        }
                                    }
                                ).encode("utf-8"),
                            )
                        )
                    ]
                )
            ),
            times=1,
        )
        entry.replay_ignore(
            request=SetCacheRequest(), ignore_fields=["data", "ttl_seconds"]
        )
        entry.expect_command(
            MainCommand(set_cache=SetCacheRequest(key=cache_key)),
            MainCommandResponse(set_cache=SetCacheResponse(success=True)),
            times=1,
        )


@pytest.fixture
def mocked_unauthed_entry(moounit: Moounit):
    moounit.replay_ignore(
        MainCommand(),
        ignore_fields=["register_user_preference.prefs.value"],
    )
    moounit.expect_command(
        MainCommand(
            get_secure=GetSecureRequest(data=PreferenceData(key="client_secret"))
        ),
        MainCommandResponse(get_secure=GetSecureResponse(data=PreferenceData())),
        times=-1,
    )
    moounit.expect_command(
        MainCommand(get_secure=GetSecureRequest(data=PreferenceData(key="client_id"))),
        MainCommandResponse(get_secure=GetSecureResponse(data=PreferenceData())),
        times=-1,
    )
    moounit.expect_command(
        MainCommand(get_secure=GetSecureRequest(data=PreferenceData(key="tokens"))),
        MainCommandResponse(get_secure=GetSecureResponse(data=PreferenceData())),
        times=-1,
    )
    moounit.expect_command(
        MainCommand(
            get_preference=GetPreferenceRequest(
                data=PreferenceData(key="soloist_ws_port")
            )
        ),
        MainCommandResponse(
            get_preference=GetPreferenceResponse(data=PreferenceData())
        ),
        times=-1,
    )
    moounit.expect_command(
        MainCommand(
            get_preference=GetPreferenceRequest(
                data=PreferenceData(key="soloist_audio_quality")
            )
        ),
        MainCommandResponse(
            get_preference=GetPreferenceResponse(data=PreferenceData())
        ),
        times=-1,
    )
    moounit.replay_ignore(
        MainCommand(register_user_preference=RegisterUserPreferenceRequest()),
        ignore_fields=["register_user_preference.prefs"],
    )
    moounit.expect_command(
        MainCommand(
            get_preference=GetPreferenceRequest(
                data=PreferenceData(key="client_secret")
            )
        ),
        MainCommandResponse(
            get_preference=GetPreferenceResponse(data=PreferenceData())
        ),
        times=-1,
    )
    moounit.expect_command(
        MainCommand(
            get_preference=GetPreferenceRequest(data=PreferenceData(key="client_id"))
        ),
        MainCommandResponse(
            get_preference=GetPreferenceResponse(data=PreferenceData())
        ),
        times=-1,
    )
    moounit.expect_command(
        MainCommand(
            set_account=SetAccountRequest(
                account=ExtensionAccountDetail(
                    id="spotify",
                    package_name="app.moosync.spotify",
                    name="Spotify",
                    bg_color="#07C330",
                )
            )
        ),
        MainCommandResponse(set_account=SetAccountResponse(success=True)),
        times=-1,
    )
    moounit.expect_command(
        MainCommand(
            register_user_preference=RegisterUserPreferenceRequest(
                prefs=[
                    PreferenceItem(
                        id="soloist_status",
                        pref_type=PreferenceType.PREFERENCE_TYPE_STATUS_GROUP,
                        title="Soloist Status",
                        subtitle="Current state of the Spotify Soloist playback daemon",
                    )
                ]
            )
        ),
        MainCommandResponse(register_user_preference=RegisterUserPreferenceResponse()),
        times=1,
    )
    moounit.expect_command(
        MainCommand(
            register_user_preference=RegisterUserPreferenceRequest(
                prefs=[
                    PreferenceItem(
                        id="soloist_status",
                        pref_type=PreferenceType.PREFERENCE_TYPE_STATUS_GROUP,
                        title="Soloist Status",
                        subtitle="Current state of the Spotify Soloist playback daemon",
                    ),
                    PreferenceItem(
                        pref_type=PreferenceType.PREFERENCE_TYPE_TEXT_INPUT_GROUP,
                        title="Client ID",
                        id="client_id",
                        subtitle="Client ID for Spotify",
                    ),
                    PreferenceItem(
                        pref_type=PreferenceType.PREFERENCE_TYPE_TEXT_INPUT_GROUP,
                        title="Client Secret",
                        id="client_secret",
                        subtitle="Client Secret for Spotify",
                    ),
                    PreferenceItem(
                        pref_type=PreferenceType.PREFERENCE_TYPE_TEXT_INPUT_GROUP,
                        title="Soloist API Key",
                        id="soloist_api_key",
                        subtitle="Spotify Soloist API Key for playback",
                    ),
                    PreferenceItem(
                        pref_type=PreferenceType.PREFERENCE_TYPE_TEXT_INPUT_GROUP,
                        title="Soloist WebSocket Port",
                        id="soloist_ws_port",
                        subtitle="WebSocket port for Spotify Soloist (default: 9090)",
                        value=PreferenceValue(string_value="9090"),
                        default=PreferenceValue(string_value="9090"),
                    ),
                ]
            )
        ),
        MainCommandResponse(register_user_preference=RegisterUserPreferenceResponse()),
        times=1,
    )
    moounit.expect_command(
        MainCommand(register_oauth=RegisterOauthRequest(url="spotifyoauthcallback")),
        MainCommandResponse(register_oauth=RegisterOauthResponse(success=True)),
        times=1,
    )
    moounit.call_entry()
    moounit.manager.local_expectations.clear()
    moounit.manager.session_expectations.clear()
    return moounit


def test_artist_songs_non_spotify_id_matches_exact_artist_name(
    mocked_unauthed_entry: Moounit,
):
    local_id = "550e8400-e29b-41d4-a716-446655440000"
    _setup_spotapi_artist_search_mocks(
        mocked_unauthed_entry,
        cache_key=f"app.moosync.spotify.artist_songs:{local_id}:",
        artists=[
            {
                "profile": {"name": "Rick Astley Tribute"},
                "uri": "spotify:artist:1111111111111111111111",
            },
            {
                "profile": {"name": "Rick Astley"},
                "uri": "spotify:artist:0gxyHStUsqpMadRV0Di1Qt",
            },
        ],
        overview_tracks=[_sample_pathfinder_track()],
    )
    try:
        ret = mocked_unauthed_entry.send_command(
            ExtensionCommand(
                requested_artist_songs=RequestedArtistSongsRequest(
                    artist=Artist(artist_id=local_id, artist_name="Rick Astley")
                )
            )
        )
    except Exception as exc:
        host_exc = mocked_unauthed_entry._host_exception
        raise AssertionError(f"host_exc={host_exc!r}; exc={exc!r}") from exc
    assert mocked_unauthed_entry._host_exception is None
    assert ret.HasField("requested_artist_songs")
    songs = ret.requested_artist_songs.songs
    assert len(songs) == 1
    assert any(
        "0gxyHStUsqpMadRV0Di1Qt" in (a.artist_id or "") for a in songs[0].artists
    )


def test_artist_songs_name_fallback_no_match_errors(mocked_unauthed_entry: Moounit):
    local_id = "550e8400-e29b-41d4-a716-446655440001"
    _setup_spotapi_artist_search_mocks(
        mocked_unauthed_entry,
        cache_key=f"app.moosync.spotify.artist_songs:{local_id}:",
        artists=[
            {
                "profile": {"name": "Completely Different Artist"},
                "uri": "spotify:artist:1111111111111111111111",
            },
        ],
    )
    with pytest.raises(Exception) as exc_info:
        mocked_unauthed_entry.send_command(
            ExtensionCommand(
                requested_artist_songs=RequestedArtistSongsRequest(
                    artist=Artist(artist_id=local_id, artist_name="Rick Astley")
                )
            )
        )
    assert mocked_unauthed_entry._host_exception is None
    assert "artist" in str(exc_info.value).lower()


def test_artist_songs_empty_id_uses_name_cache_key(mocked_unauthed_entry: Moounit):
    _setup_spotapi_artist_search_mocks(
        mocked_unauthed_entry,
        cache_key="app.moosync.spotify.artist_songs:name:rick astley:",
        artists=[
            {
                "profile": {"name": "Rick Astley"},
                "uri": "spotify:artist:0gxyHStUsqpMadRV0Di1Qt",
            },
        ],
        overview_tracks=[_sample_pathfinder_track()],
    )
    try:
        ret = mocked_unauthed_entry.send_command(
            ExtensionCommand(
                requested_artist_songs=RequestedArtistSongsRequest(
                    artist=Artist(artist_name="Rick Astley")
                )
            )
        )
    except Exception as exc:
        host_exc = mocked_unauthed_entry._host_exception
        raise AssertionError(f"host_exc={host_exc!r}; exc={exc!r}") from exc
    assert mocked_unauthed_entry._host_exception is None
    assert ret.HasField("requested_artist_songs")
    assert len(ret.requested_artist_songs.songs) == 1


def test_search_fallback_to_spotapi(authed_entry: Moounit):
    _setup_spotapi_fallback_mocks(
        authed_entry,
        cache_key="app.moosync.spotify.search:rick astley",
        spotapi_body={
            "data": {
                "searchV2": {
                    "tracksV2": {
                        "items": [{"item": {"data": _sample_pathfinder_track()}}]
                    }
                }
            }
        },
        hashes={"searchDesktop": "0" * 64},
    )
    ret = authed_entry.send_command(
        ExtensionCommand(
            requested_search_result=RequestedSearchResultRequest(query="Rick Astley")
        )
    )
    assert ret.HasField("requested_search_result")
    assert len(ret.requested_search_result.songs) == 1
    assert ret.requested_search_result.songs[0].song.title == "Never Gonna Give You Up"


def test_recommendations_fallback_to_spotapi(authed_entry: Moounit):
    _setup_spotapi_fallback_mocks(
        authed_entry,
        cache_key=None,
        spotapi_body={
            "recommendedTracks": [
                {
                    "id": "2Lz4iCypeUTy62CP3Xwk6i",
                    "originalId": "spotify:track:2Lz4iCypeUTy62CP3Xwk6i",
                    "name": "Stayin' Alive",
                    "artists": [{"id": "1LZEQNv7sE11VDY3SdxQeN", "name": "Bee Gees"}],
                }
            ]
        },
    )
    authed_entry.expect_command(
        MainCommand(
            get_cache=GetCacheRequest(
                key=(
                    "app.moosync.spotify.spotapi:radio:"
                    "spotify:track:4uLU6hMCjMI75M1A2tKUQC"
                )
            )
        ),
        MainCommandResponse(
            get_cache=GetCacheResponse(
                data=json.dumps("spotify:playlist:37i9dQZF1E8UJ1xRHXd2z2").encode(
                    "utf-8"
                )
            )
        ),
        times=1,
    )
    authed_entry.replay_ignore(request=SetCacheRequest(), ignore_fields=["data"])
    authed_entry.expect_command(
        MainCommand(
            set_cache=SetCacheRequest(
                key=(
                    "app.moosync.spotify.recommendations:auth:history:"
                    "app.moosync.spotify:4uLU6hMCjMI75M1A2tKUQC"
                ),
                ttl_seconds=1800,
            )
        ),
        MainCommandResponse(set_cache=SetCacheResponse(success=True)),
        times=1,
    )
    history = [
        Song(
            song=InnerSong(
                id="app.moosync.spotify:4uLU6hMCjMI75M1A2tKUQC",
                title="Never Gonna Give You Up",
            ),
            artists=[Artist(artist_name="Rick Astley")],
        )
    ]
    ret = authed_entry.send_command(
        ExtensionCommand(
            requested_recommendations=RequestedRecommendationsRequest(
                related_songs=history, refresh=True
            )
        )
    )
    assert ret.HasField("requested_recommendations")
    assert len(ret.requested_recommendations.songs) == 1
    assert ret.requested_recommendations.songs[0].song.title == "Stayin' Alive"


def test_song_from_id_cache_hit_skips_network(entry: Moounit):
    cached_song_json = json.dumps(
        {
            "song": {
                "id": "spotify:track:4uLU6hMCjMI75M1A2tKUQC",
                "title": "Cached Never Gonna Give You Up",
                "type": 0,
            },
            "artists": [
                {
                    "artist_name": "Rick Astley",
                    "artist_song_count": 0.0,
                }
            ],
            "genre": [],
        }
    ).encode("utf-8")
    entry.expect_command(
        MainCommand(
            get_cache=GetCacheRequest(
                key="app.moosync.spotify.song:app.moosync.spotify:4uLU6hMCjMI75M1A2tKUQC"
            )
        ),
        MainCommandResponse(get_cache=GetCacheResponse(data=cached_song_json)),
        times=1,
    )
    ret = entry.send_command(
        ExtensionCommand(
            requested_song_from_id=RequestedSongFromIdRequest(
                id="app.moosync.spotify:4uLU6hMCjMI75M1A2tKUQC"
            )
        )
    )
    assert ret.HasField("requested_song_from_id")
    assert (
        ret.requested_song_from_id.song.song.title == "Cached Never Gonna Give You Up"
    )


def test_recommendations_refresh_bypasses_cache(entry: Moounit):
    cached_session = json.dumps(
        {
            "access_token": "dummy_web_token",
            "client_id": "dummy_client_id",
            "client_token": "dummy_client_token",
            "expires_at_ms": 9999999999999,
            "hashes": {},
        }
    )
    entry.expect_command(
        MainCommand(
            get_cache=GetCacheRequest(key="app.moosync.spotify.spotapi:web_session")
        ),
        MainCommandResponse(
            get_cache=GetCacheResponse(data=cached_session.encode("utf-8"))
        ),
        times=1,
    )
    entry.expect_command(
        MainCommand(
            get_cache=GetCacheRequest(
                key=(
                    "app.moosync.spotify.spotapi:radio:"
                    "spotify:track:4uLU6hMCjMI75M1A2tKUQC"
                )
            )
        ),
        MainCommandResponse(
            get_cache=GetCacheResponse(
                data=json.dumps("spotify:playlist:37i9dQZF1E8UJ1xRHXd2z2").encode(
                    "utf-8"
                )
            )
        ),
        times=1,
    )
    entry.replay_ignore(request=BatchHttpRequest(), ignore_fields=["requests"])
    entry.expect_command(
        MainCommand(batch_http_request=BatchHttpRequest()),
        MainCommandResponse(
            batch_http_request=BatchHttpResponse(
                responses=[
                    HttpResult(
                        response=HttpResponse(
                            status_code=200,
                            body=json.dumps(
                                {
                                    "recommendedTracks": [
                                        {
                                            "id": "2Lz4iCypeUTy62CP3Xwk6i",
                                            "originalId": (
                                                "spotify:track:2Lz4iCypeUTy62CP3Xwk6i"
                                            ),
                                            "name": "Fresh Refreshed Track",
                                            "artists": [
                                                {
                                                    "id": "1LZEQNv7sE11VDY3SdxQeN",
                                                    "name": "Bee Gees",
                                                }
                                            ],
                                        }
                                    ]
                                }
                            ).encode("utf-8"),
                        )
                    )
                ]
            )
        ),
        times=1,
    )
    entry.replay_ignore(
        request=SetCacheRequest(), ignore_fields=["data", "ttl_seconds"]
    )
    entry.expect_command(
        MainCommand(
            set_cache=SetCacheRequest(
                key=(
                    "app.moosync.spotify.recommendations:anon:history:"
                    "app.moosync.spotify:4uLU6hMCjMI75M1A2tKUQC"
                )
            )
        ),
        MainCommandResponse(set_cache=SetCacheResponse(success=True)),
        times=1,
    )
    history = [
        Song(
            song=InnerSong(
                id="app.moosync.spotify:4uLU6hMCjMI75M1A2tKUQC",
                title="Never Gonna Give You Up",
            ),
            artists=[Artist(artist_name="Rick Astley")],
        )
    ]
    ret = entry.send_command(
        ExtensionCommand(
            requested_recommendations=RequestedRecommendationsRequest(
                related_songs=history, refresh=True
            )
        )
    )
    assert len(ret.requested_recommendations.songs) == 1
    assert ret.requested_recommendations.songs[0].song.title == "Fresh Refreshed Track"


def test_spotapi_album_songs_pagination(entry: Moounit):
    page_token = json.dumps(
        {
            "limit": 50,
            "offset": 50,
            "token": None,
            "is_first": False,
            "is_valid": True,
        }
    )
    cached_session = json.dumps(
        {
            "access_token": "dummy_web_token",
            "client_id": "dummy_client_id",
            "client_token": "dummy_client_token",
            "expires_at_ms": 9999999999999,
            "hashes": {
                "getAlbum": (
                    "0b6ce3511e1b02e4a40fa95440f992acbe85080eb308af9194322d708fc1914f"
                )
            },
        }
    )
    entry.expect_command(
        MainCommand(
            get_cache=GetCacheRequest(
                key=f"app.moosync.spotify.album_songs:4C4LvbYS0pxXLW5sGD9EK5:{page_token}"
            )
        ),
        MainCommandResponse(get_cache=GetCacheResponse()),
        times=1,
    )
    entry.expect_command(
        MainCommand(
            get_cache=GetCacheRequest(key="app.moosync.spotify.spotapi:web_session")
        ),
        MainCommandResponse(
            get_cache=GetCacheResponse(data=cached_session.encode("utf-8"))
        ),
        times=1,
    )
    entry.replay_ignore(
        request=BatchHttpRequest(), ignore_fields=["requests[0].headers"]
    )
    entry.expect_command(
        MainCommand(
            batch_http_request=BatchHttpRequest(
                requests=[
                    HttpRequest(
                        url="https://api-partner.spotify.com/pathfinder/v2/query",
                        method="POST",
                        body=json.dumps(
                            {
                                "variables": {
                                    "uri": "spotify:album:4C4LvbYS0pxXLW5sGD9EK5",
                                    "locale": "",
                                    "offset": 50,
                                    "limit": 50,
                                },
                                "operationName": "getAlbum",
                                "extensions": {
                                    "persistedQuery": {
                                        "version": 1,
                                        "sha256Hash": (
                                            "0b6ce3511e1b02e4a40fa95440f992ac"
                                            "be85080eb308af9194322d708fc1914f"
                                        ),
                                    }
                                },
                            },
                            separators=(",", ":"),
                        ).encode("utf-8"),
                    )
                ]
            )
        ),
        MainCommandResponse(
            batch_http_request=BatchHttpResponse(
                responses=[
                    HttpResult(
                        response=HttpResponse(
                            status_code=200,
                            body=json.dumps(
                                {
                                    "data": {
                                        "albumUnion": {
                                            "name": "Whenever You Need Somebody",
                                            "uri": "spotify:album:4C4LvbYS0pxXLW5sGD9EK5",
                                            "tracksV2": {
                                                "items": [
                                                    {
                                                        "track": _sample_pathfinder_track()
                                                    }
                                                ]
                                            },
                                        }
                                    }
                                }
                            ).encode("utf-8"),
                        )
                    )
                ]
            )
        ),
        times=1,
    )
    entry.replay_ignore(request=SetCacheRequest(), ignore_fields=["data"])
    entry.expect_command(
        MainCommand(
            set_cache=SetCacheRequest(
                key=f"app.moosync.spotify.album_songs:4C4LvbYS0pxXLW5sGD9EK5:{page_token}"
            )
        ),
        MainCommandResponse(set_cache=SetCacheResponse(success=True)),
        times=1,
    )
    ret = entry.send_command(
        ExtensionCommand(
            requested_album_songs=RequestedAlbumSongsRequest(
                album=Album(album_id="4C4LvbYS0pxXLW5sGD9EK5"),
                page_token=page_token,
            )
        )
    )
    assert len(ret.requested_album_songs.songs) == 1
    assert json.loads(ret.requested_album_songs.next_page_token)["offset"] == 100


def _sample_rspotify_track(track_id: str, name: str, artist_id: str, artist_name: str):
    return {
        "id": track_id,
        "name": name,
        "duration_ms": 213573,
        "disc_number": 1,
        "track_number": 1,
        "explicit": False,
        "is_local": False,
        "is_playable": True,
        "popularity": 80,
        "external_ids": {},
        "external_urls": {},
        "href": "",
        "preview_url": None,
        "type": "track",
        "uri": f"spotify:track:{track_id}",
        "available_markets": [],
        "artists": [
            {
                "id": artist_id,
                "name": artist_name,
                "external_urls": {},
                "href": "",
                "type": "artist",
                "uri": f"spotify:artist:{artist_id}",
            }
        ],
        "album": {
            "id": "4C4LvbYS0pxXLW5sGD9EK5",
            "name": "Sample Album",
            "album_type": "album",
            "artists": [],
            "available_markets": [],
            "external_urls": {},
            "href": "",
            "images": [],
            "is_playable": True,
            "release_date": "1987",
            "release_date_precision": "year",
            "total_tracks": 10,
            "type": "album",
            "uri": "spotify:album:4C4LvbYS0pxXLW5sGD9EK5",
        },
    }


def test_recommendations_empty_history(authed_entry: Moounit):
    authed_entry.expect_command(
        MainCommand(
            get_analytics=GetAnalyticsRequest(
                options=AnalyticsQueryOptions(
                    limit=15,
                    sort_by=AnalyticsSortBy.AFFINITY,
                    extension="app.moosync.spotify",
                    exclude_skipped=True,
                    exclude_dismissed=True,
                )
            )
        ),
        MainCommandResponse(get_analytics=GetAnalyticsResponse()),
        times=1,
    )
    authed_entry.expect_command(
        MainCommand(
            get_listening_history=GetListeningHistoryRequest(
                options=AnalyticsQueryOptions(
                    limit=25,
                    exclude_skipped=True,
                    exclude_dismissed=True,
                )
            )
        ),
        MainCommandResponse(get_listening_history=GetListeningHistoryResponse()),
        times=1,
    )
    authed_entry.expect_command(
        MainCommand(
            get_analytics=GetAnalyticsRequest(
                options=AnalyticsQueryOptions(
                    limit=15,
                    sort_by=AnalyticsSortBy.AFFINITY,
                    exclude_skipped=True,
                    exclude_dismissed=True,
                )
            )
        ),
        MainCommandResponse(get_analytics=GetAnalyticsResponse()),
        times=1,
    )
    authed_entry.expect_command(
        MainCommand(
            get_top_artists=GetTopArtistsRequest(
                options=AnalyticsQueryOptions(
                    limit=5,
                    sort_by=AnalyticsSortBy.AFFINITY,
                    exclude_skipped=True,
                    exclude_dismissed=True,
                )
            )
        ),
        MainCommandResponse(get_top_artists=GetTopArtistsResponse()),
        times=1,
    )
    authed_entry.replay_ignore(
        request=BatchHttpRequest(),
        ignore_fields=["requests[0].headers", "requests[0].body"],
    )
    authed_entry.replay_ignore(
        request=BatchHttpRequest(),
        ignore_fields=["requests[0].url"],
        regex=r"api\.spotify\.com/.*",
    )
    authed_entry.expect_command(
        MainCommand(
            batch_http_request=BatchHttpRequest(
                requests=[HttpRequest(url="https://api.spotify.com/", method="GET")]
            )
        ),
        MainCommandResponse(
            batch_http_request=BatchHttpResponse(
                responses=[
                    HttpResult(
                        response=HttpResponse(
                            status_code=200,
                            body=json.dumps(
                                {
                                    "items": [
                                        _sample_rspotify_track(
                                            "4uLU6hMCjMI75M1A2tKUQC",
                                            "Never Gonna Give You Up",
                                            "0gxyHStUsqpMadRV0Di1Qt",
                                            "Rick Astley",
                                        )
                                    ],
                                    "href": "",
                                    "limit": 20,
                                    "next": None,
                                    "offset": 0,
                                    "previous": None,
                                    "total": 1,
                                }
                            ).encode("utf-8"),
                        )
                    )
                ]
            )
        ),
        times=1,
    )
    authed_entry.replay_ignore(
        request=SetCacheRequest(), ignore_fields=["data", "ttl_seconds"]
    )
    authed_entry.expect_command(
        MainCommand(
            set_cache=SetCacheRequest(
                key="app.moosync.spotify.recommendations:auth:explore"
            )
        ),
        MainCommandResponse(set_cache=SetCacheResponse(success=True)),
        times=1,
    )
    ret = authed_entry.send_command(
        ExtensionCommand(
            requested_recommendations=RequestedRecommendationsRequest(
                related_songs=[], refresh=True
            )
        )
    )
    assert len(ret.requested_recommendations.songs) == 1
    assert (
        ret.requested_recommendations.songs[0].song.title == "Never Gonna Give You Up"
    )


def test_recommendations_local_seed_without_artist(authed_entry: Moounit):
    _stub_spotapi_unavailable(authed_entry)
    authed_entry.replay_ignore(
        request=BatchHttpRequest(),
        ignore_fields=["requests[0].headers", "requests[0].body"],
    )
    authed_entry.replay_ignore(
        request=BatchHttpRequest(),
        ignore_fields=["requests[0].url"],
        regex=r"api\.spotify\.com/.*",
    )
    # 1. Track search for "Bohemian Rhapsody" resolves Queen artist ID
    authed_entry.expect_command(
        MainCommand(
            batch_http_request=BatchHttpRequest(
                requests=[HttpRequest(url="https://api.spotify.com/", method="GET")]
            )
        ),
        MainCommandResponse(
            batch_http_request=BatchHttpResponse(
                responses=[
                    HttpResult(
                        response=HttpResponse(
                            status_code=200,
                            body=json.dumps(
                                {
                                    "tracks": {
                                        "href": "",
                                        "items": [
                                            _sample_rspotify_track(
                                                "7tFiyTwD0nx5a1eklYtX2J",
                                                "Bohemian Rhapsody",
                                                "1dfeR4HaWDbWqFHLkxsg1d",
                                                "Queen",
                                            )
                                        ],
                                        "limit": 3,
                                        "next": None,
                                        "offset": 0,
                                        "previous": None,
                                        "total": 1,
                                    }
                                }
                            ).encode("utf-8"),
                        )
                    )
                ]
            )
        ),
        times=1,
    )
    # 2. artist_top_tracks for Queen returns a different track
    authed_entry.expect_command(
        MainCommand(
            batch_http_request=BatchHttpRequest(
                requests=[HttpRequest(url="https://api.spotify.com/", method="GET")]
            )
        ),
        MainCommandResponse(
            batch_http_request=BatchHttpResponse(
                responses=[
                    HttpResult(
                        response=HttpResponse(
                            status_code=200,
                            body=json.dumps(
                                {
                                    "tracks": [
                                        _sample_rspotify_track(
                                            "5T8EDUDqKcs6OSOwEsfqG7",
                                            "Don't Stop Me Now",
                                            "1dfeR4HaWDbWqFHLkxsg1d",
                                            "Queen",
                                        )
                                    ]
                                }
                            ).encode("utf-8"),
                        )
                    )
                ]
            )
        ),
        times=1,
    )
    authed_entry.replay_ignore(
        request=SetCacheRequest(), ignore_fields=["data", "ttl_seconds"]
    )
    authed_entry.expect_command(
        MainCommand(
            set_cache=SetCacheRequest(
                key="app.moosync.spotify.recommendations:auth:history:local:bohemian"
            )
        ),
        MainCommandResponse(set_cache=SetCacheResponse(success=True)),
        times=1,
    )
    history = [
        Song(
            song=InnerSong(id="local:bohemian", title="Bohemian Rhapsody"),
            artists=[],
        )
    ]
    ret = authed_entry.send_command(
        ExtensionCommand(
            requested_recommendations=RequestedRecommendationsRequest(
                related_songs=history, refresh=True
            )
        )
    )
    assert len(ret.requested_recommendations.songs) == 1
    assert ret.requested_recommendations.songs[0].song.title == "Don't Stop Me Now"


def test_spotapi_401_refreshes_session_and_retries(entry: Moounit):
    stale_session = json.dumps(
        {
            "access_token": "stale_token",
            "client_id": "stale_client",
            "client_token": "stale_ct",
            "expires_at_ms": 9999999999999,
            "hashes": {
                "getTrack": (
                    "e7b1bf4e95cb3d733d48b442f93006e9712fd504e8b88d7a82e6e3bac9306a6b"
                )
            },
        }
    )
    entry.expect_command(
        MainCommand(
            get_cache=GetCacheRequest(
                key="app.moosync.spotify.song:app.moosync.spotify:4uLU6hMCjMI75M1A2tKUQC"
            )
        ),
        MainCommandResponse(get_cache=GetCacheResponse()),
        times=1,
    )
    # First get_cache returns stale session; after 401 + clear_session(), second get_cache misses
    entry.expect_command(
        MainCommand(
            get_cache=GetCacheRequest(key="app.moosync.spotify.spotapi:web_session")
        ),
        MainCommandResponse(
            get_cache=GetCacheResponse(data=stale_session.encode("utf-8"))
        ),
        times=1,
    )
    entry.expect_command(
        MainCommand(
            get_cache=GetCacheRequest(key="app.moosync.spotify.spotapi:web_session")
        ),
        MainCommandResponse(get_cache=GetCacheResponse()),
        times=1,
    )
    entry.replay_ignore(request=BatchHttpRequest(), ignore_fields=["requests"])
    # 1. Pathfinder with stale token -> 401
    entry.expect_command(
        MainCommand(batch_http_request=BatchHttpRequest()),
        MainCommandResponse(
            batch_http_request=BatchHttpResponse(
                responses=[
                    HttpResult(response=HttpResponse(status_code=401, body=b"{}"))
                ]
            )
        ),
        times=1,
    )
    # 2. open.spotify.com HTML
    entry.expect_command(
        MainCommand(batch_http_request=BatchHttpRequest()),
        MainCommandResponse(
            batch_http_request=BatchHttpResponse(
                responses=[
                    HttpResult(
                        response=HttpResponse(
                            status_code=200,
                            body=(
                                b'<script src="https://open.spotifycdn.com/cdn/build/'
                                b'web-player/web-player.deadbeef.js"></script>'
                            ),
                        )
                    )
                ]
            )
        ),
        times=1,
    )
    # 3. web-player JS bundle
    entry.expect_command(
        MainCommand(batch_http_request=BatchHttpRequest()),
        MainCommandResponse(
            batch_http_request=BatchHttpResponse(
                responses=[
                    HttpResult(
                        response=HttpResponse(
                            status_code=200,
                            body=(
                                b'{secret:"abc",version:61}'
                                b'("getTrack","query",'
                                b'"e7b1bf4e95cb3d733d48b442f93006e9'
                                b'712fd504e8b88d7a82e6e3bac9306a6b")'
                            ),
                        )
                    )
                ]
            )
        ),
        times=1,
    )
    # 4. open.spotify.com/api/token
    entry.expect_command(
        MainCommand(batch_http_request=BatchHttpRequest()),
        MainCommandResponse(
            batch_http_request=BatchHttpResponse(
                responses=[
                    HttpResult(
                        response=HttpResponse(
                            status_code=200,
                            body=json.dumps(
                                {
                                    "accessToken": "fresh_token",
                                    "clientId": "fresh_client",
                                    "accessTokenExpirationTimestampMs": 9999999999999,
                                }
                            ).encode("utf-8"),
                        )
                    )
                ]
            )
        ),
        times=1,
    )
    # 5. clienttoken
    entry.expect_command(
        MainCommand(batch_http_request=BatchHttpRequest()),
        MainCommandResponse(
            batch_http_request=BatchHttpResponse(
                responses=[
                    HttpResult(
                        response=HttpResponse(
                            status_code=200,
                            body=json.dumps(
                                {"granted_token": {"token": "fresh_ct"}}
                            ).encode("utf-8"),
                        )
                    )
                ]
            )
        ),
        times=1,
    )
    # 6. Retry Pathfinder getTrack -> 200 OK
    entry.expect_command(
        MainCommand(batch_http_request=BatchHttpRequest()),
        MainCommandResponse(
            batch_http_request=BatchHttpResponse(
                responses=[
                    HttpResult(
                        response=HttpResponse(
                            status_code=200,
                            body=json.dumps(
                                {"data": {"trackUnion": _sample_pathfinder_track()}}
                            ).encode("utf-8"),
                        )
                    )
                ]
            )
        ),
        times=1,
    )
    entry.replay_ignore(
        request=SetCacheRequest(), ignore_fields=["data", "ttl_seconds"]
    )
    entry.expect_command(
        MainCommand(
            set_cache=SetCacheRequest(key="app.moosync.spotify.spotapi:web_session")
        ),
        MainCommandResponse(set_cache=SetCacheResponse(success=True)),
        times=1,
    )
    entry.expect_command(
        MainCommand(
            set_cache=SetCacheRequest(
                key="app.moosync.spotify.song:app.moosync.spotify:4uLU6hMCjMI75M1A2tKUQC"
            )
        ),
        MainCommandResponse(set_cache=SetCacheResponse(success=True)),
        times=1,
    )
    ret = entry.send_command(
        ExtensionCommand(
            requested_song_from_id=RequestedSongFromIdRequest(
                id="app.moosync.spotify:4uLU6hMCjMI75M1A2tKUQC"
            )
        )
    )
    assert ret.requested_song_from_id.song.song.title == "Never Gonna Give You Up"


def test_spotapi_album_by_name_fallback(entry: Moounit):
    cached_session = json.dumps(
        {
            "access_token": "dummy_web_token",
            "client_id": "dummy_client_id",
            "client_token": "dummy_client_token",
            "expires_at_ms": 9999999999999,
            "hashes": {
                "searchDesktop": "0" * 64,
                "getAlbum": (
                    "0b6ce3511e1b02e4a40fa95440f992acbe85080eb308af9194322d708fc1914f"
                ),
            },
        }
    )
    entry.expect_command(
        MainCommand(get_cache=GetCacheRequest(key="app.moosync.spotify.album_songs::")),
        MainCommandResponse(get_cache=GetCacheResponse()),
        times=1,
    )
    entry.expect_command(
        MainCommand(
            get_cache=GetCacheRequest(key="app.moosync.spotify.spotapi:web_session")
        ),
        MainCommandResponse(
            get_cache=GetCacheResponse(data=cached_session.encode("utf-8"))
        ),
        times=1,
    )
    entry.replay_ignore(request=BatchHttpRequest(), ignore_fields=["requests"])
    # 1. searchDesktop resolves album URI
    entry.expect_command(
        MainCommand(batch_http_request=BatchHttpRequest()),
        MainCommandResponse(
            batch_http_request=BatchHttpResponse(
                responses=[
                    HttpResult(
                        response=HttpResponse(
                            status_code=200,
                            body=json.dumps(
                                {
                                    "data": {
                                        "searchV2": {
                                            "albumsV2": {
                                                "items": [
                                                    {
                                                        "data": {
                                                            "name": (
                                                                "Whenever You Need"
                                                                " Somebody"
                                                            ),
                                                            "uri": (
                                                                "spotify:album:"
                                                                "4C4LvbYS0pxXLW5sGD9EK5"
                                                            ),
                                                        }
                                                    }
                                                ]
                                            }
                                        }
                                    }
                                }
                            ).encode("utf-8"),
                        )
                    )
                ]
            )
        ),
        times=1,
    )
    # 2. getAlbum returns tracks
    entry.expect_command(
        MainCommand(batch_http_request=BatchHttpRequest()),
        MainCommandResponse(
            batch_http_request=BatchHttpResponse(
                responses=[
                    HttpResult(
                        response=HttpResponse(
                            status_code=200,
                            body=json.dumps(
                                {
                                    "data": {
                                        "albumUnion": {
                                            "name": "Whenever You Need Somebody",
                                            "uri": "spotify:album:4C4LvbYS0pxXLW5sGD9EK5",
                                            "tracksV2": {
                                                "items": [
                                                    {
                                                        "track": _sample_pathfinder_track()
                                                    }
                                                ]
                                            },
                                        }
                                    }
                                }
                            ).encode("utf-8"),
                        )
                    )
                ]
            )
        ),
        times=1,
    )
    entry.replay_ignore(request=SetCacheRequest(), ignore_fields=["data"])
    entry.expect_command(
        MainCommand(set_cache=SetCacheRequest(key="app.moosync.spotify.album_songs::")),
        MainCommandResponse(set_cache=SetCacheResponse(success=True)),
        times=1,
    )
    ret = entry.send_command(
        ExtensionCommand(
            requested_album_songs=RequestedAlbumSongsRequest(
                album=Album(album_name="Whenever You Need Somebody")
            )
        )
    )
    assert len(ret.requested_album_songs.songs) == 1
    assert ret.requested_album_songs.songs[0].song.title == "Never Gonna Give You Up"


def test_spotapi_malformed_json_returns_error(entry: Moounit):
    cached_session = json.dumps(
        {
            "access_token": "dummy_web_token",
            "client_id": "dummy_client_id",
            "client_token": "dummy_client_token",
            "expires_at_ms": 9999999999999,
            "hashes": {
                "getTrack": (
                    "e7b1bf4e95cb3d733d48b442f93006e9712fd504e8b88d7a82e6e3bac9306a6b"
                )
            },
        }
    )
    entry.expect_command(
        MainCommand(
            get_cache=GetCacheRequest(
                key="app.moosync.spotify.song:app.moosync.spotify:4uLU6hMCjMI75M1A2tKUQC"
            )
        ),
        MainCommandResponse(get_cache=GetCacheResponse()),
        times=1,
    )
    entry.expect_command(
        MainCommand(
            get_cache=GetCacheRequest(key="app.moosync.spotify.spotapi:web_session")
        ),
        MainCommandResponse(
            get_cache=GetCacheResponse(data=cached_session.encode("utf-8"))
        ),
        times=1,
    )
    entry.replay_ignore(request=BatchHttpRequest(), ignore_fields=["requests"])
    entry.expect_command(
        MainCommand(batch_http_request=BatchHttpRequest()),
        MainCommandResponse(
            batch_http_request=BatchHttpResponse(
                responses=[
                    HttpResult(
                        response=HttpResponse(status_code=200, body=b"{invalid json")
                    )
                ]
            )
        ),
        times=1,
    )
    with pytest.raises(Exception) as exc_info:
        entry.send_command(
            ExtensionCommand(
                requested_song_from_id=RequestedSongFromIdRequest(
                    id="app.moosync.spotify:4uLU6hMCjMI75M1A2tKUQC"
                )
            )
        )
    assert "SpotApi HTTP error" in str(exc_info.value)


def test_soloist_dual_instance_guard_when_not_running(authed_entry: Moounit):
    # Even when logged in as Premium, if our own Soloist child process is not running,
    # player_play/pause/seek must not send commands to an unrelated Soloist instance.
    for cmd in [
        ExtensionCommand(player_play=PlayerPlayRequest()),
        ExtensionCommand(player_pause=PlayerPauseRequest()),
        ExtensionCommand(player_seek=PlayerSeekRequest(position=Duration(seconds=10))),
    ]:
        with pytest.raises(Exception) as exc_info:
            authed_entry.send_command(cmd)
        assert "Soloist" in str(exc_info.value)


def test_recommendations_uses_analytics_when_no_related_songs(authed_entry: Moounit):
    _stub_spotapi_unavailable(authed_entry)
    skipped_song = Song(
        song=InnerSong(id="app.moosync.spotify:skip123", title="Skipped Track"),
        artists=[Artist(artist_id="skipArtist", artist_name="Skipped Artist")],
    )
    completed_song = Song(
        song=InnerSong(
            id="app.moosync.spotify:4uLU6hMCjMI75M1A2tKUQC",
            title="Never Gonna Give You Up",
        ),
        artists=[Artist(artist_id="0gxyHStUsqpMadRV0Di1Qt", artist_name="Rick Astley")],
    )
    authed_entry.expect_command(
        MainCommand(
            get_analytics=GetAnalyticsRequest(
                options=AnalyticsQueryOptions(
                    limit=15,
                    sort_by=AnalyticsSortBy.AFFINITY,
                    extension="app.moosync.spotify",
                    exclude_skipped=True,
                    exclude_dismissed=True,
                )
            )
        ),
        MainCommandResponse(get_analytics=GetAnalyticsResponse()),
        times=1,
    )
    authed_entry.expect_command(
        MainCommand(
            get_listening_history=GetListeningHistoryRequest(
                options=AnalyticsQueryOptions(
                    limit=25,
                    exclude_skipped=True,
                    exclude_dismissed=True,
                )
            )
        ),
        MainCommandResponse(
            get_listening_history=GetListeningHistoryResponse(
                entries=[
                    ListeningHistoryEntry(
                        id=1,
                        song_id="app.moosync.spotify:skip123",
                        skipped=True,
                        completed=False,
                        song=skipped_song,
                    ),
                    ListeningHistoryEntry(
                        id=2,
                        song_id="app.moosync.spotify:4uLU6hMCjMI75M1A2tKUQC",
                        skipped=False,
                        completed=True,
                        song=completed_song,
                    ),
                ]
            )
        ),
        times=1,
    )
    authed_entry.expect_command(
        MainCommand(
            get_analytics=GetAnalyticsRequest(
                options=AnalyticsQueryOptions(
                    limit=15,
                    sort_by=AnalyticsSortBy.AFFINITY,
                    exclude_skipped=True,
                    exclude_dismissed=True,
                )
            )
        ),
        MainCommandResponse(get_analytics=GetAnalyticsResponse()),
        times=1,
    )
    authed_entry.expect_command(
        MainCommand(
            get_top_artists=GetTopArtistsRequest(
                options=AnalyticsQueryOptions(
                    limit=5,
                    sort_by=AnalyticsSortBy.AFFINITY,
                    exclude_skipped=True,
                    exclude_dismissed=True,
                )
            )
        ),
        MainCommandResponse(get_top_artists=GetTopArtistsResponse()),
        times=1,
    )
    authed_entry.replay_ignore(
        request=BatchHttpRequest(),
        ignore_fields=["requests[0].headers", "requests[0].body"],
    )
    authed_entry.replay_ignore(
        request=BatchHttpRequest(),
        ignore_fields=["requests[0].url"],
        regex=r"api\.spotify\.com/.*",
    )
    authed_entry.expect_command(
        MainCommand(
            batch_http_request=BatchHttpRequest(
                requests=[HttpRequest(url="https://api.spotify.com/", method="GET")]
            )
        ),
        MainCommandResponse(
            batch_http_request=BatchHttpResponse(
                responses=[
                    HttpResult(
                        response=HttpResponse(
                            status_code=200,
                            body=json.dumps(
                                {
                                    "tracks": [
                                        _sample_rspotify_track(
                                            "5T8EDUDqKcs6OSOwEsfqG7",
                                            "Together Forever",
                                            "0gxyHStUsqpMadRV0Di1Qt",
                                            "Rick Astley",
                                        )
                                    ]
                                }
                            ).encode("utf-8"),
                        )
                    )
                ]
            )
        ),
        times=1,
    )
    authed_entry.replay_ignore(
        request=SetCacheRequest(), ignore_fields=["data", "ttl_seconds"]
    )
    authed_entry.expect_command(
        MainCommand(
            set_cache=SetCacheRequest(
                key="app.moosync.spotify.recommendations:auth:explore"
            )
        ),
        MainCommandResponse(set_cache=SetCacheResponse(success=True)),
        times=1,
    )
    ret = authed_entry.send_command(
        ExtensionCommand(
            requested_recommendations=RequestedRecommendationsRequest(
                related_songs=[], refresh=True
            )
        )
    )
    assert len(ret.requested_recommendations.songs) == 1
    assert ret.requested_recommendations.songs[0].song.title == "Together Forever"


def test_recommendations_ignores_analytics_when_related_songs_passed(entry: Moounit):
    # Explicitly does NOT register any get_listening_history / get_analytics / get_top_artists
    # expectations: if analytics were queried when related_songs is non-empty, moounit would fail.
    cached_session = json.dumps(
        {
            "access_token": "dummy_web_token",
            "client_id": "dummy_client_id",
            "client_token": "dummy_client_token",
            "expires_at_ms": 9999999999999,
            "hashes": {},
        }
    )
    entry.expect_command(
        MainCommand(
            get_cache=GetCacheRequest(key="app.moosync.spotify.spotapi:web_session")
        ),
        MainCommandResponse(
            get_cache=GetCacheResponse(data=cached_session.encode("utf-8"))
        ),
        times=1,
    )
    entry.expect_command(
        MainCommand(
            get_cache=GetCacheRequest(
                key=(
                    "app.moosync.spotify.spotapi:radio:"
                    "spotify:track:4uLU6hMCjMI75M1A2tKUQC"
                )
            )
        ),
        MainCommandResponse(
            get_cache=GetCacheResponse(
                data=json.dumps("spotify:playlist:37i9dQZF1E8UJ1xRHXd2z2").encode(
                    "utf-8"
                )
            )
        ),
        times=1,
    )
    entry.replay_ignore(request=BatchHttpRequest(), ignore_fields=["requests"])
    entry.expect_command(
        MainCommand(batch_http_request=BatchHttpRequest()),
        MainCommandResponse(
            batch_http_request=BatchHttpResponse(
                responses=[
                    HttpResult(
                        response=HttpResponse(
                            status_code=200,
                            body=json.dumps(
                                {
                                    "recommendedTracks": [
                                        {
                                            "id": "2Lz4iCypeUTy62CP3Xwk6i",
                                            "originalId": (
                                                "spotify:track:2Lz4iCypeUTy62CP3Xwk6i"
                                            ),
                                            "name": "Stayin' Alive",
                                            "artists": [
                                                {
                                                    "id": "1LZEQNv7sE11VDY3SdxQeN",
                                                    "name": "Bee Gees",
                                                }
                                            ],
                                        }
                                    ]
                                }
                            ).encode("utf-8"),
                        )
                    )
                ]
            )
        ),
        times=1,
    )
    entry.replay_ignore(
        request=SetCacheRequest(), ignore_fields=["data", "ttl_seconds"]
    )
    entry.expect_command(
        MainCommand(
            set_cache=SetCacheRequest(
                key=(
                    "app.moosync.spotify.recommendations:anon:history:"
                    "app.moosync.spotify:4uLU6hMCjMI75M1A2tKUQC"
                )
            )
        ),
        MainCommandResponse(set_cache=SetCacheResponse(success=True)),
        times=1,
    )
    history = [
        Song(
            song=InnerSong(
                id="app.moosync.spotify:4uLU6hMCjMI75M1A2tKUQC",
                title="Never Gonna Give You Up",
            ),
            artists=[Artist(artist_name="Rick Astley")],
        )
    ]
    ret = entry.send_command(
        ExtensionCommand(
            requested_recommendations=RequestedRecommendationsRequest(
                related_songs=history, refresh=True
            )
        )
    )
    assert len(ret.requested_recommendations.songs) == 1
    assert ret.requested_recommendations.songs[0].song.title == "Stayin' Alive"


def _ws_cmd_json(
    command: str, uri: str | None = None, position_ms: int | None = None
) -> str:
    payload: dict[str, object] = {"type": "command", "command": command}
    if uri is not None:
        payload["uri"] = uri
    if position_ms is not None:
        payload["position_ms"] = position_ms
    return json.dumps(payload, separators=(",", ":"))


def _expect_ws_send(
    entry: Moounit,
    command: str,
    *,
    uri: str | None = None,
    position_ms: int | None = None,
    connection_id: int = 1,
):
    entry.expect_command(
        MainCommand(
            ws_send=WsSendRequest(
                connection_id=connection_id,
                text=_ws_cmd_json(command, uri=uri, position_ms=position_ms),
            )
        ),
        MainCommandResponse(ws_send=WsSendResponse(success=True)),
        times=1,
    )


def _expect_player_event(entry: Moounit, event: PlayerEvent, *, times: int = 1):
    entry.expect_command(
        MainCommand(notify_player_event=NotifyPlayerEventRequest(event=event)),
        MainCommandResponse(notify_player_event=NotifyPlayerEventResponse()),
        times=times,
    )


def _send_ws_event(
    entry: Moounit, payload: dict[str, object], *, connection_id: int = 1
):
    entry.send_command(
        ExtensionCommand(
            ws_event=WsEventRequest(
                connection_id=connection_id,
                text=json.dumps(payload, separators=(",", ":")),
            )
        )
    )


def _send_soloist_stdout(entry: Moounit, line: str):
    entry.send_command(
        ExtensionCommand(
            process_event=ProcessEventRequest(
                process_id=1,
                output=ProcessOutput(stdout=(line + "\n").encode("utf-8")),
            )
        )
    )


_DEFAULT_SPAWN_RESPONSE = object()


def _boot_soloist_entry(
    moounit: Moounit,
    *,
    connect_on_spawn: bool = True,
    with_binary: bool = True,
    with_session: bool = True,
    api_key: str = "fake_api_key",
    api_key_times: int = -1,
    spawn_response: MainCommandResponse | None | object = _DEFAULT_SPAWN_RESPONSE,
) -> Moounit:
    bin_dir = moounit._mapped_paths["/cache/bin"]
    data_dir = moounit._mapped_paths["/cache/soloist_data"]
    os.makedirs(bin_dir, exist_ok=True)
    os.makedirs(data_dir, exist_ok=True)
    if with_binary:
        with open(os.path.join(bin_dir, "soloist_v1.4.0_test"), "wb") as f:
            f.write(b"fake-soloist-bin")
    if with_session:
        with open(os.path.join(data_dir, "session.json"), "w", encoding="utf-8") as f:
            f.write("{}")

    tokens_struct = Struct()
    tokens_struct["access_token"] = "fake_token"
    tokens_struct["refresh_token"] = "fake_refresh"
    tokens_struct["expires_in"] = 3600
    tokens_struct["expires_at"] = 2500000000000
    tokens_struct["scope"] = "user-read-private"

    moounit.replay_ignore(
        BatchHttpRequest(),
        ignore_fields=["requests[0].headers", "requests[0].body"],
    )
    moounit.replay_ignore(
        MainCommand(spawn_process=SpawnProcessRequest()),
        ignore_fields=["spawn_process.args", "spawn_process.env"],
    )
    moounit.replay_ignore(
        MainCommand(set_account=SetAccountRequest()),
        ignore_fields=[
            "set_account.account.package_name",
            "set_account.account.name",
            "set_account.account.bg_color",
            "set_account.account.logged_in",
            "set_account.account.username",
            "set_account.account.icon",
        ],
    )
    moounit.replay_ignore(
        MainCommand(register_user_preference=RegisterUserPreferenceRequest()),
        ignore_fields=[
            "register_user_preference.prefs[0].pref_type",
            "register_user_preference.prefs[0].title",
            "register_user_preference.prefs[0].subtitle",
            "register_user_preference.prefs[0].value",
            "register_user_preference.prefs[0].default",
            "register_user_preference.prefs[1].pref_type",
            "register_user_preference.prefs[1].title",
            "register_user_preference.prefs[1].subtitle",
            "register_user_preference.prefs[1].value",
            "register_user_preference.prefs[1].default",
            "register_user_preference.prefs[2].pref_type",
            "register_user_preference.prefs[2].title",
            "register_user_preference.prefs[2].subtitle",
            "register_user_preference.prefs[2].value",
            "register_user_preference.prefs[2].default",
            "register_user_preference.prefs[3].pref_type",
            "register_user_preference.prefs[3].title",
            "register_user_preference.prefs[3].subtitle",
            "register_user_preference.prefs[3].value",
            "register_user_preference.prefs[3].default",
            "register_user_preference.prefs[4].pref_type",
            "register_user_preference.prefs[4].title",
            "register_user_preference.prefs[4].subtitle",
            "register_user_preference.prefs[4].value",
            "register_user_preference.prefs[4].default",
            "register_user_preference.prefs[5].pref_type",
            "register_user_preference.prefs[5].title",
            "register_user_preference.prefs[5].subtitle",
            "register_user_preference.prefs[5].options",
            "register_user_preference.prefs[5].value",
            "register_user_preference.prefs[5].default",
        ],
    )

    moounit.expect_command(
        MainCommand(
            get_secure=GetSecureRequest(data=PreferenceData(key="client_secret"))
        ),
        MainCommandResponse(
            get_secure=GetSecureResponse(
                data=PreferenceData(
                    key="client_secret", value=Value(string_value="fake_secret")
                )
            )
        ),
        times=-1,
    )
    moounit.expect_command(
        MainCommand(get_secure=GetSecureRequest(data=PreferenceData(key="client_id"))),
        MainCommandResponse(
            get_secure=GetSecureResponse(
                data=PreferenceData(
                    key="client_id", value=Value(string_value="fake_id")
                )
            )
        ),
        times=-1,
    )
    moounit.expect_command(
        MainCommand(get_secure=GetSecureRequest(data=PreferenceData(key="tokens"))),
        MainCommandResponse(
            get_secure=GetSecureResponse(
                data=PreferenceData(
                    key="tokens", value=Value(struct_value=tokens_struct)
                )
            )
        ),
        times=-1,
    )
    moounit.expect_command(
        MainCommand(
            get_preference=GetPreferenceRequest(
                data=PreferenceData(key="soloist_ws_port")
            )
        ),
        MainCommandResponse(
            get_preference=GetPreferenceResponse(
                data=PreferenceData(
                    key="soloist_ws_port", value=Value(string_value="9090")
                )
            )
        ),
        times=-1,
    )
    moounit.expect_command(
        MainCommand(
            get_preference=GetPreferenceRequest(
                data=PreferenceData(key="soloist_audio_quality")
            )
        ),
        MainCommandResponse(
            get_preference=GetPreferenceResponse(data=PreferenceData())
        ),
        times=1,
    )
    moounit.expect_command(
        MainCommand(
            get_secure=GetSecureRequest(data=PreferenceData(key="soloist_api_key"))
        ),
        MainCommandResponse(get_secure=GetSecureResponse(data=PreferenceData())),
        times=api_key_times,
    )
    api_key_pref_data = (
        PreferenceData(key="soloist_api_key", value=Value(string_value=api_key))
        if api_key
        else PreferenceData(key="soloist_api_key")
    )
    moounit.expect_command(
        MainCommand(
            get_preference=GetPreferenceRequest(
                data=PreferenceData(key="soloist_api_key")
            )
        ),
        MainCommandResponse(
            get_preference=GetPreferenceResponse(data=api_key_pref_data)
        ),
        times=api_key_times,
    )
    moounit.expect_command(
        MainCommand(
            get_preference=GetPreferenceRequest(
                data=PreferenceData(key="client_secret")
            )
        ),
        MainCommandResponse(
            get_preference=GetPreferenceResponse(data=PreferenceData())
        ),
        times=-1,
    )
    moounit.expect_command(
        MainCommand(
            get_preference=GetPreferenceRequest(data=PreferenceData(key="client_id"))
        ),
        MainCommandResponse(
            get_preference=GetPreferenceResponse(data=PreferenceData())
        ),
        times=-1,
    )
    premium_user_body = json.dumps(
        {
            "country": "US",
            "display_name": "Test User",
            "email": "test@example.com",
            "external_urls": {"spotify": "https://open.spotify.com/user/testuser"},
            "followers": {"href": None, "total": 0},
            "href": "https://api.spotify.com/v1/users/testuser",
            "id": "testuser",
            "images": [],
            "product": "premium",
            "type": "user",
            "uri": "spotify:user:testuser",
        }
    ).encode("utf-8")
    moounit.expect_command(
        MainCommand(
            batch_http_request=BatchHttpRequest(
                requests=[
                    HttpRequest(
                        url="https://api.spotify.com/v1/me/",
                        method="GET",
                    )
                ]
            )
        ),
        MainCommandResponse(
            batch_http_request=BatchHttpResponse(
                responses=[
                    HttpResult(
                        response=HttpResponse(status_code=200, body=premium_user_body)
                    )
                ]
            )
        ),
        times=1,
    )
    moounit.expect_command(
        MainCommand(
            set_account=SetAccountRequest(account=ExtensionAccountDetail(id="spotify"))
        ),
        MainCommandResponse(set_account=SetAccountResponse(success=True)),
        times=-1,
    )
    moounit.expect_command(
        MainCommand(
            register_user_preference=RegisterUserPreferenceRequest(
                prefs=[PreferenceItem(id="soloist_status")]
            )
        ),
        MainCommandResponse(
            register_user_preference=RegisterUserPreferenceResponse(success=True)
        ),
        times=-1,
    )
    moounit.expect_command(
        MainCommand(
            register_user_preference=RegisterUserPreferenceRequest(
                prefs=[
                    PreferenceItem(id="soloist_status"),
                    PreferenceItem(id="client_id"),
                    PreferenceItem(id="client_secret"),
                    PreferenceItem(id="soloist_api_key"),
                    PreferenceItem(id="soloist_ws_port"),
                    PreferenceItem(id="soloist_audio_quality"),
                ]
            )
        ),
        MainCommandResponse(
            register_user_preference=RegisterUserPreferenceResponse(success=True)
        ),
        times=1,
    )
    moounit.expect_command(
        MainCommand(register_oauth=RegisterOauthRequest(url="spotifyoauthcallback")),
        MainCommandResponse(register_oauth=RegisterOauthResponse(success=True)),
        times=-1,
    )
    if spawn_response is _DEFAULT_SPAWN_RESPONSE:
        resolved_spawn: MainCommandResponse | None = MainCommandResponse(
            spawn_process=SpawnProcessResponse(process_id=1, pid=1234)
        )
    else:
        resolved_spawn = spawn_response  # type: ignore[assignment]
    if resolved_spawn is not None:
        moounit.expect_command(
            MainCommand(
                spawn_process=SpawnProcessRequest(path="/cache/bin/soloist_v1.4.0_test")
            ),
            resolved_spawn,
            times=1,
        )
        if resolved_spawn.HasField("spawn_process"):
            moounit.expect_command(
                MainCommand(
                    get_process_status=GetProcessStatusRequest(
                        process_id=resolved_spawn.spawn_process.process_id
                    )
                ),
                MainCommandResponse(
                    get_process_status=GetProcessStatusResponse(is_running=True)
                ),
                times=-1,
            )
    if (
        with_session
        and resolved_spawn is not None
        and resolved_spawn.HasField("spawn_process")
    ):
        if connect_on_spawn:
            moounit.expect_command(
                MainCommand(ws_connect=WsConnectRequest(url="ws://127.0.0.1:9090")),
                MainCommandResponse(ws_connect=WsConnectResponse(connection_id=1)),
                times=1,
            )
            _expect_ws_send(moounit, "get_state")
        else:
            moounit.expect_command(
                MainCommand(ws_connect=WsConnectRequest(url="ws://127.0.0.1:9090")),
                MainCommandResponse(error=Error(message="connection refused")),
                times=1,
            )
    moounit.call_entry()
    moounit.manager.session_expectations.clear()
    return moounit


def _assert_no_pending_expectations(entry: Moounit):
    remaining = [
        exp
        for exp in (
            entry.manager.local_expectations + entry.manager.session_expectations
        )
        if exp.times > 0
    ]
    assert not remaining, f"Unused expectations remaining: {remaining}"


def _login_and_start_track(
    entry: Moounit,
    track_uri: str,
    *,
    duration_ms: int = 180000,
    is_active: bool = True,
):
    _send_ws_event(
        entry,
        {
            "type": "auth_state",
            "logged_in": True,
            "is_active": is_active,
            "device_name": "Moosync",
        },
    )
    _expect_player_event(entry, PlayerEvent(loading=LoadingEvent()))
    entry.send_command(
        ExtensionCommand(player_load_track=PlayerLoadTrackRequest(src=track_uri))
    )
    if not is_active:
        _expect_ws_send(entry, "activate")
    _expect_ws_send(entry, "play", uri=track_uri)
    _expect_player_event(entry, PlayerEvent(play=True))
    entry.send_command(ExtensionCommand(player_play=PlayerPlayRequest()))

    _expect_player_event(entry, PlayerEvent(time_update=Duration(seconds=0)))
    _send_ws_event(
        entry,
        {
            "type": "track_changed",
            "item": {"uri": track_uri, "duration_ms": duration_ms},
            "position": {"position_ms": 0},
        },
    )
    _expect_player_event(entry, PlayerEvent(play=True))
    _send_ws_event(
        entry,
        {
            "type": "playback_changed",
            "status": "playing",
        },
    )


def test_moounit_soloist_track_end_unqueued_emits_correct_id_and_pauses(
    moounit: Moounit,
):
    entry = _boot_soloist_entry(moounit)
    _login_and_start_track(
        entry, "spotify:track:3rYZNvm6IXPIPIx9BPBQ18", duration_ms=384000
    )

    _expect_ws_send(entry, "pause")
    _expect_player_event(
        entry,
        PlayerEvent(ended="app.moosync.spotify:spotify:track:3rYZNvm6IXPIPIx9BPBQ18"),
    )
    _send_ws_event(
        entry,
        {
            "type": "track_changed",
            "item": {
                "uri": "spotify:track:5luCaDrc2ttzEjNp4ivaW0",
                "duration_ms": 405000,
            },
            "position": {"position_ms": 0},
        },
    )
    _send_ws_event(
        entry,
        {
            "type": "playback_state",
            "device_name": "Moosync",
            "is_active": True,
            "logged_in": True,
            "status": "buffering",
            "item": {"uri": "spotify:track:5luCaDrc2ttzEjNp4ivaW0"},
            "position": {"position_ms": 0},
        },
    )
    _send_ws_event(
        entry,
        {"type": "position_sync", "position": {"position_ms": 0}},
    )
    _assert_no_pending_expectations(entry)


def test_moounit_soloist_track_end_queued_emits_ended_without_pause(moounit: Moounit):
    entry = _boot_soloist_entry(moounit)
    _login_and_start_track(entry, "spotify:track:track_a", duration_ms=180000)

    _expect_ws_send(entry, "add_to_queue", uri="spotify:track:track_b")
    q_ret = entry.send_command(
        ExtensionCommand(
            player_queue_next_track=PlayerQueueNextTrackRequest(
                src="spotify:track:track_b"
            )
        )
    )
    assert q_ret.player_queue_next_track.queued is True

    _expect_player_event(
        entry, PlayerEvent(ended="app.moosync.spotify:spotify:track:track_a")
    )
    _send_ws_event(
        entry,
        {
            "type": "track_changed",
            "item": {"uri": "spotify:track:track_b", "duration_ms": 200000},
            "position": {"position_ms": 0},
        },
    )
    _assert_no_pending_expectations(entry)


def test_moounit_soloist_queue_next_track_deduplicates(moounit: Moounit):
    entry = _boot_soloist_entry(moounit)
    _login_and_start_track(entry, "spotify:track:track_a", duration_ms=180000)

    _expect_ws_send(entry, "add_to_queue", uri="spotify:track:track_b")
    for _ in range(3):
        q_ret = entry.send_command(
            ExtensionCommand(
                player_queue_next_track=PlayerQueueNextTrackRequest(
                    src="spotify:track:track_b"
                )
            )
        )
        assert q_ret.player_queue_next_track.queued is True

    _expect_ws_send(entry, "add_to_queue", uri="spotify:track:track_c")
    q_ret2 = entry.send_command(
        ExtensionCommand(
            player_queue_next_track=PlayerQueueNextTrackRequest(
                src="spotify:track:track_c"
            )
        )
    )
    assert q_ret2.player_queue_next_track.queued is True
    _assert_no_pending_expectations(entry)


def test_moounit_soloist_track_end_idle_status_and_empty_uri(moounit: Moounit):
    entry = _boot_soloist_entry(moounit)
    _login_and_start_track(entry, "spotify:track:track_a", duration_ms=180000)

    _expect_player_event(
        entry, PlayerEvent(ended="app.moosync.spotify:spotify:track:track_a")
    )
    _send_ws_event(
        entry,
        {
            "type": "playback_state",
            "device_name": "Moosync",
            "is_active": True,
            "logged_in": True,
            "status": "idle",
            "item": {"uri": ""},
            "position": {"position_ms": 0},
        },
    )
    _assert_no_pending_expectations(entry)


def test_moounit_soloist_track_end_paused_at_zero_near_duration(moounit: Moounit):
    entry = _boot_soloist_entry(moounit)
    _login_and_start_track(entry, "spotify:track:track_a", duration_ms=180000)

    _expect_player_event(entry, PlayerEvent(time_update=Duration(seconds=179)))
    _send_ws_event(
        entry,
        {"type": "position_sync", "position": {"position_ms": 179000}},
    )
    _expect_player_event(
        entry, PlayerEvent(ended="app.moosync.spotify:spotify:track:track_a")
    )
    _send_ws_event(
        entry,
        {
            "type": "playback_changed",
            "status": "paused",
            "position": {"position_ms": 0},
        },
    )
    _assert_no_pending_expectations(entry)


def test_moounit_soloist_stop_does_not_emit_ended_and_suppresses_delayed_events(
    moounit: Moounit,
):
    entry = _boot_soloist_entry(moounit)
    _login_and_start_track(entry, "spotify:track:track_a", duration_ms=236000)

    _expect_ws_send(entry, "pause")
    entry.send_command(ExtensionCommand(player_stop=PlayerStopRequest()))

    _send_ws_event(entry, {"type": "playback_changed", "status": "paused"})
    _send_ws_event(
        entry,
        {
            "type": "playback_state",
            "device_name": "Moosync",
            "is_active": True,
            "logged_in": True,
            "status": "paused",
            "item": {"uri": "spotify:track:track_a"},
            "position": {"position_ms": 29771},
        },
    )
    _send_ws_event(
        entry,
        {"type": "position_sync", "position": {"position_ms": 29771}},
    )
    _assert_no_pending_expectations(entry)


def test_moounit_soloist_pending_play_waits_for_auth_logged_in(moounit: Moounit):
    entry = _boot_soloist_entry(moounit, connect_on_spawn=False)

    _expect_player_event(entry, PlayerEvent(loading=LoadingEvent()))
    entry.send_command(
        ExtensionCommand(
            player_load_track=PlayerLoadTrackRequest(src="spotify:track:track_a")
        )
    )
    entry.send_command(ExtensionCommand(player_play=PlayerPlayRequest()))

    entry.expect_command(
        MainCommand(ws_connect=WsConnectRequest(url="ws://127.0.0.1:9090")),
        MainCommandResponse(ws_connect=WsConnectResponse(connection_id=1)),
        times=1,
    )
    _expect_ws_send(entry, "get_state")
    _send_soloist_stdout(
        entry,
        "2026-12-21 21:27:53.928: api: websocket server listening on 127.0.0.1:9090",
    )
    _send_ws_event(
        entry,
        {
            "type": "auth_state",
            "logged_in": False,
            "is_active": False,
            "device_name": "Moosync",
        },
    )
    _assert_no_pending_expectations(entry)

    _expect_ws_send(entry, "activate")
    _expect_ws_send(entry, "play", uri="spotify:track:track_a")
    _expect_player_event(entry, PlayerEvent(play=True))
    _send_ws_event(
        entry,
        {
            "type": "auth_state",
            "logged_in": True,
            "is_active": False,
            "device_name": "Moosync",
        },
    )
    _assert_no_pending_expectations(entry)


def test_moounit_soloist_transient_inactive_during_activation_stays_playing(
    moounit: Moounit,
):
    entry = _boot_soloist_entry(moounit)
    _login_and_start_track(entry, "spotify:track:track_a", duration_ms=180000)

    _expect_player_event(entry, PlayerEvent(pause=True))
    _send_ws_event(
        entry,
        {"type": "device_changed", "is_active": False, "device_name": "Moosync"},
    )

    _expect_ws_send(entry, "activate")
    _expect_ws_send(entry, "play")
    _expect_player_event(entry, PlayerEvent(play=True))
    entry.send_command(ExtensionCommand(player_play=PlayerPlayRequest()))

    _expect_player_event(entry, PlayerEvent(loading=LoadingEvent()))
    _expect_player_event(entry, PlayerEvent(time_update=Duration(seconds=18)))
    _send_ws_event(
        entry,
        {
            "type": "playback_state",
            "device_name": "Moosync",
            "is_active": False,
            "logged_in": True,
            "status": "buffering",
            "item": {"uri": "spotify:track:track_a"},
            "position": {"position_ms": 18000},
        },
    )
    _expect_player_event(entry, PlayerEvent(play=True))
    _expect_player_event(entry, PlayerEvent(time_update=Duration(seconds=18)))
    _send_ws_event(
        entry,
        {
            "type": "playback_state",
            "device_name": "Moosync",
            "is_active": False,
            "logged_in": True,
            "status": "playing",
            "item": {"uri": "spotify:track:track_a"},
            "position": {"position_ms": 18000},
        },
    )
    _expect_player_event(entry, PlayerEvent(play=True))
    _send_ws_event(
        entry,
        {"type": "device_changed", "is_active": True, "device_name": "Moosync"},
    )

    _expect_player_event(entry, PlayerEvent(pause=True))
    _send_ws_event(
        entry,
        {"type": "device_changed", "is_active": False, "device_name": "Moosync"},
    )
    _expect_player_event(entry, PlayerEvent(loading=LoadingEvent()))
    entry.send_command(
        ExtensionCommand(
            player_load_track=PlayerLoadTrackRequest(src="spotify:track:track_b")
        )
    )
    _expect_ws_send(entry, "activate")
    _expect_ws_send(entry, "play", uri="spotify:track:track_b")
    _expect_player_event(entry, PlayerEvent(play=True))
    entry.send_command(ExtensionCommand(player_play=PlayerPlayRequest()))

    _expect_player_event(entry, PlayerEvent(play=True))
    _expect_player_event(entry, PlayerEvent(time_update=Duration(seconds=0)))
    _send_ws_event(
        entry,
        {
            "type": "playback_state",
            "device_name": "Moosync",
            "is_active": False,
            "logged_in": True,
            "status": "playing",
            "item": {"uri": "spotify:track:track_b"},
            "position": {"position_ms": 0},
        },
    )
    _expect_player_event(entry, PlayerEvent(play=True))
    _send_ws_event(
        entry,
        {"type": "device_changed", "is_active": True, "device_name": "Moosync"},
    )
    _assert_no_pending_expectations(entry)


def test_moounit_soloist_lazy_recovery_on_mismatched_song_and_idle_on_play(
    moounit: Moounit,
):
    entry = _boot_soloist_entry(moounit)
    _login_and_start_track(entry, "spotify:track:track_a", duration_ms=180000)

    _expect_ws_send(entry, "pause")
    _expect_player_event(entry, PlayerEvent(pause=True))
    entry.send_command(ExtensionCommand(player_pause=PlayerPauseRequest()))

    _expect_player_event(entry, PlayerEvent(pause=True))
    _expect_player_event(entry, PlayerEvent(time_update=Duration(seconds=10)))
    _send_ws_event(
        entry,
        {
            "type": "playback_state",
            "device_name": "Moosync",
            "is_active": True,
            "logged_in": True,
            "status": "paused",
            "item": {"uri": "spotify:track:track_a"},
            "position": {"position_ms": 10000},
        },
    )
    _expect_ws_send(entry, "play")
    _expect_player_event(entry, PlayerEvent(play=True))
    entry.send_command(ExtensionCommand(player_play=PlayerPlayRequest()))

    _expect_ws_send(entry, "pause")
    _expect_player_event(entry, PlayerEvent(pause=True))
    entry.send_command(ExtensionCommand(player_pause=PlayerPauseRequest()))

    _expect_player_event(entry, PlayerEvent(pause=True))
    _send_ws_event(
        entry,
        {"type": "device_changed", "is_active": False, "device_name": "Moosync"},
    )
    _send_ws_event(
        entry,
        {
            "type": "playback_state",
            "device_name": "Moosync",
            "is_active": False,
            "logged_in": True,
            "status": "paused",
            "item": {"uri": "spotify:track:track_b"},
            "position": {"position_ms": 5000},
        },
    )
    _expect_ws_send(entry, "activate")
    _expect_ws_send(entry, "play", uri="spotify:track:track_a")
    _expect_player_event(entry, PlayerEvent(play=True))
    entry.send_command(ExtensionCommand(player_play=PlayerPlayRequest()))

    _expect_player_event(entry, PlayerEvent(pause=True))
    _send_ws_event(
        entry,
        {"type": "device_changed", "is_active": False, "device_name": "Moosync"},
    )
    _send_ws_event(
        entry,
        {
            "type": "playback_state",
            "device_name": "Moosync",
            "is_active": False,
            "logged_in": True,
            "status": "idle",
            "item": {"uri": ""},
            "position": {"position_ms": 0},
        },
    )
    _expect_ws_send(entry, "activate")
    _expect_ws_send(entry, "play", uri="spotify:track:track_a")
    _expect_player_event(entry, PlayerEvent(play=True))
    entry.send_command(ExtensionCommand(player_play=PlayerPlayRequest()))
    _assert_no_pending_expectations(entry)


def test_moounit_soloist_uri_normalization_no_double_prefix(moounit: Moounit):
    entry = _boot_soloist_entry(moounit)
    _send_ws_event(
        entry,
        {
            "type": "auth_state",
            "logged_in": True,
            "is_active": True,
            "device_name": "Moosync",
        },
    )
    _expect_player_event(entry, PlayerEvent(loading=LoadingEvent()))
    entry.send_command(
        ExtensionCommand(
            player_load_track=PlayerLoadTrackRequest(
                src="app.moosync.spotify:spotify:track:abc123"
            )
        )
    )
    _expect_ws_send(entry, "play", uri="spotify:track:abc123")
    _expect_player_event(entry, PlayerEvent(play=True))
    entry.send_command(ExtensionCommand(player_play=PlayerPlayRequest()))
    _assert_no_pending_expectations(entry)


def test_moounit_soloist_auth_required_error_replays_on_login(moounit: Moounit):
    entry = _boot_soloist_entry(moounit)

    _expect_player_event(entry, PlayerEvent(loading=LoadingEvent()))
    entry.send_command(
        ExtensionCommand(
            player_load_track=PlayerLoadTrackRequest(src="spotify:track:track_a")
        )
    )
    _expect_ws_send(entry, "activate")
    _expect_ws_send(entry, "play", uri="spotify:track:track_a")
    _expect_player_event(entry, PlayerEvent(play=True))
    entry.send_command(ExtensionCommand(player_play=PlayerPlayRequest()))

    _send_ws_event(
        entry,
        {"type": "error", "message": "command requires authentication"},
    )
    _assert_no_pending_expectations(entry)

    _expect_ws_send(entry, "activate")
    _expect_ws_send(entry, "play", uri="spotify:track:track_a")
    _expect_player_event(entry, PlayerEvent(play=True))
    _send_ws_event(
        entry,
        {
            "type": "auth_state",
            "logged_in": True,
            "is_active": False,
            "device_name": "Moosync",
        },
    )
    _assert_no_pending_expectations(entry)


def test_moounit_soloist_ws_close_resets_state_and_reconnect_replays(moounit: Moounit):
    entry = _boot_soloist_entry(moounit)
    _login_and_start_track(entry, "spotify:track:track_a", duration_ms=180000)

    entry.send_command(
        ExtensionCommand(
            ws_event=WsEventRequest(
                connection_id=1,
                closed=WsClosed(code=1006, reason="eof"),
            )
        )
    )
    entry.send_command(ExtensionCommand(player_play=PlayerPlayRequest()))
    _assert_no_pending_expectations(entry)

    entry.expect_command(
        MainCommand(ws_connect=WsConnectRequest(url="ws://127.0.0.1:9090")),
        MainCommandResponse(ws_connect=WsConnectResponse(connection_id=2)),
        times=1,
    )
    _expect_ws_send(entry, "get_state", connection_id=2)
    _send_soloist_stdout(
        entry,
        "2026-12-21 21:27:53.928: api: websocket server listening on 127.0.0.1:9090",
    )
    _send_ws_event(
        entry,
        {
            "type": "auth_state",
            "logged_in": False,
            "is_active": False,
            "device_name": "Moosync",
        },
        connection_id=2,
    )
    _assert_no_pending_expectations(entry)

    _expect_ws_send(entry, "activate", connection_id=2)
    _expect_ws_send(entry, "play", uri="spotify:track:track_a", connection_id=2)
    _expect_player_event(entry, PlayerEvent(play=True))
    _send_ws_event(
        entry,
        {
            "type": "auth_state",
            "logged_in": True,
            "is_active": False,
            "device_name": "Moosync",
        },
        connection_id=2,
    )
    _assert_no_pending_expectations(entry)


def test_moounit_soloist_seek_near_end_then_pause_at_zero_emits_ended(
    moounit: Moounit,
):
    entry = _boot_soloist_entry(moounit)
    _login_and_start_track(entry, "spotify:track:track_a", duration_ms=180000)

    _expect_ws_send(entry, "seek", position_ms=179000)
    _expect_player_event(entry, PlayerEvent(time_update=Duration(seconds=179)))
    entry.send_command(
        ExtensionCommand(player_seek=PlayerSeekRequest(position=Duration(seconds=179)))
    )

    _expect_player_event(
        entry, PlayerEvent(ended="app.moosync.spotify:spotify:track:track_a")
    )
    _send_ws_event(
        entry,
        {
            "type": "playback_changed",
            "status": "paused",
            "position": {"position_ms": 0},
        },
    )
    _assert_no_pending_expectations(entry)


def _change_audio_quality(entry: Moounit, quality_value: str):
    entry.expect_command(
        MainCommand(
            get_preference=GetPreferenceRequest(
                data=PreferenceData(key="soloist_audio_quality")
            )
        ),
        MainCommandResponse(
            get_preference=GetPreferenceResponse(
                data=PreferenceData(
                    key="soloist_audio_quality",
                    value=Value(string_value=quality_value),
                )
            )
        ),
        times=1,
    )
    resp = entry.send_command(
        ExtensionCommand(
            preference_changed=PreferenceChangedRequest(
                preference=PreferenceArgs(key="soloist_audio_quality")
            )
        )
    )
    assert resp == ExtensionCommandResponse(
        preference_changed=PreferenceChangedResponse()
    )


def _expect_soloist_restart(
    entry: Moounit,
    *,
    old_process_id: int = 1,
    new_process_id: int = 2,
    new_conn_id: int = 2,
):
    entry.expect_command(
        MainCommand(kill_process=KillProcessRequest(process_id=old_process_id)),
        MainCommandResponse(kill_process=KillProcessResponse(success=True)),
        times=1,
    )
    entry.expect_command(
        MainCommand(
            spawn_process=SpawnProcessRequest(path="/cache/bin/soloist_v1.4.0_test")
        ),
        MainCommandResponse(
            spawn_process=SpawnProcessResponse(
                process_id=new_process_id, pid=1234 + new_process_id
            )
        ),
        times=1,
    )
    entry.expect_command(
        MainCommand(
            get_process_status=GetProcessStatusRequest(process_id=new_process_id)
        ),
        MainCommandResponse(
            get_process_status=GetProcessStatusResponse(is_running=True)
        ),
        times=-1,
    )
    entry.expect_command(
        MainCommand(ws_connect=WsConnectRequest(url="ws://127.0.0.1:9090")),
        MainCommandResponse(ws_connect=WsConnectResponse(connection_id=new_conn_id)),
        times=1,
    )
    _expect_ws_send(entry, "get_state", connection_id=new_conn_id)


def _seed_user_prefs(entry: Moounit, content: str = "audio.normalize_v2=true\n") -> str:
    data_dir = entry._mapped_paths["/cache/soloist_data"]
    user_dir = os.path.join(data_dir, "settings", "Users", "testuser-user")
    os.makedirs(user_dir, exist_ok=True)
    prefs_path = os.path.join(user_dir, "prefs")
    with open(prefs_path, "w", encoding="utf-8") as f:
        f.write(content)
    return prefs_path


def _read_global_prefs(entry: Moounit) -> str:
    data_dir = entry._mapped_paths["/cache/soloist_data"]
    with open(os.path.join(data_dir, "settings", "prefs"), "r", encoding="utf-8") as f:
        return f.read()


def _read_file(path: str) -> str:
    with open(path, "r", encoding="utf-8") as f:
        return f.read()


def test_moounit_soloist_audio_quality_restarts_immediately_when_idle(moounit: Moounit):
    entry = _boot_soloist_entry(moounit)
    user_prefs = _seed_user_prefs(entry, "audio.normalize_v2=true\n")

    _expect_soloist_restart(entry, old_process_id=1, new_process_id=2, new_conn_id=2)
    _change_audio_quality(entry, "lossless")

    global_content = _read_global_prefs(entry)
    assert "audio.play_bitrate_enumeration=5" in global_content
    assert "audio.play_bitrate_non_metered_enumeration=5" in global_content
    assert "audio.play_bitrate_non_metered_migrated=true" in global_content

    user_content = _read_file(user_prefs)
    assert user_content.startswith("audio.normalize_v2=true\n")
    assert "audio.play_bitrate_enumeration=5" in user_content
    assert "audio.play_bitrate_non_metered_enumeration=5" in user_content
    assert "audio.play_bitrate_non_metered_migrated=true" in user_content

    # Stale close event from connection 1 must not clobber connection 2.
    entry.send_command(
        ExtensionCommand(
            ws_event=WsEventRequest(
                connection_id=1,
                closed=WsClosed(code=1006, reason="old socket closed"),
            )
        )
    )
    _expect_ws_send(entry, "pause", connection_id=2)
    _expect_player_event(entry, PlayerEvent(pause=True))
    entry.send_command(ExtensionCommand(player_pause=PlayerPauseRequest()))
    _assert_no_pending_expectations(entry)


def test_moounit_soloist_audio_quality_queues_restart_while_playing_and_restarts_on_track_end(
    moounit: Moounit,
):
    entry = _boot_soloist_entry(moounit)
    user_prefs = _seed_user_prefs(entry, "audio.normalize_v2=true\n")
    _login_and_start_track(entry, "spotify:track:track_a", duration_ms=180000)

    # No kill/spawn expectations: must NOT restart while playing.
    _change_audio_quality(entry, "very_high")

    # Gapless queueing must be suppressed while a restart is queued.
    q_ret = entry.send_command(
        ExtensionCommand(
            player_queue_next_track=PlayerQueueNextTrackRequest(
                src="spotify:track:track_b"
            )
        )
    )
    assert q_ret.player_queue_next_track.queued is False

    _expect_player_event(
        entry, PlayerEvent(ended="app.moosync.spotify:spotify:track:track_a")
    )
    _expect_soloist_restart(entry, old_process_id=1, new_process_id=2, new_conn_id=2)
    _send_ws_event(
        entry,
        {
            "type": "playback_state",
            "device_name": "Moosync",
            "is_active": True,
            "logged_in": True,
            "status": "idle",
            "item": {"uri": ""},
            "position": {"position_ms": 0},
        },
    )

    assert "audio.play_bitrate_enumeration=4" in _read_global_prefs(entry)
    assert "audio.play_bitrate_enumeration=4" in _read_file(user_prefs)
    _assert_no_pending_expectations(entry)


def test_moounit_soloist_audio_quality_queued_restart_runs_before_next_song_on_load_track(
    moounit: Moounit,
):
    entry = _boot_soloist_entry(moounit)
    user_prefs = _seed_user_prefs(entry)
    _login_and_start_track(entry, "spotify:track:track_a", duration_ms=180000)

    _change_audio_quality(entry, "high")

    _expect_soloist_restart(entry, old_process_id=1, new_process_id=2, new_conn_id=2)
    _expect_player_event(entry, PlayerEvent(loading=LoadingEvent()))
    entry.send_command(
        ExtensionCommand(
            player_load_track=PlayerLoadTrackRequest(src="spotify:track:track_b")
        )
    )

    assert "audio.play_bitrate_enumeration=3" in _read_global_prefs(entry)
    assert "audio.play_bitrate_enumeration=3" in _read_file(user_prefs)

    _expect_ws_send(entry, "activate", connection_id=2)
    _expect_ws_send(entry, "play", uri="spotify:track:track_b", connection_id=2)
    _expect_player_event(entry, PlayerEvent(play=True))
    entry.send_command(ExtensionCommand(player_play=PlayerPlayRequest()))
    _assert_no_pending_expectations(entry)


def test_moounit_soloist_audio_quality_queued_restart_runs_on_stop(moounit: Moounit):
    entry = _boot_soloist_entry(moounit)
    user_prefs = _seed_user_prefs(entry)
    _login_and_start_track(entry, "spotify:track:track_a", duration_ms=180000)

    _change_audio_quality(entry, "normal")

    _expect_ws_send(entry, "pause", connection_id=1)
    _expect_soloist_restart(entry, old_process_id=1, new_process_id=2, new_conn_id=2)
    entry.send_command(ExtensionCommand(player_stop=PlayerStopRequest()))

    assert "audio.play_bitrate_enumeration=2" in _read_global_prefs(entry)
    assert "audio.play_bitrate_enumeration=2" in _read_file(user_prefs)
    _assert_no_pending_expectations(entry)


def test_moounit_soloist_audio_quality_reverts_to_default_clears_prefs(
    moounit: Moounit,
):
    entry = _boot_soloist_entry(moounit)
    user_prefs = _seed_user_prefs(entry, "audio.normalize_v2=true\n")

    _expect_soloist_restart(entry, old_process_id=1, new_process_id=2, new_conn_id=2)
    _change_audio_quality(entry, "lossless")
    assert "audio.play_bitrate_enumeration=5" in _read_global_prefs(entry)
    assert "audio.play_bitrate_enumeration=5" in _read_file(user_prefs)

    _expect_soloist_restart(entry, old_process_id=2, new_process_id=3, new_conn_id=3)
    _change_audio_quality(entry, "default")
    global_content = _read_global_prefs(entry)
    assert "audio.play_bitrate_enumeration" not in global_content
    assert "audio.play_bitrate_non_metered_enumeration" not in global_content
    assert "audio.play_bitrate_non_metered_migrated" not in global_content

    user_content = _read_file(user_prefs)
    assert user_content == "audio.normalize_v2=true\n"
    _assert_no_pending_expectations(entry)


def test_moounit_soloist_audio_quality_restarts_immediately_when_paused(
    moounit: Moounit,
):
    entry = _boot_soloist_entry(moounit)
    user_prefs = _seed_user_prefs(entry)
    _login_and_start_track(entry, "spotify:track:track_a", duration_ms=180000)

    _expect_ws_send(entry, "pause", connection_id=1)
    _expect_player_event(entry, PlayerEvent(pause=True))
    entry.send_command(ExtensionCommand(player_pause=PlayerPauseRequest()))

    _expect_soloist_restart(entry, old_process_id=1, new_process_id=2, new_conn_id=2)
    _change_audio_quality(entry, "lossless")

    assert "audio.play_bitrate_enumeration=5" in _read_global_prefs(entry)
    assert "audio.play_bitrate_enumeration=5" in _read_file(user_prefs)
    _assert_no_pending_expectations(entry)


def _can_play_spotify(entry: Moounit) -> bool:
    ret = entry.send_command(
        ExtensionCommand(
            can_play=CanPlayRequest(
                src="spotify:track:4uLU6hMCjMI75M1A2tKUQC",
                song=Song(
                    song=InnerSong(id="app.moosync.spotify:4uLU6hMCjMI75M1A2tKUQC")
                ),
            )
        )
    )
    assert ret.HasField("can_play")
    return ret.can_play.can_play


def test_moounit_can_play_false_when_daemon_exits_after_start(moounit: Moounit):
    entry = _boot_soloist_entry(moounit)
    assert _can_play_spotify(entry) is True

    entry.send_command(
        ExtensionCommand(process_event=ProcessEventRequest(process_id=1, exited=10))
    )

    assert _can_play_spotify(entry) is False
    _assert_no_pending_expectations(entry)


def test_moounit_can_play_false_when_daemon_fails_on_init(moounit: Moounit):
    entry = _boot_soloist_entry(
        moounit,
        with_binary=True,
        with_session=True,
        api_key_times=1,
        spawn_response=MainCommandResponse(error=Error(message="exec failed")),
    )

    first = _can_play_spotify(entry)
    second = _can_play_spotify(entry)

    assert first is False
    assert second is False
    _assert_no_pending_expectations(entry)


def test_moounit_can_play_false_when_api_key_missing(moounit: Moounit):
    entry = _boot_soloist_entry(
        moounit,
        with_binary=False,
        with_session=False,
        api_key="",
        api_key_times=1,
        spawn_response=None,
    )

    first = _can_play_spotify(entry)
    second = _can_play_spotify(entry)

    assert first is False
    assert second is False
    _assert_no_pending_expectations(entry)


def test_moounit_can_play_false_when_pairing_exits_with_error(moounit: Moounit):
    entry = _boot_soloist_entry(
        moounit,
        with_binary=True,
        with_session=False,
        api_key_times=1,
        spawn_response=MainCommandResponse(
            spawn_process=SpawnProcessResponse(process_id=1, pid=1234)
        ),
    )
    entry.send_command(
        ExtensionCommand(process_event=ProcessEventRequest(process_id=1, exited=1))
    )

    first = _can_play_spotify(entry)
    second = _can_play_spotify(entry)

    assert first is False
    assert second is False
    _assert_no_pending_expectations(entry)


def _setup_self_contained_spotify_entry(
    moounit: Moounit,
    cache_key: str | None = None,
    spotapi_body: dict | None = None,
    hashes: dict[str, str] | None = None,
):
    moounit.replay_ignore(
        request=MainCommand(),
        ignore_fields=[
            "register_user_preference.prefs",
        ],
    )
    for key in ("client_secret", "client_id", "tokens", "soloist_api_key"):
        moounit.expect_command(
            MainCommand(get_secure=GetSecureRequest(data=PreferenceData(key=key))),
            MainCommandResponse(get_secure=GetSecureResponse(data=PreferenceData())),
            times=-1,
        )
    for key in (
        "soloist_ws_port",
        "soloist_audio_quality",
        "client_secret",
        "client_id",
        "soloist_api_key",
    ):
        moounit.expect_command(
            MainCommand(
                get_preference=GetPreferenceRequest(data=PreferenceData(key=key))
            ),
            MainCommandResponse(
                get_preference=GetPreferenceResponse(data=PreferenceData())
            ),
            times=-1,
        )
    moounit.expect_command(
        MainCommand(
            set_account=SetAccountRequest(account=ExtensionAccountDetail(id="spotify"))
        ),
        MainCommandResponse(set_account=SetAccountResponse(success=True)),
        times=1,
    )
    moounit.expect_command(
        MainCommand(register_oauth=RegisterOauthRequest(url="spotifyoauthcallback")),
        MainCommandResponse(register_oauth=RegisterOauthResponse(success=True)),
        times=1,
    )
    moounit.expect_command(
        MainCommand(register_user_preference=RegisterUserPreferenceRequest()),
        MainCommandResponse(
            register_user_preference=RegisterUserPreferenceResponse(success=True)
        ),
        times=2,
    )
    moounit.call_entry()
    if cache_key is not None and spotapi_body is not None:
        moounit.expect_command(
            MainCommand(get_cache=GetCacheRequest(key=cache_key)),
            MainCommandResponse(get_cache=GetCacheResponse()),
            times=1,
        )
        cached_session = json.dumps(
            {
                "access_token": "dummy_web_token",
                "client_id": "dummy_client_id",
                "client_token": "dummy_client_token",
                "expires_at_ms": 9999999999999,
                "hashes": hashes or {},
            }
        )
        moounit.expect_command(
            MainCommand(
                get_cache=GetCacheRequest(key="app.moosync.spotify.spotapi:web_session")
            ),
            MainCommandResponse(
                get_cache=GetCacheResponse(data=cached_session.encode("utf-8"))
            ),
            times=1,
        )
        moounit.replay_ignore(request=BatchHttpRequest(), ignore_fields=["requests"])
        moounit.expect_command(
            MainCommand(batch_http_request=BatchHttpRequest()),
            MainCommandResponse(
                batch_http_request=BatchHttpResponse(
                    responses=[
                        HttpResult(
                            response=HttpResponse(
                                status_code=200,
                                body=json.dumps(spotapi_body).encode("utf-8"),
                            )
                        )
                    ]
                )
            ),
            times=1,
        )
        moounit.replay_ignore(
            request=SetCacheRequest(), ignore_fields=["data", "ttl_seconds"]
        )
        moounit.expect_command(
            MainCommand(set_cache=SetCacheRequest(key=cache_key)),
            MainCommandResponse(set_cache=SetCacheResponse(success=True)),
            times=1,
        )


def test_search_ignores_foreign_and_unsupported_urls(moounit: Moounit):
    _setup_self_contained_spotify_entry(moounit)
    for query in [
        "https://www.youtube.com/watch?v=dQw4w9WgXcQ",
        "https://soundcloud.com/artist/track",
        "https://music.apple.com/us/album/test/123",
        "https://open.spotify.com/preferences",
    ]:
        ret = moounit.send_command(
            ExtensionCommand(
                requested_search_result=RequestedSearchResultRequest(query=query)
            )
        )
        assert ret.HasField("requested_search_result")
        assert len(ret.requested_search_result.songs) == 0
        assert len(ret.requested_search_result.albums) == 0
        assert len(ret.requested_search_result.artists) == 0
        assert len(ret.requested_search_result.playlists) == 0


def test_search_track_url_via_spotapi(moounit: Moounit):
    url = "https://open.spotify.com/track/4uLU6hMCjMI75M1A2tKUQC?si=abc"
    _setup_self_contained_spotify_entry(
        moounit,
        cache_key=f"app.moosync.spotify.search:{url.lower()}",
        spotapi_body={"data": {"trackUnion": _sample_pathfinder_track()}},
        hashes={
            "getTrack": (
                "e7b1bf4e95cb3d733d48b442f93006e9712fd504e8b88d7a82e6e3bac9306a6b"
            )
        },
    )
    ret = moounit.send_command(
        ExtensionCommand(
            requested_search_result=RequestedSearchResultRequest(query=url)
        )
    )
    assert len(ret.requested_search_result.songs) == 1
    assert ret.requested_search_result.songs[0].song.title == "Never Gonna Give You Up"
    assert (
        ret.requested_search_result.songs[0].song.id
        == "app.moosync.spotify:spotify:track:4uLU6hMCjMI75M1A2tKUQC"
    )
    assert len(ret.requested_search_result.albums) == 0


def test_search_album_url_via_spotapi(moounit: Moounit):
    url = "https://open.spotify.com/intl-en/album/4C4LvbYS0pxXLW5sGD9EK5"
    _setup_self_contained_spotify_entry(
        moounit,
        cache_key=f"app.moosync.spotify.search:{url.lower()}",
        spotapi_body={
            "data": {
                "albumUnion": {
                    "name": "Whenever You Need Somebody",
                    "uri": "spotify:album:4C4LvbYS0pxXLW5sGD9EK5",
                    "coverArt": {
                        "sources": [{"url": "https://i.scdn.co/image/album_cover"}]
                    },
                    "tracksV2": {"items": []},
                }
            }
        },
        hashes={
            "getAlbum": (
                "0b6ce3511e1b02e4a40fa95440f992acbe85080eb308af9194322d708fc1914f"
            )
        },
    )
    ret = moounit.send_command(
        ExtensionCommand(
            requested_search_result=RequestedSearchResultRequest(query=url)
        )
    )
    assert len(ret.requested_search_result.albums) == 1
    assert (
        ret.requested_search_result.albums[0].album_name == "Whenever You Need Somebody"
    )
    assert (
        ret.requested_search_result.albums[0].album_id
        == "app.moosync.spotify:spotify:album:4C4LvbYS0pxXLW5sGD9EK5"
    )


def test_search_artist_url_via_spotapi(moounit: Moounit):
    url = "https://open.spotify.com/artist/0gxyHStUsqpMadRV0Di1Qt"
    _setup_self_contained_spotify_entry(
        moounit,
        cache_key=f"app.moosync.spotify.search:{url.lower()}",
        spotapi_body={
            "data": {
                "artistUnion": {
                    "uri": "spotify:artist:0gxyHStUsqpMadRV0Di1Qt",
                    "profile": {"name": "Rick Astley"},
                    "visuals": {
                        "avatarImage": {
                            "sources": [
                                {"url": "https://i.scdn.co/image/artist_avatar"}
                            ]
                        }
                    },
                }
            }
        },
        hashes={
            "queryArtistOverview": (
                "eafb1620d783ece118e72fbfede2b0064483e029d3c1aafafa1c2de0e25a89e7"
            )
        },
    )
    ret = moounit.send_command(
        ExtensionCommand(
            requested_search_result=RequestedSearchResultRequest(query=url)
        )
    )
    assert len(ret.requested_search_result.artists) == 1
    assert ret.requested_search_result.artists[0].artist_name == "Rick Astley"
    assert (
        ret.requested_search_result.artists[0].artist_id
        == "app.moosync.spotify:spotify:artist:0gxyHStUsqpMadRV0Di1Qt"
    )


def test_search_playlist_url_via_spotapi(moounit: Moounit):
    url = "https://open.spotify.com/playlist/37i9dQZF1E8UJ1xRHXd2z2"
    _setup_self_contained_spotify_entry(
        moounit,
        cache_key=f"app.moosync.spotify.search:{url.lower()}",
        spotapi_body={
            "data": {
                "playlistV2": {
                    "name": "Never Gonna Give You Up Radio",
                    "uri": "spotify:playlist:37i9dQZF1E8UJ1xRHXd2z2",
                    "images": {
                        "items": [
                            {
                                "sources": [
                                    {"url": "https://i.scdn.co/image/playlist_cover"}
                                ]
                            }
                        ]
                    },
                    "content": {"items": []},
                }
            }
        },
        hashes={
            "fetchPlaylistContents": (
                "21ea11a6ac75a5f3e01fd365d29c18e0a4a8b7dc09f89bbb5d73910190c6acaf"
            )
        },
    )
    ret = moounit.send_command(
        ExtensionCommand(
            requested_search_result=RequestedSearchResultRequest(query=url)
        )
    )
    assert len(ret.requested_search_result.playlists) == 1
    assert (
        ret.requested_search_result.playlists[0].playlist_name
        == "Never Gonna Give You Up Radio"
    )
    assert (
        ret.requested_search_result.playlists[0].playlist_id
        == "app.moosync.spotify:spotify:playlist:37i9dQZF1E8UJ1xRHXd2z2"
    )


def _sample_official_track(
    track_id: str,
    title: str,
    artist_name: str,
    album_name: str,
    duration_ms: int,
) -> dict:
    return {
        "album": {
            "album_type": "single",
            "artists": [
                {
                    "external_urls": {"spotify": "https://open.spotify.com/artist/a1"},
                    "href": "https://api.spotify.com/v1/artists/a1",
                    "id": "a1",
                    "name": artist_name,
                    "type": "artist",
                    "uri": "spotify:artist:a1",
                }
            ],
            "available_markets": ["US"],
            "external_urls": {"spotify": "https://open.spotify.com/album/alb1"},
            "href": "https://api.spotify.com/v1/albums/alb1",
            "id": "alb1",
            "images": [],
            "name": album_name,
            "release_date": "2020-01-01",
            "release_date_precision": "day",
            "type": "album",
            "uri": "spotify:album:alb1",
        },
        "artists": [
            {
                "external_urls": {"spotify": "https://open.spotify.com/artist/a1"},
                "href": "https://api.spotify.com/v1/artists/a1",
                "id": "a1",
                "name": artist_name,
                "type": "artist",
                "uri": "spotify:artist:a1",
            }
        ],
        "available_markets": ["US"],
        "disc_number": 1,
        "duration_ms": duration_ms,
        "explicit": False,
        "external_ids": {},
        "external_urls": {"spotify": f"https://open.spotify.com/track/{track_id}"},
        "href": f"https://api.spotify.com/v1/tracks/{track_id}",
        "id": track_id,
        "is_local": False,
        "name": title,
        "popularity": 50,
        "preview_url": None,
        "track_number": 1,
        "type": "track",
        "uri": f"spotify:track:{track_id}",
    }


def test_playback_details_unavailable_when_not_premium(moounit: Moounit):
    _setup_self_contained_spotify_entry(moounit)
    with pytest.raises(Exception) as exc_info:
        moounit.send_command(
            ExtensionCommand(
                playback_details_requested=PlaybackDetailsRequestedRequest(
                    song=Song(
                        song=InnerSong(
                            id="app.moosync.tidal:track:92712705",
                            title="Wildfire",
                            extension="app.moosync.tidal",
                        ),
                        artists=[Artist(artist_name="Fairlane")],
                    )
                )
            )
        )
    assert "unavailable" in str(exc_info.value).lower()


def test_playback_details_own_track_when_soloist_ready(moounit: Moounit):
    entry = _boot_soloist_entry(moounit)
    ret = entry.send_command(
        ExtensionCommand(
            playback_details_requested=PlaybackDetailsRequestedRequest(
                song=Song(
                    song=InnerSong(
                        id="app.moosync.spotify:spotify:track:4uLU6hMCjMI75M1A2tKUQC",
                        title="Never Gonna Give You Up",
                        extension="app.moosync.spotify",
                        duration=Duration(seconds=213),
                    )
                )
            )
        )
    )
    resp = ret.playback_details_requested
    assert resp.url == "spotify:track:4uLU6hMCjMI75M1A2tKUQC"
    assert resp.cache_key == "spotify:4uLU6hMCjMI75M1A2tKUQC"
    assert resp.duration.seconds == 213


def test_playback_details_fallback_search_by_artist_and_title(moounit: Moounit):
    entry = _boot_soloist_entry(moounit)
    cache_key = "fallback_playback:wildfire fairlane"
    entry.expect_command(
        MainCommand(get_cache=GetCacheRequest(key=cache_key)),
        MainCommandResponse(get_cache=GetCacheResponse()),
        times=1,
    )
    entry.expect_command(
        MainCommand(get_network_status=GetNetworkStatusRequest()),
        MainCommandResponse(
            get_network_status=GetNetworkStatusResponse(is_online=True)
        ),
        times=1,
    )
    search_payload = {
        "tracks": {
            "href": "https://api.spotify.com/v1/search",
            "items": [
                _sample_official_track(
                    "remixTrackId1234567890",
                    "Wildfire (Remix)",
                    "Fairlane",
                    "Wildfire",
                    217000,
                ),
                _sample_official_track(
                    "exactTrackId1234567890",
                    "Wildfire",
                    "Fairlane",
                    "Wildfire",
                    217000,
                ),
            ],
            "limit": 10,
            "next": None,
            "offset": 0,
            "previous": None,
            "total": 2,
        }
    }
    entry.replay_ignore(request=BatchHttpRequest(), ignore_fields=["requests"])
    entry.expect_command(
        MainCommand(batch_http_request=BatchHttpRequest()),
        MainCommandResponse(
            batch_http_request=BatchHttpResponse(
                responses=[
                    HttpResult(
                        response=HttpResponse(
                            status_code=200,
                            body=json.dumps(search_payload).encode("utf-8"),
                        )
                    )
                ]
            )
        ),
        times=1,
    )
    entry.replay_ignore(
        request=SetCacheRequest(), ignore_fields=["data", "ttl_seconds"]
    )
    entry.expect_command(
        MainCommand(set_cache=SetCacheRequest(key=cache_key)),
        MainCommandResponse(set_cache=SetCacheResponse(success=True)),
        times=1,
    )

    ret = entry.send_command(
        ExtensionCommand(
            playback_details_requested=PlaybackDetailsRequestedRequest(
                song=Song(
                    song=InnerSong(
                        id="app.moosync.tidal:track:92712705",
                        title="Wildfire",
                        extension="app.moosync.tidal",
                        duration=Duration(seconds=217),
                    ),
                    album=Album(album_name="Wildfire"),
                    artists=[
                        Artist(artist_name="Fairlane"),
                        Artist(artist_name="Nevve"),
                    ],
                )
            )
        )
    )
    resp = ret.playback_details_requested
    assert resp.url == "spotify:track:exactTrackId1234567890"
    assert resp.cache_key == "spotify:exactTrackId1234567890"
    assert resp.duration.seconds == 217

    cached_json = json.dumps(
        {
            "url": "spotify:track:exactTrackId1234567890",
            "cache_key": "spotify:exactTrackId1234567890",
            "duration": {"seconds": 217, "nanos": 0},
        }
    ).encode("utf-8")
    entry.expect_command(
        MainCommand(get_cache=GetCacheRequest(key=cache_key)),
        MainCommandResponse(get_cache=GetCacheResponse(data=cached_json)),
        times=1,
    )
    cached_ret = entry.send_command(
        ExtensionCommand(
            playback_details_requested=PlaybackDetailsRequestedRequest(
                song=Song(
                    song=InnerSong(
                        id="app.moosync.tidal:track:92712705",
                        title="Wildfire",
                        extension="app.moosync.tidal",
                        duration=Duration(seconds=217),
                    ),
                    artists=[Artist(artist_name="Fairlane")],
                )
            )
        )
    )
    assert (
        cached_ret.playback_details_requested.url
        == "spotify:track:exactTrackId1234567890"
    )


def test_playback_details_fallback_cache_hit_offline(moounit: Moounit):
    entry = _boot_soloist_entry(moounit)
    cache_key = "fallback_playback:wildfire fairlane"
    cached_json = json.dumps(
        {
            "url": "spotify:track:cachedOfflineTrack123",
            "cache_key": "spotify:cachedOfflineTrack123",
            "duration": {"seconds": 217, "nanos": 0},
        }
    ).encode("utf-8")
    entry.expect_command(
        MainCommand(get_cache=GetCacheRequest(key=cache_key)),
        MainCommandResponse(get_cache=GetCacheResponse(data=cached_json)),
        times=1,
    )

    ret = entry.send_command(
        ExtensionCommand(
            playback_details_requested=PlaybackDetailsRequestedRequest(
                song=Song(
                    song=InnerSong(
                        id="app.moosync.tidal:track:92712705",
                        title="Wildfire",
                        extension="app.moosync.tidal",
                    ),
                    artists=[Artist(artist_name="Fairlane")],
                )
            )
        )
    )
    resp = ret.playback_details_requested
    assert resp.url == "spotify:track:cachedOfflineTrack123"
    assert resp.cache_key == "spotify:cachedOfflineTrack123"
    assert resp.duration.seconds == 217


def test_playback_details_foreign_without_title_rejected(moounit: Moounit):
    entry = _boot_soloist_entry(moounit)
    with pytest.raises(Exception) as exc_info:
        entry.send_command(
            ExtensionCommand(
                playback_details_requested=PlaybackDetailsRequestedRequest(
                    song=Song(
                        song=InnerSong(
                            id="app.moosync.tidal:track:92712705",
                            extension="app.moosync.tidal",
                        )
                    )
                )
            )
        )
    assert "without title" in str(exc_info.value)


def test_recommendations_spotapi_resolves_foreign_seed_and_validates_skip_ids(
    entry: Moounit,
):
    _ignore_spotapi_dynamic_fields(entry)
    related = [
        Song(
            song=InnerSong(
                id="app.moosync.youtube.js:dQw4w9WgXcQ",
                title="Never Gonna Give You Up",
                extension="app.moosync.youtube.js",
            ),
            artists=[
                Artist(
                    artist_id="app.moosync.youtube.js:UCuAXFkgsw1L7xaCfnd5JJOw",
                    artist_name="Rick Astley",
                )
            ],
        )
    ]

    ret = entry.send_command(
        ExtensionCommand(
            requested_recommendations=RequestedRecommendationsRequest(
                related_songs=related,
                context=RecommendationContext.RECOMMENDATION_CONTEXT_AUTOPLAY,
                exclude_song_ids=[
                    "app.moosync.spotify:0VjIjW4GlUZAMYd2vXMi3b",
                    "local:not-a-spotify-id",
                    "spotify:track:tooShort",
                ],
                exclude_titles_artists=["together forever|rick astley"],
                limit=5,
            )
        )
    )
    songs = ret.requested_recommendations.songs
    assert len(songs) == 5
    for song in songs:
        assert song.song.id.startswith("app.moosync.spotify:")
        assert "0VjIjW4GlUZAMYd2vXMi3b" not in song.song.id
        assert song.song.title.lower() != "together forever"
        assert song.song.title
