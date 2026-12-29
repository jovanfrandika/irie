# irie

A Spotify client for your terminal. irie plays music itself, using Spotify's
official Web Playback SDK, and draws a live spectrum of the audio as it plays.
You can browse your playlists, artists and albums, search, manage the queue,
read time-synced lyrics and check your profile and stats without leaving the
terminal.

```
 irie    1 Profile │ 2 Now │ 3 Explore │ 4 Library │ 5 Search │ 6 Queue │ 7 Podcasts │ 8 Books
╭ Now Playing · spectrum ───────────────────────────────────────────────────────────────╮
│                                  Three Little Birds                                   │
│                                Bob Marley & The Wailers                               │
│                                    Exodus · 1977                                      │
│            ██ ▆▆                   ▆▆ ██                      ██ ▅▅                   │
│         ▆▆ ██ ██                   ██ ██ ▅▅                ▆▆ ██ ██                   │
│      ▃▃ ██ ██ ██ ██             ██ ██ ██ ██ ▂▂          ▃▃ ██ ██ ██ ██             ██ │
│   ▄▄ ██ ██ ██ ██ ██ ██ ▆▆ ▇▇ ██ ██ ██ ██ ██ ██ ██ ▁▁ ██ ██ ██ ██ ██ ██ ██ ▅▅ ██ ██ ██ │
╰───────────────────────────────────────────────────────────────────────────────────────╯
│ ▶ Three Little Birds  Bob Marley & The Wailers                   ⇄ shuffle  ↻ repeat  │
│    0:42  ━━━━━━━━━━━━━━━━━━━━───────────────────────────────────────────────── 3:00   │
│ ▮▮▮▮▮▮▮▯▯▯▯▯   from album                           Volume ━━━━━━──── 60% on irie     │
```

## Features

- **Listen**: irie plays audio itself and shows up as a device in every Spotify
  app, so your phone can control it too. It runs Spotify's official Web
  Playback SDK in an invisible system web view (no Spotify app, no Chrome,
  about 170 MB in total). You can also move playback to any other device (`d`).
- **Visualize**: a real FFT of the audio that's playing, in three styles
  (spectrum bars, mirrored bars, oscilloscope). On macOS 14.2+ irie listens to
  its own player's output, after asking once for permission. Or press `v`
  until you get **cats**, in 3D, who dance to songs on a lit-up dance floor,
  sway to quiet music, listen to podcasts, read along with audiobooks and
  sleep under the stars when nothing plays.
- **Lyrics**: press `L` for time-synced lyrics that follow the song, from
  [LRCLIB](https://lrclib.net), a free and open lyrics database. Only the
  track's title, artist, album and length are sent to look them up. Wrong or
  missing? `F` searches LRCLIB and remembers the lyrics you pick for that
  song, in `lyrics.json` on this computer. `c` copies the lyrics.
- **Podcasts**: the shows you follow, with release dates, progress and resume.
  Now Playing shows an episode's transcript if the podcast publishes one in
  its feed, following the audio when it's timed, or the episode notes if not.
  To find the feed, irie sends the show's name to Apple's podcast directory.
- **Audiobooks**: the books saved in your Spotify library, or any you find with
  `/`, with progress, resume and `P` to continue a book. Chapters Spotify won't
  play on your account are marked as locked.
- **Play history to playlist**: irie keeps a list of the songs you play, and `S`
  saves a stretch of time (say, `yesterday 20:00` to `23:00`) as a new playlist
  or adds it to one of yours. See [Play history](#play-history).
- **Touch Bar** (MacBook Pro with a Touch Bar): previous, play/pause, stop,
  next and repeat buttons, `T` and `V` buttons to switch the theme and the
  visualizer style, and a visualizer strip that moves with the music in the
  current theme's colors. It shows over whatever app is in front; the ♪ button
  in the Control Strip brings it back. Turn it off with `touch_bar = false`.
- **Menu bar and media keys** (macOS): a note in the menu bar, with the song's
  title while it plays; click it for what's playing, play/pause, next,
  previous and the volume. irie also shows up in Control Center's Now Playing
  and on the lock screen, with the cover, and answers the media keys, AirPods
  and headphone buttons. Turn them off with `menu_bar = false` and
  `now_playing = false`.
- **Explore**: a weekly mix of songs you haven't played lately by artists you
  play, new releases from those artists, and popular new releases. irie makes
  these lists itself: Spotify doesn't share Discover Weekly or Release Radar
  with personal apps.
- **Library**: your playlists and Liked Songs. Open one, play from any track, or
  queue tracks.
- **Search**: tracks, artists, albums and playlists.
- **Browse**: open any artist (popular tracks, albums and singles), album or
  playlist as a page, jump from any track to its artist (`A`) or album (`B`),
  and go back with `esc`.
- **Queue**: see what's up next and add tracks from anywhere with `a`. `x`
  removes a song and `K` `J` move yours up and down. Your songs wait in irie
  and go to Spotify just before they play, so keep irie open; quitting passes
  the rest on to Spotify's queue.
- **Save songs**: `*` adds a song to Liked Songs (or removes it), `m` adds it
  to one of your playlists or a new one, and `C` creates a playlist.
- **Profile**: your account, library counts, top artists and top tracks
  (4 weeks / 6 months / all time) and recently played.
- **Themes**: eight fixed ones, and `auto`, which follows the cover art and
  the beat (`T`).
- **Languages**: English, Japanese (日本語), and Chinese in traditional
  (繁體中文) and simplified (简体中文) characters. irie follows your system,
  or set `language` in the config.
- **CLI**: one-off commands for scripts and status bars (see below).

irie only uses Spotify's public Web API and Web Playback SDK.

## Requirements

- **macOS or Windows.** Playback needs a system web view that can play
  Spotify's protected audio: WebKit on macOS, WebView2 on Windows (built into
  Windows 10 and 11).
- **Spotify Premium.** Spotify's Web Playback SDK only works with Premium.
- **Your own Spotify developer app** (free, takes a few minutes): see
  [Set up your Spotify app](#set-up-your-spotify-app).
- To build from source: Rust 1.85 or newer (the repo pins 1.90 via
  `rust-toolchain.toml`).

## Install

With Homebrew (macOS):

```sh
brew install jovanfrandika/tap/irie
```

Or download a prebuilt package for macOS or Windows from the
[latest release](https://github.com/jovanfrandika/irie/releases/latest). The
macOS builds are signed and notarized.

Or build from source:

```sh
git clone https://github.com/jovanfrandika/irie && cd irie
cargo install --path . --locked
```

## Set up your Spotify app

irie talks to Spotify through your own (free) developer app:

1. Open the [Spotify developer dashboard](https://developer.spotify.com/dashboard),
   log in and accept the terms.
2. **Create app**: any name and description. Under **APIs used**, tick
   **Web API** and **Web Playback SDK**. Add both of these **Redirect URIs**:
   - `https://irie.frandika.com/callback`: a page that hands the login back
     to irie, and also works when irie runs over SSH (you paste the link)
   - `http://127.0.0.1:8989/login`: irie's local listener
3. Copy the **Client ID**. You don't need the client secret, because irie uses PKCE.
4. Put it in your config (see [Configuration](#configuration) for where):
   ```toml
   client_id = "your-client-id"
   redirect_uri = "https://irie.frandika.com/callback"   # optional; defaults to the local listener
   ```
5. Run `irie login`, then `irie`.

New apps start on Spotify's **Personal** tier: only you and up to 5 accounts
you add under **User Management** in the dashboard can use them, and they share
one request quota. Use the same client ID on all your machines; each one logs in
separately.

## Usage

```sh
irie          # open the player
irie login    # log in again / switch account
irie logout
```

### Keys

| Key | Action |
| --- | --- |
| `1`–`8`, `tab` | switch view |
| `space` | play / pause |
| `n` / `p` | next / previous |
| `←` `→` (or `,` `.`) | seek 10 s |
| `+` / `-` | volume by 5% |
| `[` / `]` | volume by 1% |
| `V` | type an exact volume |
| `s` / `r` | shuffle / cycle repeat |
| `d` | choose playback device, or move the player to this window |
| `v` | cycle visualizer style |
| `T` | cycle color theme |
| `L` | switch between the visualizer and lyrics / transcript |
| `↑` `↓` | (lyrics) scroll; synced lyrics follow the song again after a few seconds |
| `f` | (lyrics) follow the song, or stay put |
| `F` | find the right lyrics for the song and remember the pick |
| `c` | copy the song's lyrics to the clipboard |
| `/` | search |
| `j` `k` `↑` `↓` `g` `G` | move in lists |
| `enter` | play / open |
| `a` | add to queue |
| `*` | add the song to Liked Songs, or remove it |
| `m` | add the song to a playlist, or to a new one |
| `C` | create a playlist |
| `x` | (Queue) remove the song |
| `K` / `J` | (Queue) move the song up / down |
| `A` / `B` | go to the track's artist / album |
| `P` | play the whole page (album, artist, playlist), or continue an audiobook |
| `S` | save songs you played as a playlist |
| `esc` | back |
| `←` `→` (or `h` `l`) | (Profile) switch between top artists, top tracks and recently played |
| `t` | (Profile) change time range |
| `R` | refresh a list; in an Explore list, make a new one |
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
irie volume 37                 # or +5, -3; no number shows it; irie's own
                               # player remembers it for next time
irie queue                     # show the queue
irie queue add is this love    # search and queue the top match
irie me                        # profile + top artists/tracks
irie playlists
irie devices
```

## Configuration

The config lives at `~/Library/Application Support/irie/config.toml` (macOS)
or `%APPDATA%\irie\config\config.toml` (Windows). Set `IRIE_CONFIG_DIR` to use
a different directory. `client_id` is required; everything else is optional.
See [`config.example.toml`](config.example.toml) for every setting.

Your login token is saved with `0600` permissions in the same directory.

### Themes

Press `T` to go through them while irie runs, or set `theme` in the config.
irie remembers the last one, and the visualizer style, in the config.

| Theme | Look |
| --- | --- |
| `dark` (default) | colors on your terminal's own background |
| `light` | dark text on an off-white background |
| `halftone-dark` | monochrome ink on your terminal's background; the visualizer is shaded with dot patterns |
| `halftone-light` | black ink on newsprint-colored paper, with the same dot shading |
| `ember` | warm orange on dark brown |
| `ocean` | cyan on deep blue |
| `forest` | leaf green on dark moss |
| `sakura` | deep pink on pale blossom (light) |
| `auto` | colors from the current cover art; accents lift gently on the beat |

`auto` feels the beat from the same audio as the visualizer, so on macOS and
only while irie is the playing device. Elsewhere it still follows the cover.

## How playback works

irie starts a small helper process (`irie player-host`) that hosts Spotify's
Web Playback SDK in a hidden system web view, from
`https://irie.frandika.com/player`. It has no window or Dock icon, and it exits
when irie exits.

## Play history

Spotify only tells apps about your last 50 plays, so while irie is open it
copies them every 20 minutes into `history.jsonl`, next to `config.toml`. This
includes songs played on your other devices. The file stays on your computer.

Press `S` in irie, or use the command line:

```sh
irie history                                          # songs played today
irie history --from "yesterday 20:00" --to 23:00
irie history save "Friday night" --from 21:00 --to 02:00
irie history sync                                     # copy new plays now
irie history clear                                    # delete the record
```

Times can be `14:00`, `today`, `yesterday 20:00`, `3h` (ago), `2026-12-10` or
`2026-12-10 20:00`. If you own a playlist with that name, the songs it doesn't
have yet are added to it; otherwise irie creates a private one.

If you play more than 50 songs while irie is closed, the older ones are missed.
Podcasts and audiobooks aren't recorded. To turn it off, set `history = false`.

## Notes and limitations

- **Visualizer**: Spotify no longer offers audio analysis to third-party apps,
  and the player's audio is DRM-protected, so irie taps its own player's output
  with a Core Audio process tap (macOS 14.2+). The first time, macOS asks
  whether **irie** may record audio. It only ever listens to its own player,
  and nothing is recorded or sent anywhere. If you dismissed the prompt, allow
  irie under System Settings → Privacy & Security → Screen & System Audio
  Recording → System Audio Recording Only.
- **Podcast transcripts**: Spotify's API has none, and many podcasts don't
  publish one. Ads that Spotify or the host inserts can shift the timing.
- **Audiobooks**: Spotify only plays chapters you've bought or that your plan
  includes, plus some samples. irie can't unlock the rest. Press `enter` twice
  on a locked chapter to try it anyway. There are no transcripts, so Now
  Playing shows the book's description.
- **Jam**: Spotify has no public API for Jams, so irie doesn't support them.
  Start a Jam from the Spotify app; its queue shows up in irie.
- **Linux**: Linux's web views can't play Spotify's protected audio, so there
  are no Linux builds.
- **Spotify limits for Personal-tier apps**: some data isn't available (such as
  your plan, country and followers, or an artist's top tracks), and requests
  share one quota. irie backs off when Spotify asks it to.
- No social features (friend activity, messaging) by design.

## Development

```sh
cargo run            # debug build
cargo test           # unit tests + headless UI render test
cargo clippy --all-targets -- -D warnings
```

Code map: `webplayer.rs` / `webhost.rs` (the web player and its helper) ·
`capture.rs` (Core Audio tap) · `tap.rs` + `visualizer.rs` (audio buffer, FFT) ·
`api.rs` (Web API) · `app.rs` (state + input) · `ui.rs` (rendering) ·
`auth.rs` / `oauth.rs` (login) · `lyrics.rs` · `transcript.rs` · `history.rs` · `touchbar.rs` · `theme.rs`.

## License

[Apache 2.0](LICENSE)
