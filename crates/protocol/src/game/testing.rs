//! 包的例子，给测试用：每种包至少一个，拿来做编码往返和坏数据检查。

use std::any::Any;
use std::fmt::Debug;
use std::sync::Arc;

use crate::info::{AnyPacket, PacketFlow, Received};

/// 一个包的例子。
#[derive(Clone)]
pub struct Sample {
    pub flow: PacketFlow,
    pub packet: AnyPacket,
    /// 给失败信息用。
    pub debug: String,
    same: Arc<dyn Fn(&Received) -> bool + Send + Sync>,
}

impl Sample {
    fn new<T: Any + Send + Sync + PartialEq + Debug>(flow: PacketFlow, packet: T) -> Sample {
        let packet = Arc::new(packet);
        let p = packet.clone();
        Sample { flow, debug: format!("{packet:?}"), packet, same: Arc::new(move |r| r.get::<T>() == Some(&*p)) }
    }

    /// 解出来的和这个例子是不是同一种包、内容一样。
    pub fn same(&self, received: &Received) -> bool {
        (self.same)(received)
    }
}

/// 发给客户端的包的例子。
pub fn s2c<T: Any + Send + Sync + PartialEq + Debug>(packet: T) -> Sample {
    Sample::new(PacketFlow::Clientbound, packet)
}

/// 发给服务端的包的例子。
pub fn c2s<T: Any + Send + Sync + PartialEq + Debug>(packet: T) -> Sample {
    Sample::new(PacketFlow::Serverbound, packet)
}
