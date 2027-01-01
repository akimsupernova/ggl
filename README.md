<p align="center">
  <img src="icon/glassveil-gaming.png" alt="Glassveil logo" width="120">
</p>

<h1 align="center">Glassveil Games Launcher</h1>

<p align="center">
    Game launcher for Linux, written in Rust with GTK4.
</p>

<p align="center">
  <a href="https://github.com/akimsupernova"><img src="https://img.shields.io/badge/GitHub-akimsupernova-181717?style=for-the-badge&logo=github&logoColor=white" alt="GitHub"></a>
  <a href="https://instagram.com/akimpng"><img src="https://img.shields.io/badge/Instagram-Follow-E4405F?style=for-the-badge&logo=instagram&logoColor=white" alt="Instagram"></a>
</p>

<p align="center">
  <a href="https://patreon.com/powdurst"><img src="https://img.shields.io/badge/Patreon-Support-F96854?style=for-the-badge&logo=patreon&logoColor=white" alt="Support on Patreon"></a>
  <a href="https://ko-fi.com/akimpng"><img src="https://img.shields.io/badge/Ko--fi-Support_me-FF5E5B?style=for-the-badge&logo=ko-fi&logoColor=white" alt="Support on Ko-fi"></a>
</p>

<p align="center">
  <img src="preview1.png" alt="Glassveil Shell desktop preview" width="100%">
</p>

---

A game launcher for Linux, written in Rust with GTK4.
It runs local games: Windows games through Proton and native Linux games directly.

## Features

- Run Windows games through any installed Proton, and native Linux games without Proton
- One-line box for environment variables and a command prefix, for example
  `WINEDLLOVERRIDES="dinput8=n,b" gamemoderun`
- Playtime, launch counter and game history
- Custom profile: display name, title badge and profile picture

## Privacy

Glassveil Games Launcher is built to stay out of your way and keep your data yours.

- **No ads.** There is nothing to buy, nothing promoted and no banners inside the launcher.
- **No telemetry.** No analytics, no usage tracking and no crash reports are collected or sent anywhere.
- **No auto update.** The launcher never checks for or installs updates on its own.
  You decide when to upgrade by installing a new release yourself.
- **All data is stored locally.** Your config, profile, library, playtime, history, artwork and logs
  live in your home directory (see [Where things live](#where-things-live)). Nothing is uploaded
  and there is no account or cloud service.
- **Lightweight.** It uses around 250 MB of RAM on average.
- **Free and open source.** Released under the [Apache License 2.0](LICENSE).

### What does connect to the internet

The launcher only talks to the network when you use a feature that needs it:

- **Artwork lookup** (optional, off by default): cover and background images can be fetched from
  the Steam store with `curl` when you enable it in Settings.

## Dependencies

Install needed dep:
```bash
yay -S --needed xdg-desktop-portal-gtk
```

If you don't have `yay` install:
```bash
sudo pacman -S --needed base-devel git
git clone https://aur.archlinux.org/yay.git
cd yay
makepkg -si
```

## Install GGL

### Option 1: Precompiled package

Download the latest `glassveil-games-launcher-*-x86_64.pkg.tar.zst` from the
[Releases page](https://github.com/akimsupernova/ggl/releases/latest).

```bash
sudo pacman -U glassveil-games-launcher-*-x86_64.pkg.tar.zst
```

Replace the file name with the version you downloaded.

### Option 2: Build from source

```bash
sudo pacman -S --needed base-devel git rust gtk4
git clone https://github.com/akimsupernova/ggl
cd ggl
makepkg -f
sudo pacman -U glassveil-games-launcher-*-x86_64.pkg.tar.zst
```

## Keys

| Key | Action |
| --- | --- |
| Left / Right | Choose a game |
| Enter | Play the selected game |
| / | Search |
| Ctrl+N | Add a game |
| F11 | Toggle fullscreen |
| Right-click a tile | Edit or remove the game |

Removing a game never deletes its files from disk. It only deletes its Proton prefix,
cached artwork and its entry in the library.

## Command box

Leading `KEY=VALUE` tokens become environment variables. Anything after is
run as a prefix before the game (or before Proton for Windows games).

## Where things live

- Config and profile: `~/.config/glassveil-games-launcher/config.json`
- Library and history: `~/.local/share/glassveil-games-launcher/library.json`
- Wine prefixes: `~/GGL/prefixes/`
- Downloaded artwork: `~/GGL/artworks/`
- Game logs: `~/GGL/logs/`
- Temporary Proton downloads: `~/GGL/downloads/`
- Proton: drop the extracted folder (for example `proton-wineland-11.0-20261202`) into
  `~/GGL/tools/`
- Proton is also detected in Steam's `compatibilitytools.d` and `steamapps/common`
  (native and Flatpak) and in `/usr/share/steam/compatibilitytools.d`
- Settings → Cleanup removes all Proton logs, useless artwork, and leftover temp files

## Development

```bash
cargo run
cargo test
```
