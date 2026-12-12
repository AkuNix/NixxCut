// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Jareer and Concat contributors

//! A title's motion, as one shader pass over its painted picture.
//!
//! Every kind is a whole-title move: the layer is sampled through an inverse
//! transform, so nothing bleeds between words and nothing is cut at a word's
//! box. `stagger` stays per word, but only where it is honest without a draw
//! per word: the words fade or type in one after another. Moving words apart
//! is a layout change, which would need a draw per word; see `TitleMotion`.
//!
//! The pass reads the clip's own clock, so it plays the same wherever the
//! title sits and however long it is: `frame.clip_time` and
//! `frame.clip_duration` are already the shader contract. Its parameters are
//! numbers, laid out like a package's, so the renderer needs no special case.

use std::collections::BTreeMap;
use std::sync::{Arc, OnceLock};

use nixxcut_core::shader::{RevealMap, ShaderPass};
use nixxcut_effects::manifest::{Manifest, Meta, Param, Wgsl};
use nixxcut_effects::shader::Shader;
use nixxcut_project::model::{MotionKind, TitleMotion};

const ID: &str = "nixxcut.title-motion";

/// The pass for `motion`, or none when the title is still. The reveal map is
/// the same one the effects read, so a typewriter or a staggered fade knows
/// the words' order and each word's own patch.
pub fn title_motion_pass(
    motion: &TitleMotion,
    reveal_map: Option<Arc<RevealMap>>,
) -> Option<ShaderPass> {
    if motion.is_off() {
        return None;
    }
    let shader = shader();
    let manifest = manifest();
    let values = values_of(motion);
    Some(shader.pass(&values, &manifest.params, 1.0, None, reveal_map))
}

fn shader() -> &'static Shader {
    static SHADER: OnceLock<Shader> = OnceLock::new();
    SHADER.get_or_init(|| {
        Shader::compile(&manifest(), BODY).expect("the built-in title motion shader compiles")
    })
}

fn manifest() -> Manifest {
    let param = |key: &str, min: f64, max: f64, default: f64| Param {
        key: key.to_owned(),
        label: key.to_owned(),
        group: String::new(),
        kind: Default::default(),
        min,
        max,
        default,
        step: 0.0,
        unit: String::new(),
        animate: false,
        values: Vec::new(),
        labels: Vec::new(),
    };
    Manifest {
        format: 2,
        effect: Meta {
            id: ID.to_owned(),
            name: "Title motion".to_owned(),
            kind: nixxcut_effects::manifest::Kind::Effect,
            category: String::new(),
            shelves: Vec::new(),
            version: 1,
            intensity: None,
            aliases: Vec::new(),
            order: 0,
            description: String::new(),
        },
        params: vec![
            param("enter_kind", 0.0, 32.0, 0.0),
            param("exit_kind", 0.0, 32.0, 0.0),
            param("loop_kind", 0.0, 32.0, 0.0),
            param("amount", 0.0, 0.5, 0.06),
            param("speed", 0.0, 5.0, 0.5),
            param("stagger", 0.0, 1.0, 0.25),
            param("enter_duration", 0.0, 30.0, 0.5),
            param("exit_duration", 0.0, 30.0, 0.5),
        ],
        ffmpeg: None,
        wgsl: Some(Wgsl {
            entry: "title-motion.wgsl".to_owned(),
            passes: Vec::new(),
            space: nixxcut_effects::manifest::Space::Linear,
        }),
        transition: None,
        lut: None,
        card: None,
        replaces: Vec::new(),
    }
}

/// The kind as the shader's numeric table spells it: its place in
/// [`MotionKind::ALL`], which is the table's order. A kind not drawn yet is
/// a no-op there, which is right for one the shader leaves alone.
fn code(kind: MotionKind) -> f64 {
    kind.index() as f64
}

fn values_of(motion: &TitleMotion) -> BTreeMap<String, f64> {
    BTreeMap::from([
        ("enter_kind".to_owned(), code(motion.enter)),
        ("exit_kind".to_owned(), code(motion.exit)),
        ("loop_kind".to_owned(), code(motion.looping)),
        ("amount".to_owned(), motion.amount),
        ("speed".to_owned(), motion.loop_speed),
        ("stagger".to_owned(), motion.stagger),
        ("enter_duration".to_owned(), motion.enter_duration),
        ("exit_duration".to_owned(), motion.exit_duration),
    ])
}

/// The shader's body: it declares `Params` and `effect`, and the host's
/// prelude supplies the frame, the picture and the reveal map.
///
/// ponytail: the pivot is the frame's centre. A pass sees the composited
/// picture, not the title's own box, so an off-centre title orbits a little
/// when it spins; at the angles allowed here (≤6°) that error is under 1% of
/// the frame. Give the pass the title's box if a future move needs more.
const BODY: &str = r#"
struct Params {
    enter_kind: f32,
    exit_kind: f32,
    loop_kind: f32,
    amount: f32,
    speed: f32,
    stagger: f32,
    enter_duration: f32,
    exit_duration: f32,
}

const KIND_FADE: f32 = 1.0;
const KIND_RISE: f32 = 2.0;
const KIND_DROP: f32 = 3.0;
const KIND_SLIDE_UP: f32 = 4.0;
const KIND_SLIDE_DOWN: f32 = 5.0;
const KIND_SLIDE_LEFT: f32 = 6.0;
const KIND_SLIDE_RIGHT: f32 = 7.0;
const KIND_ZOOM_IN: f32 = 8.0;
const KIND_ZOOM_OUT: f32 = 9.0;
const KIND_POP: f32 = 10.0;
const KIND_SPIN: f32 = 11.0;
const KIND_TYPEWRITER: f32 = 12.0;
const KIND_WAVE: f32 = 13.0;
const KIND_SWAY: f32 = 14.0;
const KIND_PULSE: f32 = 15.0;
const KIND_WIPE: f32 = 16.0;
const KIND_BLUR_IN: f32 = 17.0;
const KIND_FLIP: f32 = 18.0;
const KIND_SWING: f32 = 19.0;
const KIND_SQUASH: f32 = 20.0;
const KIND_JITTER: f32 = 21.0;

const TAU: f32 = 6.2831855;

fn out_ease(x: f32) -> f32 {
    let t = clamp(x, 0.0, 1.0);
    let u = 1.0 - t;
    return 1.0 - u * u * u;
}

fn back_ease(x: f32) -> f32 {
    let t = clamp(x, 0.0, 1.0);
    let s = 1.70158;
    let u = t - 1.0;
    return 1.0 + (s + 1.0) * u * u * u + s * u * u;
}

fn turn(v: vec2<f32>, a: f32) -> vec2<f32> {
    let c = cos(a);
    let s = sin(a);
    return vec2<f32>(c * v.x - s * v.y, s * v.x + c * v.y);
}

fn soft(uv: vec2<f32>, reach: f32) -> vec4<f32> {
    if (reach <= 0.0) {
        return sample(uv);
    }
    let step = vec2<f32>(reach);
    let c = sample(uv) * 0.4;
    let s = sample(uv + vec2<f32>(step.x, 0.0))
        + sample(uv - vec2<f32>(step.x, 0.0))
        + sample(uv + vec2<f32>(0.0, step.y))
        + sample(uv - vec2<f32>(0.0, step.y));
    return c + s * 0.15;
}

fn word_hold(uv: vec2<f32>, at: f32) -> f32 {
    if (params.stagger <= 0.0) {
        return clamp(at, 0.0, 1.0);
    }
    let order = reveal_order(uv);
    return clamp(at * (1.0 + params.stagger) - order * params.stagger, 0.0, 1.0);
}

fn typed(uv: vec2<f32>, at: f32) -> f32 {
    let order = reveal_order(uv);
    let span = max(1.0 - params.stagger, 0.05);
    return smoothstep(0.0, 1.0, clamp((at - order * params.stagger) / span, 0.0, 1.0));
}

fn effect(uv: vec2<f32>) -> vec4<f32> {
    let d = frame.clip_duration;
    let t = frame.clip_time;
    var offset = vec2<f32>(0.0, 0.0);
    var size = 1.0;
    var tall = 1.0;
    var angle = 0.0;
    var blur = 0.0;
    var alpha = 1.0;

    let has_enter = params.enter_kind >= 0.5 && params.enter_duration > 0.0;
    let pe = select(1.0, clamp(t / max(params.enter_duration, 1e-3), 0.0, 1.0), has_enter);
    let e = out_ease(pe);
    let settle = 1.0 - e;

    if (has_enter) {
        if (params.enter_kind == KIND_RISE || params.enter_kind == KIND_SLIDE_UP) {
            offset.y = params.amount * settle;
        } else if (params.enter_kind == KIND_DROP || params.enter_kind == KIND_SLIDE_DOWN) {
            offset.y = -params.amount * settle;
        } else if (params.enter_kind == KIND_SLIDE_LEFT) {
            offset.x = params.amount * settle;
        } else if (params.enter_kind == KIND_SLIDE_RIGHT) {
            offset.x = -params.amount * settle;
        } else if (params.enter_kind == KIND_ZOOM_IN) {
            size = 1.0 - 0.10 * settle;
        } else if (params.enter_kind == KIND_ZOOM_OUT) {
            size = 1.0 + 0.10 * settle;
        } else if (params.enter_kind == KIND_POP) {
            size = 0.94 + 0.06 * back_ease(pe);
        } else if (params.enter_kind == KIND_SPIN) {
            angle = -0.10 * settle;
        } else if (params.enter_kind == KIND_SWING) {
            angle = -0.14 * settle;
        } else if (params.enter_kind == KIND_FLIP) {
            tall = mix(0.04, 1.0, e);
            alpha *= smoothstep(0.0, 0.35, pe);
        } else if (params.enter_kind == KIND_SQUASH) {
            size = 1.0 + 0.12 * settle;
            tall = 1.0 - 0.12 * settle;
        } else if (params.enter_kind == KIND_JITTER) {
            offset.x = 0.0025 * settle * sin(t * 71.0);
            offset.y = 0.0025 * settle * sin(t * 53.0 + 1.7);
        } else if (params.enter_kind == KIND_BLUR_IN) {
            blur = 0.006 * settle;
        }

        if (params.enter_kind == KIND_TYPEWRITER) {
            alpha *= typed(uv, pe);
        } else if (params.enter_kind == KIND_WIPE) {
            alpha *= smoothstep(uv.x - 0.05, uv.x + 0.02, pe);
        } else if (params.enter_kind == KIND_FADE) {
            alpha *= smoothstep(0.0, 1.0, word_hold(uv, pe));
        } else {
            alpha *= smoothstep(0.0, 1.0, pe);
        }
    }

    let has_exit = params.exit_kind >= 0.5 && params.exit_duration > 0.0;
    let q = select(1.0, clamp((d - t) / max(params.exit_duration, 1e-3), 0.0, 1.0), has_exit);
    let exit = 1.0 - out_ease(q);

    if (has_exit) {
        let kind = params.exit_kind;
        if (kind == KIND_RISE || kind == KIND_SLIDE_UP) {
            offset.y -= params.amount * exit;
        } else if (kind == KIND_DROP || kind == KIND_SLIDE_DOWN) {
            offset.y += params.amount * exit;
        } else if (kind == KIND_SLIDE_LEFT) {
            offset.x -= params.amount * exit;
        } else if (kind == KIND_SLIDE_RIGHT) {
            offset.x += params.amount * exit;
        } else if (kind == KIND_ZOOM_IN) {
            size *= 1.0 - 0.10 * exit;
        } else if (kind == KIND_ZOOM_OUT) {
            size *= 1.0 + 0.10 * exit;
        } else if (kind == KIND_SPIN) {
            angle += 0.10 * exit;
        } else if (kind == KIND_FLIP) {
            tall *= mix(0.04, 1.0, q);
        }

        if (kind == KIND_FADE) {
            alpha *= smoothstep(0.0, 1.0, word_hold(uv, q));
        } else if (kind == KIND_WIPE) {
            alpha *= smoothstep(uv.x + 0.02, uv.x - 0.05, q);
        } else if (kind == KIND_TYPEWRITER) {
            alpha *= typed(uv, clamp((q - params.stagger) / max(1.0 - params.stagger, 0.05), 0.0, 1.0));
        } else {
            alpha *= smoothstep(0.0, 1.0, q);
        }
    }

    if (params.loop_kind == KIND_WAVE) {
        offset.y += params.amount * 0.30 * sin(TAU * params.speed * t);
    } else if (params.loop_kind == KIND_SWAY) {
        angle += 0.018 * sin(TAU * params.speed * t);
    } else if (params.loop_kind == KIND_PULSE) {
        size *= 1.0 + 0.008 * sin(TAU * params.speed * t);
    } else if (params.loop_kind == KIND_JITTER) {
        offset.x += 0.0015 * sin(t * 37.0);
        offset.y += 0.0015 * sin(t * 43.0 + 0.9);
    }

    let pivot = vec2<f32>(0.5, 0.5) + offset;
    let local = turn(uv - pivot, -angle) / vec2<f32>(max(size, 0.02), max(size * tall, 0.02));
    let at = vec2<f32>(0.5, 0.5) + local;
    let c = soft(at, blur);
    return vec4<f32>(c.rgb, c.a * clamp(alpha, 0.0, 1.0));
}
"#;

#[cfg(test)]
mod tests {
    use super::*;

    fn motion(enter: MotionKind, exit: MotionKind, looping: MotionKind) -> TitleMotion {
        TitleMotion {
            enter,
            exit,
            looping,
            ..TitleMotion::default()
        }
    }

    #[test]
    fn a_moving_title_gets_a_pass_and_a_still_one_gets_none() {
        assert!(title_motion_pass(&TitleMotion::default(), None).is_none());
        let pass = title_motion_pass(
            &motion(MotionKind::Rise, MotionKind::None, MotionKind::None),
            None,
        )
        .expect("a titled move has a pass");
        assert!(pass.source.contains("fn effect"));
        assert!(pass.params.len() >= ShaderPass::MIN_PARAMS);
        assert_eq!(pass.values["enter_kind"], 2.0);
    }

    #[test]
    fn every_kind_has_a_code_inside_the_shader_table() {
        for kind in [
            MotionKind::None,
            MotionKind::Fade,
            MotionKind::Rise,
            MotionKind::Drop,
            MotionKind::SlideUp,
            MotionKind::SlideDown,
            MotionKind::SlideLeft,
            MotionKind::SlideRight,
            MotionKind::ZoomIn,
            MotionKind::ZoomOut,
            MotionKind::Pop,
            MotionKind::Spin,
            MotionKind::Typewriter,
            MotionKind::Wave,
            MotionKind::Sway,
            MotionKind::Pulse,
            MotionKind::Wipe,
            MotionKind::BlurIn,
            MotionKind::Flip,
            MotionKind::Swing,
            MotionKind::Squash,
            MotionKind::Jitter,
        ] {
            let code = code(kind);
            assert!((0.0..=21.0).contains(&code), "{kind:?} has code {code}");
        }
    }
}
