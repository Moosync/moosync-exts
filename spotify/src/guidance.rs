pub const PAIRING_INSTRUCTIONS: &str = "\
**Complete Spotify Pairing**

To play Spotify tracks in Moosync, pair your Spotify account with the **Moosync** playback device:

1. Open the **Spotify** app on your computer or phone (logged into the same Spotify Premium account).
2. Open the **Now Playing** bar/screen and click or tap the **Connect to a device** icon.
3. Select **Moosync** from the list of available devices.
4. Wait a few seconds for pairing to complete, then click **Done** below and play any Spotify track in Moosync.

If **Moosync** does not appear in the device list, verify your **Soloist API Key** in Spotify extension settings and try playing a Spotify track in Moosync to restart pairing mode.";

pub const MISSING_CREDENTIALS_INSTRUCTIONS: &str = "\
**Spotify Credentials Not Configured**

Spotify **Client ID** and **Client Secret** are not set yet. Configure them before logging in:

1. Create or open an app in the [Spotify Developer Dashboard](https://developer.spotify.com/dashboard).
2. Add `https://moosync.app/spotify` as a Redirect URI in your app settings.
3. Open **Settings > Extensions > Spotify** in Moosync and set your **Client ID** and **Client Secret**.
4. Return to **Accounts** and try logging in again.";

pub const UPDATE_HASHES_WORKFLOW_URL: &str =
    "https://github.com/Moosync/moosync-exts/actions/workflows/update_spotify_hashes.yaml";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PairingOutcome {
    NotPremium,
    AlreadyPaired,
    MissingApiKey,
    Spawned,
    HashMismatch(String),
    SpawnFailed(String),
}

pub fn is_hash_mismatch_error(err: &str) -> bool {
    let lower = err.to_ascii_lowercase();
    lower.contains("binary hash")
        || lower.contains("not declared in manifest permissions")
        || lower.contains("outside allowed extension paths")
        || lower.contains("hash mismatch")
        || lower.contains("checksum")
}

fn sanitize_inline_error(err: &str) -> String {
    err.trim().replace('`', "'").replace(['\r', '\n'], " ")
}

pub fn pairing_extra_content(outcome: &PairingOutcome) -> Option<String> {
    match outcome {
        PairingOutcome::NotPremium | PairingOutcome::AlreadyPaired => None,
        PairingOutcome::Spawned => Some(PAIRING_INSTRUCTIONS.to_string()),
        PairingOutcome::MissingApiKey => Some(
            "\
**Soloist API Key Not Configured**

Spotify login succeeded, but the Soloist playback daemon could not be started because your **Soloist API Key** is not set.

Open **Settings > Extensions > Spotify**, set your **Soloist API Key**, and play any Spotify track in Moosync to start pairing mode."
                .to_string(),
        ),
        PairingOutcome::HashMismatch(err) => {
            let detail = sanitize_inline_error(err);
            Some(format!(
                "\
**Spotify Soloist Binary Hash Mismatch**

Soloist could not be started because its downloaded binary hash does not match the extension manifest:

`{detail}`

To fix this:
1. Open the [Update Spotify Binary Hashes]({UPDATE_HASHES_WORKFLOW_URL}) workflow in `Moosync/moosync-exts` and click **Run workflow** manually.
2. Wait for the workflow to publish updated hashes, then update or reinstall the Spotify extension in Moosync."
            ))
        }
        PairingOutcome::SpawnFailed(err) => {
            let detail = sanitize_inline_error(err);
            Some(format!(
                "\
**Could Not Start Spotify Soloist**

Spotify login succeeded, but the Soloist playback daemon could not be started in pairing mode:

`{detail}`

Check **Settings > Extensions > Spotify** (including your **Soloist API Key** and Soloist status) and verify your network connection before playing a Spotify track again."
            ))
        }
    }
}
