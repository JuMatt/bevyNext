//! A looping ocean surface from a wind-driven spectrum (Tessendorf's FFT ocean), computed once at
//! load for the `tahiti` sea.
//!
//! The Phillips spectrum for the trade wind fills a grid of wave amplitudes; each frame of a
//! short loop is their sum, by inverse FFT, with every wave's frequency rounded to a multiple of
//! the loop's, so the last frame runs into the first. The result is a 2D array texture, one
//! layer per frame, of the surface's slopes and its horizontal compression (where crests
//! sharpen and break into whitecaps), with mipmaps so distant water averages instead of
//! shimmering. The GPU only samples it: no compute pass per frame.

use bevy::{
    asset::RenderAssetUsages,
    image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor},
    prelude::*,
    render::render_resource::{
        Extent3d, TextureDimension, TextureFormat, TextureViewDescriptor, TextureViewDimension,
    },
};
use std::f32::consts::TAU;

/// Grid size, metres covered by one tile, frames in the loop, loop length in seconds.
pub const SIZE: usize = 256;
pub const TILE: f32 = 160.0;
pub const FRAMES: usize = 32;
pub const PERIOD: f32 = 24.0;
/// Slopes are stored as `0.5 + slope * SLOPE_SCALE` (the shader undoes it).
pub const SLOPE_SCALE: f32 = 0.6;

#[derive(Clone, Copy, Default)]
struct C(f32, f32);
impl std::ops::Add for C {
    type Output = C;
    fn add(self, o: C) -> C {
        C(self.0 + o.0, self.1 + o.1)
    }
}
impl std::ops::Sub for C {
    type Output = C;
    fn sub(self, o: C) -> C {
        C(self.0 - o.0, self.1 - o.1)
    }
}
impl std::ops::Mul for C {
    type Output = C;
    fn mul(self, o: C) -> C {
        C(self.0 * o.0 - self.1 * o.1, self.0 * o.1 + self.1 * o.0)
    }
}

/// In-place radix-2 FFT of `a` (inverse: positive exponent, no scaling).
fn fft(a: &mut [C]) {
    let n = a.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            a.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let ang = TAU / len as f32;
        let w = C(ang.cos(), ang.sin());
        for start in (0..n).step_by(len) {
            let mut wk = C(1.0, 0.0);
            for k in 0..len / 2 {
                let u = a[start + k];
                let v = a[start + k + len / 2] * wk;
                a[start + k] = u + v;
                a[start + k + len / 2] = u - v;
                wk = wk * w;
            }
        }
        len <<= 1;
    }
}

fn fft2(grid: &mut [C]) {
    let mut row = vec![C::default(); SIZE];
    for j in 0..SIZE {
        row.copy_from_slice(&grid[j * SIZE..(j + 1) * SIZE]);
        fft(&mut row);
        grid[j * SIZE..(j + 1) * SIZE].copy_from_slice(&row);
    }
    for i in 0..SIZE {
        for j in 0..SIZE {
            row[j] = grid[j * SIZE + i];
        }
        fft(&mut row);
        for j in 0..SIZE {
            grid[j * SIZE + i] = row[j];
        }
    }
}

/// Gaussian pair from a hash, for the spectrum's random phases.
fn gauss(i: usize, j: usize) -> C {
    let h = |k: u32| {
        let mut v = (i as u32).wrapping_mul(0x9e37_79b9) ^ (j as u32).wrapping_mul(0x85eb_ca6b) ^ k.wrapping_mul(0xc2b2_ae35);
        v ^= v >> 15;
        v = v.wrapping_mul(0x2c1b_3c6d);
        v ^= v >> 12;
        v = v.wrapping_mul(0x297a_2d39);
        v ^= v >> 15;
        (v as f32 + 0.5) / 4_294_967_296.0
    };
    let (u1, u2) = (h(1), h(2));
    let r = (-2.0 * u1.ln()).sqrt();
    C(r * (TAU * u2).cos(), r * (TAU * u2).sin())
}

/// The loop: per texel, slope x, slope z, compression (foam), unused; `FRAMES` layers.
pub fn ocean_texture(wind: Vec2, speed: f32) -> Image {
    let started = std::time::Instant::now();
    let g = 9.81;
    let l = speed * speed / g;
    let wind = wind.normalize();
    let omega0 = TAU / PERIOD;
    // Spectrum amplitudes h0(k) and frequencies
    let mut h0 = vec![C::default(); SIZE * SIZE];
    let mut h0c = vec![C::default(); SIZE * SIZE];
    let mut omega = vec![0.0f32; SIZE * SIZE];
    let mut kvec = vec![Vec2::ZERO; SIZE * SIZE];
    let amplitude = 4.0e-4;
    for j in 0..SIZE {
        for i in 0..SIZE {
            let n = i as i32 - (SIZE / 2) as i32;
            let m = j as i32 - (SIZE / 2) as i32;
            let k = Vec2::new(n as f32, m as f32) * TAU / TILE;
            let kl = k.length();
            let idx = j * SIZE + i;
            kvec[idx] = k;
            if kl < 1e-6 {
                continue;
            }
            let phillips = |k: Vec2| {
                let kl = k.length();
                let kw = k.dot(wind) / kl;
                // Short waves die out (small-length damping); waves against the wind are weak
                let mut p = amplitude * (-1.0 / (kl * l).powi(2)).exp() / kl.powi(4) * kw * kw;
                if kw < 0.0 {
                    p *= 0.07;
                }
                p * (-(kl * 0.08).powi(2)).exp()
            };
            let a = (phillips(k) * 0.5).sqrt();
            let b = (phillips(-k) * 0.5).sqrt();
            let g1 = gauss(i, j);
            let g2 = gauss(SIZE - 1 - i, SIZE - 1 - j);
            h0[idx] = C(g1.0 * a, g1.1 * a);
            // conj(h0(-k))
            h0c[idx] = C(g2.0 * b, -g2.1 * b);
            // Rounded to the loop's frequency, so the loop closes
            omega[idx] = ((g * kl).sqrt() / omega0).round() * omega0;
        }
    }
    // Scale the spectrum to a wind sea's mean slope (about 0.13): the slope variance is the sum
    // of the waves' |h|^2 k^2 (the Phillips constant alone, unitless, leaves it arbitrary)
    let variance: f32 = (0..SIZE * SIZE)
        .map(|idx| {
            let k2 = kvec[idx].length_squared();
            (h0[idx].0.powi(2) + h0[idx].1.powi(2) + h0c[idx].0.powi(2) + h0c[idx].1.powi(2)) * k2
        })
        .sum();
    let gain = 0.13 / variance.sqrt().max(1e-12);
    for idx in 0..SIZE * SIZE {
        h0[idx] = C(h0[idx].0 * gain, h0[idx].1 * gain);
        h0c[idx] = C(h0c[idx].0 * gain, h0c[idx].1 * gain);
    }
    let levels = SIZE.trailing_zeros() as usize + 1;
    let mut data: Vec<u8> = Vec::new();
    let mut slopes_x = vec![C::default(); SIZE * SIZE];
    let mut slopes_z = vec![C::default(); SIZE * SIZE];
    let mut dxx = vec![C::default(); SIZE * SIZE];
    let mut dzz = vec![C::default(); SIZE * SIZE];
    let mut dxz = vec![C::default(); SIZE * SIZE];
    for frame in 0..FRAMES {
        let t = frame as f32 / FRAMES as f32 * PERIOD;
        for idx in 0..SIZE * SIZE {
            let w = omega[idx] * t;
            let e = C(w.cos(), w.sin());
            let ec = C(w.cos(), -w.sin());
            let h = h0[idx] * e + h0c[idx] * ec;
            let k = kvec[idx];
            let kl = k.length().max(1e-6);
            // Slopes i k h; choppy displacement derivatives -k k / |k| h, for the Jacobian
            slopes_x[idx] = C(-h.1 * k.x, h.0 * k.x);
            slopes_z[idx] = C(-h.1 * k.y, h.0 * k.y);
            dxx[idx] = C(h.0 * k.x * k.x / kl, h.1 * k.x * k.x / kl);
            dzz[idx] = C(h.0 * k.y * k.y / kl, h.1 * k.y * k.y / kl);
            dxz[idx] = C(h.0 * k.x * k.y / kl, h.1 * k.x * k.y / kl);
        }
        for grid in [&mut slopes_x, &mut slopes_z, &mut dxx, &mut dzz, &mut dxz] {
            fft2(grid);
        }
        // The spectrum was centred: undo with the checkerboard sign
        let mut level: Vec<[f32; 3]> = (0..SIZE * SIZE)
            .map(|idx| {
                let (i, j) = (idx % SIZE, idx / SIZE);
                let sign = if (i + j) % 2 == 0 { 1.0 } else { -1.0 };
                let chop = 1.3;
                let jxx = 1.0 - chop * dxx[idx].0 * sign;
                let jzz = 1.0 - chop * dzz[idx].0 * sign;
                let jxz = -chop * dxz[idx].0 * sign;
                let jacobian = jxx * jzz - jxz * jxz;
                [slopes_x[idx].0 * sign, slopes_z[idx].0 * sign, (1.0 - jacobian).max(0.0)]
            })
            .collect();
        // Mip chain, box filtered
        let mut size = SIZE;
        for lvl in 0..levels {
            if lvl > 0 {
                let half = (size / 2).max(1);
                let mut next = vec![[0.0f32; 3]; half * half];
                for j in 0..half {
                    for i in 0..half {
                        let mut acc = [0.0f32; 3];
                        for (di, dj) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                            let v = level[((j * 2 + dj).min(size - 1)) * size + (i * 2 + di).min(size - 1)];
                            for c in 0..3 {
                                acc[c] += v[c] * 0.25;
                            }
                        }
                        next[j * half + i] = acc;
                    }
                }
                level = next;
                size = half;
            }
            for v in &level {
                data.push(((0.5 + v[0] * SLOPE_SCALE).clamp(0.0, 1.0) * 255.0) as u8);
                data.push(((0.5 + v[1] * SLOPE_SCALE).clamp(0.0, 1.0) * 255.0) as u8);
                data.push((v[2].clamp(0.0, 1.0) * 255.0) as u8);
                data.push(255);
            }
        }
    }
    info!("Tahiti: ocean spectrum, {FRAMES} frames of {SIZE}x{SIZE}, built in {:.1} s.", started.elapsed().as_secs_f32());
    let mut image = Image::new_uninit(
        Extent3d { width: SIZE as u32, height: SIZE as u32, depth_or_array_layers: FRAMES as u32 },
        TextureDimension::D2,
        TextureFormat::Rgba8Unorm,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.data = Some(data);
    image.texture_descriptor.mip_level_count = levels as u32;
    image.texture_view_descriptor = Some(TextureViewDescriptor {
        dimension: Some(TextureViewDimension::D2Array),
        ..default()
    });
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        mipmap_filter: ImageFilterMode::Linear,
        anisotropy_clamp: 8,
        ..default()
    });
    image
}
