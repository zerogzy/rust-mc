//! 世界里发生的事：时间、天气和游戏事件、声音、粒子、爆炸。

use std::collections::BTreeMap;

use net::Bytes;
use world::id::Identifier;

use super::testing::{Sample, s2c};
use super::types::*;
use super::{AddGamePacket, GamePacket};
use crate::buf::CodecError;
use crate::codec::{StreamCodec, of};
use crate::info::{PacketChannel, PacketSpec, ProtocolInfoBuilder};

const WORLD: PacketSpec = PacketSpec::on(PacketChannel::World);

/// 照 `ClockNetworkState`：一个世界时钟走到哪了、走多快。
#[derive(Clone, Debug, PartialEq)]
pub struct ClockNetworkState {
    pub total_ticks: i64,
    pub partial_tick: f32,
    pub rate: f32,
}

pub const CLOCK_NETWORK_STATE: ClockNetworkStateCodec = ClockNetworkStateCodec;

#[derive(Clone, Copy, Debug)]
pub struct ClockNetworkStateCodec;

impl StreamCodec for ClockNetworkStateCodec {
    type Value = ClockNetworkState;

    fn encode(&self, o: &mut crate::buf::FriendlyByteBuf, v: &ClockNetworkState) -> Result<(), CodecError> {
        o.write_var_long(v.total_ticks);
        o.write_float(v.partial_tick);
        o.write_float(v.rate);
        Ok(())
    }

    fn decode(&self, i: &mut crate::buf::ByteReader) -> Result<ClockNetworkState, CodecError> {
        Ok(ClockNetworkState { total_ticks: i.read_var_long()?, partial_tick: i.read_float()?, rate: i.read_float()? })
    }
}

/// 世界时间和各个时钟的状态。照 26.3 的 `ClientboundSetTimePacket`：没有 `dayTime`，换成了一张时钟表。
#[derive(Clone, Debug, PartialEq)]
pub struct ClientboundSetTime {
    pub game_time: i64,
    /// 键是 `world_clock` 注册表里的编号。线上按编号从小到大写，同一份内容只有一种写法。
    pub clock_updates: BTreeMap<u32, ClockNetworkState>,
}

impl ClientboundSetTime {
    /// 一次最多带多少个时钟。原版没有上限，这里取够用的整数。
    pub const MAX_CLOCKS: usize = 64;
}

impl GamePacket for ClientboundSetTime {
    const ID: &'static str = "minecraft:set_time";

    fn codec() -> impl StreamCodec<Value = Self> {
        of(
            |o, v: &Self| {
                if v.clock_updates.len() > Self::MAX_CLOCKS {
                    return Err(CodecError(format!("{} 个时钟超过上限 {}", v.clock_updates.len(), Self::MAX_CLOCKS)));
                }
                o.write_long(v.game_time);
                o.write_count(v.clock_updates.len())?;
                for (clock, state) in &v.clock_updates {
                    VAR_U32.encode(o, clock)?;
                    CLOCK_NETWORK_STATE.encode(o, state)?;
                }
                Ok(())
            },
            |i| {
                let game_time = i.read_long()?;
                let n = i.read_count_max(Self::MAX_CLOCKS)?;
                let mut clock_updates = BTreeMap::new();
                let mut last = None;
                for _ in 0..n {
                    let clock = VAR_U32.decode(i)?;
                    // 重复的和次序乱的都不收：不然解出来再编回去和原来的字节不一样。
                    if last.is_some_and(|l| clock <= l) {
                        return Err(CodecError(format!("时钟 {clock} 重复或者次序不对")));
                    }
                    last = Some(clock);
                    clock_updates.insert(clock, CLOCK_NETWORK_STATE.decode(i)?);
                }
                Ok(ClientboundSetTime { game_time, clock_updates })
            },
        )
    }

    fn size_hint(&self) -> usize {
        16 + self.clock_updates.len() * 24
    }
}

wire_enum! {
    /// 照 `ClientboundGameEventPacket.Type`，名字和编号照原版的常量。
    GameEventType / GameEventTypeCodec {
        NoRespawnBlockAvailable,
        StartRaining,
        StopRaining,
        ChangeGameMode,
        WinGame,
        DemoEvent,
        PlayArrowHitSound,
        RainLevelChange,
        ThunderLevelChange,
        PufferFishSting,
        GuardianElderEffect,
        ImmediateRespawn,
        LimitedCrafting,
        LevelChunksLoadStart,
    }
}

game_packet! {
    /// 游戏事件：下雨、换游戏模式、通关等。`param` 的意思看 `event`。
    "minecraft:game_event" ClientboundGameEvent {
        event: GameEventType = GameEventTypeCodec,
        param: f32 = FLOAT,
    }
}

impl ClientboundGameEvent {
    // `DemoEvent` 的 `param`，照原版。
    pub const DEMO_PARAM_INTRO: i32 = 0;
    pub const DEMO_PARAM_HINT_1: i32 = 101;
    pub const DEMO_PARAM_HINT_2: i32 = 102;
    pub const DEMO_PARAM_HINT_3: i32 = 103;
    pub const DEMO_PARAM_HINT_4: i32 = 104;
}

game_packet! {
    /// 在一个位置放一个声音。
    "minecraft:sound" ClientboundSound {
        sound: SoundHolder = SOUND_HOLDER,
        source: SoundSource = SOUND_SOURCE,
        /// 原版是三个乘了 8 的 int，这里不压。
        pos: Vec3 = VEC3,
        volume: f32 = FLOAT,
        pitch: f32 = FLOAT,
        seed: i64 = LONG,
    }
}

/// 一种粒子自己的参数最多多少字节（颜色、方块状态、物品这类）。
pub const MAX_PARTICLE_OPTIONS: usize = 4096;

/// 粒子的参数：怎么编由用它的一侧按粒子类型定。
pub fn particle_options() -> impl StreamCodec<Value = Bytes> {
    bytes(MAX_PARTICLE_OPTIONS)
}

wire_enum! {
    /// 照 `ClientboundLevelParticlesPacket.RandomizationType`。原版越界当成第 0 项，这里是错误。
    RandomizationType / RandomizationTypeCodec { Default, Alternative, AlternativeWithSpeed }
}

impl RandomizationType {
    pub fn is_alternative(self) -> bool {
        self != RandomizationType::Default
    }
}

game_packet! {
    /// 在一个位置放一批粒子。
    "minecraft:level_particles" ClientboundLevelParticles {
        /// 哪种粒子。原版的 `ParticleOptions` 拆成这个和 `options`；原版写 `particle_type` 注册表里的编号，
        /// 我们两端没有同步过这张表，写名字（openspec 变更 net-effects D3）。
        particle: Identifier = IDENTIFIER,
        options: Bytes = particle_options(),
        override_limiter: bool = BOOL,
        always_show: bool = BOOL,
        pos: Vec3 = VEC3,
        x_dist: f32 = FLOAT,
        y_dist: f32 = FLOAT,
        z_dist: f32 = FLOAT,
        x_max_speed: f32 = FLOAT,
        y_max_speed: f32 = FLOAT,
        z_max_speed: f32 = FLOAT,
        count: i32 = VAR_INT,
        randomization_type: RandomizationType = RandomizationTypeCodec,
    }
    size(p) { 64 + p.options.len() }
}

game_packet! {
    /// 世界事件（开门声、唱片、方块破坏的粒子等），编号照 `LevelEvent`。
    "minecraft:level_event" ClientboundLevelEvent {
        ty: i32 = INT,
        pos: BlockPos = BLOCK_POS,
        data: i32 = INT,
        global_event: bool = BOOL,
    }
}

/// 照 `ExplosionParticleInfo`：爆炸炸开的方块上冒的一种粒子。
#[derive(Clone, Debug, PartialEq)]
pub struct ExplosionParticleInfo {
    /// 哪种粒子，同 [`ClientboundLevelParticles::particle`]。
    pub particle: Identifier,
    pub options: Bytes,
    pub scaling: f32,
    pub speed: f32,
}

/// 照 `Weighted`：一个值和它的权重。权重不能是负的。
#[derive(Clone, Debug, PartialEq)]
pub struct Weighted<T> {
    pub value: T,
    pub weight: i32,
}

/// 爆炸的方块粒子表最多多少项。原版没有上限，这里取够用的整数。
pub const MAX_EXPLOSION_BLOCK_PARTICLES: usize = 64;

fn weight(w: i32) -> Result<i32, CodecError> {
    if w < 0 { Err(CodecError(format!("权重是负的：{w}"))) } else { Ok(w) }
}

/// 照 `WeightedList.streamCodec(ExplosionParticleInfo.STREAM_CODEC)`：个数，每项是值再加权重。
fn block_particles() -> impl StreamCodec<Value = Vec<Weighted<ExplosionParticleInfo>>> {
    let entry = of(
        |o, v: &Weighted<ExplosionParticleInfo>| {
            o.write_identifier(v.value.particle)?;
            particle_options().encode(o, &v.value.options)?;
            o.write_float(v.value.scaling);
            o.write_float(v.value.speed);
            o.write_var_int(weight(v.weight)?);
            Ok(())
        },
        |i| {
            let value = ExplosionParticleInfo {
                particle: i.read_identifier()?,
                options: particle_options().decode(i)?,
                scaling: i.read_float()?,
                speed: i.read_float()?,
            };
            Ok(Weighted { value, weight: weight(i.read_var_int()?)? })
        },
    );
    list_max(entry, MAX_EXPLOSION_BLOCK_PARTICLES)
}

game_packet! {
    /// 一次爆炸：客户端放声音和粒子，被炸到的玩家加上击退。
    "minecraft:explode" ClientboundExplode {
        center: Vec3 = VEC3,
        radius: f32 = FLOAT,
        block_count: i32 = INT,
        player_knockback: Option<Vec3> = optional(VEC3),
        /// 哪种粒子，同 [`ClientboundLevelParticles::particle`]。原版的 `ParticleOptions` 拆成这个和下一个字段。
        explosion_particle: Identifier = IDENTIFIER,
        explosion_particle_options: Bytes = particle_options(),
        explosion_sound: SoundHolder = SOUND_HOLDER,
        block_particles: Vec<Weighted<ExplosionParticleInfo>> = block_particles(),
        play_sound: bool = BOOL,
    }
    size(p) {
        96 + p.explosion_particle_options.len()
            + p.block_particles.iter().map(|w| 16 + w.value.options.len()).sum::<usize>()
    }
}

pub(super) fn clientbound(b: ProtocolInfoBuilder) -> ProtocolInfoBuilder {
    b.add::<ClientboundSetTime>(WORLD)
        .add::<ClientboundGameEvent>(WORLD)
        .add::<ClientboundSound>(WORLD)
        .add::<ClientboundLevelParticles>(WORLD)
        .add::<ClientboundLevelEvent>(WORLD)
        .add::<ClientboundExplode>(WORLD)
}

pub(super) fn serverbound(b: ProtocolInfoBuilder) -> ProtocolInfoBuilder {
    b
}

pub(super) fn samples() -> Vec<Sample> {
    let id = |s: &str| Identifier::parse(s).expect("写死的名字");
    vec![
        s2c(ClientboundSetTime {
            game_time: i64::MAX,
            clock_updates: BTreeMap::from([
                (0, ClockNetworkState { total_ticks: 24_000 * 365, partial_tick: 0.5, rate: 1.0 }),
                (u32::MAX, ClockNetworkState { total_ticks: i64::MIN, partial_tick: 0.0, rate: -2.5 }),
            ]),
        }),
        s2c(ClientboundSetTime { game_time: -1, clock_updates: BTreeMap::new() }),
        s2c(ClientboundGameEvent { event: GameEventType::NoRespawnBlockAvailable, param: 0.0 }),
        s2c(ClientboundGameEvent {
            event: GameEventType::LevelChunksLoadStart,
            param: ClientboundGameEvent::DEMO_PARAM_HINT_4 as f32,
        }),
        s2c(ClientboundSound {
            sound: SoundHolder::Reference(1234),
            source: SoundSource::Ui,
            pos: [-30_000_000.125, -64.0, 29_999_999.875],
            volume: 1.0,
            pitch: 0.5,
            seed: i64::MIN,
        }),
        s2c(ClientboundSound {
            sound: SoundHolder::Direct { location: id("minecraft:block.stone.break"), fixed_range: Some(48.0) },
            source: SoundSource::Master,
            pos: [0.0; 3],
            volume: 10_000.0,
            pitch: 1.0,
            seed: 0,
        }),
        s2c(ClientboundLevelParticles {
            particle: id("minecraft:block"),
            options: Bytes::from_static(b"\x00\xff\x80stone"),
            override_limiter: true,
            always_show: false,
            pos: [-0.5, 319.99, 1e7],
            x_dist: 0.25,
            y_dist: -1.0,
            z_dist: f32::MAX,
            x_max_speed: 0.0,
            y_max_speed: 0.1,
            z_max_speed: -0.1,
            count: i32::MAX,
            randomization_type: RandomizationType::AlternativeWithSpeed,
        }),
        s2c(ClientboundLevelParticles {
            particle: id("rust_mc:happy"),
            options: Bytes::new(),
            override_limiter: false,
            always_show: true,
            pos: [0.0; 3],
            x_dist: 0.0,
            y_dist: 0.0,
            z_dist: 0.0,
            x_max_speed: 0.0,
            y_max_speed: 0.0,
            z_max_speed: 0.0,
            count: 0,
            randomization_type: RandomizationType::Default,
        }),
        s2c(ClientboundLevelEvent { ty: 2001, pos: [-33_554_432, -2048, 33_554_431], data: i32::MIN, global_event: false }),
        s2c(ClientboundLevelEvent { ty: 1023, pos: [0, 2047, 0], data: 0, global_event: true }),
        s2c(ClientboundExplode {
            center: [-8.5, 70.0, 1024.25],
            radius: 4.0,
            block_count: 37,
            player_knockback: Some([0.5, -1.25, 0.0]),
            explosion_particle: id("minecraft:explosion_emitter"),
            explosion_particle_options: Bytes::from_static(b"\x01\x02"),
            explosion_sound: SoundHolder::Reference(600),
            block_particles: vec![
                Weighted {
                    value: ExplosionParticleInfo { particle: id("minecraft:poof"),options: Bytes::new(), scaling: 0.5, speed: 1.0 },
                    weight: 0,
                },
                Weighted {
                    value: ExplosionParticleInfo {
                        particle: id("minecraft:smoke"),
                        options: Bytes::from(vec![7; MAX_PARTICLE_OPTIONS]),
                        scaling: 1.0,
                        speed: 0.5,
                    },
                    weight: i32::MAX,
                },
            ],
            play_sound: true,
        }),
        s2c(ClientboundExplode {
            center: [0.0; 3],
            radius: 0.0,
            block_count: 0,
            player_knockback: None,
            explosion_particle: id("minecraft:explosion"),
            explosion_particle_options: Bytes::new(),
            explosion_sound: SoundHolder::Reference(0),
            block_particles: vec![],
            play_sound: false,
        }),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buf::{ByteReader, FriendlyByteBuf};

    fn encode<P: GamePacket>(p: &P) -> Result<Vec<u8>, CodecError> {
        let mut out = FriendlyByteBuf::new();
        P::codec().encode(&mut out, p)?;
        Ok(out.into_vec())
    }

    fn clock(total_ticks: i64) -> ClockNetworkState {
        ClockNetworkState { total_ticks, partial_tick: 0.0, rate: 1.0 }
    }

    #[test]
    fn set_time_writes_clocks_in_id_order() {
        let p = ClientboundSetTime { game_time: 5, clock_updates: BTreeMap::from([(9, clock(2)), (1, clock(3))]) };
        let bytes = encode(&p).unwrap();
        // 8 字节时间、个数 2，然后先是编号 1。
        assert_eq!(&bytes[8..10], &[2, 1]);
        assert_eq!(ClientboundSetTime::codec().decode(&mut ByteReader::new(&bytes)).unwrap(), p);
    }

    #[test]
    fn set_time_rejects_repeated_and_unordered_clocks() {
        for ids in [[4u32, 4], [4, 3]] {
            let mut out = FriendlyByteBuf::new();
            out.write_long(0);
            out.write_count(2).unwrap();
            for id in ids {
                VAR_U32.encode(&mut out, &id).unwrap();
                CLOCK_NETWORK_STATE.encode(&mut out, &clock(1)).unwrap();
            }
            let bytes = out.into_vec();
            assert!(ClientboundSetTime::codec().decode(&mut ByteReader::new(&bytes)).is_err(), "{ids:?}");
        }
    }

    #[test]
    fn set_time_rejects_too_many_clocks() {
        let clocks = (0..=ClientboundSetTime::MAX_CLOCKS as u32).map(|i| (i, clock(0))).collect();
        assert!(encode(&ClientboundSetTime { game_time: 0, clock_updates: clocks }).is_err());
    }

    #[test]
    fn game_event_ids_match_vanilla() {
        assert_eq!(GameEventType::ALL.len(), 14);
        assert_eq!(GameEventType::ChangeGameMode as i32, 3);
        assert_eq!(GameEventType::LevelChunksLoadStart as i32, 13);
    }

    #[test]
    fn explode_rejects_negative_weight_and_long_options() {
        let base = |weight, len| ClientboundExplode {
            center: [0.0; 3],
            radius: 1.0,
            block_count: 0,
            player_knockback: None,
            explosion_particle: Identifier::parse("minecraft:explosion").unwrap(),
            explosion_particle_options: Bytes::new(),
            explosion_sound: SoundHolder::Reference(0),
            block_particles: vec![Weighted {
                value: ExplosionParticleInfo { particle: Identifier::parse("minecraft:poof").unwrap(),options: Bytes::from(vec![0; len]), scaling: 1.0, speed: 1.0 },
                weight,
            }],
            play_sound: true,
        };
        assert!(encode(&base(0, MAX_PARTICLE_OPTIONS)).is_ok());
        assert!(encode(&base(-1, 0)).is_err());
        assert!(encode(&base(0, MAX_PARTICLE_OPTIONS + 1)).is_err());

        // 线上的负权重也不收：权重是最后一个字段前的 VarInt，包的最后一个字节是 play_sound。
        let mut bytes = encode(&base(1, 0)).unwrap();
        let at = bytes.len() - 2;
        assert_eq!(bytes[at], 1);
        bytes.splice(at..=at, [0xff, 0xff, 0xff, 0xff, 0x0f]);
        assert!(ClientboundExplode::codec().decode(&mut ByteReader::new(&bytes)).is_err());
    }
}
