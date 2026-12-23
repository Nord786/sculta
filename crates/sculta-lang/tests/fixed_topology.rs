//! `ExportSettings::fixed_topology`: poses of one script share a GLB vertex and index layout.
use sculta_core::Scene;
use sculta_lang::{eval_script, Dialect};
use serde_json::Value;

/// A swinging bent strip (quads change their shorter diagonal), a turning wheel (a moved copy of
/// itself) and a fold whose creases cross the auto-smooth angle.
fn pose(t: f64) -> String {
    format!(
        "t={t}\n\
         strip = sheet([[(v,0.3*u+0.4*t*v,0.5*sin(3*v+4*t)*u) for u in [0,0.5,1]] for v in [0,0.3,0.6,1]],t=0.02)\n\
         wheel = torus(0.5,0.05) | rot(0,0,40*t) | move(3,0,0)\n\
         wheel2 = torus(0.5,0.05) | rot(0,0,55*t) | move(5,0,0)\n\
         cap = cyl(0.4,0.3,segs=9) | scale(1+t,1,1) | rot(0,25*t,70*t) | move(8,0,0)\n\
         fold = sheet([[(u,3+v,0.6*t*abs(u-0.5)) for u in [0,0.5,1]] for v in [0,0.5,1]],t=0.02)\n"
    )
}

fn scene(t: f64, fixed: bool) -> Scene {
    let mut s = Scene::new();
    s.strict_manifold = false;
    s.export_settings.fixed_topology = fixed;
    eval_script(&mut s, Dialect::Pipe, &pose(t)).expect("script evaluates");
    s
}

struct Prim {
    name: String,
    positions: Vec<[f32; 3]>,
    indices: Vec<u32>,
}

fn prims(glb: &[u8]) -> Vec<Prim> {
    let json_len = u32::from_le_bytes(glb[12..16].try_into().unwrap()) as usize;
    let json: Value = serde_json::from_slice(&glb[20..20 + json_len]).unwrap();
    let bin = &glb[28 + json_len..];
    let bytes = |acc: &Value| {
        let a = &json["accessors"][acc.as_u64().unwrap() as usize];
        let view = &json["bufferViews"][a["bufferView"].as_u64().unwrap() as usize];
        let start = view["byteOffset"].as_u64().unwrap_or(0) + a["byteOffset"].as_u64().unwrap_or(0);
        let count = a["count"].as_u64().unwrap() as usize;
        (&bin[start as usize..], count, a["componentType"].as_u64().unwrap())
    };
    let mut out = Vec::new();
    for mesh in json["meshes"].as_array().unwrap() {
        for prim in mesh["primitives"].as_array().unwrap() {
            let (p, n, _) = bytes(&prim["attributes"]["POSITION"]);
            let f = |i: usize| f32::from_le_bytes(p[4 * i..4 * i + 4].try_into().unwrap());
            let (ix, m, ty) = bytes(&prim["indices"]);
            let indices = (0..m)
                .map(|i| match ty {
                    5125 => u32::from_le_bytes(ix[4 * i..4 * i + 4].try_into().unwrap()),
                    _ => u32::from(u16::from_le_bytes(ix[2 * i..2 * i + 2].try_into().unwrap())),
                })
                .collect();
            out.push(Prim {
                name: mesh["name"].as_str().unwrap_or("").to_owned(),
                positions: (0..n).map(|i| [f(3 * i), f(3 * i + 1), f(3 * i + 2)]).collect(),
                indices,
            });
        }
    }
    out
}

fn same_layout(a: &[Prim], b: &[Prim]) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|(x, y)| {
            x.name == y.name && x.positions.len() == y.positions.len() && x.indices == y.indices
        })
}

#[test]
fn poses_of_a_script_share_layout_only_with_fixed_topology() {
    let export = |t, fixed| prims(&scene(t, fixed).export_scene_glb_bytes(true).unwrap());
    assert!(!same_layout(&export(0.0, false), &export(0.7, false)), "the default layout follows the shape");
    let open = export(0.0, true);
    for t in [0.02, 0.35, 0.7, 1.0] {
        assert!(same_layout(&open, &export(t, true)), "layout changed at t={t}");
    }
}

#[test]
fn matching_vertices_are_the_same_material_point() {
    let export = |t| prims(&scene(t, true).export_scene_glb_bytes(true).unwrap());
    let (a, b) = (export(0.0), export(0.5));
    let find = |v: &[Prim]| v.iter().position(|p| p.name.contains("wheel") && !p.name.contains("wheel2")).unwrap();
    let (p, q) = (&a[find(&a)].positions, &b[find(&b)].positions);
    // 40 * 0.5 = 20 degrees around the wheel centre at (3, 0); glTF is Y-up, so model y is -z.
    let (s, c) = 20f32.to_radians().sin_cos();
    for (v, w) in p.iter().zip(q) {
        let (x, y) = (v[0] - 3.0, -v[2]);
        let turned = [c * x - s * y + 3.0, v[1], -(s * x + c * y)];
        assert!(turned.iter().zip(w).all(|(m, n)| (m - n).abs() < 1e-4), "{turned:?} vs {w:?}");
    }
}

#[test]
fn single_part_export_honours_it_too() {
    let export = |t| {
        let s = scene(t, true);
        let strip = s.placed_nodes().find(|n| n.name == "strip").expect("strip").world_mesh().into_owned();
        prims(&sculta_core::export_opts::write_glb_bytes_opts(&strip, &s.glb_options(true)).unwrap())
    };
    assert!(same_layout(&export(0.0), &export(0.7)));
}
