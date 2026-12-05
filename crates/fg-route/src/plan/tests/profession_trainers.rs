//! Profession trainer visits (`Params::profession_trainers`): the planner learns each rank of a
//! profession when the character passes a trainer, or by a trip when the skill needs it.

use super::*;
use crate::model::{ProfessionPlan, ProfessionTrainer};
use crate::plan::Event;

const LINE: i64 = 197;

/// A tailor taken at level 5: 5 skill per level from there, up to 300.
fn tailoring() -> ProfessionPlan {
    ProfessionPlan {
        key: "tailoring".to_owned(),
        name: "Tailoring".to_owned(),
        target: 300,
        start: 5,
        curve: (0..=60).map(|l: i64| (5 * (l - 5)).clamp(0, 300)).collect(),
        members: 1,
    }
}

/// A prepared route with a tailor and one tailoring trainer teaching up to `cap`, `away` yards east
/// of the start.
fn tailor_with_trainer(cap: i64, away: f64) -> Prepared {
    let mut p = quests_at_start(1);
    let mut loc = p.model.start.clone();
    loc.pos.x += away;
    p.model.professions = vec![tailoring()];
    p.model.profession_trainers = vec![ProfessionTrainer {
        line: LINE,
        cap,
        loc,
        book: None,
    }];
    p.params.profession_trainers = true;
    p.profile.to_level = 60;
    p
}

fn visits(planner: &Planner<'_>, s: &mut super::super::state::State) -> Vec<Event> {
    let mut events = Vec::new();
    planner.sim().train_professions(s, &mut |_, e| events.push(e));
    events
}

#[test]
fn a_trainer_close_by_teaches_the_first_rank_once() {
    let p = tailor_with_trainer(75, 50.0);
    let planner = planner(&p);
    let mut s = planner.sim().initial_state();
    s.level = 10;
    let before = s.time;
    let events = visits(&planner, &mut s);
    assert!(
        matches!(
            events[..],
            [Event::ProfTrain {
                profession: 0,
                trainer: 0,
                ranks: 0b1,
                ..
            }]
        ),
        "{events:?}"
    );
    assert!(s.time >= before + p.params.train_time, "the lesson takes time");
    assert_eq!(visits(&planner, &mut s).len(), 0, "learned once");
}

#[test]
fn a_far_trainer_waits_until_the_skill_needs_the_rank_then_gets_a_trip() {
    let p = tailor_with_trainer(75, 1500.0);
    let planner = planner(&p);
    let mut s = planner.sim().initial_state();
    // Skill 35: the apprentice rank is open and far, and not needed yet.
    s.level = 12;
    assert_eq!(visits(&planner, &mut s).len(), 0, "no trip before it is needed");
    // Skill 55: past what the apprentice rank allows (49), so a trip.
    s.level = 16;
    let before = s.time;
    let events = visits(&planner, &mut s);
    assert!(
        matches!(events[..], [Event::ProfTrain { ranks: 0b1, .. }]),
        "{events:?}"
    );
    assert!(s.time > before + p.params.train_time, "the trip takes time");
    assert!(
        s.pos.dist(&p.model.profession_trainers[0].loc.pos) < 1.0,
        "the character is at the trainer"
    );
}

#[test]
fn a_far_trainer_teaches_all_open_ranks_in_one_visit() {
    let p = tailor_with_trainer(150, 1500.0);
    let planner = planner(&p);
    let mut s = planner.sim().initial_state();
    // Skill 55: apprentice is overdue, journeyman is open but not needed yet.
    s.level = 16;
    assert_eq!(s.ranks[0], 0);
    let training = s.spent.training;
    let events = visits(&planner, &mut s);
    assert!(
        matches!(events[..], [Event::ProfTrain { ranks: 0b11, .. }]),
        "one visit learns both available ranks: {events:?}"
    );
    assert_eq!(s.ranks[0], 0b11);
    assert_eq!(s.spent.training - training, p.params.train_time);
    assert!(visits(&planner, &mut s).is_empty());
}

#[test]
fn ordinary_rank_visits_stop_at_the_requested_skill_cap() {
    for (level, cap) in [(30, 150), (45, 225), (15, 75)] {
        for away in [50.0, 1500.0] {
            let mut p = tailor_with_trainer(300, away);
            p.profile.from_level = level;
            p.model.professions[0].target = cap;
            for skill in &mut p.model.professions[0].curve {
                *skill = (*skill).min(cap);
            }
            p.model.initial.profession_caps = vec![(LINE, cap)];
            let planner = planner(&p);
            let mut s = planner.sim().initial_state();
            let (time, pos, ranks) = (s.time, s.pos, s.ranks);
            // At skills 125, 200 and 50 respectively, the next rank can be learned, but
            // the requested goal already fits within the character's learned cap.
            assert!(
                visits(&planner, &mut s).is_empty(),
                "goal {cap}, trainer {away} yards away"
            );
            assert_eq!(s.time, time, "no unnecessary training or travel time");
            assert_eq!(s.pos.dist(&pos), 0.0);
            assert_eq!(s.ranks, ranks);
        }
    }
}

#[test]
fn even_a_one_point_goal_can_learn_apprentice_nearby() {
    let mut p = tailor_with_trainer(300, 50.0);
    p.model.professions[0].target = 1;
    for skill in &mut p.model.professions[0].curve {
        *skill = (*skill).min(1);
    }
    let planner = planner(&p);
    let mut s = planner.sim().initial_state();
    s.level = 10;
    assert!(matches!(
        visits(&planner, &mut s)[..],
        [Event::ProfTrain { ranks: 0b1, .. }]
    ));
}

#[test]
fn a_goal_above_the_learned_cap_can_upgrade_early_at_a_nearby_trainer() {
    let mut p = tailor_with_trainer(300, 50.0);
    p.profile.from_level = 30;
    p.model.professions[0].target = 151;
    for skill in &mut p.model.professions[0].curve {
        *skill = (*skill).min(151);
    }
    p.model.initial.profession_caps = vec![(LINE, 150)];
    let planner = planner(&p);
    let mut s = planner.sim().initial_state();
    assert!(matches!(
        visits(&planner, &mut s)[..],
        [Event::ProfTrain { ranks: 0b100, .. }]
    ));
}

#[test]
fn a_trainer_that_does_not_teach_the_rank_is_not_visited() {
    // Teaches up to the first rank only; at skill 130 the character needs the third.
    let p = tailor_with_trainer(75, 50.0);
    let planner = planner(&p);
    let mut s = planner.sim().initial_state();
    s.level = 5 + 26;
    let events = visits(&planner, &mut s);
    assert!(
        matches!(events[..], [Event::ProfTrain { ranks: 0b1, .. }]),
        "only the rank the trainer teaches: {events:?}"
    );
    assert_eq!(visits(&planner, &mut s).len(), 0, "no trip for ranks nobody teaches");
}

#[test]
fn nothing_happens_when_the_option_is_off() {
    let mut p = tailor_with_trainer(75, 50.0);
    p.model.profession_trainers.clear();
    let planner = planner(&p);
    let mut s = planner.sim().initial_state();
    s.level = 20;
    let before = s.time;
    assert_eq!(visits(&planner, &mut s).len(), 0);
    assert_eq!(s.time, before);
}

/// A character met in game at level 25 with its tailoring at 100 knows the first two ranks: the
/// trainers are not visited for them again; a new character, at level 1, knows none.
#[test]
fn a_character_met_in_game_knows_the_ranks_its_skill_needs() {
    let mut p = tailor_with_trainer(150, 50.0);
    p.profile.from_level = 25;
    let planner = planner(&p);
    let mut s = planner.sim().initial_state();
    assert_eq!(s.ranks[0], 0b11, "skill 100: apprentice and journeyman");
    assert_eq!(visits(&planner, &mut s).len(), 0, "nothing to learn again");
    p.profile.from_level = 1;
    assert_eq!(
        super::planner(&p).sim().initial_state().ranks[0],
        0,
        "a new character knows none"
    );
}

/// The nearby seller offers Expert Cooking at skill 125, including characters below level 20.
fn secondary_with_book(key: &str, skill: i64) -> Prepared {
    let mut p = quests_at_start(1);
    let def = crate::profession::find(key).unwrap();
    let book = crate::profession::expert_book(def.skill_id).unwrap();
    let mut loc = p.model.start.clone();
    loc.pos.x += 50.0;
    p.model.professions = vec![ProfessionPlan {
        key: key.into(),
        name: def.name.into(),
        target: 225,
        start: 5,
        curve: vec![skill; 61],
        members: 1,
    }];
    p.model.profession_trainers = vec![ProfessionTrainer {
        line: book.line,
        cap: 225,
        loc,
        book: Some(book),
    }];
    p.params.profession_trainers = true;
    p.profile.from_level = 15;
    p.profile.to_level = 60;
    p
}

#[test]
fn expert_cooking_book_needs_skill_125_but_not_level_twenty() {
    let below = secondary_with_book("cooking", 124);
    let below_planner = planner(&below);
    let mut below_state = below_planner.sim().initial_state();
    assert!(visits(&below_planner, &mut below_state).is_empty());

    let p = secondary_with_book("cooking", 125);
    let planner = planner(&p);
    let mut s = planner.sim().initial_state();
    assert_eq!(s.level, 15);
    assert_eq!(s.ranks[0], 0b11);
    let events = visits(&planner, &mut s);
    assert!(
        matches!(events[..], [Event::ProfTrain { ranks: 0b100, .. }]),
        "{events:?}"
    );
    assert_eq!(s.ranks[0], 0b111);
    assert!(visits(&planner, &mut s).is_empty(), "the book is read only once");
}

#[test]
fn a_far_cookbook_seller_is_visited_once_when_the_curve_passes_150() {
    let mut p = secondary_with_book("cooking", 150);
    p.model.profession_trainers[0].loc.pos.x = p.model.start.pos.x + 1500.0;
    p.model.professions[0].curve[16] = 151;
    let planner = planner(&p);
    let mut s = planner.sim().initial_state();
    let before = s.time;
    let travel = s.spent.travel;
    let training = s.spent.training;
    assert_eq!(s.ranks[0], 0b11);
    assert!(visits(&planner, &mut s).is_empty(), "no distant trip at skill 150");
    assert_eq!(s.time, before);
    assert_eq!(s.spent.travel, travel);

    s.level = 16;
    let events = visits(&planner, &mut s);
    assert!(
        matches!(events[..], [Event::ProfTrain { ranks: 0b100, .. }]),
        "one Expert purchase after the curve passes 150: {events:?}"
    );
    assert_eq!(s.ranks[0], 0b111);
    assert!(s.spent.travel > travel, "the vendor trip is counted");
    assert_eq!(s.spent.training - training, p.params.train_time);
    assert!(s.pos.dist(&p.model.profession_trainers[0].loc.pos) < 1.0);
    let after = s.time;
    assert!(visits(&planner, &mut s).is_empty(), "the book is not bought again");
    assert_eq!(s.time, after);
}

#[test]
fn the_expert_cooking_book_cannot_replace_learning_the_lower_ranks() {
    let p = secondary_with_book("cooking", 125);
    let planner = planner(&p);
    for known in [0, 0b1] {
        let mut s = planner.sim().initial_state();
        s.ranks[0] = known;
        assert!(visits(&planner, &mut s).is_empty());
        assert_eq!(s.ranks[0], known, "the book teaches neither apprentice nor journeyman");
    }
}

#[test]
fn a_reported_expert_cap_avoids_buying_the_book_at_skill_125() {
    for (cap, learns) in [(Some(225), false), (Some(150), true), (None, true)] {
        let mut p = secondary_with_book("cooking", 125);
        p.model.initial.profession_caps = cap.into_iter().map(|cap| (185, cap)).collect();
        let planner = planner(&p);
        let mut s = planner.sim().initial_state();
        assert_eq!(s.ranks[0], if learns { 0b11 } else { 0b111 });
        assert_eq!(!visits(&planner, &mut s).is_empty(), learns);
    }
}

#[test]
fn cooking_goals_that_stop_at_150_do_not_buy_the_book() {
    for target in [125, 150] {
        let mut p = secondary_with_book("cooking", 125);
        p.model.professions[0].target = target;
        let planner = planner(&p);
        let mut state = planner.sim().initial_state();
        assert!(visits(&planner, &mut state).is_empty());
        assert_eq!(state.ranks[0], 0b11);
    }
}

#[test]
fn fishing_expert_book_observes_the_editions_character_level_requirement() {
    for edition in Edition::ALL {
        let mut p = secondary_with_book("fishing", 125);
        p.params.edition = edition;
        p.profile.from_level = 19;
        let planner = planner(&p);
        let mut state = planner.sim().initial_state();
        let before = state.time;
        let events = visits(&planner, &mut state);
        if edition == Edition::Tbc {
            assert!(matches!(events[..], [Event::ProfTrain { ranks: 0b100, .. }]));
        } else {
            assert!(
                events.is_empty(),
                "Expert Fishing needs character level 20 in {edition:?}"
            );
            assert_eq!(state.time, before, "no trip for a book the character cannot read");
            state.level = 20;
            assert!(matches!(
                visits(&planner, &mut state)[..],
                [Event::ProfTrain { ranks: 0b100, .. }]
            ));
        }
    }
}

#[test]
fn first_aid_expert_book_needs_skill_125_without_a_character_level_twenty_gate() {
    for skill in [124, 125] {
        let p = secondary_with_book("first_aid", skill);
        let planner = planner(&p);
        let mut state = planner.sim().initial_state();
        assert_eq!(state.level, 15);
        let events = visits(&planner, &mut state);
        if skill == 124 {
            assert!(events.is_empty());
        } else {
            assert!(matches!(events[..], [Event::ProfTrain { ranks: 0b100, .. }]));
        }
    }
}

#[test]
fn secondary_books_respect_reported_caps_and_goals_ending_at_150() {
    for key in ["cooking", "fishing", "first_aid"] {
        for cap in [150, 225] {
            for target in [150, 225] {
                let mut p = secondary_with_book(key, 125);
                p.profile.from_level = 20;
                p.model.professions[0].target = target;
                p.model.initial.profession_caps = vec![(crate::profession::skill_line(key), cap)];
                let planner = planner(&p);
                let mut state = planner.sim().initial_state();
                assert_eq!(
                    !visits(&planner, &mut state).is_empty(),
                    cap == 150 && target > 150,
                    "{key}, learned cap {cap}, target {target}"
                );
            }
        }
    }
}

/// Cooking's trainers teach up to journeyman: past skill 150 the character buys the expert book
/// from its vendor, not from the trainer next door.
#[test]
fn the_expert_rank_of_cooking_comes_from_its_book() {
    let mut p = quests_at_start(1);
    let mut near = p.model.start.clone();
    near.pos.x += 50.0;
    let mut far = p.model.start.clone();
    far.pos.x += 1500.0;
    p.model.professions = vec![ProfessionPlan {
        key: "cooking".to_owned(),
        name: "Cooking".to_owned(),
        target: 300,
        start: 5,
        curve: (0..=60).map(|l: i64| (8 * (l - 5)).clamp(0, 300)).collect(),
        members: 1,
    }];
    p.model.profession_trainers = vec![
        ProfessionTrainer {
            line: 185,
            cap: 150,
            loc: near,
            book: None,
        },
        ProfessionTrainer {
            line: 185,
            cap: 225,
            loc: far,
            book: crate::profession::expert_book(185),
        },
    ];
    p.params.profession_trainers = true;
    p.profile.to_level = 60;
    let planner = planner(&p);
    let mut s = planner.sim().initial_state();
    // Skill 160: apprentice and journeyman from the trainer, expert needed from the book.
    s.level = 25;
    let events = visits(&planner, &mut s);
    assert!(
        matches!(
            events[..],
            [
                Event::ProfTrain {
                    trainer: 0,
                    ranks: 0b11,
                    ..
                },
                Event::ProfTrain {
                    trainer: 1,
                    ranks: 0b100,
                    ..
                }
            ]
        ),
        "{events:?}"
    );
}

#[test]
fn profession_visits_expand_into_explicit_steps_and_survive_editor_saves() {
    use crate::job::{Editor, RouteStep};
    use crate::model::Names;
    use crate::plan::Edit;
    for away in [50.0, 1500.0] {
        let mut p = tailor_with_trainer(300, away);
        p.profile.from_level = 51;
        p.model.quests[0].level = 51;
        p.model.initial.profession_caps = vec![(LINE, 225)];
        p.model.profession_trainers[0].loc.id = 123456;
        let input = [Edit::Stop {
            stop: Stop::quest(0, Kind::Accept),
            farm: false,
            spot: None,
        }];
        let expanded = planner(&p).expand(&input);
        assert!(expanded.contains(&Edit::Profession {
            profession: 0,
            trainer: 0,
            ranks: 0b1000
        }));
        let editor = Editor::from_prepared(p);
        let visit = RouteStep::Profession {
            line: LINE,
            trainer: 123456,
            ranks: 0b1000,
        };
        let encoded = serde_json::to_string(&visit).unwrap();
        assert_eq!(serde_json::from_str::<RouteStep>(&encoded).unwrap(), visit);
        let steps = [
            visit.clone(),
            visit.clone(),
            RouteStep::Accept { quest: 900_000 },
            RouteStep::TurnIn { quest: 900_000 },
        ];
        let report = editor.simulate(&steps, &Names::default());
        assert_eq!(report.errors, 0);
        assert_eq!(report.steps[0].status, "done");
        assert_eq!(report.steps[1].status, "skipped");
        assert_eq!(report.breakdown.training, 30.0, "one lesson");
        let saved = editor.save(&steps, vec![]).unwrap();
        assert_eq!(
            saved
                .route
                .steps
                .iter()
                .filter(|s| s.kind == crate::export::StepKind::Profession)
                .count(),
            1
        );
        let (opened, _) = editor.steps(&saved);
        let saved_again = editor.save(&opened, vec![]).unwrap();
        assert_eq!(saved_again.route.total_time, saved.route.total_time);
        assert_eq!(
            saved_again
                .route
                .steps
                .iter()
                .filter(|s| s.kind == crate::export::StepKind::Profession)
                .count(),
            1
        );

        // The released explicit plan omitted the visit, while its rendered guide kept it.
        let mut old = saved.clone();
        old.plan.retain(|s| !matches!(s, RouteStep::Profession { .. }));
        let (restored, _) = editor.steps(&old);
        assert!(matches!(
            restored[0],
            RouteStep::Profession {
                line: LINE,
                trainer: 123456,
                ..
            }
        ));
        assert_eq!(editor.simulate(&restored, &Names::default()).errors, 0);
        // Removing a visit in the editor must not secretly put it back.
        let removed = editor.save(&[], vec![]).unwrap();
        assert_eq!(editor.steps(&removed).0, Vec::<RouteStep>::new());
    }
}

#[test]
fn edited_profession_visits_check_eligibility_and_provider() {
    use crate::job::{Editor, RouteStep};
    use crate::model::Names;
    let mut p = tailor_with_trainer(300, 50.0);
    p.profile.from_level = 20;
    p.model.initial.profession_caps = vec![(LINE, 150)];
    p.model.profession_trainers[0].loc.id = 123456;
    let editor = Editor::from_prepared(p);
    for (line, trainer, ranks) in [
        (LINE, 123456, 8),
        (LINE, 123456, 0),
        (LINE, 123456, 16),
        (171, 123456, 1),
        (LINE, 999999, 1),
    ] {
        let steps = [RouteStep::Profession { line, trainer, ranks }];
        assert_eq!(editor.simulate(&steps, &Names::default()).errors, 1);
        assert!(editor.save(&steps, vec![]).is_err());
    }
}

#[test]
fn explicit_expert_book_keeps_prerequisites_and_learns_only_once() {
    use crate::job::{Editor, RouteStep};
    use crate::model::Names;
    let mut p = secondary_with_book("cooking", 125);
    p.model.profession_trainers[0].loc.id = 123456;
    let steps = [RouteStep::Profession {
        line: 185,
        trainer: 123456,
        ranks: 4,
    }];
    let editor = Editor::from_prepared(p);
    let saved = editor.save(&steps, vec![]).unwrap();
    assert!(
        saved
            .route
            .steps
            .iter()
            .any(|s| s.kind == crate::export::StepKind::Profession && s.skill == Some(225))
    );
    assert_eq!(editor.simulate(&editor.steps(&saved).0, &Names::default()).errors, 0);
    let mut p = secondary_with_book("cooking", 125);
    p.model.profession_trainers[0].loc.id = 123456;
    p.model.initial.profession_caps = vec![(185, 75)];
    assert_eq!(Editor::from_prepared(p).simulate(&steps, &Names::default()).errors, 1);
}

#[test]
fn deleting_lower_rank_training_does_not_allow_an_artisan_lesson() {
    use crate::job::{Editor, RouteStep};
    let mut p = tailor_with_trainer(300, 50.0);
    p.profile.from_level = 51;
    p.model.initial.profession_caps = vec![(LINE, 0)];
    p.model.profession_trainers[0].loc.id = 123456;
    let editor = Editor::from_prepared(p);
    assert!(
        editor
            .save(
                &[RouteStep::Profession {
                    line: LINE,
                    trainer: 123456,
                    ranks: 8
                }],
                vec![]
            )
            .is_err()
    );
    assert!(
        editor
            .save(
                &[RouteStep::Profession {
                    line: LINE,
                    trainer: 123456,
                    ranks: 15
                }],
                vec![]
            )
            .is_ok()
    );
}

#[test]
fn restored_profession_visit_stays_after_repeated_vendor_and_quest_anchors() {
    use crate::job::{Editor, RouteStep};
    let mut p = tailor_with_trainer(300, 50.0);
    p.profile.from_level = 51;
    p.model.quests[0].level = 51;
    p.model.initial.profession_caps = vec![(LINE, 225)];
    p.model.profession_trainers[0].loc.id = 123456;
    let mut vendor = p.model.start.clone();
    vendor.id = 98765;
    p.model.vendors = vec![vendor];
    let editor = Editor::from_prepared(p);
    let steps = [
        RouteStep::Sell { vendor: 98765 },
        RouteStep::Accept { quest: 900_000 },
        RouteStep::Profession {
            line: LINE,
            trainer: 123456,
            ranks: 8,
        },
        RouteStep::Sell { vendor: 98765 },
        RouteStep::TurnIn { quest: 900_000 },
    ];
    let mut old = editor.save(&steps, vec![]).unwrap();
    old.plan.retain(|s| !matches!(s, RouteStep::Profession { .. }));
    let (restored, rebuilt) = editor.steps(&old);
    assert!(rebuilt);
    assert_eq!(restored.len(), 5);
    assert_eq!(restored[0], steps[0]);
    assert_eq!(restored[1], steps[1]);
    assert!(matches!(restored[2], RouteStep::Profession { .. }));
    assert_eq!(restored[3..], steps[3..]);
    assert_eq!(
        editor.save(&restored, vec![]).unwrap().route.total_time,
        old.route.total_time
    );

    // Delete the lesson but retain the actual route around it; reopening cannot restore it.
    let removed = editor.save(&old.plan, vec![]).unwrap();
    assert_eq!(editor.steps(&removed).0, old.plan);
}

#[test]
fn a_known_trainer_cannot_teach_a_rank_above_its_cap() {
    use crate::job::{Editor, RouteStep};
    let mut p = tailor_with_trainer(150, 50.0);
    p.profile.from_level = 51;
    p.model.initial.profession_caps = vec![(LINE, 150)];
    p.model.profession_trainers[0].loc.id = 123456;
    assert!(
        Editor::from_prepared(p)
            .save(
                &[RouteStep::Profession {
                    line: LINE,
                    trainer: 123456,
                    ranks: 4
                }],
                vec![]
            )
            .is_err()
    );
}

#[test]
fn computed_profession_visits_keep_their_time_through_editor_replay() {
    use crate::job::{self, Editor, PlanRequest, RouteStep};
    use crate::model::Names;
    for away in [50.0, 1500.0] {
        let mut p = tailor_with_trainer(300, away);
        p.profile.from_level = 51;
        p.profile.to_level = 52;
        p.model.quests[0].level = 51;
        p.model.quests[0].required = true;
        p.model.quests[0].xp = 1000;
        p.model.initial.profession_caps = vec![(LINE, 225)];
        p.model.profession_trainers[0].loc.id = 123456;
        let request: PlanRequest = serde_json::from_value(serde_json::json!({
            "race":"human", "class":"warrior", "from_level":51, "to_level":52
        }))
        .unwrap();
        let interrupt = job::Interrupt::default();
        interrupt.stop();
        let (out, prepared) = job::plan_prepared(p, &request, &|_| {}, &interrupt, None).unwrap();
        assert!(out.plan.iter().any(|s| matches!(
            s,
            RouteStep::Profession {
                trainer: 123456,
                ranks: 8,
                ..
            }
        )));
        let editor = Editor::from_prepared(prepared);
        let (steps, rebuilt) = editor.steps(&out);
        assert!(!rebuilt);
        let replay = editor.simulate(&steps, &Names::default());
        assert_eq!(replay.errors, 0);
        assert_eq!(replay.total_time, out.route.total_time);
        let saved = editor.save(&steps, vec![]).unwrap();
        assert_eq!(saved.route.total_time, out.route.total_time);
        assert_eq!(
            saved
                .route
                .steps
                .iter()
                .filter(|s| s.kind == crate::export::StepKind::Profession)
                .count(),
            1
        );
    }
}

#[test]
fn restored_visits_stay_on_the_correct_side_of_flights_boats_and_teleports() {
    use crate::job::{Editor, RouteStep};
    use crate::testing::{At, Q, Scenario};
    for travel_kind in 0..3 {
        for after_travel in [false, true] {
            let mut p = Scenario::new()
                .levels(51, 52)
                .zone(2, "Away")
                .flight_master(23, "Home", 1, 50.0, 50.0)
                .flight_master(25, "Away", 2, 50.0, 50.0)
                .knows_flight(23)
                .knows_flight(25)
                .teleport("Teleport Away", 1, 2, 50.0, 50.0)
                .boat(
                    "Ferry",
                    At {
                        zone: 1,
                        x: 50.0,
                        y: 50.0,
                    },
                    At {
                        zone: 2,
                        x: 50.0,
                        y: 50.0,
                    },
                    60.0,
                )
                .quest(Q::new(900, "Home quest").level(51).giver(1, 50.0, 50.0))
                .quest(Q::new(901, "Away quest").level(51).giver(2, 50.0, 50.0))
                .build();
            p.model.teleports[0].ability = 1;
            p.model.initial.abilities = 1;
            let mut loc = p.model.quests[usize::from(after_travel)].starts[0].clone();
            loc.id = 123456;
            p.model.professions = vec![tailoring()];
            p.model.profession_trainers = vec![ProfessionTrainer {
                line: LINE,
                cap: 300,
                loc,
                book: None,
            }];
            p.model.initial.profession_caps = vec![(LINE, 225)];
            p.params.profession_trainers = true;
            let editor = Editor::from_prepared(p);
            let travel = if travel_kind == 1 {
                serde_json::from_value(serde_json::json!({
                    "kind":"link", "first":{"name":"Ferry","to":2}, "last":{"name":"Ferry","to":2}
                }))
                .unwrap()
            } else if travel_kind == 2 {
                RouteStep::Teleport {
                    spell: "Teleport Away".into(),
                }
            } else {
                RouteStep::Fly { from: 23, to: 25 }
            };
            let visit = RouteStep::Profession {
                line: LINE,
                trainer: 123456,
                ranks: 8,
            };
            let mut steps = vec![RouteStep::Accept { quest: 900 }];
            if after_travel {
                steps.extend([travel.clone(), visit]);
            } else {
                steps.extend([visit, travel.clone()]);
            }
            steps.push(RouteStep::Accept { quest: 901 });
            let mut old = editor.save(&steps, vec![]).unwrap();
            old.plan.retain(|s| !matches!(s, RouteStep::Profession { .. }));
            let (restored, rebuilt) = editor.steps(&old);
            assert!(rebuilt);
            assert!(matches!(
                restored[if after_travel { 2 } else { 1 }],
                RouteStep::Profession { .. }
            ));
            assert_eq!(restored[if after_travel { 1 } else { 2 }], travel);
            let saved = editor.save(&restored, vec![]).unwrap();
            assert_eq!(saved.route.total_time, old.route.total_time);
        }
    }
}
