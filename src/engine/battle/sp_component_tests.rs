use super::node_tests::{act, run};
use super::skill_component_tests::charged;
use super::*;
use crate::engine::{Blackboard, BlackboardValue as Value};
use crate::entity::Recovery;
use crate::stage::{SpData, SpSource};
use serde_json::json;

// 27C67AC stops the clock only at exact capacity; 99E98D4 allows a smaller shortfall at cast time.

// 27C61E8 reuses elapsed time on a full update; a cost-only update leaves the clock alone.

// 2A72778 and 2A65A90 carry distinct bits through the cost write itself.
