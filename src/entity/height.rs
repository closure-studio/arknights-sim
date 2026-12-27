//! Enemy.HeightController (cs 477809): how high an enemy is. As in the original each height here is a z, which
//! is less the higher it is.
use crate::math::{EPS, round4};

/// DELTA_OFFSET 2BA22F4.
const STEP: f32 = 0.1;

#[derive(Clone)]
pub(crate) struct Height {
    /// m_targetHeight, and m_levitateHeight while it is in the air.
    pub target: f32,
    pub levitate: f32,
    /// m_curHeight.
    current: f32,
    /// m_changeHeightImmediately.
    pub at_once: bool,
    /// m_lastRootTileHeight.
    root: f32,
    /// m_initSpineLikeHeight.
    ready: bool,
    /// Where extraSpineControl is below its parent.
    pub spine: [f32; 3],
}

/// What changes the height in one update.
#[derive(Clone, Copy)]
pub(crate) struct Heights {
    /// Of its own level: GroundBoundController.GetBaseHeight 2BB00B4.
    pub base: f32,
    /// How far its tile has moved, if that counts for it now.
    pub root: f32,
    /// How far it has moved.
    pub moved: f32,
    /// How high it is, and `_height`.
    pub now: f32,
    pub own: f32,
    /// `_spineLikeHeightUpdateRatio`, if it has the switch.
    pub ratio: Option<f32>,
    pub flies: bool,
    pub bound: bool,
}

impl Height {
    pub fn offset(&mut self, target: f32, root: Option<f32>) {
        self.target = target;
        if let Some(root) = root {
            self.current = target;
            self.root = root;
        }
    }
    /// OnInit 2BA15B0.
    pub fn new(own: f32, spine: bool) -> Self {
        Self {
            target: -own,
            levitate: 0.,
            current: 0.,
            at_once: spine,
            root: 0.,
            ready: false,
            spine: [0.; 3],
        }
    }

    /// OnTick 2BA1B98. Returns the height that it takes, if it takes one.
    pub fn tick(&mut self, by: &Heights) -> Option<f32> {
        if let Some(ratio) = by.ratio {
            self.control_spine(by, ratio);
        }
        // _UpdateHeight 2BA201C.
        let to = by.base - by.root;
        let now = -by.now;
        let mut changes = self.root != by.moved || (now - to).abs() > EPS;
        if (by.ratio.is_some() || by.bound) && !self.ready {
            self.ready = true;
            changes = true;
        }
        if !changes {
            self.at_once = false;
        } else if self.at_once || (now - to).abs() <= STEP {
            self.at_once = false;
            self.current = to;
        } else {
            self.current = now + if now < to { STEP } else { -STEP };
        }
        self.root = by.moved;
        changes.then_some(-self.current)
    }

    /// _UpdateSpineHeightControl 2BA1CF0: its graphic leans, so what flies moves along with that.
    fn control_spine(&mut self, by: &Heights, ratio: f32) {
        // 26AF768: 330° about x.
        let (sin, cos) = 330_f32.to_radians().sin_cos();
        let to = if by.flies {
            let part = by.moved * ratio;
            let high = by.own - part;
            [0., cos * high, (sin * high - part) - self.current].map(round4)
        } else {
            [0.; 3]
        };
        let away = [0, 1, 2].map(|i| self.spine[i] - to[i]);
        // 9ED1CB0.
        if away.map(|v| v * v).iter().sum::<f32>() < 9.999_999e-11 {
            return;
        }
        self.spine = match self.at_once {
            true => to,
            false => [0, 1, 2].map(|i| (to[i] - self.spine[i]) * STEP + self.spine[i]),
        };
    }
}
