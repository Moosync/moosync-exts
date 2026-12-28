from moounit.moounit import Moounit
from moounit.protos import (
    ExtensionCommand,
    ExtensionProviderScope,
    GetProviderScopesRequest,
    PerformAccountLoginRequest,
    RequestedSearchResultRequest,
    RequestedLyricsRequest,
    RequestedCoverArtRequest,
    GetRemoteUrlRequest,
    Album,
    Artist,
    InnerSong,
    Song,
)


def test_get_provider_scopes(entry: Moounit):
    cmd = ExtensionCommand(get_provider_scopes=GetProviderScopesRequest())
    resp = entry.run_command(cmd)
    scopes = list(resp.get_provider_scopes.scopes)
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
    cmd = ExtensionCommand(
        requested_search_result=RequestedSearchResultRequest(
            query="https://open.spotify.com/track/123456"
        )
    )
    resp = entry.run_command(cmd)
    assert len(resp.requested_search_result.songs) == 0
    assert len(resp.requested_search_result.albums) == 0
    assert len(resp.requested_search_result.artists) == 0


def test_get_remote_url(entry: Moounit):
    cmd = ExtensionCommand(
        get_remote_url=GetRemoteUrlRequest(
            song=Song(
                song=InnerSong(
                    id="app.moosync.tidal:track:123456",
                    extension="app.moosync.tidal",
                )
            )
        )
    )
    resp = entry.run_command(cmd)
    assert resp.get_remote_url.url == "https://tidal.com/browse/track/123456"


def test_device_code_login_flow(entry: Moounit):
    cmd = ExtensionCommand(
        perform_account_login=PerformAccountLoginRequest(
            account_id="tidal", login_status=True
        )
    )
    resp = entry.run_command(cmd)
    login = resp.perform_account_login
    assert login.url.startswith("https://")
    assert login.device_code != ""


def test_search_returns_results(entry: Moounit):
    cmd = ExtensionCommand(
        requested_search_result=RequestedSearchResultRequest(query="Daft Punk")
    )
    resp = entry.run_command(cmd)
    res = resp.requested_search_result
    assert len(res.songs) > 0


def test_album_cover_art(entry: Moounit):
    cmd = ExtensionCommand(
        requested_cover_art=RequestedCoverArtRequest(
            album=Album(album_name="Discovery", album_artist="Daft Punk")
        )
    )
    resp = entry.run_command(cmd)
    assert len(resp.requested_cover_art.cover_urls) > 0
    assert "resources.tidal.com/images/" in resp.requested_cover_art.cover_urls[0]


def test_lyrics_response_contract(entry: Moounit):
    cmd = ExtensionCommand(
        requested_lyrics=RequestedLyricsRequest(
            song=Song(
                song=InnerSong(
                    id="app.moosync.tidal:track:123456",
                    title="One More Time",
                    extension="app.moosync.tidal",
                ),
                artists=[Artist(artist_name="Daft Punk")],
            )
        )
    )
    resp = entry.run_command(cmd)
    assert resp.HasField("requested_lyrics")
