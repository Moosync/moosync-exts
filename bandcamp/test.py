# pylint: disable=no-member,unused-import,redefined-outer-name
import pytest

from core.types.protos.extensions_pb2 import (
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
    GetSecureRequest,
    GetSecureResponse,
    GetTopArtistsRequest,
    GetTopArtistsResponse,
    GetTopGenresRequest,
    GetTopGenresResponse,
    MainCommand,
    MainCommandResponse,
    PerformAccountLoginRequest,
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
    Genre,
    GenreAnalytics,
    InnerSong,
    Song,
)
from moounit import Moounit

PKG = "app.moosync.bandcamp"


def _setup_entry(moounit: Moounit) -> Moounit:
    moounit.expect_command(
        MainCommand(
            get_secure=GetSecureRequest(
                data=PreferenceData(key="bandcamp_identity_cookie")
            )
        ),
        MainCommandResponse(
            get_secure=GetSecureResponse(
                data=PreferenceData(key="bandcamp_identity_cookie")
            )
        ),
        times=-1,
    )
    moounit.expect_command(
        MainCommand(get_network_status=GetNetworkStatusRequest()),
        MainCommandResponse(
            get_network_status=GetNetworkStatusResponse(is_online=True)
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
        MainCommand(register_oauth=RegisterOauthRequest(url="bandcamp")),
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


def test_login_returns_webview_identity_config(entry: Moounit):
    resp = entry.send_command(
        ExtensionCommand(
            perform_account_login=PerformAccountLoginRequest(
                account_id="bandcamp", login_status=True
            )
        )
    )
    login = resp.perform_account_login
    assert login.url == "https://bandcamp.com/login"
    assert login.webview.auto_complete_on_keys is True
    assert len(login.webview.keys) == 1
    assert login.webview.keys[0].origin == "https://bandcamp.com"
    assert login.webview.keys[0].key == "identity"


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


def test_recommendations_autoplay_batches_tralbums_and_applies_exclusions(
    entry: Moounit,
):
    related = [
        Song(
            song=InnerSong(id="local:seed1", title="Seed Song"),
            artists=[Artist(artist_name="Tycho")],
            genre=[Genre(genre_name="Ambient")],
        )
    ]
    expected_cache_key = "bc:recommendations:anon:history:local:seed1"
    entry.expect_command(
        MainCommand(get_cache=GetCacheRequest(key=expected_cache_key)),
        MainCommandResponse(get_cache=GetCacheResponse()),
        times=1,
    )
    entry.replay_ignore(request=SetCacheRequest(), ignore_fields=["data"])
    entry.expect_command(
        MainCommand(
            set_cache=SetCacheRequest(key=expected_cache_key, ttl_seconds=1800)
        ),
        MainCommandResponse(set_cache=SetCacheResponse(success=True)),
        times=1,
    )

    excluded_id = f"{PKG}:track:1969444599:a:2076261718:589959093"
    resp = entry.send_command(
        ExtensionCommand(
            requested_recommendations=RequestedRecommendationsRequest(
                related_songs=related,
                context=RecommendationContext.RECOMMENDATION_CONTEXT_AUTOPLAY,
                exclude_song_ids=[excluded_id],
                exclude_titles_artists=["supererogation|loidis"],
                limit=5,
            )
        )
    )
    songs = resp.requested_recommendations.songs
    assert len(songs) == 5
    returned_ids = [song.song.id for song in songs]
    returned_titles = [song.song.title for song in songs]
    assert excluded_id not in returned_ids
    assert "Supererogation" not in returned_titles
    assert "Shy Occult" in returned_titles
    for song in songs:
        assert song.song.id.startswith(f"{PKG}:track:")
        assert song.song.title
        assert len(song.artists) >= 1
        assert song.artists[0].artist_name


def test_recommendations_explore_native_first_affinity_and_cache_ttl(entry: Moounit):
    explore_key = "bc:recommendations:anon:explore"
    entry.expect_command(
        MainCommand(get_cache=GetCacheRequest(key=explore_key)),
        MainCommandResponse(get_cache=GetCacheResponse()),
        times=1,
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
        MainCommandResponse(get_analytics=GetAnalyticsResponse(songs=[])),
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
            get_top_genres=GetTopGenresRequest(
                options=AnalyticsQueryOptions(
                    limit=3,
                    sort_by=AnalyticsSortBy.AFFINITY,
                    extension=PKG,
                    exclude_skipped=True,
                    exclude_dismissed=True,
                )
            )
        ),
        MainCommandResponse(
            get_top_genres=GetTopGenresResponse(
                genres=[
                    GenreAnalytics(
                        genre_name="Synthwave",
                        play_count=10,
                    )
                ]
            )
        ),
        times=1,
    )
    entry.expect_command(
        MainCommand(
            get_top_genres=GetTopGenresRequest(
                options=AnalyticsQueryOptions(
                    limit=3,
                    sort_by=AnalyticsSortBy.AFFINITY,
                    exclude_skipped=True,
                    exclude_dismissed=True,
                )
            )
        ),
        MainCommandResponse(get_top_genres=GetTopGenresResponse(genres=[])),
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
        assert song.song.title
        assert len(song.artists) >= 1
        assert song.artists[0].artist_name
