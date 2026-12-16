//! Compares against the reference statistics openMotor ships with its own tests.
//! The fixtures stay in openMotor's repository: point OPENMOTOR_DIR at a checkout.
use rc_motor::{ric, simulate, Grain, Inhibit, Motor, Shape};
use std::path::PathBuf;

fn fixtures() -> Option<PathBuf> {
    let dir = PathBuf::from(std::env::var_os("OPENMOTOR_DIR")?).join("test/data");
    assert!(dir.is_dir(), "OPENMOTOR_DIR has no test/data");
    Some(dir)
}

#[test]
fn matches_openmotor_regression_statistics() {
    let Some(dir) = fixtures() else {
        eprintln!("skipped: OPENMOTOR_DIR is not set");
        return;
    };
    // file, average thrust N, Isp s, burn time s, propellant kg
    let cases = [
        ("regression/simple/motor.ric", 1065.0, 231.0, 4.59, 2.1718),
        ("regression/moon/motor.ric", 645.0, 213.417, 8.43, 2.6077),
        ("regression/tiny/motor.ric", 45.567, 201.563, 1.5, 0.035),
        ("regression/endburner/motor.ric", 217.0, 205.149, 7.29, 0.7925),
        ("regression/tabular/motor.ric", 387.0, 119.342, 1.71, 0.5756),
        ("regression/inhibited/motor.ric", 1792.0, 216.977, 4.14, 3.513),
        ("regression/c/motor.ric", 56.0, 198.251, 3.96, 0.1148),
        ("regression/d/motor.ric", 1135.0, 219.392, 13.56, 7.1695),
        ("regression/x/motor.ric", 2990.0, 223.582, 6.54, 8.963),
        ("regression/rodtube/motor.ric", 12346.0, 236.732, 6.39, 34.1487),
        ("regression/custom/motor.ric", 642.7, 226.36, 3.48, 1.0165),
        ("regression/star/motor.ric", 445.0, 217.038, 2.43, 0.5153),
        ("regression/nozzleErosion/motor.ric", 2132.0, 229.409, 5.13, 4.8929),
        ("regression/nozzleSlag/motor.ric", 309.0, 210.987, 3.57, 0.5393),
        ("real/p9100/flight.ric", 8841.0, 226.512, 8.35, 33.435),
        ("real/o3100/motor.ric", 3227.0, 205.149, 9.66, 15.545),
        ("real/o3800/motor.ric", 4203.0, 218.392, 7.89, 15.545),
        ("real/n2950/motor.ric", 2945.0, 206.512, 3.81, 5.585),
    ];
    let mut worst: f64 = 0.0;
    let mut failed = Vec::new();
    for (file, thrust, isp, time, mass) in cases {
        let text = std::fs::read_to_string(dir.join(file)).unwrap();
        let r = simulate(&ric::parse(&text, file).unwrap());
        assert!(r.success, "{file}: {:?}", r.alerts);
        let got = [r.average_thrust(), r.isp(), r.burn_time(), r.propellant_mass()];
        let want = [thrust, isp, time, mass];
        let err: Vec<f64> = got.iter().zip(want).map(|(g, w)| (g / w - 1.0) * 100.0).collect();
        eprintln!("{file:36} thrust {:+.2}%  isp {:+.2}%  time {:+.2}%  mass {:+.2}%", err[0], err[1], err[2], err[3]);
        let e = err.iter().fold(0.0f64, |a, b| a.max(b.abs()));
        worst = worst.max(e);
        if e > 2.0 {
            failed.push(format!("{file}: {e:.2}%"));
        }
    }
    assert!(failed.is_empty(), "outside 2%: {failed:?}");
    eprintln!("worst {worst:.2}%");
}

#[test]
fn ric_round_trip_keeps_every_shape() {
    let mut m = Motor::example();
    m.grains = Grain::templates(0.05)
        .into_iter()
        .map(|shape| {
            let inhibit = if shape == Shape::EndBurner { Inhibit::Neither } else { Inhibit::Top };
            Grain { diameter: 0.05, length: 0.1, inhibit, shape }
        })
        .collect();
    let back = ric::parse(&ric::write(&m), &m.name).unwrap();
    assert_eq!(back.grains, m.grains);
    assert_eq!(back.nozzle, m.nozzle);
    assert_eq!(back.propellant, m.propellant);
    assert_eq!(back.config, m.config);
}

#[test]
fn every_template_burns() {
    for shape in Grain::templates(0.0465) {
        let mut m = Motor::example();
        m.grains.truncate(1);
        m.grains[0].shape = shape.clone();
        // An end burner exposes far less area, so it needs a much smaller throat.
        m.nozzle.throat = if shape == Shape::EndBurner { 0.0025 } else { 0.006 };
        m.nozzle.exit = m.nozzle.throat * 2.3;
        let r = simulate(&m);
        assert!(r.success && r.impulse() > 1.0, "{shape:?}: {:?}", r.alerts);
    }
}

#[test]
fn designation_letters() {
    let mut r = simulate(&Motor::example());
    let k = 1281.0 / r.impulse();
    r.force.iter_mut().for_each(|f| *f *= k);
    assert!(r.designation().starts_with('K'));
}
