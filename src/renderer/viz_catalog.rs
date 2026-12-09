//! Visualization catalog: the `Viz` enum, label tables, and metadata types.

use enum_dispatch::enum_dispatch;

use super::{
    BlackHole,
    BeatBars,
    CrtPhosphor,
    DancingSkeletons,
    FractalTree,
    FreqMandala,
    GravityFlames,
    Kaleidoscope,
    LavaBlobs,
    ParticleNebula,
    PsychedelicSpiral,
    ShufflingSkeletons,
    SolarBeat,
    SpectroRoad,
    SpiralTunnel,
    Squares,
    StrobeGrid,
    TeslaCoil,
};

/// Visualization info for debug display / scripts
#[derive(Clone, Debug)]
pub struct VizInfo {
    pub primary_name: String,
    pub overlay_names: Vec<String>,
}

/// Labels for categorizing visualizations that can be layered together
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum VisLabel {
    Organic,
    Geometric,
    Cartoon,
    Glitchy,
    Intense,
    Retro,
}

/// Labels for each visualization (indexed same as visualizations vec)
pub const VIZ_LABELS: &[&[VisLabel]] = &[
    &[VisLabel::Geometric, VisLabel::Intense], // 0: SolarBeat
    &[VisLabel::Geometric, VisLabel::Retro],   // 1: SpectroRoad
    &[VisLabel::Geometric],                    // 2: Squares
    &[VisLabel::Glitchy, VisLabel::Intense],   // 3: TeslaCoil
    &[VisLabel::Geometric],                    // 4: Kaleidoscope
    &[VisLabel::Organic],                      // 5: LavaBlobs
    &[VisLabel::Geometric, VisLabel::Retro],   // 6: BeatBars
    &[VisLabel::Retro, VisLabel::Glitchy],     // 7: CrtPhosphor
    &[VisLabel::Organic, VisLabel::Intense],   // 8: BlackHole
    &[VisLabel::Organic, VisLabel::Intense],   // 9: GravityFlames
    &[VisLabel::Organic],                      // 10: FractalTree
    &[VisLabel::Cartoon],                      // 11: DancingSkeletons
    &[VisLabel::Cartoon],                      // 12: ShufflingSkeletons
    &[VisLabel::Organic, VisLabel::Intense],   // 13: PsychedelicSpiral
    &[VisLabel::Geometric, VisLabel::Intense], // 14: SpiralTunnel
    &[VisLabel::Organic],                      // 15: ParticleNebula
    &[VisLabel::Geometric],                    // 16: FreqMandala
    &[VisLabel::Glitchy, VisLabel::Intense],   // 17: StrobeGrid
];

pub const ALL_LABELS: &[VisLabel] = &[
    VisLabel::Organic,
    VisLabel::Geometric,
    VisLabel::Cartoon,
    VisLabel::Glitchy,
    VisLabel::Intense,
    VisLabel::Retro,
];

/// Generates the Viz enum, constructor, and name lookup
macro_rules! viz_enum {
    ($($name:ident),* $(,)?) => {
        #[enum_dispatch(Visualization)]
        pub enum Viz {
            $($name($name),)*
        }

        /// Names of all visualizations (indexed same as Viz::all())
        pub const VIZ_NAMES: &[&str] = &[$(stringify!($name),)*];

        impl Viz {
            /// Returns a Vec containing one instance of each visualization
            pub fn all() -> Vec<Viz> {
                vec![$(Viz::$name($name::default()),)*]
            }

            /// Get visualization name by index
            pub fn name(idx: usize) -> &'static str {
                VIZ_NAMES.get(idx).copied().unwrap_or("Unknown")
            }
        }
    };
}

viz_enum! {
    SolarBeat,
    SpectroRoad,
    Squares,
    TeslaCoil,
    Kaleidoscope,
    LavaBlobs,
    BeatBars,
    CrtPhosphor,
    BlackHole,
    GravityFlames,
    FractalTree,
    DancingSkeletons,
    ShufflingSkeletons,
    PsychedelicSpiral,
    SpiralTunnel,
    ParticleNebula,
    FreqMandala,
    StrobeGrid,
}
