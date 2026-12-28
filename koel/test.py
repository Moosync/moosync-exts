# pylint: disable=no-member,unused-import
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
    RequestedSearchResultRequest,
)
from core.types.protos.preferences_pb2 import PreferenceItem, PreferenceType
from core.types.protos.songs_pb2 import (
    Album,
    Artist,
    InnerSong,
    PlaybackUrl,
    SearchResult,
    Song,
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

    assert len(scopes) == 7
    expected_scopes = sorted(
        [
            pb.ExtensionProviderScope.SEARCH,
            pb.ExtensionProviderScope.PLAYLIST_SONGS,
            pb.ExtensionProviderScope.ARTIST_SONGS,
            pb.ExtensionProviderScope.ALBUM_SONGS,
            pb.ExtensionProviderScope.ACCOUNTS,
            pb.ExtensionProviderScope.PLAYLISTS,
            pb.ExtensionProviderScope.PLAYBACK_DETAILS,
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
                key=f"playback_offline:{song_id}",
                ttl_seconds=(1 << 64) - 1,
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
    cached_search = SearchResult(
        songs=[
            Song(
                song=InnerSong(
                    id="koel:cached_koel_1",
                    title="Cached Koel Song",
                )
            )
        ]
    )
    entry.expect_command(
        command=MainCommand(get_cache=GetCacheRequest(key="search:ambient")),
        response=MainCommandResponse(
            get_cache=GetCacheResponse(data=cached_search.SerializeToString())
        ),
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
        MainCommand(get_cache=GetCacheRequest(key=f"search:{url.lower()}")),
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
        MainCommand(set_cache=pb.SetCacheRequest(key=f"search:{url.lower()}")),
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
    _mock_koel_cache_miss_and_set(moounit, f"playlist_songs:{playlist_id}:")
    _mock_koel_cache_miss_and_set(moounit, f"playlist_songs:{playlist_id}:offset:100")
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
    _mock_koel_cache_miss_and_set(moounit, f"album_songs:{album_id}:")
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
    _mock_koel_cache_miss_and_set(moounit, f"artist_songs:{artist_id}:")
    _mock_koel_cache_miss_and_set(moounit, f"artist_songs:{artist_id}:page:2")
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
    _mock_koel_cache_miss_and_set(moounit, "playlist_songs:all_songs:")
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
        MainCommand(get_cache=GetCacheRequest(key=f"playback_offline:{song_id}")),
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
