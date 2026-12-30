# Playlist Cache

Adds the **Cache** button to playlists in Moosync. It downloads all songs of a playlist into the audio cache, so that they play without a connection.

Moosync downloads this extension by itself. If you remove it, the button disappears until you install it again in **Settings → Extensions**. Songs that were cached stay cached.

The extension picks the songs one after another, counts the results and writes the messages. Moosync caches each song itself, because only its player can write and read the audio cache. The extension therefore needs no scopes and no hosts. [src/main.rs](src/main.rs) describes the requests.

## Build and test

```bash
bazel test //playlist_cache:playlist_cache_core_test
bazel build //playlist_cache
```
