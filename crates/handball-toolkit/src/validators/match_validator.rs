//! 移植元: `Validators/MatchValidator.swift`。

use std::collections::BTreeSet;

use crate::configuration::MatchConfiguration;
use crate::entities::Match;
use crate::ids::PlayerId;
use crate::validation::{DomainValidationIssue, MatchValidationError, TimelineValidationError};

pub fn validate_match(match_: &Match) -> Vec<DomainValidationIssue> {
    let mut issues: Vec<DomainValidationIssue> = Vec::new();

    if match_.home_team_id == match_.away_team_id {
        issues.push(DomainValidationIssue::Match(
            MatchValidationError::SameTeamOnBothSides,
        ));
    }

    if let Some(title) = &match_.title
        && title.trim().is_empty()
    {
        issues.push(DomainValidationIssue::Match(
            MatchValidationError::EmptyTitle,
        ));
    }

    let overlap: BTreeSet<PlayerId> = match_
        .roster_selection
        .benched_player_ids
        .intersection(&match_.roster_selection.out_of_roster_player_ids)
        .copied()
        .collect();
    if !overlap.is_empty() {
        issues.push(DomainValidationIssue::Match(
            MatchValidationError::OverlappingRosterSelections {
                player_ids: overlap,
            },
        ));
    }

    issues
}

/// R11: videoHighlight + title None / 空文字。
///
/// `validate_match` に含めない — `validate_fact_log` も R11 を見るので、両方を通す検査に 2 件出る。
/// 試合ヘッダを保存する入口は、`validate_match` を通していてもこれを別に呼ぶ。
pub fn validate_highlight_title(match_: &Match) -> Vec<DomainValidationIssue> {
    let title_empty = match_
        .title
        .as_deref()
        .unwrap_or_default()
        .trim()
        .is_empty();
    if title_empty && matches!(match_.configuration, MatchConfiguration::VideoHighlight(_)) {
        return vec![DomainValidationIssue::Timeline(
            TimelineValidationError::VideoHighlightMissingTitle,
        )];
    }
    Vec::new()
}
