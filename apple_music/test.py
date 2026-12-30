# pylint: disable=no-member,unused-import,too-many-lines
import json
import os
import re
import shutil
import subprocess
import sys
import time
import pytest
from google.protobuf.duration_pb2 import Duration
from google.protobuf.struct_pb2 import Value
import core.types.protos.extensions_pb2 as pb
from core.types.protos.extensions_pb2 import (
    BatchHttpRequest,
    BatchHttpResponse,
    CapturedWebviewKey,
    ExtensionAccountDetail,
    ExtensionCommand,
    ExtensionProviderScope,
    GetCacheRequest,
    GetCacheResponse,
    GetNetworkStatusRequest,
    GetNetworkStatusResponse,
    GetSecureRequest,
    GetSecureResponse,
    HttpRequest,
    HttpResponse,
    HttpResult,
    MainCommand,
    MainCommandResponse,
    OauthCallbackRequest,
    PerformAccountLoginRequest,
    PlaybackDetailsRequestedRequest,
    PlaybackDetailsRequestedResponse,
    PreferenceData,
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
    WebviewKeySelector,
    WebviewStorageKind,
)
from core.types.protos.songs_pb2 import (
    Album,
    AnalyticsQueryOptions,
    AnalyticsSortBy,
    Artist,
    InnerSong,
    SearchResult,
    Song,
    SongAnalytics,
)
import core.types.protos.preferences_pb2 as pref_pb
from moounit import Moounit


def load_env() -> dict[str, str]:
    env_vars: dict[str, str] = {}
    candidates = [
        os.path.join(os.path.dirname(__file__), ".env"),
        os.path.join(
            os.environ.get("BUILD_WORKSPACE_DIRECTORY", ""), "apple_music", ".env"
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
DUMMY_MEDIA_USER_TOKEN = "dummy_apple_music_media_user_token"

if IS_RECORD_MODE:
    MEDIA_USER_TOKEN = _ENV.get(
        "APPLE_MUSIC_MEDIA_USER_TOKEN",
        os.environ.get("APPLE_MUSIC_MEDIA_USER_TOKEN", ""),
    )
else:
    MEDIA_USER_TOKEN = DUMMY_MEDIA_USER_TOKEN


def update_env_file(token: str) -> None:
    workspace_dir = os.environ.get("BUILD_WORKSPACE_DIRECTORY", "")
    if workspace_dir:
        env_path = os.path.join(workspace_dir, "apple_music", ".env")
    else:
        env_path = os.path.join(os.path.dirname(__file__), ".env")
    lines: list[str] = []
    if os.path.exists(env_path):
        with open(env_path, "r", encoding="utf-8") as f:
            for line in f:
                if not line.startswith("APPLE_MUSIC_MEDIA_USER_TOKEN="):
                    lines.append(line.rstrip("\n"))
    lines.append(f"APPLE_MUSIC_MEDIA_USER_TOKEN={token}")
    with open(env_path, "w", encoding="utf-8") as f:
        f.write("\n".join(lines) + "\n")


def _register_common_mocks(moounit: Moounit) -> None:
    moounit.replay_ignore(
        request=BatchHttpRequest(),
        ignore_fields=[
            "requests.headers",
            "requests.body",
            "headers.user-agent",
            "headers.User-Agent",
            "headers.authorization",
            "headers.Authorization",
            "headers.media-user-token",
            "headers.music-user-token",
            "headers.Music-User-Token",
        ],
    )
    moounit.replay_ignore(
        request=MainCommand(),
        ignore_fields=[
            "set_secure.data.value.string_value",
            "set_cache.data",
        ],
    )
    moounit.replay_ignore(
        request=SetCacheRequest(),
        ignore_fields=["data"],
    )
    moounit.expect_command(
        MainCommand(register_oauth=RegisterOauthRequest(url="applemusic")),
        MainCommandResponse(register_oauth=RegisterOauthResponse(success=True)),
        times=-1,
    )
    moounit.expect_command(
        MainCommand(
            register_user_preference=RegisterUserPreferenceRequest(
                prefs=[
                    pref_pb.PreferenceItem(
                        pref_type=pref_pb.PreferenceType.PREFERENCE_TYPE_TEXT_INPUT_GROUP,
                        title="Media User Token",
                        id="media_user_token",
                        subtitle="Apple Music account media-user-token cookie",
                    ),
                ]
            )
        ),
        MainCommandResponse(register_user_preference=RegisterUserPreferenceResponse()),
        times=-1,
    )


@pytest.fixture
def entry(moounit: Moounit):
    _register_common_mocks(moounit)
    moounit.expect_command(
        MainCommand(
            get_secure=GetSecureRequest(data=PreferenceData(key="media_user_token"))
        ),
        MainCommandResponse(get_secure=GetSecureResponse(data=PreferenceData())),
    )
    moounit.expect_command(
        MainCommand(
            set_account=SetAccountRequest(
                account=ExtensionAccountDetail(
                    id="apple_music",
                    package_name="app.moosync.apple.music",
                    name="Apple Music",
                    bg_color="#FA233B",
                    logged_in=False,
                    icon="",
                )
            )
        ),
        MainCommandResponse(set_account=SetAccountResponse(success=True)),
    )
    moounit.call_entry()
    return moounit


@pytest.fixture
def authed_entry(moounit: Moounit):
    _register_common_mocks(moounit)
    moounit.expect_command(
        MainCommand(
            get_secure=GetSecureRequest(data=PreferenceData(key="media_user_token"))
        ),
        MainCommandResponse(
            get_secure=GetSecureResponse(
                data=PreferenceData(
                    key="media_user_token",
                    value=Value(string_value=MEDIA_USER_TOKEN),
                )
            )
        ),
    )
    moounit.call_entry()
    return moounit


def test_get_provider_scopes(entry: Moounit):
    scopes = sorted(s.scope for s in entry.manifest.scopes)

    assert len(scopes) == 9
    expected = sorted(
        [
            ExtensionProviderScope.SEARCH,
            ExtensionProviderScope.PLAYLISTS,
            ExtensionProviderScope.PLAYLIST_SONGS,
            ExtensionProviderScope.ALBUM_SONGS,
            ExtensionProviderScope.ARTIST_SONGS,
            ExtensionProviderScope.RECOMMENDATIONS,
            ExtensionProviderScope.PLAYBACK_DETAILS,
            ExtensionProviderScope.ACCOUNTS,
            ExtensionProviderScope.ANALYTICS,
        ]
    )
    assert scopes == expected


def test_manifest_webview_permissions(entry: Moounit):
    webview_keys = list(entry.manifest.permissions.webview_keys)
    assert len(webview_keys) == 1
    perm = webview_keys[0]
    assert perm.storage == WebviewStorageKind.WEBVIEW_STORAGE_COOKIE
    assert perm.origin == "https://music.apple.com"
    assert perm.key == "media-user-token"
    assert perm.justification


def test_login_flow(entry: Moounit):
    pre_account = entry.accounts.get("apple_music")
    assert pre_account is not None
    assert pre_account.logged_in is False

    ret = entry.send_command(
        ExtensionCommand(
            perform_account_login=PerformAccountLoginRequest(login_status=True)
        )
    )
    assert ret.HasField("perform_account_login")
    assert ret.perform_account_login.url == "https://music.apple.com/login"
    assert ret.perform_account_login.HasField("webview")
    webview = ret.perform_account_login.webview
    assert webview.auto_complete_on_keys is True
    assert list(webview.keys) == [
        WebviewKeySelector(
            storage=WebviewStorageKind.WEBVIEW_STORAGE_COOKIE,
            origin="https://music.apple.com",
            key="media-user-token",
        )
    ]

    token = MEDIA_USER_TOKEN
    if IS_RECORD_MODE and not token:
        print("\n" + "=" * 60, flush=True)
        print(">>> APPLE MUSIC LOGIN <<<", flush=True)
        print("Sign in at https://music.apple.com and copy the", flush=True)
        print("`media-user-token` cookie into 'apple_music/.auth_code'", flush=True)
        print("=" * 60, flush=True)

        code_file = os.path.join(
            os.environ.get("BUILD_WORKSPACE_DIRECTORY", ""),
            "apple_music",
            ".auth_code",
        )
        if not os.path.exists(os.path.dirname(code_file)):
            code_file = os.path.join(os.path.dirname(__file__), ".auth_code")
        if os.path.exists(code_file):
            os.remove(code_file)

        start_time = time.time()
        token = ""
        while time.time() - start_time < 600:
            if os.path.exists(code_file):
                with open(code_file, "r", encoding="utf-8") as f:
                    content = f.read().strip()
                if content:
                    token = content
                    break
            time.sleep(1)

        assert token, "Timed out waiting for Apple Music media-user-token"
        if os.path.exists(code_file):
            os.remove(code_file)

    cb_ret = entry.send_command(
        ExtensionCommand(
            oauth_callback=OauthCallbackRequest(
                callback_uri="https://music.apple.com/us/browse",
                captured_keys=[
                    CapturedWebviewKey(
                        storage=WebviewStorageKind.WEBVIEW_STORAGE_COOKIE,
                        origin="https://music.apple.com",
                        key="media-user-token",
                        value=token,
                    )
                ],
            )
        )
    )
    assert cb_ret.HasField("oauth_callback")

    if IS_RECORD_MODE and token:
        update_env_file(token)

    account = entry.accounts.get("apple_music")
    assert account is not None
    assert account.id == "apple_music"
    assert account.name == "Apple Music"
    assert account.package_name == "app.moosync.apple.music"
    assert account.bg_color == "#FA233B"
    assert account.logged_in is True
    assert account.username == "Apple Music User"

    pl_ret = entry.send_command(
        ExtensionCommand(requested_playlists=RequestedPlaylistsRequest())
    )
    assert pl_ret.HasField("requested_playlists")


def test_oauth_callback_without_captured_token_fails(entry: Moounit):
    with pytest.raises(Exception) as exc_info:
        entry.send_command(
            ExtensionCommand(
                oauth_callback=OauthCallbackRequest(
                    callback_uri="https://music.apple.com/us/browse",
                    captured_keys=[],
                )
            )
        )
    assert "media-user-token" in str(exc_info.value)

    account = entry.accounts.get("apple_music")
    assert account is not None
    assert account.logged_in is False


def test_library_playlists_and_songs_parsing(authed_entry: Moounit):
    page1_body = json.dumps(
        {
            "data": [
                {
                    "id": "p.test123",
                    "type": "library-playlists",
                    "attributes": {
                        "name": "Road Trip",
                        "description": {"standard": "My driving mix"},
                        "artwork": {
                            "url": "https://is1-ssl.mzstatic.com/image/thumb/{w}x{h}.{f}"
                        },
                    },
                }
            ],
            "next": "/v1/me/library/playlists?limit=100&offset=100",
        }
    ).encode("utf-8")
    page2_body = json.dumps(
        {
            "data": [
                {
                    "id": "p.test456",
                    "type": "library-playlists",
                    "attributes": {
                        "name": "Chill Beats",
                    },
                }
            ]
        }
    ).encode("utf-8")
    tracks_body = json.dumps(
        {
            "data": [
                {
                    "id": "i.libtrack1",
                    "type": "library-songs",
                    "attributes": {
                        "name": "Billie Jean",
                        "artistName": "Michael Jackson",
                        "albumName": "Thriller",
                        "durationInMillis": 293802,
                        "trackNumber": 6,
                        "releaseDate": "1982-11-30",
                        "url": "https://music.apple.com/us/album/billie-jean/269573364",
                        "playParams": {"catalogId": "269573364"},
                        "artwork": {
                            "url": "https://is1-ssl.mzstatic.com/image/thumb/{w}x{h}.{f}"
                        },
                    },
                }
            ]
        }
    ).encode("utf-8")

    authed_entry.expect_command(
        MainCommand(
            batch_http_request=BatchHttpRequest(
                requests=[
                    HttpRequest(
                        url="https://amp-api.music.apple.com/v1/me/library/playlists?limit=100",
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
                            status_text="OK",
                            body=page1_body,
                        )
                    )
                ]
            )
        ),
    )
    authed_entry.expect_command(
        MainCommand(
            batch_http_request=BatchHttpRequest(
                requests=[
                    HttpRequest(
                        url=(
                            "https://amp-api.music.apple.com"
                            "/v1/me/library/playlists?limit=100&offset=100"
                        ),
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
                            status_text="OK",
                            body=page2_body,
                        )
                    )
                ]
            )
        ),
    )
    authed_entry.expect_command(
        MainCommand(
            batch_http_request=BatchHttpRequest(
                requests=[
                    HttpRequest(
                        url=(
                            "https://amp-api.music.apple.com"
                            "/v1/me/library/playlists/p.test123/tracks?limit=100"
                        ),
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
                            status_text="OK",
                            body=tracks_body,
                        )
                    )
                ]
            )
        ),
    )

    pl_ret = authed_entry.send_command(
        ExtensionCommand(requested_playlists=RequestedPlaylistsRequest())
    )
    playlists = pl_ret.requested_playlists.playlists
    assert len(playlists) == 2
    assert (
        playlists[0].playlist_id
        == "app.moosync.apple.music:applemusic:playlist:p.test123"
    )
    assert playlists[0].playlist_name == "Road Trip"
    assert playlists[0].playlist_desc == "My driving mix"
    assert (
        playlists[0].playlist_coverpath
        == "https://is1-ssl.mzstatic.com/image/thumb/600x600.jpg"
    )
    assert (
        playlists[1].playlist_id
        == "app.moosync.apple.music:applemusic:playlist:p.test456"
    )
    assert playlists[1].playlist_name == "Chill Beats"

    songs_ret = authed_entry.send_command(
        ExtensionCommand(
            requested_playlist_songs=RequestedPlaylistSongsRequest(
                id="app.moosync.apple.music:applemusic:playlist:p.test123"
            )
        )
    )
    songs = songs_ret.requested_playlist_songs.songs
    assert len(songs) == 1
    assert songs[0].song.id == "app.moosync.apple.music:applemusic:269573364"
    assert songs[0].song.title == "Billie Jean"
    assert songs[0].song.duration.seconds == 293
    assert songs[0].artists[0].artist_name == "Michael Jackson"
    assert songs[0].album.album_name == "Thriller"


def test_logout_flow(authed_entry: Moounit):
    account = authed_entry.accounts.get("apple_music")
    assert account is not None
    assert account.logged_in is True

    logout_ret = authed_entry.send_command(
        ExtensionCommand(
            perform_account_login=PerformAccountLoginRequest(login_status=False)
        )
    )
    assert logout_ret.HasField("perform_account_login")

    logged_out_account = authed_entry.accounts.get("apple_music")
    assert logged_out_account is not None
    assert logged_out_account.logged_in is False

    with pytest.raises(Exception) as exc_info:
        authed_entry.send_command(
            ExtensionCommand(requested_playlists=RequestedPlaylistsRequest())
        )
    assert "Not logged in" in str(exc_info.value)


def test_playlists_unauthenticated(entry: Moounit):
    with pytest.raises(Exception) as exc_info:
        entry.send_command(
            ExtensionCommand(requested_playlists=RequestedPlaylistsRequest())
        )
    assert "Not logged in" in str(exc_info.value)


def test_playlists(authed_entry: Moounit):
    ret = authed_entry.send_command(
        ExtensionCommand(requested_playlists=RequestedPlaylistsRequest())
    )
    assert ret.HasField("requested_playlists")
    playlists = ret.requested_playlists.playlists
    assert len(playlists) >= 0
    for pl in playlists:
        assert pl.playlist_id.startswith("app.moosync.apple.music:applemusic:playlist:")
        assert pl.playlist_name


def test_search(authed_entry: Moounit):
    ret = authed_entry.send_command(
        ExtensionCommand(
            requested_search_result=RequestedSearchResultRequest(
                query="Michael Jackson Billie Jean"
            )
        )
    )

    songs = ret.requested_search_result.songs
    assert len(songs) == 25

    first = songs[0]
    assert first.song.id == "app.moosync.apple.music:applemusic:159293848"
    assert first.song.title == "Billie Jean (Single Version)"
    assert first.song.duration.seconds == 294
    assert first.album.album_name == "The Essential Michael Jackson"
    assert len(first.artists) == 1
    assert first.artists[0].artist_name == "Michael Jackson"

    second = songs[1]
    assert second.song.id == "app.moosync.apple.music:applemusic:655272226"
    assert second.song.title == "Billie Jean (Live)"
    assert second.song.duration.seconds == 338
    assert second.album.album_name == "The Indispensable Collection"


def test_song_from_id(authed_entry: Moounit):
    ret = authed_entry.send_command(
        ExtensionCommand(
            requested_song_from_id=RequestedSongFromIdRequest(id="applemusic:269573364")
        )
    )

    assert ret.requested_song_from_id.song is not None
    song = ret.requested_song_from_id.song
    assert song.song.id == "app.moosync.apple.music:applemusic:269573364"
    assert song.song.title == "Billie Jean"
    assert song.song.duration.seconds == 293
    assert song.album.album_name == "Thriller"
    assert len(song.artists) == 1
    assert song.artists[0].artist_name == "Michael Jackson"


def test_playlist_songs(authed_entry: Moounit):
    ret = authed_entry.send_command(
        ExtensionCommand(
            requested_playlist_songs=RequestedPlaylistSongsRequest(
                id="pl.f4d106fed2bd41149aaacabb233eb5eb"
            )
        )
    )

    songs = ret.requested_playlist_songs.songs
    assert len(songs) == 58
    first = songs[0]
    assert first.song.id == "app.moosync.apple.music:applemusic:6822497774"
    assert first.song.title == "Housewife"
    assert first.song.duration.seconds == 208
    assert len(first.artists) == 1
    assert first.artists[0].artist_name == "Tate McRae"

    second = songs[1]
    assert second.song.id == "app.moosync.apple.music:applemusic:6792884088"
    assert second.song.title == "Nicole Kidman"
    assert second.song.duration.seconds == 181

    pl_ret = authed_entry.send_command(
        ExtensionCommand(requested_playlists=RequestedPlaylistsRequest())
    )
    user_playlists = pl_ret.requested_playlists.playlists
    if user_playlists:
        user_pl_id = user_playlists[0].playlist_id
        user_songs_ret = authed_entry.send_command(
            ExtensionCommand(
                requested_playlist_songs=RequestedPlaylistSongsRequest(id=user_pl_id)
            )
        )
        assert user_songs_ret.HasField("requested_playlist_songs")


def test_album_songs(authed_entry: Moounit):
    ret = authed_entry.send_command(
        ExtensionCommand(
            requested_album_songs=RequestedAlbumSongsRequest(
                album=Album(album_id="applemusic:album:269572838")
            )
        )
    )

    songs = ret.requested_album_songs.songs
    assert len(songs) == 9
    first = songs[0]
    assert first.song.id == "app.moosync.apple.music:applemusic:269572927"
    assert first.song.title == "Wanna Be Startin' Somethin'"
    assert first.song.duration.seconds == 363
    assert first.song.track_no == 1.0

    billie_jean = next(
        s for s in songs if s.song.id == "app.moosync.apple.music:applemusic:269573364"
    )
    assert billie_jean.song.title == "Billie Jean"
    assert billie_jean.song.duration.seconds == 293
    assert billie_jean.song.track_no == 6.0


def test_artist_songs(authed_entry: Moounit):
    ret = authed_entry.send_command(
        ExtensionCommand(
            requested_artist_songs=RequestedArtistSongsRequest(
                artist=Artist(artist_id="applemusic:artist:32940")
            )
        )
    )

    songs = ret.requested_artist_songs.songs
    assert len(songs) == 50
    first = songs[0]
    assert first.song.id == "app.moosync.apple.music:applemusic:269573364"
    assert first.song.title == "Billie Jean"
    assert first.song.duration.seconds == 293
    assert len(first.artists) == 1
    assert first.artists[0].artist_name == "Michael Jackson"

    second = songs[1]
    assert second.song.id == "app.moosync.apple.music:applemusic:310505569"
    assert second.song.title == "They Don't Care About Us"
    assert second.song.duration.seconds == 284
    assert (
        ret.requested_artist_songs.next_page_token
        == "/v1/catalog/in/artists/32940/view/top-songs?offset=50&limit=50"
    )


def test_recommendations(authed_entry: Moounit):
    authed_entry.expect_command(
        MainCommand(
            get_analytics=pb.GetAnalyticsRequest(
                options=AnalyticsQueryOptions(
                    limit=15,
                    sort_by=AnalyticsSortBy.AFFINITY,
                    extension="app.moosync.apple.music",
                    exclude_skipped=True,
                    exclude_dismissed=True,
                )
            )
        ),
        MainCommandResponse(get_analytics=pb.GetAnalyticsResponse(songs=[])),
        times=1,
    )
    authed_entry.expect_command(
        MainCommand(
            get_listening_history=pb.GetListeningHistoryRequest(
                options=AnalyticsQueryOptions(
                    limit=25,
                    exclude_skipped=True,
                    exclude_dismissed=True,
                )
            )
        ),
        MainCommandResponse(
            get_listening_history=pb.GetListeningHistoryResponse(entries=[])
        ),
        times=1,
    )
    authed_entry.expect_command(
        MainCommand(
            get_analytics=pb.GetAnalyticsRequest(
                options=AnalyticsQueryOptions(
                    limit=15,
                    sort_by=AnalyticsSortBy.AFFINITY,
                    exclude_skipped=True,
                    exclude_dismissed=True,
                )
            )
        ),
        MainCommandResponse(get_analytics=pb.GetAnalyticsResponse(songs=[])),
        times=1,
    )
    authed_entry.expect_command(
        MainCommand(
            get_top_artists=pb.GetTopArtistsRequest(
                options=AnalyticsQueryOptions(
                    limit=5,
                    sort_by=AnalyticsSortBy.AFFINITY,
                    exclude_skipped=True,
                    exclude_dismissed=True,
                )
            )
        ),
        MainCommandResponse(get_top_artists=pb.GetTopArtistsResponse(artists=[])),
        times=1,
    )
    _mock_am_get(
        authed_entry,
        "https://amp-api.music.apple.com/v1/me/recommendations?limit=10",
        {"data": []},
    )
    _mock_am_get(
        authed_entry,
        "https://amp-api.music.apple.com/v1/me/history/heavy-rotation?limit=10",
        {"data": []},
    )
    ret = authed_entry.send_command(
        ExtensionCommand(requested_recommendations=RequestedRecommendationsRequest())
    )

    songs = ret.requested_recommendations.songs
    assert len(songs) == 25
    first = songs[0]
    assert first.song.id == "app.moosync.apple.music:applemusic:6814002647"
    assert first.song.title == "Ashke"
    assert first.song.duration.seconds == 217
    assert first.artists[0].artist_name == "Karan Aujla & MXRCI"

    second = songs[1]
    assert second.song.id == "app.moosync.apple.music:applemusic:6814002652"
    assert second.song.title == "Straight Up"
    assert second.song.duration.seconds == 214


def _decode_ffmpeg_duration(
    url: str, decryption_key: str, seek_seconds: int | None = None
) -> float:
    ffmpeg_bin = shutil.which("ffmpeg")
    assert ffmpeg_bin is not None, "ffmpeg is required to verify live stream playback"
    cmd = [ffmpeg_bin, "-v", "info", "-decryption_key", decryption_key]
    if seek_seconds is not None:
        cmd.extend(["-ss", str(seek_seconds)])
    cmd.extend(["-i", url, "-f", "null", "-"])
    proc = subprocess.run(
        cmd,
        capture_output=True,
        text=True,
        timeout=60,
        check=False,
    )
    assert proc.returncode == 0, f"ffmpeg failed (seek={seek_seconds}): {proc.stderr}"
    matches = re.findall(r"time=(\d+):(\d+):(\d+(?:\.\d+)?)", proc.stderr)
    assert matches, f"no decoded duration in ffmpeg output: {proc.stderr}"
    hours, minutes, seconds = matches[-1]
    return int(hours) * 3600 + int(minutes) * 60 + float(seconds)


def _assert_live_stream_playable_and_seekable(
    url: str, decryption_key: str, expected_duration_secs: int
) -> None:
    full_secs = _decode_ffmpeg_duration(url, decryption_key)
    assert (
        abs(full_secs - expected_duration_secs) <= 2.0
    ), f"full decoded duration {full_secs:.2f}s != reported {expected_duration_secs}s"

    half_seek = expected_duration_secs // 2
    half_tail_secs = _decode_ffmpeg_duration(
        url, decryption_key, seek_seconds=half_seek
    )
    assert (
        abs((half_seek + half_tail_secs) - expected_duration_secs) <= 2.0
    ), f"seek {half_seek}s + tail {half_tail_secs:.2f}s != reported {expected_duration_secs}s"

    late_seek = int(expected_duration_secs * 0.85)
    late_tail_secs = _decode_ffmpeg_duration(
        url, decryption_key, seek_seconds=late_seek
    )
    assert (
        abs((late_seek + late_tail_secs) - expected_duration_secs) <= 2.0
    ), f"seek {late_seek}s + tail {late_tail_secs:.2f}s != reported {expected_duration_secs}s"


def test_playback_details(authed_entry: Moounit):
    authed_entry.expect_command(
        MainCommand(set_cache=SetCacheRequest(key="playback_offline:269573364")),
        MainCommandResponse(set_cache=SetCacheResponse(success=True)),
        times=1,
    )
    ret = authed_entry.send_command(
        ExtensionCommand(
            playback_details_requested=PlaybackDetailsRequestedRequest(
                song=Song(song=InnerSong(id="applemusic:269573364"))
            )
        )
    )

    resp = ret.playback_details_requested
    assert resp.url == (
        "https://aod-ssl.itunes.apple.com/itunes-assets/Music221/v4/"
        "1a/50/78/1a5078a5-ce74-f074-b1f5-4228b63df719/"
        "mzaf_A269573364.rmhq.aac.wa.mp4"
    )
    assert resp.duration.seconds == 293
    assert resp.HasField("widevine")
    assert resp.widevine.license_url
    assert resp.widevine.pssh
    if IS_RECORD_MODE:
        assert resp.decryption_key
        assert len(resp.decryption_key) == 32
        _assert_live_stream_playable_and_seekable(
            resp.url, resp.decryption_key, resp.duration.seconds
        )


def test_search_cache_hit(entry: Moounit):
    cached_json = json.dumps(
        {
            "songs": [
                {
                    "song": {
                        "id": "applemusic:cached_apple_1",
                        "title": "Cached Apple Song",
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
    entry.expect_command(
        command=MainCommand(get_cache=GetCacheRequest(key="search:chill")),
        response=MainCommandResponse(get_cache=GetCacheResponse(data=cached_json)),
    )

    ret = entry.send_command(
        ExtensionCommand(
            requested_search_result=RequestedSearchResultRequest(query="chill")
        )
    )

    assert ret.HasField("requested_search_result")
    assert len(ret.requested_search_result.songs) == 1
    assert ret.requested_search_result.songs[0].song.title == "Cached Apple Song"


def test_songs_omit_preview_and_web_playback_url(authed_entry: Moounit):
    search_ret = authed_entry.send_command(
        ExtensionCommand(
            requested_search_result=RequestedSearchResultRequest(
                query="Michael Jackson Billie Jean"
            )
        )
    )
    song_ret = authed_entry.send_command(
        ExtensionCommand(
            requested_song_from_id=RequestedSongFromIdRequest(id="applemusic:269573364")
        )
    )
    album_ret = authed_entry.send_command(
        ExtensionCommand(
            requested_album_songs=RequestedAlbumSongsRequest(
                album=Album(album_id="applemusic:album:269572838")
            )
        )
    )
    playlist_ret = authed_entry.send_command(
        ExtensionCommand(
            requested_playlist_songs=RequestedPlaylistSongsRequest(
                id="pl.f4d106fed2bd41149aaacabb233eb5eb"
            )
        )
    )

    search_songs = search_ret.requested_search_result.songs
    assert len(search_songs) > 0
    assert search_songs[0].song.id == "app.moosync.apple.music:applemusic:159293848"
    assert search_songs[0].song.duration.seconds == 294
    for song in search_songs:
        assert not song.song.HasField("playback_url")
        assert song.song.url.startswith("https://music.apple.com/")

    catalog_song = song_ret.requested_song_from_id.song.song
    assert catalog_song.id == "app.moosync.apple.music:applemusic:269573364"
    assert catalog_song.duration.seconds == 293
    assert not catalog_song.HasField("playback_url")
    assert catalog_song.url.startswith("https://music.apple.com/")

    album_songs = album_ret.requested_album_songs.songs
    assert len(album_songs) == 9
    for song in album_songs:
        assert not song.song.HasField("playback_url")

    playlist_songs = playlist_ret.requested_playlist_songs.songs
    assert len(playlist_songs) > 0
    for song in playlist_songs:
        assert not song.song.HasField("playback_url")


def test_playback_details_errors_when_webplayback_fails(entry: Moounit):
    with pytest.raises(Exception) as exc_info:
        entry.send_command(
            ExtensionCommand(
                playback_details_requested=PlaybackDetailsRequestedRequest(
                    song=Song(song=InnerSong(id="applemusic:269573364"))
                )
            )
        )

    assert "webplayback resolution failed" in str(exc_info.value).lower()


def test_playback_details_errors_when_song_unavailable(authed_entry: Moounit):
    authed_entry.expect_command(
        MainCommand(get_cache=GetCacheRequest(key="playback_offline:999999999999")),
        MainCommandResponse(get_cache=GetCacheResponse()),
        times=1,
    )
    with pytest.raises(Exception) as exc_info:
        authed_entry.send_command(
            ExtensionCommand(
                playback_details_requested=PlaybackDetailsRequestedRequest(
                    song=Song(song=InnerSong(id="applemusic:999999999999"))
                )
            )
        )

    assert "webplayback resolution failed" in str(exc_info.value).lower()


def test_manifest_icon(entry: Moounit):
    assert entry.manifest.icon == "icon.png"


def test_artist_songs_pagination(authed_entry: Moounit):
    page1_ret = authed_entry.send_command(
        ExtensionCommand(
            requested_artist_songs=RequestedArtistSongsRequest(
                artist=Artist(artist_id="applemusic:artist:32940")
            )
        )
    )
    page1 = page1_ret.requested_artist_songs
    assert len(page1.songs) == 50
    assert (
        page1.next_page_token
        == "/v1/catalog/in/artists/32940/view/top-songs?offset=50&limit=50"
    )

    page2_ret = authed_entry.send_command(
        ExtensionCommand(
            requested_artist_songs=RequestedArtistSongsRequest(
                artist=Artist(artist_id="applemusic:artist:32940"),
                page_token=page1.next_page_token,
            )
        )
    )
    page2 = page2_ret.requested_artist_songs
    assert len(page2.songs) == 50
    assert (
        page2.next_page_token
        == "/v1/catalog/in/artists/32940/view/top-songs?offset=100&limit=50"
    )
    assert page1.songs[0].song.id == "app.moosync.apple.music:applemusic:269573364"
    assert page1.songs[0].song.title == "Billie Jean"
    assert page2.songs[0].song.id == "app.moosync.apple.music:applemusic:850697815"
    assert page2.songs[0].song.title == "Love Never Felt So Good"
    assert page2.songs[0].song.duration.seconds == 245
    assert page2.songs[1].song.id == "app.moosync.apple.music:applemusic:850697803"
    assert page2.songs[1].song.title == "Slave to the Rhythm"
    assert page2.songs[1].song.duration.seconds == 255
    page1_ids = {song.song.id for song in page1.songs}
    page2_ids = {song.song.id for song in page2.songs}
    assert page1_ids.isdisjoint(page2_ids)


def test_library_playlist_songs_pagination(authed_entry: Moounit):
    page1_body = json.dumps(
        {
            "data": [
                {
                    "id": "i.lib1",
                    "type": "library-songs",
                    "attributes": {
                        "name": "Track One",
                        "artistName": "Artist One",
                        "albumName": "Album One",
                        "durationInMillis": 180000,
                        "playParams": {"catalogId": "100001"},
                    },
                }
            ],
            "next": "/v1/me/library/playlists/p.page1/tracks?offset=100",
        }
    ).encode("utf-8")
    page2_body = json.dumps(
        {
            "data": [
                {
                    "id": "i.lib2",
                    "type": "library-songs",
                    "attributes": {
                        "name": "Track Two",
                        "artistName": "Artist Two",
                        "albumName": "Album Two",
                        "durationInMillis": 210000,
                        "playParams": {"catalogId": "100002"},
                    },
                }
            ]
        }
    ).encode("utf-8")

    authed_entry.expect_command(
        MainCommand(
            batch_http_request=BatchHttpRequest(
                requests=[
                    HttpRequest(
                        url=(
                            "https://amp-api.music.apple.com"
                            "/v1/me/library/playlists/p.page1/tracks?limit=100"
                        ),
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
                            status_text="OK",
                            body=page1_body,
                        )
                    )
                ]
            )
        ),
    )
    authed_entry.expect_command(
        MainCommand(
            batch_http_request=BatchHttpRequest(
                requests=[
                    HttpRequest(
                        url=(
                            "https://amp-api.music.apple.com"
                            "/v1/me/library/playlists/p.page1/tracks?offset=100&limit=100"
                        ),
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
                            status_text="OK",
                            body=page2_body,
                        )
                    )
                ]
            )
        ),
    )

    page1_ret = authed_entry.send_command(
        ExtensionCommand(
            requested_playlist_songs=RequestedPlaylistSongsRequest(
                id="app.moosync.apple.music:applemusic:playlist:p.page1"
            )
        )
    )
    page1 = page1_ret.requested_playlist_songs
    assert len(page1.songs) == 1
    assert page1.songs[0].song.id == "app.moosync.apple.music:applemusic:100001"
    assert (
        page1.next_page_token
        == "/v1/me/library/playlists/p.page1/tracks?offset=100&limit=100"
    )

    page2_ret = authed_entry.send_command(
        ExtensionCommand(
            requested_playlist_songs=RequestedPlaylistSongsRequest(
                id="app.moosync.apple.music:applemusic:playlist:p.page1",
                page_token=page1.next_page_token,
            )
        )
    )
    page2 = page2_ret.requested_playlist_songs
    assert len(page2.songs) == 1
    assert page2.songs[0].song.id == "app.moosync.apple.music:applemusic:100002"
    assert not page2.HasField("next_page_token")


def test_catalog_playlist_songs_pagination(authed_entry: Moounit):
    playlist_id = "pl.af4d982795c6472ea48579eb147cd726"
    page1_ret = authed_entry.send_command(
        ExtensionCommand(
            requested_playlist_songs=RequestedPlaylistSongsRequest(id=playlist_id)
        )
    )
    page1 = page1_ret.requested_playlist_songs
    assert len(page1.songs) == 100
    assert (
        page1.next_page_token
        == f"/v1/catalog/in/playlists/{playlist_id}/tracks?offset=100&limit=100"
    )

    page2_ret = authed_entry.send_command(
        ExtensionCommand(
            requested_playlist_songs=RequestedPlaylistSongsRequest(
                id=playlist_id,
                page_token=page1.next_page_token,
            )
        )
    )
    page2 = page2_ret.requested_playlist_songs
    assert len(page2.songs) == 100
    assert (
        page2.next_page_token
        == f"/v1/catalog/in/playlists/{playlist_id}/tracks?offset=200&limit=100"
    )
    assert page1.songs[0].song.id == "app.moosync.apple.music:applemusic:1196728221"
    assert page1.songs[0].song.title == "Everywhere (2017 Remaster)"
    assert page1.songs[0].song.duration.seconds == 226
    assert page2.songs[0].song.id == "app.moosync.apple.music:applemusic:986800860"
    assert page2.songs[0].song.title == "Sledgehammer"
    assert page2.songs[0].song.duration.seconds == 311
    assert page2.songs[1].song.id == "app.moosync.apple.music:applemusic:1440786241"
    assert page2.songs[1].song.title == "Jack & Diane"
    assert page2.songs[1].song.duration.seconds == 254
    page1_ids = {song.song.id for song in page1.songs}
    page2_ids = {song.song.id for song in page2.songs}
    assert page1_ids.isdisjoint(page2_ids)


def test_playback_details_fallback_resolves_other_extension_song(
    authed_entry: Moounit,
):
    foreign_song = Song(
        song=InnerSong(
            id="app.moosync.spotify:spotify:track:5ChkMS8OtdzJeqyybCc9R5",
            extension="app.moosync.spotify",
            title="Billie Jean",
            duration=Duration(seconds=294),
        ),
        artists=[Artist(artist_name="Michael Jackson")],
        album=Album(album_name="Thriller"),
    )
    authed_entry.expect_command(
        MainCommand(set_cache=SetCacheRequest(key="playback_offline:273048789")),
        MainCommandResponse(set_cache=SetCacheResponse(success=True)),
        times=1,
    )
    authed_entry.expect_command(
        MainCommand(
            set_cache=SetCacheRequest(key="fallback_match:billie jean michael jackson")
        ),
        MainCommandResponse(set_cache=SetCacheResponse(success=True)),
        times=1,
    )

    ret = authed_entry.send_command(
        ExtensionCommand(
            playback_details_requested=PlaybackDetailsRequestedRequest(
                song=foreign_song
            )
        )
    )

    resp = ret.playback_details_requested
    assert resp.url == (
        "https://aod-ssl.itunes.apple.com/itunes-assets/Music211/v4/"
        "46/7a/9b/467a9bcd-c1ed-bcb9-33c0-35d0fac87267/"
        "mzaf_A273048789.rmhq.aac.wa.mp4"
    )
    assert resp.duration.seconds == 294
    assert resp.HasField("widevine")
    if IS_RECORD_MODE:
        assert resp.decryption_key
        assert len(resp.decryption_key) == 32
        _assert_live_stream_playable_and_seekable(
            resp.url, resp.decryption_key, resp.duration.seconds
        )


def test_playback_details_fails_fast_when_not_logged_in(entry: Moounit):
    with pytest.raises(Exception) as exc_info:
        entry.send_command(
            ExtensionCommand(
                playback_details_requested=PlaybackDetailsRequestedRequest(
                    song=Song(song=InnerSong(id="applemusic:269573364"))
                )
            )
        )

    assert "not logged in" in str(exc_info.value).lower()


def test_playback_details_fallback_fails_fast_when_not_logged_in(entry: Moounit):
    foreign_song = Song(
        song=InnerSong(
            id="app.moosync.spotify:spotify:track:5ChkMS8OtdzJeqyybCc9R5",
            extension="app.moosync.spotify",
            title="Billie Jean",
        ),
        artists=[Artist(artist_name="Michael Jackson")],
    )

    with pytest.raises(Exception) as exc_info:
        entry.send_command(
            ExtensionCommand(
                playback_details_requested=PlaybackDetailsRequestedRequest(
                    song=foreign_song
                )
            )
        )

    assert "not logged in" in str(exc_info.value).lower()


def test_playback_details_fallback_fails_fast_without_title(authed_entry: Moounit):
    foreign_song = Song(
        song=InnerSong(
            id="spotify:track:abc",
            extension="app.moosync.spotify",
        )
    )

    with pytest.raises(Exception) as exc_info:
        authed_entry.send_command(
            ExtensionCommand(
                playback_details_requested=PlaybackDetailsRequestedRequest(
                    song=foreign_song
                )
            )
        )

    assert "title" in str(exc_info.value).lower()


def test_playback_details_fallback_no_match_errors(authed_entry: Moounit):
    foreign_song = Song(
        song=InnerSong(
            id="spotify:track:nomatch",
            extension="app.moosync.spotify",
            title="Billie Jean",
        ),
        artists=[Artist(artist_name="Totally Nonexistent Artist ZZZ999")],
    )

    with pytest.raises(Exception) as exc_info:
        authed_entry.send_command(
            ExtensionCommand(
                playback_details_requested=PlaybackDetailsRequestedRequest(
                    song=foreign_song
                )
            )
        )

    assert "no matching apple music" in str(exc_info.value).lower()


def _setup_self_contained_apple_music_entry(moounit: Moounit) -> None:
    _register_common_mocks(moounit)
    moounit.expect_command(
        MainCommand(
            get_secure=GetSecureRequest(data=PreferenceData(key="media_user_token"))
        ),
        MainCommandResponse(get_secure=GetSecureResponse(data=PreferenceData())),
        times=1,
    )
    moounit.expect_command(
        MainCommand(
            batch_http_request=BatchHttpRequest(
                requests=[
                    HttpRequest(url="https://beta.music.apple.com/", method="GET")
                ]
            )
        ),
        MainCommandResponse(
            batch_http_request=BatchHttpResponse(
                responses=[
                    HttpResult(
                        response=HttpResponse(
                            status_code=200,
                            status_text="OK",
                            body=b'<script src="/assets/index~test.js"></script>',
                        )
                    )
                ]
            )
        ),
        times=1,
    )
    fake_jwt = f'const t="eyJ{"a" * 40}.{"b" * 40}.{"c" * 40}";'.encode("utf-8")
    moounit.expect_command(
        MainCommand(
            batch_http_request=BatchHttpRequest(
                requests=[
                    HttpRequest(
                        url="https://beta.music.apple.com/assets/index~test.js",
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
                            status_text="OK",
                            body=fake_jwt,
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
                account=ExtensionAccountDetail(id="apple_music")
            )
        ),
        MainCommandResponse(set_account=SetAccountResponse(success=True)),
        times=1,
    )
    moounit.call_entry()


def test_search_ignores_foreign_and_unsupported_urls(moounit: Moounit):
    _setup_self_contained_apple_music_entry(moounit)
    for query in [
        "https://open.spotify.com/track/4uLU6hMCjMI75M1A2tKUQC",
        "spotify:track:4uLU6hMCjMI75M1A2tKUQC",
        "https://www.youtube.com/watch?v=dQw4w9WgXcQ",
        "https://music.apple.com/us/browse",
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


def test_search_apple_music_urls_resolved_and_cached(moounit: Moounit):
    _setup_self_contained_apple_music_entry(moounit)
    song_url = "https://music.apple.com/us/album/thriller/269572838?i=269573364"
    cached_json = json.dumps(
        {
            "songs": [
                {
                    "song": {
                        "id": "applemusic:269573364",
                        "title": "Cached Billie Jean",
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
    moounit.expect_command(
        MainCommand(
            get_cache=GetCacheRequest(
                key=f"app.moosync.apple.music.search:{song_url.lower()}"
            )
        ),
        MainCommandResponse(get_cache=GetCacheResponse(data=cached_json)),
        times=1,
    )
    cached_ret = moounit.send_command(
        ExtensionCommand(
            requested_search_result=RequestedSearchResultRequest(query=song_url)
        )
    )
    assert len(cached_ret.requested_search_result.songs) == 1
    assert cached_ret.requested_search_result.songs[0].song.title == (
        "Cached Billie Jean"
    )

    cases = [
        (
            "https://music.apple.com/us/album/thriller/269572838",
            "https://amp-api.music.apple.com/v1/catalog/us/albums/269572838",
            {
                "data": [
                    {
                        "id": "269572838",
                        "attributes": {
                            "name": "Thriller",
                            "artistName": "Michael Jackson",
                            "trackCount": 9,
                            "releaseDate": "1982-11-30",
                            "artwork": {
                                "url": "https://is1-ssl.mzstatic.com/{w}x{h}bb.{f}"
                            },
                        },
                    }
                ]
            },
            lambda r: len(r.albums) == 1 and r.albums[0].album_name == "Thriller",
        ),
        (
            "https://music.apple.com/us/artist/michael-jackson/32940",
            "https://amp-api.music.apple.com/v1/catalog/us/artists/32940",
            {
                "data": [
                    {
                        "id": "32940",
                        "attributes": {
                            "name": "Michael Jackson",
                            "artwork": {
                                "url": "https://is1-ssl.mzstatic.com/{w}x{h}bb.{f}"
                            },
                        },
                    }
                ]
            },
            lambda r: len(r.artists) == 1
            and r.artists[0].artist_name == "Michael Jackson",
        ),
        (
            "https://music.apple.com/us/playlist/essentials/pl.12345",
            "https://amp-api.music.apple.com/v1/catalog/us/playlists/pl.12345",
            {
                "data": [
                    {
                        "id": "pl.12345",
                        "attributes": {
                            "name": "Essentials",
                            "artwork": {
                                "url": "https://is1-ssl.mzstatic.com/{w}x{h}bb.{f}"
                            },
                        },
                    }
                ]
            },
            lambda r: len(r.playlists) == 1
            and r.playlists[0].playlist_name == "Essentials",
        ),
    ]
    for query, api_url, payload, check in cases:
        cache_key = f"app.moosync.apple.music.search:{query.lower()}"
        moounit.expect_command(
            MainCommand(get_cache=GetCacheRequest(key=cache_key)),
            MainCommandResponse(get_cache=GetCacheResponse()),
            times=1,
        )
        moounit.expect_command(
            MainCommand(
                batch_http_request=BatchHttpRequest(
                    requests=[HttpRequest(url=api_url, method="GET")]
                )
            ),
            MainCommandResponse(
                batch_http_request=BatchHttpResponse(
                    responses=[
                        HttpResult(
                            response=HttpResponse(
                                status_code=200,
                                status_text="OK",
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


def test_playback_details_offline_hydrates_drm_key_from_secure(moounit: Moounit):
    _setup_self_contained_apple_music_entry(moounit)
    cached_json = json.dumps(
        {
            "url": "https://example.com/apple_track.m3u8",
            "cache_key": "apple_music:123456789",
            "duration": {"seconds": 210, "nanos": 0},
        }
    ).encode("utf-8")
    moounit.expect_command(
        MainCommand(get_network_status=GetNetworkStatusRequest()),
        MainCommandResponse(
            get_network_status=GetNetworkStatusResponse(is_online=False)
        ),
        times=1,
    )
    moounit.expect_command(
        MainCommand(get_cache=GetCacheRequest(key="playback_offline:123456789")),
        MainCommandResponse(get_cache=GetCacheResponse(data=cached_json)),
        times=1,
    )
    moounit.expect_command(
        MainCommand(
            get_secure=GetSecureRequest(data=PreferenceData(key="drm_key:123456789"))
        ),
        MainCommandResponse(
            get_secure=GetSecureResponse(
                data=PreferenceData(
                    key="drm_key:123456789",
                    value=Value(string_value="deadbeef01234567"),
                )
            )
        ),
        times=1,
    )

    ret = moounit.send_command(
        ExtensionCommand(
            playback_details_requested=PlaybackDetailsRequestedRequest(
                song=Song(
                    song=InnerSong(
                        id="app.moosync.apple.music:applemusic:123456789",
                        extension="app.moosync.apple.music",
                    )
                )
            )
        )
    )
    resp = ret.playback_details_requested
    assert resp.url == "https://example.com/apple_track.m3u8"
    assert resp.cache_key == "apple_music:123456789"
    assert not resp.decryption_key
    assert resp.duration.seconds == 210


def _am_song_json(song_id: str, title: str, artist: str) -> dict:
    return {
        "id": song_id,
        "type": "songs",
        "attributes": {
            "name": title,
            "artistName": artist,
            "albumName": f"{artist} Album",
            "durationInMillis": 210000,
            "trackNumber": 1,
            "releaseDate": "2024-01-01",
            "url": f"https://music.apple.com/us/song/{song_id}",
            "artwork": {"url": "https://is1-ssl.mzstatic.com/{w}x{h}.{f}"},
        },
    }


def _mock_am_get(moounit: Moounit, url: str, payload: dict) -> None:
    moounit.expect_command(
        MainCommand(
            batch_http_request=BatchHttpRequest(
                requests=[HttpRequest(url=url, method="GET")]
            )
        ),
        MainCommandResponse(
            batch_http_request=BatchHttpResponse(
                responses=[
                    HttpResult(
                        response=HttpResponse(
                            status_code=200,
                            status_text="OK",
                            body=json.dumps(payload).encode("utf-8"),
                        )
                    )
                ]
            )
        ),
        times=1,
    )


def _setup_self_contained_authed_apple_music_entry(moounit: Moounit) -> None:
    _register_common_mocks(moounit)
    moounit.expect_command(
        MainCommand(
            get_secure=GetSecureRequest(data=PreferenceData(key="media_user_token"))
        ),
        MainCommandResponse(
            get_secure=GetSecureResponse(
                data=PreferenceData(
                    key="media_user_token",
                    value=Value(string_value="dummy_token_value"),
                )
            )
        ),
        times=1,
    )
    moounit.expect_command(
        MainCommand(
            batch_http_request=BatchHttpRequest(
                requests=[
                    HttpRequest(url="https://beta.music.apple.com/", method="GET")
                ]
            )
        ),
        MainCommandResponse(
            batch_http_request=BatchHttpResponse(
                responses=[
                    HttpResult(
                        response=HttpResponse(
                            status_code=200,
                            status_text="OK",
                            body=b'<script src="/assets/index~test.js"></script>',
                        )
                    )
                ]
            )
        ),
        times=1,
    )
    fake_jwt = f'const t="eyJ{"a" * 40}.{"b" * 40}.{"c" * 40}";'.encode("utf-8")
    moounit.expect_command(
        MainCommand(
            batch_http_request=BatchHttpRequest(
                requests=[
                    HttpRequest(
                        url="https://beta.music.apple.com/assets/index~test.js",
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
                            status_text="OK",
                            body=fake_jwt,
                        )
                    )
                ]
            )
        ),
        times=1,
    )
    _mock_am_get(
        moounit,
        "https://amp-api.music.apple.com/v1/me/storefront",
        {"data": [{"id": "us", "attributes": {"defaultLanguageTag": "en-US"}}]},
    )
    _mock_am_get(
        moounit,
        "https://amp-api.music.apple.com/v1/me/social-profile",
        {"data": [{"attributes": {"name": "Apple Listener"}}]},
    )
    moounit.expect_command(
        MainCommand(
            set_account=SetAccountRequest(
                account=ExtensionAccountDetail(id="apple_music")
            )
        ),
        MainCommandResponse(set_account=SetAccountResponse(success=True)),
        times=1,
    )
    moounit.call_entry()


def test_recommendations_logged_out_history_seeded_and_cache(moounit: Moounit):
    _setup_self_contained_apple_music_entry(moounit)
    moounit.expect_command(
        MainCommand(get_cache=GetCacheRequest(key="anon:us:explore")),
        MainCommandResponse(get_cache=GetCacheResponse()),
        times=1,
    )
    moounit.expect_command(
        MainCommand(
            get_analytics=pb.GetAnalyticsRequest(
                options=AnalyticsQueryOptions(
                    limit=15,
                    sort_by=AnalyticsSortBy.AFFINITY,
                    extension="app.moosync.apple.music",
                    exclude_skipped=True,
                    exclude_dismissed=True,
                )
            )
        ),
        MainCommandResponse(get_analytics=pb.GetAnalyticsResponse(songs=[])),
        times=1,
    )
    moounit.expect_command(
        MainCommand(
            get_listening_history=pb.GetListeningHistoryRequest(
                options=AnalyticsQueryOptions(
                    limit=25,
                    exclude_skipped=True,
                    exclude_dismissed=True,
                )
            )
        ),
        MainCommandResponse(
            get_listening_history=pb.GetListeningHistoryResponse(entries=[])
        ),
        times=1,
    )
    foreign_seed = Song(
        song=InnerSong(
            id="92712705",
            title="One More Time",
            extension="app.moosync.tidal",
        ),
        artists=[Artist(artist_name="Daft Punk")],
    )
    moounit.expect_command(
        MainCommand(
            get_analytics=pb.GetAnalyticsRequest(
                options=AnalyticsQueryOptions(
                    limit=15,
                    sort_by=AnalyticsSortBy.AFFINITY,
                    exclude_skipped=True,
                    exclude_dismissed=True,
                )
            )
        ),
        MainCommandResponse(
            get_analytics=pb.GetAnalyticsResponse(
                songs=[
                    SongAnalytics(
                        song_id="92712705",
                        play_count=7,
                        skip_count=0,
                        song=foreign_seed,
                    )
                ]
            )
        ),
        times=1,
    )
    moounit.expect_command(
        MainCommand(
            get_top_artists=pb.GetTopArtistsRequest(
                options=AnalyticsQueryOptions(
                    limit=5,
                    sort_by=AnalyticsSortBy.AFFINITY,
                    exclude_skipped=True,
                    exclude_dismissed=True,
                )
            )
        ),
        MainCommandResponse(get_top_artists=pb.GetTopArtistsResponse(artists=[])),
        times=1,
    )
    _mock_am_get(
        moounit,
        (
            "https://amp-api.music.apple.com/v1/catalog/us/search"
            "?term=Daft+Punk&types=artists&limit=5"
        ),
        {
            "results": {
                "artists": {
                    "data": [{"id": "5468295", "attributes": {"name": "Daft Punk"}}]
                }
            }
        },
    )
    _mock_am_get(
        moounit,
        (
            "https://amp-api.music.apple.com/v1/catalog/us/artists/5468295"
            "/view/similar-artists?limit=3"
        ),
        {"data": [{"id": "2001"}, {"id": "2002"}]},
    )
    _mock_am_get(
        moounit,
        (
            "https://amp-api.music.apple.com/v1/catalog/us/artists/2001"
            "/view/top-songs?limit=8"
        ),
        {
            "data": [
                _am_song_json("10001", "Genesis", "Justice"),
                _am_song_json("10002", "Phantom", "Justice"),
                _am_song_json("10003", "Waters of Nazareth", "Justice"),
            ]
        },
    )
    _mock_am_get(
        moounit,
        (
            "https://amp-api.music.apple.com/v1/catalog/us/artists/2002"
            "/view/top-songs?limit=8"
        ),
        {
            "data": [
                _am_song_json("20001", "Nightcall", "Kavinsky"),
                _am_song_json("20002", "Odd Look", "Kavinsky"),
            ]
        },
    )
    moounit.expect_command(
        MainCommand(
            set_cache=SetCacheRequest(
                key="anon:us:explore",
                ttl_seconds=3600,
            )
        ),
        MainCommandResponse(set_cache=SetCacheResponse(success=True)),
        times=1,
    )

    ret = moounit.send_command(
        ExtensionCommand(
            requested_recommendations=RequestedRecommendationsRequest(
                context=pb.RecommendationContext.RECOMMENDATION_CONTEXT_EXPLORE,
                limit=10,
            )
        )
    )
    assert [s.song.title for s in ret.requested_recommendations.songs] == [
        "Genesis",
        "Nightcall",
        "Phantom",
        "Odd Look",
        "Waters of Nazareth",
    ]

    cached_json = json.dumps(
        {
            "songs": [
                {
                    "song": {"id": "applemusic:10001", "title": "Genesis", "type": 1},
                    "artists": [{"artist_name": "Justice", "artist_song_count": 0.0}],
                    "genre": [],
                },
                {
                    "song": {
                        "id": "applemusic:20001",
                        "title": "Nightcall",
                        "type": 1,
                    },
                    "artists": [{"artist_name": "Kavinsky", "artist_song_count": 0.0}],
                    "genre": [],
                },
                {
                    "song": {"id": "applemusic:10002", "title": "Phantom", "type": 1},
                    "artists": [{"artist_name": "Justice", "artist_song_count": 0.0}],
                    "genre": [],
                },
            ]
        }
    ).encode("utf-8")
    moounit.expect_command(
        MainCommand(get_cache=GetCacheRequest(key="anon:us:explore")),
        MainCommandResponse(get_cache=GetCacheResponse(data=cached_json)),
        times=1,
    )
    filtered = moounit.send_command(
        ExtensionCommand(
            requested_recommendations=RequestedRecommendationsRequest(
                context=pb.RecommendationContext.RECOMMENDATION_CONTEXT_EXPLORE,
                exclude_song_ids=["app.moosync.apple.music:applemusic:10001"],
                exclude_titles_artists=["nightcall|kavinsky"],
                limit=1,
            )
        )
    ).requested_recommendations
    assert [s.song.title for s in filtered.songs] == ["Phantom"]


def test_recommendations_logged_in_blends_personal_and_history_seeds(moounit: Moounit):
    _setup_self_contained_authed_apple_music_entry(moounit)
    _mock_am_get(
        moounit,
        (
            "https://amp-api.music.apple.com/v1/catalog/us/songs/269573364"
            "?include=artists"
        ),
        {
            "data": [
                {
                    "id": "269573364",
                    "relationships": {"artists": {"data": [{"id": "32940"}]}},
                }
            ]
        },
    )
    _mock_am_get(
        moounit,
        (
            "https://amp-api.music.apple.com/v1/catalog/us/artists/32940"
            "/view/similar-artists?limit=3"
        ),
        {"data": [{"id": "4001"}]},
    )
    _mock_am_get(
        moounit,
        (
            "https://amp-api.music.apple.com/v1/catalog/us/artists/4001"
            "/view/top-songs?limit=8"
        ),
        {
            "data": [
                _am_song_json("40011", "Purple Rain", "Prince"),
                _am_song_json("40012", "Kiss", "Prince"),
                _am_song_json("40013", "Raspberry Beret", "Prince"),
            ]
        },
    )
    _mock_am_get(
        moounit,
        "https://amp-api.music.apple.com/v1/me/recommendations?limit=10",
        {
            "data": [
                {
                    "id": "rec-group-1",
                    "type": "personal-recommendation",
                    "relationships": {
                        "contents": {
                            "data": [
                                {"id": "pl.personal1", "type": "playlists"},
                            ]
                        }
                    },
                }
            ]
        },
    )
    _mock_am_get(
        moounit,
        (
            "https://amp-api.music.apple.com/v1/catalog/us/playlists/pl.personal1"
            "/tracks?limit=100"
        ),
        {
            "data": [
                _am_song_json("50011", "Personal Pick 1", "Curator A"),
                _am_song_json("50012", "Personal Pick 2", "Curator B"),
            ]
        },
    )
    moounit.expect_command(
        MainCommand(
            set_cache=SetCacheRequest(
                key="auth:us:history:applemusic:269573364",
                ttl_seconds=1800,
            )
        ),
        MainCommandResponse(set_cache=SetCacheResponse(success=True)),
        times=1,
    )

    ret = moounit.send_command(
        ExtensionCommand(
            requested_recommendations=RequestedRecommendationsRequest(
                context=pb.RecommendationContext.RECOMMENDATION_CONTEXT_AUTOPLAY,
                related_songs=[
                    Song(
                        song=InnerSong(
                            id="applemusic:269573364",
                            title="Billie Jean",
                            extension="app.moosync.apple.music",
                        ),
                        artists=[Artist(artist_name="Michael Jackson")],
                    )
                ],
                refresh=True,
                limit=5,
            )
        )
    )
    assert [s.song.title for s in ret.requested_recommendations.songs] == [
        "Purple Rain",
        "Personal Pick 1",
        "Kiss",
        "Personal Pick 2",
        "Raspberry Beret",
    ]


def test_recommendations_heavy_rotation_library_album_fallback(moounit: Moounit):
    _setup_self_contained_authed_apple_music_entry(moounit)
    _mock_am_get(
        moounit,
        (
            "https://amp-api.music.apple.com/v1/catalog/us/search"
            "?term=Daft+Punk&types=artists&limit=5"
        ),
        {
            "results": {
                "artists": {
                    "data": [{"id": "5468295", "attributes": {"name": "Daft Punk"}}]
                }
            }
        },
    )
    _mock_am_get(
        moounit,
        (
            "https://amp-api.music.apple.com/v1/catalog/us/artists/5468295"
            "/view/similar-artists?limit=3"
        ),
        {"data": [{"id": "5001"}]},
    )
    _mock_am_get(
        moounit,
        (
            "https://amp-api.music.apple.com/v1/catalog/us/artists/5001"
            "/view/top-songs?limit=8"
        ),
        {
            "data": [
                _am_song_json("50011", "Genesis", "Justice"),
                _am_song_json("50012", "DVNO", "Justice"),
            ]
        },
    )
    _mock_am_get(
        moounit,
        "https://amp-api.music.apple.com/v1/me/recommendations?limit=10",
        {
            "data": [
                {
                    "id": "rec-station-only",
                    "type": "personal-recommendation",
                    "relationships": {
                        "contents": {"data": [{"id": "ra.empty1", "type": "stations"}]}
                    },
                }
            ]
        },
    )
    moounit.expect_command(
        MainCommand(
            batch_http_request=BatchHttpRequest(
                requests=[
                    HttpRequest(
                        url=(
                            "https://amp-api.music.apple.com/v1/catalog/us/stations/"
                            "ra.empty1/next-tracks?limit=10"
                        ),
                        method="GET",
                    )
                ]
            )
        ),
        MainCommandResponse(
            batch_http_request=BatchHttpResponse(
                responses=[
                    HttpResult(response=HttpResponse(status_code=404, body=b"{}"))
                ]
            )
        ),
        times=1,
    )
    _mock_am_get(
        moounit,
        "https://amp-api.music.apple.com/v1/me/history/heavy-rotation?limit=10",
        {
            "data": [
                {"id": "l.heavy1", "type": "library-albums"},
            ]
        },
    )
    _mock_am_get(
        moounit,
        "https://amp-api.music.apple.com/v1/me/library/albums/l.heavy1/tracks?limit=100",
        {
            "data": [
                {
                    "id": "i.libtrack1",
                    "type": "library-songs",
                    "attributes": {
                        "name": "Heavy Rotation Cut",
                        "artistName": "Parcels",
                        "albumName": "Day/Night",
                        "durationInMillis": 210000,
                        "playParams": {"catalogId": "60011"},
                    },
                }
            ]
        },
    )
    moounit.expect_command(
        MainCommand(
            set_cache=SetCacheRequest(
                key="auth:us:history:One More Time",
                ttl_seconds=1800,
            )
        ),
        MainCommandResponse(set_cache=SetCacheResponse(success=True)),
        times=1,
    )

    ret = moounit.send_command(
        ExtensionCommand(
            requested_recommendations=RequestedRecommendationsRequest(
                context=pb.RecommendationContext.RECOMMENDATION_CONTEXT_AUTOPLAY,
                related_songs=[
                    Song(
                        song=InnerSong(id="", title="One More Time"),
                        artists=[Artist(artist_name="Daft Punk")],
                    )
                ],
                refresh=True,
                limit=3,
            )
        )
    )
    assert [s.song.title for s in ret.requested_recommendations.songs] == [
        "Genesis",
        "Heavy Rotation Cut",
        "DVNO",
    ]
