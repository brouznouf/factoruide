# Data corrections

The fork uses upstream's bundled databases without editing their archives. The current Forever
import records identify QuestieDB `01902c6c35`, Questie `921d4c3be0`, AllTheThings `c5eb80032e`,
EG Link `62b0bbc678`, and client cache builds `70790` and `71139` in the [upstream snapshot](https://github.com/brouznouf/factoruide/blob/be71104feed0303efbe7de9efcf6354977b595e4/data/forever.sqlite.zst).
The archive's `import_run` table and [NOTICE](../NOTICE.md) record the complete source provenance.

Source-data corrections live in `overrides/database/`; upstream's database builder reapplies them
at each build. The builder is not included in this checkout. The runtime handling below remains
necessary for behavior or facts the bundled data does not yet supply:

| Correction | Source and behavior |
| --- | --- |
| Timbermaw quests (Forever) | [Upstream PR #202](https://github.com/brouznouf/factoruide/pull/202) reports that Gorn One Eye, Gatekeeper Rageroar, Korsa, Furze and Elder Bramblesnap require Neutral. Its 15 source corrections are also applied through `overrides/forever/quests.toml` until the bundled database includes them. Automatic planning requires Neutral before pickup, grinding first when a reachable camp is available; Ekkal's own quests remain unrestricted. Report to Rageroar, Later, Satyr and Running Firewater receive a conservative pickup requirement because only their turn-in NPC is blocked and the planner checks reputation at acceptance. Regenerate saved guides to apply this correction. |
| Expert Cooking (all editions) | The [Expert Cookbook](https://www.wowhead.com/forever/item=16072/expert-cookbook) (#16072) requires Cooking 125 and raises the cap to 225. The bundled archives have Wulan (#12033, Horde, Desolace) and Shandrina (#3955, Alliance, Ashenvale), but omit the book and its vendor relations. `profession::EXPERT_BOOKS` supplies the item and faction-vendor facts; locations use the existing NPC data. Ordinary Cooking trainers teach only through cap 150. |
| Expert Fishing and First Aid (all editions) | [Fishing book #16083](https://db.icy-veins.com/wow-forever/items/16083) is sold by Old Man Heming (#2626, both factions, Booty Bay); [First Aid book #16084](https://db.icy-veins.com/wow-forever/items/16084) by Balai Lok'Wein (#13476, Horde, Dustwallow) and Deneb Walker (#2805, Alliance, Arathi). Both require skill 125 and raise the cap to 225. Fishing requires character level 20 in Forever/Classic; [TBC's book](https://www.wowhead.com/tbc/item=16083) has no level requirement. First Aid has none. `profession::EXPERT_BOOKS` supplies these missing item/vendor facts; the archives supply NPC locations. Ordinary secondary trainers stop at cap 150. |
| Primary profession trainer ranks | Forever/Classic crafting titles name the trainer's rank: [Journeyman, Expert, Artisan, Master Blacksmith](https://www.wow-professions.com/forever/blacksmithing-trainers) teach caps 75, 150, 225, 300 respectively. Plain ordinary crafting titles are modeled through cap 75; [TBC ordinary trainers](https://www.wowhead.com/tbc/npc=3355/saru-steelfury) through 300. Apprentice crafting titles teach cap 75; TBC Master titles are outside the planner's range. Ordinary [Skinning](https://www.wow-professions.com/forever/skinning-trainers), Mining and Herbalism trainers teach through 300, Junior trainers through 75. [Linzy Blackbolt](https://www.wow-professions.com/forever/alchemy-trainers) (#246795) and Alard Schmied (#28694) retain verified Forever cap-225 exceptions despite their plain titles. Specialty titles do not establish rank training. |
| Secondary profession trainer titles | Recognized Cook, Superior Cook, Cooking Trainer, First Aid Trainer, Physician and Fishing Trainer titles teach through cap 150; a trailing ` & Supplies` does not change that. A trainer flag alone does not establish rank training: recipe vendors such as TBC Naka (#18993, Cooking Supplies) are excluded. |
| The Glowing Shard (all editions) | The bundled quest text sends the player to Ratchet, but its objective row classifies Sputtervalve (#3442) as a creature credit under Wailing Caverns. The common `overrides/quests.toml` entry treats that credit as an outdoor conversation, using ordinary talk timing and translation without requiring the quest's level; nearby enemies still guard the NPC. Item #10441 still comes from Mutanus (#3654); the dungeon is needed until each eligible party member has accepted the quest. Save a fresh addon profile and regenerate existing guides. |
| Call of Fire | The Skyborne Horde [ritual and torch delivery](https://www.wowhead.com/forever/quest=97257/call-of-fire) uses two NPC credits as interactions. The guide follows the quest's instructions and retains its six-minute limit. |
| Cat relic trials | The [Skyborne](https://www.wowhead.com/forever/quest=98404/the-great-windborne-cat-spirit), [Tauren](https://www.wowhead.com/forever/quest=98342/the-great-cat-spirit) and [Night elf](https://www.wowhead.com/forever/quest=98396/the-great-cat-spirit) trials use the entrance statue's temporary stealth to collect relics. Guards keep their actual levels. The guide asks the player to renew the blessing; expiry and detection failures are not simulated. |
| Druid training | [Blizzard's October 1](https://us.forums.blizzard.com/en/wow/t/2360696/4) and [October 15](https://us.forums.blizzard.com/en/wow/t/2360696/6) updates and [client spell levels](https://wago.tools/db2/SpellLevels?build=1.60.1.70532&useHotfixes=1): Shred rank 1 at level 20, Tiger's Fury omitted from training estimates. |
| Wind bridge | [Path 12018](https://wago.tools/db2/TaxiPathNode?build=1.60.1.70532&useHotfixes=1) is one way and available while the faction's Confront Lorthuna is held. The bundled client path now contains the same geometry, but its node is not a faction flight node, so ordinary flight routing does not expose it. |
| Shipping Label | Requiring #98247 (Alliance) or #98248 (Horde), or choosing it as a quest objective, adds an Auction House stop for one Apprentice Herbs crate and 20 Peacebloom per character needing a label. Fill the crate before accepting the quest. Sources are linked in `overrides/forever/quests.toml`. |
| What We Lost | Quest #94829's burial objective must follow looting the Farmers' Mementos from a Twilight Raider (#256952). `overrides/objectives.toml` supplies this ordering; the bundled objective rows alone do not enforce it. |

Riverglades corrections live in `overrides/forever/quests.toml` and
`overrides/forever/locations.toml`:

- [Farholde Scouting Report](https://www.wowhead.com/forever/item=263930/farholde-scouting-report)
  starts from item #263930 and requires level 38. The Alliance and Horde
  [heads of Scaldaron](https://www.wowhead.com/forever/item=271612/head-of-scaldaron)
  ([Horde item](https://www.wowhead.com/forever/item=271613/head-of-scaldaron)) start
  #95935 and #95936. Existing creature drops, faction restrictions and combat estimates apply;
  the pickup supplies the head needed for turn-in. Their drop chances remain unverified.
- [Saving Marshal Ryan](https://www.wowhead.com/forever/quest=94887/saving-marshal-ryan)
  is a conversation with NPC #257250, as recorded by
  [EG Link build 70959](https://github.com/JIVESCORP/eg-link-output-wowf/blob/c389a874888debc41eec9b0219af65ccceebac6d/data/wowf/1.60.1.70959/quests.enUS.json).
  [Something's in the Water](https://www.wowhead.com/forever/quest=96084/somethings-in-the-water)
  uses the supplied Empty Phial near Riverglades 62.0, 56.2, an approximate player-reported point; its
  [fill spell](https://www.wowhead.com/forever/spell=1310594/filling-phial) takes three seconds.
  Both retain the first objective slot so imported progress can skip completed work.
- Upstream now supplies berry, riverweed and cannon ammunition positions, so their fallback
  entries are removed. The remaining 11 soil and memorial candle locations come from the
  linked Wowhead maps in `locations.toml`, retrieved November 20, 2026 UTC.
  These fill missing usable positions; existing database locations take precedence.
  The map points do not establish floor heights. Gathering quantities and drop chances are unchanged.

The v0.22.0 archive also supplies the Skyborne hunter pet quests' two-faction race masks,
Smuggler's Paradise's alternative faction introductions, and Farholde Scouting Report's
availability. Their redundant runtime corrections are removed; Farholde's item starter and
level-38 requirement remain necessary. Existing guide regressions cover these behaviors.

This does not complete Riverglades coverage. Arena, escort and other scripted events still
need verified completion data. Upstream now links Fetch 'n' Fletch to Wood Bundles (#271629)
from Bundle of Wood objects (#645516); its conversion yield and fletching interaction remain
unverified. The recovered Bloodsail Trunk position is not enabled because its reported ambush
is not modeled. Updating the planner does not rewrite saved guides; regenerate them to use these
corrections.

Shipping Label estimates assume auction stock and affordability, using the ordinary purchase-time
estimate. Use owned inputs when possible. Random crate drops, other bundles and repeat deliveries
are not modeled. Already-ready imported quests do not buy their inputs again.

Run `python3 scripts/refresh-forever-data.py` to regenerate `overrides/forever/client.toml`
offline from `data/forever-client-facts.json`. Its reviewed client facts are pinned to build
`1.60.1.70532`: the consumed spell level and transport geometry, source URLs, retrieval date and
original download hashes. With
`--refresh`, the script checks current sources and rejects changed consumed facts with a diff
for review. Downloads stay in ignored `data/cache/`. Run `python3 -I scripts/test_forever_data.py`
to check extraction and regeneration.

The bridge ride is estimated at the default flight speed plus the normal transport wait; event
downtime and actual crossing time remain unverified. Trial blessing steps are appended to keep
the relic objective indices stable. Older fork guides using the inserted blessing layout should
be recomputed before editing.

For The Glowing Shard, save a fresh addon profile after accepting the quest or completing its
conversation, then regenerate the guide. Previously saved routes retain their old dungeon
steps; updating the planner does not rewrite those routes.

After a database refresh, review every `import_run` record and the source credits in
[NOTICE](../NOTICE.md). Check changed facts and remove runtime corrections the baseline now
supplies. Run the affected guide tests and `fg audit`; audit acceptance files record exceptions
rather than correcting data.
The corrections above apply to Forever, except The Glowing Shard and profession rank sources also apply to Classic and TBC.
Every edition retains upstream's bundled archive.

Expert profession book visits use the existing optional profession-trainer setting and travel-time
estimate. They assume the player can buy and read the book; gold affordability and profession
practice are not simulated. A fresh addon profile records the learned cap, avoiding
a new book trip for a character who already read it at skill 125–150. Older profiles still infer
known ranks from current skill. Regenerate saved guides to replace their old trainer directions.

The bundled Forever data retain the [in-game prerequisite correction](https://github.com/brouznouf/factoruide/commit/673513fa65c7641f75625eaaf8b4816c5ca5ee2d)
for Lightforge Ingots (#526): it follows The Lost Ingots (#324), rather than replacing it.
The Forever regression tests reject taking #526 before #324, allow it afterwards, and allow
requiring both quests together. Classic and TBC still reject #526 when #324 is completed.
No runtime override restores the older Forever alternative.
