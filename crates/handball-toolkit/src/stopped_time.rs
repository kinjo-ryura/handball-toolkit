//! 動画への移行で、タイマーを止めていた時間を見つける（handball-project#1024）。
//!
//! タイマーの停止ボタンは記録を残さない。知らずに移行すると、止めた所より後ろの記録の動画位置が、
//! 止めていた秒数だけ手前にずれる。ここが返すのは長さと場所の**候補**で、中断として入れるかは
//! ユーザーが決める（入れるものは `write::AddedPauseInput` で `video_migration_plan` へ渡す）。
//!
//! - **長さ**は、目印（phase の開始・タイムアウトなどの中断・phase の終わり）の間を、動画の秒と
//!   タイマーの秒で比べた差。ユーザーが入れた動画位置だけで決まる
//! - **場所**は、記録ボタンを押した実時刻（`recorded_at`）の進みとタイマーの進みの差から推定する。
//!   `recorded_at` を時刻の根拠に使うのはここだけで、ほかでは整列の決め手にしか使わない

use std::collections::BTreeMap;

use crate::configuration::PhaseKind;
use crate::facts::{ControlFact, MatchFact, MatchFactPayload};
use crate::ids::FactId;
use crate::timestamp::Timestamp;
use crate::write::{VideoSyncDraftInput, completed_draft_ranges};

/// これより短い差は知らせない。動画位置の入力のずれと、選手を選ぶのにかかった時間のばらつきが
/// 同じくらいの大きさで混ざるため。
pub(crate) const MIN_STOPPED_SECONDS: f64 = 10.0;

/// 実時刻の進みがこれより大きくタイマーから遅れる記録が半分以上なら、試合を見ながらの記録ではない
/// （後からまとめて入力した・取り込んだ）とみなし、場所の推定に使わない。
const MAX_TYPING_DELAY_SECONDS: f64 = 30.0;

/// 止まっている間に付けた記録（時計が同じ所のまま）で 1 回の停止が 2 つに割れるのを、つなぎ直す幅。
const SAME_STOP_MATCH_SECONDS: f64 = 5.0;

/// 目印と目印の間で、動画とタイマーの進みが合わない所。
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct StoppedTimeGap {
    /// 始まりの目印（PhaseStart か Stoppage）。
    pub from_fact_id: FactId,
    /// 終わりの目印（Stoppage、または phase の終わりを表す PhaseStart）。
    pub to_fact_id: FactId,
    pub from_match_seconds: f64,
    pub to_match_seconds: f64,
    /// 動画の秒 − タイマーの秒（足した中断を引いた残り）。負なら、タイマーのほうが長く進んでいて、
    /// 中断を足しても合わない。
    pub unexplained_seconds: f64,
    /// 場所を推定できた停止（時刻順）。
    pub candidates: Vec<StoppedTimeCandidate>,
    /// 後ろの記録に響くのに、場所を推定できなかった秒数。無ければ 0。
    pub unlocated_seconds: f64,
}

/// 場所を推定できた停止 1 つ。
#[derive(Debug, Clone, Copy, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct StoppedTimeCandidate {
    /// 停止は、この試合時計の記録（または目印）の後で、
    pub after_match_seconds: f64,
    /// この試合時計の記録（または目印）の前。間のどこに置いても、前後の記録の位置は変わらない。
    pub before_match_seconds: f64,
    pub video_start_seconds: f64,
    pub video_end_seconds: f64,
}

struct Landmark {
    fact_id: FactId,
    match_seconds: f64,
    /// 動画上で、この目印に入る秒と出る秒（phase の開始 / 終わりは同じ）。未入力なら `None`。
    video: Option<(f64, f64)>,
    /// 目印を記録した実時刻。phase の開始 / 終わりは押した瞬間が残らないので `None`。
    recorded_at: Option<Timestamp>,
}

/// 点の記録（play / possession）。
struct Record {
    match_seconds: f64,
    recorded_at: Timestamp,
}

struct LocatedStop {
    after: f64,
    before: f64,
    seconds: f64,
}

struct LocatedStops {
    stops: Vec<LocatedStop>,
    /// 場所の分からない残りが、記録の動画位置をずらしうるか。偽なら、残りは最後の記録より後ろにある。
    rest_matters: bool,
}

/// 目印の間ごとに、動画とタイマーの進みが合わない所を返す。
///
/// `stoppage_syncs` には、記録にある中断の動画位置に加えて、これから足す中断の動画位置も入れる
/// （`fact_id` は足すときの id）。試合時計を持たない中断は目印にならないので、その長さを
/// 説明の付いた時間として引く。動画位置が未入力の目印に接する区間は返さない。
///
/// 先に動画位置へ変わった記録があれば（途中で止まった移行の再開）、何も返さない。その記録は中断を
/// 足しても動かず、試合時計だけがずれるため。
pub fn stopped_time_gaps(
    facts: &[MatchFact],
    phase_syncs: &[VideoSyncDraftInput],
    stoppage_syncs: &[VideoSyncDraftInput],
) -> Vec<StoppedTimeGap> {
    let has_converted_record = facts.iter().any(|fact| {
        fact.single_anchor()
            .is_some_and(|anchor| anchor.video_clock().is_some())
    });
    if has_converted_record {
        return Vec::new();
    }

    let phase_video = ranges_by_id(phase_syncs);
    let stoppage_video = ranges_by_id(stoppage_syncs);

    let mut timed: Vec<(f64, &MatchFact)> = facts
        .iter()
        .filter_map(|fact| Some((fact.anchor().match_elapsed_seconds()?, fact)))
        .collect();
    timed.sort_by(|a, b| {
        a.0.total_cmp(&b.0)
            .then_with(|| a.1.recorded_at.cmp(&b.1.recorded_at))
    });
    let explained: Vec<(f64, f64)> = stoppage_video
        .iter()
        .filter(|(id, _)| !timed.iter().any(|(_, fact)| fact.id == **id))
        .map(|(_, range)| *range)
        .collect();

    let mut gaps = Vec::new();
    for (start, fact) in &timed {
        let MatchFactPayload::Control(ControlFact::PhaseStart(phase)) = &fact.payload else {
            continue;
        };
        let (Some(end), Some((video_start, video_end))) = (
            phase.end_anchor.match_elapsed_seconds(),
            phase_video.get(&fact.id).copied(),
        ) else {
            continue;
        };
        if phase.kind != PhaseKind::Regular {
            continue;
        }

        let edge = |match_seconds: f64, video: f64| Landmark {
            fact_id: fact.id,
            match_seconds,
            video: Some((video, video)),
            recorded_at: None,
        };
        let mut landmarks = vec![edge(*start, video_start)];
        let mut records = Vec::new();
        for (match_seconds, inside) in timed.iter().filter(|(t, _)| t >= start && *t <= end) {
            match &inside.payload {
                MatchFactPayload::Control(ControlFact::Stoppage(_)) => {
                    let video = stoppage_video.get(&inside.id).copied();
                    // 前半の終わりと後半の始まりは同じ時計なので、動画位置で見分ける。
                    let is_on_edge = match_seconds == start || *match_seconds == end;
                    let belongs_here = !is_on_edge
                        || video.is_none_or(|(at, _)| at >= video_start && at < video_end);
                    if belongs_here {
                        landmarks.push(Landmark {
                            fact_id: inside.id,
                            match_seconds: *match_seconds,
                            video,
                            recorded_at: Some(inside.recorded_at),
                        });
                    }
                }
                MatchFactPayload::Control(ControlFact::PhaseStart(_)) => {}
                // 終了ちょうどの記録は、止まっていた時間に関わらず前後半の境目に置かれる。
                MatchFactPayload::Play(_) | MatchFactPayload::Possession(_)
                    if *match_seconds < end =>
                {
                    records.push(Record {
                        match_seconds: *match_seconds,
                        recorded_at: inside.recorded_at,
                    });
                }
                MatchFactPayload::Play(_) | MatchFactPayload::Possession(_) => {}
            }
        }
        landmarks.push(edge(end, video_end));

        for pair in landmarks.windows(2) {
            gaps.extend(gap_between(&pair[0], &pair[1], &records, &explained));
        }
    }
    gaps
}

fn ranges_by_id(syncs: &[VideoSyncDraftInput]) -> BTreeMap<FactId, (f64, f64)> {
    completed_draft_ranges(syncs)
        .into_iter()
        .map(|(id, start, end)| (id, (start, end)))
        .collect()
}

fn gap_between(
    from: &Landmark,
    to: &Landmark,
    phase_records: &[Record],
    explained: &[(f64, f64)],
) -> Option<StoppedTimeGap> {
    let ((_, from_video), (to_video, _)) = (from.video?, to.video?);
    // この区間より後ろに記録が無ければ、ずれても動く記録が無い。
    if !phase_records
        .iter()
        .any(|r| r.match_seconds > from.match_seconds)
    {
        return None;
    }

    let total = (to_video - from_video) - (to.match_seconds - from.match_seconds);
    let inside: Vec<(f64, f64)> = explained
        .iter()
        .copied()
        .filter(|(start, _)| *start >= from_video && *start < to_video)
        .collect();
    let explained_seconds: f64 = inside.iter().map(|(start, end)| end - start).sum();
    let unexplained = total - explained_seconds;
    if unexplained.abs() < MIN_STOPPED_SECONDS {
        return None;
    }
    let gap = |candidates: Vec<StoppedTimeCandidate>, unlocated_seconds: f64| StoppedTimeGap {
        from_fact_id: from.fact_id,
        to_fact_id: to.fact_id,
        from_match_seconds: from.match_seconds,
        to_match_seconds: to.match_seconds,
        unexplained_seconds: unexplained,
        candidates,
        unlocated_seconds,
    };
    if unexplained < 0.0 {
        return Some(gap(Vec::new(), 0.0));
    }

    // 始まりの目印と同じ時計の記録は使わない。目印の停止やハーフタイムより前の実時刻が混ざる。
    let records: Vec<&Record> = phase_records
        .iter()
        .filter(|r| r.match_seconds > from.match_seconds && r.match_seconds <= to.match_seconds)
        .collect();
    let LocatedStops {
        stops,
        rest_matters,
    } = locate_stops(from, to, &records, total);

    let mut candidates: Vec<StoppedTimeCandidate> = Vec::new();
    let mut stopped_before = 0.0;
    for stop in &stops {
        let video_at =
            |match_seconds: f64| from_video + (match_seconds - from.match_seconds) + stopped_before;
        let window = (video_at(stop.after), video_at(stop.before) + stop.seconds);
        let already_explained = inside
            .iter()
            .any(|(start, end)| *start < window.1 && *end > window.0);
        if !already_explained {
            // 前後の記録から同じだけ離す。長さの推定が数秒ずれても、記録が停止の中に入らない。
            let mut place = (stop.after + stop.before) / 2.0;
            if stop.after == stop.before {
                // 同じ時計の記録の間で止めている。停止の始まりちょうどの記録は停止の後ろへ動くので、
                // わずかに後ろへ置いて、どちらも止める前の位置に残す。
                place += (to.match_seconds - place).min(0.2) / 2.0;
            }
            let start = video_at(place);
            candidates.push(StoppedTimeCandidate {
                after_match_seconds: stop.after,
                before_match_seconds: stop.before,
                video_start_seconds: start,
                video_end_seconds: start + stop.seconds,
            });
        }
        stopped_before += stop.seconds;
    }

    let located = fit_to_unexplained(&mut candidates, &inside, unexplained);
    for candidate in &mut candidates {
        // 端数の誤差で目印をまたぐと、入力の検証が重なり・範囲の外と判定する。
        candidate.video_end_seconds = candidate.video_end_seconds.min(to_video);
    }
    let rest = unexplained - located;
    let unlocated = if rest_matters && rest >= MIN_STOPPED_SECONDS {
        rest
    } else {
        0.0
    };
    if candidates.is_empty() && unlocated == 0.0 {
        return None;
    }
    Some(gap(candidates, unlocated))
}

/// 候補の合計を、説明の付いていない時間に収める。超えると、全部を中断として入れたときに phase の
/// 終わり近くの記録が動画の範囲の外に出て、移行が断られる。返すのは収めた後の合計。
fn fit_to_unexplained(
    candidates: &mut Vec<StoppedTimeCandidate>,
    explained: &[(f64, f64)],
    unexplained: f64,
) -> f64 {
    let length = |c: &StoppedTimeCandidate| c.video_end_seconds - c.video_start_seconds;
    let total = |candidates: &[StoppedTimeCandidate]| candidates.iter().map(length).sum::<f64>();

    // 推定した場所から離して置かれた中断があると、その停止がまだ候補に残っている。近い候補から外す。
    let distance = |c: &StoppedTimeCandidate| {
        explained
            .iter()
            .map(|(start, _)| (start - c.video_start_seconds).abs())
            .fold(f64::INFINITY, f64::min)
    };
    while total(candidates) - unexplained >= MIN_STOPPED_SECONDS {
        let nearest = candidates
            .iter()
            .enumerate()
            .min_by(|a, b| distance(a.1).total_cmp(&distance(b.1)))
            .map(|(index, _)| index);
        let Some(nearest) = nearest else { break };
        candidates.remove(nearest);
    }

    let located = total(candidates).min(unexplained);
    let scale = located / total(candidates);
    for candidate in candidates {
        candidate.video_end_seconds = candidate.video_start_seconds + length(candidate) * scale;
    }
    located
}

/// 記録ボタンを押した実時刻から、停止の場所と長さを推定する。
///
/// 「実時刻 − 試合時計」は、時計が止まっていたぶんだけ後ろの記録ほど大きくなる。ただし選手を
/// 選んでから保存するので、記録ごとに正の遅れが乗る。遅れは必ず正なので、**自分より後ろの最小値**を
/// 取ると遅れが落ち、止まっていた時間の累計だけが残る。
///
/// 場所が分からなければ、停止は空で返す。
fn locate_stops(from: &Landmark, to: &Landmark, records: &[&Record], total: f64) -> LocatedStops {
    const UNKNOWN: LocatedStops = LocatedStops {
        stops: Vec::new(),
        rest_matters: true,
    };
    if records.is_empty() {
        // 間に記録が無いので、どこに置いても同じ。
        return LocatedStops {
            stops: vec![LocatedStop {
                after: from.match_seconds,
                before: to.match_seconds,
                seconds: total,
            }],
            rest_matters: true,
        };
    }

    let base = records[0].recorded_at;
    let mut points: Vec<(f64, f64)> = Vec::new();
    if let (Some(at), Some((start, end))) = (from.recorded_at, from.video) {
        let own_stop = end - start;
        points.push((
            from.match_seconds,
            seconds_since(base, at) - from.match_seconds + own_stop,
        ));
    }
    points.extend(records.iter().map(|r| {
        (
            r.match_seconds,
            seconds_since(base, r.recorded_at) - r.match_seconds,
        )
    }));
    if let Some(at) = to.recorded_at {
        points.push((to.match_seconds, seconds_since(base, at) - to.match_seconds));
    }

    let mut stopped: Vec<f64> = points.iter().map(|p| p.1).collect();
    for i in (0..stopped.len() - 1).rev() {
        stopped[i] = stopped[i].min(stopped[i + 1]);
    }
    let late = points
        .iter()
        .zip(&stopped)
        .filter(|(point, stopped)| point.1 - **stopped > MAX_TYPING_DELAY_SECONDS)
        .count();
    if late * 2 >= points.len() {
        return UNKNOWN;
    }

    let mut stops: Vec<LocatedStop> = Vec::new();
    if from.recorded_at.is_none() && to.recorded_at.is_some() {
        // 最初の記録より前は実時刻が無い。全体から、見えている停止を引いた残りがここに入る。
        let before_first = total - (stopped[stopped.len() - 1] - stopped[0]);
        if before_first <= -MIN_STOPPED_SECONDS {
            return UNKNOWN;
        }
        stops.push(LocatedStop {
            after: from.match_seconds,
            before: points[0].0,
            seconds: before_first,
        });
    }
    for i in 0..points.len() - 1 {
        stops.push(LocatedStop {
            after: points[i].0,
            before: points[i + 1].0,
            seconds: stopped[i + 1] - stopped[i],
        });
    }
    // phase の終わりには実時刻が無いので、最後の記録には後ろに比べる相手が無く、保存までの遅れと停止を
    // 見分けられない。場所は出さず、残りとして聞く。
    let last_increase = match to.recorded_at {
        Some(_) => 0.0,
        None => stops.pop().map_or(0.0, |stop| stop.seconds),
    };
    let rest_matters = to.recorded_at.is_some()
        || from.recorded_at.is_none()
        || last_increase >= MIN_STOPPED_SECONDS;
    stops.retain(|s| s.seconds >= MIN_STOPPED_SECONDS);
    let mut stops = join_split_stops(stops);

    let located: f64 = stops.iter().map(|s| s.seconds).sum();
    let rest = total - located;
    if rest <= -MIN_STOPPED_SECONDS {
        return UNKNOWN;
    }
    if to.recorded_at.is_some() && rest < MIN_STOPPED_SECONDS && located > 0.0 {
        // 長さは動画位置の差のほうが正確なので、合計をそちらに合わせる。
        for stop in &mut stops {
            stop.seconds *= total / located;
        }
    }
    LocatedStops {
        stops,
        rest_matters,
    }
}

fn join_split_stops(stops: Vec<LocatedStop>) -> Vec<LocatedStop> {
    let is_still = |s: &LocatedStop| s.before - s.after <= SAME_STOP_MATCH_SECONDS;
    let mut joined: Vec<LocatedStop> = Vec::new();
    let mut last_is_joined = false;
    for stop in stops {
        // 隣の区間どうしでも、離れた 2 回の停止のことがある。1 回の停止と見るのは、時計が動いていない区間が
        // 混ざるときと、前の区間の長さが「止めてから記録を保存するまで」に収まるときだけ。
        let is_same_stop = joined.last().is_some_and(|prev| {
            stop.after - prev.before <= SAME_STOP_MATCH_SECONDS
                && (is_still(prev)
                    || is_still(&stop)
                    || (!last_is_joined && prev.seconds <= MAX_TYPING_DELAY_SECONDS))
        });
        match joined.last_mut() {
            Some(prev) if is_same_stop => {
                prev.after = stop.after;
                prev.before = stop.before;
                prev.seconds += stop.seconds;
            }
            _ => joined.push(stop),
        }
        last_is_joined = is_same_stop;
    }
    joined
}

fn seconds_since(base: Timestamp, at: Timestamp) -> f64 {
    at.duration_since(base).as_secs_f64()
}
