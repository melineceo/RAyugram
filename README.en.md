> [!WARNING]
> **Early build.** RAyugram may crash, freeze or behave unexpectedly. If you find a bug, [open an issue](https://github.com/melineceo/RAyugram/issues/new?template=bug.yml). Remove private information before posting.

<p align="center"><a href="./README.md">Русский</a>　·　<strong>English</strong></p>

<p align="center">
  <img src="./docs/RAyugram.png" width="100%" alt="RAyugram Desktop for Windows x64. The Veil × Andromeda mark">
</p>

<p align="center">
  <strong>An unofficial Telegram client for Windows, written in Rust.</strong><br>
  The interface and behavior are based on <a href="https://github.com/AyuGram/AyuGramDesktop">AyuGram Desktop</a>. RAyugram connects through the Telegram API.
</p>
<p align="center">
  <a href="https://github.com/melineceo/RAyugram/releases"><b>Releases</b></a>　·　
  <a href="./docs/BUILD.md#english">Build guide</a>　·　
  <a href="https://github.com/melineceo/RAyugram/issues">Issues</a>　·　
  <a href="https://t.me/hackerstonecorp">Author’s channel</a>　·　
  <a href="./LICENSE">GPL v3</a>
</p>

## Getting started

<!-- download:start -->
**The source for version 0.1.0 is available now.** The first Windows x64 installer will appear in [Releases](https://github.com/melineceo/RAyugram/releases) after the build is tested. There is no portable edition yet. GitHub’s **Code → Download ZIP** omits submodules. To build from source, follow the [Git instructions](./docs/BUILD.md#english).
<!-- download:end -->

For a notification when the installer ships, choose **Watch → Custom → Releases** on GitHub.

<details>
<summary><b>Preview the installer</b></summary>

<p align="center"><img src="./docs/setup-en.png" width="666" alt="RAyugram setup showing the destination, shortcut, tray and startup options"></p>

This preview uses a test package. Download size varies by version. Setup downloads the application package from this repository and checks its SHA-256 before installing.

</details>

## What you can do

Browse the chat folders you already use on Telegram, reply in a forum topic, watch a story and return to the conversation. The interface uses AyuGram resources. Window management, rendering and message handling are implemented in Rust.

| Area | Features |
| :--- | :--- |
| **Chats** | Account folders, archive, pinned messages, search, replies, reactions, post comments and forum topics. |
| **Media** | Albums, voice and video messages, stories, music, video playback and download controls. |
| **Message history** | Local edit history. Export chats as readable HTML or machine-readable JSON, with date ranges and attachment filters. |
| **Groups and channels** | Profiles, community settings, giveaways and recent actions, subject to account permissions. |
| **Calls** | Voice and video calls, group video chats, microphone and camera controls. |
| **Appearance** | Themes, wallpapers, interface scaling, avatar shapes and app icons, including Veil × Andromeda. |
| **Windows** | System tray, startup options, keyboard shortcuts and streamer mode. |

## Before you use it

- Edit history lives on your computer. Telegram does not supply every previous revision of a message when you first sign in.
- Video chat and media playback depend on hardware and system components. Test audio and video before relying on them for an important call.
- Streamer mode depends on how your screen is captured. Check the preview before opening a private chat on stream.
- The client includes ghost mode. It affects read receipts and presence, which are covered by [section 1.4 of the Telegram API terms](https://core.telegram.org/api/terms). Take this into account when using or distributing builds.

## Reporting a bug

[File an issue](https://github.com/melineceo/RAyugram/issues/new?template=bug.yml) in English or Russian. Include the version shown in **About**, your Windows version, steps to reproduce, what you expected and what happened. For call problems, specify whether you were in a direct call, a group video chat or a livestream.

**Keep private data out of issues.** Never attach session files, chat databases, `.env`, API hashes, login codes or sign-in QR codes. Hide names, phone numbers and messages in screenshots.

---

<p align="center">
  <img src="./assets/brand/cosmos/07-veil-andromeda-256.png" width="54" alt="RAyugram logo"><br>
  <strong>Veil × Andromeda</strong><br>
  <a href="./assets/brand/cosmos/07-veil-andromeda.svg">SVG</a>　·　
  <a href="./assets/brand/cosmos/07-veil-andromeda.png">PNG</a>　·　
  <a href="./assets/brand/cosmos/07-veil-andromeda.ico">ICO</a>
</p>

RAyugram is an independent project by [Hackerstone](https://t.me/hackerstonecorp). Thanks to the developers of [AyuGram Desktop](https://github.com/AyuGram/AyuGramDesktop), [Telegram Desktop](https://github.com/telegramdesktop/tdesktop), [grammers](https://github.com/Lonami/grammers) and [NTgCalls](https://github.com/pytgcalls/ntgcalls).

[GNU GPL v3](./LICENSE) · [Credits and third-party notices](./docs/NOTICES.md)

For maintainers — [publishing with Release.bat](./docs/RELEASE.md#english).
