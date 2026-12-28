//! What the game itself records: the log of BattleVerboseRecorder (cs 277049) and, as each frame ends, the
//! snapshot of all units and of the stage (TakeSnapshotAsHashCode 26E4958).
use super::{BattleController, PlayerSide as Side};
use crate::engine::InstanceId;
use crate::engine::modifier::{Modifier, TargetType};
use crate::entity::{Attribute, ELEMENTS};
use crate::trace::{Event, Ref, log_string};

/// SourceOrTargetRef.NULL.
fn nobody() -> Ref {
    Ref {
        kind: 0,
        key: log_string(None),
        uid: 0,
        side: 0,
        layer: 0,
    }
}

impl BattleController {
    /// The units in the order of the UnitManager, each with what its auras and its blocks hold, then the stage.
    pub(in crate::engine) fn record_frame_end(&mut self) {
        if self.trace().is_none() || self.game().is_none() {
            return;
        }
        let units = self.tables().all().to_vec();
        for id in units {
            let end = self.unit_end(id);
            self.record(end);
            for row in self.aura_rows(id) {
                self.record(row);
            }
            let block = &self.unit(id).block;
            if !block.list.is_empty() {
                let enemies = block.list.iter().map(|b| self.instance_uid(b.enemy));
                let row = Event::BlockEnd {
                    uid: self.instance_uid(id),
                    volume: block.total,
                    enemies: enemies.collect(),
                };
                self.record(row);
            }
        }
        let game = self.game().unwrap();
        let (player, counts) = (game.player(Side::Default), game.counts());
        self.record(Event::Snap {
            hash: (),
            life: player.life_point,
            cost: player.cost,
            limit: player.limit,
            finished: counts.finished_enemies_cnt as i32,
            killed: counts.killed,
            rest: [
                counts.wave_enemies as i32,
                counts.final_enemies as i32,
                counts.blocking,
                counts.spawned_enemies_cnt as i32,
                counts.spawned_waves_cnt as i32,
                counts.valid_missed,
            ],
        });
    }

    /// Unit.PopulateSnapshotToHashBuilder 2BD09C4 as it ends.
    fn unit_end(&self, id: InstanceId) -> Event {
        let unit = self.unit(id);
        let value = |attribute| unit.get(attribute).raw_value();
        let [x, y, _] = self.root_position(id);
        let (cursor, (vx, vy)) = if self.is_enemy(id) {
            (self.enemy(id).cursor_index(), self.velocity(id))
        } else {
            (-1, (0., 0.))
        };
        Event::UnitEnd {
            uid: self.instance_uid(id),
            hp: unit.hp.raw_value(),
            max_hp: value(Attribute::MaxHp),
            atk: value(Attribute::Atk),
            def: value(Attribute::Def),
            res: value(Attribute::Res),
            aspd: value(Attribute::AttackSpeed),
            sp: unit.sp.value().raw_value(),
            es: unit.es.raw_value(),
            ep: Some(ELEMENTS.map(|element| unit.ep.left(element).raw_value())),
            buffs: unit.buffs.count() as u32,
            state: unit.machine.current(),
            position: (x.to_bits(), y.to_bits()),
            cursor,
            velocity: (vx.to_bits(), vy.to_bits()),
        }
    }

    /// SourceOrTargetRef.Of 27DBA8C, with the number of the unit itself for that of its card or its spawn.
    pub(super) fn unit_ref(&self, id: Option<InstanceId>) -> Ref {
        let Some(id) = id else {
            return nobody();
        };
        // Entity.id: BattleCharacterData.id (2B5FC98) or EnemyData.key (2B868AC).
        let (kind, key) = if self.is_enemy(id) {
            (2, self.enemy(id).prefab_key())
        } else {
            (1, self.character_data(id).member.character.as_str())
        };
        let unit = self.unit(id);
        Ref {
            kind,
            key: log_string(Some(key)),
            uid: self.instance_uid(id),
            side: unit.player_side as i32,
            layer: unit.map_layer as i32,
        }
    }

    /// OnGameOver 27DD52C and _OnGiveUpGame 27DCFC8, by which the battle need not have a result.
    pub(super) fn log_finish(&mut self) {
        let result = self.game().unwrap().result;
        let result = result.map_or(0, |result| result as i32);
        self.record(Event::Log {
            log_type: 1,
            source: nobody(),
            target: nobody(),
            delta: 0,
            after: 0,
            extra: result.to_string(),
            extra2: log_string(None),
        });
    }

    /// _OnAppliedModifier 27DAFA0 of the changes that belong to no unit. The others are not judged.
    pub(super) fn log_modifier(&mut self, modifier: &Modifier) {
        let player = self.game().map(|game| game.player(modifier.player_side));
        let (types, after) = match (modifier.target_type(), player) {
            (TargetType::Cost, Some(player)) => ([9, 17, 18], player.cost),
            (TargetType::LifePoint, Some(player)) => ([10, 11, 12], player.life_point),
            (TargetType::CharacterLimit, Some(player)) => ([13, 20, 21], player.limit),
            _ => return,
        };
        if self.trace().is_none() || modifier.is_cancelled() {
            return;
        }
        let snapshot = self.snapshot();
        // _AnalyzeComplexSource 27DB8B8.
        let source = if modifier.target_type() == TargetType::Cost {
            nobody()
        } else if let Some(source) = modifier.source(self) {
            self.unit_ref(Some(source))
        } else if let Some(at) = snapshot.tile {
            Ref {
                kind: 3,
                key: log_string(Some(&self.stage().map.tile(at).key)),
                uid: (at.row * 100 + at.col) as u32,
                ..nobody()
            }
        } else if let Some(buff) = snapshot.buff {
            let data = self.unit(buff.target).buffs.data(buff.uid);
            Ref {
                kind: 4,
                key: log_string(data.map(|data| data.key.as_str())),
                ..nobody()
            }
        } else {
            nobody()
        };
        let signal = snapshot
            .ability
            .and_then(|a| self.ability(&a).signal.clone());
        let shot = snapshot.projectile.map(|id| self.shot(id).data.key.clone());
        let event = Event::Log {
            log_type: match modifier.player_side {
                Side::SideA => types[1],
                Side::SideB => types[2],
                _ => types[0],
            },
            source,
            target: self.unit_ref(modifier.target.and_then(|target| target.lock(self))),
            delta: modifier.real_delta.as_float().to_bits(),
            after: (after as f32).to_bits(),
            extra: log_string(signal.as_deref()),
            extra2: log_string(shot.as_deref()),
        };
        self.record(event);
    }
}
