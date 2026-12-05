//! Timbermaw's Neutral pickup gate and Ekkal's unrestricted quests.

use std::fmt::Write as _;

use crate::common::repo;
use fg_route::fixture::Fixture;
use fg_route::job::{self, Overrides, PlanRequest, Standing, StartState};
use fg_route::plan::{Event, Kind, Planner, Stop};
use fg_route::xp::Edition;

const GATED: [i64; 15] = [
    86752, 86777, 86791, 86792, 86796, 86797, 86798, 86799, 86804, 86812, 86813, 86814, 86927, 87346, 92065,
];
const EKKAL: [i64; 4] = [86746, 86747, 96246, 97327];

#[test]
fn timbermaw_quests_grind_before_pickup_only_below_neutral() {
    // Keep the real correction IDs, with simple objectives and no unrelated chain prerequisites.
    // The fixture deliberately supplies no reputation requirement: it must come from the fork.
    let mut fixture = String::from(
        r#"
[[npc]]
id = 90110
name = "Corrupted Furbolg"
level = 4
at = [{ zone = 12, x = 47.0, y = 36.0 }, { zone = 12, x = 47.3, y = 36.2 }]
reputation = [{ faction = 576, value = 10 }]
"#,
    );
    for id in GATED.into_iter().chain(EKKAL) {
        write!(
            fixture,
            r#"
[[quest]]
id = {id}
name = "Quest {id}"
level = 4
giver = 197
objectives = [{{ creature = 6, amount = 2 }}]
"#
        )
        .unwrap();
    }
    for edition in Edition::ALL {
        let conn = Fixture::new(edition).file("classic_northshire").toml(&fixture).open();
        let overrides = Overrides::load_edition(&repo().join("overrides"), edition).unwrap();
        for standing in [-3500, -1, 0] {
            let request = PlanRequest {
                start: Some(StartState {
                    name: "Tester".into(),
                    race: 1,
                    class: "WARRIOR".into(),
                    level: 4,
                    reputation: vec![Standing {
                        id: 576,
                        value: standing,
                    }],
                    ..StartState::default()
                }),
                ..serde_json::from_value(serde_json::json!({
                    "race": "human", "class": "warrior", "from_level": 4, "to_level": 6,
                    "required_class_quests": []
                }))
                .unwrap()
            };
            let p = job::prepare(&conn, &overrides, &request, &|_| {}).unwrap();
            let planner = Planner::new(&p.model, &p.world, &p.params, &p.profile);
            for id in GATED.into_iter().chain(EKKAL) {
                let i = p.model.index[&id];
                let gated = edition == Edition::Forever && GATED.contains(&id);
                assert_eq!(
                    p.model.quests[i].required_reputation,
                    gated.then_some((576, 0.0)),
                    "{edition:?}, quest {id}"
                );
                let accept = Stop::quest(i as u32, Kind::Accept);
                let mut trace = Vec::new();
                assert!(planner.simulate(&[accept], Some(&mut trace)).is_some());
                let pickup = trace
                    .iter()
                    .position(|t| matches!(t.event, Event::Stop { stop, .. } if stop == accept))
                    .unwrap();
                let grinds: Vec<_> = trace
                    .iter()
                    .enumerate()
                    .filter_map(|(at, t)| match t.event {
                        Event::GrindReputation {
                            faction: 576, points, ..
                        } => Some((at, points)),
                        _ => None,
                    })
                    .collect();
                assert_eq!(
                    grinds.len(),
                    usize::from(gated && standing < 0),
                    "{edition:?}, quest {id}, standing {standing}"
                );
                for (at, points) in grinds {
                    assert!(at < pickup && points >= 0.0, "Neutral is reached before pickup");
                }
            }
        }
    }
}
