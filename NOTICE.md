# Notices

Panorama Studio is free software, licensed **AGPL-3.0-only** (see `LICENSE`).
Source code: attached to every release at https://github.com/zeyadkkhaled/WadiDegla_Stitch-releases/releases

It is built on and includes:

- **reco video-stitcher** (AGPL-3.0-only) - https://github.com/reco-project/video-stitcher -
  vendored in `engine/`. Its own third-party notices are in `engine/THIRD_PARTY_NOTICES.md`.
- **Gyroflow lens profile database** (CC0-1.0) - https://github.com/gyroflow/lens_profiles -
  embedded by reco as `engine/resources/profiles.cbor.gz`.
- **FFmpeg** (GPL build from BtbN/FFmpeg-Builds on Windows, Homebrew on macOS) - https://ffmpeg.org -
  shipped as shared libraries; source available from https://ffmpeg.org/download.html.
- **ONNX Runtime** (MIT) - https://onnxruntime.ai, and **DirectML** (MIT) on Windows.
- **YOLO26n detection model** as distributed by the reco project (AGPL-3.0, Ultralytics).
- **Tauri** (MIT/Apache-2.0), **React** (MIT), **Tailwind CSS** (MIT).
- **DejaVu Sans** font (DejaVu / Bitstream Vera licence) for the match clock - https://dejavu-fonts.github.io -
  `core-ext/assets/fonts/`, licence in `core-ext/assets/fonts/LICENSE-DejaVu.txt`. Rendered with **fontdue** (MIT/Apache-2.0/Zlib).
