//! AdvancedSelectorInSandbox.OnPostFilter 2B1D288. Only REMOVE_CANNOT_BE_TRACED delegates.
use super::{Advanced, Plain, has_tag};
use crate::engine::{
    BattleController as B, By, InstanceId as Id, SelectorClass, SelectorRef, Sort,
};
use crate::parts::{ability::trace, mode::Sandbox};
use crate::read::{Fields, Result, Rule::Data};
use std::sync::Arc;

#[derive(Debug)]
pub(super) struct Filter {
    kind: i32,
    tag: Option<String>,
    buffs: Vec<String>,
    exclude: bool,
}

// 2B1D688 uses the HATRED_DES gap, but with _Filter_TransferRes (2B1DDDC).
static TRANSFER: Sort = Sort {
    number: 4,
    weigh: |b, id, source| {
        let mut weights = crate::parts::target::sort::hatred_des(b, id, source)?;
        if !b.is_character(id) {
            weights.prior = crate::parts::target::sort::dist_to_source_asc(b, id, source)?.weight;
        }
        Some(weights)
    },
};

pub(in crate::parts) fn read(f: &mut dyn Fields) -> Result<Arc<dyn SelectorClass>> {
    let kind = f.member(
        "_filter",
        &[
            ("SANDBOX_TRANSFER_RES", 0),
            ("REMOVE_CANNOT_BE_TRACED", 1),
            ("RANDOM_NEAREST", 2),
            ("TRACE_TARGET_ONLY", 3),
        ],
        Data("require a SandboxFilterType"),
    )?;
    let base = Advanced::with_options(f, false, (kind != 1).then_some(&TRANSFER))?;
    let filter = Filter {
        kind,
        tag: f.word("_filterTag")?,
        buffs: f.words("_buffs")?,
        exclude: f.truth("_buffKeyExcluded")?,
    };
    Ok(Arc::new(Plain(base, super::Filter::Sandbox(filter))))
}

impl Filter {
    pub(super) fn apply(&self, base: &Advanced, b: &mut B, s: &SelectorRef, found: &mut Vec<Id>) {
        if let Some(tag) = &self.tag {
            found.retain(|&id| has_tag(b, id, tag));
        }
        // 2B1DB70
        for key in self.buffs.iter().filter(|k| !k.is_empty()) {
            found.retain(|&id| {
                b.enabled_buffs(id, key, By::Anyone).next().is_some() != self.exclude
            });
        }
        let selector = b.selector(s);
        let owner = b.selector_owner(selector);
        match self.kind {
            0 => {
                let most = selector.given.most;
                found.retain(|&id| !Sandbox::pack_full(b, id));
                if let Some(owner) = owner {
                    b.rank(found, base.sort, &owner, most);
                } else {
                    found.clear();
                }
            }
            1 => {
                if let Some(a) = selector.ability.clone() {
                    for i in (0..found.len()).rev() {
                        if !trace::TraceTarget::can_trace(b, &a, found[i]) {
                            found.remove(i);
                        }
                    }
                }
                base.post_filter(b, s, found);
            }
            2 => {
                let Some(id) = owner.and_then(|o| o.id) else {
                    found.clear();
                    return;
                };
                let center = b.grid(id);
                let motion = if b.is_enemy(id) {
                    b.enemy(id).motion()
                } else {
                    b.character(id).motion
                };
                let route = b.trace_route(center, motion, false);
                found.retain(|&id| b.route_leads(&route, b.grid(id)));
                let distance = |&id: &Id| {
                    let g = b.grid(id);
                    (g.row - center.row).abs() + (g.col - center.col).abs()
                };
                if let Some(min) = found.iter().map(distance).min() {
                    found.retain(|id| distance(id) == min);
                }
                let n = found.len();
                b.random_imp().shuffle(found, n);
            }
            3 => {
                if let Some(id) = owner
                    .and_then(|o| o.id)
                    .filter(|&id| b.is_enemy(id) && b.uses_trace_cursor(id))
                {
                    let target = trace::current(b, id);
                    found.retain(|&id| Some(id) == target);
                }
            }
            _ => unreachable!(),
        }
    }
}
