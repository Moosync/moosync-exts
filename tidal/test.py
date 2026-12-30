# pylint: disable=no-member,unused-import,redefined-outer-name
import pytest

from core.types.protos.extensions_pb2 import (
    BatchHttpRequest,
    ExtensionCommand,
    ExtensionProviderScope,
    GetAnalyticsRequest,
    GetAnalyticsResponse,
    GetCacheRequest,
    GetCacheResponse,
    GetListeningHistoryRequest,
    GetListeningHistoryResponse,
    GetRemoteUrlRequest,
    GetSecureRequest,
    GetSecureResponse,
    GetTopArtistsRequest,
    GetTopArtistsResponse,
    MainCommand,
    MainCommandResponse,
    PreferenceData,
    RecommendationContext,
    RegisterOauthRequest,
    RegisterOauthResponse,
    RegisterUserPreferenceRequest,
    RegisterUserPreferenceResponse,
    RequestedRecommendationsRequest,
    RequestedSearchResultRequest,
    SetAccountRequest,
    SetAccountResponse,
    SetCacheRequest,
    SetCacheResponse,
    SystemTimeRequest,
    SystemTimeResponse,
)
from core.types.protos.songs_pb2 import (
    AnalyticsQueryOptions,
    AnalyticsSortBy,
    Artist,
    InnerSong,
    Song,
    SongAnalytics,
)
from moounit import Moounit

PKG = "app.moosync.tidal"
# Real TIDAL track IDs (Daft Punk - One More Time, Daft Punk - Get Lucky)
TRACK_ONE_MORE_TIME = "1550546"
TRACK_GET_LUCKY = "20115564"


def _setup_entry(moounit: Moounit) -> Moounit:
    moounit.replay_ignore(
        request=BatchHttpRequest(),
        ignore_fields=["headers.authorization", "headers.Authorization", "body"],
    )
    moounit.expect_command(
        MainCommand(
            get_secure=GetSecureRequest(data=PreferenceData(key="tidal_session"))
        ),
        MainCommandResponse(
            get_secure=GetSecureResponse(data=PreferenceData(key="tidal_session"))
        ),
        times=-1,
    )
    moounit.expect_command(
        MainCommand(
            get_secure=GetSecureRequest(
                data=PreferenceData(key="tidal_pending_device_code")
            )
        ),
        MainCommandResponse(
            get_secure=GetSecureResponse(
                data=PreferenceData(key="tidal_pending_device_code")
            )
        ),
        times=-1,
    )
    moounit.replay_ignore(request=SetAccountRequest(), ignore_fields=["account"])
    moounit.expect_command(
        MainCommand(set_account=SetAccountRequest()),
        MainCommandResponse(set_account=SetAccountResponse(success=True)),
        times=-1,
    )
    moounit.expect_command(
        MainCommand(register_oauth=RegisterOauthRequest(url="tidal")),
        MainCommandResponse(register_oauth=RegisterOauthResponse(success=True)),
        times=1,
    )
    moounit.replay_ignore(
        request=RegisterUserPreferenceRequest(), ignore_fields=["prefs"]
    )
    moounit.expect_command(
        MainCommand(register_user_preference=RegisterUserPreferenceRequest()),
        MainCommandResponse(
            register_user_preference=RegisterUserPreferenceResponse(success=True)
        ),
        times=1,
    )
    moounit.expect_command(
        MainCommand(system_time=SystemTimeRequest()),
        MainCommandResponse(system_time=SystemTimeResponse(timestamp=1700000000)),
        times=-1,
    )
    moounit.call_entry()
    return moounit


@pytest.fixture
def entry(moounit: Moounit) -> Moounit:
    return _setup_entry(moounit)


def test_get_provider_scopes(entry: Moounit):
    scopes = [s.scope for s in entry.manifest.scopes]
    assert ExtensionProviderScope.ACCOUNTS in scopes
    assert ExtensionProviderScope.SEARCH in scopes
    assert ExtensionProviderScope.PLAYLISTS in scopes
    assert ExtensionProviderScope.PLAYLIST_SONGS in scopes
    assert ExtensionProviderScope.ALBUM_SONGS in scopes
    assert ExtensionProviderScope.ARTIST_SONGS in scopes
    assert ExtensionProviderScope.RECOMMENDATIONS in scopes
    assert ExtensionProviderScope.ANALYTICS in scopes
    assert ExtensionProviderScope.PLAYBACK_DETAILS in scopes
    assert ExtensionProviderScope.COVER_ART in scopes
    assert ExtensionProviderScope.LYRICS in scopes
    assert ExtensionProviderScope.SONG_CONTEXT_MENU in scopes
    assert ExtensionProviderScope.PLAYLIST_CONTEXT_MENU in scopes


def test_search_ignores_foreign_url(entry: Moounit):
    resp = entry.send_command(
        ExtensionCommand(
            requested_search_result=RequestedSearchResultRequest(
                query="https://open.spotify.com/track/123456"
            )
        )
    )
    assert len(resp.requested_search_result.songs) == 0
    assert len(resp.requested_search_result.albums) == 0
    assert len(resp.requested_search_result.artists) == 0


def test_search_tracks(entry: Moounit):
    entry.expect_command(
        MainCommand(get_cache=GetCacheRequest(key="tidal:search:daft punk")),
        MainCommandResponse(get_cache=GetCacheResponse()),
        times=1,
    )
    entry.expect_command(
        MainCommand(get_cache=GetCacheRequest(key="tidal:oauth:client_credentials")),
        MainCommandResponse(get_cache=GetCacheResponse()),
        times=-1,
    )
    entry.replay_ignore(request=SetCacheRequest(), ignore_fields=["data"])
    entry.expect_command(
        MainCommand(
            set_cache=SetCacheRequest(key="tidal:search:daft punk", ttl_seconds=3600)
        ),
        MainCommandResponse(set_cache=SetCacheResponse(success=True)),
        times=1,
    )
    resp = entry.send_command(
        ExtensionCommand(
            requested_search_result=RequestedSearchResultRequest(query="daft punk")
        )
    )
    songs = resp.requested_search_result.songs
    assert len(songs) > 0
    assert any(s.song.id == f"{PKG}:track:{TRACK_ONE_MORE_TIME}" for s in songs)
    assert any(s.song.title == "One More Time" for s in songs)


def test_get_remote_url(entry: Moounit):
    resp = entry.send_command(
        ExtensionCommand(
            get_remote_url=GetRemoteUrlRequest(
                song=Song(
                    song=InnerSong(
                        id="app.moosync.tidal:track:123456",
                        extension="app.moosync.tidal",
                    )
                )
            )
        )
    )
    assert resp.get_remote_url.url == "https://tidal.com/browse/track/123456"


def test_recommendations_autoplay_diverse_seeds_exclusions_and_cache(entry: Moounit):
    related = [
        Song(
            song=InnerSong(
                id=f"{PKG}:track:{TRACK_ONE_MORE_TIME}", title="One More Time"
            ),
            artists=[Artist(artist_name="Daft Punk")],
        ),
        Song(
            song=InnerSong(id=f"{PKG}:track:{TRACK_GET_LUCKY}", title="Get Lucky"),
            artists=[Artist(artist_name="Daft Punk")],
        ),
        Song(
            song=InnerSong(id="local:justice-dance", title="D.A.N.C.E."),
            artists=[Artist(artist_name="Justice")],
        ),
    ]
    fp = ",".join(s.song.id for s in related)
    expected_cache_key = f"tidal:recommendations:anon:history:{fp}"

    entry.expect_command(
        MainCommand(get_cache=GetCacheRequest(key=expected_cache_key)),
        MainCommandResponse(get_cache=GetCacheResponse()),
        times=1,
    )
    entry.expect_command(
        MainCommand(get_cache=GetCacheRequest(key="tidal:oauth:client_credentials")),
        MainCommandResponse(get_cache=GetCacheResponse()),
        times=-1,
    )
    entry.replay_ignore(request=SetCacheRequest(), ignore_fields=["data"])
    entry.expect_command(
        MainCommand(
            set_cache=SetCacheRequest(key=expected_cache_key, ttl_seconds=1800)
        ),
        MainCommandResponse(set_cache=SetCacheResponse(success=True)),
        times=1,
    )

    resp = entry.send_command(
        ExtensionCommand(
            requested_recommendations=RequestedRecommendationsRequest(
                related_songs=related,
                context=RecommendationContext.RECOMMENDATION_CONTEXT_AUTOPLAY,
                exclude_song_ids=[f"{PKG}:track:1550549"],
                limit=5,
            )
        )
    )
    songs = resp.requested_recommendations.songs
    assert len(songs) == 5
    blocked_ids = {TRACK_ONE_MORE_TIME, TRACK_GET_LUCKY, "1550549"}
    for song in songs:
        assert song.song.id.startswith(f"{PKG}:track:")
        assert not any(sid in song.song.id for sid in blocked_ids)
        assert song.song.title
        assert len(song.artists) >= 1


def test_recommendations_explore_native_first_affinity_and_cache_split(entry: Moounit):
    explore_key = "tidal:recommendations:anon:explore"
    entry.expect_command(
        MainCommand(get_cache=GetCacheRequest(key=explore_key)),
        MainCommandResponse(get_cache=GetCacheResponse()),
        times=1,
    )
    entry.expect_command(
        MainCommand(get_cache=GetCacheRequest(key="tidal:oauth:client_credentials")),
        MainCommandResponse(get_cache=GetCacheResponse()),
        times=-1,
    )
    native_seed = Song(
        song=InnerSong(id=f"{PKG}:track:{TRACK_ONE_MORE_TIME}", title="One More Time"),
        artists=[Artist(artist_name="Daft Punk")],
    )
    entry.expect_command(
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
        MainCommandResponse(
            get_analytics=GetAnalyticsResponse(
                songs=[
                    SongAnalytics(
                        song_id=f"{PKG}:track:{TRACK_ONE_MORE_TIME}",
                        play_count=5,
                        playlist_add_count=1,
                        song=native_seed,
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
                    limit=25,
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
    entry.expect_command(
        MainCommand(
            get_top_artists=GetTopArtistsRequest(
                options=AnalyticsQueryOptions(
                    limit=3,
                    sort_by=AnalyticsSortBy.AFFINITY,
                    extension=PKG,
                    exclude_skipped=True,
                    exclude_dismissed=True,
                )
            )
        ),
        MainCommandResponse(get_top_artists=GetTopArtistsResponse(artists=[])),
        times=1,
    )
    entry.expect_command(
        MainCommand(
            get_top_artists=GetTopArtistsRequest(
                options=AnalyticsQueryOptions(
                    limit=3,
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
        MainCommand(set_cache=SetCacheRequest(key=explore_key, ttl_seconds=3600)),
        MainCommandResponse(set_cache=SetCacheResponse(success=True)),
        times=1,
    )

    resp = entry.send_command(
        ExtensionCommand(
            requested_recommendations=RequestedRecommendationsRequest(
                context=RecommendationContext.RECOMMENDATION_CONTEXT_EXPLORE,
                limit=5,
            )
        )
    )
    songs = resp.requested_recommendations.songs
    assert len(songs) == 5
    for song in songs:
        assert song.song.id.startswith(f"{PKG}:track:")
        assert TRACK_ONE_MORE_TIME not in song.song.id
        assert song.song.title
        assert len(song.artists) >= 1
