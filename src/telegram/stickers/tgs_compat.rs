//! Lottie operations used by Telegram emoji. Never evaluate expressions from a TGS.
use rasterlottie::{Animation, ShapeItem};
use serde_json::{Value, json};

pub(super) fn parse(source: &str) -> anyhow::Result<Animation> {
    let mut animation = Animation::from_json_str(source)?;
    for layer in animation.layers.iter_mut().chain(
        animation
            .assets
            .iter_mut()
            .flat_map(|asset| &mut asset.layers),
    ) {
        prepare_shapes(&mut layer.shapes);
    }
    Ok(animation)
}

// A stroke outside the group is specified in parent coordinates. The renderer
// inherits it inside the group and applies the child scale a second time.
// Only a single uniform, static scale can be undone with a scalar width.
fn parent_stroke(items: &mut [ShapeItem]) {
    let [group, stroke] = items else { return };
    if group.item_type != "gr" || stroke.item_type != "st" || stroke.hidden {
        return;
    }
    let Some(transform) = group
        .items
        .last()
        .filter(|i| i.item_type == "tr" && !i.hidden)
    else {
        return;
    };
    let Some(scale) = transform
        .size
        .as_ref()
        .filter(|s| s.expression.is_none())
        .and_then(|s| s.keyframes.as_ref())
        .and_then(Value::as_array)
    else {
        return;
    };
    let [x, y, ..] = scale.as_slice() else { return };
    let Some(percent) = x.as_f64().filter(|v| *v > 100. && x == y) else {
        return;
    };
    if let Some(width) = stroke
        .width
        .as_mut()
        .filter(|w| w.expression.is_none())
        .and_then(|w| w.keyframes.as_mut())
        && let Some(original) = width.as_f64()
    {
        *width = Value::from(original * 100. / percent);
    }
}

// A Lottie stroke with width zero disappears. tiny-skia instead renders
// a one-device-pixel hairline. Use positive sub-coverage at zero keyframes
// so interpolation remains continuous and still rounds to transparent.
fn zero_stroke(item: &mut ShapeItem) {
    if !matches!(item.item_type.as_str(), "st" | "gs") {
        return;
    }
    let Some(value) = item
        .width
        .as_mut()
        .filter(|w| w.expression.is_none())
        .and_then(|w| w.keyframes.as_mut())
    else {
        return;
    };
    if value.as_f64() == Some(0.) {
        item.hidden = true;
        return;
    }
    for frame in value.as_array_mut().into_iter().flatten() {
        for key in ["s", "e"] {
            if let Some(sample) = frame.get_mut(key) {
                let width = match sample {
                    Value::Array(values) => match values.first_mut() {
                        Some(v) => v,
                        None => continue,
                    },
                    width => width,
                };
                if width.as_f64() == Some(0.) {
                    *width = Value::from(0.0001);
                }
            }
        }
    }
}

// In a single Lottie fill, opposite winding cuts a hole in the outer shape.
// rasterlottie otherwise paints each contour independently, losing the hole.
// Mode 1 combines the paths before filling, preserving their animated vertices.
fn prepare_shapes(items: &mut Vec<ShapeItem>) {
    parent_stroke(items);
    for item in items.iter_mut() {
        zero_stroke(item);
        // Some Telegram group icons carry unused After Effects expressions on the
        // skew of a non-skewed group. Read the exported constants like rlottie,
        // without evaluating the payload or discarding animated transforms.
        if item.item_type == "tr"
            && let Some(skew) = item.skew.as_mut()
            && skew.animated == Some(0)
            && skew.keyframes.as_ref().and_then(Value::as_f64) == Some(0.)
        {
            skew.expression = None;
            // A rotation of the skew axis has no effect at zero skew.
            item.skew_axis = None;
        }
        if !item.items.is_empty() {
            prepare_shapes(&mut item.items);
        }
    }
    let n = items
        .iter()
        .take_while(|item| item.item_type == "sh" && !item.hidden)
        .count();
    // A companion stroke uses the same compound path. Do not merge across
    // geometry, modifiers or multiple distinct fills.
    let paints = match &items[n..] {
        [paints @ .., tail] if tail.item_type == "tr" => paints,
        paints => paints,
    };
    let fill = match paints {
        [fill] => fill,
        [stroke, fill] if stroke.item_type == "st" => fill,
        [fill, stroke] if stroke.item_type == "st" => fill,
        _ => return,
    };
    if n < 2
        || fill.item_type != "fl"
        || fill.hidden
        || (fill.extra.get("r") == Some(&Value::from(2)) && n != 2)
    {
        return;
    }
    items.insert(
        n,
        ShapeItem {
            item_type: "mm".into(),
            extra: [("mm".into(), Value::from(1))].into(),
            ..Default::default()
        },
    );
}

pub(crate) fn reduce(source: &str) -> Option<String> {
    let mut root: Value = serde_json::from_str(source).ok()?;
    let mut changed = false;
    for layer in root.get_mut("layers")?.as_array_mut()? {
        if let Some(shapes) = layer.get_mut("shapes") {
            changed |= reduce_shapes(shapes);
        }
        if let Some(pos) = layer.pointer_mut("/ks/p")
            && let Some(merged) = combine_position(pos)
        {
            *pos = merged;
            changed = true;
        }
    }
    changed.then(|| root.to_string())
}

// Some group icons (for instance Telegram's party cone) apply Intersect
// to a lone transformed path. The path remains in its original group, so
// its animated local transform and the enclosing group's fill stay intact.
fn single_path(item: &Value) -> bool {
    if item["hd"] == true { return false; }
    match item["ty"].as_str() {
        Some("sh") => true,
        Some("gr") => match item["it"].as_array().map(Vec::as_slice) {
            Some([child, transform]) if transform["ty"] == "tr" => single_path(child),
            Some([child]) => single_path(child),
            _ => false,
        },
        _ => false,
    }
}

fn reduce_shapes(shapes: &mut Value) -> bool {
    let Some(items) = shapes.as_array_mut() else {
        return false;
    };
    // "Merge" acting on a single path is an identity operation. Boolean
    // operations on several paths must be left to a renderer that supports them.
    let mut changed =
        items.len() >= 2 && single_path(&items[0]) && items[1]["ty"] == "mm"
            && matches!(items[1]["mm"].as_i64(),Some(1 | 4));
    if changed {
        items.remove(1);
    }
    for item in items {
        if let Some(group) = item.get_mut("it") {
            changed |= reduce_shapes(group);
        }
    }
    changed
}

// An exported split position may have a key for every frame on both axes,
// even though one is constant. Keep the moving axis' timing, easing and hold flags.
fn combine_position(pos: &Value) -> Option<Value> {
    if pos["s"] != true || pos.get("z").is_some() {
        return None;
    }
    let (x, y) = (&pos["x"], &pos["y"]);
    if x["a"] != 1 || y["a"] != 1 || x.get("x").is_some() || y.get("x").is_some() {
        return None;
    }
    let (xs, ys) = (x["k"].as_array()?, y["k"].as_array()?);
    if xs.len() != ys.len() || xs.is_empty() {
        return None;
    }
    let static_axis = |axis: &[Value]| {
        let value = axis[0]["s"][0].as_f64()?;
        axis.iter()
            .all(|key| key["s"][0].as_f64() == Some(value))
            .then_some(value)
    };
    let use_y = static_axis(xs).is_some();
    if !use_y {
        static_axis(ys)?;
    }
    let mut keys = Vec::with_capacity(ys.len());
    for (a, b) in xs.iter().zip(ys) {
        if a.get("t")? != b.get("t")? || a.get("e").is_some() || b.get("e").is_some() {
            return None;
        }
        let mut key = if use_y { b.clone() } else { a.clone() };
        key["s"] = json!([a["s"][0].as_f64()?, b["s"][0].as_f64()?]);
        keys.push(key);
    }
    Some(json!({"a":1,"k":keys}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inherited_outline_is_measured_in_the_parent_space() {
        let source = json!({"fr":30,"ip":0,"op":30,"w":80,"h":80,"layers":[
            {"ty":4,"ind":1,"shapes":[
                {"ty":"gr","it":[
                    {"ty":"gr","it":[
                        {"ty":"rc","s":{"k":[1,1]},"p":{"k":[1,1]},"r":{"k":0}},
                        {"ty":"fl","c":{"k":[1,1,1,1]},"o":{"k":100}},
                        {"ty":"tr","p":{"k":[0,0]}}
                    ]},
                    {"ty":"tr","s":{"k":[4000,4000]}}
                ]},
                {"ty":"st","w":{"k":12},"c":{"k":[1,1,1,1]},"o":{"k":100}}
            ]}
        ]});
        let render = |source: &Value| {
            let animation = parse(&source.to_string()).unwrap();
            rasterlottie::Renderer::default()
                .render_frame(&animation, 0., Default::default())
                .unwrap()
        };
        let frame = render(&source);
        let alpha = |x| frame.pixels[(40 * 80 + x) * 4 + 3];
        assert_eq!(alpha(40usize), 255);
        assert_eq!(alpha(16), 255);
        assert_eq!(alpha(10), 0);
        let mut irregular = source;
        irregular["layers"][0]["shapes"][0]["it"][1]["s"]["k"] = json!([4000, 100]);
        let animation = parse(&irregular.to_string()).unwrap();
        assert_eq!(
            animation.layers[0].shapes[1]
                .width
                .as_ref()
                .unwrap()
                .keyframes,
            Some(json!(12))
        );
    }

    #[test]
    fn nested_emoji_holes_stay_transparent_through_playback() {
        let contour = |v: [[i32; 2]; 4]| {
            let tangents = [[0, 0]; 4];
            json!({"ty":"sh","ks":{"a":0,"k":{"v":v,"c":true,"i":tangents,"o":tangents}}})
        };
        for stroke_at in [None, Some(2), Some(3)] {
            let mut group = json!({"ty":"gr","it":[
                contour([[1,1],[19,1],[19,19],[1,19]]),
                contour([[6,6],[6,14],[14,14],[14,6]]),
                {"ty":"fl","c":{"k":[1,1,1,1]},"o":{"k":100}},
                {"ty":"tr","p":{"k":[0,0]}}
            ]});
            if let Some(index) = stroke_at {
                group["it"].as_array_mut().unwrap().insert(
                    index,
                    json!({
                        "ty":"st","w":{"k":2},"c":{"k":[1,1,1,1]},"o":{"k":100}
                    }),
                );
            }
            let source = json!({"fr":30,"ip":0,"op":30,"w":20,"h":20,
                "layers":[{"ty":0,"ind":1,"refId":"art","w":20,"h":20}],
                "assets":[{"id":"art","layers":[{"ty":4,"ind":1,"shapes":[group]}]}]
            });
            let animation = parse(&source.to_string()).unwrap();
            let prepared = rasterlottie::Renderer::default()
                .prepare(&animation)
                .unwrap();
            for time in [0., 15., 29.] {
                let frame = prepared.render_frame(time, Default::default()).unwrap();
                assert_eq!(frame.pixels[(3 * 20 + 3) * 4 + 3], 255);
                assert_eq!(frame.pixels[(10 * 20 + 10) * 4 + 3], 0);
                assert_eq!(
                    frame.pixels[(10 * 20 + 6) * 4 + 3],
                    if stroke_at.is_some() { 255 } else { 0 }
                );
            }
        }
    }

    #[test]
    fn emoji_group_keeps_position_keyframes_and_never_evaluates_skew() {
        let mut source = json!({"fr":30,"ip":0,"op":30,"w":32,"h":32,
            "layers":[{"ty":4,"ind":1,"shapes":[{"ty":"gr","it":[
                {"ty":"el","s":{"k":[8,8]},"p":{"k":[0,0]}},
                {"ty":"fl","c":{"k":[1,1,1,1]},"o":{"k":100}},
                {"ty":"tr",
                    "p":{"a":1,"k":[{"t":0,"s":[8,8],"h":1},{"t":15,"s":[24,24],"h":1}]},
                    "sk":{"a":0,"k":0,"x":"unsupported"},
                    "sa":{"a":0,"k":0,"x":"unsupported"}
                }
            ]}]}]
        });
        let parse_value = |s: &Value| parse(&s.to_string()).unwrap();
        let animation = parse_value(&source);
        let renderer = rasterlottie::Renderer::default()
            .prepare(&animation)
            .unwrap();
        for (time, center, empty) in [(0., 8usize, 24usize), (29., 24, 8)] {
            let frame = renderer.render_frame(time, Default::default()).unwrap();
            assert_eq!(frame.pixels[(center * 32 + center) * 4 + 3], 255);
            assert_eq!(frame.pixels[(empty * 32 + empty) * 4 + 3], 0);
        }
        source["layers"][0]["shapes"][0]["it"][2]["sk"]["k"] = json!(4);
        let animation = parse_value(&source);
        assert_eq!(
            animation.layers[0].shapes[0].items[2]
                .skew
                .as_ref()
                .unwrap()
                .keyframes,
            Some(json!(4))
        );
    }

    #[test]
    fn intersection_of_one_transformed_path_keeps_the_transform() {
        let path = json!({"ty":"gr","it":[{"ty":"sh"},{"ty":"tr","s":{"a":1,"k":[{"t":0,"s":[85,90]}]}}]});
        let mut items = json!([path,{"ty":"mm","mm":4},{"ty":"fl"},{"ty":"tr"}]);
        assert!(reduce_shapes(&mut items));
        assert_eq!(items, json!([path,{"ty":"fl"},{"ty":"tr"}]));
        let mut two = json!([{"ty":"gr","it":[{"ty":"sh"},{"ty":"sh"},{"ty":"tr"}]},{"ty":"mm","mm":4},{"ty":"fl"}]);
        assert!(!reduce_shapes(&mut two));
    }
    #[test]
    fn single_path_merge_only() {
        let mut one = json!([{"ty":"gr","it":[{"ty":"sh"},{"ty":"mm","mm":1},{"ty":"fl"}]}]);
        assert!(reduce_shapes(&mut one));
        assert_eq!(one[0]["it"], json!([{"ty":"sh"},{"ty":"fl"}]));
        let mut two = json!([{"ty":"sh"},{"ty":"sh"},{"ty":"mm","mm":1}]);
        assert!(!reduce_shapes(&mut two));
        let mut difference = json!([{"ty":"sh"},{"ty":"mm","mm":3}]);
        assert!(!reduce_shapes(&mut difference));
    }

    #[test]
    fn split_position_preserves_easing_and_rejects_mismatched_axes() {
        let mut pos = json!({"s":true,
            "x":{"a":1,"k":[{"t":0,"s":[102.4]},{"t":1,"s":[102.4]}]},
            "y":{"a":1,"k":[{"t":0,"s":[300.5],"o":{"x":[0.167]}},{"t":1,"s":[290.1]}]}
        });
        let reduced = combine_position(&pos).unwrap();
        assert_eq!(reduced["k"][0]["o"], pos["y"]["k"][0]["o"]);
        assert_eq!(reduced["k"][1]["s"], json!([102.4, 290.1]));
        pos["x"]["k"][1]["t"] = json!(2);
        assert!(combine_position(&pos).is_none());
        pos["x"]["k"][1]["t"] = json!(1);
        pos["x"]["k"][1]["s"] = json!([104.1]);
        assert!(combine_position(&pos).is_none());
    }
}
