# irie

A Spotify client for your terminal. irie plays music itself as a Spotify
Connect device and draws a live spectrum of the audio as it plays. You can
browse your playlists, search, manage the queue, check your profile and stats,
and start or join a Spotify Jam without leaving the terminal.

```
 irie    1 Now Playing │ 2 Library │ 3 Search │ 4 Queue │ 5 Profile │ 6 Jam          ♪ irie
╭ Now Playing · spectrum ───────────────────────────────────────────────────────────────╮
│                                  Three Little Birds                                   │
│                                Bob Marley & The Wailers                               │
│                                    Exodus · 1977                                      │
│            ██ ▆▆                   ▆▆ ██                      ██ ▅▅                   │
│         ▆▆ ██ ██                   ██ ██ ▅▅                ▆▆ ██ ██                   │
│      ▃▃ ██ ██ ██ ██             ██ ██ ██ ██ ▂▂          ▃▃ ██ ██ ██ ██             ██ │
│   ▄▄ ██ ██ ██ ██ ██ ██ ▆▆ ▇▇ ██ ██ ██ ██ ██ ██ ██ ▁▁ ██ ██ ██ ██ ██ ██ ██ ▅▅ ██ ██ ██ │
╰───────────────────────────────────────────────────────────────────────────────────────╯
│ ▶ Three Little Birds  Bob Marley & The Wailers              ⇄ shuffle  ↻ repeat  vol 60% │
│    0:42  ━━━━━━━━━━━━━━━━━━━━──────────────────────────────────────────────────── 3:00 │
```

## Features

- **Listen**: irie plays audio itself and shows up as a device in every Spotify
  app, so your phone can control it too. On macOS and Windows it uses Spotify's
  official Web Playback SDK in an invisible system web view (no Spotify app, no
  Chrome, about 170 MB in total). On Linux it uses
  [librespot](https://github.com/librespot-org/librespot). You can also move
  playback to any other device (`d`).
- **Visualize**: a real FFT of the PCM that's playing, in three styles (spectrum
  bars, mirrored bars, oscilloscope), adjusted for the audio output delay so it
  stays in sync with what you hear. With the web player on macOS 14.2+, irie
  listens to its own player's output, after asking once for permission.
- **Lyrics**: press `L` for time-synced lyrics that follow the song, from
  [LRCLIB](https://lrclib.net), a free and open lyrics database. Only the
  track's title, artist, album and length are sent to look them up.
- **Touch Bar** (MacBook Pro with a Touch Bar): playable synth keys on a
  pentatonic scale, plus a visualizer strip that moves with the music. It
  shows over whatever app is in front; the ♪ button in the Control Strip brings
  it back. Turn it off with `touch_bar = false`.
- **Library**: your playlists and Liked Songs. Open one, play from any track, or
  queue tracks.
- **Search**: tracks, artists, albums and playlists.
- **Browse**: open any artist (popular tracks, albums and singles), album or
  playlist as a page, jump from any track to its artist (`A`) or album (`B`),
  and go back with `esc`.
- **Queue**: see what's up next and add tracks from anywhere with `a`.
- **Profile**: your account, top artists and top tracks (4 weeks / 6 months /
  all time) and recently played.
- **Jam** *(experimental)*: start a Jam and share the invite link, join a
  friend's Jam from a link, see who's listening, and leave or end it.
- **CLI**: one-off commands for scripts and status bars (see below).

## Requirements

- **Spotify Premium**. Spotify only allows Premium accounts to stream through
  third-party Connect clients.
- Rust 1.85 or newer (the repo pins 1.90 via `rust-toolchain.toml`).
- Windows: the WebView2 runtime, which comes with Windows 10 and 11.
- Linux only: ALSA headers (`libasound2-dev` / `alsa-lib-devel`).

## Install

With Homebrew (macOS and Linux):

```sh
brew install jovanfrandika/tap/irie
```

Or download a prebuilt package for macOS, Linux or Windows from the
[latest release](https://github.com/jovanfrandika/irie/releases/latest), unpack
it and put `irie` on your `PATH`:

```sh
# macOS (Apple silicon) example
curl -L https://github.com/jovanfrandika/irie/releases/latest/download/irie-v0.1.0-aarch64-apple-darwin.tar.gz | tar xz
sudo mv irie-*/irie /usr/local/bin/
```

On macOS, if Gatekeeper blocks the binary, run `xattr -d com.apple.quarantine /usr/local/bin/irie`.

Or build from source:

```sh
git clone https://github.com/jovanfrandika/irie && cd irie
cargo install --path . --locked
```

## Usage

```sh
irie          # open the player (logs in through your browser the first time)
irie login    # log in again / switch account
irie logout
```

### Keys

| Key | Action |
| --- | --- |
| `1`–`6`, `tab` | switch view |
| `space` | play / pause |
| `n` / `p` | next / previous |
| `←` `→` (or `,` `.`) | seek 10 s |
| `+` / `-` | volume |
| `s` / `r` | shuffle / cycle repeat |
| `d` | choose playback device |
| `v` | cycle visualizer style |
| `T` | cycle color theme |
| `L` | show lyrics instead of the visualizer |
| `/` | search |
| `j` `k` `↑` `↓` `g` `G` | move in lists |
| `enter` | play / open |
| `a` | add to queue |
| `A` / `B` | go to the track's artist / album |
| `P` | play the whole page (album, artist, playlist) |
| `esc` | back |
| `t` | (Profile) change time range |
| `c` / `i` / `y` / `e` | (Jam) start / join / copy link / end or leave |
| `?` | help |
| `q` | quit |

### Command line

These work against whichever device is active, so they're useful for scripts
and status bars:

```sh
irie status                    # ▶ Song — Artist  [1:02 / 3:45]
irie play                      # resume
irie play redemption song      # search and play the top match
irie pause | next | prev
irie queue                     # show the queue
irie queue add is this love    # search and queue the top match
irie me                        # profile + top artists/tracks
irie playlists
irie devices
irie jam start                 # prints (and copies) the invite link
irie jam join <link>
irie jam status | leave
```

## Configuration

Optional. Copy [`config.example.toml`](config.example.toml) to
`~/Library/Application Support/irie/config.toml` (macOS) or
`~/.config/irie/config.toml` (Linux) to change the device name, bitrate,
volume, cache size and so on. Set `IRIE_CONFIG_DIR` to use a different directory.

Your login token is saved with `0600` permissions in the same directory.

## Using your own Spotify app

Without a `client_id` in your config, irie logs in with librespot's client ID
(Spotify's own desktop-app ID). With your own registered app, these run on
your app's client ID:

- the Web API: library, search, queue, profile and playback control
- the web player's audio (macOS and Windows), which uses the same login

Only two things still use librespot's ID, because Spotify only accepts them
from its own clients: **Jam**, and the **librespot audio backend** (Linux, or
`backend = "librespot"`). To set up your own app:

1. Open the [Spotify developer dashboard](https://developer.spotify.com/dashboard),
   log in and accept the terms.
2. **Create app**: any name and description. Under **APIs used**, tick
   **Web API** and **Web Playback SDK**. Add both of these **Redirect URIs**:
   - `https://irie.frandika.com/callback`: a page that hands the login back
     to irie, and also works when irie runs over SSH (you paste the link)
   - `http://127.0.0.1:8989/login`: irie's local listener
3. Copy the **Client ID**. You don't need the client secret, because irie uses PKCE.
4. Add it to your config:
   ```toml
   client_id = "your-client-id"
   redirect_uri = "https://irie.frandika.com/callback"   # optional; defaults to the local listener
   ```
5. Run `irie login`, then `irie`. The first time, irie also opens a second
   browser tab for a one-time login with librespot's ID, which Jam (and the
   librespot backend) need. It's cached, so you won't be asked again.

Apps in Spotify's development mode only work for the accounts you add under
**User Management** in the dashboard (your own account works automatically).

## Themes

Set `theme` in the config, or press `T` to try them while irie runs:

| Theme | Look |
| --- | --- |
| `dark` (default) | colors on your terminal's own background |
| `light` | dark text on an off-white background |
| `halftone-dark` | monochrome ink on your terminal's background; the visualizer is shaded with dot patterns |
| `halftone-light` | black ink on newsprint-colored paper, with the same dot shading |

## Audio backends

Set `backend` in the config:

| Backend | Platforms | How it plays |
| --- | --- | --- |
| `auto` (default) | all | `web` on macOS and Windows, `librespot` on Linux |
| `web` | macOS, Windows | Spotify's Web Playback SDK in a hidden system web view (WebKit or WebView2), hosted at `https://irie.frandika.com/player` |
| `librespot` | all | librespot, an open-source implementation of Spotify Connect. It enables the visualizer, but Spotify now refuses its decryption keys for many accounts (error `audio key 0 1`), so tracks stay silent |

The web backend runs as a small helper process (`irie player-host`) with no
window or Dock icon, and it exits when irie exits. If you use your own Spotify
app, enable **Web Playback SDK** for it in the developer dashboard.

## Notes and limitations

- **Visualizer**: Spotify no longer offers audio analysis to third-party apps,
  so irie analyses the audio itself, while irie is the device that's playing.
  - librespot: irie decodes the audio, so no permission is needed.
  - Web player (macOS 14.2+): the page can't read DRM-protected audio, so irie
    taps its own player's output with a Core Audio process tap. The first time,
    macOS asks whether **irie** may record audio. It only ever listens to its own
    player, and nothing is recorded or sent anywhere. If you dismissed the prompt,
    allow irie under System Settings → Privacy & Security → Screen & System Audio
    Recording → System Audio Recording Only. Until irie is signed with an Apple
    Developer ID, macOS may ask again after an upgrade.
- **Jam**: Spotify has no public API for Jams. irie uses the same internal
  endpoints as the official apps, so this may stop working whenever Spotify
  changes them. Friends join with the invite link from their own Spotify app.
- **Client ID**: by default irie logs in with the Spotify desktop client ID that
  librespot uses, so it works with no setup. To use your own Spotify developer
  app for the Web API, see [Using your own Spotify app](#using-your-own-spotify-app).
- No social features (friend activity, messaging) by design.

## Development

```sh
cargo run            # debug build
cargo test           # unit tests + headless UI render test
cargo clippy --all-targets -- -D warnings
```

Code map: `engine.rs` (librespot session, Connect device, PCM tap) ·
`visualizer.rs` (FFT + smoothing) · `api.rs` (Web API) · `jam.rs` (Jam) ·
`app.rs` (state + input) · `ui.rs` (rendering) · `auth.rs` (OAuth).

## License

MIT
