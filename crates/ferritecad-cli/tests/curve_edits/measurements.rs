// SPDX-License-Identifier: MIT
use super::*;
use serde_json::Value;

fn measured(f: Drawing) -> Result<Value, Box<dyn std::error::Error>> {
    f.doc.close()?;
    let out = crate::cli()
        .args(["rebuild", "--cold", "--json"])
        .arg(&f.path)
        .output()?;
    let mut report = response(out, 0);
    let body = report["result"]["measurements"]["bodies"][0].take();
    assert_eq!(body["body_id"], f.body.to_string());
    Ok(body)
}

fn close(actual: &Value, expected: f64) {
    let x = actual.as_f64().expect("measured property");
    assert!((x - expected).abs() <= 1e-7 * expected, "{x} vs {expected}");
}

fn bounds(properties: &Value, expected: [f64; 3]) {
    for (i, side) in expected.into_iter().enumerate() {
        let x = properties["dimensions"][i].as_f64().expect("extent in mm");
        assert!((x - side).abs() < 1e-7, "axis {i}: {x} vs {side}");
    }
}

fn faces(body: &Value) -> impl Iterator<Item = &Value> {
    body["entities"]
        .as_array()
        .expect("named entities")
        .iter()
        .filter(|row| row["kind"] == "face")
        .map(|row| &row["properties"])
}

#[test]
fn transverse_bore_has_two_trimmed_cylinders() -> TestResult {
    if !crate::native() {
        return Ok(());
    }
    let mut f = prism(
        curve(SketchGeometry::Circle {
            center: point(0., 0.),
            radius: 10.,
        }),
        20.,
    )?;
    drill(&mut f, point(0., 10.), 3.)?;
    let body = measured(f)?;
    let p = &body["properties"];
    // At x = r sin(t), the half chord is d = sqrt(R² - x²).
    // Integrate on [-pi/2, pi/2]. The three integrands for removed volume,
    // bore area and removed barrel area are 4r² cos²(t) d, 4r d and
    // 4R r² cos²(t) / d. Simpson sums agree at 512 and 4096 intervals.
    let bore = 368.360031581580;
    let barrel = 1199.429684806731;
    close(&p["volume"], 5724.134020167388);
    close(&p["area"], bore + barrel + 200. * PI);
    bounds(p, [20.; 3]);
    let mut walls = [false; 2];
    for face in faces(&body).filter(|f| f["surface"] == "cylinder") {
        let i = usize::from(face["radius"] == 10.);
        assert_eq!(face["radius"], [3., 10.][i]);
        close(&face["area"], [bore, barrel][i]);
        walls[i] = true;
    }
    assert_eq!(walls, [true; 2]);
    Ok(())
}

#[test]
fn spline_prism_measures_every_span_and_its_interior_extrema() -> TestResult {
    if !crate::native() {
        return Ok(());
    }
    let body = measured(prism(periodic(), 12.)?)?;
    let p = &body["properties"];
    // Solve the cyclic cubic equations for the seven first derivatives.
    // Integrate x dy and speed per span (4096 and 16384 Simpson intervals
    // agree to 1e-12). Bounds include each quadratic derivative's roots.
    let cap = 100.068464528168;
    let side = 12. * 36.049876258736;
    close(&p["volume"], cap * 12.);
    close(&p["area"], 2. * cap + side);
    bounds(p, [13.038460262367, 10.291237537723, 12.]);
    let mut caps = 0;
    let mut sides = 0;
    for face in faces(&body) {
        if face["surface"] == "plane" {
            close(&face["area"], cap);
            caps += 1;
        } else {
            close(&face["area"], side);
            sides += 1;
        }
    }
    assert_eq!((caps, sides), (2, 1));
    Ok(())
}

#[test]
fn step_transverse_bore_and_periodic_spline() -> TestResult {
    if !crate::native() {
        return Ok(());
    }
    let mut cylinder = prism(
        curve(SketchGeometry::Circle {
            center: point(0., 0.),
            radius: 10.,
        }),
        20.,
    )?;
    drill(&mut cylinder, point(0., 10.), 3.)?;
    cylinder.doc.close()?;
    // Same independent cross-section integral and Green's theorem area as above.
    crate::step_roundtrip::check(&cylinder.path, 5724.134020167388)?;
    let spline = prism(periodic(), 12.)?;
    spline.doc.close()?;
    crate::step_roundtrip::check(&spline.path, 100.068464528168 * 12.)?;
    Ok(())
}
