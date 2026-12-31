//! Geometry-independent part of a Telegram rich table. The original text
//! remains selectable and copyable, with the original UTF-16 entity offsets.
use super::offsets::Utf16Range;
use serde::{Deserialize, Serialize};
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Table {
    pub range: Utf16Range,
    pub caption: Utf16Range,
    pub bordered: bool,
    pub striped: bool,
    pub compact: bool,
    pub rows: Vec<Vec<Cell>>,
}
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Align {
    #[default]
    Start,
    Center,
    End,
}
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Cell {
    pub range: Utf16Range,
    pub header: bool,
    pub horizontal: Align,
    pub vertical: Align,
    pub colspan: u16,
    pub rowspan: u16,
}
