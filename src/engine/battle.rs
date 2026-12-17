use super::{Fp, LegacyRandom};

// GlobalConsts.FIXED_DELTA_TIME_FP comes from Time.fixedDeltaTime (2.8.01 RVA 0x99DD50C–0x99DD53C). Runtime value verified on 2.8.01 in docs/CLOCK.md.
const FIXED_DELTA_TIME_FP: Fp = Fp::from_float(f32::from_bits(0x3D08_8880));

/// BattleController clock and random streams used by OnTick (RVA 0x26D921C) and ResetSeed (RVA 0x26D8468).
#[derive(Clone)]
pub struct BattleController {
    fixed_frame_cnt: u32,
    fixed_play_time: Fp,
    fixed_play_time_float: f32,
    delta_play_time_fp: Fp,
    random_imp: LegacyRandom,
    random_trivial: LegacyRandom,
}

impl BattleController {
    /// BattleController.ResetAll (0x26D0B68), RestoreDeltaTimeScale (0x26E4560) and ResetSeed(int) (0x26D8468).
    pub fn new(random_seed: i32) -> Self {
        Self {
            fixed_frame_cnt: 0,
            fixed_play_time: Fp::from(0),
            fixed_play_time_float: 0.0,
            delta_play_time_fp: FIXED_DELTA_TIME_FP,
            random_imp: LegacyRandom::new(random_seed),
            random_trivial: LegacyRandom::new(random_seed),
        }
    }

    /// BattleController.get_fixedFrameCnt (RVA 0x26C8738).
    pub fn fixed_frame_cnt(&self) -> u32 {
        self.fixed_frame_cnt
    }

    /// BattleController.get_fixedPlayTime, deterministic path (RVA 0x26C87C0).
    pub fn fixed_play_time(&self) -> Fp {
        self.fixed_play_time
    }

    /// BattleController.s_fixedPlayTimeFloat (OnTick store at RVA 0x26D93D0).
    pub fn fixed_play_time_float(&self) -> f32 {
        self.fixed_play_time_float
    }

    /// BattleController.get_deltaPlayTimeFP (RVA 0x26CF6E4).
    pub fn delta_play_time_fp(&self) -> Fp {
        self.delta_play_time_fp
    }

    /// BattleController.get_deltaPlayTime (RVA 0x26CF76C).
    pub fn delta_play_time(&self) -> f32 {
        self.delta_play_time_fp.as_float()
    }

    /// BattleController.get_randomImp (RVA 0x26C89BC).
    pub fn random_imp(&mut self) -> &mut LegacyRandom {
        &mut self.random_imp
    }

    /// BattleController.get_randomTrivial (RVA 0x26C8A44).
    pub fn random_trivial(&mut self) -> &mut LegacyRandom {
        &mut self.random_trivial
    }

    /// BattleController.OnTick clock update (RVAs 0x26D9368–0x26D93D0).
    pub(super) fn advance_clock(&mut self) {
        self.fixed_frame_cnt = self.fixed_frame_cnt.wrapping_add(1);
        let delta_fp = self.delta_play_time_fp();
        let delta_float = self.delta_play_time();
        self.fixed_play_time = self.fixed_play_time + delta_fp;
        self.fixed_play_time_float += delta_float;
    }
}
