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
- PLAY turns into STOP while a game runs, even for launchers that hand over to another process
- Custom profile: display name, title badge and profile picture
- Search, keyboard control and fullscreen

## Install (Arch Linux)

### Option 1: Precompiled package

Download the latest `glassveil-games-launcher-*-x86_64.pkg.tar.zst` from the
[Releases page](https://github.com/akimsupernova/ggl/releases/latest).

```bash
sudo pacman -U glassveil-games-launcher-0.2.0-1-x86_64.pkg.tar.zst
```

Replace the file name with the version you downloaded.

### Option 2: Build from source

```bash
sudo pacman -S --needed base-devel git rust gtk4
git clone https://github.com/akimsupernova/ggl
cd ggl
makepkg -f
sudo pacman -U glassveil-games-launcher-0.2.0-1-x86_64.pkg.tar.zst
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

## Command box

Leading `KEY=VALUE` tokens become environment variables. Anything after them is
run as a prefix before the game (or before Proton for Windows games).

## Where things live

- Config and profile: `~/.config/glassveil-games-launcher/config.json`
- Library and history: `~/.local/share/glassveil-games-launcher/library.json`
- Wine prefixes, one per game: `~/.local/share/glassveil-games-launcher/prefixes/`
- Game logs, one per game: `~/.local/share/glassveil-games-launcher/logs/`
- Proton is detected in Steam's `compatibilitytools.d` and `steamapps/common`
  (native and Flatpak) and in `/usr/share/steam/compatibilitytools.d`.

## Development

```bash
cargo run
cargo test
```
