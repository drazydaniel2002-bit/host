use crate::{
    math::{floor_to_i32, lerp, lerp3},
    random::{RandomDeriverImpl, RandomImpl},
};

use super::volume::DensityVolume;
use crate::math::smoothstep;

const GRADIENTS: [[f32; 3]; 16] = [
    [1.0, 1.0, 0.0],
    [-1.0, 1.0, 0.0],
    [1.0, -1.0, 0.0],
    [-1.0, -1.0, 0.0],
    [1.0, 0.0, 1.0],
    [-1.0, 0.0, 1.0],
    [1.0, 0.0, -1.0],
    [-1.0, 0.0, -1.0],
    [0.0, 1.0, 1.0],
    [0.0, -1.0, 1.0],
    [0.0, 1.0, -1.0],
    [0.0, -1.0, -1.0],
    [1.0, 1.0, 0.0],
    [0.0, -1.0, 1.0],
    [-1.0, 1.0, 0.0],
    [0.0, -1.0, -1.0],
];

const ROUND_OFF: f64 = 33_554_432.0;
const HALF_ROUND_OFF: f64 = f64::from_bits(0x416F_FFFF_FFFF_FFFF);
const NOISE_OFFSET_SCALE: f64 = 256.0;
const SHIFT_UP_EPSILON: f64 = 1.0E-7f32 as f64;
const STANDARD_DEVIATION: f64 = 0.270_224_783_124_521_1;
const TARGET_DEVIATION: f64 = 0.333_333_333_333_333_3;
const INPUT_FACTOR: f64 = 1.018_126_888_217_522_7;
const PERSISTENCE: f64 = 0.5;
const LACUNARITY: f64 = 2.0;

pub trait Noise {
    fn get(&self, x: f64, y: f64, z: f64) -> f32;

    fn add_to_volume(
        &self,
        buffer: &mut [f32],
        volume: &DensityVolume,
        xz_scale: f64,
        y_scale: f64,
        amplitude: f32,
    );
}

#[inline]
fn grad_dot(hash: i32, x: f32, y: f32, z: f32) -> f32 {
    let g = &GRADIENTS[(hash & 15) as usize];
    g[0] * x + g[1] * y + g[2] * z
}

#[inline]
fn grad_dot_xz(g: &[f32; 3], x: f32, z: f32) -> f32 {
    g[0] * x + g[2] * z
}

#[inline]
#[must_use]
pub fn wrap(x: f64) -> f64 {
    if (-HALF_ROUND_OFF..HALF_ROUND_OFF).contains(&x) {
        x
    } else {
        x - (x / ROUND_OFF + 0.5).floor() * ROUND_OFF
    }
}

#[derive(Clone)]
pub struct PerlinNoise {
    perms: [u8; 256],
    pub offset_x: f64,
    pub offset_y: f64,
    pub offset_z: f64,
}

struct Corners {
    d000_xz: f32,
    d100_xz: f32,
    d010_xz: f32,
    d110_xz: f32,
    d001_xz: f32,
    d101_xz: f32,
    d011_xz: f32,
    d111_xz: f32,
    g000_y: f32,
    g100_y: f32,
    g010_y: f32,
    g110_y: f32,
    g001_y: f32,
    g101_y: f32,
    g011_y: f32,
    g111_y: f32,
}

impl Corners {
    const fn zero() -> Self {
        Self {
            d000_xz: 0.0,
            d100_xz: 0.0,
            d010_xz: 0.0,
            d110_xz: 0.0,
            d001_xz: 0.0,
            d101_xz: 0.0,
            d011_xz: 0.0,
            d111_xz: 0.0,
            g000_y: 0.0,
            g100_y: 0.0,
            g010_y: 0.0,
            g110_y: 0.0,
            g001_y: 0.0,
            g101_y: 0.0,
            g011_y: 0.0,
            g111_y: 0.0,
        }
    }

    #[inline]
    fn lerp(&self, alpha_x: f32, alpha_y: f32, alpha_z: f32, relative_y: f32) -> f32 {
        lerp3(
            alpha_x,
            alpha_y,
            alpha_z,
            self.d000_xz + self.g000_y * relative_y,
            self.d100_xz + self.g100_y * relative_y,
            self.d010_xz + self.g010_y * (relative_y - 1.0),
            self.d110_xz + self.g110_y * (relative_y - 1.0),
            self.d001_xz + self.g001_y * relative_y,
            self.d101_xz + self.g101_y * relative_y,
            self.d011_xz + self.g011_y * (relative_y - 1.0),
            self.d111_xz + self.g111_y * (relative_y - 1.0),
        )
    }
}

impl PerlinNoise {
    pub fn new(random: &mut impl RandomImpl) -> Self {
        let offset_x = random.next_f64() * NOISE_OFFSET_SCALE;
        let offset_y = random.next_f64() * NOISE_OFFSET_SCALE;
        let offset_z = random.next_f64() * NOISE_OFFSET_SCALE;
        let mut perms = [0u8; 256];
        for (i, perm) in perms.iter_mut().enumerate() {
            *perm = i as u8;
        }
        for i in 0..256 {
            let offset = random.next_bounded_i32((256 - i) as i32) as usize;
            perms.swap(i, offset + i);
        }
        Self {
            perms,
            offset_x,
            offset_y,
            offset_z,
        }
    }

    #[inline]
    fn permute(&self, x: i32) -> i32 {
        i32::from(self.perms[(x & 0xFF) as usize])
    }

    #[inline]
    fn permute_to_grad(&self, x: i32) -> &'static [f32; 3] {
        &GRADIENTS[(self.permute(x) & 15) as usize]
    }

    #[expect(clippy::too_many_arguments)]
    fn sample_and_lerp(
        &self,
        x: i32,
        y: i32,
        z: i32,
        relative_x: f32,
        relative_y: f32,
        relative_z: f32,
        original_relative_y: f32,
    ) -> f32 {
        let x0 = self.permute(x);
        let x1 = self.permute(x + 1);
        let xy00 = self.permute(x0 + y);
        let xy01 = self.permute(x0 + y + 1);
        let xy10 = self.permute(x1 + y);
        let xy11 = self.permute(x1 + y + 1);
        let d000 = grad_dot(self.permute(xy00 + z), relative_x, relative_y, relative_z);
        let d100 = grad_dot(
            self.permute(xy10 + z),
            relative_x - 1.0,
            relative_y,
            relative_z,
        );
        let d010 = grad_dot(
            self.permute(xy01 + z),
            relative_x,
            relative_y - 1.0,
            relative_z,
        );
        let d110 = grad_dot(
            self.permute(xy11 + z),
            relative_x - 1.0,
            relative_y - 1.0,
            relative_z,
        );
        let d001 = grad_dot(
            self.permute(xy00 + z + 1),
            relative_x,
            relative_y,
            relative_z - 1.0,
        );
        let d101 = grad_dot(
            self.permute(xy10 + z + 1),
            relative_x - 1.0,
            relative_y,
            relative_z - 1.0,
        );
        let d011 = grad_dot(
            self.permute(xy01 + z + 1),
            relative_x,
            relative_y - 1.0,
            relative_z - 1.0,
        );
        let d111 = grad_dot(
            self.permute(xy11 + z + 1),
            relative_x - 1.0,
            relative_y - 1.0,
            relative_z - 1.0,
        );
        let alpha_x = smoothstep(relative_x);
        let alpha_y = smoothstep(original_relative_y);
        let alpha_z = smoothstep(relative_z);
        lerp3(
            alpha_x, alpha_y, alpha_z, d000, d100, d010, d110, d001, d101, d011, d111,
        )
    }

    #[expect(clippy::too_many_arguments)]
    fn corners(
        &self,
        x0: i32,
        x1: i32,
        floor_y: i32,
        floor_z: i32,
        relative_x: f32,
        relative_z: f32,
        corners: &mut Corners,
    ) {
        let xy00 = self.permute(x0 + floor_y);
        let xy01 = self.permute(x0 + floor_y + 1);
        let xy10 = self.permute(x1 + floor_y);
        let xy11 = self.permute(x1 + floor_y + 1);
        let g000 = self.permute_to_grad(xy00 + floor_z);
        corners.d000_xz = grad_dot_xz(g000, relative_x, relative_z);
        corners.g000_y = g000[1];
        let g100 = self.permute_to_grad(xy10 + floor_z);
        corners.d100_xz = grad_dot_xz(g100, relative_x - 1.0, relative_z);
        corners.g100_y = g100[1];
        let g010 = self.permute_to_grad(xy01 + floor_z);
        corners.d010_xz = grad_dot_xz(g010, relative_x, relative_z);
        corners.g010_y = g010[1];
        let g110 = self.permute_to_grad(xy11 + floor_z);
        corners.d110_xz = grad_dot_xz(g110, relative_x - 1.0, relative_z);
        corners.g110_y = g110[1];
        let g001 = self.permute_to_grad(xy00 + floor_z + 1);
        corners.d001_xz = grad_dot_xz(g001, relative_x, relative_z - 1.0);
        corners.g001_y = g001[1];
        let g101 = self.permute_to_grad(xy10 + floor_z + 1);
        corners.d101_xz = grad_dot_xz(g101, relative_x - 1.0, relative_z - 1.0);
        corners.g101_y = g101[1];
        let g011 = self.permute_to_grad(xy01 + floor_z + 1);
        corners.d011_xz = grad_dot_xz(g011, relative_x, relative_z - 1.0);
        corners.g011_y = g011[1];
        let g111 = self.permute_to_grad(xy11 + floor_z + 1);
        corners.d111_xz = grad_dot_xz(g111, relative_x - 1.0, relative_z - 1.0);
        corners.g111_y = g111[1];
    }
}

/// Where a coordinate falls between two lattice points.
#[derive(Clone, Copy)]
struct Place {
    floor: i32,
    relative: f32,
    alpha: f32,
}

impl Place {
    const START: Self = Self {
        floor: 0,
        relative: 0.0,
        alpha: 0.0,
    };

    #[inline]
    fn of(coordinate: f64) -> Self {
        let floor = floor_to_i32(coordinate);
        let relative = (coordinate - f64::from(floor)) as f32;
        Self {
            floor,
            relative,
            alpha: smoothstep(relative),
        }
    }
}

/// `x * gradient.x + z * gradient.z` and `gradient.y` for the sixteen gradients, seen from one
/// vertical edge of the cell: the part of the dot product that a whole column shares.
type Edge = [[f32; 2]; 16];

impl PerlinNoise {
    fn edge(relative_x: f32, relative_z: f32) -> Edge {
        GRADIENTS.map(|g| [grad_dot_xz(&g, relative_x, relative_z), g[1]])
    }

    #[inline]
    const fn hash(&self, value: u8) -> u8 {
        self.perms[value as usize]
    }

    /// Adds this noise to every column of the volume. `height` places a block height; it runs once
    /// per height, not once per block, and columns only do what depends on `x` and `z`.
    #[inline]
    fn add_columns(
        &self,
        buffer: &mut [f32],
        volume: &DensityVolume,
        xz_scale: f64,
        amplitude: f32,
        height: impl Fn(i32) -> Place,
    ) {
        // The heights live on the stack, in batches: maps ask for one, blended noise for 49 and
        // a column of blocks for 384.
        if volume.size_y <= 4 {
            self.add_batches::<4>(buffer, volume, xz_scale, amplitude, height);
        } else {
            self.add_batches::<128>(buffer, volume, xz_scale, amplitude, height);
        }
    }

    fn add_batches<const BATCH: usize>(
        &self,
        buffer: &mut [f32],
        volume: &DensityVolume,
        xz_scale: f64,
        amplitude: f32,
        height: impl Fn(i32) -> Place,
    ) {
        for start in (0..volume.size_y).step_by(BATCH) {
            let mut heights = [Place::START; BATCH];
            let heights = &mut heights[..(volume.size_y - start).min(BATCH)];
            let mut cells = 0;
            let mut last = None;
            for (index, place) in heights.iter_mut().enumerate() {
                *place = height(volume.block_y(start + index));
                if last != Some(place.floor) {
                    last = Some(place.floor);
                    cells += 1;
                }
            }
            for index_x in 0..volume.size_x {
                let x =
                    Place::of(wrap(f64::from(volume.block_x(index_x)) * xz_scale) + self.offset_x);
                let columns = (0..volume.size_z).map(|index_z| {
                    let z = Place::of(
                        wrap(f64::from(volume.block_z(index_z)) * xz_scale) + self.offset_z,
                    );
                    (volume.index_unchecked(index_x, start, index_z), z)
                });
                // The tables of `add_crossing` pay off when a column goes through many cells.
                if cells >= 8 && heights.len() < cells * 4 {
                    self.add_crossing::<BATCH>(buffer, columns, x, heights, amplitude);
                } else {
                    self.add_inside(buffer, columns, x, heights, amplitude);
                }
            }
        }
    }

    /// For columns that enter a new cell at nearly every height.
    fn add_crossing<const BATCH: usize>(
        &self,
        buffer: &mut [f32],
        columns: impl Iterator<Item = (usize, Place)>,
        x: Place,
        heights: &[Place],
        amplitude: f32,
    ) {
        let x0 = self.hash(x.floor as u8);
        let x1 = self.hash((x.floor as u8).wrapping_add(1));
        let mut hashes = [[0u8; 4]; BATCH];
        let hashes = &mut hashes[..heights.len()];
        for (hashes, y) in hashes.iter_mut().zip(heights) {
            let low = y.floor as u8;
            let high = low.wrapping_add(1);
            *hashes = [
                self.hash(x0.wrapping_add(low)),
                self.hash(x0.wrapping_add(high)),
                self.hash(x1.wrapping_add(low)),
                self.hash(x1.wrapping_add(high)),
            ];
        }
        for (index, z) in columns {
            let edges = [
                Self::edge(x.relative, z.relative),
                Self::edge(x.relative, z.relative - 1.0),
                Self::edge(x.relative - 1.0, z.relative),
                Self::edge(x.relative - 1.0, z.relative - 1.0),
            ];
            let near = z.floor as u8;
            let far = near.wrapping_add(1);
            let out = &mut buffer[index..index + heights.len()];
            for ((out, y), &[h00, h01, h10, h11]) in out.iter_mut().zip(heights).zip(&*hashes) {
                let corner = |edge: usize, hash: u8, z: u8| {
                    edges[edge][(self.hash(hash.wrapping_add(z)) & 15) as usize]
                };
                let west = [
                    corner(0, h00, near),
                    corner(0, h01, near),
                    corner(1, h00, far),
                    corner(1, h01, far),
                ];
                let east = [
                    corner(2, h10, near),
                    corner(2, h11, near),
                    corner(3, h10, far),
                    corner(3, h11, far),
                ];
                let below = y.relative;
                let above = y.relative - 1.0;
                let relative = [below, above, below, above];
                let mut sides = [0.0f32; 4];
                for i in 0..4 {
                    let west = west[i][0] + west[i][1] * relative[i];
                    let east = east[i][0] + east[i][1] * relative[i];
                    sides[i] = lerp(x.alpha, west, east);
                }
                let north = lerp(y.alpha, sides[0], sides[1]);
                let south = lerp(y.alpha, sides[2], sides[3]);
                *out += amplitude * lerp(z.alpha, north, south);
            }
        }
    }

    /// For columns that stay several heights in each cell.
    fn add_inside(
        &self,
        buffer: &mut [f32],
        columns: impl Iterator<Item = (usize, Place)>,
        x: Place,
        heights: &[Place],
        amplitude: f32,
    ) {
        let x0 = self.permute(x.floor);
        let x1 = self.permute(x.floor + 1);
        let mut corners = Corners::zero();
        for (index, z) in columns {
            let mut out = &mut buffer[index..index + heights.len()];
            for cell in heights.chunk_by(|a, b| a.floor == b.floor) {
                self.corners(
                    x0,
                    x1,
                    cell[0].floor,
                    z.floor,
                    x.relative,
                    z.relative,
                    &mut corners,
                );
                let here;
                (here, out) = out.split_at_mut(cell.len());
                for (out, y) in here.iter_mut().zip(cell) {
                    *out += amplitude * corners.lerp(x.alpha, y.alpha, z.alpha, y.relative);
                }
            }
        }
    }
}

impl Noise for PerlinNoise {
    fn get(&self, x: f64, y: f64, z: f64) -> f32 {
        let x = wrap(x) + self.offset_x;
        let y = wrap(y) + self.offset_y;
        let z = wrap(z) + self.offset_z;
        let floor_x = floor_to_i32(x);
        let floor_y = floor_to_i32(y);
        let floor_z = floor_to_i32(z);
        let relative_x = (x - f64::from(floor_x)) as f32;
        let relative_y = (y - f64::from(floor_y)) as f32;
        let relative_z = (z - f64::from(floor_z)) as f32;
        self.sample_and_lerp(
            floor_x, floor_y, floor_z, relative_x, relative_y, relative_z, relative_y,
        )
    }

    fn add_to_volume(
        &self,
        buffer: &mut [f32],
        volume: &DensityVolume,
        xz_scale: f64,
        y_scale: f64,
        amplitude: f32,
    ) {
        if y_scale == 0.0 && volume.size_y > 1 {
            let mut corners = Corners::zero();
            let y = self.offset_y;
            let floor_y = floor_to_i32(y);
            let relative_y = (y - f64::from(floor_y)) as f32;
            let alpha_y = smoothstep(relative_y);
            let mut index = 0;
            for index_z in 0..volume.size_z {
                let z = wrap(f64::from(volume.block_z(index_z)) * xz_scale) + self.offset_z;
                let floor_z = floor_to_i32(z);
                let relative_z = (z - f64::from(floor_z)) as f32;
                let alpha_z = smoothstep(relative_z);
                for index_x in 0..volume.size_x {
                    let x = wrap(f64::from(volume.block_x(index_x)) * xz_scale) + self.offset_x;
                    let floor_x = floor_to_i32(x);
                    let relative_x = (x - f64::from(floor_x)) as f32;
                    let x0 = self.permute(floor_x);
                    let x1 = self.permute(floor_x + 1);
                    let alpha_x = smoothstep(relative_x);
                    self.corners(
                        x0,
                        x1,
                        floor_y,
                        floor_z,
                        relative_x,
                        relative_z,
                        &mut corners,
                    );
                    let val = amplitude * corners.lerp(alpha_x, alpha_y, alpha_z, relative_y);
                    for out in &mut buffer[index..index + volume.size_y] {
                        *out += val;
                    }
                    index += volume.size_y;
                }
            }
            return;
        }
        self.add_columns(buffer, volume, xz_scale, amplitude, |block_y| {
            Place::of(wrap(f64::from(block_y) * y_scale) + self.offset_y)
        });
    }
}

#[derive(Clone)]
pub struct SmearedPerlinNoise {
    noise: PerlinNoise,
    fudge_y_scale: f64,
}

impl SmearedPerlinNoise {
    pub fn new(random: &mut impl RandomImpl, fudge_y_scale: f64) -> Self {
        Self {
            noise: PerlinNoise::new(random),
            fudge_y_scale,
        }
    }

    #[inline]
    fn compute_fudge_y(&self, original_y: f64, relative_y: f64) -> f64 {
        let fudge_limit = if original_y >= 0.0 && original_y < relative_y {
            original_y
        } else {
            relative_y
        };
        f64::from(floor_to_i32(
            fudge_limit / self.fudge_y_scale + SHIFT_UP_EPSILON,
        )) * self.fudge_y_scale
    }
}

impl Noise for SmearedPerlinNoise {
    fn get(&self, x: f64, original_y: f64, z: f64) -> f32 {
        let x = wrap(x) + self.noise.offset_x;
        let y = wrap(original_y) + self.noise.offset_y;
        let z = wrap(z) + self.noise.offset_z;
        let floor_x = floor_to_i32(x);
        let floor_y = floor_to_i32(y);
        let floor_z = floor_to_i32(z);
        let relative_x = (x - f64::from(floor_x)) as f32;
        let relative_y = y - f64::from(floor_y);
        let relative_z = (z - f64::from(floor_z)) as f32;
        let fudged_relative_y = (relative_y - self.compute_fudge_y(original_y, relative_y)) as f32;
        self.noise.sample_and_lerp(
            floor_x,
            floor_y,
            floor_z,
            relative_x,
            fudged_relative_y,
            relative_z,
            relative_y as f32,
        )
    }

    fn add_to_volume(
        &self,
        buffer: &mut [f32],
        volume: &DensityVolume,
        xz_scale: f64,
        y_scale: f64,
        amplitude: f32,
    ) {
        self.noise
            .add_columns(buffer, volume, xz_scale, amplitude, |block_y| {
                let original_y = f64::from(block_y) * y_scale;
                let y = wrap(original_y) + self.noise.offset_y;
                let floor = floor_to_i32(y);
                let relative_y = y - f64::from(floor);
                Place {
                    floor,
                    relative: (relative_y - self.compute_fudge_y(original_y, relative_y)) as f32,
                    alpha: smoothstep(relative_y as f32),
                }
            });
    }
}

pub struct Layer<N> {
    pub noise: N,
    pub frequency: f64,
    pub amplitude: f32,
}

pub struct NoiseStack<N> {
    pub layers: Box<[Layer<N>]>,
}

impl<N: Noise> NoiseStack<N> {
    #[must_use]
    pub fn new(layers: Vec<Layer<N>>) -> Self {
        Self {
            layers: layers.into_boxed_slice(),
        }
    }
}

impl<N: Noise> Noise for NoiseStack<N> {
    fn get(&self, x: f64, y: f64, z: f64) -> f32 {
        let mut value = 0.0f32;
        for layer in &self.layers {
            let frequency = layer.frequency;
            value += layer.amplitude * layer.noise.get(x * frequency, y * frequency, z * frequency);
        }
        value
    }

    fn add_to_volume(
        &self,
        buffer: &mut [f32],
        volume: &DensityVolume,
        xz_scale: f64,
        y_scale: f64,
        amplitude: f32,
    ) {
        for layer in &self.layers {
            let frequency = layer.frequency;
            layer.noise.add_to_volume(
                buffer,
                volume,
                xz_scale * frequency,
                y_scale * frequency,
                amplitude * layer.amplitude,
            );
        }
    }
}

struct OctaveInfo {
    index: i32,
    frequency: f64,
    amplitude: f64,
}

const fn amplitude_modifier(modifiers: &[f64], index: usize) -> f64 {
    if modifiers.is_empty() {
        1.0
    } else {
        modifiers[index]
    }
}

fn build_octaves(
    base_octave: i32,
    base_amplitude: f64,
    octave_count: usize,
    normalize: bool,
    modifiers: &[f64],
) -> Vec<OctaveInfo> {
    let mut frequency = LACUNARITY.powi(base_octave);
    let mut amplitude = if normalize {
        base_amplitude
            * (PERSISTENCE.powi(-(octave_count as i32 - 1))
                / (PERSISTENCE.powi(-(octave_count as i32)) - 1.0))
    } else {
        base_amplitude
    };
    let mut octaves = Vec::with_capacity(octave_count);
    for i in 0..octave_count {
        let modifier = amplitude_modifier(modifiers, i);
        if modifier != 0.0 {
            octaves.push(OctaveInfo {
                index: base_octave + i as i32,
                frequency,
                amplitude: amplitude * modifier,
            });
        }
        frequency *= LACUNARITY;
        amplitude *= PERSISTENCE;
    }
    octaves
}

fn estimate_deviation(octaves: &[OctaveInfo]) -> f64 {
    let mut variance = 0.0;
    for octave in octaves {
        let layer_deviation = STANDARD_DEVIATION * octave.amplitude.abs();
        variance += layer_deviation * layer_deviation;
    }
    variance.sqrt()
}

fn compute_normalization_factor(target_amplitude: f64, octaves: &[OctaveInfo]) -> f64 {
    let input_deviation = estimate_deviation(octaves);
    if input_deviation == 0.0 {
        0.0
    } else {
        let input_sum_deviation = input_deviation * 2.0f64.sqrt();
        let target_deviation = target_amplitude * TARGET_DEVIATION;
        target_deviation / input_sum_deviation
    }
}

fn parity_expected_deviation(octave_span: i32) -> f64 {
    0.1 * (1.0 + 1.0 / f64::from(octave_span + 1))
}

fn parity_normalization_factor(base_amplitude: f64, octave_count: usize, modifiers: &[f64]) -> f64 {
    let mut min_octave = i32::MAX;
    let mut max_octave = i32::MIN;
    for i in 0..octave_count {
        if amplitude_modifier(modifiers, i) != 0.0 {
            min_octave = min_octave.min(i as i32);
            max_octave = max_octave.max(i as i32);
        }
    }
    base_amplitude * 0.5 * TARGET_DEVIATION / parity_expected_deviation(max_octave - min_octave)
}

fn parity_base_amplitude(base_octave: i32, amplitudes: &[f64]) -> f64 {
    let octaves = build_octaves(base_octave, 1.0, amplitudes.len(), true, amplitudes);
    let target_amplitude: f64 = octaves.iter().map(|o| o.amplitude.abs()).sum();
    let new_normalization_factor = compute_normalization_factor(target_amplitude, &octaves);
    if new_normalization_factor == 0.0 {
        1.0
    } else {
        parity_normalization_factor(1.0, amplitudes.len(), amplitudes) / new_normalization_factor
    }
}

pub fn legacy_fbm(
    random: &mut impl RandomImpl,
    first_octave: i32,
    amplitudes: &[f64],
) -> NoiseStack<PerlinNoise> {
    let octaves = amplitudes.len();
    let zero_octave_index = -first_octave;
    let mut noise_levels: Vec<Option<PerlinNoise>> = (0..octaves).map(|_| None).collect();
    let zero_octave = PerlinNoise::new(random);
    if zero_octave_index >= 0
        && zero_octave_index < octaves as i32
        && amplitudes[zero_octave_index as usize] != 0.0
    {
        noise_levels[zero_octave_index as usize] = Some(zero_octave);
    }
    for i in (0..zero_octave_index).rev() {
        if i < octaves as i32 {
            if amplitudes[i as usize] == 0.0 {
                random.skip(262);
            } else {
                noise_levels[i as usize] = Some(PerlinNoise::new(random));
            }
        } else {
            random.skip(262);
        }
    }
    let mut factor = LACUNARITY.powi(-zero_octave_index);
    let mut value_factor =
        LACUNARITY.powi(octaves as i32 - 1) / (LACUNARITY.powi(octaves as i32) - 1.0);
    let mut layers = Vec::with_capacity(octaves);
    for (i, noise) in noise_levels.into_iter().enumerate() {
        if let Some(noise) = noise {
            layers.push(Layer {
                noise,
                frequency: factor,
                amplitude: (value_factor * amplitudes[i]) as f32,
            });
        }
        factor *= LACUNARITY;
        value_factor /= LACUNARITY;
    }
    NoiseStack::new(layers)
}

pub struct NormalNoise {
    stack: NoiseStack<PerlinNoise>,
    max_value: f32,
}

impl NormalNoise {
    pub fn new(
        random: &mut impl RandomImpl,
        first_octave: i32,
        amplitudes: &[f64],
        legacy: bool,
    ) -> Self {
        let octave_count = amplitudes.len();
        if legacy {
            let octaves = build_octaves(first_octave, 1.0, octave_count, true, amplitudes);
            let mut target_amplitude: f64 = octaves.iter().map(|o| o.amplitude.abs()).sum();
            let mut normalization_factor = compute_normalization_factor(target_amplitude, &octaves);
            if normalization_factor != 0.0 {
                let parity = parity_normalization_factor(1.0, octave_count, amplitudes);
                target_amplitude *= parity / normalization_factor;
                normalization_factor = parity;
            }
            let first = legacy_fbm(random, first_octave, amplitudes);
            let second = legacy_fbm(random, first_octave, amplitudes);
            let value_factor = normalization_factor as f32;
            let mut layers = Vec::new();
            for layer in first.layers {
                layers.push(Layer {
                    noise: layer.noise,
                    frequency: layer.frequency,
                    amplitude: layer.amplitude * value_factor,
                });
            }
            for layer in second.layers {
                layers.push(Layer {
                    noise: layer.noise,
                    frequency: layer.frequency * INPUT_FACTOR,
                    amplitude: layer.amplitude * value_factor,
                });
            }
            return Self {
                stack: NoiseStack::new(layers),
                max_value: (target_amplitude * TARGET_DEVIATION * 6.0) as f32,
            };
        }
        let base_amplitude = parity_base_amplitude(first_octave, amplitudes);
        let octaves = build_octaves(first_octave, base_amplitude, octave_count, true, amplitudes);
        let target_amplitude: f64 = octaves.iter().map(|o| o.amplitude.abs()).sum();
        let normalization_factor = compute_normalization_factor(target_amplitude, &octaves);
        let first_random = random.next_splitter();
        let second_random = random.next_splitter();
        let mut layers = Vec::with_capacity(octaves.len() * 2);
        for octave in &octaves {
            let seed = format!("octave_{}", octave.index);
            let value_factor = (normalization_factor * octave.amplitude) as f32;
            layers.push(Layer {
                noise: PerlinNoise::new(&mut first_random.split_string(&seed)),
                frequency: octave.frequency,
                amplitude: value_factor,
            });
            layers.push(Layer {
                noise: PerlinNoise::new(&mut second_random.split_string(&seed)),
                frequency: octave.frequency * INPUT_FACTOR,
                amplitude: value_factor,
            });
        }
        Self {
            stack: NoiseStack::new(layers),
            max_value: (target_amplitude * TARGET_DEVIATION * 6.0) as f32,
        }
    }

    #[must_use]
    pub const fn max_value(&self) -> f32 {
        self.max_value
    }
}

impl Noise for NormalNoise {
    #[inline]
    fn get(&self, x: f64, y: f64, z: f64) -> f32 {
        self.stack.get(x, y, z)
    }

    #[inline]
    fn add_to_volume(
        &self,
        buffer: &mut [f32],
        volume: &DensityVolume,
        xz_scale: f64,
        y_scale: f64,
        amplitude: f32,
    ) {
        self.stack
            .add_to_volume(buffer, volume, xz_scale, y_scale, amplitude);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::random::xoroshiro128::Xoroshiro;

    /// One block at a time, the way vanilla writes it.
    fn add_block_by_block(
        noise: &PerlinNoise,
        buffer: &mut [f32],
        volume: &DensityVolume,
        xz_scale: f64,
        amplitude: f32,
        height: impl Fn(f64) -> Place,
        y_scale: f64,
    ) {
        for z in 0..volume.size_z {
            let place_z = Place::of(wrap(f64::from(volume.block_z(z)) * xz_scale) + noise.offset_z);
            for x in 0..volume.size_x {
                let place_x =
                    Place::of(wrap(f64::from(volume.block_x(x)) * xz_scale) + noise.offset_x);
                for y in 0..volume.size_y {
                    let place_y = height(f64::from(volume.block_y(y)) * y_scale);
                    let mut corners = Corners::zero();
                    noise.corners(
                        noise.permute(place_x.floor),
                        noise.permute(place_x.floor + 1),
                        place_y.floor,
                        place_z.floor,
                        place_x.relative,
                        place_z.relative,
                        &mut corners,
                    );
                    buffer[volume.index_unchecked(x, y, z)] += amplitude
                        * corners.lerp(
                            place_x.alpha,
                            place_y.alpha,
                            place_z.alpha,
                            place_y.relative,
                        );
                }
            }
        }
    }

    // The columns share work and take different paths depending on how fast the noise changes
    // with height. The world depends on every bit being the same as block by block.
    #[test]
    fn volumes_match_block_by_block_to_the_last_bit() {
        let volumes = [
            DensityVolume::new(5, 49, 5, -1_600, -64, 30_000_000, 4, 8, 4),
            DensityVolume::new(2, 3, 3, 1_600, -64, -3_200, 16, 8, 16),
            DensityVolume::with_block_step(3, 300, 2, -17, -64, 320),
            DensityVolume::with_block_step(4, 1, 4, 5, 63, -9),
            DensityVolume::with_block_step(1, 1, 1, 5, 63, -9),
        ];
        let bits = |values: &[f32]| values.iter().map(|v| v.to_bits()).collect::<Vec<_>>();
        for (seed, volume) in volumes.iter().enumerate() {
            for octave in 0..16 {
                let scale = 2f64.powi(-octave);
                let (xz_scale, y_scale) = (171.103 * scale, 85.5515 * scale);
                let mut random = Xoroshiro::from_seed(seed as u64 * 16 + octave as u64);
                let plain = PerlinNoise::new(&mut random);
                let smeared = SmearedPerlinNoise::new(&mut random, y_scale * 8.0);

                let mut expected = vec![0.5; volume.size()];
                let mut found = expected.clone();
                add_block_by_block(
                    &plain,
                    &mut expected,
                    volume,
                    xz_scale,
                    0.7,
                    |y| Place::of(wrap(y) + plain.offset_y),
                    y_scale,
                );
                plain.add_to_volume(&mut found, volume, xz_scale, y_scale, 0.7);
                assert_eq!(bits(&expected), bits(&found), "{volume:?}, octave {octave}");

                add_block_by_block(
                    &smeared.noise,
                    &mut expected,
                    volume,
                    xz_scale,
                    0.7,
                    |original_y| {
                        let y = wrap(original_y) + smeared.noise.offset_y;
                        let floor = floor_to_i32(y);
                        let relative = y - f64::from(floor);
                        let fudge = smeared.compute_fudge_y(original_y, relative);
                        Place {
                            floor,
                            relative: (relative - fudge) as f32,
                            alpha: smoothstep(relative as f32),
                        }
                    },
                    y_scale,
                );
                smeared.add_to_volume(&mut found, volume, xz_scale, y_scale, 0.7);
                assert_eq!(bits(&expected), bits(&found), "{volume:?}, octave {octave}");
            }
        }
    }
}
