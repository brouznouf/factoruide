//! What the planner works on: the character's profile, quests and their objectives, places, dungeons.

use super::names::Names;
use crate::world::Pos;
use rustc_hash::FxHashMap;
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone)]
pub struct Profile {
    pub name: String,
    pub race_id: i64,
    pub class_id: i64,
    pub class_name: String,
    pub faction: crate::faction::Faction,
    pub start_npc: i64,
    pub from_level: i64,
    pub to_level: i64,
    /// Names of the class requirements the guide includes (`ClassRequirement::name`, or the name
    /// of one of its quests: the guides saved before the requirements).
    pub required_class_quests: Vec<String>,
    /// The class requirements of every class of the group (`m_class_requirement`): those of
    /// `required_class_quests` are `selected`.
    pub class_requirements: Vec<ClassRequirement>,
    pub quest_overrides: Vec<QuestOverride>,
    pub object_locations: Vec<ObjectLocations>,
    /// Exact quests selected by the player.
    pub required_quests: Vec<QuestRequirement>,
    /// Confirmed completions from the starting profile, never inferred from character level.
    pub completed_quests: HashSet<i64>,
    /// Class quests that make the character stronger: name and power gained.
    pub class_powers: Vec<(String, f64)>,
    /// Class trainer spells that count for power (see overrides/spells.toml).
    pub spell_weights: Vec<(String, crate::power::SpellWeight)>,
    pub spell_levels: Vec<SpellLevel>,
    pub abilities: Vec<crate::abilities::MovementDef>,
    /// Dungeon settings (see overrides/dungeons.toml).
    pub dungeons: Vec<DungeonDef>,
    /// The class's teleports that a quest teaches (see overrides/travel.toml).
    pub quest_teleports: Vec<TeleportDef>,
    /// Objectives done only once others of their quest are (see overrides/objectives.toml).
    pub objective_orders: Vec<ObjectiveOrder>,
    /// Professions to level along the route.
    pub professions: Vec<crate::profession::ProfessionGoal>,
    /// Language of the guide texts (enUS, frFR, deDE...).
    pub locale: Option<String>,
    /// The other players of a group guide (none: a solo guide). The character is the one with
    /// the least XP; the route is the same for everyone.
    pub mates: Vec<Mate>,
    /// The character's "Name-Realm" in a group guide (empty alone).
    pub player: String,
    /// An objective guide's objectives (empty: a leveling guide): the guide does every quest of
    /// them the character can take, and what they need first, nothing else, whatever their
    /// levels (`PlanRequest::objectives`).
    pub objectives: Vec<GuideObjective>,
}

impl Profile {
    /// Whether the guide is an objective guide (`objectives`).
    pub fn objective_guide(&self) -> bool {
        !self.objectives.is_empty()
    }
}

/// Published object locations used when the database has no usable spawn positions.
#[derive(Debug, Clone, serde::Deserialize)]
pub struct ObjectLocations {
    pub id: i64,
    pub at: Vec<crate::world::ZonePoint>,
}

/// What an objective guide completes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GuideObjective {
    /// Every quest filed under a dungeon (instance area), done inside it, or started there.
    Dungeon(i64),
    /// Every quest of a zone (area), as a forced zone's: filed under it or a subzone, else given
    /// there; not those of a dungeon, nor class or profession quests.
    Zone(i64),
    /// One quest.
    Quest(i64),
}

/// A class quest the route must do (`m_class_requirement`): the quests teaching a spell, or the
/// overrides' list. The quests are its versions, the last quest of each chain: the route does one
/// of those the character can take, the others are closed.
#[derive(Debug, Clone, PartialEq)]
pub struct ClassRequirement {
    pub class_id: i64,
    pub name: String,
    /// The spell it teaches.
    pub spell: Option<i64>,
    /// The level it must be done by, once it can be started.
    pub max_level: Option<i64>,
    pub quests: Vec<i64>,
    /// The names of its quests (the guides saved before the requirements name those).
    pub quest_names: Vec<String>,
    /// The guide includes it (the others still give their power).
    pub selected: bool,
}

/// Inclusive levels when a required quest is turned in, before its XP reward.
#[derive(Debug, Clone, Copy, Default, serde::Serialize, serde::Deserialize)]
pub struct CompletionWindow {
    pub min_level: Option<i64>,
    pub max_level: Option<i64>,
}

impl CompletionWindow {
    pub fn contains(self, level: i64) -> bool {
        self.min_level.is_none_or(|min| level >= min) && self.max_level.is_none_or(|max| level <= max)
    }
}

impl std::fmt::Display for CompletionWindow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match (self.min_level, self.max_level) {
            (Some(min), Some(max)) => write!(f, "levels {min}–{max}"),
            (Some(min), None) => write!(f, "level {min} or later"),
            (None, Some(max)) => write!(f, "level {max} or earlier"),
            (None, None) => write!(f, "any level"),
        }
    }
}

#[derive(Debug, Clone)]
pub struct QuestRequirement {
    pub id: i64,
    pub window: CompletionWindow,
}

/// Another player of a group guide.
#[derive(Debug, Clone)]
pub struct Mate {
    pub class_name: String,
    /// "Name-Realm".
    pub name: String,
    pub race_id: i64,
    pub class_id: i64,
    /// Its class trainer spells that count for power (see overrides/spells.toml).
    pub spell_weights: Vec<(String, crate::power::SpellWeight)>,
    /// The professions it levels.
    pub professions: Vec<crate::profession::ProfessionGoal>,
}

/// Quest race bit of a race in the quest data's Forever encoding (Skyborne uses bits 32/33).
pub fn race_bit(race_id: i64) -> i64 {
    match race_id {
        95 => 1 << 32,
        96 => 1 << 33,
        id => 1 << (id - 1),
    }
}

impl Profile {
    /// Trainer level after the edition's client corrections.
    pub fn spell_level(&self, spell: i64, level: i64) -> i64 {
        self.spell_levels
            .iter()
            .find(|s| s.id == spell)
            .map_or(level, |s| s.level)
    }

    pub(super) fn within_levels(&self, level: i64, min_level: i64, max_above: i64) -> bool {
        min_level <= self.to_level && level <= self.to_level + max_above && level + 10 >= self.from_level
    }

    /// Reputation gained for each point a quest gives: humans' Diplomacy adds 10%.
    pub(crate) fn reputation_rate(&self) -> f64 {
        if self.race_id == 1 { 1.1 } else { 1.0 }
    }

    /// Quest race bit of the character.
    pub fn race_bit(&self) -> i64 {
        race_bit(self.race_id)
    }

    pub(crate) fn class_bit(&self) -> i64 {
        1 << (self.class_id - 1)
    }

    /// Race and class bits of each member of the group, the character first.
    pub fn members(&self) -> impl Iterator<Item = (i64, i64)> + '_ {
        std::iter::once((self.race_bit(), self.class_bit()))
            .chain(self.mates.iter().map(|m| (race_bit(m.race_id), 1 << (m.class_id - 1))))
    }

    /// The members (a bit each, the character's 1) a quest of races `races` and classes
    /// `classes` is for.
    /// The professions of the whole group the planner knows, each once (the first player's
    /// goal), with the members leveling it (a bit each, the character's 1).
    pub(crate) fn profession_goals(&self) -> Vec<(&crate::profession::ProfessionGoal, u8)> {
        let mut goals: Vec<(&crate::profession::ProfessionGoal, u8)> = Vec::new();
        let players = std::iter::once(&self.professions).chain(self.mates.iter().map(|m| &m.professions));
        for (k, own) in players.enumerate() {
            for goal in own.iter().filter(|g| crate::profession::find(&g.key).is_some()) {
                match goals.iter_mut().find(|(g, _)| g.key == goal.key) {
                    Some((_, members)) => *members |= 1 << k,
                    None => goals.push((goal, 1 << k)),
                }
            }
        }
        goals
    }

    pub(crate) fn members_of(&self, races: Option<i64>, classes: Option<i64>) -> u8 {
        let (races, classes) = (races.unwrap_or(0), classes.unwrap_or(0));
        (self.members().enumerate())
            .filter(|(_, (race, class))| (races == 0 || races & race != 0) && (classes == 0 || classes & class != 0))
            .fold(0, |m, (k, _)| m | 1 << k)
    }

    /// Names of the members of the group in `members` (a bit each, the character's 1), without
    /// their realm.
    pub(crate) fn member_names(&self, members: u8) -> Vec<String> {
        let short = |n: &str| n.split('-').next().unwrap_or(n).to_owned();
        (std::iter::once(&self.player)
            .chain(self.mates.iter().map(|m| &m.name))
            .enumerate())
        .filter(|(k, _)| members & (1 << k) != 0)
        .map(|(_, n)| short(n))
        .collect()
    }

    /// Distinct classes of the group, the character's first.
    pub(crate) fn class_ids(&self) -> Vec<i64> {
        let mut ids = vec![self.class_id];
        for m in &self.mates {
            if !ids.contains(&m.class_id) {
                ids.push(m.class_id);
            }
        }
        ids
    }
}

/// A place to go: where an entity stands (or the center of a group of spawns).
#[derive(Debug, Clone)]
pub struct Loc {
    pub pos: Pos,
    pub zone: i64,
    pub kind: EntityKind,
    pub id: i64,
    pub name: String,
    /// The dungeon it is inside (index in `Model::dungeons`, below 128 as `State::dungeons`):
    /// reached by entering it.
    pub inside: Option<u8>,
    /// Where it stands on its dungeon's floor, when known (`dungeon_spawn`).
    pub floor: Option<FloorPoint>,
}

/// A point on a dungeon floor's map: the floor (its map, `dungeon_floor`) and percent
/// coordinates on it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FloorPoint {
    pub ui_map: i32,
    pub x: f32,
    pub y: f32,
}

/// A place to learn profession ranks: a trainer, or a vendor selling a rank's book.
#[derive(Debug, Clone)]
pub struct ProfessionTrainer {
    /// The profession's skill line.
    pub line: i64,
    /// The highest skill cap the trainer teaches, or the book's exact cap (75, 150, 225 or 300).
    pub cap: i64,
    pub loc: Loc,
    /// A vendor of this book, which teaches the expert rank only, rather than a trainer.
    pub book: Option<&'static crate::profession::ExpertBook>,
}

#[derive(Debug, Clone)]
pub struct Objective {
    pub loc: Loc,
    pub text: String,
    /// Expected number of kills, their level, and object interactions.
    pub kills: f64,
    /// Of `kills`, those that drop nothing for an item objective (`1 - rate` of them), weighed by
    /// `Params::low_drop_weight`: 0 for the other objectives.
    pub low_drop_kills: f64,
    pub mob_level: f64,
    pub uses: f64,
    /// Fixed extra time (buying, exploring).
    pub extra: f64,
    /// Done inside this dungeon (index in `Model::dungeons`) during a group run.
    pub dungeon: Option<usize>,
    /// The mobs are elites (longer kills, double XP).
    pub elite: bool,
    /// Amount the quest asks for (kills, items, uses), for display.
    pub count: f64,
    /// NPCs to target for it (mobs to kill, or that drop the item): ID and English name.
    pub mobs: Vec<(i64, String)>,
    /// Every mob whose kill gives progress on it, with the share of the objective one kill
    /// gives: 1 / kills for a kill objective, the drop rate over the items asked for a loot
    /// objective. Kills for another objective count for it, wherever it is
    /// (`plan::State::started`).
    pub credit: Vec<(i64, f64)>,
    /// Where its mobs or objects are, to kill or loot those met on the way to other stops (kill
    /// and loot objectives on normal mobs, objects to use or loot).
    pub spots: Option<Spots>,
    /// Elites expected per pull: 1 for a lone elite (Hogger), more in a camp of elites.
    pub pull: f64,
    /// Normal mobs: how many of them live at its spot (0: unknown), and how many hostile mobs
    /// come in each pull there (1: they stand alone).
    pub spawns: u32,
    pub pack: f64,
    /// Its normal mobs' respawns at its spot, for the wait shared with the objectives done
    /// there just before (`Pool`): default (none) for the others.
    pub pool: Pool,
    /// Hostile mobs around where it is done.
    pub guard: Guard,
    /// Accessible without combat: beside the giver, or protected by the quest's blessing.
    pub unopposed: bool,
    /// An item to bring back: it takes a bag slot until the turn-in.
    pub item: bool,
    /// The other places it can be done (other groups of its mobs or objects), each with what
    /// changes there: the mobs, their level and packs, the guards, the wait for respawns. The
    /// planner goes to the best one from where the character is (`Planner::spot`).
    pub alts: Vec<Objective>,
    /// Objectives of the quest done before this one (bits): the item it uses must be got first
    /// (Samuel's Remains looted before they are buried).
    pub after: u8,
    /// Quests whose turn-in hands the item it asks for, when nothing else gives it: it is got
    /// once one of them is turned in, where they are (the chapters of The Green Hills of
    /// Stranglethorn bound by Barnil Stonepot). Empty for the others.
    pub handed_by: Vec<i64>,
    /// Common loot the route's kills gather by themselves (index in `Model::loot`): only what
    /// the bags lack is gathered or bought, `extra` is the time for the whole count.
    pub stock: Option<u16>,
    /// An item bought: the vendors selling it, the one the place is at first, then the others
    /// from the nearest.
    pub vendors: Vec<Vendor>,
    /// A place to buy it at an auction house: its auctioneers (ID, English name). Empty elsewhere.
    pub auction: Vec<(i64, String)>,
    /// Which of the quest's own objectives it is, from 1 in the game's order; None for what
    /// the quest only needs (an item it uses, a child quest).
    pub slot: Option<u8>,
    /// Seconds the item it gets lasts (a Fresh Zhevra Carcass rots in 30 minutes): the
    /// objectives using it are done before.
    pub lasts: Option<f64>,
}

/// The mobs of a kill objective at its spot, as the respawn wait sees them: the spawns the
/// character has for itself (shared with the crowd), how many of them come back each second,
/// the kill time the wait was measured with, and the wait when the objective is done alone
/// (part of `Objective::extra`). Kill objectives done one after the other at one place wait for
/// the respawns of all their mobs together (`plan::Together`): while some come back, the
/// others are killed.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Pool {
    pub mine: f64,
    pub rate: f64,
    pub each: f64,
    pub wait: f64,
}

impl Pool {
    /// Seconds waited for respawns killing `work` mobs of `each` seconds among `mine` spawns
    /// coming back `rate` a second: once those are killed, the time between two respawns beyond
    /// the kill itself, for each mob left. Nothing at an unknown spot.
    pub fn wait_for(work: f64, mine: f64, rate: f64, each: f64) -> f64 {
        if mine <= 0.0 || rate <= 0.0 || work <= mine {
            return 0.0;
        }
        (1.0 / rate - each).max(0.0) * (work - mine)
    }
}

/// A vendor selling an objective's item: where it stands, and its supply when limited (how many
/// it holds at most, seconds to get one more back).
#[derive(Debug, Clone)]
pub struct Vendor {
    pub id: i64,
    pub name: String,
    pub zone: i64,
    /// The zone's English name.
    pub zone_name: String,
    pub pos: Pos,
    pub stock: Option<(u32, f64)>,
}

impl Objective {
    /// Whether it is done around `pos`: its place, or a spawn of its mobs, within `radius` of it
    /// (a camp of harpies spread over a hillside is one place). Never in a dungeon.
    pub fn around(&self, pos: &Pos, radius: f64) -> bool {
        self.dungeon_of().is_none()
            && (self.loc.pos.continent == pos.continent && self.loc.pos.dist(pos) <= radius
                || self.spots.as_ref().is_some_and(|s| s.near(pos, radius)))
    }

    /// The dungeon the objective belongs to: done by entering it (`dungeon`), or inside it.
    pub fn dungeon_of(&self) -> Option<usize> {
        self.dungeon.or(self.loc.inside.map(usize::from))
    }

    /// Its places: itself, then its `alts`.
    pub fn places(&self) -> impl Iterator<Item = &Self> {
        std::iter::once(self).chain(&self.alts)
    }

    /// The place closest to `pos` (as the crow flies).
    #[must_use]
    pub fn nearest(&self, pos: &Pos) -> &Self {
        self.places()
            .map(|o| (o, pos.dist(&o.loc.pos)))
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map_or(self, |(o, _)| o)
    }
}

/// Hostile mobs standing around a place (see `Guards`): the strongest level among them, how
/// many are close to it, and whether one of those is an elite. Default: nobody.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Guard {
    pub level: i64,
    pub count: u32,
    pub elite: bool,
}

impl Guard {
    /// The harder of two places.
    #[must_use]
    pub fn max(self, other: Self) -> Self {
        if (other.level, other.count, other.elite) > (self.level, self.count, self.elite) {
            other
        } else {
            self
        }
    }
}

/// Spawn points of an objective's mobs on one continent, one per cell of a small grid.
#[derive(Debug, Clone)]
pub struct Spots {
    pub continent: i64,
    pub min: (f64, f64),
    pub max: (f64, f64),
    pub points: Vec<(f64, f64)>,
}

impl Spots {
    /// The spawns of `points` on the continent of `center`; None when there are none.
    pub(super) fn new(points: &[(Pos, i64)], center: &Pos) -> Option<Self> {
        const CELL: f64 = 20.0;
        let mut cells = HashSet::new();
        let points: Vec<(f64, f64)> = points
            .iter()
            .map(|(p, _)| p)
            .filter(|p| p.continent == center.continent)
            .filter(|p| cells.insert(((p.x / CELL).floor() as i64, (p.y / CELL).floor() as i64)))
            .map(|p| (p.x, p.y))
            .collect();
        if points.is_empty() {
            return None;
        }
        let (mut min, mut max) = ((f64::INFINITY, f64::INFINITY), (f64::NEG_INFINITY, f64::NEG_INFINITY));
        for &(x, y) in &points {
            min = (min.0.min(x), min.1.min(y));
            max = (max.0.max(x), max.1.max(y));
        }
        Some(Self {
            continent: center.continent,
            min,
            max,
            points,
        })
    }

    /// Whether one of the spawns is within `radius` of `pos`.
    #[must_use]
    pub fn near(&self, pos: &Pos, radius: f64) -> bool {
        pos.continent == self.continent
            && pos.x >= self.min.0 - radius
            && pos.x <= self.max.0 + radius
            && pos.y >= self.min.1 - radius
            && pos.y <= self.max.1 + radius
            && (self.points.iter()).any(|&(x, y)| (x - pos.x).hypot(y - pos.y) <= radius)
    }

    /// Other places to look for them than around `first` (world x, y): the centres of up to
    /// `max` groups of spawns away from it and from each other, but not in another part of the
    /// world, densest first, then ordered from the closest to `first`. For the guide, when
    /// nothing is found where it points.
    #[must_use]
    pub fn groups(&self, first: (f64, f64), max: usize) -> Vec<(f64, f64)> {
        /// Spawns this close to a group's centre belong to it (yards).
        const RADIUS: f64 = 100.0;
        /// Places this close to another are the same place (yards): beyond, the mob may be
        /// there and not here.
        const APART: f64 = 150.0;
        /// Places farther are not where to look instead (yards): another zone's copy of the
        /// object (each starting area's Basic Campfire), the mob's spawns elsewhere.
        const FAR: f64 = 2000.0;
        let dist = |a: (f64, f64), b: (f64, f64)| (a.0 - b.0).hypot(a.1 - b.1);
        let mut left: Vec<(f64, f64)> = self
            .points
            .iter()
            .copied()
            .filter(|p| dist(*p, first) > APART && dist(*p, first) <= FAR)
            .collect();
        let mut out = Vec::new();
        while out.len() < max && !left.is_empty() {
            // Large sets: sample candidates to bound the quadratic cost.
            let step = (left.len() / 300).max(1);
            let Some(center) = left
                .iter()
                .step_by(step)
                .map(|p| {
                    let members: Vec<_> = left.iter().filter(|q| dist(*p, **q) <= RADIUS).collect();
                    let n = members.len() as f64;
                    (
                        members.len(),
                        (
                            members.iter().map(|q| q.0).sum::<f64>() / n,
                            members.iter().map(|q| q.1).sum::<f64>() / n,
                        ),
                    )
                })
                .max_by_key(|(n, _)| *n)
                .map(|(_, c)| c)
            else {
                break;
            };
            left.retain(|p| dist(*p, center) > APART);
            if out.iter().all(|o| dist(*o, center) > APART) {
                out.push(center);
            }
        }
        out.sort_by(|a, b| dist(*a, first).total_cmp(&dist(*b, first)));
        out
    }
}

#[cfg(test)]
mod spots_tests {
    use super::Spots;

    #[test]
    fn other_groups_away_from_the_first_not_too_far_closest_first() {
        let points = vec![
            (0.0, 0.0),
            (10.0, 0.0),
            (1000.0, 0.0),
            (1010.0, 5.0),
            (400.0, 0.0),
            (5000.0, 0.0),
        ];
        let spots = Spots {
            continent: 0,
            min: (0.0, 0.0),
            max: (5000.0, 5.0),
            points,
        };
        let groups = spots.groups((0.0, 0.0), 5);
        assert_eq!(groups.len(), 2, "not the spawn far away: {groups:?}");
        assert_eq!(groups[0], (400.0, 0.0));
        assert!(
            (groups[1].0 - 1005.0).abs() < 1e-9,
            "the two spawns together: {groups:?}"
        );
        assert_eq!(spots.groups((0.0, 0.0), 1).len(), 1, "at most max");
    }
}

#[derive(Debug, Clone)]
pub struct Quest {
    pub id: i64,
    pub name: String,
    pub level: i64,
    pub min_level: i64,
    pub xp: i64,
    /// `xp` was received in game (without level penalty), not taken from Classic data.
    pub xp_observed: bool,
    /// Timed quest: seconds from taking it to turn it in, else it fails.
    pub time_limit: Option<f64>,
    /// Mean seconds waited at the giver before it offers the quest: a giver offering it only
    /// after an event that comes back now and then (Private Thorsen saved from his ambush).
    pub start_wait: f64,
    /// Taking it starts an escort or an event (QuestFlags 2: the party is asked to join it).
    pub escort: bool,
    pub starts: Vec<Loc>,
    pub ends: Vec<Loc>,
    pub objectives: Vec<Objective>,
    pub pre_all: Vec<i64>,
    pub pre_any: Vec<i64>,
    /// How many of `pre_any` must be done (1: one of them; the library's ten books of thirty-odd).
    pub pre_need: usize,
    pub exclusive: Vec<i64>,
    /// Quests to hold in the log when taking it: those whose starting item is a bag holding an
    /// item it asks for (The Warsong Reports' Bundle of Reports, opened for the Warsong Report
    /// each scout's update asks for).
    pub pre_held: Vec<i64>,
    pub breadcrumb_for: Option<i64>,
    /// Work to get the item that starts the quest (kills at mob level, object uses).
    pub start_kills: f64,
    pub start_mob_level: f64,
    pub start_uses: f64,
    /// An explicit auction-house purchase and assembly before accepting the item quest.
    pub auction_start: Option<AuctionStart>,
    /// The mob dropping the item that starts the quest (ID, name), for the guide to name it,
    /// and its spawns (the guide's other places to look for it).
    pub start_mob: Option<(i64, String)>,
    pub start_spots: Option<Spots>,
    /// The dungeon whose boss drops the item that starts the quest: accepted during the run.
    pub start_dungeon: Option<usize>,
    /// The item its giver offers it for (a book for the library): its accept is looting the
    /// item, taken and turned in together at the giver.
    pub held: Option<i64>,
    /// An item given on accepting, carried in the bags until the turn-in.
    pub carried: bool,
    /// Class quests: always planned, the optimizer cannot drop them.
    pub mandatory: bool,
    /// A class unlock kept although it is below the guide's levels (`Params::unlock_delay_weight`).
    pub late_unlock: bool,
    /// Required because its zone is forced (`Params::forced_zones`), or as a prerequisite of
    /// such a quest: `mandatory` too, reported apart from the class quests.
    pub zone_forced: bool,
    /// Explicit player requirement or a prerequisite selected to reach one.
    pub required: bool,
    pub completion_window: CompletionWindow,
    /// A default class scheduling target (`default_completion_windows`), not a player-supplied
    /// constraint: missing it does not refuse the guide.
    pub implicit_window: bool,
    /// Earliest scheduling deadline or class target this quest helps complete.
    pub priority_deadline: Option<i64>,
    /// Profession quest: index in `Model::professions` and skill needed to accept it.
    pub skill: Option<(usize, i64)>,
    /// Class quest making the character stronger: index in `Profile::class_powers` (quests of
    /// the same name, or teaching the same spell, share it) and power gained when turned in.
    pub power: Option<(u8, f64)>,
    /// The spell its turn-in teaches (a pet, a totem...).
    pub reward_spell: Option<i64>,
    /// The items its turn-in gives (`m_quest_reward`, offered as a choice or not).
    pub reward_items: Vec<i64>,
    /// Hostile mobs around its givers and its turn-ins (the hardest of them).
    pub start_guard: Guard,
    pub end_guard: Guard,
    /// Reputation points its turn-in gives the character, by Faction ID (the human's Diplomacy
    /// counted).
    pub reputation: Vec<(i64, f64)>,
    /// The standing it asks for before it is offered: Faction ID and points from Neutral's
    /// bottom (Friendly 3000).
    pub required_reputation: Option<(i64, f64)>,
    /// Strict reputation ceiling at pickup; never gates an already accepted quest.
    pub reputation_below: Option<ReputationCeiling>,
    /// The members of the group it is for (race and class), a bit each: the character's 1.
    pub members: u8,
}

impl Quest {
    /// Whether it is a quest of dungeon `d`: an objective inside, or handed in inside (Deathstalkers
    /// in Shadowfang, ended to Deathstalker Vincent in the keep).
    pub fn in_dungeon(&self, d: usize) -> bool {
        self.objectives.iter().any(|o| o.dungeon_of() == Some(d))
            || self.ends.iter().any(|l| l.inside.is_some_and(|i| usize::from(i) == d))
    }

    /// The dungeon one of its objectives belongs to (`Objective::dungeon_of`), else the one it is
    /// handed in inside.
    pub fn dungeon(&self) -> Option<usize> {
        (self.objectives.iter().find_map(Objective::dungeon_of))
            .or_else(|| self.ends.iter().find_map(|l| l.inside.map(usize::from)))
    }

    /// The `pre_any` quests that must be done: `pre_need` of them, at most the ones that exist.
    pub fn pre_any_needed(&self, plannable: usize) -> usize {
        self.pre_need.min(plannable.max(1))
    }

    /// Whether enough of `pre_any` is `done` (a quest with none needs none).
    pub fn pre_any_met(&self, done: impl Fn(&i64) -> bool) -> bool {
        self.pre_any.is_empty()
            || self.pre_any.iter().filter(|p| done(p)).take(self.pre_need).count()
                >= self.pre_need.min(self.pre_any.len())
    }
}

pub struct Model {
    /// Configured class powers whose reward is already known.
    pub known_class_powers: u32,
    pub abilities: crate::abilities::Abilities,
    /// Class prerequisites proven by completion or an unambiguous learned reward.
    pub known_class_prerequisites: HashSet<i64>,
    pub quests: Vec<Quest>,
    pub dungeons: Vec<Dungeon>,
    pub professions: Vec<ProfessionPlan>,
    pub index: FxHashMap<i64, usize>,
    pub start: Loc,
    /// XP of the quests each quest unlocks (whole chain, discounted per step).
    pub unlocks: Vec<f64>,
    /// Highest level among the quests each quest leads to (follow-ups and breadcrumb target,
    /// whole chain; 0 for none).
    pub chain_top: Vec<i64>,
    /// Class trainers and innkeepers the character can use.
    pub trainers: Vec<Loc>,
    /// Profession trainers the character can use, loaded only for `Params::profession_trainers`.
    pub profession_trainers: Vec<ProfessionTrainer>,
    pub inns: Vec<Loc>,
    /// Vendors friendly to the character: the bags' loot is sold there.
    pub vendors: Vec<Loc>,
    /// Where the hearthstone takes a new character: its starting place (not an inn to bind).
    pub start_inn: usize,
    /// Class spells taking the character to a capital (mage teleports).
    pub teleports: Vec<Teleport>,
    /// The spirit healers, where a character dying respawns (the nearest).
    pub graveyards: Vec<Loc>,
    /// Level at which the character learns a second hearthstone with a cooldown of its own (the
    /// shaman's Astral Recall, `Params::recall_cooldown`).
    pub recall: Option<i64>,
    /// Quests left out, with the reason (for reports and debugging).
    pub skipped: Vec<(i64, String, String)>,
    pub initial: Initial,
    /// Names in the guide's language.
    pub names: Names,
    /// Names of the factions of the reputation goals and of `reputation_factions` (Faction ID ->
    /// name in the database).
    pub faction_names: HashMap<i64, String>,
    /// The factions whose reputation the route follows besides the goals' (`State::reputation`
    /// holds the goals' first, then these): those quests ask a standing with, and the ones the
    /// kills for those take from.
    pub reputation_factions: Vec<i64>,
    /// The creatures to kill for the reputation of each faction a quest asks a standing with.
    pub reputation_camps: HashMap<i64, Vec<super::reputation::RepCamp>>,
    /// Areas that give XP when discovered.
    pub explore: Vec<ExploreArea>,
    /// Indexes into `explore` by zone.
    pub explore_by_zone: FxHashMap<i64, Vec<usize>>,
    /// Normal mobs anyone can farm: on the way (see `Params::farm_on_way`), and where the
    /// guide sends the character to grind.
    pub farm: super::FarmMobs,
    /// Common loot quests ask for, and what the kills of each zone drop of it.
    pub loot: super::CommonLoot,
    /// Character power data (gear, class spells); `None` without the data (TBC).
    pub power: Option<crate::power::PowerModel>,
    /// The spells worth learning of each other player of a group (`Profile::mates` order):
    /// every rank of those its class counts for power.
    pub mate_spells: Vec<Vec<i64>>,
    /// Items each quest gives (indexes in `power.items`): always, and one of the choices.
    pub rewards: Vec<(Vec<u16>, Vec<u16>)>,
    /// For each quest, the quests asking for a number of several (`Quest::pre_need` above one)
    /// of which it is one: the library's rewards, earned book by book.
    pub bundles: Vec<Vec<u32>>,
    /// Items each dungeon's bosses drop, with the chance the character gets each.
    pub dungeon_loot: Vec<Vec<(u16, f64)>>,
    /// The paths NPCs who patrol walk (NPC ID -> its points in order): the guide shows places
    /// along them, the planner goes to their usual place.
    pub patrols: HashMap<i64, Vec<Pos>>,
    /// An objective guide's quests gated above the character's level at the start (quest ID,
    /// the level it asks), highest first, for the guide's level recommendation.
    pub above_level: Vec<(i64, i64)>,
    /// Ordinary level gates are advisory. Explicit completion windows still apply.
    pub levels_ignored: bool,
}

/// A class spell taking the character to a city (a mage's "Teleport: Stormwind"): learned at the
/// trainer from `level`, or on taking one of `quests` (indexes in `Model::quests`) when there
/// are some; it lands at `to` (the class trainer there, else the inn).
#[derive(Debug, Clone)]
pub struct Teleport {
    pub name: String,
    pub level: i64,
    /// Quest-taught ability, or zero for a city trainer teleport.
    pub ability: u64,
    pub to: Loc,
}

/// A class teleport a quest teaches, not the trainer (`[[teleport]]` of overrides/travel.toml):
/// taking "Moonglade" teaches the druid Teleport: Moonglade.
#[derive(Debug, Clone, serde::Deserialize)]
pub struct TeleportDef {
    pub spell: i64,
    pub name: String,
    /// Class file name, lower case (druid).
    pub class: String,
    /// Name of the quests teaching it.
    pub quest: String,
    pub to: crate::world::ZonePoint,
}

/// A verified training level overriding a spell in the edition's bundled catalog.
#[derive(Debug, Clone, serde::Deserialize)]
pub struct SpellLevel {
    pub id: i64,
    pub level: i64,
}

/// Quest corrections, applied over the bundled database.
#[derive(Debug, Clone, serde::Deserialize)]
pub struct QuestOverride {
    pub id: i64,
    /// Verified race eligibility replacing the bundled mask; 0 means all races.
    pub races_mask: Option<i64>,
    /// Verified availability when the bundled catalog lacks part of a live quest.
    pub available: Option<bool>,
    /// Minimum pickup level, including a quest-starting item's requirement.
    pub min_level: Option<i64>,
    /// Minimum reputation at pickup, counted from the bottom of Neutral.
    pub required_reputation: Option<ReputationRequirement>,
    /// Strict reputation ceiling at pickup, counted from the bottom of Neutral.
    pub reputation_below: Option<ReputationCeiling>,
    /// An item that starts the quest; its existing loot sources still apply.
    pub start_item: Option<i64>,
    pub pre_all: Option<Vec<i64>>,
    pub pre_any: Option<Vec<i64>>,
    /// How many of `pre_any` the quest needs done (default one).
    pub pre_count: Option<usize>,
    pub spells: Option<Vec<i64>>,
    /// Object granting the quest's temporary stealth for its collection objectives.
    pub stealth_object: Option<i64>,
    pub auction_start: Option<AuctionStart>,
    /// Creature credits completed by an interaction, with the quest's instructions.
    pub interactions: Option<Vec<QuestInteraction>>,
    /// Complete objective rows when the bundled source omits or misclassifies them.
    pub objectives: Option<Vec<QuestObjective>>,
    /// Quest-local summoned events, retaining source objective slots and credit.
    pub events: Option<Vec<QuestEvent>>,
}

/// The minimum standing a quest asks for (Neutral 0, Friendly 3000, Honored 9000).
#[derive(Debug, Clone, Copy, serde::Deserialize)]
pub struct ReputationRequirement {
    pub faction: i64,
    pub min: i64,
}

/// A quest available only while a faction's standing is strictly below the given value.
#[derive(Debug, Clone, Copy, serde::Deserialize)]
pub struct ReputationCeiling {
    pub faction: i64,
    pub value: i64,
}

/// An event supplies its targets instead of waiting for ordinary world respawns.
/// Location corrections apply only to this quest, never to a shared item source.
#[derive(Debug, Clone, serde::Deserialize)]
pub struct QuestEvent {
    /// One-based source objective slot.
    pub objective: u8,
    pub at: Option<crate::world::ZonePoint>,
    pub text: String,
    /// Estimated event setup/capture time, in addition to retained combat and uses.
    #[serde(default)]
    pub seconds: f64,
}

/// The last explicit availability correction wins; other corrections do not revive a quest.
pub(crate) fn quest_available(overrides: &[QuestOverride], id: i64, available: bool) -> bool {
    overrides
        .iter()
        .rev()
        .filter(|q| q.id == id)
        .find_map(|q| q.available)
        .unwrap_or(available)
}

/// The last correction for this field wins, as edition overrides follow common overrides.
pub(crate) fn quest_races_mask(corrected: &[QuestOverride], id: i64, original: Option<i64>) -> Option<i64> {
    corrected
        .iter()
        .rev()
        .filter(|q| q.id == id)
        .find_map(|q| q.races_mask)
        .or(original)
}

#[derive(Debug, Clone, serde::Deserialize)]
pub struct QuestInteraction {
    pub npc: i64,
    pub text: String,
    /// An ordinary conversation, without the quest-level power requirement of an action.
    /// Nearby enemies still guard the NPC; existing ritual/spell interactions stay actions.
    #[serde(default)]
    pub conversation: bool,
}

/// Source-backed objective corrections using the planner's existing interaction and area steps.
#[derive(Debug, Clone, serde::Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum QuestObjective {
    Talk {
        id: i64,
        amount: i64,
        text: String,
    },
    Trigger {
        text: String,
        at: crate::world::ZonePoint,
        seconds: f64,
    },
}

/// A quest starter made from bought inputs. Stock and affordability are assumed, as for
/// ordinary auction-house objectives; no random-drop rate is inferred.
#[derive(Debug, Clone, serde::Deserialize)]
pub struct AuctionStart {
    pub items: Vec<AuctionInput>,
    /// Instructions after buying the inputs, before using the item that starts the quest.
    pub action: String,
}

#[derive(Debug, Clone, serde::Deserialize)]
pub struct AuctionInput {
    pub id: i64,
    /// English fallback for items absent from the edition's bundled catalog.
    pub name: String,
    pub count: u32,
}

impl AuctionStart {
    pub(crate) fn time(&self, params: &crate::params::Params, level: i64) -> f64 {
        self.items.len() as f64
            * (super::item::AUCTION_TIME + (1.0 - params.crowd_at(level)) * super::item::AUCTION_SCARCE)
            + params.object_time
    }
}

/// An area that gives XP the first time the character enters it.
#[derive(Debug, Clone)]
pub struct ExploreArea {
    /// Center of the area (its map exploration overlay).
    pub pos: Pos,
    pub zone: i64,
    /// Exploration level (sets the XP).
    pub level: i64,
}

/// Character state at the start of the route when it does not start from scratch (for
/// instance to start a route at level 21).
#[derive(Debug, Clone, Default)]
pub struct Initial {
    /// Quests (indices) already turned in or in the log.
    pub turned: Vec<usize>,
    pub accepted: Vec<usize>,
    /// Start position instead of the race start NPC.
    pub pos: Option<(Pos, i64)>,
    /// Inn (index) the hearthstone is bound to.
    pub bind: Option<usize>,
    /// Known flight paths (bit per taxi node).
    pub known: u128,
    /// XP into the starting level, and rested XP (kills give double up to it).
    pub xp: i64,
    pub rested: i64,
    /// Objectives of the quests in the log already started: (quest, objective, share done).
    pub progress: Vec<(usize, u8, f64)>,
    /// Items worn (IDs).
    pub gear: Vec<i64>,
    /// Profession skill caps (skill line, cap). Missing entries use the skill curve as before.
    /// A group combines reported caps with per-member skill inference for older profiles.
    pub profession_caps: Vec<(i64, i64)>,
    /// Level of the last class training (default: the starting level).
    pub trained: Option<i64>,
    pub abilities: u64,
    /// Every quest turned in, in the model or not, for a character met in game: prerequisites
    /// the model lacks are then known instead of assumed done past level 1.
    pub completed: Option<HashSet<i64>>,
    /// The log of a character met in game (ID, name). Those the model has are `accepted` too:
    /// the route finishes those it turns in, the others are abandoned at its start
    /// (`Planner::left_at_start`), as are those the model lacks.
    pub log: Vec<(i64, String)>,
    /// Points with the faction of each reputation goal (`Params::reputation_goals`) at the start.
    pub reputation: Vec<f64>,
    /// The other players of a group guide, as `Profile::mates`.
    pub mates: Vec<MateStart>,
    /// In a group: the members each quest is still for (a bit each, the character's 1), not
    /// done yet by them nor closed (another race or class, an exclusive one done). Empty alone.
    pub need: Vec<u8>,
    /// In a group whose hearthstones are bound to different inns: none can be used before
    /// everyone binds it at the same inn.
    pub unbound: bool,
}

/// Where another player of a group guide starts.
#[derive(Debug, Clone, Default)]
pub struct MateStart {
    pub level: i64,
    pub xp: i64,
    pub rested: i64,
    /// Every quest it turned in.
    pub completed: HashSet<i64>,
}

impl Initial {
    /// Whether quest `id`, which the model does not have, was turned in before the route.
    pub(crate) fn done_outside(&self, id: i64, from_level: i64) -> bool {
        self.completed.as_ref().map_or(from_level > 1, |c| c.contains(&id))
    }

    /// The members quest `i` is still for (see `need`): the character only, alone.
    pub fn need(&self, i: usize) -> u8 {
        self.need.get(i).copied().unwrap_or(1)
    }

    /// Whether member `m` (0: the character) turned in quest `id` before the route.
    pub(crate) fn done_by(&self, m: usize, id: i64) -> bool {
        match m {
            0 => self.completed.as_ref().is_some_and(|c| c.contains(&id)),
            m => self.mates.get(m - 1).is_some_and(|mate| mate.completed.contains(&id)),
        }
    }
}

/// An objective the game lets be done only once other objectives of its quest are
/// (`[[order]]` of `overrides/objectives.toml`): the creature an event brings out once a trigger
/// starts it (Big Will comes out to fight once the grate of The Affray is stepped on).
#[derive(Debug, Clone, Default, serde::Deserialize)]
pub struct ObjectiveOrder {
    pub quest: i64,
    /// The objective, by its number in the quest (from 1, in the game's order).
    pub objective: u8,
    /// The objectives done before it, by number.
    pub after: Vec<u8>,
}

/// Per-dungeon settings from `overrides/dungeons.toml`.
#[derive(Debug, Clone, Default, serde::Deserialize)]
pub struct DungeonDef {
    pub area: i64,
    pub name: Option<String>,
    pub entrance: Option<crate::world::ZonePoint>,
    /// The game's level range for the dungeon, when its quests' levels say otherwise: its
    /// monsters are at the middle of it.
    pub levels: Option<[i64; 2]>,
    pub minutes: Option<f64>,
    pub kills: Option<f64>,
}

/// A 5-man dungeon run: its objectives are completed in one go with a group.
#[derive(Debug, Clone)]
pub struct Dungeon {
    pub area: i64,
    pub name: String,
    pub entrance: Loc,
    pub min_level: i64,
    pub max_level: i64,
    pub minutes: f64,
    pub kills: f64,
    pub mob_level: i64,
    /// Expansion of its content, for kill XP (that of its instance map: the Caverns of Time
    /// dungeons are Outland content behind a door in Tanaris).
    pub content: usize,
    /// A must-have quest has an objective inside: the dungeon is run like a forced one.
    pub needed: bool,
}

/// A profession the character levels: the skill it should have at each level.
#[derive(Debug, Clone)]
pub struct ProfessionPlan {
    pub key: String,
    pub name: String,
    pub target: i64,
    /// Level at which the profession is taken (the curve starts from 0 there).
    pub start: i64,
    /// Skill to have by character level (index 0..=60).
    pub curve: Vec<i64>,
    /// The members of a group leveling it (a bit each, the character's 1).
    pub members: u8,
}

impl ProfessionPlan {
    /// The plan of a profession goal (None for an unknown profession).
    pub fn new(goal: &crate::profession::ProfessionGoal) -> Option<Self> {
        let def = crate::profession::find(&goal.key)?;
        let target = goal.target.clamp(1, 300);
        let start = goal.start_level.unwrap_or(crate::profession::START_LEVEL).clamp(1, 60);
        let milestones = if goal.milestones.is_empty() {
            crate::profession::default_milestones(def.key)
        } else {
            goal.milestones.clone()
        };
        Some(Self {
            key: def.key.to_owned(),
            name: def.name.to_owned(),
            target,
            start,
            curve: (0..=60)
                .map(|l| crate::profession::target_at(target, &milestones, start, l))
                .collect(),
            members: 1,
        })
    }

    /// Skill the character has at `level`, following the curve.
    pub(crate) fn skill_at(&self, level: i64) -> i64 {
        self.curve[level.clamp(0, 60) as usize]
    }
}

/// What a place is: an NPC, a world object, where an item is got, an area to reach, a flight
/// master. Written as its lowercase name in the database and the exported routes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EntityKind {
    Npc,
    Object,
    Item,
    Area,
    Taxi,
    /// A dungeon's entrance.
    Dungeon,
}

impl EntityKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Npc => "npc",
            Self::Object => "object",
            Self::Item => "item",
            Self::Area => "area",
            Self::Taxi => "taxi",
            Self::Dungeon => "dungeon",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "npc" => Some(Self::Npc),
            "object" => Some(Self::Object),
            "item" => Some(Self::Item),
            "area" => Some(Self::Area),
            "taxi" => Some(Self::Taxi),
            "dungeon" => Some(Self::Dungeon),
            _ => None,
        }
    }
}

impl Model {
    /// The factions `State::reputation` follows, in its order: the goals', then
    /// `reputation_factions`.
    pub fn followed_factions(&self, params: &crate::params::Params) -> Vec<i64> {
        (params.reputation_goals.iter().map(|g| g.faction))
            .chain(self.reputation_factions.iter().copied())
            .collect()
    }

    /// The index of `faction` in `followed_factions`, without building it.
    pub fn followed_index(&self, params: &crate::params::Params, faction: i64) -> Option<usize> {
        let goals = &params.reputation_goals;
        (goals.iter().position(|g| g.faction == faction))
            .or_else(|| (self.reputation_factions.iter().position(|&f| f == faction)).map(|k| goals.len() + k))
    }
}
