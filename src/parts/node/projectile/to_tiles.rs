use super::*;

/// EmitProjectileToTileUseSelector 3281B5C: one projectile to each tile that the selector of an ability finds.
#[derive(Debug)]
struct ToTiles {
    source: ActionTargetType,
    /// Who has the ability, and from whose root tile the projectiles start.
    from: ActionTargetType,
    ability: String,
    key: Option<String>,
    event: ProjectileEvent,
    actions: ActionList,
    additive: bool,
    board: bool,
}
pub(in crate::parts) fn read(
    n: &mut Object<'_>,
    site: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let events = ProjectileEvent::ALL.map(|event| (event.name(), event));
    let rule = Data("require an event of a projectile");
    Ok(Box::new(ToTiles {
        source: target(n, "_sourceType")?,
        from: target(n, "_spawnSourceType")?,
        ability: optional_key(n, "_abilityName")?.unwrap_or_default(),
        key: key(n, site, false)?,
        event: one_of(n, "_ev", &events, rule)?,
        actions: list(n.get("_actions")?, &mut site.nested(false))?,
        additive: !n.bool("_overwriteActions")?,
        board: n.bool("_assignBlackboardToProjectile")?,
    }))
}
impl ActionNode for ToTiles {
    fn allowed_source(&self) -> SourceType {
        BUFF
    }
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        by: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let Some(own) = ability(b, by, s, false) else {
            return false;
        };
        let (Some(source), Some(from)) = (
            b.action_target(s, self.source),
            b.action_target(s, self.from),
        ) else {
            return false;
        };
        let Some(data) = data(b, board, self.key.as_ref()) else {
            return false;
        };
        let name = b
            .board(board)
            .text(super::super::ABILITY)
            .unwrap_or(&self.ability);
        let found = (!name.is_empty())
            .then(|| b.named_ability(from, name))
            .flatten();
        let Some(selector) = found.and_then(|a| b.ability_selector(&a)) else {
            return false;
        };
        let Some(start) = b.root_tile(from) else {
            return false;
        };
        let [x, y, _] = b.root_position(from);
        let tiles = b.find_tiles_at(&selector, (x, y));
        // 3281EF4.
        if tiles.is_empty() {
            return false;
        }
        for tile in tiles {
            let Some(shot) = b.launch(Launch {
                data: &data,
                from: Origin::Unit(source, own.clone()),
                start: Aim::Tile(start),
                target: Aim::Tile(tile),
            }) else {
                continue;
            };
            if let Some(board) = board.filter(|_| self.board) {
                b.register_board(shot, board, true);
            }
            b.register_actions(shot, self.event, &self.actions, self.additive, false);
        }
        true
    }
}
