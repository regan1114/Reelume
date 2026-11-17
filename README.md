# Reelume

Reelume 0.5.5 是 Rust 原生桌面剪輯程式。畫面使用 egui/eframe，專案、時間軸、預覽、字幕、錄音與輸出工作由本機 Rust 程式處理；沒有 Electron、網頁前端或 Node 後端。

雙擊 `啟動 Reelume.command` 會開啟 `release/mac/Reelume.app`；尚未封裝時則從 Rust 原始碼啟動。這一版以 macOS Intel 驗證，尚未交付 Windows 或 Apple Silicon 安裝包。

## 開發與建置

需要 Rust 工具鏈；本工作區的 `scripts/native-rust.sh` 會優先使用 `.build-tools/rust` 中的獨立工具鏈，否則使用系統 Cargo。根目錄為 Cargo workspace，預設應用程式套件為 `reelume-native`。

```sh
scripts/native-rust.sh run --locked
scripts/native-rust.sh build --release --locked
scripts/native-rust.sh test --workspace --locked
scripts/native-rust.sh run --locked -p reelume-build -- check-resources
scripts/package-native-mac.sh
```

有完整 Cargo 快取時可加 `--offline`。macOS 封裝腳本使用離線建置，產物為 `release/mac/Reelume.app`；既有同名 App 會先移至 `.build-tools/legacy-backup/`。封裝會檢查資源雜湊、收集 Rust 授權、簽署內含引擎，最後檢查 App 簽章和資源。此為本機 ad-hoc 簽署，未經 Apple 公證。

大型字型、FFmpeg、AI 引擎及模型未放入 Git。已有本版完整 App 時，可以用 Rust 工具還原資源，無須 npm 或 Node：

```sh
scripts/native-rust.sh run --locked -p reelume-build -- restore-resources '/path/to/Reelume.app'
```

應用程式編譯需要 `resources/fonts` 中的嵌入字型，因此新 checkout 應先還原資源，再編譯應用程式。工具套件本身不需要這些字型。資源清單與 SHA-256 保存在 `resources` 的各 manifest 中。

## 資料與功能

原生版工作區沿用 `~/Library/Application Support/Reelume Native/workspace`，亦可透過 `REELUME_NATIVE_DATA_DIR` 指定。既有 `.mycut` 資料不會刪除，可由介面匯入舊專案。Logo 與文字偏好會保存於原生工作區。

提供媒體匯入、時間軸剪輯與分割、影片音訊分離、人聲分離、字幕與卡拉 OK、字型與 Logo 設定、濾鏡與氣氛特效、預覽、錄音、輸出佇列及專案封裝。0.5.0 補回舊版的自動快照與損毀復原、圖片比例 Logo 定位、完整文字樣式同步、最近 50 組設定、字型最愛／搜尋、原稿與字幕 JSON 校對、逐字打點、預覽全螢幕與靜音、可調響度、AI CLI 偵測與連線測試，以及軌道重用。逐項比對及驗證狀態見 `migration-parity.json`；系統音訊裝置、實際麥克風與個人 AI 帳號仍需在使用者環境驗證。

應用程式 UI、邏輯及封裝輔助工具是 Rust；FFmpeg/ffprobe、whisper.cpp，以及 Demucs／歌詞對齊工作程式仍為獨立第三方引擎。後兩者內含 Python/PyTorch runtime，因此整個安裝包並非所有第三方元件都以 Rust 寫成。它們不需要 Electron 或 Node，也不啟動前後端服務。

0.5.1 將播放預覽改為 2 秒分段，並在停止操作後背景預載目前位置，減少起播等待；背景完成不會自動播放。複雜字幕與特效仍需要合成時間。

0.5.2 補上工具列文字標籤與選取色，整理字幕常用操作／資料交換／辨識設定，並將進階屬性收納為可展開區塊。

0.5.4 將次要操作簡化為圖示加提示；播放中打點保留音訊、離開編輯器取消待播工作。慢速合成改以單格預覽持續更新，音訊獨立前進；音訊快取按聲音內容重用、長檔定位移至背景，匯出佇列容許個別紀錄損壞。

0.5.5 統一深色面板、薄荷綠重點色、圓角與互動提示；首頁改為完整卡片並保留縮圖比例，時間軸按片段類型區分色彩，小視窗的側欄與底部按鈕也一併調整。

## 測試

一般測試：`scripts/native-rust.sh test --workspace --offline --locked`。

包含真實媒體／AI 引擎、音訊與本機連線的整合測試：

```sh
scripts/native-rust.sh test --workspace --offline --locked -- --include-ignored --test-threads=1
```

這些測試需要完整本機資源及系統音訊／本機 socket 權限。錄音生命週期使用合成來源驗證，實際麥克風仍需實機確認。

舊 Electron 原始碼與本次移除前的未提交修改已封存於 `.build-tools/legacy-backup/`，不參與建置。此目錄未納入 Git，請自行保留需要的備份。第三方授權見 `THIRD_PARTY_NOTICES.md`。
