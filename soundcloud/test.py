# pylint: disable=no-member,unused-import,too-many-lines
import json
import os
import sys
import time
from urllib.parse import quote
import pytest
import core.types.protos.extensions_pb2 as pb
import core.types.protos.preferences_pb2 as pref_pb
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
from google.protobuf.duration_pb2 import Duration
from google.protobuf.struct_pb2 import Value
from moounit import Moounit


def load_env() -> dict[str, str]:
    env_vars: dict[str, str] = {}
    candidates = [
        os.path.join(os.path.dirname(__file__), ".env"),
        os.path.join(
            os.environ.get("BUILD_WORKSPACE_DIRECTORY", ""), "soundcloud", ".env"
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
DUMMY_OAUTH_TOKEN = "dummy_soundcloud_oauth_token"
DUMMY_REFRESH_TOKEN = "dummy_soundcloud_refresh_token"

if IS_RECORD_MODE:
    OAUTH_TOKEN = _ENV.get(
        "SOUNDCLOUD_OAUTH_TOKEN",
        os.environ.get("SOUNDCLOUD_OAUTH_TOKEN", ""),
    )
    REFRESH_TOKEN = _ENV.get(
        "SOUNDCLOUD_REFRESH_TOKEN",
        os.environ.get("SOUNDCLOUD_REFRESH_TOKEN", ""),
    )
else:
    OAUTH_TOKEN = DUMMY_OAUTH_TOKEN
    REFRESH_TOKEN = DUMMY_REFRESH_TOKEN


def _register_common_mocks(moounit: Moounit) -> None:
    moounit.replay_ignore(
        request=pb.BatchHttpRequest(),
        ignore_fields=[
            "requests.headers",
            "requests.body",
            "headers.user-agent",
            "headers.User-Agent",
            "headers.authorization",
            "headers.Authorization",
            "headers.cookie",
            "headers.Cookie",
            "headers.x-sc-application-id",
            "headers.X-SC-Application-Id",
        ],
    )
    moounit.replay_ignore(
        request=pb.MainCommand(),
        ignore_fields=[
            "set_secure.data.value.string_value",
            "set_cache.data",
        ],
    )
    moounit.replay_ignore(
        request=pb.SetCacheRequest(),
        ignore_fields=["data"],
    )
    moounit.expect_command(
        pb.MainCommand(register_oauth=pb.RegisterOauthRequest(url="soundcloud")),
        pb.MainCommandResponse(register_oauth=pb.RegisterOauthResponse(success=True)),
        times=-1,
    )
    moounit.expect_command(
        pb.MainCommand(
            register_user_preference=pb.RegisterUserPreferenceRequest(
                prefs=[
                    pref_pb.PreferenceItem(
                        pref_type=pref_pb.PreferenceType.PREFERENCE_TYPE_TEXT_INPUT_GROUP,
                        title="OAuth Token",
                        id="oauth_token",
                        subtitle="SoundCloud oauth_token cookie for Go+ and library access",
                    ),
                ]
            )
        ),
        pb.MainCommandResponse(
            register_user_preference=pb.RegisterUserPreferenceResponse()
        ),
        times=-1,
    )


def _mock_empty_secure(moounit: Moounit, key: str) -> None:
    moounit.expect_command(
        pb.MainCommand(get_secure=pb.GetSecureRequest(data=pb.PreferenceData(key=key))),
        pb.MainCommandResponse(
            get_secure=pb.GetSecureResponse(data=pb.PreferenceData())
        ),
    )


@pytest.fixture
def entry(moounit: Moounit):
    _register_common_mocks(moounit)
    _mock_empty_secure(moounit, "oauth_token")
    _mock_empty_secure(moounit, "oauth_refresh_token")
    moounit.expect_command(
        pb.MainCommand(
            set_account=pb.SetAccountRequest(
                account=pb.ExtensionAccountDetail(
                    id="soundcloud",
                    package_name="app.moosync.soundcloud",
                    name="SoundCloud",
                    bg_color="#FF5500",
                    logged_in=False,
                    icon="",
                )
            )
        ),
        pb.MainCommandResponse(set_account=pb.SetAccountResponse(success=True)),
    )
    moounit.call_entry()
    return moounit


@pytest.fixture
def authed_entry(moounit: Moounit):
    _register_common_mocks(moounit)
    moounit.expect_command(
        pb.MainCommand(
            get_secure=pb.GetSecureRequest(data=pb.PreferenceData(key="oauth_token"))
        ),
        pb.MainCommandResponse(
            get_secure=pb.GetSecureResponse(
                data=pb.PreferenceData(
                    key="oauth_token",
                    value=Value(string_value=OAUTH_TOKEN),
                )
            )
        ),
    )
    moounit.expect_command(
        pb.MainCommand(
            get_secure=pb.GetSecureRequest(
                data=pb.PreferenceData(key="oauth_refresh_token")
            )
        ),
        pb.MainCommandResponse(
            get_secure=pb.GetSecureResponse(
                data=pb.PreferenceData(
                    key="oauth_refresh_token",
                    value=Value(string_value=REFRESH_TOKEN),
                )
            )
        ),
    )
    moounit.expect_command(
        pb.MainCommand(
            set_account=pb.SetAccountRequest(
                account=pb.ExtensionAccountDetail(
                    id="soundcloud",
                    package_name="app.moosync.soundcloud",
                    name="SoundCloud",
                    bg_color="#FF5500",
                    logged_in=True,
                    icon="",
                    username="SoundCloud User",
                )
            )
        ),
        pb.MainCommandResponse(set_account=pb.SetAccountResponse(success=True)),
    )
    moounit.call_entry()
    return moounit


def test_get_provider_scopes(entry: Moounit):
    scopes = sorted(s.scope for s in entry.manifest.scopes)

    expected = sorted(
        [
            pb.ExtensionProviderScope.SEARCH,
            pb.ExtensionProviderScope.PLAYBACK_DETAILS,
            pb.ExtensionProviderScope.PLAYLISTS,
            pb.ExtensionProviderScope.PLAYLIST_SONGS,
            pb.ExtensionProviderScope.ARTIST_SONGS,
            pb.ExtensionProviderScope.ALBUM_SONGS,
            pb.ExtensionProviderScope.RECOMMENDATIONS,
            pb.ExtensionProviderScope.ACCOUNTS,
            pb.ExtensionProviderScope.ANALYTICS,
        ]
    )
    assert scopes == expected


def test_manifest_webview_permissions(entry: Moounit):
    webview_keys = list(entry.manifest.permissions.webview_keys)
    assert len(webview_keys) == 2
    by_key = {perm.key: perm for perm in webview_keys}
    assert set(by_key.keys()) == {"oauth_token", "oauth_refresh_token"}
    for perm in webview_keys:
        assert perm.storage == pb.WebviewStorageKind.WEBVIEW_STORAGE_COOKIE
        assert perm.origin == "https://soundcloud.com"
        assert perm.justification


def test_login_and_logout_flow(entry: Moounit):
    pre_account = entry.accounts.get("soundcloud")
    assert pre_account is not None
    assert pre_account.logged_in is False

    ret = entry.send_command(
        pb.ExtensionCommand(
            perform_account_login=pb.PerformAccountLoginRequest(login_status=True)
        )
    )
    assert ret.HasField("perform_account_login")
    assert ret.perform_account_login.url == "https://soundcloud.com/signin"
    assert ret.perform_account_login.HasField("webview")
    webview = ret.perform_account_login.webview
    assert webview.auto_complete_on_keys is True
    assert list(webview.keys) == [
        pb.WebviewKeySelector(
            storage=pb.WebviewStorageKind.WEBVIEW_STORAGE_COOKIE,
            origin="https://soundcloud.com",
            key="oauth_token",
        ),
        pb.WebviewKeySelector(
            storage=pb.WebviewStorageKind.WEBVIEW_STORAGE_COOKIE,
            origin="https://soundcloud.com",
            key="oauth_refresh_token",
        ),
    ]

    token = OAUTH_TOKEN or DUMMY_OAUTH_TOKEN
    refresh = REFRESH_TOKEN or DUMMY_REFRESH_TOKEN
    entry.expect_command(
        pb.MainCommand(
            set_secure=pb.SetSecureRequest(
                data=pb.PreferenceData(
                    key="oauth_token",
                    value=Value(string_value=token),
                )
            )
        ),
        pb.MainCommandResponse(set_secure=pb.SetSecureResponse()),
    )
    entry.expect_command(
        pb.MainCommand(
            set_secure=pb.SetSecureRequest(
                data=pb.PreferenceData(
                    key="oauth_refresh_token",
                    value=Value(string_value=refresh),
                )
            )
        ),
        pb.MainCommandResponse(set_secure=pb.SetSecureResponse()),
    )
    entry.expect_command(
        pb.MainCommand(
            set_account=pb.SetAccountRequest(
                account=pb.ExtensionAccountDetail(
                    id="soundcloud",
                    package_name="app.moosync.soundcloud",
                    name="SoundCloud",
                    bg_color="#FF5500",
                    logged_in=True,
                    icon="",
                    username="SoundCloud User",
                )
            )
        ),
        pb.MainCommandResponse(set_account=pb.SetAccountResponse(success=True)),
    )

    cb_ret = entry.send_command(
        pb.ExtensionCommand(
            oauth_callback=pb.OauthCallbackRequest(
                callback_uri="https://soundcloud.com/discover",
                captured_keys=[
                    pb.CapturedWebviewKey(
                        storage=pb.WebviewStorageKind.WEBVIEW_STORAGE_COOKIE,
                        origin="https://soundcloud.com",
                        key="oauth_token",
                        value=token,
                    ),
                    pb.CapturedWebviewKey(
                        storage=pb.WebviewStorageKind.WEBVIEW_STORAGE_COOKIE,
                        origin="https://soundcloud.com",
                        key="oauth_refresh_token",
                        value=refresh,
                    ),
                ],
            )
        )
    )
    assert cb_ret.HasField("oauth_callback")
    account = entry.accounts.get("soundcloud")
    assert account is not None
    assert account.logged_in is True
    assert account.username == "SoundCloud User"

    entry.expect_command(
        pb.MainCommand(
            set_secure=pb.SetSecureRequest(data=pb.PreferenceData(key="oauth_token"))
        ),
        pb.MainCommandResponse(set_secure=pb.SetSecureResponse()),
    )
    entry.expect_command(
        pb.MainCommand(
            set_secure=pb.SetSecureRequest(
                data=pb.PreferenceData(key="oauth_refresh_token")
            )
        ),
        pb.MainCommandResponse(set_secure=pb.SetSecureResponse()),
    )
    entry.expect_command(
        pb.MainCommand(
            set_account=pb.SetAccountRequest(
                account=pb.ExtensionAccountDetail(
                    id="soundcloud",
                    package_name="app.moosync.soundcloud",
                    name="SoundCloud",
                    bg_color="#FF5500",
                    logged_in=False,
                    icon="",
                )
            )
        ),
        pb.MainCommandResponse(set_account=pb.SetAccountResponse(success=True)),
    )

    logout_ret = entry.send_command(
        pb.ExtensionCommand(
            perform_account_login=pb.PerformAccountLoginRequest(login_status=False)
        )
    )
    assert logout_ret.HasField("perform_account_login")
    assert logout_ret.perform_account_login.url == ""
    assert not logout_ret.perform_account_login.HasField("webview")
    logged_out = entry.accounts.get("soundcloud")
    assert logged_out is not None
    assert logged_out.logged_in is False


def test_playlists_requires_login(entry: Moounit):
    with pytest.raises(Exception) as exc_info:
        entry.send_command(
            pb.ExtensionCommand(
                requested_playlists=pb.RequestedPlaylistsRequest(refresh=False)
            )
        )
    assert "Not logged in" in str(exc_info.value)


def test_search(entry: Moounit):
    ret = entry.send_command(
        pb.ExtensionCommand(
            requested_search_result=pb.RequestedSearchResultRequest(query="daft punk")
        )
    )

    res = ret.requested_search_result
    assert len(res.songs) > 0
    for song in res.songs:
        assert song.song.id.startswith("app.moosync.soundcloud:")
        assert not song.song.HasField("playback_url")
        assert len(song.artists) > 0
        assert song.artists[0].artist_name.strip() != ""
        assert song.artists[0].artist_id.startswith("app.moosync.soundcloud:")
        assert song.song.duration.seconds != 30

    assert len(res.artists) > 0
    assert res.artists[0].artist_id.startswith("app.moosync.soundcloud:")
    assert res.artists[0].artist_name.strip() != ""

    assert len(res.albums) > 0
    assert res.albums[0].album_id.startswith("app.moosync.soundcloud:")
    assert res.albums[0].album_name.strip() != ""

    assert len(res.playlists) > 0
    assert res.playlists[0].playlist_id.startswith("app.moosync.soundcloud:")
    assert res.playlists[0].playlist_name.strip() != ""


def test_playback_details(entry: Moounit):
    entry.expect_command(
        pb.MainCommand(get_cache=pb.GetCacheRequest(key="playback:498655485")),
        pb.MainCommandResponse(get_cache=pb.GetCacheResponse()),
        times=1,
    )
    entry.expect_command(
        pb.MainCommand(set_cache=pb.SetCacheRequest(key="playback:498655485")),
        pb.MainCommandResponse(set_cache=pb.SetCacheResponse(success=True)),
        times=1,
    )
    entry.expect_command(
        pb.MainCommand(set_cache=pb.SetCacheRequest(key="playback_offline:498655485")),
        pb.MainCommandResponse(set_cache=pb.SetCacheResponse(success=True)),
        times=1,
    )
    entry.expect_command(
        pb.MainCommand(
            set_secure=pb.SetSecureRequest(
                data=pb.PreferenceData(key="drm_key:498655485")
            )
        ),
        pb.MainCommandResponse(set_secure=pb.SetSecureResponse(success=True)),
        times=1,
    )
    ret = entry.send_command(
        pb.ExtensionCommand(
            playback_details_requested=pb.PlaybackDetailsRequestedRequest(
                song=Song(
                    song=InnerSong(
                        id="app.moosync.soundcloud:498655485",
                    )
                )
            )
        )
    )

    assert ret.HasField("playback_details_requested")
    details = ret.playback_details_requested
    assert details.url.startswith("https://")
    assert "/cbcs/" not in details.url
    assert details.duration.seconds == 158
    assert details.HasField("expires_at")
    assert details.expires_at.seconds > 0
    assert details.cache_key == "soundcloud:498655485"


def test_playback_details_snip_rejected(entry: Moounit):
    entry.expect_command(
        pb.MainCommand(get_cache=pb.GetCacheRequest(key="playback:254112221")),
        pb.MainCommandResponse(get_cache=pb.GetCacheResponse()),
        times=1,
    )
    entry.expect_command(
        pb.MainCommand(get_cache=pb.GetCacheRequest(key="playback_offline:254112221")),
        pb.MainCommandResponse(get_cache=pb.GetCacheResponse()),
        times=1,
    )
    with pytest.raises(Exception) as exc_info:
        entry.send_command(
            pb.ExtensionCommand(
                playback_details_requested=pb.PlaybackDetailsRequestedRequest(
                    song=Song(
                        song=InnerSong(
                            id="app.moosync.soundcloud:254112221",
                        )
                    )
                )
            )
        )
    assert "SNIP" in str(exc_info.value)


def test_artist_songs(entry: Moounit):
    ret = entry.send_command(
        pb.ExtensionCommand(
            requested_artist_songs=pb.RequestedArtistSongsRequest(
                artist=Artist(artist_id="app.moosync.soundcloud:203812859")
            )
        )
    )

    songs = ret.requested_artist_songs.songs
    assert len(songs) > 0
    assert songs[0].song.id.startswith("app.moosync.soundcloud:")
    assert len(songs[0].artists) > 0
    assert songs[0].artists[0].artist_name.strip() != ""
    assert songs[0].song.duration.seconds > 60


def test_album_songs(entry: Moounit):
    ret = entry.send_command(
        pb.ExtensionCommand(
            requested_album_songs=pb.RequestedAlbumSongsRequest(
                album=Album(album_id="app.moosync.soundcloud:243583729")
            )
        )
    )

    songs = ret.requested_album_songs.songs
    assert len(songs) >= 13
    for song in songs:
        assert song.song.id.startswith("app.moosync.soundcloud:")
        assert len(song.artists) > 0
        assert song.artists[0].artist_name.strip() != ""
    aerodynamic = next(s for s in songs if s.song.title == "Aerodynamic")
    assert aerodynamic.song.duration.seconds == 212


def test_playlist_songs(entry: Moounit):
    ret = entry.send_command(
        pb.ExtensionCommand(
            requested_playlist_songs=pb.RequestedPlaylistSongsRequest(
                id="app.moosync.soundcloud:1858325502"
            )
        )
    )

    songs = ret.requested_playlist_songs.songs
    assert len(songs) > 0
    assert songs[0].song.id.startswith("app.moosync.soundcloud:")
    assert len(songs[0].artists) > 0
    assert songs[0].artists[0].artist_name.strip() != ""


def test_search_cache_hit(entry: Moounit):
    cached_json = json.dumps(
        {
            "songs": [
                {
                    "song": {
                        "id": "soundcloud:cached_sc_1",
                        "title": "Cached SoundCloud Track",
                        "type": 1,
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
        command=pb.MainCommand(get_cache=pb.GetCacheRequest(key="search:electronic")),
        response=pb.MainCommandResponse(
            get_cache=pb.GetCacheResponse(data=cached_json)
        ),
    )

    ret = entry.send_command(
        pb.ExtensionCommand(
            requested_search_result=pb.RequestedSearchResultRequest(query="electronic")
        )
    )

    assert ret.HasField("requested_search_result")
    assert len(ret.requested_search_result.songs) == 1
    assert ret.requested_search_result.songs[0].song.title == "Cached SoundCloud Track"


@pytest.mark.skipif(
    not (IS_RECORD_MODE and OAUTH_TOKEN),
    reason="Requires SOUNDCLOUD_OAUTH_TOKEN in soundcloud/.env during --record",
)
def test_go_plus_playlists_and_playback(authed_entry: Moounit):
    playlists_ret = authed_entry.send_command(
        pb.ExtensionCommand(
            requested_playlists=pb.RequestedPlaylistsRequest(refresh=True)
        )
    )
    playlists = playlists_ret.requested_playlists.playlists
    assert len(playlists) >= 1
    assert playlists[0].playlist_id == "app.moosync.soundcloud:likes"

    likes_ret = authed_entry.send_command(
        pb.ExtensionCommand(
            requested_playlist_songs=pb.RequestedPlaylistSongsRequest(
                id="app.moosync.soundcloud:likes",
                refresh=True,
            )
        )
    )
    assert likes_ret.HasField("requested_playlist_songs")

    go_plus_track_id = _ENV.get("SOUNDCLOUD_GO_PLUS_TRACK_ID", "2428757886")
    pb_ret = authed_entry.send_command(
        pb.ExtensionCommand(
            playback_details_requested=pb.PlaybackDetailsRequestedRequest(
                song=Song(
                    song=InnerSong(id=f"app.moosync.soundcloud:{go_plus_track_id}")
                )
            )
        )
    )
    assert pb_ret.HasField("playback_details_requested")
    details = pb_ret.playback_details_requested
    assert details.url.startswith("https://")
    assert details.duration.seconds > 30
    if "/cenc/" in details.url:
        assert len(details.decryption_key) == 32


def test_search_ignores_foreign_urls(entry: Moounit):
    for query in [
        "https://open.spotify.com/track/4uLU6hMCjMI75M1A2tKUQC",
        "spotify:track:4uLU6hMCjMI75M1A2tKUQC",
        "https://www.youtube.com/watch?v=dQw4w9WgXcQ",
        "https://music.apple.com/us/album/thriller/269572838",
    ]:
        ret = entry.send_command(
            pb.ExtensionCommand(
                requested_search_result=pb.RequestedSearchResultRequest(query=query)
            )
        )
        assert ret.HasField("requested_search_result")
        assert len(ret.requested_search_result.songs) == 0
        assert len(ret.requested_search_result.albums) == 0
        assert len(ret.requested_search_result.artists) == 0
        assert len(ret.requested_search_result.playlists) == 0


def test_search_soundcloud_url_cache_hit(entry: Moounit):
    track_url = "https://soundcloud.com/daft-punk/aerodynamic"
    cached_json = json.dumps(
        {
            "songs": [
                {
                    "song": {"id": "12345", "title": "Resolved Track", "type": 1},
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
        command=pb.MainCommand(get_cache=pb.GetCacheRequest(key=f"search:{track_url}")),
        response=pb.MainCommandResponse(
            get_cache=pb.GetCacheResponse(data=cached_json)
        ),
    )
    ret = entry.send_command(
        pb.ExtensionCommand(
            requested_search_result=pb.RequestedSearchResultRequest(query=track_url)
        )
    )
    assert len(ret.requested_search_result.songs) == 1
    assert (
        ret.requested_search_result.songs[0].song.id == "app.moosync.soundcloud:12345"
    )


def test_search_soundcloud_url_resolve(entry: Moounit):
    client_id = "0123456789abcdef0123456789abcdef"
    entry.replay_ignore(
        request=pb.SetCacheRequest(), ignore_fields=["data", "ttl_seconds"]
    )
    entry.expect_command(
        pb.MainCommand(
            get_cache=pb.GetCacheRequest(
                key="search:https://soundcloud.com/daft-punk/aerodynamic"
            )
        ),
        pb.MainCommandResponse(get_cache=pb.GetCacheResponse()),
        times=1,
    )
    entry.expect_command(
        pb.MainCommand(
            batch_http_request=pb.BatchHttpRequest(
                requests=[pb.HttpRequest(url="https://soundcloud.com", method="GET")]
            )
        ),
        pb.MainCommandResponse(
            batch_http_request=pb.BatchHttpResponse(
                responses=[
                    pb.HttpResult(
                        response=pb.HttpResponse(
                            status_code=200,
                            body=(
                                b'<script src="https://a-v2.sndcdn.com/assets/'
                                b'app.js"></script>'
                            ),
                        )
                    )
                ]
            )
        ),
        times=1,
    )
    entry.expect_command(
        pb.MainCommand(
            batch_http_request=pb.BatchHttpRequest(
                requests=[
                    pb.HttpRequest(
                        url="https://a-v2.sndcdn.com/assets/app.js", method="GET"
                    )
                ]
            )
        ),
        pb.MainCommandResponse(
            batch_http_request=pb.BatchHttpResponse(
                responses=[
                    pb.HttpResult(
                        response=pb.HttpResponse(
                            status_code=200,
                            body=f'client_id:"{client_id}"'.encode("utf-8"),
                        )
                    )
                ]
            )
        ),
        times=1,
    )
    cases = [
        (
            "https://soundcloud.com/daft-punk/aerodynamic",
            {
                "kind": "track",
                "id": 101,
                "title": "Aerodynamic",
                "duration": 212000,
                "policy": "ALLOW",
                "user": {"id": 1, "username": "Daft Punk"},
            },
            lambda r: len(r.songs) == 1
            and r.songs[0].song.id == "app.moosync.soundcloud:101",
        ),
        (
            "https://soundcloud.com/daft-punk/sets/discovery",
            {
                "kind": "playlist",
                "is_album": True,
                "id": 202,
                "title": "Discovery",
                "track_count": 14,
                "user": {"id": 1, "username": "Daft Punk"},
            },
            lambda r: len(r.albums) == 1
            and r.albums[0].album_id == "app.moosync.soundcloud:202",
        ),
        (
            "https://soundcloud.com/daft-punk/sets/favorites",
            {
                "kind": "playlist",
                "is_album": False,
                "id": 303,
                "title": "Favorites",
                "track_count": 5,
            },
            lambda r: len(r.playlists) == 1
            and r.playlists[0].playlist_id == "app.moosync.soundcloud:303",
        ),
        (
            "https://soundcloud.com/daft-punk",
            {
                "kind": "user",
                "id": 404,
                "username": "Daft Punk",
                "track_count": 42,
            },
            lambda r: len(r.artists) == 1
            and r.artists[0].artist_id == "app.moosync.soundcloud:404",
        ),
    ]
    for idx, (sc_url, payload, check) in enumerate(cases):
        if idx > 0:
            entry.expect_command(
                pb.MainCommand(get_cache=pb.GetCacheRequest(key=f"search:{sc_url}")),
                pb.MainCommandResponse(get_cache=pb.GetCacheResponse()),
                times=1,
            )
        resolve_url = (
            f"https://api-v2.soundcloud.com/resolve"
            f"?url={quote(sc_url, safe='')}&client_id={client_id}"
        )
        entry.expect_command(
            pb.MainCommand(
                batch_http_request=pb.BatchHttpRequest(
                    requests=[pb.HttpRequest(url=resolve_url, method="GET")]
                )
            ),
            pb.MainCommandResponse(
                batch_http_request=pb.BatchHttpResponse(
                    responses=[
                        pb.HttpResult(
                            response=pb.HttpResponse(
                                status_code=200,
                                body=json.dumps(payload).encode("utf-8"),
                            )
                        )
                    ]
                )
            ),
            times=1,
        )
        entry.expect_command(
            pb.MainCommand(set_cache=pb.SetCacheRequest(key=f"search:{sc_url}")),
            pb.MainCommandResponse(set_cache=pb.SetCacheResponse(success=True)),
            times=1,
        )
        entry.expect_command(
            pb.MainCommand(system_time=pb.SystemTimeRequest()),
            pb.MainCommandResponse(
                system_time=pb.SystemTimeResponse(timestamp=1700000000)
            ),
            times=1,
        )
        ret = entry.send_command(
            pb.ExtensionCommand(
                requested_search_result=pb.RequestedSearchResultRequest(query=sc_url)
            )
        )
        assert check(ret.requested_search_result), f"Failed for {sc_url}: {ret}"


def test_playback_details_offline_hydrates_drm_key_from_secure(entry: Moounit):
    cached_json = json.dumps(
        {
            "url": "https://example.com/sc_track.m3u8",
            "cache_key": "soundcloud:987654",
        }
    ).encode("utf-8")
    entry.expect_command(
        pb.MainCommand(get_network_status=pb.GetNetworkStatusRequest()),
        pb.MainCommandResponse(
            get_network_status=pb.GetNetworkStatusResponse(is_online=False)
        ),
        times=1,
    )
    entry.expect_command(
        pb.MainCommand(get_cache=pb.GetCacheRequest(key="playback_offline:987654")),
        pb.MainCommandResponse(get_cache=pb.GetCacheResponse(data=cached_json)),
        times=1,
    )
    entry.expect_command(
        pb.MainCommand(
            get_secure=pb.GetSecureRequest(data=pb.PreferenceData(key="drm_key:987654"))
        ),
        pb.MainCommandResponse(
            get_secure=pb.GetSecureResponse(
                data=pb.PreferenceData(
                    key="drm_key:987654",
                    value=Value(string_value="cafebabe00112233"),
                )
            )
        ),
        times=1,
    )

    ret = entry.send_command(
        pb.ExtensionCommand(
            playback_details_requested=pb.PlaybackDetailsRequestedRequest(
                song=Song(
                    song=InnerSong(
                        id="app.moosync.soundcloud:987654",
                        extension="app.moosync.soundcloud",
                    )
                )
            )
        )
    )
    resp = ret.playback_details_requested
    assert resp.url == "https://example.com/sc_track.m3u8"
    assert resp.cache_key == "soundcloud:987654"
    assert not resp.decryption_key


def test_playback_details_fallback_search_by_artist_and_title(entry: Moounit):
    client_id = "0123456789abcdef0123456789abcdef"
    entry.replay_ignore(
        request=pb.SetCacheRequest(), ignore_fields=["data", "ttl_seconds"]
    )
    entry.expect_command(
        pb.MainCommand(
            get_cache=pb.GetCacheRequest(key="fallback_track:wildfire fairlane")
        ),
        pb.MainCommandResponse(get_cache=pb.GetCacheResponse()),
        times=1,
    )
    entry.expect_command(
        pb.MainCommand(get_network_status=pb.GetNetworkStatusRequest()),
        pb.MainCommandResponse(
            get_network_status=pb.GetNetworkStatusResponse(is_online=True)
        ),
        times=1,
    )
    entry.expect_command(
        pb.MainCommand(
            batch_http_request=pb.BatchHttpRequest(
                requests=[pb.HttpRequest(url="https://soundcloud.com", method="GET")]
            )
        ),
        pb.MainCommandResponse(
            batch_http_request=pb.BatchHttpResponse(
                responses=[
                    pb.HttpResult(
                        response=pb.HttpResponse(
                            status_code=200,
                            body=(
                                b'<script src="https://a-v2.sndcdn.com/assets/'
                                b'app.js"></script>'
                            ),
                        )
                    )
                ]
            )
        ),
        times=1,
    )
    entry.expect_command(
        pb.MainCommand(
            batch_http_request=pb.BatchHttpRequest(
                requests=[
                    pb.HttpRequest(
                        url="https://a-v2.sndcdn.com/assets/app.js", method="GET"
                    )
                ]
            )
        ),
        pb.MainCommandResponse(
            batch_http_request=pb.BatchHttpResponse(
                responses=[
                    pb.HttpResult(
                        response=pb.HttpResponse(
                            status_code=200,
                            body=f'client_id:"{client_id}"'.encode("utf-8"),
                        )
                    )
                ]
            )
        ),
        times=1,
    )
    search_url = (
        f"https://api-v2.soundcloud.com/search/tracks"
        f"?q={quote('Wildfire Fairlane', safe='')}&limit=15&offset=0&client_id={client_id}"
    )
    transcoding_url = (
        "https://api-v2.soundcloud.com/media/"
        "soundcloud:tracks:5550002/12345/stream/progressive"
    )
    search_payload = {
        "collection": [
            {
                "id": 5550001,
                "title": "Wildfire (Remix)",
                "duration": 217000,
                "policy": "ALLOW",
                "user": {"id": 1, "username": "Fairlane"},
                "media": {
                    "transcodings": [
                        {
                            "url": "https://api-v2.soundcloud.com/media/remix/stream/progressive",
                            "preset": "mp3_1_0",
                            "quality": "sq",
                            "snipped": False,
                            "format": {
                                "protocol": "progressive",
                                "mime_type": "audio/mpeg",
                            },
                        }
                    ]
                },
            },
            {
                "id": 5550003,
                "title": "Wildfire",
                "duration": 30000,
                "policy": "SNIP",
                "user": {"id": 1, "username": "Fairlane"},
                "media": {"transcodings": []},
            },
            {
                "id": 5550002,
                "title": "Wildfire",
                "duration": 217000,
                "policy": "ALLOW",
                "track_authorization": "auth_tok",
                "user": {"id": 1, "username": "Fairlane"},
                "media": {
                    "transcodings": [
                        {
                            "url": transcoding_url,
                            "preset": "mp3_1_0",
                            "quality": "sq",
                            "snipped": False,
                            "format": {
                                "protocol": "progressive",
                                "mime_type": "audio/mpeg",
                            },
                        }
                    ]
                },
            },
        ]
    }
    entry.expect_command(
        pb.MainCommand(
            batch_http_request=pb.BatchHttpRequest(
                requests=[pb.HttpRequest(url=search_url, method="GET")]
            )
        ),
        pb.MainCommandResponse(
            batch_http_request=pb.BatchHttpResponse(
                responses=[
                    pb.HttpResult(
                        response=pb.HttpResponse(
                            status_code=200,
                            body=json.dumps(search_payload).encode("utf-8"),
                        )
                    )
                ]
            )
        ),
        times=1,
    )
    media_url = f"{transcoding_url}?track_authorization=auth_tok&client_id={client_id}"
    entry.expect_command(
        pb.MainCommand(
            batch_http_request=pb.BatchHttpRequest(
                requests=[pb.HttpRequest(url=media_url, method="GET")]
            )
        ),
        pb.MainCommandResponse(
            batch_http_request=pb.BatchHttpResponse(
                responses=[
                    pb.HttpResult(
                        response=pb.HttpResponse(
                            status_code=200,
                            body=json.dumps(
                                {"url": "https://cf-media.sndcdn.com/wildfire.mp3"}
                            ).encode("utf-8"),
                        )
                    )
                ]
            )
        ),
        times=1,
    )
    entry.expect_command(
        pb.MainCommand(system_time=pb.SystemTimeRequest()),
        pb.MainCommandResponse(system_time=pb.SystemTimeResponse(timestamp=1700000000)),
        times=1,
    )
    entry.expect_command(
        pb.MainCommand(
            set_cache=pb.SetCacheRequest(key="fallback_track:wildfire fairlane")
        ),
        pb.MainCommandResponse(set_cache=pb.SetCacheResponse(success=True)),
        times=1,
    )
    entry.expect_command(
        pb.MainCommand(set_cache=pb.SetCacheRequest(key="playback:5550002")),
        pb.MainCommandResponse(set_cache=pb.SetCacheResponse(success=True)),
        times=1,
    )
    entry.expect_command(
        pb.MainCommand(set_cache=pb.SetCacheRequest(key="playback_offline:5550002")),
        pb.MainCommandResponse(set_cache=pb.SetCacheResponse(success=True)),
        times=1,
    )
    entry.expect_command(
        pb.MainCommand(
            set_secure=pb.SetSecureRequest(
                data=pb.PreferenceData(key="drm_key:5550002")
            )
        ),
        pb.MainCommandResponse(set_secure=pb.SetSecureResponse(success=True)),
        times=1,
    )

    ret = entry.send_command(
        pb.ExtensionCommand(
            playback_details_requested=pb.PlaybackDetailsRequestedRequest(
                song=Song(
                    song=InnerSong(
                        id="app.moosync.tidal:track:92712705",
                        title="Wildfire",
                        extension="app.moosync.tidal",
                        duration=Duration(seconds=217),
                    ),
                    artists=[
                        Artist(artist_name="Fairlane"),
                        Artist(artist_name="Nevve"),
                    ],
                )
            )
        )
    )
    resp = ret.playback_details_requested
    assert resp.url == "https://cf-media.sndcdn.com/wildfire.mp3"
    assert resp.duration.seconds == 217
    assert resp.cache_key == "soundcloud:5550002"
    assert resp.HasField("expires_at")


def test_playback_details_fallback_offline_cache_hit(entry: Moounit):
    cached_json = json.dumps(
        {
            "url": "https://cf-media.sndcdn.com/wildfire_cached.m3u8",
            "cache_key": "soundcloud:5550002",
        }
    ).encode("utf-8")
    entry.expect_command(
        pb.MainCommand(
            get_cache=pb.GetCacheRequest(key="fallback_track:wildfire fairlane")
        ),
        pb.MainCommandResponse(get_cache=pb.GetCacheResponse(data=b"5550002")),
        times=1,
    )
    entry.expect_command(
        pb.MainCommand(get_network_status=pb.GetNetworkStatusRequest()),
        pb.MainCommandResponse(
            get_network_status=pb.GetNetworkStatusResponse(is_online=False)
        ),
        times=1,
    )
    entry.expect_command(
        pb.MainCommand(get_cache=pb.GetCacheRequest(key="playback_offline:5550002")),
        pb.MainCommandResponse(get_cache=pb.GetCacheResponse(data=cached_json)),
        times=1,
    )
    entry.expect_command(
        pb.MainCommand(
            get_secure=pb.GetSecureRequest(
                data=pb.PreferenceData(key="drm_key:5550002")
            )
        ),
        pb.MainCommandResponse(
            get_secure=pb.GetSecureResponse(
                data=pb.PreferenceData(
                    key="drm_key:5550002",
                    value=Value(string_value="deadbeef00112233"),
                )
            )
        ),
        times=1,
    )

    ret = entry.send_command(
        pb.ExtensionCommand(
            playback_details_requested=pb.PlaybackDetailsRequestedRequest(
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
    assert resp.url == "https://cf-media.sndcdn.com/wildfire_cached.m3u8"
    assert resp.cache_key == "soundcloud:5550002"
    assert not resp.decryption_key


def test_playback_details_foreign_without_title_rejected(entry: Moounit):
    with pytest.raises(Exception) as exc_info:
        entry.send_command(
            pb.ExtensionCommand(
                playback_details_requested=pb.PlaybackDetailsRequestedRequest(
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


def _mock_sc_client_id(moounit: Moounit, client_id: str) -> None:
    moounit.expect_command(
        pb.MainCommand(
            batch_http_request=pb.BatchHttpRequest(
                requests=[pb.HttpRequest(url="https://soundcloud.com", method="GET")]
            )
        ),
        pb.MainCommandResponse(
            batch_http_request=pb.BatchHttpResponse(
                responses=[
                    pb.HttpResult(
                        response=pb.HttpResponse(
                            status_code=200,
                            body=(
                                b'<script src="https://a-v2.sndcdn.com/assets/'
                                b'app.js"></script>'
                            ),
                        )
                    )
                ]
            )
        ),
        times=1,
    )
    moounit.expect_command(
        pb.MainCommand(
            batch_http_request=pb.BatchHttpRequest(
                requests=[
                    pb.HttpRequest(
                        url="https://a-v2.sndcdn.com/assets/app.js", method="GET"
                    )
                ]
            )
        ),
        pb.MainCommandResponse(
            batch_http_request=pb.BatchHttpResponse(
                responses=[
                    pb.HttpResult(
                        response=pb.HttpResponse(
                            status_code=200,
                            body=f'client_id:"{client_id}"'.encode("utf-8"),
                        )
                    )
                ]
            )
        ),
        times=1,
    )


def _mock_sc_get_json(moounit: Moounit, url: str, payload: dict) -> None:
    moounit.expect_command(
        pb.MainCommand(
            batch_http_request=pb.BatchHttpRequest(
                requests=[pb.HttpRequest(url=url, method="GET")]
            )
        ),
        pb.MainCommandResponse(
            batch_http_request=pb.BatchHttpResponse(
                responses=[
                    pb.HttpResult(
                        response=pb.HttpResponse(
                            status_code=200,
                            body=json.dumps(payload).encode("utf-8"),
                        )
                    )
                ]
            )
        ),
        times=1,
    )


def _sc_track_json(
    track_id: int,
    title: str,
    artist: str,
    policy: str = "ALLOW",
    snipped: bool = False,
) -> dict:
    return {
        "id": track_id,
        "title": title,
        "duration": 210000,
        "full_duration": 210000,
        "policy": policy,
        "permalink_url": f"https://soundcloud.com/test/{track_id}",
        "user": {"id": track_id + 100, "username": artist},
        "media": {
            "transcodings": [
                {
                    "url": f"https://api-v2.soundcloud.com/media/{track_id}/stream",
                    "preset": "mp3_1_0",
                    "quality": "sq",
                    "snipped": snipped,
                    "format": {
                        "protocol": "progressive",
                        "mime_type": "audio/mpeg",
                    },
                }
            ]
        },
    }


def test_recommendations_explore_filters_blocked_and_snipped_and_caches(entry: Moounit):
    client_id = "1234567890abcdef1234567890abcdef"
    entry.expect_command(
        pb.MainCommand(
            get_cache=pb.GetCacheRequest(key="recommendations:anon:explore")
        ),
        pb.MainCommandResponse(get_cache=pb.GetCacheResponse()),
        times=1,
    )
    entry.expect_command(
        pb.MainCommand(
            get_analytics=pb.GetAnalyticsRequest(
                options=AnalyticsQueryOptions(
                    limit=15,
                    sort_by=AnalyticsSortBy.AFFINITY,
                    extension="app.moosync.soundcloud",
                    exclude_skipped=True,
                    exclude_dismissed=True,
                )
            )
        ),
        pb.MainCommandResponse(get_analytics=pb.GetAnalyticsResponse(songs=[])),
        times=1,
    )
    entry.expect_command(
        pb.MainCommand(
            get_listening_history=pb.GetListeningHistoryRequest(
                options=AnalyticsQueryOptions(
                    limit=25,
                    exclude_skipped=True,
                    exclude_dismissed=True,
                )
            )
        ),
        pb.MainCommandResponse(
            get_listening_history=pb.GetListeningHistoryResponse(entries=[])
        ),
        times=1,
    )
    foreign_seed = Song(
        song=InnerSong(
            id="92712705",
            title="Wildfire",
            extension="app.moosync.tidal",
        ),
        artists=[Artist(artist_name="Fairlane")],
    )
    entry.expect_command(
        pb.MainCommand(
            get_analytics=pb.GetAnalyticsRequest(
                options=AnalyticsQueryOptions(
                    limit=15,
                    sort_by=AnalyticsSortBy.AFFINITY,
                    exclude_skipped=True,
                    exclude_dismissed=True,
                )
            )
        ),
        pb.MainCommandResponse(
            get_analytics=pb.GetAnalyticsResponse(
                songs=[
                    SongAnalytics(
                        song_id="92712705",
                        play_count=6,
                        skip_count=0,
                        song=foreign_seed,
                    )
                ]
            )
        ),
        times=1,
    )
    entry.expect_command(
        pb.MainCommand(
            get_top_artists=pb.GetTopArtistsRequest(
                options=AnalyticsQueryOptions(
                    limit=5,
                    sort_by=AnalyticsSortBy.AFFINITY,
                    exclude_skipped=True,
                    exclude_dismissed=True,
                )
            )
        ),
        pb.MainCommandResponse(get_top_artists=pb.GetTopArtistsResponse(artists=[])),
        times=1,
    )

    _mock_sc_client_id(entry, client_id)
    _mock_sc_get_json(
        entry,
        (
            "https://api-v2.soundcloud.com/search/tracks"
            f"?q=Wildfire+Fairlane&limit=5&offset=0&client_id={client_id}"
        ),
        {"collection": [_sc_track_json(5550002, "Wildfire", "Fairlane")]},
    )
    _mock_sc_get_json(
        entry,
        (
            "https://api-v2.soundcloud.com/tracks/5550002/related"
            f"?limit=15&client_id={client_id}"
        ),
        {
            "collection": [
                _sc_track_json(600001, "Blocked Track", "Artist X", policy="BLOCK"),
                _sc_track_json(600002, "Go Plus Preview", "Artist Y", policy="SNIP"),
                _sc_track_json(
                    600003,
                    "Snipped Transcoding",
                    "Artist Z",
                    policy="ALLOW",
                    snipped=True,
                ),
                _sc_track_json(600004, "Playable One", "Artist A"),
                _sc_track_json(600005, "Playable Two", "Artist B"),
                _sc_track_json(600006, "Playable Three", "Artist C"),
                _sc_track_json(600007, "Playable Four", "Artist D"),
                _sc_track_json(600008, "Playable Five", "Artist E"),
            ]
        },
    )
    entry.expect_command(
        pb.MainCommand(system_time=pb.SystemTimeRequest()),
        pb.MainCommandResponse(system_time=pb.SystemTimeResponse(timestamp=1700000000)),
        times=1,
    )
    entry.expect_command(
        pb.MainCommand(
            set_cache=pb.SetCacheRequest(
                key="recommendations:anon:explore",
                ttl_seconds=3600,
            )
        ),
        pb.MainCommandResponse(set_cache=pb.SetCacheResponse(success=True)),
        times=1,
    )

    ret = entry.send_command(
        pb.ExtensionCommand(
            requested_recommendations=pb.RequestedRecommendationsRequest(
                context=pb.RecommendationContext.RECOMMENDATION_CONTEXT_EXPLORE,
                limit=10,
            )
        )
    )
    titles = [s.song.title for s in ret.requested_recommendations.songs]
    assert titles == [
        "Playable One",
        "Playable Two",
        "Playable Three",
        "Playable Four",
        "Playable Five",
    ]

    cached_json = json.dumps(
        {
            "songs": [
                {
                    "song": {"id": "600004", "title": "Playable One", "type": 1},
                    "artists": [{"artist_name": "Artist A", "artist_song_count": 0.0}],
                    "genre": [],
                },
                {
                    "song": {"id": "600005", "title": "Playable Two", "type": 1},
                    "artists": [{"artist_name": "Artist B", "artist_song_count": 0.0}],
                    "genre": [],
                },
                {
                    "song": {"id": "600006", "title": "Playable Three", "type": 1},
                    "artists": [{"artist_name": "Artist C", "artist_song_count": 0.0}],
                    "genre": [],
                },
            ]
        }
    ).encode("utf-8")
    entry.expect_command(
        pb.MainCommand(
            get_cache=pb.GetCacheRequest(key="recommendations:anon:explore")
        ),
        pb.MainCommandResponse(get_cache=pb.GetCacheResponse(data=cached_json)),
        times=1,
    )
    filtered = entry.send_command(
        pb.ExtensionCommand(
            requested_recommendations=pb.RequestedRecommendationsRequest(
                context=pb.RecommendationContext.RECOMMENDATION_CONTEXT_EXPLORE,
                exclude_song_ids=["app.moosync.soundcloud:600004"],
                exclude_titles_artists=["playable   two|artist b"],
                limit=1,
            )
        )
    ).requested_recommendations
    assert [s.song.title for s in filtered.songs] == ["Playable Three"]


def test_recommendations_logged_in_autoplay_blends_likes(authed_entry: Moounit):
    client_id = "1234567890abcdef1234567890abcdef"
    _mock_sc_client_id(authed_entry, client_id)
    _mock_sc_get_json(
        authed_entry,
        (
            "https://api-v2.soundcloud.com/tracks/70001/related"
            f"?limit=15&client_id={client_id}"
        ),
        {
            "collection": [
                _sc_track_json(70002, "History Related 1", "Rel Artist 1"),
                _sc_track_json(70003, "History Related 2", "Rel Artist 2"),
                _sc_track_json(70004, "History Related 3", "Rel Artist 3"),
            ]
        },
    )
    _mock_sc_get_json(
        authed_entry,
        f"https://api-v2.soundcloud.com/me?client_id={client_id}",
        {"id": 42, "username": "sc_listener"},
    )
    _mock_sc_get_json(
        authed_entry,
        (
            "https://api-v2.soundcloud.com/users/42/track_likes"
            f"?limit=50&client_id={client_id}"
        ),
        {"collection": [{"track": _sc_track_json(80001, "Liked Seed", "Like Artist")}]},
    )
    _mock_sc_get_json(
        authed_entry,
        (
            "https://api-v2.soundcloud.com/tracks/80001/related"
            f"?limit=15&client_id={client_id}"
        ),
        {
            "collection": [
                _sc_track_json(80002, "Like Related 1", "Like Rel 1"),
                _sc_track_json(80003, "Like Related 2", "Like Rel 2"),
            ]
        },
    )
    authed_entry.expect_command(
        pb.MainCommand(system_time=pb.SystemTimeRequest()),
        pb.MainCommandResponse(system_time=pb.SystemTimeResponse(timestamp=1700000000)),
        times=1,
    )
    authed_entry.expect_command(
        pb.MainCommand(
            set_cache=pb.SetCacheRequest(
                key="recommendations:auth:history:app.moosync.soundcloud:70001",
                ttl_seconds=1800,
            )
        ),
        pb.MainCommandResponse(set_cache=pb.SetCacheResponse(success=True)),
        times=1,
    )

    ret = authed_entry.send_command(
        pb.ExtensionCommand(
            requested_recommendations=pb.RequestedRecommendationsRequest(
                context=pb.RecommendationContext.RECOMMENDATION_CONTEXT_AUTOPLAY,
                related_songs=[
                    Song(
                        song=InnerSong(
                            id="app.moosync.soundcloud:70001",
                            title="Native Seed",
                            extension="app.moosync.soundcloud",
                        ),
                        artists=[Artist(artist_name="Seed Artist")],
                    )
                ],
                refresh=True,
                limit=5,
            )
        )
    )
    assert [s.song.title for s in ret.requested_recommendations.songs] == [
        "History Related 1",
        "Like Related 1",
        "History Related 2",
        "Like Related 2",
        "History Related 3",
    ]


def test_recommendations_cold_start_charts_fallback(entry: Moounit):
    client_id = "1234567890abcdef1234567890abcdef"
    entry.expect_command(
        pb.MainCommand(
            get_cache=pb.GetCacheRequest(key="recommendations:anon:explore")
        ),
        pb.MainCommandResponse(get_cache=pb.GetCacheResponse()),
        times=1,
    )
    entry.expect_command(
        pb.MainCommand(
            get_analytics=pb.GetAnalyticsRequest(
                options=AnalyticsQueryOptions(
                    limit=15,
                    sort_by=AnalyticsSortBy.AFFINITY,
                    extension="app.moosync.soundcloud",
                    exclude_skipped=True,
                    exclude_dismissed=True,
                )
            )
        ),
        pb.MainCommandResponse(get_analytics=pb.GetAnalyticsResponse(songs=[])),
        times=1,
    )
    entry.expect_command(
        pb.MainCommand(
            get_listening_history=pb.GetListeningHistoryRequest(
                options=AnalyticsQueryOptions(
                    limit=25,
                    exclude_skipped=True,
                    exclude_dismissed=True,
                )
            )
        ),
        pb.MainCommandResponse(
            get_listening_history=pb.GetListeningHistoryResponse(entries=[])
        ),
        times=1,
    )
    entry.expect_command(
        pb.MainCommand(
            get_analytics=pb.GetAnalyticsRequest(
                options=AnalyticsQueryOptions(
                    limit=15,
                    sort_by=AnalyticsSortBy.AFFINITY,
                    exclude_skipped=True,
                    exclude_dismissed=True,
                )
            )
        ),
        pb.MainCommandResponse(get_analytics=pb.GetAnalyticsResponse(songs=[])),
        times=1,
    )
    entry.expect_command(
        pb.MainCommand(
            get_top_artists=pb.GetTopArtistsRequest(
                options=AnalyticsQueryOptions(
                    limit=5,
                    sort_by=AnalyticsSortBy.AFFINITY,
                    exclude_skipped=True,
                    exclude_dismissed=True,
                )
            )
        ),
        pb.MainCommandResponse(get_top_artists=pb.GetTopArtistsResponse(artists=[])),
        times=1,
    )
    entry.expect_command(
        pb.MainCommand(system_time=pb.SystemTimeRequest()),
        pb.MainCommandResponse(system_time=pb.SystemTimeResponse(timestamp=1700000000)),
        times=1,
    )
    _mock_sc_client_id(entry, client_id)
    _mock_sc_get_json(
        entry,
        (
            "https://api-v2.soundcloud.com/charts"
            "?kind=trending&genre=soundcloud%3Agenres%3Aall-music"
            f"&limit=10&client_id={client_id}"
        ),
        {
            "collection": [
                {"track": _sc_track_json(90001, "Snipped Chart", "Ch", policy="SNIP")},
                {"track": _sc_track_json(90002, "Trending Hit", "Chart Artist")},
            ]
        },
    )
    entry.expect_command(
        pb.MainCommand(
            set_cache=pb.SetCacheRequest(
                key="recommendations:anon:explore",
                ttl_seconds=3600,
            )
        ),
        pb.MainCommandResponse(set_cache=pb.SetCacheResponse(success=True)),
        times=1,
    )

    ret = entry.send_command(
        pb.ExtensionCommand(
            requested_recommendations=pb.RequestedRecommendationsRequest(
                context=pb.RecommendationContext.RECOMMENDATION_CONTEXT_EXPLORE,
                limit=10,
            )
        )
    )
    assert [s.song.title for s in ret.requested_recommendations.songs] == [
        "Trending Hit"
    ]
