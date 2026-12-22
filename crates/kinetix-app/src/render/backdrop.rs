/*
 * Copyright 2026 Julien Bombled
 *
 * Licensed under the Apache License, Version 2.0 (the "License");
 * you may not use this file except in compliance with the License.
 * You may obtain a copy of the License at
 *
 *     http://www.apache.org/licenses/LICENSE-2.0
 *
 * Unless required by applicable law or agreed to in writing, software
 * distributed under the License is distributed on an "AS IS" BASIS,
 * WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
 * See the License for the specific language governing permissions and
 * limitations under the License.
 */

//! Backdrop of a frame: the painted image of the screen when there is one, else the nebula
//! shader, with the starfield on top.

use super::rgba;
use super::world::worlds;
use crate::tuning::*;
use crate::vfx::Starfield;
use kinetix_core::config::ThemeDef;
use kinetix_core::physics::GameWorld;
use macroquad::prelude::*;

/// Art files compiled into the native build (the web build downloads them from `art/`). Keep in
/// step with `assets/art/`: a test compares both.
#[cfg(not(target_arch = "wasm32"))]
const EMBEDDED_ART: &[(&str, &[u8])] = &[];

enum SlotState {
    Loading(Pending),
    Ready(Texture2D),
    Missing,
}

/// Bytes of a file being downloaded; `None` until the request ends.
#[cfg(target_arch = "wasm32")]
type Pending = std::sync::Arc<std::sync::Mutex<Option<Option<Vec<u8>>>>>;
#[cfg(not(target_arch = "wasm32"))]
type Pending = Option<&'static [u8]>;

#[cfg(target_arch = "wasm32")]
fn request(name: &str) -> Pending {
    let pending = Pending::default();
    let sink = pending.clone();
    let path = format!("art/{name}");
    macroquad::experimental::coroutines::start_coroutine(async move {
        let bytes = load_file(&path).await.ok();
        if let Ok(mut slot) = sink.lock() {
            *slot = Some(bytes);
        }
    });
    pending
}

#[cfg(not(target_arch = "wasm32"))]
fn request(name: &str) -> Pending {
    EMBEDDED_ART
        .iter()
        .find(|(file, _)| *file == name)
        .map(|&(_, bytes)| bytes)
}

fn decode(bytes: &[u8]) -> SlotState {
    match Image::from_file_with_format(bytes, None) {
        Ok(image) => {
            let texture = Texture2D::from_image(&image);
            texture.set_filter(FilterMode::Linear);
            SlotState::Ready(texture)
        }
        Err(_) => SlotState::Missing,
    }
}

/// `None` while the download runs, so the caller keeps waiting.
#[cfg(target_arch = "wasm32")]
fn poll(pending: &Pending) -> Option<SlotState> {
    let done = pending.lock().ok()?.take()?;
    Some(done.map_or(SlotState::Missing, |bytes| decode(&bytes)))
}

#[cfg(not(target_arch = "wasm32"))]
fn poll(pending: &Pending) -> Option<SlotState> {
    Some(pending.map_or(SlotState::Missing, decode))
}

/// One image wanted by name.
#[derive(Default)]
struct Slot {
    name: Option<String>,
    state: Option<SlotState>,
}

impl Slot {
    /// Asks for `name`, dropping the previous image, and advances a running request.
    fn want(&mut self, name: &str) {
        if self.name.as_deref() != Some(name) {
            self.name = Some(name.to_owned());
            self.state = Some(SlotState::Loading(request(name)));
        }
        if let Some(SlotState::Loading(pending)) = &self.state {
            if let Some(done) = poll(pending) {
                self.state = Some(done);
            }
        }
    }

    fn texture(&self) -> Option<&Texture2D> {
        match &self.state {
            Some(SlotState::Ready(texture)) => Some(texture),
            _ => None,
        }
    }
}

/// Which screen the backdrop is drawn behind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ArtScene {
    Title,
    /// A campaign world, one based.
    World(usize),
    /// Boards outside the campaign have no painted art.
    None,
}

/// The painted images: the title one, the current world one and the current boss sprite.
#[derive(Default)]
pub(crate) struct BackdropArt {
    scene: Option<ArtScene>,
    title: Slot,
    world: Slot,
    boss: Slot,
}

impl BackdropArt {
    /// Selects the images of `scene`; `boss` tells whether a boss is on the board.
    pub(crate) fn update(&mut self, scene: ArtScene, boss: bool) {
        self.scene = Some(scene);
        match scene {
            ArtScene::Title => self.title.want(&worlds().title_background),
            ArtScene::World(number) => {
                if let Some(def) = worlds().get(number) {
                    self.world.want(&def.background);
                    if boss {
                        self.boss.want(&def.boss_image);
                    }
                }
            }
            ArtScene::None => {}
        }
    }

    /// Image and arena veil of the current scene, once it is ready.
    fn background(&self) -> Option<(&Texture2D, f32)> {
        match self.scene? {
            ArtScene::Title => Some((self.title.texture()?, worlds().title_dim)),
            ArtScene::World(number) => Some((self.world.texture()?, worlds().get(number)?.dim)),
            ArtScene::None => None,
        }
    }

    /// True when a painting replaces the nebula behind the current scene.
    pub(crate) fn painted(&self) -> bool {
        self.background().is_some()
    }

    /// Boss sprite of the current world, once it is ready.
    pub(crate) fn boss_sprite(&self) -> Option<&Texture2D> {
        match self.scene? {
            ArtScene::World(number)
                if self.boss.name.as_deref() == Some(&worlds().get(number)?.boss_image) =>
            {
                self.boss.texture()
            }
            _ => None,
        }
    }
}

/// Part of a `tex_w` x `tex_h` image that covers a `view_w` x `view_h` rect without distortion:
/// a centre crop, zoomed by `zoom` and shifted by `shift` (-1..=1) within the zoom margin.
pub(crate) fn cover_source(
    tex_w: f32,
    tex_h: f32,
    view_w: f32,
    view_h: f32,
    zoom: f32,
    shift: f32,
) -> Rect {
    let scale = (view_w / tex_w).max(view_h / tex_h) * zoom;
    let w = view_w / scale;
    let h = view_h / scale;
    let margin_x = (tex_w - w) * 0.5;
    let slack = margin_x.min(w * (zoom - 1.0) * 0.5);
    Rect::new(
        margin_x + slack * shift.clamp(-1.0, 1.0),
        (tex_h - h) * 0.5,
        w,
        h,
    )
}

/// Extra veil over the bright top edge of the paintings, fading out downwards.
fn draw_top_shade(width: f32, height: f32) {
    let band = height / ART_TOP_SHADE_STEPS as f32;
    for i in 0..ART_TOP_SHADE_STEPS {
        let fade = 1.0 - i as f32 / ART_TOP_SHADE_STEPS as f32;
        draw_rectangle(
            0.0,
            i as f32 * band,
            width,
            band,
            Color::new(0.0, 0.0, 0.0, ART_TOP_SHADE_ALPHA * fade),
        );
    }
}

/// Softens an edge of the arena veil: from `from` it fades out over `reach` (negative: upwards).
fn draw_veil_fade(width: f32, from: f32, reach: f32, alpha: f32) {
    let band = reach / ART_TOP_SHADE_STEPS as f32;
    for i in 0..ART_TOP_SHADE_STEPS {
        let fade = 1.0 - (i as f32 + 0.5) / ART_TOP_SHADE_STEPS as f32;
        let y = from + i as f32 * band;
        draw_rectangle(
            0.0,
            y.min(y + band),
            width,
            band.abs(),
            Color::new(0.0, 0.0, 0.0, alpha * fade),
        );
    }
}

pub(crate) struct Backdrop<'a> {
    pub(crate) world: &'a GameWorld,
    pub(crate) theme: &'a ThemeDef,
    pub(crate) nebula: &'a Material,
    pub(crate) starfield: &'a Starfield,
    pub(crate) art: &'a BackdropArt,
    pub(crate) view: Rect,
    pub(crate) time: f32,
    pub(crate) reduce_motion: bool,
}

pub(crate) fn draw_backdrop(ctx: &Backdrop) {
    let Backdrop {
        world,
        theme,
        nebula,
        starfield,
        art,
        view,
        time,
        reduce_motion,
    } = *ctx;
    let w = world.config.arena.width;
    let h = world.config.arena.height;
    let acc = rgba(theme.paddle_accent);

    if let Some((texture, dim)) = art.background() {
        let shift = if reduce_motion {
            0.0
        } else {
            (world.paddle_x / w - 0.5) * 2.0
        };
        let source = cover_source(
            texture.width(),
            texture.height(),
            view.w,
            view.h,
            ART_PARALLAX_ZOOM,
            shift,
        );
        draw_texture_ex(
            texture,
            view.x,
            view.y,
            WHITE,
            DrawTextureParams {
                dest_size: Some(vec2(view.w, view.h)),
                source: Some(source),
                ..Default::default()
            },
        );
        if art.scene == Some(ArtScene::Title) {
            // No playfield on the title: an even veil, with no visible edge.
            draw_rectangle(
                view.x,
                view.y,
                view.w,
                view.h,
                Color::new(0.0, 0.0, 0.0, dim),
            );
        } else {
            draw_rectangle(0.0, 0.0, w, h, Color::new(0.0, 0.0, 0.0, dim));
            draw_veil_fade(w, 0.0, -ART_VEIL_FEATHER, dim);
            draw_veil_fade(w, h, ART_VEIL_FEATHER, dim);
            draw_top_shade(w, h * ART_TOP_SHADE_RATIO);
        }
        starfield.draw(world.paddle_x, w, view, time, acc, ART_STAR_STRIDE);
        return;
    }

    let top = rgba(theme.bg_top);
    let bot = rgba(theme.bg_bottom);
    // GPU Procedural Nebula / Aurora Shader pass
    nebula.set_uniform(
        "u_params",
        vec4(
            time,
            world.paddle_x / w,
            0.0,
            (world.combo as f32 / 12.0).min(1.0),
        ),
    );
    nebula.set_uniform("u_col_top", vec4(top.r, top.g, top.b, 1.0));
    nebula.set_uniform("u_col_bot", vec4(bot.r, bot.g, bot.b, 1.0));
    nebula.set_uniform("u_col_acc", vec4(acc.r, acc.g, acc.b, 1.0));
    nebula.set_uniform(
        "u_rect",
        vec4(view.x / w, view.y / h, view.w / w, view.h / h),
    );

    gl_use_material(nebula);
    draw_rectangle(view.x, view.y, view.w, view.h, WHITE);
    gl_use_default_material();

    starfield.draw(world.paddle_x, w, view, time, acc, 1);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn the_embedded_table_lists_exactly_the_art_folder() {
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/art");
        let on_disk: BTreeSet<String> = std::fs::read_dir(folder)
            .into_iter()
            .flatten()
            .filter_map(Result::ok)
            .filter_map(|entry| entry.file_name().into_string().ok())
            .filter(|name| name.ends_with(".png"))
            .collect();
        let embedded: BTreeSet<String> = EMBEDDED_ART
            .iter()
            .map(|(name, _)| (*name).to_owned())
            .collect();
        assert_eq!(embedded, on_disk);
    }

    #[test]
    fn the_crop_keeps_the_aspect_and_stays_inside_the_image() {
        for (vw, vh) in [(1920.0_f32, 1080.0_f32), (390.0, 844.0), (2560.0, 720.0)] {
            for shift in [-1.0, 0.0, 1.0] {
                let r = cover_source(1600.0, 900.0, vw, vh, 1.06, shift);
                assert!((r.w / r.h - vw / vh).abs() < 1e-3);
                assert!(r.x >= -1e-3 && r.x + r.w <= 1600.0 + 1e-3);
                assert!(r.y >= -1e-3 && r.y + r.h <= 900.0 + 1e-3);
            }
        }
        let centred = cover_source(1600.0, 900.0, 1600.0, 900.0, 1.06, 0.0);
        assert!((centred.x + centred.w * 0.5 - 800.0).abs() < 1e-3);
        assert!(cover_source(1600.0, 900.0, 1600.0, 900.0, 1.06, 1.0).x > centred.x);
    }
}
