# World of Soulscraft Companion

![World of Soulscraft](assets/banner.png)

Windows app for the WoW Forever addon **[World of Soulscraft](https://www.curseforge.com/wow/addons/world-of-soulscraft)**. It puts your times on the shared leaderboard, brings the leaderboard into the game and backs up your saves. The addon also works without it.

**[Download the latest version](../../releases/latest)** (`WorldOfSoulscraft-Companion-Setup.exe`, Windows 10 and 11, 64-bit)

Deutsche Anleitung: [LIESMICH.md](LIESMICH.md)

## Install

1. Install [World of Soulscraft from CurseForge](https://www.curseforge.com/wow/addons/world-of-soulscraft) and log in with a character once.
2. Download the setup and run it. It needs no administrator rights.
3. Open the app and sign in with Discord or Twitch.
4. Type `/reload` in the game. The leaderboard is there.

The setup is not signed, so Windows may show "Windows protected your PC". Click **More info**, then **Run anyway**. Each release lists the SHA-256 of its setup file, and you can see how it was built under [Actions](../../actions).

The app tells you when there is a new version and shows what changed. Click **Install now** and it updates and restarts itself. In the settings you can let it install updates on its own while WoW is closed. Version 1.0.0 cannot do this yet: run the new setup once. Your settings stay.

## What it does

- Reads the save file WoW writes on `/reload` and logout, uploads your entry and fetches the leaderboard. The game shows it after the next `/reload`
- Keeps copies of your save files: the three newest, and the last one of each day for ten days. You can restore them in the app while WoW is closed
- Stays next to the clock when you close the window, if you like. It can start with Windows
- Speaks English, German, French, Spanish, Italian, Portuguese, Russian, Korean and Chinese (simplified and traditional)

It does not read WoW's memory and does not press any keys.

## Your data

The app sends your Soulscraft entry and those of your co-op partners: soul ID, Soulscraft name, class and times. It sends no WoW account and no character name. From your sign-in the server keeps an encrypted ID number, no name and no e-mail. Uploads, sign-ins and errors are logged for 90 days, without IP addresses. At startup and once a day the app asks GitHub for a new version, and GitHub sees your IP address when it does. **Delete my data** in the app removes your entry from the server.

## Something is broken?

Right-click the icon next to the clock and choose **Send error report**. You get a code. Post it in an [issue](../../issues) or on [CurseForge](https://www.curseforge.com/wow/addons/world-of-soulscraft) and say what happened. The log leaves out sign-in data and the names of your Windows user, WoW account and characters. **Open log folder** shows you what is in it.

## Uninstall

Windows Settings → Apps → World of Soulscraft Companion. Your settings and save backups stay in `%APPDATA%\SoulscraftApp` and `%LOCALAPPDATA%\SoulscraftApp`. Delete those folders if you no longer need them.

## For developers

Players only need the setup from the download page. To build the app yourself:

```
cargo build --release
iscc installer\setup.iss
```

Building needs Rust and Inno Setup 6.7. Licenses of the libraries and fonts used: [THIRD_PARTY_NOTICES.txt](THIRD_PARTY_NOTICES.txt).

World of Warcraft is a trademark of Blizzard Entertainment. This project is not affiliated with Blizzard.
