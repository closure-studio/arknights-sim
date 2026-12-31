//! A group's movements are references to child components, not independent shot behaviours.
use super::*;
use crate::parts::projectile::movement::{grouped::Group, oblvns::Seeking};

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
                            && matches!(short(c.name), "AdvancedMovement" | "RotateAroundMovement")
                    })
                })
                .collect::<Result<Vec<_>>>()
        })
        .map_err(|_| {
            row.f.reject(
                "_movements",
                Projectiles("require AdvancedMovement or RotateAroundMovement children"),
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
    let mut children = Vec::new();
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
        children.push(reader(&mut child)?);
        c.data.close(&path);
    }
    let controller = row
        .c
        .data
        .get("_controller")
        .and_then(|slot| {
            slot.component(h, "movement switch controller", |c| {
                matches!(
                    part(c),
                    Some((_, ShotPart::TimeSwitch | ShotPart::TargetSwitch))
                )
            })
        })
        .ok()
        .flatten()
        .ok_or_else(|| {
            row.f.reject(
                "_controller",
                Projectiles("require a movement switch controller"),
            )
        })?;
    let path = row
        .f
        .below(&format!("{}[{}].", short(controller.name), controller.id));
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
    let group = Group {
        children,
        periods,
        keys,
        near,
        inherit: raw.truth("_inheritDirectionWhenSwitch")?,
        abilities: raw.words("_abilityNames")?,
    };
    controller.data.close(&path);
    Ok(Arc::new(group))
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
