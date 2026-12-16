//! Re-flies OpenRocket's example designs and compares with the results stored in them.
//! The designs stay in OpenRocket's repository: point OPENROCKET_DIR at a checkout.
use rc_flight::{ork, simulate};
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
