# Taste Explorer

Generates Moosync's recommendations from your listening history, without Spotify or YouTube recommenders:

- the **For You** songs on the Explore page
- **autoplay** once your queue ends
- the three **Taste Mix** playlists on the Playlists page, which change with the time of the week
- **Smart Playlists**, and the missing genres of playlists you save

Moosync downloads this extension by itself. If you remove it, these features stay empty until you install it again in **Settings → Extensions**. Its settings are part of Moosync's own settings.

## How it works

Moosync sends the extension your settings and, when it changed, the relevant part of your library. The extension groups your plays and skips into taste profiles (time of day, weekday, vibe, language), blends the ones that fit right now, and ranks songs from your library and from open music databases.

### What is saved

Moosync stores two things on disk for the extension, so they survive restarts. If they are missing or damaged, the extension makes them again.

| Saved | Made again when |
| --- | --- |
| Taste profiles | songs, favorites or playlist songs were added or removed, about a tenth more plays were recorded (at most 20), the engine or time zone changed, or after a day |
| Each Taste Mix | the time of day, the day or a recommendation setting changed. New plays, skips and library changes do not alter a mix; Moosync only leaves out songs that were deleted |

With every request Moosync sends how many plays, songs and playlist songs there are. The extension asks for the library itself only if these numbers show that the taste profiles are outdated.

Explore songs are kept for 5 minutes and responses from music databases for 6 hours, both only in memory. Moosync's settings can turn online discovery off.

The extension has no scopes. It only answers the `custom_request` calls that Moosync's `core/recommendations` makes; [src/main.rs](src/main.rs) describes them. Calls into an extension run one at a time, so a request that needs the network returns after each round of downloads and is continued by the next call. That way several requests make progress together.

| Path | Purpose |
| --- | --- |
| [src/main.rs](src/main.rs) | WASM entry point and request format |
| [src/service.rs](src/service.rs) | Mixes, Explore, autoplay and smart playlists |
| [src/taste.rs](src/taste.rs) | Saved taste profiles and mixes |
| [src/online.rs](src/online.rs) | ListenBrainz, MusicBrainz, AcousticBrainz and iTunes lookups |
| [src/runtime.rs](src/runtime.rs) | Runs requests in steps |
| [src/engine](src/engine) | Taste profiles, clustering and ranking |

## Build and test

```bash
bazel test //taste_explorer:taste_explorer_core_test
bazel build //taste_explorer
```

The package is written to `bazel-bin/taste_explorer/`.
