//! `rocketcraft-cli`: burn motors and fly rockets without the GUI.
use rc_flight::static_test::{Figures, StaticTest};
use rc_flight::{ork, ork_save};
use rc_flight::project::{Computed, Project};
use rc_flight::{FlightResult, ThrustCurve};
use rc_motor::{ric, Level, Motor, MotorResult};
use std::collections::HashMap;
use std::path::Path;
use std::process::ExitCode;

const HELP: &str = "\
rocketcraft-cli - solid motor and flight simulation

  rocketcraft-cli burn MOTOR.ric [--csv FILE] [--eng FILE] [--test FILE.csv]
      Simulate an openMotor design. --test compares it with the thrust measured
      on a test stand, and makes --eng write the measured curve.

  rocketcraft-cli fly ROCKET.ork|PROJECT.rcraft [options]
      Fly every stored simulation, or the ones chosen below.
      --motor FILE.ric    install this openMotor design first (no export needed)
      --mount NAME        mount to put it in      (default: the best fit)
      --delay SECONDS     ejection delay of the installed motor
      --sim NAME          only this simulation
      --rod M  --angle DEG  --wind M/S  --altitude M   override launch conditions
      --csv FILE          write the flight data (first simulation)
      --save FILE.rcraft  save as a RocketCraft project
      --ork FILE.ork      export as an OpenRocket design
";

fn read(path: &str) -> Result<Vec<u8>, String> {
    std::fs::read(path).map_err(|e| format!("{path}: {e}"))
}
fn write(path: &str, data: &str) -> Result<(), String> {
    std::fs::write(path, data).map_err(|e| format!("{path}: {e}"))?;
    println!("Wrote {path}");
    Ok(())
}

fn motor(path: &str) -> Result<Motor, String> {
    let text = String::from_utf8(read(path)?).map_err(|_| format!("{path}: not a text file"))?;
    let name = Path::new(path).file_stem().map_or("Motor".into(), |s| s.to_string_lossy());
    ric::parse(&text, &name).map_err(|e| format!("{path}: {e}"))
}

fn print_burn(m: &Motor, r: &MotorResult) {
    println!("{}  {}", m.name, r.designation());
    println!("  Total impulse     {:10.1} N·s", r.impulse());
    println!("  Average thrust    {:10.1} N   (peak {:.1} N)", r.average_thrust(), r.peak_thrust());
    println!("  Burn time         {:10.3} s", r.burn_time());
    println!("  Chamber pressure  {:10.3} MPa (peak {:.3} MPa)", r.average_pressure() / 1e6, r.peak_pressure() / 1e6);
    println!("  Propellant        {:10.4} kg, Isp {:.1} s", r.propellant_mass(), r.isp());
    println!("  Class position    {:10.0} %", r.class_fraction() * 100.0);
    println!("  Initial Kn        {:10.1}     (peak {:.1})", r.initial_kn(), r.peak_kn());
    println!("  Volume loading    {:10.2} %", r.initial_volume_loading());
    if let Some(p) = r.port_ratio {
        println!("  Port/throat       {p:10.3}");
        println!("  Peak mass flux    {:10.1} kg/(m²·s)", r.peak_mass_flux());
    }
    println!("  Thrust coeff.     {:10.3}     (ideal {:.3})", r.delivered_cf, r.ideal_cf);
    for a in &r.alerts {
        let level = if a.level == Level::Error { "ERROR" } else { "warning" };
        println!("  {level}: {} {}", a.text, a.location);
    }
}

fn print_flight(name: &str, f: &FlightResult, saved: Option<f64>) {
    let s = &f.summary;
    println!("{name}");
    print!("  Apogee            {:10.1} m  at {:.2} s", s.apogee, s.time_to_apogee);
    match saved {
        Some(a) => println!("  (OpenRocket saved {a:.1} m, {:+.2} %)", (s.apogee / a - 1.0) * 100.0),
        None => println!(),
    }
    println!("  Max velocity      {:10.1} m/s (Mach {:.2})", s.max_velocity, s.max_mach);
    println!("  Max acceleration  {:10.1} m/s²", s.max_acceleration);
    println!("  Off the rod       {:10.1} m/s, stability {:.2} cal", s.rod_velocity, s.rod_stability);
    println!("  Landing           {:10.1} m/s, {:.0} m away after {:.1} s", s.landing_velocity, s.drift, s.flight_time);
    println!("  Optimum delay     {:10.1} s", s.optimum_delay);
    for w in &f.warnings {
        println!("  warning: {w}");
    }
}

fn run() -> Result<(), String> {
    let mut files = Vec::new();
    let mut opts = HashMap::new();
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.strip_prefix("--") {
            Some("help") => {
                print!("{HELP}");
                return Ok(());
            }
            Some(k) => {
                const KNOWN: &str = " csv eng motor mount delay sim rod angle wind altitude save ork test ";
                if !KNOWN.contains(&format!(" {k} ")) {
                    return Err(format!("unknown option --{k}\n\n{HELP}"));
                }
                opts.insert(k.to_string(), args.next().ok_or(format!("--{k} needs a value"))?);
            }
            None => files.push(a),
        }
    }
    let number = |k: &str| -> Result<Option<f64>, String> {
        let parse = |v: &String| v.parse::<f64>().ok().filter(|v| v.is_finite()).ok_or(format!("--{k}: '{v}' is not a number"));
        opts.get(k).map(parse).transpose()
    };
    match files.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["burn", path] => {
            let m = motor(path)?;
            let r = rc_motor::simulate(&m);
            print_burn(&m, &r);
            if let Some(f) = opts.get("csv") {
                write(f, &r.csv())?;
            }
            let theory = ThrustCurve::from_design(&m, &r);
            let measured = match opts.get("test") {
                None => None,
                Some(f) => {
                    let test = StaticTest::parse(&String::from_utf8_lossy(&read(f)?), f).map_err(|e| format!("{f}: {e}"))?;
                    let c = test.curve(&m, &r)?;
                    println!("Static test  {}  (from {:.3} s to {:.3} s of the recording)", c.name, test.start, test.end);
                    let (t, x) = (theory.as_ref().ok().map(|t| Figures::of(t, r.propellant_mass())), Figures::of(&c, r.propellant_mass()));
                    let row = |name: &str, unit: &str, f: fn(&Figures) -> f64| match &t {
                        Some(t) => println!("  {name:17} {:10.2} measured {:10.2} {unit}  {:+.1} %", f(t), f(&x), (f(&x) / f(t) - 1.0) * 100.0),
                        None => println!("  {name:17} measured {:10.2} {unit}", f(&x)),
                    };
                    row("Total impulse", "N·s", |f| f.impulse);
                    row("Burn time", "s", |f| f.burn_time);
                    row("Average thrust", "N", |f| f.average);
                    row("Peak thrust", "N", |f| f.peak);
                    row("Isp", "s", |f| f.isp);
                    Some(c)
                }
            };
            if let Some(f) = opts.get("eng") {
                write(f, &measured.map_or(theory, Ok)?.to_eng())?;
            }
            if r.success { Ok(()) } else { Err("the motor did not complete its burn".into()) }
        }
        ["fly", path] => {
            let bytes = read(path)?;
            let mut p = if path.ends_with(".rcraft") {
                let p: Project = serde_json::from_slice(&bytes).map_err(|e| format!("{path}: {e}"))?;
                p.check()?;
                p
            } else {
                let import = ork::load(&bytes).map_err(|e| format!("{path}: {e}"))?;
                import.notes.iter().for_each(|n| println!("note: {n}"));
                let mut p = Project::default();
                p.take_rocket(import);
                p
            };
            if let Some(name) = opts.get("sim") {
                p.sims.retain(|s| s.name == *name);
                if p.sims.is_empty() {
                    return Err(format!("no simulation is called '{name}'"));
                }
            }
            for s in &mut p.sims {
                let c = &mut s.conditions;
                c.rod_length = number("rod")?.unwrap_or(c.rod_length);
                c.rod_angle = number("angle")?.unwrap_or(c.rod_angle);
                c.altitude = number("altitude")?.unwrap_or(c.altitude);
                if let Some(w) = number("wind")? {
                    c.wind_deviation *= if c.wind_speed > 0.0 { w / c.wind_speed } else { 1.0 };
                    c.wind_speed = w;
                }
            }
            if let Some(f) = opts.get("motor") {
                let m = motor(f)?;
                let mount = match opts.get("mount") {
                    Some(n) => p.rocket.mounts().iter().find(|c| c.name == *n).map(|c| c.id),
                    None => p.suggest_mount(m.hardware.case_diameter),
                };
                let mount = mount.ok_or("the rocket has no such motor mount")?;
                let key = p.add_design(m);
                let mut configs: Vec<_> = p.sims.iter().map(|s| s.config.clone()).collect();
                configs.dedup();
                for c in configs {
                    p.install(&key, mount, &c);
                    if let Some(d) = number("delay")? {
                        p.rocket.edit(mount, |x| {
                            if let Some(Some(m)) = x.mount_slot() {
                                m.motors.get_mut(&c).unwrap().delay = Some(d);
                            }
                        });
                    }
                }
                // What OpenRocket saved belongs to the previous motor.
                p.sims.iter_mut().for_each(|s| s.saved = None);
                println!("Installed in '{}'", p.rocket.find(mount).unwrap().name);
            }
            let out = p.compute(&Computed::default());
            out.burns.values().for_each(|b| print_burn(&b.motor, &b.result));
            let mut failed = false;
            for (i, s) in p.sims.iter().enumerate() {
                match &out.flights[&s.id] {
                    Ok(f) => {
                        print_flight(&s.name, f, s.saved.filter(|x| !x.uses_extensions).and_then(|x| x.apogee));
                        if let (0, Some(path)) = (i, opts.get("csv")) {
                            write(path, &f.csv())?;
                        }
                    }
                    Err(e) => {
                        failed = true;
                        println!("{}\n  ERROR: {e}", s.name);
                    }
                }
            }
            if let Some(f) = opts.get("ork") {
                let curves = out.burns.iter().filter_map(|(k, b)| Some((k.clone(), b.curve().as_ref().ok()?.clone()))).collect();
                let e = ork_save::save(&p.rocket, &curves, &p.sims)?;
                std::fs::write(f, e.bytes).map_err(|e| format!("{f}: {e}"))?;
                e.notes.iter().for_each(|n| println!("note: {n}"));
            }
            if let Some(f) = opts.get("save") {
                write(f, &serde_json::to_string_pretty(&p).map_err(|e| e.to_string())?)?;
            }
            if failed { Err("some simulations could not be flown".into()) } else { Ok(()) }
        }
        [] => {
            print!("{HELP}");
            Ok(())
        }
        _ => Err(format!("unrecognised command\n\n{HELP}")),
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}
