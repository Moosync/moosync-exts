import pytest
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
    RequestedSearchResultRequest,
    SetCacheRequest,
    SetCacheResponse,
)
from core.types.protos.songs_pb2 import InnerSong, SearchResult, Song
from moounit import Moounit


@pytest.fixture
def entry(moounit: Moounit):
    try:
        moounit.call_entry()
    except Exception as e:
        print(f"Failed to call entry: {e}")
        raise e
    return moounit


def test_get_provider_scopes(entry: Moounit):
    scopes = sorted(s.scope for s in entry.manifest.scopes)

    assert len(scopes) == 1
    assert scopes == [ExtensionProviderScope.SEARCH]


def test_search(entry: Moounit):
    ret = entry.send_command(
        ExtensionCommand(
            requested_search_result=RequestedSearchResultRequest(query="pop")
        )
    )

    print(ret)
    assert len(ret.requested_search_result.songs) > 0


def test_search_cache_hit(entry: Moounit):
    cached_search = SearchResult(
        songs=[
            Song(
                song=InnerSong(
                    id="radio:cached_radio_1",
                    title="Cached Radio Station",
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
    assert ret.requested_search_result.songs[0].song.title == "Cached Radio Station"


def _stub_radio_servers(moounit: Moounit):
    moounit.expect_command(
        MainCommand(
            batch_http_request=BatchHttpRequest(
                requests=[
                    HttpRequest(
                        url="http://all.api.radio-browser.info/json/servers",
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
                            body=b'[{"name":"de1.api.radio-browser.info"}]',
                        )
                    )
                ]
            )
        ),
        times=1,
    )


def test_search_ignores_foreign_urls(moounit: Moounit):
    _stub_radio_servers(moounit)
    moounit.call_entry()
    for query in [
        "https://open.spotify.com/track/4uLU6hMCjMI75M1A2tKUQC",
        "spotify:track:4uLU6hMCjMI75M1A2tKUQC",
        "https://www.youtube.com/watch?v=dQw4w9WgXcQ",
        "https://soundcloud.com/artist/track",
        "https://example.com/about",
    ]:
        ret = moounit.send_command(
            ExtensionCommand(
                requested_search_result=RequestedSearchResultRequest(query=query)
            )
        )
        assert ret.HasField("requested_search_result")
        assert len(ret.requested_search_result.songs) == 0


def test_search_direct_stream_url_fallback(moounit: Moounit):
    stream_url = "https://ice1.somafm.com/groovesalad-128.mp3"
    _stub_radio_servers(moounit)
    moounit.call_entry()
    moounit.expect_command(
        MainCommand(get_cache=GetCacheRequest(key=f"search:{stream_url.lower()}")),
        MainCommandResponse(get_cache=GetCacheResponse()),
        times=1,
    )
    moounit.replay_ignore(request=BatchHttpRequest(), ignore_fields=["body", "headers"])
    moounit.replay_ignore(
        request=MainCommand(),
        ignore_fields=[
            "batch_http_request.requests.body",
            "batch_http_request.requests.headers",
        ],
    )
    moounit.expect_command(
        MainCommand(
            batch_http_request=BatchHttpRequest(
                requests=[
                    HttpRequest(
                        url="https://de1.api.radio-browser.info/json/stations/byurl",
                        method="POST",
                    )
                ]
            )
        ),
        MainCommandResponse(
            batch_http_request=BatchHttpResponse(
                responses=[
                    HttpResult(response=HttpResponse(status_code=200, body=b"[]"))
                ]
            )
        ),
        times=1,
    )
    moounit.replay_ignore(
        request=SetCacheRequest(), ignore_fields=["data", "ttl_seconds"]
    )
    moounit.expect_command(
        MainCommand(set_cache=SetCacheRequest(key=f"search:{stream_url.lower()}")),
        MainCommandResponse(set_cache=SetCacheResponse(success=True)),
        times=1,
    )
    ret = moounit.send_command(
        ExtensionCommand(
            requested_search_result=RequestedSearchResultRequest(query=stream_url)
        )
    )
    assert len(ret.requested_search_result.songs) == 1
    assert ret.requested_search_result.songs[0].song.playback_url.url == stream_url
