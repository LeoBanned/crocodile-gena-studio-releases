<div align="center">

<img src="docs/images/app-icon.png" width="76" alt="" />

# Crocodile Gena Studio

**Back up your saves, manage Steam manifests, and tune graphics for each game.**

![Source version 6.1.0](https://img.shields.io/badge/source-v6.1.0-75e6cd?style=flat-square&labelColor=122338)
![Windows 10 and 11 x64](https://img.shields.io/badge/Windows-10%20%2F%2011%20x64-8ddcff?style=flat-square&labelColor=122338)
![English and Russian](https://img.shields.io/badge/interface-EN%20%C2%B7%20RU-c1cfff?style=flat-square&labelColor=122338)
[![GPL-3.0-only](https://img.shields.io/badge/license-GPL--3.0--only-75e6cd?style=flat-square&labelColor=122338)](LICENSE)

**[Download for Windows](https://github.com/LeoBanned/crocodile-gena-studio-releases/releases/latest)** &nbsp; · &nbsp; [Quick start](#quick-start) &nbsp; · &nbsp; [Screenshots](#screenshots) &nbsp; · &nbsp; [Build from source](#build-from-source) &nbsp; · &nbsp; [Discord](https://discord.gg/Vwp5DAnFG)

[![Crocodile Gena Studio 6.0.1 home screen showing all nine modules against a winter mountain backdrop](docs/images/home-en-6.0.1.webp)](docs/images/home-en-6.0.1.webp)

<sub>Winter edition &nbsp; ❄ &nbsp; Graphite theme &nbsp; · &nbsp; English interface &nbsp; · &nbsp; Version 6.0.1</sub>

</div>

## Quick start

1. Open [GitHub Releases](https://github.com/LeoBanned/crocodile-gena-studio-releases/releases) and download the Windows x64 executable from the release you want. The version shown above tracks the source tree.
2. Save the executable in a folder you can write to, launch it, and choose **English** or **Русский**.
3. For a first backup, open **Saves → Find saves**. Review the folders, select the ones you want to keep, and create a ZIP archive. RAR is also available if you have WinRAR installed.

Already using Studio? Open **Settings → Updates** to check for a newer build.

## Screenshots

These screenshots show the English interface in **6.0.1** with sample library data. Select an image to open it at full resolution.

### CrocLua · Find a game or manage one you already added

Use the top search box to look up a title or AppID. Drop a `.lua`, `.manifest`, or `.zip` file anywhere in the CrocLua window to import local files. The separate library filter searches only your added games.

[![CrocLua Games tab with title search, file import, and six Steam cards showing DLC and manifest counts](docs/images/lua-en-6.0.1.webp)](docs/images/lua-en-6.0.1.webp)

**Steam settings** groups the Steam path and loader, Local Cloud, the connection fix, and Millennium. The bundled **Crocodile Manifest 0.5.8** plugin adds search by name or AppID, five entries per page, and previews of all three Steam Store layouts.

### OptiScaler · See which games have updates

Scan your libraries to group games by launcher. Each card shows detected upscalers, the installed OptiScaler build, and any available component updates. Open one game to review its settings or use **Update all** for the games marked with updates.

[![OptiScaler library grouped by launcher with DLSS, FSR, XeSS, and update badges](docs/images/optiscaler-en-6.0.1.webp)](docs/images/optiscaler-en-6.0.1.webp)

### Appearance · Choose what stays on screen

<table>
<tr>
<td width="50%"><a href="docs/images/settings-en-6.0.1.webp"><img src="docs/images/settings-en-6.0.1.webp" alt="Appearance controls, snowfall intensity, and sidebar order in Settings" /></a></td>
<td width="50%"><a href="docs/images/home-light-en-6.0.1.webp"><img src="docs/images/home-light-en-6.0.1.webp" alt="Home in the light theme with a compact sidebar and winter scenery" /></a></td>
</tr>
<tr>
<td><strong>Appearance &amp; sidebar</strong><br/>Pick an accent, adjust the snow, and reorder or hide modules.</td>
<td><strong>Light theme</strong><br/>Use a compact sidebar and keep the winter artwork, or turn decorations off.</td>
</tr>
</table>

## Module guide

| Module | What you can do |
| :--- | :--- |
| **01 · Online Fix** | Identify a game by AppID, review Steam and EOS configuration, and restore backed-up files. |
| **02 · Saves** | Find save folders, compare file counts and sizes, and restore supported archives to their recorded paths. |
| **03 · DLC Unlocker** | Review detected DLC and manage the selection for a supported game. |
| **04 · CrocLua** | Import manifests, filter added games, and manage Steam integration. |
| **05 · Hypervisor** | Manage game shortcuts and review Windows virtualization and protection status. |
| **06 · Cracks** | Browse the catalog, track downloads, and inspect archive contents before extraction. |
| **07 · Utilities** | Find companion tools and their guides. |
| **08 · Partners** | Explore partner communities and project links. |
| **09 · OptiScaler** | Manage per-game upscaling, Frame Generation, and component updates across launchers. |

> [!IMPORTANT]
> Some operations replace game files or change Windows security and boot settings. Review the target path and confirmation prompt before applying a change. Keep an independent backup of important saves.

## Build from source

Studio uses **Rust**, **Tauri 2**, and an HTML, CSS, and JavaScript frontend. For a Windows x64 build, install Node.js LTS with npm, Rust with the MSVC toolchain, Microsoft C++ Build Tools, the Windows SDK, and WebView2.

Run these commands from the repository root.

```powershell
npm ci
npm run doctor
npm run build:portable
```

The portable executable is written to `src-tauri\target\release\crocodile-gena-studio.exe`. For a guided build, run [BUILD-WINDOWS.cmd](BUILD-WINDOWS.cmd) after installing the prerequisites. See the [Windows build guide](BUILD.md) for troubleshooting.

## Common questions

<details>
<summary><strong>Which features need an internet connection?</strong></summary>

You can scan local save folders and create archives offline. Steam Store lookups, online catalogs, manifest services, downloads, and update checks need a connection.

</details>

<details>
<summary><strong>Does changing Automatic game updates affect existing CrocLua entries?</strong></summary>

The switch applies during import. When enabled, CrocLua comments out explicit `setManifestid` version pins. Changing it later leaves existing Lua files untouched. Import the original package again to apply a different setting.

</details>

<details>
<summary><strong>Why do two games show different graphics options?</strong></summary>

OptiScaler settings depend on the files detected in each game and the components installed for it. Check the game card and selected executable before comparing configurations.

</details>

## Support

[Report an issue](https://github.com/LeoBanned/crocodile-gena-studio-releases/issues) with your Studio version, Windows version, affected module, and steps to reproduce the problem. Remove API keys and private paths from any logs or screenshots you share.

[Project updates](https://t.me/crocodilehub2) &nbsp; · &nbsp; [Community](https://t.me/piratestationn) &nbsp; · &nbsp; [Discord](https://discord.gg/Vwp5DAnFG) &nbsp; · &nbsp; [Website](https://crocodilegenastudio.bond/)

## License and credits

Studio’s own source code is licensed under [GPL-3.0-only](LICENSE). Bundled DLLs, executables, and external tools retain their own licenses. Personal service credentials are excluded from the public export.

<details>
<summary><strong>Third-party projects and acknowledgments</strong></summary>

1. **OpenSteamTool — OpenSteam001** — [GitHub](https://github.com/OpenSteam001/OpenSteamTool). DLL loader for CrocLua. The provenance of the specific bundled builds has not been independently verified.
2. **CloudRedirect — Selectively11 / crghofficial** — [GitHub](https://github.com/crghofficial/cloudredirect). Powers the Local Cloud feature.
3. **Millennium — SteamClientHomebrew** — [GitHub](https://github.com/SteamClientHomebrew/Millennium). Framework for Steam client plugins and themes.
4. **SmokeAPI — acidicoala** — [GitHub](https://github.com/acidicoala/SmokeAPI). DLC unlocking component.
5. **CreamAPI** — [Project thread on CS.RIN.RU](https://cs.rin.ru/forum/viewtopic.php?t=70576). Alternative DLC unlocking component.
6. **Ryuu’s Manifests** — [Website](https://generator.ryuu.lol/). Manifest retrieval service.
7. **HubCap** — [Website](https://hubcapmanifest.com/). Manifest retrieval service.
8. **OptiScaler** — [GitHub](https://github.com/optiscaler/OptiScaler). Upscaler & Frame Generation middleware managed by Module 09.
9. **MFG-Unlocker — dashdogy** — [GitHub](https://github.com/dashdogy/MFG-Unlocker). Optional ASI Frame Generation plugin for OptiScaler.

</details>

<div align="center"><a href="#crocodile-gena-studio">↑ Back to top</a></div>
