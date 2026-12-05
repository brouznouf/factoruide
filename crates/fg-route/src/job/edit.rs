//! Editing a computed guide by hand: its route as steps by game IDs (kept with the guide), moved,
//! removed or added, and replayed after each change to tell whether the guide still holds and how
//! long it takes.

use super::{PlanOutcome, PlanRequest, Prepared, prepare};
use crate::export::{self, MapPointOut, Route, StepKind, TargetKind};
use crate::model::Names;
use crate::plan::{Breakdown, Edit, Edited, Event, Farmed, Kind, Outcome, Planner, Stop, fmt_time};
use crate::terrain::Walks;
use anyhow::{Result, bail};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::sync::Arc;

/// A step of a guide's route by game IDs: what the guide editor moves, removes and adds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RouteStep {
    Accept {
        quest: i64,
    },
    /// `farm`: kill every normal mob met on the way to it (beyond the farming cap).
    Objective {
        quest: i64,
        objective: u8,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        farm: bool,
        /// Where it is done among its places (0 its own, then the others), as computed; none:
        /// the best from where the character is (guides saved before).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        spot: Option<u8>,
    },
    TurnIn {
        quest: i64,
    },
    /// Learn a flight path (taxi node ID).
    FlightMaster {
        node: i64,
    },
    /// Bind the hearthstone at an inn (its innkeeper's ID).
    Bind {
        inn: i64,
    },
    /// Back to the inn: the hearthstone, or the shaman's Astral Recall.
    Hearth {
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        recall: bool,
    },
    /// Fly between two known flight paths (taxi node IDs).
    Fly {
        from: i64,
        to: i64,
    },
    /// Run a dungeon (its area ID).
    Dungeon {
        dungeon: i64,
    },
    /// Boats, zeppelins or trams: board `first`, leave `last` (the same when direct).
    Link {
        first: LinkRef,
        last: LinkRef,
    },
    /// Cast a class teleport (its spell name).
    Teleport {
        spell: String,
    },
    /// Die on purpose, back at the nearest spirit healer.
    #[serde(rename = "deathskip")]
    DeathSkip,
    /// Learn the class spells at a trainer (its NPC ID).
    Train {
        trainer: i64,
    },
    /// Learn profession ranks (bit 0 apprentice through bit 3 artisan) at this NPC.
    Profession {
        line: i64,
        trainer: i64,
        ranks: u8,
    },
    /// Sell the bags' loot at a vendor (its NPC ID).
    Sell {
        vendor: i64,
    },
    /// Give up a quest of the log.
    Abandon {
        quest: i64,
    },
    /// Kill mobs of the character's level where it stands.
    Grind {
        mobs: u32,
    },
    /// Kill mobs of the character's level up to a level, at the camps of its levels.
    GrindTo {
        level: i64,
    },
}

/// A transport link one way: its name and the zone it leads to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkRef {
    pub name: String,
    pub to: i64,
}

/// The steps of a route found by the optimizer: each thing its simulation did, a step.
pub(super) fn route_steps(planner: &Planner<'_>, route: &[Stop]) -> Vec<RouteStep> {
    let edits: Vec<Edit> = (route.iter())
        .map(|&stop| Edit::Stop {
            stop,
            farm: false,
            spot: None,
        })
        .collect();
    planner
        .expand(&edits)
        .into_iter()
        .map(|edit| RouteStep::of(edit, planner))
        .collect()
}

impl RouteStep {
    /// The step of a planner's edit, by game IDs.
    fn of(edit: Edit, planner: &Planner<'_>) -> Self {
        let (model, world) = (planner.model, planner.world);
        let link = |i: usize| LinkRef {
            name: world.links[i].name.clone(),
            to: world.links[i].to_zone,
        };
        match edit {
            Edit::Stop { stop, farm, spot } => {
                let i = stop.index as usize;
                match stop.kind {
                    Kind::Accept => Self::Accept {
                        quest: model.quests[i].id,
                    },
                    Kind::Objective(objective) => Self::Objective {
                        quest: model.quests[i].id,
                        objective,
                        farm,
                        spot,
                    },
                    Kind::TurnIn => Self::TurnIn {
                        quest: model.quests[i].id,
                    },
                    Kind::LearnFlight => Self::FlightMaster {
                        node: world.taxi_nodes[i].id,
                    },
                    Kind::Bind => Self::Bind { inn: model.inns[i].id },
                    Kind::Hearth => Self::Hearth { recall: i == 1 },
                    Kind::Dungeon => Self::Dungeon {
                        dungeon: model.dungeons[i].area,
                    },
                }
            }
            Edit::Fly { from, to } => Self::Fly {
                from: world.taxi_nodes[from].id,
                to: world.taxi_nodes[to].id,
            },
            Edit::Link { first, last } => Self::Link {
                first: link(first),
                last: link(last),
            },
            Edit::Teleport { to } => Self::Teleport {
                spell: model.teleports[to].name.clone(),
            },
            Edit::DeathSkip => Self::DeathSkip,
            Edit::Train { trainer } => Self::Train {
                trainer: model.trainers[trainer].id,
            },
            Edit::Profession {
                profession,
                trainer,
                ranks,
            } => Self::Profession {
                line: crate::profession::skill_line(&model.professions[profession].key),
                trainer: model.profession_trainers[trainer].loc.id,
                ranks,
            },
            Edit::Sell { vendor } => Self::Sell {
                vendor: model.vendors[vendor].id,
            },
            Edit::Abandon { quest } => Self::Abandon {
                quest: model.quests[quest as usize].id,
            },
            Edit::Grind { mobs } => Self::Grind { mobs },
            Edit::GrindTo { level } => Self::GrindTo { level },
        }
    }

    /// The step for the planner, or why it cannot be one (not in this character's data).
    pub(super) fn resolve(&self, planner: &Planner<'_>) -> Result<Edit, &'static str> {
        let (model, world) = (planner.model, planner.world);
        let quest = |id: i64| model.index.get(&id).map(|&i| i as u32).ok_or("quest not available");
        let node = |id: i64| {
            world
                .taxi_nodes
                .iter()
                .position(|n| n.id == id)
                .ok_or("unknown flight path")
        };
        let stop = |index: u32, kind: Kind| Edit::Stop {
            stop: Stop { index, kind },
            farm: false,
            spot: None,
        };
        let link = |l: &LinkRef| {
            world
                .links
                .iter()
                .position(|x| x.name == l.name && x.to_zone == l.to)
                .ok_or("unknown crossing")
        };
        Ok(match *self {
            Self::Accept { quest: id } => stop(quest(id)?, Kind::Accept),
            Self::Objective {
                quest: id,
                objective,
                farm,
                spot,
            } => {
                let index = quest(id)?;
                if usize::from(objective) >= model.quests[index as usize].objectives.len() {
                    return Err("unknown objective");
                }
                Edit::Stop {
                    stop: Stop {
                        index,
                        kind: Kind::Objective(objective),
                    },
                    farm,
                    spot,
                }
            }
            Self::TurnIn { quest: id } => stop(quest(id)?, Kind::TurnIn),
            Self::FlightMaster { node: id } => stop(node(id)? as u32, Kind::LearnFlight),
            Self::Bind { inn } => {
                let i = model
                    .inns
                    .iter()
                    .enumerate()
                    .position(|(i, l)| l.id == inn && i != model.start_inn)
                    .ok_or("unknown inn")?;
                stop(i as u32, Kind::Bind)
            }
            Self::Hearth { recall } => stop(u32::from(recall), Kind::Hearth),
            Self::Fly { from, to } => Edit::Fly {
                from: node(from)?,
                to: node(to)?,
            },
            Self::Dungeon { dungeon } => {
                let i = model
                    .dungeons
                    .iter()
                    .position(|d| d.area == dungeon)
                    .ok_or("unknown dungeon")?;
                stop(i as u32, Kind::Dungeon)
            }
            Self::Link { ref first, ref last } => Edit::Link {
                first: link(first)?,
                last: link(last)?,
            },
            Self::DeathSkip => Edit::DeathSkip,
            Self::Teleport { ref spell } => Edit::Teleport {
                to: model
                    .teleports
                    .iter()
                    .position(|t| t.name == *spell)
                    .ok_or("teleport not learned")?,
            },
            Self::Train { trainer } => Edit::Train {
                trainer: model
                    .trainers
                    .iter()
                    .position(|t| t.id == trainer)
                    .ok_or("unknown trainer")?,
            },
            Self::Profession { line, trainer, ranks } => Edit::Profession {
                profession: model
                    .professions
                    .iter()
                    .position(|p| crate::profession::skill_line(&p.key) == line)
                    .ok_or("profession not planned")?,
                trainer: model
                    .profession_trainers
                    .iter()
                    .position(|t| t.line == line && t.loc.id == trainer)
                    .ok_or("unknown profession trainer")?,
                ranks,
            },
            Self::Sell { vendor } => Edit::Sell {
                vendor: model
                    .vendors
                    .iter()
                    .position(|v| v.id == vendor)
                    .ok_or("unknown vendor")?,
            },
            Self::Abandon { quest: id } => Edit::Abandon { quest: quest(id)? },
            Self::Grind { mobs } => Edit::Grind { mobs },
            Self::GrindTo { level } => Edit::GrindTo { level },
        })
    }
}

/// A computed guide being edited: the character, its settings and the world, loaded once.
pub struct Editor {
    pub(super) prepared: Prepared,
}

/// A guide edited by hand as replayed.
#[derive(Debug, Clone, Serialize)]
pub struct EditReport {
    /// Real play time, final grind included.
    pub total_time: f64,
    pub total_time_text: String,
    pub breakdown: Breakdown,
    pub steps: Vec<StepReport>,
    /// Steps that are not possible: the guide cannot be saved.
    pub errors: usize,
    /// Grinding added at the end to reach the target level (seconds): the steps fall short.
    pub final_grind: f64,
    /// Quests taken but never turned in.
    pub unfinished: Vec<QuestRef>,
}

#[derive(Debug, Clone, Serialize)]
pub struct QuestRef {
    pub id: i64,
    pub name: String,
}

/// What a step of an edited guide did.
#[derive(Debug, Clone, Serialize)]
pub struct StepReport {
    /// done, skipped (nothing to do there) or error (not possible).
    pub status: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<&'static str>,
    /// Time before and after it, level after it, and the XP it gave.
    pub start: f64,
    pub end: f64,
    pub level: i64,
    pub xp: i64,
    /// The line of the guide it writes (none when skipped or not possible).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<Line>,
    /// Mobs farmed on the way to it, and for an objective without `farm`, what killing every mob
    /// on the way would give.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub farm: Option<Farmed>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub farm_all: Option<Farmed>,
    /// Done, but not as the planner would (a walk through a zone too strong for the character).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub warning: Option<&'static str>,
}

/// A line of the guide.
#[derive(Debug, Clone, Serialize)]
pub struct Line {
    pub kind: StepKind,
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub zone: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub bg: bool,
    /// Where it takes place, on its zone's map.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub map: Option<MapPointOut>,
}

/// What can be added to a guide: the character's quests, inns, class trainers, flight paths and
/// dungeons.
#[derive(Debug, Clone, Serialize)]
pub struct EditCatalog {
    pub quests: Vec<CatalogQuest>,
    pub inns: Vec<CatalogPlace>,
    pub trainers: Vec<CatalogPlace>,
    pub nodes: Vec<CatalogPlace>,
    pub dungeons: Vec<CatalogDungeon>,
    /// Boats, zeppelins, trams and portals, each one way.
    pub links: Vec<CatalogLink>,
    /// The character learns Astral Recall (a second hearthstone).
    pub recall: bool,
}

/// A transport link one way: its step, and the zones it goes from and to.
#[derive(Debug, Clone, Serialize)]
pub struct CatalogLink {
    pub link: LinkRef,
    pub from: String,
    pub to: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct CatalogQuest {
    pub id: i64,
    pub name: String,
    pub level: i64,
    pub min_level: i64,
    /// Zone of its giver.
    pub zone: String,
    pub objectives: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct CatalogPlace {
    pub id: i64,
    pub name: String,
    pub zone: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct CatalogDungeon {
    pub id: i64,
    pub name: String,
    pub min_level: i64,
    pub max_level: i64,
}

impl Editor {
    /// Load what the guide of `request` was computed from (with `walks`, the walking memory kept
    /// between jobs).
    pub fn open(
        conn: &Connection,
        overrides: &super::Overrides,
        request: &PlanRequest,
        walks: Option<&Arc<Walks>>,
    ) -> Result<Self> {
        let mut prepared = prepare(conn, overrides, request, &|_| {})?;
        if let Some(walks) = walks {
            prepared.world.terrain.share(Arc::clone(walks));
        }
        Ok(Self { prepared })
    }

    /// The editor of a guide computed from what `prepared` holds (a scenario built by hand, in the
    /// tests).
    #[cfg(any(test, feature = "testing"))]
    pub fn from_prepared(prepared: Prepared) -> Self {
        Self { prepared }
    }

    /// The empty guide of a manual guide, as `manual` makes it.
    #[cfg(any(test, feature = "testing"))]
    pub fn blank_guide(&self) -> PlanOutcome {
        self.blank(Vec::new())
    }

    /// The planner of the edited guides: it does only what the steps say (`Planner::explicit`).
    pub(super) fn planner(&self) -> Planner<'_> {
        let p = &self.prepared;
        Planner::new(&p.model, &p.world, &p.params, &p.profile)
            .diagnosed(&p.diagnostics)
            .explicit()
    }

    /// The route of a computed guide as steps to edit, and whether it was rebuilt from the
    /// guide's steps (a guide computed before the editor: its time may differ a little).
    pub fn steps(&self, outcome: &PlanOutcome) -> (Vec<RouteStep>, bool) {
        if outcome.explicit {
            let restored = self.restore_professions(outcome);
            let rebuilt = restored.len() != outcome.plan.len();
            return (self.enter_dungeons(self.migrate_children(restored)), rebuilt);
        }
        let (steps, rebuilt) = if outcome.plan.is_empty() {
            (self.read_guide(&outcome.route, false), true)
        } else {
            (outcome.plan.clone(), false)
        };
        (self.expand(&self.enter_dungeons(self.migrate_children(steps))), rebuilt)
    }

    /// Released explicit plans omitted profession events. Recover only visits still present
    /// in their rendered guide; a newly saved guide with a visit removed has no such event.
    fn restore_professions(&self, outcome: &PlanOutcome) -> Vec<RouteStep> {
        let mut steps = outcome.plan.clone();
        if steps.iter().any(|s| matches!(s, RouteStep::Profession { .. })) {
            return steps;
        }
        let rendered = self.read_guide(&outcome.route, true);
        let mut cursor = 0;
        for (i, step) in rendered.iter().enumerate() {
            if !matches!(step, RouteStep::Profession { .. }) {
                if let Some(at) = steps[cursor..].iter().position(|s| match (s, step) {
                    (
                        RouteStep::Objective {
                            quest: a, objective: b, ..
                        },
                        RouteStep::Objective {
                            quest: c, objective: d, ..
                        },
                    ) => (a, b) == (c, d),
                    _ => s == step,
                }) {
                    cursor += at + 1;
                }
                continue;
            }
            // Insert before the next surviving action, not at the end of the route.
            let at = rendered[i + 1..]
                .iter()
                .find_map(|next| {
                    steps[cursor..]
                        .iter()
                        .position(|s| match (s, next) {
                            (
                                RouteStep::Objective {
                                    quest: a, objective: b, ..
                                },
                                RouteStep::Objective {
                                    quest: c, objective: d, ..
                                },
                            ) => (a, b) == (c, d),
                            _ => s == next,
                        })
                        .map(|j| cursor + j)
                })
                .unwrap_or(steps.len());
            steps.insert(at, step.clone());
            cursor = at + 1;
        }
        steps
    }

    /// A guide made when a dungeon's run did what is inside it: after its run, the quests taken
    /// inside it (a boss's drop, wherever the guide took them) and the objectives inside it of
    /// the quests in the log become steps of their own, in the order the guide shows them.
    fn enter_dungeons(&self, mut steps: Vec<RouteStep>) -> Vec<RouteStep> {
        let model = &self.prepared.model;
        let quest_of = |id: i64| model.index.get(&id).map(|&i| &model.quests[i]);
        let inside = |l: &crate::model::Loc, d: usize| l.inside.map(usize::from) == Some(d);
        // Whether a step takes place inside dungeon `d`.
        let in_dungeon = |s: &RouteStep, d: usize| match s {
            RouteStep::Accept { quest } => quest_of(*quest).is_some_and(|q| q.starts.iter().all(|l| inside(l, d))),
            RouteStep::TurnIn { quest } => quest_of(*quest).is_some_and(|q| q.ends.iter().all(|l| inside(l, d))),
            RouteStep::Objective { quest, objective, .. } => quest_of(*quest)
                .and_then(|q| q.objectives.get(usize::from(*objective)))
                .is_some_and(|o| inside(&o.loc, d)),
            _ => false,
        };
        let mut k = 0;
        while k < steps.len() {
            let RouteStep::Dungeon { dungeon: area } = steps[k] else {
                k += 1;
                continue;
            };
            let Some(d) = model.dungeons.iter().position(|x| x.area == area) else {
                k += 1;
                continue;
            };
            // Saved with its stops inside: nothing to do.
            if steps.iter().any(|s| in_dungeon(s, d)) {
                k += 1;
                continue;
            }
            // In the log at the run: taken before it (or at the start), not handed in before it.
            let before = &steps[..k];
            let mut quests: Vec<i64> = (model.initial.accepted.iter())
                .map(|&i| model.quests[i].id)
                // An unused logged quest was abandoned at the guide's start. Do not revive
                // it merely because this old guide visits a dungeon with its objective.
                .filter(|id| {
                    steps.iter().any(|s| {
                        matches!(s, RouteStep::Accept { quest } | RouteStep::TurnIn { quest }
                            | RouteStep::Objective { quest, .. } if quest == id)
                    })
                })
                .chain(before.iter().filter_map(|s| match s {
                    RouteStep::Accept { quest } => Some(*quest),
                    _ => None,
                }))
                .filter(|q| {
                    !before
                        .iter()
                        .any(|s| matches!(s, RouteStep::TurnIn { quest } if quest == q))
                })
                .collect();
            // Taken inside wherever the guide put it: in the run.
            let mut added = Vec::new();
            let mut n = 0;
            while n < steps.len() {
                if n != k && matches!(steps[n], RouteStep::Accept { .. }) && in_dungeon(&steps[n], d) {
                    let RouteStep::Accept { quest } = steps.remove(n) else {
                        unreachable!()
                    };
                    if n < k {
                        k -= 1;
                    }
                    quests.retain(|q| *q != quest);
                    quests.push(quest);
                    added.push(RouteStep::Accept { quest });
                } else {
                    n += 1;
                }
            }
            for &id in &quests {
                let Some(q) = quest_of(id) else { continue };
                for (o, objective) in q.objectives.iter().enumerate() {
                    if inside(&objective.loc, d) {
                        added.push(RouteStep::Objective {
                            quest: id,
                            objective: o as u8,
                            farm: false,
                            spot: None,
                        });
                    }
                }
            }
            let count = added.len();
            for (n, step) in added.into_iter().enumerate() {
                steps.insert(k + 1 + n, step);
            }
            k += 1 + count;
        }
        steps
    }

    /// A guide made when a child quest (Finding the Antidote, for Need for a Cure) was folded
    /// into its parent's objectives: the objectives past the parent's own handed in the child
    /// (and took its items), which is a quest of its own now. Those steps become the child's
    /// accept, objectives and turn-in, put where the last of them was, and the parent's
    /// objectives take the numbers they have now.
    fn migrate_children(&self, steps: Vec<RouteStep>) -> Vec<RouteStep> {
        let model = &self.prepared.model;
        let in_plan: HashSet<i64> = steps
            .iter()
            .filter_map(|s| match s {
                RouteStep::Accept { quest } | RouteStep::TurnIn { quest } | RouteStep::Objective { quest, .. } => {
                    Some(*quest)
                }
                _ => None,
            })
            .collect();
        let planned = |id: i64| in_plan.contains(&id);
        let mut steps = steps;
        for parent in &model.quests {
            // The children the guide never took as quests: folded into the parent.
            let mut kids: Vec<&crate::model::Quest> = model
                .quests
                .iter()
                .filter(|c| c.pre_held.contains(&parent.id) && !planned(c.id))
                .collect();
            // A child another one needs first comes first.
            let needs = |c: &crate::model::Quest, others: &[&crate::model::Quest]| {
                others
                    .iter()
                    .filter(|o| c.pre_all.contains(&o.id) || c.pre_any.contains(&o.id))
                    .count()
            };
            let all = kids.clone();
            kids.sort_by_key(|c| needs(c, &all));
            if kids.is_empty() || !planned(parent.id) {
                continue;
            }
            let hands = |o: &crate::model::Objective| kids.iter().any(|c| o.handed_by.contains(&c.id));
            // The parent's own objectives as that guide numbered them (without those a child hands over).
            let own: Vec<u8> = (0..parent.objectives.len() as u8)
                .filter(|&k| !hands(&parent.objectives[usize::from(k)]))
                .collect();
            let past = |s: &RouteStep| {
                matches!(s, RouteStep::Objective { quest, objective, .. }
                    if *quest == parent.id && usize::from(*objective) >= own.len())
            };
            let Some(last) = steps.iter().rposition(past) else {
                continue;
            };
            let mut block = Vec::new();
            for c in &kids {
                block.push(RouteStep::Accept { quest: c.id });
                for k in 0..c.objectives.len() as u8 {
                    block.push(RouteStep::Objective {
                        quest: c.id,
                        objective: k,
                        farm: false,
                        spot: None,
                    });
                }
                block.push(RouteStep::TurnIn { quest: c.id });
            }
            // What the children hand over, then done.
            for (k, o) in parent.objectives.iter().enumerate() {
                if hands(o) {
                    block.push(RouteStep::Objective {
                        quest: parent.id,
                        objective: k as u8,
                        farm: false,
                        spot: None,
                    });
                }
            }
            let mut out = Vec::with_capacity(steps.len() + block.len());
            for (i, s) in steps.into_iter().enumerate() {
                if i == last {
                    out.append(&mut block);
                } else if past(&s) {
                    // Handed in with the child now.
                } else if let RouteStep::Objective {
                    quest,
                    objective,
                    farm,
                    spot,
                } = s
                {
                    let objective = if quest == parent.id {
                        own.get(usize::from(objective)).copied().unwrap_or(objective)
                    } else {
                        objective
                    };
                    out.push(RouteStep::Objective {
                        quest,
                        objective,
                        farm,
                        spot,
                    });
                } else {
                    out.push(s);
                }
            }
            steps = out;
        }
        self.add_repeatable_prerequisites(steps)
    }

    /// A quest the guide takes whose prerequisite is a quest the guide does not do: the
    /// guides made when repeatable quests were left out of the plan (the Paladin's Tome of
    /// Divinity needs its first, repeatable, quest). That quest is done right before.
    fn add_repeatable_prerequisites(&self, steps: Vec<RouteStep>) -> Vec<RouteStep> {
        let model = &self.prepared.model;
        let mut in_plan: HashSet<i64> = steps
            .iter()
            .filter_map(|s| match s {
                RouteStep::Accept { quest } | RouteStep::TurnIn { quest } | RouteStep::Objective { quest, .. } => {
                    Some(*quest)
                }
                _ => None,
            })
            .collect();
        let mut out = Vec::with_capacity(steps.len());
        for step in steps {
            if let RouteStep::Accept { quest } = step
                && let Some(&i) = model.index.get(&quest)
            {
                let q = &model.quests[i];
                let done = |id: &i64| {
                    in_plan.contains(id) || model.index.get(id).is_some_and(|j| model.initial.turned.contains(j))
                };
                // One of several is enough: the first the guide could do.
                let any = (!q.pre_any.is_empty() && !q.pre_any.iter().any(done))
                    .then(|| q.pre_any.iter().find(|id| model.index.contains_key(id)).copied())
                    .flatten();
                for &pre in q.pre_all.iter().chain(any.as_ref()) {
                    let Some(&j) = model.index.get(&pre) else { continue };
                    if in_plan.contains(&pre) || model.initial.turned.contains(&j) {
                        continue;
                    }
                    in_plan.insert(pre);
                    out.push(RouteStep::Accept { quest: pre });
                    for k in 0..model.quests[j].objectives.len() as u8 {
                        out.push(RouteStep::Objective {
                            quest: pre,
                            objective: k,
                            farm: false,
                            spot: None,
                        });
                    }
                    out.push(RouteStep::TurnIn { quest: pre });
                }
            }
            out.push(step);
        }
        out
    }

    /// Steps of a guide saved before each thing done was a step (the route's stops, and its
    /// flights): replayed as the optimizer does, each thing its simulation did becomes a step.
    fn expand(&self, steps: &[RouteStep]) -> Vec<RouteStep> {
        let p = &self.prepared;
        let planner = Planner::new(&p.model, &p.world, &p.params, &p.profile).diagnosed(&p.diagnostics);
        let edits: Vec<Edit> = steps.iter().filter_map(|s| s.resolve(&planner).ok()).collect();
        planner
            .expand(&edits)
            .into_iter()
            .map(|edit| RouteStep::of(edit, &planner))
            .collect()
    }

    /// The route's steps read back from a guide's: quest stops (an objective where it is
    /// finished), flight paths, inns, the hearthstone and dungeons.
    fn read_guide(&self, route: &Route, services: bool) -> Vec<RouteStep> {
        let world = &self.prepared.world;
        let mut out: Vec<RouteStep> = Vec::new();
        // The quests of a dungeon run follow its step: done by the run.
        let mut run = false;
        for step in &route.steps {
            run = match step.kind {
                StepKind::Dungeon => true,
                StepKind::Objective => run || step.inside,
                _ => false,
            };
            if run && step.kind == StepKind::Objective {
                continue;
            }
            let quest = step.quest;
            let target = step.target.as_ref();
            let next = match step.kind {
                StepKind::Accept => quest.map(|quest| RouteStep::Accept { quest }),
                StepKind::TurnIn => quest.map(|quest| RouteStep::TurnIn { quest }),
                StepKind::Objective => quest.zip(step.objective).map(|(quest, objective)| {
                    // Where it is finished: its last line (mobs met on the way come before).
                    out.retain(|s| {
                        !matches!(s, RouteStep::Objective { quest: q, objective: o, .. } if *q == quest && *o == objective)
                    });
                    RouteStep::Objective {
                        quest,
                        objective,
                        farm: false,
                        spot: None,
                    }
                }),
                StepKind::Profession => target.filter(|t| t.kind == TargetKind::Npc).and_then(|t| {
                    let line = step.line?;
                    let cap = step.skill?;
                    let rank = crate::plan::RANKS.iter().position(|r| r.cap == cap)?;
                    // The displayed cap is the highest rank taught; replay learns any missing
                    // lower ranks at this trainer when an older guide combined them.
                    let book = step.say.iter().any(|p| p.key == "profession.book");
                    let ranks = if book { 1 << rank } else { (1 << (rank + 1)) - 1 };
                    Some(RouteStep::Profession { line, trainer: t.id, ranks })
                }),
                StepKind::Fly if services => target.filter(|t| t.kind == TargetKind::Taxi)
                    .and_then(|t| Some(RouteStep::Fly { from: step.from_taxi?, to: t.id })),
                StepKind::Link if services => {
                    let phrase = step.say.iter().find(|p| p.key == "link" || p.key == "link.then");
                    phrase.and_then(|p| {
                        let Some(export::Arg::Text(name)) = p.args.get("link") else { return None };
                        let [continent, x, y] = step.world?;
                        let first = world.links.iter().filter(|l| l.name == *name && l.from.continent == continent as i64)
                            .min_by(|a,b| ((a.from.x-x).hypot(a.from.y-y)).total_cmp(&(b.from.x-x).hypot(b.from.y-y)))?;
                        let last = match p.args.get("last") {
                            Some(export::Arg::Text(name)) => target.and_then(|t| usize::try_from(t.id).ok())
                                .and_then(|i| world.links.get(i)).filter(|l| l.name == *name)?,
                            _ => first,
                        };
                        Some(RouteStep::Link {
                            first: LinkRef { name: first.name.clone(), to: first.to_zone },
                            last: LinkRef { name: last.name.clone(), to: last.to_zone },
                        })
                    })
                },
                StepKind::Teleport if services => step.world.and_then(|[continent,x,y]| {
                    self.prepared.model.teleports.iter().find(|t|
                        t.to.pos.continent == continent as i64 && (t.to.pos.x-x).hypot(t.to.pos.y-y) < 1.0)
                        .map(|t| RouteStep::Teleport { spell: t.name.clone() })
                }),
                StepKind::DeathSkip if services => Some(RouteStep::DeathSkip),
                StepKind::Abandon if services => quest.map(|quest| RouteStep::Abandon { quest }),
                StepKind::Grind if services => step.say.iter().find_map(|p| match p.key.as_str() {
                    "grind" => match p.args.get("level") {
                        Some(export::Arg::Num(level)) => Some(RouteStep::GrindTo { level: *level }), _ => None,
                    },
                    "grind.mobs" | "grind.reputation" => match p.args.get("mobs") {
                        Some(export::Arg::Num(mobs)) => u32::try_from(*mobs).ok().map(|mobs| RouteStep::Grind { mobs }), _ => None,
                    },
                    _ => None,
                }),
                StepKind::Train if services => target.map(|t| RouteStep::Train { trainer: t.id }),
                StepKind::Sell if services => target.map(|t| RouteStep::Sell { vendor: t.id }),
                StepKind::Hearth => Some(RouteStep::Hearth {
                    recall: step.say.iter().any(|p| p.key.starts_with("recall")),
                }),
                StepKind::Bind => target.map(|t| RouteStep::Bind { inn: t.id }),
                StepKind::Dungeon => target
                    .filter(|t| t.kind == TargetKind::Dungeon)
                    .map(|t| RouteStep::Dungeon { dungeon: t.id }),
                StepKind::FlightMaster => step
                    .world
                    .and_then(|[continent, x, y]| {
                        let pos = crate::world::Pos {
                            continent: continent as i64,
                            x,
                            y,
                            zone: 0,
                            z: None,
                        };
                        world.taxi_near(&pos, 100.0)
                    })
                    .map(|n| RouteStep::FlightMaster {
                        node: world.taxi_nodes[n].id,
                    }),
                _ => None,
            };
            out.extend(next);
        }
        out
    }

    /// Replay edited steps; the lines of the guide are written in the language of `names`.
    pub fn simulate(&self, steps: &[RouteStep], names: &Names) -> EditReport {
        let planner = self.planner();
        let resolved: Vec<Result<Edit, &'static str>> = steps.iter().map(|s| s.resolve(&planner)).collect();
        let edits: Vec<Edit> = resolved.iter().filter_map(|r| r.ok()).collect();
        let edited = planner.edit(&edits);
        let lines = export::event_steps(&planner, &edited.route, &edited.trace, names);
        self.report_of(&resolved, &edited, &lines, names)
    }

    /// The report of a replay (`edited`) of the steps `resolved` (those not resolved are
    /// errors), with the line each event writes (`lines`).
    pub(super) fn report_of(
        &self,
        resolved: &[Result<Edit, &'static str>],
        edited: &Edited,
        lines: &[Option<export::Step>],
        names: &Names,
    ) -> EditReport {
        let mut done = edited.steps.iter();
        let mut time = 0.0;
        let reports = resolved
            .iter()
            .map(|r| {
                if let Err(why) = r {
                    return StepReport {
                        status: "error",
                        reason: Some(why),
                        start: time,
                        end: time,
                        level: 0,
                        xp: 0,
                        line: None,
                        farm: None,
                        farm_all: None,
                        warning: None,
                    };
                }
                let step = done.next().expect("a replayed step per resolved one");
                time = step.end;
                let line = step.event.and_then(|n| lines[n].as_ref()).map(|line| Line {
                    kind: line.kind,
                    text: line.text.clone(),
                    zone: line.zone.clone(),
                    bg: line.bg,
                    map: line.map.clone(),
                });
                let (status, reason) = match step.outcome {
                    Outcome::Done => ("done", None),
                    Outcome::Skipped(why) => ("skipped", Some(why)),
                    Outcome::Invalid(why) => ("error", Some(why)),
                };
                StepReport {
                    status,
                    reason,
                    start: step.start,
                    end: step.end,
                    level: step.level,
                    xp: step.xp,
                    line,
                    farm: step.farm,
                    farm_all: step.farm_all,
                    warning: step.warning,
                }
            })
            .collect::<Vec<_>>();
        let errors = reports.iter().filter(|r| r.status == "error").count();
        let total = edited.breakdown.total;
        EditReport {
            total_time: total.round(),
            total_time_text: fmt_time(total),
            breakdown: edited.breakdown,
            steps: reports,
            errors,
            final_grind: edited.final_grind,
            unfinished: edited
                .unfinished
                .iter()
                .map(|&i| {
                    let q = &self.prepared.model.quests[i as usize];
                    QuestRef {
                        id: q.id,
                        name: names.get("quest", q.id, &q.name).to_owned(),
                    }
                })
                .collect(),
        }
    }

    /// The guide of edited steps, to save (with `notes`); refused when a step is not possible.
    pub fn save(&self, steps: &[RouteStep], notes: Vec<String>) -> Result<PlanOutcome> {
        let planner = self.planner();
        let edits = steps
            .iter()
            .map(|s| s.resolve(&planner))
            .collect::<Result<Vec<_>, _>>()
            .map_err(anyhow::Error::msg)?;
        let edited = planner.edit(&edits);
        if edited.errors() > 0 {
            bail!("{} steps of the guide are not possible", edited.errors());
        }
        // Objectives at the same place one after the other, done at once, when that is no worse.
        let places = edited
            .steps
            .iter()
            .zip(&edits)
            .map(
                |(step, edit)| match (edit, step.event.map(|n| &edited.trace[n].event)) {
                    (Edit::Stop { stop, .. }, Some(Event::Stop { loc, .. }))
                        if matches!(stop.kind, Kind::Objective(_)) =>
                    {
                        Some(loc.pos)
                    }
                    _ => None,
                },
            )
            .collect();
        let items: Vec<(RouteStep, Edit)> = steps.iter().cloned().zip(edits).collect();
        let together = planner.bring_together(
            items,
            |(_, edit)| match edit {
                Edit::Stop { stop, .. } => Some(*stop),
                _ => None,
            },
            places,
            |items| {
                let edits: Vec<Edit> = items.iter().map(|(_, edit)| *edit).collect();
                let edited = planner.edit(&edits);
                (edited.errors() == 0).then_some(edited.score)
            },
        );
        let (steps, edits): (Vec<RouteStep>, Vec<Edit>) = together.into_iter().unzip();
        let edited = planner.edit(&edits);
        planner.validate_required_trace(&edited.trace)?;
        Ok(self.outcome(steps, &edited, notes))
    }

    /// The empty starting draft of a manual guide; requirements apply when edits are saved.
    pub(super) fn blank(&self, notes: Vec<String>) -> PlanOutcome {
        self.outcome(vec![], &self.planner().edit(&[]), notes)
    }

    fn outcome(&self, steps: Vec<RouteStep>, edited: &Edited, notes: Vec<String>) -> PlanOutcome {
        let planner = self.planner();
        let total = edited.breakdown.total;
        let route = export::build_traced(
            &planner,
            &self.prepared.profile,
            &edited.route,
            &edited.trace,
            total,
            edited.breakdown,
        );
        let mut outcome = PlanOutcome {
            route,
            notes,
            walks: Some(self.prepared.world.terrain.memory()),
            plan: steps,
            explicit: true,
            end: None,
        };
        self.set_walks(&mut outcome);
        outcome
    }

    /// What can be added to the guide, named in the language of `names`.
    pub fn catalog(&self, names: &Names) -> EditCatalog {
        let (model, world) = (&self.prepared.model, &self.prepared.world);
        let zone = |id: i64| names.get("zone", id, world.zone_name(id)).to_owned();
        let mut seen = HashSet::new();
        let mut inns: Vec<CatalogPlace> = model
            .inns
            .iter()
            .enumerate()
            .filter(|&(i, l)| i != model.start_inn && seen.insert(l.id))
            .map(|(_, l)| CatalogPlace {
                id: l.id,
                name: names.get("npc", l.id, &l.name).to_owned(),
                zone: zone(l.zone),
            })
            .collect();
        inns.sort_by(|a, b| a.zone.cmp(&b.zone).then_with(|| a.name.cmp(&b.name)));
        let mut trainers: Vec<CatalogPlace> = model
            .trainers
            .iter()
            .map(|l| CatalogPlace {
                id: l.id,
                name: names.get("npc", l.id, &l.name).to_owned(),
                zone: zone(l.zone),
            })
            .collect();
        trainers.sort_by(|a, b| a.zone.cmp(&b.zone).then_with(|| a.name.cmp(&b.name)));
        let mut nodes: Vec<CatalogPlace> = world
            .taxi_nodes
            .iter()
            .map(|n| CatalogPlace {
                id: n.id,
                name: n.name.clone(),
                zone: world.zone_at(&n.pos).map(zone).unwrap_or_default(),
            })
            .collect();
        nodes.sort_by(|a, b| a.name.cmp(&b.name));
        let mut quests: Vec<CatalogQuest> = model
            .quests
            .iter()
            .map(|q| CatalogQuest {
                id: q.id,
                name: names.get("quest", q.id, &q.name).to_owned(),
                level: q.level,
                min_level: q.min_level,
                zone: q.starts.first().map(|l| zone(l.zone)).unwrap_or_default(),
                objectives: q
                    .objectives
                    .iter()
                    .enumerate()
                    .map(|(k, o)| {
                        if o.text.is_empty() {
                            format!("#{}", k + 1)
                        } else {
                            o.text.clone()
                        }
                    })
                    .collect(),
            })
            .collect();
        quests.sort_by(|a, b| a.level.cmp(&b.level).then_with(|| a.name.cmp(&b.name)));
        EditCatalog {
            quests,
            inns,
            trainers,
            nodes,
            dungeons: model
                .dungeons
                .iter()
                .map(|d| CatalogDungeon {
                    id: d.area,
                    name: names.get("zone", d.area, &d.name).to_owned(),
                    min_level: d.min_level,
                    max_level: d.max_level,
                })
                .collect(),
            links: {
                let mut seen = HashSet::new();
                world
                    .links
                    .iter()
                    .filter(|l| seen.insert((l.name.clone(), l.to_zone)))
                    .map(|l| CatalogLink {
                        link: LinkRef {
                            name: l.name.clone(),
                            to: l.to_zone,
                        },
                        from: zone(l.from_zone),
                        to: zone(l.to_zone),
                    })
                    .collect()
            },
            recall: model.recall.is_some(),
        }
    }
}
