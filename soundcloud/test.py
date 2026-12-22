# pylint: disable=no-member,unused-import
import pytest
import core.types.protos.extensions_pb2 as pb
from core.types.protos.songs_pb2 import Album, Artist, InnerSong, SearchResult, Song
from moounit import Moounit


@pytest.fixture
def entry(moounit: Moounit):
    moounit.replay_ignore(
        request=pb.BatchHttpRequest(),
        ignore_fields=[
            "headers.user-agent",
            "headers.User-Agent",
        ],
    )
    moounit.call_entry()
    return moounit


def test_get_provider_scopes(entry: Moounit):
    scopes = sorted(s.scope for s in entry.manifest.scopes)

    expected = sorted(
        [
            pb.ExtensionProviderScope.SEARCH,
            pb.ExtensionProviderScope.PLAYBACK_DETAILS,
            pb.ExtensionProviderScope.PLAYLIST_SONGS,
            pb.ExtensionProviderScope.ARTIST_SONGS,
            pb.ExtensionProviderScope.ALBUM_SONGS,
        ]
    )
    assert scopes == expected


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
    cached_search = SearchResult(
        songs=[
            Song(
                song=InnerSong(
                    id="soundcloud:cached_sc_1",
                    title="Cached SoundCloud Track",
                )
            )
        ]
    )
    entry.expect_command(
        command=pb.MainCommand(get_cache=pb.GetCacheRequest(key="search:electronic")),
        response=pb.MainCommandResponse(
            get_cache=pb.GetCacheResponse(data=cached_search.SerializeToString())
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
