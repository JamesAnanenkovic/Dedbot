//! Renders real app frames to PPM images without a window, for checking the
//! artwork: `DEDBOT_SHOTS=/some/dir cargo test -p dedbot-gui -- --ignored snapshots`

use std::collections::HashMap;

use eframe::egui::{self, Color32, Pos2, Rect, Vec2};
use dedbot::board::fen::parse_fen;
use dedbot::board::movegen::generate_legal;
use dedbot::board::move_to_uci;

use crate::{DedbotApp, Screen};

const SIZE: (usize, usize) = (1180, 760);

#[derive(Default)]
struct Renderer {
    ctx: egui::Context,
    textures: HashMap<egui::TextureId, egui::ColorImage>,
}

impl Renderer {
    fn render(&mut self, app: &mut DedbotApp, time: f64) -> Vec<u8> {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(SIZE.0 as f32, SIZE.1 as f32))),
            time: Some(time),
            ..Default::default()
        };
        let output = self.ctx.run_ui(input, |ui| app.frame(ui));
        for (id, deltas) in output.textures_delta.set.clone() {
            for delta in deltas {
            let egui::ImageData::Color(image) = delta.image;
            match delta.pos {
                None => {
                    self.textures.insert(id, (*image).clone());
                }
                Some([x, y]) => {
                    let target = self.textures.get_mut(&id).expect("texture");
                    for row in 0..image.resolution()[1] {
                        for col in 0..image.resolution()[0] {
                            target[(x + col, y + row)] = image[(col, row)];
                        }
                    }
                }
            }
            }
        }

        let mut pixels = vec![[0.0f32; 3]; SIZE.0 * SIZE.1];
        for clipped in self.ctx.tessellate(output.shapes, output.pixels_per_point) {
            let egui::epaint::Primitive::Mesh(mesh) = clipped.primitive else {
                continue;
            };
            let texture = &self.textures[&mesh.texture_id];
            for triangle in mesh.indices.chunks(3) {
                let v = [0, 1, 2].map(|i| mesh.vertices[triangle[i] as usize]);
                let edge = |a: Pos2, b: Pos2, p: Pos2| (b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x);
                let area = edge(v[0].pos, v[1].pos, v[2].pos);
                if area.abs() < 1e-6 {
                    continue;
                }
                let bounds = Rect::from_points(&[v[0].pos, v[1].pos, v[2].pos]).intersect(clipped.clip_rect);
                for y in bounds.top().max(0.0) as usize..(bounds.bottom().ceil().max(0.0) as usize).min(SIZE.1) {
                    for x in bounds.left().max(0.0) as usize..(bounds.right().ceil().max(0.0) as usize).min(SIZE.0) {
                        let p = Pos2::new(x as f32 + 0.5, y as f32 + 0.5);
                        let w = [
                            edge(v[1].pos, v[2].pos, p) / area,
                            edge(v[2].pos, v[0].pos, p) / area,
                            edge(v[0].pos, v[1].pos, p) / area,
                        ];
                        if w.iter().any(|&k| k < -1e-4) {
                            continue;
                        }
                        let mix = |f: &dyn Fn(usize) -> f32| w[0] * f(0) + w[1] * f(1) + w[2] * f(2);
                        let u = mix(&|i| v[i].uv.x);
                        let vv = mix(&|i| v[i].uv.y);
                        let texel: Color32 = texture[(
                            ((u * texture.resolution()[0] as f32) as usize).min(texture.resolution()[0] - 1),
                            ((vv * texture.resolution()[1] as f32) as usize).min(texture.resolution()[1] - 1),
                        )];
                        let src: [f32; 4] = std::array::from_fn(|c| {
                            mix(&|i| v[i].color.to_array()[c] as f32) * texel.to_array()[c] as f32 / 255.0
                        });
                        let dst = &mut pixels[y * SIZE.0 + x];
                        for c in 0..3 {
                            dst[c] = src[c] + dst[c] * (1.0 - src[3] / 255.0);
                        }
                    }
                }
            }
        }
        pixels.iter().flat_map(|p| p.map(|c| c.clamp(0.0, 255.0) as u8)).collect()
    }

    /// Runs a few frames so animations and layout settle, then saves the last.
    fn save(&mut self, app: &mut DedbotApp, time: f64, name: &str) {
        for i in (1..8).rev() {
            self.render(app, time - i as f64 * 0.05);
        }
        let rgb = self.render(app, time);
        let dir = std::env::var("DEDBOT_SHOTS").expect("set DEDBOT_SHOTS to a directory");
        let mut file = format!("P6 {} {} 255\n", SIZE.0, SIZE.1).into_bytes();
        file.extend(rgb);
        std::fs::write(format!("{dir}/{name}.ppm"), file).expect("write snapshot");
    }
}

fn play(app: &mut DedbotApp, uci: &str, now: f32) {
    let mv = generate_legal(&mut app.position.clone())
        .into_iter()
        .find(|m| move_to_uci(m) == uci)
        .expect("legal move");
    app.apply_move_common(mv, now);
}

#[test]
#[ignore]
fn snapshots() {
    let mut r = Renderer::default();
    crate::fonts::install(&r.ctx);

    let mut app = DedbotApp::fresh_with_dialogue();
    app.screen = Screen::Welcome;
    r.save(&mut app, 1.0, "welcome");

    app.screen = Screen::Intro;
    app.intro.start(100.0);
    for (name, t) in [
        ("intro1", 4.0),
        ("intro2_walk", 8.5),
        ("intro2", 14.5),
        ("intro3_arrive", 28.4),
        ("intro3", 53.8),
        ("intro4_shake", 69.5),
        ("intro4", 78.0),
    ] {
        r.save(&mut app, 100.0 + t, name);
    }

    let mut app = DedbotApp::fresh_with_dialogue();
    app.reset_game_at(200.0);
    r.save(&mut app, 203.0, "game_idle");

    // Death's turn: watch the hand carry, capture and castle.
    let scenes: [(&str, &str, &str, &[f32]); 4] = [
        ("move", "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1", "e7e5", &[0.3, 0.75]),
        ("capture", "rnbqkbnr/ppp1pppp/8/3p4/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 2", "d5e4", &[0.55, 1.65]),
        ("castle", "r3k2r/pppppppp/8/8/8/8/PPPPPPPP/R3K2R b KQkq - 0 1", "e8g8", &[1.6]),
        ("check", "4k3/8/8/8/8/8/r7/4K3 b - - 0 1", "a2a1", &[3.0]),
    ];
    for (name, fen, uci, times) in scenes {
        for (i, &t) in times.iter().enumerate() {
            let mut app = DedbotApp::fresh_with_dialogue();
            app.position = parse_fen(fen).unwrap();
            app.refresh();
            play(&mut app, uci, 300.0);
            r.save(&mut app, 300.0 + t as f64, &format!("{name}{i}"));
        }
    }

    for (name, event) in [
        ("thinking", None),
        ("victory", Some(crate::GameEvent::CheckmateDedbotWins)),
        ("defeat", Some(crate::GameEvent::CheckmateHumanWins)),
    ] {
        let mut app = DedbotApp::fresh_with_dialogue();
        app.reset_game_at(400.0);
        app.game_over = true;
        match event {
            Some(event) => app.character.react(event, 400.0),
            None => app.character.react(crate::GameEvent::HumanBlunder, 400.0),
        }
        for i in 0..60 {
            app.character.update(400.0 + i as f32 * 0.05, 5, true, false);
        }
        r.save(&mut app, 403.5, if event.is_none() { "amused" } else { name });
    }

    // The checkmate cinematic.
    let mut app = DedbotApp::fresh_with_dialogue();
    app.finale.start(500.0);
    r.save(&mut app, 502.0, "finale_dark");
    r.save(&mut app, 504.1, "finale_white");
}
