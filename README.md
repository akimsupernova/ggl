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

https://github.com/user-attachments/assets/997183c7-e3d0-4b19-8db6-74ad5453714d

---

# Glassveil Games Launcher

A game launcher for Linux, written in Rust with GTK4.
It runs Windows games through Proton and native Linux games directly.

## Features

- Library shelf with cover art and a full-screen background for the selected game
- Windows games through any installed Proton, native Linux games without Proton
- One-line box for environment variables and a command prefix, for example
  `WINEDLLOVERRIDES="dinput8=n,b" gamemoderun`
- Playtime per game, launch counter and a game history
- Custom profile: display name, title badge and profile picture
- Search, keyboard control and fullscreen
- Epic Games: log in from the Profile tab
- Downloads tab
- Auto fill for cover and background from Epic and the Steam store

## Install (Arch Linux)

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

## Epic Games

Epic support uses [Legendary](https://github.com/legendary-gl/legendary), so install the
`legendary` package first.

1. Open the Profile tab and press **Open Epic login page**.
2. Sign in, then copy the **authorization code** value from the page (or the whole page text)
   and paste it into the launcher.
3. Your games appear in the Library after a short sync. Select one and press download/play,
   progress is shown in the Downloads tab. Games are installed in `~/GGL/games/`.

Removing any games from the launcher deletes its prefix but keeps the game files. **Make sure to delete the game files manually if you want to free up space.**

Artwork is looked up on the Steam store with `curl` and can be switched off in Settings.

## Keys

| Key | Action |
| --- | --- |
| Left / Right | Choose a game |
| Enter | Play the selected game |
| / | Search |
| Ctrl+N | Add a game |
| F11 | Toggle fullscreen |
| Right-click a tile | Edit or remove the game |

## Command box

Leading `KEY=VALUE` tokens become environment variables. Anything after is
run as a prefix before the game (or before Proton for Windows games).

## Where things live

- Config and profile: `~/.config/glassveil-games-launcher/config.json`
- Library and history: `~/.local/share/glassveil-games-launcher/library.json`
- Wine prefixes: `~/GGL/prefixes/`
- Epic game installs: `~/GGL/games/`
- Downloaded artwork: `~/.local/share/glassveil-games-launcher/artwork/`
- Game logs: `~/.local/share/glassveil-games-launcher/logs/`
- Proton is detected in Steam's `compatibilitytools.d` and `steamapps/common`
  (native and Flatpak) and in `/usr/share/steam/compatibilitytools.d`.

## Development

```bash
cargo run
cargo test
```
