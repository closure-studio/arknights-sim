use super::*;

#[derive(Debug)]
enum Range {
    Snapshot,
    Attack,
    Named(String),
}

#[derive(Debug)]
struct SummonEnemiesOnAttackRange {
    source: ActionTargetType,
    target: ActionTargetType,
    range: Range,
    nearest: bool,
    tie_break: bool,
    key: String,
    count: i32,
    mode: MotionMode,
    wait: f32,
    offset: f32,
    zero: bool,
    spawn: RouteSpawn,
    buffs: [Vec<Arc<BuffData>>; 2],
}

pub(in crate::parts) fn read(o: &mut Object<'_>, site: &mut Site<'_, '_>) -> Part {
    let range = if !o.bool("_useTargetAbilitySelector")? {
        o.ignore(
            Unused::Native,
            &["_abilityName", "_useAttackRangeTilesDirectly"],
        );
        Range::Snapshot
    } else if o.bool("_useAttackRangeTilesDirectly")? {
        o.ignore(Unused::Native, &["_abilityName"]);
        Range::Attack
    } else {
        Range::Named(o.string("_abilityName")?.into())
    };
    // 32B3794: gather both sets on the newly summoned unit, not its host.
    let mut buffs = [Vec::new(), Vec::new()];
    for (list, key) in buffs.iter_mut().zip(["_buffs", "_buffsUseTargetAsSource"]) {
        let rows = o.get(key)?;
        if !rows.value.is_null() {
            for row in rows.items()? {
                list.push(super::super::buff::new_buff(o, row.object()?, None, site)?);
            }
        }
    }
    Ok(Box::new(SummonEnemiesOnAttackRange {
        source: target(o, "_source")?,
        target: target(o, "_target")?,
        range,
        nearest: o.bool("_selectTheNearestTileToSource")?,
        tie_break: o.bool("_meanwhileNearestTileToTarget")?,
        key: optional_key(o, "_enemyKey")?.unwrap_or_default(),
        count: o.int("_summonCount")?,
        mode: runtime_mode(o)?,
        wait: o.float("_waitTime")?,
        offset: o.float("_spawnOffset")?,
        zero: o.bool("_noEndPosition")?,
        spawn: RouteSpawn {
            harmless: o.bool("_unharmful")?,
            always_killed: o.bool("_alwaysCountAsKilled")?,
            summon: true,
            ..Default::default()
        },
        buffs,
    }))
}

impl ActionNode for SummonEnemiesOnAttackRange {
    fn allowed_source(&self) -> SourceType {
        ALL
    }

    // 32B388C: resolve the tile list once, but look up the target again for every spawn.
    fn execute(
        &self,
        b: &mut B,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let unit = |b: &B, who| {
            b.action_target(s, who)
                .filter(|&id| b.any_unit(id).is_some())
        };
        let Some(source) = unit(b, self.source) else {
            return false;
        };
        let tiles = match &self.range {
            Range::Snapshot => {
                let Some(sel) = s.ability.as_ref().and_then(|a| b.ability_selector(a)) else {
                    return false;
                };
                let [x, y, _] = b.root_position(source);
                b.find_tiles_at(&sel, (x, y))
            }
            Range::Attack | Range::Named(_) => {
                let Some(id) = unit(b, self.target) else {
                    return false;
                };
                if let Range::Named(name) = &self.range {
                    let Some(sel) = b
                        .named_ability(id, name)
                        .and_then(|a| b.ability_selector(&a))
                    else {
                        return false;
                    };
                    let [x, y, _] = b.root_position(id);
                    b.find_tiles_at(&sel, (x, y))
                } else {
                    b.attack_range_tiles(id, false).to_vec()
                }
            }
        };
        let bb = b.board(board);
        let key = bb.text("enemy_key").unwrap_or(&self.key).to_owned();
        if tiles.is_empty() || key.is_empty() {
            return false;
        }
        let count = bb.int("cnt").unwrap_or(self.count);
        let offset = bb.number("offset_bound").unwrap_or(self.offset);
        for _ in 0..count {
            let target = unit(b, self.target);
            let start = if self.nearest {
                if self.tie_break && target.is_none() {
                    return false;
                }
                // 32B41EC/32B44C0: strict improvements only; ties retain the first tile.
                let a = b.grid(source);
                let z = target.filter(|_| self.tie_break).map(|id| b.grid(id));
                tiles.iter().min_by_key(|tile| {
                    let distance =
                        |p: GridPosition| tile.row.abs_diff(p.row) + tile.col.abs_diff(p.col);
                    (distance(a), z.map(distance))
                })
            } else {
                b.random_imp().uniform(&tiles)
            };
            let Some(&start) = start else {
                break;
            };
            let request = RuntimeSpawn {
                host: Some(source),
                start,
                end: if self.zero {
                    GridPosition { row: 0, col: 0 }
                } else {
                    start
                },
                mode: self.mode,
                wait: self.wait,
                offset,
                avoid_highland: false,
                custom: None,
                grant: None,
                spawn: self.spawn.clone(),
            };
            let Some(id) = b.spawn_runtime(b.current_sid(), &key, request) else {
                continue;
            };
            let parent = s
                .ability
                .as_ref()
                .map(|a| crate::entity::AbilityPtr::new(b, a));
            for (list, from) in self.buffs.iter().zip([Some(source), target]) {
                if from.is_none() || list.is_empty() {
                    continue;
                }
                let copy = b.board(board).clone();
                for data in list {
                    b.create_buff((id, from), data, data.join(&copy), parent.as_ref(), None);
                }
            }
        }
        true
    }
}
