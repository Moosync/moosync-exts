# pylint: disable=no-member,unused-import,too-many-lines
import json

import core.types.protos.extensions_pb2 as pb
from core.types.protos.extensions_pb2 import (
    BatchHttpRequest,
    ContextMenuActionRequest,
    CustomRequest,
    ExtensionCommand,
    ExtensionProviderScope,
    GetCacheRequest,
    GetCacheResponse,
    MainCommand,
    MainCommandResponse,
    PerformAccountLoginRequest,
    PlaybackDetailsRequestedRequest,
    PreferenceArgs,
    PreferenceChangedRequest,
    RequestedAlbumSongsRequest,
    RequestedArtistSongsRequest,
    RequestedCoverArtRequest,
    RequestedLyricsRequest,
    RequestedPlaylistContextMenuRequest,
    RequestedPlaylistSongsRequest,
    RequestedPlaylistsRequest,
    RequestedRecommendationsRequest,
    RequestedSearchResultRequest,
    RequestedSearchResultResponse,
    RequestedSongContextMenuRequest,
    RequestedSongFromIdRequest,
    ScrobbleRequest,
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
from google.protobuf.duration_pb2 import Duration
from google.protobuf.struct_pb2 import Value
from moounit import Moounit
import pytest

PKG = "app.moosync.subsonic"
SERVER_URL = "http://127.0.0.1:45333"
USERNAME = "moosync"
PASSWORD = "testpass123"

SONG_1_ID = "7KKisVbBbaIDzdVUlCQXYP"
SONG_2_ID = "3JQ1XRZ55f2EWaH8gCC4NC"
SONG_3_ID = "7dKK1CHObu7JQyeoTZOrKY"
ARTIST_1_ID = "4kqFOAfzcbEE22Bin8jHjV"
ARTIST_2_ID = "4HvydeVrfUBgYbKsqW10BJ"
ALBUM_1_ID = "0vJpY8QHqAkBN93njGsL6H"
ALBUM_2_ID = "0YDF23KviutcvkSB9FHs5c"
PLAYLIST_ID = "0HiTfB1OCaZnOZJwvXNkxR"

VOLATILE_PARAM_REGEX = r"(?<=[?&])(s|t|time)=[^&]*"


def _register_ignore_rules(moounit: Moounit):
    moounit.replay_ignore(
        request=MainCommand(),
        ignore_fields=["batch_http_request.requests.url"],
        regex=VOLATILE_PARAM_REGEX,
    )
    moounit.replay_ignore(
        request=BatchHttpRequest(),
        ignore_fields=["url"],
        regex=VOLATILE_PARAM_REGEX,
    )
    moounit.replay_ignore(
        request=MainCommand(),
        ignore_fields=["register_user_preference"],
    )
    moounit.replay_ignore(
        request=MainCommand(),
        ignore_fields=["set_account"],
    )
    moounit.replay_ignore(
        request=pb.SetCacheRequest(),
        ignore_fields=["data"],
    )


def _expect_pref(
    moounit: Moounit, key: str, value: str | bool | None, secure: bool = False
):
    if value is None:
        data = pb.PreferenceData(key=key)
    elif isinstance(value, bool):
        data = pb.PreferenceData(key=key, value=Value(bool_value=value))
    else:
        data = pb.PreferenceData(key=key, value=Value(string_value=value))

    if secure:
        moounit.expect_command(
            MainCommand(
                get_secure=pb.GetSecureRequest(data=pb.PreferenceData(key=key))
            ),
            MainCommandResponse(get_secure=pb.GetSecureResponse(data=data)),
            times=-1,
        )
    else:
        moounit.expect_command(
            MainCommand(
                get_preference=pb.GetPreferenceRequest(data=pb.PreferenceData(key=key))
            ),
            MainCommandResponse(get_preference=pb.GetPreferenceResponse(data=data)),
            times=-1,
        )


def _expect_defaults(moounit: Moounit, configured: bool):
    _expect_pref(moounit, "subsonic_server_url", SERVER_URL if configured else None)
    _expect_pref(moounit, "subsonic_api_key", None, secure=True)
    _expect_pref(moounit, "subsonic_api_key", None, secure=False)
    _expect_pref(moounit, "subsonic_username", USERNAME if configured else None)
    _expect_pref(
        moounit, "subsonic_password", PASSWORD if configured else None, secure=True
    )
    _expect_pref(moounit, "subsonic_password", None, secure=False)
    _expect_pref(moounit, "subsonic_legacy_auth", False)
    _expect_pref(moounit, "subsonic_transcode_format", "raw")
    _expect_pref(moounit, "subsonic_max_bitrate", "0")
    _expect_pref(moounit, "subsonic_scrobble_enabled", True)
    _expect_pref(moounit, "subsonic_show_virtual_playlists", True)


def _subsonic_song(
    raw_id: str, title: str = "", artist: str = "", duration_secs: int = 0
) -> Song:
    return Song(
        song=InnerSong(
            id=f"{PKG}:{raw_id}",
            title=title,
            duration=Duration(seconds=duration_secs) if duration_secs > 0 else None,
            extension=PKG,
            playback_url=PlaybackUrl(url=f"extension://{PKG}/{raw_id}"),
        ),
        artists=[Artist(artist_name=artist)] if artist else [],
    )


@pytest.fixture
def entry(moounit: Moounit):
    _register_ignore_rules(moounit)
    _expect_defaults(moounit, configured=False)
    moounit.call_entry()
    return moounit


@pytest.fixture
def logged_in_entry(moounit: Moounit):
    _register_ignore_rules(moounit)
    _expect_defaults(moounit, configured=True)
    moounit.call_entry()
    return moounit


def test_get_provider_scopes(entry: Moounit):
    scopes = sorted(s.scope for s in entry.manifest.scopes)
    expected = sorted(
        [
            ExtensionProviderScope.ACCOUNTS,
            ExtensionProviderScope.SEARCH,
            ExtensionProviderScope.PLAYLISTS,
            ExtensionProviderScope.PLAYLIST_SONGS,
            ExtensionProviderScope.ARTIST_SONGS,
            ExtensionProviderScope.ALBUM_SONGS,
            ExtensionProviderScope.RECOMMENDATIONS,
            ExtensionProviderScope.PLAYBACK_DETAILS,
            ExtensionProviderScope.COVER_ART,
            ExtensionProviderScope.LYRICS,
            ExtensionProviderScope.SCROBBLE,
            ExtensionProviderScope.PLAYER_DATA_EVENTS,
            ExtensionProviderScope.SONG_CONTEXT_MENU,
            ExtensionProviderScope.PLAYLIST_CONTEXT_MENU,
            ExtensionProviderScope.ANALYTICS,
        ]
    )
    assert scopes == expected
    assert all(s.justification for s in entry.manifest.scopes)


def test_login_and_logout(logged_in_entry: Moounit):
    login_ret = logged_in_entry.send_command(
        ExtensionCommand(
            perform_account_login=PerformAccountLoginRequest(
                account_id="subsonic", login_status=True
            )
        )
    )
    assert login_ret.HasField("perform_account_login")
    assert (
        login_ret.perform_account_login.extra_content == ""
        or not login_ret.perform_account_login.HasField("extra_content")
    )

    logout_ret = logged_in_entry.send_command(
        ExtensionCommand(
            perform_account_login=PerformAccountLoginRequest(
                account_id="subsonic", login_status=False
            )
        )
    )
    assert logout_ret.HasField("perform_account_login")


def test_preference_changed_reconnect(logged_in_entry: Moounit):
    ret = logged_in_entry.send_command(
        ExtensionCommand(
            preference_changed=PreferenceChangedRequest(
                preference=PreferenceArgs(key="subsonic_server_url")
            )
        )
    )
    assert ret.HasField("preference_changed")


def test_search(logged_in_entry: Moounit):
    ret = logged_in_entry.send_command(
        ExtensionCommand(
            requested_search_result=RequestedSearchResultRequest(query="Subsonic")
        )
    )
    assert ret.HasField("requested_search_result")
    res = ret.requested_search_result
    assert len(res.songs) == 1
    assert res.songs[0].song.id == f"{PKG}:{SONG_1_ID}"
    assert res.songs[0].song.title == "Subsonic Sunrise"
    assert res.songs[0].song.duration.seconds == 10
    assert res.songs[0].artists[0].artist_name == "Test Artist"
    assert res.songs[0].album.album_name == "Test Album"
    assert "getCoverArt" in res.songs[0].song.song_cover_path_high


def test_search_matches_playlist(logged_in_entry: Moounit):
    ret = logged_in_entry.send_command(
        ExtensionCommand(
            requested_search_result=RequestedSearchResultRequest(query="Moosync Test")
        )
    )
    assert ret.HasField("requested_search_result")
    playlists = ret.requested_search_result.playlists
    assert len(playlists) == 1
    assert playlists[0].playlist_id == f"{PKG}:{PLAYLIST_ID}"
    assert playlists[0].playlist_name == "Moosync Test Playlist"


def test_requested_playlists(logged_in_entry: Moounit):
    ret = logged_in_entry.send_command(
        ExtensionCommand(requested_playlists=RequestedPlaylistsRequest(refresh=True))
    )
    assert ret.HasField("requested_playlists")
    playlists = ret.requested_playlists.playlists
    ids = [p.playlist_id for p in playlists]
    assert f"{PKG}:__virtual__:all_songs" in ids
    assert f"{PKG}:__virtual__:starred" in ids
    assert f"{PKG}:__virtual__:newest" in ids
    assert f"{PKG}:__virtual__:frequent" in ids
    assert f"{PKG}:__virtual__:recent" in ids
    assert f"{PKG}:__virtual__:highest" in ids
    assert f"{PKG}:__virtual__:random" in ids
    assert f"{PKG}:{PLAYLIST_ID}" in ids


def test_playlist_songs(logged_in_entry: Moounit):
    ret = logged_in_entry.send_command(
        ExtensionCommand(
            requested_playlist_songs=RequestedPlaylistSongsRequest(
                id=f"{PKG}:{PLAYLIST_ID}", refresh=True
            )
        )
    )
    assert ret.HasField("requested_playlist_songs")
    songs = ret.requested_playlist_songs.songs
    assert len(songs) == 2
    assert songs[0].song.id == f"{PKG}:{SONG_1_ID}"
    assert songs[0].song.title == "Subsonic Sunrise"
    assert songs[1].song.id == f"{PKG}:{SONG_2_ID}"
    assert songs[1].song.title == "Midnight Signal"


def test_virtual_all_songs(logged_in_entry: Moounit):
    ret = logged_in_entry.send_command(
        ExtensionCommand(
            requested_playlist_songs=RequestedPlaylistSongsRequest(
                id=f"{PKG}:__virtual__:all_songs", refresh=True
            )
        )
    )
    assert ret.HasField("requested_playlist_songs")
    titles = sorted(s.song.title for s in ret.requested_playlist_songs.songs)
    assert titles == ["Echo Harbor", "Midnight Signal", "Subsonic Sunrise"]


def test_virtual_starred_songs(logged_in_entry: Moounit):
    ret = logged_in_entry.send_command(
        ExtensionCommand(
            requested_playlist_songs=RequestedPlaylistSongsRequest(
                id=f"{PKG}:__virtual__:starred", refresh=True
            )
        )
    )
    assert ret.HasField("requested_playlist_songs")
    songs = ret.requested_playlist_songs.songs
    assert len(songs) == 1
    assert songs[0].song.id == f"{PKG}:{SONG_1_ID}"


def test_album_songs_by_id(logged_in_entry: Moounit):
    ret = logged_in_entry.send_command(
        ExtensionCommand(
            requested_album_songs=RequestedAlbumSongsRequest(
                album=Album(album_id=f"{PKG}:{ALBUM_1_ID}", extension=PKG)
            )
        )
    )
    assert ret.HasField("requested_album_songs")
    songs = ret.requested_album_songs.songs
    assert len(songs) == 2
    assert [s.song.title for s in songs] == ["Subsonic Sunrise", "Midnight Signal"]


def test_album_songs_by_name(logged_in_entry: Moounit):
    ret = logged_in_entry.send_command(
        ExtensionCommand(
            requested_album_songs=RequestedAlbumSongsRequest(
                album=Album(album_name="Second Album", album_artist="Second Artist")
            )
        )
    )
    assert ret.HasField("requested_album_songs")
    songs = ret.requested_album_songs.songs
    assert len(songs) == 1
    assert songs[0].song.id == f"{PKG}:{SONG_3_ID}"
    assert songs[0].song.title == "Echo Harbor"


def test_artist_songs_by_id(logged_in_entry: Moounit):
    ret = logged_in_entry.send_command(
        ExtensionCommand(
            requested_artist_songs=RequestedArtistSongsRequest(
                artist=Artist(artist_id=f"{PKG}:{ARTIST_1_ID}", extension=PKG)
            )
        )
    )
    assert ret.HasField("requested_artist_songs")
    songs = ret.requested_artist_songs.songs
    assert [s.song.title for s in songs] == ["Subsonic Sunrise", "Midnight Signal"]


def test_artist_songs_by_name(logged_in_entry: Moounit):
    ret = logged_in_entry.send_command(
        ExtensionCommand(
            requested_artist_songs=RequestedArtistSongsRequest(
                artist=Artist(artist_name="Second Artist")
            )
        )
    )
    assert ret.HasField("requested_artist_songs")
    songs = ret.requested_artist_songs.songs
    assert len(songs) == 1
    assert songs[0].song.id == f"{PKG}:{SONG_3_ID}"


def test_song_from_id(logged_in_entry: Moounit):
    ret = logged_in_entry.send_command(
        ExtensionCommand(
            requested_song_from_id=RequestedSongFromIdRequest(id=f"{PKG}:{SONG_1_ID}")
        )
    )
    assert ret.HasField("requested_song_from_id")
    song = ret.requested_song_from_id.song
    assert song.song.id == f"{PKG}:{SONG_1_ID}"
    assert song.song.title == "Subsonic Sunrise"
    assert song.song.codec == "mp3"
    assert song.song.bitrate == 128
    assert song.song.duration.seconds == 10


def test_playback_details_requested(logged_in_entry: Moounit):
    logged_in_entry.expect_command(
        MainCommand(
            set_cache=pb.SetCacheRequest(
                key=f"subsonic:bc69481174474a71:playback_offline:{SONG_1_ID}"
            )
        ),
        MainCommandResponse(set_cache=pb.SetCacheResponse(success=True)),
        times=1,
    )
    ret = logged_in_entry.send_command(
        ExtensionCommand(
            playback_details_requested=PlaybackDetailsRequestedRequest(
                song=_subsonic_song(SONG_1_ID, "Subsonic Sunrise", "Test Artist", 10)
            )
        )
    )
    assert ret.HasField("playback_details_requested")
    details = ret.playback_details_requested
    assert details.url.startswith(f"{SERVER_URL}/rest/stream?")
    assert f"id={SONG_1_ID}" in details.url
    assert details.cache_key == f"subsonic:{SONG_1_ID}:raw:0"
    assert details.duration.seconds == 10


def test_playback_details_fallback_exact_match(logged_in_entry: Moounit):
    logged_in_entry.expect_command(
        MainCommand(
            set_cache=pb.SetCacheRequest(
                key=f"subsonic:bc69481174474a71:playback_offline:{SONG_3_ID}"
            )
        ),
        MainCommandResponse(set_cache=pb.SetCacheResponse(success=True)),
        times=1,
    )
    logged_in_entry.expect_command(
        MainCommand(
            set_cache=pb.SetCacheRequest(
                key="subsonic:bc69481174474a71:playback_offline_fallback:echo harbor:second artist"
            )
        ),
        MainCommandResponse(set_cache=pb.SetCacheResponse(success=True)),
        times=1,
    )
    other_song = Song(
        song=InnerSong(
            id="app.moosync.other:999",
            title="Echo Harbor",
            duration=Duration(seconds=9),
            extension="app.moosync.other",
        ),
        artists=[Artist(artist_name="Second Artist")],
    )
    ret = logged_in_entry.send_command(
        ExtensionCommand(
            playback_details_requested=PlaybackDetailsRequestedRequest(song=other_song)
        )
    )
    assert ret.HasField("playback_details_requested")
    assert f"id={SONG_3_ID}" in ret.playback_details_requested.url
    assert ret.playback_details_requested.cache_key == f"subsonic:{SONG_3_ID}:raw:0"


def test_playback_details_fallback_no_match(logged_in_entry: Moounit):
    other_song = Song(
        song=InnerSong(
            id="app.moosync.other:nope",
            title="Nonexistent Track XYZ",
            duration=Duration(seconds=120),
            extension="app.moosync.other",
        ),
        artists=[Artist(artist_name="Ghost Artist")],
    )
    with pytest.raises(Exception):
        logged_in_entry.send_command(
            ExtensionCommand(
                playback_details_requested=PlaybackDetailsRequestedRequest(
                    song=other_song
                )
            )
        )


def test_custom_request(logged_in_entry: Moounit):
    ret = logged_in_entry.send_command(
        ExtensionCommand(
            custom_request=CustomRequest(request_id=f"extension://{PKG}/{SONG_1_ID}")
        )
    )
    assert ret.HasField("custom_request")
    assert ret.custom_request.redirect_url.startswith(f"{SERVER_URL}/rest/stream?")
    assert f"id={SONG_1_ID}" in ret.custom_request.redirect_url


def test_recommendations(logged_in_entry: Moounit):
    logged_in_entry.expect_command(
        MainCommand(
            get_top_genres=pb.GetTopGenresRequest(
                options=AnalyticsQueryOptions(
                    limit=3,
                    sort_by=AnalyticsSortBy.AFFINITY,
                    extension=PKG,
                    exclude_skipped=True,
                    exclude_dismissed=True,
                )
            )
        ),
        MainCommandResponse(get_top_genres=pb.GetTopGenresResponse(genres=[])),
        times=1,
    )
    logged_in_entry.expect_command(
        MainCommand(
            get_top_genres=pb.GetTopGenresRequest(
                options=AnalyticsQueryOptions(
                    limit=3,
                    sort_by=AnalyticsSortBy.AFFINITY,
                    exclude_skipped=True,
                    exclude_dismissed=True,
                )
            )
        ),
        MainCommandResponse(get_top_genres=pb.GetTopGenresResponse(genres=[])),
        times=1,
    )
    logged_in_entry.expect_command(
        MainCommand(
            set_cache=pb.SetCacheRequest(
                key="subsonic:bc69481174474a71:recs:history:3c7a381a578e1351",
                ttl_seconds=1800,
            )
        ),
        MainCommandResponse(set_cache=pb.SetCacheResponse(success=True)),
        times=1,
    )
    ret = logged_in_entry.send_command(
        ExtensionCommand(
            requested_recommendations=RequestedRecommendationsRequest(
                refresh=True,
                related_songs=[
                    _subsonic_song(SONG_1_ID, "Subsonic Sunrise", "Test Artist", 10)
                ],
            )
        )
    )
    assert ret.HasField("requested_recommendations")
    rec_ids = [s.song.id for s in ret.requested_recommendations.songs]
    assert f"{PKG}:{SONG_1_ID}" not in rec_ids
    assert f"{PKG}:{SONG_2_ID}" in rec_ids or f"{PKG}:{SONG_3_ID}" in rec_ids

    cached_json = json.dumps(
        {
            "songs": [
                {
                    "song": {"id": "excl-id-1", "title": "Excluded By Id", "type": 1},
                    "artists": [{"artist_name": "Artist Ex", "artist_song_count": 0.0}],
                    "genre": [],
                },
                {
                    "song": {"id": "excl-key-1", "title": "Excluded By Key", "type": 1},
                    "artists": [
                        {"artist_name": "Artist Key", "artist_song_count": 0.0}
                    ],
                    "genre": [],
                },
                {
                    "song": {"id": SONG_2_ID, "title": "Fresh Subsonic 1", "type": 1},
                    "artists": [{"artist_name": "Artist A", "artist_song_count": 0.0}],
                    "genre": [],
                },
                {
                    "song": {"id": SONG_3_ID, "title": "Fresh Subsonic 2", "type": 1},
                    "artists": [{"artist_name": "Artist B", "artist_song_count": 0.0}],
                    "genre": [],
                },
            ]
        }
    ).encode("utf-8")
    logged_in_entry.expect_command(
        MainCommand(
            get_cache=GetCacheRequest(key="subsonic:bc69481174474a71:recs:explore")
        ),
        MainCommandResponse(get_cache=GetCacheResponse(data=cached_json)),
        times=1,
    )
    filtered = logged_in_entry.send_command(
        ExtensionCommand(
            requested_recommendations=RequestedRecommendationsRequest(
                context=pb.RecommendationContext.RECOMMENDATION_CONTEXT_EXPLORE,
                exclude_song_ids=[f"{PKG}:excl-id-1"],
                exclude_titles_artists=["excluded by key|artist key"],
                limit=1,
            )
        )
    ).requested_recommendations
    assert [s.song.title for s in filtered.songs] == ["Fresh Subsonic 1"]


def test_cover_art_song_album_artist(logged_in_entry: Moounit):
    song_ret = logged_in_entry.send_command(
        ExtensionCommand(
            requested_cover_art=RequestedCoverArtRequest(
                song=_subsonic_song(SONG_1_ID, "Subsonic Sunrise", "Test Artist", 10)
            )
        )
    )
    assert song_ret.HasField("requested_cover_art")
    assert any("getCoverArt" in url for url in song_ret.requested_cover_art.cover_urls)

    album_ret = logged_in_entry.send_command(
        ExtensionCommand(
            requested_cover_art=RequestedCoverArtRequest(
                album=Album(album_id=f"{PKG}:{ALBUM_1_ID}", extension=PKG)
            )
        )
    )
    assert album_ret.HasField("requested_cover_art")
    assert any("getCoverArt" in url for url in album_ret.requested_cover_art.cover_urls)

    artist_ret = logged_in_entry.send_command(
        ExtensionCommand(
            requested_cover_art=RequestedCoverArtRequest(
                artist=Artist(artist_id=f"{PKG}:{ARTIST_1_ID}", extension=PKG)
            )
        )
    )
    assert artist_ret.HasField("requested_cover_art")
    assert len(artist_ret.requested_cover_art.cover_urls) >= 1


def test_lyrics_opensubsonic_synced(logged_in_entry: Moounit):
    ret = logged_in_entry.send_command(
        ExtensionCommand(
            requested_lyrics=RequestedLyricsRequest(
                song=_subsonic_song(SONG_1_ID, "Subsonic Sunrise", "Test Artist", 10)
            )
        )
    )
    assert ret.HasField("requested_lyrics")
    lyrics = ret.requested_lyrics.lyrics
    assert lyrics.is_synced is True
    assert len(lyrics.lines) == 3
    assert lyrics.lines[0].text == "First synced line"
    assert lyrics.lines[0].time_ms == 1000
    assert lyrics.lines[1].text == "Second synced line"
    assert lyrics.lines[1].time_ms == 3500
    assert lyrics.lines[2].text == "Third synced line"
    assert lyrics.lines[2].time_ms == 6000


def test_scrobble_and_now_playing(logged_in_entry: Moounit):
    np_ret = logged_in_entry.send_command(
        ExtensionCommand(
            song_changed=SongChangedRequest(
                song=_subsonic_song(SONG_1_ID, "Subsonic Sunrise", "Test Artist", 10)
            )
        )
    )
    assert np_ret.HasField("song_changed")

    scrobble_ret = logged_in_entry.send_command(
        ExtensionCommand(
            scrobble=ScrobbleRequest(
                song=_subsonic_song(SONG_1_ID, "Subsonic Sunrise", "Test Artist", 10)
            )
        )
    )
    assert scrobble_ret.HasField("scrobble")


def test_context_menu_star_unstar(logged_in_entry: Moounit):
    menu_ret = logged_in_entry.send_command(
        ExtensionCommand(
            requested_song_context_menu=RequestedSongContextMenuRequest(
                songs=[_subsonic_song(SONG_1_ID, "Subsonic Sunrise", "Test Artist", 10)]
            )
        )
    )
    assert menu_ret.HasField("requested_song_context_menu")
    assert menu_ret.requested_song_context_menu.menu.name == "Unstar on Subsonic"
    assert menu_ret.requested_song_context_menu.menu.action_id == f"unstar:{SONG_1_ID}"

    unstar_ret = logged_in_entry.send_command(
        ExtensionCommand(
            context_menu_action=ContextMenuActionRequest(
                action_id=f"extension:{PKG}:unstar:{SONG_1_ID}"
            )
        )
    )
    assert unstar_ret.HasField("context_menu_action")

    star_ret = logged_in_entry.send_command(
        ExtensionCommand(
            context_menu_action=ContextMenuActionRequest(
                action_id=f"extension:{PKG}:star:{SONG_1_ID}"
            )
        )
    )
    assert star_ret.HasField("context_menu_action")

    pl_menu_ret = logged_in_entry.send_command(
        ExtensionCommand(
            requested_playlist_context_menu=RequestedPlaylistContextMenuRequest(
                playlist=Playlist(
                    playlist_id=f"{PKG}:{PLAYLIST_ID}",
                    playlist_name="Moosync Test Playlist",
                    extension=PKG,
                )
            )
        )
    )
    assert pl_menu_ret.HasField("requested_playlist_context_menu")
    assert (
        pl_menu_ret.requested_playlist_context_menu.menu.name
        == "Refresh Subsonic Playlist"
    )


def test_search_cache_hit(logged_in_entry: Moounit):
    cached_json = json.dumps(
        {
            "songs": [
                {
                    "song": {
                        "id": "cached-1",
                        "title": "Cached Subsonic Song",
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
    logged_in_entry.expect_command(
        MainCommand(
            get_cache=GetCacheRequest(key="subsonic:bc69481174474a71:search:cached")
        ),
        MainCommandResponse(get_cache=GetCacheResponse(data=cached_json)),
    )
    ret = logged_in_entry.send_command(
        ExtensionCommand(
            requested_search_result=RequestedSearchResultRequest(query="cached")
        )
    )
    assert ret.HasField("requested_search_result")
    assert len(ret.requested_search_result.songs) == 1
    assert ret.requested_search_result.songs[0].song.title == "Cached Subsonic Song"


def _setup_self_contained_subsonic_entry(moounit: Moounit, configured: bool):
    moounit.replay_ignore(
        request=MainCommand(),
        ignore_fields=["batch_http_request.requests.url"],
        regex=VOLATILE_PARAM_REGEX,
    )
    moounit.replay_ignore(
        request=BatchHttpRequest(),
        ignore_fields=["url"],
        regex=VOLATILE_PARAM_REGEX,
    )
    moounit.replay_ignore(
        request=MainCommand(),
        ignore_fields=["register_user_preference.prefs"],
    )
    _expect_defaults(moounit, configured=configured)
    if configured:
        moounit.expect_command(
            MainCommand(
                batch_http_request=BatchHttpRequest(
                    requests=[
                        pb.HttpRequest(
                            url=(
                                f"{SERVER_URL}/rest/ping"
                                "?u=moosync&t=dummy&s=dummy&v=1.16.1&c=Moosync&f=json"
                            ),
                            method="GET",
                            body=b"",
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
                                    b'{"subsonic-response":{"status":"ok",'
                                    b'"version":"1.16.1","type":"navidrome",'
                                    b'"serverVersion":"0.65.0",'
                                    b'"openSubsonic":true}}'
                                ),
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
                            url=(
                                f"{SERVER_URL}/rest/getOpenSubsonicExtensions"
                                "?u=moosync&t=dummy&s=dummy&v=1.16.1&c=Moosync&f=json"
                            ),
                            method="GET",
                            body=b"",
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
                                    b'{"subsonic-response":{"status":"ok",'
                                    b'"version":"1.16.1","type":"navidrome",'
                                    b'"serverVersion":"0.65.0",'
                                    b'"openSubsonic":true,'
                                    b'"openSubsonicExtensions":[]}}'
                                ),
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
                account=pb.ExtensionAccountDetail(id="subsonic")
            )
        ),
        MainCommandResponse(set_account=pb.SetAccountResponse(success=True)),
        times=1,
    )
    moounit.expect_command(
        MainCommand(register_user_preference=pb.RegisterUserPreferenceRequest()),
        MainCommandResponse(
            register_user_preference=pb.RegisterUserPreferenceResponse(success=True)
        ),
        times=1,
    )
    moounit.call_entry()


def test_search_ignores_foreign_urls(moounit: Moounit):
    _setup_self_contained_subsonic_entry(moounit, configured=False)
    for query in [
        "https://open.spotify.com/track/4uLU6hMCjMI75M1A2tKUQC",
        "spotify:track:4uLU6hMCjMI75M1A2tKUQC",
        "https://www.youtube.com/watch?v=dQw4w9WgXcQ",
        "http://other-subsonic.local:45333/app/#/album/123",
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


def test_search_subsonic_url_cache_hit(moounit: Moounit):
    _setup_self_contained_subsonic_entry(moounit, configured=True)
    album_url = f"{SERVER_URL}/app/#/album/{ALBUM_1_ID}/show"
    cached_json = json.dumps(
        {
            "songs": [],
            "playlists": [],
            "artists": [],
            "albums": [
                {
                    "album_id": ALBUM_1_ID,
                    "album_name": "Resolved Subsonic Album",
                    "album_song_count": 0.0,
                }
            ],
        }
    ).encode("utf-8")
    moounit.expect_command(
        MainCommand(
            get_cache=GetCacheRequest(
                key=f"subsonic:bc69481174474a71:search:{album_url.lower()}"
            )
        ),
        MainCommandResponse(get_cache=GetCacheResponse(data=cached_json)),
    )
    ret = moounit.send_command(
        ExtensionCommand(
            requested_search_result=RequestedSearchResultRequest(query=album_url)
        )
    )
    assert len(ret.requested_search_result.albums) == 1
    assert ret.requested_search_result.albums[0].album_id == f"{PKG}:{ALBUM_1_ID}"


def _mock_subsonic_get(
    moounit: Moounit, endpoint: str, payload: dict, extra_query: str = ""
):
    moounit.expect_command(
        MainCommand(
            batch_http_request=BatchHttpRequest(
                requests=[
                    pb.HttpRequest(
                        url=(
                            f"{SERVER_URL}/rest/{endpoint}"
                            f"?u=moosync&t=dummy&s=dummy&v=1.16.1&c=Moosync&f=json{extra_query}"
                        ),
                        method="GET",
                        body=b"",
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
                            body=json.dumps({"subsonic-response": payload}).encode(
                                "utf-8"
                            ),
                        )
                    )
                ]
            )
        ),
        times=1,
    )


def _mock_cache_miss_and_set(moounit: Moounit, key: str):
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


def _make_subsonic_song_json(idx: int) -> dict:
    return {
        "id": f"s-{idx}",
        "title": f"Track {idx}",
        "artist": "Page Artist",
        "album": "Page Album",
        "duration": 180,
        "isDir": False,
        "track": idx + 1,
    }


def test_playlist_songs_pagination(moounit: Moounit):
    _setup_self_contained_subsonic_entry(moounit, configured=True)
    moounit.replay_ignore(
        request=pb.SetCacheRequest(), ignore_fields=["data", "ttl_seconds"]
    )
    playlist_id = "pl-paged-1"
    ns = "bc69481174474a71"
    _mock_cache_miss_and_set(moounit, f"subsonic:{ns}:playlist:{playlist_id}")
    _mock_cache_miss_and_set(moounit, f"subsonic:{ns}:playlist:{playlist_id}:p:100")
    _mock_subsonic_get(
        moounit,
        "getPlaylist",
        {
            "status": "ok",
            "version": "1.16.1",
            "playlist": {
                "id": playlist_id,
                "name": "Big Playlist",
                "songCount": 105,
                "entry": [_make_subsonic_song_json(i) for i in range(105)],
            },
        },
        extra_query=f"&id={playlist_id}",
    )

    page1 = moounit.send_command(
        ExtensionCommand(
            requested_playlist_songs=RequestedPlaylistSongsRequest(
                id=f"{PKG}:{playlist_id}"
            )
        )
    ).requested_playlist_songs
    assert len(page1.songs) == 100
    assert page1.songs[0].song.id == f"{PKG}:s-0"
    assert page1.songs[99].song.id == f"{PKG}:s-99"
    assert page1.next_page_token == "100"

    page2 = moounit.send_command(
        ExtensionCommand(
            requested_playlist_songs=RequestedPlaylistSongsRequest(
                id=f"{PKG}:{playlist_id}",
                page_token=page1.next_page_token,
            )
        )
    ).requested_playlist_songs
    assert len(page2.songs) == 5
    assert page2.songs[0].song.id == f"{PKG}:s-100"
    assert page2.songs[4].song.id == f"{PKG}:s-104"
    assert page2.next_page_token == ""


def test_virtual_starred_pagination(moounit: Moounit):
    _setup_self_contained_subsonic_entry(moounit, configured=True)
    moounit.replay_ignore(
        request=pb.SetCacheRequest(), ignore_fields=["data", "ttl_seconds"]
    )
    ns = "bc69481174474a71"
    _mock_cache_miss_and_set(moounit, f"subsonic:{ns}:playlist:__virtual__:starred")
    _mock_cache_miss_and_set(
        moounit, f"subsonic:{ns}:playlist:__virtual__:starred:p:100"
    )
    _mock_subsonic_get(
        moounit,
        "getStarred2",
        {
            "status": "ok",
            "version": "1.16.1",
            "starred2": {"song": [_make_subsonic_song_json(i) for i in range(103)]},
        },
    )

    page1 = moounit.send_command(
        ExtensionCommand(
            requested_playlist_songs=RequestedPlaylistSongsRequest(
                id=f"{PKG}:__virtual__:starred"
            )
        )
    ).requested_playlist_songs
    assert len(page1.songs) == 100
    assert page1.next_page_token == "100"

    page2 = moounit.send_command(
        ExtensionCommand(
            requested_playlist_songs=RequestedPlaylistSongsRequest(
                id=f"{PKG}:__virtual__:starred",
                page_token=page1.next_page_token,
            )
        )
    ).requested_playlist_songs
    assert len(page2.songs) == 3
    assert page2.next_page_token == ""


def test_virtual_random_bounded_pagination(moounit: Moounit):
    _setup_self_contained_subsonic_entry(moounit, configured=True)
    for page_idx in range(4):
        _mock_subsonic_get(
            moounit,
            "getRandomSongs",
            {
                "status": "ok",
                "version": "1.16.1",
                "randomSongs": {
                    "song": [
                        _make_subsonic_song_json(page_idx * 50 + i) for i in range(50)
                    ]
                },
            },
            extra_query="&size=50",
        )

    token = ""
    expected_tokens = ["1", "2", "3", ""]
    for expected_next in expected_tokens:
        resp = moounit.send_command(
            ExtensionCommand(
                requested_playlist_songs=RequestedPlaylistSongsRequest(
                    id=f"{PKG}:__virtual__:random",
                    page_token=token if token else None,
                )
            )
        ).requested_playlist_songs
        assert len(resp.songs) == 50
        assert resp.next_page_token == expected_next
        token = resp.next_page_token


def test_album_songs_pagination(moounit: Moounit):
    _setup_self_contained_subsonic_entry(moounit, configured=True)
    moounit.replay_ignore(
        request=pb.SetCacheRequest(), ignore_fields=["data", "ttl_seconds"]
    )
    album_id = "alb-paged-1"
    ns = "bc69481174474a71"
    _mock_cache_miss_and_set(moounit, f"subsonic:{ns}:album:{PKG}:{album_id}")
    _mock_cache_miss_and_set(moounit, f"subsonic:{ns}:album:{PKG}:{album_id}:p:100")
    _mock_subsonic_get(
        moounit,
        "getAlbum",
        {
            "status": "ok",
            "version": "1.16.1",
            "album": {
                "id": album_id,
                "name": "Big Album",
                "song": [_make_subsonic_song_json(i) for i in range(102)],
            },
        },
        extra_query=f"&id={album_id}",
    )

    page1 = moounit.send_command(
        ExtensionCommand(
            requested_album_songs=RequestedAlbumSongsRequest(
                album=Album(album_id=f"{PKG}:{album_id}", extension=PKG)
            )
        )
    ).requested_album_songs
    assert len(page1.songs) == 100
    assert page1.next_page_token == "100"

    page2 = moounit.send_command(
        ExtensionCommand(
            requested_album_songs=RequestedAlbumSongsRequest(
                album=Album(album_id=f"{PKG}:{album_id}", extension=PKG),
                page_token=page1.next_page_token,
            )
        )
    ).requested_album_songs
    assert len(page2.songs) == 2
    assert page2.next_page_token == ""


def test_artist_songs_exact_album_page_boundary(moounit: Moounit):
    _setup_self_contained_subsonic_entry(moounit, configured=True)
    moounit.replay_ignore(
        request=pb.SetCacheRequest(), ignore_fields=["data", "ttl_seconds"]
    )
    artist_id = "art-boundary-1"
    ns = "bc69481174474a71"
    _mock_cache_miss_and_set(moounit, f"subsonic:{ns}:artist:{PKG}:{artist_id}")
    _mock_subsonic_get(
        moounit,
        "getArtist",
        {
            "status": "ok",
            "version": "1.16.1",
            "artist": {
                "id": artist_id,
                "name": "Five Album Artist",
                "album": [{"id": f"alb-{i}", "name": f"Album {i}"} for i in range(5)],
            },
        },
        extra_query=f"&id={artist_id}",
    )
    for i in range(5):
        _mock_subsonic_get(
            moounit,
            "getAlbum",
            {
                "status": "ok",
                "version": "1.16.1",
                "album": {
                    "id": f"alb-{i}",
                    "name": f"Album {i}",
                    "song": [_make_subsonic_song_json(i)],
                },
            },
            extra_query=f"&id=alb-{i}",
        )

    resp = moounit.send_command(
        ExtensionCommand(
            requested_artist_songs=RequestedArtistSongsRequest(
                artist=Artist(artist_id=f"{PKG}:{artist_id}", extension=PKG)
            )
        )
    ).requested_artist_songs
    assert len(resp.songs) == 5
    assert resp.next_page_token == ""


def test_playback_details_offline_uses_cached_fallback(moounit: Moounit):
    _setup_self_contained_subsonic_entry(moounit, configured=False)
    cached_json = json.dumps(
        {
            "url": "https://sub.example/rest/stream?id=s1",
            "cache_key": "subsonic:s1:raw",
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
                key="subsonic:unconfigured:playback_offline_fallback:offline track:offline artist"
            )
        ),
        MainCommandResponse(get_cache=GetCacheResponse(data=cached_json)),
        times=1,
    )

    resp = moounit.send_command(
        ExtensionCommand(
            playback_details_requested=PlaybackDetailsRequestedRequest(
                song=Song(
                    song=InnerSong(title="Offline Track", extension="other.ext"),
                    artists=[Artist(artist_name="Offline Artist")],
                )
            )
        )
    ).playback_details_requested
    assert resp.url == "https://sub.example/rest/stream?id=s1"
    assert resp.cache_key == "subsonic:s1:raw"
