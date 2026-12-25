//! Generates the same square of world every time, one stage after another on one thread, and reports how long each
//! stage takes per chunk and a hash of the result. Two builds that print the same hash generate the same world.
//!
//! ```bash
//! cargo run --release -p pumpkin-world --example stages -- 12
//! ```
#![allow(
    clippy::print_stdout,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic
)]

use std::{
    collections::HashMap,
    hash::{Hash, Hasher},
    time::{Duration, Instant},
};

use pumpkin_config::lighting::LightingEngineConfig;
use pumpkin_data::{Block, BlockState, BlockStateId, Mirror, Rotation, dimension::Dimension};
use pumpkin_util::{math::position::BlockPos, world_seed::Seed};
use pumpkin_world::{
    ProtoChunk,
    chunk_system::{Cache, Chunk, StagedChunkEnum},
    generation::{generator::WorldGenerator, get_world_gen, proto_chunk::GenerationCache},
    world::{BlockAccessor, WorldPortalExt},
};
use rustc_hash::FxHasher;

struct Registry;

impl WorldPortalExt for Registry {
    fn can_place_at(
        &self,
        _block: &Block,
        _state: &BlockState,
        _block_accessor: &dyn BlockAccessor,
        _block_pos: &BlockPos,
    ) -> bool {
        true
    }

    fn mirror(&self, block: &Block, state_id: BlockStateId, mirror: Mirror) -> &'static BlockState {
        block.mirror(state_id, mirror)
    }

    fn rotate(
        &self,
        block: &Block,
        state_id: BlockStateId,
        rotation: Rotation,
    ) -> &'static BlockState {
        block.rotate(state_id, rotation)
    }

    fn spawn_mobs_for_chunk_generation(
        &self,
        _cache: &mut dyn GenerationCache,
        _biome: &'static pumpkin_data::chunk::Biome,
        _chunk_x: i32,
        _chunk_z: i32,
    ) {
    }
}

/// Each stage with how far past the finished square it is needed.
const STAGES: [(StagedChunkEnum, i32); 10] = [
    (StagedChunkEnum::Biomes, 4),
    (StagedChunkEnum::StructureStart, 3),
    (StagedChunkEnum::StructureReferences, 3),
    (StagedChunkEnum::Noise, 3),
    (StagedChunkEnum::Surface, 3),
    (StagedChunkEnum::Carvers, 3),
    (StagedChunkEnum::Features, 2),
    (StagedChunkEnum::Lighting, 1),
    (StagedChunkEnum::Spawn, 0),
    (StagedChunkEnum::Full, 0),
];

fn generate(
    generator: &WorldGenerator,
    corner: (i32, i32),
    side: i32,
    spent: &mut [(Duration, u32)],
) -> u64 {
    let mut chunks: HashMap<(i32, i32), Chunk> = HashMap::new();
    let square = |margin: i32| {
        let (x, z) = corner;
        (x - margin..x + side + margin)
            .flat_map(move |x| (z - margin..z + side + margin).map(move |z| (x, z)))
    };
    // One more ring, so that every chunk has eight neighbours to hand over.
    for (x, z) in square(5) {
        let chunk = Box::new(ProtoChunk::new(x, z, generator));
        chunks.insert((x, z), Chunk::Proto(chunk));
    }
    for (&(stage, margin), (time, count)) in STAGES.iter().zip(spent) {
        for (x, z) in square(margin) {
            let around =
                move || (-1..=1).flat_map(move |dx| (-1..=1).map(move |dz| (x + dx, z + dz)));
            let mut cache = Cache::new(x - 1, z - 1, 3);
            cache
                .chunks
                .extend(around().map(|pos| chunks.remove(&pos).expect("neighbour")));
            let start = Instant::now();
            cache.advance(stage, generator, &Registry, &LightingEngineConfig::Default);
            *time += start.elapsed();
            *count += 1;
            chunks.extend(around().zip(cache.chunks.drain(..)));
        }
    }

    let mut hash = FxHasher::default();
    for pos in square(0) {
        let Some(Chunk::Level(chunk)) = chunks.get(&pos) else {
            panic!("{pos:?} is not finished");
        };
        let bottom = chunk.section.min_y;
        for y in bottom..bottom + chunk.section.count as i32 * 16 {
            for z in 0..16 {
                for x in 0..16 {
                    let state = chunk.section.get_block_absolute_y(x, y, z);
                    state.map(BlockStateId::as_u16).hash(&mut hash);
                }
            }
        }
        let light = chunk.light_engine.lock().unwrap();
        for section in light.sky_light.iter().chain(&light.block_light) {
            for y in 0..16 {
                for z in 0..16 {
                    for x in 0..16 {
                        section.get(x, y, z).hash(&mut hash);
                    }
                }
            }
        }
    }
    hash.finish()
}

fn main() {
    let side = std::env::args().nth(1).map_or(12, |side| {
        side.parse().expect("side of the square, in chunks")
    });
    for (name, dimension) in [
        ("overworld", Dimension::OVERWORLD),
        ("nether", Dimension::THE_NETHER),
        ("end", Dimension::THE_END),
    ] {
        let generator = get_world_gen(
            Seed(20_261_225),
            dimension,
            false,
            Vec::new(),
            String::new(),
        );
        let mut spent = [(Duration::ZERO, 0); STAGES.len()];
        // Near the spawn, and far enough to meet other biomes.
        let hashes = [(-side / 2, -side / 2), (3_000, -7_000)]
            .map(|corner| generate(&generator, corner, side, &mut spent));
        println!("{name}: {:016x} {:016x}", hashes[0], hashes[1]);
        let mut whole = 0.0;
        for ((stage, _), (time, count)) in STAGES.iter().zip(&spent) {
            let each = time.as_secs_f64() * 1000.0 / f64::from(*count);
            whole += each;
            println!("  {:<20} {each:7.3} ms", format!("{stage:?}"));
        }
        println!("  {:<20} {whole:7.3} ms", "one chunk, all stages");
    }
}
