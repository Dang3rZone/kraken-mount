<p align="center"><img src="docs/logo.png" width="128" alt="Kraken Mount"></p>

Runs on a jailbroken PS5 and mounts games from the internal SSD, the M.2 drive and USB drives: each game gets
its own home-screen tile without being installed. It reads debug FPKG (`.pkg`), game folders (plain, or packed
into `zstd` or `LZ4` asset packs) and `exfat`, `ffpkg`, `ffpfs` and `ffpfsc` images.

## Features

- **Every mount format**: debug FPKG, plain and packed game folders, and the images that ShadowMount+'s tools
  and PS5 Dump Forge make, mounted read-only. For large, demanding games, install the FPKG natively to the
  internal SSD instead.
- **Library**: every game found on the console's drives, with covers, search and drive filters, and the
  games installed on the console beside them.
- **Console installer**: FPKG games, patches and DLC install through the console's own installer.
- **Backports**: a `backports/<TITLE_ID>` folder is applied at launch, to installed games too.
- **ampr-emu-ng bundled**, plus the DLC and PlayGo emulators for games that need them and ship none.
- **Fan control**: a fan target temperature while a game runs or all the time, with per-game targets.
- **Crash reports**: the last crash of each game, with an issue report one button away.
- **ShadowMount+ API**: launchers such as Playden and RecompStore work with it.
- **Self-update** from GitHub, and a ps5-payload-manager catalog.

## Download and run

- **Load it**: download `kraken-mount.elf` from [Releases](https://github.com/quer3q/kraken-mount/releases)
  and send it to elfldr's port 9021 (`nc -w 3 <ps5-ip> 9021 < kraken-mount.elf`) or load it with
  payload-manager. ShadowMount+ must not be running; Kraken Mount waits until it stops. Kraken Mount starts
  without kstuff, but fake-signed games need kstuff to start, and Kraken Mount shows a notification when one
  fails to start without it.
- **Add games**: put each game in a scan root, or in a folder directly inside one (for example
  `/data/homebrew/rpg/<game>`). Deeper folders are not scanned, and a drive root only takes games placed
  directly in it:
  - internal SSD: `/data/homebrew`, `/data/etaHEN/games`
  - M.2 or extended drive (`/mnt/ext0`, `/mnt/ext1`): `homebrew`, `etaHEN/games` or the drive root
  - USB drive (`/mnt/usb0` to `/mnt/usb7`): `homebrew`, `etaHEN/games` or the drive root

  Each game gets a "<name> registered" notification and its own home-screen tile.
- **Open the UI** from the "Kraken Mount" home-screen tile, or in any browser on the same network:
  `http://<ps5-ip>:8097`.
- **Keep it updated with [ps5-payload-manager](https://github.com/itsPLK/ps5-payload-manager)**: add
  `https://github.com/quer3q/kraken-mount/releases/latest/download/payloads.json` as a custom
  repository. Each published release carries that catalog (the `.elf` and its SHA-256, which the manager
  checks on every download); `latest` is the newest release that is not a pre-release. Kraken Mount's own
  **Update** does not change the manager's copy: if the manager loads Kraken Mount at boot, it starts the
  version the manager last installed, so update it in the manager too.

## Web UI

The screens are Library, Install, Backports, Storage, Hidden, Files, Fan and Settings. The Hidden screen lists the
games hidden through the `exclude` setting, with **Unhide**. The Files screen browses the scan folders: **Exclude**
keeps a folder or file out of the scan, **Include** brings one back, even inside an excluded folder (the `include` setting).
Each entry's **⋯** shows its size and has **Rename**, **Move** (within the same drive) and **Delete**. Kraken Mount never
touches its own data, a mounted image or the game that is running.

When a game crashes, its game sheet shows the last crash and a **Report** button that builds an issue
report. Crashes are kept in `/data/krakenmount/crashes.json`.

## Installing to the console

FPKG games install from their game sheet in the Library (**Install**), and the Install tab lists the patch
and DLC `.pkg` files found in the scan roots. Both send the `.pkg` to the console's installer. The Install
tab appears while something is queued, installable or kept, and shows the queue and the results. A patch
needs its game installed first. Installing needs fpkg-enable and ppr-patch loaded, along with kstuff.

With the `install_delete_source` setting (the Install tab's checkbox, off by default), Kraken Mount deletes
the source `.pkg` once the install is done.

Games installed on the console (`/user/app`, extended storage) show in the Library too. Kraken Mount never
mounts, hides or deletes them.

## Backports

Put the backport files in a folder `backports/<TITLE_ID>*` in any scan root: `/data/homebrew/backports` or
`/data/etaHEN/games/backports` on the internal SSD, and with the default roots `<drive>/backports`,
`<drive>/homebrew/backports` or `<drive>/etaHEN/games/backports` on a USB or M.2 drive. Kraken Mount looks
in the game's own root first (the first root for a game installed on the console), then in the other roots,
then in `/data/homebrew/backports`. The `backports` setting (on by default) applies them.

A game installed on the console takes the whole backport too. Its lib dir goes into the fakelib, and NSFS
redirects put its other files into the game's `/app0` at each launch; the install itself does not change.
The Backports screen lists these folders with **Delete**.

## ampr-emu-ng

[ampr-emu-ng](https://github.com/quer3q/ampr-emu-ng) comes bundled, and Kraken Mount installs it into
`/data/krakenmount/ampr/` at start. To run another build, put its `libSceAmpr.sprx` there; it stays until
you delete it.

A game installed on the console uses ampr-emu-ng only with the `ampr_installed` setting, which is off by
default and can be set per game in the game sheet. While it is off, the game's own `libSceAmpr.sprx` stays
out (the install's copy is hidden at launch through NSFS, and the backport's is dropped), so the system's
runs. An internal debug FPKG install whose package carries its own ampr emulator always runs through
ampr-emu-ng, because on the system's AMPR it hangs the console. The game sheet locks the switch on for it.

## DLC and PlayGo emulators

A game that needs the DLC or PlayGo emulator and ships none gets the bundled one in its fakelib (setting
`add_emulators`, on by default). Kraken Mount keeps a game's own copy unless it is a known older release of
the bundled one, which it upgrades. The PlayGo stub can be turned off per game in the game's details. See
[DLC emulator](docs/dlcemu.md) and [PlayGo stub](docs/playgo.md).

## Fan control

The Fan screen sets the console's fan target temperature (setting `fan_on`, off by default). You can pick a
preset or a custom value, apply it only while a game runs or all the time, and set targets per game; a live
chart shows the temperatures. Kraken Mount writes the console's own value back when the game exits and when
Kraken Mount itself stops.

## Launchers

Launchers on the console that use ShadowMount+'s API, such as Playden and RecompStore, work with Kraken
Mount. It answers that API on port 8097 and on `127.0.0.1:10101`.

## Updates

At start, Kraken Mount checks GitHub for the latest release. When a newer one is out, the web UI shows
"Kraken Mount <version> is available". **Update** downloads it and sends it to elfldr (port 9021), and the
new copy takes over. Close the running game first.

## Files

Kraken Mount keeps game caches in `/data/krakenmount/caches/<TITLE_ID>`, its settings in
`/data/krakenmount/config.toml` and its log in `/data/krakenmount/kraken.log`.

## Build

The payload builds in Docker with `ps5/build.sh`; the output is `target/ps5/kraken-mount.elf`.

See [AGENTS.md](AGENTS.md) for the layout and the rules, and [DESIGN.md](DESIGN.md) for the paths, settings,
cache rules and web API.

## Thanks

Big thanks to **[drakmor](https://github.com/drakmor)**, author of
**[ShadowMountPlus](https://github.com/drakmor/ShadowMountPlus)**: home-screen registration, the fakelib
sandbox overlay, backports, image mounts and the fan control are ported from it.

Thanks again to **[drakmor](https://github.com/drakmor)** for the two bundled emulators.
**[dlc_emu](https://github.com/drakmor/dlc_emu)** (`libSceAppContent.sprx`,
`libSceNpEntitlementAccess.sprx`, `libSceGameUpdate.sprx`) is added to a game's fakelib when the game has a
`dlc_emu.ini` at its root. **[pgo_stub](https://github.com/drakmor/pgo_stub)** (`libScePlayGo.sprx`) is
added when the game's `eboot.bin` imports `libScePlayGo` and the game ships none. A known older release the
game ships is upgraded; any other copy is kept.

Thanks to **[ps5-payload-sdk](https://github.com/ps5-payload-dev/sdk)** for the PS5 toolchain, and to
**[ps5-dump-forge](https://github.com/quer3q/ps5-dump-forge)** for the console install path
(`ps5/installer.c`), the build setup, the self copy, the home-screen tile, the toasts and the image readers.

## License

GPL-3.0-or-later (`LICENSE`). Third-party notices are in `THIRD_PARTY_NOTICES`.
