//! Re-flies OpenRocket's example designs and compares with the results stored in them.
//! The designs stay in OpenRocket's repository: point OPENROCKET_DIR at a checkout.
use rc_flight::project::{Computed, Project, Sim};
use rc_flight::{ork, ork_save, simulate};
use std::path::PathBuf;

#[test]
fn matches_results_stored_in_openrocket_examples() {
    let Some(dir) = std::env::var_os("OPENROCKET_DIR") else {
        eprintln!("skipped: OPENROCKET_DIR is not set");
        return;
    };
    let dir = PathBuf::from(dir).join("core/src/main/resources/datafiles/examples");
    let mut errors = Vec::new();
    let mut files: Vec<_> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().path()).collect();
    files.sort();
    for path in files.iter().filter(|p| p.extension().is_some_and(|e| e == "ork")) {
        let file = path.file_stem().unwrap().to_string_lossy().into_owned();
        let d = ork::load(&std::fs::read(path).unwrap()).unwrap_or_else(|e| panic!("{file}: {e}"));
        let complete = d.notes.is_empty();
        eprintln!("\n{file}{}", if complete { "" } else { "  (not fully modelled)" });
        d.notes.iter().for_each(|n| eprintln!("    note: {n}"));
        for s in &d.sims {
            let Some(apogee) = s.apogee.filter(|a| *a > 1.0) else { continue };
            match simulate(&d.rocket, &s.config, &s.conditions) {
                Err(e) => eprintln!("    {}: {e}", s.name),
                Ok(f) => {
                    let pc = |a: f64, b: Option<f64>| b.map_or(f64::NAN, |b| (a / b - 1.0) * 100.0);
                    let (m, e) = (f.summary, pc(f.summary.apogee, Some(apogee)));
                    eprintln!(
                        "    {:22} apogee {:8.1} vs {:8.1} m {e:+6.2}%  vmax {:+6.2}%  rod {:+6.2}%  t_apo {:+6.2}%  time {:+6.2}%  land {:+6.2}%",
                        s.name, m.apogee, apogee,
                        pc(m.max_velocity, s.max_velocity), pc(m.rod_velocity, s.rod_velocity),
                        pc(m.time_to_apogee, s.time_to_apogee), pc(m.flight_time, s.flight_time),
                        pc(m.landing_velocity, s.landing_velocity)
                    );
                    if !s.extensions.is_empty() {
                        eprintln!("        uses OpenRocket extensions {:?}: not compared", s.extensions);
                    } else if complete {
                        errors.push((e.abs(), format!("{file} / {}", s.name)));
                    }
                }
            }
        }
    }
    errors.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mean = errors.iter().map(|e| e.0).sum::<f64>() / errors.len() as f64;
    eprintln!("\n{} flights, mean apogee error {mean:.2}%, worst {:?}", errors.len(), errors[0]);
    assert!(errors[0].0 < 1.0, "worst apogee error {:?}", errors[0]);
}

/// What a design becomes when it is written and read back.
fn rewrite(rocket: &rc_flight::Rocket, sims: &[ork::StoredSim]) -> ork::Import {
    let sims: Vec<_> = sims
        .iter()
        .map(|s| Sim { id: 0, name: s.name.clone(), config: s.config.clone(), conditions: s.conditions.clone(), saved: None })
        .collect();
    let e = ork_save::save(rocket, &Default::default(), &sims).unwrap();
    ork::load(&e.bytes).unwrap()
}

#[test]
fn openrocket_examples_survive_an_export() {
    let Some(dir) = std::env::var_os("OPENROCKET_DIR") else {
        eprintln!("skipped: OPENROCKET_DIR is not set");
        return;
    };
    let dir = PathBuf::from(dir).join("core/src/main/resources/datafiles/examples");
    let mut designs = 0;
    for path in std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().path()) {
        if path.extension().is_none_or(|e| e != "ork") {
            continue;
        }
        let file = path.file_stem().unwrap().to_string_lossy().into_owned();
        let a = ork::load(&std::fs::read(&path).unwrap()).unwrap();
        let b = rewrite(&a.rocket, &a.sims);
        assert_eq!(a.rocket.stages, b.rocket.stages, "{file}");
        assert_eq!(a.rocket.configs, b.rocket.configs, "{file}");
        assert_eq!(a.rocket.reference, b.rocket.reference, "{file}");
        assert_eq!(a.sims.len(), b.sims.len(), "{file}");
        for (s, t) in a.sims.iter().zip(&b.sims) {
            assert_eq!((&s.name, &s.config), (&t.name, &t.config), "{file}");
            if let (Ok(x), Ok(y)) = (simulate(&a.rocket, &s.config, &s.conditions), simulate(&b.rocket, &t.config, &t.conditions)) {
                let (x, y) = (x.summary, y.summary);
                assert!((x.apogee / y.apogee - 1.0).abs() < 2e-3, "{file} / {}: {} became {}", s.name, x.apogee, y.apogee);
            }
        }
        designs += 1;
    }
    assert!(designs > 10, "only {designs} designs found");
}

#[test]
fn a_designed_rocket_survives_an_export() {
    let mut p = Project::example();
    p.rocket.name = "A & B <\"1\">".into();
    let out = p.compute(&Computed::default());
    let curves = out.burns.iter().map(|(k, b)| (k.clone(), b.curve().clone().unwrap())).collect();
    let e = ork_save::save(&p.rocket, &curves, &p.sims).unwrap();
    assert!(e.notes.is_empty(), "{:?}", e.notes);
    assert_eq!(e.motors.len(), 1);
    let back = ork::load(&e.bytes).unwrap();
    assert!(back.notes.is_empty(), "{:?}", back.notes);
    assert_eq!(back.rocket.name, p.rocket.name);
    let s = &back.sims[0];
    let (a, b) = (out.flights[&1].as_ref().unwrap().summary, simulate(&back.rocket, &s.config, &s.conditions).unwrap().summary);
    assert!((a.apogee / b.apogee - 1.0).abs() < 2e-3, "{} {}", a.apogee, b.apogee);
    // A mount without a thrust curve keeps the name of its motor.
    let mut bare = p.rocket.clone();
    bare.edit(9, |c| c.mount_slot().unwrap().as_mut().unwrap().motors.insert("main".into(), rc_flight::MountedMotor {
        motor: "M2410".into(), delay: Some(3.0), ignition: rc_flight::Ignition::Launch, ignition_delay: 1.0,
    }));
    let e = ork_save::save(&bare, &Default::default(), &p.sims).unwrap();
    let back = ork::load(&e.bytes).unwrap().rocket;
    let m = back.mounts()[0].mount().unwrap().motors.values().next().unwrap().clone();
    assert_eq!((m.motor.as_str(), m.delay, m.ignition, m.ignition_delay), ("M2410", Some(3.0), rc_flight::Ignition::Launch, 1.0));
}

#[test]
fn every_cluster_keeps_its_tubes() {
    for (i, name) in ork::CLUSTERS.iter().enumerate() {
        let mut r = rc_flight::Rocket::example();
        let set = |t: Vec<[f64; 2]>, turn: f64| move |c: &mut rc_flight::Component| {
            if let rc_flight::Kind::InnerTube { cluster, scale, rotation, .. } = &mut c.kind {
                (*cluster, *scale, *rotation) = (t, 1.2, turn);
            }
        };
        let shift = i as f64 * 0.1;
        let tubes = ork::cluster(name).iter().map(|t| [t[0] + shift, t[1] - shift]).collect();
        r.edit(9, set(tubes, 0.4));
        let back = rewrite(&r, &[]).rocket;
        let copies = |r: &rc_flight::Rocket| {
            let l = rc_flight::Layout::new(r);
            let p = l.parts.iter().find(|p| p.part.name == "Motor mount").unwrap();
            p.copies.clone()
        };
        let (a, b) = (copies(&r), copies(&back));
        assert_eq!(a.len(), b.len(), "{name}");
        assert!(a.iter().zip(&b).all(|(a, b)| (a[0] - b[0]).hypot(a[1] - b[1]) < 1e-9), "{name}: {a:?} {b:?}");
    }
}
