//! A group's movements are references to child components, not independent shot behaviours.
use super::*;
use crate::entity::BuffData;
use crate::parts::projectile::movement::{
    Advanced, Aglna2, MoveType, Movement, SwitchAnimation, grouped::Group, oblvns::Seeking,
    whitw2::Wolf,
};
use crate::parts::projectile::read::plain;
use crate::read::Fields;

pub(super) fn read(row: &mut Row<'_, '_, '_>) -> Checked<Arc<dyn ProjectilePart>> {
    // GroupedMovement.OnInit, OnInitPose and DealReached are empty (2EE1A84–2EE1BCC).
    row.ignore(
        Unused::Native,
        &[
            "_rotateToTarget",
            "_forceReachedWhenTimeup",
            "_useSourceDirection",
            "_useTargetDirection",
            "_useStartToTarget",
            "_awayFromSourceAsDirection",
            "_flyToTargetLocationOnly",
            "_useSourceDirectionRandomArcAngleStart",
            "_useSourceToTargetRandomArcAngleStart",
            "_useSourceDirectionArcAngleWithRatio",
            "_useSourceToTargetArcAngleWithRatio",
            "_sourceDirectionArcAngleRatio",
            "_sourceToTargetArcAngle",
            "_adjustSourceToTargetArcAngleBySourceFace",
            "_flyToPredefinedLocation",
            "_freezeRotationZ",
            "_freezeRotationXY",
            "_resetToTargetPosWhenReached",
            "_resetToTracetargetMapPosV3",
            "_handleWithIBuildableTarget",
            "_forceResetToTargetPosWhenReached",
            "_fixOnProjectileReached",
            "_onlyReachedInTime",
        ],
    );
    let h = row.h;
    let moves = row
        .c
        .data
        .get("_movements")
        .and_then(|list| {
            list.elements()?
                .map(|slot| {
                    slot.component(h, "child movement", |c| {
                        c.owner != 0
                            && matches!(
                                short(c.name),
                                "AdvancedMovement"
                                    | "RotateAroundMovement"
                                    | "AttachToTarget"
                                    | "HoveringInPlaceMovement"
                            )
                    })
                })
                .collect::<Result<Vec<_>>>()
        })
        .map_err(|_| {
            row.f.reject(
                "_movements",
                Projectiles("require movements that a controller can switch"),
            )
        })?;
    let bad = || {
        row.f.reject(
            "_movements",
            Projectiles("require nonempty, distinct child movements"),
        )
    };
    if moves.is_empty() {
        return Err(bad());
    }
    let (mut children, mut plains) = (Vec::<Arc<dyn ProjectilePart>>::new(), Vec::new());
    for (i, child) in moves.iter().enumerate() {
        let c = child.ok_or_else(bad)?;
        if moves[..i].iter().flatten().any(|other| other.id == c.id) {
            return Err(bad());
        }
        let Some((name, ShotPart::Acts(reader))) = part(c) else {
            return Err(bad());
        };
        let path = row.f.below(&format!("{name}[{}].", c.id));
        let mut child = Row {
            c,
            f: &path,
            by: &mut reborrow(row.by),
            ..*row
        };
        children.push(if name == "AdvancedMovement" {
            let read = plain(&mut child)?;
            plains.push(read.clone());
            read
        } else {
            reader(&mut child)?
        });
        c.data.close(&path);
    }
    let found = row.c.data.get("_controller").and_then(|slot| {
        slot.component(h, "movement switch controller", |c| {
            matches!(
                part(c),
                Some((
                    _,
                    ShotPart::TimeSwitch
                        | ShotPart::TargetSwitch
                        | ShotPart::TileSwitch
                        | ShotPart::StageSwitch
                ))
            )
        })
    });
    let controller = found.ok().flatten().ok_or_else(|| {
        row.f.reject(
            "_controller",
            Projectiles("require a movement switch controller"),
        )
    })?;
    let path = row
        .f
        .below(&format!("{}[{}].", short(controller.name), controller.id));
    // 2ED2768: each controller starts again only the functions that its shipped children have.
    let tiles = matches!(part(controller), Some((_, ShotPart::TileSwitch)));
    let stays = |way: &MoveType| match way {
        MoveType::Angle(_) => tiles,
        MoveType::Along(_) | MoveType::ToTarget(_) => !tiles,
        _ => false,
    };
    if plains.iter().any(|child| stays(&child.kind.way)) {
        let rule = Projectiles("require no movement by a function for this controller");
        return Err(row.f.reject("_movements", rule));
    }
    let names: Vec<_> = moves.iter().flatten().map(|c| short(c.name)).collect();
    if let Some((_, ShotPart::StageSwitch)) = part(controller) {
        // The movements of INIT_STRAIGHT_LINE, TRACE_TARGET_CURVE, ATTACH_TARGET and HOVERING_IN_PLACE.
        let stages = [
            "AdvancedMovement",
            "AdvancedMovement",
            "AttachToTarget",
            "HoveringInPlaceMovement",
        ];
        if names != stages {
            let rule = Projectiles("require one movement for each stage, in their order");
            return Err(row.f.reject("_movements", rule));
        }
        let mut own = Row {
            c: controller,
            f: &path,
            by: &mut reborrow(row.by),
            ..*row
        };
        let read = staged(&mut own, children, plains[1].kind.speed)?;
        controller.data.close(&path);
        return Ok(Arc::new(read));
    }
    let known = |name: &&str| matches!(*name, "AdvancedMovement" | "RotateAroundMovement");
    if !names.iter().all(known) {
        let rule = Projectiles("require AdvancedMovement or RotateAroundMovement children");
        return Err(row.f.reject("_movements", rule));
    }
    if let Some((_, ShotPart::TargetSwitch)) = part(controller) {
        let mut own = Row {
            c: controller,
            f: &path,
            by: &mut reborrow(row.by),
            ..*row
        };
        let read = seeking(&mut own, children)?;
        controller.data.close(&path);
        return Ok(Arc::new(read));
    }
    let mut raw = Raw(&path, &controller.data);
    let read: Arc<dyn ProjectilePart> = if tiles {
        if plains.len() != children.len() {
            let rule = Projectiles("require AdvancedMovement children for this controller");
            return Err(row.f.reject("_movements", rule));
        }
        let own = tile_switch(&mut raw, children, plains)?;
        let plan = row.by.templates.as_deref_mut();
        if let Some(plan) = plan.and_then(|t| t.animation.as_mut()) {
            for key in own.animations.iter().map(|change| Arc::from(&*change.to)) {
                plan.mounts.entry(Arc::clone(&key)).or_default();
                plan.emitted.insert(key);
            }
        }
        Arc::new(own)
    } else {
        Arc::new(timed(&path, &mut raw, children)?)
    };
    controller.data.close(&path);
    Ok(read)
}

fn timed(
    path: &Faults<'_>,
    raw: &mut Raw<'_>,
    children: Vec<Arc<dyn ProjectilePart>>,
) -> Checked<Group> {
    let keys = raw.words("_periodTimeBBKeys")?;
    let periods = if keys.is_empty() {
        let values = raw.take("_periodTimeSlots", |list| {
            list.elements()?
                .map(|slot| slot.field.bits().map(f32::from_bits))
                .collect::<Result<Vec<_>>>()
        })?;
        path.check(
            values.iter().all(|v| v.abs() < 2147483648.),
            "_periodTimeSlots",
            Data("require FP-representable seconds"),
        );
        values
    } else {
        raw.ignore(Unused::Native, &["_periodTimeSlots"]);
        Vec::new()
    };
    let near = if raw.truth("_switchWhenNearTarget")? {
        Some(raw.real("_nearTargetDistance")?)
    } else {
        raw.ignore(Unused::Native, &["_nearTargetDistance"]);
        None
    };
    Ok(Group {
        children,
        periods,
        keys,
        near,
        inherit: raw.truth("_inheritDirectionWhenSwitch")?,
        abilities: raw.words("_abilityNames")?,
    })
}

fn tile_switch(
    raw: &mut Raw<'_>,
    children: Vec<Arc<dyn ProjectilePart>>,
    moves: Vec<Arc<Movement<Advanced>>>,
) -> Checked<Aglna2> {
    // UpdateTarget 2EE3E24, the only reader of the names, is not called by this class.
    raw.ignore(Unused::Native, &["_abilityNames"]);
    let mut animations = Vec::new();
    raw.each("_onSwitchAnimations", &mut |one| {
        animations.push(SwitchAnimation {
            index: one.whole("toIndex")?,
            from: one.words("validSourceAnimKeys")?,
            to: one.word("targetAnimKey")?.unwrap_or_default(),
        });
        Ok(())
    })?;
    let mut key = |name| Ok(raw.word(name)?.unwrap_or_default());
    let ability = key("_selectorAbilityName")?;
    let (enable, row, col) = (key("_enableBBKey")?, key("_rowBBKey")?, key("_colBBKey")?);
    let (target_row, target_col) = (
        key("_respawnTargetRowBBKey")?,
        key("_respawnTargetColBBKey")?,
    );
    let interval = raw.real("_selectorRefreshInterval")?;
    if interval.abs() >= 2147483648. {
        let rule = Data("require FP-representable seconds");
        return Err(raw.reject("_selectorRefreshInterval", rule));
    }
    Ok(Aglna2 {
        group: Group {
            children,
            periods: Vec::new(),
            keys: Vec::new(),
            abilities: Vec::new(),
            near: None,
            inherit: false,
        },
        moves,
        ability,
        interval,
        animations,
        enable,
        row,
        col,
        target_row,
        target_col,
    })
}

/// The one BuffData in the field `name`.
fn mark(row: &mut Row<'_, '_, '_>, name: &'static str) -> Checked<Arc<BuffData>> {
    let missing = |_| row.f.reject(name, Data("require BuffData"));
    let data = row.c.data.get(name).map_err(missing)?;
    let own = request(row.f, &data, talent::anywhere)?;
    let by = &mut *row.by;
    let templates = by.templates.as_deref_mut();
    Ok(resolved(row.f, name, &[own], by.board, by.user, templates, false)?[0].clone())
}
fn staged(
    row: &mut Row<'_, '_, '_>,
    children: Vec<Arc<dyn ProjectilePart>>,
    speed: f32,
) -> Checked<Wolf> {
    use crate::parts::projectile::read::{Row as Shot, ShotRow};
    if row.numbers("_movementTypes")? != [0, 1, 2, 3] {
        let rule = Projectiles("require one movement for each stage, in their order");
        return Err(row.f.reject("_movementTypes", rule));
    }
    let corner = |name| {
        Ok([0, 1].map({
            let at = row.vector(name, &["x", "y", "z"])?;
            move |i| at[i]
        }))
    };
    let offset = (corner("_randomOffsetMin")?, corner("_randomOffsetMax")?);
    Ok(Wolf {
        group: Group {
            children,
            periods: Vec::new(),
            keys: row.words("_periodTimeBBKeys")?,
            abilities: row.words("_abilityNames")?,
            near: None,
            inherit: true,
        },
        options: (row as &mut Shot<'_>).options()?,
        speed,
        mark: mark(row, "_traceTargetBuff")?,
        manager: row
            .word("_traceTargetBuffManagerBuffKey")?
            .unwrap_or_default(),
        offset,
    })
}

fn seeking(row: &mut Row<'_, '_, '_>, children: Vec<Arc<dyn ProjectilePart>>) -> Checked<Seeking> {
    use crate::parts::projectile::read::ShotRow;
    // UpdateTarget 2EE3E24, the only reader of the names, is not called by this class.
    row.ignore(Unused::Native, &["_abilityNames"]);
    let seconds = |row: &mut Row<'_, '_, '_>, name| {
        let value = row.real(name)?;
        let rule = Data("require FP-representable seconds");
        row.f.check(value.abs() < 2147483648., name, rule);
        Ok(value)
    };
    let straight = if row.truth("_useSwitchToTracingTime")? {
        Some(seconds(row, "_switchToTracingTime")?)
    } else {
        row.ignore(Unused::Native, &["_switchToTracingTime"]);
        None
    };
    Ok(Seeking {
        group: Group {
            children,
            periods: Vec::new(),
            keys: Vec::new(),
            abilities: Vec::new(),
            near: None,
            inherit: false,
        },
        search: row.search("_selector", false)?,
        through: row.truth("_traceThoughAndHitPassby")?,
        pass_key: row.word("_hitPassbyTimeKey")?.unwrap_or_default(),
        pass: seconds(row, "_hitPassbyTime")?,
        straight,
        period: seconds(row, "_tickTime")?,
    })
}
