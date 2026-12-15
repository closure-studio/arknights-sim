//! Numeric modifiers in buff_table attributes, before stacking or application.
#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Modifier {
    pub attribute_type: i32,
    pub formula_item: i32,
    pub value: f64,
    pub load_from_blackboard: bool,
}
