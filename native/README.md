# Reelume 原生應用程式

此 crate 是 Reelume 的正式應用程式，不再是並行的 Electron 預覽版。

從專案根目錄執行 `scripts/native-rust.sh run --locked`，或雙擊 `啟動 Reelume.command`。建置、資源還原、測試及封裝說明統一維護於根目錄 `README.md`。

應用程式介面和工作流程使用 Rust；媒體編解碼與部分 AI 任務使用隨附的第三方引擎。原生資料目錄保留 `Reelume Native/workspace`，避免升級時遺失既有專案與偏好。
