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

A game launcher for Linux, written in Rust with GTK4.
It runs Windows games through Proton and native Linux games directly.

## Features

- Run Windows games through any installed Proton, and native Linux games without Proton
- One-line box for environment variables and a command prefix, for example
  `WINEDLLOVERRIDES="dinput8=n,b" gamemoderun`
- Playtime per game, launch counter and a game history
- Custom profile: display name, title badge and profile picture
- Epic Games support through Legendary: log in from the Profile tab
- Auto fill for cover and background from Epic and the Steam store

## Privacy

Glassveil Games Launcher is built to stay out of your way and keep your data yours.

- **No ads.** There is nothing to buy, nothing promoted and no banners inside the launcher.
- **No telemetry.** No analytics, no usage tracking and no crash reports are collected or sent anywhere.
- **No auto update.** The launcher never checks for or installs updates on its own.
  You decide when to upgrade by installing a new release yourself.
- **All data is stored locally.** Your config, profile, library, playtime, history, artwork and logs
  live in your home directory (see [Where things live](#where-things-live)). Nothing is uploaded
  and there is no account or cloud service.
- **Lightweight.** It uses around 200 MB of RAM on average.
- **Free and open source.** Released under the [MIT License](LICENSE).

### What does connect to the internet

The launcher only talks to the network when you use a feature that needs it:

- **Epic Games** (optional): login, library sync and downloads are handled by
  [Legendary](https://github.com/legendary-gl/legendary), which talks to Epic directly.
  The launcher does not see or store your Epic password.
- **Artwork lookup** (optional): cover and background images are fetched from the Steam store with
  `curl`. You can switch this off in Settings.

## Dependencies

Install needed dep:
```bash
yay -S --needed steam protonplus xdg-desktop-portal-gtk legendary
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

## Play
1. Install Proton with `protonplus` this just for windows games
2. Open Glassveil Games Launcher, go to **Settings** and select your proton build
3. Login to your Epic Games account (optional)
4. Download the game and play enjoy!

## Epic Games

Epic support uses [Legendary](https://github.com/legendary-gl/legendary), make sure you install `legendary`.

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
