//! 移植元: `Configuration/VideoSource.swift`。

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[serde(rename_all = "camelCase")]
pub enum VideoProvider {
    Youtube,
    /// 端末の中の動画。**`external_id` はそれを書いた端末でしか通じない**（別の端末・復元後は無効）。
    /// 指すものも OS で違い、iOS は「写真」の PHAsset の localIdentifier、macOS はアプリが発行した
    /// 不透明なキー。値の形から種類を決めてかからない。
    Local,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct VideoSource {
    pub provider: VideoProvider,
    pub external_id: String,
}
