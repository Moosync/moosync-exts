# pylint: disable=unused-import,too-many-lines
import base64
import json
import re
import shutil
import subprocess
from urllib.parse import parse_qs, urlparse

import pytest
from google.protobuf.duration_pb2 import Duration
from google.protobuf.json_format import ParseDict
from google.protobuf.struct_pb2 import Value
from core.types.protos.extensions_pb2 import (
    BatchHttpRequest,
    BatchHttpResponse,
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
    GetProviderScopesRequest,
    GetSecureRequest,
    GetSecureResponse,
    GetTopArtistsRequest,
    GetTopArtistsResponse,
    HttpResponse,
    HttpResult,
    MainCommand,
    MainCommandResponse,
    OauthCallbackRequest,
    PerformAccountLoginRequest,
    PlaybackDetailsRequestedRequest,
    PlaybackDetailsRequestedResponse,
    PreferenceData,
    RecommendationContext,
    RegisterOauthRequest,
    RegisterOauthResponse,
    RequestedAlbumSongsRequest,
    RequestedAlbumSongsResponse,
    RequestedArtistSongsRequest,
    RequestedArtistSongsResponse,
    RequestedPlaylistSongsRequest,
    RequestedPlaylistSongsResponse,
    RequestedPlaylistsRequest,
    RequestedPlaylistsResponse,
    RequestedRecommendationsRequest,
    RequestedRecommendationsResponse,
    RequestedSearchResultRequest,
    RequestedSearchResultResponse,
    SetAccountRequest,
    SetAccountResponse,
    SetCacheRequest,
    SetCacheResponse,
    SetSecureRequest,
    SetSecureResponse,
)
from core.types.protos.songs_pb2 import (
    Album,
    AnalyticsQueryOptions,
    AnalyticsSortBy,
    Artist,
    InnerSong,
    ListeningHistoryEntry,
    Playlist,
    Song,
    SongAnalytics,
)
from moounit import Moounit


@pytest.fixture
def entry(moounit: Moounit):
    print("calling entry")
    moounit.replay_ignore(
        request=BatchHttpRequest(),
        ignore_fields=[
            "headers.X-Goog-Visitor-Id",
            "headers.user-agent",
        ],
    )
    moounit.replay_ignore(
        request=BatchHttpRequest(),
        ignore_fields=["body"],
        regex=r'"(visitorData|userAgent)":\s*"[^"]*"',
    )
    moounit.expect_command(
        MainCommand(
            get_secure=GetSecureRequest(data=PreferenceData(key="youtube_oauth_tokens"))
        ),
        MainCommandResponse(
            get_secure=GetSecureResponse(
                data=PreferenceData(key="youtube_oauth_tokens")
            )
        ),
        times=-1,
    )
    moounit.expect_command(
        MainCommand(register_oauth=RegisterOauthRequest(url="app.moosync.youtube.js")),
        MainCommandResponse(register_oauth=RegisterOauthResponse(success=True)),
        times=-1,
    )
    moounit.call_entry()
    return moounit


def test_get_provider_scopes(entry: Moounit):
    scopes = sorted(s.scope for s in entry.manifest.scopes)

    assert len(scopes) == 9
    expected = sorted(
        [
            ExtensionProviderScope.ACCOUNTS,
            ExtensionProviderScope.ALBUM_SONGS,
            ExtensionProviderScope.ANALYTICS,
            ExtensionProviderScope.ARTIST_SONGS,
            ExtensionProviderScope.PLAYBACK_DETAILS,
            ExtensionProviderScope.PLAYLISTS,
            ExtensionProviderScope.PLAYLIST_SONGS,
            ExtensionProviderScope.RECOMMENDATIONS,
            ExtensionProviderScope.SEARCH,
        ]
    )
    assert scopes == expected


def test_search(entry: Moounit):
    entry.replay_ignore(
        request=BatchHttpRequest(),
        ignore_fields=[
            "headers.X-Goog-Visitor-Id",
            "body",
            "headers.user-agent",
        ],
    )
    entry.replay_ignore(
        request=SetCacheRequest(),
        ignore_fields=["data"],
    )
    ret = entry.send_command(
        ExtensionCommand(
            requested_search_result=RequestedSearchResultRequest(query="test")
        )
    )
    songs = ret.requested_search_result.songs
    assert len(songs) == 30

    by_id = {s.song.id: s for s in songs}
    assert "app.moosync.youtube.js:youtube:MqyPl1Kdw7k" in by_id
    second = by_id["app.moosync.youtube.js:youtube:MqyPl1Kdw7k"]
    assert second.song.title == "Ba Ra Ta Sound Test (feat. DJ FRANCIS ENERIDO)"
    assert second.song.duration.seconds == 181
    assert second.song.url == "https://www.youtube.com/watch?v=MqyPl1Kdw7k"
    assert second.song.song_cover_path_high.startswith("http")
    assert second.song.song_cover_path_low.startswith("http")
    assert (
        second.album.album_id
        == "app.moosync.youtube.js:youtube-album:MPREb_YsapymF5Ag4"
    )
    assert second.album.album_name == "Ba Ra Ta Sound Test"

    cached_search_resp = RequestedSearchResultResponse(
        songs=[
            Song(
                song=InnerSong(id="youtube:cached123", title="Cached Search Hit"),
            )
        ]
    )
    entry.expect_command(
        MainCommand(get_cache=GetCacheRequest(key="search:bass test")),
        MainCommandResponse(
            get_cache=GetCacheResponse(data=cached_search_resp.SerializeToString())
        ),
    )
    cached_ret = entry.send_command(
        ExtensionCommand(
            requested_search_result=RequestedSearchResultRequest(query="bass test")
        )
    )
    assert len(cached_ret.requested_search_result.songs) == 1
    assert cached_ret.requested_search_result.songs[0].song.title == "Cached Search Hit"


def test_playlist_songs(entry: Moounit):
    entry.replay_ignore(
        request=BatchHttpRequest(),
        ignore_fields=[
            "headers.X-Goog-Visitor-Id",
            "body",
            "headers.user-agent",
        ],
    )
    entry.replay_ignore(
        request=SetCacheRequest(),
        ignore_fields=["data"],
    )
    ret = entry.send_command(
        ExtensionCommand(
            requested_playlist_songs=RequestedPlaylistSongsRequest(
                id="youtube-playlist:PLDIoUOhQQPlU2DoseElwLlKXmV9YSEnKI"
            )
        )
    )
    songs = ret.requested_playlist_songs.songs
    assert len(songs) == 97

    first = songs[0]
    assert first.song.id == "app.moosync.youtube.js:youtube:EFqvVSqh6R8"
    assert first.song.title == "Next Summer (Official Video)"
    assert first.song.duration.seconds == 313
    assert first.song.url == "https://www.youtube.com/watch?v=EFqvVSqh6R8"
    assert first.song.song_cover_path_high.startswith("http")
    assert first.song.song_cover_path_low.startswith("http")

    second = songs[1]
    assert second.song.id == "app.moosync.youtube.js:youtube:ko70cExuzZM"
    assert second.song.title == "The Fate of Ophelia"
    assert second.song.duration.seconds == 239
    assert second.song.url == "https://www.youtube.com/watch?v=ko70cExuzZM"


def test_artist_songs(entry: Moounit):
    entry.replay_ignore(
        request=BatchHttpRequest(),
        ignore_fields=[
            "headers.X-Goog-Visitor-Id",
            "body",
            "headers.user-agent",
        ],
    )
    entry.replay_ignore(
        request=SetCacheRequest(),
        ignore_fields=["data"],
    )
    ret = entry.send_command(
        ExtensionCommand(
            requested_artist_songs=RequestedArtistSongsRequest(
                artist=Artist(artist_id="youtube-artist:UCedvOgsKFzcK3hA5taf3KoQ")
            )
        )
    )
    songs = ret.requested_artist_songs.songs
    assert len(songs) == 100

    first = songs[0]
    assert first.song.id == "app.moosync.youtube.js:youtube:9kznlAwE-8o"
    assert first.song.title == "Mockingbird"
    assert first.song.duration.seconds == 251
    assert first.song.url == "https://www.youtube.com/watch?v=9kznlAwE-8o"
    assert len(first.artists) == 1
    assert (
        first.artists[0].artist_id
        == "app.moosync.youtube.js:youtube-artist:UCedvOgsKFzcK3hA5taf3KoQ"
    )
    assert first.artists[0].artist_name == "Eminem"

    second = songs[1]
    assert second.song.id == "app.moosync.youtube.js:youtube:RnkShwdXfyc"
    assert second.song.title == "Love The Way You Lie (feat. Rihanna)"
    assert second.song.duration.seconds == 264
    assert second.song.url == "https://www.youtube.com/watch?v=RnkShwdXfyc"
    assert len(second.artists) == 1
    assert (
        second.artists[0].artist_id
        == "app.moosync.youtube.js:youtube-artist:UCedvOgsKFzcK3hA5taf3KoQ"
    )
    assert second.artists[0].artist_name == "Eminem"


def test_album_songs(entry: Moounit):
    entry.replay_ignore(
        request=BatchHttpRequest(),
        ignore_fields=[
            "headers.X-Goog-Visitor-Id",
            "body",
            "headers.user-agent",
        ],
    )
    entry.replay_ignore(
        request=SetCacheRequest(),
        ignore_fields=["data"],
    )
    ret = entry.send_command(
        ExtensionCommand(
            requested_album_songs=RequestedAlbumSongsRequest(
                album=Album(album_id="youtube-album:MPREb_GOUuLzrL1Wd")
            )
        )
    )
    songs = ret.requested_album_songs.songs
    assert len(songs) == 1

    first = songs[0]
    assert first.song.id == "app.moosync.youtube.js:youtube:e_CrkgWHEB0"
    assert first.song.title == "Nevermind, Not Nirvana"
    assert first.song.duration.seconds == 147
    assert first.song.url == "https://www.youtube.com/watch?v=e_CrkgWHEB0"


def test_recommendations(entry: Moounit):
    entry.replay_ignore(
        request=BatchHttpRequest(),
        ignore_fields=[
            "headers.X-Goog-Visitor-Id",
            "body",
            "headers.user-agent",
        ],
    )
    entry.replay_ignore(
        request=GetCacheRequest(),
        ignore_fields=["key"],
    )
    entry.replay_ignore(
        request=SetCacheRequest(),
        ignore_fields=["key", "data", "ttl_seconds"],
    )
    entry.expect_command(
        MainCommand(
            get_analytics=GetAnalyticsRequest(
                options=AnalyticsQueryOptions(
                    limit=8,
                    sort_by=AnalyticsSortBy.AFFINITY,
                    extension="app.moosync.youtube.js",
                    exclude_skipped=True,
                    exclude_dismissed=True,
                )
            )
        ),
        MainCommandResponse(get_analytics=GetAnalyticsResponse(songs=[])),
        times=1,
    )
    entry.expect_command(
        MainCommand(
            get_listening_history=GetListeningHistoryRequest(
                options=AnalyticsQueryOptions(
                    limit=15,
                    exclude_skipped=True,
                    exclude_dismissed=True,
                )
            )
        ),
        MainCommandResponse(
            get_listening_history=GetListeningHistoryResponse(entries=[])
        ),
        times=1,
    )
    entry.expect_command(
        MainCommand(
            get_analytics=GetAnalyticsRequest(
                options=AnalyticsQueryOptions(
                    limit=8,
                    sort_by=AnalyticsSortBy.AFFINITY,
                    exclude_skipped=True,
                    exclude_dismissed=True,
                )
            )
        ),
        MainCommandResponse(get_analytics=GetAnalyticsResponse(songs=[])),
        times=1,
    )
    entry.expect_command(
        MainCommand(
            get_top_artists=GetTopArtistsRequest(
                options=AnalyticsQueryOptions(
                    limit=4,
                    sort_by=AnalyticsSortBy.AFFINITY,
                    exclude_skipped=True,
                    exclude_dismissed=True,
                )
            )
        ),
        MainCommandResponse(get_top_artists=GetTopArtistsResponse(artists=[])),
        times=1,
    )
    ret = entry.send_command(
        ExtensionCommand(requested_recommendations=RequestedRecommendationsRequest())
    )
    songs = ret.requested_recommendations.songs
    assert len(songs) > 0

    first = songs[0]
    assert first.song.id.startswith("app.moosync.youtube.js:youtube:")
    assert first.song.title
    assert first.song.url.startswith("https://www.youtube.com/watch?v=")
    assert len(first.artists) >= 1
    assert first.artists[0].artist_name


def test_oauth_flow(entry: Moounit):
    entry.replay_ignore(
        request=BatchHttpRequest(),
        ignore_fields=[
            "headers.X-Goog-Visitor-Id",
            "body",
            "headers.user-agent",
        ],
    )
    entry.replay_ignore(
        request=SetCacheRequest(),
        ignore_fields=["data"],
    )
    entry.replay_ignore(
        request=MainCommand(),
        ignore_fields=["set_secure.data.value"],
    )

    pre_login_account = entry.accounts.get("youtube")
    assert pre_login_account is not None
    assert pre_login_account.id == "youtube"
    assert pre_login_account.name == "YouTube"
    assert pre_login_account.package_name == "app.moosync.youtube.js"
    assert pre_login_account.bg_color == "#FF0000"
    assert pre_login_account.logged_in is False

    ret = entry.send_command(
        ExtensionCommand(
            perform_account_login=PerformAccountLoginRequest(login_status=True)
        )
    )
    assert ret.perform_account_login.url == "https://www.google.com/device"
    assert ret.perform_account_login.device_code == "XSS-TFX-TJWT"

    cb_ret = entry.send_command(
        ExtensionCommand(oauth_callback=OauthCallbackRequest(callback_uri="done"))
    )
    assert cb_ret.oauth_callback is not None

    account = entry.accounts.get("youtube")
    assert account is not None
    assert account.id == "youtube"
    assert account.name == "YouTube"
    assert account.package_name == "app.moosync.youtube.js"
    assert account.bg_color == "#FF0000"
    assert account.logged_in is True
    assert account.username == "Sahil Gupte"


def test_requested_playlists(entry: Moounit):
    entry.replay_ignore(
        request=BatchHttpRequest(),
        ignore_fields=[
            "headers.X-Goog-Visitor-Id",
            "body",
            "headers.user-agent",
        ],
    )
    entry.replay_ignore(
        request=SetCacheRequest(),
        ignore_fields=["data"],
    )
    entry.replay_ignore(
        request=MainCommand(),
        ignore_fields=["set_secure.data.value"],
    )
    entry.expect_command(
        MainCommand(get_cache=GetCacheRequest(key="user_playlists")),
        MainCommandResponse(get_cache=GetCacheResponse()),
    )
    entry.expect_command(
        MainCommand(set_cache=SetCacheRequest(key="user_playlists")),
        MainCommandResponse(set_cache=SetCacheResponse(success=True)),
    )

    pre_login_account = entry.accounts.get("youtube")
    assert pre_login_account is not None
    assert pre_login_account.logged_in is False

    ret = entry.send_command(
        ExtensionCommand(
            perform_account_login=PerformAccountLoginRequest(login_status=True)
        )
    )
    assert ret.perform_account_login.url == "https://www.google.com/device"
    assert ret.perform_account_login.device_code == "NNF-RVD-PNHL"

    cb_ret = entry.send_command(
        ExtensionCommand(oauth_callback=OauthCallbackRequest(callback_uri="done"))
    )
    assert cb_ret.oauth_callback is not None

    account = entry.accounts.get("youtube")
    assert account is not None
    assert account.logged_in is True

    pl_ret = entry.send_command(
        ExtensionCommand(requested_playlists=RequestedPlaylistsRequest())
    )
    playlists = pl_ret.requested_playlists.playlists
    assert len(playlists) == 13

    first = playlists[0]
    assert first.playlist_id == "app.moosync.youtube.js:youtube-playlist:LM"
    assert first.playlist_name == "Liked Music"
    assert (
        first.playlist_coverpath
        == "https://www.gstatic.com/youtube/media/ytm/images/pbg/liked-songs-delhi-576.png"
    )

    second = playlists[1]
    assert (
        second.playlist_id
        == "app.moosync.youtube.js:youtube-playlist:PLO0BbVUKhzndecKXOAEm3I76w46RNLkgK"
    )
    assert second.playlist_name == "kek"
    assert second.playlist_coverpath == (
        "https://i.ytimg.com/vi/R_7eZYhkcOg/hq720.jpg"
        "?sqp=-oaymwEKCKAGEMIDIABIWg&rs=AMzJL3mSUd-viaGWTehR491ckWmWNYsOFg"
    )


def test_playback_details(entry: Moounit):
    entry.replay_ignore(
        request=BatchHttpRequest(),
        ignore_fields=[
            "headers.X-Goog-Visitor-Id",
            "body",
            "headers.user-agent",
        ],
    )
    entry.replay_ignore(
        request=SetCacheRequest(),
        ignore_fields=["data"],
    )
    entry.expect_command(
        MainCommand(set_cache=SetCacheRequest(key="playback_offline:dQw4w9WgXcQ")),
        MainCommandResponse(set_cache=SetCacheResponse(success=True)),
        times=1,
    )
    ret = entry.send_command(
        ExtensionCommand(
            playback_details_requested=PlaybackDetailsRequestedRequest(
                song=Song(song=InnerSong(id="app.moosync.youtube_js:dQw4w9WgXcQ"))
            )
        )
    )
    playback = ret.playback_details_requested
    assert playback.url.startswith("https://")
    assert "googlevideo.com" in playback.url
    assert playback.url.endswith(".m3u8")
    assert playback.duration.seconds == 213
    assert playback.HasField("expires_at")
    assert playback.expires_at.seconds > 0

    if entry.recorder.record_mode:
        _assert_live_stream_playable_and_seekable(
            playback.url, playback.duration.seconds
        )


def _decode_ffmpeg_duration(url: str, seek_seconds: int | None = None) -> float:
    ffmpeg_bin = shutil.which("ffmpeg")
    assert ffmpeg_bin is not None, "ffmpeg is required to verify live stream playback"
    cmd = [ffmpeg_bin, "-v", "info"]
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
    url: str, expected_duration_secs: int
) -> None:
    full_secs = _decode_ffmpeg_duration(url)
    assert (
        abs(full_secs - expected_duration_secs) <= 2.0
    ), f"full decoded duration {full_secs:.2f}s != reported {expected_duration_secs}s"

    half_seek = expected_duration_secs // 2
    half_tail_secs = _decode_ffmpeg_duration(url, seek_seconds=half_seek)
    assert (
        abs((half_seek + half_tail_secs) - expected_duration_secs) <= 2.0
    ), f"seek {half_seek}s + tail {half_tail_secs:.2f}s != reported {expected_duration_secs}s"

    late_seek = int(expected_duration_secs * 0.85)
    late_tail_secs = _decode_ffmpeg_duration(url, seek_seconds=late_seek)
    assert (
        abs((late_seek + late_tail_secs) - expected_duration_secs) <= 2.0
    ), f"seek {late_seek}s + tail {late_tail_secs:.2f}s != reported {expected_duration_secs}s"


def test_playback_details_cache_hit(entry: Moounit):
    cached_playback = PlaybackDetailsRequestedResponse(
        url="https://cached.googlevideo.com/videoplayback/test.m3u8",
        duration=Duration(seconds=213),
    )
    entry.expect_command(
        command=MainCommand(get_cache=GetCacheRequest(key="playback:cached_vid1")),
        response=MainCommandResponse(
            get_cache=GetCacheResponse(data=cached_playback.SerializeToString())
        ),
    )

    ret = entry.send_command(
        ExtensionCommand(
            playback_details_requested=PlaybackDetailsRequestedRequest(
                song=Song(song=InnerSong(id="app.moosync.youtube_js:cached_vid1"))
            )
        )
    )
    playback = ret.playback_details_requested
    assert playback.url == "https://cached.googlevideo.com/videoplayback/test.m3u8"
    assert playback.duration.seconds == 213


def test_fast_saved_credentials_startup(moounit: Moounit):
    tokens_json = json.dumps(
        {
            "access_token": "ya29.dummy_access_token",
            "refresh_token": "1//dummy_refresh_token",
            "expiry_date": "2099-01-01T00:00:00.000Z",
            "token_type": "Bearer",
            "scope": "https://www.googleapis.com/auth/youtube",
            "client": {
                "client_id": "dummy_client_id",
                "client_secret": "dummy_client_secret",
            },
        }
    )
    moounit.expect_command(
        MainCommand(register_oauth=RegisterOauthRequest(url="app.moosync.youtube.js")),
        MainCommandResponse(register_oauth=RegisterOauthResponse(success=True)),
        times=1,
    )
    moounit.expect_command(
        MainCommand(
            get_secure=GetSecureRequest(data=PreferenceData(key="youtube_oauth_tokens"))
        ),
        MainCommandResponse(
            get_secure=GetSecureResponse(
                data=PreferenceData(
                    key="youtube_oauth_tokens",
                    value=Value(string_value=tokens_json),
                )
            )
        ),
        times=1,
    )
    moounit.expect_command(
        MainCommand(
            get_secure=GetSecureRequest(
                data=PreferenceData(key="youtube_account_username")
            )
        ),
        MainCommandResponse(
            get_secure=GetSecureResponse(
                data=PreferenceData(
                    key="youtube_account_username",
                    value=Value(string_value="Cached YT User"),
                )
            )
        ),
        times=1,
    )
    moounit.expect_command(
        MainCommand(
            set_account=SetAccountRequest(
                account=ExtensionAccountDetail(
                    id="youtube",
                    name="YouTube",
                    package_name="app.moosync.youtube_js",
                    bg_color="#FF0000",
                    logged_in=True,
                    username="Cached YT User",
                )
            )
        ),
        MainCommandResponse(set_account=SetAccountResponse(success=True)),
        times=1,
    )

    moounit.call_entry()
    account = moounit.accounts.get("youtube")
    assert account is not None
    assert account.logged_in is True
    assert account.username == "Cached YT User"


def test_recommendations_from_history(entry: Moounit):
    entry.replay_ignore(
        request=BatchHttpRequest(),
        ignore_fields=[
            "headers.X-Goog-Visitor-Id",
            "body",
            "headers.user-agent",
        ],
    )
    entry.replay_ignore(
        request=GetCacheRequest(),
        ignore_fields=["key"],
    )
    entry.replay_ignore(
        request=SetCacheRequest(),
        ignore_fields=["key", "data", "ttl_seconds"],
    )
    history = [
        Song(
            song=InnerSong(
                id="app.moosync.youtube.js:youtube:dQw4w9WgXcQ",
                title="Never Gonna Give You Up",
            ),
            artists=[Artist(artist_name="Rick Astley")],
        ),
        Song(
            song=InnerSong(
                id="app.moosync.youtube.js:youtube:9kznlAwE-8o", title="Mockingbird"
            ),
            artists=[Artist(artist_name="Eminem")],
        ),
        Song(
            song=InnerSong(
                id="app.moosync.youtube.js:youtube:fJ9rUzIMcZQ",
                title="Bohemian Rhapsody",
            ),
            artists=[Artist(artist_name="Queen")],
        ),
        Song(
            song=InnerSong(id="local:track1", title="Blinding Lights"),
            artists=[Artist(artist_name="The Weeknd")],
        ),
        Song(
            song=InnerSong(
                id="app.moosync.youtube.js:youtube:kJQP7kiw5Fk", title="Despacito"
            ),
            artists=[Artist(artist_name="Luis Fonsi")],
        ),
        Song(
            song=InnerSong(
                id="app.moosync.youtube.js:youtube:JGwWNGJdvx8", title="Shape of You"
            ),
            artists=[Artist(artist_name="Ed Sheeran")],
        ),
        Song(
            song=InnerSong(
                id="app.moosync.youtube.js:youtube:hT_nvWreIhg", title="Counting Stars"
            ),
            artists=[Artist(artist_name="OneRepublic")],
        ),
        Song(
            song=InnerSong(
                id="app.moosync.youtube.js:youtube:YQHsXMglC9A", title="Hello"
            ),
            artists=[Artist(artist_name="Adele")],
        ),
        Song(
            song=InnerSong(
                id="app.moosync.youtube.js:youtube:09R8_2nJtjg", title="Sugar"
            ),
            artists=[Artist(artist_name="Maroon 5")],
        ),
        Song(
            song=InnerSong(
                id="app.moosync.youtube.js:youtube:CevxZvSJLk8", title="Roar"
            ),
            artists=[Artist(artist_name="Katy Perry")],
        ),
    ]
    ret = entry.send_command(
        ExtensionCommand(
            requested_recommendations=RequestedRecommendationsRequest(
                related_songs=history
            )
        )
    )
    songs = ret.requested_recommendations.songs
    assert len(songs) > 0
    history_ids = {
        "dQw4w9WgXcQ",
        "9kznlAwE-8o",
        "fJ9rUzIMcZQ",
        "kJQP7kiw5Fk",
        "JGwWNGJdvx8",
        "hT_nvWreIhg",
        "YQHsXMglC9A",
        "09R8_2nJtjg",
        "CevxZvSJLk8",
    }
    for s in songs:
        assert s.song.title
        assert not any(hid in s.song.id for hid in history_ids)


def test_saved_credentials_corrupted_json_fallback(moounit: Moounit):
    moounit.expect_command(
        MainCommand(register_oauth=RegisterOauthRequest(url="app.moosync.youtube.js")),
        MainCommandResponse(register_oauth=RegisterOauthResponse(success=True)),
        times=1,
    )
    moounit.expect_command(
        MainCommand(
            get_secure=GetSecureRequest(data=PreferenceData(key="youtube_oauth_tokens"))
        ),
        MainCommandResponse(
            get_secure=GetSecureResponse(
                data=PreferenceData(
                    key="youtube_oauth_tokens",
                    value=Value(string_value="{corrupted_json"),
                )
            )
        ),
        times=1,
    )
    moounit.expect_command(
        MainCommand(
            set_account=SetAccountRequest(
                account=ExtensionAccountDetail(
                    id="youtube",
                    name="YouTube",
                    package_name="app.moosync.youtube_js",
                    bg_color="#FF0000",
                    logged_in=False,
                )
            )
        ),
        MainCommandResponse(set_account=SetAccountResponse(success=True)),
        times=1,
    )

    moounit.call_entry()
    account = moounit.accounts.get("youtube")
    assert account is not None
    assert account.logged_in is False


def test_requested_playlists_unauthenticated(entry: Moounit):
    ret = entry.send_command(
        ExtensionCommand(requested_playlists=RequestedPlaylistsRequest())
    )
    assert len(ret.requested_playlists.playlists) == 0


def test_playback_details_broken_network(entry: Moounit):
    entry.replay_ignore(request=BatchHttpRequest(), ignore_fields=["requests"])
    entry.expect_command(
        MainCommand(get_cache=GetCacheRequest(key="playback_offline:brokenVid01")),
        MainCommandResponse(get_cache=GetCacheResponse()),
        times=1,
    )
    entry.expect_command(
        MainCommand(batch_http_request=BatchHttpRequest()),
        MainCommandResponse(
            batch_http_request=BatchHttpResponse(
                responses=[HttpResult(error="network timeout")]
            )
        ),
        times=-1,
    )
    ret = entry.send_command(
        ExtensionCommand(
            playback_details_requested=PlaybackDetailsRequestedRequest(
                song=Song(song=InnerSong(id="app.moosync.youtube_js:brokenVid01"))
            )
        )
    )
    assert ret.playback_details_requested.url == ""


def test_playback_details_client_fallback_on_failure(entry: Moounit):
    entry.replay_ignore(request=BatchHttpRequest(), ignore_fields=["requests"])
    # First client (IOS) returns playability ERROR; second client (ANDROID) succeeds
    entry.expect_command(
        MainCommand(batch_http_request=BatchHttpRequest()),
        MainCommandResponse(
            batch_http_request=BatchHttpResponse(
                responses=[
                    HttpResult(
                        response=HttpResponse(
                            status_code=200,
                            body=json.dumps(
                                {"playabilityStatus": {"status": "ERROR"}}
                            ).encode("utf-8"),
                        )
                    )
                ]
            )
        ),
        times=1,
    )
    entry.expect_command(
        MainCommand(batch_http_request=BatchHttpRequest()),
        MainCommandResponse(
            batch_http_request=BatchHttpResponse(
                responses=[
                    HttpResult(
                        response=HttpResponse(
                            status_code=200,
                            body=json.dumps(
                                {"responseContext": {"visitorData": "fresh-visitor"}}
                            ).encode("utf-8"),
                        )
                    )
                ]
            )
        ),
        times=1,
    )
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
                                    "playabilityStatus": {"status": "OK"},
                                    "videoDetails": {"lengthSeconds": "195"},
                                    "streamingData": {
                                        "expiresInSeconds": "3600",
                                        "formats": [
                                            {
                                                "mimeType": 'audio/mp4; codecs="mp4a.40.2"',
                                                "url": "https://fallback.googlevideo.com/audio.m4a",
                                            }
                                        ],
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
    entry.replay_ignore(request=SetCacheRequest(), ignore_fields=["data"])
    entry.expect_command(
        MainCommand(set_cache=SetCacheRequest(key="playback:fallbackV01")),
        MainCommandResponse(set_cache=SetCacheResponse(success=True)),
        times=1,
    )
    entry.expect_command(
        MainCommand(set_cache=SetCacheRequest(key="playback_offline:fallbackV01")),
        MainCommandResponse(set_cache=SetCacheResponse(success=True)),
        times=1,
    )

    ret = entry.send_command(
        ExtensionCommand(
            playback_details_requested=PlaybackDetailsRequestedRequest(
                song=Song(song=InnerSong(id="app.moosync.youtube_js:fallbackV01"))
            )
        )
    )
    assert (
        ret.playback_details_requested.url
        == "https://fallback.googlevideo.com/audio.m4a"
    )
    assert ret.playback_details_requested.duration.seconds == 195


def test_recommendations_broken_network(entry: Moounit):
    entry.replay_ignore(request=BatchHttpRequest(), ignore_fields=["requests"])
    entry.expect_command(
        MainCommand(batch_http_request=BatchHttpRequest()),
        MainCommandResponse(
            batch_http_request=BatchHttpResponse(
                responses=[HttpResult(error="connection reset")]
            )
        ),
        times=-1,
    )
    history = [
        Song(
            song=InnerSong(
                id="app.moosync.youtube.js:youtube:dQw4w9WgXcQ",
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
    assert len(ret.requested_recommendations.songs) == 0


def test_search_broken_network(entry: Moounit):
    entry.replay_ignore(request=BatchHttpRequest(), ignore_fields=["requests"])
    entry.expect_command(
        MainCommand(batch_http_request=BatchHttpRequest()),
        MainCommandResponse(
            batch_http_request=BatchHttpResponse(
                responses=[HttpResult(error="connection refused")]
            )
        ),
        times=-1,
    )
    ret = entry.send_command(
        ExtensionCommand(
            requested_search_result=RequestedSearchResultRequest(
                query="Never Gonna Give You Up"
            )
        )
    )
    assert len(ret.requested_search_result.songs) == 0
    assert len(ret.requested_search_result.playlists) == 0


def test_playlist_songs_broken_network(entry: Moounit):
    entry.replay_ignore(request=BatchHttpRequest(), ignore_fields=["requests"])
    entry.expect_command(
        MainCommand(batch_http_request=BatchHttpRequest()),
        MainCommandResponse(
            batch_http_request=BatchHttpResponse(
                responses=[HttpResult(error="network unreachable")]
            )
        ),
        times=-1,
    )
    ret = entry.send_command(
        ExtensionCommand(
            requested_playlist_songs=RequestedPlaylistSongsRequest(
                id="app.moosync.youtube.js:youtube-playlist:PL4fGSI1pDJn6puJdseH2Rt9sMvt9E2M4i",
                refresh=True,
            )
        )
    )
    assert len(ret.requested_playlist_songs.songs) == 0


def _setup_saved_credentials(moounit: Moounit):
    tokens_json = json.dumps(
        {
            "access_token": "ya29.dummy_access_token",
            "refresh_token": "1//dummy_refresh_token",
            "expiry_date": "2099-01-01T00:00:00.000Z",
            "token_type": "Bearer",
            "scope": "https://www.googleapis.com/auth/youtube",
            "client": {
                "client_id": "dummy_client_id",
                "client_secret": "dummy_client_secret",
            },
        }
    )
    moounit.expect_command(
        MainCommand(register_oauth=RegisterOauthRequest(url="app.moosync.youtube.js")),
        MainCommandResponse(register_oauth=RegisterOauthResponse(success=True)),
        times=1,
    )
    moounit.expect_command(
        MainCommand(
            get_secure=GetSecureRequest(data=PreferenceData(key="youtube_oauth_tokens"))
        ),
        MainCommandResponse(
            get_secure=GetSecureResponse(
                data=PreferenceData(
                    key="youtube_oauth_tokens",
                    value=Value(string_value=tokens_json),
                )
            )
        ),
        times=1,
    )
    moounit.expect_command(
        MainCommand(
            get_secure=GetSecureRequest(
                data=PreferenceData(key="youtube_account_username")
            )
        ),
        MainCommandResponse(
            get_secure=GetSecureResponse(
                data=PreferenceData(
                    key="youtube_account_username",
                    value=Value(string_value="Cached YT User"),
                )
            )
        ),
        times=1,
    )
    moounit.expect_command(
        MainCommand(
            set_account=SetAccountRequest(
                account=ExtensionAccountDetail(
                    id="youtube",
                    name="YouTube",
                    package_name="app.moosync.youtube.js",
                    bg_color="#FF0000",
                    logged_in=True,
                    username="Cached YT User",
                )
            )
        ),
        MainCommandResponse(set_account=SetAccountResponse(success=True)),
        times=1,
    )


def test_sign_out(moounit: Moounit):
    _setup_saved_credentials(moounit)
    moounit.replay_ignore(request=BatchHttpRequest(), ignore_fields=["requests"])
    moounit.expect_command(
        MainCommand(batch_http_request=BatchHttpRequest()),
        MainCommandResponse(
            batch_http_request=BatchHttpResponse(
                responses=[HttpResult(response=HttpResponse(status_code=200))]
            )
        ),
        times=-1,
    )
    moounit.expect_command(
        MainCommand(
            set_secure=SetSecureRequest(data=PreferenceData(key="youtube_oauth_tokens"))
        ),
        MainCommandResponse(set_secure=SetSecureResponse(success=True)),
    )
    moounit.expect_command(
        MainCommand(
            set_secure=SetSecureRequest(
                data=PreferenceData(key="youtube_account_username")
            )
        ),
        MainCommandResponse(set_secure=SetSecureResponse(success=True)),
    )
    moounit.expect_command(
        MainCommand(
            set_account=SetAccountRequest(
                account=ExtensionAccountDetail(
                    id="youtube",
                    name="YouTube",
                    package_name="app.moosync.youtube.js",
                    bg_color="#FF0000",
                    logged_in=False,
                )
            )
        ),
        MainCommandResponse(set_account=SetAccountResponse(success=True)),
    )

    moounit.call_entry()
    account = moounit.accounts.get("youtube")
    assert account is not None
    assert account.logged_in is True

    moounit.send_command(
        ExtensionCommand(
            perform_account_login=PerformAccountLoginRequest(login_status=False)
        )
    )
    signed_out = moounit.accounts.get("youtube")
    assert signed_out is not None
    assert signed_out.logged_in is False


def test_requested_playlists_cache_hit(moounit: Moounit):
    _setup_saved_credentials(moounit)
    cached = RequestedPlaylistsResponse(
        playlists=[
            Playlist(
                playlist_id="app.moosync.youtube.js:youtube-playlist:LM",
                playlist_name="Liked Music",
                playlist_song_count=42,
            )
        ]
    )
    moounit.expect_command(
        MainCommand(get_cache=GetCacheRequest(key="user_playlists")),
        MainCommandResponse(
            get_cache=GetCacheResponse(data=cached.SerializeToString())
        ),
    )

    moounit.call_entry()
    ret = moounit.send_command(
        ExtensionCommand(requested_playlists=RequestedPlaylistsRequest())
    )
    assert len(ret.requested_playlists.playlists) == 1
    pl = ret.requested_playlists.playlists[0]
    assert pl.playlist_id == "app.moosync.youtube.js:youtube-playlist:LM"
    assert pl.playlist_name == "Liked Music"
    assert pl.playlist_song_count == 42


def _setup_unauthenticated(moounit: Moounit):
    moounit.expect_command(
        MainCommand(register_oauth=RegisterOauthRequest(url="app.moosync.youtube.js")),
        MainCommandResponse(register_oauth=RegisterOauthResponse(success=True)),
        times=1,
    )
    moounit.expect_command(
        MainCommand(
            get_secure=GetSecureRequest(data=PreferenceData(key="youtube_oauth_tokens"))
        ),
        MainCommandResponse(
            get_secure=GetSecureResponse(
                data=PreferenceData(key="youtube_oauth_tokens")
            )
        ),
        times=1,
    )
    moounit.expect_command(
        MainCommand(
            set_account=SetAccountRequest(
                account=ExtensionAccountDetail(
                    id="youtube",
                    name="YouTube",
                    package_name="app.moosync.youtube.js",
                    bg_color="#FF0000",
                    logged_in=False,
                )
            )
        ),
        MainCommandResponse(set_account=SetAccountResponse(success=True)),
        times=1,
    )


def test_playlist_songs_cache_hit(moounit: Moounit):
    _setup_unauthenticated(moounit)
    cached = RequestedPlaylistSongsResponse(
        songs=[
            Song(
                song=InnerSong(
                    id="app.moosync.youtube.js:youtube:dQw4w9WgXcQ",
                    title="Cached Playlist Song",
                )
            )
        ]
    )
    moounit.expect_command(
        MainCommand(get_cache=GetCacheRequest(key="playlist_songs:PL_CACHED")),
        MainCommandResponse(
            get_cache=GetCacheResponse(data=cached.SerializeToString())
        ),
    )

    moounit.call_entry()
    ret = moounit.send_command(
        ExtensionCommand(
            requested_playlist_songs=RequestedPlaylistSongsRequest(
                id="app.moosync.youtube.js:youtube-playlist:PL_CACHED"
            )
        )
    )
    assert len(ret.requested_playlist_songs.songs) == 1
    assert ret.requested_playlist_songs.songs[0].song.title == "Cached Playlist Song"


def test_recommendations_cache_hit(moounit: Moounit):
    _setup_unauthenticated(moounit)
    cached = RequestedRecommendationsResponse(
        songs=[
            Song(
                song=InnerSong(
                    id="app.moosync.youtube.js:youtube:dQw4w9WgXcQ",
                    title="Cached Rec Song",
                )
            )
        ]
    )
    moounit.expect_command(
        MainCommand(get_cache=GetCacheRequest(key="recommendations:anon:explore")),
        MainCommandResponse(
            get_cache=GetCacheResponse(data=cached.SerializeToString())
        ),
    )

    moounit.call_entry()
    ret = moounit.send_command(
        ExtensionCommand(requested_recommendations=RequestedRecommendationsRequest())
    )
    assert len(ret.requested_recommendations.songs) == 1
    assert ret.requested_recommendations.songs[0].song.title == "Cached Rec Song"


def test_recommendations_cache_hit_filters_foreign_ids_and_whitespace_keys(
    moounit: Moounit,
):
    _setup_unauthenticated(moounit)
    cached = RequestedRecommendationsResponse(
        songs=[
            Song(
                song=InnerSong(
                    id="app.moosync.youtube.js:youtube:yPYZpwSpKmA",
                    title="Excluded By Id",
                ),
                artists=[Artist(artist_name="Rick Astley")],
            ),
            Song(
                song=InnerSong(
                    id="app.moosync.youtube.js:youtube:dQw4w9WgXcQ",
                    title="Extra   Spaces   Track",
                ),
                artists=[Artist(artist_name="Rick   Astley")],
            ),
            Song(
                song=InnerSong(
                    id="app.moosync.youtube.js:youtube:apple_music",
                    title="Not Blocked By Foreign Id",
                ),
                artists=[Artist(artist_name="Real Artist")],
            ),
            Song(
                song=InnerSong(
                    id="app.moosync.youtube.js:youtube:9bZkp7q19f0",
                    title="Over Limit Song",
                ),
                artists=[Artist(artist_name="Another Artist")],
            ),
        ]
    )
    moounit.expect_command(
        MainCommand(get_cache=GetCacheRequest(key="recommendations:anon:explore")),
        MainCommandResponse(
            get_cache=GetCacheResponse(data=cached.SerializeToString())
        ),
    )

    moounit.call_entry()
    ret = moounit.send_command(
        ExtensionCommand(
            requested_recommendations=RequestedRecommendationsRequest(
                context=RecommendationContext.RECOMMENDATION_CONTEXT_EXPLORE,
                exclude_song_ids=[
                    "app.moosync.youtube.js:youtube:yPYZpwSpKmA",
                    "app.moosync.apple_music:1440857781",
                    "app.moosync.spotify:4cOdK2wGLETKBW3PvgPWqT",
                ],
                exclude_titles_artists=["extra spaces track|rick astley"],
                limit=1,
            )
        )
    )
    songs = ret.requested_recommendations.songs
    assert [s.song.title for s in songs] == ["Not Blocked By Foreign Id"]
    assert songs[0].song.id == "app.moosync.youtube.js:youtube:apple_music"


def test_search_cache_hit(moounit: Moounit):
    _setup_unauthenticated(moounit)
    cached = RequestedSearchResultResponse(
        songs=[
            Song(
                song=InnerSong(
                    id="app.moosync.youtube.js:youtube:dQw4w9WgXcQ",
                    title="Cached Search Song",
                )
            )
        ]
    )
    moounit.expect_command(
        MainCommand(get_cache=GetCacheRequest(key="search:cached query")),
        MainCommandResponse(
            get_cache=GetCacheResponse(data=cached.SerializeToString())
        ),
    )

    moounit.call_entry()
    ret = moounit.send_command(
        ExtensionCommand(
            requested_search_result=RequestedSearchResultRequest(query="Cached Query")
        )
    )
    assert len(ret.requested_search_result.songs) == 1
    assert ret.requested_search_result.songs[0].song.title == "Cached Search Song"


def test_artist_songs_cache_hit(moounit: Moounit):
    _setup_unauthenticated(moounit)
    cached = RequestedArtistSongsResponse(
        songs=[
            Song(
                song=InnerSong(
                    id="app.moosync.youtube.js:youtube:dQw4w9WgXcQ",
                    title="Cached Artist Song",
                )
            )
        ]
    )
    moounit.expect_command(
        MainCommand(get_cache=GetCacheRequest(key="artist_songs:UC_CACHED")),
        MainCommandResponse(
            get_cache=GetCacheResponse(data=cached.SerializeToString())
        ),
    )

    moounit.call_entry()
    ret = moounit.send_command(
        ExtensionCommand(
            requested_artist_songs=RequestedArtistSongsRequest(
                artist=Artist(
                    artist_id="app.moosync.youtube.js:youtube-artist:UC_CACHED"
                )
            )
        )
    )
    assert len(ret.requested_artist_songs.songs) == 1
    assert ret.requested_artist_songs.songs[0].song.title == "Cached Artist Song"


def test_album_songs_cache_hit(moounit: Moounit):
    _setup_unauthenticated(moounit)
    cached = RequestedAlbumSongsResponse(
        songs=[
            Song(
                song=InnerSong(
                    id="app.moosync.youtube.js:youtube:dQw4w9WgXcQ",
                    title="Cached Album Song",
                )
            )
        ]
    )
    moounit.expect_command(
        MainCommand(get_cache=GetCacheRequest(key="album_songs:MPREb_CACHED")),
        MainCommandResponse(
            get_cache=GetCacheResponse(data=cached.SerializeToString())
        ),
    )

    moounit.call_entry()
    ret = moounit.send_command(
        ExtensionCommand(
            requested_album_songs=RequestedAlbumSongsRequest(
                album=Album(
                    album_id="app.moosync.youtube.js:youtube-album:MPREb_CACHED"
                )
            )
        )
    )
    assert len(ret.requested_album_songs.songs) == 1
    assert ret.requested_album_songs.songs[0].song.title == "Cached Album Song"


def test_artist_songs_broken_network(moounit: Moounit):
    _setup_unauthenticated(moounit)
    moounit.replay_ignore(request=BatchHttpRequest(), ignore_fields=["requests"])
    moounit.expect_command(
        MainCommand(
            get_cache=GetCacheRequest(key="artist_songs:UC38IQsAvIsxxjztdMZQtwHA")
        ),
        MainCommandResponse(get_cache=GetCacheResponse()),
        times=1,
    )
    moounit.expect_command(
        MainCommand(batch_http_request=BatchHttpRequest()),
        MainCommandResponse(
            batch_http_request=BatchHttpResponse(
                responses=[HttpResult(error="connection reset")]
            )
        ),
        times=-1,
    )
    moounit.call_entry()
    ret = moounit.send_command(
        ExtensionCommand(
            requested_artist_songs=RequestedArtistSongsRequest(
                artist=Artist(
                    artist_id="app.moosync.youtube.js:youtube-artist:UC38IQsAvIsxxjztdMZQtwHA"
                )
            )
        )
    )
    assert len(ret.requested_artist_songs.songs) == 0


def test_album_songs_broken_network(moounit: Moounit):
    _setup_unauthenticated(moounit)
    moounit.replay_ignore(request=BatchHttpRequest(), ignore_fields=["requests"])
    moounit.expect_command(
        MainCommand(get_cache=GetCacheRequest(key="album_songs:MPREb_4684684684684")),
        MainCommandResponse(get_cache=GetCacheResponse()),
        times=1,
    )
    moounit.expect_command(
        MainCommand(batch_http_request=BatchHttpRequest()),
        MainCommandResponse(
            batch_http_request=BatchHttpResponse(
                responses=[HttpResult(error="connection reset")]
            )
        ),
        times=-1,
    )
    moounit.call_entry()
    ret = moounit.send_command(
        ExtensionCommand(
            requested_album_songs=RequestedAlbumSongsRequest(
                album=Album(
                    album_id="app.moosync.youtube.js:youtube-album:MPREb_4684684684684"
                )
            )
        )
    )
    assert len(ret.requested_album_songs.songs) == 0


def test_playlist_songs_from_url(entry: Moounit):
    entry.replay_ignore(request=SetCacheRequest(), ignore_fields=["data"])
    ret = entry.send_command(
        ExtensionCommand(
            requested_playlist_songs=RequestedPlaylistSongsRequest(
                id="https://www.youtube.com/playlist?list=PLO0BbVUKhzndecKXOAEm3I76w46RNLkgK",
                refresh=True,
            )
        )
    )
    songs = ret.requested_playlist_songs.songs
    assert len(songs) > 0
    assert songs[0].song.id.startswith("app.moosync.youtube.js:youtube:")
    assert songs[0].song.title


def test_playback_details_web_po_token(moounit: Moounit):
    _setup_unauthenticated(moounit)
    moounit.replay_ignore(request=BatchHttpRequest(), ignore_fields=["requests"])
    moounit.replay_ignore(request=SetCacheRequest(), ignore_fields=["data"])
    moounit.expect_command(
        MainCommand(get_cache=GetCacheRequest(key="playback:webPoVid001")),
        MainCommandResponse(get_cache=GetCacheResponse()),
        times=1,
    )

    error_player_resp = MainCommandResponse(
        batch_http_request=BatchHttpResponse(
            responses=[
                HttpResult(
                    response=HttpResponse(
                        status_code=200,
                        body=json.dumps(
                            {"playabilityStatus": {"status": "ERROR"}}
                        ).encode("utf-8"),
                    )
                )
            ]
        )
    )
    player_js_fail_resp = MainCommandResponse(
        batch_http_request=BatchHttpResponse(
            responses=[HttpResult(response=HttpResponse(status_code=500, body=b""))]
        )
    )

    for _ in range(2):
        moounit.expect_command(
            MainCommand(batch_http_request=BatchHttpRequest()),
            error_player_resp,
            times=1,
        )
    moounit.expect_command(
        MainCommand(batch_http_request=BatchHttpRequest()),
        player_js_fail_resp,
        times=1,
    )

    interpreter_js = """
    globalThis.testBgVm = {
      a(program, setupCb) {
        const iframe = document.createElement('iframe');
        if (iframe.contentWindow !== null) throw new Error('detached iframe');
        document.body.appendChild(iframe);
        if (iframe.contentWindow !== globalThis) throw new Error('attached iframe');
        const img = document.createElement('img');
        if (
          typeof img.alt !== 'string' ||
          img.ELEMENT_NODE !== 1 ||
          img.DOCUMENT_POSITION_PRECEDING !== 2
        ) {
          throw new Error('img WebIDL properties missing');
        }
        const ev = document.createEvent('MouseEvents');
        if (typeof ev.initMouseEvent !== 'function') throw new Error('MouseEvent');
        document.body.removeChild(iframe);
        if (iframe.contentWindow !== null) throw new Error('removed iframe');

        const asyncSnapshot = (cb, args) => {
          const webPoSignalOutput = args[2];
          webPoSignalOutput.push(async (itBytes) => {
            return async (contentBindingBytes) => {
              const out = new Uint8Array(
                itBytes.length + contentBindingBytes.length
              );
              out.set(itBytes, 0);
              out.set(contentBindingBytes, itBytes.length);
              return out;
            };
          });
          setTimeout(() => cb('bg-response-' + program), 0);
        };
        setupCb(asyncSnapshot, () => {}, () => {}, () => {});
        return [async () => 'sync'];
      }
    };
    """
    challenge_resp = [
        [
            "msg-id-1",
            [interpreter_js],
            None,
            "hash-1",
            "prog-1",
            "testBgVm",
            None,
            "exp-blob",
        ]
    ]
    moounit.expect_command(
        MainCommand(batch_http_request=BatchHttpRequest()),
        MainCommandResponse(
            batch_http_request=BatchHttpResponse(
                responses=[
                    HttpResult(
                        response=HttpResponse(
                            status_code=200,
                            body=json.dumps(challenge_resp).encode("utf-8"),
                        )
                    )
                ]
            )
        ),
        times=1,
    )

    integrity_token_b64 = base64.b64encode(b"it-prefix:").decode("ascii")
    moounit.expect_command(
        MainCommand(batch_http_request=BatchHttpRequest()),
        MainCommandResponse(
            batch_http_request=BatchHttpResponse(
                responses=[
                    HttpResult(
                        response=HttpResponse(
                            status_code=200,
                            body=json.dumps(
                                [integrity_token_b64, 43200, 100, None]
                            ).encode("utf-8"),
                        )
                    )
                ]
            )
        ),
        times=1,
    )

    moounit.expect_command(
        MainCommand(batch_http_request=BatchHttpRequest()),
        MainCommandResponse(
            batch_http_request=BatchHttpResponse(
                responses=[
                    HttpResult(
                        response=HttpResponse(
                            status_code=200,
                            body=json.dumps(
                                {
                                    "playabilityStatus": {"status": "OK"},
                                    "videoDetails": {"lengthSeconds": "213"},
                                    "streamingData": {
                                        "expiresInSeconds": "3600",
                                        "adaptiveFormats": [
                                            {
                                                "mimeType": 'audio/webm; codecs="opus"',
                                                "bitrate": 128000,
                                                "url": (
                                                    "https://web.googlevideo.com"
                                                    "/videoplayback?itag=251"
                                                ),
                                            }
                                        ],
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
        MainCommand(batch_http_request=BatchHttpRequest()),
        player_js_fail_resp,
        times=1,
    )
    moounit.expect_command(
        MainCommand(set_cache=SetCacheRequest(key="playback:webPoVid001")),
        MainCommandResponse(set_cache=SetCacheResponse(success=True)),
        times=1,
    )
    moounit.expect_command(
        MainCommand(set_cache=SetCacheRequest(key="playback_offline:webPoVid001")),
        MainCommandResponse(set_cache=SetCacheResponse(success=True)),
        times=1,
    )

    moounit.call_entry()
    ret = moounit.send_command(
        ExtensionCommand(
            playback_details_requested=PlaybackDetailsRequestedRequest(
                song=Song(song=InnerSong(id="app.moosync.youtube_js:webPoVid001"))
            )
        )
    )
    url = ret.playback_details_requested.url
    assert url.startswith("https://web.googlevideo.com/videoplayback?itag=251&pot=")
    expected_pot = (
        base64.b64encode(b"it-prefix:webPoVid001")
        .decode("ascii")
        .replace("+", "-")
        .replace("/", "_")
    )
    parsed = parse_qs(urlparse(url).query)
    assert parsed["pot"] == [expected_pot]
    assert ret.playback_details_requested.duration.seconds == 213


def test_playback_details_custer(entry: Moounit):
    entry.replay_ignore(
        request=BatchHttpRequest(),
        ignore_fields=[
            "headers.X-Goog-Visitor-Id",
            "body",
            "headers.user-agent",
        ],
    )
    entry.replay_ignore(
        request=SetCacheRequest(),
        ignore_fields=["data"],
    )
    entry.expect_command(
        MainCommand(set_cache=SetCacheRequest(key="playback_offline:3pdVtlBYtrc")),
        MainCommandResponse(set_cache=SetCacheResponse(success=True)),
        times=1,
    )
    ret = entry.send_command(
        ExtensionCommand(
            playback_details_requested=PlaybackDetailsRequestedRequest(
                song=Song(song=InnerSong(id="app.moosync.youtube_js:3pdVtlBYtrc"))
            )
        )
    )
    playback = ret.playback_details_requested
    assert playback.url.startswith("https://")
    assert "googlevideo.com" in playback.url
    assert playback.url.endswith(".m3u8")
    assert playback.duration.seconds == 254
    assert playback.HasField("expires_at")
    assert playback.expires_at.seconds > 0

    if entry.recorder.record_mode:
        _assert_live_stream_playable_and_seekable(
            playback.url, playback.duration.seconds
        )


def test_search_ignores_foreign_and_unsupported_urls(moounit: Moounit):
    _setup_unauthenticated(moounit)
    moounit.call_entry()
    for query in [
        "https://open.spotify.com/track/4uLU6hMCjMI75M1A2tKUQC",
        "spotify:track:4uLU6hMCjMI75M1A2tKUQC",
        "https://soundcloud.com/artist/track",
        "https://music.apple.com/us/album/foo/123",
        "https://www.youtube.com/feed/subscriptions",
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


def test_search_youtube_urls_cache_hit(moounit: Moounit):
    _setup_unauthenticated(moounit)
    moounit.call_entry()
    url_cases = [
        (
            "https://youtu.be/dQw4w9WgXcQ",
            RequestedSearchResultResponse(
                songs=[
                    Song(
                        song=InnerSong(
                            id="youtube:dQw4w9WgXcQ",
                            title="Never Gonna Give You Up",
                        )
                    )
                ]
            ),
            lambda r: (
                r.songs[0].song.id == "app.moosync.youtube.js:youtube:dQw4w9WgXcQ"
            ),
        ),
        (
            "https://music.youtube.com/browse/MPREb_GOUuLzrL1Wd",
            RequestedSearchResultResponse(
                albums=[
                    Album(
                        album_id="youtube-album:MPREb_GOUuLzrL1Wd",
                        album_name="Sample Album",
                    )
                ]
            ),
            lambda r: r.albums[0].album_id
            == "app.moosync.youtube.js:youtube-album:MPREb_GOUuLzrL1Wd",
        ),
        (
            "https://music.youtube.com/channel/UCedvOgsKFzcK3hA5taf3KoQ",
            RequestedSearchResultResponse(
                artists=[
                    Artist(
                        artist_id="youtube-artist:UCedvOgsKFzcK3hA5taf3KoQ",
                        artist_name="Eminem",
                    )
                ]
            ),
            lambda r: r.artists[0].artist_id
            == "app.moosync.youtube.js:youtube-artist:UCedvOgsKFzcK3hA5taf3KoQ",
        ),
        (
            "https://www.youtube.com/playlist?list=PLDIoUOhQQPlU2DoseElwLlKXmV9YSEnKI",
            RequestedSearchResultResponse(
                playlists=[
                    Playlist(
                        playlist_id="youtube-playlist:PLDIoUOhQQPlU2DoseElwLlKXmV9YSEnKI",
                        playlist_name="Top Songs",
                    )
                ]
            ),
            lambda r: r.playlists[0].playlist_id
            == "app.moosync.youtube.js:youtube-playlist:PLDIoUOhQQPlU2DoseElwLlKXmV9YSEnKI",
        ),
    ]
    for query, cached_resp, check in url_cases:
        moounit.expect_command(
            MainCommand(get_cache=GetCacheRequest(key=f"search:{query.lower()}")),
            MainCommandResponse(
                get_cache=GetCacheResponse(data=cached_resp.SerializeToString())
            ),
            times=1,
        )
        ret = moounit.send_command(
            ExtensionCommand(
                requested_search_result=RequestedSearchResultRequest(query=query)
            )
        )
        assert check(ret.requested_search_result)


def _setup_unauth_yt_entry(moounit: Moounit):
    moounit.expect_command(
        MainCommand(register_oauth=RegisterOauthRequest(url="app.moosync.youtube.js")),
        MainCommandResponse(register_oauth=RegisterOauthResponse(success=True)),
        times=-1,
    )
    moounit.expect_command(
        MainCommand(
            get_secure=GetSecureRequest(data=PreferenceData(key="youtube_oauth_tokens"))
        ),
        MainCommandResponse(
            get_secure=GetSecureResponse(
                data=PreferenceData(key="youtube_oauth_tokens")
            )
        ),
        times=-1,
    )
    moounit.expect_command(
        MainCommand(
            set_account=SetAccountRequest(
                account=ExtensionAccountDetail(
                    id="youtube",
                    name="YouTube",
                    package_name="app.moosync.youtube_js",
                    bg_color="#FF0000",
                    logged_in=False,
                )
            )
        ),
        MainCommandResponse(set_account=SetAccountResponse(success=True)),
        times=1,
    )
    moounit.call_entry()
    moounit.replay_ignore(request=BatchHttpRequest(), ignore_fields=["requests"])
    moounit.replay_ignore(
        request=SetCacheRequest(), ignore_fields=["data", "ttl_seconds"]
    )


def _ytm_list_item(video_id: str, title: str, artist: str = "Test Artist") -> dict:
    return {
        "musicResponsiveListItemRenderer": {
            "playlistItemData": {"videoId": video_id},
            "flexColumns": [
                {
                    "musicResponsiveListItemFlexColumnRenderer": {
                        "text": {
                            "runs": [
                                {
                                    "text": title,
                                    "navigationEndpoint": {
                                        "watchEndpoint": {
                                            "videoId": video_id,
                                            "watchEndpointMusicSupportedConfigs": {
                                                "watchEndpointMusicConfig": {
                                                    "musicVideoType": (
                                                        "MUSIC_VIDEO_TYPE_ATV"
                                                    )
                                                }
                                            },
                                        }
                                    },
                                }
                            ]
                        }
                    }
                },
                {
                    "musicResponsiveListItemFlexColumnRenderer": {
                        "text": {"runs": [{"text": artist}]}
                    }
                },
            ],
            "fixedColumns": [
                {
                    "musicResponsiveListItemFixedColumnRenderer": {
                        "text": {"runs": [{"text": "3:00"}]}
                    }
                }
            ],
        }
    }


def _yt_playlist_video(video_id: str, title: str, length_secs: str = "180") -> dict:
    return {
        "playlistVideoRenderer": {
            "videoId": video_id,
            "title": {
                "runs": [{"text": title}],
                "accessibility": {"accessibilityData": {"label": title}},
            },
            "shortBylineText": {"runs": [{"text": "Test Channel"}]},
            "lengthSeconds": length_secs,
            "thumbnail": {
                "thumbnails": [
                    {
                        "url": f"https://i.ytimg.com/vi/{video_id}/hqdefault.jpg",
                        "width": 480,
                        "height": 360,
                    }
                ]
            },
        }
    }


def _mock_yt_browse(moounit: Moounit, body_obj: dict):
    moounit.expect_command(
        MainCommand(batch_http_request=BatchHttpRequest()),
        MainCommandResponse(
            batch_http_request=BatchHttpResponse(
                responses=[
                    HttpResult(
                        response=HttpResponse(
                            status_code=200,
                            body=json.dumps(body_obj).encode("utf-8"),
                        )
                    )
                ]
            )
        ),
        times=1,
    )


def _mock_yt_cache_miss_and_set(moounit: Moounit, key: str):
    moounit.expect_command(
        MainCommand(get_cache=GetCacheRequest(key=key)),
        MainCommandResponse(get_cache=GetCacheResponse()),
        times=1,
    )
    moounit.expect_command(
        MainCommand(set_cache=SetCacheRequest(key=key)),
        MainCommandResponse(set_cache=SetCacheResponse(success=True)),
        times=1,
    )


def test_playlist_songs_pagination(moounit: Moounit):
    _setup_unauth_yt_entry(moounit)
    pl_id = "PLPAGEDTEST123"
    tok = "YTM_PL_CONT_TOKEN_2"
    _mock_yt_cache_miss_and_set(moounit, f"playlist_songs:{pl_id}")
    _mock_yt_cache_miss_and_set(moounit, f"playlist_songs:{pl_id}:p:ytm:{tok}")
    _mock_yt_browse(
        moounit,
        {
            "contents": {
                "twoColumnBrowseResultsRenderer": {
                    "secondaryContents": {
                        "sectionListRenderer": {
                            "contents": [
                                {
                                    "musicPlaylistShelfRenderer": {
                                        "playlistId": pl_id,
                                        "contents": [
                                            _ytm_list_item(
                                                "vidPage1aaa", "Playlist Track 1"
                                            )
                                        ],
                                        "continuations": [
                                            {
                                                "nextContinuationData": {
                                                    "continuation": tok
                                                }
                                            }
                                        ],
                                    }
                                }
                            ]
                        }
                    }
                }
            }
        },
    )
    _mock_yt_browse(
        moounit,
        {
            "continuationContents": {
                "musicPlaylistShelfContinuation": {
                    "contents": [_ytm_list_item("vidPage2bbb", "Playlist Track 2")]
                }
            }
        },
    )

    page1 = moounit.send_command(
        ExtensionCommand(
            requested_playlist_songs=RequestedPlaylistSongsRequest(
                id=f"youtube-playlist:{pl_id}"
            )
        )
    ).requested_playlist_songs
    assert len(page1.songs) == 1
    assert page1.songs[0].song.id == "app.moosync.youtube.js:youtube:vidPage1aaa"
    assert page1.next_page_token == f"ytm:{tok}"

    page2 = moounit.send_command(
        ExtensionCommand(
            requested_playlist_songs=RequestedPlaylistSongsRequest(
                id=f"youtube-playlist:{pl_id}",
                page_token=page1.next_page_token,
            )
        )
    ).requested_playlist_songs
    assert len(page2.songs) == 1
    assert page2.songs[0].song.id == "app.moosync.youtube.js:youtube:vidPage2bbb"
    assert page2.next_page_token == ""


def test_playlist_songs_yt_fallback_pagination(moounit: Moounit):
    _setup_unauth_yt_entry(moounit)
    pl_id = "PLYTFALLBACK12"
    tok = "YT_PL_CONT_TOKEN_2"
    _mock_yt_cache_miss_and_set(moounit, f"playlist_songs:{pl_id}")
    _mock_yt_cache_miss_and_set(moounit, f"playlist_songs:{pl_id}:p:yt:{tok}")
    moounit.expect_command(
        MainCommand(batch_http_request=BatchHttpRequest()),
        MainCommandResponse(
            batch_http_request=BatchHttpResponse(
                responses=[HttpResult(error="music browse failed")]
            )
        ),
        times=1,
    )
    continuation_item = {
        "continuationItemRenderer": {
            "trigger": "CONTINUATION_TRIGGER_ON_ITEM_SHOWN",
            "continuationEndpoint": {
                "continuationCommand": {
                    "token": tok,
                    "request": "CONTINUATION_REQUEST_TYPE_BROWSE",
                }
            },
        }
    }
    _mock_yt_browse(
        moounit,
        {
            "contents": {
                "twoColumnBrowseResultsRenderer": {
                    "tabs": [
                        {
                            "tabRenderer": {
                                "content": {
                                    "sectionListRenderer": {
                                        "contents": [
                                            {
                                                "itemSectionRenderer": {
                                                    "contents": [
                                                        {
                                                            "playlistVideoListRenderer": {
                                                                "playlistId": pl_id,
                                                                "contents": [
                                                                    _yt_playlist_video(
                                                                        "ytVid1aaaaa",
                                                                        "YT Video 1",
                                                                    ),
                                                                    continuation_item,
                                                                ],
                                                            }
                                                        }
                                                    ]
                                                }
                                            }
                                        ]
                                    }
                                }
                            }
                        }
                    ]
                }
            }
        },
    )
    _mock_yt_browse(
        moounit,
        {
            "onResponseReceivedActions": [
                {
                    "appendContinuationItemsAction": {
                        "continuationItems": [
                            _yt_playlist_video("ytVid2bbbbb", "YT Video 2")
                        ]
                    }
                }
            ]
        },
    )

    page1 = moounit.send_command(
        ExtensionCommand(
            requested_playlist_songs=RequestedPlaylistSongsRequest(
                id=f"youtube-playlist:{pl_id}"
            )
        )
    ).requested_playlist_songs
    assert len(page1.songs) == 1
    assert page1.songs[0].song.id == "app.moosync.youtube.js:youtube:ytVid1aaaaa"
    assert page1.next_page_token == f"yt:{tok}"

    page2 = moounit.send_command(
        ExtensionCommand(
            requested_playlist_songs=RequestedPlaylistSongsRequest(
                id=f"youtube-playlist:{pl_id}",
                page_token=page1.next_page_token,
            )
        )
    ).requested_playlist_songs
    assert len(page2.songs) == 1
    assert page2.songs[0].song.id == "app.moosync.youtube.js:youtube:ytVid2bbbbb"
    assert page2.next_page_token == ""


def test_artist_songs_pagination(moounit: Moounit):
    _setup_unauth_yt_entry(moounit)
    artist_id = "UCPAGEDARTIST123"
    tok = "YTM_ART_CONT_TOKEN_2"
    _mock_yt_cache_miss_and_set(moounit, f"artist_songs:{artist_id}")
    _mock_yt_cache_miss_and_set(moounit, f"artist_songs:{artist_id}:p:ytm:{tok}")
    _mock_yt_browse(
        moounit,
        {
            "contents": {
                "singleColumnBrowseResultsRenderer": {
                    "tabs": [
                        {
                            "tabRenderer": {
                                "content": {
                                    "sectionListRenderer": {
                                        "contents": [
                                            {
                                                "musicShelfRenderer": {
                                                    "title": {
                                                        "runs": [{"text": "Top songs"}]
                                                    },
                                                    "bottomEndpoint": {
                                                        "browseEndpoint": {
                                                            "browseId": "VLARTTOP1"
                                                        }
                                                    },
                                                    "contents": [
                                                        _ytm_list_item(
                                                            "artVid1aaaa",
                                                            "Artist Track 1",
                                                        )
                                                    ],
                                                }
                                            }
                                        ]
                                    }
                                }
                            }
                        }
                    ]
                }
            }
        },
    )
    continuation_item = {
        "continuationItemRenderer": {
            "trigger": "CONTINUATION_TRIGGER_ON_ITEM_PRESCAN_VISIBLE",
            "continuationEndpoint": {
                "continuationCommand": {
                    "token": tok,
                    "request": "CONTINUATION_REQUEST_TYPE_BROWSE",
                }
            },
        }
    }
    _mock_yt_browse(
        moounit,
        {
            "contents": {
                "singleColumnBrowseResultsRenderer": {
                    "tabs": [
                        {
                            "tabRenderer": {
                                "content": {
                                    "sectionListRenderer": {
                                        "contents": [
                                            {
                                                "musicPlaylistShelfRenderer": {
                                                    "playlistId": "VLARTTOP1",
                                                    "contents": [
                                                        _ytm_list_item(
                                                            "artVid1aaaa",
                                                            "Artist Track 1",
                                                        ),
                                                        continuation_item,
                                                    ],
                                                }
                                            }
                                        ]
                                    }
                                }
                            }
                        }
                    ]
                }
            }
        },
    )
    _mock_yt_browse(
        moounit,
        {
            "continuationContents": {
                "musicPlaylistShelfContinuation": {
                    "contents": [_ytm_list_item("artVid2bbbb", "Artist Track 2")]
                }
            }
        },
    )

    page1 = moounit.send_command(
        ExtensionCommand(
            requested_artist_songs=RequestedArtistSongsRequest(
                artist=Artist(artist_id=f"youtube-artist:{artist_id}")
            )
        )
    ).requested_artist_songs
    assert len(page1.songs) == 1
    assert page1.songs[0].song.id == "app.moosync.youtube.js:youtube:artVid1aaaa"
    assert page1.next_page_token == f"ytm:{tok}"

    page2 = moounit.send_command(
        ExtensionCommand(
            requested_artist_songs=RequestedArtistSongsRequest(
                artist=Artist(artist_id=f"youtube-artist:{artist_id}"),
                page_token=page1.next_page_token,
            )
        )
    ).requested_artist_songs
    assert len(page2.songs) == 1
    assert page2.songs[0].song.id == "app.moosync.youtube.js:youtube:artVid2bbbb"
    assert page2.next_page_token == ""


def test_album_songs_pagination(moounit: Moounit):
    _setup_unauth_yt_entry(moounit)
    album_id = "MPREb_PAGEDALB1"
    tok = "YTM_ALB_CONT_TOKEN_2"
    _mock_yt_cache_miss_and_set(moounit, f"album_songs:{album_id}")
    _mock_yt_cache_miss_and_set(moounit, f"album_songs:{album_id}:p:ytm:{tok}")
    _mock_yt_browse(
        moounit,
        {
            "contents": {
                "twoColumnBrowseResultsRenderer": {
                    "secondaryContents": {
                        "sectionListRenderer": {
                            "contents": [
                                {
                                    "musicShelfRenderer": {
                                        "contents": [
                                            _ytm_list_item(
                                                "albVid1aaaa", "Album Track 1"
                                            )
                                        ],
                                        "continuations": [
                                            {
                                                "nextContinuationData": {
                                                    "continuation": tok
                                                }
                                            }
                                        ],
                                    }
                                }
                            ]
                        }
                    }
                }
            }
        },
    )
    _mock_yt_browse(
        moounit,
        {
            "continuationContents": {
                "musicShelfContinuation": {
                    "contents": [_ytm_list_item("albVid2bbbb", "Album Track 2")]
                }
            }
        },
    )

    page1 = moounit.send_command(
        ExtensionCommand(
            requested_album_songs=RequestedAlbumSongsRequest(
                album=Album(album_id=f"youtube-album:{album_id}")
            )
        )
    ).requested_album_songs
    assert len(page1.songs) == 1
    assert page1.songs[0].song.id == "app.moosync.youtube.js:youtube:albVid1aaaa"
    assert page1.next_page_token == f"ytm:{tok}"

    page2 = moounit.send_command(
        ExtensionCommand(
            requested_album_songs=RequestedAlbumSongsRequest(
                album=Album(album_id=f"youtube-album:{album_id}"),
                page_token=page1.next_page_token,
            )
        )
    ).requested_album_songs
    assert len(page2.songs) == 1
    assert page2.songs[0].song.id == "app.moosync.youtube.js:youtube:albVid2bbbb"
    assert page2.next_page_token == ""


def test_playback_details_offline_returns_cached_without_http(moounit: Moounit):
    _setup_unauthenticated(moounit)
    moounit.call_entry()
    cached = PlaybackDetailsRequestedResponse(
        url="https://example.com/cached_yt.webm",
        cache_key="youtube:offVid1aaaa",
        duration=Duration(seconds=195),
    )
    moounit.expect_command(
        MainCommand(get_network_status=GetNetworkStatusRequest()),
        MainCommandResponse(
            get_network_status=GetNetworkStatusResponse(is_online=False)
        ),
        times=1,
    )
    moounit.expect_command(
        MainCommand(get_cache=GetCacheRequest(key="playback_offline:offVid1aaaa")),
        MainCommandResponse(
            get_cache=GetCacheResponse(data=cached.SerializeToString())
        ),
        times=1,
    )

    ret = moounit.send_command(
        ExtensionCommand(
            playback_details_requested=PlaybackDetailsRequestedRequest(
                song=Song(
                    song=InnerSong(
                        id="app.moosync.youtube.js:youtube:offVid1aaaa",
                        extension="app.moosync.youtube.js",
                    )
                )
            )
        )
    )
    resp = ret.playback_details_requested
    assert resp.url == "https://example.com/cached_yt.webm"
    assert resp.cache_key == "youtube:offVid1aaaa"
    assert resp.duration.seconds == 195


def test_recommendations_explore_uses_moosync_history_logged_out_with_exclusions(
    entry: Moounit,
):
    entry.replay_ignore(
        request=BatchHttpRequest(),
        ignore_fields=[
            "headers.X-Goog-Visitor-Id",
            "body",
            "headers.user-agent",
        ],
    )
    seed = Song(
        song=InnerSong(
            id="app.moosync.youtube.js:youtube:dQw4w9WgXcQ",
            title="Never Gonna Give You Up",
            extension="app.moosync.youtube.js",
        ),
        artists=[Artist(artist_name="Rick Astley")],
    )
    entry.expect_command(
        MainCommand(get_cache=GetCacheRequest(key="recommendations:anon:explore")),
        MainCommandResponse(get_cache=GetCacheResponse()),
        times=1,
    )
    entry.expect_command(
        MainCommand(
            get_analytics=GetAnalyticsRequest(
                options=AnalyticsQueryOptions(
                    limit=8,
                    sort_by=AnalyticsSortBy.AFFINITY,
                    extension="app.moosync.youtube.js",
                    exclude_skipped=True,
                    exclude_dismissed=True,
                )
            )
        ),
        MainCommandResponse(
            get_analytics=GetAnalyticsResponse(
                songs=[
                    SongAnalytics(
                        song_id="app.moosync.youtube.js:youtube:dQw4w9WgXcQ",
                        play_count=4,
                        playlist_add_count=1,
                        song=seed,
                    )
                ]
            )
        ),
        times=1,
    )
    entry.expect_command(
        MainCommand(
            get_listening_history=GetListeningHistoryRequest(
                options=AnalyticsQueryOptions(
                    limit=15,
                    exclude_skipped=True,
                    exclude_dismissed=True,
                )
            )
        ),
        MainCommandResponse(
            get_listening_history=GetListeningHistoryResponse(entries=[])
        ),
        times=1,
    )
    entry.expect_command(
        MainCommand(
            get_analytics=GetAnalyticsRequest(
                options=AnalyticsQueryOptions(
                    limit=8,
                    sort_by=AnalyticsSortBy.AFFINITY,
                    exclude_skipped=True,
                    exclude_dismissed=True,
                )
            )
        ),
        MainCommandResponse(get_analytics=GetAnalyticsResponse(songs=[])),
        times=1,
    )
    entry.expect_command(
        MainCommand(
            get_top_artists=GetTopArtistsRequest(
                options=AnalyticsQueryOptions(
                    limit=4,
                    sort_by=AnalyticsSortBy.AFFINITY,
                    exclude_skipped=True,
                    exclude_dismissed=True,
                )
            )
        ),
        MainCommandResponse(get_top_artists=GetTopArtistsResponse(artists=[])),
        times=1,
    )
    entry.replay_ignore(request=SetCacheRequest(), ignore_fields=["data"])
    entry.expect_command(
        MainCommand(
            set_cache=SetCacheRequest(
                key="recommendations:anon:explore", ttl_seconds=3600
            )
        ),
        MainCommandResponse(set_cache=SetCacheResponse(success=True)),
        times=1,
    )

    ret = entry.send_command(
        ExtensionCommand(
            requested_recommendations=RequestedRecommendationsRequest(
                context=RecommendationContext.RECOMMENDATION_CONTEXT_EXPLORE,
                exclude_song_ids=["app.moosync.youtube.js:youtube:yPYZpwSpKmA"],
                exclude_titles_artists=["together forever|rick astley"],
                limit=5,
            )
        )
    )
    songs = ret.requested_recommendations.songs
    assert len(songs) == 5
    for song in songs:
        assert song.song.id.startswith("app.moosync.youtube.js:youtube:")
        assert "dQw4w9WgXcQ" not in song.song.id
        assert "yPYZpwSpKmA" not in song.song.id
        assert song.song.title.lower() != "together forever"


def test_recommendations_history_exclusions_limit_and_30m_ttl(entry: Moounit):
    entry.replay_ignore(
        request=BatchHttpRequest(),
        ignore_fields=[
            "headers.X-Goog-Visitor-Id",
            "body",
            "headers.user-agent",
        ],
    )
    related = [
        Song(
            song=InnerSong(
                id="app.moosync.youtube.js:youtube:dQw4w9WgXcQ",
                title="Never Gonna Give You Up",
                extension="app.moosync.youtube.js",
            ),
            artists=[Artist(artist_name="Rick Astley")],
        )
    ]
    entry.replay_ignore(request=GetCacheRequest(), ignore_fields=["key"])
    entry.expect_command(
        MainCommand(get_cache=GetCacheRequest()),
        MainCommandResponse(get_cache=GetCacheResponse()),
        times=1,
    )
    entry.replay_ignore(request=SetCacheRequest(), ignore_fields=["key", "data"])
    entry.expect_command(
        MainCommand(set_cache=SetCacheRequest(ttl_seconds=1800)),
        MainCommandResponse(set_cache=SetCacheResponse(success=True)),
        times=1,
    )

    ret = entry.send_command(
        ExtensionCommand(
            requested_recommendations=RequestedRecommendationsRequest(
                related_songs=related,
                context=RecommendationContext.RECOMMENDATION_CONTEXT_AUTOPLAY,
                exclude_song_ids=["app.moosync.youtube.js:youtube:yPYZpwSpKmA"],
                limit=4,
            )
        )
    )
    songs = ret.requested_recommendations.songs
    assert len(songs) == 4
    for song in songs:
        assert song.song.id.startswith("app.moosync.youtube.js:youtube:")
        assert "dQw4w9WgXcQ" not in song.song.id
        assert "yPYZpwSpKmA" not in song.song.id
        assert song.song.title


def test_recommendations_history_fingerprint_empty_and_whitespace_ids(
    moounit: Moounit,
):
    _setup_unauth_yt_entry(moounit)
    cached_a = RequestedRecommendationsResponse(
        songs=[
            Song(
                song=InnerSong(
                    id="youtube:recVid1aaaa",
                    title="Cached Recommendation A",
                ),
                artists=[Artist(artist_name="Cached Artist A")],
            )
        ]
    )
    cached_b = RequestedRecommendationsResponse(
        songs=[
            Song(
                song=InnerSong(
                    id="youtube:recVid2bbbb",
                    title="Cached Recommendation B",
                ),
                artists=[Artist(artist_name="Cached Artist B")],
            )
        ]
    )
    cached_empty = RequestedRecommendationsResponse(
        songs=[
            Song(
                song=InnerSong(
                    id="youtube:recVid3cccc",
                    title="Cached Empty Seed Fallback",
                ),
                artists=[Artist(artist_name="Cached Artist C")],
            )
        ]
    )
    moounit.expect_command(
        MainCommand(
            get_cache=GetCacheRequest(key="recommendations:anon:history:ll2t44")
        ),
        MainCommandResponse(
            get_cache=GetCacheResponse(data=cached_a.SerializeToString())
        ),
        times=2,
    )
    moounit.expect_command(
        MainCommand(
            get_cache=GetCacheRequest(key="recommendations:anon:history:ewc5n2")
        ),
        MainCommandResponse(
            get_cache=GetCacheResponse(data=cached_b.SerializeToString())
        ),
        times=1,
    )
    moounit.expect_command(
        MainCommand(
            get_cache=GetCacheRequest(key="recommendations:anon:history:ztntfp")
        ),
        MainCommandResponse(
            get_cache=GetCacheResponse(data=cached_empty.SerializeToString())
        ),
        times=1,
    )

    resp_prefix_only = moounit.send_command(
        ExtensionCommand(
            requested_recommendations=RequestedRecommendationsRequest(
                related_songs=[
                    Song(
                        song=InnerSong(
                            id="youtube:   ",
                            title="Never Gonna Give You Up",
                        ),
                        artists=[Artist(artist_name="Rick Astley")],
                    )
                ]
            )
        )
    ).requested_recommendations
    assert len(resp_prefix_only.songs) == 1
    assert (
        resp_prefix_only.songs[0].song.id
        == "app.moosync.youtube.js:youtube:recVid1aaaa"
    )

    resp_whitespace_id = moounit.send_command(
        ExtensionCommand(
            requested_recommendations=RequestedRecommendationsRequest(
                related_songs=[
                    Song(
                        song=InnerSong(
                            id="   ",
                            title="  Never   Gonna Give You Up ",
                        ),
                        artists=[Artist(artist_name="Rick Astley")],
                    )
                ]
            )
        )
    ).requested_recommendations
    assert len(resp_whitespace_id.songs) == 1
    assert (
        resp_whitespace_id.songs[0].song.id
        == "app.moosync.youtube.js:youtube:recVid1aaaa"
    )

    resp_different_title = moounit.send_command(
        ExtensionCommand(
            requested_recommendations=RequestedRecommendationsRequest(
                related_songs=[
                    Song(
                        song=InnerSong(
                            id="   ",
                            title="Different Track",
                        ),
                        artists=[Artist(artist_name="Rick Astley")],
                    )
                ]
            )
        )
    ).requested_recommendations
    assert len(resp_different_title.songs) == 1
    assert (
        resp_different_title.songs[0].song.id
        == "app.moosync.youtube.js:youtube:recVid2bbbb"
    )

    resp_all_empty = moounit.send_command(
        ExtensionCommand(
            requested_recommendations=RequestedRecommendationsRequest(
                related_songs=[
                    Song(
                        song=InnerSong(
                            id="app.moosync.youtube.js:youtube:   ",
                            title="   ",
                        )
                    )
                ]
            )
        )
    ).requested_recommendations
    assert len(resp_all_empty.songs) == 1
    assert (
        resp_all_empty.songs[0].song.id == "app.moosync.youtube.js:youtube:recVid3cccc"
    )
