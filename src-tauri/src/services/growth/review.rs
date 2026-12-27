use super::Game;
use crate::clients::sgp::models::SgpTimeline;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Default, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Review {
    pub curve: Vec<(i64, i64)>,
    // Minute, gold difference, CS difference, experience difference
    pub lane: Vec<(i64, i64, i64, i64)>,
    pub deaths: Vec<i64>,
    pub swing: Option<(i64, i64, i64, i64)>,
    pub mid: i64,
    #[serde(default)]
    pub context: Vec<String>,
}
impl Review {
    pub fn at(&self, min: i64) -> Option<(i64, i64)> {
        self.lane.iter().find(|p| p.0 == min).map(|p| (p.1, p.2))
    }
}
fn swing_ms(curve: &[(i64, i64)]) -> Option<(i64, i64, i64, i64)> {
    curve
        .iter()
        .enumerate()
        .flat_map(|(i, &(start, a))| {
            curve[i + 1..]
                .iter()
                .take_while(move |(end, _)| end - start <= 120_000)
                .map(move |&(end, b)| (start, end, a, b))
        })
        .filter(|&(start, end, a, b)| end > start && (b - a).abs() >= 1000)
        .max_by_key(|&(_, _, a, b)| (b - a).abs())
}

pub(super) fn extract(t: &SgpTimeline, g: &Game, me: &str) -> Option<Review> {
    let id = |key: &str| {
        t.participants
            .iter()
            .find(|p| p.puuid == key)
            .map(|p| p.participant_id)
    };
    let own = id(me)?;
    let rival = g.rival.as_deref().and_then(id);
    let allies: HashSet<_> = g
        .mates
        .iter()
        .filter_map(|(k, _)| id(k))
        .chain([own])
        .collect();
    let complete = allies.len() == 5
        && t.participants.len() == 10
        && t.participants
            .iter()
            .map(|p| p.participant_id)
            .collect::<HashSet<_>>()
            .len()
            == 10;
    if t.frames.is_empty() || own <= 0 {
        return None;
    }
    let mut r = Review::default();
    let mut curve_ms = Vec::new();
    for f in &t.frames {
        let sec = f.timestamp / 1000;
        for e in &f.events {
            if e.kind == "CHAMPION_KILL" && e.victim_id == own {
                r.deaths.push(e.timestamp / 1000);
            }
        }
        if complete {
            let sum: Option<i64> = t
                .participants
                .iter()
                .map(|p| {
                    let gold = f
                        .participant_frames
                        .get(&p.participant_id.to_string())?
                        .total_gold;
                    (gold > 0).then_some(if allies.contains(&p.participant_id) {
                        gold
                    } else {
                        -gold
                    })
                })
                .sum();
            if let Some(diff) = sum {
                curve_ms.push((f.timestamp, diff));
            }
        }
        let min = sec / 60;
        if ![5, 10, 15, 20].contains(&min) || sec % 60 > 10 || r.at(min).is_some() {
            continue;
        }
        if let (Some(a), Some(b)) = (
            f.participant_frames.get(&own.to_string()),
            rival.and_then(|i| f.participant_frames.get(&i.to_string())),
        ) {
            if a.total_gold > 0 && b.total_gold > 0 {
                r.lane.push((
                    min,
                    a.total_gold - b.total_gold,
                    a.minions_killed + a.jungle_minions_killed
                        - b.minions_killed
                        - b.jungle_minions_killed,
                    a.xp - b.xp,
                ));
            }
        }
    }
    r.mid = r
        .deaths
        .iter()
        .filter(|&&s| (600..1200).contains(&s))
        .count() as i64;
    // Round only for display. A kill in the final fraction of a frame counts.
    if let Some((from, to, a, b)) = swing_ms(&curve_ms) {
        r.swing = Some((from / 1000, to / 1000, a, b));
        // A frame already includes all events up to its timestamp.
        let mut casualties = [0, 0];
        for e in t
            .frames
            .iter()
            .flat_map(|f| &f.events)
            .filter(|e| e.timestamp > from && e.timestamp <= to)
        {
            if e.kind == "CHAMPION_KILL" && e.victim_id > 0 {
                casualties[usize::from(!allies.contains(&e.victim_id))] += 1;
            }
            if e.kind == "ELITE_MONSTER_KILL" && e.killer_id > 0 {
                let team = if allies.contains(&e.killer_id) {
                    "我方"
                } else {
                    "敌方"
                };
                let monster = match e.monster_type.as_deref().unwrap_or_default() {
                    "DRAGON" => "小龙",
                    "BARON_NASHOR" => "纳什男爵",
                    "RIFTHERALD" => "峡谷先锋",
                    "HORDE" => "虚空巢虫",
                    _ => continue,
                };
                r.context.push(format!(
                    "{}:{:02} {team}击杀{monster}",
                    e.timestamp / 60000,
                    e.timestamp / 1000 % 60
                ));
            }
        }
        r.context.insert(
            0,
            format!(
                "期间我方阵亡 {} 次，敌方阵亡 {} 次",
                casualties[0], casualties[1]
            ),
        );
    }
    r.curve = curve_ms
        .into_iter()
        .map(|(ms, gold)| (ms / 1000, gold))
        .collect();
    (!r.curve.is_empty() || !r.lane.is_empty()).then_some(r)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reads_lane_and_both_teams_by_puuid() {
        let mut timeline = SgpTimeline::default();
        for i in 1..=10 {
            timeline
                .participants
                .push(crate::clients::sgp::models::SgpTimelineParticipant {
                    participant_id: i,
                    puuid: i.to_string(),
                });
        }
        for (time, gold) in [(600_700, 4200), (720_600, 6600)] {
            let mut frame = crate::clients::sgp::models::SgpFrame {
                timestamp: time,
                ..Default::default()
            };
            for i in 1..=10 {
                frame.participant_frames.insert(
                    i.to_string(),
                    crate::clients::sgp::models::SgpParticipantFrame {
                        total_gold: if i == 1 { gold } else { 4000 },
                        minions_killed: 75 + i,
                        ..Default::default()
                    },
                );
            }
            if time == 600_700 {
                frame.events = serde_json::from_value(serde_json::json!([
                    {"type":"CHAMPION_KILL","timestamp":600500,"victimId":2}
                ]))
                .unwrap();
            } else {
                frame.events = serde_json::from_value(serde_json::json!([
                    {"type":"CHAMPION_KILL","timestamp":610000,"victimId":1},
                    {"type":"CHAMPION_KILL","timestamp":720600,"victimId":6},
                    {"type":"ELITE_MONSTER_KILL","timestamp":690000,"killerId":7,"monsterType":"DRAGON"}
                ])).unwrap();
            }
            timeline.frames.push(frame);
        }
        let g = Game {
            mates: (2..=5).map(|i| (i.to_string(), i)).collect(),
            rival: Some("6".into()),
            ..Default::default()
        };
        let r = extract(&timeline, &g, "1").unwrap();
        assert_eq!(r.at(10), Some((200, -5)));
        assert_eq!(r.swing, Some((600, 720, 200, 2600)));
        assert_eq!(r.deaths, [610]);
        assert_eq!(r.mid, 1);
        assert_eq!(r.context[0], "期间我方阵亡 1 次，敌方阵亡 1 次");
        assert!(r.context[1].contains("敌方击杀小龙"));
        assert!(extract(&timeline, &g, "missing").is_none());
    }

    #[test]
    fn largest_short_swing_only() {
        assert_eq!(
            swing_ms(&[
                (0, 0),
                (60_000, 1100),
                (120_000, 500),
                (180_000, -1500),
                (400_000, 7000)
            ]),
            Some((60_000, 180_000, 1100, -1500))
        );
        assert_eq!(swing_ms(&[(10_000, 0), (30_000, 900)]), None);
    }

    #[test]
    fn swing_window_excludes_even_one_extra_millisecond() {
        assert_eq!(swing_ms(&[(100, 0), (120_101, 1500)]), None);
    }
}
