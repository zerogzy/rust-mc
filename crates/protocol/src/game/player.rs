//! 还没有包。

use super::testing::Sample;
use crate::info::ProtocolInfoBuilder;

pub(super) fn clientbound(b: ProtocolInfoBuilder) -> ProtocolInfoBuilder {
    b
}

pub(super) fn serverbound(b: ProtocolInfoBuilder) -> ProtocolInfoBuilder {
    b
}

pub(super) fn samples() -> Vec<Sample> {
    Vec::new()
}
