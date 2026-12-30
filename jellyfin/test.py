# pylint: disable=no-member,unused-import,too-many-arguments,too-many-positional-arguments,redefined-outer-name,too-many-lines
import json
import pytest
from google.protobuf.json_format import ParseDict
from google.protobuf.struct_pb2 import Struct, Value

from core.types.protos.extensions_pb2 import (
    BatchHttpRequest,
    BatchHttpResponse,
    ContextMenuActionRequest,
    CustomRequest,
    ExtensionAccountDetail,
    ExtensionCommand,
    ExtensionProviderScope,
    GetAnalyticsRequest,
    GetAnalyticsResponse,
    GetCacheRequest,
    GetCacheResponse,
    GetListeningHistoryRequest,
    GetListeningHistoryResponse,
    GetNetworkStatusRequest,
    GetNetworkStatusResponse,
    GetPreferenceRequest,
    GetPreferenceResponse,
    GetRemoteUrlRequest,
    GetSecureRequest,
    GetSecureResponse,
    GetTopArtistsRequest,
    GetTopArtistsResponse,
    HttpRequest,
    HttpResponse,
    HttpResult,
    MainCommand,
    MainCommandResponse,
    PerformAccountLoginRequest,
    PlaybackDetailsRequestedRequest,
    PlaybackDetailsRequestedResponse,
    PlayerState,
    PlayerStateChangedRequest,
    PreferenceData,
    RecommendationContext,
    RegisterOauthRequest,
    RegisterOauthResponse,
    RegisterUserPreferenceRequest,
    RegisterUserPreferenceResponse,
    RequestedAlbumSongsRequest,
    RequestedArtistSongsRequest,
    RequestedCoverArtRequest,
    RequestedLyricsRequest,
    RequestedPlaylistContextMenuRequest,
    RequestedPlaylistSongsRequest,
    RequestedPlaylistsRequest,
    RequestedRecommendationsRequest,
    RequestedSearchResultRequest,
    RequestedSongContextMenuRequest,
    RequestedSongFromIdRequest,
    ScrobbleRequest,
    SeekedRequest,
    SetAccountRequest,
    SetAccountResponse,
    SetCacheRequest,
    SetCacheResponse,
    SetSecureRequest,
    SetSecureResponse,
    SongChangedRequest,
)
from core.types.protos.songs_pb2 import (
    Album,
    AnalyticsQueryOptions,
    AnalyticsSortBy,
    Artist,
    InnerSong,
    PlaybackUrl,
    Playlist,
    SearchResult,
    Song,
    SongAnalytics,
)
from moounit import Moounit

PKG = "app.moosync.jellyfin"
SERVER_URL = "http://127.0.0.1:8096"
SERVER_ID = "b5c130a300c545a8a566905707a0e97a"
USERNAME = "moosync_test"
PASSWORD = "TestPassword123!"
API_KEY = "07d7ef7dd62e4607b3e1bb2a94bffaf9"
USER_ID = "27083bb59ab64703b1dc998d77b56767"

SONG_ID = "d5ef2ab308435e2ff69afec808050318"
SONG_NAME = "Midnight Highway"
FLAC_SONG_ID = "0ad64b46b61f9253d081709472912d86"
UNSYNCED_LYRIC_SONG_ID = "ce4ffed8410407337869b57c0d156259"
ALBUM_ID = "4c62e27365e180d0d6f7ac6b2bcab5ea"
ALBUM_NAME = "Neon Horizons"
COMP_ALBUM_NAME = "Moosync Anthology"
ARTIST_ID = "a8f0eb88b092aec4f6fb7f43b43a6039"
ARTIST_NAME = "Synthwave Collective"
PLAYLIST_ID = "38b85fd74fc04f3af1bf30f1935c3fc0"
PLAYLIST_NAME = "Moosync Chill Mix"


def _pref_resp(key: str, val: str | bool | None) -> MainCommandResponse:
    if val is None:
        return MainCommandResponse(
            get_preference=GetPreferenceResponse(data=PreferenceData(key=key))
        )
    v = Value(bool_value=val) if isinstance(val, bool) else Value(string_value=val)
    return MainCommandResponse(
        get_preference=GetPreferenceResponse(data=PreferenceData(key=key, value=v))
    )


def _secure_resp(key: str, val: str | None) -> MainCommandResponse:
    if val is None:
        return MainCommandResponse(
            get_secure=GetSecureResponse(data=PreferenceData(key=key))
        )
    return MainCommandResponse(
        get_secure=GetSecureResponse(
            data=PreferenceData(key=key, value=Value(string_value=val))
        )
    )


def _stub_common_host_cmds(moounit: Moounit):
    moounit.replay_ignore(
        request=MainCommand(),
        ignore_fields=[
            "batch_http_request.requests.headers.Authorization",
            "batch_http_request.requests.headers.X-Emby-Token",
            "batch_http_request.requests.body",
            "set_secure.data.value.string_value",
            "register_user_preference.prefs",
            "set_account.account",
        ],
    )
    moounit.replay_ignore(
        request=BatchHttpRequest(),
        ignore_fields=[
            "headers.Authorization",
            "headers.X-Emby-Token",
            "body",
        ],
    )
    moounit.replay_ignore(
        request=SetCacheRequest(),
        ignore_fields=["data"],
    )
    moounit.expect_command(
        MainCommand(register_oauth=RegisterOauthRequest(url="jellyfinquickconnect")),
        MainCommandResponse(register_oauth=RegisterOauthResponse(success=True)),
        times=-1,
    )


def _stub_prefs(
    moounit: Moounit,
    server_url: str = SERVER_URL,
    username: str = USERNAME,
    password: str = PASSWORD,
    api_key: str = "",
    audio_quality: str = "original",
    virtual_playlists: bool = True,
    playback_reporting: bool = True,
    cross_provider_metadata: bool = True,
    fallback_playback: bool = False,
    session_json: str | None = None,
):
    prefs = {
        "jellyfin_server_url": server_url,
        "jellyfin_username": username,
        "jellyfin_password": "",
        "jellyfin_api_key": "",
        "jellyfin_music_library": "all",
        "jellyfin_audio_quality": audio_quality,
        "jellyfin_virtual_playlists": virtual_playlists,
        "jellyfin_playback_reporting": playback_reporting,
        "jellyfin_cross_provider_metadata": cross_provider_metadata,
        "jellyfin_fallback_playback": fallback_playback,
    }
    for k, v in prefs.items():
        moounit.expect_command(
            MainCommand(
                get_preference=GetPreferenceRequest(data=PreferenceData(key=k))
            ),
            _pref_resp(k, v),
            times=-1,
        )
    moounit.expect_command(
        MainCommand(
            get_secure=GetSecureRequest(data=PreferenceData(key="jellyfin_password"))
        ),
        _secure_resp("jellyfin_password", password or None),
        times=-1,
    )
    moounit.expect_command(
        MainCommand(
            get_secure=GetSecureRequest(data=PreferenceData(key="jellyfin_api_key"))
        ),
        _secure_resp("jellyfin_api_key", api_key or None),
        times=-1,
    )
    session_val = (
        Value(struct_value=ParseDict(json.loads(session_json), Struct()))
        if session_json is not None
        else None
    )
    moounit.expect_command(
        MainCommand(
            get_secure=GetSecureRequest(data=PreferenceData(key="jellyfin_session"))
        ),
        MainCommandResponse(
            get_secure=GetSecureResponse(
                data=PreferenceData(key="jellyfin_session", value=session_val)
            )
        ),
        times=-1,
    )


@pytest.fixture
def unconfigured_entry(moounit: Moounit):
    _stub_common_host_cmds(moounit)
    _stub_prefs(moounit, server_url="", username="", password="", api_key="")
    moounit.call_entry()
    return moounit


@pytest.fixture
def logged_in_entry(moounit: Moounit):
    _stub_common_host_cmds(moounit)
    _stub_prefs(moounit)
    moounit.call_entry()
    resp = moounit.send_command(
        ExtensionCommand(
            perform_account_login=PerformAccountLoginRequest(
                account_id="jellyfin", login_status=True
            )
        )
    )
    assert resp.HasField("perform_account_login")
    return moounit


def test_get_provider_scopes(unconfigured_entry: Moounit):
    scopes = sorted(s.scope for s in unconfigured_entry.manifest.scopes)
    expected = sorted(
        [
            ExtensionProviderScope.ACCOUNTS,
            ExtensionProviderScope.SEARCH,
            ExtensionProviderScope.PLAYLISTS,
            ExtensionProviderScope.PLAYLIST_SONGS,
            ExtensionProviderScope.ALBUM_SONGS,
            ExtensionProviderScope.ARTIST_SONGS,
            ExtensionProviderScope.PLAYBACK_DETAILS,
            ExtensionProviderScope.RECOMMENDATIONS,
            ExtensionProviderScope.ANALYTICS,
            ExtensionProviderScope.COVER_ART,
            ExtensionProviderScope.LYRICS,
            ExtensionProviderScope.SCROBBLE,
            ExtensionProviderScope.PLAYER_DATA_EVENTS,
            ExtensionProviderScope.PLAYER_UI_EVENTS,
            ExtensionProviderScope.SONG_CONTEXT_MENU,
            ExtensionProviderScope.PLAYLIST_CONTEXT_MENU,
        ]
    )
    assert scopes == expected


def test_missing_config_guidance(unconfigured_entry: Moounit):
    resp = unconfigured_entry.send_command(
        ExtensionCommand(
            perform_account_login=PerformAccountLoginRequest(
                account_id="jellyfin", login_status=True
            )
        )
    )
    assert resp.HasField("perform_account_login")
    assert "Server URL" in resp.perform_account_login.extra_content


def test_login_username_password_and_logout(moounit: Moounit):
    _stub_common_host_cmds(moounit)
    _stub_prefs(moounit)
    moounit.call_entry()

    login_resp = moounit.send_command(
        ExtensionCommand(
            perform_account_login=PerformAccountLoginRequest(
                account_id="jellyfin", login_status=True
            )
        )
    )
    assert login_resp.HasField("perform_account_login")
    assert "Connected" in login_resp.perform_account_login.extra_content

    logout_resp = moounit.send_command(
        ExtensionCommand(
            perform_account_login=PerformAccountLoginRequest(
                account_id="jellyfin", login_status=False
            )
        )
    )
    assert logout_resp.HasField("perform_account_login")


def test_login_api_key(moounit: Moounit):
    _stub_common_host_cmds(moounit)
    _stub_prefs(moounit, username=USERNAME, password="", api_key=API_KEY)
    moounit.call_entry()

    resp = moounit.send_command(
        ExtensionCommand(
            perform_account_login=PerformAccountLoginRequest(
                account_id="jellyfin", login_status=True
            )
        )
    )
    assert resp.HasField("perform_account_login")
    assert "API Key" in resp.perform_account_login.extra_content


def test_quick_connect_initiate(moounit: Moounit):
    _stub_common_host_cmds(moounit)
    _stub_prefs(moounit, username="", password="", api_key="")
    moounit.call_entry()

    resp = moounit.send_command(
        ExtensionCommand(
            perform_account_login=PerformAccountLoginRequest(
                account_id="jellyfin", login_status=True
            )
        )
    )
    assert resp.HasField("perform_account_login")
    assert resp.perform_account_login.url.endswith("#!/mypreferencesquickconnect")
    assert len(resp.perform_account_login.device_code) >= 4


def test_search(logged_in_entry: Moounit):
    ret = logged_in_entry.send_command(
        ExtensionCommand(
            requested_search_result=RequestedSearchResultRequest(query="Midnight")
        )
    )
    assert ret.HasField("requested_search_result")
    titles = [s.song.title for s in ret.requested_search_result.songs]
    assert SONG_NAME in titles
    matched = next(
        s for s in ret.requested_search_result.songs if s.song.title == SONG_NAME
    )
    assert matched.song.id == f"{PKG}:{SONG_ID}"
    assert matched.song.duration.seconds == 5
    assert matched.album.album_name == ALBUM_NAME
    assert matched.artists[0].artist_name == ARTIST_NAME


def test_requested_playlists(logged_in_entry: Moounit):
    ret = logged_in_entry.send_command(
        ExtensionCommand(requested_playlists=RequestedPlaylistsRequest(refresh=True))
    )
    assert ret.HasField("requested_playlists")
    names = [p.playlist_name for p in ret.requested_playlists.playlists]
    for expected in [
        "All Songs",
        "Favorites",
        "Recently Added",
        "Most Played",
        PLAYLIST_NAME,
        "Test Favorites Mix",
    ]:
        assert expected in names


def test_playlist_songs_real_and_virtual(logged_in_entry: Moounit):
    real = logged_in_entry.send_command(
        ExtensionCommand(
            requested_playlist_songs=RequestedPlaylistSongsRequest(
                id=f"{PKG}:{PLAYLIST_ID}", refresh=True
            )
        )
    )
    assert real.HasField("requested_playlist_songs")
    assert len(real.requested_playlist_songs.songs) == 8

    all_songs = logged_in_entry.send_command(
        ExtensionCommand(
            requested_playlist_songs=RequestedPlaylistSongsRequest(
                id=f"{PKG}:virtual:all_songs", refresh=True
            )
        )
    )
    assert len(all_songs.requested_playlist_songs.songs) == 50

    favs = logged_in_entry.send_command(
        ExtensionCommand(
            requested_playlist_songs=RequestedPlaylistSongsRequest(
                id=f"{PKG}:virtual:favorites", refresh=True
            )
        )
    )
    assert len(favs.requested_playlist_songs.songs) == 5

    recent = logged_in_entry.send_command(
        ExtensionCommand(
            requested_playlist_songs=RequestedPlaylistSongsRequest(
                id=f"{PKG}:virtual:recently_added", refresh=True
            )
        )
    )
    assert len(recent.requested_playlist_songs.songs) == 50

    most_played = logged_in_entry.send_command(
        ExtensionCommand(
            requested_playlist_songs=RequestedPlaylistSongsRequest(
                id=f"{PKG}:virtual:most_played", refresh=True
            )
        )
    )
    assert len(most_played.requested_playlist_songs.songs) == 50


def test_album_songs_by_id_and_name(logged_in_entry: Moounit):
    by_id = logged_in_entry.send_command(
        ExtensionCommand(
            requested_album_songs=RequestedAlbumSongsRequest(
                album=Album(
                    album_id=f"{PKG}:{ALBUM_ID}", album_name=ALBUM_NAME, extension=PKG
                )
            )
        )
    )
    assert by_id.HasField("requested_album_songs")
    assert len(by_id.requested_album_songs.songs) == 8
    assert by_id.requested_album_songs.songs[0].song.title == SONG_NAME

    by_name = logged_in_entry.send_command(
        ExtensionCommand(
            requested_album_songs=RequestedAlbumSongsRequest(
                album=Album(album_name=COMP_ALBUM_NAME)
            )
        )
    )
    assert len(by_name.requested_album_songs.songs) == 10


def test_artist_songs_by_id_and_name(logged_in_entry: Moounit):
    by_id = logged_in_entry.send_command(
        ExtensionCommand(
            requested_artist_songs=RequestedArtistSongsRequest(
                artist=Artist(
                    artist_id=f"{PKG}:{ARTIST_ID}",
                    artist_name=ARTIST_NAME,
                    extension=PKG,
                )
            )
        )
    )
    assert by_id.HasField("requested_artist_songs")
    assert len(by_id.requested_artist_songs.songs) >= 8

    by_name = logged_in_entry.send_command(
        ExtensionCommand(
            requested_artist_songs=RequestedArtistSongsRequest(
                artist=Artist(artist_name=ARTIST_NAME)
            )
        )
    )
    assert len(by_name.requested_artist_songs.songs) >= 8


def test_playback_details_original(logged_in_entry: Moounit):
    logged_in_entry.expect_command(
        MainCommand(
            set_cache=SetCacheRequest(key=f"playback_offline:{SONG_ID}:original")
        ),
        MainCommandResponse(set_cache=SetCacheResponse(success=True)),
        times=1,
    )
    ret = logged_in_entry.send_command(
        ExtensionCommand(
            playback_details_requested=PlaybackDetailsRequestedRequest(
                song=Song(
                    song=InnerSong(
                        id=f"{PKG}:{SONG_ID}",
                        playback_url=PlaybackUrl(url=f"extension://{PKG}/{SONG_ID}"),
                        extension=PKG,
                    )
                )
            )
        )
    )
    assert ret.HasField("playback_details_requested")
    assert ret.playback_details_requested.url.startswith(
        f"{SERVER_URL}/Audio/{SONG_ID}/stream?static=true&api_key="
    )
    assert ret.playback_details_requested.cache_key == f"jellyfin:{SONG_ID}:original"


def test_playback_details_transcoded(moounit: Moounit):
    _stub_common_host_cmds(moounit)
    _stub_prefs(moounit, audio_quality="192")
    moounit.call_entry()
    moounit.send_command(
        ExtensionCommand(
            perform_account_login=PerformAccountLoginRequest(
                account_id="jellyfin", login_status=True
            )
        )
    )
    moounit.expect_command(
        MainCommand(
            set_cache=SetCacheRequest(key=f"playback_offline:{FLAC_SONG_ID}:192")
        ),
        MainCommandResponse(set_cache=SetCacheResponse(success=True)),
        times=1,
    )
    ret = moounit.send_command(
        ExtensionCommand(
            playback_details_requested=PlaybackDetailsRequestedRequest(
                song=Song(
                    song=InnerSong(
                        id=f"{PKG}:{FLAC_SONG_ID}",
                        extension=PKG,
                    )
                )
            )
        )
    )
    assert ret.HasField("playback_details_requested")
    url = ret.playback_details_requested.url
    assert f"/Audio/{FLAC_SONG_ID}/universal?" in url
    assert "MaxStreamingBitrate=192000" in url
    assert "AudioCodec=mp3" in url
    assert ret.playback_details_requested.cache_key == f"jellyfin:{FLAC_SONG_ID}:192"


def test_custom_request_and_song_from_id_and_remote_url(logged_in_entry: Moounit):
    custom = logged_in_entry.send_command(
        ExtensionCommand(
            custom_request=CustomRequest(request_id=f"extension://{PKG}/{SONG_ID}")
        )
    )
    assert custom.custom_request.redirect_url.startswith(
        f"{SERVER_URL}/Audio/{SONG_ID}/stream?static=true&api_key="
    )

    by_id = logged_in_entry.send_command(
        ExtensionCommand(
            requested_song_from_id=RequestedSongFromIdRequest(id=f"{PKG}:{SONG_ID}")
        )
    )
    assert by_id.requested_song_from_id.song.song.title == SONG_NAME
    assert by_id.requested_song_from_id.song.song.id == f"{PKG}:{SONG_ID}"

    remote = logged_in_entry.send_command(
        ExtensionCommand(
            get_remote_url=GetRemoteUrlRequest(
                song=Song(song=InnerSong(id=f"{PKG}:{SONG_ID}"))
            )
        )
    )
    assert remote.get_remote_url.url == (
        f"{SERVER_URL}/web/index.html#!/details?id={SONG_ID}&serverId={SERVER_ID}"
    )


def test_recommendations_autoplay_and_explore(logged_in_entry: Moounit):
    logged_in_entry.replay_ignore(
        request=SetCacheRequest(), ignore_fields=["key", "data", "ttl_seconds"]
    )
    logged_in_entry.replay_ignore(
        request=GetListeningHistoryRequest(), ignore_fields=["options"]
    )
    logged_in_entry.replay_ignore(
        request=GetTopArtistsRequest(), ignore_fields=["options"]
    )
    autoplay = logged_in_entry.send_command(
        ExtensionCommand(
            requested_recommendations=RequestedRecommendationsRequest(
                refresh=True,
                related_songs=[
                    Song(
                        song=InnerSong(
                            id=f"{PKG}:{SONG_ID}",
                            title=SONG_NAME,
                            extension=PKG,
                        )
                    )
                ],
            )
        )
    )
    assert autoplay.HasField("requested_recommendations")
    assert len(autoplay.requested_recommendations.songs) >= 5

    logged_in_entry.expect_command(
        MainCommand(
            get_analytics=GetAnalyticsRequest(
                options=AnalyticsQueryOptions(
                    limit=15,
                    sort_by=AnalyticsSortBy.AFFINITY,
                    extension=PKG,
                    exclude_skipped=True,
                    exclude_dismissed=True,
                )
            )
        ),
        MainCommandResponse(get_analytics=GetAnalyticsResponse(songs=[])),
        times=1,
    )
    logged_in_entry.expect_command(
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
        MainCommandResponse(get_analytics=GetAnalyticsResponse(songs=[])),
        times=1,
    )
    explore = logged_in_entry.send_command(
        ExtensionCommand(
            requested_recommendations=RequestedRecommendationsRequest(refresh=True)
        )
    )
    assert explore.HasField("requested_recommendations")
    assert len(explore.requested_recommendations.songs) >= 5

    cached_json = json.dumps(
        {
            "songs": [
                {
                    "song": {
                        "id": "excl0000000000000000000000000001",
                        "title": "Excluded Id Track",
                        "type": 1,
                    },
                    "artists": [{"artist_name": "Artist Ex", "artist_song_count": 0.0}],
                    "genre": [],
                },
                {
                    "song": {
                        "id": "excl0000000000000000000000000002",
                        "title": "Excluded   Key   Track",
                        "type": 1,
                    },
                    "artists": [
                        {"artist_name": "Artist   Key", "artist_song_count": 0.0}
                    ],
                    "genre": [],
                },
                {
                    "song": {
                        "id": "good0000000000000000000000000001",
                        "title": "Fresh Jellyfin One",
                        "type": 1,
                    },
                    "artists": [
                        {"artist_name": "Artist One", "artist_song_count": 0.0}
                    ],
                    "genre": [],
                },
                {
                    "song": {
                        "id": "good0000000000000000000000000002",
                        "title": "Fresh Jellyfin Two",
                        "type": 1,
                    },
                    "artists": [
                        {"artist_name": "Artist Two", "artist_song_count": 0.0}
                    ],
                    "genre": [],
                },
            ]
        }
    ).encode("utf-8")
    logged_in_entry.expect_command(
        MainCommand(get_cache=GetCacheRequest(key="jf:e3bbbc84fbfdac9a:recs:explore")),
        MainCommandResponse(get_cache=GetCacheResponse(data=cached_json)),
        times=1,
    )
    filtered = logged_in_entry.send_command(
        ExtensionCommand(
            requested_recommendations=RequestedRecommendationsRequest(
                context=RecommendationContext.RECOMMENDATION_CONTEXT_EXPLORE,
                exclude_song_ids=[f"{PKG}:jellyfin:excl0000000000000000000000000001"],
                exclude_titles_artists=["excluded key track|artist key"],
                limit=1,
            )
        )
    )
    assert [s.song.title for s in filtered.requested_recommendations.songs] == [
        "Fresh Jellyfin One"
    ]


def test_cover_art_song_album_artist(logged_in_entry: Moounit):
    song_cov = logged_in_entry.send_command(
        ExtensionCommand(
            requested_cover_art=RequestedCoverArtRequest(
                song=Song(song=InnerSong(id=f"{PKG}:{SONG_ID}", extension=PKG))
            )
        )
    )
    assert len(song_cov.requested_cover_art.cover_urls) >= 1
    assert "/Images/Primary?maxWidth=1000" in song_cov.requested_cover_art.cover_urls[0]

    alb_cov = logged_in_entry.send_command(
        ExtensionCommand(
            requested_cover_art=RequestedCoverArtRequest(
                album=Album(
                    album_id=f"{PKG}:{ALBUM_ID}", album_name=ALBUM_NAME, extension=PKG
                )
            )
        )
    )
    assert len(alb_cov.requested_cover_art.cover_urls) >= 1

    art_cov = logged_in_entry.send_command(
        ExtensionCommand(
            requested_cover_art=RequestedCoverArtRequest(
                artist=Artist(
                    artist_id=f"{PKG}:{ARTIST_ID}",
                    artist_name=ARTIST_NAME,
                    extension=PKG,
                )
            )
        )
    )
    assert art_cov.HasField("requested_cover_art")


def test_lyrics_synced_and_unsynced(logged_in_entry: Moounit):
    synced = logged_in_entry.send_command(
        ExtensionCommand(
            requested_lyrics=RequestedLyricsRequest(
                song=Song(
                    song=InnerSong(
                        id=f"{PKG}:{SONG_ID}", title=SONG_NAME, extension=PKG
                    )
                )
            )
        )
    )
    assert synced.requested_lyrics.lyrics.is_synced is True
    assert (
        synced.requested_lyrics.lyrics.lines[0].text
        == "Driving down the midnight highway"
    )
    assert synced.requested_lyrics.lyrics.lines[0].time_ms == 500

    unsynced = logged_in_entry.send_command(
        ExtensionCommand(
            requested_lyrics=RequestedLyricsRequest(
                song=Song(
                    song=InnerSong(
                        id=f"{PKG}:{UNSYNCED_LYRIC_SONG_ID}",
                        title="Overture in 8-Bit",
                        extension=PKG,
                    )
                )
            )
        )
    )
    assert unsynced.requested_lyrics.lyrics.is_synced is False
    assert (
        unsynced.requested_lyrics.lyrics.lines[0].text
        == "Press start to hear the strings"
    )


def test_playback_reporting_and_scrobble(logged_in_entry: Moounit):
    song = Song(song=InnerSong(id=f"{PKG}:{SONG_ID}", title=SONG_NAME, extension=PKG))
    r1 = logged_in_entry.send_command(
        ExtensionCommand(song_changed=SongChangedRequest(song=song))
    )
    assert r1.HasField("song_changed")
    r2 = logged_in_entry.send_command(
        ExtensionCommand(seeked=SeekedRequest(position=2.5))
    )
    assert r2.HasField("seeked")
    r3 = logged_in_entry.send_command(
        ExtensionCommand(
            player_state_changed=PlayerStateChangedRequest(state=PlayerState.PAUSED)
        )
    )
    assert r3.HasField("player_state_changed")
    r4 = logged_in_entry.send_command(
        ExtensionCommand(scrobble=ScrobbleRequest(song=song))
    )
    assert r4.HasField("scrobble")
    r5 = logged_in_entry.send_command(
        ExtensionCommand(
            player_state_changed=PlayerStateChangedRequest(state=PlayerState.ENDED)
        )
    )
    assert r5.HasField("player_state_changed")


def test_context_menu_favorite_and_playlist_refresh(logged_in_entry: Moounit):
    song_menu = logged_in_entry.send_command(
        ExtensionCommand(
            requested_song_context_menu=RequestedSongContextMenuRequest(
                songs=[Song(song=InnerSong(id=f"{PKG}:{SONG_ID}", extension=PKG))]
            )
        )
    )
    assert song_menu.requested_song_context_menu.menu.name == "Unfavorite on Jellyfin"

    unfav = logged_in_entry.send_command(
        ExtensionCommand(
            context_menu_action=ContextMenuActionRequest(action_id=f"unfav:{SONG_ID}")
        )
    )
    assert unfav.HasField("context_menu_action")

    fav = logged_in_entry.send_command(
        ExtensionCommand(
            context_menu_action=ContextMenuActionRequest(action_id=f"fav:{SONG_ID}")
        )
    )
    assert fav.HasField("context_menu_action")

    pl_menu = logged_in_entry.send_command(
        ExtensionCommand(
            requested_playlist_context_menu=RequestedPlaylistContextMenuRequest(
                playlist=Playlist(playlist_id=f"{PKG}:{PLAYLIST_ID}", extension=PKG)
            )
        )
    )
    assert pl_menu.requested_playlist_context_menu.menu.name == "Refresh Playlist"

    ref = logged_in_entry.send_command(
        ExtensionCommand(
            context_menu_action=ContextMenuActionRequest(
                action_id=f"refresh_playlist:{PLAYLIST_ID}"
            )
        )
    )
    assert ref.HasField("context_menu_action")


def test_search_cache_hit(moounit: Moounit):
    _stub_common_host_cmds(moounit)
    saved_session = json.dumps(
        {
            "server_url": SERVER_URL,
            "access_token": "dummy_token",
            "user_id": USER_ID,
            "username": USERNAME,
            "server_id": SERVER_ID,
            "server_name": "test",
            "server_version": "12.4.0",
            "server_flavor": "Jellyfin",
            "device_id": "moosync-jellyfin-1",
            "auth_mode": "password",
        }
    )
    _stub_prefs(moounit, session_json=saved_session)
    cached_json = json.dumps(
        {
            "songs": [
                {
                    "song": {
                        "id": "cached_jf_1",
                        "title": "Cached Jellyfin Song",
                        "type": 1,
                    },
                    "artists": [],
                    "genre": [],
                }
            ],
            "playlists": [],
            "artists": [],
            "albums": [],
            "genres": [],
        }
    ).encode("utf-8")
    moounit.call_entry()
    moounit.expect_command(
        MainCommand(
            get_cache=GetCacheRequest(key="jf:e3bbbc84fbfdac9a:search:all:cached")
        ),
        MainCommandResponse(get_cache=GetCacheResponse(data=cached_json)),
    )

    ret = moounit.send_command(
        ExtensionCommand(
            requested_search_result=RequestedSearchResultRequest(query="cached")
        )
    )
    assert len(ret.requested_search_result.songs) == 1
    assert ret.requested_search_result.songs[0].song.title == "Cached Jellyfin Song"


def _setup_self_contained_jellyfin_entry(
    moounit: Moounit,
    session_json: str | None = None,
):
    moounit.replay_ignore(
        request=MainCommand(),
        ignore_fields=[
            "batch_http_request.requests.headers",
            "batch_http_request.requests.body",
            "set_secure.data.value.string_value",
            "register_user_preference.prefs",
        ],
    )
    moounit.replay_ignore(
        request=BatchHttpRequest(),
        ignore_fields=[
            "headers",
            "body",
        ],
    )
    if session_json is None:
        _stub_prefs(moounit, server_url="", username="", password="", api_key="")
    else:
        _stub_prefs(moounit, session_json=session_json)
        moounit.expect_command(
            MainCommand(
                batch_http_request=BatchHttpRequest(
                    requests=[
                        HttpRequest(
                            url=f"{SERVER_URL}/UserViews?userId={USER_ID}",
                            method="GET",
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
                                headers={
                                    "Content-Type": "application/json; charset=utf-8"
                                },
                                body=b'{"Items":[]}',
                            )
                        )
                    ]
                )
            ),
            times=1,
        )
    moounit.expect_command(
        MainCommand(
            set_account=SetAccountRequest(account=ExtensionAccountDetail(id="jellyfin"))
        ),
        MainCommandResponse(set_account=SetAccountResponse(success=True)),
        times=1,
    )
    moounit.replay_ignore(
        request=SetCacheRequest(),
        ignore_fields=["data"],
    )
    moounit.expect_command(
        MainCommand(register_oauth=RegisterOauthRequest(url="jellyfinquickconnect")),
        MainCommandResponse(register_oauth=RegisterOauthResponse(success=True)),
        times=1,
    )
    moounit.expect_command(
        MainCommand(register_user_preference=RegisterUserPreferenceRequest()),
        MainCommandResponse(
            register_user_preference=RegisterUserPreferenceResponse(success=True)
        ),
        times=1,
    )
    moounit.call_entry()


def test_search_ignores_foreign_urls_unconfigured(moounit: Moounit):
    _setup_self_contained_jellyfin_entry(moounit)
    for query in [
        "https://open.spotify.com/track/4uLU6hMCjMI75M1A2tKUQC",
        "spotify:track:4uLU6hMCjMI75M1A2tKUQC",
        "https://www.youtube.com/watch?v=dQw4w9WgXcQ",
        "http://other-jellyfin.local:8096/web/index.html#!/details?id=abc",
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


def test_search_jellyfin_urls_all_entity_types(moounit: Moounit):
    saved_session = json.dumps(
        {
            "server_url": SERVER_URL,
            "access_token": "dummy_token",
            "user_id": USER_ID,
            "username": USERNAME,
            "server_id": SERVER_ID,
            "server_name": "test",
            "server_version": "12.4.0",
            "server_flavor": "Jellyfin",
            "device_id": "moosync-jellyfin-1",
            "auth_mode": "password",
        }
    )
    _setup_self_contained_jellyfin_entry(moounit, session_json=saved_session)

    cases = [
        (
            f"{SERVER_URL}/web/index.html#!/details?id={SONG_ID}",
            SONG_ID,
            {"Id": SONG_ID, "Name": SONG_NAME, "Type": "Audio"},
            lambda r: len(r.songs) == 1 and r.songs[0].song.id == f"{PKG}:{SONG_ID}",
        ),
        (
            f"{SERVER_URL}/web/index.html#!/item?id={ALBUM_ID}",
            ALBUM_ID,
            {"Id": ALBUM_ID, "Name": ALBUM_NAME, "Type": "MusicAlbum"},
            lambda r: len(r.albums) == 1
            and r.albums[0].album_id == f"{PKG}:{ALBUM_ID}",
        ),
        (
            f"{SERVER_URL}/Audio/{ARTIST_ID}/stream",
            ARTIST_ID,
            {"Id": ARTIST_ID, "Name": ARTIST_NAME, "Type": "MusicArtist"},
            lambda r: len(r.artists) == 1
            and r.artists[0].artist_id == f"{PKG}:{ARTIST_ID}",
        ),
        (
            f"{SERVER_URL}/Items/{PLAYLIST_ID}",
            PLAYLIST_ID,
            {"Id": PLAYLIST_ID, "Name": PLAYLIST_NAME, "Type": "Playlist"},
            lambda r: len(r.playlists) == 1
            and r.playlists[0].playlist_id == f"{PKG}:{PLAYLIST_ID}",
        ),
    ]
    moounit.replay_ignore(
        request=SetCacheRequest(), ignore_fields=["data", "ttl_seconds"]
    )
    for query, item_id, payload, check in cases:
        cache_key = f"jf:e3bbbc84fbfdac9a:search:url:{item_id.lower()}"
        moounit.expect_command(
            MainCommand(get_cache=GetCacheRequest(key=cache_key)),
            MainCommandResponse(get_cache=GetCacheResponse()),
            times=1,
        )
        moounit.expect_command(
            MainCommand(
                batch_http_request=BatchHttpRequest(
                    requests=[
                        HttpRequest(
                            url=f"{SERVER_URL}/Items/{item_id}?userId={USER_ID}",
                            method="GET",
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
                                headers={
                                    "Content-Type": "application/json; charset=utf-8"
                                },
                                body=json.dumps(payload).encode("utf-8"),
                            )
                        )
                    ]
                )
            ),
            times=1,
        )
        moounit.expect_command(
            MainCommand(set_cache=SetCacheRequest(key=cache_key)),
            MainCommandResponse(set_cache=SetCacheResponse(success=True)),
            times=1,
        )
        ret = moounit.send_command(
            ExtensionCommand(
                requested_search_result=RequestedSearchResultRequest(query=query)
            )
        )
        assert check(ret.requested_search_result), f"Failed for {query}: {ret}"


def test_playback_details_offline_uses_cached_own_song(moounit: Moounit):
    _setup_self_contained_jellyfin_entry(moounit, session_json=None)
    cached_json = json.dumps(
        {
            "url": "https://jf.example/Audio/track-1/stream",
            "cache_key": "jellyfin:track-1:original",
        }
    ).encode("utf-8")
    moounit.expect_command(
        MainCommand(get_cache=GetCacheRequest(key="playback_offline:track-1:original")),
        MainCommandResponse(get_cache=GetCacheResponse(data=cached_json)),
        times=1,
    )

    ret = moounit.send_command(
        ExtensionCommand(
            playback_details_requested=PlaybackDetailsRequestedRequest(
                song=Song(
                    song=InnerSong(
                        id=f"{PKG}:track-1",
                        extension=PKG,
                    )
                )
            )
        )
    )
    resp = ret.playback_details_requested
    assert resp.url == "https://jf.example/Audio/track-1/stream"
    assert resp.cache_key == "jellyfin:track-1:original"
