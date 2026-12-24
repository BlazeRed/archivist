# Archivist

<p align="center">
  <img src="screenshots/timeline.png" alt="Archivist Timeline" width="800" />
</p>

<p align="center">
  <img alt="Platform" src="https://img.shields.io/badge/platform-Linux%20%7C%20Windows%20%7C%20macOS-0084C5">
  <img alt="Tauri" src="https://img.shields.io/badge/Tauri-v2-24C8D8?logo=tauri&logoColor=white">
  <img alt="Rust" src="https://img.shields.io/badge/Rust-stable-CE422B?logo=rust&logoColor=white">
  <img alt="React" src="https://img.shields.io/badge/React-19-61DAFB?logo=react&logoColor=white">
  <a href="LICENSE"><img alt="License: GPL-3.0-or-later" src="https://img.shields.io/badge/license-GPL--3.0--or--later-blue?logo=gnu&logoColor=white"></a>
</p>

<p align="center"><em>Your media, organized locally. No cloud. No accounts. No subscription.</em></p>

Archivist is a desktop media archive organizer that imports, indexes, and browses your photos and videos in a clean folder layout on disk — entirely offline, with no external services.

## Screenshots

<table>
  <tr>
    <td><img src="screenshots/timeline-filters.png" alt="Timeline" /></td>
    <td><img src="screenshots/import.png" alt="Import Wizard" /></td>
  </tr>
  <tr>
    <td align="center"><em>Timeline — browse by date with filters</em></td>
    <td align="center"><em>Import — source → destination with duplicate detection</em></td>
  </tr>
  <tr>
    <td><img src="screenshots/detail.png" alt="Fullscreen viewer" /></td>
    <td><img src="screenshots/groups.png" alt="Groups" /></td>
  </tr>
  <tr>
    <td align="center"><em>Viewer — fullscreen with EXIF metadata panel</em></td>
    <td align="center"><em>Groups — logical collections, no extra folders</em></td>
  </tr>
  <tr>
    <td><img src="screenshots/map.png" alt="Map" /></td>
    <td><img src="screenshots/dark-theme.png" alt="Dark theme" /></td>
  </tr>
  <tr>
    <td align="center"><em>Map — photos placed by GPS location</em></td>
    <td align="center"><em>Light and dark theme</em></td>
  </tr>
</table>

## What Archivist is (and isn't)

**Archivist turns scattered photos and videos into an organized archive, in the folder you choose.** The archive is the product: ordinary files in ordinary folders that belong to you and stay readable without Archivist.

- **Not a photo hub** — no server, no device sync, no automatic phone backup. You decide what goes in, and when.
- **Not a gallery first** — the timeline, map, groups, and favourites are there to help you navigate and check your archive.

The closest app to Archivist is [Lap](https://github.com/julyx10/lap): also open source, local and for the desktop. Lap is a full photo manager that works on the folders you already have, with AI search, tags and faces. Archivist does less, on purpose: it copies scattered files into one tidy archive with a fixed layout. If you want to manage and browse your library every day, Lap is a better fit. The two can also work together: Lap can open the folders Archivist creates.

If you want an always-on service that collects photos from all your devices, look at a photo server such as [Immich](https://immich.app).

## Why Archivist?

- **100% local** — all data stays on your machine, zero telemetry, works fully offline
- **Duplicate-proof** — SHA-256 hash detection; re-importing the same photo is a no-op
- **Non-destructive** — always copies on import, never moves; originals untouched
- **Clean disk layout** — `YYYY/MM - MonthName/` folders you can browse without the app
- **Fast** — Rust backend with parallel processing and a thumbnail cache

## Download

Grab the latest installer from [**GitHub Releases**](../../releases/latest).

| Platform | Installer |
|----------|-----------|
| Linux    | `.deb`, `.AppImage` |
| Windows  | `.msi`, `.exe` (NSIS) |
| macOS    | `.dmg` (Intel + Apple Silicon) |

## Features

### Import
- **One page, source → destination** — pick the source (folder or files, drag-and-drop or button) and the destination in any order; the destination defaults to the open archive but can be any other archive
- **Automatic analysis** as soon as both are set; changing the destination only re-plans, hashes are reused
- **Date detection**, in this order — capture date (EXIF, then XMP), date in the filename, date inside the video or EXIF modify date, and the file's own date as last fallback
- **SHA-256 duplicate detection** — re-importing the same file is a no-op
- **Nothing left out silently** — unsupported and unreadable files are listed before and after the import
- **Group on import** — when importing a folder, optionally create a group with its media
- **Conflict review** — choose a resolution per item or apply one to all, before anything is copied
- **Completion summary** with stats and an error list; source cleanup is an optional action that always asks for confirmation

### Timeline
- Browse all archived media in chronological order with sticky month headers
- **Media type filter** — All / Images / Videos toggle
- Year-range slider and month filter for narrowing the view
- **No Date** filter for media with no date metadata
- Filter by group membership
- **Preview panel** on the right (resizable) with metadata, dimensions, file size, group membership, favourite toggle and **Show in Folder**
- **Keyboard navigation** — arrows to move, Enter to open, Esc to step back
- Multi-select with a floating action bar (favourite, add to group, move to trash)

### Fullscreen viewer
- Full-window view with previous / next navigation
- Metadata panel on demand (EXIF, location with a link to the map)
- **Edit the date taken** from the pencil on the metadata row — the file moves to the matching `YYYY/MM` folder, and rescan never overrides a date you set

### Videos
- Full video playback in the preview and viewer
- Duration displayed on thumbnail
- On-demand transcoding for formats not natively supported by the browser

### Map
- Media with GPS coordinates shown as pins, clustered when zoomed out
- Click a pin to see its photos
- Map background needs a connection; your photos never leave your device

### Favourites
- Star any media from the preview, the viewer or a multi-selection
- Dedicated Favourites page for quick access

### Groups
- Create named logical collections — no physical folders created on disk
- Add media from a full-screen picker that mirrors the timeline layout
- Remove individual items from a group, choose the cover image
- Move items to another group, or merge two groups
- **Export a group** — copies all its files to a chosen destination folder

### Similar photos
- Finds resized or recompressed copies and shots taken within seconds of each other — on your device, without AI
- Suggests which photo to keep in each set; you decide, and the others go to the Trash
- **Keep all** stops a set from being suggested again

### Trash
- Deleted media are moved to a `Trash/` folder inside the archive — Archivist never empties it
- Restore single items or everything from the Trash page; emptying `Trash/` is left to you

### Archive management
- **Rescan** button in the navbar for quick re-indexing after external changes
- Rescan detects new files, relinks files moved by hand, fixes incorrect dates, relocates misplaced files, and generates missing thumbnails
- Files missing from disk are **reported, never removed automatically** — you confirm which entries to drop
- **Check dates** from Settings — lists saved dates that look wrong and changes only the ones you confirm
- **Regenerate thumbnails** from Settings
- Close and re-open an archive without restarting the app

### Settings
- Light / dark / system theme
- Bilingual UI (English / Italian) — folder names on disk are always in English regardless of language setting
- Configurable thumbnail and group cover size (Small / Medium / Large)

## Supported formats

| Type | Formats |
|------|---------|
| Photos | JPG, PNG, GIF, WebP, TIFF, BMP, HEIC/HEIF, AVIF |
| RAW | DNG, CR2, CR3, NEF, ARW, RAF |
| Videos | MP4, MOV, MKV, AVI, WebM, M4V, 3GP, MPG/MPEG, WMV, VOB, FLV, MTS/M2TS |

- RAW photos are shown through the preview embedded by the camera; their `.xmp` files are kept next to them
- On Linux, MTS/M2TS videos are archived but have no thumbnail and cannot be converted for playback

## Archive layout on disk

```
{archive_root}/
├── 2024/
│   └── 06 - June/
│       └── photo.jpg
├── No Date/              # media with no date
├── Trash/
│   └── ...
└── .archivist/
    ├── archivist.db
    ├── thumbnails/
    │   └── {sha256}.jpg
    └── web/              # viewer copies (RAW, HEIC, converted videos)
```

## Roadmap

Ideas under evaluation, with no release date:

- **Smart search** — find photos by describing them, with an AI model that runs on your device
- **Smarter duplicate detection** — use the same local model to find similar photos

Both would be optional: the AI model is not bundled with the app, and your photos never leave your device.

## Development

### Prerequisites

- Node.js 20+
- Rust latest stable
- Linux only: `libwebkit2gtk-4.1-dev libappindicator3-dev librsvg2-dev patchelf`
- Internet connection for the first build, which downloads ffmpeg

### Setup

```bash
npm install
npm run tauri dev
```

### Build (current platform)

```bash
npm run tauri build
```

### Cross-platform release builds

A GitHub Actions workflow is included at `.github/workflows/release.yml`.
Push a `v*` tag to trigger builds for Linux, Windows, and macOS simultaneously:

```bash
git tag v1.0.0
git push origin v1.0.0
```

A draft GitHub Release is created automatically with all platform installers attached.
The workflow can also be triggered manually from the Actions tab (`workflow_dispatch`).

### Bumping the version

Version must be updated in three files before tagging:

| File | Field |
|------|-------|
| `src-tauri/tauri.conf.json` | `"version"` |
| `src-tauri/Cargo.toml` | `version` (line 3) |
| `package.json` | `"version"` |

```bash
# 1. Edit version in all three files (e.g. 1.1.0)

# 2. Commit
git add src-tauri/tauri.conf.json src-tauri/Cargo.toml package.json
git commit -m "chore: bump version to 1.1.0"

# 3. Tag and push — triggers the release workflow
git tag v1.1.0
git push origin main
git push origin v1.1.0
```

Tag name and version in files must match.

| Platform | Artifacts |
|----------|-----------|
| Linux | `.deb`, `.AppImage` |
| Windows | `.msi`, `.exe` (NSIS) |
| macOS | `.dmg` (Intel + Apple Silicon) |

## Tech Stack

| Layer | Technologies |
|-------|-------------|
| Frontend | React 19, TypeScript 5, Tailwind CSS 4, shadcn/ui, Radix UI |
| State | Zustand 5 (8 stores), React Router 7 |
| i18n | i18next + react-i18next (en / it) |
| Backend | Rust, Tauri v2, rusqlite (SQLite bundled) |
| Map | MapLibre GL |
| Media | nom-exif, image crate, sha2, rayon, ffmpeg-sidecar |

## License

Copyright (C) 2026 BlazeRed

This program is free software: you can redistribute it and/or modify it under the terms of the [GNU General Public License v3.0](LICENSE) or (at your option) any later version. It is distributed without any warranty.
