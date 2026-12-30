# pylint: disable=no-member,unused-import,too-many-lines
import json

import core.types.protos.extensions_pb2 as pb
from core.types.protos.extensions_pb2 import (
    BatchHttpRequest,
    CustomRequest,
    ExtensionCommand,
    ExtensionProviderScope,
    GetCacheRequest,
    GetCacheResponse,
    MainCommand,
    MainCommandResponse,
    PlaybackDetailsRequestedRequest,
    RequestedAlbumSongsRequest,
    RequestedArtistSongsRequest,
    RequestedPlaylistSongsRequest,
    RequestedPlaylistsRequest,
    RequestedRecommendationsRequest,
    RequestedSearchResultRequest,
    ScrobbleRequest,
)
from core.types.protos.preferences_pb2 import PreferenceItem, PreferenceType
from core.types.protos.songs_pb2 import (
    Album,
    AnalyticsQueryOptions,
    AnalyticsSortBy,
    Artist,
    InnerSong,
    PlaybackUrl,
    SearchResult,
    Song,
    SongAnalytics,
)
from google.protobuf.struct_pb2 import Value
import pytest
from moounit import Moounit


@pytest.fixture
def entry(moounit: Moounit):
    moounit.expect_command(
        MainCommand(
            get_preference=pb.GetPreferenceRequest(
                data=pb.PreferenceData(key="koel_instance_url")
            )
        ),
        MainCommandResponse(
            get_preference=pb.GetPreferenceResponse(data=pb.PreferenceData())
        ),
        times=-1,
    )
    moounit.expect_command(
        MainCommand(
            get_preference=pb.GetPreferenceRequest(
                data=pb.PreferenceData(key="koel_username")
            )
        ),
        MainCommandResponse(
            get_preference=pb.GetPreferenceResponse(data=pb.PreferenceData())
        ),
    )
    moounit.expect_command(
        MainCommand(
            get_secure=pb.GetSecureRequest(data=pb.PreferenceData(key="koel_password"))
        ),
        MainCommandResponse(get_secure=pb.GetSecureResponse(data=pb.PreferenceData())),
    )
    moounit.expect_command(
        MainCommand(
            get_preference=pb.GetPreferenceRequest(
                data=pb.PreferenceData(key="koel_password")
            )
        ),
        MainCommandResponse(
            get_preference=pb.GetPreferenceResponse(data=pb.PreferenceData())
        ),
    )
    moounit.expect_command(
        MainCommand(
            register_user_preference=pb.RegisterUserPreferenceRequest(
                prefs=[
                    PreferenceItem(
                        pref_type=PreferenceType.PREFERENCE_TYPE_TEXT_INPUT_GROUP,
                        title="Instance URL",
                        id="koel_instance_url",
                        subtitle="Full URL to your koel instance",
                    ),
                    PreferenceItem(
                        pref_type=PreferenceType.PREFERENCE_TYPE_TEXT_INPUT_GROUP,
                        title="Email",
                        id="koel_username",
                        subtitle="Email for your koel account",
                    ),
                    PreferenceItem(
                        pref_type=PreferenceType.PREFERENCE_TYPE_TEXT_INPUT_GROUP,
                        title="Password",
                        id="koel_password",
                        subtitle="Password for your koel account",
                    ),
                ]
            )
        ),
        MainCommandResponse(
            register_user_preference=pb.RegisterUserPreferenceResponse()
        ),
    )
    moounit.call_entry()
    return moounit


@pytest.fixture
def logged_in_entry(moounit: Moounit):
    moounit.replay_ignore(
        request=MainCommand(),
        ignore_fields=["batch_http_request.requests.headers.Authorization"],
    )
    moounit.replay_ignore(
        request=MainCommand(set_cache=pb.SetCacheRequest()),
        ignore_fields=["set_cache.data"],
    )
    moounit.replay_ignore(
        request=BatchHttpRequest(),
        ignore_fields=["headers.Authorization"],
    )
    moounit.expect_command(
        MainCommand(
            get_preference=pb.GetPreferenceRequest(
                data=pb.PreferenceData(key="koel_instance_url")
            )
        ),
        MainCommandResponse(
            get_preference=pb.GetPreferenceResponse(
                data=pb.PreferenceData(
                    key="koel_instance_url",
                    value=Value(string_value="http://localhost"),
                )
            )
        ),
        times=-1,
    )
    moounit.expect_command(
        MainCommand(
            get_preference=pb.GetPreferenceRequest(
                data=pb.PreferenceData(key="koel_username")
            )
        ),
        MainCommandResponse(
            get_preference=pb.GetPreferenceResponse(
                data=pb.PreferenceData(
                    key="koel_username",
                    value=Value(string_value="admin@koel.dev"),
                )
            )
        ),
    )
    moounit.expect_command(
        MainCommand(
            get_secure=pb.GetSecureRequest(data=pb.PreferenceData(key="koel_password"))
        ),
        MainCommandResponse(
            get_secure=pb.GetSecureResponse(
                data=pb.PreferenceData(
                    key="koel_password",
                    value=Value(string_value="KoelIsCool"),
                )
            )
        ),
    )
    moounit.expect_command(
        MainCommand(
            register_user_preference=pb.RegisterUserPreferenceRequest(
                prefs=[
                    PreferenceItem(
                        pref_type=PreferenceType.PREFERENCE_TYPE_TEXT_INPUT_GROUP,
                        title="Instance URL",
                        id="koel_instance_url",
                        subtitle="Full URL to your koel instance",
                    ),
                    PreferenceItem(
                        pref_type=PreferenceType.PREFERENCE_TYPE_TEXT_INPUT_GROUP,
                        title="Email",
                        id="koel_username",
                        subtitle="Email for your koel account",
                    ),
                    PreferenceItem(
                        pref_type=PreferenceType.PREFERENCE_TYPE_TEXT_INPUT_GROUP,
                        title="Password",
                        id="koel_password",
                        subtitle="Password for your koel account",
                    ),
                ]
            )
        ),
        MainCommandResponse(
            register_user_preference=pb.RegisterUserPreferenceResponse()
        ),
    )
    moounit.call_entry()
    return moounit


def test_get_provider_scopes(entry: Moounit):
    scopes = sorted(s.scope for s in entry.manifest.scopes)

    assert len(scopes) == 10
    expected_scopes = sorted(
        [
            pb.ExtensionProviderScope.SEARCH,
            pb.ExtensionProviderScope.PLAYLIST_SONGS,
            pb.ExtensionProviderScope.ARTIST_SONGS,
            pb.ExtensionProviderScope.ALBUM_SONGS,
            pb.ExtensionProviderScope.ACCOUNTS,
            pb.ExtensionProviderScope.PLAYLISTS,
            pb.ExtensionProviderScope.PLAYBACK_DETAILS,
            pb.ExtensionProviderScope.SCROBBLE,
            pb.ExtensionProviderScope.RECOMMENDATIONS,
            pb.ExtensionProviderScope.ANALYTICS,
        ]
    )
    assert scopes == expected_scopes


def test_search(logged_in_entry: Moounit):
    ret = logged_in_entry.send_command(
        ExtensionCommand(
            requested_search_result=RequestedSearchResultRequest(query="Moosync")
        )
    )
    assert ret.HasField("requested_search_result")
    songs = ret.requested_search_result.songs
    assert len(songs) == 1
    assert songs[0].song.id == "app.moosync.koel:01a1fced-ebca-719a-b304-867b76bf0b3f"
    assert songs[0].song.title == "Moosync Test Track"
    assert songs[0].artists[0].artist_name == "Test Artist"
    assert songs[0].album.album_name == "Test Album"


def test_requested_playlists(logged_in_entry: Moounit):
    ret = logged_in_entry.send_command(
        ExtensionCommand(requested_playlists=RequestedPlaylistsRequest())
    )
    assert ret.HasField("requested_playlists")
    playlists = ret.requested_playlists.playlists
    assert len(playlists) == 3
    names = [p.playlist_name for p in playlists]
    assert "Moosync Test Playlist" in names


def test_playlist_songs(logged_in_entry: Moounit):
    ret = logged_in_entry.send_command(
        ExtensionCommand(
            requested_playlist_songs=RequestedPlaylistSongsRequest(
                id="01a1fcee-5964-73c3-a609-da60199fc49c"
            )
        )
    )
    assert ret.HasField("requested_playlist_songs")
    songs = ret.requested_playlist_songs.songs
    assert len(songs) == 1
    assert songs[0].song.id == "app.moosync.koel:01a1fced-ebca-719a-b304-867b76bf0b3f"
    assert songs[0].song.title == "Moosync Test Track"


def test_album_songs(logged_in_entry: Moounit):
    ret = logged_in_entry.send_command(
        ExtensionCommand(
            requested_album_songs=RequestedAlbumSongsRequest(
                album=Album(album_name="Test Album")
            )
        )
    )
    assert ret.HasField("requested_album_songs")
    songs = ret.requested_album_songs.songs
    assert len(songs) == 1
    assert songs[0].song.id == "app.moosync.koel:01a1fced-ebca-719a-b304-867b76bf0b3f"
    assert songs[0].song.title == "Moosync Test Track"


def test_artist_songs(logged_in_entry: Moounit):
    ret = logged_in_entry.send_command(
        ExtensionCommand(
            requested_artist_songs=RequestedArtistSongsRequest(
                artist=Artist(artist_name="Test Artist")
            )
        )
    )
    assert ret.HasField("requested_artist_songs")
    songs = ret.requested_artist_songs.songs
    assert len(songs) == 1
    assert songs[0].song.id == "app.moosync.koel:01a1fced-ebca-719a-b304-867b76bf0b3f"
    assert songs[0].song.title == "Moosync Test Track"


def test_custom_request(logged_in_entry: Moounit):
    ret = logged_in_entry.send_command(
        ExtensionCommand(
            custom_request=CustomRequest(
                request_id="extension://app.moosync.koel/01a1fced-ebca-719a-b304-867b76bf0b3f"
            )
        )
    )
    assert ret.HasField("custom_request")
    assert ret.custom_request.redirect_url.startswith(
        "http://localhost/play/01a1fced-ebca-719a-b304-867b76bf0b3f?t="
    )


def test_playback_details_requested(logged_in_entry: Moounit):
    song_id = "01a1fced-ebca-719a-b304-867b76bf0b3f"
    logged_in_entry.expect_command(
        MainCommand(
            set_cache=pb.SetCacheRequest(
                key=f"http_localhost:playback_offline:{song_id}"
            )
        ),
        MainCommandResponse(set_cache=pb.SetCacheResponse(success=True)),
        times=1,
    )
    ret = logged_in_entry.send_command(
        ExtensionCommand(
            playback_details_requested=PlaybackDetailsRequestedRequest(
                song=Song(
                    song=InnerSong(
                        id=f"app.moosync.koel:{song_id}",
                        playback_url=PlaybackUrl(
                            url=f"extension://app.moosync.koel/{song_id}"
                        ),
                    )
                )
            )
        )
    )
    assert ret.HasField("playback_details_requested")
    assert ret.playback_details_requested.url.startswith(
        f"http://localhost/play/{song_id}?t="
    )


def test_search_cache_hit(entry: Moounit):
    cached_json = json.dumps(
        {
            "songs": [
                {
                    "song": {
                        "id": "koel:cached_koel_1",
                        "title": "Cached Koel Song",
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
        command=MainCommand(
            get_cache=GetCacheRequest(key="http_localhost_8000:search:ambient")
        ),
        response=MainCommandResponse(get_cache=GetCacheResponse(data=cached_json)),
    )

    ret = entry.send_command(
        ExtensionCommand(
            requested_search_result=RequestedSearchResultRequest(query="ambient")
        )
    )

    assert ret.HasField("requested_search_result")
    assert len(ret.requested_search_result.songs) == 1
    assert ret.requested_search_result.songs[0].song.title == "Cached Koel Song"


def _setup_koel_entry(moounit: Moounit, logged_in: bool):
    instance_val = Value(string_value="http://localhost") if logged_in else None
    user_val = Value(string_value="admin@koel.dev") if logged_in else None
    pass_val = Value(string_value="KoelIsCool") if logged_in else None

    moounit.replay_ignore(
        request=MainCommand(),
        ignore_fields=[
            "register_user_preference.prefs",
            "batch_http_request.requests.headers",
            "batch_http_request.requests.body",
        ],
    )
    moounit.replay_ignore(
        request=BatchHttpRequest(),
        ignore_fields=["headers", "body"],
    )
    moounit.expect_command(
        MainCommand(
            get_preference=pb.GetPreferenceRequest(
                data=pb.PreferenceData(key="koel_instance_url")
            )
        ),
        MainCommandResponse(
            get_preference=pb.GetPreferenceResponse(
                data=pb.PreferenceData(key="koel_instance_url", value=instance_val)
            )
        ),
        times=-1,
    )
    moounit.expect_command(
        MainCommand(
            get_preference=pb.GetPreferenceRequest(
                data=pb.PreferenceData(key="koel_username")
            )
        ),
        MainCommandResponse(
            get_preference=pb.GetPreferenceResponse(
                data=pb.PreferenceData(key="koel_username", value=user_val)
            )
        ),
        times=-1,
    )
    moounit.expect_command(
        MainCommand(
            get_secure=pb.GetSecureRequest(data=pb.PreferenceData(key="koel_password"))
        ),
        MainCommandResponse(
            get_secure=pb.GetSecureResponse(
                data=pb.PreferenceData(key="koel_password", value=pass_val)
            )
        ),
        times=-1,
    )
    if not logged_in:
        moounit.expect_command(
            MainCommand(
                get_preference=pb.GetPreferenceRequest(
                    data=pb.PreferenceData(key="koel_password")
                )
            ),
            MainCommandResponse(
                get_preference=pb.GetPreferenceResponse(
                    data=pb.PreferenceData(key="koel_password")
                )
            ),
            times=-1,
        )
    else:
        moounit.expect_command(
            MainCommand(
                batch_http_request=BatchHttpRequest(
                    requests=[
                        pb.HttpRequest(url="http://localhost/api/me", method="POST")
                    ]
                )
            ),
            MainCommandResponse(
                batch_http_request=pb.BatchHttpResponse(
                    responses=[
                        pb.HttpResult(
                            response=pb.HttpResponse(
                                status_code=200,
                                body=b'{"token":"dummy_koel_token"}',
                            )
                        )
                    ]
                )
            ),
            times=1,
        )
    moounit.expect_command(
        MainCommand(
            set_account=pb.SetAccountRequest(
                account=pb.ExtensionAccountDetail(id="koel")
            )
        ),
        MainCommandResponse(set_account=pb.SetAccountResponse(success=True)),
        times=-1,
    )
    moounit.expect_command(
        MainCommand(register_user_preference=pb.RegisterUserPreferenceRequest()),
        MainCommandResponse(
            register_user_preference=pb.RegisterUserPreferenceResponse()
        ),
        times=1,
    )
    moounit.call_entry()


def test_search_ignores_foreign_and_unsupported_urls(moounit: Moounit):
    _setup_koel_entry(moounit, logged_in=False)
    for query in [
        "https://open.spotify.com/track/4uLU6hMCjMI75M1A2tKUQC",
        "spotify:track:4uLU6hMCjMI75M1A2tKUQC",
        "https://www.youtube.com/watch?v=dQw4w9WgXcQ",
        "http://other.example.com/#/songs/123",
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


def test_search_koel_song_url_cache_miss(moounit: Moounit):
    _setup_koel_entry(moounit, logged_in=True)
    song_id = "01a1fced-ebca-719a-b304-867b76bf0b3f"
    url = f"http://localhost/#/songs/{song_id}"
    moounit.expect_command(
        MainCommand(
            get_cache=GetCacheRequest(key=f"http_localhost:search:{url.lower()}")
        ),
        MainCommandResponse(get_cache=GetCacheResponse()),
        times=1,
    )
    moounit.expect_command(
        MainCommand(
            batch_http_request=BatchHttpRequest(
                requests=[
                    pb.HttpRequest(
                        url=f"http://localhost/api/songs/{song_id}",
                        method="GET",
                    )
                ]
            )
        ),
        MainCommandResponse(
            batch_http_request=pb.BatchHttpResponse(
                responses=[
                    pb.HttpResult(
                        response=pb.HttpResponse(
                            status_code=200,
                            body=(
                                b'{"id":"01a1fced-ebca-719a-b304-867b76bf0b3f",'
                                b'"title":"Resolved Koel Song","length":180.0}'
                            ),
                        )
                    )
                ]
            )
        ),
        times=1,
    )
    moounit.replay_ignore(
        request=pb.SetCacheRequest(), ignore_fields=["data", "ttl_seconds"]
    )
    moounit.expect_command(
        MainCommand(
            set_cache=pb.SetCacheRequest(key=f"http_localhost:search:{url.lower()}")
        ),
        MainCommandResponse(set_cache=pb.SetCacheResponse(success=True)),
        times=1,
    )
    ret = moounit.send_command(
        ExtensionCommand(
            requested_search_result=RequestedSearchResultRequest(query=url)
        )
    )
    assert len(ret.requested_search_result.songs) == 1
    assert ret.requested_search_result.songs[0].song.title == "Resolved Koel Song"
    assert ret.requested_search_result.songs[0].song.id == f"app.moosync.koel:{song_id}"


def _make_koel_song_json(idx: int) -> dict:
    return {
        "id": f"song-{idx}",
        "title": f"Koel Track {idx}",
        "album_id": "alb-1",
        "album_name": "Koel Album",
        "artist_id": "art-1",
        "artist_name": "Koel Artist",
        "length": 180.0,
    }


def _mock_koel_get(moounit: Moounit, path: str, body_obj):
    moounit.expect_command(
        MainCommand(
            batch_http_request=BatchHttpRequest(
                requests=[pb.HttpRequest(url=f"http://localhost/{path}", method="GET")]
            )
        ),
        MainCommandResponse(
            batch_http_request=pb.BatchHttpResponse(
                responses=[
                    pb.HttpResult(
                        response=pb.HttpResponse(
                            status_code=200,
                            body=json.dumps(body_obj).encode("utf-8"),
                        )
                    )
                ]
            )
        ),
        times=1,
    )


def _mock_koel_cache_miss_and_set(moounit: Moounit, key: str):
    moounit.expect_command(
        MainCommand(get_cache=GetCacheRequest(key=key)),
        MainCommandResponse(get_cache=GetCacheResponse()),
        times=1,
    )
    moounit.expect_command(
        MainCommand(set_cache=pb.SetCacheRequest(key=key)),
        MainCommandResponse(set_cache=pb.SetCacheResponse(success=True)),
        times=1,
    )


def test_playlist_songs_flat_pagination(moounit: Moounit):
    _setup_koel_entry(moounit, logged_in=True)
    moounit.replay_ignore(
        request=pb.SetCacheRequest(), ignore_fields=["data", "ttl_seconds"]
    )
    playlist_id = "pl-big-1"
    _mock_koel_cache_miss_and_set(
        moounit, f"http_localhost:playlist_songs:{playlist_id}:"
    )
    _mock_koel_cache_miss_and_set(
        moounit, f"http_localhost:playlist_songs:{playlist_id}:offset:100"
    )
    _mock_koel_get(
        moounit,
        f"api/playlists/{playlist_id}/songs",
        [_make_koel_song_json(i) for i in range(105)],
    )

    page1 = moounit.send_command(
        ExtensionCommand(
            requested_playlist_songs=RequestedPlaylistSongsRequest(id=playlist_id)
        )
    ).requested_playlist_songs
    assert len(page1.songs) == 100
    assert page1.songs[0].song.id == "app.moosync.koel:song-0"
    assert page1.songs[99].song.id == "app.moosync.koel:song-99"
    assert page1.next_page_token == "offset:100"

    page2 = moounit.send_command(
        ExtensionCommand(
            requested_playlist_songs=RequestedPlaylistSongsRequest(
                id=playlist_id, page_token=page1.next_page_token
            )
        )
    ).requested_playlist_songs
    assert len(page2.songs) == 5
    assert page2.songs[0].song.id == "app.moosync.koel:song-100"
    assert page2.next_page_token == ""


def test_album_songs_flat_single_page_stops(moounit: Moounit):
    _setup_koel_entry(moounit, logged_in=True)
    moounit.replay_ignore(
        request=pb.SetCacheRequest(), ignore_fields=["data", "ttl_seconds"]
    )
    album_id = "alb-flat-1"
    _mock_koel_cache_miss_and_set(moounit, f"http_localhost:album_songs:{album_id}:")
    _mock_koel_get(
        moounit,
        f"api/albums/{album_id}/songs?page=1",
        [_make_koel_song_json(0), _make_koel_song_json(1)],
    )

    resp = moounit.send_command(
        ExtensionCommand(
            requested_album_songs=RequestedAlbumSongsRequest(
                album=Album(album_id=f"app.moosync.koel:{album_id}")
            )
        )
    ).requested_album_songs
    assert len(resp.songs) == 2
    assert resp.next_page_token == ""


def test_artist_songs_paginated_envelope(moounit: Moounit):
    _setup_koel_entry(moounit, logged_in=True)
    moounit.replay_ignore(
        request=pb.SetCacheRequest(), ignore_fields=["data", "ttl_seconds"]
    )
    artist_id = "art-paged-1"
    _mock_koel_cache_miss_and_set(moounit, f"http_localhost:artist_songs:{artist_id}:")
    _mock_koel_cache_miss_and_set(
        moounit, f"http_localhost:artist_songs:{artist_id}:page:2"
    )
    _mock_koel_get(
        moounit,
        f"api/artists/{artist_id}/songs?page=1",
        {
            "data": [_make_koel_song_json(0), _make_koel_song_json(1)],
            "meta": {"current_page": 1, "last_page": 2},
        },
    )
    _mock_koel_get(
        moounit,
        f"api/artists/{artist_id}/songs?page=2",
        {
            "data": [_make_koel_song_json(2)],
            "meta": {"current_page": 2, "last_page": 2},
        },
    )

    page1 = moounit.send_command(
        ExtensionCommand(
            requested_artist_songs=RequestedArtistSongsRequest(
                artist=Artist(artist_id=f"app.moosync.koel:{artist_id}")
            )
        )
    ).requested_artist_songs
    assert len(page1.songs) == 2
    assert page1.next_page_token == "page:2"

    page2 = moounit.send_command(
        ExtensionCommand(
            requested_artist_songs=RequestedArtistSongsRequest(
                artist=Artist(artist_id=f"app.moosync.koel:{artist_id}"),
                page_token=page1.next_page_token,
            )
        )
    ).requested_artist_songs
    assert len(page2.songs) == 1
    assert page2.songs[0].song.id == "app.moosync.koel:song-2"
    assert page2.next_page_token == ""


def test_all_songs_respects_meta_last_page(moounit: Moounit):
    _setup_koel_entry(moounit, logged_in=True)
    moounit.replay_ignore(
        request=pb.SetCacheRequest(), ignore_fields=["data", "ttl_seconds"]
    )
    _mock_koel_cache_miss_and_set(moounit, "http_localhost:playlist_songs:all_songs:")
    _mock_koel_get(
        moounit,
        "api/songs?page=1",
        {
            "data": [_make_koel_song_json(0)],
            "meta": {"current_page": 1, "last_page": 1},
        },
    )

    resp = moounit.send_command(
        ExtensionCommand(
            requested_playlist_songs=RequestedPlaylistSongsRequest(id="all_songs")
        )
    ).requested_playlist_songs
    assert len(resp.songs) == 1
    assert resp.next_page_token == ""


def test_playback_details_offline_uses_cached_stream_and_sets_cache_key(
    moounit: Moounit,
):
    song_id = "offline-koel-123"
    _setup_koel_entry(moounit, logged_in=False)
    cached_json = json.dumps(
        {
            "url": f"http://localhost/play/{song_id}?t=saved-tok",
            "cache_key": f"koel:{song_id}",
        }
    ).encode("utf-8")
    moounit.expect_command(
        MainCommand(get_network_status=pb.GetNetworkStatusRequest()),
        MainCommandResponse(
            get_network_status=pb.GetNetworkStatusResponse(is_online=False)
        ),
        times=1,
    )
    moounit.expect_command(
        MainCommand(
            get_cache=GetCacheRequest(
                key=f"http_localhost_8000:playback_offline:{song_id}"
            )
        ),
        MainCommandResponse(get_cache=GetCacheResponse(data=cached_json)),
        times=1,
    )

    resp = moounit.send_command(
        ExtensionCommand(
            playback_details_requested=PlaybackDetailsRequestedRequest(
                song=Song(
                    song=InnerSong(
                        id=f"app.moosync.koel:{song_id}",
                        extension="app.moosync.koel",
                        playback_url=PlaybackUrl(
                            url=f"extension://app.moosync.koel/{song_id}"
                        ),
                    )
                )
            )
        )
    ).playback_details_requested
    assert resp.url == f"http://localhost/play/{song_id}?t=saved-tok"
    assert resp.cache_key == f"koel:{song_id}"


def test_scrobble_calls_play_and_204_scrobble_and_ignores_foreign(moounit: Moounit):
    _setup_koel_entry(moounit, logged_in=True)

    foreign_ret = moounit.send_command(
        ExtensionCommand(
            scrobble=ScrobbleRequest(
                song=Song(
                    song=InnerSong(
                        id="app.moosync.spotify:track1",
                        extension="app.moosync.spotify",
                        title="Foreign Song",
                    )
                )
            )
        )
    )
    assert foreign_ret.HasField("scrobble")

    song_id = "koel-track-42"
    moounit.expect_command(
        MainCommand(system_time=pb.SystemTimeRequest()),
        MainCommandResponse(system_time=pb.SystemTimeResponse(timestamp=1700001234)),
        times=2,
    )
    moounit.expect_command(
        MainCommand(
            batch_http_request=BatchHttpRequest(
                requests=[
                    pb.HttpRequest(
                        url="http://localhost/api/interaction/play", method="POST"
                    )
                ]
            )
        ),
        MainCommandResponse(
            batch_http_request=pb.BatchHttpResponse(
                responses=[
                    pb.HttpResult(
                        response=pb.HttpResponse(
                            status_code=200,
                            body=b'{"id":1,"play_count":3}',
                        )
                    )
                ]
            )
        ),
        times=2,
    )
    moounit.expect_command(
        MainCommand(
            batch_http_request=BatchHttpRequest(
                requests=[
                    pb.HttpRequest(
                        url=f"http://localhost/api/{song_id}/scrobble", method="POST"
                    )
                ]
            )
        ),
        MainCommandResponse(
            batch_http_request=pb.BatchHttpResponse(
                responses=[
                    pb.HttpResult(response=pb.HttpResponse(status_code=204, body=b""))
                ]
            )
        ),
        times=1,
    )

    ret = moounit.send_command(
        ExtensionCommand(
            scrobble=ScrobbleRequest(
                song=Song(
                    song=InnerSong(
                        id=f"app.moosync.koel:{song_id}",
                        extension="app.moosync.koel",
                        playback_url=PlaybackUrl(
                            url=f"extension://app.moosync.koel/{song_id}"
                        ),
                    )
                )
            )
        )
    )
    assert ret.HasField("scrobble")

    moounit.expect_command(
        MainCommand(
            batch_http_request=BatchHttpRequest(
                requests=[
                    pb.HttpRequest(
                        url=f"http://localhost/api/{song_id}/scrobble", method="POST"
                    )
                ]
            )
        ),
        MainCommandResponse(
            batch_http_request=pb.BatchHttpResponse(
                responses=[
                    pb.HttpResult(
                        response=pb.HttpResponse(
                            status_code=500, body=b'{"error":"lastfm disabled"}'
                        )
                    )
                ]
            )
        ),
        times=1,
    )
    ret_best_effort = moounit.send_command(
        ExtensionCommand(
            scrobble=ScrobbleRequest(
                song=Song(
                    song=InnerSong(
                        id=f"app.moosync.koel:{song_id}",
                        extension="app.moosync.koel",
                    )
                )
            )
        )
    )
    assert ret_best_effort.HasField("scrobble")


def test_recommendations_explore_overview_and_cache(moounit: Moounit):
    _setup_koel_entry(moounit, logged_in=True)
    moounit.replay_ignore(request=pb.SetCacheRequest(), ignore_fields=["data"])
    moounit.expect_command(
        MainCommand(get_cache=GetCacheRequest(key="http_localhost:explore")),
        MainCommandResponse(get_cache=GetCacheResponse()),
        times=1,
    )
    moounit.expect_command(
        MainCommand(
            get_analytics=pb.GetAnalyticsRequest(
                options=AnalyticsQueryOptions(
                    limit=15,
                    sort_by=AnalyticsSortBy.AFFINITY,
                    extension="app.moosync.koel",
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
    seed_song = Song(
        song=InnerSong(id="spotify:track:seed1", title="Seed Song"),
        artists=[Artist(artist_name="Synth Artist")],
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
                        song_id="spotify:track:seed1",
                        play_count=4,
                        skip_count=0,
                        song=seed_song,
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
    _mock_koel_get(
        moounit,
        "api/search?q=Synth%20Artist",
        {
            "songs": [
                {
                    "id": "k-search-1",
                    "title": "Matched Synth",
                    "artist_id": "art-synth",
                    "artist_name": "Synth Artist",
                    "album_id": "alb-synth",
                    "album_name": "Synth Album",
                    "length": 200.0,
                }
            ],
            "artists": [{"id": "art-synth", "name": "Synth Artist"}],
            "albums": [],
        },
    )
    _mock_koel_get(
        moounit,
        "api/artists/art-synth/songs?page=1",
        [
            {
                "id": "k-artist-1",
                "title": "Artist Deep Cut",
                "artist_id": "art-synth",
                "artist_name": "Synth Artist",
                "album_id": "alb-synth",
                "album_name": "Synth Album",
                "length": 210.0,
            }
        ],
    )
    _mock_koel_get(
        moounit,
        "api/overview",
        {
            "most_played_songs": [
                {
                    "id": "k-over-1",
                    "title": "Overview Favorite",
                    "artist_id": "art-other",
                    "artist_name": "Other Artist",
                    "album_id": "alb-other",
                    "album_name": "Other Album",
                    "length": 190.0,
                }
            ]
        },
    )
    moounit.expect_command(
        MainCommand(
            set_cache=pb.SetCacheRequest(
                key="http_localhost:explore",
                ttl_seconds=3600,
            )
        ),
        MainCommandResponse(set_cache=pb.SetCacheResponse(success=True)),
        times=1,
    )

    ret = moounit.send_command(
        ExtensionCommand(
            requested_recommendations=RequestedRecommendationsRequest(
                context=pb.RecommendationContext.RECOMMENDATION_CONTEXT_EXPLORE,
                limit=3,
            )
        )
    )
    songs = ret.requested_recommendations.songs
    assert [s.song.title for s in songs] == [
        "Matched Synth",
        "Artist Deep Cut",
        "Overview Favorite",
    ]
    assert songs[0].artists[0].artist_name == "Synth Artist"
    assert songs[0].album.album_name == "Synth Album"

    cached_json = json.dumps(
        {
            "songs": [
                {
                    "song": {"id": "k-search-1", "title": "Matched Synth", "type": 1},
                    "artists": [
                        {"artist_name": "Synth Artist", "artist_song_count": 0.0}
                    ],
                    "genre": [],
                },
                {
                    "song": {"id": "k-artist-1", "title": "Artist Deep Cut", "type": 1},
                    "artists": [
                        {"artist_name": "Synth Artist", "artist_song_count": 0.0}
                    ],
                    "genre": [],
                },
                {
                    "song": {"id": "k-over-1", "title": "Overview Favorite", "type": 1},
                    "artists": [
                        {"artist_name": "Other Artist", "artist_song_count": 0.0}
                    ],
                    "genre": [],
                },
            ]
        }
    ).encode("utf-8")
    moounit.expect_command(
        MainCommand(get_cache=GetCacheRequest(key="http_localhost:explore")),
        MainCommandResponse(get_cache=GetCacheResponse(data=cached_json)),
        times=1,
    )
    filtered = moounit.send_command(
        ExtensionCommand(
            requested_recommendations=RequestedRecommendationsRequest(
                context=pb.RecommendationContext.RECOMMENDATION_CONTEXT_EXPLORE,
                exclude_song_ids=["app.moosync.koel:k-search-1"],
                exclude_titles_artists=["artist   deep cut|synth artist"],
                limit=1,
            )
        )
    ).requested_recommendations
    assert [s.song.title for s in filtered.songs] == ["Overview Favorite"]


def test_recommendations_autoplay_falls_back_to_songs_page_on_v5(moounit: Moounit):
    _setup_koel_entry(moounit, logged_in=True)
    moounit.replay_ignore(request=pb.SetCacheRequest(), ignore_fields=["data"])
    _mock_koel_get(
        moounit,
        "api/search?q=Unknown%20Seed",
        {"songs": [], "artists": [], "albums": []},
    )
    moounit.expect_command(
        MainCommand(
            batch_http_request=BatchHttpRequest(
                requests=[
                    pb.HttpRequest(url="http://localhost/api/overview", method="GET")
                ]
            )
        ),
        MainCommandResponse(
            batch_http_request=pb.BatchHttpResponse(
                responses=[
                    pb.HttpResult(response=pb.HttpResponse(status_code=404, body=b"{}"))
                ]
            )
        ),
        times=1,
    )
    _mock_koel_get(
        moounit,
        "api/songs?page=1",
        {
            "data": [_make_koel_song_json(0), _make_koel_song_json(1)],
            "meta": {"current_page": 1, "last_page": 1},
        },
    )
    moounit.expect_command(
        MainCommand(
            set_cache=pb.SetCacheRequest(
                key="http_localhost:history:app.moosync.koel:seed-v5",
                ttl_seconds=1800,
            )
        ),
        MainCommandResponse(set_cache=pb.SetCacheResponse(success=True)),
        times=1,
    )

    ret = moounit.send_command(
        ExtensionCommand(
            requested_recommendations=RequestedRecommendationsRequest(
                context=pb.RecommendationContext.RECOMMENDATION_CONTEXT_AUTOPLAY,
                related_songs=[
                    Song(
                        song=InnerSong(
                            id="app.moosync.koel:seed-v5",
                            title="Unknown Seed",
                        )
                    )
                ],
                refresh=True,
                limit=5,
            )
        )
    )
    assert [s.song.title for s in ret.requested_recommendations.songs] == [
        "Koel Track 0",
        "Koel Track 1",
    ]


def test_scrobble_handles_resolved_http_playback_url(moounit: Moounit):
    _setup_koel_entry(moounit, logged_in=True)
    song_id = "koel-resolved-99"
    moounit.expect_command(
        MainCommand(system_time=pb.SystemTimeRequest()),
        MainCommandResponse(system_time=pb.SystemTimeResponse(timestamp=1700005678)),
        times=1,
    )
    moounit.expect_command(
        MainCommand(
            batch_http_request=BatchHttpRequest(
                requests=[
                    pb.HttpRequest(
                        url="http://localhost/api/interaction/play", method="POST"
                    )
                ]
            )
        ),
        MainCommandResponse(
            batch_http_request=pb.BatchHttpResponse(
                responses=[
                    pb.HttpResult(
                        response=pb.HttpResponse(
                            status_code=200, body=b'{"id":2,"play_count":1}'
                        )
                    )
                ]
            )
        ),
        times=1,
    )
    moounit.expect_command(
        MainCommand(
            batch_http_request=BatchHttpRequest(
                requests=[
                    pb.HttpRequest(
                        url=f"http://localhost/api/{song_id}/scrobble", method="POST"
                    )
                ]
            )
        ),
        MainCommandResponse(
            batch_http_request=pb.BatchHttpResponse(
                responses=[
                    pb.HttpResult(response=pb.HttpResponse(status_code=204, body=b""))
                ]
            )
        ),
        times=1,
    )

    ret = moounit.send_command(
        ExtensionCommand(
            scrobble=ScrobbleRequest(
                song=Song(
                    song=InnerSong(
                        id=f"app.moosync.koel:{song_id}",
                        extension="app.moosync.koel",
                        playback_url=PlaybackUrl(
                            url=f"http://localhost/play/{song_id}?t=tok"
                        ),
                    )
                )
            )
        )
    )
    assert ret.HasField("scrobble")


def test_recommendations_interleaves_seeds_and_tolerates_mixed_overview(
    moounit: Moounit,
):
    _setup_koel_entry(moounit, logged_in=True)
    moounit.replay_ignore(request=pb.SetCacheRequest(), ignore_fields=["data"])
    _mock_koel_get(
        moounit,
        "api/search?q=Artist%20One",
        {
            "songs": [
                {
                    "id": "a1-1",
                    "title": "A1 Track 1",
                    "artist_id": "art-1",
                    "artist_name": "Artist One",
                    "length": 180.0,
                },
                {
                    "id": "a1-2",
                    "title": "A1 Track 2",
                    "artist_id": "art-1",
                    "artist_name": "Artist One",
                    "length": 180.0,
                },
            ],
            "artists": [],
            "albums": [],
        },
    )
    _mock_koel_get(
        moounit,
        "api/search?q=Artist%20Two",
        {
            "songs": [
                {
                    "id": "a2-1",
                    "title": "A2 Track 1",
                    "artist_id": "art-2",
                    "artist_name": "Artist Two",
                    "length": 180.0,
                }
            ],
            "artists": [],
            "albums": [],
        },
    )
    _mock_koel_get(
        moounit,
        "api/overview",
        {
            "most_played_songs": [
                {
                    "id": "ov-1",
                    "title": "Overview Mixed Hit",
                    "artist_id": "art-3",
                    "artist_name": "Artist Three",
                    "length": 195.0,
                }
            ],
            "recently_played": ["raw-id-only-1", "raw-id-only-2"],
            "recently_added_songs": None,
        },
    )
    moounit.expect_command(
        MainCommand(
            set_cache=pb.SetCacheRequest(
                key="http_localhost:history:Seed One,Seed Two",
                ttl_seconds=1800,
            )
        ),
        MainCommandResponse(set_cache=pb.SetCacheResponse(success=True)),
        times=1,
    )

    ret = moounit.send_command(
        ExtensionCommand(
            requested_recommendations=RequestedRecommendationsRequest(
                context=pb.RecommendationContext.RECOMMENDATION_CONTEXT_AUTOPLAY,
                related_songs=[
                    Song(
                        song=InnerSong(id="", title="Seed One"),
                        artists=[Artist(artist_name="Artist One")],
                    ),
                    Song(
                        song=InnerSong(id="", title="Seed Two"),
                        artists=[Artist(artist_name="Artist Two")],
                    ),
                ],
                refresh=True,
                limit=4,
            )
        )
    )
    assert [s.song.title for s in ret.requested_recommendations.songs] == [
        "A1 Track 1",
        "A2 Track 1",
        "A1 Track 2",
        "Overview Mixed Hit",
    ]
