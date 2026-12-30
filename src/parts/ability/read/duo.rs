//! DuoRangedAttack alternates by actual targets, not by selector index.
use super::{Class, Row, mount, shooter};
use crate::engine::{
    BattleController as B, InstanceId, ObjectPtr,
    ability::AbilityClass,
    projectile::{Launch, Origin},
};
use crate::entity::{AbilityRef, Aim, Effects, MountKind, ProjectileData, States};
use crate::parts::ability::ranged::{Ranged, RangedKind, Shooting};
use crate::read::Result;
use std::sync::Arc;

#[derive(Debug)]
struct Duo {
    base: Ranged<Pair>,
    repeat: bool,
    extra: i32,
}
#[derive(Debug)]
struct Pair {
    second: Arc<ProjectileData>,
    mount: MountKind,
    mounts: Vec<MountKind>,
}
#[derive(Clone, Default)]
struct Pass {
    targets: Vec<ObjectPtr>,
    extra: Option<usize>,
}

pub(in crate::parts) fn duo(r: &mut Row<'_>) -> Result<Class> {
    let key = r.text("_duoProjectileKey")?;
    let kind = r.whole("_duoMountPointType")?;
    let pair = Pair {
        second: r.projectile("_duoProjectileKey", &key)?,
        mount: mount(r, "_duoMountPointType", kind)?,
        mounts: r.mounts("_multiProjectileMountPointTypes")?,
    };
    Ok(Arc::new(Duo {
        base: shooter(r, Ok(pair))?,
        repeat: r.truth("_lastTargetDuoAttack")?,
        extra: r.whole("_multiProjectilePerTarget")?,
    }))
}
impl RangedKind for Pair {
    // 3025318: only the even primary shot goes through the base muzzle cache and event.
    fn create(&self, b: &mut B, a: &AbilityRef, own: &Shooting, target: Aim) -> Option<InstanceId> {
        let pass = b.ability(a).own.get::<Pass>();
        let (data, mount) = if let Some(i) = pass.extra {
            let mount = self
                .mounts
                .get(i)
                .or(self.mounts.last())
                .copied()
                .unwrap_or(MountKind(2));
            (&own.shot, mount)
        } else if pass.targets.len() % 2 == 1 {
            (&self.second, self.mount)
        } else {
            return own.create(b, a, &own.shot, target);
        };
        b.launch(Launch {
            data,
            from: Origin::Ability(a.clone()),
            start: b.aim_at(b.ability_owner(a), mount),
            target,
        })
    }
}
impl AbilityClass for Duo {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&self.base)
    }
    fn init_state(&self, own: &mut States) {
        self.base.init_state(own);
        own.add(Pass::default());
    }
    // 3025160: increment and cache only after the base shot.
    fn cast_on_target(
        &self,
        b: &mut B,
        a: &AbilityRef,
        target: Option<InstanceId>,
        effects: &Effects,
    ) {
        self.base.cast_on_target(b, a, target, effects);
        let ptr = target.map_or(ObjectPtr::NULL, |id| ObjectPtr::new(b, id));
        b.ability_mut(a).own.get_mut::<Pass>().targets.push(ptr);
    }
    // 3024EF0: both extra passes call the base directly, without appending to the cache.
    fn cast_on_targets(&self, b: &mut B, a: &AbilityRef, effects: &Effects) -> bool {
        b.ability_mut(a).own.get_mut::<Pass>().targets.clear();
        let any = self.base.cast_on_targets(b, a, effects);
        let count = b.ability(a).own.get::<Pass>().targets.len();
        let live = |b: &B, i: usize| {
            b.ability(a).own.get::<Pass>().targets[i]
                .lock(b)
                .filter(|&id| b.alive(id))
        };
        if self.repeat && count == 1 {
            if let Some(id) = live(b, 0) {
                self.base.cast_on_target(b, a, Some(id), effects);
            }
        }
        if self.extra > 0 {
            for i in 0..count {
                let Some(id) = live(b, i) else { continue };
                for index in 0..self.extra {
                    b.ability_mut(a).own.get_mut::<Pass>().extra = Some(index as usize);
                    self.base.cast_on_target(b, a, Some(id), effects);
                }
            }
            b.ability_mut(a).own.get_mut::<Pass>().extra = None;
        }
        any
    }
}
