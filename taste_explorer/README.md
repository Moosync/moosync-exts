# Taste Explorer

Generates Moosync's recommendations from your listening history, without Spotify or YouTube recommenders:

- the **For You** songs on the Explore page
- **autoplay** once your queue ends
- the three **Taste Mix** playlists on the Playlists page, which change with the time of the week
- **Smart Playlists**, and the missing genres of playlists you save

Moosync downloads this extension by itself. If you remove it, these features stay empty until you install it again in **Settings → Extensions**. Its settings are part of Moosync's own settings.

## How it works

Moosync sends the extension your settings and the relevant part of your library. The extension groups your plays and skips into taste profiles (time of day, weekday, vibe, language), blends the ones that fit right now, and ranks songs from your library and from open music databases.

Songs from a mix or the Explore page are kept for 5 minutes, responses from music databases for 6 hours. Both are only kept in memory. Moosync's settings can turn online discovery off.

The extension has no scopes. It only answers the `custom_request` calls that Moosync's `core/recommendations` makes; [src/main.rs](src/main.rs) describes them. Calls into an extension run one at a time, so a request that needs the network returns after each round of downloads and is continued by the next call. That way several requests make progress together.

| Path | Purpose |
| --- | --- |
| [src/main.rs](src/main.rs) | WASM entry point and request format |
| [src/service.rs](src/service.rs) | Mixes, Explore, autoplay, smart playlists and their cache |
| [src/online.rs](src/online.rs) | ListenBrainz, MusicBrainz, AcousticBrainz and iTunes lookups |
| [src/runtime.rs](src/runtime.rs) | Runs requests in steps |
| [src/engine](src/engine) | Taste profiles, clustering and ranking |

## Build and test

```bash
bazel test //taste_explorer:taste_explorer_core_test
bazel build //taste_explorer
```

The package is written to `bazel-bin/taste_explorer/`.
