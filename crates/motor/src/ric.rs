//! openMotor `.ric` files (YAML with Python object tags), read and write.
use crate::{Config, Grain, Hardware, Inhibit, Motor, Nozzle, Propellant, Shape, Tab};
use serde_yaml_ng::Value;
use std::fmt::Write;

const WRITE_VERSION: [u32; 3] = [0, 6, 1];

/// Drop `!!python/...` tags, which plain YAML readers cannot resolve.
fn strip_python_tags(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find("!!python/") {
        out.push_str(&rest[..i]);
        let tail = &rest[i..];
        let end = tail.find(|c: char| c.is_whitespace() || c == ',' || c == ']').unwrap_or(tail.len());
        rest = &tail[end..];
    }
    out + rest
}

fn num(v: &Value, key: &str) -> Option<f64> {
    v.get(key).and_then(|x| x.as_f64().or_else(|| x.as_str()?.trim().parse().ok()))
}

pub fn parse(text: &str, name: &str) -> Result<Motor, String> {
    let root: Value =
        serde_yaml_ng::from_str(&strip_python_tags(text)).map_err(|e| format!("Not a readable .ric file: {e}"))?;
    let data = root.get("data").ok_or("The file has no motor data")?;
    // openMotor writes fileTypes.MOTOR as 3.
    if let Some(kind) = root.get("type").and_then(|t| t.get(0)).and_then(Value::as_u64) {
        if kind != 3 {
            return Err("This openMotor file holds preferences or propellants, not a motor".into());
        }
    }
    let req = |v: &Value, k: &str| num(v, k).ok_or_else(|| format!("Missing value '{k}'"));

    let z = data.get("nozzle").ok_or("The file has no nozzle")?;
    let throat = req(z, "throat")?;
    let nozzle = Nozzle {
        throat,
        exit: req(z, "exit")?,
        efficiency: req(z, "efficiency")?,
        div_angle: num(z, "divAngle").unwrap_or(15.0),
        conv_angle: num(z, "convAngle").unwrap_or(55.0),
        throat_length: num(z, "throatLength").unwrap_or(0.35 * throat),
        slag_coeff: num(z, "slagCoeff").unwrap_or(0.0),
        erosion_coeff: num(z, "erosionCoeff").unwrap_or(0.0),
    };

    let propellant = match data.get("propellant").filter(|p| !p.is_null()) {
        None => None,
        Some(p) => {
            let tab = |t: &Value| -> Result<Tab, String> {
                Ok(Tab {
                    min_pressure: num(t, "minPressure").unwrap_or(0.0),
                    max_pressure: num(t, "maxPressure").unwrap_or(1.0342e7),
                    a: req(t, "a")?,
                    n: req(t, "n")?,
                    k: req(t, "k")?,
                    t: req(t, "t")?,
                    m: req(t, "m")?,
                })
            };
            let tabs = match p.get("tabs").and_then(Value::as_sequence) {
                Some(list) => list.iter().map(tab).collect::<Result<_, _>>()?,
                None => vec![tab(p)?], // files older than 0.4
            };
            Some(Propellant {
                name: p.get("name").and_then(Value::as_str).unwrap_or("Propellant").into(),
                density: req(p, "density")?,
                tabs,
            })
        }
    };

    let mut grains = Vec::new();
    for g in data.get("grains").and_then(Value::as_sequence).ok_or("The file has no grains")? {
        grains.push(grain(g)?);
    }

    let d = Config::default();
    let c = data.get("config").cloned().unwrap_or(Value::Null);
    let or = |k: &str, v: f64| num(&c, k).unwrap_or(v);
    let config = Config {
        max_pressure: or("maxPressure", d.max_pressure),
        max_mass_flux: or("maxMassFlux", d.max_mass_flux),
        max_mach: or("maxMachNumber", d.max_mach),
        min_port_throat: or("minPortThroat", d.min_port_throat),
        flow_separation_warn: or("flowSeparationWarnPercent", d.flow_separation_warn),
        burnout_web: or("burnoutWebThres", d.burnout_web),
        burnout_thrust: or("burnoutThrustThres", d.burnout_thrust),
        timestep: or("timestep", d.timestep),
        ambient_pressure: or("ambPressure", d.ambient_pressure),
        map_dim: or("mapDim", d.map_dim as f64) as usize,
        sep_pressure_ratio: or("sepPressureRatio", d.sep_pressure_ratio),
    };
    Ok(Motor { name: name.into(), hardware: Hardware::estimate(&grains, Default::default()), grains, nozzle, propellant, config })
}

fn grain(v: &Value) -> Result<Grain, String> {
    let kind = v.get("type").and_then(Value::as_str).ok_or("A grain has no type")?;
    let p = v.get("properties").ok_or("A grain has no properties")?;
    let f = |k: &str| num(p, k).ok_or_else(|| format!("{kind}: missing '{k}'"));
    let shape = match kind {
        "BATES" => Shape::Bates { core: f("coreDiameter")? },
        "End Burner" => Shape::EndBurner,
        "Finocyl" => Shape::Finocyl {
            core: f("coreDiameter")?,
            fins: f("numFins")? as u32,
            fin_width: f("finWidth")?,
            fin_length: f("finLength")?,
            inverted: p.get("invertedFins").and_then(Value::as_bool).unwrap_or(false),
        },
        "Moon Burner" => Shape::MoonBurner { core: f("coreDiameter")?, offset: f("coreOffset")? },
        "Star Grain" => Shape::Star {
            points: f("numPoints")? as u32,
            point_length: f("pointLength")?,
            point_width: f("pointWidth")?,
        },
        "X Core" => Shape::XCore { slot_width: f("slotWidth")?, slot_length: f("slotLength")? },
        "C Grain" => Shape::CGrain { slot_width: f("slotWidth")?, slot_offset: f("slotOffset")? },
        "D Grain" => Shape::DGrain { slot_offset: f("slotOffset")? },
        "Rod and Tube" => Shape::RodTube {
            core: f("coreDiameter")?,
            rod: f("rodDiameter")?,
            support: num(p, "supportDiameter").unwrap_or(0.0),
        },
        "Conical" => Shape::Conical { forward_core: f("forwardCoreDiameter")?, aft_core: f("aftCoreDiameter")? },
        "Custom Grain" => {
            let polygons = p
                .get("points")
                .and_then(Value::as_sequence)
                .ok_or("Custom Grain: missing 'points'")?
                .iter()
                .map(|poly| {
                    poly.as_sequence()
                        .into_iter()
                        .flatten()
                        .filter_map(|q| Some([q.get(0)?.as_f64()?, q.get(1)?.as_f64()?]))
                        .collect()
                })
                .collect();
            Shape::Custom {
                polygons,
                unit: p.get("dxfUnit").and_then(Value::as_str).unwrap_or("m").into(),
            }
        }
        other => return Err(format!("Unknown grain type '{other}'")),
    };
    let inhibit = match p.get("inhibitedEnds").and_then(Value::as_str) {
        Some("Top") => Inhibit::Top,
        Some("Bottom") => Inhibit::Bottom,
        Some("Both") => Inhibit::Both,
        _ => Inhibit::Neither,
    };
    Ok(Grain { diameter: f("diameter")?, length: f("length")?, inhibit, shape })
}

/// YAML 1.1 readers such as PyYAML need a decimal point and a signed exponent.
fn y(v: f64) -> String {
    if v != 0.0 && (v.abs() < 1e-4 || v.abs() >= 1e16) {
        let s = format!("{v:e}");
        let (m, e) = s.split_once('e').unwrap();
        let m = if m.contains('.') { m.to_string() } else { format!("{m}.0") };
        format!("{m}e{}{}", if e.starts_with('-') { "-" } else { "+" }, e.trim_start_matches('-'))
    } else {
        format!("{v:?}")
    }
}

pub fn write(m: &Motor) -> String {
    let mut s = String::from("data:\n  config:\n");
    let c = &m.config;
    for (k, v) in [
        ("ambPressure", c.ambient_pressure),
        ("burnoutThrustThres", c.burnout_thrust),
        ("burnoutWebThres", c.burnout_web),
        ("flowSeparationWarnPercent", c.flow_separation_warn),
        ("maxMachNumber", c.max_mach),
        ("maxMassFlux", c.max_mass_flux),
        ("maxPressure", c.max_pressure),
        ("minPortThroat", c.min_port_throat),
        ("sepPressureRatio", c.sep_pressure_ratio),
        ("timestep", c.timestep),
    ] {
        let _ = writeln!(s, "    {k}: {}", y(v));
    }
    let _ = writeln!(s, "    mapDim: {}", c.map_dim);
    s += if m.grains.is_empty() { "  grains: []\n" } else { "  grains:\n" };
    for g in &m.grains {
        let mut p = vec![("diameter", y(g.diameter)), ("length", y(g.length))];
        if g.shape != Shape::EndBurner {
            p.push(("inhibitedEnds", g.inhibit.name().into()));
        }
        match &g.shape {
            Shape::Bates { core } => p.push(("coreDiameter", y(*core))),
            Shape::EndBurner => {}
            Shape::Finocyl { core, fins, fin_width, fin_length, inverted } => p.extend([
                ("coreDiameter", y(*core)),
                ("numFins", fins.to_string()),
                ("finWidth", y(*fin_width)),
                ("finLength", y(*fin_length)),
                ("invertedFins", inverted.to_string()),
            ]),
            Shape::MoonBurner { core, offset } => p.extend([("coreDiameter", y(*core)), ("coreOffset", y(*offset))]),
            Shape::Star { points, point_length, point_width } => p.extend([
                ("numPoints", points.to_string()),
                ("pointLength", y(*point_length)),
                ("pointWidth", y(*point_width)),
            ]),
            Shape::XCore { slot_width, slot_length } => {
                p.extend([("slotWidth", y(*slot_width)), ("slotLength", y(*slot_length))])
            }
            Shape::CGrain { slot_width, slot_offset } => {
                p.extend([("slotWidth", y(*slot_width)), ("slotOffset", y(*slot_offset))])
            }
            Shape::DGrain { slot_offset } => p.push(("slotOffset", y(*slot_offset))),
            Shape::RodTube { core, rod, support } => p.extend([
                ("coreDiameter", y(*core)),
                ("rodDiameter", y(*rod)),
                ("supportDiameter", y(*support)),
            ]),
            Shape::Conical { forward_core, aft_core } => {
                p.extend([("forwardCoreDiameter", y(*forward_core)), ("aftCoreDiameter", y(*aft_core))])
            }
            Shape::Custom { polygons, unit } => {
                let polys: Vec<String> = polygons
                    .iter()
                    .map(|q| {
                        let pts: Vec<String> = q.iter().map(|a| format!("[{}, {}]", y(a[0]), y(a[1]))).collect();
                        format!("[{}]", pts.join(", "))
                    })
                    .collect();
                p.extend([("points", format!("[{}]", polys.join(", "))), ("dxfUnit", unit.clone())]);
            }
        }
        s += "  - properties:\n";
        for (k, v) in &p {
            let _ = writeln!(s, "      {k}: {v}");
        }
        let _ = writeln!(s, "    type: {}", g.type_name());
    }
    let z = &m.nozzle;
    s += "  nozzle:\n";
    for (k, v) in [
        ("convAngle", z.conv_angle),
        ("divAngle", z.div_angle),
        ("efficiency", z.efficiency),
        ("erosionCoeff", z.erosion_coeff),
        ("exit", z.exit),
        ("slagCoeff", z.slag_coeff),
        ("throat", z.throat),
        ("throatLength", z.throat_length),
    ] {
        let _ = writeln!(s, "    {k}: {}", y(v));
    }
    match &m.propellant {
        None => s += "  propellant: null\n",
        Some(p) => {
            let _ = writeln!(s, "  propellant:\n    density: {}\n    name: '{}'\n    tabs:", y(p.density), p.name.replace('\'', "''"));
            for t in &p.tabs {
                let _ = writeln!(
                    s,
                    "    - {{a: {}, k: {}, m: {}, maxPressure: {}, minPressure: {}, n: {}, t: {}}}",
                    y(t.a), y(t.k), y(t.m), y(t.max_pressure), y(t.min_pressure), y(t.n), y(t.t)
                );
            }
        }
    }
    let [a, b, c] = WRITE_VERSION;
    let _ = writeln!(s, "type: !!python/object/apply:uilib.fileIO.fileTypes\n- 3\nversion: !!python/tuple\n- {a}\n- {b}\n- {c}");
    s
}
