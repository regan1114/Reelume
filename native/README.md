# Reelume Native：原生 Rust 移植

此目錄是尚未完成的原生桌面移植，**不是現有 Reelume 的替代成品**。
不使用 Electron、React、Express、WebView 或 HTTP 服務。原生 UI 直接呼叫同一程序中的 Rust 邏輯。

## 已實作

- eframe / egui 原生視窗、繁體中文字型、片段時間軸與選取。
- 讀取現有 version 1 專案 JSON；保留頂層、軌道及片段的未識別欄位。
- 基本影片／音訊分割：保留裁切來源、速度、音量與兩端淡入淡出。
- 從原工作區確認影片素材後分離音訊；佔用中的音軌不會使聲音移位。
- 刪除、復原、重做、另存副本、未儲存關閉提醒。
- 無法保證相容的關鍵影格、群組與字幕分割會明確拒絕，不會偷偷丟失資料。

## 尚未移植

- 原生影音播放與同步、完整素材匯入和代理檔、拖曳／裁切／磁吸。
- 字幕與文字屬性編輯、樣式預設、Logo 素材庫管理。
- 特效、關鍵影格、群組與逐字字幕的完整編輯和合成。
- 影片匯出、工作佇列／取消／續跑、專案包與快照。
- 歌詞對齊、語音辨識、人聲分離與 AI 剪輯。
- 與舊版的功能一致性及啟動時間、RSS、播放掉幀、拖曳延遲、匯出速度比較。

現有 FFmpeg / AI 引擎尚未替換；目前也沒有接入此開發版本。
純 Rust 替代方案必須以相同影片／歌曲測試，確認格式、品質、中文時間戳、記憶體和速度後才能切換。
Rust 呼叫原生函式庫或受管理的本機子程序，不等於保留前後端 HTTP 架構。

## 執行

需要 Rust stable 及專案既有的 `public/fonts/notosanstc/NotoSansTC[wght].ttf`。
字型可由現有 `npm run fonts:install` 還原，授權位於該字型目錄的 OFL.txt。

```sh
cargo test --manifest-path native/Cargo.toml
cargo run --manifest-path native/Cargo.toml
```

本機亦可用 `scripts/native-rust.sh test` / `scripts/native-rust.sh run`，
使用 `.build-tools/rust` 的專案內工具鏈，不修改系統 PATH。

現階段以「開啟 JSON → 編輯 → 另存副本」保留舊專案；不會自動升級原工作區。
測試樣本來自既有 TypeScript `newProject` / `makeClip`，不是使用者專案。
