# pylint: disable=no-member,unused-import,too-many-lines
import base64
import json
import os
import re
import shutil
import subprocess
import sys
import time
import pytest
from google.protobuf.struct_pb2 import Value
from core.types.protos.extensions_pb2 import (
    BatchHttpRequest,
    BatchHttpResponse,
    CapturedWebviewKey,
    ExtensionAccountDetail,
    ExtensionCommand,
    ExtensionProviderScope,
    GetCacheRequest,
    GetCacheResponse,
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
    WebviewKeySelector,
    WebviewStorageKind,
)
from core.types.protos.songs_pb2 import (
    Album,
    Artist,
    InnerSong,
    SearchResult,
    Song,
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
                    )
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

    assert len(scopes) == 8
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


def test_recommendations(authed_entry: Moounit):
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
    if IS_RECORD_MODE:
        assert resp.decryption_key
        assert len(resp.decryption_key) == 32
        _assert_live_stream_playable_and_seekable(
            resp.url, resp.decryption_key, resp.duration.seconds
        )


def test_search_cache_hit(entry: Moounit):
    cached_search = SearchResult(
        songs=[
            Song(
                song=InnerSong(
                    id="applemusic:cached_apple_1",
                    title="Cached Apple Song",
                )
            )
        ]
    )
    entry.expect_command(
        command=MainCommand(get_cache=GetCacheRequest(key="search:chill")),
        response=MainCommandResponse(
            get_cache=GetCacheResponse(data=cached_search.SerializeToString())
        ),
    )

    ret = entry.send_command(
        ExtensionCommand(
            requested_search_result=RequestedSearchResultRequest(query="chill")
        )
    )

    assert ret.HasField("requested_search_result")
    assert len(ret.requested_search_result.songs) == 1
    assert ret.requested_search_result.songs[0].song.title == "Cached Apple Song"


def _make_dummy_es256_jwt() -> str:
    def b64(data: bytes) -> str:
        return base64.urlsafe_b64encode(data).rstrip(b"=").decode("ascii")

    header = json.dumps({"typ": "JWT", "alg": "ES256", "kid": "TestKey"}).encode(
        "utf-8"
    )
    payload = json.dumps({"iss": "TEST", "iat": 1700000000, "exp": 1800000000}).encode(
        "utf-8"
    )
    signature = b"0" * 64
    return f"{b64(header)}.{b64(payload)}.{b64(signature)}"


def _boot_mocked_apple_music_entry(moounit: Moounit) -> Moounit:
    _register_common_mocks(moounit)
    dummy_jwt = _make_dummy_es256_jwt()
    moounit.expect_command(
        MainCommand(
            get_secure=GetSecureRequest(data=PreferenceData(key="media_user_token"))
        ),
        MainCommandResponse(
            get_secure=GetSecureResponse(
                data=PreferenceData(
                    key="media_user_token",
                    value=Value(string_value=DUMMY_MEDIA_USER_TOKEN),
                )
            )
        ),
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
                            body=b'<script src="/assets/index~TEST.js"></script>',
                        )
                    )
                ]
            )
        ),
    )
    moounit.expect_command(
        MainCommand(
            batch_http_request=BatchHttpRequest(
                requests=[
                    HttpRequest(
                        url="https://beta.music.apple.com/assets/index~TEST.js",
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
                            body=f'0.5.0-external",Ga="{dummy_jwt}"'.encode("utf-8"),
                        )
                    )
                ]
            )
        ),
    )
    moounit.expect_command(
        MainCommand(
            batch_http_request=BatchHttpRequest(
                requests=[
                    HttpRequest(
                        url="https://amp-api.music.apple.com/v1/me/storefront",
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
                            body=json.dumps(
                                {
                                    "data": [
                                        {
                                            "id": "us",
                                            "attributes": {
                                                "defaultLanguageTag": "en-US"
                                            },
                                        }
                                    ]
                                }
                            ).encode("utf-8"),
                        )
                    )
                ]
            )
        ),
    )
    moounit.expect_command(
        MainCommand(
            batch_http_request=BatchHttpRequest(
                requests=[
                    HttpRequest(
                        url="https://amp-api.music.apple.com/v1/me/social-profile",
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
                            body=json.dumps(
                                {"data": [{"attributes": {"name": "Test User"}}]}
                            ).encode("utf-8"),
                        )
                    )
                ]
            )
        ),
    )
    moounit.expect_command(
        MainCommand(
            set_account=SetAccountRequest(
                account=ExtensionAccountDetail(
                    id="apple_music",
                    package_name="app.moosync.apple.music",
                    name="Apple Music",
                    bg_color="#FA233B",
                    logged_in=True,
                    icon="",
                    username="Test User",
                )
            )
        ),
        MainCommandResponse(set_account=SetAccountResponse(success=True)),
    )
    moounit.call_entry()
    return moounit


def test_songs_omit_preview_and_web_playback_url(moounit: Moounit):
    entry = _boot_mocked_apple_music_entry(moounit)
    preview_url = "https://audio-ssl.itunes.apple.com/itunes-assets/AudioPreview.m4a"
    web_url = "https://music.apple.com/us/album/billie-jean/269573364"
    artwork = {
        "url": "https://is1-ssl.mzstatic.com/image/thumb/{w}x{h}.{f}",
        "width": 1500,
        "height": 1500,
        "bgColor": "0d0f11",
        "hasP3": False,
        "textColor1": "f2f5db",
        "textColor2": "e0e7d5",
        "textColor3": "c4c7b2",
        "textColor4": "b6bbae",
    }
    search_body = json.dumps(
        {
            "results": {
                "songs": {
                    "href": "/v1/catalog/us/search?term=Billie+Jean&types=songs",
                    "data": [
                        {
                            "id": "159293848",
                            "type": "songs",
                            "href": "/v1/catalog/us/songs/159293848",
                            "attributes": {
                                "albumArtistName": "Michael Jackson",
                                "albumName": "The Essential Michael Jackson",
                                "artistName": "Michael Jackson",
                                "artwork": artwork,
                                "audioLocale": "en-US",
                                "audioTraits": ["lossless"],
                                "composerName": "Michael Jackson",
                                "discNumber": 1,
                                "durationInMillis": 294601,
                                "genreNames": ["Pop"],
                                "hasLyrics": True,
                                "hasTimeSyncedLyrics": True,
                                "isAppleDigitalMaster": True,
                                "isMasteredForItunes": True,
                                "isVocalAttenuationAllowed": True,
                                "isrc": "USSM19902991",
                                "name": "Billie Jean (Single Version)",
                                "playParams": {"id": "159293848", "kind": "song"},
                                "previews": [{"url": preview_url}],
                                "releaseDate": "1982-11-30",
                                "trackNumber": 1,
                                "url": web_url,
                            },
                        }
                    ],
                }
            }
        }
    ).encode("utf-8")
    song_body = json.dumps(
        {
            "data": [
                {
                    "id": "269573364",
                    "type": "songs",
                    "href": "/v1/catalog/us/songs/269573364",
                    "attributes": {
                        "albumArtistName": "Michael Jackson",
                        "albumName": "Thriller",
                        "artistName": "Michael Jackson",
                        "artwork": artwork,
                        "audioLocale": "en-US",
                        "audioTraits": ["lossless"],
                        "composerName": "Michael Jackson",
                        "discNumber": 1,
                        "durationInMillis": 293802,
                        "genreNames": ["Pop"],
                        "hasLyrics": True,
                        "hasTimeSyncedLyrics": True,
                        "isAppleDigitalMaster": True,
                        "isMasteredForItunes": True,
                        "isVocalAttenuationAllowed": True,
                        "isrc": "USSM19902991",
                        "name": "Billie Jean",
                        "playParams": {"id": "269573364", "kind": "song"},
                        "previews": [{"url": preview_url}],
                        "releaseDate": "1982-11-30",
                        "trackNumber": 6,
                        "url": web_url,
                    },
                }
            ]
        }
    ).encode("utf-8")
    library_body = json.dumps(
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
                        "url": web_url,
                        "previews": [{"url": preview_url}],
                        "playParams": {"catalogId": "269573364"},
                        "artwork": artwork,
                    },
                }
            ]
        }
    ).encode("utf-8")

    entry.expect_command(
        MainCommand(get_cache=GetCacheRequest(key="search:billie jean")),
        MainCommandResponse(get_cache=GetCacheResponse()),
    )
    entry.expect_command(
        MainCommand(set_cache=SetCacheRequest(key="search:billie jean")),
        MainCommandResponse(set_cache=SetCacheResponse()),
    )
    entry.expect_command(
        MainCommand(
            batch_http_request=BatchHttpRequest(
                requests=[
                    HttpRequest(
                        url=(
                            "https://amp-api.music.apple.com/v1/catalog/us/search"
                            "?term=Billie%20Jean&types=songs,albums,artists,playlists"
                            "&limit=25&offset=0"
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
                            status_code=200, status_text="OK", body=search_body
                        )
                    )
                ]
            )
        ),
    )
    entry.expect_command(
        MainCommand(get_cache=GetCacheRequest(key="song:269573364")),
        MainCommandResponse(get_cache=GetCacheResponse()),
    )
    entry.expect_command(
        MainCommand(set_cache=SetCacheRequest(key="song:269573364")),
        MainCommandResponse(set_cache=SetCacheResponse()),
    )
    entry.expect_command(
        MainCommand(
            batch_http_request=BatchHttpRequest(
                requests=[
                    HttpRequest(
                        url=(
                            "https://amp-api.music.apple.com/v1/catalog/us/songs/"
                            "269573364?include=albums&extend=extendedAssetUrls"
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
                            status_code=200, status_text="OK", body=song_body
                        )
                    )
                ]
            )
        ),
    )
    entry.expect_command(
        MainCommand(get_cache=GetCacheRequest(key="playlist_songs:p.previewtest:")),
        MainCommandResponse(get_cache=GetCacheResponse()),
    )
    entry.expect_command(
        MainCommand(set_cache=SetCacheRequest(key="playlist_songs:p.previewtest:")),
        MainCommandResponse(set_cache=SetCacheResponse()),
    )
    entry.expect_command(
        MainCommand(
            batch_http_request=BatchHttpRequest(
                requests=[
                    HttpRequest(
                        url=(
                            "https://amp-api.music.apple.com/v1/me/library/playlists/"
                            "p.previewtest/tracks?limit=100"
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
                            status_code=200, status_text="OK", body=library_body
                        )
                    )
                ]
            )
        ),
    )

    search_ret = entry.send_command(
        ExtensionCommand(
            requested_search_result=RequestedSearchResultRequest(query="Billie Jean")
        )
    )
    song_ret = entry.send_command(
        ExtensionCommand(
            requested_song_from_id=RequestedSongFromIdRequest(id="applemusic:269573364")
        )
    )
    lib_ret = entry.send_command(
        ExtensionCommand(
            requested_playlist_songs=RequestedPlaylistSongsRequest(
                id="app.moosync.apple.music:applemusic:playlist:p.previewtest"
            )
        )
    )

    search_song = search_ret.requested_search_result.songs[0].song
    catalog_song = song_ret.requested_song_from_id.song.song
    library_song = lib_ret.requested_playlist_songs.songs[0].song
    assert not search_song.HasField("playback_url")
    assert search_song.url == web_url
    assert search_song.duration.seconds == 294
    assert not catalog_song.HasField("playback_url")
    assert catalog_song.url == web_url
    assert catalog_song.duration.seconds == 293
    assert not library_song.HasField("playback_url")
    assert library_song.url == web_url
    assert library_song.duration.seconds == 293


def test_playback_details_errors_when_webplayback_fails(moounit: Moounit):
    entry = _boot_mocked_apple_music_entry(moounit)
    entry.expect_command(
        MainCommand(
            batch_http_request=BatchHttpRequest(
                requests=[
                    HttpRequest(
                        url=(
                            "https://play.itunes.apple.com/WebObjects/MZPlay.woa/wa/"
                            "webPlayback"
                        ),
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
                            status_code=401, status_text="Unauthorized", body=b""
                        )
                    )
                ]
            )
        ),
    )

    with pytest.raises(Exception) as exc_info:
        entry.send_command(
            ExtensionCommand(
                playback_details_requested=PlaybackDetailsRequestedRequest(
                    song=Song(song=InnerSong(id="applemusic:269573364"))
                )
            )
        )

    assert "webplayback resolution failed" in str(exc_info.value).lower()


def test_playback_details_errors_when_webplayback_has_no_asset(moounit: Moounit):
    entry = _boot_mocked_apple_music_entry(moounit)
    entry.expect_command(
        MainCommand(
            batch_http_request=BatchHttpRequest(
                requests=[
                    HttpRequest(
                        url=(
                            "https://play.itunes.apple.com/WebObjects/MZPlay.woa/wa/"
                            "webPlayback"
                        ),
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
                            status_text="OK",
                            body=json.dumps(
                                {
                                    "songList": [
                                        {
                                            "artwork-urls": {
                                                "default": {
                                                    "url": "https://example.com/a.jpg"
                                                },
                                                "default@2x": {
                                                    "url": "https://example.com/a2x.jpg"
                                                },
                                                "image-type": "image/jpeg",
                                            },
                                            "assets": [],
                                            "hls-key-cert-url": "",
                                            "hls-key-server-url": "",
                                            "is-itunes-stream": False,
                                            "songId": "269573364",
                                            "widevine-cert-url": "",
                                        }
                                    ],
                                    "status": 0,
                                }
                            ).encode("utf-8"),
                        )
                    )
                ]
            )
        ),
    )

    with pytest.raises(Exception) as exc_info:
        entry.send_command(
            ExtensionCommand(
                playback_details_requested=PlaybackDetailsRequestedRequest(
                    song=Song(song=InnerSong(id="applemusic:269573364"))
                )
            )
        )

    assert "no playable webplayback asset" in str(exc_info.value).lower()
