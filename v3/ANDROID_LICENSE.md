# License of the Android build

YTDL's source code is released under the **MIT License** (see [`LICENSE`](LICENSE)).

The **Android app (APK/AAB)** bundles
[youtubedl-android](https://github.com/yausername/youtubedl-android)
(`io.github.junkfood02.youtubedl-android`, version 0.18.1), which ships yt-dlp,
a Python runtime and ffmpeg inside the app and is licensed under the
**GNU General Public License v3.0**. Because the APK combines YTDL with that
library, **the Android build as a whole is distributed under the terms of the
GPL-3.0**.

What this means in practice:

- Anyone who receives the APK may use, study, share and modify it under GPL-3.0.
- The complete corresponding source code is this repository (the Android app is
  built from `v3/` with `npm run tauri:android:build`). Every Android release
  must link to the exact source revision it was built from.
- The desktop builds (Windows, macOS, Linux) do **not** include
  youtubedl-android and remain under the MIT License.
- MIT-licensed code is compatible with GPL-3.0, so contributions to YTDL can stay
  MIT; they are simply also distributed under GPL-3.0 as part of the APK.

Bundled components in the Android build and their licenses:

| Component | License |
|---|---|
| youtubedl-android | GPL-3.0 |
| yt-dlp | Unlicense |
| Python | PSF License |
| ffmpeg (as built by youtubedl-android) | GPL / LGPL (see its build configuration) |
| Tauri | MIT / Apache-2.0 |

The full GPL-3.0 text is in [`COPYING`](COPYING). A copy must
be included with each Android release (e.g. as `COPYING` next to the APK on the
releases page).
