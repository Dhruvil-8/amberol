Amberol
=======

![Application icon](./data/icons/hicolor/scalable/apps/io.bassi.Amberol.svg)

A small and simple sound and music player that is well integrated with GNOME.

This fork builds on **Amberol 2025.1** (by Emmanuele Bassi) while keeping its
clean, lightweight GNOME design — adding the everyday playback and playlist
features that upstream intentionally leaves out.

![Full UI](./data/screenshots/amberol-full.png)
![Compact UI](./data/screenshots/amberol-compact.png)

Enhancements in this fork (based on Amberol 2025.1)
---------------------------------------------------

* **Playback speed (`0.5×–2.0×`)** — Pitch-preserving speed (`scaletempo`, with SoundTouch fallback), slider popover, presets, and shortcuts (`[`, `]`, `Backspace`).
* **10-band Equalizer & smooth fade-in** — Presets (Flat, Bass, Vocal, Rock, EDM), persisted in GSettings.
* **Filename metadata fallback** — Shows clean titles (and artist before ` - `) for untagged audio files.
* **Playlists & queue control** — Save/open/append portable `.m3u` (`#EXTINF`, relative paths), **Save as Playlist…** and **Play Selected Next** buttons, drag-and-drop & Move Up/Down reordering, right-click menu.
* **Polish** — Remembers last song/position, total playlist duration, missing-file notice on `.m3u` load, and overflow-safe scrolling titles.

Building from source (Debian 13 / Ubuntu)
-----------------------------------------

Runtime dependencies:

    sudo apt install gstreamer1.0-plugins-base gstreamer1.0-plugins-good \
      gstreamer1.0-plugins-bad gstreamer1.0-plugins-ugly gstreamer1.0-libav ffmpeg

Build dependencies:

    sudo apt install meson ninja-build cargo libgtk-4-dev libadwaita-1-dev \
      libgstreamer1.0-dev libgstreamer-plugins-base1.0-dev \
      libgstreamer-plugins-bad1.0-dev libgstreamer-gl1.0-dev gettext

Build and install to `~/.local`:

    meson setup build --prefix="$HOME/.local"
    ninja -C build && meson install -C build

Flatpak builds
--------------

The recommended way of installing Amberol is through Flatpak. If you don't have
Flatpak installed, you can get it from [the Flatpak website](https://flatpak.org/setup).

You can install stable builds of Amberol from [Flathub](https://flathub.org)
by using this command:

    flatpak remote-add --if-not-exists flathub https://flathub.org/repo/flathub.flatpakrepo
    flatpak install flathub io.bassi.Amberol

<a href="https://flathub.org/apps/details/io.bassi.Amberol"><img src="https://flathub.org/api/badge?svg&locale=en" width="200"/></a>

Getting in touch
----------------

If you have questions about Amberol, you can join the [`#amberol:gnome.org`](https://matrix.to/#/#amberol:gnome.org)
channel on Matrix, or use the [GNOME Discourse instance](https://discourse.gnome.org/c/applications/7).

Contributing
------------

Please, see the [contribution guide](./CONTRIBUTING.md) if you wish to report
and issue, fix a bug, or implement a new feature.

How to obtain debugging information
-----------------------------------

Run Amberol from your terminal using:

    RUST_BACKTRACE=1 RUST_LOG=amberol=debug flatpak run io.bassi.Amberol

to obtain a full debug log.

Translations
------------

Amberol is translated on the [GNOME translation platform](https://l10n.gnome.org/module/amberol).

You should contact the coordinator of [the localization team for your language](https://l10n.gnome.org/teams/)
if you have questions.

For more information, please see the [GNOME Translation Project wiki](https://wiki.gnome.org/TranslationProject).

Code of conduct
---------------

Amberol follows the GNOME project [Code of Conduct](./code-of-conduct.md). All
communications in project spaces, such as the issue tracker or
[Discourse](https://discourse.gnome.org) are expected to follow it.

Why is it called "Amberol"?
---------------------------

The name comes from the the [Blue Amberol
Records](https://en.wikipedia.org/wiki/Blue_Amberol_Records), a type of cylinder
records made of (blue) nitrocellulose, capable of playback durations of around
four minutes, just about the length of the average song since 1990.

Copyright and licensing
-----------------------

Copyright 2022  Emmanuele Bassi

Amberol is released under the terms of the GNU General Public License, either
version 3.0 or, at your option, any later version.
