# Third-party components

Reelume is a local video editor, not affiliated with CapCut or ByteDance. The interface and demo illustration in this repository are original implementations.

## Fonts

All 40 font families under `resources/fonts/` are redistributed unmodified under the SIL Open Font License 1.1. Each family includes its original `OFL.txt` copyright and license notice and upstream `METADATA.pb` (Google Fonts) or `README.md` (ChenYuluoyan). `manifest.json` records the upstream source and SHA-256 hash of every font file. These fonts allow commercial video use under the OFL terms. Fonts may not be sold by themselves. The font licenses do not impose a license on the videos created with them.

Sources: https://openfontlicense.org/, https://github.com/google/fonts (39 families), and https://github.com/Chenyu-otf/chenyuluoyan_thin (ChenYuluoyan 2.0). ChenYuluoyan is redistributed without modifying the font binary; its original copyright and Reserved Font Names are retained.

## Media engine

The Rust application launches FFmpeg and ffprobe as separate local processes. The current Intel macOS runtime contains FFmpeg 6.1.1-tessus and ffprobe 4.0.2. Original distributor licenses and binary build notices are retained in `resources/runtime/darwin-x64/licenses/` and copied into the App. The runtime manifest records the actual executable versions, source URLs and SHA-256 hashes. The FFmpeg build includes GPL components, including libx264.

Upstream binary/build sources: https://evermeet.cx/ffmpeg/ , https://github.com/eugeneware/ffmpeg-static , https://github.com/joshwnj/ffprobe-static , https://ffmpeg.org/download.html . Applicable distribution terms: https://ffmpeg.org/legal.html . Retaining notices alone does not replace corresponding-source obligations for redistributed GPL binaries.

## Rust application dependencies

Resolved versions are recorded in the root `Cargo.lock`. Packaging collects upstream license files and declarations using Cargo metadata into `Contents/Resources/Rust-Licenses`. This includes egui/eframe, image, resvg, Symphonia, rodio, CPAL, Hound and the other resolved Rust dependencies. Lucide icon notices are retained in `native/assets/icons/LICENSE`. Electron, React, Express and Node packages are no longer application dependencies.

## Offline speech recognition

- whisper.cpp 1.8.6, MIT: https://github.com/ggml-org/whisper.cpp/tree/v1.8.6 . Original license: `resources/speech/whisper-LICENSE.txt`.
- OpenAI Whisper weights, MIT; GGML Small Q5_1 distribution: https://huggingface.co/ggerganov/whisper.cpp . Original license: `resources/speech/model-LICENSE.txt`. Pinned model size and SHA-256: `resources/speech/manifest.json`.
- OpenCC dictionary data is used by the Rust conversion implementation. Original MIT, Apache-2.0 and third-party dictionary notices are retained in `native/assets/opencc/` and copied to the App.

## Known-lyrics alignment

Reelume bundles a separate native Python alignment worker and OpenAI Whisper small checkpoint for direct forced alignment. It runs offline and is not a LyricFlow service dependency.

- stable-ts 2.19.1, MIT: https://github.com/jianfch/stable-ts . License: `resources/lyrics-alignment/licenses/stable-ts-MIT.txt`.
- OpenAI Whisper 20250625 code and small model checkpoint, MIT: https://github.com/openai/whisper . License: `resources/lyrics-alignment/licenses/OpenAI-Whisper-MIT.txt`; model URL, SHA-256 and source are in `resources/lyrics-alignment/models/manifest.json`.
- PyTorch 2.2.2 and torchaudio 2.2.2, BSD-3-Clause: notices in `resources/lyrics-alignment/licenses/PyTorch-BSD-3-Clause.txt`, `PyTorch-NOTICE.txt`, and `torchaudio-BSD.txt`.
- OpenCC-Python-Reimplemented 0.1.7, MIT; NumPy 1.26.4, BSD; Numba 0.60.0 and llvmlite 0.43.0, BSD; tiktoken 0.14.0, MIT. License files and third-party notices are included under `resources/lyrics-alignment/licenses/`.
- PyInstaller 6.15.0 is a build-time tool; its compiled bootloader is used by the worker executable. Its GPL terms and bootloader exception are included as `resources/lyrics-alignment/licenses/PyInstaller-COPYING.txt`. PyInstaller hooks are build-time only.

## Atmosphere effects

Atmosphere effect designs were adapted at the workspace owner’s request from the adjacent `lyric_flow` project: `web/src/engine/passes/drawAtmosphere.ts`, `drawBranding.ts`, `drawBackground.ts`, `particles.ts`, `grading.ts`, and `rhythm.ts`. Reelume uses its own deterministic timeline animation and audio-envelope sampler. No song assets or other project files are bundled. Elven particles use the already bundled OFL Noto Sans TC font.

## Demucs vocal separation

The local vocal separation engine uses Demucs 4.0.1 and the official Hybrid
Transformer Demucs model (`955717e8-8726e21a.th`), by Meta Platforms, Inc. and
contributors, under the MIT license. Source and model documentation:
https://github.com/facebookresearch/demucs
The engine also uses PyTorch / torchaudio (BSD-style licenses), NumPy (BSD-3-Clause)
and SoundFile / libsndfile (BSD-3-Clause / LGPL). Their package license files are
retained in `resources/vocal-separation/licenses` and copied into the App. The application calls the bundled worker directly; its Python/PyTorch runtime remains an external engine dependency.
