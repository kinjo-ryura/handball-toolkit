//! タイマーを止めていた時間の検出（handball-project#1024）。
//!
//! 前半は手で組んだ 1 試合で決まりを固定し、最後に、停止・記録の遅れ・動画位置の入力のずれを
//! 乱数で混ぜた模擬の試合で、候補を入れると記録の動画位置が実際に近づくことを確かめる。

mod fixtures;

use fixtures::{timer_phase, timer_stoppage_marker, video_stoppage};
use handball_toolkit::clock::{FactAnchor, MatchClock, VideoClock};
use handball_toolkit::facts::{
    ControlFact, MatchFact, MatchFactPayload, PlayEventKind, PlayFact, StoppageKind,
    StoppagePayload,
};
use handball_toolkit::ids::FactId;
use handball_toolkit::stopped_time::{StoppedTimeGap, stopped_time_gaps};
use handball_toolkit::timestamp::Timestamp;
use handball_toolkit::write::{
    AddedPauseInput, NewFactStamp, VideoSyncDraftInput, VideoSyncInput, video_migration_plan,
};
use uuid::Uuid;

const PHASE: u128 = 1;
const TIMEOUT: u128 = 2;
/// 試合を記録し始めた実時刻。値に意味は無い。
const KICKOFF: f64 = 1_800_000_000.0;

fn id(value: u128) -> FactId {
    FactId(Uuid::from_u128(value))
}

fn at(real_seconds: f64) -> Timestamp {
    let millis = ((KICKOFF + real_seconds) * 1000.0).round() as i64;
    Timestamp::from_millisecond(millis).expect("固定の範囲は有効")
}

fn phase(end: f64, real_seconds: f64) -> MatchFact {
    MatchFact {
        recorded_at: at(real_seconds),
        ..timer_phase(id(PHASE), 0.0, end)
    }
}

fn timeout(fact_id: u128, match_seconds: f64, real_seconds: f64) -> MatchFact {
    MatchFact {
        recorded_at: at(real_seconds),
        ..timer_stoppage_marker(id(fact_id), StoppageKind::Timeout, match_seconds)
    }
}

fn note(fact_id: u128, match_seconds: f64, real_seconds: f64) -> MatchFact {
    MatchFact {
        id: id(fact_id),
        recorded_at: at(real_seconds),
        payload: MatchFactPayload::Play(PlayFact {
            kind: PlayEventKind::FreeNote,
            team_id: None,
            player_id: None,
            related_player_id: None,
            anchor: FactAnchor::MatchClock(MatchClock {
                elapsed_seconds: match_seconds,
            }),
            title: None,
            note: None,
        }),
    }
}

fn draft(fact_id: u128, start: f64, end: f64) -> VideoSyncDraftInput {
    VideoSyncDraftInput {
        fact_id: id(fact_id),
        video_start_seconds: Some(start),
        video_end_seconds: Some(end),
    }
}

fn sync(fact_id: u128, start: f64, end: f64) -> VideoSyncInput {
    VideoSyncInput {
        fact_id: id(fact_id),
        video_start_seconds: start,
        video_end_seconds: end,
    }
}

fn pause(fact_id: u128, start: f64, end: f64) -> AddedPauseInput {
    AddedPauseInput {
        stamp: NewFactStamp {
            id: id(fact_id),
            recorded_at: at(0.0),
        },
        video_start_seconds: start,
        video_end_seconds: end,
    }
}

/// 5:00 と 8:00 の記録の間で 60 秒止め、10:00 でタイムアウト（60 秒）を取った前半。
/// 動画は前半の開始が 0 秒。15:00 の記録は動画の 17:00 にある。
fn half_with_one_stop() -> Vec<MatchFact> {
    vec![
        phase(1800.0, 304.0),
        note(10, 300.0, 304.0),
        note(11, 480.0, 545.0),
        timeout(TIMEOUT, 600.0, 660.0),
        note(12, 900.0, 1023.0),
        note(13, 1200.0, 1322.0),
    ]
}

/// 動画の 0:00–32:00 が前半、11:00–12:00 がタイムアウト。`added` はこれから足す中断。
fn half_gaps(facts: &[MatchFact], added: &[VideoSyncDraftInput]) -> Vec<StoppedTimeGap> {
    let mut stoppages = vec![draft(TIMEOUT, 660.0, 720.0)];
    stoppages.extend(added);
    stopped_time_gaps(facts, &[draft(PHASE, 0.0, 1920.0)], &stoppages)
}

/// `half_gaps` と同じ入力で移行した記録。
fn half_plan(facts: &[MatchFact], added: &[AddedPauseInput]) -> Vec<MatchFact> {
    video_migration_plan(
        facts,
        &[sync(PHASE, 0.0, 1920.0)],
        &[sync(TIMEOUT, 660.0, 720.0)],
        added,
    )
    .expect("計画成立")
}

fn video_of(plan: &[MatchFact], fact_id: u128) -> f64 {
    plan.iter()
        .find(|f| f.id == id(fact_id))
        .and_then(|f| f.anchor().video_elapsed_seconds())
        .expect("動画位置を持つ")
}

#[test]
fn 止めた長さは動画との差から_場所は記録の実時刻から出す() {
    let gaps = half_gaps(&half_with_one_stop(), &[]);
    assert_eq!(gaps.len(), 1, "タイムアウトより後ろは合っている: {gaps:?}");
    let gap = &gaps[0];
    assert_eq!((gap.from_fact_id, gap.to_fact_id), (id(PHASE), id(TIMEOUT)));
    assert_eq!(gap.unexplained_seconds, 60.0);
    assert_eq!(gap.unlocated_seconds, 0.0);
    assert_eq!(gap.candidates.len(), 1);
    let stop = gap.candidates[0];
    assert_eq!(
        (stop.after_match_seconds, stop.before_match_seconds),
        (300.0, 480.0)
    );
    assert!((stop.video_end_seconds - stop.video_start_seconds - 60.0).abs() < 0.01);
}

#[test]
fn 候補を中断として足すと_後ろの記録の動画位置が合い_知らせも消える() {
    let facts = half_with_one_stop();
    let stop = half_gaps(&facts, &[])[0].candidates[0];
    let (start, end) = (stop.video_start_seconds, stop.video_end_seconds);
    assert_eq!(half_gaps(&facts, &[draft(90, start, end)]), vec![]);

    // 足さなければ今までどおり 60 秒手前。
    assert_eq!(video_of(&half_plan(&facts, &[]), 12), 960.0);
    let fixed = half_plan(&facts, &[pause(90, start, end)]);
    assert!((video_of(&fixed, 10) - 300.0).abs() < 0.01);
    assert!((video_of(&fixed, 11) - 540.0).abs() < 0.01);
    assert!((video_of(&fixed, 12) - 1020.0).abs() < 0.01);
    let added_fact = fixed.iter().find(|f| f.id == id(90)).expect("足した中断");
    assert!(matches!(
        &added_fact.payload,
        MatchFactPayload::Control(ControlFact::Stoppage(StoppagePayload {
            kind: StoppageKind::Pause,
            start_anchor: FactAnchor::VideoClock(_),
            end_anchor: Some(FactAnchor::VideoClock(_)),
            ..
        }))
    ));
}

#[test]
fn 止めていない試合では何も知らせない() {
    let facts = vec![
        phase(1800.0, 304.0),
        note(10, 300.0, 304.0),
        timeout(TIMEOUT, 600.0, 600.0),
        note(12, 900.0, 965.0),
    ];
    let gaps = stopped_time_gaps(
        &facts,
        &[draft(PHASE, 100.0, 1963.0)],
        &[draft(TIMEOUT, 698.0, 760.0)],
    );
    assert_eq!(gaps, vec![]);
}

#[test]
fn 後からまとめて入力した試合では_長さだけ出して場所を出さない() {
    // 実時刻は 1 件 10 秒ずつしか進んでいない。
    let facts = vec![
        phase(1800.0, 0.0),
        note(10, 300.0, 0.0),
        note(11, 480.0, 10.0),
        timeout(TIMEOUT, 600.0, 20.0),
        note(12, 900.0, 30.0),
    ];
    let gaps = half_gaps(&facts, &[]);
    assert_eq!(gaps.len(), 1);
    assert!(gaps[0].candidates.is_empty(), "{gaps:?}");
    assert_eq!(gaps[0].unlocated_seconds, 60.0);
}

#[test]
fn タイマーのほうが長く進んでいる区間は負の値で知らせる() {
    let gaps = stopped_time_gaps(
        &half_with_one_stop(),
        &[draft(PHASE, 0.0, 1920.0)],
        &[draft(TIMEOUT, 570.0, 630.0)],
    );
    assert_eq!(gaps[0].unexplained_seconds, -30.0);
    assert!(gaps[0].candidates.is_empty());
    assert_eq!(gaps[0].unlocated_seconds, 0.0);
}

#[test]
fn 動画位置が未入力の目印に接する区間は返さない() {
    let gaps = stopped_time_gaps(
        &half_with_one_stop(),
        &[draft(PHASE, 0.0, 1920.0)],
        &[VideoSyncDraftInput {
            fact_id: id(TIMEOUT),
            video_start_seconds: Some(660.0),
            video_end_seconds: None,
        }],
    );
    assert_eq!(gaps, vec![]);
}

#[test]
fn 止めている間に付けた記録で_1_回の停止を_2_つに割らない() {
    // 5:00 で 60 秒止め、止めて 20 秒後にカードを付けた。
    let facts = vec![
        phase(1800.0, 203.0),
        note(10, 200.0, 203.0),
        note(11, 297.0, 320.0),
        note(12, 400.0, 463.0),
        timeout(TIMEOUT, 600.0, 660.0),
        note(13, 900.0, 1023.0),
    ];
    let gaps = half_gaps(&facts, &[]);
    assert_eq!(gaps[0].candidates.len(), 1, "{gaps:?}");
    let stop = gaps[0].candidates[0];
    assert_eq!(
        (stop.after_match_seconds, stop.before_match_seconds),
        (297.0, 400.0)
    );
    assert!((stop.video_end_seconds - stop.video_start_seconds - 60.0).abs() < 0.01);
}

#[test]
fn 保存済みの中断は_目印にならず_もう一度足しても_1_件のまま() {
    let mut facts = half_with_one_stop();
    facts.push(video_stoppage(id(90), StoppageKind::Pause, 390.0, 450.0));
    // 再開した画面は、保存済みの中断の位置も入力として渡す。
    assert_eq!(half_gaps(&facts, &[draft(90, 390.0, 450.0)]), vec![]);

    let plan = half_plan(&facts, &[pause(90, 400.0, 460.0)]);
    assert_eq!(plan.iter().filter(|f| f.id == id(90)).count(), 1);
    assert_eq!(video_of(&plan, 90), 400.0);
    assert!((video_of(&plan, 12) - 1020.0).abs() < 0.01);
}

#[test]
fn 先に動画位置へ変わった記録がある試合では何も返さない() {
    let mut facts = half_with_one_stop();
    let MatchFactPayload::Play(play) = &mut facts[5].payload else {
        panic!("最後は記録");
    };
    play.anchor = FactAnchor::VideoClock(VideoClock {
        elapsed_seconds: 1260.0,
    });
    assert_eq!(half_gaps(&facts, &[]), vec![]);
}

/// 中断の記録が無い前半（動画は 0 秒から `video_end` まで）。
fn plain_half_gaps(
    records: Vec<MatchFact>,
    video_end: f64,
) -> (Vec<MatchFact>, Vec<StoppedTimeGap>) {
    let mut facts = vec![phase(1800.0, 0.0)];
    facts.extend(records);
    let gaps = stopped_time_gaps(&facts, &[draft(PHASE, 0.0, video_end)], &[]);
    (facts, gaps)
}

/// 候補を全部入れた移行。
fn plain_half_plan(facts: &[MatchFact], gaps: &[StoppedTimeGap], video_end: f64) -> Vec<MatchFact> {
    let added: Vec<_> = gaps
        .iter()
        .flat_map(|g| &g.candidates)
        .enumerate()
        .map(|(i, c)| pause(900 + i as u128, c.video_start_seconds, c.video_end_seconds))
        .collect();
    video_migration_plan(facts, &[sync(PHASE, 0.0, video_end)], &[], &added).expect("計画成立")
}

#[test]
fn 候補を入れても_終わりちょうどの記録まで動画の中に収まる() {
    let (facts, gaps) = plain_half_gaps(
        vec![
            note(10, 300.0, 302.0),
            note(11, 900.0, 962.0),
            note(12, 1800.0, 1870.0),
            note(13, 1500.0, 1562.0),
        ],
        1860.0,
    );
    assert_eq!(gaps[0].candidates.len(), 1, "{gaps:?}");
    let plan = plain_half_plan(&facts, &gaps, 1860.0);
    assert!((video_of(&plan, 12) - 1860.0).abs() < 0.01);
}

#[test]
fn 試合の後で入れた最後の記録があっても_ほかの記録から場所を出す() {
    let (_, gaps) = plain_half_gaps(
        vec![
            note(10, 300.0, 302.0),
            note(11, 600.0, 664.0),
            note(12, 1200.0, 1263.0),
            note(13, 1740.0, 2400.0),
        ],
        1860.0,
    );
    assert_eq!(gaps[0].candidates.len(), 1, "{gaps:?}");
    let stop = gaps[0].candidates[0];
    assert_eq!(
        (stop.after_match_seconds, stop.before_match_seconds),
        (300.0, 600.0)
    );
}

#[test]
fn 同じ時計の記録の間で止めても_先の記録を後ろへ動かさない() {
    let (facts, gaps) = plain_half_gaps(
        vec![
            note(10, 300.0, 302.0),
            note(11, 600.0, 602.0),
            note(12, 600.0, 662.0),
            note(13, 900.0, 963.0),
        ],
        1860.0,
    );
    let plan = plain_half_plan(&facts, &gaps, 1860.0);
    assert!((video_of(&plan, 11) - 600.0).abs() < 0.01);
    assert!((video_of(&plan, 13) - 960.0).abs() < 0.01);
}

#[test]
fn 推定と違う場所に足した中断のぶんは_候補から外す() {
    // 5:00–6:40 の間と 15:00–16:40 の間で 60 秒ずつ止めた。
    let mut facts = vec![phase(1800.0, 0.0)];
    facts.extend([
        note(10, 300.0, 302.0),
        note(11, 400.0, 462.0),
        note(12, 900.0, 962.0),
        note(13, 1000.0, 1122.0),
        note(14, 1500.0, 1622.0),
    ]);
    let gaps = |added: &[VideoSyncDraftInput]| {
        stopped_time_gaps(&facts, &[draft(PHASE, 0.0, 1920.0)], added)
    };
    assert_eq!(gaps(&[])[0].candidates.len(), 2);
    let rest = gaps(&[draft(90, 200.0, 260.0)]);
    assert_eq!(rest[0].candidates.len(), 1, "{rest:?}");
    assert_eq!(rest[0].candidates[0].after_match_seconds, 900.0);
}

#[test]
fn 前半の終わりちょうどの記録で_ハーフタイムを停止と取り違えない() {
    const SECOND: u128 = 3;
    let facts = vec![
        phase(1800.0, 0.0),
        note(10, 1800.0, 1802.0),
        MatchFact {
            recorded_at: at(2400.0),
            ..timer_phase(id(SECOND), 1800.0, 3600.0)
        },
        // 後半は実時刻 2400 秒に始まり、2100 秒と 2300 秒の記録の間で 60 秒止めた。
        note(11, 2100.0, 2702.0),
        note(12, 2300.0, 2962.0),
        timeout(TIMEOUT, 2400.0, 3060.0),
    ];
    let gaps = stopped_time_gaps(
        &facts,
        &[draft(PHASE, 0.0, 1800.0), draft(SECOND, 2400.0, 4320.0)],
        &[draft(TIMEOUT, 3060.0, 3120.0)],
    );
    assert_eq!(gaps.len(), 1, "{gaps:?}");
    assert_eq!(gaps[0].candidates.len(), 1);
    assert_eq!(gaps[0].candidates[0].after_match_seconds, 2100.0);
}

#[test]
fn 前半の終わりちょうどのタイムアウトを_後半のものとして数えない() {
    const SECOND: u128 = 3;
    let facts = vec![
        phase(1800.0, 0.0),
        note(10, 900.0, 902.0),
        timeout(TIMEOUT, 1800.0, 1800.0),
        MatchFact {
            recorded_at: at(2400.0),
            ..timer_phase(id(SECOND), 1800.0, 3600.0)
        },
        note(11, 2100.0, 2702.0),
        note(12, 3000.0, 3602.0),
    ];
    let gaps = stopped_time_gaps(
        &facts,
        &[draft(PHASE, 0.0, 1860.0), draft(SECOND, 2400.0, 4200.0)],
        &[draft(TIMEOUT, 1798.0, 1858.0)],
    );
    assert_eq!(gaps, vec![]);
}

#[test]
fn 時計が止まっていないのに_最後の記録の遅れを停止の場所にしない() {
    // 最初の記録より前に 60 秒止めた。最後の記録は保存に 15 秒かかっている。
    let (_, gaps) = plain_half_gaps(
        vec![
            note(10, 300.0, 302.0),
            note(11, 900.0, 902.0),
            note(12, 1500.0, 1515.0),
        ],
        1860.0,
    );
    assert_eq!(gaps[0].candidates, vec![], "{gaps:?}");
    assert!((gaps[0].unlocated_seconds - 60.0).abs() < 0.01);
}

#[test]
fn 候補は_端数の誤差で次の中断にかからない() {
    // 得点・停止・タイムアウトが同じ時計にある。端数しだいで候補の終わりがタイムアウトの始まりを越える。
    for step in 0..2000 {
        let video_start = 200.0 + f64::from(step) * 0.137;
        let timeout_start = video_start + 403.0 + 72.651;
        let facts = vec![
            phase(1800.0, 0.0),
            note(10, 200.0, 202.0),
            note(11, 403.0, 405.0),
            timeout(TIMEOUT, 403.0, 475.651),
            note(12, 900.0, 1032.0),
        ];
        let gaps = stopped_time_gaps(
            &facts,
            &[draft(PHASE, video_start, video_start + 1932.651)],
            &[draft(TIMEOUT, timeout_start, timeout_start + 60.0)],
        );
        for candidate in gaps.iter().flat_map(|g| &g.candidates) {
            assert!(
                candidate.video_end_seconds <= timeout_start,
                "{candidate:?}"
            );
        }
        assert_eq!(gaps[0].candidates.len(), 1, "{gaps:?}");
    }
}

#[test]
fn 記録を_1_つ挟んだ_2_回の停止は_別々の候補にする() {
    // 6:00 と 12:00 で 60 秒ずつ止めた。
    let (facts, gaps) = plain_half_gaps(
        vec![
            note(10, 300.0, 302.0),
            note(11, 480.0, 542.0),
            note(12, 900.0, 1022.0),
            note(13, 1200.0, 1322.0),
        ],
        1920.0,
    );
    assert_eq!(gaps[0].candidates.len(), 2, "{gaps:?}");
    let plan = plain_half_plan(&facts, &gaps, 1920.0);
    assert!((video_of(&plan, 11) - 540.0).abs() < 0.01);
    assert!((video_of(&plan, 12) - 1020.0).abs() < 0.01);
}

#[test]
fn 止めている間に付けた記録で割れた停止は_1_つの候補にする() {
    // 8:00 で 60 秒止め、止めて 20 秒後に記録を保存した。
    let (facts, gaps) = plain_half_gaps(
        vec![
            note(10, 300.0, 302.0),
            note(11, 480.0, 500.0),
            note(12, 900.0, 962.0),
            note(13, 1200.0, 1262.0),
        ],
        1860.0,
    );
    assert_eq!(gaps[0].candidates.len(), 1, "{gaps:?}");
    let plan = plain_half_plan(&facts, &gaps, 1860.0);
    assert!((video_of(&plan, 11) - 480.0).abs() < 0.01);
    assert!((video_of(&plan, 12) - 960.0).abs() < 0.01);
}

// ── 模擬の試合 ──

/// 決まった列を返す乱数（同じ試合を毎回作るため）。
struct Lcg(u64);

impl Lcg {
    fn unit(&mut self) -> f64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) as f64 / (1u64 << 31) as f64
    }

    fn range(&mut self, low: f64, high: f64) -> f64 {
        low + (high - low) * self.unit()
    }
}

struct Simulated {
    facts: Vec<MatchFact>,
    phase_sync: VideoSyncInput,
    stoppage_syncs: Vec<VideoSyncInput>,
    /// 記録の id と、動画での本当の位置。
    truth: Vec<(u128, f64)>,
}

/// 30 分ハーフ 1 つ。停止ボタンだけの停止を `stops` 回、タイムアウトを `timeouts` 回入れる。
fn simulate(rng: &mut Lcg, stops: usize, timeouts: usize) -> Simulated {
    const RECORDING_OFFSET: f64 = 3.0;
    let mut halts: Vec<(f64, f64, bool)> = Vec::new();
    for _ in 0..stops {
        halts.push((rng.range(60.0, 1700.0), rng.range(20.0, 150.0), false));
    }
    for _ in 0..timeouts {
        halts.push((rng.range(200.0, 1600.0), rng.range(60.0, 75.0), true));
    }
    halts.sort_by(|a, b| a.0.total_cmp(&b.0));
    // 試合時計 → 実時刻（その時計ちょうどの停止は含めない）。動画は実時刻のまま流れる。
    let real = |m: f64| m + halts.iter().filter(|h| h.0 < m).map(|h| h.1).sum::<f64>();

    let video_start = rng.range(0.0, 900.0);
    let mut facts = Vec::new();
    let mut truth = Vec::new();
    let mut m = 0.0;
    let mut next_id = 100;
    loop {
        m += rng.range(20.0, 110.0);
        if m >= 1795.0 {
            break;
        }
        // 選手を選んで保存するまでの遅れ。たまに長い。
        let typing = if rng.unit() < 0.1 {
            rng.range(10.0, 40.0)
        } else {
            rng.range(1.0, 8.0)
        };
        facts.push(note(next_id, m - RECORDING_OFFSET, real(m) + typing));
        truth.push((next_id, video_start + real(m) - RECORDING_OFFSET));
        next_id += 1;
    }
    // 止めている間に付けた記録（止めた原因の反則など）。
    for halt in halts.iter().filter(|h| !h.2) {
        if rng.unit() < 0.5 {
            let saved = real(halt.0) + rng.range(3.0, 30.0_f64.min(halt.1));
            facts.push(note(next_id, halt.0 - RECORDING_OFFSET, saved));
            truth.push((next_id, video_start + real(halt.0) - RECORDING_OFFSET));
            next_id += 1;
        }
    }
    facts.insert(0, phase(1800.0, 0.0));

    let mut stoppage_syncs = Vec::new();
    for (index, halt) in halts.iter().filter(|h| h.2).enumerate() {
        let fact_id = 50 + index as u128;
        facts.push(timeout(fact_id, halt.0, real(halt.0)));
        let start = video_start + real(halt.0) + rng.range(-2.0, 2.0);
        stoppage_syncs.push(VideoSyncInput {
            fact_id: id(fact_id),
            video_start_seconds: start,
            video_end_seconds: start + halt.1 + rng.range(-2.0, 2.0),
        });
    }
    Simulated {
        facts,
        phase_sync: VideoSyncInput {
            fact_id: id(PHASE),
            video_start_seconds: video_start + rng.range(-1.0, 1.0),
            video_end_seconds: video_start + real(1800.0) + rng.range(-3.0, 3.0),
        },
        stoppage_syncs,
        truth,
    }
}

fn as_draft(sync: &VideoSyncInput) -> VideoSyncDraftInput {
    VideoSyncDraftInput {
        fact_id: sync.fact_id,
        video_start_seconds: Some(sync.video_start_seconds),
        video_end_seconds: Some(sync.video_end_seconds),
    }
}

/// 動画位置が本当の位置から 15 秒以内に入る記録の割合。(今までの移行, 候補を全部入れた移行)
fn hit_rates(stops: usize, timeouts: usize) -> (f64, f64) {
    let mut rng = Lcg(1024 + (stops * 10 + timeouts) as u64);
    let (mut before, mut after, mut records) = (0, 0, 0);
    for _ in 0..300 {
        let game = simulate(&mut rng, stops, timeouts);
        let drafts: Vec<_> = game.stoppage_syncs.iter().map(as_draft).collect();
        let gaps = stopped_time_gaps(&game.facts, &[as_draft(&game.phase_sync)], &drafts);
        let added: Vec<_> = gaps
            .iter()
            .flat_map(|g| &g.candidates)
            .enumerate()
            .map(|(i, c)| pause(900 + i as u128, c.video_start_seconds, c.video_end_seconds))
            .collect();
        for (pauses, hits) in [(&[][..], &mut before), (&added[..], &mut after)] {
            let plan = video_migration_plan(
                &game.facts,
                &[game.phase_sync],
                &game.stoppage_syncs,
                pauses,
            );
            // 動画のほうが短くて末尾の記録が置けない試合は、今までどおり移行自体が断られる。
            let Ok(plan) = plan else { continue };
            *hits += game
                .truth
                .iter()
                .filter(|(fact_id, video)| (video_of(&plan, *fact_id) - video).abs() <= 15.0)
                .count();
        }
        records += game.truth.len();
    }
    let rate = |hits: usize| hits as f64 / records as f64;
    (rate(before), rate(after))
}

#[test]
fn 模擬の試合で_候補を入れると記録の動画位置が実際に近づく() {
    for (stops, timeouts) in [(0, 1), (1, 1), (2, 1), (2, 2), (3, 2), (2, 0)] {
        let (before, after) = hit_rates(stops, timeouts);
        assert!(
            after >= 0.85 && after >= before,
            "stops={stops} timeouts={timeouts}: {before:.3} -> {after:.3}"
        );
    }
}
