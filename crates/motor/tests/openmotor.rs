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

/// Reference values printed by openMotor itself for its own test motors.
#[test]
fn matches_openmotor_summary() {
    let Some(dir) = fixtures() else { return };
    // file, class fraction, initial Kn, peak Kn, volume loading %, average pressure Pa,
    // port/throat, ideal Cf, delivered Cf, peak mass flux kg/(m^2 s)
    let cases = [
        ("real/n2950/motor.ric", [0.106, 371.95, 371.95, 84.378, 4503700.0, 1.7048, 1.5087, 1.2437, 1851.4]),
        ("real/o3100/motor.ric", [0.52711, 219.66, 253.16, 88.232, 2884200.0, 1.6066, 1.3931, 1.2016, 849.89]),
        ("real/o3800/motor.ric", [0.62569, 305.86, 352.51, 88.232, 4922600.0, 2.237, 1.4853, 1.2776, 1038.1]),
        ("real/p9100/flight.ric", [0.81357, 270.61, 318.71, 84.394, 4120800.0, 2.1405, 1.5181, 1.3166, 1028.6]),
        ("regression/c/motor.ric", [0.39654, 275.13, 307.48, 92.105, 3058900.0, 3.7867, 1.4207, 1.1905, 432.82]),
        ("regression/d/motor.ric", [0.50633, 258.61, 307.96, 86.122, 3566700.0, 3.0284, 1.4789, 1.2817, 647.05]),
        ("regression/endburner/motor.ric", [0.24521, 100.0, 100.0, 100.0, 5161900.0, 0.0, 1.5423, 1.3369, 0.0]),
        ("regression/inhibited/motor.ric", [0.46023, 360.95, 368.62, 85.943, 4280900.0, 2.3486, 1.5064, 1.3039, 1226.8]),
        ("regression/moon/motor.ric", [0.06576, 297.93, 374.3, 89.916, 3671500.0, 2.379, 1.4658, 1.2674, 900.18]),
        ("regression/nozzleErosion/motor.ric", [0.074857, 286.59, 311.34, 88.164, 4463600.0, 1.9775, 1.5271, 1.3272, 1155.4]),
        ("regression/nozzleSlag/motor.ric", [0.74328, 281.5, 467.39, 90.165, 7271900.0, 7.1111, 1.578, 1.213, 256.64]),
        ("regression/rodtube/motor.ric", [0.93525, 383.47, 383.47, 83.448, 6554400.0, 3.1956, 1.5846, 1.3715, 1181.0]),
        ("regression/simple/motor.ric", [0.92249, 302.55, 342.22, 85.388, 5204100.0, 5.1653, 1.5525, 1.3425, 456.94]),
        ("regression/star/motor.ric", [0.71258, 359.66, 369.73, 89.006, 4274100.0, 2.0802, 1.5098, 1.3067, 1341.0]),
        ("regression/tabular/motor.ric", [0.052205, 306.98, 361.24, 87.461, 4387900.0, 3.0141, 1.5651, 1.3595, 1146.4]),
        ("regression/tiny/motor.ric", [0.72023, 286.72, 347.95, 89.438, 5264800.0, 7.3351, 1.5539, 1.1919, 261.92]),
        ("regression/x/motor.ric", [0.91911, 320.25, 365.17, 82.824, 4475400.0, 4.2974, 1.5295, 1.3259, 607.17]),
    ];
    for (file, want) in cases {
        let r = simulate(&ric::parse(&std::fs::read_to_string(dir.join(file)).unwrap(), file).unwrap());
        let got = [
            r.class_fraction(), r.initial_kn(), r.peak_kn(), r.initial_volume_loading(), r.average_pressure(),
            r.port_ratio.unwrap_or(0.0), r.ideal_cf, r.delivered_cf, if r.port_ratio.is_some() { r.peak_mass_flux() } else { 0.0 },
        ];
        for (i, (g, w)) in got.iter().zip(want).enumerate() {
            // openMotor traces finocyl cores coarsely before they burn and overstates
            // their area: 372 for n2950, where the exact Kn is 331 and ours is 345.
            let finocyl = ["real/n2950", "real/p9100", "regression/inhibited"].iter().any(|f| file.starts_with(f));
            let allowed = match i {
                0 => 0.02,
                1 | 2 | 8 if finocyl => 0.1 * w,
                _ => 0.01 * w,
            };
            assert!((g - w).abs() <= allowed, "{file} value {i}: {g} vs {w}");
        }
    }
}

#[test]
fn warnings_show_the_value_and_the_limit() {
    let mut m = Motor::example();
    m.config.max_pressure = 1e6;
    m.config.max_mass_flux = 10.0;
    m.config.max_mach = 0.01;
    m.config.min_port_throat = 50.0;
    let r = simulate(&m);
    let peak = format!("Peak pressure is {:.2} MPa (max 1.00)", r.peak_pressure() / 1e6);
    for want in [peak.as_str(), "kg/(m²·s) (max 10)", "(max 0.01)", "(min 50.00)"] {
        assert!(r.alerts.iter().any(|a| a.text.contains(want)), "{want}: {:?}", r.alerts);
    }
}

#[test]
fn case_estimate_follows_the_material() {
    use rc_motor::{CaseMaterial, Hardware};
    let grains = Motor::example().grains;
    let [al, steel] = CaseMaterial::ALL.map(|m| Hardware::estimate(&grains, m));
    assert!((steel.mass / al.mass - 7930.0 / 2700.0).abs() < 1e-9);
    assert_eq!(steel.case_diameter, al.case_diameter);
    assert!(al.has_estimated_mass());
    assert!(!Hardware { mass: al.mass * 1.1, estimated: false, ..al }.has_estimated_mass());
}
