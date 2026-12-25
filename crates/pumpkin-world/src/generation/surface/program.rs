//! The surface rules of a chunk, without the ones that cannot apply to it.
//!
//! The overworld has hundreds of rules, most of them for one biome, and vanilla walks them for
//! every solid block. Which biomes are around is known before starting, and at a given height
//! many conditions always give the same answer: what is left of the rules for most of the blocks
//! under the ground is one or two, or nothing at all.
use pumpkin_data::{
    BlockState,
    chunk::Biome,
    material_rule::{MaterialCondition, MaterialRule, OreVeinMaterialRule},
};
use pumpkin_util::math::vertical_surface_type::VerticalSurfaceType;

use super::{MaterialRuleContext, rule::BadLandsMaterialRule, test_condition};
use crate::{
    ProtoChunk, chunk_system::generation_cache::SurfaceBiomeNeighborhood,
    generation::noise::router::surface_height_sampler::SurfaceHeightEstimateSampler,
};

enum Step {
    Block(&'static BlockState),
    Badlands,
    OreVein(&'static OreVeinMaterialRule),
    /// The first that gives a block wins.
    Sequence(Box<[Self]>),
    Condition(&'static MaterialCondition, Box<Self>),
}

/// What is left of the rules in one band of heights.
pub struct Program {
    step: Option<Step>,
    /// Whether a condition looks at how much stone there is below the block.
    pub reads_depth_below: bool,
}

impl Program {
    /// Whether no block in the band can change.
    pub const fn is_empty(&self) -> bool {
        self.step.is_none()
    }

    pub fn run(
        &self,
        chunk: &mut ProtoChunk,
        context: &mut MaterialRuleContext,
        height_estimator: &mut SurfaceHeightEstimateSampler,
    ) -> Option<&'static BlockState> {
        run(self.step.as_ref()?, chunk, context, height_estimator)
    }
}

fn run(
    step: &Step,
    chunk: &mut ProtoChunk,
    context: &mut MaterialRuleContext,
    height_estimator: &mut SurfaceHeightEstimateSampler,
) -> Option<&'static BlockState> {
    match step {
        Step::Block(state) => Some(state),
        Step::Badlands => Some(BadLandsMaterialRule::try_apply(context)),
        Step::OreVein(vein) => context.try_apply_ore_vein(vein),
        Step::Sequence(steps) => steps
            .iter()
            .find_map(|step| run(step, chunk, context, height_estimator)),
        Step::Condition(condition, then) => {
            if test_condition(condition, chunk, context, height_estimator) {
                run(then, chunk, context, height_estimator)
            } else {
                None
            }
        }
    }
}

/// Consecutive heights where the conditions that only look at the height do not change.
struct Band {
    /// The lowest height of the band.
    bottom: i32,
    /// Below the preliminary surface, and from it up.
    programs: [Option<Program>; 2],
}

impl Band {
    const fn from(bottom: i32) -> Self {
        Self {
            bottom,
            programs: [None, None],
        }
    }
}

pub struct SurfacePrograms<'a> {
    rule: &'static MaterialRule,
    biomes: &'a SurfaceBiomeNeighborhood,
    min_y: i16,
    height: u16,
    /// From the lowest to the highest.
    bands: Vec<Band>,
    /// Whether any rule asks if the block is above the preliminary surface.
    pub reads_surface: bool,
}

/// What a band settles before looking at any block.
struct Known<'a> {
    biomes: &'a SurfaceBiomeNeighborhood,
    min_y: i16,
    height: u16,
    y: i32,
    above_surface: bool,
}

impl Known<'_> {
    /// The answer of the condition for every block of the band, if they all get the same.
    fn answer(&self, condition: &MaterialCondition) -> Option<bool> {
        match condition {
            MaterialCondition::Biome(biome) => {
                let here = |biome: &&Biome| self.biomes.contains_biome(biome.id);
                if !biome.biome_is.iter().any(here) {
                    Some(false)
                } else if self.biomes.single_biome().is_some() {
                    Some(true)
                } else {
                    None
                }
            }
            MaterialCondition::VerticalGradient(gradient) => {
                let true_at = gradient.true_at_and_below.get_y(self.min_y, self.height);
                let false_at = gradient.false_at_and_above.get_y(self.min_y, self.height);
                if self.y <= true_at {
                    Some(true)
                } else if self.y >= false_at {
                    Some(false)
                } else {
                    None
                }
            }
            MaterialCondition::YAbove(above)
                if above.surface_depth_multiplier == 0 && !above.add_stone_depth =>
            {
                Some(self.y >= above.anchor.get_y(self.min_y, self.height))
            }
            MaterialCondition::AbovePreliminarySurface(_) => Some(self.above_surface),
            MaterialCondition::Not(not) => self.answer(not.invert).map(|answer| !answer),
            _ => None,
        }
    }

    fn prune(&self, rule: &'static MaterialRule) -> Option<Step> {
        match rule {
            MaterialRule::Block(block) => Some(Step::Block(block.result_state)),
            MaterialRule::Badlands(_) => Some(Step::Badlands),
            MaterialRule::OreVein(vein) => (vein.min_y..vein.max_y)
                .contains(&self.y)
                .then_some(Step::OreVein(vein)),
            MaterialRule::Sequence(sequence) => {
                let mut steps = Vec::new();
                for rule in sequence.sequence {
                    let Some(step) = self.prune(rule) else {
                        continue;
                    };
                    let always = matches!(step, Step::Block(_) | Step::Badlands);
                    steps.push(step);
                    if always {
                        break;
                    }
                }
                if steps.len() > 1 {
                    Some(Step::Sequence(steps.into()))
                } else {
                    steps.pop()
                }
            }
            MaterialRule::Condition(condition) => {
                let known = self.answer(&condition.if_true);
                if known == Some(false) {
                    return None;
                }
                let then = self.prune(condition.then_run)?;
                Some(if known == Some(true) {
                    then
                } else {
                    Step::Condition(&condition.if_true, Box::new(then))
                })
            }
        }
    }
}

impl SurfacePrograms<'_> {
    /// Splits the bands at the heights where the answer of a rule or a condition can change.
    fn split(&mut self, rule: &MaterialRule) {
        match rule {
            MaterialRule::Block(_) | MaterialRule::Badlands(_) => {}
            MaterialRule::OreVein(vein) => self.cut(&[vein.min_y, vein.max_y]),
            MaterialRule::Sequence(sequence) => {
                for rule in sequence.sequence {
                    self.split(rule);
                }
            }
            MaterialRule::Condition(condition) => {
                self.split_condition(&condition.if_true);
                self.split(condition.then_run);
            }
        }
    }

    fn split_condition(&mut self, condition: &MaterialCondition) {
        let (min_y, height) = (self.min_y, self.height);
        match condition {
            MaterialCondition::VerticalGradient(gradient) => self.cut(&[
                gradient.true_at_and_below.get_y(min_y, height) + 1,
                gradient.false_at_and_above.get_y(min_y, height),
            ]),
            MaterialCondition::YAbove(above) => self.cut(&[above.anchor.get_y(min_y, height)]),
            MaterialCondition::Not(not) => self.split_condition(not.invert),
            MaterialCondition::AbovePreliminarySurface(_) => self.reads_surface = true,
            _ => {}
        }
    }

    fn cut(&mut self, bottoms: &[i32]) {
        for &bottom in bottoms {
            if let Err(index) = self.bands.binary_search_by_key(&bottom, |band| band.bottom) {
                self.bands.insert(index, Band::from(bottom));
            }
        }
    }
}

fn reads_depth_below(step: &Step) -> bool {
    fn condition_reads(condition: &MaterialCondition) -> bool {
        match condition {
            MaterialCondition::StoneDepth(depth) => {
                matches!(depth.surface_type, VerticalSurfaceType::Ceiling)
            }
            MaterialCondition::Not(not) => condition_reads(not.invert),
            _ => false,
        }
    }
    match step {
        Step::Block(_) | Step::Badlands | Step::OreVein(_) => false,
        Step::Sequence(steps) => steps.iter().any(reads_depth_below),
        Step::Condition(condition, then) => condition_reads(condition) || reads_depth_below(then),
    }
}

impl<'a> SurfacePrograms<'a> {
    pub fn new(
        rule: &'static MaterialRule,
        biomes: &'a SurfaceBiomeNeighborhood,
        min_y: i16,
        height: u16,
    ) -> Self {
        let mut programs = Self {
            rule,
            biomes,
            min_y,
            height,
            bands: vec![Band::from(i32::MIN)],
            reads_surface: false,
        };
        programs.split(rule);
        programs
    }

    /// The highest band, where a column starts from the top.
    pub const fn top(&self) -> usize {
        self.bands.len() - 1
    }

    /// The band of `y`, which is `band` or one below it.
    pub fn descend(&self, mut band: usize, y: i32) -> usize {
        while self.bands[band].bottom > y {
            band -= 1;
        }
        band
    }

    pub fn get(&mut self, band: usize, above_surface: bool) -> &Program {
        let Band { bottom, programs } = &mut self.bands[band];
        programs[usize::from(above_surface)].get_or_insert_with(|| {
            let known = Known {
                biomes: self.biomes,
                min_y: self.min_y,
                height: self.height,
                y: *bottom,
                above_surface,
            };
            let step = known.prune(self.rule);
            Program {
                reads_depth_below: step.as_ref().is_some_and(reads_depth_below),
                step,
            }
        })
    }
}
