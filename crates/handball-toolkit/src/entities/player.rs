//! 移植元: `Entities/Player.swift`。

use serde::{Deserialize, Serialize};

use crate::ids::{PlayerId, TeamId};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct Player {
    pub id: PlayerId,
    /// 所属チーム。**作った後に変えない**（移籍は新しい選手を作って表す）。試合は選手を ID だけで持ち、
    /// 対戦した 2 チームの選手から引くので、変えると前のチームの試合で名前が引けなくなり、
    /// その試合の記録の編集も `UnknownPlayerReference` で拒否される。
    pub team_id: TeamId,
    pub name: String,
    // uniffi(default) は移植元 Swift init のデフォルト引数の保存。
    #[cfg_attr(feature = "uniffi", uniffi(default = None))]
    pub jersey_number: Option<i64>,
    #[cfg_attr(feature = "uniffi", uniffi(default = None))]
    pub photo: Option<PlayerPhoto>,
}

/// 写真本体は domain では持たず、storage への参照だけを保持する。
/// 実ファイルの lifecycle は infrastructure 側の `ImageStore` が管理する。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct PlayerPhoto {
    pub storage_key: String,
}
