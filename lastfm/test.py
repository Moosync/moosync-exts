# pylint: disable=no-member,unused-import
import json
from urllib.parse import quote_plus

import core.types.protos.extensions_pb2 as pb
from core.types.protos.extensions_pb2 import (
    BatchHttpRequest,
    BatchHttpResponse,
    ExtensionCommand,
    ExtensionProviderScope,
    GetCacheRequest,
    GetCacheResponse,
    HttpRequest,
    HttpResponse,
    HttpResult,
    MainCommand,
    MainCommandResponse,
    RequestedRecommendationsRequest,
    SetCacheRequest,
    SetCacheResponse,
)
from core.types.protos.songs_pb2 import (
    AnalyticsQueryOptions,
    AnalyticsSortBy,
    Artist,
    InnerSong,
    Song,
    SongAnalytics,
)
from google.protobuf.struct_pb2 import Struct, Value
from moounit import Moounit
import pytest

API_KEY = "85ac9a982f718673f1cdbb9d8d6fba19"
BASE_URL = "https://ws.audioscrobbler.com/2.0"
PLACEHOLDER_COVER = (
    "https://lastfm.freetls.fastly.net/i/u/300x300/2a96cbd8b46e442fc41c2b86b821562f.png"
)


def _http_get_expect(moounit: Moounit, url: str, body_obj: dict):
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
                            body=json.dumps(body_obj).encode("utf-8"),
                        )
                    )
                ]
            )
        ),
        times=1,
    )


def _setup_entry(moounit: Moounit, session: dict | None = None) -> Moounit:
    moounit.replay_ignore(
        request=SetCacheRequest(),
        ignore_fields=["data"],
    )
    if session is None:
        moounit.expect_command(
            MainCommand(
                get_secure=pb.GetSecureRequest(data=pb.PreferenceData(key="session"))
            ),
            MainCommandResponse(
                get_secure=pb.GetSecureResponse(data=pb.PreferenceData())
            ),
        )
        moounit.expect_command(
            MainCommand(
                set_account=pb.SetAccountRequest(
                    account=pb.ExtensionAccountDetail(
                        id="lastfm",
                        package_name="lastfm",
                        name="Last.fm",
                        bg_color="red",
                        icon="",
                        logged_in=False,
                    )
                )
            ),
            MainCommandResponse(set_account=pb.SetAccountResponse(success=True)),
        )
    else:
        st = Struct()
        st.update(session)
        moounit.expect_command(
            MainCommand(
                get_secure=pb.GetSecureRequest(data=pb.PreferenceData(key="session"))
            ),
            MainCommandResponse(
                get_secure=pb.GetSecureResponse(
                    data=pb.PreferenceData(
                        key="session",
                        value=Value(struct_value=st),
                    )
                )
            ),
        )
        moounit.expect_command(
            MainCommand(
                set_account=pb.SetAccountRequest(
                    account=pb.ExtensionAccountDetail(
                        id="lastfm",
                        package_name="lastfm",
                        name="Last.fm",
                        bg_color="red",
                        icon="",
                        logged_in=True,
                        username=session["name"],
                    )
                )
            ),
            MainCommandResponse(set_account=pb.SetAccountResponse(success=True)),
            times=-1,
        )

    moounit.expect_command(
        MainCommand(register_oauth=pb.RegisterOauthRequest(url="lastfmcallback")),
        MainCommandResponse(register_oauth=pb.RegisterOauthResponse(success=True)),
    )
    moounit.expect_command(
        MainCommand(register_oauth=pb.RegisterOauthRequest(url="lastfm")),
        MainCommandResponse(register_oauth=pb.RegisterOauthResponse(success=True)),
    )

    moounit.call_entry()
    return moounit


@pytest.fixture
def entry(moounit: Moounit):
    return _setup_entry(moounit, session=None)


def test_get_provider_scopes(entry: Moounit):
    scopes = sorted(s.scope for s in entry.manifest.scopes)

    assert len(scopes) == 5
    assert scopes == sorted(
        [
            ExtensionProviderScope.SCROBBLE,
            ExtensionProviderScope.ACCOUNTS,
            ExtensionProviderScope.PLAYER_DATA_EVENTS,
            ExtensionProviderScope.RECOMMENDATIONS,
            ExtensionProviderScope.ANALYTICS,
        ]
    )


def test_login(entry: Moounit):
    url = (
        "http://www.last.fm/api/auth/?"
        "api_key=85ac9a982f718673f1cdbb9d8d6fba19&cb=https://moosync.app/lastfm"
    )
    ret = entry.send_command(
        ExtensionCommand(
            perform_account_login=pb.PerformAccountLoginRequest(
                account_id="lastfm",
                login_status=True,
            )
        )
    )
    assert ret.perform_account_login.url == url


def test_recommendations_logged_out_explore_and_cache(entry: Moounit):
    entry.expect_command(
        MainCommand(get_cache=GetCacheRequest(key="recommendations:anon:explore")),
        MainCommandResponse(get_cache=GetCacheResponse()),
        times=1,
    )
    entry.expect_command(
        MainCommand(
            get_analytics=pb.GetAnalyticsRequest(
                options=AnalyticsQueryOptions(
                    limit=15,
                    sort_by=AnalyticsSortBy.AFFINITY,
                    extension="app.moosync.lastfm",
                    exclude_skipped=True,
                    exclude_dismissed=True,
                )
            )
        ),
        MainCommandResponse(get_analytics=pb.GetAnalyticsResponse(songs=[])),
        times=1,
    )
    entry.expect_command(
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
        song=InnerSong(id="spotify:track:seed1", title="One More Time"),
        artists=[Artist(artist_name="Daft Punk")],
    )
    entry.expect_command(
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
                        play_count=5,
                        skip_count=0,
                        song=seed_song,
                    )
                ]
            )
        ),
        times=1,
    )
    entry.expect_command(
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

    _http_get_expect(
        entry,
        (
            f"{BASE_URL}?method=track.getSimilar&api_key={API_KEY}&format=json"
            f"&artist={quote_plus('Daft Punk')}&track={quote_plus('One More Time')}"
            "&autocorrect=1&limit=12"
        ),
        {
            "similartracks": {
                "track": [
                    {
                        "name": "Digital Love",
                        "mbid": "",
                        "duration": 298,
                        "url": "https://www.last.fm/music/Daft+Punk/_/Digital+Love",
                        "artist": {"name": "Daft Punk", "mbid": "artist-dp"},
                        "image": [
                            {"#text": PLACEHOLDER_COVER, "size": "extralarge"},
                        ],
                    },
                    {
                        "name": "Music Sounds Better With You",
                        "mbid": "mbid-stardust-1",
                        "duration": "260",
                        "url": (
                            "https://www.last.fm/music/Stardust/_/"
                            "Music+Sounds+Better+With+You"
                        ),
                        "artist": {"name": "Stardust"},
                        "image": [
                            {
                                "#text": (
                                    "https://lastfm.freetls.fastly.net"
                                    "/i/u/300x300/realart.png"
                                ),
                                "size": "extralarge",
                            }
                        ],
                    },
                ]
            }
        },
    )
    _http_get_expect(
        entry,
        (
            f"{BASE_URL}?method=artist.getSimilar&api_key={API_KEY}&format=json"
            f"&artist={quote_plus('Daft Punk')}&autocorrect=1&limit=3"
        ),
        {"similarartists": {"artist": [{"name": "Justice"}]}},
    )
    _http_get_expect(
        entry,
        (
            f"{BASE_URL}?method=artist.getTopTracks&api_key={API_KEY}&format=json"
            "&artist=Justice&autocorrect=1&limit=5"
        ),
        {
            "toptracks": {
                "track": [
                    {
                        "name": "D.A.N.C.E.",
                        "mbid": "",
                        "artist": {"name": "Justice"},
                        "image": [{"#text": PLACEHOLDER_COVER, "size": "large"}],
                    }
                ]
            }
        },
    )
    entry.expect_command(
        MainCommand(
            set_cache=SetCacheRequest(
                key="recommendations:anon:explore",
                ttl_seconds=3600,
            )
        ),
        MainCommandResponse(set_cache=SetCacheResponse(success=True)),
        times=1,
    )

    ret = entry.send_command(
        ExtensionCommand(
            requested_recommendations=RequestedRecommendationsRequest(
                context=pb.RecommendationContext.RECOMMENDATION_CONTEXT_EXPLORE,
                limit=10,
            )
        )
    )
    songs = ret.requested_recommendations.songs
    assert [s.song.title for s in songs] == [
        "Digital Love",
        "Music Sounds Better With You",
        "D.A.N.C.E.",
    ]
    assert songs[0].song.id == "app.moosync.lastfm:daft-punk::digital-love"
    assert not songs[0].song.song_cover_path_high
    assert songs[1].song.id == "app.moosync.lastfm:mbid-stardust-1"
    assert (
        songs[1].song.song_cover_path_high
        == "https://lastfm.freetls.fastly.net/i/u/300x300/realart.png"
    )
    assert songs[2].song.id == "app.moosync.lastfm:justice::d-a-n-c-e"

    cached_json = json.dumps(
        {
            "songs": [
                {
                    "song": {
                        "id": "daft-punk::digital-love",
                        "title": "Digital Love",
                        "type": 1,
                    },
                    "artists": [{"artist_name": "Daft Punk", "artist_song_count": 0.0}],
                    "genre": [],
                },
                {
                    "song": {
                        "id": "mbid-stardust-1",
                        "title": "Music Sounds Better With You",
                        "type": 1,
                    },
                    "artists": [{"artist_name": "Stardust", "artist_song_count": 0.0}],
                    "genre": [],
                },
                {
                    "song": {
                        "id": "justice::d-a-n-c-e",
                        "title": "D.A.N.C.E.",
                        "type": 1,
                    },
                    "artists": [{"artist_name": "Justice", "artist_song_count": 0.0}],
                    "genre": [],
                },
            ]
        }
    ).encode("utf-8")
    entry.expect_command(
        MainCommand(get_cache=GetCacheRequest(key="recommendations:anon:explore")),
        MainCommandResponse(get_cache=GetCacheResponse(data=cached_json)),
        times=1,
    )
    filtered = entry.send_command(
        ExtensionCommand(
            requested_recommendations=RequestedRecommendationsRequest(
                context=pb.RecommendationContext.RECOMMENDATION_CONTEXT_EXPLORE,
                exclude_song_ids=["app.moosync.lastfm:mbid-stardust-1"],
                exclude_titles_artists=["Digital   Love|Daft Punk"],
                limit=1,
            )
        )
    ).requested_recommendations
    assert [s.song.title for s in filtered.songs] == ["D.A.N.C.E."]


def test_recommendations_logged_in_autoplay_blends_user_top_tracks(moounit: Moounit):
    _setup_entry(moounit, session={"name": "alice", "key": "secret-sk"})
    related = Song(
        song=InnerSong(id="ext:seed-99", title="Veridis Quo"),
        artists=[Artist(artist_name="Daft Punk")],
    )
    _http_get_expect(
        moounit,
        (
            f"{BASE_URL}?method=track.getSimilar&api_key={API_KEY}&format=json"
            f"&artist={quote_plus('Daft Punk')}&track={quote_plus('Veridis Quo')}"
            "&autocorrect=1&limit=12"
        ),
        {
            "similartracks": {
                "track": [
                    {
                        "name": "Voyager",
                        "mbid": "",
                        "artist": {"name": "Daft Punk"},
                    }
                ]
            }
        },
    )
    _http_get_expect(
        moounit,
        (
            f"{BASE_URL}?method=artist.getSimilar&api_key={API_KEY}&format=json"
            f"&artist={quote_plus('Daft Punk')}&autocorrect=1&limit=3"
        ),
        {"similarartists": {"artist": []}},
    )
    _http_get_expect(
        moounit,
        (
            f"{BASE_URL}?method=user.getTopTracks&api_key={API_KEY}&format=json"
            "&user=alice&period=3month&limit=15"
        ),
        {
            "toptracks": {
                "track": [
                    {
                        "name": "Nightcall",
                        "mbid": "mbid-nightcall",
                        "artist": {"name": "Kavinsky"},
                    }
                ]
            }
        },
    )
    moounit.expect_command(
        MainCommand(
            set_cache=SetCacheRequest(
                key="recommendations:auth:history:ext:seed-99",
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
                related_songs=[related],
                refresh=True,
                limit=5,
            )
        )
    )
    assert [s.song.title for s in ret.requested_recommendations.songs] == [
        "Voyager",
        "Nightcall",
    ]


def test_recommendations_handles_api_error_and_excluded_tracks(entry: Moounit):
    seed_missing = Song(
        song=InnerSong(id="", title="Unknown Cut"),
        artists=[Artist(artist_name="Ghost Band")],
    )
    seed_valid = Song(
        song=InnerSong(id="", title="Teardrop"),
        artists=[Artist(artist_name="Massive Attack")],
    )
    _http_get_expect(
        entry,
        (
            f"{BASE_URL}?method=track.getSimilar&api_key={API_KEY}&format=json"
            f"&artist={quote_plus('Ghost Band')}&track={quote_plus('Unknown Cut')}"
            "&autocorrect=1&limit=12"
        ),
        {"error": 6, "message": "Track not found"},
    )
    _http_get_expect(
        entry,
        (
            f"{BASE_URL}?method=track.getSimilar&api_key={API_KEY}&format=json"
            f"&artist={quote_plus('Massive Attack')}&track=Teardrop"
            "&autocorrect=1&limit=12"
        ),
        {
            "similartracks": {
                "track": [
                    {"name": "Angel", "mbid": "", "artist": {"name": "Massive Attack"}},
                    {
                        "name": "Unfinished Sympathy",
                        "mbid": "",
                        "artist": {"name": "Massive Attack"},
                    },
                    {"name": "Glory Box", "mbid": "", "artist": {"name": "Portishead"}},
                ]
            }
        },
    )
    _http_get_expect(
        entry,
        (
            f"{BASE_URL}?method=artist.getSimilar&api_key={API_KEY}&format=json"
            f"&artist={quote_plus('Ghost Band')}&autocorrect=1&limit=3"
        ),
        {"error": 6, "message": "The artist you supplied could not be found"},
    )
    _http_get_expect(
        entry,
        (
            f"{BASE_URL}?method=artist.getSimilar&api_key={API_KEY}&format=json"
            f"&artist={quote_plus('Massive Attack')}&autocorrect=1&limit=3"
        ),
        {"similarartists": {"artist": [{"name": "Portishead"}]}},
    )
    _http_get_expect(
        entry,
        (
            f"{BASE_URL}?method=artist.getTopTracks&api_key={API_KEY}&format=json"
            "&artist=Portishead&autocorrect=1&limit=5"
        ),
        {
            "toptracks": {
                "track": [
                    {
                        "name": "Sour Times",
                        "mbid": "",
                        "artist": {"name": "Portishead"},
                    },
                    {"name": "Roads", "mbid": "", "artist": {"name": "Portishead"}},
                ]
            }
        },
    )
    entry.expect_command(
        MainCommand(
            set_cache=SetCacheRequest(
                key="recommendations:anon:history:Unknown Cut,Teardrop",
                ttl_seconds=1800,
            )
        ),
        MainCommandResponse(set_cache=SetCacheResponse(success=True)),
        times=1,
    )

    ret = entry.send_command(
        ExtensionCommand(
            requested_recommendations=RequestedRecommendationsRequest(
                context=pb.RecommendationContext.RECOMMENDATION_CONTEXT_AUTOPLAY,
                related_songs=[seed_missing, seed_valid],
                exclude_titles_artists=[
                    "angel|massive attack",
                    "unfinished sympathy|massive attack",
                ],
                refresh=True,
                limit=3,
            )
        )
    )
    assert [s.song.title for s in ret.requested_recommendations.songs] == [
        "Glory Box",
        "Sour Times",
        "Roads",
    ]
